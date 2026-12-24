local DataStorage = require("datastorage")

local LOG = "GET /api/account/devices/1/log"
local JOURNAL = DataStorage:getSettingsDir() .. "/shelfmark.log"
local CRASH_LOG = DataStorage:getDataDir() .. "/crash.log"
local BANNER = string.rep("-", 40) .. "\n                launching...\n"

local function has(text, what, name)
    return check(type(text) == "string" and text:find(what, 1, true), name)
end

local function hasnt(text, what, name)
    return check(type(text) == "string" and not text:find(what, 1, true), name)
end

local function newest()
    return must("GET /api/account/devices/1/syncs").syncs[1]
end

local function names(steps)
    local found = {}
    for _, step in ipairs(steps) do
        table.insert(found, step.name)
    end
    return table.concat(found, " ")
end

local function step(sync_report, name)
    for _, found in ipairs(sync_report.detail.steps) do
        if found.name == name then
            return found
        end
    end
    return {}
end

local function told()
    local found = asked("^POST /api/device/log")
    return found[#found] and plugin():decode(found[#found].body) or {}
end

return {
    function()
        record()
        wait(0.2)
        local journal = read_file(JOURNAL)
        has(journal, "KOReader started: ", "the start is written down")
        has(journal, "Opening the file browser", "with what is opened")
        has(journal, "File browser ready after ", "and how long that took")
        eq(plugin():setting("crashes"), nil, "a first start is not taken for a crash")

        send({ 1 })
        sync()
        synced()
        local first = newest()
        eq(names(first.detail.steps), "prepare state files progress highlights statistics reading remove inventory"
            .. " receive notes inventory settings dictionaries shelves files quote screens update", "a sync tells its steps")
        check(first.detail.ms > 0, "and how long it took")
        eq(first.detail.plugin, dofile(PLUGIN .. "/_meta.lua").version, "with the version of the plugin")
        local receive = step(first, "receive")
        eq(receive.requests, 3, "fetching a book is three requests")
        check(receive.received >= #read_file(book(1)), "and at least as much data as the book is large")
        eq(#receive.problems, 0, "without problems")
        eq(first.detail.books[1].what, "received", "the book is listed as received")
        eq(first.detail.books[1].title, "Alice's Adventures in Wonderland - Lewis Carroll", "by its name")

        local state = device().state
        check(val(state.memory) and state.memory > 0 and val(state.used) and state.used > 0, "the memory is reported")
        check(val(state.started) and math.abs(state.started / 1000 - os.time()) < 600, "and since when KOReader runs")

        local log = must(LOG)
        eq(val(log.koreader), nil, "without a log of KOReader there is none to show")
        has(log.plugin, "Sync started by hand", "the step log arrives")
        has(log.plugin, "Sync: received: Alice's Adventures in Wonderland", "with the book")
        has(log.plugin, "Sync ended after ", "and the end")

        local token, server = plugin():token(), plugin():server()
        write(CRASH_LOG, "Bearer " .. token .. " at " .. server .. "/api and " .. token .. "\nbroken \255 byte, größer\n")
        sync(false)
        log = must(LOG)
        has(log.koreader, "broken ? byte, größer", "KOReader's log arrives")
        hasnt(log.koreader, token, "without the token")
        hasnt(log.koreader, server:match("//(.*)$"), "and without the address of the server")
        has(log.plugin, "Sync started by itself", "an automatic sync is told apart")
        check(told().koreader, "a changed log is sent")
        sync(false)
        eq(told().koreader, nil, "an unchanged one is not sent again")
        has(must(LOG).koreader, "größer", "and stays on the server")

        intercept("GET /api/device/pending", function()
            require("shelfmark_log").logger.warn("Shelfmark: a pretended problem")
            return refuse(503)
        end)
        wait(1.1)
        sync()
        local failed = newest()
        eq(failed.ok, false, "a failed sync is reported")
        eq(failed.detail.steps[#failed.detail.steps].name, "receive", "with the step it ended in")
        eq(step(failed, "receive").problems[1], "a pretended problem", "and the problem")
        has(must(LOG).plugin, "Problem: a pretended problem", "which the step log has as well")

        write(CRASH_LOG, "an older run\n" .. BANNER .. "loading\nSegmentation fault with " .. token .. "\n" .. BANNER)
        intercept("POST /api/device/files", function()
            say("DONE", 1)
            os.exit(0)
        end)
        sync()
    end,
    function()
        record()
        local crash = plugin():table("crashes")[1] or {}
        eq(#plugin():table("crashes"), 1, "KOReader ending in the middle of a sync is noticed at the next start")
        eq(crash.step, "Sync: files", "with the step it was at")
        check(crash.started and crash.at and crash.at >= crash.started, "and when")
        has(crash.log, "Segmentation fault", "and what KOReader's log said")
        hasnt(crash.log, "launching", "up to the new start")
        has(read_file(JOURNAL), "KOReader did not close properly last time", "the step log says so")

        sync()
        synced()
        local log = must(LOG)
        eq(#log.crashes, 1, "the crash is shown on the server")
        eq(log.crashes[1].step, "Sync: files", "with its step")
        has(log.crashes[1].log, "Segmentation fault with <token>", "and its log, without the token")
        eq(device().lastCrash, log.crashes[1].at, "the device list knows of it")
        eq(plugin():setting("crashes"), nil, "and it is not kept on the device")
        sync()
        eq(told().crashes, nil, "nor sent again")

        local entry = menu_entry("Send logs to Shelfmark")
        eq(entry.checked_func(), true, "logs are sent unless that is switched off")
        entry.callback()
        eq(entry.checked_func(), false, "it can be switched off")
        SENT = {}
        sync()
        eq(#asked("^POST /api/device/log"), 0, "then nothing is sent")
        eq(#asked("^DELETE /api/device/log"), 1, "and what was sent is removed")
        log = must(LOG)
        check(not val(log.koreader) and not val(log.plugin) and #log.crashes == 0, "so the server has nothing left")
        eq(val(device().lastCrash), nil, "not even the crash")
        sync()
        eq(#asked("^DELETE /api/device/log"), 1, "which is asked for once")
        entry.callback()
        SENT = {}
        sync()
        check(told().koreader and told().plugin, "switched on again, everything is sent again")

        store_words({ device = { suspend = 20 } })
        closeAll()
        sync(false)
        paint()
        check(find_widget(function(widget)
            return widget.ok_text == "Restart" or widget.ok_text == "Restart now"
        end), "a sync that needs a restart offers it, also when it ran by itself")
        shot("restart")
        closeAll()

        write(JOURNAL, string.rep("2026-01-01 00:00:00 an old line\n", 6000) .. read_file(JOURNAL))
    end,
    function()
        eq(plugin():setting("crashes"), nil, "a proper end is not taken for a crash")
        local journal = read_file(JOURNAL)
        has(journal, "KOReader closed", "it is written down")
        check(#journal < 80 * 1024, "the step log does not grow without end")
        has(journal:sub(1, 40), "2026-01-01 00:00:00 an old line", "and is cut at a line")
    end,
}
