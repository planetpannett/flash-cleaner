#![windows_subsystem = "windows"]
//! Flash Cleaner — a PC cleaner with the same layout and features as the original,
//! rebuilt in Rust with eframe/egui.
mod browsers;
mod cookies;
mod history;
mod driver_match;
mod drivers_local;
mod icons;
mod more_pages;
mod pages;
mod registry;
mod repair;
mod restore;
mod rawwipe;
mod rules;
mod schedule;
mod settings;
mod storage;
mod system;
mod theme;
mod update;
mod widgets;
mod wincleanup;
mod wipe_std;
mod wiper;

use eframe::egui::{self, pos2, vec2, Align2, Color32, FontData, FontDefinitions, FontFamily, Rect, Rounding, Sense, Stroke};
use std::path::PathBuf;
use std::sync::mpsc::{channel, Receiver, Sender};
use theme::*;
use widgets::{bold, regular};

pub const APP_NAME: &str = "Flash Cleaner";

pub const VERSION: &str = concat!("v", env!("CARGO_PKG_VERSION"), " (64-bit)");

#[derive(Clone, Copy, PartialEq, Eq, Debug, Hash)]
pub enum Page {
    Health,
    Custom,
    Perf,
    Drivers,
    Software,
    Tools,
    Options,
}

const MENU: [(Page, &str); 7] = [
    (Page::Health, "Health Check"),
    (Page::Custom, "Custom Clean"),
    (Page::Perf, "Optimizer"),
    (Page::Drivers, "Driver Updater"),
    (Page::Software, "Software Updater"),
    (Page::Tools, "Tools"),
    (Page::Options, "Options"),
];

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Purpose {
    Custom,
    Health,
}

pub enum Msg {
    Facts(system::SysFacts),
    Startup(Vec<system::StartupItem>),
    Programs(Vec<system::Program>),
    Drivers(Vec<system::Driver>),
    DriverUpdates(Option<Vec<system::DriverUpdate>>),
    DriversInstalled(system::DriverInstallReport),
    /// Every device and its driver (for problem devices and maker links).
    DeviceInventory(drivers_local::Inventory),
    DriverFolderPicked(Option<String>),
    DriverFolderScanned(drivers_local::FolderScan),
    LocalDriversInstalled(drivers_local::LocalInstallReport),
    /// Browsers were asked to close: the ones still open, and the clean to run now.
    BrowsersClosed(Vec<String>, pages::Pending),
    /// Scheduled clean: next run text (None = no schedule).
    ScheduleStatus(Option<String>),
    ScheduleApplied(Result<Option<String>, String>),
    /// Tools > Windows Clean-up results.
    WinCleanup(wincleanup::Msg),
    Upgrades(Option<Vec<system::Upgrade>>),
    UpgradeDone(system::UpgradeOutcome),
    Status(Purpose, String, f32),
    Analysed(Purpose, Vec<(usize, rules::Found)>, f32),
    Cleaned(Purpose, Vec<(usize, rules::Cleaned)>, f32),
    Disk(pages::DiskReport),
    Dups(Vec<pages::DupGroup>),
    RegStatus(String),
    RegScanned(Vec<registry::Issue>),
    RegFixed(registry::FixReport),
    ExcludePicked(Option<String>),
    IncludePicked(Option<String>),
    RestoreList(Result<Vec<restore::Point>, String>),
    RestoreDone(Result<String, String>),
    Cookies(Vec<cookies::Site>, Vec<String>),
    /// Duplicate list saved: None = cancelled, Some(Ok(path)) / Some(Err(reason)).
    DupSaved(Option<Result<String, String>>),
    Volumes(Vec<storage::Volume>, Vec<storage::Pool>),
    Pools(Vec<storage::Pool>, Vec<storage::FreeDisk>),
    Uninstalled(system::UninstallOutcome),
    UninstallFinished,
    Heavy(Vec<system::AppUsage>),
}

/// "Close these browsers first?" before a clean.
pub struct BrowserAsk {
    pub running: Vec<browsers::Running>,
    pub then: pages::Pending,
}

pub struct Confirm {
    pub title: String,
    pub text: String,
    pub ok: String,
    pub action: pages::Pending,
}

pub struct App {
    pub page: Page,
    pub tx: Sender<Msg>,
    rx: Receiver<Msg>,
    pub ctx: egui::Context,
    pub settings: settings::Settings,
    pub rules: Vec<rules::Rule>,
    pub facts: system::SysFacts,
    pub startup: Option<Vec<system::StartupItem>>,
    pub programs: Option<Vec<system::Program>>,
    pub drivers: Option<Vec<system::Driver>>,
    pub upgrades: Option<Option<Vec<system::Upgrade>>>,
    pub loading_drivers: bool,
    pub driver_updates: Option<Option<Vec<system::DriverUpdate>>>,
    pub drv: more_pages::DrvState,
    pub loading_upgrades: bool,
    pub confirm: Option<Confirm>,
    pub browser_ask: Option<BrowserAsk>,
    /// Set when the person chose to clean without closing browsers (or they were just closed).
    pub browser_skip_once: bool,
    /// Options > History, loaded when the tab opens.
    pub history: Option<Vec<history::Entry>>,
    pub toast: Option<(String, f64)>,
    pub custom: pages::CustomState,
    pub health: pages::HealthState,
    pub perf: pages::PerfState,
    pub soft: pages::SoftState,
    pub tools: pages::ToolsState,
    pub options_tab: usize,
    /// Badge counts already seen (badge hides after the page is opened).
    pub badge_seen: std::collections::HashMap<Page, usize>,
    /// Text typed into Options > Exclude.
    pub exclude_input: String,
    pub heavy: Option<Vec<system::AppUsage>>,
    pub heavy_loading: bool,
    pub close_target: Option<String>,
    screenshot: Option<PathBuf>,
    frame: u32,
    shot_requested: bool,
    maximized: bool,
    /// The delayed background checks have been started.
    bg_started: bool,
    /// Flash Cleaner's own update check (Options > About > Updates).
    pub update: std::sync::Arc<std::sync::Mutex<update::State>>,
}

impl App {
    fn new(cc: &eframe::CreationContext<'_>, screenshot: Option<PathBuf>) -> App {
        install_fonts(&cc.egui_ctx);
        let (tx, rx) = channel();
        let settings = settings::Settings::load();
        // Default: follow Windows' light/dark setting (and keep following it while it changes).
        theme::set_dark(settings.dark_mode.unwrap_or_else(system::windows_prefers_dark_fast));
        theme::set_follow_system(settings.dark_mode.is_none());
        apply_style(&cc.egui_ctx);
        apply_theme_icon(&cc.egui_ctx);
        if screenshot.is_none() {
            follow_windows_theme(cc.egui_ctx.clone());
        }
        let mut rules = rules::catalogue();
        rules.extend(rules::custom_rule(&settings.includes));
        let mut app = App {
            page: Page::Health,
            tx,
            rx,
            ctx: cc.egui_ctx.clone(),
            custom: pages::CustomState::new(&rules, &settings),
            settings,
            rules,
            facts: system::SysFacts::default(),
            startup: None,
            programs: None,
            drivers: None,
            upgrades: None,
            loading_drivers: false,
            driver_updates: None,
            drv: more_pages::DrvState::default(),
            loading_upgrades: false,
            confirm: None,
            browser_ask: None,
            browser_skip_once: false,
            history: None,
            toast: None,
            health: pages::HealthState::default(),
            perf: pages::PerfState::default(),
            soft: pages::SoftState::default(),
            tools: pages::ToolsState::default(),
            options_tab: 0,
            badge_seen: Default::default(),
            exclude_input: String::new(),
            heavy: None,
            heavy_loading: false,
            close_target: None,
            screenshot,
            frame: 0,
            shot_requested: false,
            maximized: false,
            bg_started: false,
            update: std::sync::Arc::new(std::sync::Mutex::new(update::State::Idle)),
        };
        // A quick look on GitHub for a newer Flash Cleaner (no PowerShell, just one web request).
        if app.screenshot.is_none() && app.settings.check_app_updates {
            let c = app.ctx.clone();
            update::check_in_background(app.update.clone(), move || c.request_repaint());
        }
        app.spawn(|| Msg::Facts(system::facts()));
        // Keep the Start menu shortcut (with the app icon) in place on normal starts.
        if app.screenshot.is_none() && app.settings.start_menu {
            std::thread::spawn(|| {
                system::ensure_start_menu_shortcut();
            });
        }
        app.spawn(|| Msg::Startup(system::startup_items()));
        // Driver and app update checks run PowerShell/winget. They wait until the window has
        // been open a little while and then run one after another (or straight away when their
        // page is opened), rather than starting several hidden PowerShells the moment the app
        // launches — that burst is what antivirus behaviour checks flag.
        app
    }

    /// The delayed background checks: one thread, one PowerShell at a time.
    pub fn load_background(&mut self) {
        let want_drivers = !self.loading_drivers && self.drivers.is_none();
        let want_upgrades = self.settings.update_check && !self.loading_upgrades && self.upgrades.is_none();
        if want_drivers {
            self.loading_drivers = true;
            self.driver_updates = None;
        }
        if want_upgrades {
            self.loading_upgrades = true;
        }
        let sched = (self.settings.schedule != 0).then(|| self.settings.clone());
        if !want_drivers && !want_upgrades && sched.is_none() {
            return;
        }
        let tx = self.tx.clone();
        let ctx = self.ctx.clone();
        std::thread::spawn(move || {
            if let Some(s) = sched {
                schedule::refresh_if_limited(&s);
            }
            let send = |m: Msg| {
                let _ = tx.send(m);
                ctx.request_repaint();
            };
            if want_drivers {
                send(Msg::Drivers(system::drivers()));
                send(Msg::DriverUpdates(system::driver_updates()));
                send(Msg::DeviceInventory(drivers_local::inventory()));
            }
            if want_upgrades {
                send(Msg::Upgrades(if system::winget_available() { system::winget_upgrades() } else { None }));
            }
        });
    }

    /// Run work on a background thread and wake the window when it is done.
    /// Options > Include changed: rebuild the "Custom Files and Folders" item in Custom Clean.
    pub fn refresh_custom_rule(&mut self) {
        self.settings.save();
        self.rules.retain(|r| r.key != rules::CUSTOM_KEY);
        self.rules.extend(rules::custom_rule(&self.settings.includes));
        self.custom = pages::CustomState::new(&self.rules, &self.settings);
    }

    pub fn spawn(&self, job: impl FnOnce() -> Msg + Send + 'static) {
        let tx = self.tx.clone();
        let ctx = self.ctx.clone();
        std::thread::spawn(move || {
            let _ = tx.send(job());
            ctx.request_repaint();
        });
    }

    pub fn load_drivers(&mut self) {
        if self.loading_drivers {
            return;
        }
        self.loading_drivers = true;
        self.driver_updates = None;
        self.spawn(|| Msg::Drivers(system::drivers()));
        self.spawn(|| Msg::DriverUpdates(system::driver_updates()));
        self.spawn(|| Msg::DeviceInventory(drivers_local::inventory()));
    }

    pub fn load_upgrades(&mut self) {
        if self.loading_upgrades {
            return;
        }
        self.loading_upgrades = true;
        self.spawn(|| Msg::Upgrades(if system::winget_available() { system::winget_upgrades() } else { None }));
    }

    pub fn reload_startup(&self) {
        self.spawn(|| Msg::Startup(system::startup_items()));
    }

    pub fn toast(&mut self, text: impl Into<String>) {
        let now = self.ctx.input(|i| i.time);
        self.toast = Some((text.into(), now + 4.0));
    }

    /// Ask before doing something, unless the person turned warnings off.
    pub fn ask(&mut self, title: &str, text: &str, ok: &str, action: pages::Pending) {
        if self.settings.hide_warnings {
            pages::run_pending(self, action);
        } else {
            self.confirm = Some(Confirm { title: title.into(), text: text.into(), ok: ok.into(), action });
        }
    }

    fn handle_messages(&mut self) {
        while let Ok(m) = self.rx.try_recv() {
            match m {
                Msg::Facts(f) => self.facts = f,
                Msg::Startup(s) => self.startup = Some(s),
                Msg::Programs(p) => self.programs = Some(p),
                Msg::Drivers(d) => {
                    self.drivers = Some(d);
                    self.loading_drivers = false;
                }
                Msg::DriverUpdates(u) => {
                    if u.is_some() {
                        self.drv.last_scan = Some(system::local_time_text());
                    }
                    self.driver_updates = Some(u);
                }
                Msg::DriversInstalled(rep) => more_pages::drivers_installed(self, rep),
                Msg::DeviceInventory(inv) => self.drv.inventory = Some(inv),
                Msg::DriverFolderPicked(p) => more_pages::driver_folder_picked(self, p),
                Msg::DriverFolderScanned(scan) => more_pages::driver_folder_scanned(self, scan),
                Msg::LocalDriversInstalled(rep) => more_pages::local_drivers_installed(self, rep),
                Msg::ScheduleStatus(next) => {
                    self.tools.sched_busy = false;
                    self.tools.sched_next = Some(next);
                }
                Msg::ScheduleApplied(r) => {
                    self.tools.sched_busy = false;
                    match r {
                        Ok(next) => {
                            self.tools.sched_msg = Some((if next.is_some() { "Schedule saved".to_string() } else { "Scheduled cleaning is off".to_string() }, true));
                            self.tools.sched_next = Some(next);
                        }
                        Err(e) => self.tools.sched_msg = Some((format!("Couldn't set the schedule: {e}"), false)),
                    }
                }
                Msg::WinCleanup(m) => more_pages::wincleanup_msg(self, m),
                Msg::BrowsersClosed(still, then) => {
                    if !still.is_empty() {
                        self.toast(format!("{} didn't close — some of its items may be skipped", still.join(", ")));
                    }
                    self.browser_skip_once = true;
                    pages::run_pending(self, then);
                }
                Msg::Upgrades(u) => {
                    self.upgrades = Some(u);
                    self.loading_upgrades = false;
                }
                other => pages::handle(self, other),
            }
        }
    }

    pub fn badge(&self, page: Page) -> Option<usize> {
        let n = match page {
            Page::Perf => self.startup.as_ref().map(|s| s.iter().filter(|i| i.enabled).count()),
            Page::Drivers => self.driver_updates.as_ref().and_then(|u| u.as_ref()).map(|u| u.len()),
            Page::Software => self.upgrades.as_ref().and_then(|u| u.as_ref()).map(|u| u.len()),
            _ => None,
        }?;
        (n > 0).then_some(n)
    }

    // ---------------- window chrome (Flash Cleaner's own design) ----------------

    /// Light strip above the work area: drag to move, double-click to maximise, window buttons.
    fn title_bar(&mut self, ui: &mut egui::Ui, rect: Rect) {
        let p = ui.painter().clone();
        p.rect_filled(rect, Rounding::ZERO, TITLEBAR());
        let page_name = MENU.iter().find(|(pg, _)| *pg == self.page).map(|(_, l)| l.replace('\n', " ")).unwrap_or_default();
        p.text(pos2(rect.left() + 28.0, rect.center().y + 2.0), Align2::LEFT_CENTER, page_name, regular(12.5), MID_GREY());

        let bw = 46.0;
        let close = Rect::from_min_size(pos2(rect.right() - bw, rect.top()), vec2(bw, rect.height()));
        let maxi = close.translate(vec2(-bw, 0.0));
        let mini = maxi.translate(vec2(-bw, 0.0));
        let drag_rect = Rect::from_min_max(rect.min, pos2(mini.left(), rect.bottom()));
        self.drag_area(ui, drag_rect, "titlebar");
        // A newer Flash Cleaner is on GitHub: a badge that opens Options > About > Updates.
        let avail = self.update.lock().map(|s| matches!(&*s, update::State::Available(_))).unwrap_or(false);
        if avail {
            let pill = Rect::from_min_size(pos2(mini.left() - 142.0, rect.center().y - 11.0), vec2(130.0, 22.0));
            let resp = ui.interact(pill, ui.id().with("update_pill"), Sense::click());
            p.rect_filled(pill, Rounding::same(11.0), if resp.hovered() { BUTTON_HOVER() } else { BUTTON() });
            p.text(pill.center(), Align2::CENTER_CENTER, "Update available", bold(12.0), WHITE);
            if resp.on_hover_cursor(egui::CursorIcon::PointingHand).clicked() {
                self.page = Page::Options;
                self.options_tab = more_pages::OPT_ABOUT;
            }
        }
        for (i, r) in [mini, maxi, close].into_iter().enumerate() {
            let resp = ui.interact(r, ui.id().with(("winbtn", i)), Sense::click());
            let hover = resp.hovered();
            if hover {
                p.rect_filled(r, Rounding::ZERO, if i == 2 { Color32::from_rgb(220, 38, 38) } else { LIGHT_GREY() });
            }
            let c = r.center();
            let col = if hover && i == 2 { WHITE } else { TITLE_INK() };
            let st = Stroke::new(1.0, col);
            match i {
                0 => {
                    p.line_segment([c + vec2(-5.0, 0.0), c + vec2(5.0, 0.0)], st);
                    if resp.clicked() {
                        ui.ctx().send_viewport_cmd(egui::ViewportCommand::Minimized(true));
                    }
                }
                1 => {
                    p.rect_stroke(Rect::from_center_size(c, vec2(10.0, 10.0)), Rounding::same(2.5), st);
                    if resp.clicked() {
                        self.maximized = !self.maximized;
                        ui.ctx().send_viewport_cmd(egui::ViewportCommand::Maximized(self.maximized));
                    }
                }
                _ => {
                    p.line_segment([c + vec2(-5.0, -5.0), c + vec2(5.0, 5.0)], st);
                    p.line_segment([c + vec2(5.0, -5.0), c + vec2(-5.0, 5.0)], st);
                    if resp.clicked() {
                        ui.ctx().send_viewport_cmd(egui::ViewportCommand::Close);
                    }
                }
            }
        }
    }

    fn drag_area(&mut self, ui: &mut egui::Ui, rect: Rect, id: &str) {
        let drag = ui.interact(rect, ui.id().with(id), Sense::click_and_drag());
        if drag.double_clicked() {
            self.maximized = !self.maximized;
            ui.ctx().send_viewport_cmd(egui::ViewportCommand::Maximized(self.maximized));
        } else if drag.drag_started() {
            ui.ctx().send_viewport_cmd(egui::ViewportCommand::StartDrag);
        }
    }

    /// Full-height navigation rail: logo, labelled items, health status and PC details.
    fn sidebar(&mut self, ui: &mut egui::Ui, rect: Rect) {
        let p = ui.painter().clone();
        p.rect_filled(rect, Rounding::ZERO, SIDEBAR());
        // Thin violet accent line along the rail's right edge.
        p.line_segment([pos2(rect.right() - 0.5, rect.top()), pos2(rect.right() - 0.5, rect.bottom())], Stroke::new(1.0_f32, SIDEBAR_LINE()));

        // Brand block (also a drag handle for the window).
        let brand = Rect::from_min_size(rect.min, vec2(rect.width(), 84.0));
        self.drag_area(ui, brand, "brand_drag");
        icons::emblem(&p, pos2(rect.left() + 38.0, rect.top() + 44.0), 18.0);
        p.text(pos2(rect.left() + 66.0, rect.top() + 35.0), Align2::LEFT_CENTER, APP_NAME, bold(18.0), TEXT());
        p.text(pos2(rect.left() + 66.0, rect.top() + 55.0), Align2::LEFT_CENTER, format!("Version {}", VERSION.split(' ').next().unwrap_or(VERSION).trim_start_matches('v')), regular(11.5), SIDEBAR_MUTED());

        // Light / dark switch (sun or moon) at the right of the brand block.
        let sw = Rect::from_center_size(pos2(rect.right() - 30.0, rect.top() + 86.0), vec2(26.0, 26.0));
        let sresp = ui.interact(sw, ui.id().with("theme_switch"), Sense::click()).on_hover_cursor(egui::CursorIcon::PointingHand).on_hover_text(if theme::is_dark() { "Switch to light mode" } else { "Switch to dark mode" });
        p.rect_filled(sw, Rounding::same(9.0), if sresp.hovered() { SIDEBAR_HOVER() } else { PANEL() });
        p.rect_stroke(sw, Rounding::same(9.0), Stroke::new(1.0_f32, SIDEBAR_LINE()));
        let c = sw.center();
        let ink = SIDEBAR_TEXT();
        if theme::is_dark() {
            // Sun: shown in dark mode (click for light).
            p.circle_filled(c, 4.5, ink);
            for k in 0..8 {
                let a = k as f32 * std::f32::consts::TAU / 8.0;
                let d = vec2(a.cos(), a.sin());
                p.line_segment([c + d * 7.0, c + d * 9.5], Stroke::new(1.6_f32, ink));
            }
        } else {
            // Moon: shown in light mode (click for dark).
            p.circle_filled(c, 7.5, ink);
            p.circle_filled(c + vec2(3.6, -3.0), 6.4, if sresp.hovered() { SIDEBAR_HOVER() } else { PANEL() });
        }
        if sresp.clicked() {
            let dark = !theme::is_dark();
            theme::set_dark(dark);
            theme::set_follow_system(false);
            self.settings.dark_mode = Some(dark);
            self.settings.save();
            apply_style(ui.ctx());
            apply_theme_icon(ui.ctx());
        }

        let top = rect.top() + 104.0;
        p.text(pos2(rect.left() + 24.0, top - 10.0), Align2::LEFT_CENTER, "MENU", bold(10.5), SIDEBAR_MUTED());
        for (i, (page, label)) in MENU.iter().enumerate() {
            let r = Rect::from_min_size(pos2(rect.left() + 12.0, top + i as f32 * ITEM_H), vec2(rect.width() - 24.0, ITEM_H - 6.0));
            let resp = ui.interact(r, ui.id().with(("menu", i)), Sense::click()).on_hover_cursor(egui::CursorIcon::PointingHand);
            let selected = self.page == *page;
            let bg = if selected { NAV_SELECTED_BG() } else if resp.hovered() { SIDEBAR_HOVER() } else { SIDEBAR() };
            if selected {
                // Simple design: soft green highlight, no shadow.
            }
            if bg != SIDEBAR() {
                p.rect_filled(r, Rounding::same(12.0), bg);
            }
            let ink = if selected { NAV_SELECTED_INK() } else { SIDEBAR_TEXT() };
            let icon_c = pos2(r.left() + 22.0, r.center().y);
            match page {
                Page::Health => icons::heart_check(&p, icon_c, 18.0, ink, bg),
                Page::Custom => {
                    icons::gear(&p, icon_c + vec2(-3.0, -2.0), 6.0, ink, bg);
                    icons::broom(&p, icon_c + vec2(3.0, 2.0), 15.0, ink);
                }
                Page::Perf => icons::rocket(&p, icon_c, 18.0, ink, bg),
                Page::Drivers => icons::chip(&p, icon_c, 18.0, ink, bg),
                Page::Software => icons::refresh(&p, icon_c, 19.0, ink),
                Page::Tools => icons::wrench(&p, icon_c, 18.0, ink, bg),
                Page::Options => icons::gear(&p, icon_c, 8.5, ink, bg),
            }
            p.text(pos2(r.left() + 44.0, r.center().y), Align2::LEFT_CENTER, label.replace('\n', " "), if selected { bold(13.5) } else { regular(13.5) }, ink);
            // A badge disappears once its page has been opened, until the number changes.
            let badge = self.badge(*page);
            if selected {
                if let Some(n) = badge {
                    self.badge_seen.insert(*page, n);
                }
            }
            if let Some(n) = badge.filter(|n| !selected && self.badge_seen.get(page) != Some(n)) {
                let txt = if n > 99 { "99+".to_string() } else { n.to_string() };
                let w = 12.0 + txt.len() as f32 * 7.0;
                let pillr = Rect::from_center_size(pos2(r.right() - 12.0 - w / 2.0, r.center().y), vec2(w, 20.0));
                p.rect_filled(pillr, Rounding::same(10.0), BADGE());
                p.text(pillr.center(), Align2::CENTER_CENTER, txt, bold(11.0), WHITE);
            }
            if resp.clicked() {
                self.page = *page;
                pages::on_open(self, *page);
            }
        }


        // PC details.
        let (cpu, ram) = match self.facts.hw_line.rsplit_once(", ") {
            Some((c, r)) => (c.to_string(), r.to_string()),
            None => (self.facts.hw_line.clone(), String::new()),
        };
        let lines = [self.facts.os_line.clone(), cpu, ram];
        for (j, line) in lines.iter().enumerate() {
            let galley = ui.fonts(|f| {
                let mut job = egui::text::LayoutJob::simple_singleline(line.clone(), regular(10.5), SIDEBAR_MUTED());
                job.wrap = egui::text::TextWrapping::truncate_at_width(rect.width() - 40.0);
                f.layout_job(job)
            });
            p.galley(pos2(rect.left() + 20.0, rect.bottom() - 64.0 + j as f32 * 15.0), galley, SIDEBAR_MUTED());
        }
    }
    fn resize_edges(&self, ui: &mut egui::Ui, full: Rect) {
        use egui::viewport::ResizeDirection as D;
        let m = 4.0;
        let edges = [
            (Rect::from_min_max(pos2(full.right() - m, full.top() + m), pos2(full.right(), full.bottom() - m)), D::East, egui::CursorIcon::ResizeHorizontal),
            (Rect::from_min_max(pos2(full.left(), full.top() + m), pos2(full.left() + m, full.bottom() - m)), D::West, egui::CursorIcon::ResizeHorizontal),
            (Rect::from_min_max(pos2(full.left() + m, full.bottom() - m), pos2(full.right() - m, full.bottom())), D::South, egui::CursorIcon::ResizeVertical),
            (Rect::from_min_max(pos2(full.left() + m, full.top()), pos2(full.right() - 140.0, full.top() + m)), D::North, egui::CursorIcon::ResizeVertical),
            (Rect::from_min_max(pos2(full.right() - 2.0 * m, full.bottom() - 2.0 * m), full.max), D::SouthEast, egui::CursorIcon::ResizeNwSe),
        ];
        for (i, (r, dir, cursor)) in edges.into_iter().enumerate() {
            let resp = ui.interact(r, ui.id().with(("edge", i)), Sense::drag()).on_hover_cursor(cursor);
            if resp.drag_started() {
                ui.ctx().send_viewport_cmd(egui::ViewportCommand::BeginResize(dir));
            }
        }
    }

    fn screenshot_step(&mut self, ctx: &egui::Context) {
        let Some(path) = self.screenshot.clone() else { return };
        self.frame += 1;
        ctx.request_repaint();
        // When a page is still scanning (e.g. "--page results"), wait for it so the picture shows the result.
        let busy = (matches!(self.health.step, pages::HealthStep::Scanning) || (self.page == Page::Drivers && self.driver_updates.is_none()) || (self.page == Page::Software && self.upgrades.is_none()) || (self.page == Page::Tools && self.tools.tab == 0 && self.programs.is_none()) || (self.page == Page::Tools && self.tools.tab == 7 && self.tools.vols.is_none()) || (self.page == Page::Perf && self.heavy.is_none()) || (self.page == Page::Options && self.options_tab == 4 && self.tools.ck_sites.is_none())
            || (self.page == Page::Tools && self.tools.tab == more_pages::TOOL_POOLS && (self.tools.pool_free.is_none() || self.tools.pools_loading))
            || (self.page == Page::Options && self.options_tab == more_pages::OPT_ABOUT && self.update.lock().map(|s| matches!(*s, update::State::Idle | update::State::Checking)).unwrap_or(false)))
            && self.frame < 3000;
        if self.frame >= 120 && !self.shot_requested && !busy {
            self.shot_requested = true;
            ctx.send_viewport_cmd(egui::ViewportCommand::Screenshot);
        }
        let shot = ctx.input(|i| {
            i.raw.events.iter().find_map(|e| match e {
                egui::Event::Screenshot { image, .. } => Some(image.clone()),
                _ => None,
            })
        });
        if let Some(img) = shot {
            let [w, h] = img.size;
            let bytes: Vec<u8> = img.pixels.iter().flat_map(|c| c.to_array()).collect();
            if let Some(dir) = path.parent() {
                let _ = std::fs::create_dir_all(dir);
            }
            if let Some(buf) = image::RgbaImage::from_raw(w as u32, h as u32, bytes) {
                let _ = buf.save(&path);
            }
            ctx.send_viewport_cmd(egui::ViewportCommand::Close);
        }
    }
}

impl eframe::App for App {
    fn update(&mut self, ctx: &egui::Context, _frame: &mut eframe::Frame) {
        self.handle_messages();
        if !self.bg_started && self.screenshot.is_none() {
            if ctx.input(|i| i.time) > 20.0 {
                self.bg_started = true;
                self.load_background();
            } else {
                ctx.request_repaint_after(std::time::Duration::from_secs(5));
            }
        }
        egui::CentralPanel::default().frame(egui::Frame::none().fill(CONTENT_BG())).show(ctx, |ui| {
            let full = ui.max_rect();
            let side = Rect::from_min_max(full.min, pos2(full.left() + SIDEBAR_W, full.bottom()));
            let title = Rect::from_min_max(pos2(side.right(), full.top()), pos2(full.right(), full.top() + TITLE_H));
            let content = Rect::from_min_max(pos2(side.right(), title.bottom()), full.max);

            self.title_bar(ui, title);
            self.sidebar(ui, side);
            ui.allocate_new_ui(egui::UiBuilder::new().max_rect(content), |ui| {
                ui.set_clip_rect(content);
                pages::show(self, ui, content);
            });
            if !self.maximized {
                self.resize_edges(ui, full);
                ui.painter().rect_stroke(full.shrink(0.5), Rounding::ZERO, Stroke::new(1.0_f32, SIDEBAR()));
            }
        });
        pages::dialogs(self, ctx);
        self.screenshot_step(ctx);
    }
}

/// Apply the current light/dark palette to egui's own widgets (combo boxes, text fields, menus).
pub fn apply_style(ctx: &egui::Context) {
    let mut style = (*ctx.style()).clone();
    style.visuals = if theme::is_dark() { egui::Visuals::dark() } else { egui::Visuals::light() };
    let v = &mut style.visuals;
    v.override_text_color = None;
    v.widgets.noninteractive.fg_stroke = Stroke::new(1.0_f32, TEXT());
    v.widgets.inactive.fg_stroke = Stroke::new(1.0_f32, TEXT());
    v.widgets.hovered.fg_stroke = Stroke::new(1.0_f32, TEXT());
    v.widgets.active.fg_stroke = Stroke::new(1.0_f32, TEXT());
    v.widgets.inactive.bg_fill = LIGHT_GREY();
    v.widgets.inactive.weak_bg_fill = LIGHT_GREY();
    v.widgets.hovered.weak_bg_fill = LIGHT_BLUE();
    v.widgets.hovered.bg_fill = LIGHT_BLUE();
    v.widgets.active.weak_bg_fill = LIGHT_BLUE();
    v.widgets.open.weak_bg_fill = LIGHT_BLUE();
    v.widgets.noninteractive.bg_stroke = Stroke::new(1.0_f32, LINE_GREY());
    v.widgets.inactive.bg_stroke = Stroke::new(1.0_f32, TOGGLE_OFF());
    v.widgets.hovered.bg_stroke = Stroke::new(1.0_f32, BUTTON());
    v.selection.bg_fill = SELECTED();
    v.selection.stroke = Stroke::new(1.0_f32, BUTTON());
    v.panel_fill = CONTENT_BG();
    v.extreme_bg_color = SURFACE();
    v.faint_bg_color = PANEL();
    v.window_fill = SURFACE();
    v.window_stroke = Stroke::new(1.0_f32, LINE_GREY());
    v.menu_rounding = Rounding::same(10.0);
    v.window_rounding = Rounding::same(12.0);
    v.popup_shadow = egui::epaint::Shadow { offset: vec2(0.0, 4.0), blur: 16.0, spread: 0.0, color: Color32::from_black_alpha(if theme::is_dark() { 120 } else { 40 }) };
    for wv in [&mut v.widgets.inactive, &mut v.widgets.hovered, &mut v.widgets.active, &mut v.widgets.open, &mut v.widgets.noninteractive] {
        wv.rounding = Rounding::same(6.0);
    }
    style.spacing.menu_margin = egui::Margin::same(6.0);
    style.spacing.button_padding = vec2(10.0, 5.0);
    style.spacing.item_spacing = vec2(8.0, 6.0);
    style.text_styles.insert(egui::TextStyle::Body, regular(14.0));
    style.text_styles.insert(egui::TextStyle::Button, regular(14.0));
    // egui keeps a light and a dark style and draws with the one matching Windows' mode. Flash
    // Cleaner picks its own colours (Options > Settings > Appearance can differ from Windows), so
    // both get them; otherwise parts of the window (bold labels, drop-downs) used egui's defaults.
    let style = std::sync::Arc::new(style);
    ctx.set_style_of(egui::Theme::Dark, style.clone());
    ctx.set_style_of(egui::Theme::Light, style);
}

/// The window/taskbar icon: the green bucket logo built into the program file. It reads well on
/// light and dark taskbars, so it's the same in both themes.
fn app_icon(_dark: bool) -> egui::IconData {
    let bytes = include_bytes!("../assets/icon_256.png");
    match image::load_from_memory_with_format(bytes, image::ImageFormat::Png) {
        Ok(img) => {
            let rgba = img.to_rgba8();
            let (width, height) = rgba.dimensions();
            egui::IconData { rgba: rgba.into_raw(), width, height }
        }
        Err(_) => egui::IconData::default(),
    }
}

/// Re-colour the window/taskbar icon for the current theme.
pub fn apply_theme_icon(ctx: &egui::Context) {
    ctx.send_viewport_cmd(egui::ViewportCommand::Icon(Some(std::sync::Arc::new(app_icon(theme::is_dark())))));
}

/// While "Same as Windows" is chosen, switch light/dark as soon as Windows does.
fn follow_windows_theme(ctx: egui::Context) {
    std::thread::spawn(move || loop {
        std::thread::sleep(std::time::Duration::from_secs(2));
        if !theme::follows_system() {
            continue;
        }
        let dark = system::windows_prefers_dark_fast();
        if dark != theme::is_dark() {
            theme::set_dark(dark);
            apply_style(&ctx);
            apply_theme_icon(&ctx);
            ctx.request_repaint();
        }
    });
}

fn install_fonts(ctx: &egui::Context) {
    let mut fonts = FontDefinitions::default();
    let dir = PathBuf::from(std::env::var_os("WINDIR").unwrap_or_else(|| "C:\\Windows".into())).join("Fonts");
    let regular = std::fs::read(dir.join("segoeui.ttf")).ok();
    // Semibold reads more modern than full bold; fall back to bold, then regular.
    let boldf = std::fs::read(dir.join("seguisb.ttf")).ok().or_else(|| std::fs::read(dir.join("segoeuib.ttf")).ok()).or_else(|| regular.clone());
    if let Some(r) = regular {
        fonts.font_data.insert("ui".into(), FontData::from_owned(r));
        fonts.families.get_mut(&FontFamily::Proportional).unwrap().insert(0, "ui".into());
    }
    let mut bold_list = Vec::new();
    if let Some(b) = boldf {
        fonts.font_data.insert("ui-bold".into(), FontData::from_owned(b));
        bold_list.push("ui-bold".to_string());
    }
    bold_list.extend(fonts.families.get(&FontFamily::Proportional).cloned().unwrap_or_default());
    fonts.families.insert(FontFamily::Name("bold".into()), bold_list);
    // Symbols (arrows, ticks) fall back to Segoe UI Symbol when present.
    if let Ok(sym) = std::fs::read(dir.join("seguisym.ttf")) {
        fonts.font_data.insert("sym".into(), FontData::from_owned(sym));
        for fam in [FontFamily::Proportional, FontFamily::Name("bold".into())] {
            fonts.families.get_mut(&fam).unwrap().push("sym".into());
        }
    }
    ctx.set_fonts(fonts);
}

/// `--report <file>`: analyse everything (nothing is deleted) and write what was found.
fn write_report(path: &str) {
    let s = settings::Settings::default();
    let mut out = String::new();
    for r in rules::catalogue() {
        let f = rules::analyse(&r, &s);
        out += &format!("{:<55} {:>12} {:>7} files  action={}\n", r.title(), rules::human(f.bytes), f.count, f.has_action);
    }
    let st = system::startup_items();
    out += &format!("\nstartup items: {} ({} enabled)\n", st.len(), st.iter().filter(|i| i.enabled).count());
    for i in &st {
        out += &format!("  [{}] {} | {}\n", if i.enabled { "on " } else { "off" }, i.name, i.source);
    }
    let p = system::installed_programs();
    out += &format!("\ninstalled programs: {}\n", p.len());
    for x in p.iter().take(5) {
        out += &format!("  {} | {} | {}\n", x.name, x.version, x.uninstall);
    }
    let d = system::drivers();
    out += &format!("\ndrivers: {} ({} older than {} years)\n", d.len(), d.iter().filter(|x| x.years_old > pages::OLD_DRIVER_YEARS).count(), pages::OLD_DRIVER_YEARS);
    let t0 = std::time::Instant::now();
    match system::driver_updates() {
        Some(u) => {
            out += &format!("windows update driver updates: {} ({:.1}s)\n", u.len(), t0.elapsed().as_secs_f32());
            for x in &u {
                out += &format!("  {} | {} | {} | {:.1} MB | {}\n", x.title, x.maker, x.date, x.size_mb, x.id);
            }
        }
        None => out += "windows update: unavailable\n",
    }
    match system::winget_upgrades() {
        Some(u) => {
            out += &format!("\nwinget upgrades: {}\n", u.len());
            for x in &u {
                out += &format!("  {} | {} | {} -> {}\n", x.name, x.id, x.current, x.available);
            }
        }
        None => out += "\nwinget: unavailable\n",
    }
    let t0 = std::time::Instant::now();
    let issues = registry::scan(&[true; 15], |_| {});
    out += &format!("\nregistry issues: {} ({:.1}s)\n", issues.len(), t0.elapsed().as_secs_f32());
    for (c, name) in registry::CATEGORIES.iter().enumerate() {
        let list: Vec<&registry::Issue> = issues.iter().filter(|i| i.category == c).collect();
        out += &format!("  {:<28} {}\n", name, list.len());
        for i in list.iter().take(3) {
            out += &format!("      {} | {} | {}\n", i.problem, i.data, i.key_path());
        }
    }
    for v in storage::volumes() {
        out += &format!("volume {}: '{}' {} {} {} free of {} health={} type={} | {}\n", v.letter, v.label, v.fs, v.kind, rules::human(v.free), rules::human(v.size), v.health, v.type_label(), v.auto_plan());
    }
    for p in storage::pools() {
        out += &format!("pool '{}' {} {} used of {} imbalance={:.1} points\n", p.name, p.health, rules::human(p.used), rules::human(p.size), p.imbalance());
        for d in &p.disks {
            out += &format!("   disk '{}' {} {} used of {}\n", d.name, d.media, rules::human(d.used), rules::human(d.size));
        }
    }
    for a in system::heavy_apps() {
        out += &format!("app {} cpu={:.1}% mem={:.0}MB x{} impact={}\n", a.name, a.cpu, a.mem_mb, a.processes, a.impact());
    }
    let progs = system::installed_programs();
    out += &format!("programs with a silent uninstall: {} of {}\n", progs.iter().filter(|p| p.quiet.is_some()).count(), progs.len());
    let f = system::facts();
    out += &format!("\n{}\n{}\n", f.os_line, f.hw_line);
    let _ = std::fs::write(path, out);
}

fn main() -> eframe::Result<()> {
    let args: Vec<String> = std::env::args().collect();
    // Scheduled clean (Task Scheduler): clean the ticked items with no window, then exit.
    if args.iter().any(|a| a == "--auto-clean") {
        schedule::run_auto_clean();
        return Ok(());
    }
    // Entire-drive wipe, run elevated by the Drive Wiper (see rawwipe.rs).
    if let Some(i) = args.iter().position(|a| a == "--raw-wipe") {
        rawwipe::child_main(&args[i + 1..]);
        return Ok(());
    }
    if let Some(p) = args.iter().position(|a| a == "--report").and_then(|i| args.get(i + 1)) {
        write_report(p);
        return Ok(());
    }
    let screenshot = args.iter().position(|a| a == "--screenshot").and_then(|i| args.get(i + 1)).map(PathBuf::from);
    let start_page = args.iter().position(|a| a == "--page").and_then(|i| args.get(i + 1)).cloned();
    // --theme light|dark: force a mode for this run only (screenshots); not saved.
    let force_theme = args.iter().position(|a| a == "--theme").and_then(|i| args.get(i + 1)).map(|s| s == "dark");
    // Screenshot checks only: "--size 760x700" window size, "--demo cleaned" shows a sample
    // finished clean (nothing is deleted) to check the results layout.
    let size = args
        .iter()
        .position(|a| a == "--size")
        .and_then(|i| args.get(i + 1))
        .and_then(|s| s.split_once('x').and_then(|(w, h)| Some([w.parse::<f32>().ok()?, h.parse::<f32>().ok()?])))
        .filter(|_| screenshot.is_some())
        .unwrap_or([1006.0, 700.0]);
    let demo_cleaned = screenshot.is_some() && args.windows(2).any(|w| w[0] == "--demo" && w[1] == "cleaned");
    // "--demo pools": an example storage pool for screenshots on a PC without one (nothing is changed).
    if screenshot.is_some() && args.windows(2).any(|w| w[0] == "--demo" && w[1] == "pools") {
        storage::DEMO_POOLS.store(true, std::sync::atomic::Ordering::Relaxed);
    }
    if let Some(px) = args.iter().position(|a| a == "--scroll").and_then(|i| args.get(i + 1)).and_then(|s| s.parse::<u32>().ok()) {
        pages::SCREENSHOT_SCROLL.store(px, std::sync::atomic::Ordering::Relaxed);
    }
    let options = eframe::NativeOptions {
        viewport: egui::ViewportBuilder::default()
            .with_title(APP_NAME)
            .with_inner_size(size)
            .with_min_inner_size([900.0, 640.0])
            .with_icon(app_icon(false))
            .with_decorations(false)
            .with_resizable(true),
        centered: true,
        ..Default::default()
    };
    eframe::run_native(
        APP_NAME,
        options,
        Box::new(move |cc| {
            let mut app = App::new(cc, screenshot);
            if let Some(dark) = force_theme {
                theme::set_dark(dark);
                theme::set_follow_system(false);
                apply_style(&cc.egui_ctx);
                apply_theme_icon(&cc.egui_ctx);
            }
            if demo_cleaned {
                let i = app.rules.iter().position(|r| r.key.starts_with("sys.temp")).unwrap_or(0);
                app.custom.cleaned = vec![(i, rules::Cleaned { bytes: 24_700_000, count: 673, skipped: 13, ..Default::default() })];
                app.custom.passes_used = 7;
                app.custom.mode = pages::CustomMode::Cleaned;
            }
            let page = match start_page.as_deref() {
                Some("custom") => Some(Page::Custom),
                Some("perf") => Some(Page::Perf),
                Some("drivers") => Some(Page::Drivers),
                Some("software") => Some(Page::Software),
                Some("tools") => Some(Page::Tools),
                Some("results") => {
                    pages::start_health_scan(&mut app);
                    None
                }
                Some("repair") => {
                    app.tools.tab = 6;
                    Some(Page::Tools)
                }
                Some("startup") => {
                    app.tools.tab = 2;
                    Some(Page::Tools)
                }
                Some("duplicates") => {
                    app.tools.tab = 4;
                    Some(Page::Tools)
                }
                Some("exclude") => {
                    app.options_tab = more_pages::OPT_EXCLUDE;
                    Some(Page::Options)
                }
                Some("advanced") => {
                    app.options_tab = 1;
                    Some(Page::Options)
                }
                Some("include") => {
                    app.options_tab = 2;
                    Some(Page::Options)
                }
                Some("cookies") => {
                    app.options_tab = 4;
                    Some(Page::Options)
                }
                Some("users") => {
                    app.options_tab = 5;
                    Some(Page::Options)
                }
                Some("restore") => {
                    app.tools.tab = more_pages::TOOL_RESTORE;
                    Some(Page::Tools)
                }
                Some("storage") => {
                    app.tools.tab = 7;
                    Some(Page::Tools)
                }
                Some("wiper") => {
                    app.tools.tab = 5;
                    Some(Page::Tools)
                }
                Some("registry") => {
                    app.tools.tab = 1;
                    Some(Page::Tools)
                }
                Some("options") => Some(Page::Options),
                Some("pools") => {
                    app.tools.tab = more_pages::TOOL_POOLS;
                    Some(Page::Tools)
                }
                Some("about") => {
                    app.options_tab = more_pages::OPT_ABOUT;
                    // Show the real update check result in the picture.
                    let c = app.ctx.clone();
                    update::check_in_background(app.update.clone(), move || c.request_repaint());
                    Some(Page::Options)
                }
                _ => None,
            };
            if let Some(p) = page {
                app.page = p;
                pages::on_open(&mut app, p);
            }
            Ok(Box::new(app))
        }),
    )
}
