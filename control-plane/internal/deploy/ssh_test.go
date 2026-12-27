package deploy

import (
	"crypto/ed25519"
	"crypto/rand"
	"net"
	"path/filepath"
	"strings"
	"testing"

	"golang.org/x/crypto/ssh"
)

func generateTestPubKey(t *testing.T) ssh.PublicKey {
	t.Helper()
	pub, _, err := ed25519.GenerateKey(rand.Reader)
	if err != nil {
		t.Fatal(err)
	}
	sshPub, err := ssh.NewPublicKey(pub)
	if err != nil {
		t.Fatal(err)
	}
	return sshPub
}

func TestTofuHostKeyCallback(t *testing.T) {
	khPath := filepath.Join(t.TempDir(), "known_hosts")
	cb := tofuHostKeyCallback(khPath)
	addr := &net.TCPAddr{IP: net.ParseIP("192.0.2.10"), Port: 22}

	key1 := generateTestPubKey(t)
	key2 := generateTestPubKey(t)

	// 1. First connection records host key (TOFU).
	if err := cb("worker.example.com:22", addr, key1); err != nil {
		t.Fatalf("first TOFU connection failed: %v", err)
	}

	// 2. Subsequent connection with same key succeeds.
	if err := cb("worker.example.com:22", addr, key1); err != nil {
		t.Fatalf("matching host key failed: %v", err)
	}

	// 3. Subsequent connection with different key is rejected (MITM protection).
	if err := cb("worker.example.com:22", addr, key2); err == nil {
		t.Fatalf("expected mismatch error for changed host key, got nil")
	}
}

func TestValidateDeployInputsAndEscaping(t *testing.T) {
	if err := validateDeployInputs("worker-1", "https://control.example.com", map[string]string{"env": "prod"}); err != nil {
		t.Fatalf("expected valid inputs, got %v", err)
	}
	if err := validateDeployInputs("worker;rm -rf /", "https://control.example.com", nil); err == nil {
		t.Fatalf("expected invalid worker_id error")
	}
	if err := validateDeployInputs("worker-1", "file:///etc/passwd", nil); err == nil {
		t.Fatalf("expected invalid control_public_url scheme error")
	}
	if err := validateDeployInputs("worker-1", "https://control.example.com\nExecStart=/bin/sh", nil); err == nil {
		t.Fatalf("expected invalid control_public_url newline error")
	}
	if err := validateDeployInputs("worker-1", "https://control.example.com", map[string]string{"a=b": "c"}); err == nil {
		t.Fatalf("expected invalid label key error")
	}

	plist := renderLaunchdPlist("/bin/harnessd", "https://c.example?a=1&b=2", "w<1>", "k=v", 4, "/tmp/a&b.log")
	if strings.Contains(plist, "<1>") || !strings.Contains(plist, "w&lt;1&gt;") || !strings.Contains(plist, "a=1&amp;b=2") {
		t.Fatalf("plist XML escaping failed: %s", plist)
	}

	unit := renderSystemdUnit("/bin/harnessd", "https://c.example/%s", "w1", `a="b"`, 4)
	if !strings.Contains(unit, `"https://c.example/%%s"`) || !strings.Contains(unit, `"a=\"b\""`) {
		t.Fatalf("systemd ExecStart escaping failed: %s", unit)
	}
}
