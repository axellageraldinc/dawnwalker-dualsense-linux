-- TbodDsConfigurer: Event-Driven DualSense Haptics, Adaptive Triggers & Lightbar bridge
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
local INI_CONFIG_PATH = MOD_DIR .. "config.ini"
local EVENTS_LOG_PATH = MOD_DIR .. "events.log"
local SCRIPTS_DIR = (function()
    local ok, src = pcall(function() return debug.getinfo(1, "S").source end)
    if ok and type(src) == "string" then
        return src:gsub("^@", ""):match("^(.*)[/\\][^/\\]+$")
    end
    return nil
end)()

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

local DEFAULT_MODCORE_INI = [[
[DualSense]
TriggersEnabled=1
DynamicTriggerPulses=1
AutoOffInMenus=1
L2TriggerPreset=1
L2TriggerStrength=45
R2TriggerPreset=1
R2TriggerStrength=45
HapticsEnabled=1
HapticsStrength=100
DirectionalPanning=1
HapticsCombatEnabled=1
HapticsCombatStrength=100
HapticsMovementEnabled=1
HapticsMovementStrength=100
HapticsAbilitiesEnabled=1
HapticsAbilitiesStrength=100
HapticsAmbientEnabled=1
HapticsAmbientStrength=100
DynamicLightbar=1
LightbarColor=0
LightbarAnimation=0
LightbarBrightness=100
]]

local function ensure_modcore_ini()
    local f = io.open(INI_CONFIG_PATH, "rb")
    if f then
        f:close()
        return
    end
    local w = io.open(INI_CONFIG_PATH, "wb")
    if w then
        w:write(DEFAULT_MODCORE_INI)
        w:close()
        print(MOD_NAME .. " Created default config.ini at " .. INI_CONFIG_PATH .. "\n")
    else
        print(MOD_NAME .. " WARNING: Could not create config.ini at " .. INI_CONFIG_PATH .. "\n")
    end
end

local function read_modcore_ini()
    ensure_modcore_ini()
    local f = io.open(INI_CONFIG_PATH, "r")
    if not f then return nil end
    local values = {}
    local in_section = false
    for line in f:lines() do
        local sec = line:match("^%s*%[([^%]]+)%]%s*$")
        if sec then
            in_section = (sec == "DualSense")
        elseif in_section then
            local k, v = line:match("^%s*([%w_]+)%s*=%s*([^;%r%n]+)")
            if k and v then
                v = v:match("^%s*(.-)%s*$")
                values[k] = tonumber(v) or v
            end
        end
    end
    f:close()
    return next(values) and values or nil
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

local function emit_raw_event(line)
    local f = io.open(EVENTS_LOG_PATH, "a")
    if f then
        f:write(line .. "\n")
        f:flush()
        f:close()
    end
end

local function emit_bool_cfg(key, val, default_on)
    if val == nil then return end
    local on = (tonumber(val) or (default_on and 1 or 0)) ~= 0
    emit_raw_event(key .. "=" .. (on and "1" or "0"))
end

local function emit_gain_cfg(key, val, max_gain, default_pct)
    if val == nil then return end
    local gain = math.max(0.0, math.min(max_gain, (tonumber(val) or default_pct) / 100.0))
    emit_raw_event(string.format("%s=%.2f", key, gain))
end

local function emit_int_cfg(key, val, min_v, max_v, default_v)
    if val == nil then return end
    local n = math.floor(math.max(min_v, math.min(max_v, tonumber(val) or default_v)) + 0.5)
    emit_raw_event(string.format("%s=%d", key, n))
end

local function emit_modcore_settings(values)
    if type(values) ~= "table" then return end
    -- Adaptive Triggers
    emit_bool_cfg("cfg_triggers_enabled", values.TriggersEnabled, true)
    emit_bool_cfg("cfg_dynamic_pulses", values.DynamicTriggerPulses, true)
    emit_bool_cfg("cfg_auto_off_menus", values.AutoOffInMenus, true)
    emit_int_cfg("cfg_l2_preset", values.L2TriggerPreset, 0, 3, 1)
    emit_int_cfg("cfg_l2_strength", values.L2TriggerStrength, 0, 100, 45)
    emit_int_cfg("cfg_r2_preset", values.R2TriggerPreset, 0, 3, 1)
    emit_int_cfg("cfg_r2_strength", values.R2TriggerStrength, 0, 100, 45)
    if values.TriggerStrength ~= nil then
        emit_gain_cfg("cfg_triggers_gain", values.TriggerStrength, 1.0, 100)
    end
    -- Haptics
    emit_bool_cfg("cfg_haptics_enabled", values.HapticsEnabled, true)
    emit_gain_cfg("cfg_haptics_gain", values.HapticsStrength, 1.5, 100)
    emit_bool_cfg("cfg_directional_panning", values.DirectionalPanning, true)
    emit_bool_cfg("cfg_group_combat_enabled", values.HapticsCombatEnabled, true)
    emit_gain_cfg("cfg_group_combat_gain", values.HapticsCombatStrength, 1.5, 100)
    emit_bool_cfg("cfg_group_movement_enabled", values.HapticsMovementEnabled, true)
    emit_gain_cfg("cfg_group_movement_gain", values.HapticsMovementStrength, 1.5, 100)
    emit_bool_cfg("cfg_group_abilities_enabled", values.HapticsAbilitiesEnabled, true)
    emit_gain_cfg("cfg_group_abilities_gain", values.HapticsAbilitiesStrength, 1.5, 100)
    emit_bool_cfg("cfg_group_ambient_enabled", values.HapticsAmbientEnabled, true)
    emit_gain_cfg("cfg_group_ambient_gain", values.HapticsAmbientStrength, 1.5, 100)
    -- Lightbar
    emit_bool_cfg("cfg_lightbar_enabled", values.DynamicLightbar, true)
    emit_int_cfg("cfg_lightbar_color", values.LightbarColor, 0, 7, 0)
    emit_int_cfg("cfg_lightbar_anim", values.LightbarAnimation, 0, 3, 0)
    emit_int_cfg("cfg_lightbar_brightness", values.LightbarBrightness, 0, 100, 100)
end

-- Apply saved ModCore Settings (config.ini) at startup if present (auto-creates config.ini if missing)
pcall(function()
    local saved = read_modcore_ini()
    if saved then
        emit_modcore_settings(saved)
    end
end)

-- Subscribe to live ModCore Settings Apply notifications (never writes config.ini; DMM owns config.ini)
pcall(function()
    if SCRIPTS_DIR then
        package.path = SCRIPTS_DIR .. "/vendor/?.lua;" .. package.path
    end
    local Settings = require("settings_api")
    Settings.subscribe("TbodDsConfigurer", function(event)
        local values = event and event.values
        if type(values) ~= "table" then return end
        emit_modcore_settings(values)
    end)
    print(MOD_NAME .. " Subscribed to ModCore Settings (TbodDsConfigurer)\n")
end)

-- Register ModCore menu_contributions page via hooks (contract 3: dmm_hooks.lua runs in DMM state)
local pub_ok, pub_err = pcall(function()
    if SCRIPTS_DIR then
        package.path = SCRIPTS_DIR .. "/vendor/?.lua;" .. package.path
    end
    local mod_ref = rawget(_G, "ModRef")
    if not mod_ref then
        print(MOD_NAME .. " ModRef unavailable; skipping menu_contributions publish\n")
        return
    end
    local mod_root = MOD_DIR:gsub("[/\\]+$", "")
    local cache_dir = mod_root .. "/cache"
    pcall(function() os.execute('mkdir -p "' .. cache_dir .. '"') end)

    local hooks_path = (SCRIPTS_DIR and (SCRIPTS_DIR:gsub("[/\\]+$", "") .. "/dmm_hooks.lua"))
        or (mod_root .. "/Scripts/dmm_hooks.lua")

    local Menu = require("menu_contributions")
    local pages = Menu.publisher(mod_ref, { id = "TbodDsConfigurer", directory = cache_dir })
    pages:publish({
        pages = {
            {
                id = "TbodDsConfigurer",
                name = "DualSense",
                attach = "TbodDsConfigurer",
                configDirectory = mod_root,
                hooks = hooks_path,
            },
        },
    })
    print(MOD_NAME .. " Published menu_contributions hooks page: " .. hooks_path .. "\n")

end)
if not pub_ok then
    print(MOD_NAME .. " menu_contributions ERROR: " .. tostring(pub_err) .. "\n")
end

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

-- Menu-state tracker: game boots into Main Menu, so start in_menu = true (purely event-driven, zero FindFirstOf polling)
local current_in_menu = true
pcall(function() emit_event("menu_open", 0) end)

local function update_menu_state(next_in_menu)
    if type(next_in_menu) ~= "boolean" then return end
    if next_in_menu ~= current_in_menu then
        current_in_menu = next_in_menu
        emit_event(next_in_menu and "menu_open" or "menu_close", 0)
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
        if string.find(s, "grass", 1, true) or string.find(s, "forest", 1, true) then
            return "footstep_grass", 0.22
        elseif string.find(s, "dirt", 1, true) or string.find(s, "mud", 1, true) then
            return "footstep_dirt", 0.22
        elseif string.find(s, "rock", 1, true) or string.find(s, "stone", 1, true) then
            return "footstep_rocks", 0.22
        elseif string.find(s, "wood", 1, true) then
            return "footstep_wood", 0.22
        elseif string.find(s, "water", 1, true) then
            return "footstep_water", 0.22
        end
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
        return "take_damage_light", 0.15
    elseif string.find(s, "impact", 1, true)
        or string.find(s, "hit", 1, true)
        or string.find(s, "slash", 1, true)
    then
        return "hit_landed", 0.08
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
        return "landing_light", 0.15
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

local function is_player_actor(actor)
    if not actor then return false end
    local ok, is_player = pcall(function()
        local ok_g, unwrapped = pcall(function() return actor:get() end)
        local a = (ok_g and unwrapped) or actor
        if not a or not a:IsValid() then return false end
        local ok_pc, controlled = pcall(function() return a:IsPlayerControlled() end)
        if ok_pc and controlled == true then return true end
        local aname = string.lower(a:GetFullName())
        return string.find(aname, "player", 1, true) ~= nil
            or string.find(aname, "coen", 1, true) ~= nil
            or string.find(aname, "hero", 1, true) ~= nil
    end)
    return ok and is_player == true
end

local function is_player_mesh(mesh_comp)
    if not mesh_comp then return false end
    local ok, is_player = pcall(function()
        if not mesh_comp:IsValid() then return false end
        local owner = mesh_comp:GetOwner()
        return is_player_actor(owner)
    end)
    return ok and is_player == true
end

local function is_player_component(comp)
    if not comp then return false end
    local ok, is_player = pcall(function()
        local ok_g, unwrapped = pcall(function() return comp:get() end)
        local c = (ok_g and unwrapped) or comp
        if not c or not c:IsValid() then return false end
        local ok_o, owner = pcall(function() return c:GetOwner() end)
        if ok_o and owner and owner:IsValid() then
            return is_player_actor(owner)
        end
        return is_player_actor(c)
    end)
    return ok and is_player == true
end

local hooked_paths = {}

local function register_safe_hook(func_path, callback)
    if hooked_paths[func_path] then return end
    local ok, err = pcall(function()
        RegisterHook(func_path, function(...)
            pcall(callback, ...)
        end)
    end)
    if ok then
        hooked_paths[func_path] = true
        print(string.format("%s Hooked %s\n", MOD_NAME, func_path))
    else
        print(string.format("%s Hook FAILED %s: %s\n", MOD_NAME, func_path, tostring(err)))
    end
end

ExecuteWithDelay(4000, function()
    ExecuteInGameThread(function()
        -- Gameplay entry detection on character spawn (event-driven, zero FindFirstOf)
        register_safe_hook("/Script/Engine.PlayerController:ClientRestart", function(_self_pc, NewPawn)
            local is_gameplay_pawn = false
            pcall(function()
                local pawn = NewPawn and NewPawn:get()
                if pawn and pawn:IsValid() then
                    local full = string.lower(pawn:GetFullName())
                    if not string.find(full, "menu", 1, true) then
                        is_gameplay_pawn = true
                    end
                end
            end)
            if is_gameplay_pawn then
                ExecuteWithDelay(1500, function()
                    update_menu_state(false)
                end)
            else
                update_menu_state(true)
            end
        end)

        -- 1. UE5 ForceFeedback hooks (captures every rumble/vibration asset played by the game)
        register_safe_hook("/Script/Engine.PlayerController:ClientPlayForceFeedback_Internal", function(_self, ForceFeedbackEffect)
            local eff = ForceFeedbackEffect and ForceFeedbackEffect:get()
            if eff and eff:IsValid() then
                handle_named_event("ForceFeedback", eff:GetFName():ToString(), "hit_landed")
            end
        end)

        register_safe_hook("/Script/Engine.PlayerController:K2_ClientPlayForceFeedback", function(_self, ForceFeedbackEffect)
            local eff = ForceFeedbackEffect and ForceFeedbackEffect:get()
            if eff and eff:IsValid() then
                handle_named_event("ForceFeedback", eff:GetFName():ToString(), "hit_landed")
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
        local function on_anim_notify(self_notify, MeshComp, Animation)
            local mesh = MeshComp and MeshComp:get()
            if not is_player_mesh(mesh) then return end
            local n_name = self_notify and self_notify:IsValid() and self_notify:GetFName():ToString() or ""
            local anim = Animation and Animation:get()
            local a_name = anim and anim:IsValid() and anim:GetFName():ToString() or ""
            handle_named_event("AnimNotify", n_name .. " " .. a_name, nil)
        end

        register_safe_hook("/Script/Engine.AnimNotify:Received_Notify", on_anim_notify)
        register_safe_hook("/Script/Engine.AnimNotifyState:Received_NotifyBegin", on_anim_notify)

        local footstep_notify_samples = 0
        local function on_footstep_notify(self_notify, p1, p2)
            local mesh = p1 and p1:get()
            if mesh and is_player_mesh(mesh) then
                emit_event("footstep", 0.22)
                return
            end
            local mesh2 = p2 and p2:get()
            if mesh2 and is_player_mesh(mesh2) then
                emit_event("footstep", 0.22)
                return
            end
            if footstep_notify_samples < 5 then
                footstep_notify_samples = footstep_notify_samples + 1
                print(string.format("%s [FootstepNotify sample] p1=%s p2=%s\n",
                    MOD_NAME, tostring(mesh), tostring(mesh2)))
            end
        end
        register_safe_hook("/Script/RebelAudio.AnimNotify_AudioFootstepTaggedBase:VFXFootsteps", on_footstep_notify)
        register_safe_hook("/Script/RebelAudio.AnimNotify_AudioFootstepTaggedBase:GetPMFromLineTrace", on_footstep_notify)

        -- 3. CommonUI native C++ button click/focus micro-ticks
        register_safe_hook("/Script/CommonUI.CommonButtonBase:HandleButtonClicked", function()
            emit_event("ui_click", 0.08)
        end)

        register_safe_hook("/Script/CommonUI.CommonButtonBase:HandleFocusReceived", function()
            emit_event("ui_click", 0.08)
        end)

        -- 4. Engine.Character native C++ movement hooks (jump / land)
        register_safe_hook("/Script/Engine.Character:Jump", function(self_char)
            if not is_player_actor(self_char) then return end
            emit_event("jump_takeoff", 0.15)
        end)

        register_safe_hook("/Script/Engine.Character:OnLanded", function(self_char)
            if not is_player_actor(self_char) then return end
            emit_event("landing_light", 0.15)
        end)

        -- 5. Pause state (auto-relaxes L2/R2 adaptive triggers in menus)
        register_safe_hook("/Script/Engine.GameplayStatics:SetGamePaused", function(_self, _world_ctx, bPaused)
            local paused = bPaused and bPaused:get()
            if paused ~= nil then
                update_menu_state(paused == true)
            end
        end)

        -- 6. Combat & Montages (DogwoodCombat / Dawnwalker)
        register_safe_hook("/Script/DogwoodCombat.CombatComponentBase:OnCombatMontageStarted", function(self_comp, Montage)
            if not is_player_component(self_comp) then return end
            local m = Montage and Montage:get()
            if not m or not m:IsValid() then return end
            local raw = m:GetFName():ToString()
            local name = string.lower(raw)
            if string.find(name, "parry", 1, true) or string.find(name, "deflect", 1, true) then
                emit_event("parry", 0.12)
            elseif string.find(name, "omniblock", 1, true) then
                emit_event("omni_block", 0.10)
            elseif string.find(name, "block", 1, true) or string.find(name, "guard", 1, true) then
                emit_event("block", 0.10)
            elseif string.find(name, "hitheavy", 1, true) or string.find(name, "heavyhit", 1, true) or string.find(name, "stagger", 1, true) or string.find(name, "knock", 1, true) then
                emit_event("take_damage_heavy", 0.14)
            elseif string.find(name, "hit", 1, true) or string.find(name, "hurt", 1, true) or string.find(name, "damage", 1, true) then
                emit_event("take_damage_light", 0.14)
            elseif string.find(name, "finisher", 1, true) or string.find(name, "exec", 1, true) then
                emit_event("finisher", 0.20)
            elseif string.find(name, "weaponart", 1, true) or string.find(name, "ability", 1, true) or string.find(name, "skill", 1, true) then
                emit_event("weapon_art", 0.15)
            elseif string.find(name, "_aa_", 1, true) or string.find(name, "attack", 1, true) or string.find(name, "slash", 1, true) or string.find(name, "swing", 1, true) or string.find(name, "combo", 1, true) or string.find(name, "claw", 1, true) or string.find(name, "strike", 1, true) then
                emit_event("melee_swing", 0.10)
            else
                handle_named_event("CombatMontage", raw, nil)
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

        register_safe_hook("/Script/DogwoodCombat.PlayerCombatComponent:OnCombatStarted", function(self_comp)
            if not is_player_component(self_comp) then return end
            emit_event("combat_enter", 0.10)
        end)

        register_safe_hook("/Script/DogwoodCombat.PlayerCombatComponent:OnCombatEnded", function(self_comp)
            if not is_player_component(self_comp) then return end
            emit_event("combat_exit", 0.10)
        end)

        register_safe_hook("/Script/DogwoodCombat.CombatComponentBase:PlayBlockParryReaction", function(self_comp)
            if not is_player_component(self_comp) then return end
            emit_event("parry", 0.12)
        end)

        register_safe_hook("/Script/DogwoodCombat.CombatComponentBase:ReactToHit", function(self_comp)
            if not is_player_component(self_comp) then return end
            emit_event("take_damage_light", 0.15)
        end)

        register_safe_hook("/Script/DogwoodCombat.WoundContainerComponent:InflictWound", function(self_comp)
            if not is_player_component(self_comp) then return end
            emit_event("take_damage_heavy", 0.14)
        end)

        register_safe_hook("/Script/DogwoodCombat.PlayerCombatComponent:OnCharacterDied", function(self_comp)
            if is_player_component(self_comp) then
                emit_event("player_death", 0.50)
            else
                emit_event("kill", 0.15)
            end
        end)

        register_safe_hook("/Script/DogwoodCombat.CombatComponentBase:Kill", function(self_comp)
            if is_player_component(self_comp) then
                emit_event("player_death", 0.50)
            else
                emit_event("kill", 0.15)
            end
        end)

        register_safe_hook("/Script/DogwoodCombat.CombatComponentBase:SetDesiredBlockState", function(self_comp, bNewState)
            if not is_player_component(self_comp) then return end
            local state = bNewState and bNewState:get()
            if state == false then return end
            emit_event("block", 0.12)
        end)

        register_safe_hook("/Script/DogwoodCombat.PlayerCombatComponent:OnDodge", function(self_comp)
            if not is_player_component(self_comp) then return end
            emit_event("dodge", 0.15)
        end)

        -- 7. Core Abilities (Focus, Shadowstep, Drink Blood, ClawRide)
        local in_focus_mode = false
        local function emit_focus_enter()
            if not in_focus_mode then
                in_focus_mode = true
                emit_event("focus_enter", 0.05)
                emit_event("focus_mode", 0.15)
            end
        end
        local function emit_focus_exit()
            if in_focus_mode then
                in_focus_mode = false
            end
            emit_event("focus_exit", 0.05)
        end

        register_safe_hook("/Script/Dawnwalker.DawnwalkerPlayerCharacter:OnFocusModeStart", emit_focus_enter)
        register_safe_hook("/Script/Dawnwalker.DawnwalkerPlayerCharacter:CallOnFocusModeStarted", emit_focus_enter)
        register_safe_hook("/Script/Dawnwalker.DawnwalkerPlayerCharacter:OnFocusSphereStarted", emit_focus_enter)
        register_safe_hook("/Script/Dawnwalker.DawnwalkerPlayerCharacter:OnFocusModeEnd", emit_focus_exit)
        register_safe_hook("/Script/Dawnwalker.DawnwalkerPlayerCharacter:EndFocusMode", emit_focus_exit)
        register_safe_hook("/Script/Dawnwalker.DawnwalkerPlayerCharacter:CallOnFocusModeEnded", emit_focus_exit)
        register_safe_hook("/Script/Dawnwalker.DawnwalkerPlayerCharacter:OnFocusSphereEnded", emit_focus_exit)
        register_safe_hook("/Script/DogwoodCombat.CombatFocusComponent:OnFocusModeEntered", emit_focus_enter)
        register_safe_hook("/Script/DogwoodCombat.CombatFocusComponent:OnFocusModeExited", emit_focus_exit)

        register_safe_hook("/Script/Dawnwalker.DWCharacterShadowstepComponent:StartShadowstep", function()
            emit_event("shadowstep", 0.15)
        end)

        register_safe_hook("/Script/Dawnwalker.DawnwalkerPlayerCharacter:OnDrinkBloodSubsystemBloodDrinkingStarted", function()
            emit_event("drink_blood", 0.25)
        end)

        register_safe_hook("/Script/Dawnwalker.DawnwalkerPlayerCharacter:OnDrinkBloodSubsystemBloodDrinkingStopped", function()
            emit_event("lightbar rest", 0.10)
        end)

        register_safe_hook("/Script/Dawnwalker.DWCharacterClawRideComponent:RequestClawRide", function(self_comp)
            if not is_player_component(self_comp) then return end
            emit_event("claw_slide", 0.20)
        end)

        register_safe_hook("/Script/Dawnwalker.DWCharacterClawRideComponent:OnClawRideInput", function(self_comp)
            if not is_player_component(self_comp) then return end
            emit_event("claw_slide", 0.20)
        end)

        register_safe_hook("/Script/Dawnwalker.DWCharacterClawRideComponent:OnHitReceived", function(self_comp)
            if not is_player_component(self_comp) then return end
            emit_event("take_damage_light", 0.15)
        end)

        register_safe_hook("/Script/Dawnwalker.DWCharacterClawRideComponent:ExitClawRideGracefully", function(self_comp)
            if not is_player_component(self_comp) then return end
            emit_event("landing_light", 0.15)
        end)

        register_safe_hook("/Script/Dawnwalker.DawnwalkerPlayerCharacter:OnClawRideStart", function(self_char)
            if not is_player_actor(self_char) then return end
            emit_event("claw_slide", 0.20)
        end)

        register_safe_hook("/Script/Dawnwalker.DawnwalkerPlayerCharacter:DealFallDamage", function(self_char)
            if not is_player_actor(self_char) then return end
            emit_event("landing_heavy", 0.20)
        end)

        register_safe_hook("/Script/Dawnwalker.DawnwalkerPlayerCharacter:OnCombatModeChanged", function(self_char, bInCombat)
            if not is_player_actor(self_char) then return end
            local active = bInCombat and bInCombat:get()
            if active == true then
                emit_event("combat_enter", 0.10)
            elseif active == false then
                emit_event("combat_exit", 0.10)
            end
        end)

        register_safe_hook("/Script/Dawnwalker.DawnwalkerPlayerCharacter:OnCharacterDied", function(self_char)
            if not is_player_actor(self_char) then return end
            emit_event("player_death", 0.50)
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

        -- 10. Wwise Blueprint & Component hooks (footsteps, weapon draw, environmental cues)
        register_safe_hook("/Script/AkAudio.AkGameplayStatics:PostEvent", function(_self, AkEvent, Actor)
            local ev = AkEvent and AkEvent:get()
            if not (ev and ev:IsValid()) then return end
            local ev_name = ev:GetFName():ToString()
            local actor = Actor and Actor:get()
            if actor and actor:IsValid() and not is_player_actor(actor) then
                local mapped = map_generic_name(ev_name)
                if mapped and string.find(mapped, "footstep", 1, true) then
                    return
                end
            end
            handle_named_event("AkEvent", ev_name, nil)
        end)

        local ak_sample_seen = {}
        local ak_sample_count = 0

        register_safe_hook("/Script/AkAudio.AkGameObject:PostAkEvent", function(self_comp, AkEvent, _CallbackMask, _PostEventCallback, InEventName)
            local ev = AkEvent and AkEvent:get()
            local ev_name = (ev and ev:IsValid()) and ev:GetFName():ToString() or ""
            if #ev_name == 0 and InEventName then
                local in_str = to_name_str(InEventName:get())
                if in_str and #in_str > 0 and in_str ~= "nil" and in_str ~= "None" then
                    ev_name = in_str
                end
            end
            local is_player = is_player_component(self_comp)
            if #ev_name > 0 and ak_sample_count < 15 and not ak_sample_seen[ev_name] then
                ak_sample_seen[ev_name] = true
                ak_sample_count = ak_sample_count + 1
                print(string.format("%s [PostAkEvent sample] %s (player=%s)\n", MOD_NAME, ev_name, tostring(is_player)))
            end
            if not is_player then return end
            if #ev_name > 0 then
                handle_named_event("AkGameObjEvent", ev_name, nil)
            end
        end)

        register_safe_hook("/Script/AkAudio.AkGameObject:PostAssociatedAkEvent", function(self_comp)
            if not is_player_component(self_comp) then return end
            local ok_g, unwrapped = pcall(function() return self_comp:get() end)
            local comp = (ok_g and unwrapped) or self_comp
            local ev_name = ""
            pcall(function()
                if comp and comp:IsValid() then
                    local assoc = comp.AkAudioEvent
                    if assoc and assoc:IsValid() then
                        ev_name = assoc:GetFName():ToString()
                    else
                        ev_name = comp:GetFName():ToString()
                    end
                end
            end)
            if #ev_name > 0 then
                handle_named_event("AkAssocEvent", ev_name, nil)
            end
        end)
    end)
end)

print(MOD_NAME .. " Loaded (dir=" .. MOD_DIR .. ")\n")
