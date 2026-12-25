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
