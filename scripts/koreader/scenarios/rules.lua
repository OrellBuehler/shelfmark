local function rules(value, target)
    local _, status = rpc("kindle_set_rules",
        '{"target":"' .. (target or TARGET) .. '","rules":' .. value .. "}")
    return status
end

local function settle()
    sync()
    sync()
end

return {
    function()
        eq(rules('{"match":[{"field":"series","value":" test SERIES "}],"keep":1}'), 200, "keep one book of a series")
        sync()
        eq(count_books(), 0, "rules send nothing while automatic sending is off")
        must("kindle_set_auto", { target = TARGET, auto = true })
        sync()
        eq(count_books(), 1, "one book comes")
        check(book(3), "the first of the series")
        sync()
        eq(count_books(), 1, "and no more while it is unread")
        finish(book(3))
        settle()
        check(book(1), "finishing it brings the next")
        must("kindle_remove_from_device", { target = TARGET, bookId = 1 })
        settle()
        eq(book(1), nil, "a removed book does not come back")

        eq(rules('{"match":[],"keep":50}'), 200, "keep the whole library")
        settle()
        check(book(2) and book(4), "the other books come")
        eq(book(1), nil, "but still not the removed one")
        check(rules('{"match":[],"keep":51}') >= 400, "more than fifty is refused")
        check(rules('{"match":[],"keep":3}', "email") >= 400, "keeping a number is refused for email")
        eq(device().rules.keep, 50, "the device page shows the rules")

        local before = count_books()
        eq(rules('{"match":[{"field":"author","value":"rules author 002"},{"field":"tag","value":"HORROR"}],"keep":null}'), 200,
            "only new books of an author or tag")
        settle()
        eq(count_books(), before, "nothing from the back catalogue")
        local ids = add_books(3, "Rules")
        settle()
        check(book(ids[2]), "the new matching book comes")
        check(not book(ids[1]) and not book(ids[3]), "the other new books do not")

        eq(rules('{"match":[],"keep":null}'), 200, "no rules")
        eq(val(device().rules), nil, "are stored as none")
        ids = add_books(1, "Later")
        settle()
        check(book(ids[1]), "and every new book comes again")
        eq(book(1), nil, "the removed one stays away")
    end,
    function()
        eq(rules('{"match":[{"field":"tag","value":"Owned"}],"keep":1}'), 200, "keep one book of a tag")
        local ids = add_books(2, "Owned")
        local own = HOME .. "/own/Owned 001 - Owned Author 001.epub"
        write(own, "the reader's own copy")
        settle()
        eq(book(ids[1]), own, "the reader's own copy of one of them is matched")
        for _, id in ipairs(ids) do
            must("update_book", { id = id, patch = { tags = { "Owned" } } })
        end
        settle()
        eq(book(ids[2]), nil, "it counts as the one on the device, so nothing is sent")
        os.remove(own)
        settle()
        settle()
        check(book(ids[2]), "once it is gone, the next book comes")
    end,
}
