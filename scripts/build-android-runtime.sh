#!/usr/bin/env bash
# Cross-compile the Rust runtime for arm64 Android and copy the JNI library
# into the app's jniLibs folder.
#
# Needs the Android NDK (r26 or newer) and the Rust targets from
# rust-toolchain.toml. Set ANDROID_NDK_HOME, or let the script find the NDK
# under ANDROID_HOME/ndk or ~/Android/Sdk/ndk.
set -euo pipefail

ROOT="$(cd "$(dirname "${BASH_SOURCE[0]}")/.." && pwd)"
API="${ANDROID_API_LEVEL:-28}"

find_ndk() {
    if [ -n "${ANDROID_NDK_HOME:-}" ] && [ -d "$ANDROID_NDK_HOME" ]; then
        echo "$ANDROID_NDK_HOME"
        return
    fi
    if [ -n "${ANDROID_NDK_ROOT:-}" ] && [ -d "$ANDROID_NDK_ROOT" ]; then
        echo "$ANDROID_NDK_ROOT"
        return
    fi
    local base found=""
    for base in "${ANDROID_HOME:-}" "$HOME/Android/Sdk" "$HOME/tools/sdk"; do
        [ -n "$base" ] || continue
        for candidate in "$base"/ndk/* "$base"/android-ndk-*; do
            if [ -d "$candidate/toolchains/llvm" ]; then
                found="$candidate"
            fi
        done
        if [ -n "$found" ]; then
            echo "$found"
            return
        fi
    done
}

NDK="$(find_ndk || true)"
if [ -z "$NDK" ]; then
    echo "error: Android NDK not found. Set ANDROID_NDK_HOME." >&2
    exit 1
fi

case "$(uname -s)" in
    Darwin) HOST_TAG="darwin-x86_64" ;;
    *) HOST_TAG="linux-x86_64" ;;
esac
BIN="$NDK/toolchains/llvm/prebuilt/$HOST_TAG/bin"
CLANG="$BIN/aarch64-linux-android${API}-clang"
if [ ! -x "$CLANG" ]; then
    echo "error: compiler not found: $CLANG" >&2
    exit 1
fi

export CARGO_TARGET_AARCH64_LINUX_ANDROID_LINKER="$CLANG"
export CC_aarch64_linux_android="$CLANG"
export AR_aarch64_linux_android="$BIN/llvm-ar"
export RANLIB_aarch64_linux_android="$BIN/llvm-ranlib"
export CARGO_TARGET_DIR="${CARGO_TARGET_DIR:-$ROOT/target}"

echo "NDK: $NDK (API $API)"
cd "$ROOT"
cargo build --release -p runtime-android --target aarch64-linux-android

OUT="$ROOT/android/app/src/main/jniLibs/arm64-v8a"
mkdir -p "$OUT"
install -m 755 "$CARGO_TARGET_DIR/aarch64-linux-android/release/libmaterial_linux_rt.so" "$OUT/libmaterial_linux_rt.so"
ls -l "$OUT/libmaterial_linux_rt.so"
