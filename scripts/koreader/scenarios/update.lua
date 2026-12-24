local sha2 = require("ffi/sha2")
local lfs = require("libs/libkoreader-lfs")

local function digest(path)
    return is_file(path) and sha2.sha256(read_file(path)) or nil
end

local function source()
    local names = {}
    for name in lfs.dir("/plugin") do
        if name ~= "." and name ~= ".." and name ~= "config.lua" and is_file("/plugin/" .. name) then
            table.insert(names, name)
        end
    end
    table.sort(names)
    return names
end

local function version(folder)
    return dofile(folder .. "/_meta.lua").version
end

return {
    function()
        local old = version(PLUGIN)
        local new = version("/plugin")
        check(old < new, "the installed plugin is older: " .. old .. " before " .. new)

        local ok, body = plugin():request("GET", "/api/device/plugin")
        local served = ok and plugin():decode(body)
        check(served and served.version == new, "the server offers the version in this tree")
        local offered, count = {}, 0
        for _, file in ipairs(served and served.files or {}) do
            offered[file.name] = file.sha256
            count = count + 1
        end
        for _, name in ipairs(source()) do
            eq(offered[name], digest("/plugin/" .. name), "the server serves " .. name .. " as in this tree")
        end
        eq(count, #source(), "and no other file")

        local config = digest(PLUGIN .. "/config.lua")
        store_words({ device = { suspend = 20 },
            dictionaries = { use = { wanted("Local Two"), wanted("Local One") }, fuzzy = false } })
        send({ 1 })
        sync()
        eq(count_books(), 1, "the previous plugin still syncs with this server")
        eq(G_reader_settings:readSetting("auto_suspend_timeout_seconds"), 1200, "and takes the set chosen for it")
        if old < 7 then
            eq(next(G_reader_settings:readSetting("dicts_order", {})), nil, "without knowing about its dictionaries")
        else
            eq(enabled_dictionaries(), "Local Two | Local One", "with its dictionaries")
        end
        paint()
        shot("updated")
        for _, name in ipairs(source()) do
            eq(digest(PLUGIN .. "/" .. name), digest("/plugin/" .. name), "installed " .. name)
        end
        eq(digest(PLUGIN .. "/config.lua"), config, "config.lua is left alone")
        for name in lfs.dir(PLUGIN) do
            if name:match("%.new$") then
                say("FAIL", "a half written file is left:", name)
            end
        end
    end,
    function()
        eq(version(PLUGIN), version("/plugin"), "the new version is installed after the restart")
        for _, name in ipairs(source()) do
            local module = name:match("^(shelfmark_%w+)%.lua$")
            if module then
                check(package.loaded[module], "the new main.lua loaded " .. module)
            end
        end
        G_reader_settings:saveSetting("auto_suspend_timeout_seconds", 600)
        sync()
        synced()
        closeAll()
        eq(enabled_dictionaries(), "Local Two | Local One", "the new plugin takes the dictionaries of that set")
        eq(G_reader_settings:isTrue("disable_fuzzy_search"), true, "with its search")
        eq(G_reader_settings:readSetting("auto_suspend_timeout_seconds"), 600, "and does not apply the rest again")
        eq(count_books(), 1, "what the old plugin fetched is still known")
        check(is_file(book(1)), "and on the device")
        send({ 2 })
        sync()
        eq(count_books(), 2, "and the new plugin fetches")
        local menu = {}
        plugin():addToMainMenu(menu)
        eq(menu.shelfmark.sub_item_table[2].text, "Browse the library…", "the new menu is there")

        local text = "return {}\n"
        local newer = {}
        for _, name in ipairs({ "main.lua", "_meta.lua" }) do
            table.insert(newer, { name = name, sha256 = sha2.sha256(text) })
            intercept("GET /api/device/plugin/" .. name, function()
                return true, text, 200
            end)
        end
        intercept("GET /api/device/plugin", function()
            return reply({ version = 99, files = newer })
        end)
        local installed = digest(PLUGIN .. "/main.lua")
        local open_file = io.open
        io.open = function(path, mode)
            local handle, problem = open_file(path, mode)
            if handle and path:match("%.new$") then
                return {
                    write = function(_, data) return handle:write(data) end,
                    close = function()
                        handle:close()
                        return nil, "No space left on device"
                    end,
                }
            end
            return handle, problem
        end
        local updated = plugin():update()
        io.open = open_file
        check(not updated, "an update whose file cannot be written out is not installed")
        eq(digest(PLUGIN .. "/main.lua"), installed, "and the plugin stays as it was")
        check(not is_file(PLUGIN .. "/main.lua.new") and not is_file(PLUGIN .. "/_meta.lua.new"), "with no half written file")
    end,
}
