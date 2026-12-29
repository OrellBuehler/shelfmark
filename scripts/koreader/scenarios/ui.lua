local Dispatcher = require("dispatcher")
local UIManager = require("ui/uimanager")

local ENTRIES = {
    "Sync now",
    "Browse the library…",
    "Sync when Wi-Fi connects",
    "Turn on Wi-Fi to sync before the Kindle sleeps",
    "Go to where you read last on another device",
    "List all books on the device",
    "Ask for a rating at the end of a book",
    "Collect the words you look up",
    "Show a highlight on the sleep screen",
    "Show this device's screen in Shelfmark",
    "Send logs to Shelfmark",
    "Replace old Kindle files with EPUBs…",
    "Remove folders without books…",
    "Update the plugin automatically",
    "Status",
    "Server and device token",
}

local function entry(text)
    local menu = ui().menu
    if menu.tab_item_table == nil then
        menu:setUpdateItemTable()
    end
    for index, tab in ipairs(menu.tab_item_table) do
        for _, item in ipairs(tab) do
            if item.text == "Shelfmark" then
                menu:onShowMenu(index)
                local touch = menu.menu_container[1]
                touch:onMenuSelect(item)
                for _, sub in ipairs(item.sub_item_table) do
                    if sub.text == text then
                        return touch, sub
                    end
                end
                return touch, nil, item.sub_item_table
            end
        end
    end
    say("FAIL", "the menu has no Shelfmark entry")
end

local function choose(text)
    local touch, sub = entry(text)
    if not sub then
        say("FAIL", "the menu has no entry", text)
        return false
    end
    paint()
    touch:onMenuSelect(sub)
    paint(0.5)
    return true
end

local function says(part, what)
    local widget = top()
    local text = widget.text
    check(type(text) == "string" and text:find(part, 1, true), what .. ": " .. tostring(text))
end

local function menu_of(where)
    local _, _, items = entry("none of them")
    local texts = {}
    for i, item in ipairs(items or {}) do
        texts[i] = item.text
        if item.checked_func then
            item.checked_func()
        end
    end
    eq(table.concat(texts, " | "), table.concat(ENTRIES, " | "), "the menu in " .. where)
    paint()
    shot("menu-" .. where:gsub("%W", "-"))
    closeAll()
end

local function tour(where)
    menu_of(where)

    for _, toggle in ipairs({ "Sync when Wi-Fi connects", "Turn on Wi-Fi to sync before the Kindle sleeps",
            "Go to where you read last on another device",
            "List all books on the device", "Ask for a rating at the end of a book", "Collect the words you look up",
            "Show a highlight on the sleep screen",
            "Show this device's screen in Shelfmark", "Send logs to Shelfmark", "Update the plugin automatically" }) do
        local _, item = entry(toggle)
        local before = item.checked_func()
        closeAll()
        choose(toggle)
        closeAll()
        local _, again = entry(toggle)
        eq(again.checked_func(), not before, toggle .. " switches in " .. where)
        closeAll()
        choose(toggle)
        closeAll()
    end

    choose("Status")
    says("Server: http://127.0.0.1:18411", "the status in " .. where)
    shot("status-" .. where:gsub("%W", "-"))
    closeAll()

    choose("Server and device token")
    local dialog = top()
    check(dialog.getFields and #dialog:getFields() == 2, "the server dialog opens in " .. where)
    shot("server-" .. where:gsub("%W", "-"))
    press("Cancel", dialog)
    check(top() ~= dialog, "and closes")
    closeAll()

    choose("Sync now")
    until_(function() return type(top().text) == "string" and top().text:find("Shelfmark: ", 1, true) end, 30,
        "the result of syncing from the menu")
    synced()
    closeAll()

    choose("Browse the library…")
    local browser = find_widget(function(w) return w.title == "Shelfmark library" end)
    check(browser, "browsing opens from the menu in " .. where)
    shot("browse-" .. where:gsub("%W", "-"))
    closeAll()

    for _, action in ipairs({ "shelfmark_browse", "shelfmark_sync" }) do
        Dispatcher:execute({ [action] = true })
        paint(1)
        if action == "shelfmark_browse" then
            check(find_widget(function(w) return w.title == "Shelfmark library" end), "the gesture action browses in " .. where)
        else
            until_(function() return type(top().text) == "string" and top().text:find("Shelfmark: ", 1, true) end, 30,
                "the gesture action to sync in " .. where)
            check(true, "the gesture action syncs in " .. where)
        end
        closeAll()
    end
end

return function()
    check(plugin() ~= nil, "the plugin is loaded in the file browser")
    send({ 1 })
    tour("the file browser")

    choose("Replace old Kindle files with EPUBs…")
    says("No .mobi", "with no old files")
    closeAll()

    write(HOME .. "/empty/gone.sdr/metadata.epub.lua", "return {}")
    choose("Remove folders without books…")
    check(top().ok_text == "Remove", "it asks before removing a folder")
    shot("remove-folders")
    press("Remove")
    paint()
    says("1 folders removed", "the folder is removed")
    check(not is_dir(HOME .. "/empty"), "and gone")
    closeAll()

    choose("Server and device token")
    local dialog = top()
    dialog.input_fields[1]:setText("nas.local")
    press("Save", dialog)
    says("The address starts with http://", "an address without a scheme is refused")
    UIManager:close(top())
    UIManager:close(dialog)
    closeAll()

    open(book(1))
    check(plugin() ~= nil, "the plugin is loaded in the reader")
    tour("the reader")
    check(reader() and reader().document.file == book(1), "the book stays open")
    close_book()
    check(plugin() ~= nil, "and back in the file browser")
end
