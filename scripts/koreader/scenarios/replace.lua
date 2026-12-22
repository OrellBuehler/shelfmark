local Trapper = require("ui/trapper")

local function replace_old()
    plugin():replaceOld()
    until_(function() return top().ok_text == "Replace" end, 30, "the question before replacing")
    press("Replace")
    until_(function()
        return type(top().text) == "string" and top().text:find("old files replaced", 1, true) ~= nil
    end, 40, "the result of replacing")
    local message = top().text
    closeAll()
    return message
end

return function()
    local old = HOME .. "/old/" .. BOOKS[2].title .. " - " .. BOOKS[2].author .. ".mobi"
    local lost = HOME .. "/old/A book nobody knows.mobi"
    write(old, "an old kindle copy")
    write(lost, "another old kindle file")
    local doc = sidecar(old)
    doc:saveSetting("percent_finished", 0.3)
    doc:flush()
    local beside = HOME .. "/old/another.sdr/metadata.epub.lua"
    write(beside, 'return { annotations = { { text = "months of notes" } } }')
    plugin():request("PUT", "/api/device/books/2/progress", '{"fraction":0.8}')

    local message = replace_old()
    check(message:find("1 old files replaced", 1, true), "one old file replaced: " .. message)
    check(not is_file(old), "the old file is deleted")
    check(is_file(BOOKS[2].fetched), "and the EPUB fetched")
    check(is_file(lost), "a file without a match stays")
    local at = percent_of(BOOKS[2].fetched)
    check(at and math.abs(at - 0.3) < 0.01, "the position is carried over: " .. tostring(at))
    check(is_file(beside), "another book's reading data next to the old file is kept")
    sync()
    local state = must("reading_state", { id = 2 })
    check(math.abs(state.progress - 0.8) < 0.01, "the carried position does not move the server's back: " .. state.progress)

    local mine = HOME .. "/mine/" .. BOOKS[1].name
    local old_copy = HOME .. "/mine/" .. BOOKS[1].title .. " - " .. BOOKS[1].author .. ".mobi"
    copy(BOOKS[1].source, mine)
    write(old_copy, "my old kindle copy")
    sync()
    eq(book(1), mine, "the reader's own EPUB is matched")
    replace_old()
    check(is_file(mine), "the reader's own EPUB stays")
    check(is_file(BOOKS[1].fetched), "an EPUB is fetched although an own copy of the book is on the device")
    check(is_file(old_copy) or is_file(BOOKS[1].fetched), "the old file goes only once that EPUB is there")
end
