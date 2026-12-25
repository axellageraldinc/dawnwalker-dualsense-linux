use crate::config::{TriggerConfig, TriggerPreset};
use std::fs::{self, OpenOptions};
use std::io::Write;
use std::path::Path;

const SONY_VID: &str = "054C";
const DUALSENSE_PIDS: [&str; 2] = ["0CE6", "0DF2"];

pub const OFF_BLOCK: [u8; 11] = [0x05, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0];
pub const VALID_FLAG0_TRIGGERS: u8 = 0x0C; // R2 (0x04) + L2 (0x08), preserves USB audio-haptics
pub const VALID_FLAG1_LIGHTBAR: u8 = 0x04;

const L2_PROFILE: [f32; 10] = [0.0, 0.0, 0.0, 0.25, 0.35, 0.45, 0.55, 0.60, 0.65, 0.70];
const R2_PROFILE: [f32; 10] = [0.0, 0.0, 0.0, 0.60, 0.70, 0.20, 0.10, 0.10, 0.10, 0.10];

/// Build an 11-byte DualSense 0x21 Feedback trigger block from 10 zone powers (0.0..1.0).
pub fn pack_feedback(powers: &[f32; 10], strength_mult: f32) -> [u8; 11] {
    let mut mask: u16 = 0;
    let mut packed: u32 = 0;
    for (i, &p) in powers.iter().enumerate() {
        let strength = ((p * strength_mult * 8.0 + 0.5) as u32).min(8);
        if strength > 0 {
            mask |= 1 << i;
            packed |= (strength - 1) << (i * 3);
        }
    }
    if mask == 0 {
        return OFF_BLOCK;
    }
    let mut block = [0u8; 11];
    block[0] = 0x21;
    block[1..3].copy_from_slice(&mask.to_le_bytes());
    block[3..7].copy_from_slice(&packed.to_le_bytes());
    block
}

/// Build an 11-byte DualSense 0x26 Vibration trigger block from 10 zone powers (0.0..1.0)
/// and frequency in Hz (clamped to 8..=60 Hz, stored at byte 9).
pub fn pack_vibration(powers: &[f32; 10], strength_mult: f32, freq_hz: u8) -> [u8; 11] {
    let mut mask: u16 = 0;
    let mut packed: u32 = 0;
    for (i, &p) in powers.iter().enumerate() {
        let strength = ((p * strength_mult * 8.0 + 0.5) as u32).min(8);
        if strength > 0 {
            mask |= 1 << i;
            packed |= (strength - 1) << (i * 3);
        }
    }
    if mask == 0 {
        return OFF_BLOCK;
    }
    let mut block = [0u8; 11];
    block[0] = 0x26;
    block[1..3].copy_from_slice(&mask.to_le_bytes());
    block[3..7].copy_from_slice(&packed.to_le_bytes());
    block[9] = freq_hz.clamp(8, 60);
    block
}

fn preset_multiplier(cfg: &TriggerConfig) -> f32 {
    let base = match cfg.preset {
        TriggerPreset::Off => 0.0,
        TriggerPreset::Light => 0.45,
        TriggerPreset::Medium => 0.75,
        TriggerPreset::Firm => 1.0,
    };
    base * (cfg.strength as f32 / 100.0)
}

pub fn base_trigger_blocks(l2: &TriggerConfig, r2: &TriggerConfig) -> ([u8; 11], [u8; 11]) {
    let l2_mult = preset_multiplier(l2);
    let r2_mult = preset_multiplier(r2);

    let l2_block = if l2_mult <= 0.0 {
        OFF_BLOCK
    } else {
        pack_feedback(&L2_PROFILE, l2_mult)
    };
    let r2_block = if r2_mult <= 0.0 {
        OFF_BLOCK
    } else {
        pack_feedback(&R2_PROFILE, r2_mult)
    };
    (l2_block, r2_block)
}

/// Build a 48-byte DualSense USB Output Report 0x02 preserving USB 4-channel audio-haptics (0x0C).
pub fn build_trigger_report(l2: &TriggerConfig, r2: &TriggerConfig) -> [u8; 48] {
    let (l2_block, r2_block) = base_trigger_blocks(l2, r2);
    build_raw_report(&l2_block, &r2_block, None)
}

/// Build a 48-byte DualSense USB Output Report 0x02 with explicit L2/R2 blocks and optional RGB Lightbar.
pub fn build_raw_report(
    l2_block: &[u8; 11],
    r2_block: &[u8; 11],
    lightbar_rgb: Option<[u8; 3]>,
) -> [u8; 48] {
    let mut report = [0u8; 48];
    report[0] = 0x02;
    report[1] = VALID_FLAG0_TRIGGERS;
    if let Some([r, g, b]) = lightbar_rgb {
        report[2] = VALID_FLAG1_LIGHTBAR;
        report[45] = r;
        report[46] = g;
        report[47] = b;
    }
    report[11..22].copy_from_slice(r2_block);
    report[22..33].copy_from_slice(l2_block);
    report
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct TriggerPulse {
    pub l2: Option<[u8; 11]>,
    pub r2: Option<[u8; 11]>,
    pub duration_ms: u64,
}

/// Dynamic combat trigger pulses that temporarily override L2/R2 for `duration_ms`.
pub fn pulse_for_event(event_id: &str) -> Option<TriggerPulse> {
    let wall: [f32; 10] = [0.0, 0.0, 0.85, 0.90, 0.95, 0.95, 0.90, 0.85, 0.80, 0.75];
    let buzz: [f32; 10] = [0.0, 0.0, 0.55, 0.65, 0.70, 0.70, 0.60, 0.50, 0.40, 0.30];
    let heavy_buzz: [f32; 10] = [0.0, 0.20, 0.80, 0.90, 0.95, 0.95, 0.90, 0.85, 0.80, 0.70];
    let recoil: [f32; 10] = [0.0, 0.0, 0.0, 0.75, 0.85, 0.60, 0.35, 0.20, 0.10, 0.0];

    match event_id {
        "melee_swing" => Some(TriggerPulse {
            l2: None,
            r2: Some(pack_vibration(&buzz, 0.70, 32)),
            duration_ms: 95,
        }),
        "weapon_art" => Some(TriggerPulse {
            l2: None,
            r2: Some(pack_vibration(&heavy_buzz, 0.90, 40)),
            duration_ms: 260,
        }),
        "hit_landed" => Some(TriggerPulse {
            l2: None,
            r2: Some(pack_feedback(&recoil, 0.95)),
            duration_ms: 120,
        }),
        "hit_scenery" => Some(TriggerPulse {
            l2: None,
            r2: Some(pack_feedback(&recoil, 0.55)),
            duration_ms: 90,
        }),
        "block" | "omni_block" => Some(TriggerPulse {
            l2: Some(pack_feedback(&wall, 0.95)),
            r2: None,
            duration_ms: 220,
        }),
        "parry" => Some(TriggerPulse {
            l2: Some(pack_feedback(&wall, 1.0)),
            r2: None,
            duration_ms: 160,
        }),
        "parry_counter" => Some(TriggerPulse {
            l2: None,
            r2: Some(pack_vibration(&heavy_buzz, 0.95, 45)),
            duration_ms: 170,
        }),
        "attack_parried" => Some(TriggerPulse {
            l2: None,
            r2: Some(pack_vibration(&heavy_buzz, 0.90, 36)),
            duration_ms: 190,
        }),
        "take_damage_light" => Some(TriggerPulse {
            l2: Some(pack_vibration(&buzz, 0.65, 28)),
            r2: Some(pack_vibration(&buzz, 0.65, 28)),
            duration_ms: 150,
        }),
        "take_damage_heavy" => Some(TriggerPulse {
            l2: Some(pack_vibration(&heavy_buzz, 0.95, 22)),
            r2: Some(pack_vibration(&heavy_buzz, 0.95, 22)),
            duration_ms: 240,
        }),
        "unblockable_warning" => Some(TriggerPulse {
            l2: Some(pack_vibration(&heavy_buzz, 0.85, 52)),
            r2: Some(pack_vibration(&heavy_buzz, 0.85, 52)),
            duration_ms: 260,
        }),
        "finisher" | "kill" => Some(TriggerPulse {
            l2: None,
            r2: Some(pack_vibration(&heavy_buzz, 1.0, 42)),
            duration_ms: 230,
        }),
        "player_death" => Some(TriggerPulse {
            l2: Some(pack_vibration(&heavy_buzz, 1.0, 14)),
            r2: Some(pack_vibration(&heavy_buzz, 1.0, 14)),
            duration_ms: 420,
        }),
        "landing_medium" => Some(TriggerPulse {
            l2: Some(pack_feedback(&recoil, 0.60)),
            r2: Some(pack_feedback(&recoil, 0.60)),
            duration_ms: 120,
        }),
        "landing_heavy" => Some(TriggerPulse {
            l2: Some(pack_feedback(&wall, 0.90)),
            r2: Some(pack_feedback(&wall, 0.90)),
            duration_ms: 180,
        }),
        "drink_blood" => Some(TriggerPulse {
            l2: Some(pack_vibration(&buzz, 0.75, 16)),
            r2: Some(pack_vibration(&buzz, 0.75, 16)),
            duration_ms: 320,
        }),
        "special_ability" | "claw_slide" => Some(TriggerPulse {
            l2: None,
            r2: Some(pack_vibration(&buzz, 0.80, 38)),
            duration_ms: 200,
        }),
        _ => None,
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum LightbarState {
    Rest,
    Combat,
    Focus,
    DrinkBlood,
    LowHealth,
    FlashParry,
    FlashDamage,
    Off,
}

impl LightbarState {
    pub fn from_str(s: &str) -> Option<Self> {
        match s.trim().to_ascii_lowercase().as_str() {
            "rest" | "idle" => Some(Self::Rest),
            "combat" => Some(Self::Combat),
            "focus" => Some(Self::Focus),
            "drink_blood" | "blood" => Some(Self::DrinkBlood),
            "low_health" => Some(Self::LowHealth),
            "parry" | "flash_parry" => Some(Self::FlashParry),
            "damage" | "flash_damage" => Some(Self::FlashDamage),
            "off" => Some(Self::Off),
            _ => None,
        }
    }

    pub fn rgb(self, phase_ms: u64) -> [u8; 3] {
        // Simple triangle wave 0.35..=1.0 for breathing/pulsing states
        let tri = |period_ms: u64| -> f32 {
            let half = (period_ms / 2).max(1);
            let pos = phase_ms % period_ms;
            let t = if pos < half {
                pos as f32 / half as f32
            } else {
                (period_ms - pos) as f32 / half as f32
            };
            0.35 + 0.65 * t
        };

        match self {
            Self::Rest => [28, 70, 185],          // Cool blue
            Self::Combat => [235, 95, 18],        // Warm orange
            Self::Focus => {
                let k = tri(2200);
                [(20.0 * k) as u8, (190.0 * k) as u8, (240.0 * k) as u8] // Breathing cyan
            }
            Self::DrinkBlood => {
                let k = tri(900);
                [(220.0 * k) as u8, (10.0 * k) as u8, (24.0 * k) as u8] // Pulsing crimson
            }
            Self::LowHealth => {
                let k = tri(700);
                [(240.0 * k) as u8, 0, 0] // Red pulse
            }
            Self::FlashParry => [255, 255, 255],  // Bright white flash
            Self::FlashDamage => [255, 20, 20],   // Bright red flash
            Self::Off => [0, 0, 0],
        }
    }
}

pub fn find_dualsense_hidraw() -> Option<String> {
    let entries = fs::read_dir("/sys/class/hidraw").ok()?;
    let mut candidates: Vec<String> = entries
        .filter_map(|e| e.ok())
        .filter_map(|e| e.file_name().into_string().ok())
        .collect();
    candidates.sort();

    for hidraw_name in candidates {
        let uevent_path = format!("/sys/class/hidraw/{hidraw_name}/device/uevent");
        let Ok(content) = fs::read_to_string(&uevent_path) else {
            continue;
        };
        let Some(hid_id) = content
            .lines()
            .find_map(|l| l.strip_prefix("HID_ID="))
            .map(str::trim)
        else {
            continue;
        };
        let parts: Vec<&str> = hid_id.split(':').collect();
        if parts.len() != 3 {
            continue;
        }
        let bus = parts[0].to_uppercase();
        let vid = parts[1]
            .chars()
            .rev()
            .take(4)
            .collect::<String>()
            .chars()
            .rev()
            .collect::<String>()
            .to_uppercase();
        let pid = parts[2]
            .chars()
            .rev()
            .take(4)
            .collect::<String>()
            .chars()
            .rev()
            .collect::<String>()
            .to_uppercase();
        if bus == "0003" && vid == SONY_VID && DUALSENSE_PIDS.contains(&pid.as_str()) {
            let dev_path = format!("/dev/{hidraw_name}");
            if Path::new(&dev_path).exists() {
                return Some(dev_path);
            }
        }
    }
    None
}

pub fn send_trigger_report(report: &[u8; 48]) -> Result<String, String> {
    let dev_path = find_dualsense_hidraw()
        .ok_or_else(|| "No USB Sony DualSense controller found on /dev/hidraw*".to_string())?;

    // O_WRONLY (write-only) prevents queueing unread 1000 Hz HID input packets
    let mut file = OpenOptions::new()
        .write(true)
        .open(&dev_path)
        .map_err(|e| format!("Failed to open {dev_path} (O_WRONLY): {e}"))?;

    file.write_all(report)
        .map_err(|e| format!("Failed to write HID report to {dev_path}: {e}"))?;

    Ok(format!("Sent 48-byte 0x02 trigger report to {dev_path}"))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn pack_feedback_zero_returns_off_block() {
        let block = pack_feedback(&[0.0; 10], 1.0);
        assert_eq!(block, OFF_BLOCK);
    }

    #[test]
    fn pack_feedback_and_report_header_are_valid() {
        let l2 = TriggerConfig {
            preset: TriggerPreset::Light,
            strength: 100,
        };
        let r2 = TriggerConfig {
            preset: TriggerPreset::Off,
            strength: 50,
        };
        let report = build_trigger_report(&l2, &r2);
        assert_eq!(report.len(), 48);
        assert_eq!(report[0], 0x02);
        assert_eq!(report[1], 0x0C);
        assert_eq!(&report[11..22], &OFF_BLOCK);
        assert_eq!(report[22], 0x21);
    }

    #[test]
    fn pack_vibration_clamps_frequency_and_sets_mode() {
        let powers = [0.0, 0.0, 0.5, 0.8, 0.8, 0.5, 0.0, 0.0, 0.0, 0.0];
        let low = pack_vibration(&powers, 1.0, 2);
        assert_eq!(low[0], 0x26);
        assert_eq!(low[9], 8);

        let high = pack_vibration(&powers, 1.0, 120);
        assert_eq!(high[0], 0x26);
        assert_eq!(high[9], 60);
    }

    #[test]
    fn raw_report_sets_lightbar_flag_and_rgb() {
        let report = build_raw_report(&OFF_BLOCK, &OFF_BLOCK, Some([12, 34, 56]));
        assert_eq!(report[0], 0x02);
        assert_eq!(report[1], 0x0C);
        assert_eq!(report[2], 0x04);
        assert_eq!(&report[45..48], &[12, 34, 56]);
    }
}
