//go:build darwin && desktopintegration

package main

import (
	"net/http/httptest"
	"os"
	"os/exec"
	"testing"
)

// Reuse the two loopback controls and real Swift EndpointStore in the desktop
// integration suite. No user server settings or external providers are used.
func TestDirectoryDesktop(t *testing.T) {
	db, err := openDirectory(t.TempDir())
	if err != nil {
		t.Fatal(err)
	}
	defer db.Close()
	srv := httptest.NewServer(directoryHandler(db, "integration-test"))
	defer srv.Close()
	cmd := exec.Command("go", "test", "-count=1", "-tags", "desktopintegration", "./internal/rpc", "-run", "^TestDesktopIntegration$", "-v")
	cmd.Dir = "../control-plane"
	cmd.Env = append(os.Environ(), "HARNESS_TEST_DIRECTORY="+srv.URL)
	cmd.Stdout, cmd.Stderr = os.Stdout, os.Stderr
	if err := cmd.Run(); err != nil {
		t.Fatal(err)
	}
}
