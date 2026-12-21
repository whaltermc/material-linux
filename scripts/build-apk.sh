#!/usr/bin/env bash
# Build the debug APK.
#
# Steps:
#   1. scripts/fetch-android-runtime-deps.sh (Termux PRoot files)
#   2. scripts/build-android-runtime.sh    (Rust runtime, arm64 Android)
#   3. Gradle assembleDebug
#
# Needs: Rust toolchain, Android SDK (platform 35, build-tools 35.0.0), NDK,
# JDK 17+. Set ANDROID_HOME (or ANDROID_SDK_ROOT) and JAVA_HOME.
set -euo pipefail

ROOT="$(cd "$(dirname "${BASH_SOURCE[0]}")/.." && pwd)"
cd "$ROOT"

./scripts/fetch-android-runtime-deps.sh
./scripts/build-android-runtime.sh

cd "$ROOT/android"
if [ -x ./gradlew ]; then
    GRADLE=./gradlew
else
    GRADLE="${GRADLE_BIN:-gradle}"
fi
"$GRADLE" --no-daemon assembleDebug

mkdir -p "$ROOT/dist"
cp "$ROOT/android/app/build/outputs/apk/debug/app-debug.apk" "$ROOT/dist/material-linux-debug.apk"

echo
echo "APK: $ROOT/android/app/build/outputs/apk/debug/app-debug.apk"
echo "Copy: $ROOT/dist/material-linux-debug.apk"
