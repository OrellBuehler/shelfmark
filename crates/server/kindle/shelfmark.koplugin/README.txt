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
went is sent to the server, later if the server could not be reached: its
steps with their time, requests and problems, and the books it changed.

Closing the cover or a book sends the reading position right away when Wi-Fi
is on. If Wi-Fi is off or the server does not answer when a Kindle goes to
sleep, the plugin turns Wi-Fi on, tries for half a minute behind the sleep
screen and turns Wi-Fi off again. This only happens when there is a position
to send; "Turn on Wi-Fi to sync before the Kindle sleeps" in the menu switches
it off. The position carries the time you read it, so pages read offline and
sent later do not replace newer reading on another device. Opening a book or
waking the device asks the server where you read last. If that is further on,
the book goes there by itself, and KOReader's "Back" returns to the page
before. If it is further back, or you have turned a page already, you are
asked first. "Go to where you read last on another device" in the menu,
switched off, always asks. "Sync when Wi-Fi connects", switched off, stops all
of this until you sync yourself. An EPUB opens on the page with the sentence at
the top of the browser's page, and a mark in the left margin shows its line
for a second; if that sentence is not in the file, the percentage decides.

Highlights and notes are the same here and in Shelfmark. What you mark,
change or delete goes to the server when the cover or the book is closed and
at each sync. What was marked, changed or deleted in the browser or on
another device is put into a book when it is opened, when the device wakes
and at a sync; if a menu or a message is open, at the next page turn. The
newest change wins. In a PDF, highlights made elsewhere are not added, but
changes to those made here are taken over. Bookmarks stay on the device. If
KOReader's data of a book is deleted, the highlights come back from the
server.

The plugin writes down what it does in koreader/settings/shelfmark.log, which
can be read over USB as well. When KOReader stopped without closing, because
it crashed, hung or the battery ran out, the plugin notices at the next start.
After each sync the end of that file, the end of KOReader's own crash.log and
these unexpected ends are sent to the server's Devices page. The device token
and the address of the server are taken out; titles of books and the name of
the Wi-Fi can be in them. "Send logs to Shelfmark" in the menu switches this
off; the next sync then removes them from the server.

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

At the end of a book that has no rating yet the plugin asks for one to five
stars. They are kept in KOReader's "Book status" as well and become your
rating on the server at the next sync, also when the book was deleted in the
meantime. Stars given or changed in "Book status" are sent the same way. Stars
from before the plugin knew the book only fill in a missing rating. Taking
stars away on the device does not clear the rating on the server. "Ask for a
rating at the end of a book" in the menu switches the question off. It is not
asked when KOReader is set to open "Book status" at the end of a book.

Words you look up in the dictionary while reading a book from Shelfmark are
sent at the next sync, with the text around them, so that you can practise
them in the Shelfmark app. "Collect the words you look up" in the menu
switches this off.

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
screen, library view, reading defaults, light, dictionaries) are applied at a
sync.

Dictionaries chosen there are switched on in the order given and all others
are switched off. Those not on the device yet are fetched from the address in
KOReader's own download list, into folders of their own. Scripts that come
with a download are left out. When none of the chosen dictionaries is on the
device, nothing is changed.

A tap on the screen stops fetching them; after that only a sync you start
yourself tries again. A sync that starts by itself also leaves them for later
while a book is open. After a network error a later sync tries again. One
that cannot work (a broken or refused download, no dictionary in it, not in
KOReader's list, not enough space) is only tried again by a sync you start
yourself or when the choice on the Devices page changes.

At the end of a sync the Devices page is told what this device looks like and
gets pictures of its sleep screen, of the file browser or the open book and,
while a book is open, of KOReader's reading progress and book status screens.
They are drawn off screen, so nothing on the device changes. A sleep screen
with a random wallpaper shows the pictured one the next time the device
sleeps. "Show this device's screen in Shelfmark" in the menu switches this
off; the next sync then removes it from the server, and the Devices page can
no longer offer this device's fonts and dictionaries. Until that entry has
been used it follows "List all books on the device": with the list off,
nothing about the screen is sent either.

The plugin updates itself from the server at the end of a sync; the new
version is used after KOReader restarts. config.lua is never changed.
