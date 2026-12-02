use crate::config::{HotkeyBinding, HotkeyConfig};
use crate::engine::EngineShared;
use crate::platform::is_key_down;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{mpsc, Arc, Mutex};
use std::thread;
use std::time::{Duration, Instant};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum HotkeyEvent {
    ToggleClicker,
    PickPosition,
    EmergencyStop,
    ToggleRecordMacro,
    CapturedBinding(HotkeyBinding),
}

pub struct HotkeyManager {
    config: Arc<Mutex<HotkeyConfig>>,
    capture_mode: Arc<AtomicBool>,
    shutdown: Arc<AtomicBool>,
    handle: Option<thread::JoinHandle<()>>,
}

impl HotkeyManager {
    pub fn start(
        initial: HotkeyConfig,
        engine_shared: Arc<EngineShared>,
    ) -> (Self, mpsc::Receiver<HotkeyEvent>) {
        let (tx, rx) = mpsc::channel();
        let config = Arc::new(Mutex::new(initial));
        let capture_mode = Arc::new(AtomicBool::new(false));
        let shutdown = Arc::new(AtomicBool::new(false));

        let cfg_clone = Arc::clone(&config);
        let cap_clone = Arc::clone(&capture_mode);
        let shut_clone = Arc::clone(&shutdown);

        let handle = thread::spawn(move || {
            hotkey_loop(cfg_clone, cap_clone, shut_clone, engine_shared, tx);
        });

        (
            Self {
                config,
                capture_mode,
                shutdown,
                handle: Some(handle),
            },
            rx,
        )
    }

    pub fn update_config(&self, new_cfg: HotkeyConfig) {
        if let Ok(mut guard) = self.config.lock() {
            *guard = new_cfg;
        }
    }

    pub fn begin_capture(&self) {
        self.capture_mode.store(true, Ordering::Release);
    }

    pub fn cancel_capture(&self) {
        self.capture_mode.store(false, Ordering::Release);
    }

    pub fn is_capturing(&self) -> bool {
        self.capture_mode.load(Ordering::Acquire)
    }
}

impl Drop for HotkeyManager {
    fn drop(&mut self) {
        self.shutdown.store(true, Ordering::Release);
        if let Some(h) = self.handle.take() {
            let _ = h.join();
        }
    }
}

fn binding_active(b: HotkeyBinding, ignore_extra_mods: bool) -> bool {
    if b.vk_code == 0 {
        return false;
    }
    if !is_key_down(b.vk_code) {
        return false;
    }
    let ctrl_down = is_key_down(0x11);
    let alt_down = is_key_down(0x12);
    let shift_down = is_key_down(0x10);
    if ignore_extra_mods && !b.ctrl && !b.alt && !b.shift {
        // Allow F6/F8 to stop even if Shift/Ctrl is held in-game (e.g. Roblox Shift-Lock)
        return true;
    }
    ctrl_down == b.ctrl && alt_down == b.alt && shift_down == b.shift
}

fn scan_any_non_modifier_key() -> Option<u16> {
    const SKIP: &[u16] = &[0x10, 0x11, 0x12, 0xA0, 0xA1, 0xA2, 0xA3, 0xA4, 0xA5];
    for vk in 0x08u16..=0xDFu16 {
        if SKIP.contains(&vk) {
            continue;
        }
        if is_key_down(vk) {
            return Some(vk);
        }
    }
    None
}

fn hotkey_loop(
    config: Arc<Mutex<HotkeyConfig>>,
    capture_mode: Arc<AtomicBool>,
    shutdown: Arc<AtomicBool>,
    engine_shared: Arc<EngineShared>,
    tx: mpsc::Sender<HotkeyEvent>,
) {
    let mut prev_toggle = false;
    let mut prev_pick = false;
    let mut prev_stop = false;
    let mut prev_rec = false;
    let mut prev_capture_key: Option<u16> = None;
    let mut last_toggle_at = Instant::now() - Duration::from_secs(1);

    while !shutdown.load(Ordering::Acquire) {
        if capture_mode.load(Ordering::Acquire) {
            let cur = scan_any_non_modifier_key();
            if let Some(vk) = cur {
                if prev_capture_key.is_none() {
                    if vk == 0x1B {
                        capture_mode.store(false, Ordering::Release);
                    } else {
                        let binding = HotkeyBinding {
                            vk_code: vk,
                            ctrl: is_key_down(0x11),
                            alt: is_key_down(0x12),
                            shift: is_key_down(0x10),
                        };
                        capture_mode.store(false, Ordering::Release);
                        let _ = tx.send(HotkeyEvent::CapturedBinding(binding));
                    }
                }
            }
            prev_capture_key = cur;
            thread::sleep(Duration::from_millis(8));
            continue;
        }

        let cfg = config.lock().map(|g| g.clone()).unwrap_or_default();
        let is_busy = engine_shared.is_busy();

        let cur_toggle = binding_active(cfg.toggle_clicker, is_busy);
        let cur_pick = binding_active(cfg.pick_position, false);
        let cur_stop = binding_active(cfg.emergency_stop, true);
        let cur_rec = binding_active(cfg.toggle_record_macro, is_busy);

        if cur_stop && !prev_stop {
            // Stop immediately in background thread without waiting for GUI repaint
            engine_shared.request_stop();
            let _ = tx.send(HotkeyEvent::EmergencyStop);
        } else if cur_toggle && !prev_toggle {
            if last_toggle_at.elapsed() >= Duration::from_millis(160) {
                last_toggle_at = Instant::now();
                if is_busy {
                    // Stop immediately even when game is fullscreen / MNXMN window isn't repainting
                    engine_shared.request_stop();
                } else {
                    let _ = tx.send(HotkeyEvent::ToggleClicker);
                }
            }
        } else if cur_pick && !prev_pick {
            let _ = tx.send(HotkeyEvent::PickPosition);
        } else if cur_rec && !prev_rec {
            if is_busy {
                engine_shared.request_stop();
            } else {
                let _ = tx.send(HotkeyEvent::ToggleRecordMacro);
            }
        }

        prev_toggle = cur_toggle;
        prev_pick = cur_pick;
        prev_stop = cur_stop;
        prev_rec = cur_rec;

        thread::sleep(Duration::from_millis(5));
    }
}
