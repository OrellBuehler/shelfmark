local WALLS = RUN .. "/walls"

return function()
    record()
    count_opens()
    art(WALLS .. "/one/a.png", 500, 500, 1)
    art(WALLS .. "/chosen.png", 600, 800, 3)
    send({ 1 })
    sync()
    synced()
    open(book(1))
    close_book()
    for number = 2, 4 do
        copy(BOOKS[number].source, HOME .. "/Unread " .. number .. ".epub")
    end
    ui():onRefresh()
    wait(2)
    settle()

    SENT = {}
    sync(false)
    matches("browser", "the file browser is sent as shown")
    eq(#asked("/api/device/screens/page"), 0, "without a book open no page is sent")
    eq(#asked("/api/device/screens/progress"), 0, "nor progress")
    eq(#asked("/api/device/screens/status"), 0, "nor status")

    sleep_case("disable", { screensaver_show_message = true }, "a message over the file browser")
    sleep_case("random_image", { screensaver_dir = WALLS .. "/one" }, "a picture from a folder in the file browser")
    sleep_case("readingprogress", nil, "progress with nothing read yet", true)
    sleep_case("document_cover", { screensaver_document_cover = WALLS .. "/chosen.png",
        screensaver_show_message = true }, "a chosen picture")
    sleep_skipped("cover", { screensaver_show_message = true }, "the last book's cover in the file browser")
    sleep_skipped("document_cover", { screensaver_document_cover = HOME .. "/Unread 2.epub" }, "an unread book's cover")
    check(#asked("/api/device/screens/browser") > 0, "the file browser is still sent then")

    eq(#CAPTURE_OPENS, 0, "no book is opened to take the pictures")
end
