# Shelfmark for iPhone and Android

Sign in to your Shelfmark server, search your library, download books and read them offline with [Readium](https://readium.org). Reading positions stay on the phone for now.

- `shared`: Kotlin code for both apps. `library` signs in, keeps the book list in a database and downloads books. `ReaderEngine` is all the apps know about the reader, so Readium can be replaced later.
- `androidApp`: Compose
- `iosApp`: SwiftUI
- `sample`: answers of the real server and *Alice's Adventures in Wonderland* from [Project Gutenberg](https://www.gutenberg.org/ebooks/11), for the tests

The app needs a server that signs people in itself. A server that leaves this to a proxy is not supported yet.

## Android

`./gradlew :androidApp:installDebug`, or install `shelfmark-android` from the `mobile` workflow run.

## iPhone

Needs Xcode, a JDK, the Android SDK and `brew install xcodegen`.

1. `cd iosApp && xcodegen && open Shelfmark.xcodeproj`
2. Pick your team under *Signing & Capabilities*.
3. Choose the *Release* configuration in the scheme for a fair speed test, then run it on your iPhone.

## Page turn test

Open a book, tap the middle of the page, then tap the gauge. It turns 20 pages one by one, then goes back and makes 19 quick taps. If *Lost taps* is below zero, a tap turned two pages.

- *Lost taps*: quick taps that turned no page
- *Tap to new page*: time until Readium reports the new page. On Android this includes a fixed 100 ms wait inside Readium.
- *Missed frames*, *Longest frame*: measured on the app's main thread

## Tests

`./gradlew :shared:testAndroidHostTest` tests the shared code against the answers in `sample`. The server's tests fail when it answers differently; `UPDATE_SAMPLES=1 cargo test -p shelfmark-server mobile_app` in the main folder rewrites them.

The tests on the emulator and the simulator use a small stand-in server. Start it first with `python3 sample/server.py`. To try the app with it, sign in as `admin` with the password `correct horse`, at `http://10.0.2.2:8765` on the Android emulator or `http://localhost:8765` on the iPhone simulator.
