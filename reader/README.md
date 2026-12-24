# EPUB reader engine

A native EPUB reader for iPhone and Android in one Rust engine, without a web view. It opens a book, lays out one chapter at a time with [Blitz](https://github.com/DioxusLabs/blitz), cuts it into pages and draws each page as a picture. Turning a page only moves two finished pictures.

- `engine`: opens books, layout, pages, positions, search, drawing
- `ffi`: the engine for Kotlin and Swift, made with [UniFFI](https://mozilla.github.io/uniffi-rs/)
- `android`: an Android library with `PagesView`
- `ios`: a Swift package with `PagesView`
- `sample`: a small book for the tests

## Try it on a computer

```sh
cargo run --example pages -- book.epub pictures 0 8
cargo run --example check -- *.epub
```

On Linux, install `libfontconfig-dev` first. `pages` writes the first 8 pages as PNG files. `check` opens every chapter and tests page borders, positions and links.

## Android

Needs the Android SDK with an NDK, and `rustup target add aarch64-linux-android x86_64-linux-android`.

`cd android && ./gradlew assembleRelease` builds the library. To use it in an app, add `includeBuild("../reader/android")` to its Gradle settings and depend on `app.shelfmark:reader`.

## iPhone

Needs Xcode and `rustup target add aarch64-apple-ios aarch64-apple-ios-sim`.

`ios/build.sh` builds the framework and the Swift code. Then add the folder `ios` to an app as a local package.

## Use

```kotlin
val reader = EpubReader.open(path, screen, style)
pagesView.onPage = { page, place -> save(place) }
pagesView.open(reader, style, savedPlace)
```

- All sizes and touches are in pixels. Margins and the font size are in dp or points.
- `EpubReader` can be used from any thread. Its calls block, so call it from a background thread. `PagesView` does that itself.
- A `Locator` holds the chapter file, the progress, a CFI and a short text quote, so a position survives other font sizes and changed files.
- `renderInto` writes RGBA pixels to a memory address. The memory must have exactly `width * height * 4` bytes and stay valid until the call returns.

## Security

Books can't run scripts and can't reach the network or other files. Links to the web are handed to the app.

## Not supported yet

Vertical writing (shown horizontally), audio, video and media overlays, scripts (their fallback is shown), AVIF and JPEG XL pictures, CSS counters.
