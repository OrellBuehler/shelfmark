<div align="center">

<img src="assets/icon.svg" width="96" alt="">

# Shelfmark

**A fast, modern ebook library manager that opens your calibre library in place.**

[![Release](https://img.shields.io/github/v/release/OrellBuehler/shelfmark?color=0D5E42&label=release)](https://github.com/OrellBuehler/shelfmark/releases)
[![License](https://img.shields.io/badge/license-GPL--3.0--or--later-EB6528)](LICENSE)
![Platforms](https://img.shields.io/badge/platforms-Windows%20%C2%B7%20macOS%20%C2%B7%20Linux%20%C2%B7%20iPhone-111E18)
![Built with](https://img.shields.io/badge/built%20with-Rust%20%C2%B7%20Tauri%20%C2%B7%20Svelte-0D5E42)

[Website](https://orellbuehler.github.io/shelfmark/) · [Download](https://github.com/OrellBuehler/shelfmark/releases) · [Report a bug](https://github.com/OrellBuehler/shelfmark/issues)

<a href="https://apps.apple.com/app/id6852149519"><img src="docs/app-store.svg" height="44" alt="Download on the App Store"></a>

<picture>
  <source media="(prefers-color-scheme: dark)" srcset="docs/screenshots/library-dark.webp">
  <img src="docs/screenshots/library-light.webp" alt="Shelfmark library with a cover grid, side menu and book details panel">
</picture>

</div>

## Why Shelfmark

Shelfmark reads and writes calibre's `metadata.db` and folder layout directly. There is nothing to import or migrate: point it at the library you already have, and keep using calibre next to it whenever you like.

Reading positions, highlights and notes are stored in a separate `shelfmark.db` next to `metadata.db`, so calibre's own data stays as calibre expects it. Before a new version changes the layout of `shelfmark.db` or the server's `accounts.db`, it first writes a copy next to it, named like `shelfmark.db.backup-reading-v2` after the layout it holds, and keeps the newest three. If the copy cannot be written, the database is left as it is and the error is shown.

## Features

| | |
|---|---|
| **Library** | Cover grid and table view, calibre search syntax (`tags:fantasy and rating:>=4`), browser for authors, series, tags, publishers, languages and formats, saved searches, and a search inside the text of all books |
| **Metadata** | Edit one book or many at once, read embedded metadata from EPUB and PDF, download metadata and covers from Open Library and Google Books |
| **Discover** | Suggestions from your own library (the next volume of your series, titles similar to books you liked, more and new books from your authors, popular books in your tags), plus what is trending on Open Library, the Apple Books charts for your country, what sells on Audible, recent award winners and free classics from Project Gutenberg that are added with one click, without the titles you already own; search the catalogs, keep a wishlist that drops books once they are in your library and hide what does not interest you |
| **Reader** | EPUB, MOBI, AZW3, FB2, CBZ and PDF with highlights, notes, bookmarks, in-book search and light, sepia and dark themes |
| **Highlights** | Everything you marked or noted in one place, across all books: search it, open the book at the passage, and get an old highlight back each day |
| **Themes** | Spruce, Cobalt, Mulberry, Amber, Paper and E-ink, each light and dark, saved with your account on a server |
| **Devices** | Send books to Kobo, Kindle, PocketBook and Tolino readers over USB or to any folder, convert EPUB to AZW3 for Kindle, cut the borders off scanned pages, copy books from a device back into the library |
| **Scanned PDFs** | Turn a PDF, scanned or not, into an EPUB with text that fits any screen, using text recognition that runs on your own computer |
| **Audiobooks** | Index audiobook folders in place (Libation layout, chapter-split books, M4B and MP3) or keep them inside the library, see which titles you own as ebook, audiobook or both, search by narrator and length, copy or move audiobooks between locations with verification, download the Audible titles you own as M4B, upload M4B and MP3 files and get one M4B with chapters found from the recording and the EPUB, play them in Shelfmark or, from the server, in apps made for Audiobookshelf such as Prologue |
| **File names** | Name the folders and files of ebooks and audiobooks with your own template, such as `{author}/{series}/{series_index:00} - {title}`, see every change before it happens, and keep using calibre |
| **Reading** | Reading and listening time, pages, streaks and finished books on the Reading page, in total and by device, with goals for books a year, time a month, time and pages a day and days a week |
| **Server** | The same interface for everyone at home with an account each: send books to a Kindle over Wi-Fi, sync positions, highlights, statistics and reader settings with KOReader, preview its screen, see and tidy what is on the device, browse over OPDS, and let AI assistants work with the library through MCP |
| **iPhone app** | Your library in your pocket: read EPUB, PDF and comics and listen to audiobooks from your server, also without a connection, and go on where you stopped on another device |

<table>
  <tr>
    <td width="50%"><img src="docs/screenshots/audiobooks-light.webp" alt="Audiobooks with the player"></td>
    <td width="50%"><img src="docs/screenshots/discover-dark.webp" alt="Discover page"></td>
  </tr>
  <tr>
    <td width="50%"><img src="docs/screenshots/reader-light.webp" alt="Reader"></td>
    <td width="50%"><img src="docs/screenshots/edit-dark.webp" alt="Edit metadata dialog"></td>
  </tr>
  <tr>
    <td width="50%"><img src="docs/screenshots/reading-light.webp" alt="Reading page with goals"></td>
    <td width="50%"><img src="docs/screenshots/server-devices-dark.webp" alt="Devices page with each reader's sleep screen and the shared reader settings"></td>
  </tr>
</table>

### Keyboard

| Key | Action |
|---|---|
| <kbd>/</kbd> or <kbd>Ctrl</kbd>+<kbd>F</kbd> | Search |
| <kbd>Enter</kbd> | Read the selected book |
| <kbd>Space</kbd> | Play or pause the audiobook player |
| <kbd>E</kbd> | Edit metadata |
| <kbd>I</kbd> | Toggle the details panel |
| <kbd>Ctrl</kbd>+<kbd>B</kbd> | Collapse the side menu |
| <kbd>Ctrl</kbd>+<kbd>A</kbd> | Select all |
| <kbd>Delete</kbd> | Delete the selected books |

### Reading

A book opens where you read last, on whichever device that was, and the reader says so: "Continued from Kindle", with a button back to where this browser was. A tab you left open catches up when you return to it. Without a connection, positions, reading time, highlights and bookmarks wait in the browser and are sent once the server can be reached again; they count for the time you read. Highlights and notes are the same in every browser and in KOReader.

The Highlights page lists the highlights and notes of all your books. The search looks at the text, your note, the chapter, the title and the author. At the top is one highlight a day, taken from those older than a month; the apps show the same one on *Home*.

Time in the reader counts on the Reading page by KOReader's rules: a page counts from 5 seconds up to 2 minutes. Pages are those of your Kindle for the same book, or 1,500 characters each. A book you start is marked as reading, and on the last page you can mark it as read and rate it.

### Searching inside the books

Type a sentence or a few words into the library search and choose **Inside the books** to find the passages that have them, in whichever book they are. A passage opens the reader there, with the words marked. Capitals, accents and punctuation don't matter, the last word can be incomplete, and a sentence you only half remember finds what comes closest.

EPUB, KEPUB and PDF files are searched, scans only if they contain recognized text. For that Shelfmark reads the text of each book once, in the background, when you open the library after adding or changing books, and keeps it in its own cache folder and not in the library. That takes about as much space as the text itself, around 0.5 MB for a novel.

## Audiobooks

Add an audiobook location in the settings. Shelfmark supports two ways of storing them, and both can be used at once:

- **Separate folder**: point Shelfmark at an existing folder, such as the one Libation downloads to. Files are indexed where they are, and not moved or renamed unless you turn that on.
- **Inside the library**: audiobooks live in an `Audiobooks` folder next to your ebooks. calibre ignores it, but its Check Library tool lists `Audiobooks` and `shelfmark.db` as unknown items; add both to "Names to ignore" there.

If the desktop app and the server share one library folder, each keeps its own path to an audiobook location. A location added on Windows as `T:\`, for example, is marked as not usable on the server until you choose its folder there, such as `/audiobooks`.

Ebooks and audiobooks of the same title are paired automatically by identifier or by title and author, and can be linked or unlinked by hand. The search understands `audio:true`, `ebook:false`, `narrators:"Name"`, `duration:>10` (hours) and `downloaded:false`.

Downloaded audiobooks play in Shelfmark itself, on the desktop and in the browser: choose **Play** in the details panel, or click a chapter to start there. The player bar at the bottom shows the current chapter and has a chapter list, 15 and 30 second skips, playback speed, a sleep timer and bookmarks. Shelfmark remembers where you stopped in each book, and the media keys and your system's media controls work too. Time you spend listening shows on the Reading page next to your reading time and counts towards your streak and your time goals. Chapters come from the M4B file itself, from a Libation `.json` or from a `.cue` file; a book made of several files gets one chapter per file. To use another player instead, choose **Open in another player** on the desktop, or **Download audiobook** in the browser. Titles that are only on Audible must be downloaded before they play.

The web version can also take audiobooks by upload. An admin chooses **Add books** and picks M4B or MP3 files, or drops them on the window. MP3 files are joined in the order of their names into one M4B file with the cover, title and author; an M4B stays as it is, and chapters it already has are kept. They are saved to a location that has "Shelfmark may add files here" turned on. Large files go up in parts, so a lost connection does not start them over. **Convert to M4B** in the details panel does the same for MP3 audiobooks you already have; their MP3 files move to a hidden folder `.originals` beside the M4B unless you choose to delete them.

Where chapters are missing, the server finds them. With the matching EPUB in the library it listens to short parts of the recording, looks them up in the text of the EPUB and sets each chapter to the pause before its first words, under the title from the table of contents. Without an EPUB it listens for spoken headings such as "Chapter 5", and if there are none, every MP3 file becomes a chapter. Starts it is not sure of are marked; **Edit chapters** plays each one and changes titles and times, and **Find chapters** searches again. The speech recognition (Whisper, about 90 MB) is downloaded to the server on first use, and the recording never leaves it. An audiobook of ten hours takes about 10 to 15 minutes on four cores. Outside the Docker image, the server needs FFmpeg for this.

If [Libation](https://github.com/rmcrackan/Libation) is installed, Shelfmark can copy Libation's sign-in into its own settings and read your Audible library with it, listing the titles you own but have not downloaded. Once copied, syncing and downloading no longer need Libation. Signing in to a new account still happens in Libation, and sign-ins that Libation stores encrypted are not supported.

Titles you own but have not downloaded can be downloaded from Shelfmark: choose **Download** in the details panel or in the right-click menu, which also works on a whole selection. Shelfmark saves each title as a plain M4B file with its chapters and tags. Downloads go one at a time through a queue you can watch, cancel and retry from the side menu. They are saved to an audiobook location that has "Shelfmark may add files here" turned on; if you have several, pick the one to use under Settings, Audible, Download folder. If Audible limits how many titles an account can download, Shelfmark says so and stops until you try again later.

## File names

calibre names the folders and files of ebooks after the title and author. Under Settings, File names, an admin can choose other names for ebooks and audiobooks, with a template made of placeholders and `/` between folders. Examples with your own books show the result while you type.

- **Ebooks**, such as `{author}/{series} {series_index:00} - {title} ({id})/{title} - {author}`. New books, added formats and edited books get these names right away. calibre keeps working with the library: it needs two folders, the second one ending in `({id})`, so every template has those. If you change a title or author in calibre, calibre gives that book its own names again.
- **Audiobooks**, such as `{author}/{series}/{series_index:00} - {title}/{title}`. Turn the names on for each location that should use them. Every scan then renames what is new or changed there, once a folder has been left alone for a minute, and downloads and copies get the right name from the start. Covers and other files in the folder of an audiobook move with it, and the files of one audiobook get a track number. Leave a location off if another app, such as Libation, manages its files.

A value that is missing takes the separators around it along, and a folder without any value is left out. Text between `<` and `>` is only used when every value inside is known, as in `{title}< (read by {narrator})>/{title}`. Zeros after a colon pad a number: `{series_index:00}` turns 2 into 02.

**Rename existing files** lists every change before anything happens. Audiobooks stay as they are, with the reason, when their title is known only from the folder name. Choosing calibre's own names and renaming again brings the old ebook names back.

| Placeholders | |
|---|---|
| Both | `{title}` `{author}` `{authors}` `{series}` `{series_index}` `{year}` `{publisher}` `{language}` `{isbn}` |
| Ebooks | `{title_sort}` `{author_sort}` `{id}` |
| Audiobooks | `{subtitle}` `{narrator}` `{narrators}` `{asin}` `{track}` |

## Converting PDFs to EPUB

Choose **Convert to EPUB** in the details panel, or **Convert PDF to EPUB** in the right-click menu, for a book that has a PDF. Shelfmark reads the text of each page with its fonts and colors from the file, or recognizes it if the page is a scan, puts columns and boxes in reading order, leaves out repeated headers and page numbers, and adds the result to the book as an EPUB. Chapters get headings and a table of contents, and bold, italic and colored text, lists, numbered items, boxes and tables stay as they are in the book. Photos, drawings and charts are cut out and kept with their captions. The PDF stays.

Small, blurred or light text can be read wrong or missed. **Check the EPUB** in the details panel opens each of these spots with the original page beside the text. You can correct and format the text, change its type and order, add what is missing and describe pictures. **Save** writes the corrections into the EPUB without reading the PDF again. Converting the PDF again replaces them.

**Read again** on the same screen is off until you set up a model that can see pictures under Settings, PDF conversion. It sends only the pages with open spots to that model and puts the corrected words into the text for you to check. You can set up both kinds and choose each time:

- **Claude** with your own Anthropic API key. Shelfmark shows the cost first, about $0.05 for each page.
- **Another model** on any server that offers the OpenAI API, such as Ollama, LM Studio, llama.cpp, vLLM, OpenRouter or OpenAI. Enter the address, for example `http://localhost:11434/v1`, the model and, if the server needs one, an API key. Before saving, Shelfmark shows the model a test picture to see if it can read it. A page needs a context length of about 8,000 tokens. Ollama starts with 4,000 on most computers, so raise it with `OLLAMA_CONTEXT_LENGTH=8192` or in its settings. If Shelfmark runs in Docker, `localhost` is the container, so enter the address of the computer instead.

Everything else runs on your own computer and no page leaves it. The first conversion downloads the text recognition (about 180 MB): [ONNX Runtime](https://onnxruntime.ai) and the [PaddleOCR](https://github.com/PaddlePaddle/PaddleOCR) models. A conversion needs about 2 GB of free memory, and a scanned book of 200 pages takes several minutes. PDFs that contain their text are converted faster, and their code listings keep their lines and indents. It works on Windows and Linux with a 64-bit Intel or AMD processor, on Linux with a 64-bit ARM processor and on every Mac with macOS 13 or later. On the server, admins can convert books, and the downloaded files are kept in the data folder.

## Install

Installers for Windows, macOS and Linux, plus a portable Windows build, are attached to each [release](https://github.com/OrellBuehler/shelfmark/releases).

Shelfmark checks the GitHub releases for a new version on startup and offers to install it. To check by hand, open Settings and click **Check for updates**. The portable Windows build cannot replace itself and links to the download page instead.

To use Google Books as a metadata source, set `SHELFMARK_GOOGLE_BOOKS_KEY` to your API key.

### iPhone

[Shelfmark for iPhone](mobile/README.md) is free in the [App Store](https://apps.apple.com/app/id6852149519). It needs iOS 18 and an account on your own [Shelfmark server](#self-hosting).

<img src="docs/screenshots/iphone.webp" alt="Three iPhones on a bookshelf with the library, a page of a book and the audiobook player">

## Self-hosting

`shelfmark-server` serves the same interface over HTTP, with an account for each person who uses it. It opens a single library, creating it if the folder holds none, and runs on Linux, most easily in Docker.

```sh
docker run -d --name shelfmark -p 127.0.0.1:8080:8080 \
  -v /srv/books:/library -v shelfmark-data:/data -v /srv/audiobooks:/audiobooks \
  ghcr.io/orellbuehler/shelfmark:latest
docker logs shelfmark
```

The image is published for `linux/amd64` and `linux/arm64` with every release, tagged `latest`, its version (such as `1.5.1`) and its minor version (such as `1.5`). To build it yourself instead, run `docker build -t shelfmark-server .` and use `shelfmark-server` as the image.

The log shows a one-time setup code. Open the server in a browser and enter the code with a name and password for the first admin (see Accounts below). To create that admin from a secret instead, set `SHELFMARK_PASSWORD_FILE` to a file holding its password (`-e SHELFMARK_PASSWORD_FILE=/run/shelfmark-password -v "$PWD/shelfmark-password.txt:/run/shelfmark-password:ro"`); the admin is then called `admin` unless `SHELFMARK_ADMIN_USER` says otherwise.

This publishes the port on 127.0.0.1 only. To use the server from other machines, put a reverse proxy that terminates HTTPS (Caddy, nginx, Traefik) in front of it instead of publishing the port more widely. Files are uploaded in parts of 32 MB, so the proxy must let requests of that size through (`client_max_body_size 40m;` in nginx). `docker-compose.example.yml` does the same with Compose. The image runs as user 1000, so the mounted folders must be writable by that user. Without Docker, build the interface and the server and point the server at them:

```sh
bun install && bun run build
cargo build --profile server -p shelfmark-server
SHELFMARK_LIBRARY=~/Books SHELFMARK_DATA_DIR=~/.local/share/shelfmark-server \
  target/server/shelfmark-server
```

| Variable | Default | Meaning |
|---|---|---|
| `SHELFMARK_LIBRARY` | required (`/library` in the image) | The library folder, in calibre's layout; created if missing |
| `SHELFMARK_DATA_DIR` | required (`/data`) | Accounts and sessions (`accounts.db`), settings, the cover cache and uploads in progress |
| `SHELFMARK_MEDIA_ROOTS` | none (`/audiobooks`) | Folders that may be chosen as audiobook locations or transfer targets, separated by `:` (`;` on Windows). The library folder is always allowed |
| `SHELFMARK_BIND` | `0.0.0.0:8080` | Address and port to listen on |
| `SHELFMARK_STATIC_DIR` | `./build` (`/app/build`) | The built interface |
| `SHELFMARK_PASSWORD` | | Creates the first admin from this password, at least 12 characters, when the server starts without accounts. Ignored once accounts exist |
| `SHELFMARK_PASSWORD_FILE` | | A file holding that password instead; a trailing newline is ignored |
| `SHELFMARK_ADMIN_USER` | `admin` | The name of the admin created from `SHELFMARK_PASSWORD`. With `SHELFMARK_AUTH=proxy` there is no default: set, only this user name becomes an admin when it first appears; unset, the first user to appear becomes the admin |
| `SHELFMARK_INSECURE_COOKIE` | `0` | `1` leaves `Secure` off the session cookie, for plain HTTP on a network you trust |
| `SHELFMARK_AUTH` | `password` | `password` signs people in with their accounts. `proxy` takes the user from a header set by a reverse proxy that authenticates users itself; read the warning below first |
| `SHELFMARK_PROXY_USER_HEADER` | `Remote-User` | With `SHELFMARK_AUTH=proxy`: the request header that names the signed-in user |
| `SHELFMARK_PROXY_SECRET` | | With `SHELFMARK_AUTH=proxy`: a secret of at least 32 characters that the proxy must send as the `X-Shelfmark-Proxy-Secret` header |
| `SHELFMARK_MAX_UPLOAD_MB` | `4096` | Largest file an admin can upload. Members can upload files of up to 1 MB, enough for an Audible sign-in file |
| `SHELFMARK_FFMPEG` | `ffmpeg` | The FFmpeg program that reads and converts uploaded audiobooks. The image contains one |
| `SHELFMARK_GOOGLE_BOOKS_KEY` | | Google Books API key, as on the desktop |
| `SHELFMARK_SMTP_HOST` | | Mail server for Send to Kindle email. Unset, sending by email is off |
| `SHELFMARK_SMTP_PORT` | `587`, `465` or `25` | Its port; the default follows `SHELFMARK_SMTP_SECURITY` |
| `SHELFMARK_SMTP_SECURITY` | `starttls` | `starttls`, `tls` (TLS from the first byte) or `none` (no encryption, for a relay on the same machine) |
| `SHELFMARK_SMTP_USER` | | User name for the mail server, together with a password |
| `SHELFMARK_SMTP_PASSWORD` | | Its password; `SHELFMARK_SMTP_PASSWORD_FILE` names a file holding it instead |
| `SHELFMARK_SMTP_FROM` | required with a host | The address Kindle mail is sent from, such as `Shelfmark <books@example.org>` |

### Accounts

Every person has an account with a name (1 to 64 characters, unique without regard to case) and a password of at least 12 characters, stored as an Argon2id hash. There are two roles. A member can browse and read the library, keep reading progress, annotations, ratings and a read, reading or want-to-read status of their own, connect their own Audible account, sync and download from it, and keep their own interface settings. An admin can do all that, and also change the library, upload files, manage audiobook locations, and manage accounts in the interface: create users, change roles, set passwords, disable and delete users. Members get "This needs an admin account" (status 403) for the rest. Reading state, ratings, annotations and Audible connections are separate for each person, while the books themselves are shared. The titles a person syncs from Audible are theirs alone, even when two people use the same Audible account; the files they download go to the shared audiobook folder and stay there. Deleting a user deletes their reading progress, annotations, ratings and status, their interface settings and sessions, the titles synced from their Audible account and their Audible connection, and stops their running jobs; disabling a user, or taking away their admin role, also stops their running jobs. There is always at least one enabled admin: the last one cannot be demoted, disabled or deleted.

When the server starts without any accounts and without `SHELFMARK_PASSWORD`, it prints a one-time setup code such as `K7QD-4WMX-H2PA-TGNB` to its log (`docker logs shelfmark`). The first visit to the server asks for this code, a name and a password and creates the first admin. A wrong code counts as a failed sign-in attempt. The code works once, only while no account exists, and is forgotten when the server stops; a new one is printed on the next start.

Upgrading from the single password keeps working: if `SHELFMARK_PASSWORD` or `SHELFMARK_PASSWORD_FILE` is still set, the first start of a version with accounts creates the admin from that password and hands it the reading progress, annotations, ratings and Audible connection the single user had. Sign in as `admin` (or `SHELFMARK_ADMIN_USER`) with the old password; browsers sign in again once. The hand-over happens once the server has an enabled admin, always to the admin with the lowest id, and is remembered in `accounts.db` only after it worked. If it fails, for example because the disk is full, the server logs it and tries again at the next start and, while it is still pending, whenever an admin makes a request. After that the variable is ignored, so changing the password there does nothing: change it in the interface, and remove the variable if you like.

`accounts.db` in `SHELFMARK_DATA_DIR` holds the accounts, password hashes, sessions and interface settings. Back it up together with the library, which holds the reading data (`/data` and `/library` in the image). Keep that backup private: the keys of the authenticator apps are in it as they are, because the server needs them to check a code. The session key and sign-out record of earlier versions, `session.key` and `session.revoked`, are no longer used and can be deleted.

The session cookie is always marked `Secure`, so browsers only send it back over HTTPS (Chrome and Firefox also over `http://localhost`). Signing in over plain HTTP from another machine therefore does not last: the sign-in appears to succeed, but the next request is signed out again. Only set `SHELFMARK_INSECURE_COOKIE=1` if you must run without HTTPS on a network you trust. A sign-in is a random token that lasts 30 days from its last use; the server stores only a hash of it. Signing out ends that one session, and the interface lists a person's sessions so they can end the others. Changing your password ends your other sessions, and an admin who sets someone's password or disables them ends all of theirs. A person has at most 20 sessions: signing in a 21st time ends the one used least recently. The server looks at no more than the first two well-formed session cookies of a request, and when they are two different valid sessions (a cookie planted from a sibling domain) it treats the request as signed out.

After a wrong password, every sign-in attempt in the following second from the same address, and every one for the same name from anywhere, is refused at once with "Too many sign-in attempts" (status 429 with `Retry-After: 1`) without its password being checked, so each address and each name has at most one password checked per second. Unknown names count too, and a name that does not exist, a disabled user and a wrong password get the same answer and take about the same time. The pause is fixed: more failures do not lengthen it, a right password does not start one, and no attempt waits in a queue, so after your own typo the next try a second later gets in. Behind a reverse proxy the server sees the proxy's address, so a wrong password then pauses sign-ins for everyone for that second; while someone keeps guessing, you may be refused until the guessing stops or is blocked at the proxy or firewall. Every request is logged with the client's address, and with `X-Forwarded-For` when a proxy sends it, including requests that are cut off; a sign-in attempt is logged with the client's address only, never with the name or the password. Names cannot contain control characters, invisible characters (such as zero-width spaces and byte order marks) or characters that change the text direction. Every JSON answer under `/api/` carries `Cache-Control: no-store`.

Under Settings, Account, everyone can make their own sign-in safer; all of it needs the current password to set up:

- **Two-factor authentication** asks for a 6-digit code from an authenticator app after the password, in the interface, in the phone apps and in audiobook apps. Scan the QR code, enter one code to turn it on, and keep the ten recovery codes: each one replaces a code once, for when the phone is gone. Only a hash of them is stored. A code works once. After five wrong codes in a row with the right password, codes are refused for 30 seconds, then twice as long with every further one, up to an hour; a recovery code still works in that time.
- **Passkeys** sign in with a fingerprint, a face or the PIN of the device, without a password or a code. They need HTTPS and a domain name, not an IP address (`http://localhost` also works), and a passkey only works at the address it was made for, so add another one if you move the server. A reverse proxy must pass the `Origin` header on, which is what they do unless told otherwise. The phone apps open the page `/app` of the server in the browser for it and get their own sign-in from there; nobody is signed in to the browser by that.

Device tokens and access tokens are not affected. An admin who removes someone's two-factor authentication and passkeys on the Users page, because their phone is gone, signs them out everywhere; the password then is enough again. With `SHELFMARK_AUTH=proxy` the proxy does all of this.

`SHELFMARK_AUTH=proxy` hands sign-in to a reverse proxy that authenticates users itself (Authelia, Authentik, oauth2-proxy and the like). The server takes the user's name from the `Remote-User` header, or the one named by `SHELFMARK_PROXY_USER_HEADER`. A name it has not seen yet becomes a member without a password, except for the admin: when `SHELFMARK_ADMIN_USER` is set, only that name becomes an admin, and nobody else is promoted, not even the first user; when it is not set, the first user becomes the admin. Admins can change roles and disable users in the interface. The admin also takes over the reading state the single user had, as soon as it first appears. A request is not signed in when the header is missing, empty or sent more than once, or when the user is disabled. This mode is only safe if the server trusts the header completely: anyone who can reach its port can claim to be any user, including an admin, and read and change the library, upload files and use every folder the server may use. The port must be reachable by the proxy alone, and the proxy must remove any such header from the request and set its own. Set `SHELFMARK_PROXY_SECRET` to a random value (for example from `openssl rand -hex 32`) and have the proxy add it to every request as the `X-Shelfmark-Proxy-Secret` header; requests to `/api/` without it, or with it empty or sent more than once, are refused with status 401. Without `SHELFMARK_PROXY_SECRET` the server prints a warning when it starts. The server refuses to start in this mode if a password is also set.

If nobody can sign in any more, run `shelfmark-server reset-password <name>` on the machine that holds the data directory; in Docker, `docker exec -i shelfmark shelfmark-server reset-password admin`. It reads the new password, at least 12 characters, from one line of standard input (`-i` keeps it open; a terminal shows what you type, so prefer `printf '%s\n' "$PASSWORD" | docker exec -i shelfmark shelfmark-server reset-password admin`), sets it for that user, turns the user on, makes them an admin, removes their two-factor authentication and passkeys and signs them out everywhere. It only needs `SHELFMARK_DATA_DIR` (set in the image) and can run while the server runs. `--create` makes the user when there is none, which also creates the first admin of an empty data directory.

To go from `SHELFMARK_AUTH=proxy` to password sign-in, which gives users no passwords yet, stop using the proxy variables, set `SHELFMARK_AUTH=password` (or remove it), restart, and run `reset-password` for the name of an admin that the proxy had created; that admin can then give the others passwords in the interface.

Request headers must arrive within 15 seconds, and idle connections are closed after 15 seconds. Uploads and downloads have no overall time limit, but are dropped after 60 seconds without progress. A sign-in, setup or account request may be at most 4 KB and must arrive within 30 seconds. Large files are sent in parts; the parts of an upload that is never finished are removed after a day. At most 512 connections are served at once, or a quarter of the open file limit if that is lower; on Linux and macOS the server raises its open file limit to the hard limit, up to 65536, when it starts.

Book and audio files are always sent as downloads with a sandboxing `Content-Security-Policy`, and formats a browser would display, such as FB2, as `application/octet-stream`. When reading books, Shelfmark skips EPUB and CBZ metadata entries larger than 16 MB and covers larger than 64 MB, and refuses images over 16384 pixels a side or needing more than 256 MB to decode; covers that are not JPEG are stored at most 4096 pixels on their longer side. These limits apply to the desktop app as well.

Files reach the server by upload. Folders picked in the interface must be inside the library or one of `SHELFMARK_MEDIA_ROOTS`. Audiobook locations an earlier setup stored in the library that lie elsewhere stay listed, but scanning them, downloading or transferring to or from them and acting on their duplicates are refused until they are turned off or removed in Settings; the server names them when it starts. E-readers over USB, switching libraries and opening files in other programs remain desktop features. Covers from a web address are only fetched from public addresses.

### Kindle over Wi-Fi

The server can get books onto a Kindle without a cable, in several ways. Each person sets theirs up on the Devices page, or under Settings, Send to Kindle email for the mail way, then uses "Send to Kindle" on a book or a selection. The Devices page lists what was sent to each device, and Send to Kindle email in Settings what was mailed; both show whether it arrived and let you send a book again. On the Devices page a device can also be renamed, given a new token or removed.

**Scanned books.** Some EPUBs hold no text, only a picture of each printed page with its white borders, which no font size or margin setting on a reader can change. When such a book is sent to a device, over USB, by sync or by email, Shelfmark cuts the borders and the printed page numbers off and lets the lines and drawings follow each other at the full width of the screen. The file in the library, downloads and the OPDS catalog stay as they are. Books with real text, comics, pages in columns and pages with narrow borders are sent unchanged.

**Automatic sending** is chosen with "Change", for each device on the Devices page and for the email address in Settings. "Every new book" sends the books added to the library after it is switched on. "Chosen books" takes series, authors or tags, and a book matching any of them counts; it too sends only books added from then on. A device can instead "Keep the next N unread books on it" (1 to 50) of the chosen ones, or of all books when none are chosen: Shelfmark then picks from the whole library, series you have started first and each series in order, and tops the device up as you finish or remove books. Unread books of the chosen ones that are already there or waiting count towards N, linked files included. A rule never sends the same book to the same device or address twice, also not after you removed it from the list or the device; "Send to Kindle" still sends it again.

**Send to Kindle email** works with any Kindle. The server mails the book to your `@kindle.com` address and Amazon delivers it. It needs a mail server (`SHELFMARK_SMTP_HOST` and `SHELFMARK_SMTP_FROM`), and the sender address must be on the approved list under Preferences, Personal Document Settings in your Amazon account. Books go as EPUB, or PDF when there is no EPUB, of up to 50 MB, and pass through Amazon. Mail goes out as soon as a book is sent and at least every five minutes. While the mail server cannot be reached, books stay queued; a refusal, such as an unknown address, is shown with the book. Only addresses at `kindle.com`, `free.kindle.com` and `kindle.cn` are accepted.

**The sync client** is for a jailbroken Kindle with [KUAL](https://wiki.mobileread.com/wiki/KUAL). Add a device of the type "Kindle sync client", download the client, unzip it into the Kindle's `extensions` folder once over USB and start it from KUAL under Shelfmark. "Sync now" fetches what you sent; "Start automatic sync" does so whenever Wi-Fi connects and every 30 minutes while the Kindle is awake, until the Kindle restarts. Books arrive in `documents/Shelfmark` as AZW3, AZW, MOBI or PDF; an EPUB is converted to AZW3 on the way without changing the library. Nothing leaves your network. It reports nothing back about its books, so with "Keep the next N unread books on it" a delivered book counts until it is marked as read in Shelfmark or removed from the list of sent books. The client's `config` file holds the server address and the token; set `INSECURE=1` there only if the Kindle does not trust the server's certificate, and read `sync.log` next to it when something does not arrive.

**The KOReader plugin** is for a jailbroken Kindle, or any other reader, running [KOReader](https://koreader.rocks). Add a device of the type "KOReader", download the plugin, unzip it into `koreader/plugins` once over USB and restart KOReader; it is under Tools, Shelfmark. It syncs from the menu and whenever Wi-Fi connects. Books arrive untouched, as the EPUB in the library (or the PDF when there is no EPUB), in the folder `Shelfmark` of KOReader's home folder. For the books it fetched, and for files already on the device that are linked to a library book (see Files on the device below), the plugin also:

- sends the reading position, so the book's progress shows in Shelfmark and its reader opens an EPUB at the same sentence, at the top of the page. Closing the cover or the book sends it right away while Wi-Fi is on; a Kindle with Wi-Fi off turns it on for a moment to send it before it sleeps, which can be switched off in the menu. What you read last counts, not what was sent last: pages read offline and sent later do not replace newer reading elsewhere;
- goes to where you read last on another device when you open the book or wake the device and Wi-Fi is on. An EPUB opens on the page with the sentence at the top of the browser's page, and a mark in the left margin shows its line for a second. If the file on the device differs from the one in the library, the sentence is searched for, and the percentage decides if it is not found. The device moves forward by itself, and KOReader's "Back" returns to the page before. Before going back, or when you have turned a page already, it asks. "Go to where you read last on another device" in the plugin's menu makes it always ask;
- keeps highlights and notes the same on both sides: what you mark, change or delete in KOReader or in Shelfmark's reader arrives on the other side, and the newest change wins. An open book takes them over when it is opened, when the device wakes and at a sync. KOReader's bookmarks stay on the device;
- sends reading time and pages from KOReader's statistics and the day a book was finished, shown on the Reading page as time read, pages per day, months, years and streaks. Time spent in other books on the device is sent too, without saying which book it was;
- asks for one to five stars when you reach the end of a book you have not rated yet, and sets them as your rating in Shelfmark at the next sync. Stars given in KOReader's "Book status" are sent too. A rating changed on the device replaces the one in Shelfmark; stars from before the plugin knew the book only fill in a missing one, and taking stars away on the device, or changing the rating in Shelfmark, changes nothing on the other side. "Ask for a rating at the end of a book" in the plugin's menu switches the question off;
- sends the words you look up in the dictionary, with the text around them, to practise in the app. "Collect the words you look up" in the plugin's menu switches it off;
- keeps reading goals (books a year, time a month, time and pages a day, days a week) the same in Shelfmark and in the SimpleUI plugin on the device, with the progress towards each on the Reading page;
- reports which books are on the device. The list of sent books shows them, and "Remove from the device" deletes one at the next sync. "Remove finished books" on the device, off by default, does the same for books marked as finished or read to the end, but only for books the plugin fetched: your own files that were linked are never deleted by it;
- can put one of your highlights on the sleep screen, changed at each sync ("Show a highlight on the sleep screen" in the plugin's menu);
- can replace old `.mobi`, `.azw`, `.azw3` and `.prc` files in the home folder with the EPUB from the library ("Replace old Kindle files with EPUBs" in the menu). Files are matched by title and author or by file name; the position reached in KOReader is carried over as a percentage and the old file is deleted only after the EPUB is in place. Files with highlights are kept, and positions from the Kindle's own reader cannot be carried over. A folder left without books by this is removed, together with leftover data folders of the deleted books; "Remove folders without books" in the menu does the same for the whole home folder after asking;
- reports its battery level, model, free space and versions at each sync, shown on the Devices page with the time it last connected, and how the sync went: "Last sync" there unfolds to the last 30, with what arrived, what was removed and any error. A sync that could not reach the server is reported after a later one;
- shows its screen on the Devices page: at each sync KOReader draws its sleep screen, and the file browser or the open book, once more in memory and sends these pictures, without changing anything on the device. While you edit reader settings, a live preview beside the form shows how the sleep screen, the file browser, a book page and the collections would look; fonts other than Noto are drawn with a similar one there. "Show this device's screen in Shelfmark" in the menu switches the pictures off and removes them from the server. They are also off while the list of all books is (below), unless you switch them on;
- shows on the Devices page what each sync did: its steps with their time, requests and problems, and the books it changed. The plugin also sends its own step log and the end of KOReader's log, and reports when KOReader stopped without closing, such as after a crash or a hang, with the last thing it did before. The device token and the server's address are taken out of the logs; titles of books and the name of the Wi-Fi can be in them. "Send logs to Shelfmark" in the menu switches the logs off and removes them from the server. When KOReader no longer starts, the step log can be read over USB in `koreader/settings/shelfmark.log`;
- applies the reader settings you chose for the device on the Devices page: the sleep screen with your own wallpapers or a message, the file browser's layout and sorting or all books without folders, the default font, size, spacing and margins, night mode, the time until sleep, the front light, the language, and folders and collections (below). A set of these can serve several devices, and whatever it leaves open stays as it is on the device. A Kindle with Special Offers keeps its ads as the sleep screen. When sorting by title, author or series, books KOReader has neither opened nor indexed yet are sorted by file name;
- sets the dictionaries for looking up words, as part of the reader settings: the ones you choose are switched on in your order and all others off. Those the device lacks are downloaded from KOReader's own list, at a sync you start or one that happens while no book is open; a tap stops it. When none of the chosen ones is on the device, its dictionaries stay as they are;
- updates itself from the server at the end of a sync and asks for a restart of KOReader ("Update the plugin automatically" in the menu, on by default).

While a book is being fetched the device shows which one; a tap stops the transfer after asking, and what arrived so far is kept.

**Browse the library** in the plugin's menu (also an action you can put on a gesture) shows the ebooks in the library: recently added, by author, series or tag, or all of them, and searches them as the library search does. A book can be fetched right away or put on the list for the next sync.

**Files on the device.** At every sync the plugin lists the books in KOReader's home folder and the folders below it (EPUB, PDF, MOBI, AZW, AZW3, PRC, KFX, FB2, CBZ, CBR and DjVu files, at most 5000; hidden files and KOReader's and the system's own folders are left out), and the Devices page shows them under "On this device", with a search. Your server is sent the path, size and date of each file, and the title and author where KOReader already knows them, such as for books that have been opened. "List all books on the device" in the plugin's menu switches this off, and with it removing files from that list; the next sync then clears the list on the server.

An EPUB or PDF file is linked to a book that has that format when title and author fit it and no other, taken from the file's details or from a file name holding both; a title alone is enough only when the file names no author and just one book has that title. A book is linked to one file at most. Linking does not overwrite a reading position Shelfmark already has; the file's own is sent once you read on in it. "Not this book" undoes a wrong link at the next sync; what had been sent to that book by then stays there.

Files can be removed from the same list. They are deleted at the device's next sync, together with KOReader's own data for them (position, highlights and notes). For a linked file that data is sent to Shelfmark first; for any other file it is gone. This works for every file in the list, also ones Shelfmark never sent: a file that is not linked to a library book may have no other copy. Until then "Keep" takes the request back. An open file is deleted at a later sync, and a file that has changed since it was listed is kept.

**Folders and collections** belong to a set of reader settings. "By author", "By series" or "By author, then series" moves the books in the `Shelfmark` folder into such folders at a sync, with their reading data, and "No folders" moves them back; only books Shelfmark sent are moved, never your own files. Collections in KOReader for series, tags or both are made when at least two books on the device share one, with the books of a series in their order; linked files are included. Collections you made yourself are left alone, and "None" takes away only the ones the plugin made.

All of this is kept per person: a device belongs to the account that added it.

**The OPDS catalog** is another way to browse the library from KOReader. On a device of the type "KOReader", add a catalog in KOReader with the address `https://your-server/opds`, any user name and the device's token as the password. The catalog has the books you sent to that device, the newest books, all books and a search, each in every format the library holds.

**The page for the Kindle's own browser** is `https://your-server/kindle`: plain pages without scripts, made for an e-ink screen. Sign in once with a device's token, then search or page through the library. "Send to this device" puts a book on the device's list for its next sync, and a book the library holds as AZW3, MOBI, AZW or PDF can be downloaded right there.

A device signs in with its own token, shown once, when the device is added or given a new one. The token only opens `/opds`, `/kindle` and `/api/device/`: it cannot change the library, read other people's data or sign in to the interface. "New token" in a device's menu on the Devices page ends the old one at once and keeps the rest of the device: type the new one into the plugin under "Server and device token", or download the plugin or sync client again (the sync client also takes it in its `config` file); an OPDS catalog and the `/kindle` page need it too. Removing the device, or disabling its owner, ends its token; removing it also clears its lists of sent books, files and syncs on the server, while the books on the device stay there. A Kindle does not send the session cookie, so these paths work over plain HTTP too; on anything but your own network use HTTPS, because the token travels with every request. With `SHELFMARK_AUTH=proxy`, let the proxy pass `/opds`, `/kindle` and `/api/device/` without its own sign-in (still adding `X-Shelfmark-Proxy-Secret` if you use one), since a Kindle cannot sign in there.

### Audiobook apps (Audiobookshelf API)

The server answers the [Audiobookshelf](https://www.audiobookshelf.org) API, so an app made for Audiobookshelf can play the audiobooks in Shelfmark. In the app, add an Audiobookshelf server with the address `https://your-server` and sign in with your Shelfmark name and password. With two-factor authentication turned on, type the 6-digit code right behind the password, without a space. Built for [Prologue](https://prologue.audio) on iOS; other Audiobookshelf apps should work too.

- **What the app gets:** the audiobooks as one library with covers, authors, series, narrators, genres and search, each book with its chapters, streamed or downloaded as the files are.
- **What comes back:** the listening position and bookmarks, shared with the players in Shelfmark in both directions, finished books and listening sessions (they count on the Reading page). Each person has their own.
- **Not there:** podcasts, collections and playlists, live updates over Socket.IO, and sign-in through OpenID. It needs the server signing people in itself (`SHELFMARK_AUTH=password`, the default), not through a proxy.

A sign-in from an app shows under Settings, Access tokens as "Audiobook app", where it can be revoked; that signs the app out. Such a token only opens the audiobook routes. A reverse proxy needs nothing extra.

### AI assistants (MCP)

The server speaks the [Model Context Protocol](https://modelcontextprotocol.io) at `https://your-server/mcp`, so an AI assistant can search the library, edit metadata, send books to a device and more. Each person makes access tokens under Settings, Access tokens and ticks what a token may do:

| Permission | Allows |
|---|---|
| Read | search and read books, find a sentence inside them, highlights, reading progress and statistics, devices and the files on them |
| Edit | change metadata, tags and series, look up metadata online, set reading status and rating |
| Send | send books to devices and to Kindle by email, take them off the list, set the rules of automatic sending |
| Devices | remove books and other files from devices, manage and assign reader settings |
| Audiobooks | read audiobooks and link them to books |
| Delete | delete books and single formats |
| Admin | list the users (admins only) |

A token acts as the person who made it and never does more than their account: a member's token cannot edit or delete books whatever is ticked. The assistant is only offered the tools its token allows. A token is shown once, can expire, and is revoked on the same page.

With Claude Code:

```sh
claude mcp add --transport http shelfmark https://your-server/mcp --header "Authorization: Bearer smk_…"
```

Other assistants take the same address and the header `Authorization: Bearer smk_…` as a custom connector or remote MCP server. An assistant running in the cloud has to reach the server, so the address must be public for it. A reverse proxy needs nothing extra.

## Development

You need Rust, [Bun](https://bun.sh) and the [Tauri prerequisites](https://tauri.app/start/prerequisites/) for your platform.

```sh
bun install
bun run tauri dev
```

```sh
bun run check
cargo test --workspace
bun run tauri build
```

`bun run dev` runs the interface in a browser against an in-memory mock library, no Rust build required. Add `?update` to the URL to preview the update dialog, or `?throttle` to see what happens when Audible limits downloads.

`crates/library/tests/calibre_compat.rs` checks Shelfmark against the real calibre: calibre and Shelfmark edit the same library, and each has to read what the other wrote, with the same schema and the same folder and file names. It is skipped when `calibredb` is not found. To run it, put calibre's `calibredb`, `ebook-meta` and `calibre-debug` on `PATH` or point `CALIBRE_BIN` at their directory, and set `SHELFMARK_REQUIRE_CALIBRE=1` to fail instead of skip: `cargo test -p shelfmark-library --test calibre_compat -- --nocapture`. `.github/workflows/calibre-compat.yml` runs it against the latest calibre every week and on changes to `crates/library` and `crates/formats`. Tests marked as known gaps run with `-- --ignored`.

One test downloads the text recognition and converts a small PDF with it. It is skipped unless `SHELFMARK_TEST_CONVERTER=1` is set: `cargo test -p shelfmark-app reflow -- --nocapture`. `.github/workflows/converter.yml` runs it on Windows, macOS and Linux every week and on changes to the converter.

`scripts/koreader/check.py` runs the plugin in real KOReader against a Shelfmark server: syncing, ratings, the files on the device and removing them, automatic sending, browsing, folders and collections, sorting, the pictures of the screen, the logs, dictionaries, updating from the previous version of the plugin, and a server that is older than the plugin. An error in KOReader's log fails it. It needs Docker, a built server and an unpacked KOReader for Linux x86_64: `cargo build -p shelfmark-server`, then `python3 scripts/koreader/check.py --server target/debug/shelfmark-server --koreader <folder>`; logs and screenshots go to `target/koreader-check`. `.github/workflows/koreader.yml` runs it with the latest KOReader release on pull requests that change `crates`, `Cargo.lock` or the check, and every week, when a failure opens an issue.

Release builds are made by `.github/workflows/release.yml` when a GitHub release is published. It signs the update packages with the `TAURI_SIGNING_PRIVATE_KEY` repository secret; the matching public key is in `src-tauri/tauri.conf.json`.

## Layout

| Path | Contents |
|---|---|
| `crates/model` | Shared types |
| `crates/library` | calibre database access and search |
| `crates/formats` | Ebook metadata, covers and online sources |
| `crates/devices` | E-reader detection and transfer |
| `crates/reading` | Reading positions and annotations |
| `crates/audio` | Audiobook index, folder scanning and transfers |
| `crates/passages` | Index and search of the text inside the books |
| `crates/reflow` | Turns PDFs into EPUBs with text recognition |
| `crates/aax` | Turns Audible downloads into M4B files |
| `crates/chapters` | Finds the chapters of an audiobook from its sound and its EPUB |
| `crates/audible` | Audible library sync and downloads |
| `crates/app` | Every command the interface calls, application state, background jobs and Audible download runs |
| `crates/server` | Web server for a self-hosted Shelfmark, with the sync client for Kindles in `kindle/` |
| `src-tauri` | Desktop shell: forwards commands to `crates/app` and opens files and folders |
| `src` | Svelte interface |
| `docs` | Website |

## License

GPL-3.0-or-later. The library crate embeds calibre's database schema. Shelfmark is not affiliated with calibre.
