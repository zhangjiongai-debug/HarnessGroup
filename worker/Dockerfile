# syntax=docker/dockerfile:1.7

# Multi-stage Dockerfile for HarnessGroup Stateless Rust Worker (`harnessd`).
# Designed for Northflank / container CI/CD with repository root (`.`) as build context:
#   docker build -f worker/Dockerfile -t harnessd:latest .
#
# Configure runtime connection via environment variables in your deployment platform
# (never hardcode control-plane URLs or tokens in this file):
#   HARNESS_CONTROL_URL        (required, e.g. https://your-control-plane.example.com)
#   HARNESS_WORKER_AUTH_TOKEN  (required if control plane enforces worker auth)
#   HARNESS_WORKER_ID          (optional, stable worker ID)
#   HARNESS_WORKER_LABELS      (optional, e.g. region=us,env=prod)
#   HARNESS_MAX_CONCURRENCY    (optional, default 4)
#   HARNESS_QUIC_DISABLE       (optional, set true in pure relay container environments)

FROM rust:1-bookworm AS builder

WORKDIR /src

RUN apt-get update && apt-get install -y --no-install-recommends \
    ca-certificates \
    pkg-config \
    && rm -rf /var/lib/apt/lists/*

# Copy Rust workspace and generated protobuf crate.
COPY gen/rust ./gen/rust
COPY worker ./worker

WORKDIR /src/worker

# Build release binary with BuildKit cache mounts for fast CI/CD rebuilds.
RUN --mount=type=cache,target=/usr/local/cargo/registry \
    --mount=type=cache,target=/usr/local/cargo/git \
    --mount=type=cache,target=/src/worker/target \
    cargo build --release --locked -p harnessd \
    && cp /src/worker/target/release/harnessd /usr/local/bin/harnessd

FROM debian:bookworm-slim AS runtime

RUN apt-get update && apt-get install -y --no-install-recommends \
    bash \
    ca-certificates \
    curl \
    git \
    openssh-client \
    tini \
    && rm -rf /var/lib/apt/lists/*

RUN useradd -m -u 1000 -s /bin/bash harness \
    && mkdir -p /workspace /home/harness/.harness \
    && chown -R harness:harness /workspace /home/harness

COPY --from=builder /usr/local/bin/harnessd /usr/local/bin/harnessd

USER harness
WORKDIR /workspace

ENV HOME=/home/harness \
    SHELL=/bin/bash \
    RUST_LOG=info \
    HARNESS_MANAGED_RESTART=1 \
    HARNESS_QUIC_LISTEN=0.0.0.0:0

ENTRYPOINT ["/usr/bin/tini", "--", "/usr/local/bin/harnessd"]
CMD ["worker"]
