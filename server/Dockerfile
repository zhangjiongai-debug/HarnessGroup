FROM golang:1.24-alpine AS builder

WORKDIR /src

COPY go.mod go.sum ./
RUN go mod download

COPY . .
RUN CGO_ENABLED=0 GOOS=linux go build -trimpath \
    -ldflags="-s -w -X main.version=$(tr -d '[:space:]' < VERSION)" \
    -o /out/harness-server .

FROM alpine:3.21

RUN apk add --no-cache ca-certificates tzdata && mkdir -p /data

COPY --from=builder /out/harness-server /usr/local/bin/harness-server

EXPOSE 8080

ENTRYPOINT ["/usr/local/bin/harness-server", "--listen", ":8080", "--data-dir", "/data"]
