# Shelfmark for iPhone and Android

Sign in to your Shelfmark server, download books and audiobooks, and read and listen offline. The app opens a book where you stopped last, on the phone, the Kindle or the web, and sends its own place and reading time to the server, later if there is no connection.

*Home* starts with the books and audiobooks you are in the middle of and opens them where you stopped. Below are your reading time today, the next volumes of your series, the books you want to read, new books and audiobooks.

*Library* shows everything, only ebooks or only audiobooks, as covers or as a list. Filter it by what you want to read, are reading, have read or have downloaded, search it, or browse it by author, series, tag and saved search. *Search inside the books* finds a sentence or a few words in the text of all books on the server and opens the book there.

*Insights* shows your goals, the time and pages of each week, month and year, a calendar, the days of the week you read most on, and the books you spent most time with.

On Wi-Fi the app downloads the books you are reading and the next volume of their series, and removes them a day after you finish them. *Downloads* in the settings switches this off, shows how much space the books take and removes them.

It reads EPUB, PDF and comics as CBZ. EPUBs open in [our own reader](../reader), which is written in Rust. PDFs are drawn by [PDFium](https://pdfium.googlesource.com/pdfium/) on Android and by PDFKit on the iPhone.

Audiobooks play from the server or from a download, in the background and with controls on the lock screen: chapters, speed, 15 seconds back, 30 seconds forward, a sleep timer and bookmarks. Android plays them with [Media3](https://developer.android.com/media/media3), the iPhone with AVFoundation. The place and the bookmarks are shared like those in a book, and the time you listen counts in the insights.

[In the car](#car), Android Auto and CarPlay show the audiobooks you are in the middle of, all of them, by author and the downloaded ones, and play them with chapters and speed.

The *Apple Watch* app downloads audiobooks to the watch and plays them there, also without the iPhone. It comes with the iPhone app and signs in with the account of the iPhone. You choose the audiobooks for the watch on the iPhone, under *Settings*, *Apple Watch* or on the page of a book, or on the watch itself. Both show which ones are downloaded. Downloads go on with the screen off. It has chapters, speed, a sleep timer and bookmarks, and shares the place like the phone apps. When there is no connection, it sends the place later.

Pull a page of an EPUB up, or the bar at the bottom of any open book, to look around: the pages show up small, to leaf through or to reach with the slider. Tap one to read there, or go back to the page you were on. A tap on the sign of a footnote opens the note in a small window beside it.

Highlights, notes, bookmarks, looked-up words, ratings and reading goals are the same as on the web and the Kindle. *Home* brings back one old highlight each day, and *See all* there, or *Highlights* in the insights, opens the highlights and notes of all books with a search. This works without a connection. *Discover* suggests books and keeps the wishlist, and *Devices* sends books to e-readers. An admin can edit and delete books, look up their details, and add files from the phone or from another app.

Paper, text, scrolling, the line at the bottom of the page and how pages turn are set in *Settings*, *Reader*, or while reading. The settings are kept on the phone and synced with the account, so every phone reads the same way. A phone that was offline sends its changes later, and the newest change of each setting wins.

*Appearance* in the settings has the color themes of the web, light or dark. The choice is shared with your account, unless you keep it for the phone only.

*Remind me to read* shows a notification at a time you choose, on days when you have neither read nor listened. Android asks the server first, so reading on the Kindle or the web counts too. The iPhone only knows what the app has seen the last time it was open or refreshed in the background.

Two widgets for the home screen: *Current book* shows how far you are and opens the book or audiobook there, *Reading today* shows your reading time, your daily goal and how many days in a row you have read. The wide *Current book* has both, and on the iPhone *Reading today* also fits on the lock screen. They follow what you do in the app at once. What you read on the Kindle or the web comes in about once an hour, on the iPhone when iOS lets the app refresh in the background.

*Read aloud*, at the bottom of an open EPUB, reads the book with a voice of the phone from the page you are on. It marks the sentence, turns the pages and goes on with the screen off, with controls on the lock screen. The reading timer pauses it, and the time counts as reading time.

The settings, behind the icon at the top of *Home*, also change your password and list where you are signed in. Admins also manage users and audiobook folders there. On Android you can connect Audible too: sign in with your Amazon account, then add the audiobooks you own. The iPhone app leaves this to the web, because [Apple's rules](https://developer.apple.com/app-store/review/guidelines/#5.2.3) don't allow it.

- `shared`: Kotlin code for both apps. `library` signs in, keeps the book list in a database, downloads books, shares reading places and times, and runs the audiobook player. `ReaderEngine` is all the apps know about the reader.
- `androidApp`: Compose
- `iosApp`: SwiftUI, with the watch app in `ShelfmarkWatch`. The widgets are a target of their own, `ShelfmarkWidgets`. The app writes what they show into the keychain, which both can read: sharing files needs an app group, and Apple has no API to set one up for TestFlight.
- `sample`: answers of the real server and *Alice's Adventures in Wonderland* from [Project Gutenberg](https://www.gutenberg.org/ebooks/11), with a made-up PDF, comic and audiobook, for the tests

*Sign in with a passkey* opens the server in the browser, because an app can only use passkeys itself for addresses that are built into it. The page hands a code back to the app through `shelfmark://signed-in`, which the app exchanges for its own sign-in together with a secret that never leaves it.

The app needs a server that signs people in itself. A server that leaves this to a proxy is not supported yet.

The watch app gets its sign-in from the iPhone app through WatchConnectivity and uses the same session, so signing out on the iPhone also empties the watch.

The iPhone keeps what you choose for the watch as orders with a number, and sends all open ones each time (`WatchShelf.kt`). The watch carries them out, and answers with its audiobooks and the number of the last order it has done. So nothing gets lost when the watch is off, and only the watch says what is on it.

## Android

Needs [Rust and the Android NDK](../reader/README.md#android).

`./gradlew :androidApp:installDebug`, or install `shelfmark-android` from the `mobile` workflow run.

There are no Android releases yet. A release workflow has to raise the `versionCode` in `androidApp/build.gradle.kts` by itself, as [TestFlight](#testflight) does with the build number.

## iPhone

Needs Xcode 27 on a Mac with an Apple chip, a JDK, the Android SDK, [Rust](../reader/README.md#iphone) and `brew install xcodegen`.

1. `../reader/ios/build.sh`
2. `cd iosApp && xcodegen && open Shelfmark.xcodeproj`
3. Pick your team under *Signing & Capabilities*.
4. Choose the *Release* configuration in the scheme for a fair speed test, then run it on your iPhone.

### TestFlight

The `testflight` workflow builds, signs and uploads the app after each merge that changes it. For a pull request that changes `iosApp/project.yml` or the signing, Apple only checks the app. The version is that of the [server](#version), and the build number is the number of the workflow run, so several builds can have the same version. Once a version is in the App Store, Apple takes no more builds of it, so the next upload needs a new version.

- Repository secrets: `APP_STORE_CONNECT_KEY` (content of the `.p8` file, role *App Manager*), `APP_STORE_CONNECT_KEY_ID`, `APP_STORE_CONNECT_ISSUER_ID`, `IOS_DIST_CERT_P12_BASE64`, `IOS_DIST_CERT_PASSWORD`
- `iosApp/testflight/export.plist` lists the app IDs with the names of their signing profiles. `iosApp/testflight/profile.mjs` gets the profiles from Apple, registers an app ID that is new, and makes a new profile when it is missing or no longer valid. An extension needs an entry there and a target in `iosApp/testflight.yml`.

## Car

Both apps get their lists from `Car` in `shared`.

**Android Auto** browses and plays through `ListeningService`. It also takes a spoken title or author, and goes on with the last audiobook when the car asks for it. It only shows apps from Google Play, so for any other build open the Android Auto settings on the phone, tap *Version and permission info* ten times, then switch on *Unknown sources* under *Developer settings* in the menu. [Google's guide](https://developer.android.com/training/cars/testing/dhu) shows how to try it without a car.

**CarPlay** (`CarScene.swift`) needs Apple's permission for audio apps. The texts for the [request](https://developer.apple.com/contact/carplay/) are in [`store/ios.md`](store/ios.md#carplay). Until then CarPlay does not show the app, and nothing else changes. Once Apple agrees:

1. Switch CarPlay on for the app ID under [Identifiers](https://developer.apple.com/account/resources/identifiers/list). The next `testflight` run then makes a new signing profile, because this makes the old one invalid.
2. Add `com.apple.developer.carplay-audio: true` to the entitlements of the app in `iosApp/project.yml`. Doing this earlier breaks the signing.

The simulator of Xcode 27 has no CarPlay screen. To try it without a car, connect an iPhone to the Mac and open *CarPlay Simulator* from the Additional Tools for Xcode.

## Version

The apps, the server and the desktop app have the same version. A release raises it in `Cargo.toml`, `package.json`, `src-tauri/tauri.conf.json`, `androidApp/build.gradle.kts` and `iosApp/project.yml`, and a test of the server fails when they differ. The settings of the app show its own version and that of the server, and say which one to update when they are not the same.

## Server API

`docs/openapi.json` describes the server's API. It is written from the server's code, and the server's tests fail when it is out of date or when an answer does not match it. After a change, run `cargo run -p shelfmark-server openapi > docs/openapi.json` in the main folder.

The build generates the Kotlin client in `shared` from this file, so the app does not compile when the two do not fit.

The API has a version in its paths, `/api/v1/…`. Paths without a version are version 1 too, for apps installed before there were versions. A version never changes in a way that an installed app does not understand, however old the app is. The `api` workflow compares the file with the one in `main` and fails when a pull request does that, without a way around it.

- A new operation, a new optional field in a request, and a new field in an answer are fine. Name the new field in `#[schemars(transform = later([…]))]`, which marks it as optional, because the app also has to work with servers that do not send it yet.
- Anything else, such as another type, a missing field or a new value in a list of fixed values, needs a new operation under `/api/v2/…`. The old one stays.

The app asks for `/api/v1/…` first. A server up to 1.14.0 does not know these paths, so the app then uses the ones without a version.

## Tests

`./gradlew :shared:testAndroidHostTest` tests the shared code against the answers in `sample`. The server's tests fail when it answers differently; `UPDATE_SAMPLES=1 cargo test -p shelfmark-server mobile_app` in the main folder rewrites them.

The tests on the emulator and the simulator use a small stand-in server. Start it first with `python3 sample/server.py`. The tests of the watch app give it a signed-in account in `ACCOUNT` and the orders of the iPhone in `ORDERS`. The tests of the iPhone app give it the answer of a watch in `WATCH`. Only debug builds read these. To try the app with it, sign in as `admin` with the password `correct horse` and the code `123456`, at `http://10.0.2.2:8765` on the Android emulator or `http://localhost:8765` on the iPhone simulator.
