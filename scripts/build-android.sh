#!/usr/bin/env bash
set -euo pipefail
cd "$(dirname "$0")/.."
export PATH="${CARGO_HOME:-$HOME/.cargo}/bin:$PATH"
export ANDROID_HOME="${ANDROID_HOME:-$HOME/Android/Sdk}"
export NDK_HOME="${NDK_HOME:-$ANDROID_HOME/ndk/27.1.12297006}"
export CARGO_BUILD_JOBS="${CARGO_BUILD_JOBS:-4}"
build_cpus="${REZE_BUILD_CPUS:-$(awk '/Cpus_allowed_list/ {print $2}' /proc/self/status)}"
ndk_bin="$NDK_HOME/toolchains/llvm/prebuilt/linux-x86_64/bin"
export CARGO_TARGET_AARCH64_LINUX_ANDROID_LINKER="$ndk_bin/aarch64-linux-android26-clang"
export CC_aarch64_linux_android="$CARGO_TARGET_AARCH64_LINUX_ANDROID_LINKER"
export AR_aarch64_linux_android="$ndk_bin/llvm-ar"
export CARGO_TARGET_ARMV7_LINUX_ANDROIDEABI_LINKER="$ndk_bin/armv7a-linux-androideabi26-clang"
export CC_armv7_linux_androideabi="$CARGO_TARGET_ARMV7_LINUX_ANDROIDEABI_LINKER"
export AR_armv7_linux_androideabi="$ndk_bin/llvm-ar"
export CARGO_TARGET_X86_64_LINUX_ANDROID_LINKER="$ndk_bin/x86_64-linux-android26-clang"
export CC_x86_64_linux_android="$CARGO_TARGET_X86_64_LINUX_ANDROID_LINKER"
export AR_x86_64_linux_android="$ndk_bin/llvm-ar"
# Locally the core builds into the shared cache; CI keeps reze-core/target.
if [[ -z "${CARGO_TARGET_DIR:-}" && -z "${GITHUB_ACTIONS:-}" ]]; then
  export CARGO_TARGET_DIR="$HOME/.cache/reze-targets/target-android"
fi
target_dir="${CARGO_TARGET_DIR:-reze-core/target}"
# REZE_VARIANT=debug builds only a debug APK (e.g. REZE_ABIS=x86_64 for the emulator).
REZE_VARIANT="${REZE_VARIANT:-release}"
export REZE_ABIS="${REZE_ABIS:-arm64-v8a}"
rust_target() { case "$1" in arm64-v8a) echo aarch64-linux-android;; armeabi-v7a) echo armv7-linux-androideabi;; x86_64) echo x86_64-linux-android;; *) echo "Unsupported ABI $1" >&2; exit 1;; esac; }
# One build at a time. Scope the lock to this project, never kill unrelated work.
exec 9>android/.build.lock
flock -n 9 || { echo "An Android build is already running for this project." >&2; exit 1; }
run_phase() {
  local name="$1" started elapsed
  shift
  started=$SECONDS
  "$@"
  elapsed=$((SECONDS - started))
  printf 'PHASE %s: %ss\n' "$name" "$elapsed"
  if [[ -n "${GITHUB_STEP_SUMMARY:-}" ]]; then
    printf '| %s | %s |\n' "$name" "$elapsed" >> "$GITHUB_STEP_SUMMARY"
  fi
}
if [[ -n "${GITHUB_STEP_SUMMARY:-}" ]]; then
  printf '\n### Android release build phase timings\n\n| Phase | Seconds |\n| --- | ---: |\n' >> "$GITHUB_STEP_SUMMARY"
fi
build_rust() {
local abi
for abi in ${REZE_ABIS//,/ }; do
  nice -n 10 taskset -c "$build_cpus" cargo rustc --locked --release --target "$(rust_target "$abi")" --manifest-path reze-core/Cargo.toml --lib -- -C link-arg=-Wl,-z,max-page-size=16384 || return 1
done
}
run_phase "jni-rust-build" build_rust
stage_android_assets() {
local abi
for abi in ${REZE_ABIS//,/ }; do
  mkdir -p "android/app/src/main/jniLibs/$abi"
  cp "$target_dir/$(rust_target "$abi")/release/libreze_core.so" "android/app/src/main/jniLibs/$abi/"
done
node scripts/stage-android-assets.mjs
}
run_phase "asset-staging" stage_android_assets
# The core for this computer, which Android's unit tests run against.
build_host_core() {
  nice -n 10 taskset -c "$build_cpus" cargo build --locked --release --lib --features host-jni --manifest-path reze-core/Cargo.toml
}
if [[ "$REZE_VARIANT" != "debug" ]]; then
  run_phase "host-core-build" build_host_core
  export REZE_HOST_CORE="$(realpath "$target_dir")/release/libreze_core.so"
fi
cd android
if [[ "$REZE_VARIANT" == "debug" ]]; then
  gradle_args=(--no-daemon --max-workers=2 :app:assembleDebug)
else
  gradle_args=(--no-daemon --max-workers=2 :app:testDebugUnitTest :app:lintRelease :app:assembleRelease)
fi
if [[ "${REZE_GRADLE_BUILD_CACHE:-true}" == "true" ]]; then
  gradle_args+=(--build-cache)
fi
run_phase "$([[ $REZE_VARIANT == debug ]] && echo gradle-debug || echo gradle-unit-lint-release)" nice -n 10 taskset -c "$build_cpus" ./gradlew "${gradle_args[@]}"
