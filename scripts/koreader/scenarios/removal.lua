local ReadCollection = require("readcollection")
local ReadHistory = require("readhistory")

local function ask(paths, remove)
    local _, status = rpc("kindle_remove_files", { target = TARGET, paths = paths, remove = remove ~= false })
    return status
end

return function()
    local old = HOME .. "/own/some old.mobi"
    local changed = HOME .. "/own/changed.epub"
    local raced = HOME .. "/own/raced.pdf"
    local kept = HOME .. "/own/kept.pdf"
    local mine = HOME .. "/own/Frankenstein - Mary Shelley.epub"
    write(old, "an old kindle file")
    write(changed, "not really an epub")
    write(raced, "a pdf")
    write(kept, "another pdf")
    copy(BOOKS[4].source, mine)
    local doc = sidecar(old)
    doc:saveSetting("percent_finished", 0.5)
    doc:flush()
    ReadCollection:addItem(old, "favorites")
    ReadCollection:write()
    ReadHistory:addItem(old)
    send({ 1, 2 })
    sync()
    synced()

    eq(ask({ "own/some old.mobi", "own/changed.epub", "own/raced.pdf", "own/kept.pdf" }), 200, "removal is asked for")
    eq(ask({ "own/kept.pdf" }, false), 200, "and taken back for one file")
    check(ask({ "../../etc/passwd" }) >= 400, "a path that was never listed is refused")
    write(changed, "changed since it was listed")
    intercept("POST /api/device/files", function(_, real)
        local ok, body, code = real()
        write(raced, "a longer pdf than the one just listed")
        return ok, body, code
    end)
    sync()
    intercept("POST /api/device/files", nil)
    check(not is_file(old), "the file asked for is deleted")
    check(not is_dir(HOME .. "/own/some old.sdr"), "with its reading data")
    check(not in_collection("favorites", old), "and leaves the collections")
    check(not ReadHistory:getIndexByFile(old) or ReadHistory.hist[ReadHistory:getIndexByFile(old)].dim,
        "and the history does not offer it")
    check(is_file(changed), "a file changed since it was listed is kept")
    check(is_file(raced), "a file changed just after the list was sent is kept")
    check(is_file(kept), "a removal taken back does not happen")
    eq(plugin():setting("last").text, "0 new, 1 removed", "one removal is reported")
    sync()
    check(is_file(changed) and is_file(raced), "changed files are still kept at the next sync")

    local moby = book(2)
    local sent = "Shelfmark/" .. moby:match("[^/]*$")
    eq(ask({ sent }), 200, "removal of a fetched book is asked for")
    open(mine)
    eq(ask({ "own/Frankenstein - Mary Shelley.epub" }), 200, "removal of the open book is asked for")
    sync()
    check(is_file(mine), "the open book stays")
    check(not is_file(moby), "a fetched book is removed")
    eq(book(2), nil, "and forgotten")
    close_book()
    sync()
    check(not is_file(mine), "it goes once it is closed")

    write(RUN .. "/outside/secret.epub", "secret")
    os.execute("ln -s " .. quote(RUN .. "/outside/secret.epub") .. " " .. quote(HOME .. "/link.epub"))
    write(HOME .. "/koreader/inside.epub", "x")
    write(HOME .. "/.hidden.epub", "x")
    write(HOME .. "/notes.txt", "x")
    intercept("POST /api/device/files", function(_, real)
        real()
        return reply({ links = {}, unlink = {}, remove = {
            "../env.json", "link.epub", "koreader/inside.epub", ".hidden.epub", "notes.txt",
        } })
    end)
    sync()
    intercept("POST /api/device/files", nil)
    check(is_file(RUN .. "/env.json"), "whatever the server asks, nothing above home goes")
    check(is_file(RUN .. "/outside/secret.epub") and is_file(HOME .. "/link.epub"), "nor a link or its target")
    check(is_file(HOME .. "/koreader/inside.epub") and is_file(HOME .. "/.hidden.epub") and is_file(HOME .. "/notes.txt"),
        "nor a file that was not listed")

    write(HOME .. "/Textbooks/a.pdf", "a pdf")
    write(HOME .. "/Textbooks/b.sdr/metadata.pdf.lua", 'return { annotations = { { text = "months of notes" } } }')
    sync()
    write(HOME .. "/Lonely/a.pdf", "a pdf")
    write(SHELF .. "/Author/a.pdf", "a pdf")
    write(SHELF .. "/Author/b.sdr/metadata.pdf.lua", 'return { annotations = { { text = "months of notes" } } }')
    write(SHELF .. "/Empty/a.pdf", "a pdf")
    sync()
    eq(ask({ "Textbooks/a.pdf", "Lonely/a.pdf", "Shelfmark/Author/a.pdf", "Shelfmark/Empty/a.pdf" }), 200,
        "removal beside other books' reading data is asked for")
    sync()
    check(not is_file(HOME .. "/Textbooks/a.pdf") and not is_file(SHELF .. "/Author/a.pdf"), "those files are deleted")
    check(is_file(HOME .. "/Textbooks/b.sdr/metadata.pdf.lua"), "another book's reading data in a folder of the reader's is kept")
    check(is_file(SHELF .. "/Author/b.sdr/metadata.pdf.lua"), "and in a folder below the Shelfmark folder")
    check(is_dir(HOME .. "/Lonely"), "an emptied folder outside the Shelfmark folder stays")
    check(not is_dir(SHELF .. "/Empty"), "an emptied one below it goes")

    local alice = book(1)
    local copy_of_alice = HOME .. "/own/" .. BOOKS[1].name
    must("kindle_remove_from_device", { target = TARGET, bookId = 1 })
    os.remove(alice)
    copy(BOOKS[1].source, copy_of_alice)
    sync()
    sync()
    check(is_file(copy_of_alice), "asked to remove a sent book, the reader's own copy of it is not deleted")

    must("kindle_set_remove_finished", { target = TARGET, on = true })
    send({ 3 })
    sync()
    local pride = book(3)
    finish(pride)
    finish(copy_of_alice)
    sync()
    check(not is_file(pride), "a finished fetched book is removed")
    check(is_file(copy_of_alice), "a finished book of the reader's own is kept")

    local copy_of_moby = HOME .. "/own/" .. BOOKS[2].name
    copy(BOOKS[2].source, copy_of_moby)
    intercept("POST /api/device/inventory", function()
        return reply({ remove = { 2 }, removeFinished = false })
    end)
    sync()
    check(is_file(copy_of_moby), "a removal asked for in the very sync that matches an own copy does not delete it")
    eq(book(2), copy_of_moby, "the copy is matched")
    finish(copy_of_moby)
    intercept("POST /api/device/inventory", function()
        return reply({ remove = {}, removeFinished = true })
    end)
    sync()
    intercept("POST /api/device/inventory", nil)
    check(is_file(copy_of_moby), "nor does removing finished books, whatever the server says")

    local function read_and_ask(folder)
        local path = HOME .. "/" .. folder .. "/" .. BOOKS[4].name
        copy(BOOKS[4].source, path)
        sync()
        eq(book(4), path, "a copy to be read offline is matched")
        open(path)
        local at = goto_percent(40)
        local text = highlight()
        close_book()
        eq(ask({ folder .. "/" .. BOOKS[4].name }), 200, "its removal is asked for before the next sync")
        return path, at, text
    end

    local function arrived(at, text, what)
        local state = must("reading_state", { id = 4 })
        check(val(state) and math.abs(state.progress - at) < 0.01, "its position is on the server " .. what)
        local found = false
        for _, note in ipairs(must("annotations", { id = 4 })) do
            if note.text and text ~= "" and note.text:find(text:sub(1, 30), 1, true) then
                found = true
            end
        end
        check(found, "and its highlight")
    end

    local path, at, text = read_and_ask("offline")
    sync()
    synced()
    check(not is_file(path), "offline reading and a removal in one sync: the file is gone")
    arrived(at, text, "although the file went in the same sync")

    path = read_and_ask("offline2")
    local function kept_when(key, code, what)
        intercept(key, function()
            return refuse(code)
        end)
        sync()
        intercept(key, nil)
        check(is_file(path), what)
    end
    kept_when("POST /api/device/books/4/annotations", 500, "a book whose highlights could not be sent is not removed")
    open(path)
    at = goto_percent(70)
    close_book()
    kept_when("PUT /api/device/books/4/progress", 500, "nor one whose position could not be sent")
    kept_when("POST /api/device/reading", 401, "nothing is removed when the sync stops early")
    sync()
    synced()
    check(not is_file(path), "once everything is sent, it is removed")
    local state = must("reading_state", { id = 4 })
    check(math.abs(state.progress - at) < 0.01, "with the newest position on the server: " .. state.progress)

    local extra = HOME .. "/offline/extra.pdf"
    write(extra, "a pdf")
    sync()
    eq(ask({ "offline/extra.pdf" }), 200, "a removal is asked for while the statistics database is broken")
    local statistics = require("datastorage"):getSettingsDir() .. "/statistics.sqlite3"
    write(statistics, "not a database")
    expect_error("reading statistics")
    sync()
    os.remove(statistics)
    synced()
    check(not is_file(extra), "unreadable reading statistics do not hold a removal back")
end
