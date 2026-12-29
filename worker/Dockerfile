# syntax=docker/dockerfile:1.7

# Single-stage Dockerfile for HarnessGroup Stateless Rust Worker (`harnessd`).
# Instead of compiling from source, it downloads the `harnessd` Linux binary that the
# "Release Worker" GitHub Actions workflow already published, verifies its sha256 and
# packages it. Designed for Northflank / container CI/CD with repository root (`.`) as
# build context (no source files from the context are needed):
#   docker build -f worker/Dockerfile -t harnessd:latest .
#
# Version selection (build argument HARNESS_WORKER_VERSION):
#   latest (default)  newest published Worker release, read from the rolling
#                     latest-channels manifest (HarnessGroup-worker-latest.json).
#                     The release workflow updates that manifest and then moves the
#                     `release-worker` branch to the released commit, so a build of
#                     `release-worker` gets the Worker version released from that commit.
#   0.1.94            pin an exact published version (the "worker-v" prefix is optional).
#   docker build -f worker/Dockerfile --build-arg HARNESS_WORKER_VERSION=0.1.94 .
# The repository is public, so no token is required.
#
# Base image: debian:trixie-slim. The released Linux binaries are built on GitHub's
# ubuntu-latest runners and require GLIBC_2.39, which debian:bookworm (glibc 2.36)
# does not provide.
#
# Configure runtime connection via environment variables in your deployment platform
# (never hardcode control-plane URLs or tokens in this file):
#   HARNESS_CONTROL_URL        (required, e.g. https://your-control-plane.example.com)
#   HARNESS_WORKER_AUTH_TOKEN  (required if control plane enforces worker auth)
#   HARNESS_WORKER_ID          (optional, stable worker ID)
#   HARNESS_WORKER_LABELS      (optional, e.g. region=us,env=prod)
#   HARNESS_MAX_CONCURRENCY    (optional, default 4)
#   HARNESS_QUIC_DISABLE       (optional, set true in pure relay container environments)

FROM debian:trixie-slim

ARG HARNESS_WORKER_VERSION=latest
# Set automatically by BuildKit (amd64 / arm64); defaults to amd64 on legacy builders.
ARG TARGETARCH

RUN apt-get update && apt-get install -y --no-install-recommends \
    bash \
    ca-certificates \
    chromium \
    curl \
    fonts-wqy-zenhei \
    git \
    openssh-client \
    tini \
    && rm -rf /var/lib/apt/lists/*

RUN useradd -m -u 1000 -s /bin/bash harness \
    && mkdir -p /workspace /home/harness/.harness \
    && chown -R harness:harness /workspace /home/harness

RUN set -eu; \
    repo="https://github.com/zhangjiongai-debug/HarnessGroup"; \
    case "${TARGETARCH:-amd64}" in \
      amd64) platform="linux-amd64" ;; \
      arm64) platform="linux-arm64" ;; \
      *) echo "Unsupported TARGETARCH '${TARGETARCH}' (expected amd64 or arm64)" >&2; exit 1 ;; \
    esac; \
    version="${HARNESS_WORKER_VERSION:-latest}"; \
    if [ "${version}" = "latest" ]; then \
      manifest="$(curl -fsSL --retry 3 "${repo}/releases/download/latest-channels/HarnessGroup-worker-latest.json")"; \
      version="$(printf '%s\n' "${manifest}" | sed -n 's/.*"tag_name"[[:space:]]*:[[:space:]]*"worker-v\([^"]*\)".*/\1/p' | head -n 1)"; \
    fi; \
    version="${version#worker-v}"; \
    if ! printf '%s' "${version}" | grep -Eq '^[0-9]+\.[0-9]+\.[0-9]+$'; then \
      echo "Could not determine a valid Worker version (got '${version}')" >&2; exit 1; \
    fi; \
    archive="HarnessGroup-worker-${platform}.tar.gz"; \
    base="${repo}/releases/download/worker-v${version}"; \
    echo "Downloading ${archive} from Worker release worker-v${version}"; \
    mkdir -p /tmp/harnessd-download; \
    cd /tmp/harnessd-download; \
    curl -fsSL --retry 3 -o "${archive}" "${base}/${archive}"; \
    curl -fsSL --retry 3 -o "${archive}.sha256" "${base}/${archive}.sha256"; \
    expected="$(awk 'NR == 1 { print $1 }' "${archive}.sha256")"; \
    actual="$(sha256sum "${archive}" | awk '{ print $1 }')"; \
    if [ -z "${expected}" ] || [ "${expected}" != "${actual}" ]; then \
      echo "sha256 mismatch for ${archive}: expected '${expected}', got '${actual}'" >&2; exit 1; \
    fi; \
    echo "sha256 verified: ${actual}"; \
    tar -xzf "${archive}" -C /usr/local/bin harnessd; \
    chmod 0755 /usr/local/bin/harnessd; \
    cd /; \
    rm -rf /tmp/harnessd-download; \
    test -x /usr/local/bin/harnessd

USER harness
WORKDIR /workspace

ENV HOME=/home/harness \
    SHELL=/bin/bash \
    RUST_LOG=info \
    HARNESS_MANAGED_RESTART=1 \
    HARNESS_QUIC_LISTEN=0.0.0.0:0 \
    HARNESS_BROWSER_EXECUTABLE=/usr/bin/chromium \
    HARNESS_BROWSER_NO_SANDBOX=1

ENTRYPOINT ["/usr/bin/tini", "--", "/usr/local/bin/harnessd"]
CMD ["worker"]
