# Shelfmark for iPhone and Android

A reader prototype to judge page turns before the full app is built. It has two readers to compare: [Readium](https://readium.org), and [our own in Rust](../reader). Switch between them under *Look*. Readium is the default.

It opens EPUB files from the phone and does not talk to a Shelfmark server yet.

- `shared`: Kotlin code for both apps. `ReaderEngine` is all the apps know about the reader.
- `androidApp`: Compose
- `iosApp`: SwiftUI
- `sample`: *Alice's Adventures in Wonderland* from [Project Gutenberg](https://www.gutenberg.org/ebooks/11), copied into the app on first start

## Android

Needs [Rust and the Android NDK](../reader/README.md#android).

`./gradlew :androidApp:installDebug`, or install `shelfmark-android` from the `mobile` workflow run.

## iPhone

Needs Xcode, a JDK, the Android SDK, [Rust](../reader/README.md#iphone) and `brew install xcodegen`.

1. `../reader/ios/build.sh`
2. `cd iosApp && xcodegen && open Shelfmark.xcodeproj`
3. Pick your team under *Signing & Capabilities*.
4. Choose the *Release* configuration in the scheme for a fair speed test, then run it on your iPhone.

## Page turn test

Open a book, tap the middle of the page, then tap the gauge. It turns 20 pages one by one, then goes back and makes 19 quick taps. If *Lost taps* is below zero, a tap turned two pages.

- *Lost taps*: quick taps that turned no page
- *Tap to new page*: time until the reader reports the new page. On Android, Readium waits a fixed 100 ms before it does that. The Rust reader reports a page as soon as it can slide in.
- *Missed frames*, *Longest frame*: measured on the app's main thread
