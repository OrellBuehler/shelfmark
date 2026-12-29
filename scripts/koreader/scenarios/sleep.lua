return function()
    local Device = require("device")
    local Event = require("ui/event")
    local NetworkMgr = require("ui/network/manager")
    local UIManager = require("ui/uimanager")

    local radio, online, reachable, lit = true, true, true, 0
    Device.isKindle = function() return true end
    NetworkMgr.isWifiOn = function() return radio end
    NetworkMgr.isConnected = function() return online end
    NetworkMgr.restoreWifiAsync = function()
        lit = lit + 1
        radio = true
        if reachable then
            UIManager:scheduleIn(2, function() online = radio end)
        end
    end
    NetworkMgr.turnOffWifi = function() radio, online = false, false end

    local function on_server(id)
        local found = val(must("reading_state", { id = id }))
        return found and val(found.progress) or 0
    end
    local function has(id, want)
        return math.abs(on_server(id) - want) < 0.0001
    end
    local function arrives(id, want, what)
        until_(function() return has(id, want) end, 12, what)
        check(has(id, want), what .. ": " .. on_server(id))
    end
    local function read_to(percent)
        local at = goto_percent(percent)
        wait(1.2)
        return at
    end
    local function cover(event)
        UIManager:broadcastEvent(Event:new(event))
    end

    send({ 1, 2 })
    sync()
    synced()
    local alice, moby = book(1), book(2)
    plugin():remember("auto", true)
    open(alice)
    wait(2)

    local read = read_to(20)
    radio, online = false, false
    cover("Suspend")
    arrives(1, read, "with Wi-Fi off the page is sent before sleeping")
    wait(1)
    eq(lit, 1, "Wi-Fi was turned on for it")
    eq(radio, false, "and off again")
    cover("Resume")
    wait(1)

    cover("Suspend")
    wait(4)
    eq(lit, 1, "with nothing to send Wi-Fi stays off")
    cover("Resume")

    local offline = read_to(30)
    close_book()
    open(moby)
    read = read_to(40)
    close_book()
    cover("Suspend")
    arrives(1, offline, "a book read offline and closed is sent from the file browser")
    arrives(2, read, "and so is the next one")
    eq(lit, 2, "with Wi-Fi turned on once")
    cover("Resume")

    open(alice)
    radio, online = true, true
    read = read_to(50)
    local asked = 0
    intercept("PUT /api/device/books/1/progress", function(_, pass)
        asked = asked + 1
        if asked < 3 then
            return false, "Could not reach the server"
        end
        return pass()
    end)
    cover("Suspend")
    arrives(1, read, "a server that does not answer at first is asked again")
    eq(asked, 3, "until it answers")
    wait(1)
    eq(radio, true, "Wi-Fi that was on stays on")
    intercept("PUT /api/device/books/1/progress", nil)
    cover("Resume")

    read = read_to(60)
    cover("Suspend")
    arrives(1, read, "a failure a moment ago does not keep the next page back")
    cover("Resume")

    local before = read
    radio, online = false, false
    read = read_to(70)
    cover("Suspend")
    wait(1)
    eq(radio, true, "Wi-Fi is coming on")
    cover("Resume")
    eq(radio, false, "waking up turns it off again")
    wait(4)
    check(has(1, before), "and nothing more is sent")

    plugin():remember("sleep_wifi", false)
    lit = 0
    cover("Suspend")
    wait(4)
    eq(lit, 0, "switched off in the menu, Wi-Fi is left alone")
    cover("Resume")
    plugin():remember("sleep_wifi", nil)

    reachable = false
    cover("Suspend")
    wait(1)
    eq(radio, true, "without a network it waits")
    until_(function() return not radio end, 40, "Wi-Fi to go off again")
    eq(radio, false, "gives up and turns Wi-Fi off")
    check(has(1, before), "with nothing sent")
    cover("Resume")

    reachable = true
    cover("Suspend")
    arrives(1, read, "and the next time the page is sent")
    wait(1)
    check(read_file(require("datastorage"):getSettingsDir() .. "/shelfmark.log"):find("Sent the position before sleeping", 1, true), "the log names it")
    cover("Resume")
    plugin():remember("auto", false)
end
