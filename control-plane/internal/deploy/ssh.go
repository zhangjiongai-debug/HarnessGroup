package deploy

import (
	"bytes"
	"encoding/xml"
	"errors"
	"fmt"
	"io"
	"net"
	"net/url"
	"os"
	"path/filepath"
	"regexp"
	"runtime"
	"sort"
	"strings"
	"sync"
	"time"

	"github.com/pkg/sftp"
	v1 "github.com/zhangjiongai-debug/HarnessGroup/gen/go/harness/v1"
	"golang.org/x/crypto/ssh"
	"golang.org/x/crypto/ssh/knownhosts"
)

var (
	knownHostsMu       sync.Mutex
	safeWorkerIDRe     = regexp.MustCompile(`^[A-Za-z0-9._:-]{1,128}$`)
	safeLabelTokenRe   = regexp.MustCompile(`^[A-Za-z0-9._:/-]{1,128}$`)
)

// DeployWorkerOverSSH probes the remote macOS/Linux host, uploads the matching harnessd binary via SFTP,
// and installs a user-level launchd (macOS) or systemd (Linux) daemon pointing back to controlPublicURL.
func DeployWorkerOverSSH(
	host *v1.SshHostConfig,
	privateKeyPEM string,
	password string,
	workerBinDir string,
	controlPublicURL string,
) (detectedOS string, detectedArch string, logOutput string, err error) {
	var logBuf strings.Builder
	logf := func(format string, args ...any) {
		logBuf.WriteString(fmt.Sprintf(format+"\n", args...))
	}

	var auths []ssh.AuthMethod
	if strings.TrimSpace(privateKeyPEM) != "" {
		signer, err := ssh.ParsePrivateKey([]byte(privateKeyPEM))
		if err != nil {
			return "", "", logBuf.String(), fmt.Errorf("parse ssh private key: %w", err)
		}
		auths = append(auths, ssh.PublicKeys(signer))
	}
	if password != "" {
		auths = append(auths, ssh.Password(password))
	}
	if len(auths) == 0 {
		return "", "", logBuf.String(), fmt.Errorf("no ssh private key or password configured for host %s", host.Host)
	}

	if err := validateDeployInputs(host.Id, controlPublicURL, host.Labels); err != nil {
		return "", "", logBuf.String(), err
	}

	port := host.Port
	if port <= 0 {
		port = 22
	}
	addr := net.JoinHostPort(host.Host, fmt.Sprintf("%d", port))
	logf("Connecting to %s@%s ...", host.Username, addr)

	knownHostsPath, err := defaultKnownHostsPath()
	if err != nil {
		return "", "", logBuf.String(), fmt.Errorf("resolve known_hosts path: %w", err)
	}
	cfg := &ssh.ClientConfig{
		User:            host.Username,
		Auth:            auths,
		HostKeyCallback: tofuHostKeyCallback(knownHostsPath),
		Timeout:         15 * time.Second,
	}
	client, err := ssh.Dial("tcp", addr, cfg)
	if err != nil {
		return "", "", logBuf.String(), fmt.Errorf("ssh dial %s: %w", addr, err)
	}
	defer client.Close()

	out, err := runRemote(client, "uname -s -m && printf 'HOME=%s\n' \"$HOME\"")
	if err != nil {
		return "", "", logBuf.String(), fmt.Errorf("probe uname: %w (%s)", err, out)
	}
	lines := strings.Split(strings.TrimSpace(out), "\n")
	fields := strings.Fields(lines[0])
	if len(fields) < 2 {
		return "", "", logBuf.String(), fmt.Errorf("unexpected uname output: %s", out)
	}
	detectedOS = strings.ToLower(fields[0])
	rawArch := strings.ToLower(fields[1])
	switch rawArch {
	case "arm64", "aarch64":
		detectedArch = "arm64"
	case "x86_64", "amd64":
		detectedArch = "amd64"
	default:
		detectedArch = rawArch
	}
	remoteHome := ""
	for _, l := range lines[1:] {
		if strings.HasPrefix(l, "HOME=") {
			remoteHome = strings.TrimSpace(strings.TrimPrefix(l, "HOME="))
		}
	}
	logf("Detected remote platform: os=%s arch=%s home=%s", detectedOS, detectedArch, remoteHome)

	localBin, err := resolveWorkerBinary(workerBinDir, detectedOS, detectedArch)
	if err != nil {
		return detectedOS, detectedArch, logBuf.String(), err
	}
	logf("Resolved local harnessd binary: %s", localBin)

	sftpClient, err := sftp.NewClient(client)
	if err != nil {
		return detectedOS, detectedArch, logBuf.String(), fmt.Errorf("open sftp: %w", err)
	}
	defer sftpClient.Close()

	if remoteHome == "" {
		wd, _ := sftpClient.Getwd()
		remoteHome = wd
	}
	remoteBinDir := remoteHome + "/.harness/bin"
	if _, err := runRemote(client, fmt.Sprintf("mkdir -p %q %q", remoteBinDir, remoteHome+"/.harness/logs")); err != nil {
		return detectedOS, detectedArch, logBuf.String(), fmt.Errorf("mkdir remote ~/.harness: %w", err)
	}

	tmpRemote := remoteBinDir + "/harnessd.new"
	finalRemote := remoteBinDir + "/harnessd"
	if err := uploadFileSFTP(sftpClient, localBin, tmpRemote); err != nil {
		return detectedOS, detectedArch, logBuf.String(), fmt.Errorf("upload harnessd: %w", err)
	}
	if _, err := runRemote(client, fmt.Sprintf("chmod 0755 %q && mv -f %q %q", tmpRemote, tmpRemote, finalRemote)); err != nil {
		return detectedOS, detectedArch, logBuf.String(), fmt.Errorf("install harnessd binary: %w", err)
	}
	logf("Installed binary to %s", finalRemote)

	labelKeys := make([]string, 0, len(host.Labels))
	for k := range host.Labels {
		labelKeys = append(labelKeys, k)
	}
	sort.Strings(labelKeys)
	labelPairs := make([]string, 0, len(labelKeys))
	for _, k := range labelKeys {
		labelPairs = append(labelPairs, fmt.Sprintf("%s=%s", k, host.Labels[k]))
	}
	labelsArg := strings.Join(labelPairs, ",")
	maxConc := host.MaxConcurrency
	if maxConc <= 0 {
		maxConc = 4
	}
	workerID := host.Id

	if detectedOS == "darwin" {
		plistDir := remoteHome + "/Library/LaunchAgents"
		plistPath := plistDir + "/com.harnessgroup.worker.plist"
		plistXML := renderLaunchdPlist(finalRemote, controlPublicURL, workerID, labelsArg, maxConc, remoteHome+"/.harness/logs/worker.log")
		_, _ = runRemote(client, fmt.Sprintf("mkdir -p %q", plistDir))
		if err := writeBytesSFTP(sftpClient, []byte(plistXML), plistPath); err != nil {
			return detectedOS, detectedArch, logBuf.String(), fmt.Errorf("write launchd plist: %w", err)
		}
		cmd := fmt.Sprintf("launchctl unload %q 2>/dev/null || true; launchctl load -w %q", plistPath, plistPath)
		res, err := runRemote(client, cmd)
		if err != nil {
			return detectedOS, detectedArch, logBuf.String(), fmt.Errorf("launchctl load: %w (%s)", err, res)
		}
		logf("Started macOS LaunchAgent: %s", plistPath)
	} else {
		unitDir := remoteHome + "/.config/systemd/user"
		unitPath := unitDir + "/harnessd.service"
		unitText := renderSystemdUnit(finalRemote, controlPublicURL, workerID, labelsArg, maxConc)
		_, _ = runRemote(client, fmt.Sprintf("mkdir -p %q", unitDir))
		if err := writeBytesSFTP(sftpClient, []byte(unitText), unitPath); err != nil {
			return detectedOS, detectedArch, logBuf.String(), fmt.Errorf("write systemd unit: %w", err)
		}
		cmd := "systemctl --user daemon-reload && systemctl --user enable harnessd.service && systemctl --user restart harnessd.service"
		res, err := runRemote(client, cmd)
		if err != nil {
			return detectedOS, detectedArch, logBuf.String(), fmt.Errorf("systemctl restart: %w (%s)", err, res)
		}
		logf("Started Linux systemd --user service: %s", unitPath)
	}

	return detectedOS, detectedArch, logBuf.String(), nil
}

func resolveWorkerBinary(workerBinDir, targetOS, targetArch string) (string, error) {
	candidates := []string{
		filepath.Join(workerBinDir, fmt.Sprintf("harnessd-%s-%s", targetOS, targetArch)),
	}
	if runtime.GOOS == targetOS && runtime.GOARCH == targetArch {
		candidates = append(candidates,
			filepath.Join(workerBinDir, "harnessd"),
			"../bin/harnessd",
			"./bin/harnessd",
		)
	}
	for _, c := range candidates {
		if st, err := os.Stat(c); err == nil && !st.IsDir() {
			return c, nil
		}
	}
	return "", fmt.Errorf("worker binary not found for %s/%s in %s (expected harnessd-%s-%s)",
		targetOS, targetArch, workerBinDir, targetOS, targetArch)
}

func runRemote(client *ssh.Client, cmd string) (string, error) {
	sess, err := client.NewSession()
	if err != nil {
		return "", err
	}
	defer sess.Close()
	var buf bytes.Buffer
	sess.Stdout = &buf
	sess.Stderr = &buf
	err = sess.Run(cmd)
	return buf.String(), err
}

func uploadFileSFTP(c *sftp.Client, localPath, remotePath string) error {
	src, err := os.Open(localPath)
	if err != nil {
		return err
	}
	defer src.Close()
	dst, err := c.OpenFile(remotePath, os.O_CREATE|os.O_TRUNC|os.O_WRONLY)
	if err != nil {
		return err
	}
	defer dst.Close()
	_, err = io.Copy(dst, src)
	return err
}

func writeBytesSFTP(c *sftp.Client, content []byte, remotePath string) error {
	dst, err := c.OpenFile(remotePath, os.O_CREATE|os.O_TRUNC|os.O_WRONLY)
	if err != nil {
		return err
	}
	defer dst.Close()
	_, err = dst.Write(content)
	return err
}

func defaultKnownHostsPath() (string, error) {
	home, err := os.UserHomeDir()
	if err != nil {
		return "", err
	}
	return filepath.Join(home, ".harness", "known_hosts"), nil
}

// tofuHostKeyCallback verifies SSH host keys against knownHostsPath using Trust-On-First-Use:
// known hosts must match their recorded key (rejecting MITM key changes), while first-seen hosts
// are atomically recorded to knownHostsPath with 0600 permissions.
func tofuHostKeyCallback(knownHostsPath string) ssh.HostKeyCallback {
	return func(hostname string, remote net.Addr, key ssh.PublicKey) error {
		knownHostsMu.Lock()
		defer knownHostsMu.Unlock()

		if _, statErr := os.Stat(knownHostsPath); statErr == nil {
			cb, err := knownhosts.New(knownHostsPath)
			if err != nil {
				return fmt.Errorf("load ssh known_hosts: %w", err)
			}
			err = cb(hostname, remote, key)
			if err == nil {
				return nil
			}
			var keyErr *knownhosts.KeyError
			if !errors.As(err, &keyErr) {
				return err
			}
			if len(keyErr.Want) > 0 {
				return fmt.Errorf("ssh host key mismatch for %s (possible MITM): %w", hostname, err)
			}
		} else if !os.IsNotExist(statErr) {
			return fmt.Errorf("stat ssh known_hosts: %w", statErr)
		}

		if err := os.MkdirAll(filepath.Dir(knownHostsPath), 0o700); err != nil {
			return fmt.Errorf("create known_hosts dir: %w", err)
		}
		f, err := os.OpenFile(knownHostsPath, os.O_CREATE|os.O_WRONLY|os.O_APPEND, 0o600)
		if err != nil {
			return fmt.Errorf("open known_hosts for append: %w", err)
		}
		line := knownhosts.Line([]string{knownhosts.Normalize(hostname)}, key) + "\n"
		_, writeErr := f.WriteString(line)
		closeErr := f.Close()
		if writeErr != nil {
			return fmt.Errorf("write known_hosts: %w", writeErr)
		}
		return closeErr
	}
}

func validateDeployInputs(workerID, controlPublicURL string, labels map[string]string) error {
	if !safeWorkerIDRe.MatchString(workerID) {
		return fmt.Errorf("invalid worker_id %q: only alphanumeric and . _ : - are allowed", workerID)
	}
	if strings.ContainsAny(controlPublicURL, "\r\n\t \x00") {
		return fmt.Errorf("invalid control_public_url: contains whitespace or control characters")
	}
	u, err := url.Parse(controlPublicURL)
	if err != nil || (u.Scheme != "http" && u.Scheme != "https") || u.Host == "" {
		return fmt.Errorf("invalid control_public_url %q: must be an http/https URL", controlPublicURL)
	}
	for k, v := range labels {
		if !safeLabelTokenRe.MatchString(k) || !safeLabelTokenRe.MatchString(v) {
			return fmt.Errorf("invalid ssh host label %q=%q", k, v)
		}
	}
	return nil
}

func xmlEscape(s string) string {
	var buf bytes.Buffer
	_ = xml.EscapeText(&buf, []byte(s))
	return buf.String()
}

func systemdQuote(s string) string {
	var b strings.Builder
	b.WriteByte('"')
	for _, r := range s {
		switch r {
		case '\\', '"':
			b.WriteByte('\\')
			b.WriteRune(r)
		case '%':
			b.WriteString("%%")
		case '\r', '\n', '\x00':
			continue
		default:
			b.WriteRune(r)
		}
	}
	b.WriteByte('"')
	return b.String()
}

func renderLaunchdPlist(binPath, controlURL, workerID, labels string, maxConc int32, logPath string) string {
	return fmt.Sprintf(`<?xml version="1.0" encoding="UTF-8"?>
<!DOCTYPE plist PUBLIC "-//Apple//DTD PLIST 1.0//EN" "http://www.apple.com/DTDs/PropertyList-1.0.dtd">
<plist version="1.0">
<dict>
  <key>Label</key>
  <string>com.harnessgroup.worker</string>
  <key>ProgramArguments</key>
  <array>
    <string>%s</string>
    <string>worker</string>
    <string>--control-url</string>
    <string>%s</string>
    <string>--worker-id</string>
    <string>%s</string>
    <string>--labels</string>
    <string>%s</string>
    <string>--max-concurrency</string>
    <string>%d</string>
  </array>
  <key>KeepAlive</key>
  <true/>
  <key>RunAtLoad</key>
  <true/>
  <key>StandardOutPath</key>
  <string>%s</string>
  <key>StandardErrorPath</key>
  <string>%s</string>
</dict>
</plist>
`, xmlEscape(binPath), xmlEscape(controlURL), xmlEscape(workerID), xmlEscape(labels), maxConc, xmlEscape(logPath), xmlEscape(logPath))
}

func renderSystemdUnit(binPath, controlURL, workerID, labels string, maxConc int32) string {
	return fmt.Sprintf(`[Unit]
Description=HarnessGroup Stateless Rust Worker
After=network-online.target

[Service]
Type=simple
ExecStart=%s worker --control-url %s --worker-id %s --labels %s --max-concurrency %d
Restart=always
RestartSec=3

[Install]
WantedBy=default.target
`, systemdQuote(binPath), systemdQuote(controlURL), systemdQuote(workerID), systemdQuote(labels), maxConc)
}
