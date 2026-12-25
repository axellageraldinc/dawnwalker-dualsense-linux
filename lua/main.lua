-- TbodDsConfigurer: Arbitrary DualSense button remapper for The Blood of Dawnwalker
-- Reads remap rules from Mods/TbodDsConfigurer/config.json and applies them
-- via UE5 EnhancedInputUserSettings without periodic polling.

local MOD_NAME = "[TbodDsConfigurer]"

-- Minimal dependency-free JSON parser for config.json
local function parse_json(str)
    local pos = 1
    local len = #str

    local function skip_ws()
        while pos <= len do
            local c = str:sub(pos, pos)
            if c == " " or c == "\t" or c == "\n" or c == "\r" then
                pos = pos + 1
            else
                break
            end
        end
    end

    local parse_value

    local function parse_string()
        pos = pos + 1 -- skip opening quote
        local out = {}
        while pos <= len do
            local c = str:sub(pos, pos)
            if c == '"' then
                pos = pos + 1
                return table.concat(out)
            elseif c == "\\" then
                pos = pos + 1
                local esc = str:sub(pos, pos)
                if esc == '"' or esc == "\\" or esc == "/" then
                    out[#out + 1] = esc
                elseif esc == "n" then
                    out[#out + 1] = "\n"
                elseif esc == "r" then
                    out[#out + 1] = "\r"
                elseif esc == "t" then
                    out[#out + 1] = "\t"
                else
                    out[#out + 1] = esc
                end
                pos = pos + 1
            else
                out[#out + 1] = c
                pos = pos + 1
            end
        end
        return table.concat(out)
    end

    local function parse_number()
        local start = pos
        while pos <= len and str:sub(pos, pos):match("[%d%.%-eE%+]") do
            pos = pos + 1
        end
        return tonumber(str:sub(start, pos - 1))
    end

    local function parse_array()
        pos = pos + 1 -- skip '['
        local arr = {}
        skip_ws()
        if str:sub(pos, pos) == "]" then
            pos = pos + 1
            return arr
        end
        while pos <= len do
            arr[#arr + 1] = parse_value()
            skip_ws()
            local c = str:sub(pos, pos)
            if c == "," then
                pos = pos + 1
            elseif c == "]" then
                pos = pos + 1
                return arr
            else
                break
            end
        end
        return arr
    end

    local function parse_object()
        pos = pos + 1 -- skip '{'
        local obj = {}
        skip_ws()
        if str:sub(pos, pos) == "}" then
            pos = pos + 1
            return obj
        end
        while pos <= len do
            skip_ws()
            local key = parse_string()
            skip_ws()
            if str:sub(pos, pos) == ":" then
                pos = pos + 1
            end
            obj[key] = parse_value()
            skip_ws()
            local c = str:sub(pos, pos)
            if c == "," then
                pos = pos + 1
            elseif c == "}" then
                pos = pos + 1
                return obj
            else
                break
            end
        end
        return obj
    end

    parse_value = function()
        skip_ws()
        local c = str:sub(pos, pos)
        if c == '"' then
            return parse_string()
        elseif c == "{" then
            return parse_object()
        elseif c == "[" then
            return parse_array()
        elseif c == "t" then
            pos = pos + 4
            return true
        elseif c == "f" then
            pos = pos + 5
            return false
        elseif c == "n" then
            pos = pos + 4
            return nil
        else
            return parse_number()
        end
    end

    return parse_value()
end

local function load_remap_config()
    local candidates = {
        "Mods/TbodDsConfigurer/config.json",
        "ue4ss/Mods/TbodDsConfigurer/config.json",
    }
    for _, path in ipairs(candidates) do
        local f = io.open(path, "r")
        if f then
            local content = f:read("*all")
            f:close()
            local ok, parsed = pcall(parse_json, content)
            if ok and type(parsed) == "table" and type(parsed.remap) == "table" then
                return parsed.remap
            end
        end
    end
    return nil
end

local function apply_remaps()
    local remap = load_remap_config()
    if not remap then
        print(MOD_NAME .. " No config.json remap found; skipping.\n")
        return
    end

    local pc = FindFirstOf("PlayerController")
    if not pc or not pc:IsValid() then
        return
    end

    local lp = pc.Player
    if not lp or not lp:IsValid() then
        return
    end

    local sub = lp:GetSubsystemByClass(
        StaticFindObject("/Script/EnhancedInput.EnhancedInputLocalPlayerSubsystem")
    )
    if not sub or not sub:IsValid() then
        return
    end

    local us = sub:GetUserSettings()
    if not us or not us:IsValid() then
        return
    end

    local prof = us:GetCurrentKeyProfile()
    if not prof or not prof:IsValid() then
        return
    end

    local profile_tag_str = "InputUserSettings.Profiles.Default"
    if prof.ProfileId and prof.ProfileId.TagName then
        profile_tag_str = prof.ProfileId.TagName:ToString()
    end

    -- 1. Snapshot all mapping names for every source button BEFORE calling MapPlayerKey,
    --    so arbitrary cycles / multi-way swaps never overwrite each other.
    local snapshots = {}
    local active_count = 0
    for src_key, dst_key in pairs(remap) do
        if src_key ~= dst_key then
            local out_names = {}
            prof:GetMappingNamesForKey({ KeyName = FName(src_key) }, out_names)
            local names = {}
            for _, name in ipairs(out_names) do
                names[#names + 1] = name:ToString()
            end
            snapshots[#snapshots + 1] = {
                src = src_key,
                dst = dst_key,
                names = names,
            }
            active_count = active_count + 1
        end
    end

    if active_count == 0 then
        return
    end

    -- 2. Apply all remaps using plain Lua tables only for nested structs.
    local err_out = {}
    for _, entry in ipairs(snapshots) do
        for _, mapping_name in ipairs(entry.names) do
            us:MapPlayerKey({
                MappingName = FName(mapping_name),
                Slot = 0,
                NewKey = { KeyName = FName(entry.dst) },
                ProfileId = { TagName = FName(profile_tag_str) },
            }, err_out)
        end
    end

    -- 3. Persist and rebuild control mappings once.
    us:ApplySettings()
    sub:RequestRebuildControlMappings(false, 1)
    print(string.format("%s Applied %d button remap(s).\n", MOD_NAME, active_count))
end

ExecuteWithDelay(4000, function()
    pcall(apply_remaps)
end)

RegisterHook("/Script/Engine.PlayerController:ClientRestart", function()
    ExecuteWithDelay(1500, function()
        pcall(apply_remaps)
    end)
end)

-- ============================================================================
-- Phase 2: Event-Driven DualSense Haptics & Context-Aware Trigger Bridge
-- ============================================================================

local EVENTS_LOG_PATH = "Mods/TbodDsConfigurer/events.log"
local last_event_time = {}

-- Truncate events.log on startup so it never grows unbounded
local function init_events_log()
    local f = io.open(EVENTS_LOG_PATH, "w")
    if f then
        f:close()
    end
end
pcall(init_events_log)

local function emit_event(event_name, cooldown_sec)
    local now = os.clock()
    if cooldown_sec and cooldown_sec > 0 then
        local prev = last_event_time[event_name]
        if prev and (now - prev) < cooldown_sec then
            return
        end
    end
    last_event_time[event_name] = now

    local f = io.open(EVENTS_LOG_PATH, "a")
    if f then
        f:write(event_name .. "\n")
        f:flush()
        f:close()
    end
end

local function map_ak_event_name(raw_name)
    local s = string.lower(raw_name)
    if string.find(s, "draw", 1, true)
        or string.find(s, "unsheathe", 1, true)
        or string.find(s, "sheathe", 1, true)
        or string.find(s, "holster", 1, true)
    then
        return "weapon_draw", 0.15
    elseif string.find(s, "footstep", 1, true)
        or string.find(s, "fs_", 1, true)
        or string.find(s, "step_", 1, true)
    then
        return "footstep", 0.22
    elseif string.find(s, "ui_click", 1, true)
        or string.find(s, "ui_hover", 1, true)
        or string.find(s, "ui_select", 1, true)
        or string.find(s, "menu_click", 1, true)
        or string.find(s, "menu_nav", 1, true)
    then
        return "ui_click", 0.08
    elseif string.find(s, "swing", 1, true)
        or string.find(s, "whoosh", 1, true)
        or string.find(s, "melee_attack", 1, true)
    then
        return "melee_swing", 0.10
    elseif string.find(s, "impact", 1, true)
        or string.find(s, "hit_flesh", 1, true)
        or string.find(s, "hit_metal", 1, true)
        or string.find(s, "hit_armor", 1, true)
    then
        return "hit_impact", 0.08
    elseif string.find(s, "parry", 1, true)
        or string.find(s, "deflect", 1, true)
    then
        return "parry", 0.12
    elseif string.find(s, "block", 1, true) then
        return "block", 0.10
    elseif string.find(s, "shadowstep", 1, true)
        or string.find(s, "blink", 1, true)
    then
        return "shadowstep", 0.18
    elseif string.find(s, "drink_blood", 1, true)
        or string.find(s, "blood_drink", 1, true)
        or string.find(s, "feed", 1, true)
    then
        return "drink_blood", 0.25
    elseif string.find(s, "focus", 1, true) then
        return "focus_mode", 0.20
    elseif string.find(s, "dodge", 1, true)
        or string.find(s, "evade", 1, true)
    then
        return "dodge", 0.14
    elseif string.find(s, "land", 1, true)
        or string.find(s, "jump", 1, true)
    then
        return "jump_land", 0.15
    end
    return nil, 0
end

local function handle_ak_event(ak_event)
    if not ak_event or not ak_event:IsValid() then
        return
    end
    local name = ak_event:GetFName():ToString()
    local mapped, cooldown = map_ak_event_name(name)
    if mapped then
        emit_event(mapped, cooldown)
    end
end

local function register_safe_hook(func_path, callback)
    pcall(function()
        RegisterHook(func_path, function(...)
            pcall(callback, ...)
        end)
    end)
end

-- Wwise / AkAudio hooks
register_safe_hook("/Script/AkAudio.AkComponent:PostAkEvent", function(_self, AkEvent)
    handle_ak_event(AkEvent and AkEvent:get())
end)

register_safe_hook("/Script/AkAudio.AkGameplayStatics:PostEvent", function(AkEvent)
    handle_ak_event(AkEvent and AkEvent:get())
end)

-- Gameplay & UI state hooks (safe no-ops if a UFunction is absent)
register_safe_hook("/Script/Engine.PlayerController:SetPaused", function(_self, bPaused)
    local paused = bPaused and bPaused:get()
    emit_event(paused and "menu_open" or "menu_close", 0.05)
end)

local GAMEPLAY_HOOKS = {
    { "OnMenuOpenChanged", function(_self, is_open)
        local open = is_open and is_open:get()
        emit_event(open and "menu_open" or "menu_close", 0.05)
    end },
    { "OnFocusModeEntered", function() emit_event("focus_enter", 0.10) end },
    { "OnFocusModeExited", function() emit_event("focus_exit", 0.10) end },
    { "OnAttackStarted", function() emit_event("melee_swing", 0.10) end },
    { "OnAttackImpact", function() emit_event("hit_impact", 0.08) end },
    { "OnBlockImpact", function() emit_event("block", 0.10) end },
    { "OnParryImpact", function() emit_event("parry", 0.12) end },
    { "OnHitReceived", function() emit_event("take_damage", 0.12) end },
    { "OnDodgeStarted", function() emit_event("dodge", 0.14) end },
    { "OnJumped", function() emit_event("jump_land", 0.15) end },
    { "OnLanded", function() emit_event("jump_land", 0.15) end },
    { "OnShadowstepStarted", function() emit_event("shadowstep", 0.18) end },
    { "OnDrinkBloodSubsystemBloodDrinkingStarted", function() emit_event("drink_blood", 0.25) end },
}

for _, entry in ipairs(GAMEPLAY_HOOKS) do
    local fn_name, cb = entry[1], entry[2]
    register_safe_hook("/Script/Dawnwalker." .. fn_name, cb)
end
