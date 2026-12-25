-- TbodDsConfigurer: Arbitrary DualSense button remapper + Event-Driven DualSense Haptics bridge
-- Reads remap rules from TbodDsConfigurer/config.json and applies them via UE 5.5
-- RebelEnhancedInputUserSettings / RebelKeyProfile (plain Lua tables only for nested structs).
-- Emits generic gameplay, ForceFeedback, AnimNotify, and UI events to TbodDsConfigurer/events.log.

local MOD_NAME = "[TbodDsConfigurer]"

-- Resolve our exact mod folder (parent of Scripts/main.lua) so paths work regardless of CWD
local function resolve_mod_dir()
    local ok, src = pcall(function() return debug.getinfo(1, "S").source end)
    if ok and type(src) == "string" then
        local path = src:gsub("^@", "")
        local dir = path:match("^(.*)[/\\]Scripts[/\\][^/\\]+$")
        if dir and #dir > 0 then
            return dir .. "/"
        end
    end
    return "ue4ss/Mods/TbodDsConfigurer/"
end

local MOD_DIR = resolve_mod_dir()
local CONFIG_PATH = MOD_DIR .. "config.json"
local EVENTS_LOG_PATH = MOD_DIR .. "events.log"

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
        pos = pos + 1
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
        pos = pos + 1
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
        pos = pos + 1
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

local function to_name_str(val)
    if type(val) == "string" then
        return val
    end
    local ok, s = pcall(function() return val:ToString() end)
    if ok and type(s) == "string" then
        return s
    end
    local ok2, inner = pcall(function() return val:get() end)
    if ok2 and inner then
        local ok3, s2 = pcall(function() return inner:ToString() end)
        if ok3 and type(s2) == "string" then
            return s2
        end
    end
    return tostring(val)
end

local function load_remap_config()
    local candidates = {
        CONFIG_PATH,
        "ue4ss/Mods/TbodDsConfigurer/config.json",
        "Mods/TbodDsConfigurer/config.json",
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

-- ============================================================================
-- Part 1: Arbitrary DualSense Button Remapper (Verified UE 5.5 API)
-- ============================================================================

local remaps_applied = false

local function apply_remaps()
    if remaps_applied then return end

    local remap = load_remap_config()
    if not remap then
        print(MOD_NAME .. " No config.json remap found at " .. CONFIG_PATH .. "\n")
        return
    end

    local active_rules = {}
    for src_key, dst_key in pairs(remap) do
        if src_key ~= dst_key then
            active_rules[#active_rules + 1] = { src = src_key, dst = dst_key }
        end
    end
    if #active_rules == 0 then
        print(MOD_NAME .. " All buttons at Default Preset; no remap needed.\n")
        remaps_applied = true
        return
    end

    local ok_us, all_us = pcall(FindAllOf, "EnhancedInputUserSettings")
    if not ok_us or not all_us or #all_us == 0 then
        print(MOD_NAME .. " No EnhancedInputUserSettings found yet\n")
        return
    end

    local ok_p, all_profiles = pcall(FindAllOf, "EnhancedPlayerMappableKeyProfile")
    if not ok_p or not all_profiles or #all_profiles == 0 then
        print(MOD_NAME .. " No EnhancedPlayerMappableKeyProfile found yet\n")
        return
    end

    for _, us in ipairs(all_us) do
        if us:IsValid() then
            for _, prof in ipairs(all_profiles) do
                if prof:IsValid() then
                    local snapshots = {}
                    local total_mappings = 0
                    for _, rule in ipairs(active_rules) do
                        local out_names = {}
                        pcall(function()
                            prof:GetMappingNamesForKey({ KeyName = FName(rule.src) }, out_names)
                        end)
                        local names = {}
                        if type(out_names) == "table" then
                            for i = 1, #out_names do
                                names[#names + 1] = to_name_str(out_names[i])
                            end
                        end
                        if #names > 0 then
                            snapshots[#snapshots + 1] = {
                                src = rule.src,
                                dst = rule.dst,
                                names = names,
                            }
                            total_mappings = total_mappings + #names
                        end
                    end

                    if total_mappings > 0 then
                        local profile_tag_table = nil
                        local ok_tag, tag_str = pcall(function()
                            return prof.ProfileIdentifier.TagName:ToString()
                        end)
                        if ok_tag and type(tag_str) == "string" and #tag_str > 0 and tag_str ~= "None" then
                            profile_tag_table = { TagName = FName(tag_str) }
                        end

                        local applied = 0
                        for _, entry in ipairs(snapshots) do
                            for _, mapping_name in ipairs(entry.names) do
                                local failure = {}
                                local args = {
                                    MappingName = FName(mapping_name),
                                    Slot = 1, -- EPlayerMappableKeySlot::First
                                    NewKey = { KeyName = FName(entry.dst) },
                                    bCreateMatchingSlotIfNeeded = false,
                                    bDeferOnSettingsChangedBroadcast = false,
                                }
                                if profile_tag_table then
                                    args.ProfileId = profile_tag_table
                                end
                                local ok_m, err_m = pcall(function()
                                    us:MapPlayerKey(args, failure)
                                end)
                                if ok_m then
                                    applied = applied + 1
                                    print(string.format("%s Mapped %s: %s -> %s\n",
                                        MOD_NAME, mapping_name, entry.src, entry.dst))
                                else
                                    print(string.format("%s MapPlayerKey failed for %s: %s\n",
                                        MOD_NAME, mapping_name, tostring(err_m)))
                                end
                            end
                        end

                        if applied > 0 then
                            pcall(function() us:ApplySettings() end)
                            local ok_sub, subs = pcall(FindAllOf, "EnhancedInputLocalPlayerSubsystem")
                            if ok_sub and subs then
                                for _, sub in ipairs(subs) do
                                    if sub:IsValid() then
                                        pcall(function() sub:RequestRebuildControlMappings(false, 1) end)
                                    end
                                end
                            end
                            remaps_applied = true
                            print(string.format("%s Applied %d remapped binding(s) in %s!\n",
                                MOD_NAME, applied, prof:GetFName():ToString()))
                            return
                        end
                    end
                end
            end
        end
    end
end

local function safe_apply_remaps()
    local ok, err = pcall(apply_remaps)
    if not ok then
        print(MOD_NAME .. " Remap ERROR: " .. tostring(err) .. "\n")
    end
end

-- ============================================================================
-- Part 2: Event-Driven DualSense Haptics & Context-Aware Trigger Bridge
-- ============================================================================

local last_event_time = {}
local sample_seen = {}
local sample_count = 0

local function init_events_log()
    local f = io.open(EVENTS_LOG_PATH, "w")
    if f then
        f:close()
        print(MOD_NAME .. " Initialized events.log at " .. EVENTS_LOG_PATH .. "\n")
    else
        print(MOD_NAME .. " WARNING: Failed to open events.log at " .. EVENTS_LOG_PATH .. "\n")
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

local function map_generic_name(raw_name)
    local s = string.lower(raw_name)
    if string.find(s, "draw", 1, true)
        or string.find(s, "unsheath", 1, true)
        or string.find(s, "sheath", 1, true)
        or string.find(s, "holster", 1, true)
        or string.find(s, "equip", 1, true)
    then
        return "weapon_draw", 0.15
    elseif string.find(s, "footstep", 1, true)
        or string.find(s, "fs_", 1, true)
        or string.find(s, "step", 1, true)
        or string.find(s, "foot", 1, true)
    then
        return "footstep", 0.22
    elseif string.find(s, "ui_", 1, true)
        or string.find(s, "menu", 1, true)
        or string.find(s, "click", 1, true)
        or string.find(s, "hover", 1, true)
        or string.find(s, "select", 1, true)
    then
        return "ui_click", 0.08
    elseif string.find(s, "parry", 1, true)
        or string.find(s, "deflect", 1, true)
    then
        return "parry", 0.12
    elseif string.find(s, "block", 1, true)
        or string.find(s, "guard", 1, true)
    then
        return "block", 0.10
    elseif string.find(s, "damage", 1, true)
        or string.find(s, "hurt", 1, true)
        or string.find(s, "hitreact", 1, true)
        or string.find(s, "hit_rec", 1, true)
    then
        return "take_damage", 0.15
    elseif string.find(s, "impact", 1, true)
        or string.find(s, "hit", 1, true)
        or string.find(s, "slash", 1, true)
    then
        return "hit_impact", 0.08
    elseif string.find(s, "swing", 1, true)
        or string.find(s, "whoosh", 1, true)
        or string.find(s, "attack", 1, true)
    then
        return "melee_swing", 0.10
    elseif string.find(s, "shadowstep", 1, true)
        or string.find(s, "blink", 1, true)
        or string.find(s, "dash", 1, true)
    then
        return "shadowstep", 0.18
    elseif string.find(s, "blood", 1, true)
        or string.find(s, "feed", 1, true)
        or string.find(s, "bite", 1, true)
    then
        return "drink_blood", 0.25
    elseif string.find(s, "focus", 1, true) then
        return "focus_mode", 0.20
    elseif string.find(s, "dodge", 1, true)
        or string.find(s, "evade", 1, true)
        or string.find(s, "roll", 1, true)
    then
        return "dodge", 0.14
    elseif string.find(s, "land", 1, true)
        or string.find(s, "jump", 1, true)
    then
        return "jump_land", 0.15
    end
    return nil, 0
end

local function handle_named_event(tag, name, fallback_event)
    if not name or #name == 0 then return end
    local mapped, cooldown = map_generic_name(name)
    if mapped then
        emit_event(mapped, cooldown)
    else
        if fallback_event then
            emit_event(fallback_event, 0.12)
        end
        if sample_count < 15 and not sample_seen[name] then
            sample_seen[name] = true
            sample_count = sample_count + 1
            print(string.format("%s [%s sample] %s\n", MOD_NAME, tag, name))
        end
    end
end

local function is_player_mesh(mesh_comp)
    if not mesh_comp then return false end
    local ok, is_player = pcall(function()
        if not mesh_comp:IsValid() then return false end
        local owner = mesh_comp:GetOwner()
        if not owner or not owner:IsValid() then return false end
        local oname = string.lower(owner:GetFullName())
        return string.find(oname, "player", 1, true) ~= nil
            or string.find(oname, "coen", 1, true) ~= nil
            or string.find(oname, "hero", 1, true) ~= nil
    end)
    return ok and is_player
end

local function is_player_component(comp)
    if not comp or not comp:IsValid() then return false end
    local ok, is_player = pcall(function()
        local owner = comp:GetOwner()
        if not owner or not owner:IsValid() then return false end
        return owner:IsPlayerControlled()
    end)
    return ok and is_player == true
end

local function register_safe_hook(func_path, callback)
    local ok = pcall(function()
        RegisterHook(func_path, function(...)
            pcall(callback, ...)
        end)
    end)
    if ok then
        print(MOD_NAME .. " Hooked " .. func_path .. "\n")
    end
end

ExecuteWithDelay(4000, function()
    ExecuteInGameThread(function()
        -- Remapper hooks
        register_safe_hook("/Script/Engine.PlayerController:ClientRestart", function()
            ExecuteWithDelay(1500, function()
                ExecuteInGameThread(safe_apply_remaps)
            end)
        end)
        safe_apply_remaps()

        -- 1. UE5 ForceFeedback hooks (captures every rumble/vibration asset played by the game)
        register_safe_hook("/Script/Engine.PlayerController:ClientPlayForceFeedback_Internal", function(_self, ForceFeedbackEffect)
            local eff = ForceFeedbackEffect and ForceFeedbackEffect:get()
            if eff and eff:IsValid() then
                handle_named_event("ForceFeedback", eff:GetFName():ToString(), "hit_impact")
            end
        end)

        register_safe_hook("/Script/Engine.PlayerController:K2_ClientPlayForceFeedback", function(_self, ForceFeedbackEffect)
            local eff = ForceFeedbackEffect and ForceFeedbackEffect:get()
            if eff and eff:IsValid() then
                handle_named_event("ForceFeedback", eff:GetFName():ToString(), "hit_impact")
            end
        end)

        register_safe_hook("/Script/Engine.PlayerController:PlayDynamicForceFeedback", function(_self, Intensity)
            local val = Intensity and Intensity:get() or 0.5
            if type(val) == "number" and val > 0.05 then
                if val >= 0.7 then
                    emit_event("take_damage_heavy", 0.14)
                elseif val >= 0.35 then
                    emit_event("hit_landed", 0.10)
                else
                    emit_event("melee_swing", 0.10)
                end
            end
        end)

        -- 2. UE5 AnimNotify hooks (player animations: sword draw, footsteps, swings, rolls, landings)
        register_safe_hook("/Script/Engine.AnimNotify:Received_Notify", function(self_notify, MeshComp, Animation)
            local mesh = MeshComp and MeshComp:get()
            if not is_player_mesh(mesh) then return end
            local n_name = self_notify and self_notify:IsValid() and self_notify:GetFName():ToString() or ""
            local anim = Animation and Animation:get()
            local a_name = anim and anim:IsValid() and anim:GetFName():ToString() or ""
            local combined = n_name .. " " .. a_name
            handle_named_event("AnimNotify", combined, nil)
        end)

        register_safe_hook("/Script/Engine.AnimNotifyState:Received_NotifyBegin", function(self_notify, MeshComp, Animation)
            local mesh = MeshComp and MeshComp:get()
            if not is_player_mesh(mesh) then return end
            local n_name = self_notify and self_notify:IsValid() and self_notify:GetFName():ToString() or ""
            local anim = Animation and Animation:get()
            local a_name = anim and anim:IsValid() and anim:GetFName():ToString() or ""
            local combined = n_name .. " " .. a_name
            handle_named_event("AnimNotifyState", combined, nil)
        end)

        -- 3. CommonUI native C++ button click/focus micro-ticks
        register_safe_hook("/Script/CommonUI.CommonButtonBase:HandleButtonClicked", function()
            emit_event("ui_click", 0.08)
        end)

        register_safe_hook("/Script/CommonUI.CommonButtonBase:HandleFocusReceived", function()
            emit_event("ui_click", 0.08)
        end)

        -- 4. Engine.Character native C++ movement hooks (jump / land)
        register_safe_hook("/Script/Engine.Character:Jump", function()
            emit_event("jump_takeoff", 0.15)
        end)

        register_safe_hook("/Script/Engine.Character:OnLanded", function()
            emit_event("landing_light", 0.15)
        end)

        -- 5. Pause state (auto-relaxes L2/R2 adaptive triggers in menus)
        register_safe_hook("/Script/Engine.PlayerController:SetPaused", function(_self, bPaused)
            local paused = bPaused and bPaused:get()
            emit_event(paused and "menu_open" or "menu_close", 0.05)
        end)

        -- 6. Combat & Montages (DogwoodCombat / Dawnwalker)
        register_safe_hook("/Script/DogwoodCombat.CombatComponentBase:OnCombatMontageStarted", function(self_comp, Montage)
            if not is_player_component(self_comp) then return end
            local m = Montage and Montage:get()
            if not m or not m:IsValid() then return end
            local name = m:GetFName():ToString()
            if string.find(name, "_Parry_", 1, true) or string.find(name, "ParryReaction", 1, true) then
                emit_event("parry", 0.12)
            elseif string.find(name, "OmniBlock", 1, true) then
                emit_event("omni_block", 0.10)
            elseif string.find(name, "_Block_", 1, true) then
                emit_event("block", 0.10)
            elseif string.find(name, "HitHeavy", 1, true) then
                emit_event("take_damage_heavy", 0.14)
            elseif string.find(name, "_Hit_", 1, true) then
                emit_event("take_damage_light", 0.14)
            elseif string.find(name, "Finisher", 1, true) then
                emit_event("finisher", 0.20)
            elseif string.find(name, "WeaponArt", 1, true) then
                emit_event("weapon_art", 0.15)
            elseif string.find(name, "_AA_", 1, true) or string.find(name, "_Attack_", 1, true) then
                emit_event("melee_swing", 0.10)
            end
        end)

        register_safe_hook("/Script/DogwoodCombat.CombatComponentBase:OnHitboxOverlap", function(self_comp, OverlappedComp, OtherActor)
            if not is_player_component(self_comp) then return end
            local other = OtherActor and OtherActor:get()
            if other and other:IsValid() and other:IsA("/Script/Engine.Pawn") then
                emit_event("hit_landed", 0.08)
            else
                emit_event("hit_scenery", 0.08)
            end
        end)

        register_safe_hook("/Script/DogwoodCombat.CombatComponentBase:OnCombatStarted", function(self_comp)
            if not is_player_component(self_comp) then return end
            emit_event("combat_enter", 0.10)
        end)

        register_safe_hook("/Script/DogwoodCombat.CombatComponentBase:OnCombatEnded", function(self_comp)
            if not is_player_component(self_comp) then return end
            emit_event("combat_exit", 0.10)
        end)

        register_safe_hook("/Script/DogwoodCombat.WoundContainerComponent:InflictWound", function(self_comp)
            if not is_player_component(self_comp) then return end
            emit_event("take_damage_heavy", 0.14)
        end)

        register_safe_hook("/Script/DogwoodCombat.CombatComponentBase:OnCharacterDied", function(self_comp)
            if is_player_component(self_comp) then
                emit_event("player_death", 0.50)
            else
                emit_event("kill", 0.15)
            end
        end)

        register_safe_hook("/Script/DogwoodCombat.CombatComponentBase:SetDesiredBlockState", function(self_comp)
            if not is_player_component(self_comp) then return end
            emit_event("block", 0.12)
        end)

        register_safe_hook("/Script/DogwoodCombat.PlayerCombatComponent:OnDodge", function()
            emit_event("dodge", 0.15)
        end)

        register_safe_hook("/Script/Dawnwalker.DawnwalkerPlayerCharacter:OnDodge", function()
            emit_event("dodge", 0.15)
        end)

        -- 7. Core Abilities (Focus, Shadowstep, Drink Blood)
        register_safe_hook("/Script/DogwoodCombat.CombatFocusComponent:OnFocusModeEntered", function()
            emit_event("focus_enter", 0.05)
        end)

        register_safe_hook("/Script/DogwoodCombat.CombatFocusComponent:OnFocusModeExited", function()
            emit_event("focus_exit", 0.05)
        end)

        register_safe_hook("/Script/Dawnwalker.DWCharacterShadowstepComponent:StartShadowstep", function()
            emit_event("shadowstep", 0.15)
        end)

        register_safe_hook("/Script/Dawnwalker.DawnwalkerPlayerCharacter:OnDrinkBloodSubsystemBloodDrinkingStarted", function()
            emit_event("drink_blood", 0.25)
        end)

        register_safe_hook("/Script/Dawnwalker.DawnwalkerPlayerCharacter:OnDrinkBloodSubsystemBloodDrinkingStopped", function()
            emit_event("lightbar rest", 0.10)
        end)

        register_safe_hook("/Script/Dawnwalker.DawnwalkerPlayerCharacter:OnClawRideStart", function()
            emit_event("claw_slide", 0.20)
        end)

        register_safe_hook("/Script/Dawnwalker.DawnwalkerPlayerCharacter:OnIsPlayerVampireChanged", function()
            emit_event("special_ability", 0.20)
        end)

        register_safe_hook("/Script/Dawnwalker.DawnwalkerPlayerCharacter:OnPlayerFormChanged", function()
            emit_event("special_ability", 0.20)
        end)

        register_safe_hook("/Script/Dawnwalker.FallDamageComponent:DealFallDamage", function()
            emit_event("landing_heavy", 0.20)
        end)

        -- 8. Camera Shake Landings & General Shakes
        register_safe_hook("/Script/Engine.PlayerController:ClientStartCameraShake", function(_self, ShakeClass)
            local sc = ShakeClass and ShakeClass:get()
            if sc and sc:IsValid() then
                local name = sc:GetFName():ToString()
                if string.find(name, "Landing_Heavy", 1, true) then
                    emit_event("landing_heavy", 0.15)
                elseif string.find(name, "Landing_Medium", 1, true) then
                    emit_event("landing_medium", 0.15)
                elseif string.find(name, "Landing", 1, true) then
                    emit_event("landing_light", 0.15)
                else
                    emit_event("camera_shake", 0.15)
                end
            end
        end)

        -- 9. GamepadVibrationSubsystem
        register_safe_hook("/Script/GamepadVibration.GamepadVibrationSubsystem:PlayVibration", function()
            emit_event("native_rumble", 0.10)
        end)

        register_safe_hook("/Script/GamepadVibration.GamepadVibrationSubsystem:PlayPresetVibration", function()
            emit_event("native_rumble", 0.10)
        end)

        register_safe_hook("/Script/GamepadVibration.GamepadVibrationSubsystem:PlayDataTableVibration", function()
            emit_event("native_rumble", 0.10)
        end)

        -- 10. Wwise Blueprint fallback hooks
        register_safe_hook("/Script/AkAudio.AkGameplayStatics:PostEvent", function(_self, AkEvent)
            local ev = AkEvent and AkEvent:get()
            if ev and ev:IsValid() then
                handle_named_event("AkEvent", ev:GetFName():ToString(), nil)
            end
        end)
    end)
end)

print(MOD_NAME .. " Loaded (dir=" .. MOD_DIR .. ")\n")
