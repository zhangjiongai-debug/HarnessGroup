package rpc

import (
	"context"
	"encoding/json"
	"io"
	"net/http"
	"net/url"
	"regexp"
	"strings"
	"time"

	v1 "github.com/zhangjiongai-debug/HarnessGroup/gen/go/harness/v1"
)

const (
	balancePath     = "/api/v1/provider-balance"
	deepSeekBalance = "https://api.deepseek.com/user/balance"
	minimaxBalance  = "https://api.minimaxi.com/account/query_balance"
	glmBalance      = "https://www.bigmodel.cn/api/biz/account/query-customer-account-report"
)

// Only use fixed vendor destinations, never a client-supplied URL.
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

func (s *CatalogService) providerBalance(w http.ResponseWriter, r *http.Request) {
	w.Header().Set("Cache-Control", "no-store")
	var in struct {
		ProfileID string `json:"profileId"`
	}
	if r.Method != http.MethodPost || json.NewDecoder(http.MaxBytesReader(w, r.Body, 4096)).Decode(&in) != nil || in.ProfileID == "" {
		w.WriteHeader(400)
		return
	}
	ctx, cancel := context.WithTimeout(r.Context(), 10*time.Second)
	defer cancel()
	stored, err := s.getModelProfileWithSync(ctx, in.ProfileID)
	if err != nil || stored.Profile.Kind == v1.ProviderKind_PROVIDER_KIND_CHATGPT {
		w.WriteHeader(404)
		return
	}
	dest := balanceURL(stored.Profile.BaseUrl)
	if dest == "" {
		w.WriteHeader(404)
		return
	}
	if dest == qwenBalance || dest == xaiBilling {
		if stored.EncryptedBilling == "" {
			w.WriteHeader(http.StatusPreconditionRequired)
			return
		}
		raw, err := s.vault.Decrypt(stored.EncryptedBilling)
		var keys billingKeys
		if err != nil || json.Unmarshal([]byte(raw), &keys) != nil || !keys.valid(dest) {
			w.WriteHeader(502)
			return
		}
		amount, ok := queryBilling(ctx, s.providerClient, keys)
		if !ok {
			w.WriteHeader(502)
			return
		}
		w.Header().Set("Content-Type", "application/json")
		_ = json.NewEncoder(w).Encode([]balanceAmount{amount})
		return
	}
	key, err := s.vault.Decrypt(stored.EncryptedApiKey)
	if err != nil || strings.TrimSpace(key) == "" {
		w.WriteHeader(400)
		return
	}
	req, err := http.NewRequestWithContext(ctx, http.MethodGet, dest, nil)
	if err != nil {
		w.WriteHeader(500)
		return
	}
	req.Header.Set("Authorization", "Bearer "+strings.TrimSpace(key))
	req.Header.Set("Content-Type", "application/json")
	res, err := s.providerClient.Do(req)
	if err != nil {
		w.WriteHeader(502)
		return
	}
	defer res.Body.Close()
	if res.StatusCode != 200 {
		w.WriteHeader(502)
		return
	}
	amounts := parseBalance(dest, io.LimitReader(res.Body, 128<<10))
	if len(amounts) == 0 {
		w.WriteHeader(502)
		return
	}
	w.Header().Set("Content-Type", "application/json")
	_ = json.NewEncoder(w).Encode(amounts)
}

type balanceAmount struct {
	Currency string `json:"currency"`
	Value    string `json:"value"`
}

var decimalAmount = regexp.MustCompile(`^-?[0-9]{1,20}(\.[0-9]{1,18})?$`)
var currencyCode = regexp.MustCompile(`^[A-Z]{3}$`)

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
