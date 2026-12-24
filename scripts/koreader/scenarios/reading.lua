return function()
    local own = HOME .. "/own/Frankenstein - Mary Shelley.epub"
    copy(BOOKS[4].source, own)
    sync()
    synced()
    eq(book(4), own, "the reader's own copy is matched")

    open(own)
    local read = goto_percent(40)
    check(read > 0.25 and read < 0.55, "read some way into the book: " .. read)
    local text = highlight()
    close_book()
    sync()
    synced()
    local state = must("reading_state", { id = 4 })
    check(val(state) and math.abs(state.progress - read) < 0.01, "the position of a matched book reaches the server")
    local found = false
    for _, note in ipairs(must("annotations", { id = 4 })) do
        if note.text and text ~= "" and note.text:find(text:sub(1, 30), 1, true) then
            found = true
        end
    end
    check(found, "and its highlight")

    open(own)
    plugin():request("PUT", "/api/device/books/4/progress", '{"fraction":0.8}')
    close_book()
    plugin():remember("auto", true)
    open(own)
    until_(function() return top().ok_text == "Go there" end, 10, "the offer to go to the server's position")
    shot("offer")
    press("Go there")
    paint()
    local now = reader().rolling:getLastPercent()
    check(math.abs(now - 0.8) < 0.05, "a newer position on the server is taken over when accepted: " .. now)

    plugin():remember("auto", false)
    plugin():request("PUT", "/api/device/books/4/progress",
        '{"fraction":0.3,"position":"/body/DocFragment[2]/body/main/div[900]/div[2]/img.0"}')
    close_book()
    plugin():remember("auto", true)
    open(own)
    until_(function() return top().ok_text == "Go there" end, 10, "the offer to go to a position of another copy")
    press("Go there")
    paint()
    now = reader().rolling:getLastPercent()
    check(math.abs(now - 0.3) < 0.05, "a position this copy does not have is reached by its percentage: " .. now)

    read = goto_percent(90)
    close_book()
    local waited = 0
    repeat
        wait(0.5)
        waited = waited + 0.5
        state = must("reading_state", { id = 4 })
    until math.abs(state.progress - read) < 0.01 or waited > 15
    check(math.abs(state.progress - read) < 0.01, "closing a book sends the position by itself")
    plugin():remember("auto", false)

    local copy_of_moby = HOME .. "/own/" .. BOOKS[2].name
    copy(BOOKS[2].source, copy_of_moby)
    open(copy_of_moby)
    goto_percent(5)
    close_book()
    plugin():request("PUT", "/api/device/books/2/progress", '{"fraction":0.8}')
    sync()
    eq(book(2), copy_of_moby, "an older copy of another book is matched")
    sync()
    state = must("reading_state", { id = 2 })
    check(math.abs(state.progress - 0.8) < 0.01, "linking an old copy does not move the server's position back: " .. state.progress)

    open(copy_of_moby)
    read = goto_percent(90)
    close_book()
    sync()
    state = must("reading_state", { id = 2 })
    check(math.abs(state.progress - read) < 0.01, "later reading of that copy goes up: " .. state.progress)

    local function old_copy(id)
        local path = HOME .. "/own/" .. BOOKS[id].name
        copy(BOOKS[id].source, path)
        open(path)
        local at = goto_percent(20)
        close_book()
        return path, at
    end
    local function on_server(id)
        local found = val(must("reading_state", { id = id }))
        return found and val(found.progress) or 0
    end

    local pride, at = old_copy(3)
    sync()
    sync()
    eq(book(3), pride, "a copy of a book the server has no position for is matched")
    check(math.abs(on_server(3) - at) < 0.01, "and its position goes up: " .. on_server(3))

    old_copy(1)
    intercept("GET /api/device/books/1/progress", function()
        return refuse(500)
    end)
    sync()
    eq(on_server(1), 0, "when the server cannot say its position, a freshly matched copy uploads none")
    intercept("GET /api/device/books/1/progress", nil)
    sync()

    local class = getmetatable(plugin())
    local request = class.request
    local uploads = {}
    class.request = function(self, method, path, ...)
        if method ~= "GET" and (path:match("/progress$") or path:match("/annotations$")) then
            table.insert(uploads, method .. " " .. path)
        end
        return request(self, method, path, ...)
    end
    sync()
    sync()
    uploads = {}
    sync()
    eq(table.concat(uploads, " | "), "", "a sync with nothing new uploads no reading data")
    open(pride)
    read = goto_percent(60)
    close_book()
    uploads = {}
    sync()
    class.request = request
    local others = {}
    for _, sent in ipairs(uploads) do
        if not sent:find("/books/3/", 1, true) then
            table.insert(others, sent)
        end
    end
    check(#uploads > 0 and #others == 0, "after reading one book only that one is uploaded: " .. table.concat(uploads, " | "))
    check(math.abs(on_server(3) - read) < 0.01, "with its new position: " .. on_server(3))

    local list = {}
    local function add(words, note)
        local n = #list + 1
        local at = "/body/DocFragment[2]/body/p[" .. n .. "]/text().0"
        table.insert(list, { datetime = string.format("2026-01-02 03:%02d:%02d", math.floor(n / 60), n % 60),
            page = at, pos0 = at, pos1 = at, text = words, note = note, drawer = "lighten" })
    end
    add("vertical before\vafter", "note\1with\ttab")
    add("broken before\128after")
    add("huge " .. string.rep("x", 1100000))
    for i = 1, 150 do
        add("many " .. i .. " " .. string.rep('"', 8000))
    end
    local rough = sidecar(book(1))
    rough:saveSetting("annotations", list)
    rough:flush()
    local biggest = 0
    intercept("POST /api/device/books/1/annotations", function(body, real)
        biggest = math.max(biggest, #body)
        return real()
    end)
    sync()
    intercept("POST /api/device/books/1/annotations", nil)
    synced()
    check(biggest > 0 and biggest <= 600 * 1024, "in requests the server takes: the largest has " .. biggest .. " bytes")
    local notes = must("annotations", { id = 1 })
    eq(#notes, #list, "highlights with odd bytes, a huge one and very many all reach the server")
    local clean
    for _, note in ipairs(notes) do
        if note.text and note.text:find("vertical", 1, true) == 1 then
            clean = note.text
        end
    end
    eq(clean, "vertical beforeafter", "without control characters")

    local function read_session(page)
        local conn = require("lua-ljsqlite3/init").open(require("datastorage"):getSettingsDir() .. "/statistics.sqlite3")
        conn:exec([[CREATE TABLE IF NOT EXISTS book (id integer PRIMARY KEY autoincrement, title text, authors text,
            notes integer, last_open integer, highlights integer, pages integer, series text, language text, md5 text,
            total_read_time integer, total_read_pages integer);
            CREATE TABLE IF NOT EXISTS page_stat_data (id_book integer, page integer NOT NULL DEFAULT 0,
            start_time integer NOT NULL DEFAULT 0, duration integer NOT NULL DEFAULT 0,
            total_pages integer NOT NULL DEFAULT 0, UNIQUE (id_book, page, start_time));
            INSERT INTO book (title, md5) VALUES ('Session', 'abc');]])
        conn:exec("INSERT INTO page_stat_data SELECT max(id), " .. page .. ", " .. os.time() .. ", 60, 100 FROM book;")
        conn:close()
    end
    sync()
    local posts, answer = 0, nil
    intercept("POST /api/device/stats", function(_, real)
        posts = posts + 1
        if answer then
            return refuse(answer)
        end
        return real()
    end)
    wait(1.1)
    read_session(1)
    answer = 502
    sync()
    synced()
    eq(posts, 1, "reading time is offered while the server fails")
    answer = nil
    sync()
    eq(posts, 2, "and offered again")
    sync()
    eq(posts, 2, "but only until it is accepted")
    wait(1.1)
    read_session(2)
    answer = 422
    sync()
    answer = nil
    sync()
    eq(posts, 3, "what the server refuses as wrong is not offered for ever")
    intercept("POST /api/device/stats", nil)
end
