mod components;
mod pages;
mod provider_editor;
mod state;
pub mod theme;

use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::{Duration, Instant};

use egui::RichText;
use genio_application::AppController;
use genio_domain::{
    AppLifecycleState, AuthMode, CaptureSource, CaptureState, ErrorAction, ThemeMode,
    ValidationStatus,
};
use tokio::runtime::Handle;
use tokio::sync::oneshot;
use uuid::Uuid;

use crate::components::{
    ButtonVariant, brand_logo, icon_button, nav_item, raised_card_frame, render_toast_stack,
    segmented_tab, show_modal_frame, status_badge, styled_button,
};
use crate::pages::{
    render_capture, render_diagnostics, render_history, render_overview, render_providers,
    render_questions, render_results, render_settings,
};
use crate::state::{NavPage, ResultTab, ShutdownPhase, UiLocalState, tr};
use crate::theme::{SPACE_SM, ThemeTokens, apply_theme};

/// Deterministic harness passed in `--ci-smoke` mode to verify real rendering & clean shutdown.
#[derive(Clone)]
pub struct CiSmokeConfig {
    pub target_frames: u32,
    pub completed: Arc<AtomicBool>,
}

pub struct GenioEguiApp {
    ctrl: Arc<AppController>,
    rt: Handle,
    local: UiLocalState,
    shutdown: ShutdownPhase,
    startup_listen_triggered: bool,
    event_bridge_started: bool,
    last_auto_nav_exam_id: Option<Uuid>,
    always_on_top: bool,
    mini_mode: bool,
    ci_smoke: Option<CiSmokeConfig>,
    rendered_frames: u32,
}

impl GenioEguiApp {
    pub fn new(ctrl: Arc<AppController>, rt: Handle) -> Self {
        Self::with_ci_smoke(ctrl, rt, None)
    }

    pub fn with_ci_smoke(
        ctrl: Arc<AppController>,
        rt: Handle,
        ci_smoke: Option<CiSmokeConfig>,
    ) -> Self {
        let mut local = UiLocalState::default();
        let snap = ctrl.snapshot();
        local.selected_analysis_mode = snap.config.analysis.default_mode;
        if let Some(ref def_id) = snap.config.default_provider_id {
            local.selected_provider_id = def_id.clone();
        }
        Self {
            ctrl,
            rt,
            local,
            shutdown: ShutdownPhase::Running,
            startup_listen_triggered: false,
            event_bridge_started: false,
            last_auto_nav_exam_id: None,
            always_on_top: false,
            mini_mode: false,
            ci_smoke,
            rendered_frames: 0,
        }
    }

    pub fn navigate_for_action(&mut self, action: ErrorAction) {
        match action {
            ErrorAction::OpenProviders => self.local.current_page = NavPage::Providers,
            ErrorAction::OpenCapture => self.local.current_page = NavPage::Capture,
            ErrorAction::OpenSettings => self.local.current_page = NavPage::Settings,
            ErrorAction::OpenDiagnostics => self.local.current_page = NavPage::Logs,
            ErrorAction::None | ErrorAction::Retry => {}
        }
    }

    fn begin_async_shutdown(&mut self, ctx: &egui::Context) {
        if matches!(
            self.shutdown,
            ShutdownPhase::ShuttingDown { .. } | ShutdownPhase::ReadyToClose
        ) {
            return;
        }
        let (done_tx, done_rx) = oneshot::channel();
        let ctrl = self.ctrl.clone();
        let repaint_ctx = ctx.clone();
        self.rt.spawn(async move {
            let _ = tokio::time::timeout(Duration::from_secs(6), ctrl.shutdown()).await;
            let _ = done_tx.send(());
            repaint_ctx.request_repaint();
        });
        self.shutdown = ShutdownPhase::ShuttingDown {
            started_at: Instant::now(),
            done_rx,
        };
    }

    fn start_event_repaint_bridge(&mut self, ctx: &egui::Context) {
        if self.event_bridge_started {
            return;
        }
        self.event_bridge_started = true;
        let mut rx = self.ctrl.events.subscribe();
        let repaint_ctx = ctx.clone();
        self.rt.spawn(async move {
            loop {
                match rx.recv().await {
                    Ok(_) => repaint_ctx.request_repaint(),
                    Err(tokio::sync::broadcast::error::RecvError::Lagged(_)) => {
                        repaint_ctx.request_repaint();
                    }
                    Err(tokio::sync::broadcast::error::RecvError::Closed) => break,
                }
            }
        });
    }

    fn handle_keyboard_shortcuts(&mut self, ctx: &egui::Context) {
        if ctx.egui_wants_keyboard_input() {
            return;
        }
        ctx.input(|i| {
            if !i.modifiers.command {
                return;
            }
            if i.key_pressed(egui::Key::Num1) {
                self.local.current_page = NavPage::Overview;
            } else if i.key_pressed(egui::Key::Num2) {
                self.local.current_page = NavPage::Capture;
            } else if i.key_pressed(egui::Key::Num3) {
                self.local.current_page = NavPage::Questions;
            } else if i.key_pressed(egui::Key::Num4) {
                self.local.current_page = NavPage::Results;
            } else if i.key_pressed(egui::Key::Num5) {
                self.local.current_page = NavPage::History;
            } else if i.key_pressed(egui::Key::Num6) {
                self.local.current_page = NavPage::Providers;
            } else if i.key_pressed(egui::Key::Num7) {
                self.local.current_page = NavPage::Logs;
            } else if i.key_pressed(egui::Key::Num8) {
                self.local.current_page = NavPage::Settings;
            }
        });
    }

    fn handle_shutdown_lifecycle(
        &mut self,
        ctx: &egui::Context,
        tokens: &ThemeTokens,
        has_active_jobs: bool,
        lang: genio_domain::Language,
    ) {
        enum Transition {
            None,
            ToRunning,
            ToConfirm,
            StartShutdown,
            ToReadyToClose,
        }

        let close_requested = ctx.input(|i| i.viewport().close_requested());
        let mut transition = Transition::None;

        match &mut self.shutdown {
            ShutdownPhase::Running => {
                if close_requested {
                    ctx.send_viewport_cmd(egui::ViewportCommand::CancelClose);
                    transition = if has_active_jobs {
                        Transition::ToConfirm
                    } else {
                        Transition::StartShutdown
                    };
                }
            }
            ShutdownPhase::ConfirmActiveJobs => {
                if close_requested {
                    ctx.send_viewport_cmd(egui::ViewportCommand::CancelClose);
                }
                let mut cancel_and_close = false;
                let mut keep_open = false;
                let escaped = show_modal_frame(
                    ctx,
                    "genio_shutdown_confirm_modal",
                    tr(
                        lang,
                        "Đang có tác vụ phân tích AI chạy",
                        "Analysis jobs are still running",
                    ),
                    420.0,
                    true,
                    tokens,
                    |ui| {
                        ui.label(
                            RichText::new(tr(
                                lang,
                                "Bạn có muốn hủy các job đang chạy và đóng Minato IOE an toàn?",
                                "Cancel active jobs and shut down Minato IOE cleanly?",
                            ))
                            .color(tokens.text_secondary),
                        );
                        ui.add_space(14.0);
                        ui.horizontal(|ui| {
                            if ui
                                .add(styled_button(
                                    tr(lang, "Giữ cửa sổ mở", "Keep open"),
                                    ButtonVariant::Secondary,
                                    tokens,
                                ))
                                .clicked()
                            {
                                keep_open = true;
                            }
                            if ui
                                .add(styled_button(
                                    tr(lang, "Hủy & Đóng", "Cancel and close"),
                                    ButtonVariant::Danger,
                                    tokens,
                                ))
                                .clicked()
                            {
                                cancel_and_close = true;
                            }
                        });
                    },
                );
                if keep_open || escaped {
                    transition = Transition::ToRunning;
                } else if cancel_and_close {
                    transition = Transition::StartShutdown;
                }
            }
            ShutdownPhase::ShuttingDown {
                started_at,
                done_rx,
            } => {
                if close_requested {
                    ctx.send_viewport_cmd(egui::ViewportCommand::CancelClose);
                }
                let finished =
                    done_rx.try_recv().is_ok() || started_at.elapsed() >= Duration::from_secs(7);
                if finished {
                    transition = Transition::ToReadyToClose;
                } else {
                    if started_at.elapsed() >= Duration::from_millis(150) {
                        let _ = show_modal_frame(
                            ctx,
                            "genio_shutting_down_modal",
                            tr(
                                lang,
                                "Đang đóng Minato IOE...",
                                "Shutting down Minato IOE...",
                            ),
                            340.0,
                            false,
                            tokens,
                            |ui| {
                                ui.horizontal(|ui| {
                                    ui.spinner();
                                    ui.label(
                                        RichText::new(tr(
                                            lang,
                                            "Đang lưu dữ liệu và dừng tiến trình nền...",
                                            "Flushing storage and stopping background tasks...",
                                        ))
                                        .color(tokens.text_secondary),
                                    );
                                });
                            },
                        );
                    }
                    ctx.request_repaint_after(Duration::from_millis(80));
                }
            }
            ShutdownPhase::ReadyToClose => {}
        }

        match transition {
            Transition::None => {}
            Transition::ToRunning => self.shutdown = ShutdownPhase::Running,
            Transition::ToConfirm => self.shutdown = ShutdownPhase::ConfirmActiveJobs,
            Transition::StartShutdown => self.begin_async_shutdown(ctx),
            Transition::ToReadyToClose => {
                self.shutdown = ShutdownPhase::ReadyToClose;
                ctx.send_viewport_cmd(egui::ViewportCommand::Close);
            }
        }
    }
}

impl eframe::App for GenioEguiApp {
    fn ui(&mut self, ui: &mut egui::Ui, _frame: &mut eframe::Frame) {
        let ctx = ui.ctx().clone();
        self.start_event_repaint_bridge(&ctx);

        let snap = self.ctrl.snapshot();
        let lang = snap.config.app.language;

        // Auto-listen on startup when enabled & browser is available (disabled in --ci-smoke)
        if !self.startup_listen_triggered {
            self.startup_listen_triggered = true;
            if self.ci_smoke.is_none()
                && snap.config.capture.auto_listen_on_startup
                && !snap.discovered_browsers.is_empty()
                && snap.active_capture_session_id.is_none()
            {
                let c = self.ctrl.clone();
                self.rt.spawn(async move {
                    if let Err(e) = c.start_browser_capture().await {
                        c.push_notification(
                            genio_domain::NotificationLevel::Warning,
                            "Auto-Listen",
                            &e.details().user_message,
                            ErrorAction::OpenCapture,
                        );
                    }
                });
            }
        }

        // Auto-jump to Quick Answer Board whenever BrowserCdp captures a new exam
        if snap.config.capture.auto_show_results_on_capture
            && let Some(ref exam) = snap.current_exam
            && exam.source == CaptureSource::BrowserCdp
            && self.last_auto_nav_exam_id != Some(exam.id)
        {
            self.last_auto_nav_exam_id = Some(exam.id);
            self.local.current_page = NavPage::Results;
            self.local.result_tab = ResultTab::QuickBoard;
        }

        // Global drag-and-drop JSON import
        let dropped = ctx.input(|i| i.raw.dropped_files.clone());
        if let Some(file) = dropped.first() {
            let bytes_opt = if let Ok(b) = file.bytes() {
                Some(b)
            } else {
                std::fs::read(file.path()).ok()
            };
            if let Some(bytes) = bytes_opt {
                let preview = self
                    .ctrl
                    .preview_import_json(CaptureSource::JsonImport, &bytes);
                self.local.import_error = preview.error_message.clone();
                self.local.import_preview = Some(preview);
                self.local.current_page = NavPage::Capture;
            }
        }

        self.handle_keyboard_shortcuts(&ctx);

        let reduce_motion = snap.config.app.reduce_motion || snap.config.app.low_resource_mode;
        let tokens = apply_theme(
            &ctx,
            snap.config.app.theme,
            snap.config.app.ui_scale,
            reduce_motion,
        );

        // Non-blocking shutdown state machine (zero block_on on UI thread)
        self.handle_shutdown_lifecycle(&ctx, &tokens, !snap.active_jobs.is_empty(), lang);

        // Event-driven repaint cadence
        if !snap.active_jobs.is_empty() {
            let ms = if snap.config.app.low_resource_mode {
                300
            } else {
                150
            };
            ctx.request_repaint_after(Duration::from_millis(ms));
        } else if snap.active_capture_session_id.is_some() {
            let ms = if snap.config.app.low_resource_mode {
                2000
            } else {
                1000
            };
            ctx.request_repaint_after(Duration::from_millis(ms));
        }

        let win_width = ctx.content_rect().width();
        let is_listening = snap.active_capture_session_id.is_some();

        // Top Command Bar (54 px)
        egui::Panel::top("genio_topbar")
            .exact_size(54.0)
            .frame(
                egui::Frame::NONE
                    .fill(tokens.bg_sidebar)
                    .stroke(egui::Stroke::new(1.0, tokens.border_subtle))
                    .inner_margin(egui::Margin::symmetric(16, 10)),
            )
            .show(ui, |ui| {
                ui.horizontal_centered(|ui| {
                    if self.mini_mode {
                        brand_logo(ui, &tokens, 24.0);
                        ui.add_space(4.0);
                    }
                    let page_title = match self.local.current_page {
                        NavPage::Overview => tr(lang, "Tổng quan", "Overview"),
                        NavPage::Capture => tr(lang, "Thu thập & Import", "Capture & Import"),
                        NavPage::Questions => tr(lang, "Câu hỏi", "Questions"),
                        NavPage::Results => tr(lang, "Bảng đáp án", "Answers"),
                        NavPage::History => tr(lang, "Lịch sử", "History"),
                        NavPage::Providers => "AI Providers",
                        NavPage::Logs => "Diagnostics",
                        NavPage::Settings => tr(lang, "Cài đặt", "Settings"),
                    };
                    ui.label(
                        RichText::new(page_title)
                            .strong()
                            .size(15.5)
                            .color(tokens.text_primary),
                    );
                    ui.add_space(SPACE_SM);

                    if !snap.active_jobs.is_empty() {
                        status_badge(
                            ui,
                            tr(lang, "● Đang giải AI", "● Solving"),
                            tokens.accent_primary,
                        );
                    } else if snap.lifecycle == AppLifecycleState::SecretsUnavailable {
                        status_badge(
                            ui,
                            tr(lang, "● Keyring bị khóa", "● Keyring Locked"),
                            tokens.status_danger,
                        );
                    } else if is_listening {
                        status_badge(
                            ui,
                            tr(lang, "● Đang lắng nghe", "● Listening"),
                            tokens.status_success,
                        );
                    } else if snap.lifecycle == AppLifecycleState::Ready {
                        status_badge(ui, tr(lang, "● Sẵn sàng", "● Ready"), tokens.status_success);
                    } else {
                        status_badge(
                            ui,
                            tr(lang, "● Cần API Key", "● Setup Needed"),
                            tokens.status_warning,
                        );
                    }

                    if win_width >= 820.0 {
                        let def_prof = snap
                            .config
                            .providers
                            .iter()
                            .find(|p| p.is_default)
                            .or_else(|| snap.config.providers.first());
                        if let Some(p) = def_prof {
                            status_badge(ui, &p.model, tokens.accent_secondary);
                        }
                    }

                    ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                        if icon_button(
                            ui,
                            "◈",
                            tr(lang, "Ghim nổi cửa sổ (Always on top)", "Pin window on top"),
                            self.always_on_top,
                            &tokens,
                        )
                        .clicked()
                        {
                            self.always_on_top = !self.always_on_top;
                            ctx.send_viewport_cmd(egui::ViewportCommand::WindowLevel(
                                if self.always_on_top {
                                    egui::WindowLevel::AlwaysOnTop
                                } else {
                                    egui::WindowLevel::Normal
                                },
                            ));
                        }

                        if icon_button(
                            ui,
                            if self.mini_mode { "◰" } else { "◫" },
                            tr(
                                lang,
                                "Bật/tắt chế độ gọn (Mini mode)",
                                "Toggle compact mode",
                            ),
                            self.mini_mode,
                            &tokens,
                        )
                        .clicked()
                        {
                            self.mini_mode = !self.mini_mode;
                        }

                        // Instant Dark / Light theme toggle
                        let theme_glyph = if tokens.is_dark { "☀" } else { "☾" };
                        if icon_button(
                            ui,
                            theme_glyph,
                            tr(
                                lang,
                                "Đổi giao diện Sáng / Tối",
                                "Toggle Dark / Light theme",
                            ),
                            false,
                            &tokens,
                        )
                        .clicked()
                        {
                            let mut cfg = snap.config.clone();
                            cfg.app.theme = if tokens.is_dark {
                                ThemeMode::Light
                            } else {
                                ThemeMode::Dark
                            };
                            self.local.settings_draft = None;
                            let c = self.ctrl.clone();
                            self.rt.spawn(async move {
                                let _ = c.save_config(cfg).await;
                            });
                        }

                        ui.add_space(4.0);

                        if is_listening {
                            if ui
                                .add(styled_button(
                                    tr(lang, "Dừng lắng nghe", "Stop"),
                                    ButtonVariant::Secondary,
                                    &tokens,
                                ))
                                .clicked()
                            {
                                let c = self.ctrl.clone();
                                self.rt.spawn(async move {
                                    c.stop_browser_capture().await;
                                });
                            }
                        } else if !snap.discovered_browsers.is_empty()
                            && ui
                                .add(styled_button(
                                    tr(lang, "▶ Lắng nghe", "▶ Listen"),
                                    ButtonVariant::Primary,
                                    &tokens,
                                ))
                                .clicked()
                        {
                            let c = self.ctrl.clone();
                            self.rt.spawn(async move {
                                let _ = c.start_browser_capture().await;
                            });
                        }
                    });
                });
            });

        // Compact mode navigation strip
        if self.mini_mode {
            egui::Panel::top("genio_mini_nav")
                .exact_size(40.0)
                .frame(
                    egui::Frame::NONE
                        .fill(tokens.bg_sidebar)
                        .stroke(egui::Stroke::new(1.0, tokens.border_subtle))
                        .inner_margin(egui::Margin::symmetric(12, 6)),
                )
                .show(ui, |ui| {
                    ui.horizontal_centered(|ui| {
                        for (page, lbl) in [
                            (NavPage::Results, tr(lang, "Đáp án", "Answers")),
                            (NavPage::Capture, tr(lang, "Thu thập", "Capture")),
                            (NavPage::Questions, tr(lang, "Câu hỏi", "Questions")),
                            (NavPage::Providers, "AI"),
                            (NavPage::Settings, tr(lang, "Cài đặt", "Settings")),
                        ] {
                            if segmented_tab(ui, &tokens, self.local.current_page == page, lbl)
                                .clicked()
                            {
                                self.local.current_page = page;
                            }
                        }
                    });
                });
        }

        // Modern Sidebar (224 px expanded / 68 px collapsed)
        if !self.mini_mode {
            let compact = self.local.sidebar_collapsed || win_width < 940.0;
            let sidebar_width = if compact { 68.0 } else { 224.0 };

            let q_badge = snap
                .current_exam
                .as_ref()
                .map(|e| e.questions.len().to_string());
            let res_badge = snap.current_result.as_ref().map(|r| {
                let v = r
                    .items
                    .iter()
                    .filter(|i| i.validation_status == ValidationStatus::Valid)
                    .count();
                (
                    format!("{v}/{}", r.items.len()),
                    if r.needs_review {
                        tokens.status_warning
                    } else {
                        tokens.status_success
                    },
                )
            });
            let hist_badge = if !snap.history.is_empty() {
                Some(snap.history.len().to_string())
            } else {
                None
            };

            egui::Panel::left("genio_sidebar")
                .exact_size(sidebar_width)
                .resizable(false)
                .frame(
                    egui::Frame::NONE
                        .fill(tokens.bg_sidebar)
                        .stroke(egui::Stroke::new(1.0, tokens.border_subtle))
                        .inner_margin(egui::Margin::symmetric(12, 14)),
                )
                .show(ui, |ui| {
                    // Brand Header
                    ui.horizontal(|ui| {
                        brand_logo(ui, &tokens, 30.0);
                        if !compact {
                            ui.add_space(4.0);
                            ui.vertical(|ui| {
                                ui.spacing_mut().item_spacing.y = 0.0;
                                ui.label(
                                    RichText::new("Minato IOE")
                                        .size(15.0)
                                        .strong()
                                        .color(tokens.text_primary),
                                );
                                ui.label(
                                    RichText::new("IOE AI Studio")
                                        .size(10.5)
                                        .color(tokens.text_disabled),
                                );
                            });
                            ui.with_layout(
                                egui::Layout::right_to_left(egui::Align::Center),
                                |ui| {
                                    if icon_button(
                                        ui,
                                        "«",
                                        tr(lang, "Thu gọn thanh bên", "Collapse sidebar"),
                                        false,
                                        &tokens,
                                    )
                                    .clicked()
                                    {
                                        self.local.sidebar_collapsed = true;
                                    }
                                },
                            );
                        }
                    });
                    if compact {
                        ui.add_space(6.0);
                        ui.centered_and_justified(|ui| {
                            if icon_button(
                                ui,
                                "»",
                                tr(lang, "Mở rộng thanh bên", "Expand sidebar"),
                                false,
                                &tokens,
                            )
                            .clicked()
                            {
                                self.local.sidebar_collapsed = false;
                            }
                        });
                    }

                    ui.add_space(16.0);
                    if !compact {
                        ui.label(
                            RichText::new(tr(lang, "KHÔNG GIAN LÀM VIỆC", "WORKSPACE"))
                                .size(10.5)
                                .strong()
                                .color(tokens.text_disabled),
                        );
                        ui.add_space(4.0);
                    }

                    let capture_badge = if is_listening {
                        Some(("LIVE", tokens.status_success))
                    } else {
                        None
                    };
                    if nav_item(
                        ui,
                        &tokens,
                        "◈",
                        tr(lang, "Tổng quan", "Overview"),
                        self.local.current_page == NavPage::Overview,
                        compact,
                        None,
                    )
                    .clicked()
                    {
                        self.local.current_page = NavPage::Overview;
                    }
                    if nav_item(
                        ui,
                        &tokens,
                        "◎",
                        tr(lang, "Thu thập", "Capture"),
                        self.local.current_page == NavPage::Capture,
                        compact,
                        capture_badge,
                    )
                    .clicked()
                    {
                        self.local.current_page = NavPage::Capture;
                    }
                    if nav_item(
                        ui,
                        &tokens,
                        "▤",
                        tr(lang, "Câu hỏi", "Questions"),
                        self.local.current_page == NavPage::Questions,
                        compact,
                        q_badge.as_deref().map(|s| (s, tokens.accent_primary)),
                    )
                    .clicked()
                    {
                        self.local.current_page = NavPage::Questions;
                    }
                    if nav_item(
                        ui,
                        &tokens,
                        "◆",
                        tr(lang, "Đáp án", "Answers"),
                        self.local.current_page == NavPage::Results,
                        compact,
                        res_badge.as_ref().map(|(s, c)| (s.as_str(), *c)),
                    )
                    .clicked()
                    {
                        self.local.current_page = NavPage::Results;
                    }
                    if nav_item(
                        ui,
                        &tokens,
                        "◷",
                        tr(lang, "Lịch sử", "History"),
                        self.local.current_page == NavPage::History,
                        compact,
                        hist_badge.as_deref().map(|s| (s, tokens.text_secondary)),
                    )
                    .clicked()
                    {
                        self.local.current_page = NavPage::History;
                    }

                    ui.add_space(12.0);
                    ui.separator();
                    ui.add_space(10.0);

                    if !compact {
                        ui.label(
                            RichText::new(tr(lang, "HỆ THỐNG", "SYSTEM"))
                                .size(10.5)
                                .strong()
                                .color(tokens.text_disabled),
                        );
                        ui.add_space(4.0);
                    }

                    let api_ok = snap.config.providers.iter().any(|p| {
                        p.enabled
                            && (p.auth_mode == AuthMode::None
                                || snap.secret_present.contains(&p.id))
                    });
                    let prov_badge = if !api_ok {
                        Some(("!", tokens.status_warning))
                    } else {
                        None
                    };
                    if nav_item(
                        ui,
                        &tokens,
                        "◉",
                        "AI Providers",
                        self.local.current_page == NavPage::Providers,
                        compact,
                        prov_badge,
                    )
                    .clicked()
                    {
                        self.local.current_page = NavPage::Providers;
                    }
                    if nav_item(
                        ui,
                        &tokens,
                        "≡",
                        "Diagnostics",
                        self.local.current_page == NavPage::Logs,
                        compact,
                        None,
                    )
                    .clicked()
                    {
                        self.local.current_page = NavPage::Logs;
                    }
                    if nav_item(
                        ui,
                        &tokens,
                        "▣",
                        tr(lang, "Cài đặt", "Settings"),
                        self.local.current_page == NavPage::Settings,
                        compact,
                        None,
                    )
                    .clicked()
                    {
                        self.local.current_page = NavPage::Settings;
                    }

                    // Bottom System Status Dock
                    ui.with_layout(egui::Layout::bottom_up(egui::Align::LEFT), |ui| {
                        if !compact {
                            raised_card_frame(&tokens, tokens.border_subtle)
                                .inner_margin(egui::Margin::symmetric(11, 9))
                                .show(ui, |ui| {
                                    ui.set_min_width(ui.available_width());
                                    let browser_col = match snap.capture_state {
                                        CaptureState::Listening | CaptureState::PayloadReceived => {
                                            tokens.status_success
                                        }
                                        CaptureState::Failed(_) => tokens.status_danger,
                                        _ => tokens.text_disabled,
                                    };
                                    let browser_lbl = match snap.capture_state {
                                        CaptureState::Listening | CaptureState::PayloadReceived => {
                                            tr(lang, "Browser: Đang nghe", "Browser: Live")
                                        }
                                        CaptureState::Failed(_) => "Browser: Lỗi",
                                        _ => tr(lang, "Browser: Chờ", "Browser: Idle"),
                                    };
                                    ui.horizontal(|ui| {
                                        ui.label(RichText::new("●").small().color(browser_col));
                                        ui.label(
                                            RichText::new(browser_lbl)
                                                .small()
                                                .color(tokens.text_secondary),
                                        );
                                    });
                                    ui.horizontal(|ui| {
                                        ui.label(RichText::new("●").small().color(if api_ok {
                                            tokens.status_success
                                        } else {
                                            tokens.status_warning
                                        }));
                                        ui.label(
                                            RichText::new(if api_ok {
                                                tr(lang, "AI: Sẵn sàng", "AI: Ready")
                                            } else {
                                                tr(lang, "AI: Thiếu key", "AI: No key")
                                            })
                                            .small()
                                            .color(tokens.text_secondary),
                                        );
                                    });
                                    ui.add_space(2.0);
                                    ui.label(
                                        RichText::new(format!(
                                            "v{} · Ctrl+1..8",
                                            env!("CARGO_PKG_VERSION")
                                        ))
                                        .size(10.5)
                                        .color(tokens.text_disabled),
                                    );
                                });
                        }
                    });
                });
        }

        // Main content area
        egui::CentralPanel::default()
            .frame(egui::Frame::NONE.fill(tokens.bg_canvas))
            .show(ui, |ui| {
                let mut nav_action = None;
                let margin = if self.mini_mode {
                    12
                } else if win_width < 1000.0 {
                    16
                } else {
                    22
                };
                egui::Frame::NONE
                    .inner_margin(egui::Margin::same(margin))
                    .show(ui, |ui| match self.local.current_page {
                        NavPage::Overview => {
                            nav_action = render_overview(
                                ui,
                                &tokens,
                                &snap,
                                &mut self.local,
                                &self.ctrl,
                                &self.rt,
                            );
                        }
                        NavPage::Capture => {
                            render_capture(
                                ui,
                                &tokens,
                                &snap,
                                &mut self.local,
                                &self.ctrl,
                                &self.rt,
                            );
                        }
                        NavPage::Questions => {
                            render_questions(
                                ui,
                                &tokens,
                                &snap,
                                &mut self.local,
                                &self.ctrl,
                                &self.rt,
                            );
                        }
                        NavPage::Results => {
                            render_results(
                                ui,
                                &tokens,
                                &snap,
                                &mut self.local,
                                &self.ctrl,
                                &self.rt,
                            );
                        }
                        NavPage::History => {
                            render_history(
                                ui,
                                &tokens,
                                &snap,
                                &mut self.local,
                                &self.ctrl,
                                &self.rt,
                            );
                        }
                        NavPage::Providers => {
                            render_providers(
                                ui,
                                &tokens,
                                &snap,
                                &mut self.local,
                                &self.ctrl,
                                &self.rt,
                            );
                        }
                        NavPage::Logs => {
                            render_diagnostics(
                                ui,
                                &tokens,
                                &snap,
                                &mut self.local,
                                &self.ctrl,
                                &self.rt,
                            );
                        }
                        NavPage::Settings => {
                            render_settings(
                                ui,
                                &tokens,
                                &snap,
                                &mut self.local,
                                &self.ctrl,
                                &self.rt,
                            );
                        }
                    });
                if let Some(act) = nav_action {
                    self.navigate_for_action(act);
                }
            });

        // Toast notification host (max 3 visible)
        if render_toast_stack(&ctx, &tokens, &mut self.local.toasts) {
            ctx.request_repaint_after(Duration::from_millis(250));
        }

        // Deterministic CI GUI smoke test driver
        if let Some(smoke) = self.ci_smoke.clone() {
            self.rendered_frames = self.rendered_frames.saturating_add(1);
            match self.rendered_frames {
                1 => self.local.current_page = NavPage::Overview,
                2 => self.local.current_page = NavPage::Questions,
                3 => self.local.current_page = NavPage::Results,
                4 => self.local.current_page = NavPage::Settings,
                _ => {}
            }
            if self.rendered_frames >= smoke.target_frames {
                smoke.completed.store(true, Ordering::SeqCst);
                self.begin_async_shutdown(&ctx);
            } else {
                ctx.request_repaint();
            }
        }
    }
}
