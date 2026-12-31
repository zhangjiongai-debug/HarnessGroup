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
    APP_VERSION="$(bash "$REPO_ROOT/scripts/component-version.sh" macos "$BASE_VER")"
fi
GITHUB_REPO="${GITHUB_REPOSITORY:-zhangjiongai-debug/HarnessGroup}"

SOURCES=$(find "$APP_ROOT/Sources" -name '*.swift' | sort)
DEV_DIR="$(xcode-select -p 2>/dev/null || echo "/Applications/Xcode.app/Contents/Developer")"
PLUGIN_PATH=""
for candidate in \
    "$DEV_DIR/Platforms/MacOSX.platform/Developer/usr/lib/swift/host/plugins" \
    "$DEV_DIR/Toolchains/XcodeDefault.xctoolchain/usr/lib/swift/host/plugins" \
    "/Applications/Xcode.app/Contents/Developer/Platforms/MacOSX.platform/Developer/usr/lib/swift/host/plugins" \
    "$DEV_DIR/usr/lib/swift/host/plugins"; do
    if [ -d "$candidate" ]; then
        PLUGIN_PATH="$candidate"
        break
    fi
done

PLUGIN_ARGS=()
if [ -n "$PLUGIN_PATH" ]; then
    PLUGIN_ARGS=(-plugin-path "$PLUGIN_PATH")
fi

sdk_needs_swiftui_macros() {
    grep -q "StateMacro" "$1/System/Library/Frameworks/SwiftUICore.framework/Versions/A/Modules/SwiftUICore.swiftmodule/arm64e-apple-macos.swiftinterface" 2>/dev/null
}

# CommandLineTools without Xcode.app lacks libSwiftUIMacros.dylib. If the active SDK's
# SwiftUICore requires SwiftUIMacros and no SwiftUIMacros plugin is installed, fall back
# to an installed macOS SDK that does not require SwiftUIMacros (e.g. MacOSX26.5.sdk).
SDK_ARGS=()
if [ -z "${SDKROOT:-}" ]; then
    HAS_SWIFTUI_MACROS=0
    if [ -n "$PLUGIN_PATH" ] && ls "$PLUGIN_PATH"/*SwiftUIMacros* >/dev/null 2>&1; then
        HAS_SWIFTUI_MACROS=1
    fi
    ACTIVE_SDK="$(xcrun --show-sdk-path 2>/dev/null || true)"
    if [ "$HAS_SWIFTUI_MACROS" = "0" ] && [ -n "$ACTIVE_SDK" ] && sdk_needs_swiftui_macros "$ACTIVE_SDK"; then
        for sdk in $(ls -d "$DEV_DIR"/SDKs/MacOSX*.sdk 2>/dev/null | sort -rV); do
            [ -L "$sdk" ] && continue
            if ! sdk_needs_swiftui_macros "$sdk"; then
                SDK_ARGS=(-sdk "$sdk")
                echo "Using CommandLineTools-compatible SDK: $sdk"
                break
            fi
        done
    fi
fi

compile_arch() {
    local arch="$1"
    local out_bin="$2"
    mkdir -p "$BUILD_DIR/module-cache-${arch}"
    TMPDIR="$BUILD_DIR/tmp" xcrun swiftc \
        -parse-as-library -swift-version 5 -O \
        -module-name HarnessGroup \
        -module-cache-path "$BUILD_DIR/module-cache-${arch}" \
        ${SDK_ARGS[@]+"${SDK_ARGS[@]}"} \
        ${PLUGIN_ARGS[@]+"${PLUGIN_ARGS[@]}"} \
        -target "${arch}-apple-macos14.0" \
        -framework SwiftUI -framework AppKit -framework WebKit -framework Network -framework Security -framework CryptoKit \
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
TMPDIR="$BUILD_DIR/tmp" xcrun swiftc \
    -module-cache-path "$BUILD_DIR/module-cache" \
    ${SDK_ARGS[@]+"${SDK_ARGS[@]}"} \
    -target "$(uname -m)-apple-macos14.0" \
    "$APP_ROOT/scripts/AppIcon.swift" \
    -o "$BUILD_DIR/AppIconGen"
"$BUILD_DIR/AppIconGen" "$APP_ROOT/Resources/HarnessGroup.png" "$APP_BUNDLE/Contents/Resources/AppIcon.icns"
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
