#!/usr/bin/env bash
set -euo pipefail
cd "$(dirname "$0")/.."

export IPHONEOS_DEPLOYMENT_TARGET=18.0
headers=ios/build/headers
simulator=ios/build/simulator/libshelfmark_reader_ffi.a
framework=ios/build/ShelfmarkReaderFFI.xcframework

phones=()
simulators=()
for target in ${TARGETS:-aarch64-apple-ios aarch64-apple-ios-sim x86_64-apple-ios}; do
    cargo build --release --locked -p shelfmark-reader-ffi --target "$target"
    library=target/$target/release/libshelfmark_reader_ffi.a
    case $target in
        aarch64-apple-ios) phones+=(-library "$library" -headers "$headers") ;;
        *) simulators+=("$library") ;;
    esac
done
cargo build --locked -p bindgen

rm -rf "$headers" "$framework"
mkdir -p "$headers" "$(dirname "$simulator")" ios/Sources/Generated ios/Tests/Resources
target/debug/bindgen generate --no-format -l swift -o "$headers" "$library"
mv "$headers/ShelfmarkReader.swift" ios/Sources/Generated/
mv "$headers/ShelfmarkReaderFFI.modulemap" "$headers/module.modulemap"
cp sample/sample.epub ios/Tests/Resources/

lipo -create "${simulators[@]}" -output "$simulator"
xcodebuild -create-xcframework ${phones[@]+"${phones[@]}"} -library "$simulator" -headers "$headers" -output "$framework"
