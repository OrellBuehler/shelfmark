Shelfmark for KOReader

Copy the folder shelfmark.koplugin into koreader/plugins on the device and
restart KOReader. The menu is under Tools > Shelfmark.

config.lua holds the server address and the token of this device. Both can
be changed in the menu as well. Books are saved to the folder "Shelfmark"
in KOReader's home folder.

A sync sends the reading position and highlights of the books it fetched,
removes the books you asked to remove, and fetches new ones. It runs from
the menu and, unless switched off, when Wi-Fi connects.

Reading time is sent for every book read in KOReader. For books that did not
come from Shelfmark only the times and page counts are sent, not which book
it was. A book marked as finished is marked as read on the server, with the
day it was finished.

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
