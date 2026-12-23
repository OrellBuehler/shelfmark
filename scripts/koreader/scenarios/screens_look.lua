local Event = require("ui/event")
local UIManager = require("ui/uimanager")

local broken

local function quiet_sync()
    SENT = {}
    settle()
    sync(false)
end

local function count(pattern)
    return #asked(pattern)
end

local function fail_requests()
    local class = getmetatable(plugin())
    local original = class.request
    class.request = function(self, method, path, body, ...)
        local code = broken and broken(method, path)
        if code == "gone" then
            return false, "Could not reach the server"
        elseif code then
            return false, "The server answered " .. code, code
        end
        return original(self, method, path, body, ...)
    end
end

return function()
    fail_requests()
    record()
    send({ 1 })
    plugin():remember("screens", false)
    sync()
    synced()
    eq(count("/api/device/look"), 0, "switched off from the start, nothing is reported")
    eq(count("DELETE /api/device/screens"), 0, "and there is nothing to remove")
    plugin():remember("screens", nil)
    open(book(1))
    goto_percent(30)
    hide_footer()
    sleep_screen("cover", { screensaver_show_message = true, screensaver_message_container = "banner",
        screensaver_message_vertical_position = 80, screensaver_message_alpha = 70,
        screensaver_msg_background = "white" })

    for _, code in ipairs({ 500, "gone" }) do
        broken = function(_, path)
            return path == "/api/device/look" and code
        end
        quiet_sync()
        synced()
        eq(count("/api/device/look"), 1, "a look that got " .. code .. " is not asked again")
        eq(count("/api/device/screens/") + count("/api/device/catalogue"), 0, "and no picture or list is sent")
    end
    for _, code in ipairs({ 500, "gone" }) do
        broken = function(method, path)
            return method == "PUT" and path:find("/api/device/screens/", 1, true) and code
        end
        quiet_sync()
        synced()
        eq(count("^PUT /api/device/screens/"), 1, "after a picture that got " .. code .. " no other is tried")
        eq(count("/api/device/catalogue"), 0, "nor the list")
    end
    broken = nil

    quiet_sync()
    eq(count("POST /api/device/catalogue"), 1, "the dictionary list is sent when the server asks")
    quiet_sync()
    eq(count("POST /api/device/catalogue"), 0, "and not again")
    local listed = must("GET /api/account/devices/1/catalogue")
    eq(listed.koreader, require("version"):getShortVersion(), "for this KOReader")
    check(#listed.dictionaries > 500, "with KOReader's download list: " .. #listed.dictionaries)

    broken = function(method, path)
        return method == "PUT" and path:find("&sha256=", 1, true) and 500
    end
    quiet_sync()
    eq(count("^PUT /api/device/screens/"), 1, "a confirmation the server fails on is not followed by an upload")
    broken = nil

    local found = look()
    local seen = found.look
    eq(seen.screen.width, 600, "the screen's width")
    eq(seen.screen.height, 800, "and height")
    check(seen.screen.scale > 0, "and scale: " .. seen.screen.scale)
    eq(seen.settings.sleep.show, "cover", "the sleep screen in use")
    eq(seen.settings.sleep.message, "text", "with its message")
    check(seen.settings.sleep.text:find("%T", 1, true), "as written")
    eq(seen.sleep.container, "banner", "the message's container")
    eq(seen.sleep.position, 80, "its position")
    eq(seen.sleep.alpha, 70, "its opacity")
    eq(seen.sleep.around, "white", "and what is around it")
    check(seen.sleep.message:find("Alice's Adventures in Wonderland, Lewis Carroll", 1, true), "the message as shown")
    eq(seen.settings.library.sort, "strcoll", "the order of the books")
    eq(seen.settings.library.view, "list_image_meta", "the view")
    eq(seen.settings.reading.font, "Noto Serif", "the font for new books")
    eq(seen.settings.reading.size, 22, "its size")
    eq(seen.settings.reading.night, false, "no night mode")
    eq(seen.settings.device.suspend, 15, "the time to sleep")
    eq(seen.settings.files.folders, "none", "no folders")
    eq(seen.browser.title, "Home", "the folder shown in the file browser")
    eq(seen.browser.columns, 3, "covers in a row")
    eq(seen.browser.plainLines, 14, "lines in the plain list")
    eq(seen.book.id, 1, "the open book is known")
    eq(seen.book.title, "Alice's Adventures in Wonderland", "by title")
    eq(seen.book.authors, "Lewis Carroll", "and author")
    eq(seen.book.status, "reading", "being read")
    check(seen.book.pages > 1 and seen.book.page > 1 and math.abs(seen.book.fraction - 0.3) < 0.15,
        "at " .. tostring(seen.book.page) .. " of " .. tostring(seen.book.pages))
    local fonts = {}
    for _, font in ipairs(seen.fonts) do
        fonts[font] = true
    end
    check(fonts["Noto Serif"], "the fonts of the device")
    for _, kind in ipairs({ "sleep", "page", "status" }) do
        check(found.screens[kind] and found.screens[kind].width == 600, "the " .. kind .. " picture is stored")
    end

    local day = found.screens.sleep.sha256
    UIManager:broadcastEvent(Event:new("SetNightMode", true))
    settle()
    quiet_sync()
    check(look().screens.sleep.sha256 ~= day, "at night the pictures are dark")
    settle()
    fall_asleep()
    matches("sleep", "and as the device shows them")
    shot("night")
    wake_up()
    settle()
    matches("page", "the page at night too")
    eq(look().look.settings.reading.night, true, "night mode is reported")
    UIManager:broadcastEvent(Event:new("SetNightMode", false))
    settle()

    hardware_night(true)
    eq(require("device").screen.bb:getInverse(), 0, "a screen that inverts in hardware keeps its picture as it is")
    quiet_sync()
    fall_asleep()
    matches("sleep", "and as such a device shows them")
    wake_up()
    settle()
    hardware_night(false)

    local menu = menu_entry("Show this device's screen in Shelfmark")
    eq(menu.checked_func(), true, "the screen is shown by default")
    menu.callback()
    eq(menu.checked_func(), false, "and can be switched off")
    quiet_sync()
    eq(count("DELETE /api/device/screens"), 1, "what the server had is removed")
    eq(count("/api/device/look") + count("/api/device/screens/"), 0, "and nothing more is sent")
    local gone = look()
    check(val(gone.look) == nil and next(gone.screens) == nil, "the server holds nothing")
    quiet_sync()
    eq(count("/api/device/look") + count("/api/device/screens") + count("/api/device/catalogue"), 0,
        "the removal is asked once")
    menu.callback()
    quiet_sync()
    check(val(look().look) ~= nil and look().screens.sleep, "switched on again, it is sent again")

    local Dictionaries = package.loaded["shelfmark_dictionaries"]
    local report = Dictionaries.report
    Dictionaries.report = function()
        error("no dictionaries today")
    end
    expect_error("could not read the device's")
    quiet_sync()
    synced()
    check(look().look.screen, "a part that cannot be read leaves the rest of the report")
    Dictionaries.report = report

    local Screens = package.loaded["shelfmark_screens"]
    local send_screens = Screens.sync
    Screens.sync = function()
        error("no screen today")
    end
    expect_error("could not send the screen")
    quiet_sync()
    synced()
    check(count("GET /api/device/plugin") == 1, "a failing screen part does not stop the sync")
    Screens.sync = send_screens
end
