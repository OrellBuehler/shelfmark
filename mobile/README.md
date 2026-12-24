# Shelfmark for iPhone and Android

A reader prototype to judge page turns with [Readium](https://readium.org) before the full app is built. It opens EPUB files from the phone and does not talk to a Shelfmark server yet.

- `shared`: Kotlin code for both apps. `ReaderEngine` is all the apps know about the reader, so Readium can be replaced later.
- `androidApp`: Compose
- `iosApp`: SwiftUI
- `sample`: *Alice's Adventures in Wonderland* from [Project Gutenberg](https://www.gutenberg.org/ebooks/11), copied into the app on first start

## Android

`./gradlew :androidApp:installDebug`, or install `shelfmark-android` from the `mobile` workflow run.

## iPhone

Needs Xcode, a JDK, the Android SDK and `brew install xcodegen`.

1. `cd iosApp && xcodegen && open Shelfmark.xcodeproj`
2. Pick your team under *Signing & Capabilities*.
3. Choose the *Release* configuration in the scheme for a fair speed test, then run it on your iPhone.

## Page turn test

Open a book, tap the middle of the page, then tap the gauge. It turns 20 pages one by one, then goes back and turns 19 with quick taps:

- *Lost taps*: quick taps that turned no page. A number below zero means that one tap turned two pages.
- *Tap to new page*: time until Readium reports the new page. On Android this includes a fixed 100 ms wait inside Readium.
- *Missed frames*, *Longest frame*: measured on the app's main thread
