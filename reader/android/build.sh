#!/usr/bin/env bash
set -euo pipefail
cd "$(dirname "$0")/.."

ndk=${ANDROID_NDK_HOME:-$(find "$ANDROID_HOME/ndk" -mindepth 1 -maxdepth 1 | sort -V | tail -1)}
tools=$(echo "$ndk"/toolchains/llvm/prebuilt/*/bin)
out=android/build/rust

for target in ${TARGETS:-aarch64-linux-android x86_64-linux-android}; do
    name=${target//-/_}
    export "CARGO_TARGET_${name^^}_LINKER=$tools/${target}26-clang"
    export "CC_$name=$tools/${target}26-clang" "AR_$name=$tools/llvm-ar"
    cargo build --release --locked -p shelfmark-reader-ffi --target "$target"
    case $target in
        aarch64-*) abi=arm64-v8a ;;
        x86_64-*) abi=x86_64 ;;
    esac
    install -D "target/$target/release/libshelfmark_reader_ffi.so" "$out/jniLibs/$abi/libshelfmark_reader_ffi.so"
done

cargo build --locked -p bindgen
target/debug/bindgen generate --no-format -l kotlin -o "$out/kotlin" "$out/jniLibs/$abi/libshelfmark_reader_ffi.so"
"$tools/llvm-strip" "$out"/jniLibs/*/*.so
