package rpc

import (
	"context"
	"crypto/hmac"
	"crypto/sha1"
	"encoding/base64"
	"encoding/json"
	"fmt"
	"io"
	"net/http"
	"net/url"
	"regexp"
	"strconv"
	"strings"
	"time"

	"github.com/google/uuid"
	v1 "github.com/zhangjiongai-debug/HarnessGroup/gen/go/harness/v1"
)

const (
	billingPath = "/api/v1/provider-billing"
	qwenBalance = "https://business.aliyuncs.com/"
	xaiBilling  = "https://management-api.x.ai/v1/billing/teams/"
)

func qwenHost(host string) bool {
	switch host {
	case "dashscope.aliyuncs.com", "dashscope-intl.aliyuncs.com", "dashscope-us.aliyuncs.com":
		return true
	}
	return strings.HasSuffix(host, ".maas.aliyuncs.com")
}

type billingKeys struct {
	Vendor  string `json:"vendor"`
	Account string `json:"account"`
	Secret  string `json:"secret"`
}

var accountID = regexp.MustCompile(`^[A-Za-z0-9_-]{1,128}$`)

func (k billingKeys) valid(dest string) bool {
	return ((dest == qwenBalance && k.Vendor == "qwen") || (dest == xaiBilling && k.Vendor == "xai")) &&
		accountID.MatchString(k.Account) && k.Secret != "" && !strings.ContainsAny(k.Secret, "\r\n")
}

// Client may check presence, replace the pair or clear it. Neither component is returned.
func (s *CatalogService) billingSettings(w http.ResponseWriter, r *http.Request) {
	w.Header().Set("Cache-Control", "no-store")
	if r.Method != http.MethodPost {
		w.WriteHeader(400)
		return
	}
	rawBody, err := io.ReadAll(http.MaxBytesReader(w, r.Body, 8192))
	if err != nil {
		w.WriteHeader(400)
		return
	}
	if s.modelSync != nil && s.modelSync.Active() {
		req, reqErr := http.NewRequestWithContext(r.Context(), http.MethodPost, s.modelSync.ServerURL()+billingPath, strings.NewReader(string(rawBody)))
		if reqErr != nil {
			w.WriteHeader(500)
			return
		}
		req.Header.Set("Content-Type", "application/json")
		resp, doErr := s.modelSync.httpClient.Do(req)
		if doErr != nil {
			w.WriteHeader(502)
			return
		}
		defer resp.Body.Close()
		out, _ := io.ReadAll(io.LimitReader(resp.Body, 4096))
		if resp.StatusCode >= 200 && resp.StatusCode < 300 {
			_, _ = s.modelSync.SyncFromServer(r.Context())
			w.Header().Set("Content-Type", "application/json")
		}
		w.WriteHeader(resp.StatusCode)
		_, _ = w.Write(out)
		return
	}
	var in struct {
		ProfileID string      `json:"profileId"`
		BaseURL   string      `json:"baseUrl"`
		Action    string      `json:"action"`
		Keys      billingKeys `json:"keys"`
	}
	if json.Unmarshal(rawBody, &in) != nil || in.ProfileID == "" {
		w.WriteHeader(400)
		return
	}
	ctx := r.Context()
	stored, err := s.getModelProfileWithSync(ctx, in.ProfileID)
	if err != nil || stored.Profile.Kind == v1.ProviderKind_PROVIDER_KIND_CHATGPT || stored.Profile.BaseUrl != in.BaseURL {
		w.WriteHeader(409)
		return
	}
	dest := balanceURL(in.BaseURL)
	if dest != qwenBalance && dest != xaiBilling {
		w.WriteHeader(400)
		return
	}
	enc := stored.EncryptedBilling
	switch in.Action {
	case "status":
	case "save", "clear":
		enc = ""
		if in.Action == "save" {
			if !in.Keys.valid(dest) {
				w.WriteHeader(400)
				return
			}
			b, _ := json.Marshal(in.Keys)
			enc, err = s.vault.Encrypt(string(b))
			if err != nil {
				w.WriteHeader(500)
				return
			}
		}
		if err = s.store.SetProfileBilling(ctx, in.ProfileID, in.BaseURL, enc); err != nil {
			w.WriteHeader(409)
			return
		}
	default:
		w.WriteHeader(400)
		return
	}
	w.Header().Set("Content-Type", "application/json")
	_ = json.NewEncoder(w).Encode(map[string]bool{"configured": enc != ""})
}

// Alibaba Cloud BSS RPC v1 requires HMAC-SHA1 and sorted, percent-encoded query parameters.
func signedBalanceURL(k billingKeys, now time.Time, nonce string) string {
	params := url.Values{
		"Action": {"QueryAccountBalance"}, "Version": {"2017-12-14"}, "Format": {"JSON"},
		"AccessKeyId": {k.Account}, "SignatureMethod": {"HMAC-SHA1"}, "SignatureVersion": {"1.0"},
		"Timestamp": {now.UTC().Format("2006-01-02T15:04:05Z")}, "SignatureNonce": {nonce},
	}
	query := params.Encode()
	mac := hmac.New(sha1.New, []byte(k.Secret+"&"))
	io.WriteString(mac, "GET&%2F&"+url.QueryEscape(query))
	return qwenBalance + "?" + query + "&Signature=" + url.QueryEscape(base64.StdEncoding.EncodeToString(mac.Sum(nil)))
}

var groupedAmount = regexp.MustCompile(`^-?[0-9]{1,3}(,[0-9]{3})+(\.[0-9]+)?$`)

func queryBilling(ctx context.Context, client *http.Client, k billingKeys) (balanceAmount, bool) {
	get := func(endpoint string, out any) bool {
		req, err := http.NewRequestWithContext(ctx, http.MethodGet, endpoint, nil)
		if err != nil {
			return false
		}
		if k.Vendor == "xai" {
			req.Header.Set("Authorization", "Bearer "+k.Secret)
		}
		req.Header.Set("Accept", "application/json")
		res, err := client.Do(req)
		if err != nil {
			return false
		}
		defer res.Body.Close()
		if res.StatusCode != 200 {
			return false
		}
		b, err := io.ReadAll(io.LimitReader(res.Body, 1<<20))
		return err == nil && json.Unmarshal(b, out) == nil
	}
	var none balanceAmount
	if k.Vendor == "qwen" {
		var response struct {
			Success bool
			Code    json.Number
			Data    struct {
				Currency        string
				AvailableAmount json.RawMessage
			}
		}
		if !get(signedBalanceURL(k, time.Now(), uuid.NewString()), &response) || !response.Success || (response.Code != "" && response.Code != "200") {
			return none, false
		}
		var value string
		raw := response.Data.AvailableAmount
		if json.Unmarshal(raw, &value) != nil {
			value = string(raw)
		}
		if groupedAmount.MatchString(value) {
			value = strings.ReplaceAll(value, ",", "")
		}
		currency := strings.ToUpper(response.Data.Currency)
		if currency == "" {
			currency = "CNY"
		}
		if !currencyCode.MatchString(currency) || !decimalAmount.MatchString(value) {
			return none, false
		}
		return balanceAmount{currency, value}, true
	}
	// xAI signs purchases and consumption as negative USD cents. The invoice
	// provides both amounts on newer accounts. Never treat missing usage as zero.
	type money struct{ Val json.Number }
	var preview struct {
		CoreInvoice struct{ PrepaidCredits, PrepaidCreditsUsed money }
	}
	base := xaiBilling + k.Account
	if !get(base+"/postpaid/invoice/preview", &preview) {
		return none, false
	}
	core := preview.CoreInvoice
	purchased := core.PrepaidCredits.Val
	if purchased == "" {
		var balance struct{ Total money }
		if !get(base+"/prepaid/balance", &balance) {
			return none, false
		}
		purchased = balance.Total.Val
	}
	credits, e1 := strconv.ParseInt(string(purchased), 10, 62)
	used, e2 := strconv.ParseInt(string(core.PrepaidCreditsUsed.Val), 10, 62)
	if e1 != nil || e2 != nil {
		return none, false
	}
	cents := used - credits
	sign := ""
	if cents < 0 {
		sign = "-"
		cents = -cents
	}
	return balanceAmount{"USD", fmt.Sprintf("%s%d.%02d", sign, cents/100, cents%100)}, true
}
