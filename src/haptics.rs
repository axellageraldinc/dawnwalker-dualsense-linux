use crate::config::{AppConfig, TriggerPreset};
use crate::hid::{self, LightbarState, OFF_BLOCK};
use std::f32::consts::TAU;
use std::fs::{self, File};
use std::io::{BufRead, BufReader, Seek, SeekFrom, Write};
use std::path::PathBuf;
use std::process::{Child, Command, Stdio};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};
use std::thread;
use std::time::{Duration, Instant, SystemTime};

pub const SAMPLE_RATE: usize = 48_000;
const CHUNK_FRAMES: usize = 480; // 10 ms at 48 kHz
const FAR_GRIP_BLEED: f32 = 0.30;
pub const DUALSENSE_SINK: &str =
    "alsa_output.usb-Sony_Interactive_Entertainment_DualSense_Wireless_Controller-00.Direct__Direct__sink";

static STOP_REQUESTED: AtomicBool = AtomicBool::new(false);

extern "C" fn handle_signal(_sig: std::os::raw::c_int) {
    STOP_REQUESTED.store(true, Ordering::SeqCst);
}

extern "C" {
    fn signal(
        sig: std::os::raw::c_int,
        handler: extern "C" fn(std::os::raw::c_int),
    ) -> usize;
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum PanDirection {
    Left,
    Right,
    Center,
}

impl PanDirection {
    pub fn from_token(s: &str) -> Option<Self> {
        match s.trim().to_ascii_uppercase().as_str() {
            "L" | "LEFT" => Some(Self::Left),
            "R" | "RIGHT" => Some(Self::Right),
            "C" | "CENTER" => Some(Self::Center),
            _ => None,
        }
    }

    pub fn gains(self) -> (f32, f32) {
        match self {
            Self::Left => (1.0, FAR_GRIP_BLEED),
            Self::Right => (FAR_GRIP_BLEED, 1.0),
            Self::Center => (1.0, 1.0),
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum HapticGroup {
    Combat,
    Movement,
    Abilities,
    Ambient,
}

impl HapticGroup {
    pub const ALL: [HapticGroup; 4] = [
        HapticGroup::Combat,
        HapticGroup::Movement,
        HapticGroup::Abilities,
        HapticGroup::Ambient,
    ];

    pub fn label(&self) -> &'static str {
        match self {
            HapticGroup::Combat => "Combat",
            HapticGroup::Movement => "Movement & Traversal",
            HapticGroup::Abilities => "Abilities & Weapons",
            HapticGroup::Ambient => "Ambient, Environment & UI",
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum HapticEvent {
    // Combat (15)
    MeleeSwing,
    WeaponArt,
    HitLanded,
    HitScenery,
    Block,
    OmniBlock,
    Parry,
    ParryCounter,
    AttackParried,
    TakeDamageLight,
    TakeDamageHeavy,
    UnblockableWarning,
    Finisher,
    Kill,
    PlayerDeath,
    // Movement & Traversal (12)
    Footstep,
    JumpTakeoff,
    LandingLight,
    LandingMedium,
    LandingHeavy,
    Dodge,
    ClimbGrab,
    ClimbStep,
    ClimbLand,
    SlopeSlide,
    ClawSlide,
    StaminaFatigue,
    // Abilities & Weapons (5)
    FocusMode,
    Shadowstep,
    DrinkBlood,
    SpecialAbility,
    WeaponDraw,
    // Ambient, Environment & UI (8)
    RainDrop,
    Thunder,
    WaterLap,
    FoliageRustle,
    CameraShake,
    ItemPickup,
    UiClick,
    NativeRumble,
}

impl HapticEvent {
    pub const ALL: [HapticEvent; 40] = [
        // Combat (15)
        HapticEvent::MeleeSwing,
        HapticEvent::WeaponArt,
        HapticEvent::HitLanded,
        HapticEvent::HitScenery,
        HapticEvent::Block,
        HapticEvent::OmniBlock,
        HapticEvent::Parry,
        HapticEvent::ParryCounter,
        HapticEvent::AttackParried,
        HapticEvent::TakeDamageLight,
        HapticEvent::TakeDamageHeavy,
        HapticEvent::UnblockableWarning,
        HapticEvent::Finisher,
        HapticEvent::Kill,
        HapticEvent::PlayerDeath,
        // Movement & Traversal (12)
        HapticEvent::Footstep,
        HapticEvent::JumpTakeoff,
        HapticEvent::LandingLight,
        HapticEvent::LandingMedium,
        HapticEvent::LandingHeavy,
        HapticEvent::Dodge,
        HapticEvent::ClimbGrab,
        HapticEvent::ClimbStep,
        HapticEvent::ClimbLand,
        HapticEvent::SlopeSlide,
        HapticEvent::ClawSlide,
        HapticEvent::StaminaFatigue,
        // Abilities & Weapons (5)
        HapticEvent::FocusMode,
        HapticEvent::Shadowstep,
        HapticEvent::DrinkBlood,
        HapticEvent::SpecialAbility,
        HapticEvent::WeaponDraw,
        // Ambient, Environment & UI (8)
        HapticEvent::RainDrop,
        HapticEvent::Thunder,
        HapticEvent::WaterLap,
        HapticEvent::FoliageRustle,
        HapticEvent::CameraShake,
        HapticEvent::ItemPickup,
        HapticEvent::UiClick,
        HapticEvent::NativeRumble,
    ];

    pub fn id(&self) -> &'static str {
        match self {
            HapticEvent::MeleeSwing => "melee_swing",
            HapticEvent::WeaponArt => "weapon_art",
            HapticEvent::HitLanded => "hit_landed",
            HapticEvent::HitScenery => "hit_scenery",
            HapticEvent::Block => "block",
            HapticEvent::OmniBlock => "omni_block",
            HapticEvent::Parry => "parry",
            HapticEvent::ParryCounter => "parry_counter",
            HapticEvent::AttackParried => "attack_parried",
            HapticEvent::TakeDamageLight => "take_damage_light",
            HapticEvent::TakeDamageHeavy => "take_damage_heavy",
            HapticEvent::UnblockableWarning => "unblockable_warning",
            HapticEvent::Finisher => "finisher",
            HapticEvent::Kill => "kill",
            HapticEvent::PlayerDeath => "player_death",
            HapticEvent::Footstep => "footstep",
            HapticEvent::JumpTakeoff => "jump_takeoff",
            HapticEvent::LandingLight => "landing_light",
            HapticEvent::LandingMedium => "landing_medium",
            HapticEvent::LandingHeavy => "landing_heavy",
            HapticEvent::Dodge => "dodge",
            HapticEvent::ClimbGrab => "climb_grab",
            HapticEvent::ClimbStep => "climb_step",
            HapticEvent::ClimbLand => "climb_land",
            HapticEvent::SlopeSlide => "slope_slide",
            HapticEvent::ClawSlide => "claw_slide",
            HapticEvent::StaminaFatigue => "stamina_fatigue",
            HapticEvent::FocusMode => "focus_mode",
            HapticEvent::Shadowstep => "shadowstep",
            HapticEvent::DrinkBlood => "drink_blood",
            HapticEvent::SpecialAbility => "special_ability",
            HapticEvent::WeaponDraw => "weapon_draw",
            HapticEvent::RainDrop => "rain_drop",
            HapticEvent::Thunder => "thunder",
            HapticEvent::WaterLap => "water_lap",
            HapticEvent::FoliageRustle => "foliage_rustle",
            HapticEvent::CameraShake => "camera_shake",
            HapticEvent::ItemPickup => "item_pickup",
            HapticEvent::UiClick => "ui_click",
            HapticEvent::NativeRumble => "native_rumble",
        }
    }

    pub fn from_id(s: &str) -> Option<Self> {
        Self::ALL.iter().copied().find(|e| e.id() == s)
    }

    pub fn group(&self) -> HapticGroup {
        match self {
            HapticEvent::MeleeSwing
            | HapticEvent::WeaponArt
            | HapticEvent::HitLanded
            | HapticEvent::HitScenery
            | HapticEvent::Block
            | HapticEvent::OmniBlock
            | HapticEvent::Parry
            | HapticEvent::ParryCounter
            | HapticEvent::AttackParried
            | HapticEvent::TakeDamageLight
            | HapticEvent::TakeDamageHeavy
            | HapticEvent::UnblockableWarning
            | HapticEvent::Finisher
            | HapticEvent::Kill
            | HapticEvent::PlayerDeath => HapticGroup::Combat,

            HapticEvent::Footstep
            | HapticEvent::JumpTakeoff
            | HapticEvent::LandingLight
            | HapticEvent::LandingMedium
            | HapticEvent::LandingHeavy
            | HapticEvent::Dodge
            | HapticEvent::ClimbGrab
            | HapticEvent::ClimbStep
            | HapticEvent::ClimbLand
            | HapticEvent::SlopeSlide
            | HapticEvent::ClawSlide
            | HapticEvent::StaminaFatigue => HapticGroup::Movement,

            HapticEvent::FocusMode
            | HapticEvent::Shadowstep
            | HapticEvent::DrinkBlood
            | HapticEvent::SpecialAbility
            | HapticEvent::WeaponDraw => HapticGroup::Abilities,

            HapticEvent::RainDrop
            | HapticEvent::Thunder
            | HapticEvent::WaterLap
            | HapticEvent::FoliageRustle
            | HapticEvent::CameraShake
            | HapticEvent::ItemPickup
            | HapticEvent::UiClick
            | HapticEvent::NativeRumble => HapticGroup::Ambient,
        }
    }

    pub fn label(&self) -> &'static str {
        match self {
            HapticEvent::MeleeSwing => "Melee Swing",
            HapticEvent::WeaponArt => "Weapon Art",
            HapticEvent::HitLanded => "Hit Landed",
            HapticEvent::HitScenery => "Hit Scenery",
            HapticEvent::Block => "Block",
            HapticEvent::OmniBlock => "Omni Block",
            HapticEvent::Parry => "Parry / Deflect",
            HapticEvent::ParryCounter => "Parry Counter",
            HapticEvent::AttackParried => "Attack Parried",
            HapticEvent::TakeDamageLight => "Take Damage (Light)",
            HapticEvent::TakeDamageHeavy => "Take Damage (Heavy)",
            HapticEvent::UnblockableWarning => "Unblockable Warning",
            HapticEvent::Finisher => "Finisher",
            HapticEvent::Kill => "Kill",
            HapticEvent::PlayerDeath => "Player Death",
            HapticEvent::Footstep => "Footsteps (Surfaces)",
            HapticEvent::JumpTakeoff => "Jump Takeoff",
            HapticEvent::LandingLight => "Landing (Light)",
            HapticEvent::LandingMedium => "Landing (Medium)",
            HapticEvent::LandingHeavy => "Landing (Heavy)",
            HapticEvent::Dodge => "Dodge / Evade",
            HapticEvent::ClimbGrab => "Climb Grab",
            HapticEvent::ClimbStep => "Climb Step",
            HapticEvent::ClimbLand => "Climb Land",
            HapticEvent::SlopeSlide => "Slope Slide",
            HapticEvent::ClawSlide => "Claw Slide",
            HapticEvent::StaminaFatigue => "Stamina Fatigue",
            HapticEvent::FocusMode => "Focus Mode",
            HapticEvent::Shadowstep => "Shadowstep",
            HapticEvent::DrinkBlood => "Drink Blood",
            HapticEvent::SpecialAbility => "Special Ability",
            HapticEvent::WeaponDraw => "Weapon Draw / Sheathe",
            HapticEvent::RainDrop => "Rain Drop",
            HapticEvent::Thunder => "Thunder",
            HapticEvent::WaterLap => "Water Lap",
            HapticEvent::FoliageRustle => "Foliage Rustle",
            HapticEvent::CameraShake => "Camera Shake",
            HapticEvent::ItemPickup => "Item Pickup",
            HapticEvent::UiClick => "UI Click",
            HapticEvent::NativeRumble => "Native Rumble",
        }
    }

    pub fn default_strength(&self) -> u8 {
        match self {
            HapticEvent::Parry
            | HapticEvent::ParryCounter
            | HapticEvent::Finisher
            | HapticEvent::TakeDamageHeavy
            | HapticEvent::PlayerDeath
            | HapticEvent::LandingHeavy => 100,
            HapticEvent::HitLanded
            | HapticEvent::WeaponArt
            | HapticEvent::UnblockableWarning
            | HapticEvent::Kill
            | HapticEvent::Shadowstep
            | HapticEvent::Thunder => 90,
            HapticEvent::MeleeSwing
            | HapticEvent::Block
            | HapticEvent::OmniBlock
            | HapticEvent::AttackParried
            | HapticEvent::TakeDamageLight
            | HapticEvent::Dodge
            | HapticEvent::DrinkBlood
            | HapticEvent::SpecialAbility
            | HapticEvent::ClawSlide => 80,
            HapticEvent::HitScenery
            | HapticEvent::LandingMedium
            | HapticEvent::ClimbGrab
            | HapticEvent::ClimbLand
            | HapticEvent::FocusMode
            | HapticEvent::WeaponDraw
            | HapticEvent::CameraShake => 70,
            HapticEvent::Footstep
            | HapticEvent::JumpTakeoff
            | HapticEvent::LandingLight
            | HapticEvent::ClimbStep
            | HapticEvent::SlopeSlide
            | HapticEvent::StaminaFatigue
            | HapticEvent::ItemPickup => 55,
            HapticEvent::RainDrop
            | HapticEvent::WaterLap
            | HapticEvent::FoliageRustle
            | HapticEvent::UiClick
            | HapticEvent::NativeRumble => 45,
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum LightbarColor {
    Dynamic,
    Blue,
    Red,
    Purple,
    Green,
    Gold,
    Cyan,
    White,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum LightbarAnimation {
    Solid,
    Breathing,
    FastPulse,
    Rainbow,
}

#[derive(Debug, Clone, PartialEq)]
pub enum DaemonCommand {
    Haptic {
        event: HapticEvent,
        surface: Option<String>,
        pan: PanDirection,
        scale: f32,
    },
    Lightbar(LightbarState),
    MenuOpen,
    MenuClose,
    FocusEnter,
    FocusExit,
    CombatEnter,
    CombatExit,
    LowHealthEnter,
    LowHealthExit,
    CfgHapticsEnabled(bool),
    CfgHapticsGain(f32),
    CfgTriggersEnabled(bool),
    CfgTriggersGain(f32),
    CfgDynamicPulses(bool),
    CfgAutoOffInMenus(bool),
    CfgL2Preset(TriggerPreset),
    CfgL2Strength(u8),
    CfgR2Preset(TriggerPreset),
    CfgR2Strength(u8),
    CfgDirectionalPanning(bool),
    CfgGroupEnabled(usize, bool),
    CfgGroupGain(usize, f32),
    CfgLightbarEnabled(bool),
    CfgLightbarMode(Option<LightbarState>),
    CfgLightbarColor(LightbarColor),
    CfgLightbarAnimation(LightbarAnimation),
    CfgLightbarBrightness(u8),
}

fn parse_trigger_preset(v: &str) -> Option<TriggerPreset> {
    match v.trim().parse::<u8>().ok()? {
        0 => Some(TriggerPreset::Off),
        1 => Some(TriggerPreset::Light),
        2 => Some(TriggerPreset::Medium),
        3 => Some(TriggerPreset::Firm),
        _ => None,
    }
}

fn parse_lightbar_mode(v: &str) -> Option<Option<LightbarState>> {
    match v.trim().parse::<u8>().ok()? {
        0 => Some(None),
        1 => Some(Some(LightbarState::Rest)),
        2 => Some(Some(LightbarState::Combat)),
        3 => Some(Some(LightbarState::Focus)),
        4 => Some(Some(LightbarState::LowHealth)),
        _ => None,
    }
}

fn parse_lightbar_color(v: &str) -> Option<LightbarColor> {
    match v.trim().parse::<u8>().ok()? {
        0 => Some(LightbarColor::Dynamic),
        1 => Some(LightbarColor::Blue),
        2 => Some(LightbarColor::Red),
        3 => Some(LightbarColor::Purple),
        4 => Some(LightbarColor::Green),
        5 => Some(LightbarColor::Gold),
        6 => Some(LightbarColor::Cyan),
        7 => Some(LightbarColor::White),
        _ => None,
    }
}

fn parse_lightbar_anim(v: &str) -> Option<LightbarAnimation> {
    match v.trim().parse::<u8>().ok()? {
        0 => Some(LightbarAnimation::Solid),
        1 => Some(LightbarAnimation::Breathing),
        2 => Some(LightbarAnimation::FastPulse),
        3 => Some(LightbarAnimation::Rainbow),
        _ => None,
    }
}

fn parse_bool_flag(v: &str) -> Option<bool> {
    match v.trim() {
        "1" | "true" | "on" | "yes" => Some(true),
        "0" | "false" | "off" | "no" => Some(false),
        _ => None,
    }
}

pub fn parse_event_line(line: &str) -> Option<DaemonCommand> {
    let trimmed = line.trim();
    if trimmed.is_empty() || trimmed.starts_with('#') {
        return None;
    }

    if let Some((key, val)) = trimmed.split_once('=') {
        match key.trim() {
            "cfg_haptics_enabled" => return parse_bool_flag(val).map(DaemonCommand::CfgHapticsEnabled),
            "cfg_haptics_gain" => {
                return val
                    .trim()
                    .parse::<f32>()
                    .ok()
                    .filter(|v| v.is_finite())
                    .map(|v| DaemonCommand::CfgHapticsGain(v.clamp(0.0, 1.5)));
            }
            "cfg_triggers_enabled" => {
                return parse_bool_flag(val).map(DaemonCommand::CfgTriggersEnabled);
            }
            "cfg_triggers_gain" => {
                return val
                    .trim()
                    .parse::<f32>()
                    .ok()
                    .filter(|v| v.is_finite())
                    .map(|v| DaemonCommand::CfgTriggersGain(v.clamp(0.0, 1.0)));
            }
            "cfg_dynamic_pulses" => {
                return parse_bool_flag(val).map(DaemonCommand::CfgDynamicPulses);
            }
            "cfg_auto_off_menus" => {
                return parse_bool_flag(val).map(DaemonCommand::CfgAutoOffInMenus);
            }
            "cfg_l2_preset" => return parse_trigger_preset(val).map(DaemonCommand::CfgL2Preset),
            "cfg_l2_strength" => {
                return val
                    .trim()
                    .parse::<u8>()
                    .ok()
                    .map(|v| DaemonCommand::CfgL2Strength(v.min(100)));
            }
            "cfg_r2_preset" => return parse_trigger_preset(val).map(DaemonCommand::CfgR2Preset),
            "cfg_r2_strength" => {
                return val
                    .trim()
                    .parse::<u8>()
                    .ok()
                    .map(|v| DaemonCommand::CfgR2Strength(v.min(100)));
            }
            "cfg_directional_panning" => {
                return parse_bool_flag(val).map(DaemonCommand::CfgDirectionalPanning);
            }
            "cfg_group_combat_enabled" => {
                return parse_bool_flag(val).map(|b| DaemonCommand::CfgGroupEnabled(0, b));
            }
            "cfg_group_movement_enabled" => {
                return parse_bool_flag(val).map(|b| DaemonCommand::CfgGroupEnabled(1, b));
            }
            "cfg_group_abilities_enabled" => {
                return parse_bool_flag(val).map(|b| DaemonCommand::CfgGroupEnabled(2, b));
            }
            "cfg_group_ambient_enabled" => {
                return parse_bool_flag(val).map(|b| DaemonCommand::CfgGroupEnabled(3, b));
            }
            "cfg_group_combat_gain"
            | "cfg_group_movement_gain"
            | "cfg_group_abilities_gain"
            | "cfg_group_ambient_gain" => {
                let idx = match key.trim() {
                    "cfg_group_combat_gain" => 0,
                    "cfg_group_movement_gain" => 1,
                    "cfg_group_abilities_gain" => 2,
                    _ => 3,
                };
                return val
                    .trim()
                    .parse::<f32>()
                    .ok()
                    .filter(|v| v.is_finite())
                    .map(|v| DaemonCommand::CfgGroupGain(idx, v.clamp(0.0, 1.5)));
            }
            "cfg_lightbar_enabled" => {
                return parse_bool_flag(val).map(DaemonCommand::CfgLightbarEnabled);
            }
            "cfg_lightbar_mode" => {
                return parse_lightbar_mode(val).map(DaemonCommand::CfgLightbarMode);
            }
            "cfg_lightbar_color" => {
                return parse_lightbar_color(val).map(DaemonCommand::CfgLightbarColor);
            }
            "cfg_lightbar_anim" => {
                return parse_lightbar_anim(val).map(DaemonCommand::CfgLightbarAnimation);
            }
            "cfg_lightbar_brightness" => {
                return val
                    .trim()
                    .parse::<u8>()
                    .ok()
                    .map(|v| DaemonCommand::CfgLightbarBrightness(v.min(100)));
            }
            _ => {}
        }
    }

    let mut parts = trimmed.split_whitespace();
    let cmd = parts.next()?;

    match cmd {
        "menu_open" => return Some(DaemonCommand::MenuOpen),
        "menu_close" => return Some(DaemonCommand::MenuClose),
        "focus_enter" => return Some(DaemonCommand::FocusEnter),
        "focus_exit" => return Some(DaemonCommand::FocusExit),
        "combat_enter" => return Some(DaemonCommand::CombatEnter),
        "combat_exit" => return Some(DaemonCommand::CombatExit),
        "low_health_enter" => return Some(DaemonCommand::LowHealthEnter),
        "low_health_exit" => return Some(DaemonCommand::LowHealthExit),
        "lightbar" => {
            let state = parts.next().and_then(LightbarState::from_str)?;
            return Some(DaemonCommand::Lightbar(state));
        }
        _ => {}
    }

    let (event, surface) = if let Some(surf) = cmd.strip_prefix("footstep_") {
        (HapticEvent::Footstep, Some(surf.to_string()))
    } else if cmd == "unblockable" {
        (HapticEvent::UnblockableWarning, None)
    } else {
        (HapticEvent::from_id(cmd)?, None)
    };

    let mut pan = PanDirection::Center;
    let mut scale = 1.0f32;

    for tok in parts {
        if let Some(p) = PanDirection::from_token(tok) {
            pan = p;
        } else if let Ok(v) = tok.parse::<f32>() {
            scale = v.clamp(0.05, 2.0);
        }
    }

    Some(DaemonCommand::Haptic {
        event,
        surface,
        pan,
        scale,
    })
}

// ============================================================================
// Parametric Directional Stereo Synthesizer (48 kHz, 4ch s16le, FL=0, FR=0)
// ============================================================================

fn n_samples(ms: f32) -> usize {
    ((ms / 1000.0) * SAMPLE_RATE as f32).round().max(1.0) as usize
}

fn synth_sine(freq: f32, ms: f32, amp: f32) -> Vec<f32> {
    let n = n_samples(ms);
    (0..n)
        .map(|i| {
            let t = i as f32 / SAMPLE_RATE as f32;
            let env = (1.0 - i as f32 / n as f32).powf(0.5);
            (TAU * freq * t).sin() * env * amp
        })
        .collect()
}

fn synth_sweep(f0: f32, f1: f32, ms: f32, amp: f32) -> Vec<f32> {
    let n = n_samples(ms);
    let mut phase = 0.0f32;
    (0..n)
        .map(|i| {
            let frac = i as f32 / n as f32;
            let freq = f0 + (f1 - f0) * frac;
            phase += TAU * freq / SAMPLE_RATE as f32;
            let env = (1.0 - frac).powf(0.75);
            phase.sin() * env * amp
        })
        .collect()
}

fn synth_impact(freq: f32, ms: f32, amp: f32) -> Vec<f32> {
    let n = n_samples(ms);
    (0..n)
        .map(|i| {
            let t = i as f32 / SAMPLE_RATE as f32;
            let frac = i as f32 / n as f32;
            let env = (-frac * 7.0).exp();
            let body = (TAU * freq * t).sin();
            let sub = (TAU * (freq * 0.5) * t).sin() * 0.5;
            (body + sub) * env * amp
        })
        .collect()
}

fn synth_decay(freq: f32, ms: f32, amp: f32) -> Vec<f32> {
    let n = n_samples(ms);
    (0..n)
        .map(|i| {
            let t = i as f32 / SAMPLE_RATE as f32;
            let frac = i as f32 / n as f32;
            let env = (-frac * 5.0).exp();
            (TAU * freq * t).sin() * env * amp
        })
        .collect()
}

fn synth_band_noise(lo_hz: f32, hi_hz: f32, ms: f32, amp: f32) -> Vec<f32> {
    let n = n_samples(ms);
    let mut state: u32 = 0x1234_5678;
    let mut out = Vec::with_capacity(n);
    let mid = (lo_hz + hi_hz) * 0.5;
    let mut lp = 0.0f32;
    let alpha = (TAU * hi_hz / SAMPLE_RATE as f32).clamp(0.01, 0.95);

    for i in 0..n {
        state = state.wrapping_mul(1664525).wrapping_add(1013904223);
        let white = ((state >> 16) as f32 / 32768.0) - 1.0;
        lp += alpha * (white - lp);
        let t = i as f32 / SAMPLE_RATE as f32;
        let carrier = (TAU * mid * t).sin();
        let frac = i as f32 / n as f32;
        let env = (1.0 - frac).powf(0.8);
        out.push((lp * 0.65 + carrier * 0.35) * env * amp);
    }
    out
}

fn synth_double_beat(freq: f32, ms: f32, gap_ms: f32, amp: f32) -> Vec<f32> {
    let mut out = synth_impact(freq, ms, amp);
    out.resize(out.len() + n_samples(gap_ms), 0.0);
    out.extend(synth_impact(freq * 1.15, ms, amp * 0.95));
    out
}

/// Synthesize mono haptic waveform for an event (and optional surface for footsteps).
pub fn synthesize_mono(event: HapticEvent, surface: Option<&str>) -> Vec<f32> {
    match event {
        // Combat
        HapticEvent::MeleeSwing => synth_sweep(130.0, 65.0, 75.0, 0.72),
        HapticEvent::WeaponArt => synth_sweep(180.0, 70.0, 180.0, 0.88),
        HapticEvent::HitLanded => synth_impact(110.0, 85.0, 0.92),
        HapticEvent::HitScenery => synth_impact(150.0, 55.0, 0.65),
        HapticEvent::Block => synth_impact(85.0, 95.0, 0.80),
        HapticEvent::OmniBlock => synth_double_beat(95.0, 60.0, 30.0, 0.88),
        HapticEvent::Parry => synth_double_beat(190.0, 45.0, 25.0, 0.96),
        HapticEvent::ParryCounter => synth_sweep(210.0, 95.0, 130.0, 0.95),
        HapticEvent::AttackParried => synth_decay(140.0, 150.0, 0.88),
        HapticEvent::TakeDamageLight => synth_impact(75.0, 110.0, 0.78),
        HapticEvent::TakeDamageHeavy => synth_impact(55.0, 190.0, 0.98),
        HapticEvent::UnblockableWarning => synth_double_beat(165.0, 75.0, 55.0, 0.92),
        HapticEvent::Finisher => synth_sweep(160.0, 48.0, 210.0, 0.98),
        HapticEvent::Kill => synth_impact(90.0, 140.0, 0.90),
        HapticEvent::PlayerDeath => synth_sweep(95.0, 32.0, 360.0, 1.0),

        // Movement & Traversal
        HapticEvent::Footstep => match surface.unwrap_or("default") {
            "grass" | "forest" => synth_band_noise(45.0, 95.0, 45.0, 0.42),
            "dirt" | "mud" => synth_impact(68.0, 50.0, 0.48),
            "rocks" => synth_impact(125.0, 42.0, 0.58),
            "wood" => synth_impact(105.0, 48.0, 0.55),
            "water" => synth_band_noise(70.0, 160.0, 70.0, 0.50),
            _ => synth_impact(80.0, 45.0, 0.48),
        },
        HapticEvent::JumpTakeoff => synth_sweep(75.0, 135.0, 75.0, 0.62),
        HapticEvent::LandingLight => synth_impact(80.0, 60.0, 0.55),
        HapticEvent::LandingMedium => synth_impact(65.0, 95.0, 0.76),
        HapticEvent::LandingHeavy => synth_impact(48.0, 150.0, 0.96),
        HapticEvent::Dodge => synth_sweep(115.0, 60.0, 95.0, 0.75),
        HapticEvent::ClimbGrab => synth_impact(120.0, 50.0, 0.65),
        HapticEvent::ClimbStep => synth_impact(95.0, 45.0, 0.55),
        HapticEvent::ClimbLand => synth_impact(70.0, 85.0, 0.74),
        HapticEvent::SlopeSlide => synth_band_noise(55.0, 120.0, 140.0, 0.58),
        HapticEvent::ClawSlide => synth_sweep(145.0, 85.0, 160.0, 0.78),
        HapticEvent::StaminaFatigue => synth_double_beat(58.0, 65.0, 90.0, 0.55),

        // Abilities & Weapons
        HapticEvent::FocusMode => synth_sine(95.0, 180.0, 0.62),
        HapticEvent::Shadowstep => synth_sweep(170.0, 65.0, 150.0, 0.88),
        HapticEvent::DrinkBlood => synth_double_beat(62.0, 85.0, 110.0, 0.80),
        HapticEvent::SpecialAbility => synth_sweep(150.0, 90.0, 170.0, 0.85),
        HapticEvent::WeaponDraw => synth_sweep(160.0, 220.0, 85.0, 0.68),

        // Ambient, Environment & UI
        HapticEvent::RainDrop => synth_impact(180.0, 25.0, 0.30),
        HapticEvent::Thunder => synth_sweep(75.0, 35.0, 320.0, 0.92),
        HapticEvent::WaterLap => synth_band_noise(50.0, 110.0, 120.0, 0.42),
        HapticEvent::FoliageRustle => synth_band_noise(85.0, 175.0, 75.0, 0.35),
        HapticEvent::CameraShake => synth_impact(60.0, 110.0, 0.72),
        HapticEvent::ItemPickup => synth_double_beat(175.0, 35.0, 30.0, 0.58),
        HapticEvent::UiClick => synth_impact(200.0, 22.0, 0.45),
        HapticEvent::NativeRumble => synth_decay(85.0, 90.0, 0.55),
    }
}

/// Convert mono waveform to 4-channel interleaved s16le (FL=0, FR=0, RL=left, RR=right).
pub fn encode_4ch_s16le(mono: &[f32], pan: PanDirection, gain: f32) -> Vec<i16> {
    let (lg, rg) = pan.gains();
    let mut out = Vec::with_capacity(mono.len() * 4);
    for &s in mono {
        let l = (s * gain * lg).clamp(-1.0, 1.0);
        let r = (s * gain * rg).clamp(-1.0, 1.0);
        out.push(0); // FL
        out.push(0); // FR
        out.push((l * i16::MAX as f32) as i16); // RL
        out.push((r * i16::MAX as f32) as i16); // RR
    }
    out
}

pub fn runtime_dir() -> PathBuf {
    let base = std::env::var("XDG_RUNTIME_DIR").unwrap_or_else(|_| "/tmp".to_string());
    PathBuf::from(base).join("tbod-ds-configurer")
}

pub fn events_log_path_for(game_dir: Option<&str>) -> PathBuf {
    if let Some(dir) = game_dir {
        if !dir.trim().is_empty() {
            return PathBuf::from(dir)
                .join("Dawnwalker")
                .join("Binaries")
                .join("Win64")
                .join("ue4ss")
                .join("Mods")
                .join("TbodDsConfigurer")
                .join("events.log");
        }
    }
    runtime_dir().join("events.log")
}

pub fn tp_commands_log_path_for(game_dir: Option<&str>) -> PathBuf {
    if let Some(dir) = game_dir {
        if !dir.trim().is_empty() {
            return PathBuf::from(dir)
                .join("Dawnwalker")
                .join("Binaries")
                .join("Win64")
                .join("ue4ss")
                .join("Mods")
                .join("TbodDsConfigurer")
                .join("tp_commands.log");
        }
    }
    runtime_dir().join("tp_commands.log")
}

#[allow(dead_code)]
pub fn events_log_path() -> PathBuf {
    let cfg = AppConfig::load_from_disk();
    events_log_path_for(cfg.game_dir.as_deref())
}

pub fn daemon_pid_path() -> PathBuf {
    runtime_dir().join("haptics-daemon.pid")
}

/// Ensure PipeWire DualSense Direct sink is unmuted and at 100% volume.
pub fn ensure_dualsense_audio_ready() {
    let _ = Command::new("amixer")
        .args(["-c", "Controller", "sset", "PCM", "100%", "unmute"])
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .status();

    let _ = Command::new("pactl")
        .args(["set-sink-volume", DUALSENSE_SINK, "100%"])
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .status();
}

fn spawn_pw_cat() -> Result<Child, String> {
    let target_arg = format!("--target={DUALSENSE_SINK}");
    let props = format!(
        "{{ target.object=\"{}\" node.dont-reconnect=true stream.dont-remix=true media.name=\"tbod-dualsense-haptics\" }}",
        DUALSENSE_SINK
    );
    Command::new("pw-cat")
        .args([
            "-p",
            "--raw",
            &target_arg,
            "-P",
            &props,
            "--format=s16",
            "--rate=48000",
            "--channels=4",
            "--channel-map=FL,FR,RL,RR",
            "--latency=10ms",
            "-",
        ])
        .stdin(Stdio::piped())
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .spawn()
        .map_err(|e| format!("Failed to spawn pw-cat: {e}"))
}

/// Play a single haptic test event directly through pw-cat (used by GUI Test buttons).
pub fn play_test_event(
    event: HapticEvent,
    strength_pct: u8,
    master_pct: u8,
    pan: PanDirection,
) -> Result<(), String> {
    ensure_dualsense_audio_ready();
    let mono = synthesize_mono(event, None);
    let gain = (strength_pct as f32 / 100.0) * (master_pct as f32 / 100.0);
    let pcm = encode_4ch_s16le(&mono, pan, gain);

    let mut child = spawn_pw_cat()?;
    if let Some(mut stdin) = child.stdin.take() {
        let bytes: &[u8] =
            unsafe { std::slice::from_raw_parts(pcm.as_ptr() as *const u8, pcm.len() * 2) };
        let _ = stdin.write_all(bytes);
    }
    let _ = child.wait();
    Ok(())
}

struct ActiveVoice {
    samples: Vec<i16>, // 4ch interleaved
    pos: usize,
}

fn hsv_to_rgb(h_deg: f32, s: f32, v: f32) -> [u8; 3] {
    let h = ((h_deg % 360.0) + 360.0) % 360.0;
    let c = v * s;
    let x = c * (1.0 - (((h / 60.0) % 2.0) - 1.0).abs());
    let m = v - c;
    let (r1, g1, b1) = if h < 60.0 {
        (c, x, 0.0)
    } else if h < 120.0 {
        (x, c, 0.0)
    } else if h < 180.0 {
        (0.0, c, x)
    } else if h < 240.0 {
        (0.0, x, c)
    } else if h < 300.0 {
        (x, 0.0, c)
    } else {
        (c, 0.0, x)
    };
    [
        ((r1 + m) * 255.0).round().clamp(0.0, 255.0) as u8,
        ((g1 + m) * 255.0).round().clamp(0.0, 255.0) as u8,
        ((b1 + m) * 255.0).round().clamp(0.0, 255.0) as u8,
    ]
}

fn compute_lightbar_rgb(
    lightbar: LightbarState,
    lightbar_enabled: bool,
    lightbar_color: LightbarColor,
    lightbar_anim: LightbarAnimation,
    lightbar_brightness: u8,
    is_flash: bool,
    phase_ms: u64,
) -> [u8; 3] {
    if !lightbar_enabled {
        return [0, 0, 0];
    }
    let scale = (lightbar_brightness.min(100) as f32) / 100.0;

    if is_flash {
        let raw = lightbar.rgb(phase_ms);
        return [
            ((raw[0] as f32) * scale).round() as u8,
            ((raw[1] as f32) * scale).round() as u8,
            ((raw[2] as f32) * scale).round() as u8,
        ];
    }

    let t = (phase_ms as f32) / 1000.0;

    if lightbar_anim == LightbarAnimation::Rainbow {
        let hue = (t * 90.0) % 360.0; // 4-second full spectrum cycle
        let rgb = hsv_to_rgb(hue, 1.0, 1.0);
        return [
            ((rgb[0] as f32) * scale).round() as u8,
            ((rgb[1] as f32) * scale).round() as u8,
            ((rgb[2] as f32) * scale).round() as u8,
        ];
    }

    let base = match lightbar_color {
        LightbarColor::Dynamic => {
            if lightbar == LightbarState::LowHealth {
                [255, 16, 16]
            } else {
                lightbar.rgb(phase_ms)
            }
        }
        LightbarColor::Blue => [28, 90, 255],
        LightbarColor::Red => [255, 20, 20],
        LightbarColor::Purple => [160, 40, 255],
        LightbarColor::Green => [25, 220, 75],
        LightbarColor::Gold => [255, 180, 20],
        LightbarColor::Cyan => [20, 215, 245],
        LightbarColor::White => [245, 245, 255],
    };

    let anim_mul = match lightbar_anim {
        LightbarAnimation::Solid => {
            if lightbar_color == LightbarColor::Dynamic && lightbar == LightbarState::LowHealth {
                let wave = 0.5 + 0.5 * (2.0 * std::f32::consts::PI * 1.2 * t).sin();
                0.20 + 0.80 * wave
            } else {
                1.0
            }
        }
        LightbarAnimation::Breathing => {
            let wave = 0.5 + 0.5 * (2.0 * std::f32::consts::PI * 0.6 * t).sin();
            0.20 + 0.80 * wave
        }
        LightbarAnimation::FastPulse => {
            let wave = 0.5 + 0.5 * (2.0 * std::f32::consts::PI * 1.8 * t).sin();
            0.15 + 0.85 * wave
        }
        LightbarAnimation::Rainbow => 1.0,
    };

    [
        ((base[0] as f32) * anim_mul * scale).round().clamp(0.0, 255.0) as u8,
        ((base[1] as f32) * anim_mul * scale).round().clamp(0.0, 255.0) as u8,
        ((base[2] as f32) * anim_mul * scale).round().clamp(0.0, 255.0) as u8,
    ]
}

fn effective_trigger_blocks(
    cfg: &AppConfig,
    in_menu: bool,
    triggers_gain: f32,
    pulse_l2: Option<[u8; 11]>,
    pulse_r2: Option<[u8; 11]>,
) -> ([u8; 11], [u8; 11]) {
    if !cfg.haptics.triggers_enabled || (in_menu && cfg.haptics.auto_off_in_menus) {
        return (OFF_BLOCK, OFF_BLOCK);
    }
    let g = triggers_gain.clamp(0.0, 1.0);
    let mut l2 = cfg.l2_trigger;
    let mut r2 = cfg.r2_trigger;
    l2.strength = ((l2.strength as f32) * g).round().clamp(0.0, 100.0) as u8;
    r2.strength = ((r2.strength as f32) * g).round().clamp(0.0, 100.0) as u8;
    let (base_l2, base_r2) = hid::base_trigger_blocks(&l2, &r2);
    (pulse_l2.unwrap_or(base_l2), pulse_r2.unwrap_or(base_r2))
}

fn send_hid_state(
    cfg: &AppConfig,
    in_menu: bool,
    triggers_gain: f32,
    pulse_l2: Option<[u8; 11]>,
    pulse_r2: Option<[u8; 11]>,
    lightbar: LightbarState,
    lightbar_color: LightbarColor,
    lightbar_anim: LightbarAnimation,
    lightbar_brightness: u8,
    is_flash: bool,
    phase_ms: u64,
) {
    let (l2_block, r2_block) =
        effective_trigger_blocks(cfg, in_menu, triggers_gain, pulse_l2, pulse_r2);
    let rgb = Some(compute_lightbar_rgb(
        lightbar,
        cfg.haptics.lightbar_enabled,
        lightbar_color,
        lightbar_anim,
        lightbar_brightness,
        is_flash,
        phase_ms,
    ));

    let report = hid::build_raw_report(&l2_block, &r2_block, rgb);
    let _ = hid::send_trigger_report(&report);
}

pub fn run_daemon() -> Result<(), String> {
    unsafe {
        signal(15, handle_signal); // SIGTERM
        signal(2, handle_signal); // SIGINT
    }

    let rdir = runtime_dir();
    fs::create_dir_all(&rdir).map_err(|e| format!("Failed to create runtime dir: {e}"))?;
    let _ = fs::write(daemon_pid_path(), format!("{}\n", std::process::id()));

    let mut cfg = AppConfig::load_from_disk();
    let cfg_path = AppConfig::user_config_path();
    let mut last_cfg_mtime: Option<SystemTime> =
        fs::metadata(&cfg_path).and_then(|m| m.modified()).ok();

    let log_path = events_log_path_for(cfg.game_dir.as_deref());
    if let Some(parent) = log_path.parent() {
        let _ = fs::create_dir_all(parent);
    }
    if !log_path.exists() {
        let _ = File::create(&log_path);
    }
    let tp_log_path = tp_commands_log_path_for(cfg.game_dir.as_deref());
    let tp_stop = Arc::new(AtomicBool::new(false));
    let tp_handle = crate::touchpad::spawn_touchpad_reader(tp_log_path.clone(), Arc::clone(&tp_stop));

    println!(
        "[tbod-ds-daemon] started: events_log={}, tp_commands_log={}",
        log_path.display(),
        tp_log_path.display()
    );
    let _ = std::io::stdout().flush();

    ensure_dualsense_audio_ready();

    let voices: Arc<Mutex<Vec<ActiveVoice>>> = Arc::new(Mutex::new(Vec::new()));
    let voices_audio = Arc::clone(&voices);

    // Audio feeder thread
    let audio_handle = thread::spawn(move || {
        let mut child = spawn_pw_cat().ok();
        let silence = vec![0u8; CHUNK_FRAMES * 4 * 2];
        let mut mix_buf = vec![0i32; CHUNK_FRAMES * 4];
        let mut out_buf = vec![0i16; CHUNK_FRAMES * 4];

        while !STOP_REQUESTED.load(Ordering::Relaxed) {
            mix_buf.fill(0);
            {
                let mut guard = voices_audio.lock().unwrap();
                guard.retain_mut(|v| {
                    let rem = v.samples.len().saturating_sub(v.pos);
                    let take = rem.min(CHUNK_FRAMES * 4);
                    for i in 0..take {
                        mix_buf[i] += v.samples[v.pos + i] as i32;
                    }
                    v.pos += take;
                    v.pos < v.samples.len()
                });
            }

            let has_audio = mix_buf.iter().any(|&x| x != 0);
            if let Some(ref mut ch) = child {
                if let Some(ref mut stdin) = ch.stdin {
                    let write_res = if has_audio {
                        for (i, &s) in mix_buf.iter().enumerate() {
                            out_buf[i] = s.clamp(i16::MIN as i32, i16::MAX as i32) as i16;
                        }
                        let bytes: &[u8] = unsafe {
                            std::slice::from_raw_parts(
                                out_buf.as_ptr() as *const u8,
                                out_buf.len() * 2,
                            )
                        };
                        stdin.write_all(bytes)
                    } else {
                        stdin.write_all(&silence)
                    };
                    if write_res.is_err() {
                        let _ = ch.kill();
                        let _ = ch.wait();
                        child = spawn_pw_cat().ok();
                    }
                }
            } else {
                thread::sleep(Duration::from_millis(10));
                child = spawn_pw_cat().ok();
            }
        }

        if let Some(mut ch) = child {
            let _ = ch.kill();
            let _ = ch.wait();
        }
    });

    // Tail events.log starting at EOF
    let mut file = File::open(&log_path).map_err(|e| format!("Failed to open events.log: {e}"))?;
    let mut offset = file.seek(SeekFrom::End(0)).unwrap_or(0);
    let mut reader = BufReader::new(file);

    let start_time = Instant::now();
    // Game always boots into Main Menu first; triggers stay Off until gameplay starts.
    let mut in_menu = true;
    let mut in_focus = false;
    let mut in_combat = false;
    let mut low_health = false;
    let mut triggers_gain: f32 = 1.0;
    let mut group_enabled: [bool; 4] = [true; 4];
    let mut group_gain: [f32; 4] = [1.0; 4];
    let mut lightbar_override: Option<LightbarState> = None;
    let mut lightbar_color = LightbarColor::Dynamic;
    let mut lightbar_anim = LightbarAnimation::Solid;
    let mut lightbar_brightness: u8 = 100;
    let mut flash_state: Option<(LightbarState, Instant)> = None;
    let mut active_pulse: Option<(Option<[u8; 11]>, Option<[u8; 11]>, Instant)> = None;
    let mut last_hid_refresh = Instant::now() - Duration::from_secs(10);

    while !STOP_REQUESTED.load(Ordering::Relaxed) {
        // Reload config.json live on mtime change
        if let Ok(meta) = fs::metadata(&cfg_path) {
            if let Ok(mtime) = meta.modified() {
                if last_cfg_mtime != Some(mtime) {
                    cfg = AppConfig::load_from_disk();
                    last_cfg_mtime = Some(mtime);
                    last_hid_refresh = Instant::now() - Duration::from_secs(10);
                }
            }
        }

        // Handle log rotation / truncation
        if let Ok(meta) = fs::metadata(&log_path) {
            if meta.len() < offset {
                if let Ok(f) = File::open(&log_path) {
                    reader = BufReader::new(f);
                    offset = 0;
                }
            }
        }

        let mut hid_dirty = false;
        let mut line = String::new();
        while let Ok(n) = reader.read_line(&mut line) {
            if n == 0 {
                break;
            }
            offset += n as u64;
            if let Some(cmd) = parse_event_line(&line) {
                match cmd {
                    DaemonCommand::MenuOpen => {
                        in_menu = true;
                        hid_dirty = true;
                    }
                    DaemonCommand::MenuClose => {
                        in_menu = false;
                        hid_dirty = true;
                    }
                    DaemonCommand::FocusEnter => {
                        in_focus = true;
                        hid_dirty = true;
                    }
                    DaemonCommand::FocusExit => {
                        in_focus = false;
                        hid_dirty = true;
                    }
                    DaemonCommand::CombatEnter => {
                        in_combat = true;
                        hid_dirty = true;
                    }
                    DaemonCommand::CombatExit => {
                        in_combat = false;
                        hid_dirty = true;
                    }
                    DaemonCommand::LowHealthEnter => {
                        low_health = true;
                        hid_dirty = true;
                    }
                    DaemonCommand::LowHealthExit => {
                        low_health = false;
                        hid_dirty = true;
                    }
                    DaemonCommand::CfgHapticsEnabled(enabled) => {
                        cfg.haptics.enabled = enabled;
                    }
                    DaemonCommand::CfgHapticsGain(gain) => {
                        cfg.haptics.master_strength =
                            (gain * 100.0).round().clamp(0.0, 150.0) as u8;
                    }
                    DaemonCommand::CfgTriggersEnabled(enabled) => {
                        cfg.haptics.triggers_enabled = enabled;
                        if !enabled {
                            active_pulse = None;
                        }
                        hid_dirty = true;
                    }
                    DaemonCommand::CfgTriggersGain(gain) => {
                        triggers_gain = gain.clamp(0.0, 1.0);
                        hid_dirty = true;
                    }
                    DaemonCommand::CfgDynamicPulses(enabled) => {
                        cfg.haptics.dynamic_trigger_pulses = enabled;
                        if !enabled {
                            active_pulse = None;
                        }
                        hid_dirty = true;
                    }
                    DaemonCommand::CfgAutoOffInMenus(enabled) => {
                        cfg.haptics.auto_off_in_menus = enabled;
                        hid_dirty = true;
                    }
                    DaemonCommand::CfgL2Preset(preset) => {
                        cfg.l2_trigger.preset = preset;
                        hid_dirty = true;
                    }
                    DaemonCommand::CfgL2Strength(strength) => {
                        cfg.l2_trigger.strength = strength;
                        hid_dirty = true;
                    }
                    DaemonCommand::CfgR2Preset(preset) => {
                        cfg.r2_trigger.preset = preset;
                        hid_dirty = true;
                    }
                    DaemonCommand::CfgR2Strength(strength) => {
                        cfg.r2_trigger.strength = strength;
                        hid_dirty = true;
                    }
                    DaemonCommand::CfgDirectionalPanning(enabled) => {
                        cfg.haptics.directional_panning = enabled;
                    }
                    DaemonCommand::CfgGroupEnabled(idx, enabled) => {
                        if let Some(slot) = group_enabled.get_mut(idx) {
                            *slot = enabled;
                        }
                    }
                    DaemonCommand::CfgGroupGain(idx, gain) => {
                        if let Some(slot) = group_gain.get_mut(idx) {
                            *slot = gain.clamp(0.0, 1.5);
                        }
                    }
                    DaemonCommand::CfgLightbarEnabled(enabled) => {
                        cfg.haptics.lightbar_enabled = enabled;
                        hid_dirty = true;
                    }
                    DaemonCommand::CfgLightbarMode(mode) => {
                        lightbar_override = mode;
                        hid_dirty = true;
                    }
                    DaemonCommand::CfgLightbarColor(color) => {
                        lightbar_color = color;
                        hid_dirty = true;
                    }
                    DaemonCommand::CfgLightbarAnimation(anim) => {
                        lightbar_anim = anim;
                        hid_dirty = true;
                    }
                    DaemonCommand::CfgLightbarBrightness(brightness) => {
                        lightbar_brightness = brightness.min(100);
                        hid_dirty = true;
                    }
                    DaemonCommand::Lightbar(st) => {
                        flash_state = Some((st, Instant::now() + Duration::from_millis(650)));
                        hid_dirty = true;
                    }
                    DaemonCommand::Haptic {
                        event,
                        surface,
                        pan,
                        scale,
                    } => {
                        let setting = cfg.haptics.setting_for(event);
                        let g_idx = event.group() as usize;
                        if cfg.haptics.enabled && setting.enabled && group_enabled[g_idx] {
                            let effective_pan = if cfg.haptics.directional_panning {
                                pan
                            } else {
                                PanDirection::Center
                            };
                            let gain = (setting.strength as f32 / 100.0)
                                * (cfg.haptics.master_strength as f32 / 100.0)
                                * group_gain[g_idx]
                                * scale;
                            let mono = synthesize_mono(event, surface.as_deref());
                            let pcm = encode_4ch_s16le(&mono, effective_pan, gain);
                            voices.lock().unwrap().push(ActiveVoice { samples: pcm, pos: 0 });
                        }

                        if cfg.haptics.triggers_enabled && cfg.haptics.dynamic_trigger_pulses {
                            if let Some(pulse) = hid::pulse_for_event(event.id()) {
                                active_pulse = Some((
                                    pulse.l2,
                                    pulse.r2,
                                    Instant::now() + Duration::from_millis(pulse.duration_ms),
                                ));
                                hid_dirty = true;
                            }
                        }

                        match event {
                            HapticEvent::Parry | HapticEvent::ParryCounter => {
                                flash_state = Some((
                                    LightbarState::FlashParry,
                                    Instant::now() + Duration::from_millis(220),
                                ));
                                hid_dirty = true;
                            }
                            HapticEvent::TakeDamageLight | HapticEvent::TakeDamageHeavy => {
                                flash_state = Some((
                                    LightbarState::FlashDamage,
                                    Instant::now() + Duration::from_millis(260),
                                ));
                                hid_dirty = true;
                            }
                            HapticEvent::DrinkBlood => {
                                flash_state = Some((
                                    LightbarState::DrinkBlood,
                                    Instant::now() + Duration::from_millis(1200),
                                ));
                                hid_dirty = true;
                            }
                            _ => {}
                        }
                    }
                }
            }
            line.clear();
        }

        let now = Instant::now();
        if let Some((_, _, until)) = active_pulse {
            if now >= until {
                active_pulse = None;
                hid_dirty = true;
            }
        }
        if let Some((_, until)) = flash_state {
            if now >= until {
                flash_state = None;
                hid_dirty = true;
            }
        }

        let is_flash = flash_state.is_some();
        let lb = if let Some((st, _)) = flash_state {
            st
        } else if let Some(forced) = lightbar_override {
            forced
        } else if low_health {
            LightbarState::LowHealth
        } else if in_focus {
            LightbarState::Focus
        } else if in_combat {
            LightbarState::Combat
        } else {
            LightbarState::Rest
        };

        let is_animated = cfg.haptics.lightbar_enabled
            && !is_flash
            && (lightbar_anim != LightbarAnimation::Solid
                || (lightbar_color == LightbarColor::Dynamic
                    && matches!(
                        lb,
                        LightbarState::LowHealth | LightbarState::Focus | LightbarState::DrinkBlood
                    )));
        let hid_refresh_interval = if is_animated {
            Duration::from_millis(45)
        } else {
            Duration::from_millis(2500)
        };

        if hid_dirty || last_hid_refresh.elapsed() >= hid_refresh_interval {
            let (pl2, pr2) = active_pulse.map(|(l, r, _)| (l, r)).unwrap_or((None, None));
            let phase_ms = start_time.elapsed().as_millis() as u64;
            send_hid_state(
                &cfg,
                in_menu,
                triggers_gain,
                pl2,
                pr2,
                lb,
                lightbar_color,
                lightbar_anim,
                lightbar_brightness,
                is_flash,
                phase_ms,
            );
            last_hid_refresh = now;
        }

        thread::sleep(Duration::from_millis(12));
    }

    // Cleanly reset Lightbar and triggers on exit
    let reset_report = hid::build_raw_report(&OFF_BLOCK, &OFF_BLOCK, Some([0, 0, 0]));
    let _ = hid::send_trigger_report(&reset_report);

    tp_stop.store(true, Ordering::Relaxed);
    let _ = fs::remove_file(daemon_pid_path());
    let _ = tp_handle.join();
    let _ = audio_handle.join();
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn event_id_round_trip() {
        assert_eq!(HapticEvent::ALL.len(), 40);
        for ev in HapticEvent::ALL {
            assert_eq!(HapticEvent::from_id(ev.id()), Some(ev));
        }
    }

    #[test]
    fn all_40_waveforms_are_non_empty_with_silent_front_channels() {
        for ev in HapticEvent::ALL {
            let mono = synthesize_mono(ev, None);
            assert!(!mono.is_empty(), "empty waveform for {}", ev.id());
            let pcm = encode_4ch_s16le(&mono, PanDirection::Center, 1.0);
            assert_eq!(pcm.len(), mono.len() * 4);
            for frame in pcm.chunks_exact(4) {
                assert_eq!(frame[0], 0, "FL not silent for {}", ev.id());
                assert_eq!(frame[1], 0, "FR not silent for {}", ev.id());
            }
        }
    }

    #[test]
    fn directional_panning_applies_30_percent_far_grip_bleed() {
        let mono = vec![1.0; 4];
        let left = encode_4ch_s16le(&mono, PanDirection::Left, 1.0);
        let right = encode_4ch_s16le(&mono, PanDirection::Right, 1.0);
        let center = encode_4ch_s16le(&mono, PanDirection::Center, 1.0);

        assert!(left[2] > left[3]);
        assert!((left[3] as f32 / left[2] as f32 - FAR_GRIP_BLEED).abs() < 0.01);

        assert!(right[3] > right[2]);
        assert!((right[2] as f32 / right[3] as f32 - FAR_GRIP_BLEED).abs() < 0.01);

        assert_eq!(center[2], center[3]);
    }

    #[test]
    fn event_line_parsing_supports_pan_scale_and_controls() {
        assert_eq!(
            parse_event_line("parry L 0.85"),
            Some(DaemonCommand::Haptic {
                event: HapticEvent::Parry,
                surface: None,
                pan: PanDirection::Left,
                scale: 0.85,
            })
        );
        assert_eq!(
            parse_event_line("footstep_water R 0.7"),
            Some(DaemonCommand::Haptic {
                event: HapticEvent::Footstep,
                surface: Some("water".to_string()),
                pan: PanDirection::Right,
                scale: 0.7,
            })
        );
        assert_eq!(parse_event_line("menu_open"), Some(DaemonCommand::MenuOpen));
        assert_eq!(
            parse_event_line("lightbar combat"),
            Some(DaemonCommand::Lightbar(LightbarState::Combat))
        );
        assert_eq!(
            parse_event_line("cfg_haptics_enabled=0"),
            Some(DaemonCommand::CfgHapticsEnabled(false))
        );
        assert_eq!(
            parse_event_line("cfg_haptics_gain=1.35"),
            Some(DaemonCommand::CfgHapticsGain(1.35))
        );
        assert_eq!(
            parse_event_line("cfg_triggers_enabled=1"),
            Some(DaemonCommand::CfgTriggersEnabled(true))
        );
        assert_eq!(
            parse_event_line("cfg_triggers_gain=0.65"),
            Some(DaemonCommand::CfgTriggersGain(0.65))
        );
        assert_eq!(
            parse_event_line("cfg_lightbar_enabled=0"),
            Some(DaemonCommand::CfgLightbarEnabled(false))
        );
        assert_eq!(
            parse_event_line("cfg_lightbar_color=2"),
            Some(DaemonCommand::CfgLightbarColor(LightbarColor::Red))
        );
        assert_eq!(
            parse_event_line("cfg_lightbar_anim=3"),
            Some(DaemonCommand::CfgLightbarAnimation(LightbarAnimation::Rainbow))
        );
    }

    #[test]
    fn lightbar_color_and_animations_work() {
        // Solid Blue at 100%
        assert_eq!(
            compute_lightbar_rgb(
                LightbarState::Rest,
                true,
                LightbarColor::Blue,
                LightbarAnimation::Solid,
                100,
                false,
                0
            ),
            [28, 90, 255]
        );

        // Breathing Red (0.6 Hz): peak ~417 ms, trough ~1250 ms
        let breath_peak = compute_lightbar_rgb(
            LightbarState::Rest,
            true,
            LightbarColor::Red,
            LightbarAnimation::Breathing,
            100,
            false,
            417,
        );
        let breath_trough = compute_lightbar_rgb(
            LightbarState::Rest,
            true,
            LightbarColor::Red,
            LightbarAnimation::Breathing,
            100,
            false,
            1250,
        );
        assert!(breath_peak[0] >= 250 && breath_trough[0] <= 55, "peak={breath_peak:?} trough={breath_trough:?}");

        // Fast Pulse Gold (1.8 Hz): peak ~139 ms, trough ~417 ms
        let fast_peak = compute_lightbar_rgb(
            LightbarState::Rest,
            true,
            LightbarColor::Gold,
            LightbarAnimation::FastPulse,
            100,
            false,
            139,
        );
        let fast_trough = compute_lightbar_rgb(
            LightbarState::Rest,
            true,
            LightbarColor::Gold,
            LightbarAnimation::FastPulse,
            100,
            false,
            417,
        );
        assert!(fast_peak[0] >= 250 && fast_trough[0] <= 42, "peak={fast_peak:?} trough={fast_trough:?}");

        // Rainbow cycles hue over time (t=0 -> red, t=1.333s -> green, t=2.667s -> blue)
        assert_eq!(
            compute_lightbar_rgb(
                LightbarState::Rest,
                true,
                LightbarColor::Dynamic,
                LightbarAnimation::Rainbow,
                100,
                false,
                0
            ),
            [255, 0, 0]
        );
        assert_eq!(
            compute_lightbar_rgb(
                LightbarState::Rest,
                true,
                LightbarColor::Dynamic,
                LightbarAnimation::Rainbow,
                100,
                false,
                1333
            ),
            [0, 255, 0]
        );

        // Brightness scaling (50% White)
        let half_white = compute_lightbar_rgb(
            LightbarState::Rest,
            true,
            LightbarColor::White,
            LightbarAnimation::Solid,
            50,
            false,
            0,
        );
        assert_eq!(half_white, [123, 123, 128]);

        // Disabled lightbar returns [0, 0, 0]
        assert_eq!(
            compute_lightbar_rgb(
                LightbarState::Rest,
                false,
                LightbarColor::White,
                LightbarAnimation::Rainbow,
                100,
                false,
                500
            ),
            [0, 0, 0]
        );
    }

    #[test]
    fn auto_off_in_menus_disables_triggers_at_startup_and_in_menus() {
        assert_eq!(parse_event_line("menu_open"), Some(DaemonCommand::MenuOpen));
        assert_eq!(parse_event_line("menu_close"), Some(DaemonCommand::MenuClose));
        assert_eq!(
            parse_event_line("cfg_auto_off_menus=1"),
            Some(DaemonCommand::CfgAutoOffInMenus(true))
        );
        assert_eq!(
            parse_event_line("cfg_auto_off_menus=0"),
            Some(DaemonCommand::CfgAutoOffInMenus(false))
        );

        let mut cfg = AppConfig::default();
        cfg.haptics.triggers_enabled = true;
        cfg.haptics.auto_off_in_menus = true;
        cfg.l2_trigger.preset = TriggerPreset::Firm;
        cfg.l2_trigger.strength = 100;
        cfg.r2_trigger.preset = TriggerPreset::Firm;
        cfg.r2_trigger.strength = 100;

        let (expected_l2, expected_r2) = hid::base_trigger_blocks(&cfg.l2_trigger, &cfg.r2_trigger);
        assert_ne!(expected_l2, OFF_BLOCK);
        assert_ne!(expected_r2, OFF_BLOCK);

        // 1. At startup (in_menu = true) with auto_off_in_menus = true, triggers are Off
        assert_eq!(
            effective_trigger_blocks(&cfg, true, 1.0, None, None),
            (OFF_BLOCK, OFF_BLOCK)
        );

        // 2. After menu_close (in_menu = false), triggers engage at configured preset/strength
        assert_eq!(
            effective_trigger_blocks(&cfg, false, 1.0, None, None),
            (expected_l2, expected_r2)
        );

        // 3. After menu_open (even with Firm + 100% and an active pulse), triggers drop to Off
        let active_pulse = Some([0x02, 0x90, 0xFF, 0, 0, 0, 0, 0, 0, 0, 0]);
        assert_eq!(
            effective_trigger_blocks(&cfg, true, 1.0, active_pulse, active_pulse),
            (OFF_BLOCK, OFF_BLOCK)
        );

        // 4. When auto_off_in_menus = false, triggers stay active even when in_menu = true
        cfg.haptics.auto_off_in_menus = false;
        assert_eq!(
            effective_trigger_blocks(&cfg, true, 1.0, None, None),
            (expected_l2, expected_r2)
        );
    }

    #[test]
    fn modcore_all_22_cfg_ipc_keys_and_boundaries_parse_correctly() {
        // Triggers tab (7 fields)
        assert_eq!(parse_event_line("cfg_triggers_enabled=0"), Some(DaemonCommand::CfgTriggersEnabled(false)));
        assert_eq!(parse_event_line("cfg_triggers_enabled=1"), Some(DaemonCommand::CfgTriggersEnabled(true)));
        assert_eq!(parse_event_line("cfg_dynamic_pulses=0"), Some(DaemonCommand::CfgDynamicPulses(false)));
        assert_eq!(parse_event_line("cfg_dynamic_pulses=1"), Some(DaemonCommand::CfgDynamicPulses(true)));
        assert_eq!(parse_event_line("cfg_auto_off_menus=0"), Some(DaemonCommand::CfgAutoOffInMenus(false)));
        assert_eq!(parse_event_line("cfg_auto_off_menus=1"), Some(DaemonCommand::CfgAutoOffInMenus(true)));
        for (idx, preset) in TriggerPreset::ALL.iter().enumerate() {
            assert_eq!(parse_event_line(&format!("cfg_l2_preset={idx}")), Some(DaemonCommand::CfgL2Preset(*preset)));
            assert_eq!(parse_event_line(&format!("cfg_r2_preset={idx}")), Some(DaemonCommand::CfgR2Preset(*preset)));
        }
        assert_eq!(parse_event_line("cfg_l2_preset=4"), None);
        assert_eq!(parse_event_line("cfg_r2_preset=99"), None);
        assert_eq!(parse_event_line("cfg_l2_strength=0"), Some(DaemonCommand::CfgL2Strength(0)));
        assert_eq!(parse_event_line("cfg_l2_strength=100"), Some(DaemonCommand::CfgL2Strength(100)));
        assert_eq!(parse_event_line("cfg_l2_strength=150"), Some(DaemonCommand::CfgL2Strength(100)));
        assert_eq!(parse_event_line("cfg_r2_strength=45"), Some(DaemonCommand::CfgR2Strength(45)));
        assert_eq!(parse_event_line("cfg_r2_strength=200"), Some(DaemonCommand::CfgR2Strength(100)));

        // Haptics tab (11 fields)
        assert_eq!(parse_event_line("cfg_haptics_enabled=0"), Some(DaemonCommand::CfgHapticsEnabled(false)));
        assert_eq!(parse_event_line("cfg_haptics_gain=0.00"), Some(DaemonCommand::CfgHapticsGain(0.0)));
        assert_eq!(parse_event_line("cfg_haptics_gain=1.50"), Some(DaemonCommand::CfgHapticsGain(1.5)));
        assert_eq!(parse_event_line("cfg_haptics_gain=2.50"), Some(DaemonCommand::CfgHapticsGain(1.5)));
        assert_eq!(parse_event_line("cfg_haptics_gain=NaN"), None);
        assert_eq!(parse_event_line("cfg_directional_panning=0"), Some(DaemonCommand::CfgDirectionalPanning(false)));
        for (idx, key) in ["combat", "movement", "abilities", "ambient"].iter().enumerate() {
            assert_eq!(
                parse_event_line(&format!("cfg_group_{key}_enabled=0")),
                Some(DaemonCommand::CfgGroupEnabled(idx, false))
            );
            assert_eq!(
                parse_event_line(&format!("cfg_group_{key}_enabled=1")),
                Some(DaemonCommand::CfgGroupEnabled(idx, true))
            );
            assert_eq!(
                parse_event_line(&format!("cfg_group_{key}_gain=1.50")),
                Some(DaemonCommand::CfgGroupGain(idx, 1.5))
            );
            assert_eq!(
                parse_event_line(&format!("cfg_group_{key}_gain=-0.50")),
                Some(DaemonCommand::CfgGroupGain(idx, 0.0))
            );
        }

        // Lightbar tab (4 fields)
        assert_eq!(parse_event_line("cfg_lightbar_enabled=1"), Some(DaemonCommand::CfgLightbarEnabled(true)));
        let colors = [
            LightbarColor::Dynamic,
            LightbarColor::Blue,
            LightbarColor::Red,
            LightbarColor::Purple,
            LightbarColor::Green,
            LightbarColor::Gold,
            LightbarColor::Cyan,
            LightbarColor::White,
        ];
        for (idx, col) in colors.iter().enumerate() {
            assert_eq!(parse_event_line(&format!("cfg_lightbar_color={idx}")), Some(DaemonCommand::CfgLightbarColor(*col)));
        }
        assert_eq!(parse_event_line("cfg_lightbar_color=8"), None);
        let anims = [
            LightbarAnimation::Solid,
            LightbarAnimation::Breathing,
            LightbarAnimation::FastPulse,
            LightbarAnimation::Rainbow,
        ];
        for (idx, anim) in anims.iter().enumerate() {
            assert_eq!(parse_event_line(&format!("cfg_lightbar_anim={idx}")), Some(DaemonCommand::CfgLightbarAnimation(*anim)));
        }
        assert_eq!(parse_event_line("cfg_lightbar_anim=4"), None);
        assert_eq!(parse_event_line("cfg_lightbar_brightness=0"), Some(DaemonCommand::CfgLightbarBrightness(0)));
        assert_eq!(parse_event_line("cfg_lightbar_brightness=100"), Some(DaemonCommand::CfgLightbarBrightness(100)));
        assert_eq!(parse_event_line("cfg_lightbar_brightness=150"), Some(DaemonCommand::CfgLightbarBrightness(100)));
    }

    #[test]
    fn trigger_presets_and_strength_matrix_all_combinations() {
        let mut cfg = AppConfig::default();
        cfg.haptics.triggers_enabled = true;
        cfg.haptics.auto_off_in_menus = true;

        for l2_p in TriggerPreset::ALL {
            for r2_p in TriggerPreset::ALL {
                for strength in [0u8, 45, 100] {
                    cfg.l2_trigger = crate::config::TriggerConfig { preset: l2_p, strength };
                    cfg.r2_trigger = crate::config::TriggerConfig { preset: r2_p, strength };
                    let (l2, r2) = effective_trigger_blocks(&cfg, false, 1.0, None, None);
                    if l2_p == TriggerPreset::Off || strength == 0 {
                        assert_eq!(l2, OFF_BLOCK);
                    } else {
                        assert_eq!(l2[0], 0x21);
                    }
                    if r2_p == TriggerPreset::Off || strength == 0 {
                        assert_eq!(r2, OFF_BLOCK);
                    } else {
                        assert_eq!(r2[0], 0x21);
                    }
                    // In menu with AutoOffInMenus=1, always OFF_BLOCK
                    assert_eq!(effective_trigger_blocks(&cfg, true, 1.0, None, None), (OFF_BLOCK, OFF_BLOCK));
                }
            }
        }

        // Master triggers disabled overrides everything
        cfg.haptics.triggers_enabled = false;
        cfg.l2_trigger = crate::config::TriggerConfig { preset: TriggerPreset::Firm, strength: 100 };
        cfg.r2_trigger = crate::config::TriggerConfig { preset: TriggerPreset::Firm, strength: 100 };
        assert_eq!(effective_trigger_blocks(&cfg, false, 1.0, None, None), (OFF_BLOCK, OFF_BLOCK));
    }
}
