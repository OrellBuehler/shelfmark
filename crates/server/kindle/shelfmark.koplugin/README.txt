Shelfmark for KOReader

Copy the folder shelfmark.koplugin into koreader/plugins on the device and
restart KOReader. The menu is under Tools > Shelfmark.

config.lua holds the server address and the token of this device. Both can
be changed in the menu as well. Books are saved to the folder "Shelfmark"
in KOReader's home folder.

A sync sends the reading position, highlights and reading time of the books
it fetched, removes the books you asked to remove, and fetches new ones.
It runs from the menu and, unless switched off, when Wi-Fi connects.

"Replace old Kindle files with EPUBs" looks for .mobi, .azw, .azw3 and .prc
files in the home folder that match a book in Shelfmark, downloads the EPUB,
carries over the position reached in KOReader and then deletes the old file.
Files with highlights are kept. A folder left without books is removed.

While a book is being fetched, a tap on the screen stops the transfer. What
arrived so far is kept.

Reader settings chosen for this device on the server's Devices page (sleep
screen, library view, reading defaults, light) are applied at a sync.

The plugin updates itself from the server at the end of a sync; the new
version is used after KOReader restarts. config.lua is never changed.
