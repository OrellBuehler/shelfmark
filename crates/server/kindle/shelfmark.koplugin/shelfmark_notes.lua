local DataStorage = require("datastorage")
local DocSettings = require("docsettings")
local Event = require("ui/event")
local JSON = require("json")
local Log = require("shelfmark_log")
local LuaSettings = require("luasettings")
local UIManager = require("ui/uimanager")
local bit = require("bit")
local lfs = require("libs/libkoreader-lfs")
local util = require("util")

local logger = Log.logger

local TEXT_CHARS = 20000
local BATCH, BATCH_BYTES = 200, 512 * 1024
local DELETIONS = 1000
local ROUNDS = 100
local SEARCHES = 5
local DISTINCT, EDGE = 20, 12
local COLORS = { yellow = "yellow", green = "green", blue = "blue", pink = "red", purple = "purple" }
local SHOWN = { green = "green", olive = "green", blue = "blue", cyan = "blue", red = "pink", orange = "pink", purple = "purple" }
local BLANKS = {
    "%s+", "\194\160", "\194\173", "\226\128[\128-\143\168\169\175]", "\226\129[\159\160]", "\227\128\128", "\239\187\191",
}

local M = {}
local store
local waiting, applying = false, false

local function books()
    store = store or LuaSettings:open(DataStorage:getSettingsDir() .. "/shelfmark_notes.lua")
    local found = store:readSetting("books")
    if type(found) ~= "table" then
        found = {}
        store:saveSetting("books", found)
    end
    return found
end

local function book(id)
    local all, key = books(), tostring(id)
    local found = all[key]
    if type(found) ~= "table" or type(found.known) ~= "table" or type(found.changes) ~= "table" then
        found = { cursor = 0, known = {}, changes = {} }
        all[key] = found
    end
    return found
end

local function save()
    if store then
        store:flush()
    end
end

function M.forget(id)
    books()[tostring(id)] = nil
    save()
end

function M.ink(text)
    for _, blank in ipairs(BLANKS) do
        text = text:gsub(blank, "")
    end
    return text
end

function M.search(document, text, page)
    local ok, hits = pcall(document.findAllText, document, text, false, 0, 20, false)
    local best, distance
    for _, hit in ipairs(ok and type(hits) == "table" and hits or {}) do
        local away = math.abs(document:getPageFromXPointer(hit.start) - page)
        if not best or away < distance then
            best, distance = hit, away
        end
    end
    return best
end

local function epoch(datetime)
    if type(datetime) ~= "string" then
        return nil
    end
    local year, month, day, hour, min, sec = datetime:match("^(%d+)-(%d+)-(%d+) (%d+):(%d+):(%d+)")
    if not year then
        return nil
    end
    return os.time({
        year = tonumber(year),
        month = tonumber(month),
        day = tonumber(day),
        hour = tonumber(hour),
        min = tonumber(min),
        sec = tonumber(sec),
    })
end

local function datetime(at)
    return os.date("%Y-%m-%d %H:%M:%S", at)
end

local function hash(text)
    local found = 0xcbf29ce484222325ULL
    for i = 1, #text do
        found = bit.bxor(found, text:byte(i)) * 0x100000001b3ULL
    end
    return bit.tohex(found, 16)
end

local function clean(text)
    if type(text) ~= "string" then
        return nil
    end
    text = util.fixUtf8(text:sub(1, TEXT_CHARS * 4), "?"):gsub("[%z\1-\8\11-\31\127]", "")
    local count = 0
    for at in text:gmatch("()[^\128-\191]") do
        count = count + 1
        if count > TEXT_CHARS then
            return text:sub(1, at - 1)
        end
    end
    return text
end

local function position(a)
    return type(a.pos0) == "string" and a.pos0 or tostring(a.page)
end

local function isNote(a)
    return a.pos0 ~= nil and type(a.datetime) == "string"
end

local function name(a)
    return a.shelfmark or "ko-" .. a.datetime:gsub("%D", "") .. "-" .. hash(position(a))
end

local function stamp(a)
    return type(a.datetime_updated) == "string" and a.datetime_updated or a.datetime
end

local function state(a)
    local parts = { a.text or "", a.note or "", a.color or "", type(a.pos1) == "string" and a.pos1 or "" }
    return stamp(a) .. " " .. hash(table.concat(parts, "\0"))
end

local function own(id)
    return (id:gsub("^ko%d+%-", "ko-"))
end

local function read(plugin, path)
    local ui = plugin:isOpen(path)
    if ui then
        local kept = ui.doc_settings:readSetting("shelfmark")
        return ui.annotation and ui.annotation.annotations, type(kept) == "table" and kept.gone, os.time()
    end
    if not DocSettings:hasSidecarFile(path) then
        return nil
    end
    local doc = DocSettings:open(path)
    local kept = doc:readSetting("shelfmark")
    local file = DocSettings:findSidecarFile(path)
    return doc:readSetting("annotations"), type(kept) == "table" and kept.gone,
        file and lfs.attributes(file, "modification") or os.time()
end

local function encode(a, id, before, moment)
    local created = epoch(a.datetime)
    local text = created and clean(a.text)
    if not text or text == "" then
        return nil
    end
    local updated = epoch(stamp(a)) or created
    if before and before:sub(1, #stamp(a)) == stamp(a) then
        updated = moment
    end
    return JSON.encode({
        id = a.shelfmark and id or nil,
        datetime = a.datetime,
        created = created,
        updated = updated,
        position = position(a),
        ["end"] = type(a.pos1) == "string" and a.pos1 or nil,
        cfi = type(a.epubcfi) == "string" and a.epubcfi or nil,
        text = text,
        note = clean(a.note),
        chapter = clean(a.chapter),
        color = type(a.color) == "string" and a.color or nil,
    })
end

function M.push(plugin, path, id, timeout)
    local list, gone, moment = read(plugin, path)
    if type(list) ~= "table" then
        return true
    end
    local known = book(id).known
    local deleted, forgotten, told = {}, {}, {}
    for key, at in pairs(type(gone) == "table" and gone or {}) do
        if known[key] and #deleted < DELETIONS then
            table.insert(deleted, JSON.encode({ id = key, at = at }))
            table.insert(forgotten, key)
        end
    end
    local bodies, parts, size, count = {}, {}, 0, 0
    local function close()
        table.insert(bodies, '{"now":' .. os.time() .. ',"deleted":[' .. table.concat(deleted, ",")
            .. '],"annotations":[' .. table.concat(parts, ",") .. "]}")
        deleted, parts, size = {}, {}, 0
    end
    for _, a in ipairs(list) do
        if isNote(a) then
            local key, now = name(a), state(a)
            if known[key] ~= now then
                told[key] = now
                local encoded = encode(a, key, known[key], moment)
                if encoded then
                    if #parts == BATCH or size + #encoded > BATCH_BYTES then
                        close()
                    end
                    table.insert(parts, encoded)
                    size = size + #encoded + 1
                    count = count + 1
                end
            end
        end
    end
    if #parts > 0 or #deleted > 0 then
        close()
    end
    for _, body in ipairs(bodies) do
        local ok, err, code = plugin:request("POST", "/api/device/books/" .. id .. "/annotations", body, timeout)
        if not ok and code ~= 404 then
            return false, err, code
        end
    end
    for _, key in ipairs(forgotten) do
        known[key] = nil
    end
    for key, now in pairs(told) do
        known[key] = now
    end
    if next(told) or #forgotten > 0 then
        save()
    end
    if count > 0 or #forgotten > 0 then
        Log.book("highlights", path, tostring(count + #forgotten))
    end
    return true
end

local function keep(note)
    local entry = book(note.book)
    entry.changes[note.id] = nil
    local known = entry.known[note.id] or entry.known[own(note.id)]
    if known and not note.deleted and note.updated == epoch(known) then
        return
    end
    entry.changes[note.id] = note
end

function M.pull(plugin, ids, timeout)
    if #ids == 0 then
        return true
    end
    local changed = false
    for _ = 1, ROUNDS do
        local cursors = {}
        for _, id in ipairs(ids) do
            cursors[tostring(id)] = book(id).cursor
        end
        local body = JSON.encode({ now = os.time(), books = cursors })
        local ok, answer, code = plugin:request("POST", "/api/device/notes", body, timeout)
        if not ok then
            return false, answer, code
        end
        answer = plugin:decode(answer)
        if not answer or type(answer.cursor) ~= "number" or type(answer.notes) ~= "table" then
            return true
        end
        for _, note in ipairs(answer.notes) do
            if type(note.id) == "string" and type(note.updated) == "number" and type(note.book) == "number" then
                keep(note)
            end
        end
        for _, id in ipairs(ids) do
            changed = changed or book(id).cursor ~= answer.cursor
            book(id).cursor = answer.cursor
        end
        if answer.more ~= true then
            break
        end
    end
    if changed then
        save()
    end
    return true
end

local function locate(ui, note, wanted, seen)
    local document = ui.document
    if not ui.rolling or wanted == "" then
        return nil
    end
    local ok, page = false, nil
    if type(note.pos0) == "string" then
        ok, page = pcall(document.getPageFromXPointer, document, note.pos0)
        if type(note.pos1) == "string" then
            local readable, text = pcall(document.getTextFromXPointers, document, note.pos0, note.pos1)
            text = readable and type(text) == "string" and M.ink(text) or ""
            if text:sub(1, EDGE) == wanted:sub(1, EDGE) and text:sub(-EDGE) == wanted:sub(-EDGE) then
                return note.pos0, note.pos1
            end
        end
    end
    if #wanted < DISTINCT then
        return nil
    end
    seen.searches = seen.searches - 1
    if seen.searches < 0 then
        return nil, nil, true
    end
    local hit = M.search(document, note.text, ok and page or 0)
    if hit then
        return hit.start, hit["end"]
    end
end

local function modified(ui, a, changes)
    changes[1] = a
    ui:handleEvent(Event:new("AnnotationsModified", changes))
end

local function remove(ui, a)
    for index, other in ipairs(ui.annotation.annotations) do
        if other == a then
            ui.highlight:deleteHighlight(index)
            return
        end
    end
end

local function add(ui, note, from, to)
    local highlight = ui.view.highlight
    local a = {
        page = from,
        pos0 = from,
        pos1 = to,
        text = note.text,
        note = type(note.note) == "string" and note.note or nil,
        datetime = datetime(note.created),
        datetime_updated = note.updated > note.created and datetime(note.updated) or nil,
        drawer = highlight.saved_drawer or "lighten",
        color = COLORS[note.color] or highlight.saved_color,
        chapter = ui.toc:getTocTitleByPage(from),
        shelfmark = note.id,
    }
    local index = ui.annotation:addItem(a)
    modified(ui, a, {
        nb_highlights_added = not a.note and 1 or nil,
        nb_notes_added = a.note and 1 or nil,
        index_modified = index,
    })
    return a
end

local function change(ui, a, note)
    local text = type(note.note) == "string" and note.note or nil
    local counts = {}
    if (a.note == nil) ~= (text == nil) then
        counts.nb_highlights_added = text and -1 or 1
        counts.nb_notes_added = text and 1 or -1
    end
    if (SHOWN[a.color] or "yellow") ~= note.color and COLORS[note.color] then
        ui.highlight:writePdfAnnotation("delete", a)
        a.color = COLORS[note.color]
        ui.highlight:writePdfAnnotation("save", a)
    end
    a.note = text
    ui.highlight:writePdfAnnotation("content", a, text or "")
    modified(ui, a, counts)
    a.datetime_updated = datetime(note.updated)
end

local function there(ui, known, from, to)
    for _, a in ipairs(known or {}) do
        if type(a.pos0) == "string" and type(a.pos1) == "string"
                and ui.document:compareXPointers(a.pos0, from) == 0
                and ui.document:compareXPointers(a.pos1, to) == 0 then
            return true
        end
    end
    return false
end

local function survey(ui)
    local names, texts = {}, {}
    for _, a in ipairs(ui.annotation.annotations) do
        if isNote(a) then
            local text = M.ink(a.text or "")
            names[name(a)] = a
            texts[text] = texts[text] or {}
            table.insert(texts[text], a)
        end
    end
    return { names = names, texts = texts, searches = SEARCHES }
end

local function settle(ui, known, note, seen)
    local key = seen.names[note.id] and note.id or own(note.id)
    local a = seen.names[key]
    if a and known[key] ~= state(a) and (epoch(stamp(a)) or 0) >= note.updated then
        return false
    end
    if note.deleted then
        if a then
            remove(ui, a)
            known[key] = nil
        end
        return a ~= nil
    end
    if type(note.text) ~= "string" or type(note.created) ~= "number" then
        return false
    end
    local text = M.ink(note.text)
    local from, to, later
    if not a or M.ink(a.text or "") ~= text then
        from, to, later = locate(ui, note, text, seen)
    end
    if later then
        return false, true
    end
    if a and not from then
        change(ui, a, note)
        known[key] = state(a)
        return true
    end
    if a then
        remove(ui, a)
        known[key] = nil
    elseif not from or there(ui, seen.texts[text], from, to) then
        return false
    end
    known[note.id] = state(add(ui, note, from, to))
    return true
end

local function opened(plugin)
    local ui = plugin.ui
    local file = ui.document and ui.document.file
    local id = file and plugin:books()[file]
    if id and ui.annotation and ui.annotation.annotations then
        return id, ui
    end
end

local function free(ui)
    for widget in UIManager:topdown_widgets_iter() do
        if not widget.invisible and not widget.toast then
            return widget == ui and not ui.highlight.hold_pos and not ui.highlight.select_mode
        end
    end
    return false
end

local function apply(plugin)
    local id, ui = opened(plugin)
    local entry = id and book(id)
    if not entry or not next(entry.changes) then
        waiting = false
        return
    end
    waiting = not free(ui)
    if waiting then
        return
    end
    local seen, left, count = survey(ui), {}, 0
    local kept = ui.doc_settings:readSetting("shelfmark")
    for key, note in pairs(entry.changes) do
        local ran, done, later = pcall(settle, ui, entry.known, note, seen)
        if not ran then
            logger.warn("Shelfmark: could not change a highlight:", done)
        elseif later then
            left[key] = note
        elseif done then
            count = count + 1
        end
        if type(kept) == "table" and type(kept.gone) == "table" and entry.known[key] then
            kept.gone[key] = nil
        end
    end
    entry.changes = left
    save()
    if count > 0 then
        Log.write("Highlights changed elsewhere: " .. count)
        UIManager:setDirty(ui.dialog, "ui")
    end
end

function M.apply(plugin)
    applying = true
    local ok, err = pcall(apply, plugin)
    applying = false
    if not ok then
        logger.warn("Shelfmark: could not change the highlights:", err)
    end
end

function M.opened(plugin)
    local id, ui = opened(plugin)
    if not id then
        return
    end
    local entry, here = book(id), {}
    for _, a in ipairs(ui.annotation.annotations) do
        if isNote(a) then
            here[name(a)] = true
        end
    end
    local kept = ui.doc_settings:readSetting("shelfmark")
    local gone = type(kept) == "table" and type(kept.gone) == "table" and kept.gone or {}
    for key in pairs(gone) do
        if not entry.known[key] then
            gone[key] = nil
        end
    end
    for key in pairs(entry.known) do
        if not here[key] and not gone[key] then
            entry.known[key] = nil
            entry.cursor = 0
        end
    end
    ui.doc_settings:saveSetting("shelfmark", { gone = gone })
    UIManager:nextTick(function()
        if plugin.ui.document then
            M.apply(plugin)
        end
    end)
end

function M.turned(plugin)
    if waiting then
        waiting = false
        UIManager:nextTick(function()
            if plugin.ui.document then
                M.apply(plugin)
            end
        end)
    end
end

function M.modified(plugin, items)
    local a, before = items[1], items[2]
    local id, ui = opened(plugin)
    if applying or not id or not a or not isNote(a) then
        return
    end
    if items.index_modified and items.index_modified < 0 then
        local kept = ui.doc_settings:readSetting("shelfmark")
        if type(kept) == "table" and type(kept.gone) == "table" then
            kept.gone[name(a)] = os.time()
        end
    elseif before and not a.shelfmark and isNote(before) and name(before) ~= name(a) then
        a.shelfmark = name(before)
    end
end

function M.refresh(plugin, path, id, timeout)
    local ok, err, code = M.push(plugin, path, id, timeout)
    if ok then
        ok, err, code = M.pull(plugin, { id }, timeout)
    end
    M.apply(plugin)
    return ok, err, code
end

function M.send(plugin, result)
    plugin:remember("marks", nil)
    plugin:remember("checked_marks", nil)
    local checked = plugin:table("checked_notes")
    for path, id in pairs(plugin:books()) do
        local before = plugin:stamp(path)
        if not before or checked[tostring(id)] ~= before then
            local ok, err, code = M.push(plugin, path, id)
            if not ok and (not code or code == 401) then
                return false, err
            end
            if not ok then
                result.held[id] = true
            end
            checked[tostring(id)] = ok and before or nil
        end
    end
    return true
end

function M.receive(plugin, result)
    local ids = {}
    for _, id in pairs(plugin:books()) do
        if not result.held[id] then
            table.insert(ids, id)
        end
    end
    local ok, err, code = M.pull(plugin, ids)
    if not ok and (not code or code == 401) then
        return false, err
    end
    return true
end

return M
