local chunk = assert(loadfile("/check/scenarios/update.lua"))
setfenv(chunk, getfenv(1))
return chunk()
