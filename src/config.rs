use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;
use std::fs;
use std::path::{Path, PathBuf};

#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
pub enum ButtonId {
    L1,
    L2,
    R1,
    R2,
    Cross,
    Circle,
    Square,
    Triangle,
    L3,
    R3,
    DPadUp,
    DPadLeft,
    DPadRight,
    DPadDown,
}

impl ButtonId {
    pub const ALL: [ButtonId; 14] = [
        ButtonId::L1,
        ButtonId::L2,
        ButtonId::R1,
        ButtonId::R2,
        ButtonId::Cross,
        ButtonId::Circle,
        ButtonId::Square,
        ButtonId::Triangle,
        ButtonId::L3,
        ButtonId::R3,
        ButtonId::DPadUp,
        ButtonId::DPadLeft,
        ButtonId::DPadRight,
        ButtonId::DPadDown,
    ];

    pub fn ue_key_name(&self) -> &'static str {
        match self {
            ButtonId::L1 => "Gamepad_LeftShoulder",
            ButtonId::L2 => "Gamepad_LeftTrigger",
            ButtonId::R1 => "Gamepad_RightShoulder",
            ButtonId::R2 => "Gamepad_RightTrigger",
            ButtonId::Cross => "Gamepad_FaceButton_Bottom",
            ButtonId::Circle => "Gamepad_FaceButton_Right",
            ButtonId::Square => "Gamepad_FaceButton_Left",
            ButtonId::Triangle => "Gamepad_FaceButton_Top",
            ButtonId::L3 => "Gamepad_LeftThumbstick",
            ButtonId::R3 => "Gamepad_RightThumbstick",
            ButtonId::DPadUp => "Gamepad_DPad_Up",
            ButtonId::DPadLeft => "Gamepad_DPad_Left",
            ButtonId::DPadRight => "Gamepad_DPad_Right",
            ButtonId::DPadDown => "Gamepad_DPad_Down",
        }
    }

    pub fn from_ue_key_name(name: &str) -> Option<Self> {
        Self::ALL.iter().copied().find(|b| b.ue_key_name() == name)
    }

    #[allow(dead_code)]
    pub fn symbol(&self) -> &'static str {
        match self {
            ButtonId::L1 => "L1",
            ButtonId::L2 => "L2",
            ButtonId::R1 => "R1",
            ButtonId::R2 => "R2",
            ButtonId::Cross => "Cross",
            ButtonId::Circle => "Circle",
            ButtonId::Square => "Square",
            ButtonId::Triangle => "Triangle",
            ButtonId::L3 => "L3",
            ButtonId::R3 => "R3",
            ButtonId::DPadUp => "D-Pad Up",
            ButtonId::DPadLeft => "D-Pad Left",
            ButtonId::DPadRight => "D-Pad Right",
            ButtonId::DPadDown => "D-Pad Down",
        }
    }

    pub fn default_action(&self) -> &'static str {
        match self {
            ButtonId::L1 => "Block",
            ButtonId::L2 => "Focus",
            ButtonId::R1 => "Attack",
            ButtonId::R2 => "Shadowstep",
            ButtonId::Cross => "Jump",
            ButtonId::Circle => "Crouch",
            ButtonId::Square => "Interact",
            ButtonId::Triangle => "Draw Weapon",
            ButtonId::L3 => "Sprint",
            ButtonId::R3 => "Lock Target",
            ButtonId::DPadUp => "Top Quickslot",
            ButtonId::DPadLeft => "Left Quickslot",
            ButtonId::DPadRight => "Right Quickslot",
            ButtonId::DPadDown => "Bottom Quickslot",
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum TriggerPreset {
    Off,
    Light,
    Medium,
    Firm,
}

impl TriggerPreset {
    pub const ALL: [TriggerPreset; 4] = [
        TriggerPreset::Off,
        TriggerPreset::Light,
        TriggerPreset::Medium,
        TriggerPreset::Firm,
    ];

    pub fn label(&self) -> &'static str {
        match self {
            TriggerPreset::Off => "Off",
            TriggerPreset::Light => "Light",
            TriggerPreset::Medium => "Medium",
            TriggerPreset::Firm => "Firm",
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub struct TriggerConfig {
    pub preset: TriggerPreset,
    pub strength: u8, // 0..=100
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub struct AppConfig {
    /// Maps default UE key name (action slot) -> assigned UE key name (physical button).
    pub remap: BTreeMap<String, String>,
    pub l2_trigger: TriggerConfig,
    pub r2_trigger: TriggerConfig,
    pub game_dir: Option<String>,
    #[serde(default)]
    pub haptics: HapticsConfig,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub struct HapticEventSetting {
    pub enabled: bool,
    pub strength: u8,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct HapticsConfig {
    pub enabled: bool,
    pub master_strength: u8,
    pub triggers_enabled: bool,
    pub dynamic_trigger_pulses: bool,
    pub auto_off_in_menus: bool,
    pub lightbar_enabled: bool,
    pub directional_panning: bool,
    pub events: BTreeMap<String, HapticEventSetting>,
}

impl Default for HapticsConfig {
    fn default() -> Self {
        let mut events = BTreeMap::new();
        for ev in crate::haptics::HapticEvent::ALL {
            events.insert(
                ev.id().to_string(),
                HapticEventSetting {
                    enabled: true,
                    strength: ev.default_strength(),
                },
            );
        }
        Self {
            enabled: true,
            master_strength: 85,
            triggers_enabled: true,
            dynamic_trigger_pulses: true,
            auto_off_in_menus: true,
            lightbar_enabled: true,
            directional_panning: true,
            events,
        }
    }
}

impl HapticsConfig {
    pub fn setting_for(&self, ev: crate::haptics::HapticEvent) -> HapticEventSetting {
        self.events.get(ev.id()).copied().unwrap_or(HapticEventSetting {
            enabled: true,
            strength: ev.default_strength(),
        })
    }

    pub fn set_event(&mut self, ev: crate::haptics::HapticEvent, setting: HapticEventSetting) {
        self.events.insert(ev.id().to_string(), setting);
    }
}

impl Default for AppConfig {
    fn default() -> Self {
        let mut remap = BTreeMap::new();
        for btn in ButtonId::ALL {
            remap.insert(btn.ue_key_name().to_string(), btn.ue_key_name().to_string());
        }
        Self {
            remap,
            l2_trigger: TriggerConfig {
                preset: TriggerPreset::Light,
                strength: 45,
            },
            r2_trigger: TriggerConfig {
                preset: TriggerPreset::Light,
                strength: 45,
            },
            game_dir: crate::installer::auto_detect_game_dir(),
            haptics: HapticsConfig::default(),
        }
    }
}

impl AppConfig {
    pub fn assigned_button(&self, slot: ButtonId) -> ButtonId {
        self.remap
            .get(slot.ue_key_name())
            .and_then(|s| ButtonId::from_ue_key_name(s))
            .unwrap_or(slot)
    }

    /// Returns the action slot currently bound to the given physical DualSense button.
    pub fn action_for_physical(&self, physical: ButtonId) -> ButtonId {
        ButtonId::ALL
            .iter()
            .copied()
            .find(|&slot| self.assigned_button(slot) == physical)
            .unwrap_or(physical)
    }

    pub fn is_customized(&self, physical: ButtonId) -> bool {
        self.action_for_physical(physical) != physical
    }

    pub fn customized_count(&self) -> usize {
        ButtonId::ALL
            .iter()
            .filter(|&&phys| self.is_customized(phys))
            .count()
    }

    /// Assigns `new_button` to `action_slot`. If `new_button` is already bound
    /// to another slot, automatically swaps the two so nothing is left unbound.
    pub fn assign_button(&mut self, action_slot: ButtonId, new_button: ButtonId) {
        let prev_button = self.assigned_button(action_slot);
        if prev_button == new_button {
            return;
        }

        let conflict_slot = ButtonId::ALL
            .iter()
            .copied()
            .find(|&s| s != action_slot && self.assigned_button(s) == new_button);

        self.remap.insert(
            action_slot.ue_key_name().to_string(),
            new_button.ue_key_name().to_string(),
        );

        if let Some(other) = conflict_slot {
            self.remap.insert(
                other.ue_key_name().to_string(),
                prev_button.ue_key_name().to_string(),
            );
        }
    }

    pub fn reset_to_default(&mut self) {
        self.remap.clear();
        for btn in ButtonId::ALL {
            self.remap
                .insert(btn.ue_key_name().to_string(), btn.ue_key_name().to_string());
        }
    }

    pub fn user_config_path() -> PathBuf {
        let home = std::env::var("HOME").unwrap_or_else(|_| ".".to_string());
        PathBuf::from(home)
            .join(".config")
            .join("tbod-ds-configurer")
            .join("config.json")
    }

    pub fn load_from_disk() -> Self {
        let path = Self::user_config_path();
        if let Ok(raw) = fs::read_to_string(&path) {
            if let Ok(mut cfg) = serde_json::from_str::<AppConfig>(&raw) {
                if cfg.game_dir.is_none() {
                    cfg.game_dir = crate::installer::auto_detect_game_dir();
                }
                return cfg;
            }
        }
        Self::default()
    }

    pub fn save_to_disk(&self) -> Result<String, String> {
        let json = serde_json::to_string_pretty(self)
            .map_err(|e| format!("Failed to serialize config: {e}"))?;

        let user_path = Self::user_config_path();
        if let Some(parent) = user_path.parent() {
            fs::create_dir_all(parent)
                .map_err(|e| format!("Failed to create config dir: {e}"))?;
        }
        fs::write(&user_path, &json)
            .map_err(|e| format!("Failed to write {}: {e}", user_path.display()))?;

        let mut saved_paths = vec![user_path.display().to_string()];

        if let Some(ref game_dir) = self.game_dir {
            let game_path = Path::new(game_dir);
            if game_path.exists() {
                let mod_cfg = game_path
                    .join("Dawnwalker")
                    .join("Binaries")
                    .join("Win64")
                    .join("ue4ss")
                    .join("Mods")
                    .join("TbodDsConfigurer")
                    .join("config.json");
                if let Some(parent) = mod_cfg.parent() {
                    fs::create_dir_all(parent)
                        .map_err(|e| format!("Failed to create mod config dir: {e}"))?;
                }
                fs::write(&mod_cfg, &json)
                    .map_err(|e| format!("Failed to write {}: {e}", mod_cfg.display()))?;
                saved_paths.push(mod_cfg.display().to_string());
            }
        }

        Ok(format!("Saved config to {}", saved_paths.join(" and ")))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn default_preset_has_all_14_verbatim_labels() {
        let expected = [
            (ButtonId::L1, "Block"),
            (ButtonId::L2, "Focus"),
            (ButtonId::R1, "Attack"),
            (ButtonId::R2, "Shadowstep"),
            (ButtonId::Cross, "Jump"),
            (ButtonId::Circle, "Crouch"),
            (ButtonId::Square, "Interact"),
            (ButtonId::Triangle, "Draw Weapon"),
            (ButtonId::L3, "Sprint"),
            (ButtonId::R3, "Lock Target"),
            (ButtonId::DPadUp, "Top Quickslot"),
            (ButtonId::DPadLeft, "Left Quickslot"),
            (ButtonId::DPadRight, "Right Quickslot"),
            (ButtonId::DPadDown, "Bottom Quickslot"),
        ];
        assert_eq!(ButtonId::ALL.len(), 14);
        for (btn, label) in expected {
            assert_eq!(btn.default_action(), label);
        }
    }

    #[test]
    fn auto_swap_on_conflict_keeps_all_buttons_bound() {
        let mut cfg = AppConfig::default();
        cfg.assign_button(ButtonId::R1, ButtonId::Square);
        assert_eq!(cfg.assigned_button(ButtonId::R1), ButtonId::Square);
        assert_eq!(cfg.assigned_button(ButtonId::Square), ButtonId::R1);
    }

    #[test]
    fn reset_to_default_restores_identity_mapping() {
        let mut cfg = AppConfig::default();
        cfg.assign_button(ButtonId::R1, ButtonId::Square);
        cfg.assign_button(ButtonId::L1, ButtonId::Cross);
        cfg.reset_to_default();
        for btn in ButtonId::ALL {
            assert_eq!(cfg.assigned_button(btn), btn);
        }
    }

    #[test]
    fn json_config_round_trip() {
        let mut cfg = AppConfig::default();
        cfg.assign_button(ButtonId::R1, ButtonId::Square);
        cfg.l2_trigger = TriggerConfig {
            preset: TriggerPreset::Firm,
            strength: 80,
        };
        let json = serde_json::to_string_pretty(&cfg).unwrap();
        let parsed: AppConfig = serde_json::from_str(&json).unwrap();
        assert_eq!(cfg, parsed);
    }

    #[test]
    fn physical_button_lookup_and_customized_count() {
        let mut cfg = AppConfig::default();
        assert_eq!(cfg.customized_count(), 0);
        assert_eq!(cfg.action_for_physical(ButtonId::Square), ButtonId::Square);

        // Bind Attack (R1) to physical Square -> Interact (Square) auto-swaps to R1
        cfg.assign_button(ButtonId::R1, ButtonId::Square);
        assert_eq!(cfg.action_for_physical(ButtonId::Square), ButtonId::R1);
        assert_eq!(cfg.action_for_physical(ButtonId::R1), ButtonId::Square);
        assert!(cfg.is_customized(ButtonId::Square));
        assert!(cfg.is_customized(ButtonId::R1));
        assert_eq!(cfg.customized_count(), 2);

        cfg.reset_to_default();
        assert_eq!(cfg.customized_count(), 0);
    }
}
