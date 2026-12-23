local Trapper = require("ui/trapper")
local util = require("util")

local BROKEN = {
    { "Broken Dictionary", "broken.tar.gz" },
    { "Upward Dictionary", "up.tar.gz" },
    { "Rooted Dictionary", "root.tar.gz" },
    { "Linked Dictionary", "symlink.tar.gz" },
    { "Hardlinked Dictionary", "hardlink.tar.gz" },
    { "Empty Dictionary", "empty.tar.gz" },
    { "Web Page Dictionary", "page.tar.gz" },
    { "Missing Dictionary", "missing.tar.gz" },
}

local KEPT = "Gamma Dictionary | local1 | local2"
local SPARE = 20 * 1024 * 1024

local function files_under(path)
    local lfs = require("libs/libkoreader-lfs")
    local found = {}
    local function walk(folder)
        for name in lfs.dir(folder) do
            if name ~= "." and name ~= ".." then
                if is_dir(folder .. "/" .. name) then
                    walk(folder .. "/" .. name)
                else
                    table.insert(found, name)
                end
            end
        end
    end
    if is_dir(path) then
        walk(path)
    end
    table.sort(found)
    return table.concat(found, " | ")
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

local function last()
    return plugin():setting("last").text
end

local function again()
    sync()
    synced()
    closeAll()
end

local function age(tries)
    local want = plugin():setting("dicts_want")
    want.after = os.time() - 1
    want.tries = tries or want.tries
    plugin():remember("dicts_want", want)
end

return function()
    local all = { wanted("Local One") }
    for _, entry in ipairs(BROKEN) do
        offer(entry[1], "eng", "eng", entry[2])
        table.insert(all, wanted(entry[1], "eng", "eng"))
    end
    offer("Later Dictionary", "eng", "spa", "later.tar.gz")
    offer("Alpha Dictionary", "eng", "eng", "alpha.tar.gz")
    offer("Scripted Dictionary", "eng", "eng", "script.tar.gz")
    offer("Huge Dictionary", "eng", "eng", "huge.tar.gz")
    offer("Crowded Dictionary", "eng", "eng", "many.tar.gz")
    offer("Endless Dictionary", "eng", "eng", "unsized/noise.tar.gz")
    offer("Unsized Dictionary", "eng", "eng", "unsized/alpha.tar.gz")
    catch_warnings()
    record()
    send({ 1 })
    sync()
    synced()

    local before = chosen()
    choose_dictionaries({ wanted("Broken Dictionary", "eng", "eng"), wanted("Not Here") })
    eq(chosen(), before, "with none of the chosen ones there nothing is switched off")
    check(last():find("a dictionary could not be fetched", 1, true), "the sync says what is missing: " .. last())

    choose_dictionaries(all)
    eq(enabled_dictionaries(), "Local One", "what is there is used")
    eq(dictionary_folders(), KEPT, "bad archives leave nothing behind")
    for _, path in ipairs({ "/tmp/escaped.txt", DICTS .. "/escaped.txt", DICTS .. "/../escaped.txt" }) do
        check(not is_file(path), "nothing is written to " .. path)
    end
    check(fetched("^GET /missing") > 0 and fetched("^GET /symlink") > 0, "each was tried")

    choose_dictionaries({ wanted("Local One"), wanted("Later Dictionary", "eng", "spa") })
    check(last():find("could not be fetched", 1, true), "a file that is not there yet fails")
    copy(RUN .. "/web/delta.tar.gz", RUN .. "/web/later.tar.gz")
    again()
    eq(enabled_dictionaries(), "Local One | Delta Dictionary", "and is fetched at a later sync")
    check(not last():find("could not", 1, true), "which says nothing about it: " .. last())
    eq(plugin():setting("dicts_want"), nil, "with nothing left to fetch")

    choose_dictionaries({ wanted("Missing Dictionary", "eng", "eng") })
    local tried = fetched("^GET /missing")
    again()
    again()
    eq(fetched("^GET /missing") - tried, 2, "a failing download is tried three times in a row")
    again()
    again()
    eq(fetched("^GET /missing") - tried, 2, "then not at every sync")
    age()
    again()
    eq(fetched("^GET /missing") - tried, 3, "but again a day later")
    age(9)
    again()
    eq(plugin():setting("dicts_want"), nil, "and is given up in the end")

    local usage = util.diskUsage
    util.diskUsage = function()
        return { available = 1000 }
    end
    choose_dictionaries({ wanted("Alpha Dictionary", "eng", "eng") })
    util.diskUsage = usage
    check(fetched("^HEAD /alpha") == 1 and fetched("^GET /alpha") == 0, "nothing is fetched without room for it")
    check(last():find("could not be fetched", 1, true), "and the sync says so")

    local run, confirm, stops = Trapper.dismissableRunInSubprocess, Trapper.confirm, 0
    Trapper.dismissableRunInSubprocess = function()
        return false
    end
    Trapper.confirm = function()
        stops = stops + 1
        return true
    end
    again()
    eq(stops, 1, "a tap asks whether to stop")
    check(last():find("stopped by you", 1, true), "and the sync says it was stopped: " .. last())
    eq(plugin():setting("dicts_want").tries, 0, "which does not count as a failure")
    Trapper.dismissableRunInSubprocess = function(self, ...)
        Trapper.dismissableRunInSubprocess = run
        return false
    end
    Trapper.confirm = function()
        return false
    end
    again()
    Trapper.dismissableRunInSubprocess, Trapper.confirm = run, confirm
    eq(enabled_dictionaries(), "Alpha Dictionary", "carrying on fetches it")
    eq(dictionary_folders(), "Gamma Dictionary | local1 | local2 | shelfmark-alpha-dictionary-eng-eng"
        .. " | shelfmark-later-dictionary-eng-spa", "nothing temporary is left")

    choose_dictionaries({ wanted("Local One"), wanted("Scripted Dictionary", "eng", "eng") })
    eq(enabled_dictionaries(), "Local One | Scripted Dictionary", "a dictionary with scripts works without them")
    local folder
    for name in require("libs/libkoreader-lfs").dir(DICTS) do
        if name:find("^shelfmark%-scripted") then
            folder = name
        end
    end
    eq(files_under(DICTS .. "/" .. tostring(folder)), "lex.dict | lex.idx | lex.ifo", "none of them is unpacked")
    check(not is_file(RUN .. "/script-ran"), "and none has run")

    local room = 5 * 1024 * 1024
    util.diskUsage = function()
        return { available = SPARE + room }
    end
    WARNINGS = {}
    choose_dictionaries({ wanted("Huge Dictionary", "eng", "eng") })
    eq(fetched("^GET /huge"), 1, "an archive that fits is fetched")
    check(warned("Huge Dictionary not enough space"), "but not unpacked when its content does not")
    choose_dictionaries({ wanted("Crowded Dictionary", "eng", "eng") })
    check(warned("Crowded Dictionary the archive holds something that is not allowed"),
        "an archive with too many files is refused")

    util.diskUsage = function()
        return { available = SPARE + 1000 }
    end
    WARNINGS = {}
    choose_dictionaries({ wanted("Endless Dictionary", "eng", "eng") })
    eq(fetched("^HEAD /unsized/noise") + fetched("^GET /unsized/noise"), 2, "a host that gives no size is asked")
    check(warned("Endless Dictionary not enough space"), "and the download stops where the room ends")
    check(not is_file(DICTS .. "/.shelfmark-download"), "leaving nothing")
    util.diskUsage = usage
    choose_dictionaries({ wanted("Unsized Dictionary", "eng", "eng") })
    eq(enabled_dictionaries(), "Alpha Dictionary", "what such a host sends is installed when there is room")
    eq(dictionary_folders(), "Gamma Dictionary | local1 | local2 | shelfmark-alpha-dictionary-eng-eng"
        .. " | shelfmark-later-dictionary-eng-spa | shelfmark-scripted-dictionary-eng-eng"
        .. " | shelfmark-unsized-dictionary-eng-eng", "and nothing of the refused ones is kept")
    eq(fetched("token$"), 0, "no download host is told the device's token")
end
