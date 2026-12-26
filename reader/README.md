# EPUB reader engine

A native EPUB reader for iPhone and Android in one Rust engine, without a web view. It opens a book, lays out one chapter at a time with [Blitz](https://github.com/DioxusLabs/blitz), cuts it into pages and draws each page as a picture. Turning a page only moves two finished pictures.

- `engine`: opens books, layout, pages, positions, search, drawing
- `ffi`: the engine for Kotlin and Swift, made with [UniFFI](https://mozilla.github.io/uniffi-rs/)
- `android`: an Android library with `PagesView` and `Narrator`
- `ios`: a Swift package with `PagesView` and `Narrator`
- `sample`: small books for the tests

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
- The expected results are for Linux with `fonts-dejavu-core` and `fonts-ipafont-gothic`. The test uses only these fonts, see `spec/fonts.conf`. Other fonts have other sizes and features, so a few tests can turn out differently on a Mac.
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
- `progress` of a `ContentsEntry` is where it starts in the whole book, on the scale of `totalProgress` of a `Locator`. `contents()` is fast and uses the start of the chapter file. `measureContents()` finds the exact place of links like `one.xhtml#part-2`. It reads each such file once, which takes up to a second for a long book, so call it in the background.
- `renderInto` writes RGBA pixels to a memory address. The memory must have exactly `width * page.height * 4` bytes and stay valid until the call returns.
- A tap on the left or right edge of `PagesView` turns the page, a tap in the middle calls `onTap`. With `edgesForward`, both edges go to the next page.
- `Archive` reads the files of a ZIP file, such as the pictures of a comic.
- With `style.scroll`, text scrolls instead of turning pages. Without it, the book decides: some ask to scroll, and webtoons always do. `scrolling()` tells what applies at the moment: `NO`, `CHAPTER` (each chapter scrolls on its own) or `BOOK`. `PagesView` does both.
- A page that scrolls is a strip at most about as high as the screen, `page.height` pixels. Put the strips below each other without a gap. `page.at` is where the asked place starts in the strip.
- Vertical Chinese and Japanese text scrolls sideways. `scrollDirection()` tells `DOWN`, `LEFT` or `RIGHT`. Then the strips are `page.width` pixels wide and go beside each other, and `page.at` counts from the edge where the strip starts.
- `onPull` is called when someone pulls up on the page. It isn't used while text scrolls.
- `another` gives a second reader of the same open book with its own screen and style, for example to show pages of a book that scrolls. Close both.
- `preview` draws a page as a smaller picture of the given width, for example to look around the book. Its height is `size / 4 / width`.

## Footnotes

```kotlin
when (val hit = reader.hit(page, x, y)) {
    is Hit.Note -> show(reader.openNote(hit.range, Screen(width, height, density), style))
}
```

- A tap on the sign of a note gives `Hit.Note`, also in older books that don't mark their notes: a short sign like `1`, `[1]` or `*` in a text that leads to a note with the same sign or with a link back.
- `PagesView.tapped` is where the tap was, to put the window beside it.
- `text` is the note without its look. `page` is where it is in the book.
- `openNote` gives a reader that holds only the note, with the look of the book. Its pages are strips below each other, see above. It gives `null` in a book with fixed pages.
- A link in the note gives a page with only `section` and `start`. Get the real one from the reader of the book: `reader.page(hit.page.section, hit.page.start)`.

## Select and mark text

```kotlin
pagesView.onSelect = { selection -> if (selection == null) hideMenu() else showMenu(selection.text, selection.areas) }
pagesView.marks = listOf(Mark(selection.range, color))
pagesView.onMark = { index, areas -> showNote(index, areas) }
```

- A long press selects a word. Two handles change the selection, also over several pages: hold a handle in the corner of the page, or at the edge when text scrolls. A selection ends with its chapter.
- `onSelect` gets the selection when the finger is lifted, and again after scrolling. It gets `null` while the text moves or a handle is held, and when the selection is gone. `areas` are the visible lines, in the coordinates of the view.
- A tap beside the selection, a turned page, new `marks`, a new style and `clearSelection()` end the selection.
- `selectionColor` is the color of the selection and its handles, as `0xRRGGBB`.
- To keep a mark, save `reader.locator(range)` and get the range back with `findLocator`.
- `onMark` gets the index of the tapped mark in `marks`. If several marks cover the place, it is the last one. A tap just beside a mark counts as well. A link in a mark still works as a link.

## Read aloud

```kotlin
val narrator = Narrator(pagesView)
narrator.onChange = { part, isPlaying -> showButtons(part, isPlaying) }
narrator.play()
```

- `Narrator` starts on the shown page and goes on until `pause()` or the end of the book. It plays the recordings of the book, if there are any, and reads the rest with a computer voice of the phone.
- It marks the spoken text in the style of the book, or in `color`, and turns or scrolls the pages along with it. When someone turns to another page, it goes on there.
- `speed` changes only the speed, not the pitch. `skip` leaves out notes and page numbers. `next()` and `previous()` go to another part, `leave()` goes to the text after a table or list.
- A tap on a sound in the text plays it. Without a `Narrator`, `onHit` gets it as `Hit.Sound`.
- Pronunciation hints of the book need the voice of Google on Android. Other voices there ignore them.
- Sounds are copied to a temporary folder while they are in use, because the players need a file. Use one `Narrator` at a time and call `close()` at the end.
- The app has to allow sound in the background (`UIBackgroundModes` on the iPhone, a media service on Android) and show the controls on the lock screen, if it wants them.

## Security

Books can't run scripts and can't reach the network or other files. Links to the web are handed to the app.

## Not supported yet

Video and scripts (their fallback is shown), and vertical and horizontal text in the same chapter (all of it goes in one direction). [SPEC.md](SPEC.md#what-is-missing-or-left-out) has the full list.
