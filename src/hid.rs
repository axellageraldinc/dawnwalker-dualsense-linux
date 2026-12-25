use crate::config::{TriggerConfig, TriggerPreset};
use std::fs::{self, OpenOptions};
use std::io::Write;
use std::path::Path;

const SONY_VID: &str = "054C";
const DUALSENSE_PIDS: [&str; 2] = ["0CE6", "0DF2"];

pub const OFF_BLOCK: [u8; 11] = [0x05, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0];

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

fn preset_multiplier(cfg: &TriggerConfig) -> f32 {
    let base = match cfg.preset {
        TriggerPreset::Off => 0.0,
        TriggerPreset::Light => 0.45,
        TriggerPreset::Medium => 0.75,
        TriggerPreset::Firm => 1.0,
    };
    base * (cfg.strength as f32 / 100.0)
}

/// Build a 48-byte DualSense USB Output Report 0x02.
/// Byte 1 = 0x0E: BIT(1) HAPTICS_SELECT=1, BIT(0) COMPATIBLE_VIBRATION=0 (disables legacy rumble
/// and unlocks native USB 4-channel audio-haptics), BIT(2)=R2 trigger, BIT(3)=L2 trigger.
pub fn build_trigger_report(l2: &TriggerConfig, r2: &TriggerConfig) -> [u8; 48] {
    let mut report = [0u8; 48];
    report[0] = 0x02;
    report[1] = 0x0E; // Unlock USB audio-haptics (clear legacy rumble) + update R2/L2 triggers

    let r2_mult = preset_multiplier(r2);
    let l2_mult = preset_multiplier(l2);

    let r2_block = if r2_mult <= 0.0 {
        OFF_BLOCK
    } else {
        pack_feedback(&R2_PROFILE, r2_mult)
    };
    let l2_block = if l2_mult <= 0.0 {
        OFF_BLOCK
    } else {
        pack_feedback(&L2_PROFILE, l2_mult)
    };

    report[11..22].copy_from_slice(&r2_block);
    report[22..33].copy_from_slice(&l2_block);
    report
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
        let vid = parts[1].chars().rev().take(4).collect::<String>().chars().rev().collect::<String>().to_uppercase();
        let pid = parts[2].chars().rev().take(4).collect::<String>().chars().rev().collect::<String>().to_uppercase();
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
}
