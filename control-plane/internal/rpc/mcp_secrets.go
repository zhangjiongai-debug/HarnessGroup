package rpc

import (
	"encoding/json"
	"errors"
	"fmt"
	"net/url"
	"sort"
	"strings"

	"github.com/zhangjiongai-debug/HarnessGroup/control-plane/internal/crypto"
	"github.com/zhangjiongai-debug/HarnessGroup/control-plane/internal/store"
	v1 "github.com/zhangjiongai-debug/HarnessGroup/gen/go/harness/v1"
	"google.golang.org/protobuf/proto"
)

type mcpSecretsPayload struct {
	Env     map[string]string `json:"env,omitempty"`
	Headers map[string]string `json:"headers,omitempty"`
}

// normalizeMcpPrefix mirrors Rust `sanitize_mcp_ident` and Swift `MCPNames.normalize`.
func normalizeMcpPrefix(raw string) string {
	trimmed := strings.TrimSpace(raw)
	var b strings.Builder
	b.Grow(len(trimmed))
	for _, r := range trimmed {
		if (r >= 'a' && r <= 'z') || (r >= 'A' && r <= 'Z') || (r >= '0' && r <= '9') || r == '_' || r == '-' {
			b.WriteRune(r)
		} else {
			b.WriteByte('_')
		}
	}
	return b.String()
}

func isSensitiveMcpKey(key string) bool {
	lower := strings.ToLower(strings.TrimSpace(key))
	if lower == "" {
		return false
	}
	markers := []string{
		"token",
		"secret",
		"key",
		"password",
		"passwd",
		"pwd",
		"auth",
		"cookie",
		"credential",
		"private",
		"bearer",
		"session",
		"signature",
		"cert",
	}
	for _, m := range markers {
		if strings.Contains(lower, m) {
			return true
		}
	}
	return false
}

func httpOrigin(rawURL string) (string, error) {
	u, err := url.Parse(strings.TrimSpace(rawURL))
	if err != nil {
		return "", fmt.Errorf("无效的服务 URL：%w", err)
	}
	scheme := strings.ToLower(u.Scheme)
	if (scheme != "http" && scheme != "https") || u.Host == "" {
		return "", errors.New("HTTP MCP 服务 URL 必须以 http:// 或 https:// 开头且包含主机名")
	}
	return scheme + "://" + strings.ToLower(u.Host), nil
}

func decodeStoredMcpSecrets(vault *crypto.Vault, stored *store.StoredMcpServer) (*mcpSecretsPayload, error) {
	payload := &mcpSecretsPayload{}
	if stored == nil {
		return payload, nil
	}
	if stored.EncryptedSecrets != "" {
		plain, err := vault.Decrypt(stored.EncryptedSecrets)
		if err != nil {
			return nil, fmt.Errorf("decrypt mcp secrets: %w", err)
		}
		if plain != "" {
			if err := json.Unmarshal([]byte(plain), payload); err != nil {
				return nil, fmt.Errorf("unmarshal mcp secrets: %w", err)
			}
		}
	}
	// Migrate legacy plaintext records stored before K08 encrypted_secrets existed.
	if stored.Spec != nil {
		if st := stored.Spec.GetStdio(); st != nil && len(payload.Env) == 0 && len(st.Env) > 0 {
			payload.Env = make(map[string]string, len(st.Env))
			for k, v := range st.Env {
				payload.Env[k] = v
			}
		}
		if ht := stored.Spec.GetHttp(); ht != nil && len(payload.Headers) == 0 && len(ht.Headers) > 0 {
			payload.Headers = make(map[string]string, len(ht.Headers))
			for k, v := range ht.Headers {
				payload.Headers[k] = v
			}
		}
	}
	return payload, nil
}

func validateMcpSpecAndCollision(incoming *v1.McpServerSpec, existing []*store.StoredMcpServer) error {
	name := strings.TrimSpace(incoming.Name)
	if name == "" {
		return errors.New("MCP 服务名称不能为空")
	}
	prefix := normalizeMcpPrefix(name)
	if prefix == "" || strings.Trim(prefix, "_") == "" {
		return fmt.Errorf("MCP 服务名称 %q 规范化后不包含有效前缀字符", name)
	}
	canonicalPrefix := strings.ToLower(prefix)
	for _, item := range existing {
		if item == nil || item.Spec == nil || item.Spec.Id == incoming.Id {
			continue
		}
		otherName := strings.TrimSpace(item.Spec.Name)
		otherPrefix := normalizeMcpPrefix(otherName)
		if strings.EqualFold(otherName, name) {
			return fmt.Errorf("MCP 服务名称 %q 与现有服务 %q 冲突，禁止静默覆盖", name, otherName)
		}
		if strings.ToLower(otherPrefix) == canonicalPrefix {
			return fmt.Errorf("MCP 服务名称 %q 规范化工具前缀 mcp__%s__ 与现有服务 %q（mcp__%s__）冲突，禁止静默覆盖", name, prefix, otherName, otherPrefix)
		}
	}
	switch t := incoming.Transport.(type) {
	case *v1.McpServerSpec_Stdio:
		if t.Stdio == nil || strings.TrimSpace(t.Stdio.Command) == "" {
			return errors.New("stdio MCP 服务必须填写命令")
		}
		for k := range t.Stdio.Env {
			if strings.TrimSpace(k) == "" || strings.Contains(k, "=") {
				return fmt.Errorf("无效的环境变量名 %q", k)
			}
		}
	case *v1.McpServerSpec_Http:
		if t.Http == nil {
			return errors.New("HTTP MCP 服务配置为空")
		}
		if _, err := httpOrigin(t.Http.Url); err != nil {
			return err
		}
		for k := range t.Http.Headers {
			if strings.TrimSpace(k) == "" || strings.ContainsAny(k, ":\r\n") {
				return fmt.Errorf("无效的 HTTP 请求头名称 %q", k)
			}
		}
	default:
		return errors.New("MCP 服务必须选择 stdio 或 HTTP 传输方式")
	}
	return nil
}

// prepareMcpForStorage encrypts env/headers into the vault, strips plaintext secrets from
// the stored proto JSON, preserves unchanged secrets requested by the client, and guards
// against credential reuse when an HTTP MCP URL origin changes.
func prepareMcpForStorage(
	vault *crypto.Vault,
	existing *store.StoredMcpServer,
	incoming *v1.McpServerSpec,
	preserveKeys []string,
) (*v1.McpServerSpec, string, error) {
	prevSecrets, err := decodeStoredMcpSecrets(vault, existing)
	if err != nil {
		return nil, "", err
	}
	preserveSet := toSet(preserveKeys)
	sanitized := proto.Clone(incoming).(*v1.McpServerSpec)
	sanitized.Name = strings.TrimSpace(sanitized.Name)

	newSecrets := &mcpSecretsPayload{}

	switch t := sanitized.Transport.(type) {
	case *v1.McpServerSpec_Stdio:
		t.Stdio.Command = strings.TrimSpace(t.Stdio.Command)
		secretKeys := make(map[string]struct{})
		for _, k := range t.Stdio.SecretEnvKeys {
			if tk := strings.TrimSpace(k); tk != "" {
				secretKeys[tk] = struct{}{}
			}
		}
		if existing != nil && existing.Spec.GetStdio() != nil {
			for _, k := range existing.Spec.GetStdio().SecretEnvKeys {
				if _, kept := preserveSet[k]; kept {
					secretKeys[k] = struct{}{}
				}
			}
		}
		realEnv := make(map[string]string)
		maskedEnv := make(map[string]string)
		for rawK, val := range t.Stdio.Env {
			k := strings.TrimSpace(rawK)
			if k == "" {
				continue
			}
			isSecret := isSensitiveMcpKey(k)
			if _, ok := secretKeys[k]; ok {
				isSecret = true
			}
			actual := val
			if oldVal, hasOld := prevSecrets.Env[k]; hasOld {
				if _, keep := preserveSet[k]; keep && val == "" {
					actual = oldVal
				} else if isSecret && val == crypto.MaskSecret(oldVal) {
					actual = oldVal
				}
			}
			realEnv[k] = actual
			if isSecret {
				secretKeys[k] = struct{}{}
				maskedEnv[k] = crypto.MaskSecret(actual)
			} else {
				maskedEnv[k] = actual
			}
		}
		for k := range preserveSet {
			if _, already := realEnv[k]; already {
				continue
			}
			if oldVal, hasOld := prevSecrets.Env[k]; hasOld {
				realEnv[k] = oldVal
				if isSensitiveMcpKey(k) {
					secretKeys[k] = struct{}{}
				}
				if _, isSec := secretKeys[k]; isSec {
					maskedEnv[k] = crypto.MaskSecret(oldVal)
				} else {
					maskedEnv[k] = oldVal
				}
			}
		}
		var sortedSecretKeys []string
		for k := range secretKeys {
			if _, exists := realEnv[k]; exists {
				sortedSecretKeys = append(sortedSecretKeys, k)
			}
		}
		sort.Strings(sortedSecretKeys)
		t.Stdio.Env = maskedEnv
		t.Stdio.SecretEnvKeys = sortedSecretKeys
		if len(realEnv) > 0 {
			newSecrets.Env = realEnv
		}

	case *v1.McpServerSpec_Http:
		t.Http.Url = strings.TrimSpace(t.Http.Url)
		originChanged := false
		if existing != nil && existing.Spec.GetHttp() != nil {
			oldOrigin, err1 := httpOrigin(existing.Spec.GetHttp().Url)
			newOrigin, err2 := httpOrigin(t.Http.Url)
			if err1 == nil && err2 == nil && oldOrigin != newOrigin {
				originChanged = true
			}
		}
		secretKeys := make(map[string]struct{})
		for _, k := range t.Http.SecretHeaderKeys {
			if tk := strings.TrimSpace(k); tk != "" {
				secretKeys[tk] = struct{}{}
			}
		}
		if existing != nil && existing.Spec.GetHttp() != nil {
			for _, k := range existing.Spec.GetHttp().SecretHeaderKeys {
				if _, kept := preserveSet[k]; kept {
					secretKeys[k] = struct{}{}
				}
			}
		}
		realHeaders := make(map[string]string)
		maskedHeaders := make(map[string]string)
		for rawK, val := range t.Http.Headers {
			k := strings.TrimSpace(rawK)
			if k == "" {
				continue
			}
			isSecret := isSensitiveMcpKey(k)
			if _, ok := secretKeys[k]; ok {
				isSecret = true
			}
			actual := val
			if oldVal, hasOld := prevSecrets.Headers[k]; hasOld {
				reusing := false
				if _, keep := preserveSet[k]; keep && val == "" {
					reusing = true
				} else if isSecret && val == crypto.MaskSecret(oldVal) {
					reusing = true
				}
				if reusing {
					if originChanged {
						return nil, "", fmt.Errorf("修改 HTTP MCP 地址后不能直接复用已保存的敏感请求头 %q，请重新填写", k)
					}
					actual = oldVal
				}
			}
			realHeaders[k] = actual
			if isSecret {
				secretKeys[k] = struct{}{}
				maskedHeaders[k] = crypto.MaskSecret(actual)
			} else {
				maskedHeaders[k] = actual
			}
		}
		for k := range preserveSet {
			if _, already := realHeaders[k]; already {
				continue
			}
			if oldVal, hasOld := prevSecrets.Headers[k]; hasOld {
				if originChanged {
					return nil, "", fmt.Errorf("修改 HTTP MCP 地址后不能直接复用已保存的敏感请求头 %q，请重新填写", k)
				}
				realHeaders[k] = oldVal
				if isSensitiveMcpKey(k) {
					secretKeys[k] = struct{}{}
				}
				if _, isSec := secretKeys[k]; isSec {
					maskedHeaders[k] = crypto.MaskSecret(oldVal)
				} else {
					maskedHeaders[k] = oldVal
				}
			}
		}
		var sortedSecretKeys []string
		for k := range secretKeys {
			if _, exists := realHeaders[k]; exists {
				sortedSecretKeys = append(sortedSecretKeys, k)
			}
		}
		sort.Strings(sortedSecretKeys)
		t.Http.Headers = maskedHeaders
		t.Http.SecretHeaderKeys = sortedSecretKeys
		if len(realHeaders) > 0 {
			newSecrets.Headers = realHeaders
		}
	}

	var encSecrets string
	if len(newSecrets.Env) > 0 || len(newSecrets.Headers) > 0 {
		blob, err := json.Marshal(newSecrets)
		if err != nil {
			return nil, "", err
		}
		encSecrets, err = vault.Encrypt(string(blob))
		if err != nil {
			return nil, "", err
		}
	}
	return sanitized, encSecrets, nil
}

// maskMcpForCatalog ensures catalog responses never return plaintext secret env/header values.
func maskMcpForCatalog(vault *crypto.Vault, stored *store.StoredMcpServer) (*v1.McpServerSpec, error) {
	if stored == nil || stored.Spec == nil {
		return nil, nil
	}
	out := proto.Clone(stored.Spec).(*v1.McpServerSpec)
	secrets, err := decodeStoredMcpSecrets(vault, stored)
	if err != nil {
		return nil, err
	}
	switch t := out.Transport.(type) {
	case *v1.McpServerSpec_Stdio:
		secSet := toSet(t.Stdio.SecretEnvKeys)
		masked := make(map[string]string, len(secrets.Env))
		for k, v := range secrets.Env {
			if _, ok := secSet[k]; ok || isSensitiveMcpKey(k) {
				secSet[k] = struct{}{}
				masked[k] = crypto.MaskSecret(v)
			} else {
				masked[k] = v
			}
		}
		if len(masked) > 0 {
			t.Stdio.Env = masked
		}
		t.Stdio.SecretEnvKeys = sortedKeys(secSet)
	case *v1.McpServerSpec_Http:
		secSet := toSet(t.Http.SecretHeaderKeys)
		masked := make(map[string]string, len(secrets.Headers))
		for k, v := range secrets.Headers {
			if _, ok := secSet[k]; ok || isSensitiveMcpKey(k) {
				secSet[k] = struct{}{}
				masked[k] = crypto.MaskSecret(v)
			} else {
				masked[k] = v
			}
		}
		if len(masked) > 0 {
			t.Http.Headers = masked
		}
		t.Http.SecretHeaderKeys = sortedKeys(secSet)
	}
	return out, nil
}

// decryptMcpForDispatch populates plaintext env/headers in memory ONLY for TaskDispatchBundle.
func decryptMcpForDispatch(vault *crypto.Vault, stored *store.StoredMcpServer) (*v1.McpServerSpec, error) {
	if stored == nil || stored.Spec == nil {
		return nil, nil
	}
	out := proto.Clone(stored.Spec).(*v1.McpServerSpec)
	secrets, err := decodeStoredMcpSecrets(vault, stored)
	if err != nil {
		return nil, err
	}
	switch t := out.Transport.(type) {
	case *v1.McpServerSpec_Stdio:
		if len(secrets.Env) > 0 {
			t.Stdio.Env = secrets.Env
		}
	case *v1.McpServerSpec_Http:
		if len(secrets.Headers) > 0 {
			t.Http.Headers = secrets.Headers
		}
	}
	return out, nil
}

func sortedKeys(set map[string]struct{}) []string {
	if len(set) == 0 {
		return nil
	}
	keys := make([]string, 0, len(set))
	for k := range set {
		keys = append(keys, k)
	}
	sort.Strings(keys)
	return keys
}
