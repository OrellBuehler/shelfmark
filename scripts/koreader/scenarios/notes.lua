return function()
    local Event = require("ui/event")
    local JSON = require("json")
    local UIManager = require("ui/uimanager")

    local function cover(event)
        UIManager:broadcastEvent(Event:new(event))
    end
    local function web(notes)
        local at = os.time() * 1000
        for _, note in ipairs(notes) do
            note.updated = at
        end
        local answer = quick("sync", {
            device = { id = "browser", name = "Browser" }, sentAt = at, annotations = notes,
        })
        if not answer or #answer.refused > 0 then
            say("FAIL", "the browser's change was refused", answer and JSON.encode(answer.refused))
        end
    end
    local function marked(id, chapter, text, more)
        local note = {
            id = id, book = 1, text = text, color = "yellow",
            locator = { href = "c" .. chapter .. ".xhtml", text = { highlight = text } },
        }
        for key, value in pairs(more or {}) do
            note[key] = value
        end
        return note
    end
    local function paragraph(seed)
        local all, words = {}, "river lantern quiet harbor meadow copper orchard window sparrow winter ledger compass "
            .. "thunder velvet marble cedar island pepper journey candle"
        for word in words:gmatch("%a+") do
            table.insert(all, word)
        end
        words = {}
        for i = 0, 69 do
            table.insert(words, all[(seed * 7 + i * 3 + i * i) % #all + 1])
        end
        return (table.concat(words, " "):gsub("^%a", string.upper)) .. "."
    end
    local function on_server(id)
        local found, count = {}, 0
        for _, note in ipairs(quick("annotations", { id = id or 1 })) do
            found[val(note.text)] = note
            count = count + 1
        end
        return found, count
    end
    local function list()
        return reader().annotation.annotations
    end
    local function here(text)
        for index, a in ipairs(list()) do
            if a.text == text then
                return a, index
            end
        end
    end
    local function words_of(a)
        return a and (reader().document:getTextFromXPointers(a.pos0, a.pos1):gsub("%s+", " "))
    end
    local function away_and_back()
        cover("Suspend")
        cover("Resume")
        wait(2)
    end

    record()
    send({ 1, 2 })
    web({
        marked("first", 4, "Paragraph 405 begins here.", { note = "from the browser", color = "pink" }),
        marked("second", 2, "Paragraph 203 begins"),
        marked("long", 3, "begins here. " .. paragraph(303) .. " Paragraph 304 begins"),
    })
    sync()
    synced()
    plugin():remember("auto", false)

    open(book(1))
    eq(#list(), 0, "nothing changes in the book below a message")
    closeAll()
    reader().rolling:onGotoViewRel(1)
    wait(0.5)
    eq(#list(), 3, "highlights made in the browser are in the book when it is opened")
    local first = here("Paragraph 405 begins here.")
    eq(words_of(first), "Paragraph 405 begins here.", "on the right words")
    eq(first and first.note, "from the browser", "with the note")
    eq(first and first.color, "red", "and the colour")
    eq(first and first.chapter, "Chapter 4", "and the chapter")
    local long = list()[2]
    check(words_of(long):find("^begins here%. .*Paragraph 304 begins$"), "a highlight over two paragraphs: " .. words_of(long))
    reader():handleEvent(Event:new("GotoXPointer", first.pos0))
    shot("from-the-browser")
    check(next(reader().view.highlight.page_boxes[reader().document:getCurrentPage()] or {}), "and it is drawn")
    local before = #asked("/api/device/notes")
    away_and_back()
    eq(#asked("/api/device/notes"), before, "nothing is asked for with automatic syncing off")

    plugin():remember("auto", true)
    local mine = highlight()
    wait(1.2)
    cover("Suspend")
    local found, count = on_server()
    eq(count, 4, "a highlight made on the device is on the server when the cover closes")
    check(found[mine] and found[mine].position:find("^epubcfi%("), "at a place the browser can show")
    eq(val(found["Paragraph 405 begins here."].note), "from the browser", "and the others are as they were")
    local own = found[mine]
    web({
        { id = own.id, book = 1, cfi = own.position, text = mine, color = "blue", note = "written in the browser" },
        { id = "second", book = 1, deleted = true },
    })
    cover("Resume")
    until_(function() return #list() == 3 end, 10, "the highlight deleted in the browser to go")
    eq(here("Paragraph 203 begins"), nil, "a highlight deleted in the browser goes from the open book")
    eq(here(mine).note, "written in the browser", "a note written in the browser is on the device's own highlight")
    eq(here(mine).color, "blue", "and its colour")
    shot("changed")

    wait(1.2)
    here("Paragraph 405 begins here.").note = "edited on the device"
    local _, index = here("Paragraph 405 begins here.")
    reader().highlight:updateHighlight(index, 1, 1, false)
    local longer = list()[index].text
    away_and_back()
    found, count = on_server()
    eq(count, 3, "changing a highlight on the device adds none")
    eq(found[longer] and found[longer].id, "first", "a highlight made longer on the device is the same one: " .. longer)
    eq(found[longer] and val(found[longer].note), "edited on the device", "with the note edited on the device")

    _, index = here(mine)
    reader().highlight:updateHighlight(index, 0, 1, false)
    local shorter = list()[index].text
    away_and_back()
    found, count = on_server()
    eq(count, 3, "moving the start of the device's own highlight adds none either")
    eq(found[shorter] and found[shorter].id, own.id, "it is still the same one: " .. shorter)
    eq(#list(), 3, "and the device has it once")

    _, index = here(shorter)
    reader().highlight:deleteHighlight(index)
    away_and_back()
    found, count = on_server()
    eq(count, 2, "a highlight deleted on the device goes from the server")
    eq(found[shorter], nil, "the right one")
    eq(#list(), 2, "and it does not come back")

    before = #asked("/annotations$")
    away_and_back()
    eq(#asked("/annotations$"), before, "nothing is sent when nothing changed")

    plugin():remember("auto", false)
    close_book()
    local rough = sidecar(book(1))
    local kept = rough:readSetting("annotations")
    table.remove(kept, 1)
    rough:saveSetting("annotations", kept)
    rough:flush()
    closeAll()
    sync()
    synced()
    _, count = on_server()
    eq(count, 2, "a highlight that was lost on the device stays on the server")
    open(book(1))
    eq(#list(), 1, "the device misses it")
    closeAll()
    sync()
    synced()
    eq(#list(), 2, "and gets it back")
    close_book()
    sidecar(book(1)):purge()
    open(book(1))
    eq(#list(), 0, "a book that was reset has no highlights")
    closeAll()
    sync()
    synced()
    eq(#list(), 2, "until the next sync")

    reader().highlight:deleteHighlight(1)
    close_book()
    web({ marked("offline", 5, "Paragraph 505 begins here.") })
    closeAll()
    sync()
    synced()
    closeAll()
    _, count = on_server()
    eq(count, 2, "a highlight deleted without a connection goes at the next sync")
    open(book(1))
    check(here("Paragraph 505 begins here."), "and one made in the browser meanwhile is there")
    close_book()

    inside("wrap", "2", book(2))
    web({ marked("different", 3, "Paragraph 305 begins here.", { book = 2 }) })
    closeAll()
    sync()
    synced()
    closeAll()
    open(book(2))
    local different = here("Paragraph 305 begins here.")
    eq(words_of(different), "Paragraph 305 begins here.", "a highlight is found by its words in a different file of the book")
    check(different and different.pos0:find("/div", 1, true), "which is built differently: " .. tostring(different and different.pos0))
    reader():handleEvent(Event:new("GotoXPointer", different.pos0))
    mine = highlight()
    sync()
    synced()
    found = on_server(2)
    check(found[mine] and found[mine].position:find("^epubcfi%("), "and one made there is found on the server")
    close_book()

    local odd = JSON.decode(inside("odd"))[1]
    send({ odd })
    closeAll()
    sync()
    synced()
    open(book(odd))
    local document = reader().document
    local words, word = {}, document:getPageXPointer(1)
    while word and word ~= words[#words] do
        table.insert(words, word)
        word = document:getNextVisibleWordStart(word)
    end
    local function ink(text)
        return (text:gsub("%s+", ""):gsub("\194\173", ""):gsub("\194\160", ""))
    end
    local wanted, count_wanted = {}, 0
    for i = 1, #words - 6 do
        local chapter = words[i]:match("DocFragment%[(%d+)%]")
        if words[i + 6]:find("DocFragment[" .. chapter .. "]", 1, true) and (chapter ~= "2" or i % 100 == 0) then
            local text = document:getTextFromXPointers(words[i], words[i + 6])
            local a = {
                page = words[i], pos0 = words[i], pos1 = words[i + 6], text = text, drawer = "lighten",
                datetime = os.date("%Y-%m-%d %H:%M:%S", 1700000000 + i),
            }
            reader().annotation:addItem(a)
            wanted[ink(text)] = true
            count_wanted = count_wanted + 1
        end
    end
    closeAll()
    sync()
    synced()
    local ok, body = plugin():request("POST", "/api/device/notes",
        JSON.encode({ now = os.time(), books = { [tostring(odd)] = 0 } }))
    check(ok, "the server gives them back")
    local right, wrong = 0, 0
    for _, note in ipairs(plugin():decode(body).notes) do
        local there = val(note.pos0) and val(note.pos1) and document:getTextFromXPointers(note.pos0, note.pos1)
        if there and ink(there) == ink(note.text) then
            right = right + 1
        else
            wrong = wrong + 1
            say("INFO", note.text, "became", tostring(val(note.pos0)), tostring(val(note.pos1)), tostring(there))
        end
    end
    check(right > 100, "highlights that are the same on the server and back: " .. right .. " of " .. count_wanted)
    eq(wrong, 0, "and none that are not")
    close_book()

    local document_id = JSON.decode(inside("pdf"))[1]
    send({ document_id })
    closeAll()
    sync()
    synced()
    closeAll()
    open(book(document_id))
    local from, to = { page = 1, x = 70, y = 95 }, { page = 1, x = 200, y = 95 }
    local text = "Words in a document"
    for i, words in ipairs({ text, "to be deleted" }) do
        reader().annotation:addItem({
            page = 1, pos0 = from, pos1 = to, text = words, drawer = "lighten",
            datetime = os.date("%Y-%m-%d %H:%M:%S", os.time() - 60 * i),
        })
    end
    sync()
    synced()
    closeAll()
    found, count = on_server(document_id)
    eq(count, 2, "highlights in a PDF are on the server")
    eq(found[text].position, "epubcfi(/6/2)", "on their page")
    web({
        { id = found[text].id, book = document_id, text = text, color = "green", note = "about a PDF" },
        { id = found["to be deleted"].id, book = document_id, deleted = true },
        {
            id = "elsewhere", book = document_id, text = "from elsewhere", color = "yellow",
            cfi = "epubcfi(/6/2)",
        },
    })
    sync()
    synced()
    eq(#list(), 1, "one deleted in the browser goes from the PDF, and none is added")
    eq(list()[1].note, "about a PDF", "and a note from the browser is there")
    eq(list()[1].color, "green", "with its colour")
end
