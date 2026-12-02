use crate::config::{
    color_matches, ClickType, ClickerConfig, ColorTriggerMode, MacroAction, MacroConfig,
    MacroStep, MouseButton, PositionMode, RepeatMode, SafetyConfig,
};
use crate::platform::{
    get_cursor_pos, get_foreground_process_name, get_foreground_window_title, get_pixel_rgb,
    is_key_down, mouse_down, mouse_up, move_mouse_abs, play_finish_beep, send_key_combo,
    set_prevent_sleep, HighResTimerGuard,
};
use std::collections::VecDeque;
use std::sync::atomic::{AtomicBool, AtomicU64, AtomicU8, AtomicUsize, Ordering};
use std::sync::{Arc, Mutex};
use std::thread;
use std::time::{Duration, Instant};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
#[repr(u8)]
pub enum EngineStatus {
    Idle = 0,
    RunningClicker = 1,
    RunningMacro = 2,
    RecordingMacro = 3,
}

impl EngineStatus {
    pub fn from_u8(v: u8) -> Self {
        match v {
            1 => EngineStatus::RunningClicker,
            2 => EngineStatus::RunningMacro,
            3 => EngineStatus::RecordingMacro,
            _ => EngineStatus::Idle,
        }
    }

    #[allow(dead_code)]
    pub fn label(self) -> &'static str {
        match self {
            EngineStatus::Idle => "SIAP",
            EngineStatus::RunningClicker => "BERJALAN",
            EngineStatus::RunningMacro => "MAKRO",
            EngineStatus::RecordingMacro => "MEREKAM",
        }
    }
}

#[derive(Debug, Clone)]
pub struct LogEntry {
    pub timestamp: String,
    pub message: String,
}

struct MouseHoldGuard {
    button: MouseButton,
    active: bool,
}

impl MouseHoldGuard {
    fn new(button: MouseButton) -> Self {
        mouse_down(button);
        Self {
            button,
            active: true,
        }
    }

    fn release(mut self) {
        if self.active {
            mouse_up(self.button);
            self.active = false;
        }
    }
}

impl Drop for MouseHoldGuard {
    fn drop(&mut self) {
        if self.active {
            mouse_up(self.button);
            self.active = false;
        }
    }
}

struct PreventSleepGuard(bool);

impl PreventSleepGuard {
    fn new(enabled: bool) -> Self {
        if enabled {
            set_prevent_sleep(true);
        }
        Self(enabled)
    }
}

impl Drop for PreventSleepGuard {
    fn drop(&mut self) {
        if self.0 {
            set_prevent_sleep(false);
        }
    }
}

pub struct EngineShared {
    status: AtomicU8,
    stop_flag: AtomicBool,
    pub paused_by_window: AtomicBool,
    pub total_clicks: AtomicU64,
    pub elapsed_ms: AtomicU64,
    pub actual_cps_x100: AtomicU64,
    pub current_macro_step: AtomicUsize,
    pub logs: Mutex<VecDeque<LogEntry>>,
    pub recorded_macro: Mutex<Option<Vec<MacroStep>>>,
}

impl EngineShared {
    pub fn new() -> Arc<Self> {
        Arc::new(Self {
            status: AtomicU8::new(EngineStatus::Idle as u8),
            stop_flag: AtomicBool::new(false),
            paused_by_window: AtomicBool::new(false),
            total_clicks: AtomicU64::new(0),
            elapsed_ms: AtomicU64::new(0),
            actual_cps_x100: AtomicU64::new(0),
            current_macro_step: AtomicUsize::new(0),
            logs: Mutex::new(VecDeque::with_capacity(200)),
            recorded_macro: Mutex::new(None),
        })
    }

    pub fn status(&self) -> EngineStatus {
        EngineStatus::from_u8(self.status.load(Ordering::Acquire))
    }

    pub fn is_busy(&self) -> bool {
        self.status() != EngineStatus::Idle
    }

    pub fn request_stop(&self) {
        self.stop_flag.store(true, Ordering::Release);
    }

    pub fn log(&self, msg: impl Into<String>) {
        let now = format_uptime_or_clock();
        if let Ok(mut logs) = self.logs.lock() {
            if logs.len() >= 150 {
                logs.pop_front();
            }
            logs.push_back(LogEntry {
                timestamp: now,
                message: msg.into(),
            });
        }
    }
}

fn format_uptime_or_clock() -> String {
    // Simple HH:MM:SS from system time UTC/local-free deterministic format
    use std::time::{SystemTime, UNIX_EPOCH};
    let secs = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_secs())
        .unwrap_or(0);
    let h = (secs / 3600) % 24;
    let m = (secs / 60) % 60;
    let s = secs % 60;
    format!("{h:02}:{m:02}:{s:02} UTC")
}

pub struct ClickerEngine {
    pub shared: Arc<EngineShared>,
    worker: Mutex<Option<thread::JoinHandle<()>>>,
}

impl ClickerEngine {
    pub fn new() -> Self {
        let shared = EngineShared::new();
        shared.log("MNXMN Auto Clicker engine initialized.");
        Self {
            shared,
            worker: Mutex::new(None),
        }
    }

    pub fn stop(&self) {
        self.shared.request_stop();
        if let Ok(mut guard) = self.worker.lock() {
            if let Some(handle) = guard.take() {
                let _ = handle.join();
            }
        }
        self.shared
            .status
            .store(EngineStatus::Idle as u8, Ordering::Release);
    }

    fn join_previous_if_finished(&self) {
        if let Ok(mut guard) = self.worker.lock() {
            if let Some(handle) = guard.take() {
                if handle.is_finished() {
                    let _ = handle.join();
                } else {
                    *guard = Some(handle);
                }
            }
        }
    }

    pub fn start_clicker(&self, mut cfg: ClickerConfig, safety: SafetyConfig) {
        self.join_previous_if_finished();
        if self.shared.is_busy() {
            return;
        }
        cfg.sanitize();
        self.shared.stop_flag.store(false, Ordering::Release);
        self.shared.total_clicks.store(0, Ordering::Release);
        self.shared.elapsed_ms.store(0, Ordering::Release);
        self.shared.actual_cps_x100.store(0, Ordering::Release);
        self.shared
            .status
            .store(EngineStatus::RunningClicker as u8, Ordering::Release);

        let shared = Arc::clone(&self.shared);
        let handle = thread::spawn(move || {
            run_clicker_loop(shared, cfg, safety);
        });
        if let Ok(mut guard) = self.worker.lock() {
            *guard = Some(handle);
        }
    }

    pub fn start_macro(&self, cfg: MacroConfig, safety: SafetyConfig) {
        self.join_previous_if_finished();
        if self.shared.is_busy() {
            return;
        }
        if cfg.steps.iter().all(|s| !s.enabled) {
            self.shared
                .log("Cannot start macro: no enabled steps in sequence.");
            return;
        }
        self.shared.stop_flag.store(false, Ordering::Release);
        self.shared.total_clicks.store(0, Ordering::Release);
        self.shared.elapsed_ms.store(0, Ordering::Release);
        self.shared.actual_cps_x100.store(0, Ordering::Release);
        self.shared.current_macro_step.store(0, Ordering::Release);
        self.shared
            .status
            .store(EngineStatus::RunningMacro as u8, Ordering::Release);

        let shared = Arc::clone(&self.shared);
        let handle = thread::spawn(move || {
            run_macro_loop(shared, cfg, safety);
        });
        if let Ok(mut guard) = self.worker.lock() {
            *guard = Some(handle);
        }
    }

    pub fn start_recording(&self, safety: SafetyConfig) {
        self.join_previous_if_finished();
        if self.shared.is_busy() {
            return;
        }
        self.shared.stop_flag.store(false, Ordering::Release);
        self.shared
            .status
            .store(EngineStatus::RecordingMacro as u8, Ordering::Release);

        let shared = Arc::clone(&self.shared);
        let handle = thread::spawn(move || {
            run_macro_recorder(shared, safety);
        });
        if let Ok(mut guard) = self.worker.lock() {
            *guard = Some(handle);
        }
    }
}

impl Drop for ClickerEngine {
    fn drop(&mut self) {
        self.stop();
    }
}

fn is_target_window_focused(safety: &SafetyConfig) -> bool {
    if !safety.window_lock_enabled {
        return true;
    }
    let exe = get_foreground_process_name();
    let title = get_foreground_window_title();
    safety.matches_target_app(&exe, &title)
}

/// Waits while target window is not focused. Returns `true` if stopped.
fn wait_for_target_window(shared: &EngineShared, safety: &SafetyConfig) -> bool {
    if is_target_window_focused(safety) {
        shared.paused_by_window.store(false, Ordering::Release);
        return false;
    }
    shared.paused_by_window.store(true, Ordering::Release);
    while !is_target_window_focused(safety) {
        if precise_sleep(shared, Duration::from_millis(40), safety) {
            shared.paused_by_window.store(false, Ordering::Release);
            return true;
        }
    }
    shared.paused_by_window.store(false, Ordering::Release);
    false
}

/// Waits until Color Trigger condition is met. Returns `true` if stopped or duration expired.
fn wait_for_color_trigger(
    shared: &EngineShared,
    cfg: &ClickerConfig,
    safety: &SafetyConfig,
    start_time: Instant,
) -> bool {
    if !cfg.color_trigger.enabled {
        return false;
    }
    loop {
        if shared.stop_flag.load(Ordering::Acquire) || check_corner_failsafe(shared, safety) {
            return true;
        }
        if cfg.repeat_mode == RepeatMode::DurationSecs
            && start_time.elapsed().as_secs() >= cfg.repeat_duration_secs
        {
            return true;
        }
        if wait_for_target_window(shared, safety) {
            return true;
        }
        if let Some((r, g, b)) = get_pixel_rgb(cfg.color_trigger.watch_x, cfg.color_trigger.watch_y)
        {
            let matched = color_matches(
                r,
                g,
                b,
                cfg.color_trigger.target_r,
                cfg.color_trigger.target_g,
                cfg.color_trigger.target_b,
                cfg.color_trigger.tolerance,
            );
            let should_click = match cfg.color_trigger.mode {
                ColorTriggerMode::MatchColor => matched,
                ColorTriggerMode::OnColorChange => !matched,
            };
            if should_click {
                return false;
            }
        }
        if precise_sleep(shared, Duration::from_millis(15), safety) {
            return true;
        }
    }
}

fn check_corner_failsafe(shared: &EngineShared, safety: &SafetyConfig) -> bool {
    if !safety.corner_failsafe {
        return false;
    }
    let (x, y) = get_cursor_pos();
    if x <= 2 && y <= 2 {
        shared.request_stop();
        shared.log("Failsafe pojok (0,0) aktif! Auto Clicker dihentikan.");
        return true;
    }
    false
}

/// High-precision interruptible sleep that checks `stop_flag` and corner failsafe.
/// Returns `true` if interrupted/stopped early.
fn precise_sleep(shared: &EngineShared, duration: Duration, safety: &SafetyConfig) -> bool {
    if duration.is_zero() {
        return shared.stop_flag.load(Ordering::Acquire) || check_corner_failsafe(shared, safety);
    }
    let deadline = Instant::now() + duration;
    loop {
        if shared.stop_flag.load(Ordering::Acquire) || check_corner_failsafe(shared, safety) {
            return true;
        }
        let now = Instant::now();
        if now >= deadline {
            return false;
        }
        let remaining = deadline - now;
        if remaining > Duration::from_millis(12) {
            thread::sleep(Duration::from_millis(8));
        } else if remaining > Duration::from_micros(1_500) {
            thread::sleep(Duration::from_millis(1));
        } else {
            // Short spin-wait for sub-millisecond CPS accuracy
            std::hint::spin_loop();
        }
    }
}

fn compute_target_pos(
    position_mode: PositionMode,
    fixed_x: i32,
    fixed_y: i32,
    jitter_px: i32,
) -> Option<(i32, i32)> {
    match position_mode {
        PositionMode::CurrentCursor => {
            if jitter_px > 0 {
                let (cx, cy) = get_cursor_pos();
                let dx = fastrand::i32(-jitter_px..=jitter_px);
                let dy = fastrand::i32(-jitter_px..=jitter_px);
                Some((cx.saturating_add(dx), cy.saturating_add(dy)))
            } else {
                None
            }
        }
        PositionMode::FixedPoint => {
            if jitter_px > 0 {
                let dx = fastrand::i32(-jitter_px..=jitter_px);
                let dy = fastrand::i32(-jitter_px..=jitter_px);
                Some((fixed_x.saturating_add(dx), fixed_y.saturating_add(dy)))
            } else {
                Some((fixed_x, fixed_y))
            }
        }
    }
}

fn perform_click_sequence(
    shared: &EngineShared,
    button: MouseButton,
    click_type: ClickType,
    pos: Option<(i32, i32)>,
    hold_ms: u64,
    safety: &SafetyConfig,
) -> bool {
    if let Some((x, y)) = pos {
        move_mouse_abs(x, y);
    }
    let repeat_tap = match click_type {
        ClickType::Single => 1,
        ClickType::Double => 2,
        ClickType::Triple => 3,
        ClickType::Hold => 1,
    };

    for i in 0..repeat_tap {
        if shared.stop_flag.load(Ordering::Acquire) {
            return true;
        }
        let guard = MouseHoldGuard::new(button);
        if hold_ms > 0 {
            if precise_sleep(shared, Duration::from_millis(hold_ms), safety) {
                guard.release();
                return true;
            }
        }
        guard.release();
        if i + 1 < repeat_tap {
            if precise_sleep(shared, Duration::from_millis(28), safety) {
                return true;
            }
        }
    }
    false
}

fn run_clicker_loop(shared: Arc<EngineShared>, cfg: ClickerConfig, safety: SafetyConfig) {
    let _timer = HighResTimerGuard::new();
    let _sleep_guard = PreventSleepGuard::new(safety.prevent_sleep);

    shared.log(format!(
        "Memulai {} ({}).",
        cfg.button.label(),
        cfg.click_type.label()
    ));

    if cfg.start_delay_ms > 0 {
        if precise_sleep(&shared, Duration::from_millis(cfg.start_delay_ms), &safety) {
            shared
                .status
                .store(EngineStatus::Idle as u8, Ordering::Release);
            shared.log("Clicker cancelled during start delay.");
            return;
        }
    }

    let start_time = Instant::now();

    if cfg.click_type == ClickType::Hold {
        if let Some((x, y)) = compute_target_pos(
            cfg.position_mode,
            cfg.fixed_x,
            cfg.fixed_y,
            if cfg.humanizer.enabled {
                cfg.humanizer.position_jitter_px
            } else {
                0
            },
        ) {
            move_mouse_abs(x, y);
        }
        let guard = MouseHoldGuard::new(cfg.button);
        shared.total_clicks.store(1, Ordering::Release);
        loop {
            let elapsed = start_time.elapsed();
            shared
                .elapsed_ms
                .store(elapsed.as_millis() as u64, Ordering::Release);
            if cfg.repeat_mode == RepeatMode::DurationSecs
                && elapsed.as_secs() >= cfg.repeat_duration_secs
            {
                break;
            }
            if precise_sleep(&shared, Duration::from_millis(20), &safety) {
                break;
            }
        }
        guard.release();
        shared
            .status
            .store(EngineStatus::Idle as u8, Ordering::Release);
        shared.log("Hold click released and stopped.");
        return;
    }

    let base_us = cfg.base_interval_micros();
    let mut clicks_done: u64 = 0;

    loop {
        if shared.stop_flag.load(Ordering::Acquire) || check_corner_failsafe(&shared, &safety) {
            break;
        }

        let elapsed = start_time.elapsed();
        shared
            .elapsed_ms
            .store(elapsed.as_millis() as u64, Ordering::Release);

        match cfg.repeat_mode {
            RepeatMode::Infinite => {}
            RepeatMode::Count => {
                if clicks_done >= cfg.repeat_count {
                    break;
                }
            }
            RepeatMode::DurationSecs => {
                if elapsed.as_secs() >= cfg.repeat_duration_secs {
                    break;
                }
            }
        }

        if wait_for_target_window(&shared, &safety) {
            break;
        }
        if wait_for_color_trigger(&shared, &cfg, &safety, start_time) {
            break;
        }

        let pos_jitter = if cfg.humanizer.enabled {
            cfg.humanizer.position_jitter_px
        } else {
            0
        };
        let hold_ms = if cfg.humanizer.enabled && cfg.humanizer.max_hold_ms > 0 {
            let min_h = cfg.humanizer.min_hold_ms;
            let max_h = cfg.humanizer.max_hold_ms.max(min_h);
            if min_h == max_h {
                min_h
            } else {
                fastrand::u64(min_h..=max_h)
            }
        } else {
            0
        };

        let pos = compute_target_pos(cfg.position_mode, cfg.fixed_x, cfg.fixed_y, pos_jitter);
        if perform_click_sequence(&shared, cfg.button, cfg.click_type, pos, hold_ms, &safety) {
            break;
        }

        clicks_done += 1;
        shared.total_clicks.store(clicks_done, Ordering::Release);

        let total_secs = start_time.elapsed().as_secs_f64();
        if total_secs > 0.05 {
            let cps_x100 = ((clicks_done as f64 / total_secs) * 100.0).round() as u64;
            shared.actual_cps_x100.store(cps_x100, Ordering::Release);
        }

        let mut wait_us = base_us;
        if cfg.humanizer.enabled && cfg.humanizer.interval_jitter_ms > 0 {
            let jitter_us = (cfg.humanizer.interval_jitter_ms as i64) * 1_000;
            let delta = fastrand::i64(-jitter_us..=jitter_us);
            wait_us = (base_us as i64 + delta).max(1_000) as u64;
        }

        // Subtract hold_ms from wait_us so CPS remains accurate when humanizer hold is enabled
        let hold_us = hold_ms.saturating_mul(1_000);
        let remaining_us = wait_us.saturating_sub(hold_us);

        if precise_sleep(&shared, Duration::from_micros(remaining_us), &safety) {
            break;
        }
    }

    shared.paused_by_window.store(false, Ordering::Release);
    shared
        .elapsed_ms
        .store(start_time.elapsed().as_millis() as u64, Ordering::Release);
    shared
        .status
        .store(EngineStatus::Idle as u8, Ordering::Release);
    if safety.beep_on_finish {
        play_finish_beep();
    }
    shared.log(format!("Clicker berhenti. Total klik: {clicks_done}."));
}

fn run_macro_loop(shared: Arc<EngineShared>, cfg: MacroConfig, safety: SafetyConfig) {
    let _timer = HighResTimerGuard::new();
    let _sleep_guard = PreventSleepGuard::new(safety.prevent_sleep);

    shared.log(format!(
        "Started macro sequence ({} steps).",
        cfg.steps.len()
    ));

    let start_time = Instant::now();
    let mut actions_done: u64 = 0;
    let mut loop_idx: u64 = 0;

    'outer: loop {
        if !cfg.infinite_loop && loop_idx >= cfg.loop_count.max(1) {
            break;
        }
        for (idx, step) in cfg.steps.iter().enumerate() {
            if shared.stop_flag.load(Ordering::Acquire) || check_corner_failsafe(&shared, &safety) {
                break 'outer;
            }
            if !step.enabled {
                continue;
            }
            if wait_for_target_window(&shared, &safety) {
                break 'outer;
            }
            shared.current_macro_step.store(idx, Ordering::Release);
            shared.elapsed_ms.store(
                start_time.elapsed().as_millis() as u64,
                Ordering::Release,
            );

            match step.action {
                MacroAction::MouseClick {
                    button,
                    click_type,
                    use_fixed_pos,
                    x,
                    y,
                } => {
                    let pos = if use_fixed_pos { Some((x, y)) } else { None };
                    if perform_click_sequence(&shared, button, click_type, pos, 15, &safety) {
                        break 'outer;
                    }
                    actions_done += 1;
                    shared.total_clicks.store(actions_done, Ordering::Release);
                }
                MacroAction::MouseMove { x, y } => {
                    move_mouse_abs(x, y);
                }
                MacroAction::KeyTap {
                    vk_code,
                    ctrl,
                    alt,
                    shift,
                } => {
                    send_key_combo(vk_code, ctrl, alt, shift);
                    actions_done += 1;
                    shared.total_clicks.store(actions_done, Ordering::Release);
                }
                MacroAction::Wait { ms } => {
                    if precise_sleep(&shared, Duration::from_millis(ms), &safety) {
                        break 'outer;
                    }
                }
            }

            if step.delay_after_ms > 0 {
                if precise_sleep(&shared, Duration::from_millis(step.delay_after_ms), &safety) {
                    break 'outer;
                }
            }
        }

        loop_idx += 1;
        if (cfg.infinite_loop || loop_idx < cfg.loop_count.max(1)) && cfg.loop_delay_ms > 0 {
            if precise_sleep(&shared, Duration::from_millis(cfg.loop_delay_ms), &safety) {
                break 'outer;
            }
        }
    }

    shared.paused_by_window.store(false, Ordering::Release);
    shared
        .elapsed_ms
        .store(start_time.elapsed().as_millis() as u64, Ordering::Release);
    shared
        .status
        .store(EngineStatus::Idle as u8, Ordering::Release);
    if safety.beep_on_finish {
        play_finish_beep();
    }
    shared.log(format!(
        "Makro selesai setelah {loop_idx} putaran, {actions_done} aksi."
    ));
}

fn run_macro_recorder(shared: Arc<EngineShared>, safety: SafetyConfig) {
    shared.log("Macro recording started! Click anywhere, press F9 (or Stop) to finish.");
    // 350ms grace period so clicking the "Record" button itself isn't recorded
    if precise_sleep(&shared, Duration::from_millis(350), &safety) {
        shared
            .status
            .store(EngineStatus::Idle as u8, Ordering::Release);
        return;
    }

    let mut steps: Vec<MacroStep> = Vec::new();
    let mut prev_l = is_key_down(0x01);
    let mut prev_r = is_key_down(0x02);
    let mut prev_m = is_key_down(0x04);
    let mut last_event = Instant::now();
    let start_time = Instant::now();

    loop {
        if shared.stop_flag.load(Ordering::Acquire) {
            break;
        }
        shared.elapsed_ms.store(
            start_time.elapsed().as_millis() as u64,
            Ordering::Release,
        );

        let cur_l = is_key_down(0x01);
        let cur_r = is_key_down(0x02);
        let cur_m = is_key_down(0x04);

        let triggered_btn = if cur_l && !prev_l {
            Some(MouseButton::Left)
        } else if cur_r && !prev_r {
            Some(MouseButton::Right)
        } else if cur_m && !prev_m {
            Some(MouseButton::Middle)
        } else {
            None
        };

        prev_l = cur_l;
        prev_r = cur_r;
        prev_m = cur_m;

        if let Some(btn) = triggered_btn {
            let delta_ms = last_event.elapsed().as_millis() as u64;
            last_event = Instant::now();

            if let Some(last_step) = steps.last_mut() {
                last_step.delay_after_ms = delta_ms.clamp(10, 60_000);
            }

            let (x, y) = get_cursor_pos();
            steps.push(MacroStep {
                enabled: true,
                action: MacroAction::MouseClick {
                    button: btn,
                    click_type: ClickType::Single,
                    use_fixed_pos: true,
                    x,
                    y,
                },
                delay_after_ms: 100,
            });
            shared
                .total_clicks
                .store(steps.len() as u64, Ordering::Release);
        }

        thread::sleep(Duration::from_millis(8));
    }

    let count = steps.len();
    if let Ok(mut slot) = shared.recorded_macro.lock() {
        *slot = Some(steps);
    }
    shared
        .status
        .store(EngineStatus::Idle as u8, Ordering::Release);
    shared.log(format!("Macro recording finished: {count} step(s) captured."));
}
