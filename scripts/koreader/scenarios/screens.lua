local WALLS = RUN .. "/walls"

return function()
    record()
    count_opens()
    art(WALLS .. "/one/a.png", 500, 500, 1)
    send({ 1, 2 })
    sync()
    synced()
    open(book(1))
    reader().statistics.settings.min_sec = 1
    for _, percent in ipairs({ 10, 20, 30, 40 }) do
        goto_percent(percent)
        wait(0.8)
    end
    hide_footer()

    SENT = {}
    sync(false)
    matches("page", "the book page is sent as shown")
    eq(#asked("/api/device/screens/browser"), 0, "with a book open no file browser is sent")

    sleep_case("disable", nil, "the last page")
    sleep_case("disable", { screensaver_show_message = true }, "a message over the page")
    sleep_case("cover", nil, "the cover")
    sleep_case("cover", { screensaver_show_message = true, screensaver_message_container = "banner",
        screensaver_message_vertical_position = 90, screensaver_message_alpha = 60,
        screensaver_img_background = "white" }, "the cover with a banner")
    sleep_case("cover", { screensaver_show_message = true, screensaver_img_background = "none" },
        "a fitted cover over the page")
    sleep_case("cover", { screensaver_stretch_images = true }, "a stretched cover")
    sleep_case("document_cover", { screensaver_document_cover = book(1) }, "the chosen open book's cover")
    sleep_skipped("document_cover", { screensaver_document_cover = book(2) }, "another book's cover")
    sleep_case("random_image", { screensaver_dir = WALLS .. "/one" }, "a picture from a folder")
    sleep_case("random_image", { screensaver_dir = WALLS .. "/one", screensaver_show_message = true,
        screensaver_message_alpha = 80 }, "a picture with a message")
    sleep_case("bookstatus", nil, "the book status")
    sleep_case("bookstatus", { screensaver_show_message = true, screensaver_msg_background = "black" },
        "the book status with a message")
    sleep_case("readingprogress", nil, "the reading progress")
    sleep_case("readingprogress", { screensaver_show_message = true }, "the reading progress with a message")

    for _, pair in ipairs({ { "progress", "readingprogress" }, { "status", "bookstatus" } }) do
        sleep_screen("disable")
        SENT = {}
        sync(false)
        eq(#asked("^PUT /api/device/screens/" .. pair[1] .. "%?"), 1, "a " .. pair[1] .. " picture is sent")
        settle()
        sleep_screen(pair[2])
        fall_asleep()
        matches(pair[1], "the " .. pair[1] .. " picture is KOReader's screen without a message")
        wake_up()
        settle()
    end

    eq(#CAPTURE_OPENS, 0, "no book is opened to take the pictures")
end
