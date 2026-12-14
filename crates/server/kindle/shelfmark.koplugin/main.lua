local ConfirmBox = require("ui/widget/confirmbox")
local DataStorage = require("datastorage")
local Dispatcher = require("dispatcher")
local DocSettings = require("docsettings")
local Event = require("ui/event")
local FileManager = require("apps/filemanager/filemanager")
local InfoMessage = require("ui/widget/infomessage")
local JSON = require("json")
local LuaSettings = require("luasettings")
local MultiInputDialog = require("ui/widget/multiinputdialog")
local NetworkMgr = require("ui/network/manager")
local UIManager = require("ui/uimanager")
local WidgetContainer = require("ui/widget/container/widgetcontainer")
local filemanagerutil = require("apps/filemanager/filemanagerutil")
local http = require("socket.http")
local lfs = require("libs/libkoreader-lfs")
local logger = require("logger")
local ltn12 = require("ltn12")
local socket = require("socket")
local socketutil = require("socketutil")
local util = require("util")
local _ = require("gettext")
local T = require("ffi/util").template

local AUTO_EVERY = 15 * 60
local OLD = { mobi = true, azw = true, azw3 = true, prc = true }

local settings
local config
local syncing = false
local last_auto = 0

local Shelfmark = WidgetContainer:extend{
    name = "shelfmark",
    is_doc_only = false,
}

function Shelfmark:onDispatcherRegisterActions()
    Dispatcher:registerAction("shelfmark_sync", {
        category = "none",
        event = "ShelfmarkSync",
        title = _("Sync with Shelfmark"),
        general = true,
    })
end

function Shelfmark:init()
    if not settings then
        settings = LuaSettings:open(DataStorage:getSettingsDir() .. "/shelfmark.lua")
    end
    if not config then
        local ok, found = pcall(dofile, (self.path or ".") .. "/config.lua")
        config = ok and type(found) == "table" and found or {}
    end
    self:onDispatcherRegisterActions()
    self.ui.menu:registerToMainMenu(self)
end

function Shelfmark:server()
    local server = settings:readSetting("server") or config.server
    if type(server) ~= "string" or server == "" then
        return nil
    end
    return (server:gsub("/+$", ""))
end

function Shelfmark:token()
    local token = settings:readSetting("token") or config.token
    if type(token) ~= "string" or token == "" then
        return nil
    end
    return token
end

function Shelfmark:dir()
    return settings:readSetting("dir") or (filemanagerutil.getHomeFolder() .. "/Shelfmark")
end

function Shelfmark:table(key)
    local found = settings:readSetting(key)
    if type(found) ~= "table" then
        found = {}
        settings:saveSetting(key, found)
    end
    return found
end

function Shelfmark:books()
    return self:table("books")
end

function Shelfmark:decode(body)
    if type(body) ~= "string" or body == "" then
        return nil
    end
    local ok, found = pcall(JSON.decode, body)
    if ok and type(found) == "table" then
        return found
    end
    return nil
end

function Shelfmark:request(method, path, body, file, quick)
    local server, token = self:server(), self:token()
    if not server or not token then
        return false, _("Set the server address and the device token first.")
    end
    local chunks = {}
    local sink
    if file then
        local handle, err = io.open(file, "wb")
        if not handle then
            return false, err
        end
        sink = ltn12.sink.file(handle)
        socketutil:set_timeout(socketutil.FILE_BLOCK_TIMEOUT, -1)
    elseif quick then
        sink = ltn12.sink.table(chunks)
        socketutil:set_timeout(4, 8)
    else
        sink = ltn12.sink.table(chunks)
        socketutil:set_timeout(socketutil.LARGE_BLOCK_TIMEOUT, socketutil.LARGE_TOTAL_TIMEOUT)
    end
    local headers = {
        ["Authorization"] = "Bearer " .. token,
        ["X-Shelfmark"] = "1",
    }
    local source
    if body then
        headers["Content-Type"] = "application/json"
        headers["Content-Length"] = tostring(#body)
        source = ltn12.source.string(body)
    elseif method ~= "GET" then
        headers["Content-Length"] = "0"
    end
    local code, response_headers, status = socket.skip(1, http.request{
        url = server .. path,
        method = method,
        headers = headers,
        sink = sink,
        source = source,
    })
    socketutil:reset_timeout()
    if response_headers == nil then
        logger.warn("Shelfmark:", method, path, "failed:", status or code)
        return false, T(_("Could not reach %1"), server)
    end
    if code ~= 200 and code ~= 204 then
        logger.warn("Shelfmark:", method, path, "answered", status or code)
        if code == 401 then
            return false, _("The server does not accept this device's token."), code
        end
        return false, T(_("The server answered %1"), tostring(code)), code
    end
    return true, table.concat(chunks), code
end

function Shelfmark:forget()
    local books = self:books()
    for path in pairs(books) do
        if lfs.attributes(path, "mode") ~= "file" then
            books[path] = nil
        end
    end
end

function Shelfmark:receive(result)
    local ok, list = self:request("GET", "/api/device/pending")
    if not ok then
        return false, list
    end
    local dir = self:dir()
    if lfs.attributes(dir, "mode") ~= "directory" then
        util.makePath(dir)
    end
    local books = self:books()
    for line in list:gmatch("[^\n]+") do
        local id, name = line:match("^(%d+)\t[^\t]*\t(.+)$")
        if id then
            if name:find("/", 1, true) or name:sub(1, 1) == "." then
                name = "book-" .. id .. ".epub"
            end
            local path = dir .. "/" .. util.getSafeFilename(name, dir)
            local part = dir .. "/.shelfmark-" .. id .. ".part"
            local got = self:request("GET", "/api/device/books/" .. id .. "/file", nil, part)
            if got and (lfs.attributes(part, "size") or 0) > 0 and os.rename(part, path) then
                for other, known in pairs(books) do
                    if known == tonumber(id) and other ~= path then
                        books[other] = nil
                    end
                end
                books[path] = tonumber(id)
                settings:flush()
                if not self:request("POST", "/api/device/books/" .. id .. "/done") then
                    logger.warn("Shelfmark: could not confirm book", id)
                end
                result.received = result.received + 1
            else
                os.remove(part)
                result.failed = result.failed + 1
            end
        end
    end
    return true
end

function Shelfmark:isOpen(path)
    local ui = self.ui
    return ui and ui.document and ui.document.file == path
end

function Shelfmark:position(path)
    if self:isOpen(path) then
        local ui = self.ui
        local at = {}
        if ui.rolling then
            at.fraction = ui.rolling:getLastPercent()
            at.position = ui.rolling:getLastProgress()
            if at.position and ui.document.getEPubCFIFromXPointer then
                local ok, cfi = pcall(ui.document.getEPubCFIFromXPointer, ui.document, at.position)
                if ok and type(cfi) == "string" and cfi ~= "" then
                    at.cfi = cfi
                end
            end
        elseif ui.paging then
            at.fraction = ui.paging:getLastPercent()
            at.position = ui.paging:getLastProgress()
        end
        return at
    end
    if not DocSettings:hasSidecarFile(path) then
        return nil
    end
    local doc = DocSettings:open(path)
    local summary = doc:readSetting("summary")
    return {
        fraction = doc:readSetting("percent_finished"),
        position = doc:readSetting("last_xpointer") or doc:readSetting("last_page"),
        cfi = doc:readSetting("last_epubcfi"),
        status = type(summary) == "table" and summary.status or nil,
    }
end

function Shelfmark:sendProgress()
    local sent = self:table("sent")
    local seen = self:table("seen")
    for path, id in pairs(self:books()) do
        local at = self:position(path)
        if at and type(at.fraction) == "number" then
            local key = string.format("%.4f|%s", at.fraction, tostring(at.position))
            if sent[tostring(id)] ~= key then
                local ok, body, code = self:request("PUT", "/api/device/books/" .. id .. "/progress", JSON.encode({
                    fraction = at.fraction,
                    position = at.position and tostring(at.position) or nil,
                    cfi = type(at.cfi) == "string" and at.cfi ~= "" and at.cfi or nil,
                }))
                if not ok and (not code or code == 401) then
                    return false, body
                end
                if ok then
                    sent[tostring(id)] = key
                    local answer = self:decode(body)
                    if answer and type(answer.updated) == "string" then
                        seen[tostring(id)] = answer.updated
                    end
                end
            end
        end
    end
    return true
end

function Shelfmark:offerProgress(file, id)
    if not self:isOpen(file) then
        return
    end
    local ok, body, code = self:request("GET", "/api/device/books/" .. id .. "/progress", nil, nil, true)
    local remote = ok and code == 200 and self:decode(body)
    if not remote or type(remote.fraction) ~= "number" or type(remote.updated) ~= "string" then
        return
    end
    local seen = self:table("seen")
    if seen[tostring(id)] == remote.updated then
        return
    end
    seen[tostring(id)] = remote.updated
    settings:flush()
    local at = self:position(file)
    local here = at and type(at.fraction) == "number" and at.fraction or 0
    if math.abs(remote.fraction - here) < 0.01 then
        return
    end
    UIManager:show(ConfirmBox:new{
        text = T(_("Shelfmark has this book at %1 %, here it is at %2 %. Go there?"),
            math.floor(remote.fraction * 100 + 0.5), math.floor(here * 100 + 0.5)),
        ok_text = _("Go there"),
        ok_callback = function()
            if not self:isOpen(file) then
                return
            end
            if self.ui.rolling and type(remote.position) == "string" and remote.position:sub(1, 1) == "/" then
                self.ui:handleEvent(Event:new("GotoXPointer", remote.position))
            else
                self.ui:handleEvent(Event:new("GotoPercent", remote.fraction * 100))
            end
        end,
    })
end

function Shelfmark:onReaderReady()
    local file = self.ui.document and self.ui.document.file
    local id = file and self:books()[file]
    local last = settings:readSetting("last")
    if not id or not settings:nilOrTrue("auto") or not NetworkMgr:isConnected() then
        return
    end
    if type(last) ~= "table" or not last.ok then
        return
    end
    UIManager:scheduleIn(1, function()
        local ok, err = pcall(self.offerProgress, self, file, id)
        if not ok then
            logger.warn("Shelfmark: could not compare the position:", err)
        end
    end)
end

function Shelfmark:onCloseDocument()
    local file = self.ui.document and self.ui.document.file
    if not file or not self:books()[file] then
        return
    end
    if not settings:nilOrTrue("auto") or not NetworkMgr:isConnected() then
        return
    end
    UIManager:scheduleIn(3, function()
        self:sync(false)
    end)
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

function Shelfmark:annotations(path)
    if self:isOpen(path) then
        return self.ui.annotation and self.ui.annotation.annotations
    end
    if not DocSettings:hasSidecarFile(path) then
        return nil
    end
    return DocSettings:open(path):readSetting("annotations")
end

function Shelfmark:sendAnnotations()
    local marks = self:table("marks")
    for path, id in pairs(self:books()) do
        local list = self:annotations(path)
        if type(list) == "table" then
            local since = marks[tostring(id)] or 0
            local newest = since
            local batch = {}
            for _i, a in ipairs(list) do
                local created = epoch(a.datetime)
                local updated = epoch(a.datetime_updated) or created
                local position = type(a.pos0) == "string" and a.pos0 or (a.page ~= nil and tostring(a.page)) or nil
                if created and updated > since and a.pos0 and position and type(a.text) == "string" and a.text ~= "" then
                    table.insert(batch, {
                        datetime = a.datetime,
                        created = created,
                        updated = updated,
                        position = position,
                        cfi = type(a.epubcfi) == "string" and a.epubcfi or nil,
                        text = a.text,
                        note = type(a.note) == "string" and a.note or nil,
                        chapter = type(a.chapter) == "string" and a.chapter or nil,
                        color = type(a.color) == "string" and a.color or nil,
                    })
                    if updated > newest then
                        newest = updated
                    end
                end
            end
            for from = 1, #batch, 200 do
                local chunk = {}
                for i = from, math.min(from + 199, #batch) do
                    table.insert(chunk, batch[i])
                end
                local ok, err, code = self:request("POST", "/api/device/books/" .. id .. "/annotations",
                    JSON.encode({ annotations = chunk }))
                if not ok and (not code or code == 401) then
                    return false, err
                end
            end
            marks[tostring(id)] = newest
        end
    end
    return true
end

function Shelfmark:sendStats()
    local db = DataStorage:getSettingsDir() .. "/statistics.sqlite3"
    if lfs.attributes(db, "mode") ~= "file" then
        return true
    end
    local ids = {}
    local any = false
    for path, id in pairs(self:books()) do
        local md5
        if DocSettings:hasSidecarFile(path) then
            md5 = DocSettings:open(path):readSetting("partial_md5_checksum")
        end
        md5 = md5 or util.partialMD5(path)
        if md5 then
            ids[md5] = id
            any = true
        end
    end
    if not any then
        return true
    end
    local SQ3 = require("lua-ljsqlite3/init")
    for _round = 1, 20 do
        local since = settings:readSetting("stats_since") or 0
        local conn = SQ3.open(db, "ro")
        local stmt = conn:prepare([[
            SELECT book.md5, page, start_time, duration, total_pages
            FROM   page_stat_data
            JOIN   book ON book.id = page_stat_data.id_book
            WHERE  start_time > ?
            ORDER BY start_time
            LIMIT 1000;
        ]])
        local rows, count = stmt:reset():bind(since):resultset("i")
        stmt:close()
        conn:close()
        count = tonumber(count) or 0
        if count == 0 or not rows then
            return true
        end
        local sessions = {}
        local newest = since
        for i = 1, count do
            local id = ids[tostring(rows[1][i])]
            local start = tonumber(rows[3][i])
            if id then
                table.insert(sessions, {
                    book = id,
                    page = tonumber(rows[2][i]),
                    start = start,
                    duration = tonumber(rows[4][i]),
                    pages = tonumber(rows[5][i]),
                })
            end
            if start > newest then
                newest = start
            end
        end
        if #sessions > 0 then
            local ok, err, code = self:request("POST", "/api/device/stats", JSON.encode({ sessions = sessions }))
            if not ok and (not code or code == 401) then
                return false, err
            end
        end
        if newest == since then
            return true
        end
        settings:saveSetting("stats_since", newest)
        if count < 1000 then
            return true
        end
    end
    return true
end

function Shelfmark:showHighlight()
    if not settings:isTrue("sleep_highlight") then
        return
    end
    local ok, body, code = self:request("GET", "/api/device/highlight")
    local found = ok and code == 200 and self:decode(body)
    if not found or type(found.text) ~= "string" or found.text == "" then
        return
    end
    local text = found.text
    if #text > 400 then
        text = util.fixUtf8(text:sub(1, 400), "") .. "…"
    end
    local from = {}
    if type(found.title) == "string" and found.title ~= "" then
        table.insert(from, found.title)
    end
    if type(found.author) == "string" and found.author ~= "" then
        table.insert(from, found.author)
    end
    local message = "“" .. text .. "”"
    if #from > 0 then
        message = message .. "\n— " .. table.concat(from, ", ")
    end
    message = message:gsub("%%(%a)", "%% %1")
    G_reader_settings:saveSetting("screensaver_message", message)
    G_reader_settings:makeTrue("screensaver_show_message")
end

function Shelfmark:toggleHighlight()
    if settings:isTrue("sleep_highlight") then
        settings:makeFalse("sleep_highlight")
        local before = settings:readSetting("sleep_before")
        if type(before) == "table" then
            if before.message then
                G_reader_settings:saveSetting("screensaver_message", before.message)
            else
                G_reader_settings:delSetting("screensaver_message")
            end
            G_reader_settings:saveSetting("screensaver_show_message", before.show == true)
        end
        settings:delSetting("sleep_before")
    else
        settings:saveSetting("sleep_before", {
            message = G_reader_settings:readSetting("screensaver_message"),
            show = G_reader_settings:isTrue("screensaver_show_message"),
        })
        settings:makeTrue("sleep_highlight")
    end
    settings:flush()
end

function Shelfmark:oldFiles()
    local known = self:books()
    local files = {}
    util.findFiles(filemanagerutil.getHomeFolder(), function(path, name)
        if OLD[util.getFileNameSuffix(name):lower()] and name:sub(1, 1) ~= "." and not known[path] then
            table.insert(files, path)
        end
    end, true, 20000)
    return files
end

function Shelfmark:matchOld(files)
    local matches = {}
    for from = 1, #files, 500 do
        local asked = {}
        for i = from, math.min(from + 499, #files) do
            local path = files[i]
            local title, authors
            if self.ui.bookinfo then
                local ok, props = pcall(self.ui.bookinfo.getDocProps, self.ui.bookinfo, path, nil, true)
                if ok and type(props) == "table" then
                    title = type(props.title) == "string" and props.title or nil
                    authors = type(props.authors) == "string" and props.authors or nil
                end
            end
            local _dir, name = util.splitFilePathName(path)
            table.insert(asked, { key = i, title = title, authors = authors, name = name })
        end
        local ok, body = self:request("POST", "/api/device/match", JSON.encode({ files = asked }))
        if not ok then
            return nil, body
        end
        local answer = self:decode(body)
        if answer and type(answer.matches) == "table" then
            for _i, match in ipairs(answer.matches) do
                local path = files[tonumber(match.key) or 0]
                local id = tonumber(match.id)
                if path and id and type(match.name) == "string" then
                    table.insert(matches, { path = path, id = id, name = match.name })
                end
            end
        end
    end
    return matches
end

function Shelfmark:replaceOne(match, done)
    local old = match.path
    if self:isOpen(old) or lfs.attributes(old, "mode") ~= "file" then
        return "skipped"
    end
    for _i, other in ipairs(done) do
        if other == match.id then
            return "skipped"
        end
    end
    local fraction, summary
    if DocSettings:hasSidecarFile(old) then
        local doc = DocSettings:open(old)
        local notes = doc:readSetting("annotations")
        if type(notes) == "table" and #notes > 0 then
            return "kept"
        end
        fraction = doc:readSetting("percent_finished")
        summary = doc:readSetting("summary")
    end
    local dir = self:dir()
    local path
    for known, id in pairs(self:books()) do
        if id == match.id then
            path = known
        end
    end
    if not path then
        local name = match.name
        if name:find("/", 1, true) or name:sub(1, 1) == "." then
            name = "book-" .. match.id .. ".epub"
        end
        path = dir .. "/" .. util.getSafeFilename(name, dir)
        local part = dir .. "/.shelfmark-" .. match.id .. ".part"
        local got = self:request("GET", "/api/device/books/" .. match.id .. "/file", nil, part)
        if not got or (lfs.attributes(part, "size") or 0) == 0 or not os.rename(part, path) then
            os.remove(part)
            return "failed"
        end
        self:books()[path] = match.id
    end
    if type(fraction) == "number" and fraction > 0 and not DocSettings:hasSidecarFile(path) then
        local doc = DocSettings:open(path)
        doc:saveSetting("last_percent", fraction)
        doc:saveSetting("percent_finished", fraction)
        if type(summary) == "table" then
            doc:saveSetting("summary", summary)
        end
        doc:flush()
        if not DocSettings:hasSidecarFile(path) then
            return "failed"
        end
    end
    settings:flush()
    self:request("POST", "/api/device/books/" .. match.id .. "/adopted")
    if not FileManager:deleteFile(old, true) then
        return "failed"
    end
    table.insert(done, match.id)
    return "replaced"
end

function Shelfmark:replaceMatched(matches)
    if syncing then
        return
    end
    syncing = true
    local dir = self:dir()
    if lfs.attributes(dir, "mode") ~= "directory" then
        util.makePath(dir)
    end
    local counts = { replaced = 0, kept = 0, failed = 0, skipped = 0 }
    local done = {}
    local info
    for i, match in ipairs(matches) do
        if info then
            UIManager:close(info)
        end
        info = InfoMessage:new{ text = T(_("Replacing old files: %1 of %2…"), i, #matches) }
        UIManager:show(info)
        UIManager:forceRePaint()
        local ran, outcome = pcall(self.replaceOne, self, match, done)
        if not ran then
            logger.err("Shelfmark: could not replace", match.path, outcome)
            outcome = "failed"
        end
        counts[outcome] = (counts[outcome] or 0) + 1
        if outcome == "failed" and not NetworkMgr:isConnected() then
            break
        end
    end
    syncing = false
    settings:flush()
    if info then
        UIManager:close(info)
    end
    if FileManager.instance then
        FileManager.instance:onRefresh()
    end
    local lines = { T(_("%1 old files replaced with EPUBs."), counts.replaced) }
    if counts.kept > 0 then
        table.insert(lines, T(_("%1 kept because they have highlights."), counts.kept))
    end
    if counts.failed > 0 then
        table.insert(lines, T(_("%1 failed and were left alone."), counts.failed))
    end
    if counts.skipped > 0 then
        table.insert(lines, T(_("%1 skipped (open, or a second copy of the same book)."), counts.skipped))
    end
    UIManager:show(InfoMessage:new{ text = table.concat(lines, "\n") })
end

function Shelfmark:replaceOld()
    local files = self:oldFiles()
    if #files == 0 then
        UIManager:show(InfoMessage:new{ text = _("No .mobi, .azw, .azw3 or .prc files in the home folder.") })
        return
    end
    local info = InfoMessage:new{ text = T(_("Looking up %1 old files in Shelfmark…"), #files) }
    UIManager:show(info)
    UIManager:forceRePaint()
    local ran, matches, err = pcall(self.matchOld, self, files)
    UIManager:close(info)
    if not ran or not matches then
        if not ran then
            logger.err("Shelfmark: could not look up old files:", matches)
        end
        UIManager:show(InfoMessage:new{ text = ran and err or _("Could not look up the old files; see the log.") })
        return
    end
    if #matches == 0 then
        UIManager:show(InfoMessage:new{
            text = T(_("None of the %1 old files matches a book with an EPUB in Shelfmark."), #files),
        })
        return
    end
    UIManager:show(ConfirmBox:new{
        text = T(_("%1 of %2 old files match a book with an EPUB in Shelfmark.\n\nFor each one the EPUB is downloaded, the position reached in KOReader is carried over as a percentage, and only then the old file is deleted. Files with highlights are kept. Positions from the Kindle's own reader cannot be read and are not carried over.\n\nThis can take a while."), #matches, #files),
        ok_text = _("Replace"),
        ok_callback = function()
            UIManager:nextTick(function()
                self:replaceMatched(matches)
            end)
        end,
    })
end

function Shelfmark:finished(path)
    local at = self:position(path)
    return at ~= nil and (at.status == "complete" or at.fraction == 1)
end

function Shelfmark:delete(path, id)
    if self:isOpen(path) then
        return false
    end
    if lfs.attributes(path, "mode") == "file" and not FileManager:deleteFile(path, true) then
        return false
    end
    self:books()[path] = nil
    self:table("sent")[tostring(id)] = nil
    self:table("seen")[tostring(id)] = nil
    self:table("marks")[tostring(id)] = nil
    return true
end

function Shelfmark:inventory(result, act)
    local ids = {}
    for _path, id in pairs(self:books()) do
        table.insert(ids, id)
    end
    local body = #ids > 0 and JSON.encode({ books = ids }) or '{"books":[]}'
    local ok, answer = self:request("POST", "/api/device/inventory", body)
    if not ok then
        return false, answer
    end
    answer = self:decode(answer)
    if not act or not answer then
        return true
    end
    local unwanted = {}
    if type(answer.remove) == "table" then
        for _i, id in ipairs(answer.remove) do
            unwanted[tonumber(id) or 0] = true
        end
    end
    local gone = {}
    for path, id in pairs(self:books()) do
        if unwanted[id] or (answer.removeFinished == true and self:finished(path)) then
            table.insert(gone, { path = path, id = id })
        end
    end
    for _i, book in ipairs(gone) do
        if self:delete(book.path, book.id) then
            result.removed = result.removed + 1
        end
    end
    settings:flush()
    return true
end

function Shelfmark:run(result)
    self:forget()
    local ok, err = self:sendProgress()
    if not ok then
        return false, err
    end
    ok, err = self:sendAnnotations()
    if not ok then
        return false, err
    end
    local ran, sent
    ran, sent, err = pcall(self.sendStats, self)
    if not ran then
        logger.warn("Shelfmark: could not read the reading statistics:", sent)
    elseif not sent then
        return false, err
    end
    ok, err = self:inventory(result, true)
    if not ok then
        return false, err
    end
    ok, err = self:receive(result)
    if not ok then
        return false, err
    end
    if result.removed > 0 or result.received > 0 then
        ok, err = self:inventory(result, false)
        if not ok then
            return false, err
        end
    end
    self:showHighlight()
    return true
end

function Shelfmark:summary(result)
    if result.error then
        return result.error
    end
    local parts = { T(_("%1 new"), result.received) }
    if result.removed > 0 then
        table.insert(parts, T(_("%1 removed"), result.removed))
    end
    if result.failed > 0 then
        table.insert(parts, T(_("%1 failed"), result.failed))
    end
    return table.concat(parts, ", ")
end

function Shelfmark:sync(manual)
    if syncing then
        return
    end
    syncing = true
    local info
    if manual then
        info = InfoMessage:new{ text = _("Syncing with Shelfmark…") }
        UIManager:show(info)
        UIManager:forceRePaint()
    end
    local result = { received = 0, failed = 0, removed = 0 }
    local ran, ok, err = pcall(self.run, self, result)
    if not ran then
        logger.err("Shelfmark: sync stopped:", ok)
        result.error = _("The sync stopped with an error; see the log.")
    elseif not ok then
        result.error = err
    end
    syncing = false
    local text = self:summary(result)
    settings:saveSetting("last", { time = os.time(), text = text, ok = result.error == nil })
    settings:flush()
    if info then
        UIManager:close(info)
    end
    if (result.received > 0 or result.removed > 0) and FileManager.instance then
        FileManager.instance:onRefresh()
    end
    if manual or result.received > 0 or result.failed > 0 or result.removed > 0 then
        UIManager:show(InfoMessage:new{ text = T(_("Shelfmark: %1"), text), timeout = 4 })
    end
end

function Shelfmark:onShelfmarkSync()
    NetworkMgr:runWhenOnline(function()
        self:sync(true)
    end)
    return true
end

function Shelfmark:onNetworkConnected()
    if not settings:nilOrTrue("auto") or not self:server() or not self:token() then
        return
    end
    if os.time() - last_auto < AUTO_EVERY then
        return
    end
    last_auto = os.time()
    UIManager:scheduleIn(5, function()
        self:sync(false)
    end)
end

function Shelfmark:showStatus()
    local count = 0
    for _path in pairs(self:books()) do
        count = count + 1
    end
    local last = settings:readSetting("last")
    local lines = {
        T(_("Server: %1"), self:server() or _("not set")),
        T(_("Folder: %1"), self:dir()),
        T(_("Books from Shelfmark: %1"), count),
    }
    if type(last) == "table" then
        table.insert(lines, T(_("Last sync: %1"), os.date("%Y-%m-%d %H:%M", last.time)))
        table.insert(lines, tostring(last.text))
    else
        table.insert(lines, _("Not synced yet."))
    end
    UIManager:show(InfoMessage:new{ text = table.concat(lines, "\n") })
end

function Shelfmark:editServer()
    local dialog
    dialog = MultiInputDialog:new{
        title = _("Shelfmark server"),
        fields = {
            { text = self:server() or "", hint = _("Server address, https://…") },
            { text = self:token() or "", hint = _("Device token") },
        },
        buttons = {
            {
                {
                    text = _("Cancel"),
                    id = "close",
                    callback = function()
                        UIManager:close(dialog)
                    end,
                },
                {
                    text = _("Save"),
                    callback = function()
                        local fields = dialog:getFields()
                        local server = util.trim(fields[1]):gsub("/+$", "")
                        if not server:match("^https?://") then
                            UIManager:show(InfoMessage:new{
                                text = _("The address starts with http:// or https://."),
                            })
                            return
                        end
                        settings:saveSetting("server", server)
                        settings:saveSetting("token", util.trim(fields[2]))
                        settings:flush()
                        UIManager:close(dialog)
                    end,
                },
            },
        },
    }
    UIManager:show(dialog)
    dialog:onShowKeyboard()
end

function Shelfmark:addToMainMenu(menu_items)
    menu_items.shelfmark = {
        text = _("Shelfmark"),
        sorting_hint = "tools",
        sub_item_table = {
            {
                text = _("Sync now"),
                callback = function()
                    self:onShelfmarkSync()
                end,
            },
            {
                text = _("Sync when Wi-Fi connects"),
                checked_func = function()
                    return settings:nilOrTrue("auto")
                end,
                callback = function()
                    settings:flipNilOrTrue("auto")
                    settings:flush()
                end,
            },
            {
                text = _("Show a highlight on the sleep screen"),
                checked_func = function()
                    return settings:isTrue("sleep_highlight")
                end,
                callback = function()
                    self:toggleHighlight()
                end,
            },
            {
                text = _("Replace old Kindle files with EPUBs…"),
                keep_menu_open = true,
                callback = function()
                    NetworkMgr:runWhenOnline(function()
                        self:replaceOld()
                    end)
                end,
            },
            {
                text = _("Status"),
                keep_menu_open = true,
                callback = function()
                    self:showStatus()
                end,
            },
            {
                text = _("Server and device token"),
                keep_menu_open = true,
                callback = function()
                    self:editServer()
                end,
            },
        },
    }
end

return Shelfmark
