use crate::config::{
    list_profiles_in_dir, load_profile_from_path, profiles_dir, save_profile_to_dir, AppProfile,
    ClickType, ColorTriggerMode, HotkeyBinding, IntervalMode, MacroAction, MacroStep, MouseButton,
    PositionMode, RepeatMode,
};
use crate::engine::{ClickerEngine, EngineStatus};
use crate::hotkeys::{HotkeyEvent, HotkeyManager};
use crate::platform::{
    get_cursor_pos, get_foreground_process_name, get_foreground_window_title, get_pixel_rgb,
};
use crate::updater::{
    check_latest_release, current_version, download_and_apply_update, ReleaseInfo, GITHUB_REPO,
};
use eframe::egui::{self, Color32, RichText, Rounding, Stroke, Vec2, ViewportCommand};
use std::path::PathBuf;
use std::sync::atomic::Ordering;
use std::sync::mpsc;
use std::time::{Duration, Instant};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum ActiveTab {
    QuickClicker,
    MacroSequence,
    Profiles,
    SettingsAndLogs,
    Tutorial,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum RebindTarget {
    ToggleClicker,
    PickPosition,
    EmergencyStop,
    ToggleRecordMacro,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum CountdownAction {
    PickClickerPos,
    PickColorPixel,
    PickWindowLock,
}

struct NewStepDraft {
    kind: u8, // 0=Click, 1=Move, 2=Key, 3=Wait
    button: MouseButton,
    click_type: ClickType,
    use_fixed_pos: bool,
    x: i32,
    y: i32,
    vk_code: u16,
    ctrl: bool,
    alt: bool,
    shift: bool,
    wait_ms: u64,
    delay_after_ms: u64,
}

impl Default for NewStepDraft {
    fn default() -> Self {
        Self {
            kind: 0,
            button: MouseButton::Left,
            click_type: ClickType::Single,
            use_fixed_pos: false,
            x: 0,
            y: 0,
            vk_code: 0x20, // Space
            ctrl: false,
            alt: false,
            shift: false,
            wait_ms: 500,
            delay_after_ms: 100,
        }
    }
}

pub struct MnxmnApp {
    profile: AppProfile,
    engine: ClickerEngine,
    hotkeys: HotkeyManager,
    hotkey_rx: mpsc::Receiver<HotkeyEvent>,
    active_tab: ActiveTab,
    saved_profiles: Vec<(String, PathBuf)>,
    rebind_target: Option<RebindTarget>,
    countdown: Option<(CountdownAction, Instant)>,
    new_step: NewStepDraft,
    status_banner: Option<(String, bool)>,
    last_always_on_top: bool,
    logo_texture: Option<egui::TextureHandle>,
    update_rx: Option<mpsc::Receiver<Result<ReleaseInfo, String>>>,
    update_dl_rx: Option<mpsc::Receiver<Result<(), String>>>,
    update_info: Option<ReleaseInfo>,
    update_status: Option<String>,
    show_update_modal: bool,
}

impl MnxmnApp {
    pub fn new(cc: &eframe::CreationContext<'_>) -> Self {
        configure_mnxmn_theme(&cc.egui_ctx);

        let profile = AppProfile::default();
        let engine = ClickerEngine::new();
        let (hotkeys, hotkey_rx) =
            HotkeyManager::start(profile.hotkeys.clone(), std::sync::Arc::clone(&engine.shared));
        let saved_profiles = list_profiles_in_dir(&profiles_dir());
        let logo_texture = load_logo_texture(&cc.egui_ctx);

        let (upd_tx, upd_rx) = mpsc::channel();
        std::thread::spawn(move || {
            let _ = upd_tx.send(check_latest_release(GITHUB_REPO));
        });

        Self {
            last_always_on_top: profile.safety.always_on_top,
            profile,
            engine,
            hotkeys,
            hotkey_rx,
            active_tab: ActiveTab::QuickClicker,
            saved_profiles,
            rebind_target: None,
            countdown: None,
            new_step: NewStepDraft::default(),
            status_banner: None,
            logo_texture,
            update_rx: Some(upd_rx),
            update_dl_rx: None,
            update_info: None,
            update_status: None,
            show_update_modal: false,
        }
    }

    fn set_banner(&mut self, msg: impl Into<String>, is_error: bool) {
        self.status_banner = Some((msg.into(), is_error));
    }

    fn toggle_clicker_or_macro(&mut self) {
        match self.engine.shared.status() {
            EngineStatus::Idle => {
                if self.active_tab == ActiveTab::MacroSequence
                    && !self.profile.macro_cfg.steps.is_empty()
                {
                    self.engine
                        .start_macro(self.profile.macro_cfg.clone(), self.profile.safety.clone());
                } else {
                    self.engine
                        .start_clicker(self.profile.clicker.clone(), self.profile.safety.clone());
                }
            }
            EngineStatus::RunningClicker
            | EngineStatus::RunningMacro
            | EngineStatus::RecordingMacro => {
                self.engine.stop();
            }
        }
    }

    fn capture_current_cursor(&mut self) {
        let (x, y) = get_cursor_pos();
        self.profile.clicker.position_mode = PositionMode::FixedPoint;
        self.profile.clicker.fixed_x = x;
        self.profile.clicker.fixed_y = y;
        self.new_step.x = x;
        self.new_step.y = y;
        self.engine
            .shared
            .log(format!("Posisi kursor disimpan: ({x}, {y})."));
        self.set_banner(format!("Posisi kursor tersimpan: ({x}, {y})"), false);
    }

    fn capture_color_pixel(&mut self) {
        let (x, y) = get_cursor_pos();
        self.profile.clicker.color_trigger.watch_x = x;
        self.profile.clicker.color_trigger.watch_y = y;
        if let Some((r, g, b)) = get_pixel_rgb(x, y) {
            self.profile.clicker.color_trigger.target_r = r;
            self.profile.clicker.color_trigger.target_g = g;
            self.profile.clicker.color_trigger.target_b = b;
            self.profile.clicker.color_trigger.enabled = true;
            self.engine
                .shared
                .log(format!("Warna pixel diambil di ({x}, {y}): RGB({r}, {g}, {b})"));
            self.set_banner(
                format!("Warna diambil di ({x}, {y}): RGB({r}, {g}, {b})"),
                false,
            );
        } else {
            self.set_banner("Gagal membaca warna pixel di posisi tersebut.", true);
        }
    }

    fn capture_window_lock(&mut self) {
        let exe = get_foreground_process_name();
        let title = get_foreground_window_title();
        if exe.trim().is_empty() && title.trim().is_empty() {
            self.set_banner("Tidak ada aplikasi aktif yang terdeteksi.", true);
        } else {
            self.profile.safety.window_lock_enabled = true;
            if !exe.trim().is_empty() {
                self.profile.safety.window_lock_exe = exe.clone();
                self.profile.safety.window_lock_title.clear();
                self.engine
                    .shared
                    .log(format!("Kunci Aplikasi aktif ke proses: {exe}"));
                self.set_banner(format!("Terkunci khusus ke aplikasi: {exe}"), false);
            } else {
                self.profile.safety.window_lock_exe.clear();
                self.profile.safety.window_lock_title = title.clone();
                self.engine
                    .shared
                    .log(format!("Kunci Jendela aktif ke: \"{title}\""));
                self.set_banner(format!("Terkunci ke jendela: \"{title}\""), false);
            }
        }
    }

    fn process_events(&mut self, ctx: &egui::Context) {
        if self.profile.safety.always_on_top != self.last_always_on_top {
            self.last_always_on_top = self.profile.safety.always_on_top;
            let level = if self.profile.safety.always_on_top {
                egui::WindowLevel::AlwaysOnTop
            } else {
                egui::WindowLevel::Normal
            };
            ctx.send_viewport_cmd(ViewportCommand::WindowLevel(level));
        }

        if let Some((action, deadline)) = self.countdown {
            if Instant::now() >= deadline {
                self.countdown = None;
                match action {
                    CountdownAction::PickClickerPos => self.capture_current_cursor(),
                    CountdownAction::PickColorPixel => self.capture_color_pixel(),
                    CountdownAction::PickWindowLock => self.capture_window_lock(),
                }
            }
        }

        if self.engine.shared.status() == EngineStatus::Idle {
            let maybe_steps = self
                .engine
                .shared
                .recorded_macro
                .lock()
                .ok()
                .and_then(|mut slot| slot.take());
            if let Some(steps) = maybe_steps {
                let count = steps.len();
                self.profile.macro_cfg.steps = steps;
                self.active_tab = ActiveTab::MacroSequence;
                self.set_banner(format!("Berhasil merekam {count} langkah makro."), false);
            }
        }

        while let Ok(ev) = self.hotkey_rx.try_recv() {
            match ev {
                HotkeyEvent::EmergencyStop => {
                    self.engine.stop();
                    self.engine.shared.log("Tombol Darurat (Emergency Stop) ditekan.");
                    self.set_banner("Berhenti Darurat diaktifkan!", false);
                }
                HotkeyEvent::ToggleClicker => {
                    self.toggle_clicker_or_macro();
                }
                HotkeyEvent::PickPosition => {
                    self.capture_current_cursor();
                }
                HotkeyEvent::ToggleRecordMacro => {
                    if self.engine.shared.status() == EngineStatus::RecordingMacro {
                        self.engine.stop();
                    } else if self.engine.shared.status() == EngineStatus::Idle {
                        self.engine.start_recording(self.profile.safety.clone());
                    }
                }
                HotkeyEvent::CapturedBinding(binding) => {
                    if let Some(target) = self.rebind_target.take() {
                        match target {
                            RebindTarget::ToggleClicker => {
                                self.profile.hotkeys.toggle_clicker = binding;
                            }
                            RebindTarget::PickPosition => {
                                self.profile.hotkeys.pick_position = binding;
                            }
                            RebindTarget::EmergencyStop => {
                                self.profile.hotkeys.emergency_stop = binding;
                            }
                            RebindTarget::ToggleRecordMacro => {
                                self.profile.hotkeys.toggle_record_macro = binding;
                            }
                        }
                        self.hotkeys.update_config(self.profile.hotkeys.clone());
                        self.set_banner(
                            format!("Tombol cepat diubah ke {}", binding.display()),
                            false,
                        );
                    }
                }
            }
        }

        if self.rebind_target.is_some() && !self.hotkeys.is_capturing() {
            self.rebind_target = None;
        }

        if let Some(rx) = &self.update_rx {
            if let Ok(res) = rx.try_recv() {
                self.update_rx = None;
                match res {
                    Ok(info) => {
                        if info.is_newer {
                            self.update_status =
                                Some(format!("Versi baru tersedia: {}", info.tag_name));
                            self.show_update_modal = true;
                        } else {
                            self.update_status = Some(format!(
                                "Sudah versi terbaru (v{}).",
                                current_version()
                            ));
                        }
                        self.update_info = Some(info);
                    }
                    Err(e) => {
                        self.update_status = Some(format!("Gagal cek update: {e}"));
                    }
                }
            }
        }

        if let Some(rx) = &self.update_dl_rx {
            if let Ok(res) = rx.try_recv() {
                self.update_dl_rx = None;
                if let Err(e) = res {
                    self.show_update_modal = false;
                    self.set_banner(e, true);
                }
            }
        }
    }

    fn start_update_download(&mut self, url: String) {
        if self.update_dl_rx.is_some() {
            return;
        }
        let (tx, rx) = mpsc::channel();
        self.update_dl_rx = Some(rx);
        std::thread::spawn(move || {
            let _ = tx.send(download_and_apply_update(&url));
        });
    }
}

impl eframe::App for MnxmnApp {
    fn update(&mut self, ctx: &egui::Context, _frame: &mut eframe::Frame) {
        self.process_events(ctx);
        ctx.request_repaint_after(Duration::from_millis(50));

        let status = self.engine.shared.status();
        let is_idle = status == EngineStatus::Idle;
        let paused_by_win = self.engine.shared.paused_by_window.load(Ordering::Relaxed);

        egui::TopBottomPanel::top("mnxmn_titlebar")
            .frame(
                egui::Frame::none()
                    .fill(Color32::from_rgb(11, 14, 20))
                    .inner_margin(egui::Margin::symmetric(12.0, 6.0))
                    .stroke(Stroke::new(1.0_f32, Color32::from_rgb(26, 33, 46))),
            )
            .show(ctx, |ui| {
                let is_maximized = ctx.input(|i| i.viewport().maximized.unwrap_or(false));
                let titlebar_rect = ui.max_rect();
                let drag_resp = ui.interact(
                    titlebar_rect,
                    ui.id().with("titlebar_drag"),
                    egui::Sense::click_and_drag(),
                );
                if drag_resp.drag_started() {
                    ctx.send_viewport_cmd(ViewportCommand::StartDrag);
                }
                if drag_resp.double_clicked() {
                    ctx.send_viewport_cmd(ViewportCommand::Maximized(!is_maximized));
                }

                ui.horizontal(|ui| {
                    if let Some(tex) = &self.logo_texture {
                        ui.add(egui::Image::new(tex).fit_to_exact_size(Vec2::new(18.0, 18.0)));
                        ui.add_space(4.0);
                    }
                    ui.label(
                        RichText::new("MNXMN Auto Clicker")
                            .size(12.0)
                            .strong()
                            .color(Color32::from_rgb(203, 213, 225)),
                    );

                    ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                        let (close_rect, close_resp) =
                            ui.allocate_exact_size(Vec2::new(28.0, 22.0), egui::Sense::click());
                        if close_resp.hovered() {
                            ui.painter().rect_filled(
                                close_resp.rect,
                                Rounding::same(4.0),
                                Color32::from_rgb(200, 45, 60),
                            );
                        }
                        let c = close_rect.center();
                        let stroke_col = if close_resp.hovered() {
                            Color32::WHITE
                        } else {
                            Color32::from_rgb(203, 213, 225)
                        };
                        let r = 4.5_f32;
                        ui.painter().line_segment(
                            [c + Vec2::new(-r, -r), c + Vec2::new(r, r)],
                            Stroke::new(1.5_f32, stroke_col),
                        );
                        ui.painter().line_segment(
                            [c + Vec2::new(-r, r), c + Vec2::new(r, -r)],
                            Stroke::new(1.5_f32, stroke_col),
                        );
                        if close_resp.on_hover_text("Tutup Aplikasi").clicked() {
                            ctx.send_viewport_cmd(ViewportCommand::Close);
                        }

                        let (max_rect, max_resp) =
                            ui.allocate_exact_size(Vec2::new(28.0, 22.0), egui::Sense::click());
                        if max_resp.hovered() {
                            ui.painter().rect_filled(
                                max_resp.rect,
                                Rounding::same(4.0),
                                Color32::from_rgb(38, 47, 65),
                            );
                        }
                        let mc = max_rect.center();
                        ui.painter().rect_stroke(
                            egui::Rect::from_center_size(mc, Vec2::new(9.0, 9.0)),
                            Rounding::same(1.0),
                            Stroke::new(1.4_f32, Color32::from_rgb(203, 213, 225)),
                        );
                        if max_resp.on_hover_text("Perbesar / Kembalikan").clicked() {
                            ctx.send_viewport_cmd(ViewportCommand::Maximized(!is_maximized));
                        }

                        let (min_rect, min_resp) =
                            ui.allocate_exact_size(Vec2::new(28.0, 22.0), egui::Sense::click());
                        if min_resp.hovered() {
                            ui.painter().rect_filled(
                                min_resp.rect,
                                Rounding::same(4.0),
                                Color32::from_rgb(38, 47, 65),
                            );
                        }
                        let mnc = min_rect.center();
                        ui.painter().line_segment(
                            [mnc + Vec2::new(-4.5, 0.0), mnc + Vec2::new(4.5, 0.0)],
                            Stroke::new(1.5_f32, Color32::from_rgb(203, 213, 225)),
                        );
                        if min_resp.on_hover_text("Perkecil").clicked() {
                            ctx.send_viewport_cmd(ViewportCommand::Minimized(true));
                        }
                    });
                });
            });

        egui::TopBottomPanel::top("mnxmn_header")
            .frame(
                egui::Frame::none()
                    .fill(Color32::from_rgb(15, 19, 27))
                    .inner_margin(egui::Margin::symmetric(18.0, 14.0))
                    .stroke(Stroke::new(1.0_f32, Color32::from_rgb(30, 38, 52))),
            )
            .show(ctx, |ui| {
                ui.horizontal(|ui| {
                    ui.vertical(|ui| {
                        ui.horizontal(|ui| {
                            ui.label(
                                RichText::new("MNXMN")
                                    .size(19.0)
                                    .strong()
                                    .color(Color32::from_rgb(16, 185, 129)),
                            );
                            ui.label(
                                RichText::new("Auto Clicker")
                                    .size(19.0)
                                    .strong()
                                    .color(Color32::from_rgb(241, 245, 249)),
                            );
                            ui.add_space(6.0);
                            badge(
                                ui,
                                &format!("v{}", current_version()),
                                Color32::from_rgb(30, 41, 59),
                            );
                        });
                        ui.label(
                            RichText::new("Build by SAKATA")
                                .size(11.5)
                                .color(Color32::from_rgb(148, 163, 184)),
                        );
                    });

                    ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                        let hotkey_label = self.profile.hotkeys.toggle_clicker.display();
                        let (btn_text, btn_color) = if is_idle {
                            (
                                format!("Mulai  ({hotkey_label})"),
                                Color32::from_rgb(16, 185, 129),
                            )
                        } else {
                            (
                                format!("Berhenti  ({hotkey_label})"),
                                Color32::from_rgb(220, 53, 69),
                            )
                        };
                        let main_btn = egui::Button::new(
                            RichText::new(btn_text).strong().size(13.0).color(Color32::WHITE),
                        )
                        .fill(btn_color)
                        .min_size(Vec2::new(124.0, 34.0))
                        .rounding(Rounding::same(7.0));
                        if ui.add(main_btn).clicked() {
                            self.toggle_clicker_or_macro();
                        }

                        ui.add_space(10.0);
                        let (status_text, dot_color, bg_color) = if paused_by_win && !is_idle {
                            (
                                "JEDA JENDELA",
                                Color32::from_rgb(245, 158, 11),
                                Color32::from_rgb(42, 33, 18),
                            )
                        } else {
                            match status {
                                EngineStatus::Idle => (
                                    "SIAP",
                                    Color32::from_rgb(148, 163, 184),
                                    Color32::from_rgb(26, 33, 46),
                                ),
                                EngineStatus::RunningClicker => (
                                    "BERJALAN",
                                    Color32::from_rgb(16, 185, 129),
                                    Color32::from_rgb(14, 42, 34),
                                ),
                                EngineStatus::RunningMacro => (
                                    "MAKRO",
                                    Color32::from_rgb(56, 189, 248),
                                    Color32::from_rgb(16, 38, 56),
                                ),
                                EngineStatus::RecordingMacro => (
                                    "MEREKAM",
                                    Color32::from_rgb(245, 158, 11),
                                    Color32::from_rgb(45, 32, 16),
                                ),
                            }
                        };
                        status_pill(ui, status_text, dot_color, bg_color);

                        ui.add_space(10.0);
                        ui.checkbox(&mut self.profile.safety.always_on_top, "Selalu di Atas")
                            .on_hover_text(
                                "Jendela aplikasi tetap tampil di depan game/aplikasi lain.",
                            );
                    });
                });

                ui.add_space(12.0);
                let clicks = self.engine.shared.total_clicks.load(Ordering::Relaxed);
                let elapsed_ms = self.engine.shared.elapsed_ms.load(Ordering::Relaxed);
                let cps_x100 = self.engine.shared.actual_cps_x100.load(Ordering::Relaxed);
                let (cx, cy) = get_cursor_pos();

                ui.columns(4, |cols| {
                    metric_tile(&mut cols[0], "TOTAL KLIK", &clicks.to_string());
                    metric_tile(&mut cols[1], "DURASI", &format_duration_ms(elapsed_ms));
                    metric_tile(
                        &mut cols[2],
                        "KECEPATAN AKTUAL",
                        &format!("{:.1} CPS", cps_x100 as f64 / 100.0),
                    );
                    metric_tile(&mut cols[3], "POSISI KURSOR", &format!("{cx}, {cy}"));
                });
            });

        egui::TopBottomPanel::bottom("mnxmn_footer")
            .frame(
                egui::Frame::none()
                    .fill(Color32::from_rgb(15, 19, 27))
                    .inner_margin(egui::Margin::symmetric(18.0, 8.0))
                    .stroke(Stroke::new(1.0_f32, Color32::from_rgb(30, 38, 52))),
            )
            .show(ctx, |ui| {
                ui.horizontal(|ui| {
                    if let Some((msg, is_err)) = &self.status_banner {
                        let col = if *is_err {
                            Color32::from_rgb(248, 113, 113)
                        } else {
                            Color32::from_rgb(52, 211, 153)
                        };
                        ui.label(RichText::new(msg).size(12.0).color(col));
                    } else {
                        ui.label(
                            RichText::new(format!(
                                "Darurat Stop: {}   ·   Ambil Posisi: {}   ·   Rekam: {}   ·   Pojok kiri-atas (0,0) = Stop Cepat",
                                self.profile.hotkeys.emergency_stop.display(),
                                self.profile.hotkeys.pick_position.display(),
                                self.profile.hotkeys.toggle_record_macro.display(),
                            ))
                            .size(11.0)
                            .color(Color32::from_rgb(100, 116, 139)),
                        );
                    }
                    let footer_update = self.update_info.clone();
                    if let Some(info) = &footer_update {
                        if info.is_newer {
                            ui.with_layout(
                                egui::Layout::right_to_left(egui::Align::Center),
                                |ui| {
                                    if ui
                                        .button(
                                            RichText::new(format!(
                                                "Update {} Tersedia!",
                                                info.tag_name
                                            ))
                                            .size(11.0)
                                            .strong()
                                            .color(Color32::from_rgb(16, 185, 129)),
                                        )
                                        .clicked()
                                    {
                                        if let Err(e) =
                                            download_and_apply_update(&info.download_url)
                                        {
                                            self.set_banner(e, true);
                                        }
                                    }
                                },
                            );
                        }
                    }
                });
            });

        egui::CentralPanel::default()
            .frame(
                egui::Frame::none()
                    .fill(Color32::from_rgb(11, 14, 20))
                    .inner_margin(egui::Margin::symmetric(18.0, 14.0)),
            )
            .show(ctx, |ui| {
                egui::Frame::none()
                    .fill(Color32::from_rgb(15, 19, 27))
                    .rounding(Rounding::same(8.0))
                    .stroke(Stroke::new(1.0_f32, Color32::from_rgb(30, 38, 52)))
                    .inner_margin(egui::Margin::same(4.0))
                    .show(ui, |ui| {
                        ui.horizontal(|ui| {
                            tab_button(
                                ui,
                                &mut self.active_tab,
                                ActiveTab::QuickClicker,
                                "Klik Cepat",
                            );
                            tab_button(
                                ui,
                                &mut self.active_tab,
                                ActiveTab::MacroSequence,
                                "Makro",
                            );
                            tab_button(ui, &mut self.active_tab, ActiveTab::Profiles, "Profil");
                            tab_button(
                                ui,
                                &mut self.active_tab,
                                ActiveTab::SettingsAndLogs,
                                "Pengaturan",
                            );
                            tab_button(ui, &mut self.active_tab, ActiveTab::Tutorial, "Panduan");
                        });
                    });
                ui.add_space(12.0);

                egui::ScrollArea::vertical().show(ui, |ui| match self.active_tab {
                    ActiveTab::QuickClicker => self.ui_quick_clicker(ui, is_idle),
                    ActiveTab::MacroSequence => self.ui_macro_sequence(ui, is_idle, status),
                    ActiveTab::Profiles => self.ui_profiles(ui, is_idle),
                    ActiveTab::SettingsAndLogs => self.ui_settings_and_logs(ui),
                    ActiveTab::Tutorial => self.ui_tutorial(ui),
                });
            });

        self.ui_update_modal(ctx);
    }
}

impl MnxmnApp {
    fn ui_update_modal(&mut self, ctx: &egui::Context) {
        if !self.show_update_modal {
            return;
        }
        let Some(info) = self.update_info.clone() else {
            return;
        };
        if !info.is_newer {
            return;
        }

        let screen = ctx.screen_rect();
        egui::Area::new(egui::Id::new("update_modal_backdrop"))
            .fixed_pos(screen.min)
            .order(egui::Order::Foreground)
            .show(ctx, |ui| {
                ui.allocate_rect(screen, egui::Sense::click());
                ui.painter()
                    .rect_filled(screen, Rounding::ZERO, Color32::from_black_alpha(155));
            });

        let downloading = self.update_dl_rx.is_some();
        egui::Window::new("update_modal_window")
            .title_bar(false)
            .collapsible(false)
            .resizable(false)
            .anchor(egui::Align2::CENTER_CENTER, Vec2::ZERO)
            .fixed_size(Vec2::new(360.0, 165.0))
            .order(egui::Order::Tooltip)
            .frame(
                egui::Frame::none()
                    .fill(Color32::from_rgb(20, 25, 35))
                    .rounding(Rounding::same(12.0))
                    .stroke(Stroke::new(1.0_f32, Color32::from_rgb(44, 58, 82)))
                    .inner_margin(egui::Margin::same(18.0)),
            )
            .show(ctx, |ui| {
                ui.horizontal(|ui| {
                    ui.label(
                        RichText::new("Update Tersedia")
                            .size(16.0)
                            .strong()
                            .color(Color32::from_rgb(241, 245, 249)),
                    );
                    ui.add_space(6.0);
                    badge(ui, &info.tag_name, Color32::from_rgb(14, 62, 48));
                });
                ui.add_space(6.0);
                ui.label(
                    RichText::new(format!(
                        "Versi baru MNXMN Auto Clicker ({}) sudah rilis. Versi kamu saat ini v{}.",
                        info.tag_name,
                        current_version()
                    ))
                    .size(12.5)
                    .color(Color32::from_rgb(148, 163, 184)),
                );
                ui.add_space(14.0);

                if downloading {
                    ui.horizontal(|ui| {
                        ui.spinner();
                        ui.label(
                            RichText::new("Mengunduh & memasang update otomatis...")
                                .color(Color32::from_rgb(16, 185, 129)),
                        );
                    });
                } else {
                    ui.horizontal(|ui| {
                        let upd_btn = egui::Button::new(
                            RichText::new("Update Sekarang")
                                .strong()
                                .color(Color32::WHITE),
                        )
                        .fill(Color32::from_rgb(16, 185, 129))
                        .min_size(Vec2::new(150.0, 32.0))
                        .rounding(Rounding::same(6.0));
                        if ui.add(upd_btn).clicked() {
                            self.start_update_download(info.download_url.clone());
                        }

                        ui.add_space(8.0);
                        let ign_btn = egui::Button::new(
                            RichText::new("Abaikan").color(Color32::from_rgb(203, 213, 225)),
                        )
                        .fill(Color32::from_rgb(30, 38, 52))
                        .min_size(Vec2::new(100.0, 32.0))
                        .rounding(Rounding::same(6.0));
                        if ui.add(ign_btn).clicked() {
                            self.show_update_modal = false;
                        }
                    });
                }
            });
    }
    fn ui_quick_clicker(&mut self, ui: &mut egui::Ui, is_idle: bool) {
        ui.add_enabled_ui(is_idle, |ui| {
            section_card(ui, "1. Kecepatan & Jeda Klik", |ui| {
                ui.horizontal(|ui| {
                    ui.selectable_value(
                        &mut self.profile.clicker.interval_mode,
                        IntervalMode::Cps,
                        "Mode CPS (Klik per Detik)",
                    )
                    .on_hover_text("Contoh: 10 CPS artinya 10 kali klik dalam 1 detik.");
                    ui.selectable_value(
                        &mut self.profile.clicker.interval_mode,
                        IntervalMode::TimeUnits,
                        "Mode Jeda Waktu (Jam : Menit : Detik : MS)",
                    )
                    .on_hover_text("Cocok untuk klik santai, misalnya 1x klik setiap 10 detik.");
                });
                ui.add_space(4.0);

                match self.profile.clicker.interval_mode {
                    IntervalMode::Cps => {
                        ui.horizontal(|ui| {
                            ui.label("Target Kecepatan:");
                            ui.add(
                                egui::Slider::new(&mut self.profile.clicker.target_cps, 0.5..=200.0)
                                    .logarithmic(true)
                                    .suffix(" CPS"),
                            );
                            ui.add(
                                egui::DragValue::new(&mut self.profile.clicker.target_cps)
                                    .range(0.05..=1000.0)
                                    .speed(0.5)
                                    .suffix(" CPS"),
                            );
                        });
                        ui.label(
                            RichText::new("Tips: 10-15 CPS cocok untuk game biasa. Di atas 30 CPS untuk spam sangat cepat.")
                                .size(11.0)
                                .color(Color32::from_rgb(148, 163, 184)),
                        );
                    }
                    IntervalMode::TimeUnits => {
                        ui.horizontal(|ui| {
                            ui.label("Jam:");
                            ui.add(
                                egui::DragValue::new(&mut self.profile.clicker.hours).range(0..=999),
                            );
                            ui.label("Menit:");
                            ui.add(
                                egui::DragValue::new(&mut self.profile.clicker.minutes)
                                    .range(0..=59),
                            );
                            ui.label("Detik:");
                            ui.add(
                                egui::DragValue::new(&mut self.profile.clicker.seconds)
                                    .range(0..=59),
                            );
                            ui.label("Milidetik:");
                            ui.add(
                                egui::DragValue::new(&mut self.profile.clicker.milliseconds)
                                    .range(0..=999),
                            );
                        });
                    }
                }
                self.profile.clicker.sanitize();
            });

            ui.add_space(10.0);

            ui.columns(2, |cols| {
                section_card(&mut cols[0], "2. Tombol & Jenis Klik", |ui| {
                    egui::Grid::new("click_opts_grid")
                        .num_columns(2)
                        .spacing([10.0, 8.0])
                        .show(ui, |ui| {
                            ui.label("Tombol Mouse:");
                            egui::ComboBox::from_id_salt("mouse_btn_combo")
                                .selected_text(self.profile.clicker.button.label())
                                .show_ui(ui, |ui| {
                                    for b in MouseButton::ALL {
                                        ui.selectable_value(
                                            &mut self.profile.clicker.button,
                                            b,
                                            b.label(),
                                        );
                                    }
                                });
                            ui.end_row();

                            ui.label("Jenis Klik:");
                            egui::ComboBox::from_id_salt("click_type_combo")
                                .selected_text(self.profile.clicker.click_type.label())
                                .show_ui(ui, |ui| {
                                    for ct in ClickType::ALL {
                                        ui.selectable_value(
                                            &mut self.profile.clicker.click_type,
                                            ct,
                                            ct.label(),
                                        );
                                    }
                                });
                            ui.end_row();

                            ui.label("Jeda Awal:");
                            ui.add(
                                egui::DragValue::new(&mut self.profile.clicker.start_delay_ms)
                                    .range(0..=60_000)
                                    .suffix(" ms"),
                            )
                            .on_hover_text(
                                "Tunggu beberapa milidetik setelah tekan Mulai sebelum klik pertama.",
                            );
                            ui.end_row();
                        });
                });

                section_card(&mut cols[1], "3. Batas Pengulangan", |ui| {
                    ui.radio_value(
                        &mut self.profile.clicker.repeat_mode,
                        RepeatMode::Infinite,
                        "Terus menerus (sampai dihentikan)",
                    );
                    ui.horizontal(|ui| {
                        ui.radio_value(
                            &mut self.profile.clicker.repeat_mode,
                            RepeatMode::Count,
                            "Berhenti setelah",
                        );
                        ui.add_enabled(
                            self.profile.clicker.repeat_mode == RepeatMode::Count,
                            egui::DragValue::new(&mut self.profile.clicker.repeat_count)
                                .range(1..=10_000_000)
                                .suffix(" klik"),
                        );
                    });
                    ui.horizontal(|ui| {
                        ui.radio_value(
                            &mut self.profile.clicker.repeat_mode,
                            RepeatMode::DurationSecs,
                            "Berhenti setelah",
                        );
                        ui.add_enabled(
                            self.profile.clicker.repeat_mode == RepeatMode::DurationSecs,
                            egui::DragValue::new(&mut self.profile.clicker.repeat_duration_secs)
                                .range(1..=86_400)
                                .suffix(" detik"),
                        );
                    });
                });
            });

            ui.add_space(10.0);

            section_card(ui, "4. Lokasi Target Klik", |ui| {
                ui.horizontal(|ui| {
                    ui.radio_value(
                        &mut self.profile.clicker.position_mode,
                        PositionMode::CurrentCursor,
                        "Ikuti Posisi Kursor Sekarang",
                    );
                    ui.radio_value(
                        &mut self.profile.clicker.position_mode,
                        PositionMode::FixedPoint,
                        "Kunci di Titik Koordinat (X, Y)",
                    );
                });

                if self.profile.clicker.position_mode == PositionMode::FixedPoint {
                    ui.add_space(4.0);
                    ui.horizontal(|ui| {
                        ui.label("X:");
                        ui.add(egui::DragValue::new(&mut self.profile.clicker.fixed_x));
                        ui.label("Y:");
                        ui.add(egui::DragValue::new(&mut self.profile.clicker.fixed_y));

                        if let Some((CountdownAction::PickClickerPos, deadline)) = self.countdown {
                            let rem = deadline
                                .saturating_duration_since(Instant::now())
                                .as_secs_f32();
                            ui.label(
                                RichText::new(format!("Arahkan mouse! Disimpan dlm {rem:.1}s..."))
                                    .color(Color32::from_rgb(245, 158, 11)),
                            );
                        } else if ui.button("Ambil Posisi (3 dtk)").clicked() {
                            self.countdown = Some((
                                CountdownAction::PickClickerPos,
                                Instant::now() + Duration::from_secs(3),
                            ));
                        }
                        ui.label(
                            RichText::new(format!(
                                "(atau tekan {} kapan saja)",
                                self.profile.hotkeys.pick_position.display()
                            ))
                            .size(11.0)
                            .color(Color32::from_rgb(148, 163, 184)),
                        );
                    });
                }
            });

            ui.add_space(10.0);

            section_card(ui, "5. Mode Natural / Anti-Detect", |ui| {
                ui.checkbox(
                    &mut self.profile.clicker.humanizer.enabled,
                    "Aktifkan Mode Natural (acak jeda, geser kursor tipis, dan durasi tekan agar mirip manusia)",
                );
                if self.profile.clicker.humanizer.enabled {
                    ui.add_space(4.0);
                    egui::Grid::new("humanizer_grid")
                        .num_columns(4)
                        .spacing([12.0, 6.0])
                        .show(ui, |ui| {
                            ui.label("Acak Jeda (±):");
                            ui.add(
                                egui::DragValue::new(
                                    &mut self.profile.clicker.humanizer.interval_jitter_ms,
                                )
                                .range(0..=5000)
                                .suffix(" ms"),
                            );
                            ui.label("Geser Posisi (±):");
                            ui.add(
                                egui::DragValue::new(
                                    &mut self.profile.clicker.humanizer.position_jitter_px,
                                )
                                .range(0..=200)
                                .suffix(" px"),
                            );
                            ui.end_row();

                            ui.label("Tahan Minimal:");
                            ui.add(
                                egui::DragValue::new(
                                    &mut self.profile.clicker.humanizer.min_hold_ms,
                                )
                                .range(0..=2000)
                                .suffix(" ms"),
                            );
                            ui.label("Tahan Maksimal:");
                            ui.add(
                                egui::DragValue::new(
                                    &mut self.profile.clicker.humanizer.max_hold_ms,
                                )
                                .range(0..=2000)
                                .suffix(" ms"),
                            );
                            ui.end_row();
                        });
                    self.profile.clicker.sanitize();
                }
            });

            ui.add_space(10.0);

            section_card(ui, "6. Sensor Warna Layar (Color Trigger)", |ui| {
                ui.checkbox(
                    &mut self.profile.clicker.color_trigger.enabled,
                    "Aktifkan Sensor Warna (hanya klik jika warna di titik pantau sesuai atau berubah)",
                );
                ui.label(
                    RichText::new("Berguna untuk auto-mancing, reaksi cepat, atau klik otomatis saat tombol muncul.")
                        .size(11.0)
                        .color(Color32::from_rgb(148, 163, 184)),
                );

                if self.profile.clicker.color_trigger.enabled {
                    ui.add_space(4.0);
                    ui.horizontal(|ui| {
                        ui.label("Mode:");
                        ui.selectable_value(
                            &mut self.profile.clicker.color_trigger.mode,
                            ColorTriggerMode::MatchColor,
                            ColorTriggerMode::MatchColor.label(),
                        );
                        ui.selectable_value(
                            &mut self.profile.clicker.color_trigger.mode,
                            ColorTriggerMode::OnColorChange,
                            ColorTriggerMode::OnColorChange.label(),
                        );
                    });

                    ui.horizontal(|ui| {
                        ui.label("Titik Pantau X:");
                        ui.add(egui::DragValue::new(
                            &mut self.profile.clicker.color_trigger.watch_x,
                        ));
                        ui.label("Y:");
                        ui.add(egui::DragValue::new(
                            &mut self.profile.clicker.color_trigger.watch_y,
                        ));

                        if let Some((CountdownAction::PickColorPixel, deadline)) = self.countdown {
                            let rem = deadline
                                .saturating_duration_since(Instant::now())
                                .as_secs_f32();
                            ui.label(
                                RichText::new(format!("Arahkan ke warna! {rem:.1}s..."))
                                    .color(Color32::from_rgb(245, 158, 11)),
                            );
                        } else if ui.button("Ambil Warna & Titik (3 dtk)").clicked() {
                            self.countdown = Some((
                                CountdownAction::PickColorPixel,
                                Instant::now() + Duration::from_secs(3),
                            ));
                        }
                    });

                    ui.horizontal(|ui| {
                        let ct = &mut self.profile.clicker.color_trigger;
                        let swatch = Color32::from_rgb(ct.target_r, ct.target_g, ct.target_b);
                        let (rect, _) =
                            ui.allocate_exact_size(Vec2::new(22.0, 22.0), egui::Sense::hover());
                        ui.painter().rect_filled(rect, Rounding::same(4.0), swatch);
                        ui.label(format!("RGB({}, {}, {})", ct.target_r, ct.target_g, ct.target_b));
                        ui.add_space(10.0);
                        ui.label("Toleransi:");
                        ui.add(egui::Slider::new(&mut ct.tolerance, 0..=80));
                    });
                }
            });

            ui.add_space(10.0);

            section_card(ui, "7. Kunci 1 Aplikasi (Anti-Salah Klik)", |ui| {
                ui.checkbox(
                    &mut self.profile.safety.window_lock_enabled,
                    "Kunci ke 1 aplikasi saja (jika buka aplikasi lain, clicker otomatis JEDA)",
                );
                ui.horizontal_wrapped(|ui| {
                    if ui.button("Kunci Khusus Roblox").clicked() {
                        self.profile.safety.window_lock_enabled = true;
                        self.profile.safety.window_lock_exe = "RobloxPlayerBeta.exe".to_string();
                        self.profile.safety.window_lock_title.clear();
                        self.set_banner("Terkunci khusus ke RobloxPlayerBeta.exe!", false);
                    }
                    if let Some((CountdownAction::PickWindowLock, deadline)) = self.countdown {
                        let rem = deadline
                            .saturating_duration_since(Instant::now())
                            .as_secs_f32();
                        ui.label(
                            RichText::new(format!("Klik aplikasi target! {rem:.1}s..."))
                                .color(Color32::from_rgb(245, 158, 11)),
                        );
                    } else if ui.button("Pilih Aplikasi Lain (3 dtk)").clicked() {
                        self.countdown = Some((
                            CountdownAction::PickWindowLock,
                            Instant::now() + Duration::from_secs(3),
                        ));
                    }
                    if self.profile.safety.window_lock_enabled {
                        let target_label = if !self.profile.safety.window_lock_exe.trim().is_empty()
                        {
                            self.profile.safety.window_lock_exe.clone()
                        } else if !self.profile.safety.window_lock_title.trim().is_empty() {
                            self.profile.safety.window_lock_title.clone()
                        } else {
                            "Belum dipilih".to_string()
                        };
                        ui.label(
                            RichText::new(format!("Target: {target_label}"))
                                .strong()
                                .color(Color32::from_rgb(16, 185, 129)),
                        );
                    }
                });
                if self.profile.safety.window_lock_enabled {
                    ui.horizontal(|ui| {
                        ui.label("Proses (.exe):");
                        ui.text_edit_singleline(&mut self.profile.safety.window_lock_exe);
                    });
                }
            });
        });
    }

    fn ui_macro_sequence(&mut self, ui: &mut egui::Ui, is_idle: bool, status: EngineStatus) {
        section_card(ui, "Kontrol Makro & Perekam Otomatis", |ui| {
            ui.label(
                RichText::new("Makro cocok jika kamu ingin mengklik banyak titik berbeda secara berurutan atau menekan tombol keyboard.")
                    .size(11.5)
                    .color(Color32::from_rgb(148, 163, 184)),
            );
            ui.add_space(4.0);
            ui.horizontal(|ui| {
                if status == EngineStatus::RecordingMacro {
                    if ui
                        .button(
                            RichText::new("Stop Rekam").color(Color32::from_rgb(248, 113, 113)),
                        )
                        .clicked()
                    {
                        self.engine.stop();
                    }
                    ui.label(
                        RichText::new("Sedang merekam klik mouse... Tekan F9 atau Stop jika selesai.")
                            .color(Color32::from_rgb(245, 158, 11)),
                    );
                } else {
                    ui.add_enabled_ui(is_idle, |ui| {
                        if ui.button("Jalankan Makro").clicked() {
                            self.engine.start_macro(
                                self.profile.macro_cfg.clone(),
                                self.profile.safety.clone(),
                            );
                        }
                        if ui.button("Rekam Klik Langsung (F9)").clicked() {
                            self.engine.start_recording(self.profile.safety.clone());
                        }
                        if ui.button("Hapus Semua").clicked() {
                            self.profile.macro_cfg.steps.clear();
                        }
                    });
                }
            });

            ui.add_space(4.0);
            ui.add_enabled_ui(is_idle, |ui| {
                ui.horizontal(|ui| {
                    ui.checkbox(&mut self.profile.macro_cfg.infinite_loop, "Ulang Terus Menerus");
                    if !self.profile.macro_cfg.infinite_loop {
                        ui.label("Jumlah Putaran:");
                        ui.add(
                            egui::DragValue::new(&mut self.profile.macro_cfg.loop_count)
                                .range(1..=100_000),
                        );
                    }
                    ui.label("Jeda Antar Putaran:");
                    ui.add(
                        egui::DragValue::new(&mut self.profile.macro_cfg.loop_delay_ms)
                            .range(0..=60_000)
                            .suffix(" ms"),
                    );
                });
            });
        });

        ui.add_space(10.0);

        ui.add_enabled_ui(is_idle, |ui| {
            section_card(ui, "Tambah Langkah Manual", |ui| {
                ui.horizontal(|ui| {
                    ui.selectable_value(&mut self.new_step.kind, 0, "Klik Mouse");
                    ui.selectable_value(&mut self.new_step.kind, 1, "Gerak Kursor");
                    ui.selectable_value(&mut self.new_step.kind, 2, "Tekan Keyboard");
                    ui.selectable_value(&mut self.new_step.kind, 3, "Tunggu (Wait)");
                });
                ui.add_space(4.0);

                ui.horizontal_wrapped(|ui| {
                    match self.new_step.kind {
                        0 => {
                            egui::ComboBox::from_id_salt("macro_btn")
                                .selected_text(self.new_step.button.label())
                                .show_ui(ui, |ui| {
                                    for b in MouseButton::ALL {
                                        ui.selectable_value(
                                            &mut self.new_step.button,
                                            b,
                                            b.label(),
                                        );
                                    }
                                });
                            egui::ComboBox::from_id_salt("macro_ct")
                                .selected_text(self.new_step.click_type.label())
                                .show_ui(ui, |ui| {
                                    for ct in
                                        [ClickType::Single, ClickType::Double, ClickType::Triple]
                                    {
                                        ui.selectable_value(
                                            &mut self.new_step.click_type,
                                            ct,
                                            ct.label(),
                                        );
                                    }
                                });
                            ui.checkbox(&mut self.new_step.use_fixed_pos, "Koordinat X,Y");
                            if self.new_step.use_fixed_pos {
                                ui.add(egui::DragValue::new(&mut self.new_step.x).prefix("X:"));
                                ui.add(egui::DragValue::new(&mut self.new_step.y).prefix("Y:"));
                            }
                        }
                        1 => {
                            ui.add(egui::DragValue::new(&mut self.new_step.x).prefix("X:"));
                            ui.add(egui::DragValue::new(&mut self.new_step.y).prefix("Y:"));
                        }
                        2 => {
                            ui.checkbox(&mut self.new_step.ctrl, "Ctrl");
                            ui.checkbox(&mut self.new_step.alt, "Alt");
                            ui.checkbox(&mut self.new_step.shift, "Shift");
                            egui::ComboBox::from_id_salt("macro_vk")
                                .selected_text(crate::config::vk_name(self.new_step.vk_code))
                                .show_ui(ui, |ui| {
                                    for vk in common_macro_keys() {
                                        ui.selectable_value(
                                            &mut self.new_step.vk_code,
                                            vk,
                                            crate::config::vk_name(vk),
                                        );
                                    }
                                });
                        }
                        _ => {
                            ui.label("Durasi Tunggu:");
                            ui.add(
                                egui::DragValue::new(&mut self.new_step.wait_ms)
                                    .range(1..=600_000)
                                    .suffix(" ms"),
                            );
                        }
                    }

                    ui.label("Jeda Setelahnya:");
                    ui.add(
                        egui::DragValue::new(&mut self.new_step.delay_after_ms)
                            .range(0..=60_000)
                            .suffix(" ms"),
                    );

                    if ui.button("+ Tambah Langkah").clicked() {
                        let action = match self.new_step.kind {
                            0 => MacroAction::MouseClick {
                                button: self.new_step.button,
                                click_type: self.new_step.click_type,
                                use_fixed_pos: self.new_step.use_fixed_pos,
                                x: self.new_step.x,
                                y: self.new_step.y,
                            },
                            1 => MacroAction::MouseMove {
                                x: self.new_step.x,
                                y: self.new_step.y,
                            },
                            2 => MacroAction::KeyTap {
                                vk_code: self.new_step.vk_code,
                                ctrl: self.new_step.ctrl,
                                alt: self.new_step.alt,
                                shift: self.new_step.shift,
                            },
                            _ => MacroAction::Wait {
                                ms: self.new_step.wait_ms,
                            },
                        };
                        self.profile.macro_cfg.steps.push(MacroStep {
                            enabled: true,
                            action,
                            delay_after_ms: self.new_step.delay_after_ms,
                        });
                    }
                });
            });
        });

        ui.add_space(10.0);

        let active_step = self.engine.shared.current_macro_step.load(Ordering::Relaxed);
        section_card(
            ui,
            &format!("Daftar Langkah Makro ({})", self.profile.macro_cfg.steps.len()),
            |ui| {
                if self.profile.macro_cfg.steps.is_empty() {
                    ui.label(
                        RichText::new("Belum ada langkah makro. Tambahkan di atas atau klik 'Rekam Klik Langsung (F9)'.")
                            .color(Color32::from_rgb(148, 163, 184)),
                    );
                    return;
                }

                let mut move_up: Option<usize> = None;
                let mut move_down: Option<usize> = None;
                let mut remove_idx: Option<usize> = None;
                let total = self.profile.macro_cfg.steps.len();

                for (idx, step) in self.profile.macro_cfg.steps.iter_mut().enumerate() {
                    let is_current = status == EngineStatus::RunningMacro && idx == active_step;
                    let row_bg = if is_current {
                        Color32::from_rgb(20, 44, 38)
                    } else {
                        Color32::from_rgb(15, 19, 27)
                    };
                    egui::Frame::none()
                        .fill(row_bg)
                        .rounding(Rounding::same(6.0))
                        .stroke(Stroke::new(1.0_f32, Color32::from_rgb(30, 38, 52)))
                        .inner_margin(egui::Margin::symmetric(10.0, 6.0))
                        .show(ui, |ui| {
                            ui.horizontal(|ui| {
                                ui.add_enabled_ui(is_idle, |ui| {
                                    ui.checkbox(&mut step.enabled, "");
                                });
                                ui.label(
                                    RichText::new(format!("#{:02}", idx + 1))
                                        .monospace()
                                        .strong()
                                        .color(Color32::from_rgb(16, 185, 129)),
                                );
                                ui.label(step.action.summary());

                                ui.with_layout(
                                    egui::Layout::right_to_left(egui::Align::Center),
                                    |ui| {
                                        ui.add_enabled_ui(is_idle, |ui| {
                                            if ui.button("Hapus").clicked() {
                                                remove_idx = Some(idx);
                                            }
                                            if ui
                                                .add_enabled(
                                                    idx + 1 < total,
                                                    egui::Button::new("Turun"),
                                                )
                                                .clicked()
                                            {
                                                move_down = Some(idx);
                                            }
                                            if ui
                                                .add_enabled(idx > 0, egui::Button::new("Naik"))
                                                .clicked()
                                            {
                                                move_up = Some(idx);
                                            }
                                            ui.add(
                                                egui::DragValue::new(&mut step.delay_after_ms)
                                                    .range(0..=60_000)
                                                    .suffix(" ms"),
                                            );
                                            ui.label("Jeda:");
                                        });
                                    },
                                );
                            });
                        });
                    ui.add_space(4.0);
                }

                if let Some(i) = move_up {
                    self.profile.macro_cfg.steps.swap(i, i - 1);
                }
                if let Some(i) = move_down {
                    self.profile.macro_cfg.steps.swap(i, i + 1);
                }
                if let Some(i) = remove_idx {
                    self.profile.macro_cfg.steps.remove(i);
                }
            },
        );
    }

    fn ui_profiles(&mut self, ui: &mut egui::Ui, is_idle: bool) {
        ui.add_enabled_ui(is_idle, |ui| {
            section_card(ui, "Profil Saat Ini", |ui| {
                ui.horizontal(|ui| {
                    ui.label("Nama Profil:");
                    ui.text_edit_singleline(&mut self.profile.name);
                });
                ui.horizontal(|ui| {
                    ui.label("Catatan:");
                    ui.text_edit_singleline(&mut self.profile.description);
                });
                ui.add_space(4.0);
                ui.horizontal(|ui| {
                    if ui.button("Simpan Profil").clicked() {
                        match save_profile_to_dir(&profiles_dir(), &self.profile) {
                            Ok(path) => {
                                self.saved_profiles = list_profiles_in_dir(&profiles_dir());
                                self.engine
                                    .shared
                                    .log(format!("Profil disimpan ke {}", path.display()));
                                self.set_banner("Profil berhasil disimpan!", false);
                            }
                            Err(e) => self.set_banner(e, true),
                        }
                    }

                    if ui.button("Ekspor JSON...").clicked() {
                        if let Some(path) = rfd::FileDialog::new()
                            .add_filter("Profil MNXMN", &["json"])
                            .set_file_name(format!("{}.json", self.profile.name))
                            .save_file()
                        {
                            match serde_json::to_string_pretty(&self.profile) {
                                Ok(json) => {
                                    if let Err(e) = std::fs::write(&path, json) {
                                        self.set_banner(format!("Gagal ekspor: {e}"), true);
                                    } else {
                                        self.set_banner("Profil berhasil diekspor!", false);
                                    }
                                }
                                Err(e) => self.set_banner(format!("Gagal format JSON: {e}"), true),
                            }
                        }
                    }

                    if ui.button("Impor JSON...").clicked() {
                        if let Some(path) = rfd::FileDialog::new()
                            .add_filter("Profil MNXMN", &["json"])
                            .pick_file()
                        {
                            match load_profile_from_path(&path) {
                                Ok(p) => {
                                    self.profile = p;
                                    self.hotkeys.update_config(self.profile.hotkeys.clone());
                                    self.set_banner("Profil berhasil diimpor!", false);
                                }
                                Err(e) => self.set_banner(e, true),
                            }
                        }
                    }
                });
            });

            ui.add_space(10.0);

            section_card(ui, "Preset Siap Pakai (MNXMN)", |ui| {
                for preset in AppProfile::built_in_presets() {
                    ui.horizontal(|ui| {
                        if ui.button("Pakai").clicked() {
                            self.profile = preset.clone();
                            self.hotkeys.update_config(self.profile.hotkeys.clone());
                            self.engine
                                .shared
                                .log(format!("Memuat preset: {}", preset.name));
                            self.set_banner(format!("Preset '{}' aktif!", preset.name), false);
                        }
                        ui.label(RichText::new(&preset.name).strong());
                        ui.label(
                            RichText::new(&preset.description)
                                .size(11.5)
                                .color(Color32::from_rgb(148, 163, 184)),
                        );
                    });
                }
            });

            ui.add_space(10.0);

            section_card(ui, "Daftar Profil Tersimpan", |ui| {
                if ui.button("Muat Ulang").clicked() {
                    self.saved_profiles = list_profiles_in_dir(&profiles_dir());
                }
                ui.add_space(4.0);
                if self.saved_profiles.is_empty() {
                    ui.label(
                        RichText::new("Belum ada profil tersimpan.")
                            .color(Color32::from_rgb(148, 163, 184)),
                    );
                } else {
                    let mut to_load: Option<(String, PathBuf)> = None;
                    let mut to_delete: Option<PathBuf> = None;
                    for (name, path) in &self.saved_profiles {
                        ui.horizontal(|ui| {
                            ui.label(RichText::new(name).strong());
                            if ui.button("Pakai").clicked() {
                                to_load = Some((name.clone(), path.clone()));
                            }
                            if ui.button("Hapus").clicked() {
                                to_delete = Some(path.clone());
                            }
                        });
                    }
                    if let Some((name, path)) = to_load {
                        match load_profile_from_path(&path) {
                            Ok(p) => {
                                self.profile = p;
                                self.hotkeys.update_config(self.profile.hotkeys.clone());
                                self.set_banner(format!("Profil '{name}' dimuat!"), false);
                            }
                            Err(e) => self.set_banner(e, true),
                        }
                    }
                    if let Some(p) = to_delete {
                        let _ = std::fs::remove_file(&p);
                        self.saved_profiles = list_profiles_in_dir(&profiles_dir());
                        self.set_banner("Profil dihapus.", false);
                    }
                }
            });
        });
    }

    fn ui_settings_and_logs(&mut self, ui: &mut egui::Ui) {
        section_card(ui, "Tombol Cepat (Global Hotkeys)", |ui| {
            let mut draw_hotkey_row = |ui: &mut egui::Ui,
                                       label: &str,
                                       binding: HotkeyBinding,
                                       target: RebindTarget| {
                ui.horizontal(|ui| {
                    ui.label(label);
                    ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                        let capturing_this = self.rebind_target == Some(target);
                        let btn_label = if capturing_this {
                            "Tekan tombol apa saja... (Esc batal)".to_string()
                        } else {
                            format!("{}  [Ubah]", binding.display())
                        };
                        if ui.button(btn_label).clicked() {
                            if capturing_this {
                                self.rebind_target = None;
                                self.hotkeys.cancel_capture();
                            } else {
                                self.rebind_target = Some(target);
                                self.hotkeys.begin_capture();
                            }
                        }
                    });
                });
            };

            draw_hotkey_row(
                ui,
                "Mulai / Berhenti Clicker atau Makro:",
                self.profile.hotkeys.toggle_clicker,
                RebindTarget::ToggleClicker,
            );
            draw_hotkey_row(
                ui,
                "Ambil Posisi Kursor Saat Ini:",
                self.profile.hotkeys.pick_position,
                RebindTarget::PickPosition,
            );
            draw_hotkey_row(
                ui,
                "Berhenti Darurat (Emergency Stop):",
                self.profile.hotkeys.emergency_stop,
                RebindTarget::EmergencyStop,
            );
            draw_hotkey_row(
                ui,
                "Mulai / Stop Rekam Makro:",
                self.profile.hotkeys.toggle_record_macro,
                RebindTarget::ToggleRecordMacro,
            );

            ui.add_space(4.0);
            if ui.button("Reset Tombol Default (F6 - F9)").clicked() {
                self.profile.hotkeys = Default::default();
                self.hotkeys.update_config(self.profile.hotkeys.clone());
                self.rebind_target = None;
                self.hotkeys.cancel_capture();
                self.set_banner("Hotkey dikembalikan ke F6 / F7 / F8 / F9.", false);
            }
        });

        ui.add_space(10.0);

        section_card(ui, "Keamanan & Sistem", |ui| {
            ui.checkbox(
                &mut self.profile.safety.corner_failsafe,
                "Failsafe Pojok: Arahkan mouse ke pojok kiri-atas layar (0, 0) untuk stop instan",
            );
            ui.checkbox(
                &mut self.profile.safety.prevent_sleep,
                "Cegah Windows Sleep / Layar Mati saat clicker sedang berjalan",
            );
            ui.checkbox(
                &mut self.profile.safety.beep_on_finish,
                "Bunyikan notifikasi (Beep) saat clicker/makro selesai otomatis",
            );
        });

        ui.add_space(10.0);

        section_card(ui, "Update Otomatis", |ui| {
            ui.horizontal(|ui| {
                ui.label(
                    RichText::new(format!("Versi saat ini: v{}", current_version()))
                        .color(Color32::from_rgb(203, 213, 225)),
                );
                let checking = self.update_rx.is_some();
                if ui
                    .add_enabled(!checking, egui::Button::new("Cek Update"))
                    .clicked()
                {
                    let (tx, rx) = mpsc::channel();
                    self.update_rx = Some(rx);
                    self.update_status = Some("Mengecek versi terbaru...".into());
                    std::thread::spawn(move || {
                        let _ = tx.send(check_latest_release(GITHUB_REPO));
                    });
                }
            });
            if let Some(msg) = &self.update_status {
                ui.label(
                    RichText::new(msg)
                        .size(11.5)
                        .color(Color32::from_rgb(16, 185, 129)),
                );
            }
            let settings_update = self.update_info.clone();
            if let Some(info) = &settings_update {
                if info.is_newer {
                    if ui
                        .button(format!("Download & Update ke {}", info.tag_name))
                        .clicked()
                    {
                        if let Err(e) = download_and_apply_update(&info.download_url) {
                            self.set_banner(e, true);
                        }
                    }
                }
            }
        });

        ui.add_space(10.0);

        section_card(ui, "Catatan Aktivitas (Log)", |ui| {
            if ui.button("Bersihkan Log").clicked() {
                if let Ok(mut logs) = self.engine.shared.logs.lock() {
                    logs.clear();
                }
            }
            ui.add_space(4.0);
            egui::ScrollArea::vertical()
                .max_height(170.0)
                .stick_to_bottom(true)
                .show(ui, |ui| {
                    if let Ok(logs) = self.engine.shared.logs.lock() {
                        for entry in logs.iter() {
                            ui.label(
                                RichText::new(format!("[{}] {}", entry.timestamp, entry.message))
                                    .monospace()
                                    .size(11.5)
                                    .color(Color32::from_rgb(148, 163, 184)),
                            );
                        }
                    }
                });
        });
    }

    fn ui_tutorial(&mut self, ui: &mut egui::Ui) {
        section_card(ui, "Cara Pakai Cepat (Untuk Pemula)", |ui| {
            ui.label("1. Buka tab 'Klik Cepat', pilih kecepatan (misal 10 CPS = 10 klik per detik).");
            ui.label("2. Arahkan kursor mouse ke tombol di game/aplikasi yang ingin diklik.");
            ui.label(format!(
                "3. Tekan tombol {} di keyboard untuk MULAI, dan tekan {} lagi untuk BERHENTI.",
                self.profile.hotkeys.toggle_clicker.display(),
                self.profile.hotkeys.toggle_clicker.display()
            ));
            ui.add_space(4.0);
            ui.label(
                RichText::new("Catatan Aman: Jika kursor bergerak sendiri dan sulit diklik, langsung geser mouse ke pojok KIRI-ATAS layar (0,0) atau tekan F8 untuk berhenti paksa!")
                    .color(Color32::from_rgb(16, 185, 129)),
            );
        });

        ui.add_space(10.0);

        section_card(ui, "Penjelasan Istilah & Fitur", |ui| {
            ui.label(RichText::new("• CPS (Clicks Per Second):").strong());
            ui.label("  Jumlah klik dalam 1 detik. 10 CPS = 10 klik/detik. Untuk AFK santai, pakai 'Mode Jeda Waktu' (misal 25 detik).");
            ui.add_space(4.0);

            ui.label(RichText::new("• Mode Natural / Anti-Detect:").strong());
            ui.label("  Mengacak jeda waktu klik dan menggeser titik klik beberapa pixel supaya pola klik terlihat alami seperti tangan manusia.");
            ui.add_space(4.0);

            ui.label(RichText::new("• Sensor Warna Layar (Color Trigger):").strong());
            ui.label("  Clicker hanya akan menekan klik jika pixel warna di titik pantau cocok (atau berubah). Cocok untuk auto-mancing atau menunggu tombol muncul.");
            ui.add_space(4.0);

            ui.label(RichText::new("• Kunci 1 Aplikasi (Smart Focus):").strong());
            ui.label("  Clicker hanya aktif saat game/aplikasi target (misal RobloxPlayerBeta.exe) sedang dibuka di depan. Jika kamu Alt-Tab ke WhatsApp/Browser, clicker otomatis JEDA.");
            ui.add_space(4.0);

            ui.label(RichText::new("• Makro Banyak Titik:").strong());
            ui.label("  Klik 'Rekam Klik Langsung (F9)', lalu klik beberapa tombol secara berurutan, tekan F9 lagi untuk berhenti, lalu klik 'Jalankan Makro'.");
        });

        ui.add_space(10.0);

        section_card(ui, "Daftar Tombol Cepat (Shortcut)", |ui| {
            ui.label(format!(
                "• {}  -> Mulai / Berhenti Clicker atau Makro",
                self.profile.hotkeys.toggle_clicker.display()
            ));
            ui.label(format!(
                "• {}  -> Simpan posisi kursor ke koordinat tetap",
                self.profile.hotkeys.pick_position.display()
            ));
            ui.label(format!(
                "• {}  -> Berhenti Darurat (Emergency Stop)",
                self.profile.hotkeys.emergency_stop.display()
            ));
            ui.label(format!(
                "• {}  -> Mulai / Selesai Rekam Makro",
                self.profile.hotkeys.toggle_record_macro.display()
            ));
        });

        ui.add_space(10.0);

        section_card(ui, "Credit", |ui| {
            ui.label(
                RichText::new(format!("MNXMN Auto Clicker v{}", current_version()))
                    .strong()
                    .color(Color32::from_rgb(241, 245, 249)),
            );
            ui.label(
                RichText::new("Build by SAKATA")
                    .strong()
                    .color(Color32::from_rgb(16, 185, 129)),
            );
        });
    }
}

fn load_logo_texture(ctx: &egui::Context) -> Option<egui::TextureHandle> {
    let bytes = include_bytes!("../assets/mnxmn_icon.png");
    let img = image::load_from_memory(bytes).ok()?.into_rgba8();
    let (w, h) = img.dimensions();
    let color_img =
        egui::ColorImage::from_rgba_unmultiplied([w as usize, h as usize], &img.into_raw());
    Some(ctx.load_texture("mnxmn_icon", color_img, egui::TextureOptions::LINEAR))
}

fn configure_mnxmn_theme(ctx: &egui::Context) {
    let mut style = (*ctx.style()).clone();
    style.visuals = egui::Visuals::dark();
    style.visuals.window_rounding = Rounding::same(8.0);
    style.visuals.panel_fill = Color32::from_rgb(11, 14, 20);
    style.visuals.extreme_bg_color = Color32::from_rgb(15, 19, 27);
    style.visuals.widgets.noninteractive.bg_fill = Color32::from_rgb(20, 25, 35);
    style.visuals.widgets.noninteractive.fg_stroke =
        Stroke::new(1.0_f32, Color32::from_rgb(203, 213, 225));
    style.visuals.widgets.inactive.bg_fill = Color32::from_rgb(28, 35, 49);
    style.visuals.widgets.inactive.rounding = Rounding::same(6.0);
    style.visuals.widgets.hovered.bg_fill = Color32::from_rgb(38, 47, 65);
    style.visuals.widgets.hovered.rounding = Rounding::same(6.0);
    style.visuals.widgets.active.bg_fill = Color32::from_rgb(16, 185, 129);
    style.visuals.widgets.active.rounding = Rounding::same(6.0);
    style.visuals.selection.bg_fill = Color32::from_rgb(16, 185, 129);
    style.spacing.item_spacing = Vec2::new(8.0, 8.0);
    style.spacing.button_padding = Vec2::new(11.0, 5.5);
    style.spacing.slider_width = 180.0;
    ctx.set_style(style);
}

fn section_card(ui: &mut egui::Ui, title: &str, add_contents: impl FnOnce(&mut egui::Ui)) {
    egui::Frame::none()
        .fill(Color32::from_rgb(20, 25, 35))
        .rounding(Rounding::same(10.0))
        .stroke(Stroke::new(1.0_f32, Color32::from_rgb(33, 41, 56)))
        .inner_margin(egui::Margin::same(14.0))
        .show(ui, |ui| {
            ui.set_min_width(ui.available_width());
            ui.label(
                RichText::new(title)
                    .size(13.0)
                    .strong()
                    .color(Color32::from_rgb(241, 245, 249)),
            );
            ui.add_space(6.0);
            add_contents(ui);
        });
}

fn badge(ui: &mut egui::Ui, text: &str, bg: Color32) {
    egui::Frame::none()
        .fill(bg)
        .rounding(Rounding::same(5.0))
        .inner_margin(egui::Margin::symmetric(7.0, 2.5))
        .show(ui, |ui| {
            ui.label(
                RichText::new(text)
                    .size(10.5)
                    .strong()
                    .color(Color32::from_rgb(203, 213, 225)),
            );
        });
}

fn status_pill(ui: &mut egui::Ui, text: &str, dot: Color32, bg: Color32) {
    egui::Frame::none()
        .fill(bg)
        .rounding(Rounding::same(12.0))
        .stroke(Stroke::new(1.0_f32, dot.gamma_multiply(0.35)))
        .inner_margin(egui::Margin::symmetric(10.0, 4.0))
        .show(ui, |ui| {
            ui.horizontal(|ui| {
                let (rect, _) = ui.allocate_exact_size(Vec2::new(7.0, 7.0), egui::Sense::hover());
                ui.painter().circle_filled(rect.center(), 3.5, dot);
                ui.label(RichText::new(text).size(11.0).strong().color(dot));
            });
        });
}

fn metric_tile(ui: &mut egui::Ui, label: &str, value: &str) {
    egui::Frame::none()
        .fill(Color32::from_rgb(20, 25, 35))
        .rounding(Rounding::same(8.0))
        .stroke(Stroke::new(1.0_f32, Color32::from_rgb(33, 41, 56)))
        .inner_margin(egui::Margin::symmetric(10.0, 7.0))
        .show(ui, |ui| {
            ui.set_min_width(ui.available_width());
            ui.vertical(|ui| {
                ui.label(
                    RichText::new(label)
                        .size(9.5)
                        .strong()
                        .color(Color32::from_rgb(100, 116, 139)),
                );
                ui.label(
                    RichText::new(value)
                        .monospace()
                        .size(14.5)
                        .strong()
                        .color(Color32::from_rgb(241, 245, 249)),
                );
            });
        });
}

fn tab_button(ui: &mut egui::Ui, current: &mut ActiveTab, tab: ActiveTab, label: &str) {
    let selected = *current == tab;
    let fill = if selected {
        Color32::from_rgb(28, 37, 54)
    } else {
        Color32::TRANSPARENT
    };
    let text_color = if selected {
        Color32::from_rgb(16, 185, 129)
    } else {
        Color32::from_rgb(148, 163, 184)
    };
    let stroke = if selected {
        Stroke::new(1.0_f32, Color32::from_rgb(44, 58, 82))
    } else {
        Stroke::NONE
    };
    let btn = egui::Button::new(RichText::new(label).size(12.5).strong().color(text_color))
        .fill(fill)
        .stroke(stroke)
        .rounding(Rounding::same(6.0))
        .min_size(Vec2::new(98.0, 28.0));
    if ui.add(btn).clicked() {
        *current = tab;
    }
}

fn format_duration_ms(ms: u64) -> String {
    let total_secs = ms / 1000;
    let tenths = (ms % 1000) / 100;
    let mins = total_secs / 60;
    let secs = total_secs % 60;
    format!("{mins:02}:{secs:02}.{tenths}")
}

fn common_macro_keys() -> Vec<u16> {
    let mut keys = vec![
        0x20, // Space
        0x0D, // Enter
        0x09, // Tab
        0x1B, // Esc
        0x08, // Backspace
        0x25, 0x26, 0x27, 0x28, // Arrows
    ];
    for vk in 0x41u16..=0x5Au16 {
        keys.push(vk); // A-Z
    }
    for vk in 0x30u16..=0x39u16 {
        keys.push(vk); // 0-9
    }
    for vk in 0x70u16..=0x7Bu16 {
        keys.push(vk); // F1-F12
    }
    keys
}
