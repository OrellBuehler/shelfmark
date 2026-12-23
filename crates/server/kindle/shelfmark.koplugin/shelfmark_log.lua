local DataStorage = require("datastorage")
local JSON = require("json")
local UIManager = require("ui/uimanager")
local lfs = require("libs/libkoreader-lfs")
local real = require("logger")
local time = require("ui/time")
local util = require("util")

local KEEP = 64 * 1024
local KOREADER = 128 * 1024
local EXCERPT = 8 * 1024
local CRASHES = 5
local BOOKS = 200
local PROBLEMS = 10
local STARTED, CLOSED = "KOReader started", "KOReader closed"

local M = {}
local since = os.time()
local begun, closed = false, false
local run, step

local function journal()
    return DataStorage:getSettingsDir() .. "/shelfmark.log"
end

local function koreaderLog()
    return DataStorage:getDataDir() .. "/crash.log"
end

local function tail(path, most)
    local handle = io.open(path, "rb")
    if not handle then
        return nil
    end
    local size = handle:seek("end")
    handle:seek("set", math.max(0, size - most))
    local text = handle:read("*a") or ""
    handle:close()
    if size > most then
        text = text:gsub("^[^\n]*\n", "", 1)
    end
    return text
end

function M.write(text)
    local handle = io.open(journal(), "a")
    if handle then
        handle:write(os.date("%Y-%m-%d %H:%M:%S "), (text:gsub("%c+", " ")), "\n")
        handle:close()
    end
end

local function trim()
    local path = journal()
    if (lfs.attributes(path, "size") or 0) <= 2 * KEEP then
        return
    end
    local text = tail(path, KEEP)
    local handle = text and io.open(path .. ".new", "wb")
    if handle then
        local written = handle:write(text)
        if handle:close() and written then
            os.rename(path .. ".new", path)
        end
    end
end

local function epoch(at)
    local year, month, day, hour, min, sec = at:match("^(%d+)-(%d+)-(%d+) (%d+):(%d+):(%d+)$")
    return os.time({
        year = tonumber(year), month = tonumber(month), day = tonumber(day),
        hour = tonumber(hour), min = tonumber(min), sec = tonumber(sec),
    })
end

local function excerpt()
    local text = tail(koreaderLog(), KOREADER)
    if not text then
        return nil
    end
    local banner, begins, from = nil, 1, 1
    while true do
        local at, stop = text:find("%-*\n? *launching%.%.%.", from)
        if not at then
            break
        end
        banner, begins, from = at, from, stop + 1
    end
    if not banner then
        return nil
    end
    text = text:sub(math.max(begins, banner - EXCERPT), banner - 1)
    return text:find("%S") and text or nil
end

local function unfinished()
    local text = tail(journal(), KEEP)
    if not text then
        return nil
    end
    local started, last, said
    local running = false
    for line in text:gmatch("[^\n]+") do
        local at, entry = line:match("^(%d+%-%d+%-%d+ %d+:%d+:%d+) (.*)$")
        if at then
            if entry:sub(1, #STARTED) == STARTED then
                started, running = at, true
            elseif entry:sub(1, #CLOSED) == CLOSED then
                running = false
            end
            last, said = at, entry
        end
    end
    if running then
        return { at = epoch(last), started = started and epoch(started), step = said, log = excerpt() }
    end
end

function M.finish()
    if begun and not closed then
        closed = true
        M.write(CLOSED)
    end
end

function M.begin(shelfmark, version)
    if begun then
        return
    end
    begun = true
    local crash = unfinished()
    if crash then
        local crashes = shelfmark:table("crashes")
        table.insert(crashes, crash)
        while #crashes > CRASHES do
            table.remove(crashes, 1)
        end
        shelfmark:save()
        M.write("KOReader did not close properly last time")
    end
    trim()
    local ok, Version = pcall(require, "version")
    M.write(string.format("%s: %s, plugin %d", STARTED,
        ok and Version.getShortVersion and Version:getShortVersion() or "unknown version", version))
    local quit = UIManager.quit
    UIManager.quit = function(...)
        M.finish()
        return quit(...)
    end
end

local function name(path)
    return (tostring(path):match("[^/]*$"):gsub("%.[^.]*$", ""):gsub(" %(%d+%)$", ""))
end

local function seconds(ms)
    return string.format("%.1f s", ms / 1000)
end

local function elapsed(from)
    return math.floor(time.to_ms(time.now() - from) + 0.5)
end

function M.opening(ui)
    local file = ui.document and ui.document.file
    M.write(file and "Opening " .. name(file) or "Opening the file browser")
    local from = time.now()
    UIManager:tickAfterNext(function()
        M.write((file and "Book" or "File browser") .. " ready after " .. seconds(elapsed(from)))
    end)
end

function M.problem(...)
    local parts = { ... }
    for i = 1, select("#", ...) do
        parts[i] = tostring(parts[i])
    end
    local text = table.concat(parts, " "):gsub("^Shelfmark: ", ""):gsub("%c+", " ")
    if step and #step.problems < PROBLEMS then
        table.insert(step.problems, util.fixUtf8(text:sub(1, 300), ""))
    end
    M.write("Problem: " .. text)
end

M.logger = setmetatable({
    warn = function(...)
        real.warn(...)
        M.problem(...)
    end,
    err = function(...)
        real.err(...)
        M.problem(...)
    end,
}, { __index = real })

function M.open(manual)
    run, step = { from = time.now(), steps = {}, books = {} }, nil
    M.write("Sync started " .. (manual and "by hand" or "by itself"))
end

local function leave()
    if not step then
        return
    end
    step.ms = elapsed(step.from)
    step.from = nil
    if step.ms >= 1000 then
        M.write(string.format("Sync: %s took %s", step.name, seconds(step.ms)))
    end
    step = nil
end

function M.step(what)
    leave()
    if run then
        step = { name = what, from = time.now(), requests = 0, sent = 0, received = 0, problems = {} }
        table.insert(run.steps, step)
        M.write("Sync: " .. what)
    end
end

function M.count(sent, received)
    if step then
        step.requests = step.requests + 1
        step.sent = step.sent + sent
        step.received = step.received + received
    end
end

function M.book(what, path, note)
    if not run then
        return
    end
    local title = util.fixUtf8(name(path), "?")
    if #run.books < BOOKS then
        table.insert(run.books, { what = what, title = title, note = note })
    end
    M.write(string.format("Sync: %s: %s%s", what, title, note and " (" .. note .. ")" or ""))
end

function M.close(text)
    leave()
    if not run then
        return nil
    end
    local detail = { ms = elapsed(run.from), steps = run.steps, books = run.books }
    run = nil
    M.write(string.format("Sync ended after %s: %s", seconds(detail.ms), text))
    return detail
end

local function kilobytes(path, key)
    local handle = io.open(path, "r")
    if not handle then
        return nil
    end
    local text = handle:read("*a") or ""
    handle:close()
    local found = tonumber(text:match(key .. ":%s*(%d+) kB"))
    return found and found * 1024
end

function M.facts()
    local firmware
    local handle = io.open("/etc/prettyversion.txt", "r")
    if handle then
        firmware = (handle:read("*l") or ""):match("[%d.]+%d")
        handle:close()
    end
    local revision = require("device").firmware_rev
    return {
        firmware = firmware or (type(revision) == "string" and revision ~= "none" and revision) or nil,
        memory = kilobytes("/proc/meminfo", "MemTotal"),
        available = kilobytes("/proc/meminfo", "MemAvailable"),
        used = kilobytes("/proc/self/status", "VmRSS"),
        started = since,
    }
end

function M.shown(shelfmark)
    return shelfmark:setting("log") ~= false
end

local function hide(text, secret, with)
    if type(secret) ~= "string" or #secret < 4 then
        return text
    end
    return (text:gsub(secret:gsub("%p", "%%%0"), with))
end

local function scrub(shelfmark, text)
    if not text then
        return nil
    end
    local server = shelfmark:server()
    text = hide(text, shelfmark:token(), "<token>")
    text = hide(text, server, "<server>")
    text = hide(text, server and server:match("^%a+://([^/]+)"), "<server>")
    text = text:gsub("Bearer%s+%S+", "Bearer <token>")
    return (text:gsub("[\128-\255]+", function(bytes)
        return util.fixUtf8(bytes, "?")
    end))
end

local function forget(shelfmark)
    if not shelfmark:setting("log_sent") then
        return
    end
    local ok, _body, code = shelfmark:request("DELETE", "/api/device/log", nil, true)
    if ok or code == 404 or code == 405 then
        shelfmark:remember("log_sent", nil)
        shelfmark:save()
    end
end

function M.send(shelfmark)
    if not M.shown(shelfmark) then
        forget(shelfmark)
        return
    end
    local attr = lfs.attributes(koreaderLog())
    local stamp = attr and attr.modification .. " " .. attr.size or "none"
    local crashes = shelfmark:setting("crashes")
    local body = { plugin = scrub(shelfmark, tail(journal(), KEEP)) }
    if stamp ~= shelfmark:setting("log_sent") then
        body.koreader = scrub(shelfmark, tail(koreaderLog(), KOREADER))
    end
    if type(crashes) == "table" and #crashes > 0 then
        body.crashes = {}
        for i, crash in ipairs(crashes) do
            body.crashes[i] = {
                at = crash.at,
                started = crash.started,
                step = scrub(shelfmark, crash.step),
                log = scrub(shelfmark, crash.log),
            }
        end
    end
    local ok, _answer, code = shelfmark:request("POST", "/api/device/log", JSON.encode(body), true)
    if ok then
        shelfmark:remember("log_sent", stamp)
    end
    if ok or code == 400 or code == 413 or code == 422 then
        shelfmark:remember("crashes", nil)
        shelfmark:save()
    end
end

return M
