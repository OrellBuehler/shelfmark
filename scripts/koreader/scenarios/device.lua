return {
    function()
        must("PATCH /api/account/devices/1", { name = "Bedside" })
        eq(device().name, "Bedside", "the device is renamed")
        sync()
        synced()
        local last = val(device().lastSync)
        check(last and last.ok and last.manual and last.received == 0, "the device page shows the last sync")

        send({ 2 })
        wait(1.1) -- the server tells two sync reports apart by their second
        local made = must("POST /api/account/devices/1/token", "{}")
        sync()
        eq(count_books(), 0, "the old token fetches nothing")
        eq(plugin():setting("last").ok, false, "and the sync fails")
        check(plugin():setting("last").text:find("token", 1, true), "naming the token: " .. plugin():setting("last").text)
        eq(#(plugin():setting("reports") or {}), 1, "the report of it waits")

        plugin():remember("token", "typed in the menu")
        plugin():save()
        write(PLUGIN .. "/config.lua",
            'return { server = "http://127.0.0.1:18411", token = "' .. made.token .. '" }\n')
    end,
    function()
        eq(plugin():setting("token"), nil, "a newly downloaded config.lua replaces the typed token")
        sync()
        synced()
        eq(count_books(), 1, "the new token fetches the queued book")
        eq(plugin():setting("reports"), nil, "the waiting reports are sent")
        local syncs = must("GET /api/account/devices/1/syncs").syncs
        check(#syncs >= 3, "the syncs are listed: " .. #syncs)
        check(syncs[1].ok and syncs[1].received == 1, "the newest first, with what it fetched")
        check(not syncs[2].ok and val(syncs[2].error), "the failed one carries its message")
        eq(device().name, "Bedside", "the name survives a new token")
        eq(device().lastSync.received, 1, "and the last sync is the newest")

        local report = '{"at":%d,"ok":true,"manual":false,"received":0,"removed":0,"failed":0}'
        plugin():request("POST", "/api/device/sync", '{"syncs":[' .. report:format(1) .. "," .. report:format(2) .. "]}")
        eq(#must("GET /api/account/devices/1/syncs").syncs, #syncs + 2,
            "two reports from a device with a wrong clock are both kept")
    end,
}
