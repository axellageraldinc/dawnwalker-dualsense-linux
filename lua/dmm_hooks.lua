-- DMM-state hooks for TbodDsConfigurer:
-- Provides 3-tab menu() data: Triggers | Haptics | Lightbar
local M = { contract = 1 }

local TRIGGER_PRESETS = {
    { value = 0, label = "Off" },
    { value = 1, label = "Light" },
    { value = 2, label = "Medium" },
    { value = 3, label = "Firm" },
}

local SWITCH_CHOICES = {
    { value = 0, label = "Off" },
    { value = 1, label = "On" },
}

function M.menu(_context)
    local fields = {
        {
            id = "DS_Tab",
            group = "Tabs",
            label = "Section",
            style = "title",
            action = true,
            default = 0,
            values = {
                { value = 0, label = "Triggers" },
                { value = 1, label = "Haptics" },
                { value = 2, label = "Lightbar" },
            },
        },
    }

    local trigger_fields = {
        { id = "TriggersEnabled", group = "Triggers", label = "Adaptive Triggers", widget = "switch", default = 1, description = "Master toggle for DualSense adaptive trigger resistance.", values = SWITCH_CHOICES },
        { id = "DynamicTriggerPulses", group = "Triggers", label = "Dynamic Combat Pulses", widget = "switch", default = 1, description = "Triggers brief tactile resistance pulses on attacks, parries, and blocks.", values = SWITCH_CHOICES },
        { id = "AutoOffInMenus", group = "Triggers", label = "Auto-Off in Menus", widget = "switch", default = 1, description = "Releases trigger resistance automatically while navigating menus.", values = SWITCH_CHOICES },
        { id = "L2TriggerPreset", group = "Triggers", label = "L2 Focus Preset", widget = "tabs", default = 1, description = "Resistance profile for L2 when holding Focus.", values = TRIGGER_PRESETS },
        { id = "L2TriggerStrength", group = "Triggers", label = "L2 Focus Strength", default = 45, description = "Strength of the L2 Focus trigger effect.", values = { min = 0, max = 100, step = 5, suffix = "%" } },
        { id = "R2TriggerPreset", group = "Triggers", label = "R2 Shadowstep Preset", widget = "tabs", default = 1, description = "Resistance profile for R2 when triggering Shadowstep.", values = TRIGGER_PRESETS },
        { id = "R2TriggerStrength", group = "Triggers", label = "R2 Shadowstep Strength", default = 45, description = "Strength of the R2 Shadowstep trigger effect.", values = { min = 0, max = 100, step = 5, suffix = "%" } },
    }
    for _, f in ipairs(trigger_fields) do fields[#fields + 1] = f end

    local haptics_fields = {
        { id = "HapticsEnabled", group = "HapticsMaster", label = "Haptics Master", widget = "switch", default = 1, description = "Master toggle for 4-channel directional DualSense haptics.", values = SWITCH_CHOICES },
        { id = "HapticsStrength", group = "HapticsMaster", label = "Master Strength", default = 100, description = "Overall multiplier for all DualSense haptic feedback.", values = { min = 0, max = 150, step = 5, suffix = "%" } },
        { id = "DirectionalPanning", group = "HapticsMaster", label = "Directional Panning", widget = "switch", default = 1, description = "Pans haptic impulses left/right based on world impact direction.", values = SWITCH_CHOICES },
        { id = "HapticsCombatEnabled", group = "HapticsCategories", label = "Combat Haptics", widget = "switch", default = 1, description = "Enable haptics for melee hits, parries, blocks, and damage.", values = SWITCH_CHOICES },
        { id = "HapticsCombatStrength", group = "HapticsCategories", label = "Combat Strength", default = 100, description = "Strength multiplier for combat haptics.", values = { min = 0, max = 150, step = 5, suffix = "%" } },
        { id = "HapticsMovementEnabled", group = "HapticsCategories", label = "Movement & Traversal", widget = "switch", default = 1, description = "Enable haptics for footsteps, dodging, jumping, and landings.", values = SWITCH_CHOICES },
        { id = "HapticsMovementStrength", group = "HapticsCategories", label = "Movement Strength", default = 100, description = "Strength multiplier for movement and traversal haptics.", values = { min = 0, max = 150, step = 5, suffix = "%" } },
        { id = "HapticsAbilitiesEnabled", group = "HapticsCategories", label = "Abilities & Weapons", widget = "switch", default = 1, description = "Enable haptics for weapon draw, shadowstep, focus, and blood feeding.", values = SWITCH_CHOICES },
        { id = "HapticsAbilitiesStrength", group = "HapticsCategories", label = "Abilities Strength", default = 100, description = "Strength multiplier for abilities and weapon haptics.", values = { min = 0, max = 150, step = 5, suffix = "%" } },
        { id = "HapticsAmbientEnabled", group = "HapticsCategories", label = "Ambient & UI", widget = "switch", default = 1, description = "Enable subtle haptics for UI navigation and ambient cues.", values = SWITCH_CHOICES },
        { id = "HapticsAmbientStrength", group = "HapticsCategories", label = "Ambient & UI Strength", default = 100, description = "Strength multiplier for ambient and UI haptics.", values = { min = 0, max = 150, step = 5, suffix = "%" } },
    }
    for _, f in ipairs(haptics_fields) do fields[#fields + 1] = f end

    local lightbar_fields = {
        { id = "DynamicLightbar", group = "Lightbar", label = "RGB Lightbar", widget = "switch", default = 1, description = "Enable DualSense RGB lightbar output.", values = SWITCH_CHOICES },
        {
            id = "LightbarColor",
            group = "Lightbar",
            label = "Color",
            widget = "cycler",
            default = 0,
            description = "Choose dynamic context-aware color or lock to a specific color.",
            values = {
                { value = 0, label = "Dynamic" },
                { value = 1, label = "Blue" },
                { value = 2, label = "Red" },
                { value = 3, label = "Purple" },
                { value = 4, label = "Green" },
                { value = 5, label = "Gold" },
                { value = 6, label = "Cyan" },
                { value = 7, label = "White" },
            },
        },
        {
            id = "LightbarAnimation",
            group = "Lightbar",
            label = "Animation",
            widget = "cycler",
            default = 0,
            description = "Choose solid lightbar or animated breathing, fast pulse, or rainbow cycle.",
            values = {
                { value = 0, label = "Solid" },
                { value = 1, label = "Breathing" },
                { value = 2, label = "Fast Pulse" },
                { value = 3, label = "Rainbow" },
            },
        },
        { id = "LightbarBrightness", group = "Lightbar", label = "Brightness", default = 100, description = "Overall brightness of the DualSense lightbar.", values = { min = 0, max = 100, step = 5, suffix = "%" } },
    }
    for _, f in ipairs(lightbar_fields) do fields[#fields + 1] = f end

    return {
        storage = { file = "config.ini", section = "DualSense" },
        groups = {
            { id = "Tabs", style = "none" },
            { id = "Triggers", label = "Adaptive Triggers", conditions = { visible = { field = "DS_Tab", values = { 0 } } } },
            { id = "HapticsMaster", label = "Haptics Master", conditions = { visible = { field = "DS_Tab", values = { 1 } } } },
            { id = "HapticsCategories", label = "Haptic Categories", conditions = { visible = { field = "DS_Tab", values = { 1 } } } },
            { id = "Lightbar", label = "RGB Lightbar", conditions = { visible = { field = "DS_Tab", values = { 2 } } } },
        },
        fields = fields,
    }
end

return M
