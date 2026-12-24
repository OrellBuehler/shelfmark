local ConfirmBox = require("ui/widget/confirmbox")
local DataStorage = require("datastorage")
local Device = require("device")
local Dispatcher = require("dispatcher")
local DocSettings = require("docsettings")
local Event = require("ui/event")
local FileManager = require("apps/filemanager/filemanager")
local InfoMessage = require("ui/widget/infomessage")
local JSON = require("json")
local LuaSettings = require("luasettings")
local MultiInputDialog = require("ui/widget/multiinputdialog")
local NetworkMgr = require("ui/network/manager")
local PluginShare = require("pluginshare")
local Trapper = require("ui/trapper")
local UIManager = require("ui/uimanager")
local WidgetContainer = require("ui/widget/container/widgetcontainer")
local filemanagerutil = require("apps/filemanager/filemanagerutil")
local http = require("socket.http")
local lfs = require("libs/libkoreader-lfs")
local ltn12 = require("ltn12")
local socket = require("socket")
local socketutil = require("socketutil")
local util = require("util")
local _ = require("gettext")
local ffiUtil = require("ffi/util")
local T = ffiUtil.template
local Browser = require("shelfmark_browser")
local Dictionaries = require("shelfmark_dictionaries")
local Files = require("shelfmark_files")
local Log = require("shelfmark_log")
local Ratings = require("shelfmark_ratings")
local Screens = require("shelfmark_screens")
local Shelves = require("shelfmark_shelves")

local logger = Log.logger

local AUTO_EVERY = 15 * 60
local FILE_TOTAL = 10 * 60
local OLD = { mobi = true, azw = true, azw3 = true, prc = true }
local TEXT_CHARS = 20000
local ANNOTATION_BYTES = 512 * 1024
local DETAILS = 5

local settings
local config
local syncing = false
local last_auto = 0
local kept_awake = false
local version = 0
local safe_sorts = false

local function unopened(ui)
    local info = ui.bookinfo
    local quiet = setmetatable({
        getDocProps = function(_, file, props)
            return info:getDocProps(file, props, true)
        end,
    }, { __index = info, __newindex = info })
    return setmetatable({ bookinfo = quiet }, { __index = ui, __newindex = ui })
end

local function keepClosed()
    local collates = require("ui/widget/booklist").collates
    local closed = {}
    for _i, name in ipairs({ "title", "authors", "series", "keywords", "rating" }) do
        local collate = collates[name]
        if collate and collate.item_func then
            if not collate.shelfmark then
                local item_func = collate.item_func
                collate.item_func = function(item, ui)
                    return item_func(item, ui and ui.bookinfo and unopened(ui) or ui)
                end
                collate.shelfmark = true
            end
            closed[name] = true
        end
    end
    safe_sorts = closed.title and closed.authors and closed.series
end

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
    Dispatcher:registerAction("shelfmark_browse", {
        category = "none",
        event = "ShelfmarkBrowse",
        title = _("Browse the Shelfmark library"),
        general = true,
    })
end

function Shelfmark:init()
    local closed, problem = pcall(keepClosed)
    if not closed then
        logger.warn("Shelfmark: could not keep sorting from opening books:", problem)
    end
    if not settings then
        settings = LuaSettings:open(DataStorage:getSettingsDir() .. "/shelfmark.lua")
    end
    Screens.hook(Shelfmark)
    if not config then
        local ok, found = pcall(dofile, (self.path or ".") .. "/config.lua")
        config = ok and type(found) == "table" and found or {}
        self:adoptConfig()
    end
    if version == 0 then
        local ok, meta = pcall(dofile, (self.path or ".") .. "/_meta.lua")
        version = ok and type(meta) == "table" and tonumber(meta.version) or 0
    end
    local logged, trouble = pcall(function()
        Log.begin(self, version)
        Log.opening(self.ui)
    end)
    if not logged then
        logger.warn("Shelfmark: could not write the log:", trouble)
    end
    if not syncing and settings:isTrue("awake") then
        self:awake(false)
    end
    if not syncing and type(settings:readSetting("moving")) == "table" then
        local resumed, trouble = pcall(Shelves.resume, self)
        if not resumed then
            logger.warn("Shelfmark: could not finish moving a book:", trouble)
        end
    end
    Ratings.hook(self)
    self:onDispatcherRegisterActions()
    self.ui.menu:registerToMainMenu(self)
end

function Shelfmark:onSuspend()
    Log.write("Going to sleep")
end

function Shelfmark:onResume()
    Log.write("Woke up")
end

function Shelfmark:onPowerOff()
    Log.finish()
end

function Shelfmark:onReboot()
    Log.finish()
end

function Shelfmark:adoptConfig()
    local token = type(config.token) == "string" and config.token or ""
    local server = type(config.server) == "string" and config.server or ""
    local known_token, known_server = settings:readSetting("config_token"), settings:readSetting("config_server")
    if known_token ~= nil or known_server ~= nil then
        if (token == "" and server == "") or (token == known_token and server == known_server) then
            return
        end
        settings:delSetting("token")
        settings:delSetting("server")
    end
    settings:saveSetting("config_token", token)
    settings:saveSetting("config_server", server)
    settings:flush()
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

function Shelfmark:setting(key)
    return settings:readSetting(key)
end

function Shelfmark:remember(key, value)
    if value == nil then
        settings:delSetting(key)
    else
        settings:saveSetting(key, value)
    end
end

function Shelfmark:save()
    settings:flush()
end

local function stem(path)
    return (path:match("[^/]*$"):gsub("%.[^.]*$", ""))
end

local function marker(at)
    return string.format("%.4f|%s", at.fraction, tostring(at.position))
end

function Shelfmark:unsent(id)
    for _i, name in ipairs({ "sent", "seen", "marks", "checked_progress", "checked_marks", "checked_finished", "rated",
        "checked_ratings" }) do
        self:table(name)[tostring(id)] = nil
    end
end

function Shelfmark:stamp(path)
    if self:isOpen(path) then
        return nil
    end
    local file = DocSettings:findSidecarFile(path)
    local attr = file and lfs.attributes(file)
    if not attr then
        return nil
    end
    return file .. " " .. attr.modification .. " " .. attr.size
end

function Shelfmark:holdBack(path, id)
    local at = self:position(path)
    if not at or type(at.fraction) ~= "number" then
        return
    end
    local ok, _body, code = self:request("GET", "/api/device/books/" .. id .. "/progress", nil, true)
    if not ok or code ~= 204 then
        self:table("sent")[tostring(id)] = marker(at)
    end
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

function Shelfmark:request(method, path, body, quick, mime)
    local server, token = self:server(), self:token()
    if not server or not token then
        return false, _("Set the server address and the device token first.")
    end
    local chunks = {}
    if quick then
        socketutil:set_timeout(4, 8)
    else
        socketutil:set_timeout(socketutil.LARGE_BLOCK_TIMEOUT, socketutil.LARGE_TOTAL_TIMEOUT)
    end
    local sink = socketutil.table_sink(chunks)
    local headers = {
        ["Authorization"] = "Bearer " .. token,
        ["X-Shelfmark"] = "1",
    }
    local source
    if body then
        headers["Content-Type"] = mime or "application/json"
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
    local answer = table.concat(chunks)
    Log.count(#(body or ""), #answer)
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
    return true, answer, code
end

function Shelfmark:fetch(path, part, text)
    local server, token = self:server(), self:token()
    if not server or not token then
        return false
    end
    local completed, outcome = Trapper:dismissableRunInSubprocess(function()
        local handle = io.open(part, "wb")
        if not handle then
            return "file"
        end
        socketutil:set_timeout(socketutil.FILE_BLOCK_TIMEOUT, FILE_TOTAL)
        local code, headers = socket.skip(1, http.request{
            url = server .. path,
            method = "GET",
            headers = {
                ["Authorization"] = "Bearer " .. token,
                ["X-Shelfmark"] = "1",
            },
            sink = socketutil.file_sink(handle),
        })
        socketutil:reset_timeout()
        if headers == nil then
            return "unreachable"
        end
        return tostring(code)
    end, text, true)
    Log.count(0, lfs.attributes(part, "size") or 0)
    if not completed then
        os.remove(part)
        return false, true
    end
    if outcome ~= "200" or (lfs.attributes(part, "size") or 0) == 0 then
        logger.warn("Shelfmark: GET", path, "ended with", outcome)
        os.remove(part)
        return false
    end
    return true
end

function Shelfmark:download(path, part, text)
    while true do
        local got, stopped = self:fetch(path, part, text)
        if not stopped then
            return got
        end
        if Trapper:confirm(_("Stop here? What was fetched so far is kept."), _("Continue"), _("Stop")) then
            return false, true
        end
    end
end

function Shelfmark:awake(on)
    if not Device:isKindle() then
        return
    end
    if on then
        if PluginShare.keepalive then
            return
        end
        kept_awake = true
        settings:makeTrue("awake")
        settings:flush()
        PluginShare.keepalive = true
        os.execute("lipc-set-prop com.lab126.powerd preventScreenSaver 1")
    elseif kept_awake or settings:isTrue("awake") then
        kept_awake = false
        settings:delSetting("awake")
        settings:flush()
        PluginShare.keepalive = nil
        os.execute("lipc-set-prop com.lab126.powerd preventScreenSaver 0")
    end
end

function Shelfmark:sweep()
    local dir = self:dir()
    if lfs.attributes(dir, "mode") ~= "directory" then
        return
    end
    local stale = {}
    for name in lfs.dir(dir) do
        if name:match("^%.shelfmark%-%d+%.part$") then
            table.insert(stale, dir .. "/" .. name)
        end
    end
    for _i, part in ipairs(stale) do
        os.remove(part)
    end
end

function Shelfmark:keep(folder)
    self:table("kept")[Files.clean(folder)] = true
end

function Shelfmark:hollow(dir, own)
    local kept = settings:readSetting("kept") or {}
    local names = {}
    for name in lfs.dir(dir) do
        if name ~= "." and name ~= ".." then
            names[name] = true
        end
    end
    local stems = {}
    for name in pairs(names) do
        if lfs.attributes(dir .. "/" .. name, "mode") == "file" and name:sub(1, 2) ~= "._" and name ~= ".DS_Store" then
            stems[name:gsub("%.[^.]*$", "")] = true
        end
    end
    local litter = {}
    for name in pairs(names) do
        local path = dir .. "/" .. name
        local mode = (lfs.symlinkattributes or lfs.attributes)(path, "mode")
        local stem = name:match("^(.*)%.sdr$")
        if mode == "directory" and stem and not stems[stem] and not names[stem] then
            if (own and stem ~= own) or kept[Files.clean(path)] then
                return nil
            end
            table.insert(litter, { path = path, dir = true })
        elseif mode == "file" and (name:sub(1, 2) == "._" or name == ".DS_Store") then
            table.insert(litter, { path = path })
        else
            return nil
        end
    end
    return litter
end

function Shelfmark:tidy(dir, own)
    dir = dir:gsub("/+$", "")
    local home = filemanagerutil.getHomeFolder():gsub("/+$", "")
    if dir == home or Files.clean(dir) == Files.clean(self:dir()) or dir:sub(1, #home + 1) ~= home .. "/" then
        return false
    end
    if home == Device.home_dir and dir:match("^(.*)/") == home then
        return false
    end
    if (lfs.symlinkattributes or lfs.attributes)(dir, "mode") ~= "directory" then
        return false
    end
    local litter = self:hollow(dir, own)
    if not litter then
        return false
    end
    for _i, entry in ipairs(litter) do
        if entry.dir then
            ffiUtil.purgeDir(entry.path)
        else
            os.remove(entry.path)
        end
    end
    return lfs.rmdir(dir) == true
end

function Shelfmark:prune(folder, file)
    local dir = self:dir():gsub("/+$", "")
    local own = file and stem(file) or ""
    folder = folder:gsub("/+$", "")
    while self:tidy(folder, own) do
        own = ""
        folder = folder:match("^(.*)/")
        if not folder or folder:sub(1, #dir + 1) ~= dir .. "/" then
            break
        end
    end
end

function Shelfmark:forget()
    local books = self:books()
    for path in pairs(books) do
        if lfs.attributes(path, "mode") ~= "file" then
            books[path] = nil
        end
    end
    local matched = self:table("matched")
    for path in pairs(matched) do
        if not books[path] then
            matched[path] = nil
        end
    end
    Files.forget()
    Shelves.forget(self)
end

function Shelfmark:drop(path, real)
    self:books()[path] = nil
    self:table("matched")[path] = nil
    Files.drop(path)
    Shelves.drop(self, real or path)
end

function Shelfmark:moved(from, to, real)
    for _i, key in ipairs({ "books", "matched" }) do
        local list = self:table(key)
        if list[from] ~= nil then
            list[to], list[from] = list[from], nil
        end
    end
    Files.rename(from, to)
    Shelves.rename(self, real or from, ffiUtil.realpath(to) or to)
end

function Shelfmark:link(path, id)
    local books, matched = self:books(), self:table("matched")
    for other, known in pairs(books) do
        if known == id and other ~= path then
            books[other] = nil
            matched[other] = nil
        end
    end
    books[path] = id
    matched[path] = nil
    Ratings.begin(self, path, id)
    settings:flush()
end

function Shelfmark:copyOf(id, name)
    local dir = Files.clean(self:dir()) .. "/"
    local suffix = util.getFileNameSuffix(name):lower()
    local matched = self:table("matched")
    for path, known in pairs(self:books()) do
        if known == id and not matched[path] and Files.clean(path):sub(1, #dir) == dir
            and util.getFileNameSuffix(path):lower() == suffix and lfs.attributes(path, "mode") == "file" then
            return path
        end
    end
end

function Shelfmark:receive(result)
    local ok, list = self:request("GET", "/api/device/pending")
    if not ok then
        return false, list
    end
    local wanted = {}
    for line in list:gmatch("[^\n]+") do
        local id, name = line:match("^(%d+)\t[^\t]*\t(.+)$")
        if id then
            table.insert(wanted, { id = id, name = name })
        end
    end
    if #wanted == 0 then
        return true
    end
    local dir = self:dir()
    if lfs.attributes(dir, "mode") ~= "directory" then
        util.makePath(dir)
    end
    self:hush()
    self:awake(true)
    for i, book in ipairs(wanted) do
        local id, name = book.id, book.name
        if name:find("/", 1, true) or name:sub(1, 1) == "." then
            name = "book-" .. id .. ".epub"
        end
        local path = self:copyOf(tonumber(id), name) or dir .. "/" .. util.getSafeFilename(name, dir)
        local part = dir .. "/.shelfmark-" .. id .. ".part"
        local got, stopped = self:download("/api/device/books/" .. id .. "/file", part,
            T(_("Shelfmark: fetching book %1 of %2…\nTap to stop."), i, #wanted))
        if stopped then
            result.stopped = true
            break
        end
        if got and os.rename(part, path) then
            self:link(path, tonumber(id))
            if not self:request("POST", "/api/device/books/" .. id .. "/done") then
                logger.warn("Shelfmark: could not confirm book", id)
            end
            result.received = result.received + 1
            Log.book("received", path)
        else
            os.remove(part)
            result.failed = result.failed + 1
            Log.book("failed", path)
        end
    end
    return true
end

function Shelfmark:get(id, name, text)
    id = tonumber(id)
    if not id then
        return nil
    end
    if syncing then
        UIManager:show(InfoMessage:new{ text = _("A sync is running. Try again when it has finished."), timeout = 4 })
        return nil
    end
    syncing = true
    Log.write("Fetching " .. tostring(name))
    local ran, path, stopped = pcall(self.bring, self, id, name, text)
    self:awake(false)
    syncing = false
    if not ran then
        logger.warn("Shelfmark: could not fetch book", id, path)
        return nil
    end
    pcall(Files.save)
    return path, stopped
end

function Shelfmark:bring(id, name, text)
    for path, known in pairs(self:books()) do
        if known == id and lfs.attributes(path, "mode") == "file" then
            self:request("POST", "/api/device/books/" .. id .. "/adopted", nil, true)
            return path
        end
    end
    if type(name) ~= "string" or name == "" or name:find("/", 1, true) or name:sub(1, 1) == "." then
        name = "book-" .. id .. ".epub"
    end
    local dir = self:dir()
    if lfs.attributes(dir, "mode") ~= "directory" then
        util.makePath(dir)
    end
    local folder = Shelves.place(self, id)
    util.makePath(folder)
    if lfs.attributes(folder, "mode") ~= "directory" then
        folder = dir
    end
    local path = folder .. "/" .. util.getSafeFilename(name, folder)
    local part = dir .. "/.shelfmark-" .. id .. ".part"
    self:awake(true)
    local got, stopped = self:download("/api/device/books/" .. id .. "/file", part, text)
    if stopped or not got or not os.rename(part, path) then
        os.remove(part)
        if folder:sub(1, #Files.clean(dir) + 1) == Files.clean(dir) .. "/" then
            self:prune(folder)
        end
        return nil, stopped or nil
    end
    self:link(path, id)
    if not self:request("POST", "/api/device/books/" .. id .. "/adopted") then
        logger.warn("Shelfmark: could not confirm book", id)
    end
    if FileManager.instance then
        FileManager.instance:onRefresh()
    end
    return path
end

local function shows(ui, path)
    local file = ui and ui.document and ui.document.file
    if not file then
        return false
    end
    if file == path then
        return true
    end
    local real = ffiUtil.realpath(path)
    return real ~= nil and ffiUtil.realpath(file) == real
end

function Shelfmark:isOpen(path)
    local reader = package.loaded["apps/reader/readerui"]
    if reader and shows(reader.instance, path) then
        return reader.instance
    end
    if shows(self.ui, path) then
        return self.ui
    end
    return nil
end

function Shelfmark:position(path)
    local ui = self:isOpen(path)
    if ui then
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

function Shelfmark:sendProgress(result)
    local sent = self:table("sent")
    local seen = self:table("seen")
    local checked = self:table("checked_progress")
    for path, id in pairs(self:books()) do
        local stamp = self:stamp(path)
        if not stamp or checked[tostring(id)] ~= stamp then
            local at = self:position(path)
            local told = true
            if at and type(at.fraction) == "number" then
                local key = marker(at)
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
                        Log.book("progress", path, math.floor(at.fraction * 100 + 0.5) .. " %")
                        sent[tostring(id)] = key
                        local answer = self:decode(body)
                        if answer and type(answer.updated) == "string" then
                            seen[tostring(id)] = answer.updated
                        end
                    elseif code ~= 404 then
                        told = false
                        result.held[id] = true
                    end
                end
            end
            checked[tostring(id)] = told and stamp or nil
        end
    end
    return true
end

function Shelfmark:reaches(position)
    local document = self.ui.document
    if type(position) ~= "string" or position:sub(1, 1) ~= "/" or not self.ui.rolling then
        return false
    end
    if not document.isXPointerInDocument then
        return true
    end
    local ok, found = pcall(document.isXPointerInDocument, document, position)
    return not ok or found
end

function Shelfmark:offerProgress(file, id)
    if not self:isOpen(file) then
        return
    end
    local ok, body, code = self:request("GET", "/api/device/books/" .. id .. "/progress", nil, true)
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
            if self:reaches(remote.position) then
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
    local ui = self:isOpen(path)
    if ui then
        return ui.annotation and ui.annotation.annotations
    end
    if not DocSettings:hasSidecarFile(path) then
        return nil
    end
    return DocSettings:open(path):readSetting("annotations")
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

function Shelfmark:sendAnnotations(result)
    local marks = self:table("marks")
    local checked = self:table("checked_marks")
    for path, id in pairs(self:books()) do
        local stamp = self:stamp(path)
        if not stamp or checked[tostring(id)] ~= stamp then
            local list = self:annotations(path)
            local told = true
            if type(list) == "table" then
                local since = marks[tostring(id)] or 0
                local newest = since
                local bodies, parts, size = {}, {}, 0
                local count = 0
                local function close()
                    if #parts > 0 then
                        table.insert(bodies, '{"annotations":[' .. table.concat(parts, ",") .. "]}")
                        parts, size = {}, 0
                    end
                end
                for _i, a in ipairs(list) do
                    local created = epoch(a.datetime)
                    local updated = epoch(a.datetime_updated) or created
                    local position = type(a.pos0) == "string" and a.pos0 or (a.page ~= nil and tostring(a.page)) or nil
                    local text = created and updated > since and a.pos0 and position and clean(a.text)
                    if text and text ~= "" then
                        local encoded = JSON.encode({
                            datetime = a.datetime,
                            created = created,
                            updated = updated,
                            position = position,
                            cfi = type(a.epubcfi) == "string" and a.epubcfi or nil,
                            text = text,
                            note = clean(a.note),
                            chapter = clean(a.chapter),
                            color = type(a.color) == "string" and a.color or nil,
                        })
                        if #parts == 200 or size + #encoded > ANNOTATION_BYTES then
                            close()
                        end
                        table.insert(parts, encoded)
                        size = size + #encoded + 1
                        count = count + 1
                        if updated > newest then
                            newest = updated
                        end
                    end
                end
                close()
                for _i, body in ipairs(bodies) do
                    local ok, err, code = self:request("POST", "/api/device/books/" .. id .. "/annotations", body)
                    if not ok and (not code or code == 401) then
                        return false, err
                    end
                    told = told and (ok or code == 404)
                end
                if told then
                    if count > 0 then
                        Log.book("highlights", path, tostring(count))
                    end
                    marks[tostring(id)] = newest
                else
                    result.held[id] = true
                end
            end
            checked[tostring(id)] = told and stamp or nil
        end
    end
    return true
end

function Shelfmark:sendStats()
    local db = DataStorage:getSettingsDir() .. "/statistics.sqlite3"
    if lfs.attributes(db, "mode") ~= "file" then
        return true
    end
    local ids
    local function digests()
        local found = {}
        for path, id in pairs(self:books()) do
            local md5
            if DocSettings:hasSidecarFile(path) then
                md5 = DocSettings:open(path):readSetting("partial_md5_checksum")
            end
            md5 = md5 or util.partialMD5(path)
            if md5 then
                found[md5] = id
            end
        end
        return found
    end
    local SQ3 = require("lua-ljsqlite3/init")
    for _round = 1, 20 do
        local since = settings:readSetting("stats_from") or 0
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
        ids = ids or digests()
        local sessions = {}
        local newest = since
        for i = 1, count do
            local start = tonumber(rows[3][i])
            table.insert(sessions, {
                book = ids[tostring(rows[1][i])] or 0,
                page = tonumber(rows[2][i]),
                start = start,
                duration = tonumber(rows[4][i]),
                pages = tonumber(rows[5][i]),
            })
            if start > newest then
                newest = start
            end
        end
        if #sessions > 0 then
            local ok, err, code = self:request("POST", "/api/device/stats", JSON.encode({ sessions = sessions }))
            if not ok and (not code or code == 401) then
                return false, err
            end
            if not ok and code >= 500 then
                return true
            end
        end
        if newest == since then
            return true
        end
        settings:saveSetting("stats_from", newest)
        if count < 1000 then
            return true
        end
    end
    return true
end

local GOALS = {
    { "booksYear", "simpleui_reading_goal", 12 },
    { "secondsMonth", "simpleui_monthly_reading_goal_secs", 0 },
    { "secondsDay", "simpleui_daily_reading_goal_secs", 0 },
    { "pagesDay", "simpleui_daily_pages_goal", 0 },
    { "daysWeek", "simpleui_weekly_days_goal", 0 },
}

function Shelfmark:goalStore()
    local live = package.loaded["infra/sui_store"]
    if type(live) == "table" and live.readSetting and live.saveSetting then
        return live
    end
    local file = DataStorage:getSettingsDir() .. "/simpleui/sui_settings.lua"
    if lfs.attributes(file, "mode") == "file" then
        return LuaSettings:open(file)
    end
end

function Shelfmark:finishedBooks()
    local told = self:table("finished_sent")
    local found = {}
    for path, id in pairs(self:books()) do
        if not told[tostring(id)] and self:complete(path, id) then
            local date
            if not self:isOpen(path) and DocSettings:hasSidecarFile(path) then
                local summary = DocSettings:open(path):readSetting("summary")
                date = type(summary) == "table" and summary.modified or nil
            end
            if type(date) ~= "string" or not date:match("^%d%d%d%d%-%d%d%-%d%d$") then
                date = os.date("%Y-%m-%d")
            end
            table.insert(found, { book = id, date = date, path = path })
        end
    end
    return found
end

function Shelfmark:syncReading(result)
    local store = self:goalStore()
    local agreed = settings:readSetting("goals")
    result.finishing = self:finishedBooks()
    local paths = {}
    for _i, done in ipairs(result.finishing) do
        paths[done.book], done.path = done.path, nil
    end
    result.rating = Ratings.collect(self)
    local body = { finished = result.finishing, ratings = Ratings.body(result.rating) }
    local device = {}
    if store then
        local changed = {}
        local any = false
        for _i, goal in ipairs(GOALS) do
            local value = math.floor(tonumber(store:readSetting(goal[2])) or goal[3])
            device[goal[1]] = value
            if type(agreed) ~= "table" or agreed[goal[1]] ~= value then
                changed[goal[1]] = value
                any = true
            end
        end
        if type(agreed) ~= "table" then
            body.goals = device
            body.initial = true
        elseif any then
            body.goals = changed
        end
    end
    if #body.finished == 0 then
        body.finished = nil
    end
    local ok, answer, code = self:request("POST", "/api/device/reading", next(body) and JSON.encode(body) or "{}")
    if not ok then
        if not code or code == 401 then
            return false, answer
        end
        if code ~= 404 then
            for _i, done in ipairs(body.finished or {}) do
                result.held[done.book] = true
            end
            for _i, rated in ipairs(result.rating) do
                result.held[rated.book] = true
            end
        end
        return true
    end
    local told = self:table("finished_sent")
    for _i, done in ipairs(body.finished or {}) do
        told[tostring(done.book)] = true
        Log.book("finished", paths[done.book], done.date)
    end
    local found = self:decode(answer)
    if found and found.rated then
        Ratings.sent(self, result.rating)
    end
    if not store or not found or type(found.goals) ~= "table" then
        return true
    end
    local next_agreed = {}
    local wrote = false
    for _i, goal in ipairs(GOALS) do
        local value = tonumber(found.goals[goal[1]])
        if value then
            value = math.floor(value)
            next_agreed[goal[1]] = value
            if device[goal[1]] ~= value then
                store:saveSetting(goal[2], value)
                wrote = true
            end
        else
            next_agreed[goal[1]] = device[goal[1]]
        end
    end
    settings:saveSetting("goals", next_agreed)
    if wrote then
        if store.flush then
            store:flush()
        end
        pcall(function()
            local stats = package.loaded["infra/stats/sui_stats_provider"]
            if stats then
                stats.invalidate()
            end
            local screens = package.loaded["engines/sui_screen_engine"]
            if screens then
                screens.refreshAllLiveImmediate(false)
            end
        end)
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

function Shelfmark:replaceOne(match, done, text)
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
    local matched = self:table("matched")
    local path, fetched
    for known, id in pairs(self:books()) do
        if id == match.id and not matched[known] and util.getFileNameSuffix(known):lower() == "epub"
            and lfs.attributes(known, "mode") == "file" then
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
        local got, stopped = self:download("/api/device/books/" .. match.id .. "/file", part, text)
        if stopped then
            return "stopped"
        end
        if not got or not os.rename(part, path) then
            os.remove(part)
            return "failed"
        end
        self:link(path, match.id)
        fetched = true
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
    if fetched then
        self:unsent(match.id)
        self:holdBack(path, match.id)
    end
    settings:flush()
    self:request("POST", "/api/device/books/" .. match.id .. "/adopted")
    local real = ffiUtil.realpath(old)
    if not FileManager:deleteFile(old, true) then
        return "failed"
    end
    self:drop(old, real)
    self:tidy((util.splitFilePathName(old)), stem(old))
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
    local stopped = false
    local ran, err = pcall(function()
        self:sweep()
        self:awake(true)
        local done = {}
        for i, match in ipairs(matches) do
            local text = T(_("Replacing old files: %1 of %2…\nTap to stop."), i, #matches)
            local worked, outcome = pcall(self.replaceOne, self, match, done, text)
            if not worked then
                logger.err("Shelfmark: could not replace", match.path, outcome)
                outcome = "failed"
            end
            if outcome == "stopped" then
                stopped = true
                break
            end
            counts[outcome] = (counts[outcome] or 0) + 1
            if outcome == "failed" and not NetworkMgr:isConnected() then
                break
            end
        end
    end)
    if not ran then
        logger.err("Shelfmark: replacing stopped:", err)
    end
    self:awake(false)
    syncing = false
    settings:flush()
    if FileManager.instance then
        FileManager.instance:onRefresh()
    end
    local lines = {}
    if stopped then
        table.insert(lines, _("Stopped by you."))
    end
    table.insert(lines, T(_("%1 old files replaced with EPUBs."), counts.replaced))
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
                Trapper:wrap(function()
                    self:replaceMatched(matches)
                end)
            end)
        end,
    })
end

function Shelfmark:finished(path)
    local at = self:position(path)
    return at ~= nil and (at.status == "complete" or at.fraction == 1)
end

function Shelfmark:complete(path, id)
    local checked = self:table("checked_finished")
    local stamp = self:stamp(path)
    if stamp and checked[tostring(id)] == stamp then
        return false
    end
    if self:finished(path) then
        return true
    end
    checked[tostring(id)] = stamp
    return false
end

function Shelfmark:delete(path, id)
    if self:isOpen(path) then
        return false
    end
    local real = ffiUtil.realpath(path)
    if lfs.attributes(path, "mode") == "file" then
        if not FileManager:deleteFile(path, true) then
            return false
        end
        local own = Files.clean(self:dir()) .. "/"
        if Files.clean(path):sub(1, #own) == own then
            self:prune((util.splitFilePathName(path)), path)
        end
    end
    self:drop(path, real)
    Log.book("removed", path)
    if id then
        self:unsent(id)
    end
    return true
end

function Shelfmark:inventory(result, act)
    local matched = self:table("matched")
    local fresh = result.linked or {}
    local ids = {}
    for path, id in pairs(self:books()) do
        if not (act and matched[path] and fresh[path]) then
            table.insert(ids, id)
        end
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
    local held = result.held or {}
    for path, id in pairs(self:books()) do
        if not held[id] and not (matched[path] and fresh[path])
            and (unwanted[id] or (answer.removeFinished == true and not matched[path] and self:complete(path, id))) then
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

function Shelfmark:sendState()
    local state = { plugin = version, model = Device.model }
    local power = Device:getPowerDevice()
    if power then
        state.battery = power:getCapacity()
        state.charging = power:isCharging() and true or false
    end
    local ok, Version = pcall(require, "version")
    if ok and Version.getShortVersion then
        state.koreader = Version:getShortVersion()
    end
    local usage = util.diskUsage(filemanagerutil.getHomeFolder())
    if type(usage) == "table" then
        state.free = usage.available
        state.total = usage.total
    end
    if NetworkMgr.getCurrentNetwork then
        local network = NetworkMgr:getCurrentNetwork()
        if type(network) == "table" and type(network.ssid) == "string" then
            state.wifi = network.ssid
        end
    end
    local count = 0
    for _path in pairs(self:books()) do
        count = count + 1
    end
    state.books = count
    for key, value in pairs(Log.facts()) do
        state[key] = value
    end
    self:request("POST", "/api/device/state", JSON.encode(state))
end

function Shelfmark:update()
    if not settings:nilOrTrue("update") or not self.path then
        return false
    end
    local ok, body, code = self:request("GET", "/api/device/plugin")
    local found = ok and code == 200 and self:decode(body)
    if not found or type(found.version) ~= "number" or found.version <= version or type(found.files) ~= "table" then
        return false
    end
    local has, sha2 = pcall(require, "ffi/sha2")
    if not has or type(sha2.sha256) ~= "function" then
        return false
    end
    local fresh = {}
    local last = {}
    for _i, file in ipairs(found.files) do
        local name = file.name
        if type(name) ~= "string" or type(file.sha256) ~= "string" or name == "config.lua"
            or not (name:match("^[%w_]+%.lua$") or name == "README.txt") then
            return false
        end
        local got, text = self:request("GET", "/api/device/plugin/" .. name)
        if not got or sha2.sha256(text) ~= file.sha256:lower() then
            logger.warn("Shelfmark: the update's", name, "did not arrive intact")
            return false
        end
        if name == "main.lua" or name == "_meta.lua" then
            last[name] = { name = name, text = text }
        else
            table.insert(fresh, { name = name, text = text })
        end
    end
    if not last["main.lua"] then
        return false
    end
    table.insert(fresh, last["main.lua"])
    table.insert(fresh, last["_meta.lua"])
    local written = true
    for _i, file in ipairs(fresh) do
        local handle = io.open(self.path .. "/" .. file.name .. ".new", "wb")
        if handle then
            written = handle:write(file.text) and written
            written = handle:close() and written
        else
            written = false
        end
    end
    for _i, file in ipairs(fresh) do
        local new = self.path .. "/" .. file.name .. ".new"
        if not written or not os.rename(new, self.path .. "/" .. file.name) then
            written = false
            os.remove(new)
        end
    end
    if not written then
        return false
    end
    version = found.version
    return true
end

local SHOWS, BACKGROUNDS, SORTS = Screens.SHOWS, Screens.BACKGROUNDS, Screens.SORTS
local VIEWS, LAYOUTS, COLLECTIONS, SHOWN = Screens.VIEWS, Screens.LAYOUTS, Screens.COLLECTIONS, Screens.SHOWN

local function flag(value)
    return type(value) == "boolean"
end

local function within(value, low, high)
    return type(value) == "number" and value >= low and value <= high
end

local function intact(path, sha256)
    local has, sha2 = pcall(require, "ffi/sha2")
    if not has or type(sha2.sha256) ~= "function" then
        return false
    end
    local handle = io.open(path, "rb")
    if not handle then
        return false
    end
    local data = handle:read("*a")
    handle:close()
    return data ~= nil and sha2.sha256(data) == sha256:lower()
end

function Shelfmark:pictures(list)
    local dir = Screens.picturesDir()
    local there = lfs.attributes(dir, "mode") == "directory"
    local wanted, paths = {}, {}
    if type(list) ~= "table" then
        list = {}
    end
    if #list > 0 and not there then
        if not lfs.mkdir(dir) then
            return nil
        end
        there = true
    end
    for _i, picture in ipairs(list) do
        local name = picture.name
        if type(picture.id) ~= "number" or type(name) ~= "string" or type(picture.sha256) ~= "string"
            or not name:match("^%d+%.%a+$") then
            return nil
        end
        local path = dir .. "/" .. name
        if not intact(path, picture.sha256) then
            local part = dir .. "/.shelfmark-" .. name .. ".part"
            local got = self:download(
                "/api/device/wallpapers/" .. string.format("%d", picture.id), part, _("Fetching a wallpaper…"))
            if not got or not intact(part, picture.sha256) or not os.rename(part, path) then
                os.remove(part)
                return nil
            end
        end
        wanted[name] = true
        paths[picture.id] = path
    end
    if there then
        local stale = {}
        for name in lfs.dir(dir) do
            if name ~= "." and name ~= ".." and not wanted[name] then
                table.insert(stale, name)
            end
        end
        for _i, name in ipairs(stale) do
            os.remove(dir .. "/" .. name)
        end
    end
    return { dir = dir, paths = paths }
end

function Shelfmark:pendingView()
    local view = settings:readSetting("pending_view")
    local manager = FileManager.instance
    if not view or not manager then
        return
    end
    settings:delSetting("pending_view")
    settings:flush()
    if VIEWS[view] then
        manager:onSetDisplayMode(view)
    end
end

function Shelfmark:apply(found, pictures)
    local restart = false
    local sleep, library, reading, device = found.sleep, found.library, found.reading, found.device
    local files = found.files
    if type(files) == "table" then
        if LAYOUTS[files.folders] then
            settings:saveSetting("folders", files.folders)
        end
        if COLLECTIONS[files.collections] then
            settings:saveSetting("collections", files.collections)
        end
    end
    if type(sleep) == "table" then
        local kind = SHOWS[sleep.show]
        if kind == "document_cover" then
            local path = pictures.paths[sleep.wallpaper]
            if path then
                G_reader_settings:saveSetting("screensaver_document_cover", path)
                G_reader_settings:saveSetting("screensaver_type", kind)
            end
        elseif kind == "random_image" then
            if next(pictures.paths) then
                G_reader_settings:saveSetting("screensaver_dir", pictures.dir)
                G_reader_settings:saveSetting("screensaver_type", kind)
            end
        elseif kind then
            G_reader_settings:saveSetting("screensaver_type", kind)
        end
        if sleep.message == "none" then
            settings:makeFalse("sleep_highlight")
            settings:delSetting("sleep_before")
            G_reader_settings:makeFalse("screensaver_show_message")
        elseif sleep.message == "text" and type(sleep.text) == "string" and #sleep.text <= 2000 then
            settings:makeFalse("sleep_highlight")
            settings:delSetting("sleep_before")
            G_reader_settings:saveSetting("screensaver_message", sleep.text)
            G_reader_settings:makeTrue("screensaver_show_message")
        elseif sleep.message == "highlight" and not settings:isTrue("sleep_highlight") then
            settings:saveSetting("sleep_before", {
                message = G_reader_settings:readSetting("screensaver_message"),
                show = G_reader_settings:isTrue("screensaver_show_message"),
            })
            settings:makeTrue("sleep_highlight")
        end
        if BACKGROUNDS[sleep.background] then
            G_reader_settings:saveSetting("screensaver_img_background", sleep.background)
        end
        if sleep.fit == "stretch" then
            G_reader_settings:makeTrue("screensaver_stretch_images")
            G_reader_settings:delSetting("screensaver_stretch_limit_percentage")
        elseif sleep.fit == "fit" then
            G_reader_settings:makeFalse("screensaver_stretch_images")
        end
    end
    if type(library) == "table" then
        local FileChooser = require("ui/widget/filechooser")
        for _i, mode in ipairs(SHOWN) do
            local value = library[mode[1]]
            if flag(value) then
                FileChooser[mode[2]] = value
                G_reader_settings:saveSetting(mode[2], value)
            end
        end
        if SORTS[library.sort] then
            G_reader_settings:saveSetting("collate", library.sort)
        end
        if flag(library.reverse) then
            G_reader_settings:saveSetting("reverse_collate", library.reverse or nil)
        end
        if VIEWS[library.view] then
            settings:saveSetting("pending_view", library.view)
        end
        local manager = FileManager.instance
        if manager and manager.file_chooser then
            if manager.file_chooser.clearSortingCache then
                manager.file_chooser:clearSortingCache()
            end
            self:pendingView()
            manager:onRefresh()
        end
    end
    if type(reading) == "table" then
        if type(reading.font) == "string" and reading.font ~= "" and #reading.font <= 64 then
            G_reader_settings:saveSetting("cre_font", reading.font)
        end
        if within(reading.size, 12, 44) then
            G_reader_settings:saveSetting("copt_font_size", reading.size)
        end
        if within(reading.spacing, 70, 200) then
            G_reader_settings:saveSetting("copt_line_spacing", math.floor(reading.spacing))
        end
        if within(reading.margin, 0, 100) then
            local margin = math.floor(reading.margin)
            G_reader_settings:saveSetting("copt_h_page_margins", { margin, margin })
            G_reader_settings:saveSetting("copt_t_page_margin", margin)
            G_reader_settings:saveSetting("copt_b_page_margin", margin)
        end
        if flag(reading.night) then
            UIManager:broadcastEvent(Event:new("SetNightMode", reading.night))
        end
        if flag(reading.clock12) then
            G_reader_settings:saveSetting("twelve_hour_clock", reading.clock12)
        end
    end
    if type(device) == "table" then
        if within(device.suspend, 1, 240) then
            local seconds = math.floor(device.suspend) * 60
            if G_reader_settings:readSetting("auto_suspend_timeout_seconds") ~= seconds then
                G_reader_settings:saveSetting("auto_suspend_timeout_seconds", seconds)
                restart = true
            end
        end
        if type(device.language) == "string" and #device.language <= 10 and device.language:match("^%a%a[%a_]*$")
            and G_reader_settings:readSetting("language") ~= device.language then
            G_reader_settings:saveSetting("language", device.language)
            restart = true
        end
        local power = Device:getPowerDevice()
        if power and Device:hasFrontlight() and within(device.light, 0, 100) then
            if device.light == 0 then
                power:turnOffFrontlight()
            else
                local span = power.fl_max - power.fl_min
                power:setIntensity(power.fl_min + math.max(1, math.floor(device.light / 100 * span + 0.5)))
            end
            if power.updateResumeFrontlightState then
                power:updateResumeFrontlightState()
            end
        end
        if power and Device:hasNaturalLight() and within(device.warmth, 0, 100) then
            power:setWarmth(math.floor(device.warmth))
        end
    end
    return restart
end

function Shelfmark:applySettings()
    self:pendingView()
    local ok, body, code = self:request("GET", "/api/device/settings" .. (safe_sorts and "?sorts=safe" or ""))
    local found = ok and code == 200 and self:decode(body)
    if ok and code == 204 then
        Dictionaries.forget(self)
    end
    if not found or type(found.settings) ~= "table" or type(found.updated) ~= "number"
        or type(found.profile) ~= "number" then
        return false
    end
    local key = string.format("%d:%d", found.profile, found.updated)
    local told = string.format('{"updated":%d}', found.updated)
    local taken, why = pcall(Dictionaries.take, self, key, found.settings.dictionaries)
    if not taken then
        logger.warn("Shelfmark: could not read the chosen dictionaries:", why)
    end
    if settings:readSetting("profile") == key then
        if found.applied ~= found.updated then
            self:request("POST", "/api/device/settings/applied", told)
        end
        return false
    end
    local pictures = self:pictures(found.wallpapers)
    if not pictures then
        return false
    end
    local ran, restart = pcall(self.apply, self, found.settings, pictures)
    if not ran then
        logger.warn("Shelfmark: could not apply the reader settings:", restart)
        return false
    end
    settings:saveSetting("profile", key)
    settings:flush()
    G_reader_settings:flush()
    self:request("POST", "/api/device/settings/applied", told)
    return true, restart
end

function Shelfmark:hollowFolders()
    local home = filemanagerutil.getHomeFolder():gsub("/+$", "")
    local own = self:dir()
    local found = {}
    local function walk(dir, depth)
        if depth > 8 then
            return
        end
        local dirs = {}
        for name in lfs.dir(dir) do
            local path = dir .. "/" .. name
            if name:sub(1, 1) ~= "." and not name:match("%.sdr$") and path ~= own
                and lfs.attributes(path, "mode") == "directory" then
                table.insert(dirs, path)
            end
        end
        for _i, path in ipairs(dirs) do
            walk(path, depth + 1)
            if self:hollow(path) then
                table.insert(found, path)
            end
        end
    end
    walk(home, 0)
    return found
end

function Shelfmark:removeEmpty()
    pcall(Shelves.recover, self)
    local home = filemanagerutil.getHomeFolder():gsub("/+$", "")
    if home == Device.home_dir then
        UIManager:show(InfoMessage:new{
            text = _("The home folder is the whole device. Set the folder with your books as home folder first."),
        })
        return
    end
    local found = self:hollowFolders()
    if #found == 0 then
        UIManager:show(InfoMessage:new{ text = _("No folders without books in the home folder.") })
        return
    end
    local names = {}
    for i = 1, math.min(#found, 8) do
        local _dir, name = util.splitFilePathName(found[i])
        table.insert(names, name)
    end
    if #found > 8 then
        table.insert(names, "…")
    end
    UIManager:show(ConfirmBox:new{
        text = T(_("%1 folders in the home folder hold no books:\n%2\n\nRemove them? Leftover data folders of deleted books in them go too."),
            #found, table.concat(names, "\n")),
        ok_text = _("Remove"),
        ok_callback = function()
            local removed = 0
            for _round = 1, 8 do
                local before = removed
                for _i, dir in ipairs(self:hollowFolders()) do
                    if self:tidy(dir) then
                        removed = removed + 1
                    end
                end
                if removed == before then
                    break
                end
            end
            if FileManager.instance then
                FileManager.instance:onRefresh()
            end
            UIManager:show(InfoMessage:new{ text = T(_("%1 folders removed."), removed) })
        end,
    })
end

function Shelfmark:listFiles(result)
    if not settings:nilOrTrue("report_files") then
        if settings:isTrue("listed") then
            local ok, _body, code = self:request("DELETE", "/api/device/files", nil, true)
            if ok or code == 404 or code == 405 then
                settings:delSetting("listed")
                settings:flush()
            end
        end
        return true
    end
    local ran, ok, err = pcall(Files.sync, self, result)
    if not ran then
        logger.warn("Shelfmark: could not list the books on the device:", ok)
        return true
    end
    return ok, err
end

function Shelfmark:run(result)
    Log.step("prepare")
    local recovered, trouble = pcall(Shelves.recover, self)
    if not recovered then
        logger.warn("Shelfmark: could not finish moving a book:", trouble)
    end
    self:forget()
    self:sweep()
    Log.step("state")
    local told, why = pcall(self.sendState, self)
    if not told then
        logger.warn("Shelfmark: could not report the device state:", why)
    end
    Log.step("files")
    local ok, err = self:listFiles(result)
    if not ok then
        return false, err
    end
    result.held = {}
    Log.step("progress")
    ok, err = self:sendProgress(result)
    if not ok then
        return false, err
    end
    Log.step("highlights")
    ok, err = self:sendAnnotations(result)
    if not ok then
        return false, err
    end
    local ran, sent
    Log.step("statistics")
    ran, sent, err = pcall(self.sendStats, self)
    if not ran then
        logger.warn("Shelfmark: could not read the reading statistics:", sent)
    elseif not sent then
        return false, err
    end
    Log.step("reading")
    ran, sent, err = pcall(self.syncReading, self, result)
    if not ran then
        logger.warn("Shelfmark: could not sync the reading goals:", sent)
        for _i, list in ipairs({ result.finishing or {}, result.rating or {} }) do
            for _j, done in ipairs(list) do
                result.held[done.book] = true
            end
        end
    elseif not sent then
        return false, err
    end
    Log.step("remove")
    local removed, why = pcall(Files.remove, self, result)
    if not removed then
        logger.warn("Shelfmark: could not remove the files asked for:", why)
    end
    Log.step("inventory")
    ok, err = self:inventory(result, true)
    if not ok then
        return false, err
    end
    Log.step("receive")
    ok, err = self:receive(result)
    if not ok then
        return false, err
    end
    if result.removed > 0 or result.received > 0 or result.linked then
        Log.step("inventory")
        ok, err = self:inventory(result, false)
        if not ok then
            return false, err
        end
    end
    Log.step("settings")
    local applied, changed, restart = pcall(self.applySettings, self)
    if not applied then
        logger.warn("Shelfmark: could not apply the reader settings:", changed)
    elseif changed then
        result.settings = true
        result.restart = restart
    end
    Log.step("dictionaries")
    local asked, problem = pcall(Dictionaries.run, self, result)
    if not asked then
        logger.warn("Shelfmark: could not set up the dictionaries:", problem)
    end
    Log.step("shelves")
    local shelved, failure = pcall(Shelves.run, self, result)
    if not shelved then
        logger.warn("Shelfmark: could not order the books:", failure)
    end
    if result.removed > 0 or result.received > 0 or result.moved then
        Log.step("files")
        ok, err = self:listFiles(result)
        if not ok then
            return false, err
        end
    end
    Log.step("quote")
    self:showHighlight()
    Log.step("screens")
    local shown, reason = pcall(Screens.sync, self)
    if not shown then
        logger.warn("Shelfmark: could not send the screen:", reason)
    end
    Log.step("update")
    local ran, updated = pcall(self.update, self)
    if not ran then
        logger.warn("Shelfmark: could not update the plugin:", updated)
    elseif updated then
        result.updated = true
    end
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
    if result.settings then
        table.insert(parts, _("settings applied"))
    end
    if result.no_dictionary then
        table.insert(parts, _("a dictionary could not be fetched"))
    end
    if result.stopped then
        table.insert(parts, _("stopped by you"))
    end
    return table.concat(parts, ", ")
end

function Shelfmark:hush()
    if self.info then
        UIManager:close(self.info)
        self.info = nil
    end
end

function Shelfmark:report(result, manual, detail)
    local reports = self:table("reports")
    table.insert(reports, {
        at = os.time(),
        ok = result.error == nil,
        manual = manual and true or false,
        received = result.received,
        removed = result.removed,
        failed = result.failed,
        error = result.error and util.fixUtf8(tostring(result.error):sub(1, 300), "") or nil,
        detail = detail,
    })
    if #reports > DETAILS then
        reports[#reports - DETAILS].detail = nil
    end
    while #reports > 30 do
        table.remove(reports, 1)
    end
    settings:flush()
    local ok, _body, code = self:request("POST", "/api/device/sync", JSON.encode({ syncs = reports }), true)
    if ok or code == 400 or code == 413 or code == 422 then
        settings:delSetting("reports")
        settings:flush()
    end
end

function Shelfmark:work(manual)
    if manual then
        self.info = InfoMessage:new{ text = _("Syncing with Shelfmark…") }
        UIManager:show(self.info)
        UIManager:forceRePaint()
    end
    local result = { received = 0, failed = 0, removed = 0, manual = manual }
    local running = version
    Log.open(manual)
    local ran, ok, err = pcall(self.run, self, result)
    if not ran then
        logger.err("Shelfmark: sync stopped:", ok)
        result.error = _("The sync stopped with an error; see the log.")
    elseif not ok then
        result.error = err
    end
    self:awake(false)
    syncing = false
    local text = self:summary(result)
    local detail = Log.close(text)
    local power = Device:getPowerDevice()
    detail.plugin = running
    detail.battery = power and power:getCapacity() or nil
    settings:saveSetting("last", { time = os.time(), text = text, ok = result.error == nil })
    settings:flush()
    local reported, trouble = pcall(self.report, self, result, manual, detail)
    if not reported then
        logger.warn("Shelfmark: could not report the sync:", trouble)
    end
    local logged, reason = pcall(Log.send, self)
    if not logged then
        logger.warn("Shelfmark: could not send the log:", reason)
    end
    pcall(Files.save)
    self:hush()
    if (result.received > 0 or result.removed > 0 or result.moved) and FileManager.instance then
        FileManager.instance:onRefresh()
    end
    local why = result.updated
        and _("The Shelfmark plugin was updated. The new version is used after KOReader restarts.")
        or result.restart and _("Some of the new reader settings are used after KOReader restarts.")
    if why and UIManager.askForRestart then
        UIManager:askForRestart(T(_("Shelfmark: %1\n\n%2"), text, why))
    elseif why then
        UIManager:show(InfoMessage:new{ text = why })
    elseif manual or result.settings or result.received > 0 or result.failed > 0 or result.removed > 0 then
        UIManager:show(InfoMessage:new{ text = T(_("Shelfmark: %1"), text), timeout = 4 })
    end
end

function Shelfmark:sync(manual)
    if syncing then
        return
    end
    syncing = true
    Trapper:wrap(function()
        local ran, err = pcall(self.work, self, manual)
        if not ran then
            logger.err("Shelfmark: sync stopped:", err)
            syncing = false
            self:hush()
        end
    end)
end

function Shelfmark:onShelfmarkSync()
    NetworkMgr:runWhenOnline(function()
        self:sync(true)
    end)
    return true
end

function Shelfmark:onShelfmarkBrowse()
    NetworkMgr:runWhenOnline(function()
        Browser.open(self)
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
    local matched = self:table("matched")
    for path in pairs(self:books()) do
        if not matched[path] then
            count = count + 1
        end
    end
    local last = settings:readSetting("last")
    local lines = {
        T(_("Server: %1"), self:server() or _("not set")),
        T(_("Folder: %1"), self:dir()),
        T(_("Books from Shelfmark: %1"), count),
        T(_("Plugin version: %1"), version),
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
                text = _("Browse the library…"),
                callback = function()
                    self:onShelfmarkBrowse()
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
                text = _("List all books on the device"),
                checked_func = function()
                    return settings:nilOrTrue("report_files")
                end,
                callback = function()
                    settings:flipNilOrTrue("report_files")
                    settings:flush()
                end,
            },
            {
                text = _("Ask for a rating at the end of a book"),
                checked_func = function()
                    return settings:nilOrTrue("ask_rating")
                end,
                callback = function()
                    settings:flipNilOrTrue("ask_rating")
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
                text = _("Show this device's screen in Shelfmark"),
                checked_func = function()
                    return Screens.shown(self)
                end,
                callback = function()
                    settings:saveSetting("screens", not Screens.shown(self))
                    settings:flush()
                end,
            },
            {
                text = _("Send logs to Shelfmark"),
                checked_func = function()
                    return Log.shown(self)
                end,
                callback = function()
                    settings:saveSetting("log", not Log.shown(self))
                    settings:flush()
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
                text = _("Remove folders without books…"),
                keep_menu_open = true,
                callback = function()
                    self:removeEmpty()
                end,
            },
            {
                text = _("Update the plugin automatically"),
                checked_func = function()
                    return settings:nilOrTrue("update")
                end,
                callback = function()
                    settings:flipNilOrTrue("update")
                    settings:flush()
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
