use serde::{Deserialize, Serialize};
use std::fs;
use std::path::{Path, PathBuf};

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, Default)]
pub enum MouseButton {
    #[default]
    Left,
    Right,
    Middle,
}

impl MouseButton {
    pub const ALL: [MouseButton; 3] = [MouseButton::Left, MouseButton::Right, MouseButton::Middle];

    pub fn label(self) -> &'static str {
        match self {
            MouseButton::Left => "Klik Kiri (Left)",
            MouseButton::Right => "Klik Kanan (Right)",
            MouseButton::Middle => "Klik Tengah (Middle)",
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, Default)]
pub enum ClickType {
    #[default]
    Single,
    Double,
    Triple,
    Hold,
}

impl ClickType {
    pub const ALL: [ClickType; 4] = [
        ClickType::Single,
        ClickType::Double,
        ClickType::Triple,
        ClickType::Hold,
    ];

    pub fn label(self) -> &'static str {
        match self {
            ClickType::Single => "1x Klik (Single)",
            ClickType::Double => "2x Klik (Double)",
            ClickType::Triple => "3x Klik (Triple)",
            ClickType::Hold => "Tahan Terus (Hold)",
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, Default)]
pub enum IntervalMode {
    #[default]
    Cps,
    TimeUnits,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, Default)]
pub enum PositionMode {
    #[default]
    CurrentCursor,
    FixedPoint,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, Default)]
pub enum RepeatMode {
    #[default]
    Infinite,
    Count,
    DurationSecs,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(default)]
pub struct HumanizerConfig {
    pub enabled: bool,
    /// Random +/- jitter added to interval in milliseconds (0..=5000)
    pub interval_jitter_ms: u64,
    /// Random +/- offset in pixels around target coordinate (0..=100)
    pub position_jitter_px: i32,
    /// Minimum hold duration between mouse down and mouse up (ms)
    pub min_hold_ms: u64,
    /// Maximum hold duration between mouse down and mouse up (ms)
    pub max_hold_ms: u64,
}

impl Default for HumanizerConfig {
    fn default() -> Self {
        Self {
            enabled: false,
            interval_jitter_ms: 15,
            position_jitter_px: 3,
            min_hold_ms: 18,
            max_hold_ms: 42,
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, Default)]
pub enum ColorTriggerMode {
    #[default]
    MatchColor,
    OnColorChange,
}

impl ColorTriggerMode {
    pub fn label(self) -> &'static str {
        match self {
            ColorTriggerMode::MatchColor => "Klik saat warna COCOK",
            ColorTriggerMode::OnColorChange => "Klik saat warna BERUBAH",
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(default)]
pub struct ColorTriggerConfig {
    pub enabled: bool,
    pub mode: ColorTriggerMode,
    pub watch_x: i32,
    pub watch_y: i32,
    pub target_r: u8,
    pub target_g: u8,
    pub target_b: u8,
    pub tolerance: u8,
}

impl Default for ColorTriggerConfig {
    fn default() -> Self {
        Self {
            enabled: false,
            mode: ColorTriggerMode::MatchColor,
            watch_x: 0,
            watch_y: 0,
            target_r: 255,
            target_g: 255,
            target_b: 255,
            tolerance: 18,
        }
    }
}

pub fn color_matches(r1: u8, g1: u8, b1: u8, r2: u8, g2: u8, b2: u8, tolerance: u8) -> bool {
    let dr = (r1 as i16 - r2 as i16).abs();
    let dg = (g1 as i16 - g2 as i16).abs();
    let db = (b1 as i16 - b2 as i16).abs();
    let tol = tolerance as i16;
    dr <= tol && dg <= tol && db <= tol
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(default)]
pub struct ClickerConfig {
    pub interval_mode: IntervalMode,
    /// Target clicks per second (0.1 ..= 1000.0)
    pub target_cps: f64,
    pub hours: u32,
    pub minutes: u32,
    pub seconds: u32,
    pub milliseconds: u32,
    pub button: MouseButton,
    pub click_type: ClickType,
    pub position_mode: PositionMode,
    pub fixed_x: i32,
    pub fixed_y: i32,
    pub repeat_mode: RepeatMode,
    pub repeat_count: u64,
    pub repeat_duration_secs: u64,
    pub start_delay_ms: u64,
    pub humanizer: HumanizerConfig,
    pub color_trigger: ColorTriggerConfig,
}

impl Default for ClickerConfig {
    fn default() -> Self {
        Self {
            interval_mode: IntervalMode::Cps,
            target_cps: 12.0,
            hours: 0,
            minutes: 0,
            seconds: 0,
            milliseconds: 100,
            button: MouseButton::Left,
            click_type: ClickType::Single,
            position_mode: PositionMode::CurrentCursor,
            fixed_x: 0,
            fixed_y: 0,
            repeat_mode: RepeatMode::Infinite,
            repeat_count: 100,
            repeat_duration_secs: 60,
            start_delay_ms: 0,
            humanizer: HumanizerConfig::default(),
            color_trigger: ColorTriggerConfig::default(),
        }
    }
}

impl ClickerConfig {
    /// Computes the base interval in microseconds, clamped safely to >= 1_000 us (1ms)
    /// to prevent 100% CPU lockup or division-by-zero.
    pub fn base_interval_micros(&self) -> u64 {
        match self.interval_mode {
            IntervalMode::Cps => {
                let cps = self.target_cps.clamp(0.05, 1000.0);
                let us = (1_000_000.0 / cps).round() as u64;
                us.max(1_000)
            }
            IntervalMode::TimeUnits => {
                let total_ms = (self.hours as u64)
                    .saturating_mul(3_600_000)
                    .saturating_add((self.minutes as u64).saturating_mul(60_000))
                    .saturating_add((self.seconds as u64).saturating_mul(1_000))
                    .saturating_add(self.milliseconds as u64);
                total_ms.max(1).saturating_mul(1_000)
            }
        }
    }

    pub fn sanitize(&mut self) {
        if !self.target_cps.is_finite() {
            self.target_cps = 10.0;
        }
        self.target_cps = self.target_cps.clamp(0.05, 1000.0);
        self.minutes = self.minutes.min(59);
        self.seconds = self.seconds.min(59);
        self.milliseconds = self.milliseconds.min(999);
        if self.interval_mode == IntervalMode::TimeUnits
            && self.hours == 0
            && self.minutes == 0
            && self.seconds == 0
            && self.milliseconds == 0
        {
            self.milliseconds = 1;
        }
        self.repeat_count = self.repeat_count.max(1);
        self.repeat_duration_secs = self.repeat_duration_secs.max(1);
        self.humanizer.interval_jitter_ms = self.humanizer.interval_jitter_ms.min(5_000);
        self.humanizer.position_jitter_px = self.humanizer.position_jitter_px.clamp(0, 200);
        self.humanizer.min_hold_ms = self.humanizer.min_hold_ms.min(2_000);
        self.humanizer.max_hold_ms = self
            .humanizer
            .max_hold_ms
            .clamp(self.humanizer.min_hold_ms, 2_000);
    }
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub enum MacroAction {
    MouseClick {
        button: MouseButton,
        click_type: ClickType,
        use_fixed_pos: bool,
        x: i32,
        y: i32,
    },
    MouseMove {
        x: i32,
        y: i32,
    },
    KeyTap {
        vk_code: u16,
        ctrl: bool,
        alt: bool,
        shift: bool,
    },
    Wait {
        ms: u64,
    },
}

impl MacroAction {
    pub fn summary(&self) -> String {
        match self {
            MacroAction::MouseClick {
                button,
                click_type,
                use_fixed_pos,
                x,
                y,
            } => {
                if *use_fixed_pos {
                    format!("{} {} @ ({}, {})", button.label(), click_type.label(), x, y)
                } else {
                    format!("{} {} @ Cursor", button.label(), click_type.label())
                }
            }
            MacroAction::MouseMove { x, y } => format!("Move Cursor -> ({}, {})", x, y),
            MacroAction::KeyTap {
                vk_code,
                ctrl,
                alt,
                shift,
            } => {
                let mut parts = Vec::new();
                if *ctrl {
                    parts.push("Ctrl".to_string());
                }
                if *alt {
                    parts.push("Alt".to_string());
                }
                if *shift {
                    parts.push("Shift".to_string());
                }
                parts.push(vk_name(*vk_code));
                format!("Key: {}", parts.join(" + "))
            }
            MacroAction::Wait { ms } => format!("Wait {} ms", ms),
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(default)]
pub struct MacroStep {
    pub enabled: bool,
    pub action: MacroAction,
    pub delay_after_ms: u64,
}

impl Default for MacroStep {
    fn default() -> Self {
        Self {
            enabled: true,
            action: MacroAction::MouseClick {
                button: MouseButton::Left,
                click_type: ClickType::Single,
                use_fixed_pos: false,
                x: 0,
                y: 0,
            },
            delay_after_ms: 100,
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(default)]
pub struct MacroConfig {
    pub steps: Vec<MacroStep>,
    pub infinite_loop: bool,
    pub loop_count: u64,
    pub loop_delay_ms: u64,
}

impl Default for MacroConfig {
    fn default() -> Self {
        Self {
            steps: Vec::new(),
            infinite_loop: true,
            loop_count: 1,
            loop_delay_ms: 250,
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub struct HotkeyBinding {
    pub vk_code: u16,
    pub ctrl: bool,
    pub alt: bool,
    pub shift: bool,
}

impl HotkeyBinding {
    pub fn new(vk_code: u16) -> Self {
        Self {
            vk_code,
            ctrl: false,
            alt: false,
            shift: false,
        }
    }

    pub fn display(self) -> String {
        if self.vk_code == 0 {
            return "Unbound".to_string();
        }
        let mut parts = Vec::new();
        if self.ctrl {
            parts.push("Ctrl".to_string());
        }
        if self.alt {
            parts.push("Alt".to_string());
        }
        if self.shift {
            parts.push("Shift".to_string());
        }
        parts.push(vk_name(self.vk_code));
        parts.join(" + ")
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(default)]
pub struct HotkeyConfig {
    pub toggle_clicker: HotkeyBinding,
    pub pick_position: HotkeyBinding,
    pub emergency_stop: HotkeyBinding,
    pub toggle_record_macro: HotkeyBinding,
}

impl Default for HotkeyConfig {
    fn default() -> Self {
        Self {
            toggle_clicker: HotkeyBinding::new(0x75),     // F6
            pick_position: HotkeyBinding::new(0x76),      // F7
            emergency_stop: HotkeyBinding::new(0x77),     // F8
            toggle_record_macro: HotkeyBinding::new(0x78), // F9
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(default)]
pub struct SafetyConfig {
    /// Moving cursor to top-left corner (<=2, <=2) immediately stops execution
    pub corner_failsafe: bool,
    /// Keep application window above other windows
    pub always_on_top: bool,
    /// Prevent Windows from sleeping while clicker is active
    pub prevent_sleep: bool,
    /// Stop active clicker if user manually moves mouse significantly during FixedPoint mode? (optional)
    pub show_live_overlay_stats: bool,
    /// Only click when the active window title or process .exe matches (case-insensitive)
    pub window_lock_enabled: bool,
    pub window_lock_exe: String,
    pub window_lock_title: String,
    /// Play a subtle notification beep when clicker/macro finishes
    pub beep_on_finish: bool,
    /// GitHub repository in `owner/repo` format for auto-updates
    pub github_repo: String,
}

impl Default for SafetyConfig {
    fn default() -> Self {
        Self {
            corner_failsafe: true,
            always_on_top: false,
            prevent_sleep: true,
            show_live_overlay_stats: true,
            window_lock_enabled: false,
            window_lock_exe: String::new(),
            window_lock_title: String::new(),
            beep_on_finish: true,
            github_repo: "ijmalan/autoclicker".to_string(),
        }
    }
}

impl SafetyConfig {
    pub fn matches_target_app(&self, active_exe: &str, active_title: &str) -> bool {
        if !self.window_lock_enabled {
            return true;
        }
        let exe_needle = self.window_lock_exe.trim();
        let title_needle = self.window_lock_title.trim();
        if exe_needle.is_empty() && title_needle.is_empty() {
            return true;
        }
        if !exe_needle.is_empty() && active_exe.eq_ignore_ascii_case(exe_needle) {
            return true;
        }
        if !title_needle.is_empty()
            && active_title
                .to_lowercase()
                .contains(&title_needle.to_lowercase())
        {
            return true;
        }
        false
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(default)]
pub struct AppProfile {
    pub name: String,
    pub description: String,
    pub clicker: ClickerConfig,
    pub macro_cfg: MacroConfig,
    pub hotkeys: HotkeyConfig,
    pub safety: SafetyConfig,
}

impl Default for AppProfile {
    fn default() -> Self {
        Self {
            name: "Default".to_string(),
            description: "MNXMN Standard Profile".to_string(),
            clicker: ClickerConfig::default(),
            macro_cfg: MacroConfig::default(),
            hotkeys: HotkeyConfig::default(),
            safety: SafetyConfig::default(),
        }
    }
}

impl AppProfile {
    pub fn built_in_presets() -> Vec<AppProfile> {
        let mut fast = AppProfile {
            name: "MNXMN Super Cepat (20 CPS)".to_string(),
            description: "Klik kiri cepat 20 kali/detik untuk spam klik / grinding".to_string(),
            ..Default::default()
        };
        fast.clicker.target_cps = 20.0;
        fast.clicker.humanizer.enabled = false;

        let mut human = AppProfile {
            name: "MNXMN Natural / Anti-Detect (11 CPS)".to_string(),
            description: "Klik mirip tangan manusia (jeda acak + geser 3px + tahan acak)".to_string(),
            ..Default::default()
        };
        human.clicker.target_cps = 11.0;
        human.clicker.humanizer = HumanizerConfig {
            enabled: true,
            interval_jitter_ms: 22,
            position_jitter_px: 3,
            min_hold_ms: 22,
            max_hold_ms: 55,
        };

        let mut afk = AppProfile {
            name: "MNXMN Anti-AFK (Tiap 25 Detik)".to_string(),
            description: "Klik kanan pelan setiap 25 detik agar tidak kena kick AFK".to_string(),
            ..Default::default()
        };
        afk.clicker.interval_mode = IntervalMode::TimeUnits;
        afk.clicker.seconds = 25;
        afk.clicker.milliseconds = 0;
        afk.clicker.button = MouseButton::Right;

        vec![fast, human, afk]
    }
}

pub fn profiles_dir() -> PathBuf {
    if let Ok(appdata) = std::env::var("APPDATA") {
        PathBuf::from(appdata).join("MNXMN-AutoClicker").join("profiles")
    } else {
        PathBuf::from("profiles")
    }
}

pub fn sanitize_filename(name: &str) -> String {
    let cleaned: String = name
        .chars()
        .map(|c| {
            if c.is_ascii_alphanumeric() || c == '-' || c == '_' || c == ' ' {
                c
            } else {
                '_'
            }
        })
        .collect();
    let trimmed = cleaned.trim();
    if trimmed.is_empty() {
        "profile".to_string()
    } else {
        trimmed.to_string()
    }
}

pub fn save_profile_to_dir(dir: &Path, profile: &AppProfile) -> Result<PathBuf, String> {
    fs::create_dir_all(dir).map_err(|e| format!("Failed to create profiles directory: {e}"))?;
    let filename = format!("{}.json", sanitize_filename(&profile.name));
    let path = dir.join(filename);
    let json = serde_json::to_string_pretty(profile)
        .map_err(|e| format!("Failed to serialize profile: {e}"))?;
    fs::write(&path, json).map_err(|e| format!("Failed to write profile file: {e}"))?;
    Ok(path)
}

pub fn load_profile_from_path(path: &Path) -> Result<AppProfile, String> {
    let content =
        fs::read_to_string(path).map_err(|e| format!("Failed to read profile file: {e}"))?;
    let mut profile: AppProfile =
        serde_json::from_str(&content).map_err(|e| format!("Invalid profile JSON: {e}"))?;
    profile.clicker.sanitize();
    Ok(profile)
}

pub fn list_profiles_in_dir(dir: &Path) -> Vec<(String, PathBuf)> {
    let mut out = Vec::new();
    let Ok(entries) = fs::read_dir(dir) else {
        return out;
    };
    for entry in entries.flatten() {
        let path = entry.path();
        if path.extension().and_then(|s| s.to_str()) == Some("json") {
            let stem = path
                .file_stem()
                .and_then(|s| s.to_str())
                .unwrap_or("profile")
                .to_string();
            out.push((stem, path));
        }
    }
    out.sort_by(|a, b| a.0.to_lowercase().cmp(&b.0.to_lowercase()));
    out
}

/// Human-readable Win32 Virtual-Key name
pub fn vk_name(vk: u16) -> String {
    match vk {
        0 => "None".to_string(),
        0x08 => "Backspace".to_string(),
        0x09 => "Tab".to_string(),
        0x0D => "Enter".to_string(),
        0x1B => "Esc".to_string(),
        0x20 => "Space".to_string(),
        0x21 => "PageUp".to_string(),
        0x22 => "PageDown".to_string(),
        0x23 => "End".to_string(),
        0x24 => "Home".to_string(),
        0x25 => "Left".to_string(),
        0x26 => "Up".to_string(),
        0x27 => "Right".to_string(),
        0x28 => "Down".to_string(),
        0x2D => "Insert".to_string(),
        0x2E => "Delete".to_string(),
        0x30..=0x39 => format!("{}", (vk as u8) as char),
        0x41..=0x5A => format!("{}", (vk as u8) as char),
        0x60..=0x69 => format!("Numpad{}", vk - 0x60),
        0x70..=0x7B => format!("F{}", vk - 0x6F),
        0xBA => ";".to_string(),
        0xBB => "=".to_string(),
        0xBC => ",".to_string(),
        0xBD => "-".to_string(),
        0xBE => ".".to_string(),
        0xBF => "/".to_string(),
        0xC0 => "`".to_string(),
        _ => format!("VK(0x{vk:02X})"),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn cps_interval_calculation_is_safe_and_accurate() {
        let mut cfg = ClickerConfig::default();
        cfg.interval_mode = IntervalMode::Cps;
        cfg.target_cps = 10.0;
        assert_eq!(cfg.base_interval_micros(), 100_000);

        cfg.target_cps = 1000.0;
        assert_eq!(cfg.base_interval_micros(), 1_000);

        cfg.target_cps = 0.0;
        assert!(cfg.base_interval_micros() >= 1_000);

        cfg.target_cps = f64::NAN;
        cfg.sanitize();
        assert_eq!(cfg.target_cps, 10.0);
    }

    #[test]
    fn time_units_interval_never_zero() {
        let mut cfg = ClickerConfig {
            interval_mode: IntervalMode::TimeUnits,
            hours: 0,
            minutes: 0,
            seconds: 0,
            milliseconds: 0,
            ..Default::default()
        };
        cfg.sanitize();
        assert_eq!(cfg.milliseconds, 1);
        assert_eq!(cfg.base_interval_micros(), 1_000);

        cfg.seconds = 2;
        cfg.milliseconds = 500;
        assert_eq!(cfg.base_interval_micros(), 2_500_000);
    }

    #[test]
    fn profile_roundtrip_serialization() {
        let tmp = std::env::temp_dir().join("mnxmn_test_profiles");
        let _ = fs::remove_dir_all(&tmp);

        let mut profile = AppProfile::default();
        profile.name = "MNXMN/Test:Profile!".to_string();
        profile.clicker.target_cps = 25.0;

        let saved_path = save_profile_to_dir(&tmp, &profile).expect("save should succeed");
        let loaded = load_profile_from_path(&saved_path).expect("load should succeed");
        assert_eq!(loaded.clicker.target_cps, 25.0);
        assert_eq!(loaded.name, "MNXMN/Test:Profile!");

        let list = list_profiles_in_dir(&tmp);
        assert_eq!(list.len(), 1);

        let _ = fs::remove_dir_all(&tmp);
    }

    #[test]
    fn color_matching_respects_tolerance() {
        assert!(color_matches(100, 150, 200, 105, 145, 200, 10));
        assert!(!color_matches(100, 150, 200, 120, 150, 200, 10));
        assert!(color_matches(0, 0, 0, 255, 255, 255, 255));
    }

    #[test]
    fn app_lock_matches_exe_or_title() {
        let mut s = SafetyConfig::default();
        assert!(s.matches_target_app("notepad.exe", "Untitled"));

        s.window_lock_enabled = true;
        s.window_lock_exe = "RobloxPlayerBeta.exe".to_string();
        assert!(s.matches_target_app("robloxplayerbeta.exe", "Roblox"));
        assert!(!s.matches_target_app("chrome.exe", "Main Roblox di YouTube"));
    }
}
