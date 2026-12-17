#!/usr/bin/env bash
# MeshLink release packager for macOS (Apple Silicon), Android 14+ (arm64-v8a),
# and optional Windows 11 x86_64 cross-compilation (when cargo-xwin is installed).
set -euo pipefail

ROOT="$(cd "$(dirname "$0")/.." && pwd)"
DIST="$ROOT/dist"
mkdir -p "$DIST"

echo "=== 1. Building macOS Apple Silicon (.app + .dmg) ==="
cargo build --release -p meshlink-agent --target aarch64-apple-darwin
rm -rf "$DIST/MeshLink.app"
mkdir -p "$DIST/MeshLink.app/Contents/MacOS"
cp "$ROOT/desktop-agent/packaging/macos/Info.plist" "$DIST/MeshLink.app/Contents/Info.plist"
cp "$ROOT/target/aarch64-apple-darwin/release/meshlink-agent" "$DIST/MeshLink.app/Contents/MacOS/meshlink-agent"
mkdir -p "$DIST/MeshLink.app/Contents/Resources"
cp "$ROOT/desktop-agent/packaging/macos/AppIcon.icns" "$DIST/MeshLink.app/Contents/Resources/AppIcon.icns"
codesign --force --deep --sign - "$DIST/MeshLink.app"
# Drag-to-install DMG: MeshLink.app next to an /Applications shortcut.
STAGE="$(mktemp -d)"
cp -R "$DIST/MeshLink.app" "$STAGE/"
ln -s /Applications "$STAGE/Applications"
hdiutil create -volname "MeshLink" -srcfolder "$STAGE" -ov -format UDZO "$DIST/MeshLink-macOS-arm64.dmg"
rm -rf "$STAGE"

echo "=== 2. Building Android 14+ Phone & Tablet APK (arm64-v8a) ==="
export ANDROID_HOME="${ANDROID_HOME:-$HOME/Library/Android/sdk}"
# The Android Gradle Plugin needs JDK 17–21; prefer a JDK 21 if the default java is newer.
for jdk in "${JAVA_HOME:-}" /opt/homebrew/opt/openjdk@21/libexec/openjdk.jdk/Contents/Home \
           "$(/usr/libexec/java_home -v 21 2>/dev/null || true)"; do
    if [ -n "$jdk" ] && [ -x "$jdk/bin/java" ] && "$jdk/bin/java" -version 2>&1 | grep -qE '"(17|21)\.'; then
        export JAVA_HOME="$jdk"
        break
    fi
done
if [ -d "$ANDROID_HOME/ndk" ]; then
    export ANDROID_NDK_HOME="${ANDROID_NDK_HOME:-$(ls -d "$ANDROID_HOME"/ndk/* | sort -V | tail -n 1)}"
fi
if command -v cargo-ndk >/dev/null 2>&1 && [ -n "${ANDROID_NDK_HOME:-}" ]; then
    cargo ndk -t arm64-v8a -o "$ROOT/android-app/app/src/main/jniLibs" build --release -p meshlink-ffi
else
    echo "WARN: cargo-ndk or ANDROID_NDK_HOME not found; skipping native .so build."
fi
(cd "$ROOT/android-app" && ./gradlew assemblePlayRelease assembleFullRelease testPlayDebugUnitTest testFullDebugUnitTest lintPlayDebug lintFullDebug)
cp "$ROOT/android-app/app/build/outputs/apk/play/release/app-play-arm64-v8a-release.apk" "$DIST/MeshLink-Android-Phone-Tab.apk"
cp "$ROOT/android-app/app/build/outputs/apk/full/release/app-full-arm64-v8a-release.apk" "$DIST/MeshLink-Android-Full-ADB.apk"

echo "=== 3. Building Windows 11 x86_64 (.exe) ==="
if command -v cargo-xwin >/dev/null 2>&1; then
    cargo xwin build --release -p meshlink-agent --target x86_64-pc-windows-msvc
    cp "$ROOT/target/x86_64-pc-windows-msvc/release/meshlink-agent.exe" "$DIST/meshlink-agent-win11-x64.exe"
else
    echo "NOTE: cargo-xwin not installed; run tools/build-release.ps1 on Windows 11 to build dist/meshlink-agent-win11-x64.exe."
fi

(cd "$DIST" && shasum -a 256 ./*.apk ./*.dmg ./*.exe 2>/dev/null | sed 's#  \./#  #' > SHA256SUMS.txt)

echo "=== Release artifacts in $DIST ==="
ls -lh "$DIST"
