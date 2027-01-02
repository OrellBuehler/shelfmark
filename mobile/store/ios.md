# App Store Connect

The texts and answers for the iPhone app, bundle ID `ch.orellbuehler.shelfmark`. Change them here and in App Store Connect together.

## App information

- **Name:** Shelfmark: Books & Audio
- **Subtitle:** Your self-hosted library
- **Categories:** Books, then Entertainment
- **Privacy policy:** https://orellbuehler.github.io/shelfmark/privacy.html
- **Support:** https://github.com/OrellBuehler/shelfmark/issues
- **Marketing:** https://orellbuehler.github.io/shelfmark/
- **Copyright:** 2026 Orell Bühler
- **Price:** free, in every country except China mainland, which asks for a registration (ICP) of its own
- **Content rights:** the app shows content of others: covers and descriptions in *Discover* come from public catalogs

## Promotional text

```
Read and listen to the books on your own Shelfmark server. Go on where you stopped on another device, also without a connection.
```

## Description

```
Shelfmark brings the books and audiobooks from your own Shelfmark server to your iPhone.

You need a Shelfmark server to use this app. It is free, open source software that you run at home or on a server you rent. There is no Shelfmark cloud, so your library stays with you.

READ
• EPUB, PDF and comics (CBZ), also without a connection
• Fonts, text size, margins and paper colors, with a dark mode that follows your iPhone or your own times
• Search, table of contents, footnotes on the same page and page numbers that stay the same at any text size
• The time left in the chapter and in the book, from your own reading speed

LISTEN
• Audiobooks from your server or downloaded to your iPhone
• Chapters, speed and a sleep timer
• Plays in the background, with controls on the lock screen

ON YOUR APPLE WATCH
• Choose on your iPhone which audiobooks go on your watch
• Download them there and listen without your iPhone
• Chapters, speed and a sleep timer on your wrist

GO ON ANYWHERE
• Books and audiobooks open where you stopped on another device
• Highlights, notes, bookmarks, ratings and goals are the same on all your devices
• What you do without a connection is sent later

KEEP WHAT MATTERS
• Highlight in five colors, add notes and share a quote as text or as a picture
• Look up a word, translate a passage and practice the words you looked up
• Reading time, streaks, a calendar and goals

FIND YOUR NEXT BOOK
• Suggestions that match your library, and a wishlist
• Send books from your server to your e-reader

TAKE CARE OF YOUR LIBRARY
• Edit titles, authors, series, tags and covers
• Add books from your iPhone

PRIVATE
• No ads, no tracking and no purchases
• The app sends your reading data only to your own server
• The source code is public
```

## Keywords

```
ebook,epub,reader,audiobook,player,pdf,comic,cbz,library,self-hosted,server,offline,highlights,notes
```

## TestFlight

**Description**

```
Shelfmark brings the books and audiobooks from your own Shelfmark server to your iPhone. You need a Shelfmark server with your own account to sign in.
```

**What to test**

```
Sign in to your server, download a book and read it. Check that it opens at the same place on another device, and that page turns are smooth. Then play an audiobook with the screen locked. On an Apple Watch, download an audiobook and listen to it without your iPhone.
```

## Age rating

No violence, sexual content, profanity, drugs, gambling, contests, medical topics, ads, chats, dating, shared locations or public user content. The app has no built-in web browser: links open in Safari.

## App privacy

Data is not collected: the app sends data only to the server the user enters, and the developer has no access to it. This can only be answered on the website, under *App Privacy*.

## Encryption

Only the encryption that is exempt, such as HTTPS. `ITSAppUsesNonExemptEncryption` in `iosApp/project.yml` answers this for each build.

## Pictures

The `app-store` workflow makes the screenshots, the header and the picture for the search results, see [README.md](README.md). The screenshots for the Apple Watch, 416 × 496 pixels, come from the `mobile` workflow: its artifact `watch-screens` holds them in the folder `46mm`.

## CarPlay

The answers for https://developer.apple.com/contact/carplay/, category *Audio*. Once Apple agrees, add the line for the description under *LISTEN*.

**About the app**

```
Shelfmark is a free app for listening to the audiobooks on your own Shelfmark server, and for reading books. Audiobooks are streamed or downloaded to iPhone, and listening goes on where you stopped on another device. They play in the background with chapters, playback speed and a sleep timer. The app is in TestFlight and is being prepared for the App Store. Bundle ID: ch.orellbuehler.shelfmark
```

**CarPlay features**

```
Audio only. A tab bar with lists of the audiobooks in progress, all audiobooks, authors and downloaded audiobooks. Choosing an audiobook starts it where the listener stopped and opens the Now Playing screen, with 15 seconds back, 30 seconds forward, playback speed and a chapter list. No book text is shown in the car. Everything works while iPhone is locked, and downloaded audiobooks play without a connection.
```

**Description**

```
• CarPlay: go on with your audiobook in the car
```

## Review

Apple signs in to the [demo server](../../demo/README.md#demo-server) at https://shelfmark-review.orellbuehler.ch. The user name is `reviewer`. The password is only in App Store Connect and in the settings of the server. Restart the server before you submit a version, so that the reading times are up to date.

```
Shelfmark is the app for a self-hosted server, so it needs a server address, a user name and a password. Please use the demo server:

Server address: https://shelfmark-review.orellbuehler.ch
User name and password: the demo account given above

It holds free books from Project Gutenberg and free audiobooks from LibriVox. The account is an admin, so every part of the app is open. The demo server starts again with a new library once a week. If the app asks for the password again, please sign in once more.

READ: open "Pride and Prejudice" in the library and tap "Read on". Tap the middle of the page for the menus.
LISTEN: open "Alice's Adventures in Wonderland" and tap "Listen on". It goes on with the screen locked.
APPLE WATCH: sign in on the iPhone first. The watch app then shows the audiobooks by itself.
INSIGHTS: the reading times, streaks and goals of the demo account.
HTTP: many people run their server at home without a certificate, so the app also accepts http addresses.
```
