#!/usr/bin/env bash
# Source before building the Android client with cargo or Tauri.
export CMAKE_ANDROID_NDK="${NDK_HOME:-${ANDROID_NDK_HOME:-${ANDROID_NDK_LATEST_HOME:-}}}"
if [[ ! -d "$CMAKE_ANDROID_NDK" ]]; then
  echo "Set NDK_HOME to the Android NDK first." >&2
  return 1
fi

export CMAKE_SYSTEM_VERSION=24
# Bindings shipped with whisper-rs target 64-bit hosts. Use the NDK headers
# for target-specific layouts, especially on the 32-bit ARM build.
unset WHISPER_DONT_GENERATE_BINDINGS
export GGML_NATIVE=OFF

# Bare cargo checks do not get the cross compilers that Tauri sets.
aqua_whisper_android_compilers() {
  local target compiler key headers
  local -a prebuilt=("$CMAKE_ANDROID_NDK"/toolchains/llvm/prebuilt/*)
  local bin="${prebuilt[0]}/bin"
  for target in aarch64-linux-android armv7-linux-androideabi i686-linux-android x86_64-linux-android; do
    compiler="$target"
    [[ "$target" != armv7-linux-androideabi ]] || compiler=armv7a-linux-androideabi
    key="${target//-/_}"
    headers="$target"
    [[ "$target" != armv7-linux-androideabi ]] || headers=arm-linux-androideabi
    export "BINDGEN_EXTRA_CLANG_ARGS_$key=--target=${compiler}24 --sysroot=$bin/../sysroot -isystem $bin/../sysroot/usr/include/$headers"
    export "CC_$key=$bin/${compiler}24-clang"
    export "CXX_$key=$bin/${compiler}24-clang++"
    export "AR_$key=$bin/llvm-ar"
  done
}
aqua_whisper_android_compilers
