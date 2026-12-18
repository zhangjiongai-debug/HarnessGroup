package crypto

import (
	"crypto/aes"
	"crypto/cipher"
	"crypto/rand"
	"crypto/sha256"
	"encoding/base64"
	"encoding/hex"
	"errors"
	"fmt"
	"io"
	"os"
	"path/filepath"
	"strings"
)

// Vault provides AES-256-GCM encryption at rest for API keys, Git tokens, SSH keys, and kubeconfigs.
// Plaintext secrets exist in memory ONLY during dispatch, provider metadata lookups and SSH/K8s operations.
type Vault struct {
	aead cipher.AEAD
}

// LoadOrInitVault loads the 32-byte master key from HARNESS_MASTER_KEY (if set)
// or loads/generates a 0600 key file at <dataDir>/master.key.
func LoadOrInitVault(dataDir string) (*Vault, error) {
	var rawKey []byte
	if envKey := strings.TrimSpace(os.Getenv("HARNESS_MASTER_KEY")); envKey != "" {
		rawKey = parseKeyMaterial(envKey)
	} else {
		if err := os.MkdirAll(dataDir, 0o700); err != nil {
			return nil, fmt.Errorf("create data dir: %w", err)
		}
		keyPath := filepath.Join(dataDir, "master.key")
		data, err := os.ReadFile(keyPath)
		if err != nil {
			if !errors.Is(err, os.ErrNotExist) {
				return nil, fmt.Errorf("read master key: %w", err)
			}
			buf := make([]byte, 32)
			if _, err := io.ReadFull(rand.Reader, buf); err != nil {
				return nil, fmt.Errorf("generate master key: %w", err)
			}
			encoded := hex.EncodeToString(buf)
			if err := os.WriteFile(keyPath, []byte(encoded+"\n"), 0o600); err != nil {
				return nil, fmt.Errorf("write master key: %w", err)
			}
			rawKey = buf
		} else {
			rawKey = parseKeyMaterial(strings.TrimSpace(string(data)))
		}
	}

	block, err := aes.NewCipher(rawKey)
	if err != nil {
		return nil, fmt.Errorf("init aes cipher: %w", err)
	}
	aead, err := cipher.NewGCM(block)
	if err != nil {
		return nil, fmt.Errorf("init aes-gcm: %w", err)
	}
	return &Vault{aead: aead}, nil
}

func parseKeyMaterial(s string) []byte {
	if b, err := hex.DecodeString(s); err == nil && len(b) == 32 {
		return b
	}
	if b, err := base64.StdEncoding.DecodeString(s); err == nil && len(b) == 32 {
		return b
	}
	sum := sha256.Sum256([]byte(s))
	return sum[:]
}

// Encrypt encrypts plaintext into base64(nonce || ciphertext). Empty string returns empty string.
func (v *Vault) Encrypt(plaintext string) (string, error) {
	if plaintext == "" {
		return "", nil
	}
	nonce := make([]byte, v.aead.NonceSize())
	if _, err := io.ReadFull(rand.Reader, nonce); err != nil {
		return "", fmt.Errorf("generate nonce: %w", err)
	}
	sealed := v.aead.Seal(nonce, nonce, []byte(plaintext), nil)
	return base64.StdEncoding.EncodeToString(sealed), nil
}

// Decrypt decrypts base64(nonce || ciphertext). Empty string returns empty string.
func (v *Vault) Decrypt(encoded string) (string, error) {
	if encoded == "" {
		return "", nil
	}
	raw, err := base64.StdEncoding.DecodeString(encoded)
	if err != nil {
		return "", fmt.Errorf("decode base64 secret: %w", err)
	}
	ns := v.aead.NonceSize()
	if len(raw) < ns {
		return "", errors.New("ciphertext shorter than nonce")
	}
	plain, err := v.aead.Open(nil, raw[:ns], raw[ns:], nil)
	if err != nil {
		return "", fmt.Errorf("decrypt secret: %w", err)
	}
	return string(plain), nil
}

// MaskSecret formats a secret for safe UI display (e.g. "sk-••••abcd").
func MaskSecret(secret string) string {
	s := strings.TrimSpace(secret)
	if s == "" {
		return ""
	}
	if len(s) <= 6 {
		return "••••••"
	}
	prefix := s[:3]
	suffix := s[len(s)-4:]
	return prefix + "••••" + suffix
}
