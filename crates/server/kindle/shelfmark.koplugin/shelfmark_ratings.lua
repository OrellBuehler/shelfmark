local BookList = require("ui/widget/booklist")
local ButtonDialog = require("ui/widget/buttondialog")
local DocSettings = require("docsettings")
local Log = require("shelfmark_log")
local Notification = require("ui/widget/notification")
local UIManager = require("ui/uimanager")
local _ = require("gettext")
local T = require("ffi/util").template
local logger = Log.logger

local STARS = 5
local MOST = 2000
local NAME = "shelfmark_rating"
local RATES_ITSELF = { book_status = true, book_status_file_browser = true }

local Ratings = {}

function Ratings.of(plugin, path)
    local ui = plugin:isOpen(path)
    local doc = ui and ui.doc_settings
    if not doc and DocSettings:hasSidecarFile(path) then
        doc = DocSettings:open(path)
    end
    local summary = doc and doc:readSetting("summary")
    local stars = type(summary) == "table" and tonumber(summary.rating)
    if stars and stars >= 1 and stars <= STARS then
        return math.floor(stars)
    end
    return nil
end

function Ratings.begin(plugin, path, id)
    local known = plugin:table("rated")
    if known[tostring(id)] == nil and not Ratings.of(plugin, path) then
        known[tostring(id)] = 0
    end
end

function Ratings.give(plugin, path, id, stars)
    plugin:table("ratings")[tostring(id)] = stars
    plugin:save()
    local ui = plugin:isOpen(path)
    if ui and ui.doc_settings then
        local summary = ui.doc_settings:readSetting("summary") or {}
        summary.rating = stars
        ui.doc_settings:saveSetting("summary", summary)
        BookList.setBookInfoCacheProperty(path, "rating", stars)
    end
end

function Ratings.collect(plugin)
    local given, known = plugin:table("ratings"), plugin:table("rated")
    local checked = plugin:table("checked_ratings")
    local found, seen = {}, {}
    for path, id in pairs(plugin:books()) do
        local key = tostring(id)
        local stamp = plugin:stamp(path)
        seen[key] = true
        if given[key] or not stamp or checked[key] ~= stamp then
            local stars = Ratings.of(plugin, path) or given[key]
            if stars and (given[key] or stars ~= known[key]) then
                table.insert(found, {
                    book = id, stars = stars, path = path, stamp = stamp,
                    initial = not given[key] and known[key] == nil or nil,
                })
            else
                known[key] = known[key] or 0
                checked[key] = stamp
            end
        end
    end
    for key, stars in pairs(given) do
        if not seen[key] then
            table.insert(found, { book = tonumber(key), stars = stars })
        end
    end
    for i = #found, MOST + 1, -1 do
        found[i] = nil
    end
    return found
end

function Ratings.body(found)
    if #found == 0 then
        return nil
    end
    local list = {}
    for i, one in ipairs(found) do
        list[i] = { book = one.book, rating = one.stars * 2, initial = one.initial }
    end
    return list
end

function Ratings.sent(plugin, found)
    local given, known = plugin:table("ratings"), plugin:table("rated")
    local checked = plugin:table("checked_ratings")
    for _i, one in ipairs(found) do
        local key = tostring(one.book)
        given[key] = nil
        if one.path then
            known[key], checked[key] = one.stars, one.stamp
            Log.book("rated", one.path, T(_("%1 of %2 stars"), one.stars, STARS))
        end
    end
end

function Ratings.ask(plugin, after)
    local ui = plugin.ui
    local file = ui.document and ui.document.file
    local id = file and plugin:books()[file]
    if not id or plugin.declined or plugin:setting("ask_rating") == false
        or RATES_ITSELF[G_reader_settings:readSetting("end_document_action") or ""]
        or plugin:table("ratings")[tostring(id)] or Ratings.of(plugin, file) then
        return false
    end
    local top = UIManager:getTopmostVisibleWidget()
    if top and top.name == NAME then
        return true
    end
    local dialog
    local stars = {}
    for i = 1, STARS do
        stars[i] = {
            text = "☆",
            font_size = 40,
            font_bold = false,
            no_vertical_sep = true,
            callback = function()
                UIManager:close(dialog)
                Ratings.give(plugin, file, id, i)
                after()
                UIManager:show(Notification:new{ text = T(_("Rated %1 of %2 stars"), i, STARS) })
            end,
        }
    end
    local title = ui.doc_props and ui.doc_props.display_title or file:match("[^/]*$")
    dialog = ButtonDialog:new{
        name = NAME,
        title = T(_("How did you like “%1”?"), title),
        title_align = "center",
        buttons = {
            stars,
            {
                {
                    text = _("Not now"),
                    callback = function()
                        plugin.declined = true
                        UIManager:close(dialog)
                        after()
                    end,
                },
            },
        },
        tap_close_callback = function()
            plugin.declined = true
            UIManager:nextTick(after)
        end,
    }
    UIManager:show(dialog)
    return true
end

function Ratings.hook(plugin)
    local status = plugin.ui.status
    local ended = type(status) == "table" and status.onEndOfBook
    if type(ended) ~= "function" then
        return
    end
    status.onEndOfBook = function(this, ...)
        local ran, asked = pcall(Ratings.ask, plugin, function()
            ended(this)
        end)
        if not ran then
            logger.warn("Shelfmark: could not ask for a rating:", asked)
        elseif asked then
            return
        end
        return ended(this, ...)
    end
end

return Ratings
