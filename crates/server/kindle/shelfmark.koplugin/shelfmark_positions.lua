local ConfirmBox = require("ui/widget/confirmbox")
local Device = require("device")
local DocSettings = require("docsettings")
local Event = require("ui/event")
local JSON = require("json")
local Log = require("shelfmark_log")
local Notes = require("shelfmark_notes")
local NetworkMgr = require("ui/network/manager")
local Notification = require("ui/widget/notification")
local UIManager = require("ui/uimanager")
local lfs = require("libs/libkoreader-lfs")
local _ = require("gettext")
local T = require("ffi/util").template

local logger = Log.logger

local PAUSE = 5 * 60
local WAITS = { 1, 2, 4, 8, 15 }
local BEFORE_SLEEP, TRIES = 30, 3

local M = { QUICK = { 2, 5 } }
local paused, round = 0, 0
local waiting = false
local lit = false

function M.marker(at)
    return string.format("%.4f|%s", at.fraction, tostring(at.position))
end

local function place(at)
    return tostring(at.position or string.format("%.4f", at.fraction))
end

local function percent(fraction)
    return math.floor(fraction * 100 + 0.5)
end

function M.position(plugin, path)
    local at = plugin:position(path)
    return at and type(at.fraction) == "number" and at or nil
end

function M.time(plugin, path, id, at)
    local read = plugin:table("read")
    local known = read[tostring(id)]
    if type(known) ~= "table" or known.place ~= place(at) then
        local ui = plugin:isOpen(path)
        local file = DocSettings:findSidecarFile(path)
        known = {
            place = place(at),
            at = ui and ui.shelfmark and ui.shelfmark.turned
                or ui and type(known) == "table" and known.at
                or file and lfs.attributes(file, "modification")
                or 0,
        }
        read[tostring(id)] = known
    end
    return known.at
end

function M.hold(plugin, id, at)
    plugin:table("sent")[tostring(id)] = M.marker(at)
    plugin:table("read")[tostring(id)] = { place = place(at), at = 0 }
end

function M.unsent(plugin, id, at, time)
    return time > 0 and plugin:table("sent")[tostring(id)] ~= M.marker(at)
end

local function words(document, position)
    local ok, text = pcall(function()
        local page = document:getPageFromXPointer(position)
        return page < document:getPageCount()
            and document:getTextFromXPointers(position, document:getPageXPointer(page + 1))
    end)
    return ok and type(text) == "string" and text or ""
end

function M.send(plugin, path, id, at, time, timeout)
    local ui = plugin:isOpen(path)
    local text = ui and ui.rolling and words(ui.document, at.position):sub(1, 400) or ""
    local ok, body, code = plugin:request("PUT", "/api/device/books/" .. id .. "/progress", JSON.encode({
        fraction = at.fraction,
        position = at.position and tostring(at.position) or nil,
        cfi = type(at.cfi) == "string" and at.cfi ~= "" and at.cfi or nil,
        text = text:gsub("[\192-\255][\128-\191]*$", ""),
        at = time,
        now = os.time(),
    }), timeout)
    if ok then
        plugin:table("sent")[tostring(id)] = M.marker(at)
        local answer = plugin:decode(body)
        if answer and type(answer.updated) == "string" then
            plugin:table("seen")[tostring(id)] = answer.updated
        end
        Log.book("progress", path, percent(at.fraction) .. " %")
    end
    return ok, body, code
end

local function book(plugin)
    local file = plugin.ui.document and plugin.ui.document.file
    return file, file and plugin:books()[file]
end

local function ready(plugin)
    return plugin:setting("auto") ~= false and os.time() >= paused and NetworkMgr:isConnected()
        and not plugin:isSyncing()
end

local function answered(ok, code)
    if not ok and not code then
        paused = os.time() + PAUSE
        return false
    end
    return true
end

local function push(plugin, file, id, at, time)
    if not M.unsent(plugin, id, at, time) then
        return true
    end
    local ok, _body, code = M.send(plugin, file, id, at, time, M.QUICK)
    if ok then
        Log.write("Sent the position, " .. percent(at.fraction) .. " %")
    end
    return answered(ok, code)
end

local function exact(ui, remote)
    local position = remote.position
    if ui.paging then
        return tonumber(position)
    end
    if type(position) ~= "string" or position:sub(1, 1) ~= "/" or not ui.rolling then
        return nil
    end
    local text = type(remote.text) == "string" and Notes.ink(remote.text) or ""
    local ok, found = true, true
    if ui.document.isXPointerInDocument then
        ok, found = pcall(ui.document.isXPointerInDocument, ui.document, position)
    end
    if found or not ok then
        local there = Notes.ink(words(ui.document, position))
        local shared = math.min(#there, #text)
        if there:sub(1, shared) == text:sub(1, shared) then
            return position
        end
    end
    local hit = #text >= 20
        and Notes.search(ui.document, remote.text, remote.fraction * ui.document:getPageCount())
    return hit and hit.start or nil
end

local function go(plugin, file, id, remote, spot)
    local ui = plugin:isOpen(file)
    if not ui then
        return
    end
    if ui.link then
        ui.link:addCurrentLocationToStack()
    end
    if spot and ui.paging then
        ui:handleEvent(Event:new("GotoPage", spot))
    elseif spot then
        ui:handleEvent(Event:new("GotoXPointer", spot, spot))
    else
        ui:handleEvent(Event:new("GotoPercent", remote.fraction * 100))
    end
    local at = M.position(plugin, file)
    if at then
        plugin:table("sent")[tostring(id)] = M.marker(at)
        local known = plugin:table("read")[tostring(id)]
        if known then
            known.place = place(at)
        end
        plugin:save()
    end
    Log.write("Went to the position from Shelfmark, " .. percent(remote.fraction) .. " %")
end

local function compare(plugin, file, id, before)
    if not plugin:isOpen(file) or not ready(plugin) or not push(plugin, file, id, before, before.time) then
        return
    end
    local ok, body, code = plugin:request("GET", "/api/device/books/" .. id .. "/progress", nil, M.QUICK)
    answered(ok, code)
    local remote = ok and code == 200 and plugin:decode(body)
    if not remote or type(remote.fraction) ~= "number" or type(remote.updated) ~= "string" then
        return
    end
    local seen = plugin:table("seen")
    if seen[tostring(id)] == remote.updated then
        return
    end
    seen[tostring(id)] = remote.updated
    plugin:save()
    local ui, at = plugin:isOpen(file), M.position(plugin, file)
    if not at or remote.position == tostring(at.position) then
        return
    end
    local spot = exact(ui, remote)
    local ahead = remote.fraction > at.fraction
    if spot and ui.rolling then
        if ui.document:isXPointerInCurrentPage(spot) then
            return
        end
        ahead = ui.document:compareXPointers(at.position, spot) == 1
    end
    local close = math.abs(remote.fraction - at.fraction) < 0.01
    if close and not (spot and ahead) then
        return
    end
    if ahead and place(at) == place(before) and plugin:setting("follow") ~= false then
        go(plugin, file, id, remote, spot)
        UIManager:show(Notification:new{
            text = close and _("Shelfmark: went on to where you read last")
                or T(_("Shelfmark: went from %1 % to %2 %"), percent(at.fraction), percent(remote.fraction)),
            timeout = 5,
        })
        return
    end
    UIManager:show(ConfirmBox:new{
        text = close and _("Shelfmark has this book a little further on. Go there?")
            or T(_("Shelfmark has this book at %1 %, here it is at %2 %. Go there?"),
                percent(remote.fraction), percent(at.fraction)),
        ok_text = _("Go there"),
        ok_callback = function()
            go(plugin, file, id, remote, spot)
        end,
    })
end

local function refresh(plugin, file, id)
    if plugin:isOpen(file) and ready(plugin) then
        local ok, _body, code = Notes.refresh(plugin, file, id, M.QUICK)
        answered(ok, code)
    end
end

local function snapshot(plugin, file, id)
    local at = M.position(plugin, file)
    if at then
        at.time = M.time(plugin, file, id, at)
    end
    return at
end

local function guarded(what, ...)
    local ok, err = pcall(...)
    if not ok then
        logger.warn("Shelfmark: could not " .. what .. " the position:", err)
    end
end

local function check(plugin, otherwise)
    round = round + 1
    waiting = true
    local mine = round
    local file, id = book(plugin)
    local before = id and snapshot(plugin, file, id)
    local function try(step)
        UIManager:scheduleIn(WAITS[step], function()
            if mine ~= round then
                return
            end
            if not NetworkMgr:isConnected() then
                if WAITS[step + 1] then
                    try(step + 1)
                else
                    waiting = false
                end
                return
            end
            waiting = false
            if before then
                guarded("compare", compare, plugin, file, id, before)
                guarded("compare", refresh, plugin, file, id)
            elseif otherwise and ready(plugin) then
                guarded("send", otherwise)
            end
        end)
    end
    try(1)
end

function M.opened(plugin)
    guarded("compare", check, plugin)
end

function M.connected(plugin)
    if plugin.ui.document and not waiting then
        guarded("compare", check, plugin)
    end
end

local function dim()
    if lit then
        lit = false
        NetworkMgr:turnOffWifi()
    end
end

local function deliver(plugin)
    local result = { held = {} }
    local ok = plugin:sendProgress(result, true)
    local file, id = book(plugin)
    if ok and id then
        Notes.push(plugin, file, id, true)
    end
    plugin:save()
    return ok and next(result.held) == nil
end

local function settle(plugin)
    if plugin:setting("auto") == false or not plugin:server() or not plugin:token() then
        return
    end
    waiting = true
    local mine, tries, from = round, 0, os.time()
    local function try()
        if mine ~= round then
            return
        end
        if NetworkMgr:isConnected() and not plugin:isSyncing() then
            tries = tries + 1
            local ran, sent = pcall(deliver, plugin)
            if ran and sent then
                Log.write("Sent the position before sleeping, after " .. os.time() - from .. " s")
                waiting = false
                return dim()
            elseif not ran then
                logger.warn("Shelfmark: could not send the position:", sent)
            end
        end
        if tries < TRIES and os.time() - from < BEFORE_SLEEP then
            UIManager:scheduleIn(1, try)
            return
        end
        Log.write("Could not send the position before sleeping: "
            .. (tries > 0 and "the server did not answer" or plugin:isSyncing() and "a sync was running" or "no Wi-Fi"))
        waiting = false
        dim()
    end
    local function start()
        if mine ~= round then
            return
        end
        if not plugin:owesProgress() then
            waiting = false
            return dim()
        end
        if not NetworkMgr:isConnected() and plugin:setting("sleep_wifi") ~= false then
            lit = lit or not NetworkMgr:isWifiOn()
            NetworkMgr:restoreWifiAsync()
        end
        try()
    end
    UIManager:scheduleIn(0.5, function()
        guarded("send", start)
    end)
end

function M.asleep(plugin)
    M.left(plugin)
    if Device:isKindle() then
        settle(plugin)
    end
end

function M.woke(plugin)
    if NetworkMgr.wifi_was_on and G_reader_settings:isTrue("auto_restore_wifi") then
        lit = false
    end
    dim()
    guarded("compare", check, plugin, function()
        plugin:sendProgress({ held = {} }, M.QUICK)
        plugin:save()
    end)
end

function M.left(plugin)
    round = round + 1
    waiting = false
    local file, id = book(plugin)
    if not id then
        return
    end
    guarded("send", function()
        local at = snapshot(plugin, file, id)
        if at and ready(plugin) then
            push(plugin, file, id, at, at.time)
        end
        if ready(plugin) then
            local ok, _body, code = Notes.push(plugin, file, id, M.QUICK)
            answered(ok, code)
        end
    end)
    plugin:save()
end

return M
