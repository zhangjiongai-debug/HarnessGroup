FROM golang:1.24-alpine AS builder

RUN apk add --no-cache git bash

WORKDIR /src

# 先拷贝 Go 模块定义与生成的 proto Go 包，利用构建缓存
COPY gen/go/ ./gen/go/
COPY control-plane/go.mod control-plane/go.sum ./control-plane/

WORKDIR /src/control-plane
RUN go mod download

# 拷贝版本脚本、git 元数据与控制层源码，并注入真实版本号后编译静态单文件
WORKDIR /src
COPY .git/ ./.git/
COPY scripts/ ./scripts/
COPY control-plane/ ./control-plane/

RUN set -euo pipefail; \
    git config --global --add safe.directory /src; \
    git fetch --tags --quiet 2>/dev/null || true; \
    BASE_VER="$(tr -d '[:space:]' < /src/control-plane/VERSION)"; \
    BUILD_NUM="$(git rev-list --count HEAD 2>/dev/null || echo 0)"; \
    SHORT_SHA="$(git rev-parse --short HEAD 2>/dev/null || echo unknown)"; \
    if [ "${BASE_VER#*.*.}" != "$BASE_VER" ]; then \
      APP_VERSION="$BASE_VER"; \
    else \
      ESCAPED_BASE="$(printf "%s" "$BASE_VER" | sed "s/\./\\./g")"; \
      LATEST_TAG="$(git tag -l --sort=-version:refname "control-v${BASE_VER}.*" | grep -E "^control-v${ESCAPED_BASE}\.[0-9]+$" | head -n 1 || true)"; \
      if [ -n "$LATEST_TAG" ]; then \
        APP_VERSION="${LATEST_TAG#control-v}"; \
      else \
        APP_VERSION="${BASE_VER}.0"; \
      fi; \
    fi; \
    echo "Building harness-control v${APP_VERSION} (build=${BUILD_NUM}, commit=${SHORT_SHA})"; \
    cd /src/control-plane && \
    CGO_ENABLED=0 GOOS=linux go build -trimpath \
      -ldflags="-s -w -X github.com/zhangjiongai-debug/HarnessGroup/control-plane/internal/updater.Version=${APP_VERSION} -X github.com/zhangjiongai-debug/HarnessGroup/control-plane/internal/updater.Build=${BUILD_NUM} -X github.com/zhangjiongai-debug/HarnessGroup/control-plane/internal/updater.Commit=${SHORT_SHA}" \
      -o /out/harness-control ./cmd/harness-control

FROM alpine:3.21

RUN apk add --no-cache ca-certificates tzdata && mkdir -p /data

COPY --from=builder /out/harness-control /usr/local/bin/harness-control

ENV HARNESS_MANAGED_RESTART=1
EXPOSE 8080

ENTRYPOINT ["/bin/sh", "-c", "if [ -n \"${FLY_APP_NAME:-}\" ]; then exec /usr/local/bin/harness-control --listen :8080 --data-dir /data --public-url \"https://${FLY_APP_NAME}.fly.dev\"; else exec /usr/local/bin/harness-control --listen :8080 --data-dir /data; fi"]
