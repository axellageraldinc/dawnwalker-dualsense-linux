use crate::config::{AppConfig, TriggerConfig, TriggerPreset};
use crate::hid;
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

#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum HapticEvent {
    MeleeSwing,
    HitImpact,
    Block,
    Parry,
    TakeDamage,
    Dodge,
    WeaponDraw,
    Footstep,
    JumpLand,
    FocusMode,
    Shadowstep,
    DrinkBlood,
    UiClick,
}

impl HapticEvent {
    pub const ALL: [HapticEvent; 13] = [
        HapticEvent::MeleeSwing,
        HapticEvent::HitImpact,
        HapticEvent::Block,
        HapticEvent::Parry,
        HapticEvent::TakeDamage,
        HapticEvent::Dodge,
        HapticEvent::WeaponDraw,
        HapticEvent::Footstep,
        HapticEvent::JumpLand,
        HapticEvent::FocusMode,
        HapticEvent::Shadowstep,
        HapticEvent::DrinkBlood,
        HapticEvent::UiClick,
    ];

    pub fn id(&self) -> &'static str {
        match self {
            HapticEvent::MeleeSwing => "melee_swing",
            HapticEvent::HitImpact => "hit_impact",
            HapticEvent::Block => "block",
            HapticEvent::Parry => "parry",
            HapticEvent::TakeDamage => "take_damage",
            HapticEvent::Dodge => "dodge",
            HapticEvent::WeaponDraw => "weapon_draw",
            HapticEvent::Footstep => "footstep",
            HapticEvent::JumpLand => "jump_land",
            HapticEvent::FocusMode => "focus_mode",
            HapticEvent::Shadowstep => "shadowstep",
            HapticEvent::DrinkBlood => "drink_blood",
            HapticEvent::UiClick => "ui_click",
        }
    }

    pub fn from_id(s: &str) -> Option<Self> {
        Self::ALL.iter().copied().find(|e| e.id() == s)
    }

    pub fn label(&self) -> &'static str {
        match self {
            HapticEvent::MeleeSwing => "Melee Swing",
            HapticEvent::HitImpact => "Hit Confirm / Impact",
            HapticEvent::Block => "Block",
            HapticEvent::Parry => "Parry / Deflect",
            HapticEvent::TakeDamage => "Take Damage",
            HapticEvent::Dodge => "Dodge / Evade",
            HapticEvent::WeaponDraw => "Weapon Draw / Sheathe",
            HapticEvent::Footstep => "Footsteps / Surfaces",
            HapticEvent::JumpLand => "Jump / Land",
            HapticEvent::FocusMode => "Focus Mode",
            HapticEvent::Shadowstep => "Shadowstep",
            HapticEvent::DrinkBlood => "Drink Blood",
            HapticEvent::UiClick => "UI Hover / Click",
        }
    }

    pub fn description(&self) -> &'static str {
        match self {
            HapticEvent::MeleeSwing => "Light-to-mid directional whoosh",
            HapticEvent::HitImpact => "Sharp metallic transient + low thump",
            HapticEvent::Block => "Heavy dull thud",
            HapticEvent::Parry => "High-energy metallic ring + crisp snap",
            HapticEvent::TakeDamage => "Heavy low-frequency double-thump",
            HapticEvent::Dodge => "Quick air-slide pulse",
            HapticEvent::WeaponDraw => "Crisp metallic slide click",
            HapticEvent::Footstep => "Subtle micro-thump on movement",
            HapticEvent::JumpLand => "Soft lift and grounded thump",
            HapticEvent::FocusMode => "Subtle pulse on enter/exit",
            HapticEvent::Shadowstep => "Fast whoosh + sharp arrival snap",
            HapticEvent::DrinkBlood => "Gentle rhythmic heartbeat lub-dub",
            HapticEvent::UiClick => "Tiny crisp micro-tick",
        }
    }

    pub fn default_strength(&self) -> u8 {
        match self {
            HapticEvent::Footstep => 35,
            HapticEvent::UiClick => 30,
            HapticEvent::FocusMode => 55,
            _ => 80,
        }
    }
}

fn pseudo_noise(i: usize) -> f32 {
    let mut x = (i as u32).wrapping_mul(747796405).wrapping_add(2891336453);
    x = ((x >> ((x >> 28).wrapping_add(4))) ^ x).wrapping_mul(277803737);
    let y = (x >> 22) ^ x;
    (y as f32 / u32::MAX as f32) * 2.0 - 1.0
}

fn to_s16(v: f32) -> i16 {
    let clipped = v.tanh();
    (clipped * i16::MAX as f32).clamp(i16::MIN as f32, i16::MAX as f32) as i16
}

/// Synthesize a 48 kHz 4-channel (FL, FR, RL, RR) waveform for a haptic event.
/// FL and FR are always 0 so the DualSense speaker stays silent.
pub fn synthesize_waveform(event: HapticEvent, strength: f32) -> Vec<[i16; 4]> {
    let amp = strength.clamp(0.0, 1.5);
    if amp <= 0.001 {
        return Vec::new();
    }

    let ms = |m: usize| (SAMPLE_RATE * m) / 1000;
    let mut out = Vec::new();

    match event {
        HapticEvent::MeleeSwing => {
            let n = ms(110);
            out.reserve(n);
            for i in 0..n {
                let t = i as f32 / SAMPLE_RATE as f32;
                let u = i as f32 / n as f32;
                let env = (u * std::f32::consts::PI).sin().powf(1.2);
                let freq = 65.0 + 95.0 * u;
                let sig = (TAU * freq * t).sin() * 0.75 + pseudo_noise(i) * 0.20;
                let l = sig * env * amp * (1.0 - 0.25 * u);
                let r = sig * env * amp * (0.75 + 0.25 * u);
                out.push([0, 0, to_s16(l), to_s16(r)]);
            }
        }
        HapticEvent::HitImpact => {
            let n = ms(95);
            out.reserve(n);
            for i in 0..n {
                let t = i as f32 / SAMPLE_RATE as f32;
                let u = i as f32 / n as f32;
                let transient = (-u * 18.0).exp() * ((TAU * 210.0 * t).sin() + pseudo_noise(i) * 0.45);
                let thump = (-u * 8.0).exp() * (TAU * 58.0 * t).sin() * 0.9;
                let s = (transient * 0.7 + thump) * amp;
                out.push([0, 0, to_s16(s), to_s16(s)]);
            }
        }
        HapticEvent::Block => {
            let n = ms(120);
            out.reserve(n);
            for i in 0..n {
                let t = i as f32 / SAMPLE_RATE as f32;
                let u = i as f32 / n as f32;
                let env = (-u * 9.5).exp();
                let s = ((TAU * 52.0 * t).sin() * 0.85 + (TAU * 104.0 * t).sin() * 0.25) * env * amp;
                out.push([0, 0, to_s16(s), to_s16(s * 0.95)]);
            }
        }
        HapticEvent::Parry => {
            let n = ms(150);
            out.reserve(n);
            for i in 0..n {
                let t = i as f32 / SAMPLE_RATE as f32;
                let u = i as f32 / n as f32;
                let snap = (-u * 24.0).exp() * (TAU * 260.0 * t).sin() * 0.9;
                let ring = (-u * 7.5).exp() * ((TAU * 175.0 * t).sin() * 0.6 + (TAU * 85.0 * t).sin() * 0.5);
                let s = (snap + ring) * amp;
                out.push([0, 0, to_s16(s), to_s16(s)]);
            }
        }
        HapticEvent::TakeDamage => {
            let n = ms(180);
            out.reserve(n);
            for i in 0..n {
                let t = i as f32 / SAMPLE_RATE as f32;
                let u = i as f32 / n as f32;
                let p1 = (-u * 14.0).exp();
                let p2 = if u > 0.35 { (-((u - 0.35) * 14.0)).exp() * 0.85 } else { 0.0 };
                let s = (p1 + p2) * ((TAU * 48.0 * t).sin() * 0.9 + pseudo_noise(i) * 0.15) * amp;
                out.push([0, 0, to_s16(s), to_s16(s)]);
            }
        }
        HapticEvent::Dodge => {
            let n = ms(80);
            out.reserve(n);
            for i in 0..n {
                let t = i as f32 / SAMPLE_RATE as f32;
                let u = i as f32 / n as f32;
                let env = (u * std::f32::consts::PI).sin();
                let freq = 140.0 - 65.0 * u;
                let s = ((TAU * freq * t).sin() * 0.65 + pseudo_noise(i) * 0.25) * env * amp;
                out.push([0, 0, to_s16(s * (1.0 - 0.3 * u)), to_s16(s * (0.7 + 0.3 * u))]);
            }
        }
        HapticEvent::WeaponDraw => {
            let n = ms(75);
            out.reserve(n);
            for i in 0..n {
                let t = i as f32 / SAMPLE_RATE as f32;
                let u = i as f32 / n as f32;
                let slide = (u * std::f32::consts::PI).sin() * (TAU * (150.0 + 90.0 * u) * t).sin() * 0.5;
                let click = if u > 0.65 {
                    (-((u - 0.65) * 35.0)).exp() * (TAU * 240.0 * t).sin() * 0.85
                } else {
                    0.0
                };
                let s = (slide + click) * amp;
                out.push([0, 0, to_s16(s), to_s16(s)]);
            }
        }
        HapticEvent::Footstep => {
            let n = ms(32);
            out.reserve(n);
            for i in 0..n {
                let t = i as f32 / SAMPLE_RATE as f32;
                let u = i as f32 / n as f32;
                let env = (-u * 14.0).exp();
                let s = (TAU * 62.0 * t).sin() * env * 0.55 * amp;
                out.push([0, 0, to_s16(s), to_s16(s * 0.9)]);
            }
        }
        HapticEvent::JumpLand => {
            let n = ms(85);
            out.reserve(n);
            for i in 0..n {
                let t = i as f32 / SAMPLE_RATE as f32;
                let u = i as f32 / n as f32;
                let env = (-u * 10.0).exp();
                let s = ((TAU * 55.0 * t).sin() * 0.8 + (TAU * 110.0 * t).sin() * 0.2) * env * amp;
                out.push([0, 0, to_s16(s), to_s16(s)]);
            }
        }
        HapticEvent::FocusMode => {
            let n = ms(130);
            out.reserve(n);
            for i in 0..n {
                let t = i as f32 / SAMPLE_RATE as f32;
                let u = i as f32 / n as f32;
                let env = (u * std::f32::consts::PI).sin().powf(1.5);
                let s = (TAU * 92.0 * t).sin() * env * 0.6 * amp;
                out.push([0, 0, to_s16(s), to_s16(s)]);
            }
        }
        HapticEvent::Shadowstep => {
            let n = ms(135);
            out.reserve(n);
            for i in 0..n {
                let t = i as f32 / SAMPLE_RATE as f32;
                let u = i as f32 / n as f32;
                let whoosh = if u < 0.65 {
                    (u / 0.65 * std::f32::consts::PI).sin() * pseudo_noise(i) * 0.55
                } else {
                    0.0
                };
                let snap = if u >= 0.60 {
                    (-((u - 0.60) * 20.0)).exp() * (TAU * 185.0 * t).sin() * 0.95
                } else {
                    0.0
                };
                let s = (whoosh + snap) * amp;
                out.push([0, 0, to_s16(s), to_s16(s)]);
            }
        }
        HapticEvent::DrinkBlood => {
            let n = ms(260);
            out.reserve(n);
            for i in 0..n {
                let t = i as f32 / SAMPLE_RATE as f32;
                let u = i as f32 / n as f32;
                let lub = (-u * 16.0).exp();
                let dub = if u > 0.42 {
                    (-((u - 0.42) * 18.0)).exp() * 0.78
                } else {
                    0.0
                };
                let s = (lub + dub) * (TAU * 52.0 * t).sin() * 0.75 * amp;
                out.push([0, 0, to_s16(s), to_s16(s)]);
            }
        }
        HapticEvent::UiClick => {
            let n = ms(38);
            out.reserve(n);
            for i in 0..n {
                let t = i as f32 / SAMPLE_RATE as f32;
                let u = i as f32 / n as f32;
                let env = (-u * 6.5).exp();
                let s = ((TAU * 155.0 * t).sin() * 0.7 + (TAU * 95.0 * t).sin() * 0.3) * env * 0.95 * amp;
                out.push([0, 0, to_s16(s), to_s16(s)]);
            }
        }
    }

    out
}

struct ActiveVoice {
    samples: Vec<[i16; 4]>,
    cursor: usize,
}

pub struct HapticMixer {
    voices: Arc<Mutex<Vec<ActiveVoice>>>,
    stop: Arc<AtomicBool>,
}

impl HapticMixer {
    pub fn start() -> Self {
        ensure_dualsense_sink_ready();
        let voices: Arc<Mutex<Vec<ActiveVoice>>> = Arc::new(Mutex::new(Vec::new()));
        let stop = Arc::new(AtomicBool::new(false));

        let voices_bg = Arc::clone(&voices);
        let stop_bg = Arc::clone(&stop);

        thread::spawn(move || {
            let mut child: Option<Child> = None;
            let mut byte_buf = vec![0u8; CHUNK_FRAMES * 4 * 2];

            while !stop_bg.load(Ordering::Relaxed) && !STOP_REQUESTED.load(Ordering::Relaxed) {
                if child.is_none() {
                    child = spawn_pw_cat();
                    if child.is_none() {
                        thread::sleep(Duration::from_millis(500));
                        continue;
                    }
                }

                let mut mixed = [[0i32; 4]; CHUNK_FRAMES];
                {
                    let mut guard = voices_bg.lock().unwrap();
                    guard.retain_mut(|v| {
                        let remaining = v.samples.len().saturating_sub(v.cursor);
                        let take = remaining.min(CHUNK_FRAMES);
                        for i in 0..take {
                            let s = v.samples[v.cursor + i];
                            mixed[i][2] += s[2] as i32;
                            mixed[i][3] += s[3] as i32;
                        }
                        v.cursor += take;
                        v.cursor < v.samples.len()
                    });
                }

                for (i, frame) in mixed.iter().enumerate() {
                    // Soft-clip additive mix for RL/RR; FL/FR stay 0
                    let rl = ((frame[2] as f32 / i16::MAX as f32).tanh() * i16::MAX as f32) as i16;
                    let rr = ((frame[3] as f32 / i16::MAX as f32).tanh() * i16::MAX as f32) as i16;
                    let base = i * 8;
                    byte_buf[base..base + 2].copy_from_slice(&0i16.to_le_bytes());
                    byte_buf[base + 2..base + 4].copy_from_slice(&0i16.to_le_bytes());
                    byte_buf[base + 4..base + 6].copy_from_slice(&rl.to_le_bytes());
                    byte_buf[base + 6..base + 8].copy_from_slice(&rr.to_le_bytes());
                }

                if let Some(ref mut proc) = child {
                    if let Some(ref mut stdin) = proc.stdin {
                        if stdin.write_all(&byte_buf).is_err() {
                            let _ = proc.kill();
                            let _ = proc.wait();
                            child = None;
                        }
                    }
                }
            }

            if let Some(mut proc) = child {
                let _ = proc.kill();
                let _ = proc.wait();
            }
        });

        Self { voices, stop }
    }

    pub fn trigger(&self, event: HapticEvent, strength: f32) {
        let samples = synthesize_waveform(event, strength);
        if samples.is_empty() {
            return;
        }
        if let Ok(mut guard) = self.voices.lock() {
            if guard.len() < 16 {
                guard.push(ActiveVoice { samples, cursor: 0 });
            }
        }
    }
}

impl Drop for HapticMixer {
    fn drop(&mut self) {
        self.stop.store(true, Ordering::Relaxed);
    }
}

fn find_dualsense_sink_name() -> Option<String> {
    let out = Command::new("pactl")
        .args(["list", "short", "sinks"])
        .output()
        .ok()?;
    let text = String::from_utf8_lossy(&out.stdout);
    for line in text.lines() {
        let mut cols = line.split_whitespace();
        let _id = cols.next();
        if let Some(name) = cols.next() {
            if name.contains("DualSense") && name.contains("Direct") {
                return Some(name.to_string());
            }
        }
    }
    None
}

fn ensure_dualsense_sink_ready() {
    let sink = find_dualsense_sink_name().unwrap_or_else(|| DUALSENSE_SINK.to_string());
    let _ = Command::new("amixer")
        .args(["-c", "Controller", "sset", "PCM", "100%", "unmute"])
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .status();
    let _ = Command::new("pactl")
        .args(["set-sink-mute", &sink, "0"])
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .status();
    let _ = Command::new("pactl")
        .args(["set-sink-volume", &sink, "100%"])
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .status();
}

fn spawn_pw_cat() -> Option<Child> {
    // Only spawn if DualSense Direct sink actually exists (never fall back to headset!)
    let sink = find_dualsense_sink_name()?;
    ensure_dualsense_sink_ready();
    let target_arg = format!("--target={sink}");
    let props_arg = format!(
        "{{ target.object=\"{sink}\" node.dont-reconnect=true stream.dont-remix=true media.name=\"tbod-dualsense-haptics\" }}"
    );
    Command::new("pw-cat")
        .args([
            "-p",
            "--raw",
            &target_arg,
            "-P",
            &props_arg,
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
        .ok()
}

pub fn events_log_path(game_dir: &str) -> PathBuf {
    PathBuf::from(game_dir)
        .join("Dawnwalker")
        .join("Binaries")
        .join("Win64")
        .join("ue4ss")
        .join("Mods")
        .join("TbodDsConfigurer")
        .join("events.log")
}

fn apply_triggers_quiet(l2: &TriggerConfig, r2: &TriggerConfig) {
    let report = hid::build_trigger_report(l2, r2);
    let _ = hid::send_trigger_report(&report);
}

fn reset_triggers_quiet() {
    let off = TriggerConfig {
        preset: TriggerPreset::Off,
        strength: 0,
    };
    apply_triggers_quiet(&off, &off);
}

pub fn run_daemon() {
    unsafe {
        signal(2, handle_signal); // SIGINT
        signal(15, handle_signal); // SIGTERM
    }

    let mut cfg = AppConfig::load_from_disk();
    let cfg_path = AppConfig::user_config_path();
    let mut last_cfg_mtime: Option<SystemTime> = fs::metadata(&cfg_path).and_then(|m| m.modified()).ok();
    let mut last_cfg_check = Instant::now();

    let mixer = HapticMixer::start();
    let mut in_menu = false;
    let mut in_focus = false;

    let game_dir_str = cfg
        .game_dir
        .as_deref()
        .unwrap_or("<none>");
    let events_path_str = cfg
        .game_dir
        .as_ref()
        .map(|p| events_log_path(p).display().to_string())
        .unwrap_or_else(|| "<none>".to_string());
    let hid_status = crate::hid::find_dualsense_hidraw()
        .unwrap_or_else(|| "not found".to_string());
    println!(
        "[tbod-ds-daemon] started: game_dir={} events_log={} dualsense_hid={}",
        game_dir_str, events_path_str, hid_status
    );
    let _ = std::io::stdout().flush();

    // Apply initial triggers on daemon start
    apply_triggers_quiet(&cfg.l2_trigger, &cfg.r2_trigger);
    let mut last_trigger_refresh = Instant::now();

    let mut file_pos: u64 = cfg
        .game_dir
        .as_deref()
        .and_then(|d| fs::metadata(events_log_path(d)).ok())
        .map(|m| m.len())
        .unwrap_or(0);

    while !STOP_REQUESTED.load(Ordering::SeqCst) {
        if last_trigger_refresh.elapsed() >= Duration::from_millis(2500) {
            last_trigger_refresh = Instant::now();
            if in_menu && cfg.haptics.auto_off_in_menus {
                reset_triggers_quiet();
            } else {
                let mut l2 = cfg.l2_trigger;
                if in_focus {
                    l2.strength = l2.strength.saturating_add(25).min(100);
                }
                apply_triggers_quiet(&l2, &cfg.r2_trigger);
            }
        }
        if last_cfg_check.elapsed() >= Duration::from_millis(250) {
            last_cfg_check = Instant::now();
            if let Ok(meta) = fs::metadata(&cfg_path) {
                if let Ok(mtime) = meta.modified() {
                    if last_cfg_mtime != Some(mtime) {
                        last_cfg_mtime = Some(mtime);
                        cfg = AppConfig::load_from_disk();
                        if !in_menu {
                            let mut l2 = cfg.l2_trigger;
                            if in_focus {
                                l2.strength = l2.strength.saturating_add(25).min(100);
                            }
                            apply_triggers_quiet(&l2, &cfg.r2_trigger);
                        }
                    }
                }
            }
        }

        if let Some(ref game_dir) = cfg.game_dir {
            let log_path = events_log_path(game_dir);
            if let Ok(meta) = fs::metadata(&log_path) {
                let len = meta.len();
                if len < file_pos {
                    file_pos = 0;
                }
                if len > file_pos {
                    if let Ok(mut f) = File::open(&log_path) {
                        if f.seek(SeekFrom::Start(file_pos)).is_ok() {
                            let mut reader = BufReader::new(f);
                            let mut line = String::new();
                            while reader.read_line(&mut line).unwrap_or(0) > 0 {
                                let trimmed = line.trim();
                                if !trimmed.is_empty() {
                                    handle_event_line(
                                        trimmed,
                                        &cfg,
                                        &mixer,
                                        &mut in_menu,
                                        &mut in_focus,
                                    );
                                }
                                line.clear();
                            }
                            file_pos = reader.stream_position().unwrap_or(len);
                        }
                    }
                }
            }
        }

        thread::sleep(Duration::from_millis(5));
    }

    reset_triggers_quiet();
}

fn handle_event_line(
    line: &str,
    cfg: &AppConfig,
    mixer: &HapticMixer,
    in_menu: &mut bool,
    in_focus: &mut bool,
) {
    match line {
        "menu_open" | "pause_on" => {
            *in_menu = true;
            if cfg.haptics.auto_off_in_menus {
                reset_triggers_quiet();
            }
        }
        "menu_close" | "pause_off" => {
            *in_menu = false;
            let mut l2 = cfg.l2_trigger;
            if *in_focus {
                l2.strength = l2.strength.saturating_add(25).min(100);
            }
            apply_triggers_quiet(&l2, &cfg.r2_trigger);
        }
        "focus_enter" => {
            *in_focus = true;
            if !*in_menu {
                let mut l2 = cfg.l2_trigger;
                l2.strength = l2.strength.saturating_add(25).min(100);
                apply_triggers_quiet(&l2, &cfg.r2_trigger);
            }
            trigger_if_enabled(HapticEvent::FocusMode, cfg, mixer);
        }
        "focus_exit" => {
            *in_focus = false;
            if !*in_menu {
                apply_triggers_quiet(&cfg.l2_trigger, &cfg.r2_trigger);
            }
            trigger_if_enabled(HapticEvent::FocusMode, cfg, mixer);
        }
        other => {
            if let Some(ev) = HapticEvent::from_id(other) {
                trigger_if_enabled(ev, cfg, mixer);
            }
        }
    }
}

fn trigger_if_enabled(ev: HapticEvent, cfg: &AppConfig, mixer: &HapticMixer) {
    if !cfg.haptics.enabled {
        return;
    }
    let setting = cfg.haptics.setting_for(ev);
    if !setting.enabled {
        return;
    }
    let strength = (cfg.haptics.master_strength as f32 / 100.0) * (setting.strength as f32 / 100.0);
    println!("[tbod-ds-daemon] trigger {} (strength={:.2})", ev.id(), strength);
    let _ = std::io::stdout().flush();
    mixer.trigger(ev, strength);
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn all_13_waveforms_are_non_empty_with_silent_front_channels() {
        for ev in HapticEvent::ALL {
            let pcm = synthesize_waveform(ev, 0.8);
            assert!(!pcm.is_empty(), "waveform for {:?} should not be empty", ev);
            let mut has_rear = false;
            for frame in &pcm {
                assert_eq!(frame[0], 0, "FL must be 0 for {:?}", ev);
                assert_eq!(frame[1], 0, "FR must be 0 for {:?}", ev);
                if frame[2] != 0 || frame[3] != 0 {
                    has_rear = true;
                }
            }
            assert!(has_rear, "RL/RR must be non-zero for {:?}", ev);
        }
    }

    #[test]
    fn event_id_round_trip() {
        for ev in HapticEvent::ALL {
            assert_eq!(HapticEvent::from_id(ev.id()), Some(ev));
        }
        assert_eq!(HapticEvent::from_id("unknown_event"), None);
    }
}
