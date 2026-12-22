//! The pages inside the white content area: state, jobs, Health Check and Custom Clean.
//! The other pages live in `more_pages.rs`.
use crate::rules::{self, human, Kind, Tab};
use crate::system;
use crate::theme::*;
use crate::widgets::{self as w, bold, regular};
use crate::{App, Msg, Page, Purpose};
use eframe::egui::{self, pos2, vec2, Align, Align2, Color32, FontId, Layout, Rect, RichText, Rounding, Sense, Stroke, Ui};
use std::path::PathBuf;
use std::time::Instant;

pub use crate::more_pages::{dialogs, DiskReport, DupGroup, ToolsState};

/// Driver age that counts as old (estimated; the original asks its online service).
pub const OLD_DRIVER_YEARS: f32 = 3.0;
/// Health rating thresholds from the original's impact-score function: each pair is
/// (healthy if below, poor if above). Remote config can override them as "low,high" strings.
pub const IMPACT_AWAKE_SOFTWARE: (usize, usize) = (4, 9); // NumOfAwakeSoftware
pub const IMPACT_OUTDATED_DRIVERS: (usize, usize) = (2, 3); // NumOfOutdatedDrivers
pub const IMPACT_SECURITY: (usize, usize) = (3, 5); // outdated programs (TotalSecurityItems)
pub const IMPACT_SPEED: (usize, usize) = (4, 8); // startup programs (TotalSpeedItems)
/// Not "healthy" when more junk (MB) or privacy data (MB) than this is left uncleaned.
pub const IMPACT_JUNK_LEFT_MB: u64 = 300;
pub const IMPACT_PRIVACY_LEFT_MB: u64 = 500;

pub enum Pending {
    CustomClean,
    /// Right-click clean of one item or one group, regardless of ticks.
    CleanRules(Vec<usize>),
    HealthClean,
    Uninstall(usize),
    UpdateSelected,
    DeleteDups,
    Shutdown,
    FixRegistry,
    InstallDrivers,
    /// Install the ticked drivers from the chosen driver folder.
    InstallLocalDrivers,
    Restart,
    WipeDrives,
    RepairWindows,
    StorageRun,
    StorageSense,
    RebalancePool,
    RepairPool,
    RemoveRestorePoints,
    UninstallSelected,
    CloseApp,
}

// ---------------- state ----------------

#[derive(PartialEq, Eq, Clone, Copy)]
pub enum CustomMode {
    Idle,
    Analysing,
    Analysed,
    Cleaning,
    Cleaned,
}

pub struct CustomState {
    pub tab: Tab,
    pub checked: Vec<bool>,
    pub mode: CustomMode,
    pub status: String,
    pub frac: f32,
    pub found: Vec<(usize, rules::Found)>,
    pub cleaned: Vec<(usize, rules::Cleaned)>,
    pub secs: f32,
    pub expanded: Option<usize>,
    /// Overwrite passes used by the last clean (0 = normal deletion).
    pub passes_used: u32,
}

impl CustomState {
    pub fn new(rules: &[rules::Rule], s: &crate::settings::Settings) -> CustomState {
        let checked = rules.iter().map(|r| *s.checked.get(&r.key).unwrap_or(&r.default_on)).collect();
        CustomState { tab: Tab::Windows, checked, mode: CustomMode::Idle, status: String::new(), frac: 0.0, found: vec![], cleaned: vec![], secs: 0.0, expanded: None, passes_used: 0 }
    }
}

#[derive(PartialEq, Eq, Clone, Copy, Default)]
pub enum HealthStep {
    #[default]
    Welcome,
    Learn,
    Scanning,
    Results,
    Cleaning,
    Complete,
}

#[derive(Default)]
pub struct HealthState {
    pub step: HealthStep,
    pub status: String,
    pub frac: f32,
    pub found: Vec<(usize, rules::Found)>,
    pub pick: [bool; 6],
    pub cleaned: Vec<(usize, rules::Cleaned)>,
    pub skipped_privacy: usize,
    pub skipped_space: u64,
    pub advanced_left: usize,
    pub junk_left: u64,
    pub privacy_left: u64,
    pub freed: u64,
}

#[derive(Default)]
pub struct PerfState {
    pub filter_sleeping: bool,
}

#[derive(Default)]
pub struct SoftState {
    pub picked: std::collections::BTreeSet<String>,
    pub running: std::collections::BTreeSet<String>,
    pub done: std::collections::BTreeMap<String, bool>,
    /// Plain reason per program after an update attempt (why it failed, or "restart to finish").
    pub reasons: std::collections::BTreeMap<String, String>,
}

// ---------------- dispatch ----------------

pub fn on_open(app: &mut App, page: Page) {
    match page {
        Page::Perf => app.reload_startup(),
        Page::Software => {
            if app.upgrades.is_none() {
                app.load_upgrades();
            }
        }
        Page::Drivers => {
            if app.drivers.is_none() {
                app.load_drivers();
            }
        }
        Page::Tools => load_programs(app),
        _ => {}
    }
}

pub fn load_programs(app: &mut App) {
    if app.programs.is_none() {
        app.spawn(|| Msg::Programs(system::installed_programs()));
    }
}

pub fn show(app: &mut App, ui: &mut Ui, rect: Rect) {
    use crate::more_pages as m;
    match app.page {
        Page::Health => health_page(app, ui, rect),
        Page::Custom => custom_page(app, ui, rect),
        Page::Perf => padded(ui, rect, |ui| m::perf_page(app, ui)),
        Page::Drivers => padded(ui, rect, |ui| m::drivers_page(app, ui)),
        Page::Software => padded(ui, rect, |ui| m::software_page(app, ui)),
        Page::Tools => m::tools_page(app, ui, rect),
        Page::Options => m::options_page(app, ui, rect),
    }
}

/// Custom Clean's right side narrower than this puts the Passes picker on its own row.
pub const CC_NARROW_W: f32 = 600.0;

/// Shorten `text` with "…" so it is no wider than `max_w` in `font`.
pub fn fit_text(ui: &Ui, text: &str, font: &FontId, max_w: f32) -> String {
    let width = |s: &str| ui.fonts(|f| f.layout_no_wrap(s.to_string(), font.clone(), Color32::WHITE).size().x);
    if width(text) <= max_w {
        return text.to_string();
    }
    let chars: Vec<char> = text.chars().collect();
    let mut n = chars.len();
    while n > 1 {
        n -= 1;
        let s: String = chars[..n].iter().collect::<String>().trim_end().to_string() + "…";
        if width(&s) <= max_w {
            return s;
        }
    }
    "…".into()
}

/// `--scroll <px>` (screenshots only): page scroll position, so lower parts of long pages can be checked.
pub static SCREENSHOT_SCROLL: std::sync::atomic::AtomicU32 = std::sync::atomic::AtomicU32::new(0);

/// Options > Advanced > "Close Flash Cleaner after cleaning" (AutoClose): close a few seconds
/// after the results appear, so the person still sees what was cleaned.
pub const AUTO_CLOSE_DELAY_SECS: u64 = 4;

fn auto_close(app: &mut App) {
    if !app.settings.auto_close {
        return;
    }
    app.toast(format!("Cleaning finished — closing in {AUTO_CLOSE_DELAY_SECS} seconds"));
    let ctx = app.ctx.clone();
    std::thread::spawn(move || {
        std::thread::sleep(std::time::Duration::from_secs(AUTO_CLOSE_DELAY_SECS));
        ctx.send_viewport_cmd(egui::ViewportCommand::Close);
        ctx.request_repaint();
    });
}

pub fn padded(ui: &mut Ui, rect: Rect, add: impl FnOnce(&mut Ui)) {
    let inner = rect.shrink2(vec2(28.0, 22.0));
    ui.allocate_new_ui(egui::UiBuilder::new().max_rect(inner), |ui| {
        let mut area = egui::ScrollArea::vertical().auto_shrink([false, false]);
        let scroll = SCREENSHOT_SCROLL.load(std::sync::atomic::Ordering::Relaxed);
        if scroll > 0 {
            area = area.vertical_scroll_offset(scroll as f32);
        }
        area.show(ui, |ui| {
            ui.set_width(inner.width() - 8.0);
            add(ui);
        });
    });
}

pub fn handle(app: &mut App, msg: Msg) {
    match msg {
        Msg::Status(Purpose::Custom, s, f) => {
            app.custom.status = s;
            app.custom.frac = f;
        }
        Msg::Status(Purpose::Health, s, f) => {
            app.health.status = s;
            app.health.frac = f;
        }
        Msg::Analysed(Purpose::Custom, found, secs) => {
            app.custom.found = found;
            app.custom.secs = secs;
            app.custom.mode = CustomMode::Analysed;
        }
        Msg::Analysed(Purpose::Health, found, _) => {
            app.health.found = found;
            // Cookies stay unticked unless the person chooses them (estimated default).
            app.health.pick = [false, true, true, true, true, true];
            app.health.step = HealthStep::Results;
        }
        Msg::Cleaned(Purpose::Custom, cleaned, secs) => {
            crate::history::append(&crate::history::entry("Custom Clean", &app.rules, &cleaned));
            app.history = None;
            app.custom.cleaned = cleaned;
            app.custom.secs = secs;
            app.custom.mode = CustomMode::Cleaned;
            if app.settings.shutdown_after_clean {
                run_pending(app, Pending::Shutdown);
            }
            auto_close(app);
        }
        Msg::Cleaned(Purpose::Health, cleaned, _) => {
            crate::history::append(&crate::history::entry("Health Check", &app.rules, &cleaned));
            app.history = None;
            app.health.freed = cleaned.iter().map(|c| c.1.bytes).sum();
            app.health.cleaned = cleaned;
            finish_health(app);
            app.health.step = HealthStep::Complete;
            auto_close(app);
        }
        Msg::UpgradeDone(out) => {
            let (id, ok) = (out.id.clone(), out.ok);
            app.soft.running.remove(&id);
            app.soft.done.insert(id.clone(), ok);
            match out.reason {
                Some(r) => {
                    app.soft.reasons.insert(id.clone(), r);
                }
                None => {
                    app.soft.reasons.remove(&id);
                }
            }
            if ok {
                if let Some(Some(list)) = app.upgrades.as_mut() {
                    list.retain(|u| u.id != id);
                }
                app.soft.picked.remove(&id);
            }
        }
        Msg::Disk(r) => {
            app.tools.disk = Some(r);
            app.tools.disk_busy = false;
        }
        Msg::Dups(d) => {
            app.tools.dups = Some(d);
            app.tools.dup_busy = false;
        }
        Msg::RegStatus(s) => app.tools.reg_status = s,
        Msg::Uninstalled(o) => app.tools.un_results.push(o),
        Msg::Heavy(h) => {
            app.heavy = Some(h);
            app.heavy_loading = false;
        }
        Msg::UninstallFinished => {
            app.tools.un_running = false;
            app.tools.un_pick.clear();
            app.programs = None;
            load_programs(app);
        }
        Msg::Pools(p, f) => {
            app.tools.pools = p;
            app.tools.pool_free = Some(f);
            app.tools.pools_loading = false;
        }
        Msg::Volumes(v, p) => {
            app.tools.vols = Some(v);
            app.tools.pools = p;
            app.tools.vols_loading = false;
        }
        Msg::DupSaved(r) => {
            app.tools.dup_saved = r.map(|r| match r {
                Ok(p) => (format!("Saved the list to {p}"), true),
                Err(e) => (format!("Couldn't save the list: {e}"), false),
            });
        }
        Msg::IncludePicked(Some(p)) => app.tools.inc_path = p,
        Msg::RestoreList(r) => {
            app.tools.rp_busy = false;
            match r {
                Ok(p) => {
                    app.tools.rp_points = Some(p);
                    app.tools.rp_pick.clear();
                }
                Err(e) => app.tools.rp_status = Some((e, false)),
            }
        }
        Msg::RestoreDone(r) => {
            app.tools.rp_busy = false;
            let ok = r.is_ok();
            app.tools.rp_status = Some(match r {
                Ok(m) => (m, true),
                Err(e) => (e, false),
            });
            if ok {
                // Show the new list (one more permission prompt unless running as administrator).
                app.tools.rp_busy = true;
                app.spawn(|| Msg::RestoreList(crate::restore::list()));
            }
        }
        Msg::Cookies(sites, problems) => {
            // Intelligent cookie scan (RunICS = 1): the first time the list is read, keep the
            // sign-in sites from the original's list that actually have cookies here.
            if app.settings.run_ics && app.settings.cookies_keep.is_empty() {
                for s in &sites {
                    if crate::cookies::ICS_SITES.iter().any(|k| crate::settings::cookie_kept(&[k.to_string()], &s.host)) && !app.settings.cookies_keep.contains(&s.host) {
                        app.settings.cookies_keep.push(s.host.clone());
                    }
                }
                app.settings.run_ics = false;
                app.settings.save();
            }
            app.tools.ck_sites = Some(sites);
            app.tools.ck_problems = problems;
            app.tools.ck_loading = false;
        }
        Msg::ExcludePicked(Some(p)) => {
            if !app.settings.excludes.iter().any(|e| e.eq_ignore_ascii_case(&p)) {
                app.settings.excludes.push(p);
                app.settings.save();
            }
        }
        Msg::RegScanned(mut issues) => {
            // Leave out entries that point into excluded folders/files.
            let ex = app.settings.excludes.clone();
            // Registry keys (original item types 3/4) and files/folders the entries point at.
            issues.retain(|i| !crate::settings::is_registry_excluded(&ex, &i.entry_path()) && !ex.iter().filter(|e| !crate::settings::is_registry_entry(e)).any(|e| i.data.to_lowercase().contains(&e.trim_end_matches('\\').to_lowercase())));
            app.tools.reg_issues = Some(issues);
            app.tools.reg_busy = false;
        }
        Msg::RegFixed(rep) => {
            app.tools.reg_busy = false;
            if let Some(why) = &rep.stopped {
                let msg = format!("Nothing was changed: the backup couldn't be made — {why}");
                app.tools.reg_status = msg.clone();
                app.toast(msg);
                return;
            }
            // Whatever couldn't be fixed stays on the list, with the reason.
            app.tools.reg_failed = rep.failures.iter().map(|(i, why)| (i.entry_path(), why.clone())).collect();
            app.tools.reg_issues = if rep.failures.is_empty() { None } else { Some(rep.failures.iter().map(|(i, _)| i.clone()).collect()) };
            app.tools.reg_open = None;
            let mut msg = format!("Fixed {} registry issues", rep.fixed);
            if rep.failed > 0 {
                msg += &format!(" · {} couldn't be fixed (reasons below)", rep.failed);
            }
            if let Some(b) = &rep.backup {
                msg += &format!(" · backup saved as {}", b.file_name().map(|n| n.to_string_lossy().to_string()).unwrap_or_default());
            }
            app.tools.reg_status = msg.clone();
            app.toast(msg);
        }
        _ => {}
    }
}

/// The rules a clean is about to touch (for the open-browser check).
fn rules_for(app: &App, action: &Pending) -> Option<Vec<usize>> {
    match action {
        Pending::CustomClean => Some(custom_selection(app)),
        Pending::CleanRules(sel) => Some(sel.clone()),
        Pending::HealthClean => {
            let groups = health_groups(app);
            Some(groups.iter().enumerate().filter(|(gi, _)| app.health.pick[*gi]).flat_map(|(_, g)| g.1.clone()).collect())
        }
        _ => None,
    }
}

pub fn run_pending(app: &mut App, action: Pending) {
    // Browsers that are open keep their files locked: offer to close them first.
    let skip_check = std::mem::take(&mut app.browser_skip_once);
    if app.settings.warn_browsers && !skip_check {
        if let Some(sel) = rules_for(app, &action) {
            let running = crate::browsers::running_for(&app.rules, &sel);
            if !running.is_empty() {
                app.browser_ask = Some(crate::BrowserAsk { running, then: action });
                return;
            }
        }
    }
    match action {
        Pending::CustomClean => {
            let sel = custom_selection(app);
            start_custom_clean(app, sel);
        }
        Pending::CleanRules(sel) => start_custom_clean(app, sel),
        Pending::HealthClean => start_health_clean(app),
        Pending::Uninstall(i) => {
            if let Some(p) = app.programs.as_ref().and_then(|v| v.get(i)).cloned() {
                if system::run_uninstaller(&p.uninstall) {
                    app.toast(format!("Started the uninstaller for {}", p.name));
                    app.programs = None;
                    load_programs(app);
                } else {
                    app.toast("Couldn't start the uninstaller");
                }
            }
        }
        Pending::UpdateSelected => {
            let ids: Vec<String> = app.soft.picked.iter().cloned().collect();
            start_updates(app, ids, false);
        }
        Pending::DeleteDups => {
            let mut paths = Vec::new();
            if let Some(groups) = &app.tools.dups {
                for g in groups {
                    paths.extend(g.files.iter().filter(|f| f.1).map(|f| f.0.clone()));
                }
            }
            if system::recycle_files(&paths) {
                app.toast(format!("Moved {} files to the Recycle Bin", paths.len()));
                if let Some(groups) = app.tools.dups.as_mut() {
                    for g in groups.iter_mut() {
                        g.files.retain(|f| !f.1);
                    }
                    groups.retain(|g| g.files.len() > 1);
                }
            } else {
                app.toast("Some files couldn't be removed");
            }
        }
        Pending::FixRegistry => {
            let Some(issues) = app.tools.reg_issues.clone() else { return };
            let backup = app.tools.reg_backup;
            app.tools.reg_busy = true;
            app.tools.reg_status = "Fixing selected issues…".into();
            app.spawn(move || Msg::RegFixed(crate::registry::fix(&issues, backup)));
        }
        Pending::InstallDrivers => crate::more_pages::start_driver_install(app),
        Pending::InstallLocalDrivers => crate::more_pages::start_local_driver_install(app),
        Pending::WipeDrives => crate::more_pages::start_wipe(app),
        Pending::CloseApp => {
            if let Some(name) = app.close_target.take() {
                let ok = system::close_app(&name);
                app.toast(if ok { format!("Asked {name} to close") } else { format!("{name} didn't close — it may need you to close it yourself") });
                app.heavy = None;
            }
        }
        Pending::UninstallSelected => {
            let chosen: Vec<system::Program> = app.programs.as_ref().map(|l| l.iter().filter(|p| app.tools.un_pick.contains(&p.key)).cloned().collect()).unwrap_or_default();
            if !chosen.is_empty() {
                app.tools.un_running = true;
                app.tools.un_results.clear();
                let tx = app.tx.clone();
                let ctx = app.ctx.clone();
                std::thread::spawn(move || {
                    system::uninstall_batch(&chosen, |o| {
                        let _ = tx.send(Msg::Uninstalled(o));
                        ctx.request_repaint();
                    });
                    let _ = tx.send(Msg::UninstallFinished);
                    ctx.request_repaint();
                });
            }
        }
        Pending::StorageRun => {
            if let Some(job) = app.tools.storage_job.take() {
                let letters: Vec<char> = app.tools.vol_pick.iter().copied().collect();
                crate::storage::start(job, letters, app.tools.storage.clone(), app.ctx.clone());
            }
        }
        Pending::RemoveRestorePoints => {
            let seqs: Vec<u32> = app.tools.rp_pick.iter().copied().collect();
            app.tools.rp_busy = true;
            app.tools.rp_status = None;
            app.spawn(move || {
                Msg::RestoreDone(crate::restore::remove(&seqs).and_then(|n| {
                    if n == seqs.len() {
                        Ok(format!("Removed {n} restore point(s)"))
                    } else {
                        Err(format!("Removed {n} of {} restore point(s)", seqs.len()))
                    }
                }))
            });
        }
        Pending::RepairPool => {
            if let Some(name) = app.tools.pool_pick.take() {
                crate::storage::repair_pool(name, app.tools.pool_status.clone(), app.ctx.clone());
            }
        }
        Pending::RebalancePool => {
            if let Some(name) = app.tools.pool_pick.take() {
                crate::storage::rebalance_pool(name, app.tools.pool_status.clone(), app.ctx.clone());
            }
        }
        Pending::StorageSense => {
            // Storage Sense must be on for its task to clean anything.
            if let Some(s) = app.tools.sense.as_mut() {
                if !s.on {
                    s.on = true;
                    app.tools.sense_error = !crate::storage::save_sense_settings(s);
                }
            }
            crate::storage::run_storage_sense(app.tools.sense_status.clone(), app.ctx.clone());
        }
        Pending::RepairWindows => {
            if let Some(job) = app.tools.repair_job.take() {
                crate::repair::start(job, app.tools.repair.clone(), app.ctx.clone());
            }
        }
        Pending::Restart => {
            if !system::run_hidden_ok("shutdown", &["/r", "/t", "30"]) {
                app.toast("Couldn't restart — please restart from the Start menu");
            } else {
                app.toast("Restarting in 30 seconds (run \"shutdown /a\" to cancel)");
            }
        }
        Pending::Shutdown => {
            if system::run_hidden_ok("shutdown", &["/s", "/t", "60"]) {
                app.toast("Your PC will shut down in 60 seconds (run \"shutdown /a\" to cancel)");
            }
        }
    }
}

/// Update programs in one elevated winget session; each result arrives as it finishes.
/// `interactive` shows the program's own installer (for installers that refuse silent mode).
pub fn start_updates(app: &mut App, ids: Vec<String>, interactive: bool) {
    let ids: Vec<String> = ids.into_iter().filter(|id| !app.soft.running.contains(id)).collect();
    if ids.is_empty() {
        return;
    }
    for id in &ids {
        app.soft.running.insert(id.clone());
        app.soft.reasons.remove(id);
    }
    let tx = app.tx.clone();
    let ctx = app.ctx.clone();
    std::thread::spawn(move || {
        system::winget_update_batch(&ids, interactive, |out| {
            let _ = tx.send(Msg::UpgradeDone(out));
            ctx.request_repaint();
        });
    });
}

pub fn start_update(app: &mut App, id: String) {
    start_updates(app, vec![id], false);
}

// ---------------- analysis / cleaning jobs ----------------

fn analyse_job(app: &App, purpose: Purpose, idx: Vec<usize>) {
    let rules = app.rules.clone();
    let settings = app.settings.clone();
    let tx = app.tx.clone();
    let ctx = app.ctx.clone();
    std::thread::spawn(move || {
        use std::sync::atomic::{AtomicUsize, Ordering};
        use std::sync::Mutex;
        let t0 = Instant::now();
        let n = idx.len().max(1);
        // Folder scans are mostly waiting on the disk, so several run at once (much faster on
        // SSDs). Clipboard, Recycle Bin, registry and history items stay one at a time.
        let (files, other): (Vec<usize>, Vec<usize>) = idx.iter().copied().partition(|i| matches!(rules[*i].action, rules::Action::Files(_)));
        let out: Mutex<Vec<(usize, rules::Found)>> = Mutex::new(Vec::with_capacity(idx.len()));
        let next = AtomicUsize::new(0);
        let done = AtomicUsize::new(0);
        let workers = std::thread::available_parallelism().map(|p| p.get()).unwrap_or(4).clamp(2, 6);
        std::thread::scope(|sc| {
            for _ in 0..workers {
                sc.spawn(|| loop {
                    let k = next.fetch_add(1, Ordering::Relaxed);
                    let Some(&i) = files.get(k) else { break };
                    let found = rules::analyse(&rules[i], &settings);
                    let d = done.fetch_add(1, Ordering::Relaxed) + 1;
                    let _ = tx.send(Msg::Status(purpose, format!("Analysing {}", rules[i].title()), d as f32 / n as f32));
                    ctx.request_repaint();
                    if let Ok(mut o) = out.lock() {
                        o.push((i, found));
                    }
                });
            }
        });
        let mut out = out.into_inner().unwrap_or_default();
        for i in other {
            let d = done.fetch_add(1, Ordering::Relaxed);
            let _ = tx.send(Msg::Status(purpose, format!("Analysing {}", rules[i].title()), d as f32 / n as f32));
            ctx.request_repaint();
            out.push((i, rules::analyse(&rules[i], &settings)));
        }
        // Same order as before (the order the items were asked for).
        let order: std::collections::HashMap<usize, usize> = idx.iter().enumerate().map(|(k, i)| (*i, k)).collect();
        out.sort_by_key(|(i, _)| order.get(i).copied().unwrap_or(usize::MAX));
        let _ = tx.send(Msg::Analysed(purpose, out, t0.elapsed().as_secs_f32()));
        ctx.request_repaint();
    });
}

fn clean_job(app: &App, purpose: Purpose, work: Vec<(usize, rules::Found)>) {
    let rules = app.rules.clone();
    let settings = app.settings.clone();
    let tx = app.tx.clone();
    let ctx = app.ctx.clone();
    std::thread::spawn(move || {
        let t0 = Instant::now();
        let mut out = Vec::new();
        let n = work.len().max(1);
        for (k, (i, found)) in work.into_iter().enumerate() {
            let _ = tx.send(Msg::Status(purpose, format!("Cleaning {}", rules[i].title()), k as f32 / n as f32));
            ctx.request_repaint();
            out.push((i, rules::clean(&rules[i], &found, &settings)));
        }
        let _ = tx.send(Msg::Cleaned(purpose, out, t0.elapsed().as_secs_f32()));
        ctx.request_repaint();
    });
}

fn custom_selection(app: &App) -> Vec<usize> {
    (0..app.rules.len()).filter(|i| app.custom.checked[*i]).collect()
}

fn start_custom_analyse(app: &mut App) {
    let sel = custom_selection(app);
    start_custom_analyse_with(app, sel);
}

fn start_custom_analyse_with(app: &mut App, sel: Vec<usize>) {
    if sel.is_empty() {
        app.toast("Tick at least one item to analyse");
        return;
    }
    app.custom.mode = CustomMode::Analysing;
    app.custom.found.clear();
    app.custom.cleaned.clear();
    app.custom.expanded = None;
    analyse_job(app, Purpose::Custom, sel);
}

/// Look again at the chosen rules right before cleaning, so the result always matches them.
fn start_custom_clean(app: &mut App, sel: Vec<usize>) {
    app.custom.passes_used = if app.settings.secure_delete { app.settings.wipe_method.passes() } else { 0 };
    let rules = app.rules.clone();
    let settings = app.settings.clone();
    let tx = app.tx.clone();
    let ctx = app.ctx.clone();
    app.custom.mode = CustomMode::Cleaning;
    app.custom.cleaned.clear();
    std::thread::spawn(move || {
        let t0 = Instant::now();
        let n = sel.len().max(1);
        let mut out = Vec::new();
        for (k, i) in sel.into_iter().enumerate() {
            let _ = tx.send(Msg::Status(Purpose::Custom, format!("Cleaning {}", rules[i].title()), k as f32 / n as f32));
            ctx.request_repaint();
            let found = rules::analyse(&rules[i], &settings);
            out.push((i, rules::clean(&rules[i], &found, &settings)));
        }
        let _ = tx.send(Msg::Cleaned(Purpose::Custom, out, t0.elapsed().as_secs_f32()));
        ctx.request_repaint();
    });
}

/// Health Check groups: Privacy (cookies, history, temp internet files), Space (recycle bin,
/// system temp, app temp) — the order of the original's HealthCheck script.
fn health_groups(app: &App) -> [(&'static str, Vec<usize>); 6] {
    let by = |f: &dyn Fn(&rules::Rule) -> bool| -> Vec<usize> { app.rules.iter().enumerate().filter(|(_, r)| f(r)).map(|(i, _)| i).collect() };
    [
        ("Cookies", by(&|r| r.key.ends_with(".cookies"))),
        ("Browsing history", by(&|r| r.key.ends_with(".history"))),
        ("Temporary internet files", by(&|r| r.key.ends_with(".cache") && r.kind == Kind::Privacy)),
        ("Recycle Bin", by(&|r| r.key == "sys.recycle")),
        ("Temporary system files", by(&|r| r.key == "sys.temp")),
        ("Temporary app files", by(&|r| ["sys.wer", "sys.dumps", "exp.thumbs", "sys.logs", "app.d3d"].contains(&r.key.as_str()))),
    ]
}

pub fn start_health_scan(app: &mut App) {
    app.health.step = HealthStep::Scanning;
    app.health.frac = 0.0;
    let idx: Vec<usize> = health_groups(app).into_iter().flat_map(|g| g.1).collect();
    app.reload_startup();
    app.load_upgrades();
    analyse_job(app, Purpose::Health, idx);
}

fn group_total(app: &App, group: &[usize]) -> (u64, u64) {
    let mut b = 0;
    let mut c = 0;
    for (i, f) in &app.health.found {
        if group.contains(i) {
            b += f.bytes;
            c += f.count;
        }
    }
    (b, c)
}

fn start_health_clean(app: &mut App) {
    let groups = health_groups(app);
    let mut work = Vec::new();
    for (gi, (_, idx)) in groups.iter().enumerate() {
        if !app.health.pick[gi] {
            continue;
        }
        for (i, f) in &app.health.found {
            if idx.contains(i) {
                work.push((*i, f.clone()));
            }
        }
    }
    app.health.step = HealthStep::Cleaning;
    clean_job(app, Purpose::Health, work);
}

fn finish_health(app: &mut App) {
    let groups = health_groups(app);
    let mut skipped_privacy = 0;
    let mut skipped_space = 0u64;
    for (gi, (_, idx)) in groups.iter().enumerate() {
        let (bytes, count) = group_total(app, idx);
        if app.health.pick[gi] || count == 0 {
            continue;
        }
        if gi < 3 {
            skipped_privacy += count as usize;
        } else {
            skipped_space += bytes;
        }
    }
    app.health.skipped_privacy = skipped_privacy;
    app.health.skipped_space = skipped_space;
    app.health.advanced_left = speed_issues(app) + security_issues(app);
    // Bytes found minus bytes cleaned, per side (the original subtracts its cleaned totals
    // from its found totals).
    let mut privacy_left = 0u64;
    let mut junk_left = 0u64;
    for (gi, (_, idx)) in groups.iter().enumerate() {
        let (found, _) = group_total(app, idx);
        let cleaned: u64 = app.health.cleaned.iter().filter(|(i, _)| idx.contains(i)).map(|(_, c)| c.bytes).sum();
        let left = found.saturating_sub(cleaned);
        if gi < 3 {
            privacy_left += left;
        } else {
            junk_left += left;
        }
    }
    app.health.privacy_left = privacy_left;
    app.health.junk_left = junk_left;
}

fn awake_software(app: &App) -> usize {
    // The rebuild's Performance Optimizer puts startup programs to sleep, so its "awake" count is
    // the number of startup programs still active.
    speed_issues(app)
}

fn outdated_drivers(app: &App) -> usize {
    app.driver_updates.as_ref().and_then(|u| u.as_ref()).map(|u| u.len()).unwrap_or(0)
}

fn speed_issues(app: &App) -> usize {
    app.startup.as_ref().map(|s| s.iter().filter(|i| i.enabled).count()).unwrap_or(0)
}

fn security_issues(app: &App) -> usize {
    app.upgrades.as_ref().and_then(|u| u.as_ref()).map(|u| u.len()).unwrap_or(0)
}

/// The original's rule: "poor" when any count is above its high limit; "healthy"
/// when every count is below its low limit and no more than 300 MB of junk / 500 MB of privacy
/// data is left; otherwise "moderate".
fn health_label(app: &App) -> (&'static str, Color32) {
    let counts = [
        (awake_software(app), IMPACT_AWAKE_SOFTWARE),
        (outdated_drivers(app), IMPACT_OUTDATED_DRIVERS),
        (security_issues(app), IMPACT_SECURITY),
        (speed_issues(app), IMPACT_SPEED),
    ];
    let too_much_left = app.health.junk_left > (IMPACT_JUNK_LEFT_MB << 20) || app.health.privacy_left > (IMPACT_PRIVACY_LEFT_MB << 20);
    if counts.iter().any(|(n, (_, high))| n > high) {
        ("poor", RED())
    } else if counts.iter().all(|(n, (low, _))| n < low) && !too_much_left {
        ("healthy", GREEN())
    } else {
        ("moderate", ORANGE())
    }
}

// ---------------- Health Check ----------------

fn health_page(app: &mut App, ui: &mut Ui, rect: Rect) {
    match app.health.step {
        HealthStep::Welcome => health_welcome(app, ui, rect),
        HealthStep::Learn => padded(ui, rect, |ui| health_learn(app, ui)),
        HealthStep::Scanning | HealthStep::Cleaning => health_busy(app, ui, rect),
        HealthStep::Results => padded(ui, rect, |ui| health_results(app, ui)),
        HealthStep::Complete => padded(ui, rect, |ui| health_complete(app, ui)),
    }
}

fn health_welcome(app: &mut App, ui: &mut Ui, rect: Rect) {
    let p = ui.painter().clone();
    // Modern look: the welcome sits on a large white card over the soft background.
    let card = rect.shrink2(vec2(24.0, 20.0));
    // Centre the welcome block (about 470 px tall) vertically in the work area.
    let rect = Rect::from_min_size(pos2(rect.left(), rect.top() + ((rect.height() - 500.0) / 2.0).max(0.0)), rect.size());
    p.rect_filled(card.translate(vec2(0.0, 3.0)).expand(1.0), Rounding::same(CARD_RADIUS + 2.0), Color32::from_black_alpha(if crate::theme::is_dark() { 50 } else { 8 }));
    p.rect_filled(card, Rounding::same(CARD_RADIUS), SURFACE());
    p.rect_stroke(card, Rounding::same(CARD_RADIUS), Stroke::new(1.0_f32, LINE_GREY()));
    let cx = rect.center().x;
    // Picture block (own artwork), about 250 x 190, top at +38 like the reference layout.
    crate::icons::welcome_art(&p, Rect::from_min_size(pos2(cx - 127.0, rect.top() + 38.0), vec2(250.0, 190.0)));
    p.text(pos2(cx, rect.top() + 280.0), Align2::CENTER_CENTER, "Welcome to Health Check", bold(24.0), TEXT());
    p.text(pos2(cx, rect.top() + 317.0), Align2::CENTER_CENTER, "Tune up and update your PC so it runs faster.", regular(16.0), TEXT());
    p.text(pos2(cx, rect.top() + 340.0), Align2::CENTER_CENTER, "Health Check helps you to analyze your device and recommends fixes.", regular(16.0), TEXT());
    let scan = Rect::from_min_size(pos2(cx - 115.5, rect.top() + 423.0), vec2(95.0, 43.0));
    let learn = Rect::from_min_size(pos2(cx - 3.5, rect.top() + 423.0), vec2(119.0, 43.0));
    if w::outline_at(ui, scan, "Scan PC", true).clicked() {
        start_health_scan(app);
    }
    if w::primary_at(ui, learn, "Learn More", true).clicked() {
        app.health.step = HealthStep::Learn;
    }
}

fn health_learn(app: &mut App, ui: &mut Ui) {
    w::heading(ui, "How Health Check works");
    ui.add_space(6.0);
    w::sub(ui, "Four quick steps look after your PC's privacy, space, speed and security.");
    ui.add_space(14.0);
    let steps = [
        ("1", "Privacy", "Finds cookies, browsing history and temporary internet files that track you."),
        ("2", "Space", "Finds junk: the Recycle Bin, temporary system files and leftover app files."),
        ("3", "Speed", "Finds programs that start with Windows and slow it down."),
        ("4", "Security", "Finds programs with newer versions available, which often fix security holes."),
    ];
    for (n, title, text) in steps {
        ui.horizontal(|ui| {
            let (r, _) = ui.allocate_exact_size(vec2(32.0, 32.0), Sense::hover());
            ui.painter().circle_filled(r.center(), 16.0, LIGHT_BLUE());
            ui.painter().text(r.center(), Align2::CENTER_CENTER, n, bold(16.0), BUTTON_PRESSED());
            ui.add_space(8.0);
            ui.vertical(|ui| {
                ui.label(RichText::new(title).font(bold(16.0)));
                w::body(ui, text);
            });
        });
        ui.add_space(10.0);
    }
    ui.add_space(14.0);
    w::body(ui, "Nothing is removed until you review the results and choose \"Make it better\".");
    ui.add_space(18.0);
    ui.horizontal(|ui| {
        if w::primary(ui, "Scan PC", true).clicked() {
            start_health_scan(app);
        }
        ui.add_space(10.0);
        if w::outline(ui, "Back", true).clicked() {
            app.health.step = HealthStep::Welcome;
        }
    });
}

fn health_busy(app: &mut App, ui: &mut Ui, rect: Rect) {
    let cx = rect.center().x;
    let scanning = app.health.step == HealthStep::Scanning;
    let title = if scanning { "Scanning your PC…" } else { "Making it better…" };
    ui.painter().text(pos2(cx, rect.top() + 200.0), Align2::CENTER_CENTER, title, bold(24.0), TEXT());
    stepper(ui, pos2(cx, rect.top() + 120.0), if scanning { (app.health.frac * 2.0) as usize } else { 4 });
    let bar = Rect::from_center_size(pos2(cx, rect.top() + 250.0), vec2(420.0, 8.0));
    ui.allocate_new_ui(egui::UiBuilder::new().max_rect(bar), |ui| w::progress(ui, app.health.frac.max(0.03), 420.0));
    ui.painter().text(pos2(cx, rect.top() + 280.0), Align2::CENTER_CENTER, &app.health.status, regular(13.0), MID_GREY());
    ui.ctx().request_repaint();
}

fn stepper(ui: &mut Ui, c: egui::Pos2, done: usize) {
    let names = ["Privacy", "Space", "Speed", "Security"];
    let p = ui.painter();
    for (i, n) in names.iter().enumerate() {
        let x = c.x - 180.0 + i as f32 * 120.0;
        if i + 1 < names.len() {
            let mut xx = x + 14.0;
            while xx < x + 106.0 {
                p.circle_filled(pos2(xx, c.y), 1.5, LINE_GREY());
                xx += 6.0;
            }
        }
        let col = if i < done { GREEN() } else if i == done { SELECTED() } else { LINE_GREY() };
        p.circle_filled(pos2(x, c.y), 9.0, col);
        if i < done {
            crate::icons::tick(p, pos2(x, c.y), 10.0, WHITE);
        }
        p.text(pos2(x, c.y + 22.0), Align2::CENTER_CENTER, *n, regular(13.0), if i <= done { TEXT() } else { MID_GREY() });
    }
}

fn health_results(app: &mut App, ui: &mut Ui) {
    let groups = health_groups(app);
    let totals: Vec<(u64, u64)> = groups.iter().map(|g| group_total(app, &g.1)).collect();
    let privacy_items: u64 = totals[..3].iter().map(|t| t.1).sum();
    let junk: u64 = totals[3..].iter().map(|t| t.0).sum();
    let speed = speed_issues(app);
    let security = security_issues(app);
    w::heading(ui, "Here's what we found");
    ui.add_space(2.0);
    let sec_text = if app.upgrades.is_none() { "still checking for outdated programs".to_string() } else { format!("{security} outdated programs") };
    w::sub(ui, &format!("{} privacy items, {} of junk, {} startup programs and {}.", privacy_items, human(junk), speed, sec_text));
    ui.add_space(14.0);
    let col_w = (ui.available_width() - 20.0) / 2.0;
    let mut go: Option<Page> = None;
    ui.horizontal_top(|ui| {
        ui.allocate_ui_with_layout(vec2(col_w, 0.0), Layout::top_down(Align::Min), |ui| {
            w::card(ui, |ui| {
                ui.set_width(col_w - 34.0);
                card_title(ui, "Privacy", &format!("{privacy_items} items can be cleaned"));
                for gi in 0..3 {
                    let (b, c) = totals[gi];
                    pick_row(ui, &mut app.health.pick[gi], groups[gi].0, &format!("{c} files · {}", human(b)));
                }
            });
        });
        ui.add_space(12.0);
        ui.allocate_ui_with_layout(vec2(col_w, 0.0), Layout::top_down(Align::Min), |ui| {
            w::card(ui, |ui| {
                ui.set_width(col_w - 34.0);
                card_title(ui, "Space", &format!("{} can be freed", human(junk)));
                for gi in 3..6 {
                    let (b, c) = totals[gi];
                    pick_row(ui, &mut app.health.pick[gi], groups[gi].0, &format!("{} · {c} files", human(b)));
                }
            });
        });
    });
    ui.add_space(12.0);
    ui.horizontal_top(|ui| {
        ui.allocate_ui_with_layout(vec2(col_w, 0.0), Layout::top_down(Align::Min), |ui| {
            w::card(ui, |ui| {
                ui.set_width(col_w - 34.0);
                card_title(ui, "Speed", &format!("{speed} programs start with Windows"));
                w::body(ui, "Put the ones you don't need to sleep so your PC starts faster.");
                ui.add_space(6.0);
                if w::small(ui, "Review startup programs", false).clicked() {
                    go = Some(Page::Perf);
                }
            });
        });
        ui.add_space(12.0);
        ui.allocate_ui_with_layout(vec2(col_w, 0.0), Layout::top_down(Align::Min), |ui| {
            w::card(ui, |ui| {
                ui.set_width(col_w - 34.0);
                let text = match &app.upgrades {
                    Some(Some(_)) => format!("{security} programs are out of date"),
                    Some(None) => "Software updates unavailable (winget not found)".into(),
                    None => "Checking for outdated programs…".into(),
                };
                card_title(ui, "Security", &text);
                w::body(ui, "Outdated programs can cause security risks.");
                ui.add_space(6.0);
                if w::small(ui, "Review updates", false).clicked() {
                    go = Some(Page::Software);
                }
            });
        });
    });
    ui.add_space(20.0);
    ui.horizontal(|ui| {
        let any = app.health.pick.iter().any(|x| *x);
        if w::primary(ui, "Make it better", any).clicked() {
            app.ask("Make it better", "The ticked items will be removed from this PC. Close your browsers first so their files can be cleaned.", "Continue", Pending::HealthClean);
        }
        ui.add_space(10.0);
        if w::outline(ui, "Scan again", true).clicked() {
            start_health_scan(app);
        }
    });
    if let Some(p) = go {
        app.page = p;
        on_open(app, p);
    }
}

fn card_title(ui: &mut Ui, title: &str, sub: &str) {
    ui.label(RichText::new(title).font(bold(17.0)).color(TEXT()));
    ui.label(RichText::new(sub).font(regular(13.0)).color(MID_GREY()));
    ui.add_space(6.0);
}

fn pick_row(ui: &mut Ui, v: &mut bool, label: &str, right: &str) {
    ui.horizontal(|ui| {
        w::check(ui, v, label, regular(14.0));
        ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
            ui.label(RichText::new(right).font(regular(13.0)).color(MID_GREY()));
        });
    });
}

fn health_complete(app: &mut App, ui: &mut Ui) {
    let (label, col) = health_label(app);
    ui.add_space(30.0);
    ui.vertical_centered(|ui| {
        let (r, _) = ui.allocate_exact_size(vec2(90.0, 90.0), Sense::hover());
        ui.painter().circle_filled(r.center(), 44.0, if label == "healthy" { LIGHT_GREEN() } else { LIGHT_GREY() });
        crate::icons::heart_check(ui.painter(), r.center(), 50.0, col, WHITE);
        ui.add_space(16.0);
        let mut job = egui::text::LayoutJob::default();
        let f = bold(24.0);
        if label == "healthy" {
            job.append("Your PC is in ", 0.0, egui::TextFormat::simple(f.clone(), TEXT()));
            job.append("good health", 0.0, egui::TextFormat::simple(f, col));
        } else {
            job.append("Your PC's health is ", 0.0, egui::TextFormat::simple(f.clone(), TEXT()));
            job.append(label, 0.0, egui::TextFormat::simple(f, col));
        }
        ui.label(job);
        ui.add_space(4.0);
        let sub = if label == "healthy" { "Everything seems clean and clear." } else { "Resolve all issues to improve your PC's health." };
        ui.label(RichText::new(sub).font(regular(16.0)));
        ui.add_space(4.0);
        ui.label(RichText::new(format!("{} freed", human(app.health.freed))).font(regular(14.0)).color(MID_GREY()));
        ui.add_space(20.0);
    });
    let lines = [
        if app.health.skipped_privacy > 0 { (false, format!("{} privacy items were not cleaned", app.health.skipped_privacy)) } else { (true, "Privacy protected".to_string()) },
        if app.health.skipped_space > 0 { (false, format!("{} of junk was not cleaned", human(app.health.skipped_space))) } else { (true, "Space optimized".to_string()) },
        if app.health.advanced_left > 0 { (false, format!("{} speed and security items still need attention", app.health.advanced_left)) } else { (true, "No speed or security items found".to_string()) },
    ];
    let width = 460.0;
    ui.vertical_centered(|ui| {
        ui.allocate_ui(vec2(width, 0.0), |ui| {
            w::card(ui, |ui| {
                ui.set_width(width - 34.0);
                for (ok, text) in &lines {
                    ui.horizontal(|ui| {
                        let (r, _) = ui.allocate_exact_size(vec2(20.0, 20.0), Sense::hover());
                        ui.painter().circle_filled(r.center(), 9.0, if *ok { GREEN() } else { RED() });
                        if *ok {
                            crate::icons::tick(ui.painter(), r.center(), 10.0, WHITE);
                        } else {
                            ui.painter().text(r.center(), Align2::CENTER_CENTER, "!", bold(12.0), WHITE);
                        }
                        w::body(ui, text);
                    });
                    ui.add_space(4.0);
                }
            });
        });
        ui.add_space(20.0);
        if w::primary(ui, "Scan again", true).clicked() {
            start_health_scan(app);
        }
    });
}

// ---------------- Custom Clean ----------------

fn custom_page(app: &mut App, ui: &mut Ui, rect: Rect) {
    let left = Rect::from_min_size(rect.min, vec2(260.0, rect.height()));
    let right = Rect::from_min_max(pos2(left.right(), rect.top()), rect.max);
    ui.painter().rect_filled(left, Rounding::ZERO, PANEL());
    ui.painter().line_segment([pos2(left.right(), left.top()), pos2(left.right(), left.bottom())], Stroke::new(1.0, LINE_GREY()));

    // Tabs.
    let tab_h = 38.0;
    for (i, (tab, name)) in [(Tab::Windows, "Windows"), (Tab::Applications, "Applications")].into_iter().enumerate() {
        let r = Rect::from_min_size(pos2(left.left() + i as f32 * 130.0, left.top()), vec2(130.0, tab_h));
        let resp = ui.interact(r, ui.id().with(("cctab", i)), Sense::click());
        let sel = app.custom.tab == tab;
        ui.painter().rect_filled(r, Rounding::ZERO, if sel { SURFACE() } else { LIGHT_GREY() });
        if sel {
            ui.painter().rect_filled(Rect::from_min_size(pos2(r.left(), r.bottom() - 3.0), vec2(r.width(), 3.0)), Rounding::ZERO, SELECTED());
        }
        ui.painter().text(r.center(), Align2::CENTER_CENTER, name, if sel { bold(14.0) } else { regular(14.0) }, TEXT());
        if resp.clicked() {
            app.custom.tab = tab;
        }
    }
    let list = Rect::from_min_max(pos2(left.left() + 10.0, left.top() + tab_h + 8.0), pos2(left.right() - 4.0, left.bottom() - 4.0));
    let mut changed = false;
    // Right-click request: (rules, label, clean = true / analyse = false).
    let mut menu_req: Option<(Vec<usize>, String, bool)> = None;
    let busy_now = matches!(app.custom.mode, CustomMode::Analysing | CustomMode::Cleaning);
    ui.allocate_new_ui(egui::UiBuilder::new().max_rect(list), |ui| {
        egui::ScrollArea::vertical().id_salt("cc_tree").auto_shrink([false, false]).show(ui, |ui| {
            let mut last_group = String::new();
            let mut group_idx: Vec<usize> = Vec::new();
            for i in 0..app.rules.len() {
                if app.rules[i].tab != app.custom.tab {
                    continue;
                }
                if app.rules[i].group != last_group {
                    last_group = app.rules[i].group.clone();
                    ui.add_space(6.0);
                    group_idx = (0..app.rules.len()).filter(|j| app.rules[*j].group == last_group && app.rules[*j].tab == app.custom.tab).collect();
                    let mut all = group_idx.iter().all(|j| app.custom.checked[*j]);
                    ui.horizontal(|ui| {
                        let r = w::check_r(ui, &mut all, &last_group, bold(13.5));
                        if r.clicked() {
                            for j in &group_idx {
                                app.custom.checked[*j] = all;
                            }
                            changed = true;
                        }
                        r.on_hover_text("Right-click to clean this group").context_menu(|ui| {
                            ui.label(RichText::new(&last_group).font(bold(13.0)).color(MID_GREY()));
                            ui.separator();
                            if ui.add_enabled(!busy_now, egui::Button::new(format!("Clean all of {last_group}"))).clicked() {
                                menu_req = Some((group_idx.clone(), last_group.clone(), true));
                                ui.close_menu();
                            }
                            if ui.add_enabled(!busy_now, egui::Button::new(format!("Analyze {last_group}"))).clicked() {
                                menu_req = Some((group_idx.clone(), last_group.clone(), false));
                                ui.close_menu();
                            }
                        });
                    });
                }
                ui.horizontal(|ui| {
                    ui.add_space(18.0);
                    let name = app.rules[i].name;
                    let r = w::check_r(ui, &mut app.custom.checked[i], name, regular(13.0));
                    if r.clicked() {
                        changed = true;
                    }
                    r.context_menu(|ui| {
                        ui.label(RichText::new(app.rules[i].title()).font(bold(13.0)).color(MID_GREY()));
                        ui.separator();
                        if ui.add_enabled(!busy_now, egui::Button::new(format!("Clean {name}"))).clicked() {
                            menu_req = Some((vec![i], app.rules[i].title(), true));
                            ui.close_menu();
                        }
                        if ui.add_enabled(!busy_now, egui::Button::new(format!("Clean all of {last_group}"))).clicked() {
                            menu_req = Some((group_idx.clone(), last_group.clone(), true));
                            ui.close_menu();
                        }
                        ui.separator();
                        if ui.add_enabled(!busy_now, egui::Button::new(format!("Analyze {name}"))).clicked() {
                            menu_req = Some((vec![i], app.rules[i].title(), false));
                            ui.close_menu();
                        }
                    });
                });
            }
            ui.add_space(10.0);
        });
    });
    if let Some((idx, label, clean)) = menu_req {
        if clean {
            let secure = if app.settings.secure_delete { format!(" Files will be overwritten first ({}).", app.settings.wipe_method.label()) } else { String::new() };
            app.ask(&format!("Clean {label}"), &format!("This will permanently delete the files found in {label}, whatever is ticked.{secure} Continue?"), "Clean", Pending::CleanRules(idx));
        } else {
            start_custom_analyse_with(app, idx);
        }
    }
    if changed {
        for (i, r) in app.rules.iter().enumerate() {
            app.settings.checked.insert(r.key.clone(), app.custom.checked[i]);
        }
        app.settings.save();
    }

    // Right side: status, results, buttons.
    let inner = right.shrink2(vec2(22.0, 18.0));
    // Narrow window: the Passes picker gets its own row above the buttons so nothing overlaps.
    let narrow = inner.width() < CC_NARROW_W;
    let buttons_h = if narrow { 100.0 } else { 56.0 };
    let mode = app.custom.mode;
    let t = if app.settings.show_time_taken { format!(" ({:.1} secs)", app.custom.secs) } else { String::new() };
    let (title, sub) = {
        match mode {
            CustomMode::Idle => ("Custom Clean".to_string(), "Tick items, then Analyze. Right-click to clean one item or group.".to_string()),
            CustomMode::Analysing => ("Analyzing…".to_string(), app.custom.status.clone()),
            CustomMode::Cleaning => ("Cleaning…".to_string(), app.custom.status.clone()),
            CustomMode::Analysed => {
                let total: u64 = app.custom.found.iter().map(|f| f.1.bytes).sum();
                (format!("Analysis Complete{t}"), format!("{} to be removed (approximate size)", human(total)))
            }
            CustomMode::Cleaned => {
                // The original's post-clean summary (strings 8007 / 8008): "%1 tracking file(s)
                // removed" counts Privacy items' files,
                // "%1 of unnecessary file(s) removed" is the size of Junk items' files.
                let tracking: u64 = app.custom.cleaned.iter().filter(|(i, _)| app.rules[*i].kind == rules::Kind::Privacy).map(|f| f.1.count).sum();
                let junk: u64 = app.custom.cleaned.iter().filter(|(i, _)| app.rules[*i].kind == rules::Kind::Junk).map(|f| f.1.bytes).sum();
                let skipped: u64 = app.custom.cleaned.iter().map(|f| f.1.skipped).sum();
                let mut parts = Vec::new();
                if tracking > 0 {
                    parts.push(format!("{tracking} tracking file(s) removed"));
                }
                if junk > 0 || tracking == 0 {
                    parts.push(format!("{} of unnecessary file(s) removed", human(junk)));
                }
                let later: u64 = app.custom.cleaned.iter().map(|f| f.1.at_restart).sum();
                let later_bytes: u64 = app.custom.cleaned.iter().map(|f| f.1.restart_bytes).sum();
                if later > 0 {
                    parts.push(format!("{later} files in use ({}) will be removed when Windows restarts", human(later_bytes)));
                }
                if skipped > 0 {
                    if app.settings.delete_at_reboot && !crate::system::is_admin() {
                        parts.push(format!("{skipped} files in use were skipped (run as administrator to remove them at the next restart)"));
                    } else {
                        parts.push(format!("{skipped} files in use were skipped"));
                    }
                }
                let plain: u64 = app.custom.cleaned.iter().map(|f| f.1.not_overwritten).sum();
                if plain > 0 {
                    parts.push(format!("{plain} files couldn't be overwritten first and were deleted normally"));
                }
                let mut s = parts.join(" · ");
                let p = app.custom.passes_used;
                s += &if p == 0 {
                    " · normal deletion (0 overwrite passes)".to_string()
                } else {
                    format!(" · {} overwritten with {p} pass{} before deletion", if plain > 0 { "the other files" } else { "each file" }, if p == 1 { "" } else { "es" })
                };
                // String 301: "Cleaning Completed - (%1 secs)", time with three decimals.
                let t = if app.settings.show_time_taken { format!(" - ({:.3} secs)", app.custom.secs) } else { String::new() };
                (format!("Cleaning Completed{t}"), s)
            }
        }
    };
    // The heading area grows with the summary (it can wrap onto several lines), and the
    // results table starts below it.
    let busy_mode = matches!(mode, CustomMode::Analysing | CustomMode::Cleaning);
    let sub_font = if busy_mode { regular(12.5) } else { regular(13.5) };
    let sub_h = ui.fonts(|f| f.layout(sub.clone(), sub_font, MID_GREY(), inner.width()).size().y);
    let top_h = (30.0 + sub_h + if busy_mode { 18.0 } else { 6.0 }).max(58.0);
    let top = Rect::from_min_size(inner.min, vec2(inner.width(), top_h));
    let table = Rect::from_min_max(pos2(inner.left(), top.bottom() + 6.0), pos2(inner.right(), inner.bottom() - buttons_h));
    ui.allocate_new_ui(egui::UiBuilder::new().max_rect(top), |ui| {
        ui.label(RichText::new(title).font(bold(20.0)).color(if mode == CustomMode::Cleaned { GREEN() } else { TEXT() }));
        match mode {
            CustomMode::Analysing | CustomMode::Cleaning => {
                ui.label(RichText::new(sub).font(regular(12.5)).color(MID_GREY()));
                w::progress(ui, app.custom.frac.max(0.03), inner.width());
                ui.ctx().request_repaint();
            }
            _ => {
                ui.label(RichText::new(sub).font(regular(13.5)).color(MID_GREY()));
            }
        }
    });

    ui.allocate_new_ui(egui::UiBuilder::new().max_rect(table), |ui| {
        ui.painter().rect_stroke(table, Rounding::same(12.0), Stroke::new(1.0_f32, LINE_GREY()));
        let rows: Vec<(usize, u64, u64, bool)> = match mode {
            CustomMode::Analysed => app.custom.found.iter().map(|(i, f)| (*i, f.bytes, f.count, f.has_action)).collect(),
            CustomMode::Cleaned => app.custom.cleaned.iter().map(|(i, c)| (*i, c.bytes, c.count, false)).collect(),
            _ => vec![],
        };
        if rows.is_empty() {
            if mode == CustomMode::Idle {
                ui.painter().text(table.center(), Align2::CENTER_CENTER, "Results will show here.", regular(14.0), MID_GREY());
            }
            return;
        }
        egui::ScrollArea::vertical().id_salt("cc_results").auto_shrink([false, false]).show(ui, |ui| {
            ui.add_space(4.0);
            let wcol = table.width() - 24.0;
            // Columns shrink with the window so the item name always has at least half the room.
            let size_w = (wcol * 0.24).min(110.0);
            let files_w = (wcol * 0.24).min(100.0);
            let item_w = wcol - size_w - files_w - 10.0;
            header_row(ui, &[("Item", item_w), ("Size", size_w), ("Files", files_w)]);
            for (i, bytes, count, action) in rows {
                if bytes == 0 && count == 0 && !action && mode == CustomMode::Analysed {
                    continue;
                }
                let special = matches!(app.rules[i].action, rules::Action::Clipboard | rules::Action::FlushDns | rules::Action::ClipboardHistory);
                let registry = matches!(app.rules[i].action, rules::Action::Registry(_) | rules::Action::FirefoxHistory(_));
                let bg = ui.painter().add(egui::Shape::Noop);
                let resp = ui
                    .horizontal(|ui| {
                        ui.add_space(8.0);
                        cell(ui, item_w, &app.rules[i].title(), regular(13.0), TEXT());
                        cell(ui, size_w, &if special || registry { "—".to_string() } else { human(bytes) }, regular(13.0), TEXT());
                        let files = if special {
                            if mode == CustomMode::Cleaned { "done".to_string() } else { "ready".to_string() }
                        } else if registry {
                            format!("{count} entries")
                        } else {
                            format!("{count} files")
                        };
                        cell(ui, files_w, &files, regular(13.0), MID_GREY());
                    })
                    .response;
                let click = ui.interact(resp.rect, ui.id().with(("ccrow", i)), Sense::click());
                if click.hovered() {
                    ui.painter().set(bg, egui::Shape::rect_filled(resp.rect, Rounding::same(6.0), LIGHT_GREY()));
                }
                if click.clicked() && mode == CustomMode::Analysed {
                    app.custom.expanded = if app.custom.expanded == Some(i) { None } else { Some(i) };
                }
                if app.custom.expanded == Some(i) {
                    if let Some((_, f)) = app.custom.found.iter().find(|x| x.0 == i) {
                        for (path, size) in f.files.iter().take(200) {
                            ui.horizontal(|ui| {
                                ui.add_space(26.0);
                                cell(ui, wcol - 150.0, &path.to_string_lossy(), regular(11.5), MID_GREY());
                                cell(ui, 100.0, &human(*size), regular(11.5), MID_GREY());
                            });
                        }
                        if f.files.len() > 200 {
                            ui.horizontal(|ui| {
                                ui.add_space(26.0);
                                ui.label(RichText::new(format!("…and {} more", f.files.len() - 200)).font(regular(11.5)).color(MID_GREY()));
                            });
                        }
                    }
                }
                ui.painter().line_segment([pos2(resp.rect.left(), resp.rect.bottom() + 2.0), pos2(resp.rect.right(), resp.rect.bottom() + 2.0)], Stroke::new(1.0, LIGHT_GREY()));
            }
        });
    });

    let busy = matches!(mode, CustomMode::Analysing | CustomMode::Cleaning);
    let run = Rect::from_min_size(pos2(inner.right() - 140.0, inner.bottom() - 43.0), vec2(140.0, 43.0));
    let analyze = Rect::from_min_size(pos2(run.left() - 14.0 - 120.0, run.top()), vec2(120.0, 43.0));
    // Pass picker: normal deletion or one of the overwrite methods. Beside the buttons when there's
    // room, otherwise on its own row above them.
    let picker = if narrow {
        Rect::from_min_size(pos2(inner.left(), run.top() - 44.0), vec2(inner.width(), 32.0))
    } else {
        Rect::from_min_size(pos2(inner.left(), run.top() + 6.0), vec2((analyze.left() - inner.left() - 14.0).max(120.0), 32.0))
    };
    let mut changed_passes = false;
    ui.allocate_new_ui(egui::UiBuilder::new().max_rect(picker), |ui| {
        ui.horizontal(|ui| {
            ui.label(RichText::new("Passes").font(bold(13.5)));
            let current = if app.settings.secure_delete { format!("{} passes — {}", app.settings.wipe_method.passes(), app.settings.wipe_method.name()).replace("1 passes", "1 pass") } else { "0 passes — normal deletion".to_string() };
            // Combo width = what's left of the row; its text is cut with "…" to stay inside.
            let combo_w = (ui.available_width() - 4.0).max(90.0);
            let shown = fit_text(ui, &current, &egui::TextStyle::Button.resolve(ui.style()), combo_w - 34.0);
            egui::ComboBox::from_id_salt("cc_passes").width(combo_w).height(560.0).selected_text(shown).show_ui(ui, |ui| {
                ui.set_min_width(340.0);
                if ui.selectable_label(!app.settings.secure_delete, "0 passes — normal deletion").clicked() {
                    app.settings.secure_delete = false;
                    changed_passes = true;
                }
                if let Some(m) = w::wipe_methods(ui, app.settings.secure_delete.then_some(app.settings.wipe_method)) {
                    app.settings.secure_delete = true;
                    app.settings.wipe_method = m;
                    changed_passes = true;
                }
            });
        });
    });
    if changed_passes {
        app.settings.save();
    }
    if w::outline_at(ui, analyze, "Analyze", !busy).clicked() {
        start_custom_analyse(app);
    }
    if w::primary_at(ui, run, "Run Cleaner", !busy).clicked() {
        if custom_selection(app).is_empty() {
            app.toast("Tick at least one item to clean");
        } else {
            let secure = if app.settings.secure_delete { format!(" Files will be overwritten first ({}).", app.settings.wipe_method.label()) } else { String::new() };
            app.ask("Run Cleaner", &format!("This will permanently delete files from your computer.{secure} Are you sure you want to continue?"), "Continue", Pending::CustomClean);
        }
    }
}

pub fn header_row(ui: &mut Ui, cols: &[(&str, f32)]) {
    ui.horizontal(|ui| {
        ui.add_space(8.0);
        for (t, wdt) in cols {
            cell(ui, *wdt, t, bold(12.5), MID_GREY());
        }
    });
    ui.add_space(2.0);
}

pub fn cell(ui: &mut Ui, width: f32, text: &str, font: FontId, color: Color32) {
    let (r, resp) = ui.allocate_exact_size(vec2(width.max(10.0), 24.0), Sense::hover());
    let galley = ui.fonts(|f| {
        let mut job = egui::text::LayoutJob::simple_singleline(text.to_string(), font.clone(), color);
        job.wrap = egui::text::TextWrapping::truncate_at_width((width - 8.0).max(4.0));
        f.layout_job(job)
    });
    let elided = galley.elided;
    ui.painter().galley(pos2(r.left(), r.center().y - galley.size().y / 2.0), galley, color);
    if elided {
        resp.on_hover_text(text);
    }
}

pub fn default_folder() -> PathBuf {
    PathBuf::from(std::env::var("USERPROFILE").unwrap_or_else(|_| "C:\\".into()))
}
