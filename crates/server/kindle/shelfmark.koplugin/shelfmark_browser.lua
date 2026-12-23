local ConfirmBox = require("ui/widget/confirmbox")
local InfoMessage = require("ui/widget/infomessage")
local InputDialog = require("ui/widget/inputdialog")
local Menu = require("ui/widget/menu")
local NetworkMgr = require("ui/network/manager")
local TextViewer = require("ui/widget/textviewer")
local Trapper = require("ui/trapper")
local UIManager = require("ui/uimanager")
local filemanagerutil = require("apps/filemanager/filemanagerutil")
local lfs = require("libs/libkoreader-lfs")
local logger = require("shelfmark_log").logger
local util = require("util")
local _ = require("gettext")
local N_ = _.ngettext
local ffiUtil = require("ffi/util")
local T = ffiUtil.template

local TOO_OLD = _("This server is too old for browsing. Update Shelfmark first.")
local GONE = _("This book is no longer in the library.")
local UNREADABLE = _("The server's answer could not be read.")
local UNITS = {
    books = { "%1 book", "%1 books" },
    author = { "%1 author", "%1 authors" },
    series = { "%1 series", "%1 series" },
    tag = { "%1 tag", "%1 tags" },
}

local function text(value)
    return type(value) == "string" and value ~= "" and value or nil
end

local function number(value)
    return type(value) == "number" and value or nil
end

local function names(list)
    local found = {}
    if type(list) == "table" then
        for _i, value in ipairs(list) do
            if text(value) then
                table.insert(found, value)
            end
        end
    end
    return table.concat(found, ", ")
end

local function percent(book)
    local progress = number(book.progress)
    if progress and progress > 0 then
        return math.max(1, math.min(100, math.floor(progress * 100 + 0.5)))
    end
end

local function label(book, in_series)
    local line = text(book.title) or _("Untitled")
    local index = number(book.index) and string.format("#%g", book.index)
    if in_series then
        if index then
            line = index .. " " .. line
        end
    elseif text(book.series) then
        line = line .. " (" .. book.series .. (index and " " .. index or "") .. ")"
    end
    local authors = names(book.authors)
    if authors ~= "" then
        line = line .. " · " .. authors
    end
    return line
end

local function fileName(book)
    local name = text(book.title) or "book"
    local author = type(book.authors) == "table" and text(book.authors[1])
    if author then
        name = name .. " - " .. author
    end
    name = util.fixUtf8(name:sub(1, 180), ""):gsub("%c", ""):gsub('[\\/:*?"<>|]', "_")
    name = util.trim(name):gsub("^[%. ]+", ""):gsub("[%. ]+$", "")
    if name == "" then
        name = "book"
    end
    return string.format("%s (%d).%s", name, book.id, (text(book.format) or "EPUB"):lower())
end

local function bookLevel(title, query, in_series)
    return {
        title = title,
        url = "/api/device/library?" .. query,
        key = "books",
        unit = "books",
        in_series = in_series,
        items = {},
        loaded = 0,
    }
end

local function groupLevel(title, by)
    return {
        title = title,
        url = "/api/device/library/groups?by=" .. by,
        key = "groups",
        unit = by,
        items = {},
        loaded = 0,
    }
end

local Library = Menu:extend{
    covers_fullscreen = true,
    is_borderless = true,
    is_popout = false,
    title_bar_fm_style = true,
}

function Library:init()
    self.stack = self.stack or { self:root() }
    local level = self:current()
    self.title = level.title
    self.subtitle = level.subtitle or ""
    self.item_table = level.items
    Menu.init(self)
    self.title_bar.right_button.callback = function()
        self:onCloseAllMenus()
    end
end

function Library:root()
    local items = {
        {
            text = _("Search…"),
            callback = function()
                self:search()
            end,
        },
    }
    local function add(title, make, arg)
        table.insert(items, {
            text = title,
            callback = function()
                self:enter(make(title, arg))
            end,
        })
    end
    add(_("Recently added"), bookLevel, "view=new")
    add(_("Authors"), groupLevel, "author")
    add(_("Series"), groupLevel, "series")
    add(_("Tags"), groupLevel, "tag")
    add(_("All books"), bookLevel, "view=all")
    return { title = _("Shelfmark library"), items = items }
end

function Library:current()
    return self.stack[#self.stack]
end

function Library:more()
    local level = self:current()
    return level.pages ~= nil and level.loaded < level.pages
end

function Library:call(method, path, wanted, done, missing)
    NetworkMgr:runWhenOnline(function()
        if self.closed or self.busy or not wanted() then
            return
        end
        self.busy = true
        local info = InfoMessage:new{ text = _("Loading…") }
        UIManager:show(info)
        UIManager:forceRePaint()
        local ran, ok, body, code = pcall(self.plugin.request, self.plugin, method, path)
        UIManager:close(info)
        self.busy = false
        local problem
        if not ran then
            logger.warn("Shelfmark: could not ask the server:", ok)
            problem = _("Something went wrong; see the log.")
        elseif not ok then
            problem = (code == 404 or code == 405) and (missing or TOO_OLD) or body
        elseif method ~= "GET" then
            done()
        else
            local answer = self.plugin:decode(body)
            if answer then
                done(answer)
            else
                problem = UNREADABLE
            end
        end
        if problem then
            UIManager:show(InfoMessage:new{ text = problem })
        end
    end)
end

function Library:append(level, list)
    for _i, found in ipairs(list) do
        if level.key == "groups" then
            local name = text(found.name)
            if name then
                table.insert(level.items, {
                    text = name,
                    mandatory = number(found.count) and string.format("%d", found.count),
                    callback = function()
                        self:enter(bookLevel(name, "view=" .. level.unit .. "&value=" .. util.urlEncode(name),
                            level.unit == "series"))
                    end,
                })
            end
        elseif number(found.id) then
            found.id = math.floor(found.id)
            table.insert(level.items, {
                text = label(found, level.in_series),
                book = found,
                callback = function()
                    self:showBook(found)
                end,
            })
        end
    end
end

function Library:loadPage(level, page, done)
    local from = self:current()
    self:call("GET", level.url .. "&page=" .. page, function()
        return self:current() == from and level.loaded == page - 1
    end, function(answer)
        local list = answer[level.key]
        if type(list) ~= "table" then
            UIManager:show(InfoMessage:new{ text = UNREADABLE })
            return
        end
        if number(answer.page) and answer.page < page then
            level.pages = level.loaded
        else
            self:append(level, list)
            level.loaded = page
            level.pages = number(answer.pages) or page
            if number(answer.total) then
                local unit = UNITS[level.unit]
                level.total = math.floor(answer.total)
                level.subtitle = T(N_(unit[1], unit[2], level.total), level.total)
            end
        end
        done()
    end)
end

function Library:enter(level)
    self:loadPage(level, 1, function()
        self:current().at = self.page
        table.insert(self.stack, level)
        self:render(1)
    end)
end

function Library:loadMore(advance)
    local level = self:current()
    local seen = #level.items
    self:loadPage(level, level.loaded + 1, function()
        self:render(advance and self:getPageNumber(seen + 1) or self.page)
    end)
end

function Library:localFiles()
    local found = {}
    for path, id in pairs(self.plugin:books()) do
        if not found[id] and lfs.attributes(path, "mode") == "file" then
            found[id] = path
        end
    end
    return found
end

function Library:status(book, here)
    local found = {}
    local read = percent(book)
    if book.finished == true then
        table.insert(found, _("Finished"))
    elseif read then
        table.insert(found, string.format("%d %%", read))
    end
    if here then
        table.insert(found, _("On device"))
    elseif book.waiting == true then
        table.insert(found, _("Waiting"))
    end
    return found[1] and table.concat(found, " · ")
end

function Library:mark(level)
    if level.key ~= "books" then
        return
    end
    local files = self:localFiles()
    for _i, item in ipairs(level.items) do
        item.mandatory = self:status(item.book, files[item.book.id])
    end
end

function Library:render(page)
    local level = self:current()
    self:mark(level)
    local books = level.key == "books"
    self.items_per_page = books and math.min(G_reader_settings:readSetting("items_per_page") or 10, 10) or nil
    self.multilines_forced = books
    self.title = level.title
    self.subtitle = level.subtitle or ""
    self.page = page
    self:switchItemTable(self.title, level.items, -1, nil, self.subtitle)
end

function Library:goBack()
    table.remove(self.stack)
    self:render(self:current().at or 1)
end

function Library:onReturn()
    if #self.stack > 1 then
        self:goBack()
    end
    return true
end

function Library:onClose()
    if #self.stack > 1 then
        self:goBack()
    else
        self:onCloseAllMenus()
    end
    return true
end

function Library:onCloseWidget()
    self.closed = true
    Menu.onCloseWidget(self)
end

function Library:updatePageInfo(select_number)
    Menu.updatePageInfo(self, select_number)
    self.page_return_arrow:enableDisable(#self.stack > 1)
    if self:more() then
        self.page_info_right_chev:enable()
        local total = self:current().total
        if total then
            self.page_info_text:setText(T(_("Page %1 of %2"), self.page, math.ceil(total / self.perpage)))
        end
    end
end

function Library:onGotoPage(page)
    Menu.onGotoPage(self, page)
    if page >= self.page_num and self:more() then
        self:loadMore()
    end
    return true
end

function Library:onNextPage()
    if self.page >= self.page_num and self:more() then
        self:loadMore(true)
        return true
    end
    return Menu.onNextPage(self)
end

function Library:onPrevPage()
    if self.page == 1 and self:more() then
        return true
    end
    return Menu.onPrevPage(self)
end

function Library:onMenuSelect(item)
    if not self.busy then
        item.callback()
    end
    return true
end

function Library:search()
    local dialog
    dialog = InputDialog:new{
        title = _("Search the library"),
        input = self.last_query or "",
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
                    text = _("Search"),
                    is_enter_default = true,
                    callback = function()
                        local query = util.trim(dialog:getInputText())
                        if query == "" then
                            return
                        end
                        UIManager:close(dialog)
                        self.last_query = query
                        self:enter(bookLevel(T(_("Search: %1"), query), "view=all&q=" .. util.urlEncode(query)))
                    end,
                },
            },
        },
    }
    UIManager:show(dialog)
    dialog:onShowKeyboard()
end

function Library:showBook(book)
    local level = self:current()
    self:call("GET", string.format("/api/device/library/%d", book.id), function()
        return self:current() == level
    end, function(detail)
        self:showDetail(book, detail)
    end, GONE)
end

function Library:showDetail(book, detail)
    local path = self:localFiles()[book.id]
    local lines = {}
    local function add(template, value)
        if value and value ~= "" then
            table.insert(lines, T(template, value))
        end
    end
    add("%1", names(detail.authors))
    local series = text(detail.series)
    if series and number(detail.index) then
        series = series .. string.format(" #%g", detail.index)
    end
    add(_("Series: %1"), series)
    add(_("Tags: %1"), names(detail.tags))
    add(_("Publisher: %1"), text(detail.publisher))
    add(_("Published: %1"), text(detail.published) and detail.published:match("^%d%d%d%d"))
    local file = {}
    table.insert(file, text(detail.format))
    if number(detail.size) then
        table.insert(file, util.getFriendlySize(detail.size))
    end
    add("%1", table.concat(file, ", "))
    local read = percent(detail)
    if detail.finished == true then
        add("%1", _("Finished"))
    elseif read then
        add(_("Read: %1 %"), read)
    end
    if path then
        add("%1", _("On this device"))
    elseif detail.waiting == true then
        add("%1", _("Waiting for the next sync"))
    end
    if text(detail.description) then
        table.insert(lines, "\n" .. detail.description)
    end

    local viewer
    local function button(title, run)
        return {
            text = title,
            callback = function()
                viewer:onClose()
                if run then
                    run()
                end
            end,
        }
    end
    local actions
    if path then
        actions = { button(_("Open"), function() self:openBook(path) end) }
    else
        actions = { button(_("Get it now"), function() self:getNow(book) end) }
        if detail.waiting ~= true then
            table.insert(actions, button(_("Send at the next sync"), function() self:sendLater(book) end))
        end
    end
    viewer = TextViewer:new{
        title = text(detail.title) or _("Untitled"),
        title_multilines = true,
        text = table.concat(lines, "\n"),
        buttons_table = { actions, { button(_("Close")) } },
    }
    UIManager:show(viewer)
end

function Library:getNow(book)
    NetworkMgr:runWhenOnline(function()
        if self.closed or self.busy then
            return
        end
        self.busy = true
        Trapper:wrap(function()
            local title = text(book.title) or _("Untitled")
            local before = UIManager:getTopmostVisibleWidget()
            local ran, path, stopped = pcall(self.plugin.get, self.plugin, book.id, fileName(book),
                T(_("Shelfmark: fetching %1…\nTap to stop."), title))
            self.busy = false
            if ran and path then
                book.waiting = false
                self:render(self.page)
                UIManager:show(ConfirmBox:new{
                    text = T(_("%1 is on this device now. Open it?"), title),
                    ok_text = _("Open"),
                    ok_callback = function()
                        self:openBook(path)
                    end,
                })
                return
            end
            if not ran then
                logger.warn("Shelfmark: could not fetch the book:", path)
            end
            if not ran or not stopped and UIManager:getTopmostVisibleWidget() == before then
                UIManager:show(InfoMessage:new{ text = _("Could not fetch this book.") })
            end
        end)
    end)
end

function Library:sendLater(book)
    self:call("POST", string.format("/api/device/library/%d/send", book.id), function()
        return true
    end, function()
        book.waiting = true
        self:render(self.page)
        UIManager:show(InfoMessage:new{ text = _("It will come with the next sync."), timeout = 3 })
    end, GONE)
end

function Library:openBook(path)
    filemanagerutil.openFile(self.plugin.ui, path, function()
        self:onCloseAllMenus()
    end, true)
end

local Browser = {}

function Browser.open(plugin)
    UIManager:show(Library:new{ plugin = plugin })
end

return Browser
