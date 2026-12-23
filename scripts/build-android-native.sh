#!/usr/bin/env bash
set -euo pipefail

task_root="$(cd "$(dirname "${BASH_SOURCE[0]}")/.." && pwd)"
task_sdk="${ANDROID_HOME:-${ANDROID_SDK_ROOT:-}}"
task_ndk="${ANDROID_NDK_HOME:-${task_sdk}/ndk/28.2.13676358}"
task_compilers="${task_ndk}/toolchains/llvm/prebuilt/linux-x86_64/bin"

if [[ ! -x "${task_compilers}/clang" ]]; then
  printf '%s\n' 'Android NDK 28.2.13676358 was not found. Set ANDROID_HOME or ANDROID_NDK_HOME.' >&2
  exit 1
fi

cd "${task_root}"
task_architectures=("${@}")
if (( ${#task_architectures[@]} == 0 )); then
  task_architectures=(arm64-v8a x86_64)
fi

for task_arch in "${task_architectures[@]}"; do
  case "${task_arch}" in
    arm64-v8a) task_target=aarch64-linux-android; task_cc=aarch64-linux-android29-clang ;;
    x86_64) task_target=x86_64-linux-android; task_cc=x86_64-linux-android29-clang ;;
    *) printf 'Unsupported Android ABI: %s\n' "${task_arch}" >&2; exit 1 ;;
  esac
  task_key="${task_target//-/_}"
  export "CARGO_TARGET_${task_key^^}_LINKER=${task_compilers}/${task_cc}"
  export "CC_${task_key}=${task_compilers}/${task_cc}"
  export "AR_${task_key}=${task_compilers}/llvm-ar"
  export RUSTFLAGS='-C link-arg=-Wl,-z,max-page-size=16384'
  rustup target add "${task_target}"
  cargo build --locked --release -p oneconnect-android-ffi --target "${task_target}"
  task_destination="${task_root}/apps/android/app/src/main/jniLibs/${task_arch}"
  mkdir -p "${task_destination}"
  # Cargo builds in CARGO_TARGET_DIR when set; copying from target regardless would ship an older engine.
  cp "${CARGO_TARGET_DIR:-target}/${task_target}/release/liboneconnect_android.so" "${task_destination}/liboneconnect_android.so"
done
