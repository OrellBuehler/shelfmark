# EPUB spec coverage

This file is generated from [requirements.toml](spec/requirements.toml), [gaps.toml](spec/gaps.toml) and the test results. See [Test against the EPUB spec](README.md#test-against-the-epub-spec).

It covers what [EPUB Reading Systems 3.3](https://www.w3.org/TR/epub-rs-33/) and the draft of [version 3.4](https://www.w3.org/TR/epub-rs-34/) ask of an app that shows books, and the parts of HTML, MathML, SVG, CSS and EPUB CFI that books use. Test names without a slash are the [test books of the W3C](https://github.com/w3c/epub-tests), the others are our own tests.

## Summary

| Part | Requirements | ✅ done | 🟡 partly | ❌ missing | 🚫 left out on purpose | 📱 job of the app | ➖ nothing to test |
| --- | ---: | ---: | ---: | ---: | ---: | ---: | ---: |
| [Files of a book](#files-of-a-book) | 14 | 11 |  | 2 | 1 |  |  |
| [XML and languages](#xml-and-languages) | 8 | 4 |  | 2 | 2 |  |  |
| [Web](#web) | 5 | 2 |  |  | 1 | 2 |  |
| [EPUB file (container)](#epub-file-container) | 20 | 15 |  |  | 3 |  | 2 |
| [Package document](#package-document) | 15 | 10 |  | 3 | 1 |  | 1 |
| [Order of the chapters](#order-of-the-chapters) | 12 | 12 |  |  |  |  |  |
| [Old and new versions](#old-and-new-versions) | 8 | 5 | 1 |  | 1 |  | 1 |
| [Reflowable layout](#reflowable-layout) | 12 | 5 | 1 | 5 |  |  | 1 |
| [Fixed layout](#fixed-layout) | 15 | 14 |  | 1 |  |  |  |
| [Two pages side by side](#two-pages-side-by-side) | 15 | 5 |  | 10 |  |  |  |
| [Webtoons (roll layout)](#webtoons-roll-layout) | 3 | 1 |  | 2 |  |  |  |
| [XHTML chapters](#xhtml-chapters) | 13 | 11 |  | 1 |  |  | 1 |
| [SVG chapters](#svg-chapters) | 4 | 2 | 1 |  | 1 |  |  |
| [Styles (CSS)](#styles-css) | 18 | 8 | 3 | 7 |  |  |  |
| [Scripts](#scripts) | 18 | 5 |  |  | 10 |  | 3 |
| [Table of contents](#table-of-contents) | 10 | 9 |  | 1 |  |  |  |
| [Reading aloud](#reading-aloud) | 22 | 1 |  | 20 |  |  | 1 |
| [Meaning of text parts (epub:type)](#meaning-of-text-parts-epubtype) | 7 | 4 |  | 1 |  |  | 2 |
| [Safety and privacy](#safety-and-privacy) | 6 | 3 |  |  |  | 3 |  |
| [HTML in detail](#html-in-detail) | 22 | 16 |  | 6 |  |  |  |
| [Formulas in detail](#formulas-in-detail) | 13 | 9 |  | 4 |  |  |  |
| [Drawings in detail](#drawings-in-detail) | 11 | 7 |  | 4 |  |  |  |
| [CSS in detail](#css-in-detail) | 46 | 28 |  | 18 |  |  |  |
| [Positions (EPUB CFI)](#positions-epub-cfi) | 9 | 9 |  |  |  |  |  |
| [Rules for books, not for reader apps](#rules-for-books-not-for-reader-apps) | 1 |  |  |  |  |  | 1 |
| **All** | 327 | 196 | 6 | 87 | 20 | 5 | 13 |
| **Only MUST and MUST NOT** | 111 | 74 | 2 | 23 | 12 |  |  |

## What is missing or left out

❌ missing:

- Two pages side by side: `fxl-page-spread-break`, `fxl-page-spread-center`, `lay-fxl-layout-pre-paginated-spreads`, `lay-fxl-page-spread-combined`, `lay-fxl-page-spread-left`, `lay-fxl-page-spread-right`, `lay-fxl-spread-both`, `lay-fxl-spread-landscape`, `lay-page-layout-both-spread`, `lay-pp-layout-pre-paginated-spreads`, `lay-pp-page-spread-combined`, `lay-pp-page-spread-left`, `lay-pp-page-spread-right`, `layout/first-page-alone`, `layout/spread-portrait`
- Scrolling instead of pages, also for webtoons: `lay-pkg-flow-scrolled-continuous`, `lay-pkg-flow-scrolled-doc`, `lay-roll-embedded-images`, `lay-roll-embedded-images-svg`, `lay-roll-images-in-spine`, `lay-roll-images-mixed`, `layout/roll-joins-pages`, `layout/scroll-direction`
- Vertical writing and marks for Chinese and Japanese: `css-epub-line-break`, `css-epub-text-combine-horizontal`, `css-epub-text-emphasis`, `css-epub-text-orientation`, `css-epub-text-transform`, `css-epub-text-underline-position`, `css-epub-writing-mode`, `css/ruby`, `css/vertical-writing`
- Recorded speech (media overlays), sound and computer voices: `mol-audio`, `mol-audio-exceeding-clipend`, `mol-audio-no-clipbegin`, `mol-audio-no-clipend`, `mol-css`, `mol-navigation`, `mol-support_xhtml`, `mol-support_xhtml-fxl`, `mol-support_xhtml-load`, `mol-support_xhtml-load-fxl`, `mol-support_xhtml-load-next`, `mol-support_xhtml-load-next-fxl`, `mol-timing-synchronization`, `mol-timing-synchronization_fxl`, `mol-timing-synchronization_multiple_audio`, `mol-timing-synchronization_multiple_audio-fxl`, `mol-timing-synchronization_svg`, `mol-timing-synchronization_svg-fxl`, `mol-tts_multi`, `mol-tts_single`, `pub-cmt-mp3`, `pub-cmt-mp4`, `pub-cmt-opus`, `speech/leaving`, `speech/pronunciation`, `speech/skipping`, `speech/speed`, `speech/voice`
- AVIF and JPEG XL pictures (new in EPUB 3.4): `pub-cmt-avif`, `pub-cmt-jxl`
- Parts of CSS: `css/alternate-style-sheets`, `css/counters`, `css/direction-override`, `css/filters`, `css/first-letter`, `css/first-line`, `css/generated-pictures`, `css/inline-boxes`, `css/list-pictures`, `css/quotes`, `css/repeated-table-heads`, `css/selector-has`, `css/selector-lang`, `css/shapes`, `css/small-capitals`, `css/style-sheet-instruction`, `css/tabs`, `css/text-shadows`, `cnt-svg-css-inclusion`
- Parts of HTML: `html/direction-override`, `html/media-fallback`, `html/numbers-of-list-items`, `html/objects`, `html/picture-sources`, `html/roman-numbers`
- Parts of formulas (MathML): `math/fences`, `math/growing-brackets`, `math/scripts-before`, `math/scripts-together`
- Parts of drawings (SVG): `svg/filters`, `svg/html-inside`, `svg/links`, `svg/text-can-be-found`
- Direction of title and authors isn't passed to the app: `pkg-dir-auto_root-rtl`, `pkg-dir-auto_root-unset`, `pkg-dir_creator-rtl`, `pkg-dir_rtl-root-ltr`, `pkg-dir_rtl-root-unset`, `pkg-dir_unset-root-rtl`, `pkg-dir_unset-root-unset`
- Single features: `lay-fxl-orientation-landscape`, `lay-reflow-align-x-center`, `nav/other-lists`, `package/dtbook`, `package/identifier-type`, `package/prefix-expanded`, `xml/internal-entity`

🚫 left out on purpose:

- Scripts never run, for safety: `ocf-url_origin`, `ocf-url_parse-leaking-relative`, `ocf-url_parse-path-absolute`, `scr-readingsystem-features`, `scr-readingsystem-support`, `scr-readingsystem-support_iframe`, `scr-readingsystem-support_iframe_svg`, `scr-readingsystem-support_svg`, `scr-support`, `scr-support_iframe`, `scr-support_origin`, `scr-support_origin_unique`, `scr-support_scrolled-continuous`, `scr-support_scrolled-doc`, `scr-support_svg`, `scripts/events`
- Books never use the network, for safety and privacy: `resources/network-used`
- Books with small faults open anyway, instead of an error: `container/zip-extra-record`, `container/zip-version`, `pkg-manifest-unlisted-resource`, `pub-xml-names`, `pub-xml-non-validating_unclosed`
- The old cover and guide of EPUB 2 help when a book has no new ones: `package/legacy-ignored`

📱 job of the app:

- The app asks before it opens a link: `pub-external-links`, `pub-external-links_consent`
- The app and the server store the data of the user: `app/data-collection`, `app/data-storage`

➖ not about apps that show books:

- For programs that check books: `fxl-layout-duplication`, `lay-pp-layout-duplication`

## Compared with other apps

The W3C collects [results of other apps](https://github.com/w3c/epub-tests/tree/main/reports), tested by hand. Each line only counts the test books for which the app has a result.

| App | Test books | App passes | This engine passes | Left out here on purpose |
| --- | ---: | ---: | ---: | ---: |
| ACCESS/BPS PUBLUS Reader, Android OS | 146 | 87 | 85 | 17 |
| Apple Books, iOS | 161 | 110 | 93 | 16 |
| Apple Books, macOS (Books 4.4) | 148 | 93 | 84 | 18 |
| Colibrio Reader, Web Platform | 146 | 130 | 83 | 17 |
| Google Play Books, Android | 62 | 40 | 52 | 0 |
| Kobo, Android v11-2-1 sideloaded | 174 | 140 | 103 | 17 |
| Kobo, EPD Qt5 v4.46.23852 sideloaded | 149 | 69 | 101 | 15 |
| Kobo, iOS v. 11.5.4 sideloaded | 175 | 132 | 102 | 18 |
| Thorium Reader, Desktop 3.6 macOS 27 | 174 | 131 | 102 | 18 |
| Thorium Reader, Mobile 1.6 iPadOS 27 | 131 | 91 | 91 | 16 |
| Tolino, Web Reader (Chrome) | 124 | 84 | 69 | 13 |
| VitalSource Bookshelf, Android | 112 | 74 | 71 | 13 |
| VitalSource Bookshelf, iOS | 112 | 77 | 71 | 13 |
| VitalSource Bookshelf, Mac Desktop | 116 | 75 | 75 | 13 |
| VitalSource Bookshelf, Web (Chrome) | 107 | 62 | 71 | 13 |
| VitalSource Bookshelf, Windows Desktop | 113 | 72 | 72 | 13 |
| VOYAGER BinB, v1.7510 (EPUB 3.4 Config Enabled / Dev) | 94 | 56 | 71 | 3 |

## Files of a book

| | Level | Requirement | Tests |
| --- | --- | --- | --- |
| ✅ | MUST | Show the files of a book ([3.3](https://www.w3.org/TR/epub-rs-33/#confreq-rs-epub-pub-res), [3.4](https://www.w3.org/TR/epub-rs-34/#confreq-rs-epub-pub-res)) | `cnt-xhtml-support` |
| ✅ | MUST | Show GIF, JPEG, PNG, SVG and WebP pictures ([3.3](https://www.w3.org/TR/epub-rs-33/#confreq-rs-epub3-images), [3.4](https://www.w3.org/TR/epub-rs-34/#confreq-rs-epub3-images)) | `pub-cmt-gif`, `pub-cmt-jpeg`, `pub-cmt-png`, `pub-cmt-svg`, `pub-cmt-webp` |
| ❌ | MUST | Show AVIF and JPEG XL pictures ([3.4](https://www.w3.org/TR/epub-rs-34/#confreq-rs-epub3-images)) | `pub-cmt-avif`, `pub-cmt-jxl` |
| ❌ | MUST | Play MP3, AAC and Opus, if the reader can play sound at all ([3.3](https://www.w3.org/TR/epub-rs-33/#confreq-rs-epub3-mp3-aac), [3.4](https://www.w3.org/TR/epub-rs-34/#confreq-rs-epub3-mp3-aac)) | `pub-cmt-mp3`, `pub-cmt-mp4`, `pub-cmt-opus` |
| ✅ | MAY | Support other file types ([3.3](https://www.w3.org/TR/epub-rs-33/#confreq-rs-foreign), [3.4](https://www.w3.org/TR/epub-rs-34/#confreq-rs-foreign)) | `pub-foreign_image`, `pub-foreign_json-spine`, `pub-foreign_xml-spine`, `pub-foreign_xml-suffix-spine` |
| ✅ | MUST | Use the replacement that the book names for an unknown file type ([3.3](https://www.w3.org/TR/epub-rs-33/#confreq-rs-pkg-manifest-fallback), [3.4](https://www.w3.org/TR/epub-rs-34/#confreq-rendition-rs-spine-fallback)) | `pub-foreign_json-spine`, `pub-foreign_xml-spine`, `pub-foreign_xml-suffix-spine`, `html/picture-fallback`, `lay-pp-images-in-spine`, `lay-pp-images-mixed` |
| ✅ | SHOULD | Take the first replacement that works ([3.3](https://www.w3.org/TR/epub-rs-33/#confreq-rs-pkg-manifest-fallback), [3.4](https://www.w3.org/TR/epub-rs-34/#confreq-rs-pkg-manifest-fallback-order)) | `package/fallback-first-supported` |
| ✅ | MAY | Choose the best version of a chapter ([3.3](https://www.w3.org/TR/epub-rs-33/#sec-pkg-doc-manifest), [3.4](https://www.w3.org/TR/epub-rs-34/#sec-epub-rs-manifest-fallbacks)) | `scr-support-fallback` |
| ✅ | MUST | Tell the user when nothing works ([3.3](https://www.w3.org/TR/epub-rs-33/#confreq-rs-pkg-manifest-fallback), [3.4](https://www.w3.org/TR/epub-rs-34/#confreq-rs-pkg-manifest-fallback-fail)) | `pub-foreign_bad-fallback`, `package/fallback-none` |
| ✅ | MUST | Stop when replacements point to each other ([3.3](https://www.w3.org/TR/epub-rs-33/#confreq-rs-pkg-manifest-fallback-cycle), [3.4](https://www.w3.org/TR/epub-rs-34/#confreq-rs-pkg-manifest-fallback-cycle)) | `package/fallback-loop` |
| 🚫 | SHOULD | Load files from the web ([3.3](https://www.w3.org/TR/epub-rs-33/#confreq-rs-remote), [3.4](https://www.w3.org/TR/epub-rs-34/#confreq-rs-remote)) | `resources/network-used` |
| ✅ | SHOULD | Load files from the web only over HTTPS ([3.3](https://www.w3.org/TR/epub-rs-33/#sec-epub-rs-conf-remote-res), [3.4](https://www.w3.org/TR/epub-rs-34/#sec-epub-rs-conf-remote-res)) | `resources/network-blocked` |
| ✅ | MUST | Don't open data URLs as pages of their own ([3.3](https://www.w3.org/TR/epub-rs-33/#confreq-rs-data-urls), [3.4](https://www.w3.org/TR/epub-rs-34/#confreq-rs-data-urls)) | `pub-data-urls_browsing-context`, `pub-data-urls_top-level-content`, `resources/data-links`, `resources/data-chapter`, `resources/data-picture` |
| ✅ | MUST | Keep the book away from files of the device ([3.3](https://www.w3.org/TR/epub-rs-33/#confreq-rs-file-urls), [3.4](https://www.w3.org/TR/epub-rs-34/#confreq-rs-file-urls)) | `pub-file-urls`, `resources/file-links`, `resources/files-blocked` |

## XML and languages

| | Level | Requirement | Tests |
| --- | --- | --- | --- |
| ✅ | MUST | Read XML the way the XML rules say ([3.3](https://www.w3.org/TR/epub-rs-33/#confreq-rs-xml-nval), [3.4](https://www.w3.org/TR/epub-rs-34/#confreq-rs-xml-nval)) | `pub-xml-non-validating_comment`, `xml/cdata-and-comments`, `xml/utf-16`, `xml/byte-order-mark`, `xml/html-entities` |
| ❌ | MUST | Replace entities that a chapter defines itself ([3.3](https://www.w3.org/TR/epub-rs-33/#confreq-rs-xml-nval), [3.4](https://www.w3.org/TR/epub-rs-34/#confreq-rs-xml-nval)) | `xml/internal-entity` |
| 🚫 | MUST | Report XML errors ([3.3](https://www.w3.org/TR/epub-rs-33/#confreq-rs-xml-nval), [3.4](https://www.w3.org/TR/epub-rs-34/#confreq-rs-xml-nval)) | `pub-xml-non-validating_unclosed` |
| ✅ | MUST | Handle XML namespaces ([3.3](https://www.w3.org/TR/epub-rs-33/#confreq-rs-xml-ns), [3.4](https://www.w3.org/TR/epub-rs-34/#confreq-rs-xml-ns)) | `xml/namespace-prefixes` |
| 🚫 | MUST | Report errors in XML namespaces ([3.3](https://www.w3.org/TR/epub-rs-33/#confreq-rs-xml-ns), [3.4](https://www.w3.org/TR/epub-rs-34/#confreq-rs-xml-ns)) | `pub-xml-names` |
| ✅ | SHOULD NOT | Don't load external parts of an XML file ([3.3](https://www.w3.org/TR/epub-rs-33/#confreq-rs-xml-extid), [3.4](https://www.w3.org/TR/epub-rs-34/#confreq-rs-xml-extid)) | `pub-xml-external-id`, `xml/external-entity`, `xml/external-dtd` |
| ❌ | MUST | Know the reading direction of title and authors ([3.3](https://www.w3.org/TR/epub-rs-33/#confreq-rs-pkg-dir-intro), [3.4](https://www.w3.org/TR/epub-rs-34/#confreq-rs-pkg-dir-intro)) | `pkg-dir_creator-rtl`, `pkg-dir_rtl-root-ltr`, `pkg-dir_rtl-root-unset`, `pkg-dir_unset-root-rtl`, `pkg-dir_unset-root-unset` |
| ✅ | MUST NOT | Don't use language and direction of the package for the chapters ([3.3](https://www.w3.org/TR/epub-rs-33/#confreq-rs-pkg-lang-no-content), [3.4](https://www.w3.org/TR/epub-rs-34/#confreq-rs-pkg-lang-no-content)) | `pkg-lang_but_not_content`, `pkg-dir_but_not_content` |

## Web

| | Level | Requirement | Tests |
| --- | --- | --- | --- |
| 🚫 | MAY | Allow books to use the network ([3.3](https://www.w3.org/TR/epub-rs-33/#sec-epub-rs-network-access), [3.4](https://www.w3.org/TR/epub-rs-34/#sec-epub-rs-network-access)) | `resources/network-used` |
| ✅ | SHOULD | Tell the user about network use and let them turn it off ([3.3](https://www.w3.org/TR/epub-rs-33/#sec-epub-rs-network-access), [3.4](https://www.w3.org/TR/epub-rs-34/#sec-epub-rs-network-access)) | `resources/network-blocked` |
| ✅ | SHOULD | Recognize links to the web and hand them over ([3.3](https://www.w3.org/TR/epub-rs-33/#sec-external-links-open), [3.4](https://www.w3.org/TR/epub-rs-34/#sec-external-links-open)) | `resources/web-links` |
| 📱 | SHOULD | Ask before a link opens, and open it in the browser ([3.3](https://www.w3.org/TR/epub-rs-33/#sec-external-links-open), [3.4](https://www.w3.org/TR/epub-rs-34/#sec-external-links-open)) | `pub-external-links` |
| 📱 | SHOULD | Ask before a link opens another app ([3.3](https://www.w3.org/TR/epub-rs-33/#sec-external-links-consent), [3.4](https://www.w3.org/TR/epub-rs-34/#sec-external-links-consent)) | `pub-external-links_consent` |

## EPUB file (container)

| | Level | Requirement | Tests |
| --- | --- | --- | --- |
| ✅ | MUST | Read the container of a book ([3.3](https://www.w3.org/TR/epub-rs-33/#confreq-rs-epub3-ocf), [3.4](https://www.w3.org/TR/epub-rs-34/#confreq-rs-epub3-ocf)) | `ocf-package_arbitrary`, `container/zip-comment` |
| ✅ | MUST | Resolve links from the root folder of the book ([3.3](https://www.w3.org/TR/epub-rs-33/#sec-container-iri-root), [3.4](https://www.w3.org/TR/epub-rs-34/#sec-container-iri-root)) | `ocf-url_link-relative`, `ocf-url_manifest`, `ocf-url_relative`, `ocf-url_link-path-absolute`, `ocf-url_link-leaking-relative`, `container/urls-stay-inside` |
| 🚫 | MUST | Give each book an address of its own for scripts ([3.3](https://www.w3.org/TR/epub-rs-33/#sec-container-iri-root), [3.4](https://www.w3.org/TR/epub-rs-34/#sec-container-iri-root)) | `ocf-url_origin`, `ocf-url_parse-path-absolute`, `ocf-url_parse-leaking-relative` |
| ✅ | SHOULD | Accept unusual file names ([3.3](https://www.w3.org/TR/epub-rs-33/#sec-container-filenames), [3.4](https://www.w3.org/TR/epub-rs-34/#sec-container-filenames)) | `container/file-names` |
| ✅ | MUST | Use the first package document ([3.3](https://www.w3.org/TR/epub-rs-33/#container-default-rendition), [3.4](https://www.w3.org/TR/epub-rs-34/#container-default-rendition)) | `ocf-package_multiple` |
| ➖ | MAY | Offer other versions of the same book ([3.3](https://www.w3.org/TR/epub-rs-33/#container-default-rendition), [3.4](https://www.w3.org/TR/epub-rs-34/#container-default-rendition)) | permission only |
| ✅ | SHOULD | Ignore metadata.xml with unknown content ([3.3](https://www.w3.org/TR/epub-rs-33/#sec-container-metainf), [3.4](https://www.w3.org/TR/epub-rs-34/#sec-container-metainf)) | `container/metadata-unknown` |
| ✅ | MUST NOT | Don't use the file list in META-INF/manifest.xml ([3.3](https://www.w3.org/TR/epub-rs-33/#sec-container-metainf), [3.4](https://www.w3.org/TR/epub-rs-34/#sec-container-metainf)) | `ocf-metainf-manifest` |
| ✅ | MUST | Decrypt before a signature is checked (signed books still open) ([3.3](https://www.w3.org/TR/epub-rs-33/#sec-container-metainf), [3.4](https://www.w3.org/TR/epub-rs-34/#sec-container-metainf)) | `container/signed` |
| ✅ | MUST NOT | Don't fail because of unknown files in META-INF ([3.3](https://www.w3.org/TR/epub-rs-33/#sec-container-metainf), [3.4](https://www.w3.org/TR/epub-rs-34/#sec-container-metainf)) | `ocf-metainf-inc` |
| ✅ | MUST | Refuse files that are split into parts ([3.3](https://www.w3.org/TR/epub-rs-33/#confreq-zip-mult), [3.4](https://www.w3.org/TR/epub-rs-34/#confreq-zip-mult)) | `ocf-zip-mult` |
| ✅ | MUST | Refuse other compression methods than Deflate ([3.3](https://www.w3.org/TR/epub-rs-33/#confreq-zip-comp), [3.4](https://www.w3.org/TR/epub-rs-34/#confreq-zip-comp)) | `ocf-zip-comp` |
| ✅ | MUST | Support ZIP64 for large files ([3.3](https://www.w3.org/TR/epub-rs-33/#confreq-zip-64), [3.4](https://www.w3.org/TR/epub-rs-34/#confreq-zip-64)) | `container/zip64` |
| ✅ | MUST | Refuse files with a ZIP password ([3.3](https://www.w3.org/TR/epub-rs-33/#confreq-zip-enc), [3.4](https://www.w3.org/TR/epub-rs-34/#confreq-zip-enc)) | `container/zip-password`, `container/zip-password-one-file` |
| ➖ | MAY | Unpack the book into a folder ([3.3](https://www.w3.org/TR/epub-rs-33/#confreq-zip-rootdir), [3.4](https://www.w3.org/TR/epub-rs-34/#confreq-zip-rootdir)) | permission only, the engine reads the file directly |
| 🚫 | MUST | Refuse unusual ZIP versions ([3.3](https://www.w3.org/TR/epub-rs-33/#confreq-zip-fld-version), [3.4](https://www.w3.org/TR/epub-rs-34/#confreq-zip-fld-version)) | `container/zip-version` |
| ✅ | MUST | Refuse unusual values for the compression method ([3.3](https://www.w3.org/TR/epub-rs-33/#confreq-zip-fld-comp), [3.4](https://www.w3.org/TR/epub-rs-34/#confreq-zip-fld-comp)) | `container/zip-compression-field` |
| 🚫 | MUST | Refuse files with extra ZIP records ([3.3](https://www.w3.org/TR/epub-rs-33/#confreq-zip-fld-er), [3.4](https://www.w3.org/TR/epub-rs-34/#confreq-zip-fld-er)) | `container/zip-extra-record` |
| ✅ | SHOULD | Read scrambled fonts ([3.3](https://www.w3.org/TR/epub-rs-33/#confreq-ocf-fobfus), [3.4](https://www.w3.org/TR/epub-rs-34/#confreq-ocf-fobfus)) | `ocf-font_obfuscation`, `ocf-font_obfuscation_bis`, `container/font-key` |
| ✅ |  | Say so when a book is copy protected (our own rule) | `container/copy-protected` |

## Package document

| | Level | Requirement | Tests |
| --- | --- | --- | --- |
| ✅ | MUST | Read the package document ([3.3](https://www.w3.org/TR/epub-rs-33/#confreq-rs-epub-pub), [3.4](https://www.w3.org/TR/epub-rs-34/#confreq-rs-epub-pub)) | `pkg-meta-unknown`, `package/cover` |
| ❌ | MUST | Show title and authors in the direction that the book names ([3.3](https://www.w3.org/TR/epub-rs-33/#confreq-rs-pkg-dir), [3.4](https://www.w3.org/TR/epub-rs-34/#confreq-rs-pkg-dir)) | `pkg-dir_creator-rtl`, `pkg-dir_rtl-root-ltr`, `pkg-dir_rtl-root-unset`, `pkg-dir_unset-root-rtl`, `pkg-dir_unset-root-unset` |
| ❌ | MUST | Find the direction of title and authors from the text ([3.3](https://www.w3.org/TR/epub-rs-33/#confreq-rs-pkg-dir-auto), [3.4](https://www.w3.org/TR/epub-rs-34/#confreq-rs-pkg-dir-auto)) | `pkg-dir-auto_root-rtl`, `pkg-dir-auto_root-unset` |
| ✅ | SHOULD NOT | Don't mix up two books with the same identifier ([3.3](https://www.w3.org/TR/epub-rs-33/#confreq-rs-pkg-unique-id), [3.4](https://www.w3.org/TR/epub-rs-34/#confreq-rs-pkg-unique-id)) | `pkg-unique-id`, `pkg-unique-id_duplicate` |
| ✅ | MUST | Clean up spaces in title, authors and other data ([3.3](https://www.w3.org/TR/epub-rs-33/#confreq-rs-pkg-whitespace), [3.4](https://www.w3.org/TR/epub-rs-34/#confreq-rs-pkg-whitespace)) | `pkg-meta-whitespace`, `package/whitespace` |
| ❌ | SHOULD | Know what kind of number an identifier is (ISBN, DOI) ([3.3](https://www.w3.org/TR/epub-rs-33/#sec-pkg-doc-metadata), [3.4](https://www.w3.org/TR/epub-rs-34/#sec-pkg-doc-metadata)) | `package/identifier-type` |
| ✅ | MUST | Use the first title ([3.3](https://www.w3.org/TR/epub-rs-33/#title-order), [3.4](https://www.w3.org/TR/epub-rs-34/#title-order)) | `pkg-title-order` |
| ✅ | MUST | Keep the order of the authors ([3.3](https://www.w3.org/TR/epub-rs-33/#confreq-rs-pkg-creator-order), [3.4](https://www.w3.org/TR/epub-rs-34/#confreq-rs-pkg-creator-order)) | `pkg-creator-order` |
| ✅ | MUST NOT | Don't fail because of unknown data ([3.3](https://www.w3.org/TR/epub-rs-33/#confreq-rs-pkg-meta-unknown), [3.4](https://www.w3.org/TR/epub-rs-34/#confreq-rs-pkg-meta-unknown)) | `pkg-meta-unknown`, `package/unknown-metadata`, `package/unknown-layout` |
| ✅ | SHOULD | Treat values with an unknown scheme as text ([3.3](https://www.w3.org/TR/epub-rs-33/#sec-pkg-doc-metadata), [3.4](https://www.w3.org/TR/epub-rs-34/#sec-pkg-doc-metadata)) | `package/unknown-metadata` |
| ➖ | MAY | Read linked records about the book ([3.3](https://www.w3.org/TR/epub-rs-33/#sec-pkg-doc-metadata), [3.4](https://www.w3.org/TR/epub-rs-34/#sec-pkg-doc-metadata)) | permission only |
| ✅ |  | Prefer the data in the package over linked records ([3.3](https://www.w3.org/TR/epub-rs-33/#sec-pkg-doc-metadata), [3.4](https://www.w3.org/TR/epub-rs-34/#sec-pkg-doc-metadata)) | `pkg-linked-records` |
| ✅ | MUST | Ignore unknown properties of files ([3.3](https://www.w3.org/TR/epub-rs-33/#confreq-rs-pkg-manifest-unknown), [3.4](https://www.w3.org/TR/epub-rs-34/#confreq-rs-pkg-manifest-unknown)) | `pkg-manifest-unknown` |
| 🚫 | SHOULD NOT | Don't show files that the book doesn't list ([3.3](https://www.w3.org/TR/epub-rs-33/#confreq-rendition-rs-manifest), [3.4](https://www.w3.org/TR/epub-rs-34/#confreq-rendition-rs-manifest)) | `pkg-manifest-unlisted-resource` |
| ✅ | MUST | Ignore unknown collections ([3.3](https://www.w3.org/TR/epub-rs-33/#confreq-rs-pkg-collections-unknown), [3.4](https://www.w3.org/TR/epub-rs-34/#confreq-rs-pkg-collections-unknown)) | `pkg-collections-unknown` |

## Order of the chapters

| | Level | Requirement | Tests |
| --- | --- | --- | --- |
| ✅ | MUST | Show the chapters in the order of the book ([3.3](https://www.w3.org/TR/epub-rs-33/#confreq-rs-spine-order), [3.4](https://www.w3.org/TR/epub-rs-34/#confreq-rs-spine-order)) | `pkg-spine-order`, `pkg-spine-order-svg`, `package/order-of-pages` |
| ✅ | MAY | Skip chapters that aren't part of the main text ([3.3](https://www.w3.org/TR/epub-rs-33/#confreq-rendition-rs-spine-nonlinear), [3.4](https://www.w3.org/TR/epub-rs-34/#confreq-rendition-rs-spine-nonlinear)) | `package/order-of-pages` |
| ✅ | MUST | Open such chapters when a link leads there ([3.3](https://www.w3.org/TR/epub-rs-33/#confreq-rendition-rs-spine-nonlinear), [3.4](https://www.w3.org/TR/epub-rs-34/#confreq-rendition-rs-spine-nonlinear)) | `pkg-spine-nonlinear-activation` |
| ✅ |  | Turn pages in the direction of the book ([3.3](https://www.w3.org/TR/epub-rs-33/#sec-pkg-doc-spine), [3.4](https://www.w3.org/TR/epub-rs-34/#sec-pkg-doc-spine)) | `pkg-spine-progression_ltr`, `pkg-spine-progression_rtl` |
| ✅ | MUST | Choose a direction when the book names none ([3.3](https://www.w3.org/TR/epub-rs-33/#confreq-rs-spine-progression-default), [3.4](https://www.w3.org/TR/epub-rs-34/#confreq-rs-spine-progression-default)) | `pkg-spine-progression-default` |
| ✅ | MUST | Don't guess the direction from fixed pages ([3.3](https://www.w3.org/TR/epub-rs-33/#confreq-rs-spine-progression-pre-paginated), [3.4](https://www.w3.org/TR/epub-rs-34/#confreq-rs-spine-progression-pre-paginated)) | `pkg-spine-progression-pre-paginated` |
| ✅ | MUST | Ignore unknown properties of chapters ([3.3](https://www.w3.org/TR/epub-rs-33/#confreq-rs-pkg-spine-unknown), [3.4](https://www.w3.org/TR/epub-rs-34/#confreq-rs-pkg-spine-unknown)) | `pkg-spine-unknown` |
| ✅ | MUST NOT | Don't skip chapters that come twice ([3.3](https://www.w3.org/TR/epub-rs-33/#confreq-rs-pkg-duplicate-item-rendering), [3.4](https://www.w3.org/TR/epub-rs-34/#confreq-rs-pkg-duplicate-item-rendering)) | `pkg-spine-duplicate-item-rendering` |
| ✅ | MUST | Keep positions in such chapters apart ([3.3](https://www.w3.org/TR/epub-rs-33/#confreq-rs-pkg-duplicate-item-rendering), [3.4](https://www.w3.org/TR/epub-rs-34/#confreq-rs-pkg-duplicate-item-rendering)) | `pkg-spine-duplicate-item-ui` |
| ✅ | MUST | Follow links to the first of them ([3.3](https://www.w3.org/TR/epub-rs-33/#confreq-rs-pkg-duplicate-item-rendering), [3.4](https://www.w3.org/TR/epub-rs-34/#confreq-rs-pkg-duplicate-item-rendering)) | `pkg-spine-duplicate-item-hyperlink` |
| ✅ | MUST | Let a chapter change the layout of the book ([3.3](https://www.w3.org/TR/epub-rs-33/#confreq-rs-pkg-spine-override), [3.4](https://www.w3.org/TR/epub-rs-34/#confreq-rs-pkg-spine-override)) | `fxl-spine-overrides_behave-as-global`, `fxl-spine-overrides_behave-as-global-bis`, `lay-pp-spine-overrides_behave-as-global`, `lay-pp-spine-overrides_behave-as-global-bis`, `lay-pp-spine-overrides_image-only-pp`, `lay-pp-spine-overrides_image-only-reflow`, `lay-pp-spine-overrides_image-spine-pp`, `lay-pp-spine-overrides_image-spine-reflow` |
| ✅ | MUST | Use only the first of two contradicting layouts ([3.3](https://www.w3.org/TR/epub-rs-33/#confreq-rs-pkg-spine-override-first), [3.4](https://www.w3.org/TR/epub-rs-34/#confreq-rs-pkg-spine-override-first)) | `fxl-spine-overrides_duplicate` |

## Old and new versions

| | Level | Requirement | Tests |
| --- | --- | --- | --- |
| ✅ | MUST NOT | Ignore the old table of contents in EPUB 3 books ([3.3](https://www.w3.org/TR/epub-rs-33/#confreq-rs-legacy), [3.4](https://www.w3.org/TR/epub-rs-34/#confreq-rs-legacy)) | `package/legacy-toc-ignored` |
| 🚫 | MUST NOT | Ignore other EPUB 2 features in EPUB 3 books ([3.3](https://www.w3.org/TR/epub-rs-33/#confreq-rs-legacy), [3.4](https://www.w3.org/TR/epub-rs-34/#confreq-rs-legacy)) | `package/legacy-ignored` |
| ✅ | MUST | Open books of older versions ([3.3](https://www.w3.org/TR/epub-rs-33/#confreq-rs-backward-epub), [3.4](https://www.w3.org/TR/epub-rs-34/#confreq-rs-backward-epub)) | `pkg-version-backward`, `package/version-2`, `package/version-1` |
| 🟡 | SHOULD | Show EPUB 2 books by the EPUB 2 rules ([3.3](https://www.w3.org/TR/epub-rs-33/#confreq-rs-backward-conf), [3.4](https://www.w3.org/TR/epub-rs-34/#confreq-rs-backward-conf)) | `package/version-2`, ❌ `package/dtbook` |
| ✅ | SHOULD | Try to open books of newer versions ([3.3](https://www.w3.org/TR/epub-rs-33/#confreq-rs-forward-epubn), [3.4](https://www.w3.org/TR/epub-rs-34/#confreq-rs-forward-epubn)) | `package/version-4` |
| ✅ | MAY | Support outdated features ([3.4](https://www.w3.org/TR/epub-rs-34/#sec-outdated)) | `html/epub-switch` |
| ✅ | MAY | Support features that are no longer recommended ([3.3](https://www.w3.org/TR/epub-rs-33/#confreq-rs-deprecated), [3.4](https://www.w3.org/TR/epub-rs-34/#confreq-rs-deprecated)) | `html/epub-switch` |
| ➖ | MAY | Support properties of other companies ([3.3](https://www.w3.org/TR/epub-rs-33/#sec-custom-properties), [3.4](https://www.w3.org/TR/epub-rs-34/#sec-custom-properties)) | permission only |

## Reflowable layout

| | Level | Requirement | Tests |
| --- | --- | --- | --- |
| 🟡 | SHOULD | Follow the settings for text that adapts to the screen ([3.3](https://www.w3.org/TR/epub-rs-33/#confreq-rs-epub3-presentational-meta)) | `lay-pkg-flow-paginated`, ❌ `lay-pkg-flow-scrolled-continuous`, ❌ `lay-pkg-flow-scrolled-doc`, ❌ `lay-reflow-align-x-center` |
| ✅ | MUST | Support text that adapts to the screen ([3.4](https://www.w3.org/TR/epub-rs-34/#sec-reflowable-layouts)) | `layout/reflowable-by-default`, `layout/pages-hold-everything`, `layout/other-screen-sizes` |
| ✅ | MUST | Assume adaptable text when the book says nothing ([3.3](https://www.w3.org/TR/epub-rs-33/#layout-default), [3.4](https://www.w3.org/TR/epub-rs-34/#layout-default)) | `lay-pp-layout-default`, `lay-fxl-layout-default`, `layout/reflowable-by-default` |
| ✅ | MAY | Split text into pages ([3.3](https://www.w3.org/TR/epub-rs-33/#layout), [3.4](https://www.w3.org/TR/epub-rs-34/#sec-reflowable-layouts)) | `layout/pages-hold-everything` |
| ✅ | SHOULD | Split text into pages when the book asks for it ([3.3](https://www.w3.org/TR/epub-rs-33/#paginated-dd)) | `lay-pkg-flow-paginated` |
| ❌ | SHOULD | Scroll through the whole book when it asks for it ([3.3](https://www.w3.org/TR/epub-rs-33/#scrolled-continuous-dd)) | `lay-pkg-flow-scrolled-continuous` |
| ❌ | SHOULD | Scroll through each chapter when the book asks for it ([3.3](https://www.w3.org/TR/epub-rs-33/#scrolled-doc-dd)) | `lay-pkg-flow-scrolled-doc` |
| ❌ | MUST | Scroll in the direction in which the text runs ([3.3](https://www.w3.org/TR/epub-rs-33/#flow)) | `layout/scroll-direction` |
| ✅ | MUST | Ignore the scroll setting for fixed pages ([3.3](https://www.w3.org/TR/epub-rs-33/#flow)) | `lay-rendition-flow-pre-pag` |
| ➖ | MAY | Let users choose between pages and scrolling ([3.3](https://www.w3.org/TR/epub-rs-33/#flow)) | permission only |
| ❌ | SHOULD | Center the content when a chapter asks for it ([3.3](https://www.w3.org/TR/epub-rs-33/#align-x-center)) | `lay-reflow-align-x-center` |
| ❌ | MUST | Then center every page ([3.3](https://www.w3.org/TR/epub-rs-33/#reflow-align-x-center)) | `lay-reflow-align-x-center` |

## Fixed layout

| | Level | Requirement | Tests |
| --- | --- | --- | --- |
| ✅ | MUST | Support fixed pages ([3.3](https://www.w3.org/TR/epub-rs-33/#confreq-rs-epub3-fxl), [3.4](https://www.w3.org/TR/epub-rs-34/#confreq-rs-epub3-fxl)) | `lay-pp-spread-none`, `lay-fxl-spread-none`, `lay-pp-embedded-images`, `lay-pp-embedded-images-svg`, `lay-pp-images-in-spine`, `lay-pp-images-mixed` |
| ✅ | MUST | Make exactly one page of each chapter ([3.3](https://www.w3.org/TR/epub-rs-33/#layout), [3.4](https://www.w3.org/TR/epub-rs-34/#def-layout-pre-paginated)) | `lay-pp-layout-pre-paginated`, `lay-fxl-layout-pre-paginated` |
| ✅ | SHOULD | Use as much of the screen as possible, without extra borders ([3.3](https://www.w3.org/TR/epub-rs-33/#sec-fxl-viewport), [3.4](https://www.w3.org/TR/epub-rs-34/#sec-pre-paginated-layouts)) | `layout/fills-the-screen`, `layout/background-fills-the-page` |
| ✅ | MUST | Use the page size of the chapter and cut what is outside ([3.3](https://www.w3.org/TR/epub-rs-33/#confreq-fxl-rs-xhtml-icb-def), [3.4](https://www.w3.org/TR/epub-rs-34/#confreq-fxl-rs-xhtml-icb-def)) | `lay-pp-xhtml-icb`, `lay-fxl-xhtml-icb`, `lay-pp-xhtml-icb_multi`, `lay-fxl-xhtml-icb_multi`, `lay-fxl-xhtml-icb_device_sizes` |
| ✅ | SHOULD | Read page sizes with a unit, such as 500px ([3.3](https://www.w3.org/TR/epub-rs-33/#confreq-fxl-rs-xhtml-icb-units), [3.4](https://www.w3.org/TR/epub-rs-34/#confreq-fxl-rs-xhtml-icb-units)) | `lay-pp-xhtml-icb_units`, `lay-fxl-xhtml-icb_units` |
| ✅ | MUST | Ignore page sizes that aren't numbers ([3.3](https://www.w3.org/TR/epub-rs-33/#confreq-fxl-rs-xhtml-icb-units), [3.4](https://www.w3.org/TR/epub-rs-34/#confreq-fxl-rs-xhtml-icb-units)) | `layout/without-dimensions` |
| ✅ | SHOULD | Read page sizes with spelling mistakes ([3.3](https://www.w3.org/TR/epub-rs-33/#confreq-fxl-rs-xhtml-icb_invalid_meta), [3.4](https://www.w3.org/TR/epub-rs-34/#confreq-fxl-rs-xhtml-icb_invalid_meta)) | `lay-pp-xhtml-icb_invalid_meta`, `lay-fxl-xhtml-icb_invalid_meta` |
| ✅ | MUST | Use the first of several widths and heights ([3.3](https://www.w3.org/TR/epub-rs-33/#confreq-fxl-rs-xhtml-icb_repeated-in-meta), [3.4](https://www.w3.org/TR/epub-rs-34/#confreq-fxl-rs-xhtml-icb_repeated-in-meta)) | `lay-pp-xhtml-icb_repeated-in-meta`, `lay-fxl-xhtml-icb_repeated-in-meta` |
| ✅ | MUST | Use the first of several page sizes ([3.3](https://www.w3.org/TR/epub-rs-33/#confreq-fxl-rs-xhtml-multiple-icb-def), [3.4](https://www.w3.org/TR/epub-rs-34/#confreq-fxl-rs-xhtml-multiple-icb-def)) | `lay-pp-xhtml-icb_multi_declarations`, `lay-fxl-xhtml-icb_multi_declarations` |
| ✅ | MAY | Choose a page size when the chapter has none ([3.3](https://www.w3.org/TR/epub-rs-33/#sec-fxl-dimensions), [3.4](https://www.w3.org/TR/epub-rs-34/#sec-fxl-dimensions)) | `layout/without-dimensions` |
| ✅ | MAY | Leave space around pages with another shape than the screen ([3.3](https://www.w3.org/TR/epub-rs-33/#confreq-fxl-rs-xhtml-icb-ratio), [3.4](https://www.w3.org/TR/epub-rs-34/#confreq-fxl-rs-xhtml-icb-ratio)) | `layout/keeps-the-ratio` |
| ✅ | MUST | Use the page size of SVG chapters ([3.3](https://www.w3.org/TR/epub-rs-33/#confreq-fxl-rs-svg), [3.4](https://www.w3.org/TR/epub-rs-34/#confreq-fxl-rs-svg)) | `lay-pp-svg-icb_multi`, `lay-fxl-svg-icb_multi` |
| ✅ | MUST | Ignore everything else in the viewport tag ([3.3](https://www.w3.org/TR/epub-rs-33/#viewport-meta-prop), [3.4](https://www.w3.org/TR/epub-rs-34/#viewport-meta-prop)) | `lay-viewport-meta-prop` |
| ✅ | MUST | Allow both orientations when the book names none ([3.3](https://www.w3.org/TR/epub-rs-33/#fxl-orientation-default)) | `lay-fxl-orientation-default` |
| ❌ | SHOULD | Show pages in landscape or portrait format as the book asks ([3.3](https://www.w3.org/TR/epub-rs-33/#orientation)) | `lay-fxl-orientation-landscape` |

## Two pages side by side

| | Level | Requirement | Tests |
| --- | --- | --- | --- |
| ✅ | MUST NOT | Show single pages when the book asks for it ([3.3](https://www.w3.org/TR/epub-rs-33/#spread)) | `lay-fxl-spread-none`, `lay-pp-spread-none` |
| ✅ | MAY | Decide freely when the book leaves it open ([3.3](https://www.w3.org/TR/epub-rs-33/#spread)) | `lay-fxl-spread-auto`, `lay-fxl-spread-default` |
| ❌ | SHOULD | Show two pages in landscape format ([3.3](https://www.w3.org/TR/epub-rs-33/#spread)) | `lay-fxl-spread-landscape` |
| ❌ | SHOULD | Always show two pages when the book asks for it ([3.3](https://www.w3.org/TR/epub-rs-33/#spread)) | `lay-fxl-spread-both`, `layout/spread-portrait` |
| ❌ | MUST NOT | Leave no gap between the two pages ([3.3](https://www.w3.org/TR/epub-rs-33/#layout-pre-paginated), [3.4](https://www.w3.org/TR/epub-rs-34/#layout-pre-paginated)) | `lay-pp-layout-pre-paginated-spreads`, `lay-fxl-layout-pre-paginated-spreads` |
| ✅ | SHOULD | Know on which side a page belongs ([3.3](https://www.w3.org/TR/epub-rs-33/#page-spread), [3.4](https://www.w3.org/TR/epub-rs-34/#sec-synthetic-spreads)) | `package/spread-sides` |
| ❌ | SHOULD | Put pages on the left side ([3.3](https://www.w3.org/TR/epub-rs-33/#page-spread), [3.4](https://www.w3.org/TR/epub-rs-34/#sec-synthetic-spreads)) | `lay-pp-page-spread-left`, `lay-fxl-page-spread-left` |
| ❌ | SHOULD | Put pages on the right side ([3.3](https://www.w3.org/TR/epub-rs-33/#page-spread), [3.4](https://www.w3.org/TR/epub-rs-34/#sec-synthetic-spreads)) | `lay-pp-page-spread-right`, `lay-fxl-page-spread-right` |
| ❌ | SHOULD | Put single pages in the center ([3.3](https://www.w3.org/TR/epub-rs-33/#page-spread), [3.4](https://www.w3.org/TR/epub-rs-34/#sec-synthetic-spreads)) | `fxl-page-spread-center` |
| ❌ | MUST | The side of a page wins over page breaks in CSS ([3.3](https://www.w3.org/TR/epub-rs-33/#page-break-precedence), [3.4](https://www.w3.org/TR/epub-rs-34/#page-break-precedence)) | `fxl-page-spread-break` |
| ❌ | SHOULD | Join two pages that belong together ([3.3](https://www.w3.org/TR/epub-rs-33/#fxl-page-spread-combined), [3.4](https://www.w3.org/TR/epub-rs-34/#fxl-page-spread-combined)) | `lay-pp-page-spread-combined`, `lay-fxl-page-spread-combined` |
| ❌ | SHOULD | Show the first page alone ([3.4](https://www.w3.org/TR/epub-rs-34/#sec-synthetic-spreads)) | `layout/first-page-alone` |
| ✅ | SHOULD | Start adaptable text after a fixed page on a new page ([3.3](https://www.w3.org/TR/epub-rs-33/#page-layout-both)) | `lay-page-layout-both` |
| ❌ | MUST | Put adaptable text on the side that the book names ([3.3](https://www.w3.org/TR/epub-rs-33/#page-spread-flow)) | `lay-page-layout-both-spread` |
| ✅ | SHOULD | Start a fixed page after adaptable text on a new page ([3.3](https://www.w3.org/TR/epub-rs-33/#page-spread-both-pre-pag)) | `lay-page-layout-both` |

## Webtoons (roll layout)

| | Level | Requirement | Tests |
| --- | --- | --- | --- |
| ❌ | SHOULD | Show the pictures of a roll ([3.4](https://www.w3.org/TR/epub-rs-34/#sec-roll-layouts)) | `lay-roll-embedded-images`, `lay-roll-embedded-images-svg`, `lay-roll-images-in-spine`, `lay-roll-images-mixed` |
| ❌ | MUST | Join them without gaps ([3.4](https://www.w3.org/TR/epub-rs-34/#sec-roll-layouts)) | `layout/roll-joins-pages` |
| ✅ | MUST | Ignore other layouts of single chapters ([3.4](https://www.w3.org/TR/epub-rs-34/#sec-roll-layouts)) | `layout/roll-ignores-overrides` |

## XHTML chapters

| | Level | Requirement | Tests |
| --- | --- | --- | --- |
| ✅ | MUST | Show XHTML chapters ([3.3](https://www.w3.org/TR/epub-rs-33/#confreq-rs-epub3-xhtml), [3.4](https://www.w3.org/TR/epub-rs-34/#confreq-rs-epub3-xhtml)) | `cnt-xhtml-support` |
| ✅ | MUST | Follow the HTML rules (see “HTML in detail”) ([3.3](https://www.w3.org/TR/epub-rs-33/#confreq-html-rs-behavior), [3.4](https://www.w3.org/TR/epub-rs-34/#confreq-html-rs-behavior)) | `html/headings`, `html/paragraphs`, `html/lists`, `html/tables`, `html/pictures`, `html/links`, `html/unknown-elements` |
| ✅ | MAY | RDFa doesn't disturb ([3.3](https://www.w3.org/TR/epub-rs-33/#sec-xhtml-rdfa), [3.4](https://www.w3.org/TR/epub-rs-34/#sec-xhtml-rdfa)) | `html/rdfa` |
| ✅ | MAY | Microdata don't disturb ([3.3](https://www.w3.org/TR/epub-rs-33/#sec-xhtml-microdata), [3.4](https://www.w3.org/TR/epub-rs-34/#sec-xhtml-microdata)) | `html/microdata` |
| ✅ | MAY | Translation marks (ITS) don't disturb ([3.4](https://www.w3.org/TR/epub-rs-34/#sec-xhtml-its)) | `html/its` |
| ✅ | MAY | Attributes of other companies don't disturb ([3.3](https://www.w3.org/TR/epub-rs-33/#sec-xhtml-custom-attributes), [3.4](https://www.w3.org/TR/epub-rs-34/#sec-xhtml-custom-attributes)) | `html/custom-attributes` |
| ✅ | MAY | Forms are shown but can't send anything ([3.3](https://www.w3.org/TR/epub-rs-33/#sec-xhtml-forms), [3.4](https://www.w3.org/TR/epub-rs-34/#sec-xhtml-forms)) | `html/forms` |
| ✅ | MUST | Read formulas (see “Formulas in detail”) ([3.3](https://www.w3.org/TR/epub-rs-33/#confreq-mathml-rs-behavior), [3.4](https://www.w3.org/TR/epub-rs-34/#confreq-mathml-rs-behavior)) | `cnt-mathml-support` |
| ✅ | MUST | Draw formulas (see “Formulas in detail”) ([3.3](https://www.w3.org/TR/epub-rs-33/#confreq-mathml-rs-render), [3.4](https://www.w3.org/TR/epub-rs-34/#confreq-mathml-rs-render)) | `cnt-mathml-support` |
| ➖ | MAY | Draw Content MathML ([3.3](https://www.w3.org/TR/epub-rs-33/#confreq-mathml-rs-anno), [3.4](https://www.w3.org/TR/epub-rs-34/#confreq-mathml-rs-anno)) | permission only, the engine hides it |
| ✅ | MUST | Show drawings in the text ([3.3](https://www.w3.org/TR/epub-rs-33/#confreq-svg-rs-embed), [3.4](https://www.w3.org/TR/epub-rs-34/#confreq-svg-rs-embed)) | `cnt-svg-embedded` |
| ✅ | MUST NOT | Don't use the styles of the chapter for separate SVG files ([3.3](https://www.w3.org/TR/epub-rs-33/#confreq-svg-rs-css-embed-ref), [3.4](https://www.w3.org/TR/epub-rs-34/#confreq-svg-rs-css-embed-ref)) | `cnt-svg-css-reference` |
| ❌ | MUST | Use the styles of the chapter for drawings inside the text ([3.3](https://www.w3.org/TR/epub-rs-33/#confreq-svg-rs-css-embed-inc), [3.4](https://www.w3.org/TR/epub-rs-34/#confreq-svg-rs-css-embed-inc)) | `cnt-svg-css-inclusion` |

## SVG chapters

| | Level | Requirement | Tests |
| --- | --- | --- | --- |
| ✅ | MUST | Show SVG chapters ([3.3](https://www.w3.org/TR/epub-rs-33/#confreq-rs-epub3-svg), [3.4](https://www.w3.org/TR/epub-rs-34/#confreq-rs-epub3-svg)) | `cnt-svg-support` |
| 🟡 | MUST | Follow the SVG rules (see “Drawings in detail”) ([3.3](https://www.w3.org/TR/epub-rs-33/#confreq-svg-rs-behavior), [3.4](https://www.w3.org/TR/epub-rs-34/#confreq-svg-rs-behavior)) | `cnt-svg-support`, `svg/shapes`, `svg/text`, ❌ `svg/links` |
| ✅ | MUST | Use CSS in drawings ([3.3](https://www.w3.org/TR/epub-rs-33/#confreq-svg-rs-css), [3.4](https://www.w3.org/TR/epub-rs-34/#confreq-svg-rs-css)) | `cnt-svg-css`, `svg/own-styles` |
| 🚫 | MUST | Follow the script rules in SVG ([3.3](https://www.w3.org/TR/epub-rs-33/#confreq-svg-rs-script), [3.4](https://www.w3.org/TR/epub-rs-34/#confreq-svg-rs-script)) | `scr-readingsystem-support_svg` |

## Styles (CSS)

| | Level | Requirement | Tests |
| --- | --- | --- | --- |
| ✅ | MUST | Use the styles of the book ([3.3](https://www.w3.org/TR/epub-rs-33/#confreq-rs-epub3-css), [3.4](https://www.w3.org/TR/epub-rs-34/#confreq-rs-epub3-css)) | `css/cascade`, `css/selectors` |
| 🟡 | MUST | Support CSS as the W3C defines it (see “CSS in detail”) ([3.3](https://www.w3.org/TR/epub-rs-33/#confreq-css-rs-support), [3.4](https://www.w3.org/TR/epub-rs-34/#confreq-css-rs-support)) | `css/cascade`, `css/selectors`, `css/imports`, `css/media`, `css/margins-and-padding`, `css/float`, `css/tables`, ❌ `css/counters`, ❌ `css/first-letter`, ❌ `css/first-line`, ❌ `css/inline-boxes` |
| 🟡 | SHOULD | Support newer CSS modules ([3.3](https://www.w3.org/TR/epub-rs-33/#confreq-css-rs-modules), [3.4](https://www.w3.org/TR/epub-rs-34/#confreq-css-rs-modules)) | `css/flexible-boxes`, `css/grids`, `css/columns`, `css/transforms`, `css/gradients`, `css/variables-and-math`, ❌ `css/vertical-writing`, ❌ `css/text-shadows` |
| ✅ | MUST | Use fonts of the book: OpenType, TrueType, WOFF, WOFF2 ([3.3](https://www.w3.org/TR/epub-rs-33/#confreq-css-rs-fonts), [3.4](https://www.w3.org/TR/epub-rs-34/#confreq-css-rs-fonts)) | `cnt-css-fonts_ot`, `cnt-css-fonts_tt`, `cnt-css-fonts_woff`, `cnt-css-fonts_woff2` |
| ✅ | SHOULD | -epub-hyphens ([3.3](https://www.w3.org/TR/epub-rs-33/#confreq-css-rs-prefixed), [3.4](https://www.w3.org/TR/epub-rs-34/#confreq-css-rs-prefixed)) | `css-epub-hyphens` |
| ❌ | SHOULD | -epub-line-break ([3.3](https://www.w3.org/TR/epub-rs-33/#confreq-css-rs-prefixed), [3.4](https://www.w3.org/TR/epub-rs-34/#confreq-css-rs-prefixed)) | `css-epub-line-break` |
| ✅ | SHOULD | -epub-text-align-last ([3.3](https://www.w3.org/TR/epub-rs-33/#confreq-css-rs-prefixed), [3.4](https://www.w3.org/TR/epub-rs-34/#confreq-css-rs-prefixed)) | `css-epub-text-align-last` |
| ❌ | SHOULD | -epub-text-combine-horizontal ([3.3](https://www.w3.org/TR/epub-rs-33/#confreq-css-rs-prefixed), [3.4](https://www.w3.org/TR/epub-rs-34/#confreq-css-rs-prefixed)) | `css-epub-text-combine-horizontal` |
| ❌ | SHOULD | -epub-text-emphasis ([3.3](https://www.w3.org/TR/epub-rs-33/#confreq-css-rs-prefixed), [3.4](https://www.w3.org/TR/epub-rs-34/#confreq-css-rs-prefixed)) | `css-epub-text-emphasis` |
| ❌ | SHOULD | -epub-text-orientation ([3.3](https://www.w3.org/TR/epub-rs-33/#confreq-css-rs-prefixed), [3.4](https://www.w3.org/TR/epub-rs-34/#confreq-css-rs-prefixed)) | `css-epub-text-orientation` |
| ❌ | SHOULD | -epub-text-transform ([3.3](https://www.w3.org/TR/epub-rs-33/#confreq-css-rs-prefixed), [3.4](https://www.w3.org/TR/epub-rs-34/#confreq-css-rs-prefixed)) | `css-epub-text-transform` |
| ❌ | SHOULD | -epub-text-underline-position ([3.3](https://www.w3.org/TR/epub-rs-33/#confreq-css-rs-prefixed), [3.4](https://www.w3.org/TR/epub-rs-34/#confreq-css-rs-prefixed)) | `css-epub-text-underline-position` |
| ✅ | SHOULD | -epub-word-break ([3.3](https://www.w3.org/TR/epub-rs-33/#confreq-css-rs-prefixed), [3.4](https://www.w3.org/TR/epub-rs-34/#confreq-css-rs-prefixed)) | `css-epub-word-break` |
| ❌ | SHOULD | -epub-writing-mode ([3.3](https://www.w3.org/TR/epub-rs-33/#confreq-css-rs-prefixed), [3.4](https://www.w3.org/TR/epub-rs-34/#confreq-css-rs-prefixed)) | `css-epub-writing-mode` |
| 🟡 | SHOULD | Use the style sheets as they are written ([3.3](https://www.w3.org/TR/epub-rs-33/#confreq-css-creator-styles), [3.4](https://www.w3.org/TR/epub-rs-34/#confreq-css-creator-styles)) | `css/imports`, `css/charset`, ❌ `css/alternate-style-sheets`, ❌ `css/style-sheet-instruction` |
| ✅ | SHOULD | Use the usual look for HTML without styles ([3.3](https://www.w3.org/TR/epub-rs-33/#confreq-css-rs-html-default), [3.4](https://www.w3.org/TR/epub-rs-34/#confreq-css-rs-html-default)) | `html/headings`, `html/paragraphs`, `html/lists`, `html/definition-lists`, `html/quotations-and-figures`, `html/emphasis`, `html/sub-and-sup`, `html/small-and-mark`, `html/lines-in-text` |
| ✅ | SHOULD NOT | Don't change the styles of the book without need ([3.3](https://www.w3.org/TR/epub-rs-33/#confreq-css-overrides)) | `css/font-size`, `css/line-height`, `css/margins-and-padding`, `css/colors` |
| ✅ | MAY | Let users change size, font, colors, spacing and alignment ([3.3](https://www.w3.org/TR/epub-rs-33/#confreq-css-user-styles), [3.4](https://www.w3.org/TR/epub-rs-34/#confreq-css-overrides)) | `reader/font-size`, `reader/font-family`, `reader/line-height`, `reader/colors`, `reader/margins`, `reader/alignment` |

## Scripts

| | Level | Requirement | Tests |
| --- | --- | --- | --- |
| 🚫 | SHOULD | Run scripts ([3.3](https://www.w3.org/TR/epub-rs-33/#confreq-rs-scripted), [3.4](https://www.w3.org/TR/epub-rs-34/#confreq-rs-scripted)) | `scr-support`, `scr-support_iframe`, `scr-support_svg` |
| 🚫 | SHOULD | Run scripts in frames of adaptable text ([3.3](https://www.w3.org/TR/epub-rs-33/#confreq-rs-scripted-reflow-support), [3.4](https://www.w3.org/TR/epub-rs-34/#confreq-rs-scripted-reflow-support)) | `scr-support_iframe` |
| 🚫 | SHOULD | Run scripts in fixed pages ([3.3](https://www.w3.org/TR/epub-rs-33/#confreq-rs-scripted-fxl-support), [3.4](https://www.w3.org/TR/epub-rs-34/#confreq-rs-scripted-fxl-support)) | `scr-support_svg` |
| 🚫 | SHOULD | Run scripts in scrolled text ([3.3](https://www.w3.org/TR/epub-rs-33/#confreq-rs-scripted-scrolled), [3.4](https://www.w3.org/TR/epub-rs-34/#confreq-rs-scripted-scrolled)) | `scr-support_scrolled-continuous`, `scr-support_scrolled-doc` |
| ➖ | MAY | Run scripts elsewhere ([3.3](https://www.w3.org/TR/epub-rs-33/#confreq-rs-scripted-optional-support), [3.4](https://www.w3.org/TR/epub-rs-34/#confreq-rs-scripted-optional-support)) | permission only |
| ➖ | MAY | Behave like a browser with scripts ([3.3](https://www.w3.org/TR/epub-rs-33/#confreq-rs-scripted-ua), [3.4](https://www.w3.org/TR/epub-rs-34/#confreq-rs-scripted-ua)) | permission only |
| 🚫 | MUST | Give the scripts of each book an origin of their own ([3.3](https://www.w3.org/TR/epub-rs-33/#confreq-rs-scripted-origin), [3.4](https://www.w3.org/TR/epub-rs-34/#confreq-rs-scripted-origin)) | `scr-support_origin`, `scr-support_origin_unique` |
| ✅ | MUST NOT | Don't let frames change the page around them ([3.3](https://www.w3.org/TR/epub-rs-33/#confreq-rs-scripted-container), [3.4](https://www.w3.org/TR/epub-rs-34/#confreq-rs-scripted-container)) | `scr-not-support_ccscript-modify-host`, `scr-not-support_ccscript-modify-size` |
| ✅ | MAY | Limit what scripts can do ([3.3](https://www.w3.org/TR/epub-rs-33/#confreq-rs-scripted-limit), [3.4](https://www.w3.org/TR/epub-rs-34/#confreq-rs-scripted-limit)) | `sec-untrusted-consent_scripting` |
| 🚫 | MUST | Offer the epubReadingSystem object to scripts ([3.3](https://www.w3.org/TR/epub-rs-33/#confreq-rs-scripted-readingsystem-object), [3.4](https://www.w3.org/TR/epub-rs-34/#confreq-rs-scripted-readingsystem-object)) | `scr-readingsystem-support`, `scr-readingsystem-features` |
| ✅ | MUST | Show the replacement for scripted content when scripts are off ([3.3](https://www.w3.org/TR/epub-rs-33/#confreq-rs-scripted-flbk), [3.4](https://www.w3.org/TR/epub-rs-34/#confreq-rs-scripted-flbk)) | `scr-support-fallback`, `html/scripts-and-templates` |
| ✅ | MAY | Keep scripts from storing data ([3.3](https://www.w3.org/TR/epub-rs-33/#confreq-rs-scripted-storage-block), [3.4](https://www.w3.org/TR/epub-rs-34/#confreq-rs-scripted-storage-block)) | `scr-storage-delete` |
| ✅ | SHOULD | Let users delete stored data ([3.3](https://www.w3.org/TR/epub-rs-33/#confreq-rs-scripted-storage-delete), [3.4](https://www.w3.org/TR/epub-rs-34/#confreq-rs-scripted-storage-delete)) | `scr-storage-delete` |
| 🚫 | SHOULD | Pass touches to scripts first ([3.3](https://www.w3.org/TR/epub-rs-33/#sec-scripted-content-events), [3.4](https://www.w3.org/TR/epub-rs-34/#sec-scripted-content-events)) | `scripts/events` |
| 🚫 | MUST | Offer the epubReadingSystem object in every scripted file ([3.3](https://www.w3.org/TR/epub-rs-33/#scripting-req-readingsystem), [3.4](https://www.w3.org/TR/epub-rs-34/#scripting-req-readingsystem)) | `scr-readingsystem-support_iframe`, `scr-readingsystem-support_iframe_svg`, `scr-readingsystem-support_svg` |
| 🚫 | MUST | Answer questions about features correctly ([3.3](https://www.w3.org/TR/epub-rs-33/#app-ers-hasFeature-desc), [3.4](https://www.w3.org/TR/epub-rs-34/#app-ers-hasFeature-desc)) | `scr-readingsystem-features` |
| 🚫 | MUST | Know the features that the spec lists ([3.3](https://www.w3.org/TR/epub-rs-33/#scripting-req-readingsystem-features), [3.4](https://www.w3.org/TR/epub-rs-34/#scripting-req-readingsystem-features)) | `scr-readingsystem-features` |
| ➖ | MAY | Add features of one's own ([3.3](https://www.w3.org/TR/epub-rs-33/#app-ers-hasFeature-features), [3.4](https://www.w3.org/TR/epub-rs-34/#app-ers-hasFeature-features)) | permission only |

## Table of contents

| | Level | Requirement | Tests |
| --- | --- | --- | --- |
| ✅ | MUST | Read the navigation document ([3.3](https://www.w3.org/TR/epub-rs-33/#sec-nav-rs-conf), [3.4](https://www.w3.org/TR/epub-rs-34/#sec-nav-rs-conf)) | `nav-spine_in-spine`, `nav/many-levels`, `nav/in-other-folder` |
| ✅ | MUST | Offer all links and headings of the table of contents ([3.3](https://www.w3.org/TR/epub-rs-33/#confreq-nav-toc-access), [3.4](https://www.w3.org/TR/epub-rs-34/#confreq-nav-toc-access)) | `nav-access`, `nav/headings-without-link`, `nav/many-levels` |
| ✅ | SHOULD | Use the description of pictures in the table of contents ([3.3](https://www.w3.org/TR/epub-rs-33/#confreq-nav-alt-text), [3.4](https://www.w3.org/TR/epub-rs-34/#confreq-nav-alt-text)) | `nav-non-text_img`, `nav-non-text_img_title` |
| ✅ | SHOULD | Know the page numbers of the printed book ([3.3](https://www.w3.org/TR/epub-rs-33/#confreq-nav-pagelist-access), [3.4](https://www.w3.org/TR/epub-rs-34/#confreq-nav-pagelist-access)) | `nav/page-list` |
| ✅ | MAY | Know the important places of the book ([3.3](https://www.w3.org/TR/epub-rs-33/#confreq-nav-landmarks-access), [3.4](https://www.w3.org/TR/epub-rs-34/#confreq-nav-landmarks-access)) | `nav/landmarks` |
| ❌ | MAY | Offer other lists, such as figures ([3.3](https://www.w3.org/TR/epub-rs-33/#confreq-nav-other-access), [3.4](https://www.w3.org/TR/epub-rs-34/#confreq-nav-other-access)) | `nav/other-lists` |
| ✅ | MUST | Jump to the place of a link ([3.3](https://www.w3.org/TR/epub-rs-33/#confreq-nav-activation), [3.4](https://www.w3.org/TR/epub-rs-34/#confreq-nav-activation)) | `nav-activation` |
| ✅ | MUST NOT | Show no numbers that the book doesn't have ([3.3](https://www.w3.org/TR/epub-rs-33/#confreq-nav-ol-style), [3.4](https://www.w3.org/TR/epub-rs-34/#confreq-nav-ol-style)) | `nav-spine_in-spine-no-list-style` |
| ✅ | MUST | Offer links that are hidden in the text ([3.3](https://www.w3.org/TR/epub-rs-33/#confreq-nav-toc-access), [3.4](https://www.w3.org/TR/epub-rs-34/#confreq-nav-hidden)) | `nav-spine_in-spine-hidden-toc-html`, `nav-spine_in-spine-hidden-toc-css`, `nav/hidden-attribute` |
| ✅ | MUST | All of this also when the contents are a page of the book ([3.3](https://www.w3.org/TR/epub-rs-33/#confreq-nav-spine), [3.4](https://www.w3.org/TR/epub-rs-34/#confreq-nav-spine)) | `nav-spine_in-spine`, `nav-spine_not-in-spine`, `nav/shown-in-the-spine` |

## Reading aloud

| | Level | Requirement | Tests |
| --- | --- | --- | --- |
| ❌ | MAY | Read text with a computer voice ([3.4](https://www.w3.org/TR/epub-rs-34/#sec-tts)) | `speech/voice` |
| ❌ | SHOULD | Skip, leave and mark text while the computer voice reads ([3.4](https://www.w3.org/TR/epub-rs-34/#sec-tts)) | `speech/voice` |
| ❌ | SHOULD | Play recorded speech along with the text ([3.3](https://www.w3.org/TR/epub-rs-33/#confreq-rs-epub3-mo), [3.4](https://www.w3.org/TR/epub-rs-34/#confreq-rs-epub3-mo)) | `mol-support_xhtml`, `mol-support_xhtml-fxl`, `mol-css` |
| ✅ | MUST | Ignore recorded speech when it isn't supported ([3.3](https://www.w3.org/TR/epub-rs-33/#confreq-rs-epub3-mo-ignore), [3.4](https://www.w3.org/TR/epub-rs-34/#confreq-rs-epub3-mo-ignore)) | `mol-ignore` |
| ❌ | MUST | Find the recordings of a chapter ([3.3](https://www.w3.org/TR/epub-rs-33/#confreq-rs-loading-mol), [3.4](https://www.w3.org/TR/epub-rs-34/#confreq-rs-loading-mol)) | `mol-support_xhtml`, `mol-support_xhtml-fxl` |
| ❌ | MUST | Play recordings of XHTML chapters ([3.3](https://www.w3.org/TR/epub-rs-33/#confreq-rs-xhtml-svg), [3.4](https://www.w3.org/TR/epub-rs-34/#confreq-rs-xhtml-svg)) | `mol-support_xhtml`, `mol-support_xhtml-fxl` |
| ❌ | MUST | Start at the right place and go on with the next chapter ([3.3](https://www.w3.org/TR/epub-rs-33/#sec-behaviors-loading), [3.4](https://www.w3.org/TR/epub-rs-34/#sec-behaviors-loading)) | `mol-support_xhtml-load`, `mol-support_xhtml-load-fxl`, `mol-support_xhtml-load-next`, `mol-support_xhtml-load-next-fxl` |
| ❌ | MUST | Play the parts in the right order ([3.3](https://www.w3.org/TR/epub-rs-33/#mol-timing-sync), [3.4](https://www.w3.org/TR/epub-rs-34/#mol-timing-sync)) | `mol-timing-synchronization`, `mol-timing-synchronization_fxl`, `mol-timing-synchronization_svg`, `mol-timing-synchronization_svg-fxl`, `mol-timing-synchronization_multiple_audio`, `mol-timing-synchronization_multiple_audio-fxl` |
| ❌ | MUST | Play from the start to the end of a part ([3.3](https://www.w3.org/TR/epub-rs-33/#mol-audio), [3.4](https://www.w3.org/TR/epub-rs-34/#mol-audio)) | `mol-audio` |
| ❌ | MUST | Start at zero when no start is named ([3.3](https://www.w3.org/TR/epub-rs-33/#mol-audio-no-clipbegin), [3.4](https://www.w3.org/TR/epub-rs-34/#mol-audio-no-clipbegin)) | `mol-audio-no-clipbegin` |
| ❌ | MUST | Play to the end when no end is named ([3.3](https://www.w3.org/TR/epub-rs-33/#mol-audio-no-clipend), [3.4](https://www.w3.org/TR/epub-rs-34/#mol-audio-no-clipend)) | `mol-audio-no-clipend` |
| ❌ | MUST | Stop at the end of the recording ([3.3](https://www.w3.org/TR/epub-rs-33/#mol-audio-exceeding-clipend), [3.4](https://www.w3.org/TR/epub-rs-34/#mol-audio-exceeding-clipend)) | `mol-audio-exceeding-clipend` |
| ❌ | SHOULD | Change the speed without changing the pitch ([3.3](https://www.w3.org/TR/epub-rs-33/#sec-rsconf-rendering-audio), [3.4](https://www.w3.org/TR/epub-rs-34/#sec-rsconf-rendering-audio)) | `speech/speed` |
| ❌ | SHOULD | Read parts without a recording with a computer voice ([3.3](https://www.w3.org/TR/epub-rs-33/#mol-tts), [3.4](https://www.w3.org/TR/epub-rs-34/#mol-tts)) | `mol-tts_single`, `mol-tts_multi` |
| ❌ | SHOULD | Use the pronunciation hints of the book ([3.3](https://www.w3.org/TR/epub-rs-33/#sec-text-to-speech), [3.4](https://www.w3.org/TR/epub-rs-34/#sec-mo-tts)) | `speech/pronunciation` |
| ❌ | SHOULD | Keep the spoken text on the screen ([3.3](https://www.w3.org/TR/epub-rs-33/#sec-rsconf-rendering-text), [3.4](https://www.w3.org/TR/epub-rs-34/#sec-rsconf-rendering-text)) | `mol-support_xhtml` |
| ❌ | SHOULD | Mark the spoken text in the style of the book ([3.3](https://www.w3.org/TR/epub-rs-33/#mol-rendering-with-styling), [3.4](https://www.w3.org/TR/epub-rs-34/#mol-rendering-with-styling)) | `mol-css`, `mol-timing-synchronization_svg` |
| ➖ | MAY | Choose a style when the book has none ([3.3](https://www.w3.org/TR/epub-rs-33/#sec-rsconf-rendering-text), [3.4](https://www.w3.org/TR/epub-rs-34/#sec-rsconf-rendering-text)) | permission only |
| ❌ | MUST | Go on at the new place after a jump ([3.3](https://www.w3.org/TR/epub-rs-33/#mol-navigation), [3.4](https://www.w3.org/TR/epub-rs-34/#mol-navigation)) | `mol-navigation` |
| ❌ | SHOULD | Offer to skip footnotes and page numbers ([3.3](https://www.w3.org/TR/epub-rs-33/#mol-skipping-support), [3.4](https://www.w3.org/TR/epub-rs-34/#mol-skipping-support)) | `speech/skipping` |
| ❌ | MUST | Really skip them ([3.3](https://www.w3.org/TR/epub-rs-33/#mol-skipping-structure), [3.4](https://www.w3.org/TR/epub-rs-34/#mol-skipping-structure)) | `speech/skipping` |
| ❌ | SHOULD | Offer to leave tables and lists ([3.3](https://www.w3.org/TR/epub-rs-33/#sec-escapability), [3.4](https://www.w3.org/TR/epub-rs-34/#sec-escapability)) | `speech/leaving` |

## Meaning of text parts (epub:type)

| | Level | Requirement | Tests |
| --- | --- | --- | --- |
| ✅ | MAY | Use epub:type, for example for footnotes ([3.3](https://www.w3.org/TR/epub-rs-33/#confreq-rs-epub-epub-type), [3.4](https://www.w3.org/TR/epub-rs-34/#confreq-rs-epub-epub-type)) | `pss-support` |
| ➖ | MAY | Turn the values into full addresses ([3.3](https://www.w3.org/TR/epub-rs-33/#confreq-rs-epubtype-expand), [3.4](https://www.w3.org/TR/epub-rs-34/#confreq-rs-epubtype-expand)) | permission only |
| ✅ | MUST | Ignore epub:type where it isn't allowed ([3.3](https://www.w3.org/TR/epub-rs-33/#confreq-rs-epubtype-ignore-element), [3.4](https://www.w3.org/TR/epub-rs-34/#confreq-rs-epubtype-ignore-element)) | `pss-support_ignore-title` |
| ✅ | MAY | Show footnotes without leaving the page ([3.3](https://www.w3.org/TR/epub-rs-33/#confreq-rs-epubtype-beh), [3.4](https://www.w3.org/TR/epub-rs-34/#confreq-rs-epubtype-beh)) | `pss-support` |
| ➖ | MAY | Use values of other vocabularies ([3.3](https://www.w3.org/TR/epub-rs-33/#confreq-rs-epubtype-oth), [3.4](https://www.w3.org/TR/epub-rs-34/#confreq-rs-epubtype-oth)) | permission only |
| ❌ | MAY | Understand prefixes that the book defines ([3.3](https://www.w3.org/TR/epub-rs-33/#confreq-rs-vocab-assoc), [3.4](https://www.w3.org/TR/epub-rs-34/#confreq-rs-vocab-assoc)) | `package/prefix-expanded` |
| ✅ | MAY | Treat values with a prefix as text ([3.3](https://www.w3.org/TR/epub-rs-33/#sec-property-values), [3.4](https://www.w3.org/TR/epub-rs-34/#sec-compact-url-values)) | `package/unknown-metadata` |

## Safety and privacy

| | Level | Requirement | Tests |
| --- | --- | --- | --- |
| 📱 | SHOULD | Tell users which data are collected and ask them ([3.3](https://www.w3.org/TR/epub-rs-33/#security-privacy-recommendations), [3.4](https://www.w3.org/TR/epub-rs-34/#security-privacy-recommendations)) | `app/data-collection` |
| 📱 | SHOULD | Keep stored data away from others ([3.3](https://www.w3.org/TR/epub-rs-33/#security-privacy-recommendations), [3.4](https://www.w3.org/TR/epub-rs-34/#security-privacy-recommendations)) | `app/data-storage` |
| 📱 | SHOULD | Collect only what is needed, without names ([3.3](https://www.w3.org/TR/epub-rs-33/#security-privacy-recommendations), [3.4](https://www.w3.org/TR/epub-rs-34/#security-privacy-recommendations)) | `app/data-collection` |
| ✅ | SHOULD | Don't trust new books: no network and no scripts without asking ([3.3](https://www.w3.org/TR/epub-rs-33/#security-privacy-recommendations-sideloaded-consent), [3.4](https://www.w3.org/TR/epub-rs-34/#security-privacy-recommendations-sideloaded-consent)) | `sec-untrusted-consent_network`, `sec-untrusted-consent_scripting`, `resources/network-blocked` |
| ✅ | SHOULD NOT | Don't load external parts of XML files ([3.3](https://www.w3.org/TR/epub-rs-33/#security-privacy-recommendations), [3.4](https://www.w3.org/TR/epub-rs-34/#security-privacy-recommendations)) | `xml/external-entity`, `xml/external-dtd` |
| ✅ | SHOULD | Survive XML files that try to use up the memory ([3.3](https://www.w3.org/TR/epub-rs-33/#security-privacy-recommendations), [3.4](https://www.w3.org/TR/epub-rs-34/#security-privacy-recommendations)) | `xml/entity-bomb` |

## HTML in detail

Spec: <https://html.spec.whatwg.org/multipage/rendering.html>

| | Requirement | Tests |
| --- | --- | --- |
| ✅ | Headings | `html/headings` |
| ✅ | Paragraphs and blocks | `html/paragraphs`, `html/sections`, `html/quotations-and-figures`, `html/breaks` |
| ✅ | Lists | `html/lists`, `html/numbered-lists`, `html/definition-lists` |
| ❌ | Roman numbers in lists | `html/roman-numbers` |
| ❌ | Lists with their own or falling numbers | `html/numbers-of-list-items` |
| ✅ | Tables | `html/tables` |
| ✅ | Bold, italic, underlined, small, high and low text | `html/emphasis`, `html/lines-in-text`, `html/small-and-mark`, `html/sub-and-sup` |
| ✅ | Quotation marks | `html/quotes` |
| ✅ | Code and preformatted text | `html/preformatted` |
| ✅ | Pronunciation marks above Asian characters (ruby) | `html/ruby` |
| ✅ | Text from right to left | `html/direction` |
| ❌ | Reversed text (bdo) | `html/direction-override` |
| ✅ | Foldable text | `html/details` |
| ✅ | Links in and between chapters | `html/links` |
| ✅ | Pictures and their sizes | `html/pictures`, `html/large-pictures-fit`, `html/missing-pictures` |
| ❌ | Pictures with several versions (picture, srcset) | `html/picture-sources` |
| ✅ | Embedded pages (iframe) | `html/embedded-pages`, `html/embedded-in-itself` |
| ❌ | Embedded objects | `html/objects` |
| ✅ | Replacement text of objects | `html/object-fallback` |
| ❌ | Replacement text of video and sound | `html/media-fallback` |
| ✅ | Hidden text, templates and scripts | `html/hidden`, `html/scripts-and-templates` |
| ✅ | Old attributes, such as align and font color | `html/old-attributes` |

## Formulas in detail

Spec: <https://www.w3.org/TR/mathml3/>

| | Requirement | Tests |
| --- | --- | --- |
| ✅ | Fractions | `math/fraction` |
| ✅ | Roots | `math/roots` |
| ✅ | High and low signs | `math/scripts` |
| ❌ | High and low signs above each other | `math/scripts-together` |
| ❌ | High and low signs before a letter | `math/scripts-before` |
| ✅ | Signs under and over sums | `math/under-and-over` |
| ✅ | Tables and matrices | `math/tables` |
| ❌ | Brackets with their own signs (mfenced) | `math/fences` |
| ❌ | Brackets that grow with their content | `math/growing-brackets` |
| ✅ | Upright names of functions | `math/italic-letters` |
| ✅ | Space around signs | `math/spaces-around-signs` |
| ✅ | Formulas on their own line | `math/displayed` |
| ✅ | Notes for programs stay hidden | `math/annotations` |

## Drawings in detail

Spec: <https://www.w3.org/TR/SVG2/>

| | Requirement | Tests |
| --- | --- | --- |
| ✅ | Shapes, lines and paths | `svg/shapes`, `svg/transforms`, `svg/scales` |
| ✅ | Text | `svg/text` |
| ❌ | Find and mark text in drawings | `svg/text-can-be-found` |
| ✅ | Pictures in drawings | `svg/pictures` |
| ✅ | Reused parts | `svg/reuse` |
| ✅ | Gradients and patterns | `svg/gradients`, `svg/patterns` |
| ✅ | Clips and masks | `svg/clips-and-masks` |
| ❌ | Filters | `svg/filters` |
| ❌ | Links | `svg/links` |
| ❌ | HTML inside drawings | `svg/html-inside` |
| ✅ | Titles and data stay hidden | `svg/titles-stay-hidden` |

## CSS in detail

Spec: <https://www.w3.org/TR/CSS/>

| | Requirement | Tests |
| --- | --- | --- |
| ✅ | Selectors | `css/selectors`, `css/nesting` |
| ❌ | Selectors :lang() and :has() | `css/selector-lang`, `css/selector-has` |
| ✅ | Order of rules and inheritance | `css/cascade` |
| ✅ | Style sheets in files | `css/imports`, `css/charset` |
| ❌ | Alternative style sheets stay off | `css/alternate-style-sheets` |
| ❌ | Style sheets named by an XML instruction | `css/style-sheet-instruction` |
| ✅ | Conditions: @media, @supports, @namespace | `css/media`, `css/supports`, `css/namespaces` |
| ✅ | Variables, calculations and units | `css/variables-and-math`, `css/units` |
| ✅ | Colors and transparency | `css/colors`, `css/opacity` |
| ✅ | Backgrounds and gradients | `css/background-pictures`, `css/gradients`, `css/page-background` |
| ✅ | Borders, corners, shadows and outlines | `css/borders`, `css/round-corners`, `css/shadows`, `css/outlines` |
| ✅ | Margins, padding and sizes | `css/margins-and-padding`, `css/sizes`, `css/overflow` |
| ❌ | Margins, padding and borders inside a line | `css/inline-boxes` |
| ✅ | Text around pictures (float) | `css/float`, `css/clear`, `css/drop-capitals` |
| ❌ | Text along shapes | `css/shapes` |
| ✅ | Positions and layers | `css/position`, `css/stacking` |
| ✅ | Kinds of boxes | `css/display`, `css/visibility`, `css/inline-blocks` |
| ✅ | Tables | `css/tables`, `css/table-parts` |
| ❌ | Table heads on every page | `css/repeated-table-heads` |
| ✅ | List marks | `css/list-markers` |
| ❌ | Pictures as list marks | `css/list-pictures` |
| ❌ | Counters | `css/counters` |
| ✅ | Generated text | `css/generated-content` |
| ❌ | Generated pictures | `css/generated-pictures` |
| ❌ | Own quotation marks | `css/quotes` |
| ✅ | Font size, weight, style and family | `css/font-size`, `css/font-weight-and-style`, `css/font-families`, `css/font-face-ranges` |
| ✅ | Font features | `css/font-features` |
| ❌ | Small capitals | `css/small-capitals` |
| ✅ | Spacing of letters, words and lines | `css/letter-and-word-spacing`, `css/line-height` |
| ✅ | Indents and alignment | `css/text-indent`, `css/hanging-indent`, `css/text-align`, `css/vertical-align` |
| ✅ | Underlines and other lines | `css/text-decoration` |
| ❌ | Shadows of text | `css/text-shadows` |
| ✅ | Upper and lower case | `css/text-transform` |
| ✅ | Spaces, long words and hyphens | `css/white-space`, `css/long-words`, `css/hyphens` |
| ❌ | Width of tabs | `css/tabs` |
| ✅ | Text from right to left | `css/direction` |
| ❌ | Reversed text | `css/direction-override` |
| ❌ | Vertical text | `css/vertical-writing` |
| ❌ | Position of ruby | `css/ruby` |
| ❌ | First letter and first line | `css/first-letter`, `css/first-line` |
| ✅ | Page breaks | `css/page-breaks`, `css/pages-without-breaks`, `css/orphans-and-widows`, `css/cut-boxes` |
| ✅ | Columns, flexible boxes and grids | `css/columns`, `css/flexible-boxes`, `css/grids` |
| ✅ | Transforms, clips, blending and picture fitting | `css/transforms`, `css/clip-paths`, `css/blending`, `css/object-fit` |
| ❌ | Filters | `css/filters` |
| ✅ | Dark mode | `css/dark-mode` |
| ✅ | Animations stay still | `css/animations-rest` |

## Positions (EPUB CFI)

Spec: <https://idpf.org/epub/linking/cfi/epub-cfi.html>

| | Requirement | Tests |
| --- | --- | --- |
| ✅ | The examples of the spec ([spec](https://idpf.org/epub/linking/cfi/epub-cfi.html#sec-path-examples)) | `cfi/spec-examples`, `cfi/spec-image`, `cfi/spec-range` |
| ✅ | Count elements and text ([spec](https://idpf.org/epub/linking/cfi/epub-cfi.html#sec-path-child-ref)) | `cfi/without-ids`, `cfi/comments-dont-count` |
| ✅ | Count characters like the spec ([spec](https://idpf.org/epub/linking/cfi/epub-cfi.html#sec-path-terminating-char)) | `cfi/characters-outside-the-first-plane` |
| ✅ | Correct a position with the names in the book ([spec](https://idpf.org/epub/linking/cfi/epub-cfi.html#sec-path-xmlid)) | `cfi/ids-correct-the-path` |
| ✅ | Accept notes about the text around ([spec](https://idpf.org/epub/linking/cfi/epub-cfi.html#sec-path-text-location)) | `cfi/text-assertion`, `cfi/side-bias` |
| ✅ | Special characters ([spec](https://idpf.org/epub/linking/cfi/epub-cfi.html#sec-epubcfi-escaping)) | `cfi/escaped-characters` |
| ✅ | Ignore broken positions ([spec](https://idpf.org/epub/linking/cfi/epub-cfi.html#sec-epubcfi-syntax)) | `cfi/broken` |
| ✅ | Write positions that lead back to the same place ([spec](https://idpf.org/epub/linking/cfi/epub-cfi.html#sec-epubcfi-intro)) | `cfi/written-and-read-back`, `cfi/pictures-as-chapters` |
| ✅ | Links with a position ([spec](https://idpf.org/epub/linking/cfi/epub-cfi.html#sec-path-res)) | `cfi/links-with-a-cfi` |

## Rules for books, not for reader apps

| | Requirement | Tests |
| --- | --- | --- |
| ➖ | A chapter has only one layout (for programs that check books) | `fxl-layout-duplication`, `lay-pp-layout-duplication` |
