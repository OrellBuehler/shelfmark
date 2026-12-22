Shelfmark for KOReader

Copy the folder shelfmark.koplugin into koreader/plugins on the device and
restart KOReader. The menu is under Tools > Shelfmark.

config.lua holds the server address and the token of this device. Both can
be changed in the menu as well. A newly downloaded config.lua replaces what
was typed there. Books are saved to the folder "Shelfmark" in KOReader's
home folder.

A sync sends the reading position and highlights of the books it fetched or
matched, removes the books you asked to remove, and fetches new ones. It runs
from the menu and, unless switched off, when Wi-Fi connects. How each sync
went is sent to the server, later if the server could not be reached.

"Browse the library" in the menu shows the books on the server by author,
series, tag or newest, and searches them. A book can be fetched from there.

Every sync lists the books in the home folder and the folders below it, so
that they are shown on the server's Devices page. EPUB and PDF files that
match a book in Shelfmark are linked to it. A file you remove on that page is
deleted at the next sync, after its reading position and highlights have been
sent, unless it has changed since it was listed or is open. Title and author
are sent for books KOReader already knows them for, such as books that have
been opened. "List all books on the device" switches the list off; the next
sync then removes it from the server.

If the server is set to remove finished books, only books Shelfmark fetched
are removed. Your own files that were matched stay.

Folders and collections can be chosen for this device on the Devices page.
The fetched books are then moved into folders by author, series or both,
with their reading data. Collections are made for series or tags that at
least two books share. Collections you made yourself are left alone.

Reading time is sent for every book read in KOReader. For books that did not
come from Shelfmark and were not matched only the times and page counts are
sent, not which book it was. A book marked as finished is marked as read on
the server, with the day it was finished.

Reading goals set in the SimpleUI plugin (books a year, time a month, time
and pages a day, days a week) are kept the same on the device and on the
server: a goal changed on either side is taken over by the other at the next
sync. Without SimpleUI the goals are only kept on the server.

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
