local BookList = require("ui/widget/booklist")
local FileChooser = require("ui/widget/filechooser")
local FileManager = require("apps/filemanager/filemanager")
local Registry = require("document/documentregistry")

local PATCH = RUN .. "/ko/patches/2-opened.lua"
local COUNTER = [[
local Registry = require("document/documentregistry")
local open = Registry.openDocument
OPENED = 0
Registry.openDocument = function(...)
    OPENED = OPENED + 1
    return open(...)
end
]]
local ORDER = HOME .. "/order"
local KNOWN = {
    ["k1.epub"] = { title = "Delta", authors = "Zed Writer", series = "Zeta Saga", series_index = 2 },
    ["k2.epub"] = { title = "Alpha", authors = "Mid Writer", series = "Zeta Saga", series_index = 1 },
    ["k3.epub"] = { title = "Charlie", authors = "Abe Writer" },
}

local function opened(build)
    local open, count = Registry.openDocument, 0
    Registry.openDocument = function(...)
        count = count + 1
        return open(...)
    end
    local ran, err = pcall(build)
    Registry.openDocument = open
    if not ran then
        say("ERROR", err)
    end
    return count
end

local function listed()
    local names = {}
    for _, item in ipairs(FileManager.instance.file_chooser.item_table) do
        if item.is_file then
            table.insert(names, item.path:match("[^/]*$"))
        end
    end
    return names
end

local function go(folder)
    FileManager.instance.file_chooser:changeToPath(folder)
end

local function sort_by(collate)
    G_reader_settings:saveSetting("collate", collate)
    FileManager.instance.file_chooser:clearSortingCache()
    FileManager.instance:onRefresh()
end

local function apply(library)
    plugin():apply({ library = library }, { paths = {} })
end

local function asked()
    local found = {}
    for label, query in pairs({ plain = "", safe = "?sorts=safe" }) do
        intercept("GET /api/device/settings" .. query, function(_, real)
            table.insert(found, label)
            return real()
        end)
    end
    plugin():applySettings()
    return table.concat(found, " ")
end

return {
    function()
        for i = 1, 200 do
            copy(BOOKS[(i - 1) % #BOOKS + 1].source, HOME .. "/shelf" .. (i % 5) .. "/book " .. i .. ".epub")
        end
        check(is_file(HOME .. "/shelf0/book 200.epub"), "200 books nothing is known about")
        G_reader_settings:saveSetting("collate", "title")
        G_reader_settings:saveSetting("show_flat_view", true)
        G_reader_settings:flush()
        write(PATCH, COUNTER)
    end,
    function()
        eq(OPENED, 0, "with sorting by title already saved, the list built at start opens no book")
        eq(G_reader_settings:readSetting("collate"), "title", "that list was sorted by title")
        check(FileChooser.show_flat_view, "in the flat view")
        eq(#listed(), 200, "and holds every book")

        for _, sort in ipairs({ "title", "authors", "series" }) do
            eq(opened(function() apply({ sort = sort, flat = true }) end), 0,
                "sorting by " .. sort .. " opens no book in the flat view")
            eq(G_reader_settings:readSetting("collate"), sort, "the sort is " .. sort)
            eq(#listed(), 200, "with every book listed")
            eq(opened(function()
                apply({ sort = sort, flat = false })
                go(HOME .. "/shelf1")
            end), 0, "sorting by " .. sort .. " opens no book in a folder")
            eq(#listed(), 40, "with the folder's books listed")
            go(HOME)
        end
        apply({ flat = true })
        for _, sort in ipairs({ "keywords", "rating" }) do
            eq(opened(function() sort_by(sort) end), 0, "sorting by " .. sort .. " opens no book")
            eq(#listed(), 200, "with every book listed")
        end

        for name, props in pairs(KNOWN) do
            copy(BOOKS[2].source, ORDER .. "/" .. name)
            local doc = sidecar(ORDER .. "/" .. name)
            doc:saveSetting("doc_props", props)
            doc:flush()
        end
        copy(BOOKS[1].source, ORDER .. "/Bravo.epub")
        copy(BOOKS[4].source, ORDER .. "/Echo.epub")
        apply({ flat = false })
        for _, case in ipairs({
            { "title", "k2.epub Bravo.epub k3.epub k1.epub Echo.epub" },
            { "authors", "k3.epub k2.epub k1.epub Bravo.epub Echo.epub" },
            { "series", "k2.epub k1.epub Bravo.epub k3.epub Echo.epub" },
        }) do
            go(HOME)
            eq(opened(function()
                sort_by(case[1])
                go(ORDER)
            end), 0, "known and unknown books are sorted by " .. case[1] .. " without opening one")
            eq(table.concat(listed(), " "), case[2], "known books by their details, the others by file name")
        end

        local wrapped = BookList.collates.title.item_func
        sort_by("title")
        open(ORDER .. "/Bravo.epub")
        close_book()
        eq(BookList.collates.title.item_func, wrapped, "a new reader and file manager wrap nothing twice")
        eq(opened(function() apply({ sort = "title", flat = true }) end), 0, "and still no book is opened")

        eq(asked(), "safe", "with title, authors and series wrapped the plugin asks with sorts=safe")
        local made = must("POST /api/account/profiles",
            { name = "Sorted", settings = { library = { sort = "title", flat = true } } })
        must("PUT /api/account/devices/1/profile", { profile = made.id })
        sort_by("strcoll")
        eq(opened(function() plugin():applySettings() end), 0, "a set from the server is applied without opening a book")
        eq(G_reader_settings:readSetting("collate"), "title", "with its sort by title")
        eq(must("GET /api/account/profiles").devices[1].applied, made.updated, "and reported as applied")
        sort_by("strcoll")
        plugin():applySettings()
        eq(G_reader_settings:readSetting("collate"), "strcoll", "a sort changed by hand stays until the set changes")

        local booklist = package.loaded["ui/widget/booklist"]
        package.loaded["ui/widget/booklist"] = {}
        expect_error("Shelfmark: could not keep sorting from opening books")
        local ran = pcall(plugin().init, plugin())
        package.loaded["ui/widget/booklist"] = booklist
        check(ran, "a KOReader without these lists does not stop the plugin's start")

        must("PUT /api/account/devices/1/profile", '{"profile":null}')
        G_reader_settings:saveSetting("collate", "title")
        G_reader_settings:saveSetting("show_flat_view", true)
        G_reader_settings:flush()
        write(PATCH, COUNTER .. 'require("ui/widget/booklist").collates.series = nil\n')
    end,
    function()
        eq(OPENED, 0, "with no sort by series to wrap, sorting by title still opens no book")
        eq(BookList.collates.series, nil, "(this KOReader has no sort by series)")
        eq(asked(), "plain", "and the plugin does not claim that the sorts are safe")
    end,
}
