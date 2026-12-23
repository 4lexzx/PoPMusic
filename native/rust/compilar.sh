#!/usr/bin/env bash
# Compila el motor para Android y lo deja en app/src/main/jniLibs.
# Necesita el NDK y: rustup target add aarch64-linux-android armv7-linux-androideabi x86_64-linux-android
set -e
cd "$(dirname "$0")"
export PATH="$HOME/.cargo/bin:$PATH"
sdk=$(sed -n 's/^sdk.dir=//p' ../local.properties | sed 's/\\\\/\//g; s/\\:/:/g')
sdk=${ANDROID_HOME:-${sdk:-$LOCALAPPDATA/Android/Sdk}}
ndk=$(ls -d "$sdk"/ndk/* | sort -V | tail -1)
bin=$(ls -d "$ndk"/toolchains/llvm/prebuilt/*/bin | head -1)
ext=; [ -f "$bin/aarch64-linux-android26-clang.cmd" ] && ext=.cmd
build() { # objetivo, compilador, carpeta
  local t=${1//-/_}
  export "CC_$t=$bin/$2$ext" "AR_$t=$bin/llvm-ar" "CARGO_TARGET_${t^^}_LINKER=$bin/$2$ext"
  # Páginas de 16 KB: obligatorias en los teléfonos nuevos.
  export "CARGO_TARGET_${t^^}_RUSTFLAGS=-Clink-arg=-Wl,-z,max-page-size=16384"
  cargo build --release --target "$1"
  mkdir -p "../app/src/main/jniLibs/$3"
  cp "target/$1/release/libpopcore.so" "../app/src/main/jniLibs/$3/"
}
build aarch64-linux-android aarch64-linux-android26-clang arm64-v8a
build armv7-linux-androideabi armv7a-linux-androideabi26-clang armeabi-v7a
build x86_64-linux-android x86_64-linux-android26-clang x86_64
ls -la ../app/src/main/jniLibs/*/
