local function to_the_end()
    closeAll()
    goto_percent(100)
    reader().rolling:onGotoViewRel(1)
    paint(0.5)
end

local function asked_for_rating()
    return top().name == "shelfmark_rating"
end

local function star(number)
    local row = top().layout[1]
    return tap(row and row[number] and row[number].dimen, "star " .. number)
end

local function rating(id)
    return val(must("book_status", { id = id }).rating)
end

local function stars_of(path)
    return (sidecar(path):readSetting("summary") or {}).rating
end

local function rate_in_koreader(path, number)
    open(path)
    closeAll()
    reader().status:onShowBookStatus()
    paint()
    top():setStar(number)
    closeAll()
    close_book()
end

local function sent_ratings()
    local list = {}
    for _, request in ipairs(asked("^POST /api/device/reading")) do
        for _, one in ipairs(plugin():decode(request.body).ratings or {}) do
            table.insert(list, string.format("%d=%d", one.book, one.rating))
        end
    end
    table.sort(list)
    return table.concat(list, " ")
end

return function()
    must("set_book_status", { id = 3, status = "want", rating = 9 })
    must("set_book_status", { id = 4, status = "read", rating = 7 })
    local moby, frank = HOME .. "/own/" .. BOOKS[2].name, HOME .. "/own/" .. BOOKS[4].name
    for path, id in pairs({ [moby] = 2, [frank] = 4 }) do
        copy(BOOKS[id].source, path)
        local doc = sidecar(path)
        doc:saveSetting("summary", { status = "reading", rating = 3 })
        doc:saveSetting("percent_finished", 0.2)
        doc:flush()
    end
    send({ 1, 3 })
    sync()
    synced()
    sync()
    synced()
    eq(book(2), moby, "the reader's own copy is matched")
    eq(rating(2), 6, "stars given in KOReader before fill in a missing rating")
    eq(rating(4), 7, "but do not replace one given in Shelfmark")
    eq(rating(3), 9, "a book without stars on the device keeps its rating")

    local alice, pride = book(1), book(3)
    open(alice)
    to_the_end()
    check(asked_for_rating(), "the end of a book asks for a rating")
    check(top().title:find(BOOKS[1].title, 1, true), "and names the book: " .. top().title)
    shot("asked")
    star(4)
    paint()
    check(find_widget(function(widget) return widget.text == "Rated 4 of 5 stars" end), "the stars given are confirmed")
    local menu = find_widget(function(widget) return widget.name == "end_document" end)
    check(menu, "and KOReader's own menu follows")
    shot("rated")
    closeAll()
    to_the_end()
    eq(top().name, "end_document", "a rated book is not asked about again")
    closeAll()
    close_book()
    eq(stars_of(alice), 4, "KOReader knows the stars too")
    record()
    sync()
    synced()
    local status = must("book_status", { id = 1 })
    eq(val(status.rating), 8, "the rating reaches Shelfmark")
    eq(val(status.status), "read", "with the book marked as read")
    eq(sent_ratings(), "1=8", "only the new rating is sent")
    local listed
    for _, one in ipairs(must("GET /api/account/devices/1/syncs").syncs[1].detail.books) do
        listed = one.what == "rated" and one.note or listed
    end
    eq(listed, "4 of 5 stars", "and listed in the sync's details")
    must("set_book_status", { id = 1, status = "read", rating = 5 })
    SENT = {}
    sync()
    eq(sent_ratings(), "", "it is sent once")
    eq(rating(1), 5, "so a later change in Shelfmark stays")

    rate_in_koreader(pride, 2)
    sync()
    eq(rating(3), 4, "stars from KOReader's book status replace an older rating")
    rate_in_koreader(pride, 5)
    rate_in_koreader(frank, 1)
    sync()
    eq(rating(3), 10, "changed stars are sent again")
    eq(rating(4), 2, "also for the reader's own copy")

    local doc = sidecar(alice)
    doc:saveSetting("summary", { status = "reading" })
    doc:flush()
    sync()
    eq(rating(1), 5, "stars taken away on the device do not clear the rating")

    open(alice)
    to_the_end()
    check(asked_for_rating(), "a book without stars is asked about when it is opened again")
    press("Not now")
    eq(top().name, "end_document", "Not now goes on to KOReader's menu")
    closeAll()
    to_the_end()
    eq(top().name, "end_document", "and is not repeated while the book is open")
    closeAll()
    close_book()
    open(alice)
    to_the_end()
    check(asked_for_rating(), "the next time it asks again")
    tap({ x = 10, y = 10, w = 2, h = 2 }, "outside")
    paint()
    eq(top().name, "end_document", "a tap beside it counts as Not now")
    closeAll()
    close_book()

    menu_entry("Ask for a rating at the end of a book").callback()
    open(alice)
    to_the_end()
    eq(top().name, "end_document", "switched off, nothing is asked")
    closeAll()
    close_book()
    menu_entry("Ask for a rating at the end of a book").callback()

    G_reader_settings:saveSetting("end_document_action", "book_status")
    open(alice)
    to_the_end()
    check(not asked_for_rating() and top().setStar, "KOReader's own page with stars is not doubled")
    closeAll()
    close_book()

    G_reader_settings:saveSetting("end_document_action", "file_browser")
    open(alice)
    to_the_end()
    check(asked_for_rating() and reader(), "the question comes before the book is closed")
    star(3)
    until_(function() return not reader() end, 10, "the file browser")
    G_reader_settings:delSetting("end_document_action")
    closeAll()
    must("kindle_set_remove_finished", { target = TARGET, on = true })
    intercept("POST /api/device/reading", function() return refuse(500) end)
    sync()
    check(is_file(alice), "a book whose rating could not be sent is not removed")
    intercept("POST /api/device/reading", function() return reply({ goals = {}, finished = 0 }) end)
    must("kindle_set_remove_finished", { target = TARGET, on = false })
    sync()
    intercept("POST /api/device/reading", nil)
    eq(rating(1), 5, "an older server does not take it")
    os.remove(alice)
    os.execute("rm -r " .. quote((alice:gsub("%.epub$", ".sdr"))))
    sync()
    synced()
    eq(rating(1), 6, "a rating is sent even when the book was deleted meanwhile")
    eq(next(plugin():setting("ratings")), nil, "and nothing waits any more")
end
