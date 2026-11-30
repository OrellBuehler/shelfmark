<div align="center">

<img src="assets/icon.svg" width="96" alt="">

# Shelfmark

**A fast, modern ebook library manager that opens your calibre library in place.**

[![Release](https://img.shields.io/github/v/release/OrellBuehler/shelfmark?color=F2B632&label=release)](https://github.com/OrellBuehler/shelfmark/releases)
[![License](https://img.shields.io/badge/license-GPL--3.0--or--later-C8321E)](LICENSE)
![Platforms](https://img.shields.io/badge/platforms-Windows%20%C2%B7%20macOS%20%C2%B7%20Linux-23201A)
![Built with](https://img.shields.io/badge/built%20with-Rust%20%C2%B7%20Tauri%20%C2%B7%20Svelte-F2B632)

[Website](https://orellbuehler.github.io/shelfmark/) · [Download](https://github.com/OrellBuehler/shelfmark/releases) · [Report a bug](https://github.com/OrellBuehler/shelfmark/issues)

<picture>
  <source media="(prefers-color-scheme: dark)" srcset="docs/screenshots/library-dark.webp">
  <img src="docs/screenshots/library-light.webp" alt="Shelfmark library with a cover grid, tag browser and book details panel">
</picture>

</div>

## Why Shelfmark

Shelfmark reads and writes calibre's `metadata.db` and folder layout directly. There is nothing to import or migrate: point it at the library you already have, and keep using calibre next to it whenever you like.

Reading positions, highlights and notes are stored in a separate `shelfmark.db` next to `metadata.db`, so calibre's own data stays as calibre expects it.

## Features

| | |
|---|---|
| **Library** | Cover grid and table view, calibre search syntax (`tags:fantasy and rating:>=4`), browser for authors, series, tags, publishers, languages and formats, saved searches |
| **Metadata** | Edit one book or many at once, read embedded metadata from EPUB and PDF, download metadata and covers from Open Library and Google Books |
| **Reader** | EPUB, MOBI, AZW3, FB2, CBZ and PDF with highlights, notes, bookmarks, in-book search and light, sepia and dark themes |
| **Devices** | Send books to Kobo, Kindle, PocketBook and Tolino readers over USB or to any folder, convert EPUB to AZW3 for Kindle, copy books from a device back into the library |
| **Audiobooks** | Index audiobook folders in place (Libation layout, chapter-split books, M4B and MP3) or keep them inside the library, see which titles you own as ebook, audiobook or both, search by narrator and length, copy or move audiobooks between locations with verification, download the Audible titles you own as M4B |

<table>
  <tr>
    <td width="50%"><img src="docs/screenshots/table-light.webp" alt="Table view"></td>
    <td width="50%"><img src="docs/screenshots/edit-dark.webp" alt="Edit metadata dialog"></td>
  </tr>
  <tr>
    <td width="50%"><img src="docs/screenshots/reader-light.webp" alt="Reader"></td>
    <td width="50%"><img src="docs/screenshots/devices-dark.webp" alt="Devices panel"></td>
  </tr>
</table>

### Keyboard

| Key | Action |
|---|---|
| <kbd>/</kbd> or <kbd>Ctrl</kbd>+<kbd>F</kbd> | Search |
| <kbd>Enter</kbd> | Read the selected book |
| <kbd>E</kbd> | Edit metadata |
| <kbd>I</kbd> | Toggle the details panel |
| <kbd>Ctrl</kbd>+<kbd>B</kbd> | Toggle the sidebar |
| <kbd>Ctrl</kbd>+<kbd>A</kbd> | Select all |
| <kbd>Delete</kbd> | Delete the selected books |

## Audiobooks

Add an audiobook location in the settings. Shelfmark supports two ways of storing them, and both can be used at once:

- **Separate folder**: point Shelfmark at an existing folder, such as the one Libation downloads to. Files are indexed where they are and never moved or renamed.
- **Inside the library**: audiobooks live in an `Audiobooks` folder next to your ebooks. calibre ignores it, but its Check Library tool lists `Audiobooks` and `shelfmark.db` as unknown items; add both to "Names to ignore" there.

Ebooks and audiobooks of the same title are paired automatically by identifier or by title and author, and can be linked or unlinked by hand. The search understands `audio:true`, `ebook:false`, `narrators:"Name"`, `duration:>10` (hours) and `downloaded:false`.

If [Libation](https://github.com/rmcrackan/Libation) is installed, Shelfmark can copy Libation's sign-in into its own settings and read your Audible library with it, listing the titles you own but have not downloaded. Once copied, syncing and downloading no longer need Libation. Signing in to a new account still happens in Libation, and sign-ins that Libation stores encrypted are not supported.

Titles you own but have not downloaded can be downloaded from Shelfmark: choose **Download** in the details panel or in the right-click menu, which also works on a whole selection. Shelfmark saves each title as a plain M4B file with its chapters and tags. Downloads go one at a time through a queue you can watch, cancel and retry from the status bar. They are saved to an audiobook location that has "Shelfmark may add files here" turned on; if you have several, pick the one to use under Settings, Audible, Download folder. If Audible limits how many titles an account can download, Shelfmark says so and stops until you try again later.

## Install

Installers for Windows, macOS and Linux, plus a portable Windows build, are attached to each [release](https://github.com/OrellBuehler/shelfmark/releases).

Shelfmark checks the GitHub releases for a new version on startup and offers to install it. Click the version number in the status bar to check by hand. The portable Windows build cannot replace itself and links to the download page instead.

To use Google Books as a metadata source, set `SHELFMARK_GOOGLE_BOOKS_KEY` to your API key.

## Self-hosting

`shelfmark-server` serves the same interface over HTTP, for one person signing in with a password. It opens a single library, creating it if the folder holds none, and runs on Linux, most easily in Docker.

```sh
docker build -t shelfmark-server .
printf '%s' 'a long password' > shelfmark-password.txt
docker run -d --name shelfmark -p 8080:8080 \
  -e SHELFMARK_PASSWORD_FILE=/run/shelfmark-password \
  -v "$PWD/shelfmark-password.txt:/run/shelfmark-password:ro" \
  -v /srv/books:/library -v shelfmark-data:/data -v /srv/audiobooks:/audiobooks \
  shelfmark-server
```

`docker-compose.example.yml` does the same with Compose. The image runs as user 1000, so the mounted folders must be writable by that user. Without Docker, build the interface and the server and point the server at them:

```sh
bun install && bun run build
cargo build --profile server -p shelfmark-server
SHELFMARK_LIBRARY=~/Books SHELFMARK_DATA_DIR=~/.local/share/shelfmark-server \
  SHELFMARK_PASSWORD='a long password' target/server/shelfmark-server
```

| Variable | Default | Meaning |
|---|---|---|
| `SHELFMARK_LIBRARY` | required (`/library` in the image) | The library folder, in calibre's layout; created if missing |
| `SHELFMARK_DATA_DIR` | required (`/data`) | Settings, the cover cache, uploads in progress and the session key |
| `SHELFMARK_MEDIA_ROOTS` | none (`/audiobooks`) | Folders that may be chosen as audiobook locations or transfer targets, separated by `:` (`;` on Windows). The library folder is always allowed |
| `SHELFMARK_BIND` | `0.0.0.0:8080` | Address and port to listen on |
| `SHELFMARK_STATIC_DIR` | `./build` (`/app/build`) | The built interface |
| `SHELFMARK_PASSWORD` | | The sign-in password |
| `SHELFMARK_PASSWORD_FILE` | | A file holding the password instead; a trailing newline is ignored |
| `SHELFMARK_AUTH` | `password` | `proxy` turns sign-in off for a reverse proxy that authenticates users itself |
| `SHELFMARK_MAX_UPLOAD_MB` | `1024` | Largest file that can be uploaded |
| `SHELFMARK_GOOGLE_BOOKS_KEY` | | Google Books API key, as on the desktop |

The server refuses to start without a password unless `SHELFMARK_AUTH=proxy` is set. In that mode anyone who can reach the port can use the library, so only the proxy should be able to.

Put the server behind a reverse proxy that terminates HTTPS. The session cookie is marked `Secure` when the proxy sends `X-Forwarded-Proto: https`; a client can only make its own cookie stricter by sending that header, so it is trusted as is. A sign-in lasts 30 days. Changing the password or deleting `session.key` in the data folder signs everyone out. Failed sign-ins are answered one at a time after a one second pause.

Files reach the server by upload. Folders picked in the interface must be inside the library or one of `SHELFMARK_MEDIA_ROOTS`. E-readers, switching libraries and opening files in other programs remain desktop features. Covers from a web address are only fetched from public addresses.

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
| `crates/aax` | Turns Audible downloads into M4B files |
| `crates/audible` | Audible library sync and downloads |
| `crates/app` | Every command the interface calls, application state, background jobs and Audible download runs |
| `crates/server` | Web server for a self-hosted Shelfmark |
| `src-tauri` | Desktop shell: forwards commands to `crates/app` and opens files and folders |
| `src` | Svelte interface |
| `docs` | Website |

## License

GPL-3.0-or-later. The library crate embeds calibre's database schema. Shelfmark is not affiliated with calibre.
