local DocSettings = require("docsettings")
local FileManager = require("apps/filemanager/filemanager")
local JSON = require("json")
local ReadCollection = require("readcollection")
local ReadHistory = require("readhistory")
local util = require("util")

local KEPT = RUN .. "/kept.json"

local function author_folders(collections)
    layout({ folders = "author", collections = collections })
end

local function highlights(path)
    local notes = sidecar(path):readSetting("annotations")
    return type(notes) == "table" and #notes or 0
end

return {
    function()
        send({ 1 })
        sync()
        synced()
        local from = book(1)
        open(from)
        goto_percent(40)
        highlight()
        close_book()
        ReadCollection:addCollection("Mine")
        ReadCollection:addItem(from, "Mine")
        ReadCollection:addItem(from, "favorites")
        ReadCollection:write()
        write(KEPT, JSON.encode({ percent = percent_of(from), highlights = highlights(from) }))

        author_folders("none")
        local move = FileManager.moveFile
        FileManager.moveFile = function(...)
            move(...)
            check(true, "the book is moved and KOReader dies before anything else happens")
            say("DONE", 1)
            os.exit(0)
        end
        sync()
        say("FAIL", "the layout did not move the book")
    end,
    function()
        local kept = JSON.decode(read_file(KEPT))
        sync()
        local path = book(1)
        check(path and path:find("/Lewis Carroll/", 1, true) and is_file(path), "the interrupted move is finished: " .. tostring(path))
        eq(percent_of(path), kept.percent, "the reading position came along")
        eq(highlights(path), kept.highlights, "and the highlight")
        check(ReadHistory:getIndexByFile(path), "and the history")
        check(in_collection("Mine", path), "the book is still in the reader's collection")
        check(in_collection("favorites", path), "and in the favourites")
        ReadCollection:write()
        ReadCollection.last_read_time = 0
        ReadCollection:_read()
        check(in_collection("Mine", path), "and the collections file says so too")

        for id = 1, 2 do
            must("update_book", { id = id, patch = { series = "Classics", seriesIndex = id } })
        end
        author_folders("series")
        send({ 2 })
        sync()
        sync()
        eq(collection("Classics"), "1,2", "a series collection is made")
        ReadCollection:removeCollection("Classics")
        ReadCollection:write()
        ReadCollection:addCollection("Classics")
        ReadCollection:write()
        sync()
        eq(collection("Classics"), "", "nothing is added to a collection the reader made under the same name")
        author_folders("none")
        sync()
        check(ReadCollection.coll["Classics"] ~= nil, "which stays when collections are switched off")

        path = book(1)
        local percent = percent_of(path)
        layout({ folders = "series", collections = "none" })
        local update = DocSettings.updateLocation
        DocSettings.updateLocation = function()
            error("disk full")
        end
        expect_error("disk full")
        sync()
        DocSettings.updateLocation = update
        local after = book(1)
        check(is_file(after) and percent_of(after) == percent and highlights(after) == kept.highlights,
            "when the reading data cannot be copied, book and data stay together: " .. tostring(after))

        local taken = SHELF .. "/Classics/" .. book(2):match("[^/]*$")
        write(taken, "somebody's file")
        local moby = book(2)
        layout({ folders = "series", collections = "none" })
        sync()
        eq(read_file(taken), "somebody's file", "a move never goes over an existing file")
        eq(book(2), moby, "the book stays where it was")
        check(is_file(moby), "and is whole")
    end,
    function()
        layout({ folders = "none", collections = "none" })
        send({ 3 })
        sync()
        local from = book(3)
        open(from)
        goto_percent(40)
        highlight()
        close_book()
        write(KEPT, JSON.encode({ from = from, highlights = highlights(from) }))
        author_folders("none")
        local move = FileManager.moveFile
        FileManager.moveFile = function(self, source, target)
            if source ~= from then
                return move(self, source, target)
            end
            check(os.rename(source, target), "KOReader dies with only the book's file moved")
            write(RUN .. "/moved", target)
            G_reader_settings:saveSetting("start_with", "last")
            G_reader_settings:saveSetting("lastfile", target)
            G_reader_settings:flush()
            say("DONE", 3)
            os.exit(0)
        end
        sync()
        say("FAIL", "the layout did not move the book")
    end,
    function()
        local kept = JSON.decode(read_file(KEPT))
        local to = read_file(RUN .. "/moved")
        check(kept.highlights > 0, "the book had a highlight")
        wait(2)
        G_reader_settings:saveSetting("start_with", "filemanager")
        local started = reader() and reader().document and reader().document.file
        eq(started, to, "KOReader starts into the moved book")
        eq(#(reader() and reader().annotation.annotations or {}), kept.highlights,
            "the highlight made before the crash is shown in the open book")
        close_book()
        eq(highlights(to), kept.highlights, "closing the book does not lose it")
        sync()
        sync()
        eq(book(3), to, "the book is known at its new place")
        eq(highlights(to), kept.highlights, "and still has its highlight")
    end,
    function()
        local from = book(3)
        ReadCollection:addItem(from, "favorites")
        ReadCollection:write()
        local to = SHELF .. "/moved/" .. from:match("[^/]*$")
        util.makePath(SHELF .. "/moved")
        local Shelves = require("shelfmark_shelves")
        local move, update = FileManager.moveFile, DocSettings.updateLocation
        FileManager.moveFile = function(self, source, target)
            move(self, source, target)
            error("power cut")
        end
        expect_error("power cut")
        pcall(Shelves.move, plugin(), from, to)
        FileManager.moveFile = move
        DocSettings.updateLocation = function()
            error("no space")
        end
        expect_error("no space")
        expect_error("is still to be moved")
        Shelves.recover(plugin())
        check(in_collection("favorites", to), "a move that cannot be finished puts the book back into the favourites")
        ReadCollection:removeItem(to, "favorites")
        Shelves.recover(plugin())
        check(not in_collection("favorites", to), "only once: the reader taking it out stands")
        check(plugin():setting("moving") ~= nil, "while the move is still pending")
        DocSettings.updateLocation = update
        Shelves.recover(plugin())
        eq(plugin():setting("moving"), nil, "the move is finished once the data can be copied")
        check(not in_collection("favorites", to), "and the book stays out of the favourites")
        eq(highlights(to), JSON.decode(read_file(KEPT)).highlights, "with its highlight")
    end,
}
