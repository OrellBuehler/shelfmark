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

Install `nasm` first if the computer or the target is x86_64, and `libfontconfig-dev` on Linux. `pages` writes the first 8 pages as PNG files. `check` opens every chapter and tests page borders, positions and links.

## Test against the EPUB spec

[SPEC.md](SPEC.md) shows what the engine covers of the EPUB spec, what is missing and what is left out on purpose.

```sh
spec/fetch.sh
cargo test --test spec
cargo test --test spec -- css/ lay-fxl
```

- `spec/fetch.sh` loads the [test books of the W3C](https://github.com/w3c/epub-tests) into `spec/epub-tests`.
- The expected results are for Linux with `fonts-dejavu-core`. The test uses only these fonts, see `spec/fonts.conf`. Other fonts have other sizes and features, so a few tests can turn out differently on a Mac.
- `spec/requirements.toml` lists each requirement of the spec with its tests. The tests are in `engine/tests/spec`.
- `spec/gaps.toml` lists the tests that aren't expected to pass, with a reason. The build fails when another test fails, and also when one of these passes.
- With `UPDATE=1`, the test writes `SPEC.md` again. Without it, an outdated `SPEC.md` fails the build.
- With `SHOTS=folder`, each test saves the pages that it draws as PNG files.
- `spec/statements.py` compares the list with the published spec. Run it when the W3C publishes a new draft of EPUB 3.4.

## Android

Needs the Android SDK with an NDK, `nasm` for the emulator on x86_64, and `rustup target add aarch64-linux-android x86_64-linux-android`.

`cd android && ./gradlew assembleRelease` builds the library. To use it in an app, add `includeBuild("../reader/android")` to its Gradle settings and depend on `app.shelfmark:reader`.

## iPhone

Needs Xcode, `brew install nasm` for the simulator on x86_64, and `rustup target add aarch64-apple-ios aarch64-apple-ios-sim x86_64-apple-ios`.

`ios/build.sh` builds the framework and the Swift code. Set `TARGETS` to build only for some of them. Then add the folder `ios` to an app as a local package.

## Use

```kotlin
val reader = EpubReader.open(path, screen, style)
pagesView.onPage = { page, place -> save(place) }
pagesView.open(reader, style, savedPlace)
```

- All sizes and touches are in pixels. Margins and the font size are in dp or points.
- `EpubReader` can be used from any thread. Its calls block, so call it from a background thread. `PagesView` does that itself.
- On a wide screen, one picture shows two pages: fixed pages that belong together, or text in two columns. `spread` lists them. All other functions take one of the two and use the whole picture.
- `info()` also tells whether the title and each author read from right to left, and which screen orientation a chapter asks for. The app has to apply both.
- A `Locator` holds the chapter file, the progress, a CFI and a short text quote, so a position survives other font sizes and changed files.
- `renderInto` writes RGBA pixels to a memory address. The memory must have exactly `width * page.height * 4` bytes and stay valid until the call returns.
- With `style.scroll`, text scrolls instead of turning pages. Without it, the book decides: some ask to scroll, and webtoons always do. `scrolling()` tells what applies at the moment: `NO`, `CHAPTER` (each chapter scrolls on its own) or `BOOK`. `PagesView` does both.
- A page that scrolls is a strip at most about as high as the screen, `page.height` pixels. Put the strips below each other without a gap. `page.at` is where the asked place starts in the strip.

## Security

Books can't run scripts and can't reach the network or other files. Links to the web are handed to the app.

## Not supported yet

Vertical writing (shown horizontally), audio, video and media overlays, and scripts (their fallback is shown). [SPEC.md](SPEC.md#what-is-missing-or-left-out) has the full list.
