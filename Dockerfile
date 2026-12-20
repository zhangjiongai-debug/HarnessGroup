FROM golang:1.24-alpine AS builder

WORKDIR /src

# 先拷贝 Go 模块定义与生成的 proto Go 包，利用构建缓存
COPY gen/go/ ./gen/go/
COPY control-plane/go.mod control-plane/go.sum ./control-plane/

WORKDIR /src/control-plane
RUN go mod download

# 拷贝控制层源码并编译静态单文件
COPY control-plane/ ./
RUN CGO_ENABLED=0 GOOS=linux go build -trimpath -ldflags="-s -w" -o /out/harness-control ./cmd/harness-control

FROM alpine:3.21

RUN apk add --no-cache ca-certificates tzdata && mkdir -p /data

COPY --from=builder /out/harness-control /usr/local/bin/harness-control

ENV HARNESS_MANAGED_RESTART=1
EXPOSE 8080

ENTRYPOINT ["/bin/sh", "-c", "exec /usr/local/bin/harness-control --listen :8080 --data-dir /data --public-url \"https://${FLY_APP_NAME}.fly.dev\""]
