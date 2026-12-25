local MOST = 500
local WORDS = 3
local LENGTH = 60
local AROUND = 15

local Words = {}

local function around(ui)
    local highlight = ui.highlight
    if type(highlight) ~= "table" or type(highlight.getSelectedWordContext) ~= "function" then
        return nil
    end
    local ok, before, after = pcall(highlight.getSelectedWordContext, highlight, AROUND)
    if ok then
        return type(before) == "string" and before or nil, type(after) == "string" and after or nil
    end
end

function Words.looked(plugin, word)
    local file = plugin.ui.document and plugin.ui.document.file
    local id = file and plugin:books()[file]
    if not id or type(word) ~= "string" or plugin:setting("collect_words") == false then
        return
    end
    local _word, count = word:gsub("%S+", "")
    if count == 0 or count > WORDS or #word > LENGTH then
        return
    end
    local before, after = around(plugin.ui)
    local list = plugin:table("words")
    for i = #list, 1, -1 do
        if list[i].word == word or #list - i >= MOST - 1 then
            table.remove(list, i)
        end
    end
    table.insert(list, { book = id, word = word, before = before, after = after, at = os.time() })
    plugin:save()
end

function Words.body(plugin)
    local list = {}
    for i, one in ipairs(plugin:table("words")) do
        list[i] = one
    end
    return #list > 0 and list or nil
end

function Words.sent(plugin, sent)
    local gone = {}
    for _i, one in ipairs(sent or {}) do
        gone[one] = true
    end
    local list = plugin:table("words")
    for i = #list, 1, -1 do
        if gone[list[i]] then
            table.remove(list, i)
        end
    end
end

return Words
