return function()
    local Event = require("ui/event")
    local UIManager = require("ui/uimanager")

    local function on_server(id)
        local found = val(must("reading_state", { id = id }))
        local at = found and val(found.progress) or 0
        local bar = must("reading_progress", {})[tostring(id)] or 0
        if math.abs(bar - at) > 0.0001 then
            say("FAIL", "the library shows", tostring(bar), "but the reader opens at", tostring(at))
        end
        return at
    end
    local function web(id, progress)
        must("set_reading_state", { state = { bookId = id, format = "EPUB", progress = progress, updated = "" } })
        wait(1.2)
    end
    local function near(got, want)
        return math.abs(got - want) < 0.02
    end
    local function here()
        return reader().rolling:getLastPercent()
    end
    local function read_to(percent)
        local at = goto_percent(percent)
        wait(1.2)
        return at
    end
    local function cover(event)
        UIManager:broadcastEvent(Event:new(event))
    end
    local function close_and_sync()
        local before = plugin():setting("last")
        close_book()
        until_(function() return plugin():setting("last") ~= before end, 60, "the sync after closing the book")
        wait(0.5)
        synced()
    end
    local function asks()
        return top().ok_text == "Go there"
    end

    send({ 1, 2 })
    sync()
    synced()
    local alice = book(1)
    plugin():remember("auto", true)

    web(1, 0.6)
    open(alice)
    until_(function() return near(here(), 0.6) end, 10, "the fresh book to go to the web reader's position")
    shot("went")
    check(near(here(), 0.6), "a book opened for the first time goes to where it was read: " .. here())
    close_and_sync()
    eq(on_server(1), 0.6, "opening a book does not count as reading")

    open(alice)
    wait(2)
    check(near(here(), 0.6) and not asks(), "it opens there again")
    local read = read_to(70)
    cover("Suspend")
    check(near(on_server(1), read), "closing the cover sends the page: " .. on_server(1))

    web(1, 0.8)
    cover("Resume")
    until_(function() return near(here(), 0.8) end, 10, "the book to go on where it was read meanwhile")
    check(near(here(), 0.8), "after waking up it goes on where it was read meanwhile: " .. here())
    reader().link:onGoBackLink()
    wait(1.2)
    check(near(here(), read), "back returns to the page before: " .. here())
    cover("Suspend")
    check(near(on_server(1), read), "and that page counts as read last: " .. on_server(1))

    web(1, 0.3)
    cover("Resume")
    until_(asks, 10, "the question before going back")
    shot("back")
    check(near(here(), read), "it asks before going back")
    press("Go there")
    paint()
    check(near(here(), 0.3), "and goes when told: " .. here())
    cover("Suspend")
    eq(on_server(1), 0.3, "which does not count as reading either")

    plugin():remember("follow", false)
    web(1, 0.5)
    cover("Resume")
    until_(asks, 10, "the question with following switched off")
    check(near(here(), 0.3), "with following switched off it always asks")
    closeAll()
    plugin():remember("follow", nil)

    plugin():remember("auto", false)
    local offline = read_to(40)
    close_book()
    web(1, 0.55)
    sync()
    synced()
    eq(on_server(1), 0.55, "a position sent late does not replace newer reading")
    plugin():remember("auto", true)
    open(alice)
    until_(function() return near(here(), 0.55) end, 10, "the newer position after reading offline")
    check(near(here(), 0.55), "the device goes to the newer reading instead: " .. here() .. " after " .. offline)

    plugin():remember("auto", false)
    read = read_to(90)
    close_book()
    wait(0.5)
    eq(on_server(1), 0.55, "nothing is sent while syncing by itself is off")
    plugin():remember("auto", true)
    cover("Resume")
    until_(function() return near(on_server(1), read) end, 10, "the closed book's position after waking up")
    check(near(on_server(1), read), "waking up in the file browser sends what was read offline: " .. on_server(1))
    plugin():remember("auto", false)
end
