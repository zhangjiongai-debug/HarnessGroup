package rpc

import (
	"strings"
	"testing"
)

func TestProviderBalances(t *testing.T) {
	for _, tc := range []struct{ base, dest, body, value string }{
		{"https://api.deepseek.com/v1", deepSeekBalance, `{"balance_infos":[{"currency":"USD","total_balance":"0.00"}]}`, "0.00"},
		{"https://api.minimax.cn", minimaxBalance, `{"available_amount":-3.21}`, "-3.21"},
		{"https://open.bigmodel.cn", glmBalance, `{"success":true,"code":200,"data":{"availableBalance":"13.70"}}`, "13.70"},
		{"https://api.minimaxi.com", minimaxBalance, `{"base_resp":{"status_code":4},"available_amount":1}`, ""},
		{"https://deepseek.com.evil.test", "", `{}`, ""}, {"https://evilbigmodel.cn", "", `{}`, ""}, {"http://deepseek.com", "", `{}`, ""},
	} {
		if got := balanceURL(tc.base); got != tc.dest {
			t.Error(tc.base, got)
		}
		got := parseBalance(tc.dest, strings.NewReader(tc.body))
		if tc.value == "" {
			if len(got) > 0 {
				t.Error(got)
			}
		} else if len(got) != 1 || got[0].Value != tc.value {
			t.Error(tc.base, got)
		}
	}
}
