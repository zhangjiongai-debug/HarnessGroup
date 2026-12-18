#!/bin/bash
set -euo pipefail

APP_ROOT="$(cd "$(dirname "$0")/.." && pwd)"
BUILD_DIR="$APP_ROOT/.build/tests"
rm -rf "$BUILD_DIR"
mkdir -p "$BUILD_DIR/module-cache" "$BUILD_DIR/tmp"

HOST_ARCH="$(uname -m)"
CLIENT_KIT_SOURCES=$(find "$APP_ROOT/Sources/ClientKit" -name '*.swift' | sort)

TMPDIR="$BUILD_DIR/tmp" xcrun swiftc \
    -parse-as-library -swift-version 5 \
    -module-name HarnessGroupTests \
    -module-cache-path "$BUILD_DIR/module-cache" \
    -target "${HOST_ARCH}-apple-macos14.0" \
    -framework CryptoKit \
    $CLIENT_KIT_SOURCES "$APP_ROOT/Tests/ClientKitTests.swift" \
    -o "$BUILD_DIR/ClientKitTests"

"$BUILD_DIR/ClientKitTests"
