#!/bin/bash
set -euo pipefail

APP_ROOT="$(cd "$(dirname "$0")/.." && pwd)"
REPO_ROOT="$(cd "$APP_ROOT/../.." && pwd)"
BUILD_DIR="$APP_ROOT/.build/macos-app"
DIST_DIR="$APP_ROOT/dist"
ROOT_DIST_DIR="$REPO_ROOT/dist"
APP_BUNDLE="$DIST_DIR/HarnessGroup.app"

rm -rf "$BUILD_DIR" "$APP_BUNDLE"
mkdir -p "$BUILD_DIR/module-cache" "$BUILD_DIR/tmp" "$APP_BUNDLE/Contents/MacOS" "$APP_BUNDLE/Contents/Resources" "$ROOT_DIST_DIR"

HOST_ARCH="$(uname -m)"
SOURCES=$(find "$APP_ROOT/Sources" -name '*.swift' | sort)
PLUGIN_PATH="/Applications/Xcode.app/Contents/Developer/Platforms/MacOSX.platform/Developer/usr/lib/swift/host/plugins"
if [ ! -d "$PLUGIN_PATH" ]; then
    PLUGIN_PATH="/Applications/Xcode.app/Contents/Developer/Toolchains/XcodeDefault.xctoolchain/usr/lib/swift/host/plugins"
fi

echo "Compiling macOS client HarnessGroup (${HOST_ARCH})..."
TMPDIR="$BUILD_DIR/tmp" swiftc \
    -parse-as-library -swift-version 5 -O \
    -module-name HarnessGroup \
    -module-cache-path "$BUILD_DIR/module-cache" \
    -plugin-path "$PLUGIN_PATH" \
    -target "${HOST_ARCH}-apple-macos14.0" \
    -framework SwiftUI -framework AppKit -framework Security \
    $SOURCES \
    -o "$APP_BUNDLE/Contents/MacOS/HarnessGroup"

chmod +x "$APP_BUNDLE/Contents/MacOS/HarnessGroup"
cp "$APP_ROOT/Resources/Info.plist" "$APP_BUNDLE/Contents/Info.plist"
printf 'APPL????' > "$APP_BUNDLE/Contents/PkgInfo"

# Bundle local Rust worker/daemon binary inside Contents/MacOS/harnessd if built.
if [ -f "$REPO_ROOT/bin/harnessd" ]; then
    cp "$REPO_ROOT/bin/harnessd" "$APP_BUNDLE/Contents/MacOS/harnessd"
    chmod +x "$APP_BUNDLE/Contents/MacOS/harnessd"
elif [ -f "$REPO_ROOT/worker/target/release/harnessd" ]; then
    cp "$REPO_ROOT/worker/target/release/harnessd" "$APP_BUNDLE/Contents/MacOS/harnessd"
    chmod +x "$APP_BUNDLE/Contents/MacOS/harnessd"
fi

codesign --force --deep --sign - "$APP_BUNDLE" >/dev/null 2>&1 || true

rm -rf "$ROOT_DIST_DIR/HarnessGroup.app"
cp -a "$APP_BUNDLE" "$ROOT_DIST_DIR/HarnessGroup.app"

echo "Built macOS App Bundle: $ROOT_DIST_DIR/HarnessGroup.app"
