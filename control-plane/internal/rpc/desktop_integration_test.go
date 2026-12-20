//go:build darwin && desktopintegration

package rpc

import (
	"context"
	"io"
	"net/http"
	"net/http/httptest"
	"os/exec"
	"path/filepath"
	"runtime"
	"strings"
	"testing"
	"time"

	"github.com/zhangjiongai-debug/HarnessGroup/control-plane/internal/store"
)

// Exercise the actual Swift client, including EndpointStore, without opening a
// window, prompting for system permissions or calling a real provider.
func TestDesktopIntegration(t *testing.T) {
	ctx, cancel := context.WithTimeout(context.Background(), 4*time.Minute)
	defer cancel()
	root, err := filepath.Abs("../../..")
	if err != nil {
		t.Fatal(err)
	}
	tmp := t.TempDir()
	binary := filepath.Join(tmp, "DesktopIntegration")
	arch := map[string]string{"arm64": "arm64", "amd64": "x86_64"}[runtime.GOARCH]
	args := []string{"swiftc", "-parse-as-library", "-swift-version", "5", "-j", "5", "-target", arch + "-apple-macos14.0", "-module-cache-path", filepath.Join(tmp, "cache"), "-o", binary}
	// Match the client build script when CommandLineTools is selected.
	plugins := filepath.Join("Platforms", "MacOSX.platform", "Developer", "usr", "lib", "swift", "host", "plugins")
	selected, _ := exec.CommandContext(ctx, "xcode-select", "-p").Output()
	for _, dev := range []string{strings.TrimSpace(string(selected)), "/Applications/Xcode.app/Contents/Developer"} {
		path := filepath.Join(dev, plugins)
		if matches, _ := filepath.Glob(filepath.Join(path, "*SwiftUIMacros*")); len(matches) > 0 {
			args = append(args, "-plugin-path", path)
			break
		}
	}
	sources, err := filepath.Glob(filepath.Join(root, "clients", "apple", "Sources", "*", "*.swift"))
	if err != nil {
		t.Fatal(err)
	}
	for _, path := range sources {
		if filepath.Base(path) != "HarnessGroupApp.swift" {
			args = append(args, path)
		}
	}
	args = append(args, filepath.Join(root, "scripts", "e2e_u01_u03.swift"))
	if out, err := exec.CommandContext(ctx, "xcrun", args...).CombinedOutput(); err != nil {
		t.Fatalf("swiftc: %s %v", out, err)
	}

	var urls []string
	cancelled := make(chan struct{}, 1)
	fallback := make(chan struct{}, 1)
	for i := 0; i < 2; i++ {
		dir := t.TempDir()
		st, err := store.OpenSQLite(filepath.Join(dir, "test.db"))
		if err != nil {
			t.Fatal(err)
		}
		defer st.Close()
		server, err := BuildControlServer(ctx, ServerConfig{DataDir: dir}, st)
		if err != nil {
			t.Fatal(err)
		}
		vendor := NewCatalogService(st, server.Vault, server.Hub, nil)
		vendor.providerClient.Transport = vendorStub(func(r *http.Request) (int, string) {
			switch r.URL.Host {
			case "business.aliyuncs.com":
				return 200, `{"Success":true,"Code":"200","Data":{"AvailableAmount":"0.00"}}`
			case "management-api.x.ai":
				return 200, `{"coreInvoice":{"prepaidCredits":{"val":"-1000"},"prepaidCreditsUsed":{"val":"-582"}}}`
			case "dashscope.aliyuncs.com":
				body, _ := io.ReadAll(r.Body)
				if strings.Contains(string(body), "cancel-request") {
					select {
					case <-r.Context().Done():
						cancelled <- struct{}{}
					case <-time.After(4 * time.Second):
						t.Error("client did not cancel request")
					}
					return 499, ""
				}
				if strings.Contains(string(body), "input_text") {
					fallback <- struct{}{}
					return 400, `{"code":"BadContext"}`
				}
				return 200, `{"output":{"sentence":{"text":"请运行 Go tests"}}}`
			}
			t.Error("unexpected provider")
			return 500, ""
		})
		mux := http.NewServeMux()
		mux.HandleFunc(balancePath, vendor.providerBalance)
		mux.HandleFunc(voicePath, vendor.transcribe)
		mux.Handle("/", server.Handler)
		srv := httptest.NewServer(mux)
		defer srv.Close()
		urls = append(urls, srv.URL)
	}
	out, err := exec.CommandContext(ctx, binary, urls...).CombinedOutput()
	if err != nil {
		t.Fatalf("client: %v %s", err, out)
	}
	t.Log(string(out))
	if len(fallback) != 1 {
		t.Fatal("context fallback was not exercised")
	}
	select {
	case <-cancelled:
	case <-time.After(5 * time.Second):
		t.Fatal("vendor request not cancelled")
	}
}
