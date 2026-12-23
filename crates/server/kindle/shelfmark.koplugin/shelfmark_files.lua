local DataStorage = require("datastorage")
local JSON = require("json")
local LuaSettings = require("luasettings")
local ReadHistory = require("readhistory")
local ffiUtil = require("ffi/util")
local filemanagerutil = require("apps/filemanager/filemanagerutil")
local lfs = require("libs/libkoreader-lfs")
local Log = require("shelfmark_log")
local logger = Log.logger
local util = require("util")

local MAX_FILES = 5000
local MAX_DEPTH = 12
local MAX_BODY = 4000000
local MAX_PATH = 1000
local MAX_TEXT = 500
local EXTENSIONS = {
    epub = true, pdf = true, mobi = true, azw = true, azw3 = true, prc = true,
    kfx = true, fb2 = true, cbz = true, cbr = true, djvu = true,
}
local SKIPPED = { koreader = true, extensions = true, system = true, mrpackages = true, fonts = true }

local Files = {}
local store
local dirty = false

function Files.clean(path)
    return (path:gsub("/+", "/"):gsub("(.)/$", "%1"))
end

local function kind(path)
    return (lfs.symlinkattributes or lfs.attributes)(path, "mode")
end

function Files.readable(name)
    return EXTENSIONS[util.getFileNameSuffix(name):lower()] == true
end

function Files.sendable(path)
    if path == "" or #path > MAX_PATH or path:sub(1, 1) == "/" or path:find("%c") then
        return false
    end
    if ("/" .. path .. "/"):find("/../", 1, true) then
        return false
    end
    return not path:find("[\128-\255]") or util.fixUtf8(path, "?") == path
end

function Files.scan(home)
    local found, more = {}, false
    local function walk(dir, prefix, depth)
        local ok, iter, state = pcall(lfs.dir, dir)
        if not ok then
            logger.warn("Shelfmark: could not read", dir)
            return false
        end
        local names = {}
        for name in iter, state do
            if name:sub(1, 1) ~= "." then
                table.insert(names, name)
            end
        end
        table.sort(names)
        local below = {}
        for _i, name in ipairs(names) do
            local path = dir .. "/" .. name
            local mode = kind(path)
            if mode == "file" and Files.readable(name) and Files.sendable(prefix .. name) then
                if #found >= MAX_FILES then
                    more = true
                    return true
                end
                local attr = lfs.attributes(path)
                if attr then
                    table.insert(found, { path = prefix .. name, abs = path, size = attr.size, modified = attr.modification })
                end
            elseif mode == "directory" and depth < MAX_DEPTH and not name:lower():match("%.sdr$")
                and not (depth == 0 and SKIPPED[name:lower()]) then
                table.insert(below, name)
            end
        end
        for _i, name in ipairs(below) do
            if more then
                break
            end
            walk(dir .. "/" .. name, prefix .. name .. "/", depth + 1)
        end
        return true
    end
    if not walk(home, "", 0) then
        return nil
    end
    return found, more
end

local function cache()
    if not store then
        store = LuaSettings:open(DataStorage:getSettingsDir() .. "/shelfmark_cache.lua")
    end
    local found = store:readSetting("files")
    if type(found) ~= "table" then
        found = {}
        store:saveSetting("files", found)
    end
    return found
end

function Files.save()
    if store and dirty then
        store:flush()
        dirty = false
    end
end

function Files.drop(path)
    local found = cache()
    path = Files.clean(path)
    if found[path] then
        found[path] = nil
        dirty = true
    end
end

function Files.rename(from, to)
    local found = cache()
    from, to = Files.clean(from), Files.clean(to)
    if found[from] then
        found[to] = found[from]
        found[from] = nil
        dirty = true
    end
end

function Files.forget()
    local found = cache()
    for path in pairs(found) do
        if lfs.attributes(path, "mode") ~= "file" then
            found[path] = nil
            dirty = true
        end
    end
end

local function text(value, lines)
    if type(value) ~= "string" then
        return nil
    end
    value = util.fixUtf8(value, "?"):gsub("%c", function(c)
        return lines and c == "\n" and c or " "
    end)
    if #value > MAX_TEXT then
        value = util.fixUtf8(value:sub(1, MAX_TEXT), "")
    end
    if value:find("%S") then
        return value
    end
    return nil
end

local function inspect(plugin, path)
    local bookinfo = plugin.ui and plugin.ui.bookinfo
    if not bookinfo then
        return nil
    end
    local ok, props = pcall(bookinfo.getDocProps, bookinfo, path, nil, true)
    if ok and type(props) == "table" then
        return text(props.title), text(props.authors, true)
    end
    return nil
end

local function describe(plugin, home, entries)
    local old = cache()
    local fresh = {}
    local changed = false
    local root = ffiUtil.realpath(home) or home
    local read = {}
    for _i, item in ipairs(ReadHistory.hist) do
        read[item.file] = true
    end
    for _i, entry in ipairs(entries) do
        local key = Files.clean(entry.abs)
        local known = old[key]
        local opened = read[Files.clean(root .. "/" .. entry.path)]
        if not known or known.size ~= entry.size or known.modified ~= entry.modified
            or (opened and not known.title and not known.opened) then
            local title, authors = inspect(plugin, entry.abs)
            if not title and plugin:isOpen(entry.abs) then
                opened = nil
            end
            known = { size = entry.size, modified = entry.modified, title = title, authors = authors, opened = opened }
            changed = true
        end
        fresh[key] = known
        entry.title, entry.authors = known.title, known.authors
    end
    for path in pairs(old) do
        if not fresh[path] then
            changed = true
            break
        end
    end
    if changed then
        store:saveSetting("files", fresh)
        dirty = true
        Files.save()
    end
end

local function identify(plugin, home, entries)
    local root = ffiUtil.realpath(home) or home
    local books, matched = plugin:books(), plugin:table("matched")
    local index = {}
    for path in pairs(books) do
        index[ffiUtil.realpath(path) or Files.clean(path)] = path
    end
    for _i, entry in ipairs(entries) do
        entry.key = index[Files.clean(root .. "/" .. entry.path)] or entry.abs
        entry.book = books[entry.key]
        entry.matched = entry.book ~= nil and matched[entry.key] == true
    end
end

function Files.body(entries, more)
    local parts, sent = {}, {}
    local size = 0
    for _i, entry in ipairs(entries) do
        local one = JSON.encode({
            path = entry.path,
            size = entry.size,
            modified = entry.modified,
            title = entry.title,
            authors = entry.authors,
            book = entry.book,
            matched = entry.matched == true,
        })
        size = size + #one + 1
        if size > MAX_BODY then
            more = true
            break
        end
        table.insert(parts, one)
        sent[entry.path] = entry
    end
    return '{"files":[' .. table.concat(parts, ",") .. '],"more":' .. tostring(more and true or false) .. "}", sent
end

local function link(plugin, result, sent, list)
    local books, matched = plugin:books(), plugin:table("matched")
    for _i, item in ipairs(list) do
        local entry = type(item) == "table" and sent[item.path]
        local id = entry and tonumber(item.book)
        if id and id > 0 and not entry.book and lfs.attributes(entry.key, "mode") == "file" then
            local taken = false
            for _path, known in pairs(books) do
                if known == id then
                    taken = true
                    break
                end
            end
            if not taken then
                books[entry.key] = id
                matched[entry.key] = true
                entry.book = id
                result.linked = result.linked or {}
                result.linked[entry.key] = true
                plugin:unsent(id)
                Log.book("linked", entry.key)
                plugin:holdBack(entry.key, id)
            end
        end
    end
end

local function unlink(plugin, sent, list)
    local books, matched = plugin:books(), plugin:table("matched")
    for _i, path in ipairs(list) do
        local entry = sent[path]
        if entry and entry.matched and matched[entry.key] then
            local id = books[entry.key]
            books[entry.key] = nil
            matched[entry.key] = nil
            if id then
                plugin:unsent(id)
            end
        end
    end
end

function Files.removable(plugin, home, entry)
    if not Files.readable(entry.path) or not Files.sendable(entry.path) then
        return false
    end
    local path = home .. "/" .. entry.path
    if kind(path) ~= "file" then
        return false
    end
    local root, real = ffiUtil.realpath(home), ffiUtil.realpath(path)
    if not root or not real then
        return false
    end
    root = root:gsub("/+$", "") .. "/"
    if real:sub(1, #root) ~= root then
        return false
    end
    local attr = lfs.attributes(path)
    if not attr or attr.size ~= entry.size or attr.modification ~= entry.modified then
        return false
    end
    return not plugin:isOpen(path)
end

function Files.remove(plugin, result)
    local asked = result.asked
    result.asked = nil
    if not asked then
        return
    end
    for _i, path in ipairs(asked.list) do
        local entry = asked.sent[path]
        if entry and Files.removable(plugin, asked.home, entry) then
            local id = plugin:books()[entry.key]
            if not (id and result.held and result.held[id]) and plugin:delete(entry.key, id) then
                result.removed = result.removed + 1
                plugin:save()
            end
            asked.sent[path] = nil
        end
    end
    Files.save()
end

function Files.sync(plugin, result)
    local home = Files.clean(filemanagerutil.getHomeFolder())
    local entries, more = Files.scan(home)
    if not entries then
        return true
    end
    describe(plugin, home, entries)
    identify(plugin, home, entries)
    local body, sent = Files.body(entries, more)
    local ok, answer, code = plugin:request("POST", "/api/device/files", body)
    if not ok then
        if code == 401 then
            return false, answer
        end
        return true
    end
    plugin:remember("listed", true)
    answer = plugin:decode(answer)
    if not answer then
        return true
    end
    if type(answer.links) == "table" then
        link(plugin, result, sent, answer.links)
    end
    if type(answer.unlink) == "table" then
        unlink(plugin, sent, answer.unlink)
    end
    plugin:save()
    if type(answer.remove) == "table" then
        result.asked = { home = home, sent = sent, list = answer.remove }
    end
    Files.save()
    return true
end

return Files
