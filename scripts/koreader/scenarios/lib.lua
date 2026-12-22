local DocSettings = require("docsettings")
local Event = require("ui/event")
local Geom = require("ui/geometry")
local JSON = require("json")
local NetworkMgr = require("ui/network/manager")
local UIManager = require("ui/uimanager")
local lfs = require("libs/libkoreader-lfs")
local util = require("util")

NetworkMgr.runWhenOnline = function(_, callback)
    callback()
end

RUN = os.getenv("DRIVER_DIR")
HOME = RUN .. "/books"
SHELF = HOME .. "/Shelfmark"
PLUGIN = RUN .. "/ko/plugins/shelfmark.koplugin"
TARGET = "device:1"
OLDER_SERVER = "http://127.0.0.1:18412"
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

local function inside(...)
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
    class.request = function(self, method, path, body, quick)
        local found = hooks[method .. " " .. path]
        if not found then
            return original(self, method, path, body, quick)
        end
        return found(body, function()
            return original(self, method, path, body, quick)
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
