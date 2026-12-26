package main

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
)

const (
	billingPath     = "/api/v1/provider-billing"
	balancePath     = "/api/v1/provider-balance"
	qwenBalance     = "https://business.aliyuncs.com/"
	xaiBilling      = "https://management-api.x.ai/v1/billing/teams/"
	deepSeekBalance = "https://api.deepseek.com/user/balance"
	minimaxBalance  = "https://api.minimaxi.com/account/query_balance"
	glmBalance      = "https://www.bigmodel.cn/api/biz/account/query-customer-account-report"
)

func qwenHost(host string) bool {
	switch host {
	case "dashscope.aliyuncs.com", "dashscope-intl.aliyuncs.com", "dashscope-us.aliyuncs.com":
		return true
	}
	return strings.HasSuffix(host, ".maas.aliyuncs.com")
}

func balanceURL(base string) string {
	u, err := url.Parse(strings.TrimSpace(base))
	if err != nil || u.Scheme != "https" || u.User != nil {
		return ""
	}
	host := strings.ToLower(u.Hostname())
	on := func(domain string) bool { return host == domain || strings.HasSuffix(host, "."+domain) }
	switch {
	case qwenHost(host):
		return qwenBalance
	case on("x.ai"):
		return xaiBilling
	case on("deepseek.com"):
		return deepSeekBalance
	case on("minimax.cn"), on("minimaxi.com"):
		return minimaxBalance
	case on("bigmodel.cn"):
		return glmBalance
	}
	return ""
}

type billingKeys struct {
	Vendor  string `json:"vendor"`
	Account string `json:"account"`
	Secret  string `json:"secret"`
}

var (
	accountID     = regexp.MustCompile(`^[A-Za-z0-9_-]{1,128}$`)
	groupedAmount = regexp.MustCompile(`^-?[0-9]{1,3}(,[0-9]{3})+(\.[0-9]+)?$`)
	decimalAmount = regexp.MustCompile(`^-?[0-9]{1,20}(\.[0-9]{1,18})?$`)
	currencyCode  = regexp.MustCompile(`^[A-Z]{3}$`)
)

func (k billingKeys) valid(dest string) bool {
	return ((dest == qwenBalance && k.Vendor == "qwen") || (dest == xaiBilling && k.Vendor == "xai")) &&
		accountID.MatchString(k.Account) && k.Secret != "" && !strings.ContainsAny(k.Secret, "\r\n")
}

type balanceAmount struct {
	Currency string `json:"currency"`
	Value    string `json:"value"`
}

func (a *ServerApp) handleBillingSettings(w http.ResponseWriter, r *http.Request) {
	w.Header().Set("Cache-Control", "no-store")
	if r.Header.Get("Origin") != "" {
		http.Error(w, "forbidden", http.StatusForbidden)
		return
	}
	var in struct {
		ProfileID string      `json:"profileId"`
		BaseURL   string      `json:"baseUrl"`
		Action    string      `json:"action"`
		Keys      billingKeys `json:"keys"`
	}
	if r.Method != http.MethodPost || json.NewDecoder(http.MaxBytesReader(w, r.Body, 8192)).Decode(&in) != nil || in.ProfileID == "" {
		w.WriteHeader(http.StatusBadRequest)
		return
	}
	ctx := r.Context()
	stored, err := a.getModelProfile(ctx, in.ProfileID)
	if err != nil || stored.Profile.Kind == kindChatGPT || stored.Profile.BaseURL != in.BaseURL {
		w.WriteHeader(http.StatusConflict)
		return
	}
	dest := balanceURL(in.BaseURL)
	if dest != qwenBalance && dest != xaiBilling {
		w.WriteHeader(http.StatusBadRequest)
		return
	}
	enc := stored.EncryptedBilling
	switch in.Action {
	case "status":
	case "save", "clear":
		enc = ""
		if in.Action == "save" {
			if !in.Keys.valid(dest) {
				w.WriteHeader(http.StatusBadRequest)
				return
			}
			b, _ := json.Marshal(in.Keys)
			enc, err = a.vault.Encrypt(string(b))
			if err != nil {
				w.WriteHeader(http.StatusInternalServerError)
				return
			}
		}
		if err = a.setProfileBilling(ctx, in.ProfileID, in.BaseURL, enc); err != nil {
			w.WriteHeader(http.StatusConflict)
			return
		}
	default:
		w.WriteHeader(http.StatusBadRequest)
		return
	}
	w.Header().Set("Content-Type", "application/json")
	_ = json.NewEncoder(w).Encode(map[string]bool{"configured": enc != ""})
}

func (a *ServerApp) handleProviderBalance(w http.ResponseWriter, r *http.Request) {
	w.Header().Set("Cache-Control", "no-store")
	if r.Header.Get("Origin") != "" {
		http.Error(w, "forbidden", http.StatusForbidden)
		return
	}
	var in struct {
		ProfileID string `json:"profileId"`
	}
	if r.Method != http.MethodPost || json.NewDecoder(http.MaxBytesReader(w, r.Body, 4096)).Decode(&in) != nil || in.ProfileID == "" {
		w.WriteHeader(http.StatusBadRequest)
		return
	}
	ctx, cancel := context.WithTimeout(r.Context(), 10*time.Second)
	defer cancel()
	stored, err := a.getModelProfile(ctx, in.ProfileID)
	if err != nil || stored.Profile.Kind == kindChatGPT {
		w.WriteHeader(http.StatusNotFound)
		return
	}
	dest := balanceURL(stored.Profile.BaseURL)
	if dest == "" {
		w.WriteHeader(http.StatusNotFound)
		return
	}
	if dest == qwenBalance || dest == xaiBilling {
		if stored.EncryptedBilling == "" {
			w.WriteHeader(http.StatusPreconditionRequired)
			return
		}
		raw, err := a.vault.Decrypt(stored.EncryptedBilling)
		var keys billingKeys
		if err != nil || json.Unmarshal([]byte(raw), &keys) != nil || !keys.valid(dest) {
			w.WriteHeader(http.StatusBadGateway)
			return
		}
		amount, ok := queryBilling(ctx, a.providerClient, keys)
		if !ok {
			w.WriteHeader(http.StatusBadGateway)
			return
		}
		w.Header().Set("Content-Type", "application/json")
		_ = json.NewEncoder(w).Encode([]balanceAmount{amount})
		return
	}
	key, err := a.vault.Decrypt(stored.EncryptedAPIKey)
	if err != nil || strings.TrimSpace(key) == "" {
		w.WriteHeader(http.StatusBadRequest)
		return
	}
	req, err := http.NewRequestWithContext(ctx, http.MethodGet, dest, nil)
	if err != nil {
		w.WriteHeader(http.StatusInternalServerError)
		return
	}
	req.Header.Set("Authorization", "Bearer "+strings.TrimSpace(key))
	req.Header.Set("Content-Type", "application/json")
	res, err := a.providerClient.Do(req)
	if err != nil {
		w.WriteHeader(http.StatusBadGateway)
		return
	}
	defer res.Body.Close()
	if res.StatusCode != 200 {
		w.WriteHeader(http.StatusBadGateway)
		return
	}
	amounts := parseBalance(dest, io.LimitReader(res.Body, 128<<10))
	if len(amounts) == 0 {
		w.WriteHeader(http.StatusBadGateway)
		return
	}
	w.Header().Set("Content-Type", "application/json")
	_ = json.NewEncoder(w).Encode(amounts)
}

func signedBalanceURL(k billingKeys, now time.Time, nonce string) string {
	params := url.Values{
		"Action": {"QueryAccountBalance"}, "Version": {"2017-12-14"}, "Format": {"JSON"},
		"AccessKeyId": {k.Account}, "SignatureMethod": {"HMAC-SHA1"}, "SignatureVersion": {"1.0"},
		"Timestamp": {now.UTC().Format("2006-01-02T15:04:05Z")}, "SignatureNonce": {nonce},
	}
	query := params.Encode()
	mac := hmac.New(sha1.New, []byte(k.Secret+"&"))
	_, _ = io.WriteString(mac, "GET&%2F&"+url.QueryEscape(query))
	return qwenBalance + "?" + query + "&Signature=" + url.QueryEscape(base64.StdEncoding.EncodeToString(mac.Sum(nil)))
}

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

func parseBalance(dest string, r io.Reader) []balanceAmount {
	var data struct {
		Infos []struct {
			Currency string
			Total    json.Number `json:"total_balance"`
		} `json:"balance_infos"`
		Base struct {
			Code int `json:"status_code"`
		} `json:"base_resp"`
		Available json.Number `json:"available_amount"`
		Currency  string
		Success   bool
		Code      int
		Data      struct{ AvailableBalance, Balance json.Number }
	}
	if json.NewDecoder(r).Decode(&data) != nil {
		return nil
	}
	var amounts []balanceAmount
	add := func(currency string, n json.Number) {
		currency = strings.ToUpper(currency)
		if currency == "" {
			currency = "CNY"
		}
		if currencyCode.MatchString(currency) && decimalAmount.MatchString(n.String()) {
			amounts = append(amounts, balanceAmount{currency, n.String()})
		}
	}
	switch dest {
	case deepSeekBalance:
		for _, item := range data.Infos {
			add(item.Currency, item.Total)
		}
	case minimaxBalance:
		if data.Base.Code == 0 {
			add(data.Currency, data.Available)
		}
	case glmBalance:
		if data.Success && data.Code == 200 {
			a := data.Data.AvailableBalance
			if a == "" {
				a = data.Data.Balance
			}
			add("CNY", a)
		}
	}
	return amounts
}
