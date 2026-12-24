return function()
    local Event = require("ui/event")
    local JSON = require("json")
    local UIManager = require("ui/uimanager")
    local http = require("socket.http")
    local ltn12 = require("ltn12")
    local env = JSON.decode(read_file(RUN .. "/env.json"))

    local function quick(op, body)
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
    local function web(id, cfi, progress)
        wait(0.002)
        quick("set_reading_state",
            { state = { bookId = id, format = "EPUB", position = cfi, progress = progress, updated = "" } })
    end
    local function web_place(id)
        local state = quick("reading_state", { id = id })
        return state and state.format == "EPUB" and val(state.position) or "none"
    end
    local function ink(text)
        return (text:gsub("%s+", ""):gsub("\194\173", ""))
    end
    local function document()
        return reader().document
    end
    local function page()
        return document():getCurrentPage()
    end
    local function top_of(number)
        return document():getPageXPointer(number)
    end
    local function shows(text)
        return document():getTextFromXPointers(top_of(page()), top_of(page() + 1)):find(text, 1, true) ~= nil
    end
    local function cfi_of(xpointer)
        local chapter, paragraph, offset = xpointer:match("DocFragment%[(%d+)%]/.*p%[(%d+)%]/text%(%)[%[%]1]*%.(%d+)$")
        return chapter and string.format("epubcfi(/6/%d!/4/%d/1:%d)", chapter * 2, paragraph * 2 + 2, offset) or xpointer
    end
    local function cover(event)
        UIManager:broadcastEvent(Event:new(event))
    end
    local function turn()
        reader().rolling:onGotoViewRel(1)
        wait(1.2)
    end

    local odd = JSON.decode(inside("odd"))[1]
    send({ odd, 1, 2 })
    sync()
    synced()

    open(book(odd))
    local words, word = {}, top_of(1)
    while word and word ~= words[#words] do
        table.insert(words, word)
        word = document():getNextVisibleWordStart(word)
    end
    local uri = "/api/device/books/" .. odd .. "/progress"
    local tried, wrong = 0, 0
    for i = 1, #words - 6 do
        if not words[i]:find("DocFragment[2]", 1, true) or i % 100 == 0 then
            tried = tried + 1
            local here = ink(document():getTextFromXPointers(words[i], words[i + 6]))
            plugin():request("PUT", uri, JSON.encode({ fraction = 0.5, position = words[i] }))
            local cfi = web_place(odd)
            web(odd, cfi, 0.5)
            local _, body = plugin():request("GET", uri)
            local there = plugin():decode(body)
            local text, back = ink(val(there.text) or ""), val(there.position) or ""
            local shared = math.min(#text, #here)
            if shared == 0 or text:sub(1, shared) ~= here:sub(1, shared)
                    or document():compareXPointers(words[i], back) ~= 0 then
                wrong = wrong + 1
                say("FAIL", words[i], "became", cfi, "and", back, "at", text, "instead of", here)
            end
        end
    end
    check(tried > 100, "words tried: " .. tried)
    eq(wrong, 0, "every word is the same place on the server")
    close_book()

    plugin():remember("auto", true)
    web(1, "epubcfi(/6/8!/4/14/1:0)", 0.9)
    open(book(1))
    until_(function() return shows("Paragraph 405 begins") end, 10, "the paragraph open in the browser")
    shot("paragraph")
    check(shows("Paragraph 405 begins"), "a book opens at the browser's sentence, not at its percentage")
    turn()
    cover("Suspend")
    eq(web_place(1), cfi_of(top_of(page())), "the browser gets the first word on the page")

    local here = reader().rolling:getLastPercent()
    local at = page()
    web(1, cfi_of(top_of(at + 1)), here + 0.002)
    cover("Resume")
    until_(function() return page() == at + 1 end, 10, "the next page")
    eq(page(), at + 1, "a single page read elsewhere counts")
    cover("Suspend")
    local rest = document():getNextVisibleWordStart(top_of(at + 1))
    web(1, cfi_of(rest), here + 0.004)
    cover("Resume")
    wait(4)
    check(page() == at + 1 and not top().ok_text, "a place further down the same page changes nothing")
    cover("Suspend")
    close_book()

    inside("wrap", "2", book(2))
    web(2, "epubcfi(/6/6!/4/14/1:0)", 0.9)
    open(book(2))
    check(top_of(page()):find("/div/div/", 1, true) or top_of(page()):find("/div[1]/", 1, true),
        "the file on the device is built differently: " .. top_of(page()))
    until_(function() return shows("Paragraph 305 begins") end, 10, "the paragraph in a different file")
    check(shows("Paragraph 305 begins"), "a different file of the book opens at the sentence too")
    turn()
    cover("Suspend")
    eq(web_place(2), cfi_of(top_of(page())), "and the browser gets the place in its own file")
    plugin():remember("auto", false)
end
