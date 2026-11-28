#!/usr/bin/env bash
set -euo pipefail

ROOT="$(cd "$(dirname "${BASH_SOURCE[0]}")" && pwd)"
MODE="${1:-debug}"

export ANDROID_HOME="${ANDROID_HOME:-$HOME/Android/Sdk}"
export ANDROID_SDK_ROOT="$ANDROID_HOME"
export ANDROID_NDK_HOME="${ANDROID_NDK_HOME:-$ANDROID_HOME/ndk/27.2.12479018}"
export JAVA_HOME="${JAVA_HOME:-/usr/lib/jvm/java-17-openjdk-amd64}"
export PATH="$HOME/.cargo/bin:$PATH"

# Slint/android-build erkennt die Plattform über diese Variablen am zuverlässigsten.
export ANDROID_JAR="${ANDROID_JAR:-$ANDROID_HOME/platforms/android-35/android.jar}"
export ANDROID_PLATFORM="${ANDROID_PLATFORM:-android-35}"
export ANDROID_BUILD_TOOLS_VERSION="${ANDROID_BUILD_TOOLS_VERSION:-35.0.0}"

if [ ! -x "$ANDROID_HOME/ndk/27.2.12479018/ndk-build" ]; then
    echo "NDK nicht gefunden unter $ANDROID_NDK_HOME" >&2
    exit 1
fi

ABIS="${ABIS:-arm64-v8a x86_64}"
read -r -a ABI_LIST <<< "$ABIS"
CARGO_TARGETS=()
for abi in "${ABI_LIST[@]}"; do
    CARGO_TARGETS+=(-t "$abi")
done

if [ "$MODE" = "release" ]; then
    (cd "$ROOT/rust" && cargo ndk "${CARGO_TARGETS[@]}" -o "$ROOT/app/src/main/jniLibs" build --release)
    "$ROOT/gradlew" -p "$ROOT" assembleRelease
    APK="$ROOT/app/build/outputs/apk/release/app-release.apk"
    if [ ! -f "$APK" ]; then
        APK="$ROOT/app/build/outputs/apk/release/app-release-unsigned.apk"
    fi
else
    (cd "$ROOT/rust" && cargo ndk "${CARGO_TARGETS[@]}" -o "$ROOT/app/src/main/jniLibs" build)
    "$ROOT/gradlew" -p "$ROOT" assembleDebug
    APK="$ROOT/app/build/outputs/apk/debug/app-debug.apk"
fi

echo "APK: $APK"

if [ "${INSTALL:-0}" = "1" ]; then
    adb install -r "$APK"
fi
