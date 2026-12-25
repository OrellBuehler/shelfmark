# Shelfmark for iPhone and Android

Sign in to your Shelfmark server, search your library, download books and read them offline. Reading positions stay on the phone for now.

There are two readers to compare: [Readium](https://readium.org), and [our own in Rust](../reader). Switch between them under *Look* in an open book. Readium is the default.

- `shared`: Kotlin code for both apps. `library` signs in, keeps the book list in a database and downloads books. `ReaderEngine` is all the apps know about the reader.
- `androidApp`: Compose
- `iosApp`: SwiftUI
- `sample`: answers of the real server and *Alice's Adventures in Wonderland* from [Project Gutenberg](https://www.gutenberg.org/ebooks/11), for the tests

The app needs a server that signs people in itself. A server that leaves this to a proxy is not supported yet.

## Android

Needs [Rust and the Android NDK](../reader/README.md#android).

`./gradlew :androidApp:installDebug`, or install `shelfmark-android` from the `mobile` workflow run.

## iPhone

Needs Xcode, a JDK, the Android SDK, [Rust](../reader/README.md#iphone) and `brew install xcodegen`.

1. `../reader/ios/build.sh`
2. `cd iosApp && xcodegen && open Shelfmark.xcodeproj`
3. Pick your team under *Signing & Capabilities*.
4. Choose the *Release* configuration in the scheme for a fair speed test, then run it on your iPhone.

### TestFlight

The `testflight` workflow builds, signs and uploads the app after each merge that changes it. For a pull request that changes `iosApp/project.yml` or the signing, Apple only checks the app. The build number is the number of the workflow run, the version is in `iosApp/project.yml`.

- Repository secrets: `APP_STORE_CONNECT_KEY` (content of the `.p8` file, role *App Manager*), `APP_STORE_CONNECT_KEY_ID`, `APP_STORE_CONNECT_ISSUER_ID`, `IOS_DIST_CERT_P12_BASE64`, `IOS_DIST_CERT_PASSWORD`
- `iosApp/testflight/profile.mjs` gets the signing profile from Apple and makes a new one when it is missing or no longer valid. An extension needs its own app ID and profile there and in `iosApp/testflight.yml` and `iosApp/testflight/export.plist`.

## Page turn test

Open a book, tap the middle of the page, then tap the gauge. It turns 20 pages one by one, then goes back and makes 19 quick taps. If *Lost taps* is below zero, a tap turned two pages.

- *Lost taps*: quick taps that turned no page
- *Tap to new page*: time until the reader reports the new page. On Android, Readium waits a fixed 100 ms before it does that. The Rust reader reports a page as soon as it can slide in.
- *Missed frames*, *Longest frame*: measured on the app's main thread

## Tests

`./gradlew :shared:testAndroidHostTest` tests the shared code against the answers in `sample`. The server's tests fail when it answers differently; `UPDATE_SAMPLES=1 cargo test -p shelfmark-server mobile_app` in the main folder rewrites them.

The tests on the emulator and the simulator use a small stand-in server. Start it first with `python3 sample/server.py`. To try the app with it, sign in as `admin` with the password `correct horse`, at `http://10.0.2.2:8765` on the Android emulator or `http://localhost:8765` on the iPhone simulator.
