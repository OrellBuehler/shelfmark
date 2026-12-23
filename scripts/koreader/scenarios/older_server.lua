local TOO_OLD = "This server is too old for browsing. Update Shelfmark first."

return function()
    record()
    local Screensaver = require("ui/screensaver")
    local show, drawn = Screensaver.show, 0
    Screensaver.show = function(...)
        drawn = drawn + 1
        return show(...)
    end
    plugin():remember("server", OLDER_SERVER)
    plugin():save()
    send({ 1, 2 })
    sync()
    synced()
    eq(#asked("^POST /api/device/look"), 1, "the device's look is offered once")
    eq(#asked("/api/device/screens") + #asked("/api/device/catalogue"), 0, "and no picture or list follows")
    eq(count_books(), 2, "books are fetched from a server without the new endpoints")
    eq(#(plugin():setting("reports") or {}), 1, "the report waits for a server that takes it")
    check(plugin():setting("config_token") ~= nil, "the config is remembered")

    open(book(1))
    local read = goto_percent(30)
    close_book()
    sync()
    synced()
    eq(#plugin():setting("reports"), 2, "two reports are waiting")
    eq(#asked("/api/device/screens") + #asked("/api/device/catalogue"), 0, "nor with a book that was open")
    eq(drawn, 0, "no sleep screen is drawn for a server that would not take it")
    Screensaver.show = show
    local state = must("reading_state", { id = 1 })
    check(state and math.abs(state.progress - read) < 0.01, "the reading position still reaches the older server")

    local menu = {}
    plugin():addToMainMenu(menu)
    eq(menu.shelfmark.sub_item_table[2].text, "Browse the library…", "browsing is in the menu below syncing")
    closeAll()
    plugin():onShelfmarkBrowse()
    paint()
    local browser = top()
    for _, title in ipairs({ "Recently added", "Authors" }) do
        for _, item in ipairs(browser.item_table) do
            if item.text == title then
                browser:onMenuSelect(item)
            end
        end
        paint()
        eq(top().text, TOO_OLD, title .. " says that the server is too old")
        shot("too-old")
        require("ui/uimanager"):close(top())
    end
    closeAll()

    local folder = HOME .. "/many/" .. string.rep("a long folder name ", 11)
    write(folder .. "/first", "x")
    for i = 1, 4800 do
        local handle = io.open(folder .. "/" .. string.rep("a long title of a book ", 8) .. i .. ".epub", "w")
        handle:write("x")
        handle:close()
    end
    for round = 1, 2 do
        sync()
        local last = plugin():setting("last")
        check(last.ok, "with a large library, sync " .. round .. " works although the server answers before the list arrived: " .. last.text)
    end
    require("ffi/util").purgeDir(HOME .. "/many")

    plugin():remember("server", nil)
    plugin():save()
    sync()
    synced()
    eq(plugin():setting("reports"), nil, "the waiting reports reach a server that takes them")
    local syncs = must("GET /api/account/devices/1/syncs").syncs
    check(#syncs >= 3, "and are listed there: " .. #syncs)
    eq(count_books(), 2, "the fetched books are still linked")
end
