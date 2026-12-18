package deploy

import (
	"crypto/sha256"
	"encoding/hex"
	"fmt"
	"strings"
)

// SynthesizeWorkerDockerfile appends the zero-intrusion harnessd runtime layer to any user Dockerfile
// and computes a deterministic content hash for BuildKit image caching.
func SynthesizeWorkerDockerfile(userDockerfile string, runtimeBaseImage string) (synthesized string, hash string, tag string) {
	if strings.TrimSpace(runtimeBaseImage) == "" {
		runtimeBaseImage = "ghcr.io/zhangjiongai-debug/harnessd-runtime:v1.0.0"
	}
	trimmed := strings.TrimRight(userDockerfile, "\r\n")
	injected := fmt.Sprintf(
		"%s\n\n# --- Injected by HarnessGroup Control Plane ---\nCOPY --from=%s /harnessd /usr/local/bin/harnessd\nENTRYPOINT [\"/usr/local/bin/harnessd\", \"worker\", \"--oneshot\"]\n",
		trimmed,
		runtimeBaseImage,
	)
	sum := sha256.Sum256([]byte(injected))
	fullHash := hex.EncodeToString(sum[:])
	shortTag := "env-" + fullHash[:16]
	return injected, fullHash, shortTag
}
