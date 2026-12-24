local DocSettings = require("docsettings")
local Event = require("ui/event")
local Geom = require("ui/geometry")
local JSON = require("json")
local NetworkMgr = require("ui/network/manager")
local UIManager = require("ui/uimanager")
local http = require("socket.http")
local ltn12 = require("ltn12")
local lfs = require("libs/libkoreader-lfs")
local util = require("util")

NetworkMgr.runWhenOnline = function(_, callback)
    callback()
end

local env

RUN = os.getenv("DRIVER_DIR")
HOME = RUN .. "/books"
SHELF = HOME .. "/Shelfmark"
PLUGIN = RUN .. "/ko/plugins/shelfmark.koplugin"
TARGET = "device:1"
OLDER_SERVER = "http://127.0.0.1:18412"
WEB = "http://127.0.0.1:18413"
BOOKS = {
    { title = "Alice's Adventures in Wonderland", author = "Lewis Carroll" },
    { title = "Moby Dick", author = "Herman Melville" },
    { title = "Pride and Prejudice", author = "Jane Austen" },
    { title = "Frankenstein", author = "Mary Shelley" },
}
for id, book in ipairs(BOOKS) do
    book.source = RUN .. "/source/" .. id .. ".epub"
    book.name = book.title .. " - " .. book.author .. ".epub"
    book.fetched = SHELF .. "/" .. book.title .. " - " .. book.author .. " (" .. id .. ").epub"
end

function ui()
    return require("apps/reader/readerui").instance or require("apps/filemanager/filemanager").instance
end

function plugin()
    return ui() and ui().shelfmark
end

function check(ok, what)
    say(ok and "PASS" or "FAIL", what)
    return ok and true or false
end

function eq(got, want, what)
    if got == want then
        say("PASS", what)
        return true
    end
    say("FAIL", what, "- got", tostring(got), "wanted", tostring(want))
    return false
end

function val(value)
    if type(value) == "function" or type(value) == "userdata" then
        return nil
    end
    return value
end

function expect_error(text)
    say("EXPECT", text)
end

function until_(done, limit, what)
    local waited = 0
    while not done() do
        wait(0.1)
        waited = waited + 0.1
        if waited > (limit or 30) then
            say("FAIL", "timed out waiting for", what or "a condition")
            return false
        end
    end
    return true
end

function paint(seconds)
    wait(seconds or 0.2)
    UIManager:forceRePaint()
end

function shot(name)
    paint(0.3)
    require("device").screen:shot(os.getenv("DRIVER_SHOTS") .. "/" .. name .. ".png")
end

function top()
    local stack = UIManager._window_stack
    return stack[#stack].widget
end

function closeAll()
    for i = #UIManager._window_stack, 2, -1 do
        UIManager:close(UIManager._window_stack[i].widget)
    end
end

function find_widget(wanted)
    for widget in UIManager:topdown_widgets_iter() do
        if wanted(widget) then
            return widget
        end
    end
end

function tap(dimen, what)
    if not dimen then
        say("FAIL", "nothing to tap:", what)
        return false
    end
    UIManager:sendEvent(Event:new("Gesture", {
        ges = "tap",
        pos = Geom:new{ x = dimen.x + math.floor(dimen.w / 2), y = dimen.y + math.floor(dimen.h / 2), w = 0, h = 0 },
        time = require("ui/time").now(),
    }))
    wait(0.3)
    return true
end

local function button(widget, title, depth)
    if widget.callback and widget.text == title and widget.enabled ~= nil then
        return widget
    end
    if depth > 12 then
        return nil
    end
    for _, child in ipairs(widget) do
        if type(child) == "table" then
            local found = button(child, title, depth + 1)
            if found then
                return found
            end
        end
    end
end

function press(title, widget)
    paint()
    local found = button(widget or top(), title, 0)
    if not found then
        say("FAIL", "no button", title)
        return false
    end
    return tap(found.dimen, title)
end

function quote(text)
    return "'" .. (text:gsub("'", "'\\''")) .. "'"
end

function inside(...)
    local command = { "python3 -I /check/inside.py" }
    for _, part in ipairs({ ... }) do
        table.insert(command, quote(part))
    end
    local pipe = io.popen(table.concat(command, " ") .. " 2>&1")
    local text = pipe:read("*a")
    pipe:close()
    return text
end

function rpc(op, body)
    if type(body) == "table" then
        body = JSON.encode(body)
    end
    local text = inside("rpc", op, body)
    local status, answer = text:match("^(%d+) (.*)$")
    if not status then
        say("ERROR", "rpc", op, text)
        return nil, 0
    end
    local ok, found = pcall(JSON.decode, answer)
    if ok then
        return found, tonumber(status)
    end
    return answer, tonumber(status)
end

function must(op, body)
    local answer, status = rpc(op, body)
    if status >= 300 then
        say("FAIL", "the server refused", op, status, type(answer) == "string" and answer or JSON.encode(answer))
    end
    return answer
end

function quick(op, body)
    env = env or JSON.decode(read_file(RUN .. "/env.json"))
    local text, out = JSON.encode(body), {}
    http.request({
        url = "http://127.0.0.1:18411/api/rpc/" .. op,
        method = "POST",
        headers = {
            ["x-shelfmark"] = "1",
            ["content-type"] = "application/json",
            ["content-length"] = #text,
            cookie = env.cookie,
        },
        source = ltn12.source.string(text),
        sink = ltn12.sink.table(out),
    })
    local ok, answer = pcall(JSON.decode, table.concat(out))
    return ok and val(answer) or nil
end

function add_books(count, prefix)
    local text = inside("add", tostring(count), prefix)
    local ok, ids = pcall(JSON.decode, text)
    if not ok or type(ids) ~= "table" or #ids ~= count then
        say("ERROR", "could not add books:", text)
        return {}
    end
    return ids
end

function send(ids)
    must("kindle_send", { ids = ids, target = TARGET })
end

function device()
    return must("kindle_status").devices[1]
end

function listing()
    local answer = must("kindle_device_files", { target = TARGET })
    local by, paths = {}, {}
    for _, file in ipairs(answer.files or {}) do
        by[file.path] = file
        table.insert(paths, file.path)
    end
    table.sort(paths)
    return by, table.concat(paths, " | ")
end

function sync(manual)
    local current, finished = plugin(), false
    local work = current.work
    rawset(current, "work", function(self, ...)
        rawset(current, "work", nil)
        local ok, err = pcall(work, self, ...)
        if not ok then
            say("ERROR", "the sync raised", err)
        end
        finished = true
    end)
    current:sync(manual ~= false)
    until_(function() return finished end, 180, "the sync to finish")
    wait(0.2)
end

function synced()
    local last = plugin():setting("last")
    return check(last and last.ok, "the sync worked: " .. tostring(last and last.text))
end

function reader()
    return require("apps/reader/readerui").instance
end

function open(path)
    require("apps/reader/readerui"):showReader(path)
    until_(function()
        local current = reader()
        return current and current.document and current.document.file == path
    end, 20, "the book to open")
    wait(0.8)
end

function close_book()
    reader():onClose()
    require("apps/filemanager/filemanager"):showFiles()
    wait(0.5)
end

function goto_percent(percent)
    reader().rolling:onGotoPercent(percent)
    wait(0.5)
    return reader().rolling:getLastPercent()
end

function highlight()
    local current = reader()
    local found = current.document:getTextFromPositions({ x = 80, y = 200 }, { x = 420, y = 200 })
    if not found or not found.text or found.text == "" then
        say("FAIL", "no text to highlight on this page")
        return ""
    end
    current.highlight.selected_text = found
    current.highlight:saveHighlight()
    return found.text
end

function sidecar(path)
    return DocSettings:open(path)
end

function percent_of(path)
    return DocSettings:hasSidecarFile(path) and DocSettings:open(path):readSetting("percent_finished") or nil
end

function finish(path)
    local doc = DocSettings:open(path)
    doc:saveSetting("summary", { status = "complete", modified = os.date("%Y-%m-%d") })
    doc:saveSetting("percent_finished", 1)
    doc:flush()
end

function is_file(path)
    return path ~= nil and lfs.attributes(path, "mode") == "file"
end

function is_dir(path)
    return path ~= nil and lfs.attributes(path, "mode") == "directory"
end

function read_file(path)
    local handle = assert(io.open(path, "rb"))
    local data = handle:read("*a")
    handle:close()
    return data
end

function write(path, data)
    util.makePath(path:match("^(.*)/"))
    local handle = assert(io.open(path, "wb"))
    handle:write(data)
    handle:close()
end

function copy(from, to)
    write(to, read_file(from))
end

function book(id)
    for path, known in pairs(plugin():books()) do
        if known == id then
            return path
        end
    end
end

function count_books()
    local count = 0
    for _ in pairs(plugin():books()) do
        count = count + 1
    end
    return count
end

local hooks, patched = {}, false

function intercept(key, hook)
    hooks[key] = hook
    if patched then
        return
    end
    patched = true
    local class = getmetatable(plugin())
    local original = class.request
    class.request = function(self, method, path, body, ...)
        local found = hooks[method .. " " .. path]
        if not found then
            return original(self, method, path, body, ...)
        end
        local rest, count = { ... }, select("#", ...)
        return found(body, function()
            return original(self, method, path, body, unpack(rest, 1, count))
        end)
    end
end

function reply(value)
    if value == nil then
        return true, "", 204
    end
    return true, JSON.encode(value), 200
end

function refuse(code)
    return false, "The server answered " .. code, code
end

function layout(files)
    local marker = RUN .. "/profile-id"
    local profile = { name = "Layout", settings = { files = files } }
    if is_file(marker) then
        must("PUT /api/account/profiles/" .. read_file(marker), profile)
        return
    end
    local id = string.format("%d", must("POST /api/account/profiles", profile).id)
    write(marker, id)
    must("PUT /api/account/devices/1/profile", { profile = tonumber(id) })
end

function collection(name)
    local coll = require("readcollection").coll[name]
    if not coll then
        return nil
    end
    local items = {}
    for _, item in pairs(coll) do
        table.insert(items, item)
    end
    table.sort(items, function(a, b) return (a.order or 0) < (b.order or 0) end)
    local ids = {}
    for _, item in ipairs(items) do
        table.insert(ids, item.file:match("%((%d+)%)%.epub$") or item.file:match("[^/]*$"))
    end
    return table.concat(ids, ",")
end

function in_collection(name, path)
    local coll = require("readcollection").coll[name]
    return coll ~= nil and coll[path] ~= nil
end

SENT = {}

function record()
    local class = getmetatable(plugin())
    local original = class.request
    class.request = function(self, method, path, body, ...)
        local ok, answer, code = original(self, method, path, body, ...)
        table.insert(SENT, { method = method, path = path, body = body, code = code })
        return ok, answer, code
    end
end

function asked(pattern)
    local found = {}
    for _, request in ipairs(SENT) do
        if (request.method .. " " .. request.path):find(pattern) then
            table.insert(found, request)
        end
    end
    return found
end

function look()
    return must("GET /api/account/devices/1/look")
end

function sha256(data)
    return require("ffi/sha2").sha256(data)
end

function screen_jpeg()
    local Blitbuffer = require("ffi/blitbuffer")
    local screen = require("device").screen
    local width, height = screen:getWidth(), screen:getHeight()
    local shown = screen.night_mode and screen.bb:copy():invert() or screen.bb
    local bb = Blitbuffer.new(width, height, screen.bb:getType())
    for y = 0, height - 1 do
        for x = 0, width - 1 do
            bb:setPixel(x, y, shown:getPixel(x, y))
        end
    end
    local path = RUN .. "/screen.jpg"
    bb:writeToFile(path, "jpg", 90)
    bb:free()
    if shown ~= screen.bb then
        shown:free()
    end
    return read_file(path)
end

function fall_asleep()
    local Screensaver = require("ui/screensaver")
    Screensaver:setup()
    Screensaver:show()
    paint(0.5)
end

function wake_up()
    require("ui/screensaver"):close()
    paint(0.5)
end

function settle()
    closeAll()
    UIManager:setDirty("all", "full")
    paint(0.5)
end

function hide_footer()
    reader().view.footer_visible = false
    settle()
end

local invert

function hardware_night(on)
    local device = require("device")
    if on then
        invert = { device.canHWInvert, device.screen.setHWNightmode }
        device.canHWInvert = function()
            return true
        end
        device.screen.setHWNightmode = function() end
    end
    UIManager:broadcastEvent(Event:new("SetNightMode", on))
    settle()
    if not on then
        device.canHWInvert, device.screen.setHWNightmode = invert[1], invert[2]
    end
end

DICTS = require("datastorage"):getDataDir() .. "/data/dict"

function offer(name, from, to, path)
    table.insert(require("ui/data/dictionaries"), {
        name = name, lang_in = from, lang_out = to, entries = 2, license = "CC0", url = WEB .. "/" .. path,
    })
end

function wanted(name, from, to)
    return { name = name, catalogue = from and { from = from, to = to } or nil }
end

local words_profile

function assign_words(on)
    must("PUT /api/account/devices/1/profile", on and { profile = tonumber(words_profile) } or '{"profile":null}')
end

function store_words(settings)
    local profile = { name = "Words", settings = settings }
    if words_profile then
        must("PUT /api/account/profiles/" .. words_profile, profile)
    else
        words_profile = string.format("%d", must("POST /api/account/profiles", profile).id)
        assign_words(true)
    end
end

function choose_dictionaries(use, fuzzy, automatic, settings)
    wait(1.1)
    settings = settings or {}
    settings.dictionaries = { use = use, fuzzy = fuzzy }
    store_words(settings)
    sync(not automatic)
    synced()
    closeAll()
end

function menu_entry(text)
    local menu = {}
    plugin():addToMainMenu(menu)
    for _, item in ipairs(menu.shelfmark.sub_item_table) do
        if item.text == text then
            return item
        end
    end
end

WARNINGS = {}

function catch_warnings()
    local logger = require("logger")
    local warn = logger.warn
    logger.warn = function(...)
        local parts = { ... }
        for i = 1, select("#", ...) do
            parts[i] = tostring(parts[i])
        end
        table.insert(WARNINGS, table.concat(parts, " "))
        return warn(...)
    end
end

function warned(text)
    for _, line in ipairs(WARNINGS) do
        if line:find(text, 1, true) then
            return true
        end
    end
    return false
end

function enabled_dictionaries()
    return table.concat(ui().dictionary.enabled_dict_names, " | ")
end

function dictionary_folders()
    local found = {}
    for name in lfs.dir(DICTS) do
        if name ~= "." and name ~= ".." then
            table.insert(found, (name:gsub("%-%x%x%x%x%x%x%x%x$", "")))
        end
    end
    table.sort(found)
    return table.concat(found, " | ")
end

function fetched(pattern)
    local found, handle = 0, io.open(RUN .. "/web.log")
    if handle then
        for line in handle:lines() do
            if line:find(pattern or "") then
                found = found + 1
            end
        end
        handle:close()
    end
    return found
end

function matches(kind, what)
    local jpeg = screen_jpeg()
    local found = look().screens[kind]
    if not check(found and found.sha256 == sha256(jpeg), what) then
        local name = what:gsub("%W+", "-")
        write(os.getenv("DRIVER_SHOTS") .. "/" .. name .. "-screen.jpg", jpeg)
        for _, request in ipairs(asked("^PUT /api/device/screens/" .. kind .. "%?")) do
            if request.body then
                write(os.getenv("DRIVER_SHOTS") .. "/" .. name .. "-sent.jpg", request.body)
            end
        end
    end
end

function art(path, width, height, seed)
    local Blitbuffer = require("ffi/blitbuffer")
    util.makePath(path:match("^(.*)/"))
    local bb = Blitbuffer.new(width, height, Blitbuffer.TYPE_BBRGB32)
    bb:fill(Blitbuffer.COLOR_WHITE)
    for i = 0, 9 do
        bb:paintRect(math.floor(i * width / 10), math.floor(i * height / 10), math.floor(width / 3),
            math.floor(height / 10), Blitbuffer.Color8((i * 23 + seed * 41) % 230))
    end
    bb:writePNG(path)
    bb:free()
end

function sleep_screen(kind, extra)
    local reset = {
        screensaver_show_message = false,
        screensaver_message = "“It is not down on any map.”\n%T, %A",
        screensaver_message_container = "box",
        screensaver_message_vertical_position = 50,
        screensaver_message_alpha = 100,
        screensaver_img_background = "black",
        screensaver_msg_background = "none",
        screensaver_stretch_images = false,
    }
    for name, value in pairs(extra or {}) do
        reset[name] = value
    end
    reset.screensaver_type = kind
    for name, value in pairs(reset) do
        G_reader_settings:saveSetting(name, value)
    end
end

CAPTURE_OPENS = {}

function count_opens()
    local Screens = package.loaded["shelfmark_screens"]
    local registry = require("document/documentregistry")
    local send_screens = Screens.sync
    Screens.sync = function(...)
        local open_document = registry.openDocument
        registry.openDocument = function(self, file, ...)
            table.insert(CAPTURE_OPENS, file)
            return open_document(self, file, ...)
        end
        local ok, err = pcall(send_screens, ...)
        registry.openDocument = open_document
        if not ok then
            error(err, 0)
        end
    end
end

function sleep_case(kind, extra, what, plain)
    sleep_screen(kind, extra)
    SENT = {}
    settle()
    sync(false)
    local puts = asked("^PUT /api/device/screens/sleep%?")
    check(#puts > 0 and puts[#puts].code == 204, what .. " is sent")
    settle()
    fall_asleep()
    matches("sleep", what .. " is what the device shows")
    if kind ~= "disable" and not plain then
        local screens = look().screens
        local under = screens[reader() and "page" or "browser"]
        check(screens.sleep and under and screens.sleep.sha256 ~= under.sha256,
            what .. " is not just what was on the screen")
    end
    shot((what:gsub("%W+", "-")))
    wake_up()
    settle()
end

function sleep_skipped(kind, extra, what)
    sleep_screen(kind, extra)
    SENT = {}
    settle()
    sync(false)
    eq(#asked("^PUT /api/device/screens/sleep%?"), 0, what .. " is not pictured, the book would have to be opened")
end
