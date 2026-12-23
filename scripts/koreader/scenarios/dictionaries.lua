local Trapper = require("ui/trapper")
local UIManager = require("ui/uimanager")
local util = require("util")

local function define(word)
    local found
    Trapper:wrap(function()
        local _, results = ui().dictionary:rawSdcv({ word }, ui().dictionary.enabled_dict_names, false)
        found = results
    end)
    until_(function() return found ~= nil end, 10, "the lookup")
    local answers = {}
    for _, result in ipairs(found and found[1] or {}) do
        table.insert(answers, util.trim(result.definition))
    end
    return table.concat(answers, " | ")
end

local function reported()
    local answers = {}
    for _, dictionary in ipairs(look().look.dictionaries) do
        local from = val(dictionary.catalogue)
        table.insert(answers, dictionary.name .. (dictionary.enabled and " on " or " off ")
            .. (val(dictionary.language) or "-") .. (from and " " .. from.from .. "-" .. from.to or ""))
    end
    return table.concat(answers, " | ")
end

local function zstd()
    local Archiver = require("ffi/archiver")
    local source = RUN .. "/zstd-source"
    local reader = Archiver.Reader:new()
    assert(reader:open(RUN .. "/web/delta.tar.gz"))
    for entry in reader:iterate() do
        if entry.mode == "file" then
            util.makePath(source)
            assert(reader:extractToPath(entry.path, source .. "/" .. (entry.path:gsub(".*/", ""):gsub("delta", "zstd"))))
        end
    end
    reader:close()
    local ifo = source .. "/zstd.ifo"
    write(ifo, (read_file(ifo):gsub("Delta Dictionary", "Zstd Dictionary")))
    local writer = Archiver.Writer:new()
    assert(writer:open(RUN .. "/web/zstd.tar.zst", "tar.zst"))
    writer:addPath("zstd", source, true)
    writer:close()
end

return function()
    zstd()
    offer("Alpha Dictionary", "eng", "eng", "alpha.tar.gz")
    offer("Twin Lexicon", "eng", "swe", "moved/en-sv.tar.gz")
    offer("Twin Lexicon", "swe", "eng", "sv-en.zip")
    offer("Gamma Dictionary", "eng", "fra", "gamma.tar.gz")
    offer("Zstd Dictionary", "eng", "deu", "zstd.tar.zst")
    offer("Delta Dictionary", "eng", "ita", "delta.tar.gz")
    record()
    send({ 1 })
    sync()
    synced()
    eq(reported(), "Gamma Dictionary on - | Local One on - | Local Two on en-de", "the dictionaries are reported")
    local used = {}
    for _, dictionary in ipairs(look().look.settings.dictionaries.use) do
        table.insert(used, dictionary.name)
    end
    eq(table.concat(used, " | "), "Gamma Dictionary | Local One | Local Two", "as what the device uses now")
    eq(look().look.settings.dictionaries.fuzzy, true, "with fuzzy search")
    local offered = {}
    for _, entry in ipairs(must("GET /api/account/devices/1/catalogue").dictionaries) do
        offered[entry.name .. " " .. entry.from] = true
    end
    check(offered["Twin Lexicon swe"] and offered["Zstd Dictionary eng"], "the download list is sent")

    choose_dictionaries({ wanted("Local Two"), wanted("Local One") }, false)
    eq(enabled_dictionaries(), "Local Two | Local One", "they are used in the order chosen")
    eq(define("river"), "local2 river | local1 river", "and looked up in that order")
    eq(G_reader_settings:isTrue("disable_fuzzy_search"), true, "fuzzy search is off")
    eq(ui().dictionary.disable_fuzzy_search_fm, true, "for the running KOReader too")
    check(plugin():setting("last").text:find("settings applied", 1, true), "the sync says so")
    choose_dictionaries({ wanted("Local One") }, true)
    eq(enabled_dictionaries(), "Local One", "one that is not chosen is switched off")
    eq(G_reader_settings:isTrue("disable_fuzzy_search"), false, "fuzzy search is on again")
    choose_dictionaries({ wanted("Gamma Dictionary", "eng", "fra") })
    eq(enabled_dictionaries(), "Gamma Dictionary", "one KOReader itself downloaded is known")
    eq(fetched(), 0, "nothing is fetched for what is there")

    open(book(1))
    choose_dictionaries({ wanted("Twin Lexicon", "swe", "eng"), wanted("Alpha Dictionary", "eng", "eng"),
        wanted("Local One"), wanted("Twin Lexicon", "eng", "swe"), wanted("Zstd Dictionary", "eng", "deu") }, false)
    eq(enabled_dictionaries(), "Twin Lexicon | Alpha Dictionary | Local One | Twin Lexicon | Zstd Dictionary",
        "the missing ones are fetched and used in the open book")
    eq(reader().dictionary.disable_fuzzy_search, true, "whose fuzzy search follows")
    local answers = define("river")
    for _, stem in ipairs({ "twin-sv", "twin-en", "alpha", "local1", "delta" }) do
        check(answers:find(stem .. " river", 1, true), "looked up in " .. stem .. ": " .. answers)
    end
    eq(dictionary_folders(), "Gamma Dictionary | local1 | local2 | shelfmark-alpha-dictionary-eng-eng"
        .. " | shelfmark-twin-lexicon-eng-swe | shelfmark-twin-lexicon-swe-eng"
        .. " | shelfmark-zstd-dictionary-eng-deu", "each in a folder of its own, nothing left over")
    eq(reported(), "Twin Lexicon on sv-en swe-eng | Alpha Dictionary on en-en eng-eng | Local One on -"
        .. " | Twin Lexicon on en-sv eng-swe | Zstd Dictionary on en-de eng-deu"
        .. " | Gamma Dictionary off - | Local Two off en-de", "and reported with where they came from")
    eq(fetched("token$"), 0, "the download hosts are never told the device's token")
    check(fetched("^HEAD /moved/en%-sv") == 1 and fetched("^HEAD /en%-sv") == 1, "a moved file's size is asked for")
    check(fetched("^GET /moved/en%-sv") == 1 and fetched("^GET /en%-sv") == 1, "and the file is fetched once")

    local before = fetched()
    G_reader_settings:saveSetting("dicts_disabled", { [DICTS .. "/local1/local1.ifo"] = true })
    sync()
    synced()
    closeAll()
    eq(fetched(), before, "nothing is fetched again")
    check(G_reader_settings:readSetting("dicts_disabled")[DICTS .. "/local1/local1.ifo"],
        "and what is changed on the device stays")
    choose_dictionaries({ wanted("Alpha Dictionary", "eng", "eng"), wanted("Twin Lexicon", "swe", "eng") })
    eq(enabled_dictionaries(), "Alpha Dictionary | Twin Lexicon", "a new choice takes the installed ones")
    eq(fetched(), before, "without fetching them again")
    close_book()

    local ReaderDictionary = require("apps/reader/modules/readerdictionary")
    local init, ask, why = ReaderDictionary.init, UIManager.askForRestart, nil
    ReaderDictionary.init = function(self)
        return init(self)
    end
    UIManager.askForRestart = function(_, text)
        why = text
    end
    choose_dictionaries({ wanted("Delta Dictionary", "eng", "ita") })
    check(why and why:find("after KOReader restarts", 1, true), "a KOReader that cannot list them anew asks for a restart")
    eq(G_reader_settings:readSetting("dicts_order")[DICTS .. "/local1/local1.ifo"] ~= nil, true, "with the order written")
    ReaderDictionary.init, UIManager.askForRestart = init, ask
end
