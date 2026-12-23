local Blitbuffer = require("ffi/blitbuffer")
local BookList = require("ui/widget/booklist")
local DataStorage = require("datastorage")
local Device = require("device")
local DocSettings = require("docsettings")
local Event = require("ui/event")
local JSON = require("json")
local UIManager = require("ui/uimanager")
local ffi = require("ffi")
local filemanagerutil = require("apps/filemanager/filemanagerutil")
local lfs = require("libs/libkoreader-lfs")
local logger = require("shelfmark_log").logger
local util = require("util")
local Dictionaries = require("shelfmark_dictionaries")
local Screen = Device.screen

local QUALITY = 90
local MAX_BYTES = 4 * 1024 * 1024

local UNOPENED = {}

local capturing = false

local M = {
    SHOWS = {
        cover = "cover",
        wallpaper = "document_cover",
        wallpapers = "random_image",
        progress = "readingprogress",
        status = "bookstatus",
        keep = "disable",
    },
    BACKGROUNDS = { black = true, white = true, none = true },
    SORTS = {
        strcoll = true, natural = true, access = true, date = true, size = true, type = true,
        title = true, authors = true, series = true,
        percent_unopened_first = true, percent_unopened_last = true,
    },
    VIEWS = {
        classic = true, mosaic_image = true, list_image_meta = true,
        list_only_meta = true, list_image_filename = true,
    },
    LAYOUTS = { none = true, author = true, series = true, author_series = true },
    COLLECTIONS = { none = true, series = true, tags = true, both = true },
    SHOWN = {
        { "flat", "show_flat_view" },
        { "hidden", "show_hidden" },
        { "unsupported", "show_unsupported" },
    },
}

function M.picturesDir()
    return DataStorage:getDataDir() .. "/shelfmark-wallpapers"
end

function M.hook(shelfmark)
    if filemanagerutil.shelfmark_hooked then
        return
    end
    filemanagerutil.shelfmark_hooked = true
    local random = filemanagerutil.getRandomFile
    filemanagerutil.getRandomFile = function(dir, match, ...)
        local pick = shelfmark:setting("pick")
        if type(pick) == "table" and pick.dir == dir and type(pick.file) == "string"
            and lfs.attributes(pick.file, "mode") == "file" and (not match or match(pick.file)) then
            if not capturing then
                shelfmark:remember("pick", nil)
                shelfmark:save()
            end
            return pick.file
        end
        local file = random(dir, match, ...)
        if capturing and file then
            shelfmark:remember("pick", { dir = dir, file = file })
            shelfmark:save()
        end
        return file
    end
end

function M.shown(shelfmark)
    local chosen = shelfmark:setting("screens")
    if chosen == nil then
        return shelfmark:setting("report_files") ~= false
    end
    return chosen ~= false
end

local function text(value, most)
    if type(value) ~= "string" then
        return nil
    end
    return util.fixUtf8(value:sub(1, most), "")
end

local function readerUI()
    local module = package.loaded["apps/reader/readerui"]
    local found = module and module.instance
    return found and found.document and found or nil
end

local function managerUI()
    local module = package.loaded["apps/filemanager/filemanager"]
    return module and module.instance
end

local function nothing() end

local function keep(undo, object, field)
    local before = rawget(object, field)
    table.insert(undo, function()
        rawset(object, field, before)
    end)
end

local function replace(undo, object, field, value)
    keep(undo, object, field)
    rawset(object, field, value)
end

local function quietly(run)
    local undo = {}
    for _i, name in ipairs({ "show", "setDirty", "scheduleIn", "forceRePaint", "setIgnoreTouchInput" }) do
        replace(undo, UIManager, name, nothing)
    end
    replace(undo, Screen, "clear", nothing)
    replace(undo, Screen, "refreshFull", nothing)
    local ok, found = pcall(run, undo)
    for index = #undo, 1, -1 do
        local restored, why = pcall(undo[index])
        if not restored then
            logger.warn("Shelfmark: could not restore after a capture:", why)
        end
    end
    if not ok then
        error(found, 0)
    end
    return found
end

local function dispose(widget)
    if widget.widget then
        dispose(widget.widget)
    end
    for _i, child in ipairs(widget) do
        if type(child) == "table" and child.widget then
            dispose(child.widget)
        end
    end
    widget:handleEvent(Event:new("CloseWidget"))
    widget:free()
end

local function swapRedBlue(bb)
    local step = bb:getBytesPerPixel()
    if step < 3 then
        return
    end
    local data = ffi.cast("uint8_t*", bb.data)
    for row = 0, bb:getHeight() - 1 do
        local start = row * tonumber(bb.stride)
        for at = start, start + (bb:getWidth() - 1) * step, step do
            data[at], data[at + 2] = data[at + 2], data[at]
        end
    end
end

local function encode(bb)
    local path = DataStorage:getDataDir() .. "/shelfmark-screen.part"
    os.remove(path)
    local ok, data = pcall(function()
        bb:writeToFile(path, "jpg", QUALITY)
        local handle = assert(io.open(path, "rb"))
        local data = handle:read("*a")
        handle:close()
        return data
    end)
    os.remove(path)
    if not ok or not data or data:sub(1, 2) ~= "\255\216" or data:sub(-2) ~= "\255\217" or #data > MAX_BYTES then
        error("the picture could not be written")
    end
    return data
end

local function picture(paint)
    local width, height = Screen:getWidth(), Screen:getHeight()
    local bb = Blitbuffer.new(width, height, Screen.bb:getType())
    local ok, found = pcall(function()
        bb:setInverse(Screen.bb:getInverse())
        bb:fill(Blitbuffer.COLOR_WHITE)
        paint(bb)
        if Screen.night_mode and bb:getInverse() == 0 then
            bb:invertRect(0, 0, width, height)
        end
        bb:setInverse(0)
        if Device:hasBGRFrameBuffer() then
            swapRedBlue(bb)
        end
        return encode(bb)
    end)
    bb:free()
    if not ok then
        error(found, 0)
    end
    local sha2 = require("ffi/sha2")
    return { data = found, width = width, height = height, sha256 = sha2.sha256(found) }
end

local function paintUI(bb, ui, undo)
    if ui.rolling then
        replace(undo, ui.rolling, "handlePartialRerendering", nothing)
    end
    ui:paintTo(bb, 0, 0)
end

local function keepRating(undo, ui)
    local summary = ui.doc_settings and ui.doc_settings:readSetting("summary")
    local file = ui.document and ui.document.file
    if not summary or not file then
        return
    end
    local rating, cached = summary.rating, BookList.book_info_cache[file]
    cached = cached and util.tableDeepCopy(cached)
    table.insert(undo, function()
        summary.rating = rating
        BookList.book_info_cache[file] = cached
    end)
end

local function rehearse(ui, cover, run)
    local Screensaver = require("ui/screensaver")
    if Device.screen_saver_mode or Screensaver.screensaver_widget or Screensaver.screensaver_lock_widget then
        return nil
    end
    return quietly(function(undo)
        keep(undo, Device, "screen_saver_mode")
        keep(undo, Device, "screen_saver_lock")
        keep(undo, Device, "orig_rotation_mode")
        keep(undo, Device, "screensaver_suspend_wait_timeout")
        keep(undo, Screensaver, "ui")
        local cycle = G_reader_settings:readSetting("screensaver_cycle_index")
        table.insert(undo, function()
            G_reader_settings:saveSetting("screensaver_cycle_index", cycle)
        end)
        capturing = true
        table.insert(undo, function()
            capturing = false
        end)
        table.insert(undo, function()
            Screensaver:cleanup()
        end)
        replace(undo, ui.bookinfo, "getCoverImage", cover(ui.bookinfo.getCoverImage))
        return run(Screensaver, undo)
    end)
end

local function onlyOpen(cover)
    return function(self, document, file, ...)
        if file and not (document and document.file == file) then
            error(UNOPENED)
        end
        return cover(self, document, file, ...)
    end
end

local function blank()
    return function()
        return Blitbuffer.new(1, 1)
    end
end

local function showsMessage(ui)
    return rehearse(ui, blank, function(Screensaver)
        Screensaver:setup()
        if Screensaver.image then
            Screensaver.image:free()
        end
        return Screensaver.show_message
    end)
end

local function sleepScreen(ui)
    return rehearse(ui, onlyOpen, function(Screensaver, undo)
        keepRating(undo, ui)
        local ready, problem = pcall(Screensaver.setup, Screensaver)
        if not ready then
            if problem == UNOPENED then
                return nil
            end
            error(problem, 0)
        end
        if Screensaver:modeExpectsPortrait() and Screen:getRotationMode() % 2 == 1 then
            return nil
        end
        Screensaver:show()
        local saver = Screensaver.screensaver_widget
        if saver then
            table.insert(undo, function()
                dispose(saver.widget)
            end)
        end
        return picture(function(bb)
            paintUI(bb, ui, undo)
            if saver then
                saver:paintTo(bb, 0, 0)
            end
        end)
    end)
end

local function pageScreen(ui)
    return quietly(function(undo)
        return picture(function(bb)
            paintUI(bb, ui, undo)
        end)
    end)
end

local function bookScreen(ui, make)
    return quietly(function(undo)
        keepRating(undo, ui)
        local widget = make()
        if not widget then
            return nil
        end
        table.insert(undo, function()
            dispose(widget)
        end)
        return picture(function(bb)
            widget:paintTo(bb, 0, 0)
        end)
    end)
end

local function shots()
    local reader = readerUI()
    local ui = reader or managerUI()
    local list = {}
    local function add(kind, take)
        table.insert(list, { kind = kind, take = take })
    end
    if not ui then
        return list
    end
    add("sleep", function()
        return sleepScreen(ui)
    end)
    add(reader and "page" or "browser", function()
        return pageScreen(ui)
    end)
    if not reader then
        return list
    end
    if reader.statistics and reader.statistics:isEnabled() then
        add("progress", function()
            return bookScreen(reader, function()
                return reader.statistics:onShowReaderProgress(true)
            end)
        end)
    end
    add("status", function()
        return bookScreen(reader, function()
            local BookStatusWidget = require("ui/widget/bookstatuswidget")
            return BookStatusWidget:new{ ui = reader, readonly = true }
        end)
    end)
    return list
end

local function screenFacts()
    local width, height = Screen:getWidth(), Screen:getHeight()
    return {
        width = math.min(width, height),
        height = math.max(width, height),
        scale = Screen:scaleBySize(1000) / 1000,
        color = Device:hasColorScreen() and Screen:isColorEnabled() and true or false,
        light = Device:hasFrontlight() and true or false,
        warmth = Device:hasNaturalLight() and true or false,
    }
end

local GROUPS = {}

function GROUPS.sleep(shelfmark)
    local Screensaver = require("ui/screensaver")
    local kind = G_reader_settings:readSetting("screensaver_type") or "disable"
    local dir = M.picturesDir()
    local found = { show = "own" }
    if kind == "document_cover" then
        local path = tostring(G_reader_settings:readSetting("screensaver_document_cover"))
        local id = path:sub(1, #dir + 1) == dir .. "/" and path:sub(#dir + 2):match("^(%d+)%.%a+$")
        if id then
            found.show, found.wallpaper = "wallpaper", tonumber(id)
        end
    elseif kind == "random_image" then
        if G_reader_settings:readSetting("screensaver_dir") == dir then
            found.show = "wallpapers"
        end
    else
        for word, value in pairs(M.SHOWS) do
            if value == kind then
                found.show = word
            end
        end
    end
    if shelfmark:setting("sleep_highlight") == true then
        found.message = "highlight"
    elseif G_reader_settings:isTrue("screensaver_show_message") then
        found.message = "text"
        found.text = text(G_reader_settings:readSetting("screensaver_message")
            or Screensaver.default_screensaver_message, 2000)
    else
        found.message = "none"
    end
    local background = G_reader_settings:readSetting("screensaver_img_background") or "black"
    if M.BACKGROUNDS[background] then
        found.background = background
    end
    if not G_reader_settings:isTrue("screensaver_stretch_images") then
        found.fit = "fit"
    elseif not G_reader_settings:has("screensaver_stretch_limit_percentage") then
        found.fit = "stretch"
    end
    return found
end

function GROUPS.library(shelfmark)
    local FileChooser = require("ui/widget/filechooser")
    local found = { reverse = G_reader_settings:isTrue("reverse_collate") }
    for _i, mode in ipairs(M.SHOWN) do
        found[mode[1]] = FileChooser[mode[2]] and true or false
    end
    local sort = G_reader_settings:readSetting("collate") or "strcoll"
    if M.SORTS[sort] then
        found.sort = sort
    end
    local books = package.loaded["bookinfomanager"]
    local view = shelfmark:setting("pending_view")
        or books and books:getSetting("filemanager_display_mode")
        or "classic"
    if M.VIEWS[view] then
        found.view = view
    end
    return found
end

function GROUPS.reading()
    local function value(name, default)
        return G_reader_settings:readSetting(name) or G_defaults:readSetting(default)
    end
    local side = value("copt_h_page_margins", "DCREREADER_CONFIG_H_MARGIN_SIZES_MEDIUM")
    return {
        font = G_reader_settings:readSetting("cre_font") or "Noto Serif",
        size = value("copt_font_size", "DCREREADER_CONFIG_DEFAULT_FONT_SIZE"),
        spacing = value("copt_line_spacing", "DCREREADER_CONFIG_LINE_SPACE_PERCENT_MEDIUM"),
        margin = type(side) == "table" and side[1] == side[2] and side[1] or nil,
        night = G_reader_settings:isTrue("night_mode"),
        clock12 = G_reader_settings:isTrue("twelve_hour_clock"),
    }
end

function GROUPS.device()
    local found = {}
    local seconds = G_reader_settings:readSetting("auto_suspend_timeout_seconds") or 15 * 60
    if seconds >= 60 then
        found.suspend = math.floor(seconds / 60 + 0.5)
    end
    local power = Device:getPowerDevice()
    if power and Device:hasFrontlight() then
        if power:isFrontlightOn() then
            local span = power.fl_max - power.fl_min
            found.light = math.max(1, math.floor((power:frontlightIntensity() - power.fl_min) / span * 100 + 0.5))
        else
            found.light = 0
        end
    end
    if power and Device:hasNaturalLight() then
        found.warmth = math.floor(power:frontlightWarmth())
    end
    local language = G_reader_settings:readSetting("language")
    if type(language) == "string" and #language <= 10 and language:match("^%a%a[%a_]*$") then
        found.language = language
    end
    return found
end

function GROUPS.files(shelfmark)
    return {
        folders = shelfmark:setting("folders") or "none",
        collections = shelfmark:setting("collections") or "none",
    }
end

local function sleepFacts(ui)
    local Screensaver = require("ui/screensaver")
    local found = {
        container = G_reader_settings:readSetting("screensaver_message_container") == "banner" and "banner" or "box",
        position = G_reader_settings:readSetting("screensaver_message_vertical_position") or 50,
        alpha = G_reader_settings:readSetting("screensaver_message_alpha") or 100,
        around = G_reader_settings:readSetting("screensaver_msg_background") or "none",
    }
    if G_reader_settings:isTrue("screensaver_stretch_images") then
        found.stretch = G_reader_settings:readSetting("screensaver_stretch_limit_percentage")
    end
    local asked, shows = false, false
    if ui and G_reader_settings:isTrue("screensaver_show_message") then
        asked, shows = pcall(showsMessage, ui)
    end
    if asked and shows then
        local message = G_reader_settings:readSetting("screensaver_message") or Screensaver.default_screensaver_message
        found.message = text(ui.bookinfo:expandString(message) or Screensaver.default_screensaver_message, 2000)
    end
    return found
end

local function browserFacts()
    local Menu = require("ui/widget/menu")
    local books = package.loaded["bookinfomanager"]
    local function saved(name)
        if books then
            return books:getSetting(name)
        end
    end
    local manager = managerUI()
    local chooser = manager and manager.file_chooser
    return {
        columns = saved("nb_cols_portrait") or 3,
        rows = saved("nb_rows_portrait") or 3,
        lines = saved("files_per_page"),
        plainLines = G_reader_settings:readSetting("items_per_page") or Menu.items_per_page_default,
        title = text(filemanagerutil.abbreviate(chooser and chooser.path or filemanagerutil.getHomeFolder()), 500),
        mixed = G_reader_settings:isTrue("collate_mixed"),
        progress = saved("show_progress_in_mosaic") and true or false,
    }
end

local function bookFacts(shelfmark, ui)
    local reader = readerUI()
    local path = reader and reader.document.file or G_reader_settings:readSetting("lastfile")
    if not path or lfs.attributes(path, "mode") ~= "file" then
        return nil
    end
    local props, pages, page, fraction, summary
    if reader then
        props = reader.doc_props
        pages = reader.document:getPageCount()
        page = reader:getCurrentPage()
        local at = shelfmark:position(path)
        fraction = at and at.fraction
        summary = reader.doc_settings:readSetting("summary")
    else
        if not DocSettings:hasSidecarFile(path) then
            return nil
        end
        local book = DocSettings:open(path)
        props = ui and ui.bookinfo:getDocProps(path, nil, true) or book:readSetting("doc_props")
        pages = book:readSetting("doc_pages")
        fraction = book:readSetting("percent_finished")
        page = book:readSetting("last_page")
        if not page and pages and fraction then
            page = math.max(1, math.floor(pages * fraction + 0.5))
        end
        summary = book:readSetting("summary")
    end
    props = props or {}
    return {
        id = shelfmark:books()[path],
        title = text(props.display_title or props.title or filemanagerutil.splitFileNameType(path), 500),
        authors = text(props.authors, 1000),
        series = text(props.series, 500),
        pages = pages,
        page = page,
        fraction = fraction,
        status = summary and summary.status,
    }
end

local function fontFaces()
    local faces = require("document/credocument"):engineInit().getFontFaces()
    local found = {}
    for index = 1, math.min(#faces, 500) do
        found[index] = text(faces[index], 200)
    end
    return JSON.util.InitArray(found)
end

local function report(shelfmark)
    local look = { settings = {} }
    local function part(into, name, read)
        local ok, found = pcall(read, shelfmark)
        if ok then
            into[name] = found
        else
            logger.warn("Shelfmark: could not read the device's", name, found)
        end
    end
    local ui = readerUI() or managerUI()
    for name, read in pairs(GROUPS) do
        part(look.settings, name, read)
    end
    part(look, "screen", screenFacts)
    part(look, "sleep", function()
        return sleepFacts(ui)
    end)
    part(look, "browser", browserFacts)
    part(look, "book", function()
        return bookFacts(shelfmark, ui)
    end)
    part(look, "fonts", fontFaces)
    part(look, "dictionaries", Dictionaries.report)
    part(look.settings, "dictionaries", function()
        return Dictionaries.current(look.dictionaries)
    end)
    return look
end

local function unanswered(ok, code)
    return not ok and (not code or code >= 500)
end

local function upload(shelfmark, kind, shot, had)
    local path = string.format("/api/device/screens/%s?width=%d&height=%d", kind, shot.width, shot.height)
    if had == shot.sha256 then
        local ok, _body, code = shelfmark:request("PUT", path .. "&sha256=" .. shot.sha256)
        if ok or unanswered(ok, code) then
            return ok, code
        end
    end
    local ok, _body, code = shelfmark:request("PUT", path, shot.data, false, "image/jpeg")
    return ok, code
end

local function forget(shelfmark)
    if shelfmark:setting("pick") then
        shelfmark:remember("pick", nil)
        shelfmark:save()
    end
    if not shelfmark:setting("screens_sent") then
        return
    end
    local ok, _body, code = shelfmark:request("DELETE", "/api/device/screens", nil, true)
    if ok or code == 404 or code == 405 then
        shelfmark:remember("screens_sent", nil)
        shelfmark:save()
    end
end

function M.sync(shelfmark)
    if not M.shown(shelfmark) then
        forget(shelfmark)
        return
    end
    local ok, body = shelfmark:request("POST", "/api/device/look", JSON.encode(report(shelfmark)), true)
    if not ok then
        return
    end
    local answer = shelfmark:decode(body) or {}
    shelfmark:remember("screens_sent", true)
    shelfmark:save()
    local had = type(answer.screens) == "table" and answer.screens or {}
    for _i, shot in ipairs(shots()) do
        local taken, found = pcall(shot.take)
        if not taken then
            logger.warn("Shelfmark: could not capture the", shot.kind, "screen:", found)
        elseif found then
            if unanswered(upload(shelfmark, shot.kind, found, had[shot.kind])) then
                return
            end
            found = nil
        end
        collectgarbage()
    end
    if answer.catalogue == true then
        local made, catalogue = pcall(Dictionaries.catalogue)
        if made then
            shelfmark:request("POST", "/api/device/catalogue", JSON.encode(catalogue))
        else
            logger.warn("Shelfmark: could not read the dictionary list:", catalogue)
        end
    end
end

return M
