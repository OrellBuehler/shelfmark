local DataStorage = require("datastorage")
local JSON = require("json")
local Trapper = require("ui/trapper")
local ffi = require("ffi")
local ffiUtil = require("ffi/util")
local http = require("socket.http")
local lfs = require("libs/libkoreader-lfs")
local logger = require("shelfmark_log").logger
local socket = require("socket")
local socketutil = require("socketutil")
local url_tools = require("socket.url")
local util = require("util")
local _ = require("gettext")
local T = ffiUtil.template

local FILE_TOTAL = 10 * 60
local SPARE = 20 * 1024 * 1024
local MOST_FILES = 20000
local MOST_TRIES = 10
local QUICK_TRIES = 3
local DAY = 24 * 60 * 60
local NO_ROOM = "not enough space"
local NOT_LISTED = "it is not in this KOReader's download list"
local NO_IFO = "there is no dictionary in the archive"
local MOVED = { [301] = true, [302] = true, [303] = true, [307] = true, [308] = true }

local archive_links

local M = {}

local function text(value, most)
    if type(value) ~= "string" then
        return nil
    end
    return util.fixUtf8(value:sub(1, most), "")
end

local function isCode(value)
    return type(value) == "string" and value:match("^%a%a%a?$") ~= nil
end

local function key(name, from, to)
    return name .. "\n" .. from .. "\n" .. to
end

local function dataDir()
    return G_defaults:readSetting("STARDICT_DATA_DIR") or os.getenv("STARDICT_DATA_DIR")
        or DataStorage:getDataDir() .. "/data/dict"
end

local function described(content)
    local found = {}
    for name, value in content:gmatch("\n(%a+)=([^\r\n]*)") do
        found[name] = value
    end
    return found
end

local function scan(root, into)
    local ok, iter, state = pcall(lfs.dir, root)
    if not ok then
        return into
    end
    for name in iter, state do
        if name ~= "." and name ~= ".." and name ~= "res" then
            local path = root .. "/" .. name
            local mode = lfs.attributes(path, "mode")
            if mode == "directory" then
                scan(path, into)
            elseif mode == "file" and path:match("%.ifo$") then
                local handle = io.open(path, "r")
                if handle then
                    local content = handle:read("*all")
                    handle:close()
                    local info = described(content)
                    if info.bookname and info.bookname ~= "" then
                        local from, to = (info.lang or ""):match("^(%a+)%-?(%a*)")
                        table.insert(into, {
                            file = path,
                            name = info.bookname,
                            from = from,
                            to = to,
                            words = tonumber(info.wordcount),
                        })
                    end
                end
            end
        end
    end
    return into
end

local function installed()
    local root = dataDir()
    local found = scan(root, {})
    if lfs.attributes(root .. "_ext", "mode") == "directory" then
        scan(root .. "_ext", found)
    end
    local order = G_reader_settings:readSetting("dicts_order") or {}
    table.sort(found, function(a, b)
        local first, second = order[a.file] or math.huge, order[b.file] or math.huge
        if first ~= second then
            return first < second
        end
        return ffiUtil.strcoll(a.name, b.name)
    end)
    return found
end

local function under(found, folder)
    local prefix = dataDir() .. "/" .. folder .. "/"
    local matches = {}
    for _i, ifo in ipairs(found) do
        if ifo.file:sub(1, #prefix) == prefix then
            table.insert(matches, ifo)
        end
    end
    return matches
end

local function listed()
    local list = require("ui/data/dictionaries")
    local codes = {}
    for _i, entry in ipairs(list) do
        if entry.ifo_lang then
            local names = { "ui/data/dictionaries", "ui/data/dictionaries_wikdict" }
            local kept = {}
            for _j, name in ipairs(names) do
                kept[name], package.loaded[name] = package.loaded[name], nil
            end
            local ok, fresh = pcall(require, names[1])
            for _j, name in ipairs(names) do
                package.loaded[name] = kept[name]
            end
            for _j, plain in ipairs(ok and fresh or {}) do
                codes[plain.url] = plain
            end
            break
        end
    end
    local found = {}
    for _i, entry in ipairs(list) do
        local plain = entry.ifo_lang and codes[entry.url] or entry
        if type(entry.name) == "string" and type(entry.url) == "string"
            and isCode(plain.lang_in) and isCode(plain.lang_out) then
            table.insert(found, {
                name = text(entry.name, 200),
                from = plain.lang_in,
                to = plain.lang_out,
                words = tonumber(entry.entries),
                license = text(entry.license, 200),
                url = entry.url,
            })
        end
    end
    return found
end

function M.catalogue()
    local Version = require("version")
    local found = {}
    for _i, entry in ipairs(listed()) do
        if #found >= 2000 then
            break
        end
        table.insert(found, {
            name = entry.name,
            from = entry.from,
            to = entry.to,
            words = entry.words,
            license = entry.license,
        })
    end
    return { koreader = Version:getShortVersion(), dictionaries = JSON.util.InitArray(found) }
end

function M.report(shelfmark)
    local disabled = G_reader_settings:readSetting("dicts_disabled") or {}
    local found = installed()
    local from = {}
    for _key, entry in pairs(shelfmark:setting("dicts_installed") or {}) do
        for _i, ifo in ipairs(under(found, entry.folder)) do
            from[ifo.file] = { name = entry.name, from = entry.from, to = entry.to }
        end
    end
    local list = {}
    for _i, ifo in ipairs(found) do
        if #list >= 500 then
            break
        end
        table.insert(list, {
            name = text(ifo.name, 200),
            language = ifo.from and text(ifo.to ~= "" and ifo.from .. "-" .. ifo.to or ifo.from, 32),
            words = ifo.words,
            enabled = not disabled[ifo.file],
            catalogue = from[ifo.file],
        })
    end
    return JSON.util.InitArray(list)
end

function M.current(list)
    local use, seen = {}, {}
    for _i, dictionary in ipairs(list or {}) do
        local from = dictionary.catalogue
        local id = from and key(from.name, from.from, from.to) or dictionary.name
        if dictionary.enabled and not seen[id] and #use < 50 then
            seen[id] = true
            table.insert(use, from and { name = from.name, catalogue = { from = from.from, to = from.to } }
                or { name = dictionary.name })
        end
    end
    return {
        use = #use > 0 and use or nil,
        fuzzy = G_reader_settings:nilOrFalse("disable_fuzzy_search"),
    }
end

local function instances()
    local found = {}
    for _i, name in ipairs({ "apps/reader/readerui", "apps/filemanager/filemanager" }) do
        local module = package.loaded[name]
        local dictionary = module and module.instance and module.instance.dictionary
        if dictionary then
            table.insert(found, dictionary)
        end
    end
    return found
end

local function setFuzzy(fuzzy)
    G_reader_settings:saveSetting("disable_fuzzy_search", not fuzzy)
    for _i, dictionary in ipairs(instances()) do
        dictionary.disable_fuzzy_search_fm = not fuzzy
        local book = dictionary.ui and dictionary.ui.doc_settings
        if book and not book:has("disable_fuzzy_search") then
            dictionary.disable_fuzzy_search = not fuzzy
        end
    end
end

local function adopt(shelfmark, group)
    local use = {}
    if type(group) == "table" then
        if type(group.fuzzy) == "boolean" then
            setFuzzy(group.fuzzy)
        end
        for _i, item in ipairs(type(group.use) == "table" and group.use or {}) do
            if type(item) == "table" and type(item.name) == "string" and item.name ~= "" and #item.name <= 800 then
                local from = item.catalogue
                if type(from) ~= "table" then
                    table.insert(use, { name = item.name })
                elseif isCode(from.from) and isCode(from.to) then
                    table.insert(use, { name = item.name, catalogue = { from = from.from, to = from.to } })
                end
            end
        end
    end
    shelfmark:remember("dicts_want", #use > 0 and { use = use, tries = 0 } or nil)
end

function M.take(shelfmark, key, group)
    if shelfmark:setting("dicts_profile") == key then
        return
    end
    adopt(shelfmark, group)
    shelfmark:remember("dicts_profile", key)
    shelfmark:save()
end

function M.forget(shelfmark)
    if not shelfmark:setting("dicts_want") and not shelfmark:setting("dicts_profile") then
        return
    end
    shelfmark:remember("dicts_want", nil)
    shelfmark:remember("dicts_profile", nil)
    shelfmark:save()
end

local function speaks(ifo, from, to)
    if not ifo.from then
        return nil
    end
    local languages = require("ui/data/isolanguage")
    local function same(tag, code)
        tag = tag:lower()
        return tag == code:lower() or tag == tostring(languages:getBCPLanguageTag(code)):lower()
    end
    if ifo.to == "" then
        return from == to and same(ifo.from, from)
    end
    return same(ifo.from, from) and same(ifo.to, to)
end

local function matching(item, found, record, list)
    local matches = {}
    if not item.catalogue then
        for _i, ifo in ipairs(found) do
            if text(ifo.name, 200) == item.name then
                table.insert(matches, ifo)
            end
        end
        return matches
    end
    local from, to = item.catalogue.from, item.catalogue.to
    local ours = record[key(item.name, from, to)]
    if ours then
        matches = under(found, ours.folder)
        if #matches > 0 then
            return matches
        end
    end
    local named = 0
    for _i, entry in ipairs(list()) do
        if entry.name == item.name then
            named = named + 1
        end
    end
    local folder = util.getSafeFilename(item.name, ffiUtil.realpath(dataDir()))
    local theirs = dataDir() .. "/" .. folder .. "/"
    for _i, ifo in ipairs(found) do
        if ifo.name == item.name or ifo.file:sub(1, #theirs) == theirs then
            local same = speaks(ifo, from, to)
            if same or (same == nil and named == 1) then
                table.insert(matches, ifo)
            end
        end
    end
    return matches
end

local function purge(path)
    if lfs.attributes(path, "mode") == "directory" then
        ffiUtil.purgeDir(path)
    else
        os.remove(path)
    end
end

local function ready(root)
    if lfs.attributes(root, "mode") == "directory" then
        return true
    end
    local parent = root:match("^(.*)/[^/]+$")
    if parent then
        lfs.mkdir(parent)
    end
    return lfs.mkdir(root) and true or false
end

local function sizeOf(url)
    for _i = 1, 6 do
        socketutil:set_timeout(10, 20)
        local code, headers = socket.skip(1, http.request{ url = url, method = "HEAD", redirect = false })
        socketutil:reset_timeout()
        if not headers then
            return nil
        end
        if code == 200 then
            return tonumber(headers["content-length"])
        end
        if not MOVED[code] or not headers.location then
            return nil
        end
        local moved = url_tools.absolute(url, headers.location)
        if url:find("^https:") and not moved:find("^https:") then
            return nil
        end
        url = moved
    end
end

local function fetch(url, part, free)
    if free then
        local length = sizeOf(url)
        if length and length > free - SPARE then
            return NO_ROOM
        end
    end
    local handle = io.open(part, "wb")
    if not handle then
        return "the file could not be written"
    end
    socketutil:set_timeout(socketutil.FILE_BLOCK_TIMEOUT, FILE_TOTAL)
    local file, room, full = socketutil.file_sink(handle), free and free - SPARE, false
    local code, headers = socket.skip(1, http.request{
        url = url,
        sink = function(chunk, err)
            if chunk and room then
                room = room - #chunk
                if room < 0 then
                    full = true
                    file(nil)
                    return nil, NO_ROOM
                end
            end
            return file(chunk, err)
        end,
    })
    socketutil:reset_timeout()
    if full then
        return NO_ROOM
    end
    if headers == nil then
        return "the download did not finish: " .. tostring(code)
    end
    if code ~= 200 then
        return "the download answered " .. tostring(code)
    end
    local length = tonumber(headers["content-length"])
    if length and lfs.attributes(part, "size") ~= length then
        return "the download is incomplete"
    end
    return "ok"
end

local function isHardlink(reader)
    if not archive_links then
        pcall(ffi.cdef, "const char *archive_entry_hardlink(struct archive_entry *);")
        archive_links = ffi.loadlib("archive", "13")
    end
    return archive_links.archive_entry_hardlink(reader.archive_entry) ~= nil
end

local function isInside(path)
    if path == "" or path:sub(1, 1) == "/" then
        return false
    end
    for part in path:gmatch("[^/]+") do
        if part == ".." then
            return false
        end
    end
    return true
end

local function isScript(path)
    return path:lower():gsub("[%. ]+$", ""):match("%.lua$") ~= nil
end

local function unpackInto(archive, staging, free)
    local Archiver = require("ffi/archiver")
    local reader = Archiver.Reader:new()
    if not reader:open(archive) then
        return "the archive cannot be read"
    end
    local files, size, count = {}, 0, 0
    for entry in reader:iterate() do
        count = count + 1
        if not isInside(entry.path) or (entry.mode ~= "file" and entry.mode ~= "directory")
            or isHardlink(reader) or count > MOST_FILES then
            reader:close()
            return "the archive holds something that is not allowed: " .. entry.path
        end
        if entry.mode == "file" and not isScript(entry.path) then
            table.insert(files, entry.path)
            size = size + tonumber(entry.size)
        end
    end
    local problem = reader.err and "the archive is damaged"
        or free and size > free - SPARE and NO_ROOM
        or not lfs.mkdir(staging) and "the folder could not be made"
    if problem then
        reader:close()
        return problem
    end
    for _i, path in ipairs(files) do
        if not reader:extractToPath(path, staging .. "/" .. path) then
            reader:close()
            return "the archive is damaged"
        end
    end
    reader:close()
    return "ok"
end

local function label(ifo, entry)
    if ifo.from then
        return
    end
    local handle = io.open(ifo.file, "r")
    if not handle then
        return
    end
    local content = handle:read("*all")
    handle:close()
    if content:find("lang=", 1, true) then
        return
    end
    local languages = require("ui/data/isolanguage")
    handle = io.open(ifo.file, "a")
    if handle then
        handle:write(content:sub(-1) == "\n" and "" or "\n", "lang=",
            languages:getBCPLanguageTag(entry.from), "-", languages:getBCPLanguageTag(entry.to), "\n")
        handle:close()
    end
end

local function place(shelfmark, entry, staging)
    local found = scan(staging, {})
    if #found == 0 then
        return NO_IFO
    end
    for _i, ifo in ipairs(found) do
        label(ifo, entry)
    end
    local sha2 = require("ffi/sha2")
    local id = key(entry.name, entry.from, entry.to)
    local slug = entry.name:lower():gsub("[^%w]+", "-"):gsub("^%-", ""):sub(1, 40)
    local base = string.format("shelfmark-%s-%s-%s-%s", slug, entry.from, entry.to, sha2.sha256(id):sub(1, 8))
    local record = shelfmark:table("dicts_installed")
    local folder, number = base, 1
    while lfs.attributes(dataDir() .. "/" .. folder, "mode") do
        if record[id] and record[id].folder == folder then
            purge(dataDir() .. "/" .. folder)
        else
            number = number + 1
            folder = base .. "-" .. number
        end
    end
    if not os.rename(staging, dataDir() .. "/" .. folder) then
        return "the folder could not be renamed"
    end
    record[id] = { folder = folder, name = entry.name, from = entry.from, to = entry.to }
    shelfmark:save()
    return "ok"
end

local function patiently(task, message)
    while true do
        local completed, outcome = Trapper:dismissableRunInSubprocess(task, message, true)
        if completed then
            return outcome or "it stopped unexpectedly"
        end
        if Trapper:confirm(_("Stop fetching dictionaries? They are tried again when you next sync by hand."),
                _("Continue"), _("Stop")) then
            return nil
        end
    end
end

local function install(shelfmark, entry)
    local root = dataDir()
    if not ready(root) then
        return "the dictionary folder could not be made"
    end
    local part, staging = root .. "/.shelfmark-download", root .. "/.shelfmark-unpack"
    local free = util.diskUsage(root).available
    shelfmark:hush()
    shelfmark:awake(true)
    local outcome = patiently(function()
        return fetch(entry.url, part, free)
    end, T(_("Fetching the dictionary %1…"), entry.name))
    if outcome == "ok" then
        free = util.diskUsage(root).available
        outcome = patiently(function()
            purge(staging)
            return unpackInto(part, staging, free)
        end, T(_("Unpacking the dictionary %1…"), entry.name))
    end
    if outcome == "ok" then
        outcome = place(shelfmark, entry, staging)
    end
    os.remove(part)
    purge(staging)
    return outcome
end

local function choose(files, found)
    local order, disabled = {}, {}
    local position = 0
    for _i, file in ipairs(files) do
        position = position + 1
        order[file] = position
    end
    for _i, ifo in ipairs(found) do
        if not order[ifo.file] then
            position = position + 1
            order[ifo.file] = position
            disabled[ifo.file] = true
        end
    end
    G_reader_settings:saveSetting("dicts_order", order)
    G_reader_settings:saveSetting("dicts_disabled", disabled)
    G_reader_settings:flush()
end

local function forgetList(class)
    for index = 1, 60 do
        local name = debug.getupvalue(class.init, index)
        if not name then
            break
        end
        if name == "available_ifos" then
            debug.setupvalue(class.init, index, false)
            return true
        end
    end
    return false
end

local function refresh(fetched)
    local rescan = forgetList(require("apps/reader/modules/readerdictionary"))
    for _i, dictionary in ipairs(instances()) do
        dictionary.dicts_order = G_reader_settings:readSetting("dicts_order", {})
        dictionary.dicts_disabled = G_reader_settings:readSetting("dicts_disabled", {})
        if rescan then
            local buttons = dictionary._dict_buttons
            dictionary:init()
            dictionary._dict_buttons = buttons
        else
            dictionary:sortAvailableIfos()
            dictionary:updateSdcvDictNamesOptions()
        end
    end
    return rescan or not fetched
end

local function reading()
    local module = package.loaded["apps/reader/readerui"]
    local ui = module and module.instance
    return ui ~= nil and ui.document ~= nil
end

local function hopeless(outcome)
    return outcome == NO_ROOM or outcome == NOT_LISTED or outcome == NO_IFO
        or outcome:find("^the archive ") ~= nil
end

function M.run(shelfmark, result)
    local root = dataDir()
    os.remove(root .. "/.shelfmark-download")
    purge(root .. "/.shelfmark-unpack")
    local want = shelfmark:setting("dicts_want")
    if type(want) ~= "table" or type(want.use) ~= "table" then
        return
    end
    if result.manual then
        want.stopped = nil
    end
    want.never = want.never or {}
    local record = shelfmark:table("dicts_installed")
    local entries
    local function list()
        entries = entries or listed()
        return entries
    end
    local found = installed()
    local missing = {}
    for _i, item in ipairs(want.use) do
        if item.catalogue and #matching(item, found, record, list) == 0 then
            table.insert(missing, item)
        end
    end
    local fetched, failed, again, later, halted = 0, 0, false, false, false
    for _i, item in ipairs(missing) do
        local id = key(item.name, item.catalogue.from, item.catalogue.to)
        local skip
        if want.never[id] then
            skip = not result.manual
        else
            local busy = not result.manual and reading()
            later = later or busy
            skip = busy or not result.manual and want.stopped or want.after and os.time() < want.after
        end
        if not skip then
            local outcome = NOT_LISTED
            for _j, entry in ipairs(list()) do
                if entry.name == item.name and entry.from == item.catalogue.from and entry.to == item.catalogue.to then
                    local ran, answer = pcall(install, shelfmark, entry)
                    if ran then
                        outcome = answer
                    else
                        outcome = tostring(answer)
                    end
                    break
                end
            end
            if not outcome then
                halted = true
                break
            end
            want.never[id] = outcome ~= "ok" and hopeless(outcome) or nil
            if outcome == "ok" then
                fetched = fetched + 1
            else
                failed = failed + 1
                again = again or not want.never[id]
                logger.warn("Shelfmark: could not install the dictionary", item.name, outcome)
            end
        end
    end
    if fetched > 0 then
        found = installed()
    end
    local files, seen, waiting = {}, {}, false
    for _i, item in ipairs(want.use) do
        local matches = matching(item, found, record, list)
        waiting = waiting or (item.catalogue ~= nil and #matches == 0)
        for _j, ifo in ipairs(matches) do
            if not seen[ifo.file] then
                seen[ifo.file] = true
                table.insert(files, ifo.file)
            end
        end
    end
    local signature = table.concat(files, "\n")
    if not later and #files > 0 and signature ~= want.applied then
        choose(files, found)
        if not refresh(fetched > 0) then
            result.restart = true
        end
        want.applied = signature
        result.settings = true
    end
    if failed > 0 then
        result.no_dictionary = true
    end
    if again then
        want.tries = (want.tries or 0) + 1
        want.after = want.tries >= QUICK_TRIES and os.time() + DAY or nil
    end
    if halted then
        result.stopped = true
        want.stopped = true
        want.after = nil
    end
    if not waiting or (want.tries or 0) >= MOST_TRIES then
        want = nil
    end
    shelfmark:remember("dicts_want", want)
    shelfmark:save()
end

return M
