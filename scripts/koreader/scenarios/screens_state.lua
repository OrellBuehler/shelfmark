local Device = require("device")
local UIManager = require("ui/uimanager")

local Screen = Device.screen
local WALLS = RUN .. "/walls"

local function sleeps()
    return asked("^PUT /api/device/screens/sleep%?")
end

local function quiet_sync()
    SENT = {}
    settle()
    sync(false)
end

local function state()
    local Screensaver = require("ui/screensaver")
    return table.concat({
        tostring(Device.screen_saver_mode), tostring(Device.screen_saver_lock), tostring(Device.orig_rotation_mode),
        tostring(Device.screensaver_suspend_wait_timeout), tostring(Screen:getRotationMode()), tostring(Screen.night_mode),
        tostring(G_reader_settings:readSetting("screensaver_cycle_index")), tostring(Screensaver.ui),
        tostring(Screensaver.screensaver_widget), tostring(#UIManager._window_stack),
        tostring(G_reader_settings:readSetting("screensaver_type")),
    }, " ")
end

local function buffers()
    local Blitbuffer = require("ffi/blitbuffer")
    local new, made = Blitbuffer.new, {}
    Blitbuffer.new = function(width, height, ...)
        local bb = new(width, height, ...)
        if width * height >= Screen:getWidth() * Screen:getHeight() / 2 then
            table.insert(made, bb)
        end
        return bb
    end
    return made, function()
        Blitbuffer.new = new
    end
end

local function repaints()
    local counted = { count = 0 }
    for _, name in ipairs({ "clear", "refreshFull", "refreshPartial", "refreshUI", "refreshFlashUI",
            "refreshFlashPartial", "refreshFast", "refreshA2", "refreshNoMergeUI", "refreshNoMergePartial" }) do
        local original = Screen[name]
        if original then
            rawset(Screen, name, function(...)
                counted.count = counted.count + 1
                return original(...)
            end)
        end
    end
    return counted
end

return function()
    record()
    for number = 1, 8 do
        art(WALLS .. "/many/" .. number .. ".png", 600, 800, number)
    end
    send({ 1 })
    sync()
    synced()
    open(book(1))
    hide_footer()

    sleep_screen("random_image", { screensaver_dir = WALLS .. "/many" })
    quiet_sync()
    local picked = plugin():setting("pick")
    check(picked and is_file(picked.file), "the pictured wallpaper is remembered")
    local first = sleeps()[1]
    check(first and first.body and #first.body > 0, "and its picture is uploaded")
    local at = look().screens.sleep.at
    wait(1.1)
    quiet_sync()
    local again = sleeps()
    eq(#again, 1, "an unchanged picture is confirmed with one request")
    check(again[1] and again[1].body == nil and again[1].path:find("&sha256=" .. sha256(first.body), 1, true)
        and again[1].code == 204, "with its hash and nothing else")
    check(look().screens.sleep.at > at, "and the server takes the new time")
    for round = 1, 3 do
        quiet_sync()
        settle()
        fall_asleep()
        matches("sleep", "the device shows the pictured wallpaper, round " .. round)
        wake_up()
        eq(plugin():setting("pick"), nil, "and the pick is used up, round " .. round)
        settle()
    end

    sleep_screen("random_image", { screensaver_dir = WALLS .. "/many", screensaver_cycle_images_alphabetically = true,
        screensaver_show_message = true })
    G_reader_settings:saveSetting("screensaver_cycle_index", 2)
    quiet_sync()
    eq(G_reader_settings:readSetting("screensaver_cycle_index"), 2, "the alphabetical index stays")
    settle()
    fall_asleep()
    matches("sleep", "the next picture in alphabetical order is the pictured one")
    eq(G_reader_settings:readSetting("screensaver_cycle_index"), 3, "and then the index moves on")
    wake_up()
    G_reader_settings:saveSetting("screensaver_cycle_images_alphabetically", false)
    settle()

    sleep_screen("cover", { screensaver_show_message = true, screensaver_extra_flash_count = 2 })
    settle()
    local before, shown = state(), sha256(screen_jpeg())
    local counted = repaints()
    sync(false)
    paint(2)
    eq(counted.count, 0, "nothing is refreshed or cleared during a sync")
    eq(sha256(screen_jpeg()), shown, "and the screen stays as it was")
    eq(state(), before, "and nothing of the sleep screen is left behind")
    G_reader_settings:saveSetting("screensaver_extra_flash_count", 0)

    local Lock = require("ui/widget/screensaverlockwidget")
    local new, made = Lock.new, 0
    rawset(Lock, "new", function(...)
        made = made + 1
        return new(...)
    end)
    G_reader_settings:saveSetting("screensaver_delay", "gesture")
    settle()
    local stacked = state()
    sync(false)
    check(made > 0, "with a gesture to wake, KOReader prepares a lock: " .. made)
    check(require("ui/screensaver").screensaver_lock_widget == nil and not Device.screen_saver_lock,
        "which is not left behind")
    eq(state(), stacked, "nor anything else on the screen")
    G_reader_settings:saveSetting("screensaver_delay", "disable")
    rawset(Lock, "new", nil)

    sleep_screen("bookstatus")
    local summary = reader().doc_settings:readSetting("summary")
    summary.rating = 1
    quiet_sync()
    eq(summary.rating, 1, "picturing the book status keeps the rating")
    summary.rating = nil

    sleep_screen("cover")
    settle()
    fall_asleep()
    local asleep = state()
    SENT = {}
    sync(false)
    eq(#sleeps(), 0, "while the sleep screen is up it is not pictured")
    eq(state(), asleep, "and stays up")
    wake_up()
    settle()

    for _ = 1, 3 do
        sync(false)
    end
    local large, stop = buffers()
    for _ = 1, 5 do
        sync(false)
    end
    stop()
    local held = 0
    for _, bb in ipairs(large) do
        held = held + bb:getAllocated()
    end
    check(#large >= 5, "large pictures are drawn at every sync: " .. #large)
    eq(held, 0, "and every one of them is freed again")

    UIManager:broadcastEvent(require("ui/event"):new("SetRotationMode", 1))
    paint(1)
    eq(Screen:getRotationMode(), 1, "the screen is in landscape")
    sleep_screen("cover")
    local turned = state()
    quiet_sync()
    eq(#sleeps(), 0, "a sleep screen that would turn the screen is not pictured")
    eq(state(), turned, "and the screen stays turned")
    sleep_screen("disable", { screensaver_show_message = true })
    quiet_sync()
    eq(#sleeps(), 1, "a message over the page is pictured in landscape")
    check(sleeps()[1] and sleeps()[1].path:find("width=" .. Screen:getWidth() .. "&height=" .. Screen:getHeight(), 1, true),
        "with the size of the picture: " .. tostring(sleeps()[1] and sleeps()[1].path))
    settle()
    fall_asleep()
    matches("sleep", "the landscape picture is what the device shows")
    wake_up()
end
