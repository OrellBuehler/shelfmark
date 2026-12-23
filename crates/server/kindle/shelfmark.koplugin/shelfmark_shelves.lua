local DocSettings = require("docsettings")
local FileManager = require("apps/filemanager/filemanager")
local Files = require("shelfmark_files")
local JSON = require("json")
local ffiUtil = require("ffi/util")
local lfs = require("libs/libkoreader-lfs")
local Log = require("shelfmark_log")
local logger = Log.logger
local util = require("util")

local NAME_BYTES = 80
local COLLECTION_BYTES = 200

local Shelves = {}

function Shelves.safe(name)
    name = type(name) == "string" and util.fixUtf8(name, "_") or ""
    local function trim(s)
        return (s:gsub("^[%. ]+", ""):gsub("[%. ]+$", ""))
    end
    name = trim((name:gsub('[%c/\\:%*%?"<>|]', "_")))
    if #name > NAME_BYTES then
        local cut = NAME_BYTES
        while cut > 0 do
            local byte = name:byte(cut + 1)
            if byte < 128 or byte >= 192 then
                break
            end
            cut = cut - 1
        end
        name = trim(name:sub(1, cut))
    end
    if name == "" then
        return "Unknown"
    end
    return (name:gsub("%.[sS][dD][rR]$", "_sdr"))
end

function Shelves.parts(layout, info)
    local parts = {}
    if layout == "author" or layout == "author_series" then
        table.insert(parts, Shelves.safe(info.author))
    end
    if (layout == "series" or layout == "author_series") and info.series then
        table.insert(parts, Shelves.safe(info.series))
    end
    return parts
end

local function word(value)
    if type(value) ~= "string" then
        return nil
    end
    value = util.trim(value)
    if value == "" then
        return nil
    end
    return value
end

function Shelves.meta(plugin, ids)
    local found = {}
    for from = 1, #ids, 5000 do
        local chunk = {}
        for i = from, math.min(from + 4999, #ids) do
            table.insert(chunk, ids[i])
        end
        local ok, body = plugin:request("POST", "/api/device/books/meta", JSON.encode({ books = chunk }))
        local answer = ok and plugin:decode(body)
        if not answer or type(answer.books) ~= "table" then
            return nil
        end
        for _i, book in ipairs(answer.books) do
            local id = tonumber(book.id)
            if id then
                local tags = {}
                if type(book.tags) == "table" then
                    for _j, tag in ipairs(book.tags) do
                        tag = word(tag)
                        if tag then
                            table.insert(tags, tag)
                        end
                    end
                end
                found[id] = {
                    title = word(book.title),
                    author = word(book.author),
                    series = word(book.series),
                    index = tonumber(book.index),
                    tags = tags,
                }
            end
        end
    end
    return found
end

local function existing(known, parent, name)
    local names = known[parent]
    if not names then
        names = { exact = {}, lower = {} }
        local ok, iter, state = pcall(lfs.dir, parent)
        if ok then
            for entry in iter, state do
                names.exact[entry] = true
                names.lower[entry:lower()] = entry
            end
        end
        known[parent] = names
    end
    if names.exact[name] then
        return name
    end
    local found = names.lower[name:lower()]
    if found and lfs.attributes(parent .. "/" .. found, "mode") == "directory" then
        return found
    end
    names.exact[name] = true
    names.lower[name:lower()] = name
    return name
end

local function folder(dir, layout, info, known)
    if layout ~= "none" then
        for _i, part in ipairs(Shelves.parts(layout, info)) do
            dir = dir .. "/" .. existing(known, dir, part)
        end
    end
    return dir
end

function Shelves.place(plugin, id)
    local dir = Files.clean(plugin:dir())
    local layout = plugin:setting("folders")
    if layout ~= "author" and layout ~= "series" and layout ~= "author_series" then
        return dir
    end
    local meta = Shelves.meta(plugin, { id })
    local info = meta and meta[id]
    if not info then
        return dir
    end
    plugin:remember("layout", true)
    return folder(dir, layout, info, {})
end

local function bound(path)
    local root = DocSettings.getSidecarStorage("hash")
    local function keep(file)
        if file and file:sub(1, #root) ~= root then
            return file
        end
        return nil
    end
    local data = keep((DocSettings:findSidecarFile(path)))
    local cover = keep(DocSettings:findCustomCoverFile(path))
    local props = keep(DocSettings:findCustomMetadataFile(path))
    return data, cover, props
end

local function hashed()
    return G_reader_settings:readSetting("document_metadata_folder") == "hash"
end

local function clash(from, to)
    local data, cover, props = bound(from)
    if hashed() then
        return (data or cover or props) ~= nil
    end
    local newData, newCover, newProps = bound(to)
    return (data and newData or cover and newCover or props and newProps) ~= nil
end

local function sweep(doc)
    for _i, location in ipairs({ "doc", "dir" }) do
        DocSettings.removeSidecarDir(DocSettings:getSidecarDir(doc, location))
    end
end

local function same(file, other)
    return other ~= nil and lfs.attributes(other, "size") == lfs.attributes(file, "size")
end

local function carry(from, to)
    local data, cover, props = bound(from)
    if not (data or cover or props) then
        return true
    end
    local oldData, oldCover, oldProps = bound(to)
    if data and oldData or cover and oldCover or props and oldProps then
        logger.warn("Shelfmark: both places have reading data, keeping both:", from, to)
        return "both"
    end
    local before = data and DocSettings:open(from).data
    local ran, why = pcall(DocSettings.updateLocation, from, to, true)
    if not ran then
        logger.warn("Shelfmark: could not copy the reading data:", why)
    end
    local newData, newCover, newProps = bound(to)
    local ok = ran
    if ok and data then
        ok = newData ~= nil
        if ok then
            local after = DocSettings:open(to).data
            for key in pairs(before) do
                ok = ok and after[key] ~= nil
            end
        end
    end
    if ok and cover then
        ok = same(cover, newCover)
    end
    if ok and props then
        ok = same(props, newProps)
    end
    if ok then
        if data then
            os.remove(data)
            os.remove(data .. ".old")
        end
        if cover then
            os.remove(cover)
        end
        if props then
            os.remove(props)
        end
        sweep(from)
        return true
    end
    newData, newCover, newProps = bound(to)
    if newData and not oldData then
        os.remove(newData)
        os.remove(newData .. ".old")
    end
    if newCover and not oldCover then
        os.remove(newCover)
    end
    if newProps and not oldProps then
        os.remove(newProps)
    end
    sweep(to)
    return false
end

local function settle(plugin, from, to, real)
    plugin:moved(from, to, real)
    local now = ffiUtil.realpath(to) or to
    for _i, name in ipairs({ "readhistory", "readcollection" }) do
        local ran, why = pcall(function()
            require(name):updateItem(real, now)
        end)
        if not ran then
            logger.warn("Shelfmark: could not update", name, why)
        end
    end
    pcall(function()
        local list = require("ui/widget/booklist")
        list.resetBookInfoCache(real)
        list.resetBookInfoCache(now)
    end)
end

local function exists(path)
    return (lfs.symlinkattributes or lfs.attributes)(path, "mode") ~= nil
end

local function library()
    local ok, found = pcall(require, "readcollection")
    if not ok or type(found) ~= "table" or type(found.coll) ~= "table" or type(found.coll_settings) ~= "table" then
        return nil
    end
    for _i, name in ipairs({ "addCollection", "removeCollection", "addItem", "removeItem", "write" }) do
        if type(found[name]) ~= "function" then
            return nil
        end
    end
    return found
end

local function joined(real)
    local found = {}
    local collections = library()
    for name, coll in pairs(collections and collections.coll or {}) do
        if coll[real] then
            table.insert(found, { name = name, order = coll[real].order })
        end
    end
    return found
end

local function rejoin(real, list)
    local collections = library()
    if not collections or type(list) ~= "table" then
        return
    end
    if type(collections._read) == "function" then
        pcall(collections._read, collections)
    end
    local changed = {}
    for _i, was in ipairs(list) do
        local coll = collections.coll[was.name]
        if coll and not coll[real] then
            pcall(collections.addItem, collections, real, was.name)
            if coll[real] then
                coll[real].order = was.order or coll[real].order
                changed[was.name] = true
            end
        end
    end
    if next(changed) then
        collections:write(changed)
    end
end

function Shelves.move(plugin, from, to)
    if plugin:isOpen(from) then
        return false, "open"
    end
    if (lfs.symlinkattributes or lfs.attributes)(from, "mode") ~= "file" or exists(to) or clash(from, to) then
        return false, "taken"
    end
    local parent = to:match("^(.*)/")
    util.makePath(parent)
    if lfs.attributes(parent, "mode") ~= "directory" then
        return false, "failed"
    end
    local real = ffiUtil.realpath(from) or from
    plugin:remember("moving", { from = from, to = to, real = real, collections = joined(real) })
    plugin:save()
    FileManager:moveFile(from, to)
    if lfs.attributes(to, "mode") ~= "file" or lfs.attributes(from, "mode") then
        plugin:remember("moving", nil)
        plugin:save()
        return false, "failed"
    end
    local ran, carried = pcall(carry, from, to)
    if not ran or not carried then
        logger.warn("Shelfmark: the reading data of", from, "could not be moved:", ran and "the copy is incomplete" or carried)
        FileManager:moveFile(to, from)
        if lfs.attributes(from, "mode") == "file" and not lfs.attributes(to, "mode") then
            plugin:remember("moving", nil)
            plugin:save()
            return false, "failed"
        end
        logger.err("Shelfmark: the file is at", to, "and its reading data still belongs to", from)
        settle(plugin, from, to, real)
        plugin:save()
        return false, "stuck"
    end
    settle(plugin, from, to, real)
    Log.book("moved", to, parent:match("[^/]*$"))
    plugin:remember("moving", nil)
    plugin:save()
    if not lfs.attributes(DocSettings:getSidecarDir(from, "doc"), "mode") then
        plugin:prune((util.splitFilePathName(from)), from)
    end
    return true
end

local function reconsider(plugin, path)
    local id = plugin:books()[path]
    if id then
        plugin:unsent(id)
        plugin:holdBack(path, id)
    end
end

function Shelves.recover(plugin)
    local job = plugin:setting("moving")
    if type(job) ~= "table" then
        return true
    end
    local from, to = job.from, job.to
    if lfs.attributes(to, "mode") == "file" and not lfs.attributes(from, "mode") then
        local busy = plugin:isOpen(to)
        local ran, carried
        if not busy then
            ran, carried = pcall(carry, from, to)
        end
        settle(plugin, from, to, job.real or from)
        rejoin(ffiUtil.realpath(to) or to, job.collections)
        job.collections = nil
        if busy then
            reconsider(plugin, to)
            plugin:save()
            return false
        end
        if not ran or not carried then
            plugin:keep(DocSettings:getSidecarDir(from, "doc"))
            logger.err("Shelfmark: the reading data of", from, "is still to be moved:", ran and "the copy is incomplete" or carried)
            plugin:save()
            return false
        end
        if carried == "both" then
            plugin:keep(DocSettings:getSidecarDir(from, "doc"))
            logger.warn("Shelfmark: the book was opened after an interrupted move; its earlier reading data stays in",
                DocSettings:getSidecarDir(from, "doc"))
            reconsider(plugin, to)
        end
    end
    plugin:remember("moving", nil)
    plugin:save()
    return true
end

function Shelves.resume(plugin)
    local job = plugin:setting("moving")
    if type(job) ~= "table" then
        return
    end
    local from, to = job.from, job.to
    if lfs.attributes(to, "mode") ~= "file" or lfs.attributes(from, "mode") or clash(from, to) then
        return
    end
    local view = plugin:isOpen(to)
    if view and (view ~= plugin.ui or not view.doc_settings) then
        return
    end
    if carry(from, to) ~= true then
        return
    end
    if view then
        view.doc_settings.data = DocSettings:open(to).data
        view.document.is_new = view.doc_settings:readSetting("doc_props") == nil
    end
    settle(plugin, from, to, job.real or from)
    rejoin(ffiUtil.realpath(to) or to, job.collections)
    plugin:remember("moving", nil)
    plugin:save()
end

function Shelves.arrange(plugin, layout, meta, result)
    local dir = Files.clean(plugin:dir())
    local matched = plugin:table("matched")
    local list = {}
    for path, id in pairs(plugin:books()) do
        if not matched[path] and Files.clean(path):sub(1, #dir + 1) == dir .. "/"
            and lfs.attributes(path, "mode") == "file" then
            table.insert(list, { path = path, id = id })
        end
    end
    table.sort(list, function(a, b)
        return a.path < b.path
    end)
    if layout ~= "none" then
        plugin:remember("layout", true)
    end
    local held = false
    local known = {}
    for _i, book in ipairs(list) do
        local info = meta and meta[book.id]
        if layout == "none" or info then
            local path = Files.clean(book.path)
            local to = folder(dir, layout, info, known) .. "/" .. path:match("[^/]*$")
            if to ~= path then
                local moved, why = Shelves.move(plugin, book.path, to)
                if moved then
                    result.moved = (result.moved or 0) + 1
                else
                    logger.warn("Shelfmark: not moved:", path, why)
                    held = held or why ~= "taken"
                    if why == "stuck" then
                        break
                    end
                end
            end
        end
    end
    if layout == "none" and not held then
        plugin:remember("layout", nil)
    end
    plugin:save()
end

local function label(name)
    name = util.trim((util.fixUtf8(name, "?"):gsub("%c", " ")))
    if #name > COLLECTION_BYTES then
        name = util.fixUtf8(name:sub(1, COLLECTION_BYTES), "")
    end
    return name
end

local function byTitle(a, b)
    if a.title ~= b.title then
        return a.title < b.title
    end
    return a.path < b.path
end

local function byIndex(a, b)
    if a.index ~= b.index then
        return (a.index or math.huge) < (b.index or math.huge)
    end
    return byTitle(a, b)
end

local function distinct(list)
    local seen, count = {}, 0
    for _i, entry in ipairs(list) do
        if not seen[entry.id] then
            seen[entry.id] = true
            count = count + 1
        end
    end
    return count
end

function Shelves.wanted(mode, items, meta, reserved)
    local groups = {}
    local function add(kind, name, item, info)
        name = label(name)
        if name == "" or name:lower() == reserved:lower() then
            return
        end
        local group = groups[name] or { series = {}, tags = {} }
        groups[name] = group
        table.insert(group[kind], { path = item.path, id = item.id, index = info.index, title = info.title or "" })
    end
    for _i, item in ipairs(items) do
        local info = meta[item.id]
        if info then
            if (mode == "series" or mode == "both") and info.series then
                add("series", info.series, item, info)
            end
            if mode == "tags" or mode == "both" then
                for _j, tag in ipairs(info.tags) do
                    add("tags", tag, item, info)
                end
            end
        end
    end
    local wanted = {}
    for name, group in pairs(groups) do
        local paths, set = {}, {}
        local ordered = false
        for _i, kind in ipairs({ "series", "tags" }) do
            local list = group[kind]
            if distinct(list) >= 2 then
                table.sort(list, kind == "series" and byIndex or byTitle)
                for _j, entry in ipairs(list) do
                    if not set[entry.path] then
                        set[entry.path] = true
                        table.insert(paths, entry.path)
                    end
                end
                ordered = ordered or kind == "series"
            end
        end
        if #paths > 0 then
            wanted[name] = { paths = paths, set = set, ordered = ordered }
        end
    end
    return wanted
end

local function linked(plugin)
    local items = {}
    for path, id in pairs(plugin:books()) do
        local real = lfs.attributes(path, "mode") == "file" and ffiUtil.realpath(path)
        if real then
            table.insert(items, { path = real, id = id })
        end
    end
    table.sort(items, function(a, b)
        return a.path < b.path
    end)
    return items
end

local function replaced(coll, members)
    for path in pairs(members) do
        if coll[path] then
            return false
        end
    end
    return next(members) ~= nil or next(coll) ~= nil
end

local function order(coll, mine, paths)
    local base = 0
    for path, item in pairs(coll) do
        if not mine.members[path] and type(item.order) == "number" and item.order > base then
            base = item.order
        end
    end
    local changed = false
    for i, path in ipairs(paths) do
        if mine.members[path] and coll[path] and coll[path].order ~= base + i then
            coll[path].order = base + i
            changed = true
        end
    end
    return changed
end

function Shelves.gather(plugin, mode, meta)
    local collections = library()
    if not collections then
        logger.warn("Shelfmark: this KOReader's collections cannot be changed")
        return
    end
    if type(collections._read) == "function" then
        pcall(collections._read, collections)
    end
    local reserved = collections.default_collection_name or "favorites"
    local record = plugin:table("shelves")
    local wanted = mode ~= "none" and Shelves.wanted(mode, linked(plugin), meta, reserved) or {}
    local changed, dropped, emptied = {}, {}, {}
    local removed = false
    for name, mine in pairs(record) do
        local want, coll = wanted[name], collections.coll[name]
        if name == reserved or type(mine) ~= "table" or type(mine.members) ~= "table" then
            table.insert(emptied, name)
        elseif coll and replaced(coll, mine.members) then
            record[name] = nil
        elseif not coll then
            if not want then
                table.insert(emptied, name)
            end
        else
            for path in pairs(mine.members) do
                if not (want and want.set[path]) then
                    if coll[path] then
                        collections:removeItem(path, name, true)
                        changed[name] = true
                    end
                    table.insert(dropped, { mine, path })
                end
            end
            if not want and mine.created and next(coll) == nil then
                collections:removeCollection(name)
                changed[name] = nil
                removed = true
                table.insert(emptied, name)
            end
        end
    end
    local names = {}
    for name in pairs(wanted) do
        table.insert(names, name)
    end
    table.sort(names)
    for _i, name in ipairs(names) do
        local want = wanted[name]
        local mine, coll = record[name], collections.coll[name]
        if not coll or mine and mine.created then
            if not coll then
                collections:addCollection(name)
                coll = collections.coll[name]
                mine = { created = true, members = {} }
                record[name] = mine
                changed[name] = true
            end
            for _j, path in ipairs(want.paths) do
                if not coll[path] then
                    local added, why = pcall(collections.addItem, collections, path, name)
                    if added and coll[path] then
                        mine.members[path] = true
                        changed[name] = true
                    else
                        logger.warn("Shelfmark: could not add to a collection:", path, why)
                    end
                end
            end
            if want.ordered then
                local signature = table.concat(want.paths, "\n")
                if changed[name] or mine.order ~= signature then
                    if order(coll, mine, want.paths) then
                        changed[name] = true
                    end
                    mine.order = signature
                end
            end
        end
    end
    if next(changed) or removed then
        plugin:save()
        collections:write(changed)
    end
    for _i, gone in ipairs(dropped) do
        gone[1].members[gone[2]] = nil
    end
    for _i, name in ipairs(emptied) do
        record[name] = nil
    end
    plugin:save()
end

local function memberships(plugin, visit)
    for _name, mine in pairs(plugin:table("shelves")) do
        if type(mine) == "table" and type(mine.members) == "table" then
            visit(mine.members)
        end
    end
end

function Shelves.drop(plugin, path)
    memberships(plugin, function(members)
        members[path] = nil
    end)
end

function Shelves.rename(plugin, from, to)
    memberships(plugin, function(members)
        if members[from] then
            members[from] = nil
            members[to] = true
        end
    end)
end

function Shelves.forget(plugin)
    memberships(plugin, function(members)
        for path in pairs(members) do
            if lfs.attributes(path, "mode") ~= "file" then
                members[path] = nil
            end
        end
    end)
end

function Shelves.run(plugin, result)
    if not Shelves.recover(plugin) then
        return
    end
    local layout = plugin:setting("folders") or "none"
    local mode = plugin:setting("collections") or "none"
    local arrange = layout ~= "none" or plugin:setting("layout")
    local gather = mode ~= "none" or next(plugin:table("shelves")) ~= nil
    if not arrange and not gather then
        return
    end
    local meta = {}
    if layout ~= "none" or mode ~= "none" then
        local ids, seen = {}, {}
        for _path, id in pairs(plugin:books()) do
            if not seen[id] then
                seen[id] = true
                table.insert(ids, id)
            end
        end
        if #ids > 0 then
            meta = Shelves.meta(plugin, ids)
        end
    end
    if arrange and (layout == "none" or meta) then
        local ran, why = pcall(Shelves.arrange, plugin, layout, meta, result)
        if not ran then
            logger.warn("Shelfmark: could not arrange the folders:", why)
        end
    end
    if gather and (mode == "none" or meta) then
        Shelves.gather(plugin, mode, meta)
    end
end

return Shelves
