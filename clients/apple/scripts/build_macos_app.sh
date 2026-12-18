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

BASE_VER="$(tr -d '[:space:]' < "$APP_ROOT/VERSION" 2>/dev/null || echo "0.1")"
GIT_BUILD_COUNT="$(git -C "$REPO_ROOT" rev-list --count HEAD 2>/dev/null || echo "1")"
GIT_SHORT_SHA="$(git -C "$REPO_ROOT" rev-parse --short HEAD 2>/dev/null || echo "local")"

APP_BUILD="${APP_BUILD:-$GIT_BUILD_COUNT}"
APP_COMMIT="${APP_COMMIT:-$GIT_SHORT_SHA}"
if [ -z "${APP_VERSION:-}" ]; then
    DOT_COUNT="$(printf '%s' "$BASE_VER" | tr -cd '.' | wc -c | tr -d ' ')"
    if [ "$DOT_COUNT" -eq 1 ]; then
        APP_VERSION="${BASE_VER}.${APP_BUILD}"
    else
        APP_VERSION="$BASE_VER"
    fi
fi
GITHUB_REPO="${GITHUB_REPOSITORY:-zhangjiongai-debug/HarnessGroup}"

SOURCES=$(find "$APP_ROOT/Sources" -name '*.swift' | sort)
DEV_DIR="$(xcode-select -p 2>/dev/null || echo "/Applications/Xcode.app/Contents/Developer")"
PLUGIN_PATH="$DEV_DIR/Platforms/MacOSX.platform/Developer/usr/lib/swift/host/plugins"
if [ ! -d "$PLUGIN_PATH" ]; then
    PLUGIN_PATH="$DEV_DIR/Toolchains/XcodeDefault.xctoolchain/usr/lib/swift/host/plugins"
fi
if [ ! -d "$PLUGIN_PATH" ]; then
    PLUGIN_PATH="/Applications/Xcode.app/Contents/Developer/Platforms/MacOSX.platform/Developer/usr/lib/swift/host/plugins"
fi

PLUGIN_ARGS=()
if [ -d "$PLUGIN_PATH" ]; then
    PLUGIN_ARGS=(-plugin-path "$PLUGIN_PATH")
fi

compile_arch() {
    local arch="$1"
    local out_bin="$2"
    mkdir -p "$BUILD_DIR/module-cache-${arch}"
    TMPDIR="$BUILD_DIR/tmp" xcrun swiftc \
        -parse-as-library -swift-version 5 -O \
        -module-name HarnessGroup \
        -module-cache-path "$BUILD_DIR/module-cache-${arch}" \
        "${PLUGIN_ARGS[@]}" \
        -target "${arch}-apple-macos14.0" \
        -framework SwiftUI -framework AppKit -framework Security -framework CryptoKit \
        $SOURCES \
        -o "$out_bin"
}

if [ "${BUILD_UNIVERSAL:-0}" = "1" ]; then
    echo "Compiling Universal macOS client HarnessGroup v${APP_VERSION} (build ${APP_BUILD}, ${APP_COMMIT})..."
    compile_arch "arm64" "$BUILD_DIR/HarnessGroup-arm64"
    compile_arch "x86_64" "$BUILD_DIR/HarnessGroup-x86_64"
    lipo -create -output "$APP_BUNDLE/Contents/MacOS/HarnessGroup" \
        "$BUILD_DIR/HarnessGroup-arm64" "$BUILD_DIR/HarnessGroup-x86_64"
else
    HOST_ARCH="$(uname -m)"
    echo "Compiling macOS client HarnessGroup v${APP_VERSION} (build ${APP_BUILD}, ${APP_COMMIT}, ${HOST_ARCH})..."
    compile_arch "$HOST_ARCH" "$APP_BUNDLE/Contents/MacOS/HarnessGroup"
fi

chmod +x "$APP_BUNDLE/Contents/MacOS/HarnessGroup"
mkdir -p "$BUILD_DIR/AppIcon.iconset"
xcrun swift "$APP_ROOT/scripts/AppIcon.swift" "$APP_ROOT/Resources/HarnessGroup.png" "$BUILD_DIR/AppIcon.iconset"
iconutil -c icns "$BUILD_DIR/AppIcon.iconset" -o "$APP_BUNDLE/Contents/Resources/AppIcon.icns"
cp "$APP_ROOT/Resources/Info.plist" "$APP_BUNDLE/Contents/Info.plist"
/usr/libexec/PlistBuddy -c "Set :CFBundleShortVersionString ${APP_VERSION}" "$APP_BUNDLE/Contents/Info.plist"
/usr/libexec/PlistBuddy -c "Set :CFBundleVersion ${APP_BUILD}" "$APP_BUNDLE/Contents/Info.plist"
/usr/libexec/PlistBuddy -c "Set :HGBuildCommit ${APP_COMMIT}" "$APP_BUNDLE/Contents/Info.plist"
/usr/libexec/PlistBuddy -c "Set :HGGitHubRepo ${GITHUB_REPO}" "$APP_BUNDLE/Contents/Info.plist"
printf 'APPL????' > "$APP_BUNDLE/Contents/PkgInfo"

codesign --force --deep --sign - "$APP_BUNDLE" >/dev/null 2>&1 || true

rm -rf "$ROOT_DIST_DIR/HarnessGroup.app"
cp -a "$APP_BUNDLE" "$ROOT_DIST_DIR/HarnessGroup.app"

echo "Built macOS App Bundle: $ROOT_DIST_DIR/HarnessGroup.app (v${APP_VERSION}, build ${APP_BUILD})"
