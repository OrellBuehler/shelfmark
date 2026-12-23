local function looks()
    return #asked("^POST /api/device/look")
end

local function quiet_sync()
    SENT = {}
    settle()
    sync(false)
end

local function message()
    quiet_sync()
    return val(look().look.sleep.message)
end

return function()
    record()
    count_opens()
    send({ 1 })
    sync()
    synced()

    local screen = menu_entry("Show this device's screen in Shelfmark")
    local files = menu_entry("List all books on the device")
    eq(screen.checked_func(), true, "the screen is shown while the books are listed")
    files.callback()
    eq(screen.checked_func(), false, "with the list off it is not shown either")
    quiet_sync()
    eq(looks() + #asked("/api/device/screens/"), 0, "so nothing about it is sent")
    eq(#asked("DELETE /api/device/screens"), 1, "and what had been sent is removed")
    screen.callback()
    eq(screen.checked_func(), true, "it can be switched on for itself")
    quiet_sync()
    eq(looks(), 1, "and is then sent although the books are not listed")
    screen.callback()
    files.callback()
    eq(screen.checked_func(), false, "switched off, it stays off when the list is on again")
    quiet_sync()
    eq(looks(), 0, "and nothing is sent")
    screen.callback()
    files.callback()
    eq(screen.checked_func(), true, "switched on, it stays on when the list goes off")
    files.callback()

    open(book(1))
    hide_footer()
    G_reader_settings:saveSetting("screensaver_exclude_finished_books", true)
    G_reader_settings:saveSetting("screensaver_exclude_on_hold_books", true)
    sleep_screen("cover", { screensaver_show_message = true })
    check(message(), "an open book has its message")
    local summary = reader().doc_settings:readSetting("summary", {})
    for _, status in ipairs({ "complete", "abandoned" }) do
        summary.status = status
        eq(message(), nil, "a book kept private for being " .. status .. " has none")
        settle()
        fall_asleep()
        matches("sleep", "and the sleep screen of a " .. status .. " book is what the device shows")
        wake_up()
        settle()
    end
    summary.status = "reading"
    check(message(), "read again, it has its message back")
    close_book()

    check(message(), "in the file browser the last book has its message")
    G_reader_settings:saveSetting("screensaver_hide_cover_in_filemanager", true)
    eq(message(), nil, "unless covers are kept private there")
    sleep_screen("document_cover", { screensaver_show_message = true, screensaver_document_cover = book(1) })
    check(message(), "a book chosen for its cover is not kept private")
    eq(#CAPTURE_OPENS, 0, "no book is opened to find that out")
end
