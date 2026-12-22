local Event = require("ui/event")
local UIManager = require("ui/uimanager")

local function browser()
    return find_widget(function(w) return w.stack ~= nil and w.item_table ~= nil end)
end

local function row(text)
    paint()
    for _, shown in ipairs(browser().item_group) do
        if shown.entry and shown.entry.text:find(text, 1, true) then
            return shown
        end
    end
end

local function choose(text)
    local found = row(text)
    if not found then
        say("FAIL", "no row", text)
        return false
    end
    tap(found.dimen, text)
    paint()
    return true
end

local function up()
    tap(browser().page_return_arrow.dimen, "the return arrow")
    paint()
end

local function to_the_end()
    for _ = 1, 40 do
        local menu = browser()
        local page, items = menu.page, #menu.item_table
        tap(menu.page_info_right_chev.dimen, "the next page")
        paint()
        if menu.page == page and #menu.item_table == items then
            return
        end
    end
end

local function texts()
    local found = {}
    for i, item in ipairs(browser().item_table) do
        found[i] = item.text
    end
    return found
end

local function buttons()
    local found = {}
    for _, line in ipairs(top().button_table.layout) do
        for _, button in ipairs(line) do
            table.insert(found, button.text)
        end
    end
    return table.concat(found, ", ")
end

local function browse()
    ui():handleEvent(Event:new("ShelfmarkBrowse"))
    paint()
    return browser()
end

local function search_dialog()
    return find_widget(function(w) return w.title == "Search the library" end)
end

local function queued(id)
    for _, entry in ipairs(must("kindle_status").queue) do
        if entry.bookId == id then
            return entry
        end
    end
end

return function()
    add_books(110, "Shelf")
    must("update_book", { id = 2, patch = { comments = "<p>Call me <b>Ishmael</b>.</p><p>A second paragraph.</p>" } })
    must("update_book", { id = 4, patch = { tags = { "Horror", "Fun / 100%" } } })
    closeAll()

    local menu = browse()
    check(menu, "the browser opens")
    eq(table.concat(texts(), " | "), "Search… | Recently added | Authors | Series | Tags | All books", "what it offers")

    choose("All books")
    eq(menu.title, "All books", "all books")
    eq(menu.subtitle, "114 books", "with their number")
    eq(#menu.item_table, 50, "fifty are loaded at first")
    check(texts()[1]:find("Alice", 1, true) == 1, "by title: " .. tostring(texts()[1]))
    shot("all-books")
    to_the_end()
    eq(#menu.item_table, 114, "paging on loads the rest")
    check(texts()[114]:find("Shelf 110", 1, true) == 1, "down to the last one")
    up()
    eq(menu.title, "Shelfmark library", "back at the start")

    choose("Recently added")
    check(texts()[1]:find("Shelf 110", 1, true) == 1, "the newest first: " .. tostring(texts()[1]))
    up()

    choose("Authors")
    eq(menu.subtitle, "114 authors", "authors with their number")
    eq(#menu.item_table, 100, "a hundred are loaded at first")
    choose("Herman Melville")
    eq(#menu.item_table, 1, "one book of that author")
    check(texts()[1]:find("Moby Dick", 1, true), "Moby Dick")
    up()
    to_the_end()
    eq(#menu.item_table, 114, "paging on loads the other authors")
    up()

    choose("Series")
    eq(table.concat(texts(), " | "), "Test Series", "the series")
    eq(menu.item_table[1].mandatory, "2", "with two books")
    choose("Test Series")
    check(texts()[1]:find("#1 Pride", 1, true) == 1 and texts()[2]:find("#2 Alice", 1, true) == 1,
        "its books by number: " .. table.concat(texts(), " | "))
    shot("series")
    up()
    up()

    choose("Tags")
    eq(table.concat(texts(), " | "), "Classic | Fantasy | Fun / 100% | Horror | Sea", "the tags by name")
    choose("Fun / 100%")
    check(#menu.item_table == 1 and texts()[1]:find("Frankenstein", 1, true), "a tag with odd characters lists its book")
    up()
    choose("Classic")
    eq(#menu.item_table, 3, "the books with a tag")
    up()
    up()

    choose("Search…")
    local dialog = search_dialog()
    check(dialog, "the search dialog")
    press("Search", dialog)
    paint()
    check(search_dialog() == dialog, "an empty search does nothing")
    dialog:setInputText("  melville ")
    shot("search")
    press("Search", dialog)
    paint()
    eq(#menu.item_table, 1, "searching by author finds the book")
    check(texts()[1] and texts()[1]:find("Moby Dick", 1, true), "Moby Dick again")
    up()
    choose("Search…")
    dialog = search_dialog()
    eq(dialog:getInputText(), "melville", "the last search is remembered")
    dialog:setInputText('nothing & "like" this 100%')
    press("Search", dialog)
    paint()
    check(browser() == menu and menu.title:find("Search: ", 1, true), "a search with odd characters is asked")
    check(#menu.item_table == 0 or menu.item_table[1].book == nil, "and finds nothing")
    up()

    choose("All books")
    choose("Moby Dick")
    local view = top()
    eq(view.title, "Moby Dick", "the dialog of a book")
    for _, part in ipairs({ "Herman Melville", "Tags: Classic, Sea", "EPUB", "Call me Ishmael.", "A second paragraph." }) do
        check(view.text:find(part, 1, true), "names " .. part)
    end
    check(not view.text:find("<", 1, true), "without markup")
    check(not view.text:find("null", 1, true) and not view.text:find("function", 1, true), "and without missing values")
    eq(buttons(), "Get it now, Send at the next sync, Close", "what can be done with a book that is elsewhere")
    shot("book")
    press("Send at the next sync")
    paint()
    eq(top().text, "It will come with the next sync.", "sent for later")
    UIManager:close(top())
    local waiting = queued(2)
    check(waiting and not val(waiting.delivered), "the server has it waiting")
    eq(row("Moby Dick").entry.mandatory, "Waiting", "the row says so")
    choose("Moby Dick")
    eq(buttons(), "Get it now, Close", "a waiting book is not sent twice")
    press("Close")
    paint()

    choose("Frankenstein")
    press("Get it now")
    until_(function() return top().ok_text == "Open" end, 30, "the book to arrive")
    paint()
    shot("fetched")
    eq(book(4), BOOKS[4].fetched, "fetched on the spot and linked")
    check(is_file(book(4)) and read_file(book(4)) == read_file(BOOKS[4].source), "and whole")
    local listed = queued(4)
    check(listed and val(listed.delivered), "the server lists it as delivered")
    press("Cancel")
    paint()
    eq(row("Frankenstein").entry.mandatory, "On device", "the row says it is here")
    closeAll()
    finish(book(4))
    sync()
    eq(count_books(), 2, "the next sync brings the waiting book and nothing twice")
    closeAll()
    menu = browse()
    choose("All books")
    eq(row("Frankenstein").entry.mandatory, "Finished · On device", "a finished book says so")
    choose("Frankenstein")
    eq(buttons(), "Open, Close", "what can be done with a book on the device")
    press("Open")
    until_(function() return reader() and reader().document and reader().document.file == BOOKS[4].fetched end, 20,
        "the book to open")
    wait(1)
    check(not browser(), "the browser is gone once the book is open")

    menu = browse()
    check(menu, "the browser opens over the reader")
    choose("All books")
    choose("Pride and Prejudice")
    press("Get it now")
    until_(function() return top().ok_text == "Open" end, 30, "the second book to arrive")
    press("Open")
    until_(function() return reader() and reader().document and reader().document.file == BOOKS[3].fetched end, 20,
        "the other book to open")
    wait(1)
    check(not browser(), "the browser is gone after switching books")
    close_book()

    menu = browse()
    intercept("GET /api/device/library?view=new&page=1", function()
        return false, "Could not reach http://nas.local"
    end)
    choose("Recently added")
    eq(top().text, "Could not reach http://nas.local", "an unreachable server is said")
    UIManager:close(top())
    intercept("GET /api/device/library?view=all&page=1", function()
        return refuse(500)
    end)
    choose("All books")
    eq(top().text, "The server answered 500", "as is a failing one")
    UIManager:close(top())
    intercept("GET /api/device/library?view=all&page=1", nil)
    choose("All books")
    must("delete_books", { ids = { 2 } })
    choose("Moby Dick")
    eq(top().text, "This book is no longer in the library.", "a book gone meanwhile is said")
    UIManager:close(top())
    tap(menu.title_bar.right_button.dimen, "close")
    paint()
    check(not browser(), "the close button leaves the browser from any level")
end
