#!/usr/bin/env bash
# Debug APK for arm64 phones. SQLCipher on Android builds a vendored OpenSSL, which needs the NDK's
# llvm-ranlib / llvm-ar by name (it otherwise looks for aarch64-linux-android-ranlib).
set -euo pipefail
export JAVA_HOME="${JAVA_HOME:-/Applications/Android Studio.app/Contents/jbr/Contents/Home}"
export ANDROID_HOME="${ANDROID_HOME:-$HOME/Library/Android/sdk}"
export NDK_HOME="${NDK_HOME:-$ANDROID_HOME/ndk/27.3.13750724}"
TOOLS="$NDK_HOME/toolchains/llvm/prebuilt/darwin-x86_64/bin"
export RANLIB_aarch64_linux_android="$TOOLS/llvm-ranlib"
export AR_aarch64_linux_android="$TOOLS/llvm-ar"
export PATH="$HOME/.cargo/bin:$PATH"
cd "$(dirname "$0")/.."
npx tauri android build --debug --apk --target aarch64 "$@"
