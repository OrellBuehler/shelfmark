local Trapper = require("ui/trapper")

local refused

local function fail_settings()
    local class = getmetatable(plugin())
    local original = class.request
    class.request = function(self, method, path, body, ...)
        if refused and method == "GET" and path:match("^[^?]*") == "/api/device/settings" then
            return false, "The server answered " .. refused, refused
        end
        return original(self, method, path, body, ...)
    end
end

local function chosen()
    local found = {}
    local disabled = G_reader_settings:readSetting("dicts_disabled") or {}
    for file, at in pairs(G_reader_settings:readSetting("dicts_order") or {}) do
        table.insert(found, at .. " " .. file .. (disabled[file] and " off" or " on"))
    end
    table.sort(found)
    return table.concat(found, " | ")
end

local function again(automatic)
    sync(not automatic)
    synced()
    closeAll()
end

local function told()
    return plugin():setting("last").text:find("a dictionary could not be fetched", 1, true) ~= nil
end

local function suspend()
    return G_reader_settings:readSetting("auto_suspend_timeout_seconds")
end

local function set_back()
    G_reader_settings:saveSetting("dicts_order", {})
    G_reader_settings:saveSetting("dicts_disabled", {})
    local dictionary = ui().dictionary
    dictionary.dicts_order = G_reader_settings:readSetting("dicts_order")
    dictionary.dicts_disabled = G_reader_settings:readSetting("dicts_disabled")
    dictionary:updateSdcvDictNamesOptions()
end

return function()
    fail_settings()
    offer("Alpha Dictionary", "eng", "eng", "alpha.tar.gz")
    offer("Delta Dictionary", "eng", "ita", "delta.tar.gz")
    offer("Missing Dictionary", "eng", "por", "missing.tar.gz")
    offer("Broken Dictionary", "eng", "eng", "broken.tar.gz")
    offer("Empty Dictionary", "eng", "eng", "empty.tar.gz")
    offer("Gone Dictionary", "eng", "eng", "gone.tar.gz")
    offer("Twin Lexicon", "eng", "swe", "en-sv.tar.gz")
    send({ 1 })
    sync()
    synced()

    choose_dictionaries({ wanted("Local Two"), wanted("Local One") }, false, false, { device = { suspend = 20 } })
    eq(suspend(), 1200, "the set is applied")
    plugin():remember("dicts_profile", nil)
    set_back()
    G_reader_settings:saveSetting("auto_suspend_timeout_seconds", 600)
    eq(#ui().dictionary.enabled_dict_names, 3, "as after an older plugin, which left the dictionaries alone")
    again(true)
    eq(enabled_dictionaries(), "Local Two | Local One", "the dictionaries of a set taken earlier are applied")
    eq(suspend(), 600, "without applying the rest of the set again")
    G_reader_settings:saveSetting("dicts_disabled", {})
    again()
    eq(next(G_reader_settings:readSetting("dicts_disabled")), nil, "and only once")

    choose_dictionaries({ wanted("Local One"), wanted("Missing Dictionary", "eng", "por") })
    check(plugin():setting("dicts_want"), "something is still to be fetched")
    refused = 500
    again()
    check(plugin():setting("dicts_want"), "a server error does not drop it")
    refused = nil
    local before, tried = chosen(), fetched("^GET /missing")
    copy(RUN .. "/web/delta.tar.gz", RUN .. "/web/missing.tar.gz")
    assign_words(false)
    again()
    eq(plugin():setting("dicts_want"), nil, "a set taken away drops what was still to be fetched")
    eq(plugin():setting("dicts_profile"), nil, "and which set was looked at")
    eq(fetched("^GET /missing"), tried, "which is then not fetched")
    eq(chosen(), before, "and nothing is switched")
    assign_words(true)
    again()
    eq(enabled_dictionaries(), "Local One | Delta Dictionary", "given the set again, its dictionaries are taken again")

    local run, confirm, runs = Trapper.dismissableRunInSubprocess, Trapper.confirm, 0
    Trapper.dismissableRunInSubprocess = function()
        runs = runs + 1
        return false
    end
    Trapper.confirm = function()
        return true
    end
    choose_dictionaries({ wanted("Local One"), wanted("Alpha Dictionary", "eng", "eng") })
    eq(runs, 1, "a fetch is stopped by a tap")
    again(true)
    again(true)
    eq(runs, 1, "syncs that start by themselves leave it alone")
    again()
    eq(runs, 2, "a sync by hand tries again")
    Trapper.dismissableRunInSubprocess, Trapper.confirm = run, confirm
    again(true)
    eq(fetched("^HEAD /alpha"), 0, "stopped again, it is left alone again")
    again()
    eq(enabled_dictionaries(), "Local One | Alpha Dictionary", "until a sync by hand is let through")

    open(book(1))
    local used = chosen()
    choose_dictionaries({ wanted("Alpha Dictionary", "eng", "eng"), wanted("Twin Lexicon", "eng", "swe") }, nil, true)
    eq(fetched("^HEAD /en%-sv"), 0, "a sync that starts by itself fetches nothing while a book is open")
    eq(chosen(), used, "and switches nothing before all are there")
    check(not told(), "without calling it a failure")
    close_book()
    again(true)
    eq(fetched("^GET /en%-sv"), 1, "in the file browser it does")
    eq(enabled_dictionaries(), "Alpha Dictionary | Twin Lexicon", "and they are used")
    open(book(1))
    choose_dictionaries({ wanted("Local Two") }, nil, true)
    eq(enabled_dictionaries(), "Local Two", "with nothing to fetch, a choice is taken while reading")
    offer("Later Dictionary", "eng", "spa", "gamma.tar.gz")
    choose_dictionaries({ wanted("Later Dictionary", "eng", "spa") })
    eq(fetched("^GET /gamma"), 1, "a sync by hand fetches while reading")
    close_book()

    local hopeless = { wanted("Local One"), wanted("Broken Dictionary", "eng", "eng"),
        wanted("Empty Dictionary", "eng", "eng"), wanted("Unlisted Dictionary", "eng", "eng") }
    local mixed = { unpack(hopeless) }
    table.insert(mixed, wanted("Gone Dictionary", "eng", "eng"))
    choose_dictionaries(mixed)
    local function counts()
        return fetched("^GET /broken") .. " " .. fetched("^GET /empty") .. " " .. fetched("^GET /gone")
    end
    eq(counts(), "1 1 1", "each is tried once")
    check(told(), "and the failures are told")
    again(true)
    eq(counts(), "1 1 2", "by itself only the one with a network error is tried again")
    again(true)
    again(true)
    eq(counts(), "1 1 3", "three times in a row")
    again()
    eq(counts(), "2 2 3", "a sync by hand tries the others, the network error waits for its day")
    choose_dictionaries(mixed, true)
    eq(counts(), "3 3 4", "a changed choice tries all again")

    choose_dictionaries(hopeless)
    again(true)
    check(not told(), "with nothing left that can work, a sync by itself says nothing")
    eq(counts(), "4 4 4", "and fetches nothing")
    again()
    check(told(), "a sync by hand says it again")

    local util = require("util")
    local usage = util.diskUsage
    util.diskUsage = function()
        return { available = 1000 }
    end
    choose_dictionaries({ wanted("Gone Dictionary", "eng", "eng"), wanted("Twin Lexicon", "swe", "eng") })
    offer("Twin Lexicon", "swe", "eng", "sv-en.zip")
    choose_dictionaries({ wanted("Twin Lexicon", "swe", "eng") }, true)
    eq(fetched("^HEAD /sv%-en"), 1, "without room it is asked for")
    again(true)
    eq(fetched("^HEAD /sv%-en"), 1, "and not again by itself")
    again()
    eq(fetched("^HEAD /sv%-en"), 2, "but by hand")
    eq(fetched("^GET /sv%-en"), 0, "never fetching it")
    util.diskUsage = usage
    eq(fetched("token$"), 0, "no download host is told the device's token")
end
