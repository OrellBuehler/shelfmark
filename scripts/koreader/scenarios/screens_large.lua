return function()
    record()
    count_opens()
    send({ 1 })
    sync()
    synced()
    open(book(1))
    hide_footer()
    sleep_screen("cover", { screensaver_show_message = true, screensaver_message_container = "banner",
        screensaver_message_vertical_position = 90, screensaver_message_alpha = 60 })
    SENT = {}
    sync(false)
    local found = look()
    eq(require("device").screen.bb:getBytesPerPixel(), 1, "the screen is grey")
    eq(found.look.screen.width, 1236, "the width of a large screen")
    eq(found.look.screen.height, 1648, "and its height")
    check(found.look.screen.scale > 1.5, "with larger type: " .. found.look.screen.scale)
    for _, kind in ipairs({ "sleep", "page", "status" }) do
        local stored = found.screens[kind]
        check(stored and stored.width == 1236 and stored.height == 1648, "the " .. kind .. " picture has that size")
    end
    matches("page", "the grey page is sent as shown")
    fall_asleep()
    matches("sleep", "the grey sleep screen is sent as shown")
    shot("large-sleep")
    wake_up()
    settle()

    sleep_case("disable", { screensaver_show_message = true }, "a message over the page")
    sleep_case("cover", { screensaver_show_message = true, screensaver_img_background = "none" },
        "a fitted cover over the page")

    hardware_night(true)
    sleep_case("cover", { screensaver_show_message = true, screensaver_message_container = "banner" },
        "the cover at night")
    matches("page", "the grey page at night")
    hardware_night(false)

    close_book()
    settle()
    SENT = {}
    sync(false)
    matches("browser", "the file browser is sent as shown")
    eq(#CAPTURE_OPENS, 0, "no book is opened to take the pictures")
end
