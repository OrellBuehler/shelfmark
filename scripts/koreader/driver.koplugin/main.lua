local UIManager = require("ui/uimanager")
local WidgetContainer = require("ui/widget/container/widgetcontainer")

local Driver = WidgetContainer:extend{ name = "driver", is_doc_only = false }
local started = false

local function run()
    local out = assert(io.open(os.getenv("DRIVER_OUT"), "w"))
    local env = setmetatable({}, { __index = _G })

    function env.say(...)
        local parts = { ... }
        for i = 1, select("#", ...) do
            parts[i] = tostring(parts[i])
        end
        out:write(table.concat(parts, " "), "\n")
        out:flush()
    end

    local function resume(co)
        local ok, err = coroutine.resume(co)
        if not ok then
            env.say("ERROR", err, debug.traceback(co))
            UIManager:quit(1)
        end
    end

    function env.wait(seconds)
        local co = coroutine.running()
        UIManager:scheduleIn(seconds, function()
            resume(co)
        end)
        coroutine.yield()
    end

    local function load(path)
        local chunk = assert(loadfile(path))
        setfenv(chunk, env)
        return chunk()
    end

    resume(coroutine.create(function()
        load(os.getenv("DRIVER_LIB"))
        local phases = load(os.getenv("DRIVER_SCENARIO"))
        if type(phases) == "function" then
            phases = { phases }
        end
        local number = tonumber(os.getenv("DRIVER_PHASE"))
        env.say("PHASES", #phases)
        if not env.plugin() then
            env.say("FAIL", "the plugin did not load")
        end
        phases[number]()
        env.say("DONE", number)
        UIManager:quit(0)
    end))
end

function Driver:init()
    if started then
        return
    end
    started = true
    UIManager:scheduleIn(0.5, run)
end

return Driver
