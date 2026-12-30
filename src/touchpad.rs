use std::fs::{self, File, OpenOptions};
use std::io::{ErrorKind, Read, Write};
use std::os::unix::fs::OpenOptionsExt;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::Arc;
use std::thread;
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};

const SONY_VID: &str = "054C";
const DUALSENSE_PIDS: [&str; 2] = ["0CE6", "0DF2"];
const O_NONBLOCK_FLAG: i32 = 0x800;

const TAP_COOLDOWN_MS: u64 = 400;

const DOUBLE_TAP_MAX_DURATION_MS: u64 = 260;
const DOUBLE_TAP_MAX_TRAVEL_PX: u32 = 160;
const DOUBLE_TAP_MAX_GAP_MS: u64 = 320;
const DOUBLE_TAP_MAX_SEPARATION_PX: u32 = 350;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct TouchPoint {
    pub active: bool,
    pub id: u8,
    pub x: u16,
    pub y: u16,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct TouchpadFrame {
    pub touch0: TouchPoint,
    pub touch1: TouchPoint,
    pub touchpad_clicked: bool,
}

#[inline]
pub fn decode_touch_point(bytes: &[u8; 4]) -> TouchPoint {
    let active = (bytes[0] & 0x80) == 0;
    let id = bytes[0] & 0x7F;
    let x = (bytes[1] as u16) | (((bytes[2] & 0x0F) as u16) << 8);
    let y = ((bytes[2] as u16) >> 4) | ((bytes[3] as u16) << 4);
    TouchPoint { active, id, x, y }
}

/// Decode DualSense USB (Report 0x01, 64 bytes) or Bluetooth (Report 0x31, 78 bytes)
/// touchpad points and physical touchpad click bit.
pub fn decode_dualsense_report(buf: &[u8]) -> Option<TouchpadFrame> {
    if buf.len() >= 41 && buf[0] == 0x01 {
        let t0: [u8; 4] = buf[33..37].try_into().ok()?;
        let t1: [u8; 4] = buf[37..41].try_into().ok()?;
        return Some(TouchpadFrame {
            touch0: decode_touch_point(&t0),
            touch1: decode_touch_point(&t1),
            touchpad_clicked: (buf[10] & 0x02) != 0,
        });
    }
    if buf.len() >= 42 && buf[0] == 0x31 {
        let t0: [u8; 4] = buf[34..38].try_into().ok()?;
        let t1: [u8; 4] = buf[38..42].try_into().ok()?;
        return Some(TouchpadFrame {
            touch0: decode_touch_point(&t0),
            touch1: decode_touch_point(&t1),
            touchpad_clicked: (buf[11] & 0x02) != 0,
        });
    }
    None
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum DoubleTapState {
    Idle,
    Tap1 {
        down_ms: u64,
        start_id: u8,
        start_x: u16,
        start_y: u16,
        max_travel_sq: u32,
    },
    Gap {
        tap1_up_ms: u64,
        tap1_start: (u16, u16),
    },
    Tap2 {
        down_ms: u64,
        start_id: u8,
        start_x: u16,
        start_y: u16,
        max_travel_sq: u32,
    },
    WaitRelease,
}

#[derive(Debug, Clone)]
pub struct DoubleTapDetector {
    state: DoubleTapState,
    cooldown_until_ms: u64,
}

impl Default for DoubleTapDetector {
    fn default() -> Self {
        Self::new()
    }
}

impl DoubleTapDetector {
    pub fn new() -> Self {
        Self {
            state: DoubleTapState::Idle,
            cooldown_until_ms: 0,
        }
    }

    pub fn set_cooldown_until(&mut self, until_ms: u64) {
        self.cooldown_until_ms = self.cooldown_until_ms.max(until_ms);
    }

    #[inline]
    fn dist_sq(a: (u16, u16), b: (u16, u16)) -> u32 {
        let dx = a.0 as i32 - b.0 as i32;
        let dy = a.1 as i32 - b.1 as i32;
        (dx * dx + dy * dy) as u32
    }

    /// Feed a decoded touchpad frame at `now_ms`. Returns `true` when a clean
    /// single-finger double-tap completes.
    pub fn update(&mut self, frame: TouchpadFrame, now_ms: u64) -> bool {
        let any_active = frame.touch0.active || frame.touch1.active;
        let max_travel_sq_limit = DOUBLE_TAP_MAX_TRAVEL_PX * DOUBLE_TAP_MAX_TRAVEL_PX;
        let max_sep_sq_limit = DOUBLE_TAP_MAX_SEPARATION_PX * DOUBLE_TAP_MAX_SEPARATION_PX;

        match self.state {
            DoubleTapState::WaitRelease => {
                if !any_active {
                    self.state = DoubleTapState::Idle;
                }
                false
            }
            DoubleTapState::Idle => {
                if !any_active {
                    return false;
                }
                if frame.touchpad_clicked || frame.touch1.active || now_ms < self.cooldown_until_ms
                {
                    self.state = DoubleTapState::WaitRelease;
                    return false;
                }
                if frame.touch0.active {
                    self.state = DoubleTapState::Tap1 {
                        down_ms: now_ms,
                        start_id: frame.touch0.id,
                        start_x: frame.touch0.x,
                        start_y: frame.touch0.y,
                        max_travel_sq: 0,
                    };
                }
                false
            }
            DoubleTapState::Tap1 {
                down_ms,
                start_id,
                start_x,
                start_y,
                mut max_travel_sq,
            } => {
                if frame.touchpad_clicked || frame.touch1.active {
                    self.state = if any_active {
                        DoubleTapState::WaitRelease
                    } else {
                        DoubleTapState::Idle
                    };
                    return false;
                }
                if !frame.touch0.active {
                    let elapsed = now_ms.saturating_sub(down_ms);
                    if elapsed <= DOUBLE_TAP_MAX_DURATION_MS && max_travel_sq < max_travel_sq_limit
                    {
                        self.state = DoubleTapState::Gap {
                            tap1_up_ms: now_ms,
                            tap1_start: (start_x, start_y),
                        };
                    } else {
                        self.state = DoubleTapState::Idle;
                    }
                    return false;
                }
                if frame.touch0.id != start_id {
                    self.state = DoubleTapState::WaitRelease;
                    return false;
                }
                max_travel_sq = max_travel_sq.max(Self::dist_sq(
                    (start_x, start_y),
                    (frame.touch0.x, frame.touch0.y),
                ));
                let elapsed = now_ms.saturating_sub(down_ms);
                if max_travel_sq >= max_travel_sq_limit || elapsed > DOUBLE_TAP_MAX_DURATION_MS {
                    self.state = DoubleTapState::WaitRelease;
                    return false;
                }
                self.state = DoubleTapState::Tap1 {
                    down_ms,
                    start_id,
                    start_x,
                    start_y,
                    max_travel_sq,
                };
                false
            }
            DoubleTapState::Gap {
                tap1_up_ms,
                tap1_start,
            } => {
                if frame.touchpad_clicked || frame.touch1.active {
                    self.state = if any_active {
                        DoubleTapState::WaitRelease
                    } else {
                        DoubleTapState::Idle
                    };
                    return false;
                }
                let gap = now_ms.saturating_sub(tap1_up_ms);
                if gap > DOUBLE_TAP_MAX_GAP_MS {
                    if frame.touch0.active {
                        self.state = DoubleTapState::Tap1 {
                            down_ms: now_ms,
                            start_id: frame.touch0.id,
                            start_x: frame.touch0.x,
                            start_y: frame.touch0.y,
                            max_travel_sq: 0,
                        };
                    } else {
                        self.state = DoubleTapState::Idle;
                    }
                    return false;
                }
                if frame.touch0.active {
                    let sep_sq = Self::dist_sq(tap1_start, (frame.touch0.x, frame.touch0.y));
                    if sep_sq <= max_sep_sq_limit {
                        self.state = DoubleTapState::Tap2 {
                            down_ms: now_ms,
                            start_id: frame.touch0.id,
                            start_x: frame.touch0.x,
                            start_y: frame.touch0.y,
                            max_travel_sq: 0,
                        };
                    } else {
                        self.state = DoubleTapState::WaitRelease;
                    }
                }
                false
            }
            DoubleTapState::Tap2 {
                down_ms,
                start_id,
                start_x,
                start_y,
                mut max_travel_sq,
            } => {
                if frame.touchpad_clicked || frame.touch1.active {
                    self.state = if any_active {
                        DoubleTapState::WaitRelease
                    } else {
                        DoubleTapState::Idle
                    };
                    return false;
                }
                if !frame.touch0.active {
                    let elapsed = now_ms.saturating_sub(down_ms);
                    let fired = elapsed <= DOUBLE_TAP_MAX_DURATION_MS
                        && max_travel_sq < max_travel_sq_limit;
                    self.state = DoubleTapState::Idle;
                    if fired {
                        self.cooldown_until_ms = now_ms + TAP_COOLDOWN_MS;
                    }
                    return fired;
                }
                if frame.touch0.id != start_id {
                    self.state = DoubleTapState::WaitRelease;
                    return false;
                }
                max_travel_sq = max_travel_sq.max(Self::dist_sq(
                    (start_x, start_y),
                    (frame.touch0.x, frame.touch0.y),
                ));
                let elapsed = now_ms.saturating_sub(down_ms);
                if max_travel_sq >= max_travel_sq_limit || elapsed > DOUBLE_TAP_MAX_DURATION_MS {
                    self.state = DoubleTapState::WaitRelease;
                    return false;
                }
                self.state = DoubleTapState::Tap2 {
                    down_ms,
                    start_id,
                    start_x,
                    start_y,
                    max_travel_sq,
                };
                false
            }
        }
    }
}

/// Find all Sony DualSense `/dev/hidraw*` nodes (both USB 0003 and Bluetooth 0005).
pub fn find_dualsense_hidraw_candidates() -> Vec<String> {
    let Ok(entries) = fs::read_dir("/sys/class/hidraw") else {
        return Vec::new();
    };
    let mut names: Vec<String> = entries
        .filter_map(|e| e.ok())
        .filter_map(|e| e.file_name().into_string().ok())
        .collect();
    names.sort();

    let mut out = Vec::new();
    for hidraw_name in names {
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

        if (bus == "0003" || bus == "0005")
            && vid == SONY_VID
            && DUALSENSE_PIDS.contains(&pid.as_str())
        {
            let dev_path = format!("/dev/{hidraw_name}");
            if Path::new(&dev_path).exists() {
                out.push(dev_path);
            }
        }
    }
    out
}

pub fn append_tp_command(tp_log_path: &Path, command: &str) {
    let epoch_ms = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_millis())
        .unwrap_or(0);
    if let Ok(mut f) = OpenOptions::new().create(true).append(true).open(tp_log_path) {
        let _ = writeln!(f, "{epoch_ms} {command}");
    }
}

/// Spawn a dedicated read-only (`O_RDONLY | O_NONBLOCK`) `/dev/hidraw*` reader thread
/// that detects DualSense touchpad double-taps and appends `tp_ping_objective` to `tp_log_path`.
pub fn spawn_touchpad_reader(
    tp_log_path: PathBuf,
    stop_flag: Arc<AtomicBool>,
) -> thread::JoinHandle<()> {
    if let Some(parent) = tp_log_path.parent() {
        let _ = fs::create_dir_all(parent);
    }
    // Truncate on daemon start so stale commands never replay.
    let _ = File::create(&tp_log_path);

    thread::spawn(move || {
        let start = Instant::now();
        let mut detector = DoubleTapDetector::new();
        let mut active_dev: Option<(String, File)> = None;
        let mut logged_first_report = false;
        let mut buf = [0u8; 128];

        while !stop_flag.load(Ordering::Relaxed) {
            if active_dev.is_none() {
                for cand in find_dualsense_hidraw_candidates() {
                    if let Ok(f) = OpenOptions::new()
                        .read(true)
                        .custom_flags(O_NONBLOCK_FLAG)
                        .open(&cand)
                    {
                        println!("[tbod-ds-daemon] touchpad reader attached to {cand}");
                        let _ = std::io::stdout().flush();
                        active_dev = Some((cand, f));
                        detector = DoubleTapDetector::new();
                        logged_first_report = false;
                        break;
                    }
                }
                if active_dev.is_none() {
                    thread::sleep(Duration::from_millis(500));
                    continue;
                }
            }

            let mut disconnected = false;
            if let Some((ref dev_path, ref mut file)) = active_dev {
                loop {
                    match file.read(&mut buf) {
                        Ok(0) => {
                            disconnected = true;
                            break;
                        }
                        Ok(n) => {
                            if let Some(frame) = decode_dualsense_report(&buf[..n]) {
                                if !logged_first_report {
                                    logged_first_report = true;
                                    println!(
                                        "[tbod-ds-daemon] touchpad report stream active on {dev_path} (report_id=0x{:02X}, len={n})",
                                        buf[0]
                                    );
                                    let _ = std::io::stdout().flush();
                                }
                                let now_ms = start.elapsed().as_millis() as u64;
                                if detector.update(frame, now_ms) {
                                    println!("[tbod-ds-daemon] double-tap -> tp_ping_objective");
                                    let _ = std::io::stdout().flush();
                                    append_tp_command(&tp_log_path, "tp_ping_objective");
                                }
                            }
                        }
                        Err(e) if e.kind() == ErrorKind::WouldBlock => break,
                        Err(e) => {
                            eprintln!("[tbod-ds-daemon] touchpad read error on {dev_path}: {e}");
                            disconnected = true;
                            break;
                        }
                    }
                }
            }

            if disconnected {
                active_dev = None;
                thread::sleep(Duration::from_millis(400));
            } else {
                thread::sleep(Duration::from_millis(8));
            }
        }
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn encode_point(active: bool, id: u8, x: u16, y: u16) -> [u8; 4] {
        let b0 = (if active { 0x00 } else { 0x80 }) | (id & 0x7F);
        let b1 = (x & 0xFF) as u8;
        let b2 = (((x >> 8) & 0x0F) as u8) | (((y & 0x0F) as u8) << 4);
        let b3 = ((y >> 4) & 0xFF) as u8;
        [b0, b1, b2, b3]
    }

    fn make_usb_report(t0: TouchPoint, t1: TouchPoint, clicked: bool) -> [u8; 64] {
        let mut r = [0u8; 64];
        r[0] = 0x01;
        r[10] = if clicked { 0x02 } else { 0x00 };
        r[33..37].copy_from_slice(&encode_point(t0.active, t0.id, t0.x, t0.y));
        r[37..41].copy_from_slice(&encode_point(t1.active, t1.id, t1.x, t1.y));
        r
    }

    fn make_bt_report(t0: TouchPoint, t1: TouchPoint, clicked: bool) -> [u8; 78] {
        let mut r = [0u8; 78];
        r[0] = 0x31;
        r[1] = 0x02;
        r[11] = if clicked { 0x02 } else { 0x00 };
        r[34..38].copy_from_slice(&encode_point(t0.active, t0.id, t0.x, t0.y));
        r[38..42].copy_from_slice(&encode_point(t1.active, t1.id, t1.x, t1.y));
        r
    }

    fn pt(active: bool, id: u8, x: u16, y: u16) -> TouchPoint {
        TouchPoint { active, id, x, y }
    }

    #[test]
    fn decodes_usb_and_bt_touchpad_reports() {
        let p0 = pt(true, 1, 420, 315);
        let p1 = pt(true, 2, 1510, 880);

        let usb = make_usb_report(p0, p1, true);
        let decoded_usb = decode_dualsense_report(&usb).expect("USB 0x01 should decode");
        assert_eq!(decoded_usb.touch0, p0);
        assert_eq!(decoded_usb.touch1, p1);
        assert!(decoded_usb.touchpad_clicked);

        let bt = make_bt_report(p0, pt(false, 2, 0, 0), false);
        let decoded_bt = decode_dualsense_report(&bt).expect("BT 0x31 should decode");
        assert_eq!(decoded_bt.touch0, p0);
        assert!(!decoded_bt.touch1.active);
        assert!(!decoded_bt.touchpad_clicked);
    }

    #[test]
    fn real_double_tap_fires_once() {
        let mut det = DoubleTapDetector::new();
        let off = pt(false, 0, 0, 0);

        // Tap 1: 3583..3659ms at ~1030,860
        assert!(!det.update(TouchpadFrame { touch0: pt(true, 1, 1030, 860), touch1: off, touchpad_clicked: false }, 3583));
        assert!(!det.update(TouchpadFrame { touch0: pt(true, 1, 1045, 865), touch1: off, touchpad_clicked: false }, 3620));
        assert!(!det.update(TouchpadFrame { touch0: off, touch1: off, touchpad_clicked: false }, 3659));

        // Tap 2: 3767..3839ms at ~1035,855 (108ms gap)
        assert!(!det.update(TouchpadFrame { touch0: pt(true, 2, 1035, 855), touch1: off, touchpad_clicked: false }, 3767));
        assert!(!det.update(TouchpadFrame { touch0: pt(true, 2, 1050, 858), touch1: off, touchpad_clicked: false }, 3800));
        assert!(det.update(TouchpadFrame { touch0: off, touch1: off, touchpad_clicked: false }, 3839));

        // Subsequent idle frame does not fire again
        assert!(!det.update(TouchpadFrame { touch0: off, touch1: off, touchpad_clicked: false }, 3850));
    }

    #[test]
    fn single_tap_alone_does_not_fire() {
        let mut det = DoubleTapDetector::new();
        let off = pt(false, 0, 0, 0);

        assert!(!det.update(TouchpadFrame { touch0: pt(true, 1, 1030, 860), touch1: off, touchpad_clicked: false }, 100));
        assert!(!det.update(TouchpadFrame { touch0: off, touch1: off, touchpad_clicked: false }, 170));
        assert!(!det.update(TouchpadFrame { touch0: off, touch1: off, touchpad_clicked: false }, 600));
    }

    #[test]
    fn real_swipes_do_not_fire_double_tap_even_back_to_back() {
        let mut det = DoubleTapDetector::new();
        let off = pt(false, 0, 0, 0);

        // L->R (dx=+363) followed by R->L (dx=-490) within 150ms
        assert!(!det.update(TouchpadFrame { touch0: pt(true, 1, 600, 500), touch1: off, touchpad_clicked: false }, 100));
        assert!(!det.update(TouchpadFrame { touch0: pt(true, 1, 963, 500), touch1: off, touchpad_clicked: false }, 160));
        assert!(!det.update(TouchpadFrame { touch0: off, touch1: off, touchpad_clicked: false }, 180));

        assert!(!det.update(TouchpadFrame { touch0: pt(true, 2, 1000, 500), touch1: off, touchpad_clicked: false }, 280));
        assert!(!det.update(TouchpadFrame { touch0: pt(true, 2, 510, 500), touch1: off, touchpad_clicked: false }, 340));
        assert!(!det.update(TouchpadFrame { touch0: off, touch1: off, touchpad_clicked: false }, 360));

        // Down (dy=+461) followed by Up (dy=-279) within 150ms
        assert!(!det.update(TouchpadFrame { touch0: pt(true, 3, 900, 200), touch1: off, touchpad_clicked: false }, 1000));
        assert!(!det.update(TouchpadFrame { touch0: pt(true, 3, 900, 661), touch1: off, touchpad_clicked: false }, 1060));
        assert!(!det.update(TouchpadFrame { touch0: off, touch1: off, touchpad_clicked: false }, 1080));

        assert!(!det.update(TouchpadFrame { touch0: pt(true, 4, 900, 700), touch1: off, touchpad_clicked: false }, 1180));
        assert!(!det.update(TouchpadFrame { touch0: pt(true, 4, 900, 421), touch1: off, touchpad_clicked: false }, 1240));
        assert!(!det.update(TouchpadFrame { touch0: off, touch1: off, touchpad_clicked: false }, 1260));
    }

    #[test]
    fn double_tap_with_physical_click_does_not_fire() {
        let mut det = DoubleTapDetector::new();
        let off = pt(false, 0, 0, 0);

        assert!(!det.update(TouchpadFrame { touch0: pt(true, 1, 1030, 860), touch1: off, touchpad_clicked: false }, 100));
        assert!(!det.update(TouchpadFrame { touch0: off, touch1: off, touchpad_clicked: false }, 160));
        assert!(!det.update(TouchpadFrame { touch0: pt(true, 2, 1035, 855), touch1: off, touchpad_clicked: true }, 240));
        assert!(!det.update(TouchpadFrame { touch0: off, touch1: off, touchpad_clicked: false }, 300));
    }

    #[test]
    fn cooldown_prevents_triple_tap_from_firing_twice() {
        let mut det = DoubleTapDetector::new();
        let off = pt(false, 0, 0, 0);

        // Tap 1
        assert!(!det.update(TouchpadFrame { touch0: pt(true, 1, 1030, 860), touch1: off, touchpad_clicked: false }, 100));
        assert!(!det.update(TouchpadFrame { touch0: off, touch1: off, touchpad_clicked: false }, 160));
        // Tap 2 -> fires at 290 (cooldown until 690)
        assert!(!det.update(TouchpadFrame { touch0: pt(true, 2, 1030, 860), touch1: off, touchpad_clicked: false }, 230));
        assert!(det.update(TouchpadFrame { touch0: off, touch1: off, touchpad_clicked: false }, 290));
        // Tap 3 immediately after -> must NOT fire
        assert!(!det.update(TouchpadFrame { touch0: pt(true, 3, 1030, 860), touch1: off, touchpad_clicked: false }, 360));
        assert!(!det.update(TouchpadFrame { touch0: off, touch1: off, touchpad_clicked: false }, 420));
    }

    #[test]
    fn explicit_cooldown_and_edge_cases_reject_cleanly() {
        let mut det = DoubleTapDetector::new();
        let off = pt(false, 0, 0, 0);

        // Explicit cooldown blocks double-tap until expiry
        det.set_cooldown_until(1000);
        assert!(!det.update(TouchpadFrame { touch0: pt(true, 1, 500, 500), touch1: off, touchpad_clicked: false }, 500));
        assert!(!det.update(TouchpadFrame { touch0: off, touch1: off, touchpad_clicked: false }, 550));
        assert!(!det.update(TouchpadFrame { touch0: pt(true, 2, 500, 500), touch1: off, touchpad_clicked: false }, 620));
        assert!(!det.update(TouchpadFrame { touch0: off, touch1: off, touchpad_clicked: false }, 680));

        // Multi-finger (touch1 active) is rejected
        assert!(!det.update(TouchpadFrame { touch0: pt(true, 3, 500, 500), touch1: pt(true, 4, 900, 500), touchpad_clicked: false }, 1200));
        assert!(!det.update(TouchpadFrame { touch0: off, touch1: off, touchpad_clicked: false }, 1250));
        assert!(!det.update(TouchpadFrame { touch0: pt(true, 5, 500, 500), touch1: off, touchpad_clicked: false }, 1320));
        assert!(!det.update(TouchpadFrame { touch0: off, touch1: off, touchpad_clicked: false }, 1380));

        // Truncated or unknown HID reports return None
        assert_eq!(decode_dualsense_report(&[0x01; 40]), None);
        assert_eq!(decode_dualsense_report(&[0x31; 41]), None);
        assert_eq!(decode_dualsense_report(&[0x05; 64]), None);
    }
}
