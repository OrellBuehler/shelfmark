local ReadCollection = require("readcollection")

local OWN = HOME .. "/own/" .. BOOKS[4].name

local function name_of(path)
    return path:match("[^/]*$")
end

local function series_collection()
    for name in pairs(ReadCollection.coll) do
        if name:find("Pair", 1, true) == 1 then
            return name
        end
    end
end

local function folders_below_shelf()
    local lfs = require("libs/libkoreader-lfs")
    local found = {}
    for name in lfs.dir(SHELF) do
        if name ~= "." and name ~= ".." and not name:match("%.sdr$") and is_dir(SHELF .. "/" .. name) then
            table.insert(found, name)
        end
    end
    table.sort(found)
    return table.concat(found, " | ")
end

return function()
    must("update_book", { id = 1, patch = { series = "Pair: One/Two", seriesIndex = 2, tags = { "Classic" } } })
    must("update_book", { id = 3, patch = { series = "Pair: One/Two", seriesIndex = 1, tags = { "Classic", "Alone" } } })
    send({ 1, 2, 3 })
    copy(BOOKS[4].source, OWN)
    ReadCollection:addCollection("Mine")
    ReadCollection:addItem(OWN, "Mine")
    ReadCollection:write()
    sync()
    synced()
    eq(count_books(), 4, "three books fetched and one matched")
    local moby = book(2)
    open(moby)
    local read = goto_percent(30)
    close_book()

    local profile = must("POST /api/account/profiles",
        { name = "Order", settings = { files = { folders = "author_series", collections = "both" } } })
    local id = string.format("%d", profile.id)
    must("PUT /api/account/devices/1/profile", { profile = profile.id })
    sync()
    sync()
    synced()
    eq(book(2), SHELF .. "/Herman Melville/" .. name_of(moby), "a book without a series is below its author")
    local alice = book(1)
    local series = alice:sub(#SHELF + 2):match("^Lewis Carroll/([^/]+)/[^/]+$")
    check(series and series:find("Pair", 1, true) == 1 and not series:find('[:\\*?"<>|]'),
        "a book of a series is below both, with a safe name: " .. alice)
    check(is_file(alice) and is_file(book(2)) and not is_file(moby), "the files moved")
    eq(book(4), OWN, "the reader's own file stays")
    check(math.abs((percent_of(book(2)) or 0) - read) < 0.01, "the reading position moved along")
    check(not is_dir((moby:gsub("%.epub$", ".sdr"))), "and nothing is left at the old place")
    local by = listing()
    local moved = by["Shelfmark/Herman Melville/" .. name_of(moby)]
    check(moved and val(moved.source) == "sent", "the server lists the new path")

    local pair = series_collection()
    check(pair, "a collection for the series")
    eq(pair and collection(pair), "3,1", "ordered by number")
    check(ReadCollection.coll["Classic"], "a collection for a shared tag")
    check(not ReadCollection.coll["Alone"], "none for a tag of one book")
    check(in_collection("Mine", OWN), "the reader's collection is untouched")
    shot("folders")

    must("PUT /api/account/profiles/" .. id,
        { name = "Order", settings = { files = { folders = "none", collections = "none" } } })
    sync()
    sync()
    synced()
    for book_id = 1, 3 do
        check(book(book_id):sub(1, #SHELF + 1) == SHELF .. "/" and not book(book_id):sub(#SHELF + 2):find("/")
            and is_file(book(book_id)), "book " .. book_id .. " is back in one folder")
    end
    eq(folders_below_shelf(), "", "the emptied folders are gone")
    check(math.abs((percent_of(book(2)) or 0) - read) < 0.01, "the position is still there")
    check(not ReadCollection.coll["Classic"] and not (pair and ReadCollection.coll[pair]), "the made collections are gone")
    check(in_collection("Mine", OWN), "the reader's collection is still there")

    local own_shelf = SHELF .. "/My shelf/" .. name_of(book(3))
    require("util").makePath(SHELF .. "/My shelf")
    os.rename(book(3), own_shelf)
    plugin():link(own_shelf, 3)
    sync()
    eq(book(3), own_shelf, "a folder the reader made is left alone when no layout is active")

    must("PUT /api/account/profiles/" .. id, { name = "Order", settings = { files = { folders = "author" } } })
    open(book(2))
    local reading = book(2)
    sync()
    sync()
    eq(book(2), reading, "the open book is not moved")
    check(book(1):find("/Lewis Carroll/", 1, true), "the others are")
    close_book()
    local lists = {}
    intercept("POST /api/device/files", function(body, real)
        table.insert(lists, body)
        return real()
    end)
    sync()
    eq(book(2), SHELF .. "/Herman Melville/" .. name_of(moby), "it moves once it is closed")
    check(math.abs((percent_of(book(2)) or 0) - read) < 0.02, "with its position")
    eq(#lists, 2, "a sync that moves a book lists the files again afterwards")
    check(lists[#lists] and lists[#lists]:find("Herman Melville", 1, true), "with the new path")
    lists = {}
    sync()
    eq(#lists, 1, "one that changes nothing lists them once")
    intercept("POST /api/device/files", nil)
end
