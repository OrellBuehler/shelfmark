local Event = require("ui/event")
local Geom = require("ui/geometry")
local UIManager = require("ui/uimanager")
local time = require("ui/time")

local function hold(y)
    for _, ges in ipairs({ "hold", "hold_release" }) do
        UIManager:sendEvent(Event:new("Gesture", {
            ges = ges, pos = Geom:new{ x = 120, y = y, w = 0, h = 0 }, time = time.now(),
        }))
        wait(0.5)
    end
    paint(1)
end

local function away()
    closeAll()
    reader().highlight:clear()
end

local function on_server()
    local answer = quick("sync", { device = { id = "browser", name = "Browser" }, sentAt = os.time() * 1000 })
    return answer and answer.words or {}
end

return function()
    send({ 1 })
    sync()
    synced()
    open(book(1))
    goto_percent(20)
    local kept
    local y = 160
    while not kept and y < 400 do
        y = y + 40
        away()
        hold(y)
        kept = plugin():table("words")[1]
    end
    shot("looked-up")
    if not check(kept and kept.word:match("^%a+$"), "a word looked up in a book is kept: " .. tostring(kept and kept.word)) then
        return
    end
    check((kept.before or ""):find("%a") and (kept.after or ""):find("%a"), "with the words around it")
    away()
    hold(y)
    eq(#plugin():table("words"), 1, "a word looked up twice is kept once")
    away()
    close_book()
    sync()
    synced()
    local found = on_server()
    eq(#found, 1, "it is sent to the server")
    eq(found[1] and found[1].word, kept.word, "as it was looked up")
    eq(found[1] and found[1].book, 1, "with its book")
    eq(found[1] and found[1].before, kept.before, "and the text before it")
    eq(#plugin():table("words"), 0, "and does not wait any more")

    menu_entry("Collect the words you look up").callback()
    open(book(1))
    goto_percent(60)
    hold(y)
    eq(#plugin():table("words"), 0, "switched off, no word is kept")
    away()
    close_book()
end
