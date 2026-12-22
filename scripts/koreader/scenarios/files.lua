return function()
    local own = HOME .. "/own/Frankenstein - Mary Shelley.epub"
    local old = "own/some old.mobi"
    copy(BOOKS[4].source, own)
    write(HOME .. "/" .. old, "an old kindle file")
    write(HOME .. "/koreader/help.epub", "x")
    write(HOME .. "/.hidden.epub", "x")
    write(HOME .. "/gone.sdr/inside.epub", "x")
    write(HOME .. "/notes.txt", "x")
    write(RUN .. "/outside/secret.epub", "x")
    os.execute("ln -s " .. quote(RUN .. "/outside/secret.epub") .. " " .. quote(HOME .. "/link.epub"))
    os.execute("ln -s " .. quote(RUN .. "/outside") .. " " .. quote(HOME .. "/linked"))

    send({ 1 })
    sync()
    synced()
    local sent = "Shelfmark/" .. BOOKS[1].fetched:match("[^/]*$")
    local by, paths = listing()
    eq(paths, table.concat({ sent, "own/Frankenstein - Mary Shelley.epub", old }, " | "),
        "exactly the books in the home folder are listed")
    local mine = "own/Frankenstein - Mary Shelley.epub"
    eq(val(by[mine].bookId), 4, "the reader's own EPUB is matched to its book")
    eq(val(by[mine].source), "matched", "as matched")
    eq(val(by[sent].source), "sent", "a fetched book is listed as sent")
    eq(val(by[old].bookId), nil, "a file the library does not know has no book")
    eq(device().files, 3, "the device page counts the files")
    eq(book(4), own, "the link is kept on the device")
    check(plugin():table("matched")[own], "as matched")

    open(own)
    close_book()
    sync()
    eq(val(listing()[mine].title), "Frankenstein", "the title is sent once KOReader knows it")
    eq(val(listing()[mine].authors), "Mary Shelley", "and the author")

    must("kindle_link_file", { target = TARGET, path = mine, link = false })
    sync()
    check(is_file(own), "not this book: the file stays")
    eq(book(4), nil, "and is unlinked on the device")
    eq(listing()[mine].unlinked, true, "and shown as unlinked right after that sync")
    sync()
    by = listing()
    eq(val(by[mine].bookId), nil, "it is not matched again")
    eq(by[mine].unlinked, true, "and shown as unlinked")
    must("kindle_link_file", { target = TARGET, path = mine, link = true })
    sync()
    eq(val(listing()[mine].bookId), 4, "allowed again, it is matched again")
    local _, status = rpc("kindle_link_file", { target = TARGET, path = sent, link = false })
    check(status >= 400, "a fetched book cannot be unlinked")

    local part, whole = "own/Moby Dick - Herman Mel.epub", "own/Moby Dick - Herman Melville.epub"
    write(HOME .. "/" .. part, "another book")
    sync()
    eq(val(listing()[part].bookId), nil, "an author's name is not matched by part of a word")
    os.rename(HOME .. "/" .. part, HOME .. "/" .. whole)
    sync()
    eq(val(listing()[whole].bookId), 2, "by the whole name it is")
    os.remove(HOME .. "/" .. whole)
    sync()

    local asked = 0
    intercept("POST /api/device/files", function(_, real)
        asked = asked + 1
        return real()
    end)
    local menu = {}
    plugin():addToMainMenu(menu)
    local toggle
    for _, item in ipairs(menu.shelfmark.sub_item_table) do
        if item.text == "List all books on the device" then
            toggle = item
        end
    end
    check(toggle and toggle.checked_func(), "listing is on unless switched off")
    local cleared, answer = 0, nil
    intercept("DELETE /api/device/files", function(_, real)
        cleared = cleared + 1
        if answer then
            return answer()
        end
        return real()
    end)
    local function asked_to_clear()
        cleared = 0
        sync()
        return cleared
    end

    toggle.callback()
    eq(asked_to_clear(), 1, "switched off, the server is asked to clear its list")
    eq(asked, 0, "and nothing is listed")
    local left = must("kindle_device_files", { target = TARGET })
    check(val(left.reported) == nil and #left.files == 0, "the server's list is gone")
    eq(asked_to_clear(), 0, "it is asked once")
    toggle.callback()
    eq(asked_to_clear(), 0, "nothing is cleared while listing is on")
    eq(asked, 1, "switched on again, the books are listed")

    toggle.callback()
    answer = function()
        return refuse(500)
    end
    eq(asked_to_clear(), 1, "when clearing fails")
    synced()
    answer = function()
        return false, "no answer"
    end
    eq(asked_to_clear(), 1, "it is tried again")
    answer = nil
    eq(asked_to_clear(), 1, "until it works")
    eq(asked_to_clear(), 0, "and then no more")
    for _, code in ipairs({ 404, 405 }) do
        toggle.callback()
        sync()
        toggle.callback()
        answer = function()
            return refuse(code)
        end
        eq(asked_to_clear(), 1, "a server answering " .. code .. " is asked once")
        synced()
        eq(asked_to_clear(), 0, "and that counts as done")
    end
    intercept("DELETE /api/device/files", nil)
    toggle.callback()

    intercept("POST /api/device/files", function()
        return refuse(500)
    end)
    sync()
    synced()
end
