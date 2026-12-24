#!/usr/bin/env bash
set -euo pipefail
cd "$(dirname "$0")/.."

export IPHONEOS_DEPLOYMENT_TARGET=18.0
headers=ios/build/headers
framework=ios/build/ShelfmarkReaderFFI.xcframework

for target in aarch64-apple-ios aarch64-apple-ios-sim; do
    cargo build --release --locked -p shelfmark-reader-ffi --target "$target"
done
cargo build --locked -p bindgen

rm -rf "$headers" "$framework"
mkdir -p "$headers" ios/Sources/Generated ios/Tests/Resources
target/debug/bindgen generate --no-format -l swift -o "$headers" target/aarch64-apple-ios/release/libshelfmark_reader_ffi.a
mv "$headers/ShelfmarkReader.swift" ios/Sources/Generated/
mv "$headers/ShelfmarkReaderFFI.modulemap" "$headers/module.modulemap"
cp sample/sample.epub ios/Tests/Resources/

xcodebuild -create-xcframework \
    -library target/aarch64-apple-ios/release/libshelfmark_reader_ffi.a -headers "$headers" \
    -library target/aarch64-apple-ios-sim/release/libshelfmark_reader_ffi.a -headers "$headers" \
    -output "$framework"
