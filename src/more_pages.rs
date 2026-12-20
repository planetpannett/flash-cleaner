//! Performance Optimizer, Driver Updater, Software Updater, Tools, Options and dialogs.
use crate::pages::{cell, default_folder, header_row, load_programs, padded, start_update, Pending, OLD_DRIVER_YEARS};
use crate::rules::human;
use crate::settings::WipeMethod;
use crate::system;
use crate::theme::*;
use crate::widgets::{self as w, bold, regular};
use crate::{App, Msg};
use eframe::egui::{self, pos2, vec2, Align, Align2, Color32, Layout, Rect, RichText, Rounding, Sense, Stroke, Ui};
use std::path::PathBuf;

#[derive(Default)]
pub struct DiskReport {
    pub categories: Vec<(String, u64, u64)>,
    pub largest: Vec<(PathBuf, u64)>,
    pub total: u64,
}

pub struct DupGroup {
    pub name: String,
    pub size: u64,
    pub files: Vec<(PathBuf, bool)>,
}

#[derive(Default)]
pub struct ToolsState {
    pub tab: usize,
    pub search: String,
    pub selected: Option<usize>,
    pub disk_path: String,
    pub disk_busy: bool,
    pub disk: Option<DiskReport>,
    pub dup_path: String,
    pub dup_opts: DupOptions,
    pub rp_points: Option<Vec<crate::restore::Point>>,
    pub rp_busy: bool,
    pub rp_status: Option<(String, bool)>,
    pub rp_pick: std::collections::BTreeSet<u32>,
    pub rp_desc: String,
    pub inc_path: String,
    pub inc_mask: String,
    pub inc_sub: bool,
    pub ck_sites: Option<Vec<crate::cookies::Site>>,
    pub ck_problems: Vec<String>,
    pub ck_loading: bool,
    pub ck_filter: String,
    pub ck_pick: std::collections::BTreeSet<String>,
    pub ck_keep_pick: std::collections::BTreeSet<String>,
    pub dup_saved: Option<(String, bool)>,
    pub dup_busy: bool,
    pub dups: Option<Vec<DupGroup>>,
    pub reg_on: Vec<bool>,
    pub reg_backup: bool,
    pub reg_busy: bool,
    pub reg_status: String,
    pub reg_issues: Option<Vec<crate::registry::Issue>>,
    /// Registry results: search text, open detail row, collapsed categories, per-issue fix errors.
    pub reg_filter: String,
    pub reg_open: Option<usize>,
    pub reg_collapsed: std::collections::BTreeSet<usize>,
    pub reg_failed: Vec<(String, String)>,
    /// Options > Schedule.
    pub sched_next: Option<Option<String>>,
    pub sched_busy: bool,
    pub sched_msg: Option<(String, bool)>,
    /// Tools > Windows Clean-up.
    pub wc: crate::wincleanup::State,
    pub wipe: WipeUi,
    pub repair: crate::repair::Shared,
    pub repair_job: Option<crate::repair::Job>,
    pub vols: Option<Vec<crate::storage::Volume>>,
    pub vols_loading: bool,
    pub vol_pick: std::collections::BTreeSet<char>,
    pub storage: crate::storage::Shared,
    pub storage_job: Option<crate::storage::Job>,
    pub opt_mode: crate::storage::OptMode,
    pub pools: Vec<crate::storage::Pool>,
    pub pool_status: crate::storage::PoolShared,
    pub pool_pick: Option<String>,
    /// Tools > Manage Pools: drives not in a pool (None until read), dialog, last job seen.
    pub pool_free: Option<Vec<crate::storage::FreeDisk>>,
    pub pools_loading: bool,
    pub pool_dialog: Option<PoolDialog>,
    pub pool_seen_done: u32,
    pub sense: Option<crate::storage::SenseSettings>,
    pub sense_status: crate::storage::SenseShared,
    pub sense_error: bool,
    pub un_pick: std::collections::BTreeSet<String>,
    pub un_running: bool,
    pub un_results: Vec<system::UninstallOutcome>,
}

// ---------------- Performance Optimizer ----------------

pub fn perf_page(app: &mut App, ui: &mut Ui) {
    w::heading(ui, "Performance Optimizer");
    w::sub(ui, "See which apps use the most of your PC right now, and put startup programs to sleep so Windows starts faster.");
    ui.add_space(12.0);

    // Heaviest running apps (CPU + memory), refreshed on demand.
    if app.heavy.is_none() && !app.heavy_loading {
        app.heavy_loading = true;
        app.spawn(|| Msg::Heavy(system::heavy_apps()));
    }
    let mut close: Option<String> = None;
    let startup_names: Vec<String> = app
        .startup
        .as_ref()
        .map(|s| s.iter().map(|i| i.command.to_lowercase()).collect())
        .unwrap_or_default();
    w::card(ui, |ui| {
        ui.horizontal(|ui| {
            ui.label(RichText::new("Apps using the most right now").font(bold(15.0)));
            ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                if w::small(ui, "Refresh", false).clicked() && !app.heavy_loading {
                    app.heavy_loading = true;
                    app.spawn(|| Msg::Heavy(system::heavy_apps()));
                }
            });
        });
        ui.add_space(4.0);
        match &app.heavy {
            None => {
                ui.label(RichText::new("Measuring…").font(regular(13.0)).color(MID_GREY()));
            }
            Some(list) if list.is_empty() => {
                ui.label(RichText::new("Couldn't read running apps.").font(regular(13.0)).color(MID_GREY()));
            }
            Some(list) => {
                let wcol = ui.available_width() - 8.0;
                let name_w = (wcol - 8.0 - 64.0 - 84.0 - 84.0 - 96.0 - 70.0).max(120.0);
                header_row(ui, &[("App", name_w), ("CPU", 64.0), ("Memory", 84.0), ("Impact", 84.0), ("", 96.0), ("", 70.0)]);
                let max_score = list.iter().map(|a| a.score()).fold(0.1_f32, f32::max);
                for a in list {
                    ui.horizontal(|ui| {
                        ui.add_space(8.0);
                        let starts = startup_names.iter().any(|c| c.contains(&format!("{}.exe", a.name.to_lowercase())));
                        let mut label = if a.processes > 1 { format!("{} ({} processes)", a.name, a.processes) } else { a.name.clone() };
                        if starts {
                            label += " · starts with Windows";
                        }
                        cell(ui, name_w, &label, regular(13.0), TEXT());
                        cell(ui, 64.0, &format!("{:.1}%", a.cpu), regular(12.5), TEXT());
                        cell(ui, 84.0, &format!("{:.0} MB", a.mem_mb), regular(12.5), TEXT());
                        let (fg, bg) = match a.impact() {
                            "High" => (WHITE, RED()),
                            "Medium" => (WHITE, ORANGE()),
                            _ => (ACCENT_TEXT(), LIGHT_BLUE()),
                        };
                        // Fixed-width columns so every row lines up.
                        ui.allocate_ui_with_layout(vec2(84.0, 24.0), Layout::left_to_right(Align::Center), |ui| {
                            ui.set_min_width(84.0);
                            w::chip(ui, a.impact(), fg, bg);
                        });
                        let (bar_area, _) = ui.allocate_exact_size(vec2(96.0, 24.0), Sense::hover());
                        let bar = Rect::from_min_size(pos2(bar_area.left(), bar_area.center().y - 3.0), vec2(84.0, 6.0));
                        ui.painter().rect_filled(bar, Rounding::same(3.0), LIGHT_GREY());
                        let mut f = bar;
                        f.set_width(bar.width() * (a.score() / max_score).clamp(0.02, 1.0));
                        ui.painter().rect_filled(f, Rounding::same(3.0), SELECTED());
                        if !system::is_system_process(&a.name) && w::small(ui, "Close", false).on_hover_text("Ask the app to close (it can ask you to save first)").clicked() {
                            close = Some(a.name.clone());
                        }
                    });
                }
            }
        }
    });
    if let Some(name) = close {
        app.close_target = Some(name.clone());
        app.ask("Close app", &format!("Ask {name} to close? It may ask you to save your work first."), "Close", Pending::CloseApp);
    }
    ui.add_space(14.0);
    ui.label(RichText::new("Startup programs").font(bold(16.0)));
    ui.add_space(6.0);
    let Some(items) = app.startup.clone() else {
        w::busy(ui, 300.0);
        return;
    };
    let active = items.iter().filter(|i| i.enabled).count();
    ui.horizontal(|ui| {
        w::chip(ui, &format!("{active} active"), WHITE, SELECTED());
        w::chip(ui, &format!("{} sleeping", items.len() - active), TEXT(), LIGHT_BLUE());
        ui.add_space(10.0);
        w::check(ui, &mut app.perf.filter_sleeping, "Show sleeping programs only", regular(13.0));
    });
    ui.add_space(10.0);
    let mut changed = false;
    let mut message: Option<&'static str> = None;
    for item in items.iter().filter(|i| !app.perf.filter_sleeping || !i.enabled) {
        w::card(ui, |ui| {
            ui.horizontal(|ui| {
                let (r, _) = ui.allocate_exact_size(vec2(36.0, 36.0), Sense::hover());
                let (fg, bg) = if item.enabled { (SELECTED(), LIGHT_BLUE()) } else { (MID_GREY(), LIGHT_GREY()) };
                ui.painter().rect_filled(r, Rounding::same(8.0), bg);
                crate::icons::rocket(ui.painter(), r.center(), 22.0, fg, bg);
                ui.add_space(6.0);
                ui.vertical(|ui| {
                    ui.label(RichText::new(&item.name).font(bold(14.5)));
                    let cmd: String = item.command.chars().take(90).collect();
                    ui.label(RichText::new(format!("{} · {}", item.source, cmd)).font(regular(11.5)).color(MID_GREY()));
                });
                ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                    let mut on = item.enabled;
                    if w::toggle(ui, &mut on) {
                        if system::set_startup_enabled(item, on) {
                            changed = true;
                        } else {
                            message = Some(if item.needs_admin { "This program is set up for all users — run Flash Cleaner as administrator to change it" } else { "Couldn't change this program" });
                        }
                    }
                    let (t, c) = if item.enabled { ("Active", GREEN()) } else { ("Sleeping", MID_GREY()) };
                    ui.label(RichText::new(t).font(regular(13.0)).color(c));
                });
            });
        });
        ui.add_space(6.0);
    }
    if items.is_empty() {
        w::body(ui, "No programs start with Windows.");
    }
    if let Some(m) = message {
        app.toast(m);
    }
    if changed {
        app.startup = Some(system::startup_items());
    }
}

// ---------------- Driver Updater ----------------

#[derive(Default)]
pub struct DrvState {
    pub picked: std::collections::BTreeSet<String>,
    pub installing: bool,
    pub message: Option<(String, bool)>,
    pub reboot: bool,
    pub last_scan: Option<String>,
    /// Drivers that didn't install: (title, plain reason).
    pub failures: Vec<(String, String)>,
    /// Every device and its driver (problem devices, maker links).
    pub inventory: Option<crate::drivers_local::Inventory>,
    /// Driver folder: the chosen folder, its scan, ticks (by .inf path), progress and results.
    pub folder: Option<String>,
    pub folder_scan: Option<crate::drivers_local::FolderScan>,
    pub scanning_folder: bool,
    pub picked_local: std::collections::BTreeSet<PathBuf>,
    pub local_installing: bool,
    pub local_message: Option<(String, bool)>,
    pub local_failures: Vec<(String, String)>,
}

// ---------------- Driver Updater: other safe sources (Snappy Driver Installer's approach) ----------------

pub fn driver_folder_picked(app: &mut App, p: Option<String>) {
    let Some(folder) = p else {
        app.drv.scanning_folder = false;
        return;
    };
    app.drv.folder = Some(folder.clone());
    app.drv.folder_scan = None;
    app.drv.picked_local.clear();
    app.drv.local_message = None;
    app.drv.local_failures.clear();
    app.drv.scanning_folder = true;
    app.spawn(move || Msg::DriverFolderScanned(crate::drivers_local::scan_folder(&folder)));
}

pub fn driver_folder_scanned(app: &mut App, scan: crate::drivers_local::FolderScan) {
    app.drv.scanning_folder = false;
    // Tick the recommended, installable ones (SDIO selects better/newer drivers by default).
    app.drv.picked_local = scan.candidates.iter().filter(|c| c.verdict.recommended() && c.installable()).map(|c| c.inf.clone()).collect();
    app.drv.folder_scan = Some(scan);
}

pub fn start_local_driver_install(app: &mut App) {
    let infs: Vec<PathBuf> = app.drv.picked_local.iter().cloned().collect();
    if infs.is_empty() {
        return;
    }
    // The packages those devices use now, copied out before anything changes.
    let current: Vec<String> = app.drv.folder_scan.as_ref().map(|s| s.candidates.iter().filter(|c| infs.contains(&c.inf)).map(|c| c.current_inf.clone()).collect()).unwrap_or_default();
    app.drv.local_installing = true;
    app.drv.local_message = None;
    app.drv.local_failures.clear();
    app.spawn(move || Msg::LocalDriversInstalled(crate::drivers_local::install(&infs, &current)));
}

pub fn local_drivers_installed(app: &mut App, rep: crate::drivers_local::LocalInstallReport) {
    app.drv.local_installing = false;
    if rep.cancelled && rep.results.is_empty() {
        app.drv.local_message = Some(("Nothing was installed — the permission prompt was cancelled.".into(), false));
        return;
    }
    let ok = rep.results.iter().filter(|r| r.ok()).count();
    let kept = rep.results.iter().filter(|r| r.not_needed()).count();
    let failed = rep.results.len() - ok - kept;
    let name_of = |inf: &PathBuf| -> String {
        app.drv.folder_scan.as_ref().and_then(|s| s.candidates.iter().find(|c| &c.inf == inf)).map(|c| format!("{} — {}", c.device, c.desc)).unwrap_or_else(|| inf.display().to_string())
    };
    app.drv.local_failures = rep.results.iter().filter(|r| !r.ok()).map(|r| (name_of(&r.inf), r.reason())).collect();
    let mut msg = format!("{ok} driver(s) installed");
    if let Some((n, _)) = &rep.backup {
        if *n > 0 {
            msg += &format!(" · {n} current driver(s) backed up");
        }
    }
    match rep.restore_point {
        Some(true) => msg += " · restore point made first",
        Some(false) => msg += " · a restore point couldn't be made (System Protection may be off)",
        None => {}
    }
    if kept > 0 {
        msg += &format!(" · {kept} kept the current driver");
    }
    if failed > 0 {
        msg += &format!(" · {failed} failed (reasons below)");
    }
    if rep.reboot {
        msg += " · restart your PC to finish";
        app.drv.reboot = true;
    }
    app.drv.local_message = Some((msg.clone(), failed == 0));
    app.toast(msg);
    app.drv.picked_local.clear();
    // Refresh the lists so the new versions show.
    if let Some(folder) = app.drv.folder.clone() {
        app.drv.scanning_folder = true;
        app.spawn(move || Msg::DriverFolderScanned(crate::drivers_local::scan_folder(&folder)));
    }
    app.drivers = None;
    app.spawn(|| Msg::Drivers(system::drivers()));
    app.spawn(|| Msg::DeviceInventory(crate::drivers_local::inventory()));
}

/// Devices with problems, the makers' own driver pages, and installing from a driver folder.
fn other_driver_sources(app: &mut App, ui: &mut Ui) {
    let mut ask_local: Option<usize> = None;
    let mut restart = false;
    if let Some(inv) = app.drv.inventory.clone() {
        let problems = crate::drivers_local::problem_devices(&inv);
        if !problems.is_empty() {
            ui.add_space(16.0);
            ui.label(RichText::new(format!("Devices that need attention ({})", problems.len())).font(bold(16.0)));
            ui.add_space(4.0);
            w::card(ui, |ui| {
                for d in problems {
                    ui.horizontal(|ui| {
                        let wcol = ui.available_width();
                        cell(ui, (wcol * 0.55).max(160.0), if d.name.is_empty() { &d.instance_id } else { &d.name }, bold(13.0), TEXT());
                        let color = if d.problem == 28 { RED() } else { ORANGE() };
                        ui.label(RichText::new(d.problem_text().unwrap_or_default()).font(regular(12.5)).color(color));
                    });
                }
                ui.add_space(4.0);
                ui.label(RichText::new("Windows Update above is checked for these too. If it has nothing, get the driver from the maker (links below) and install it from a driver folder.").font(regular(12.5)).color(MID_GREY()));
            });
        }
        let makers = crate::drivers_local::maker_sources(&inv);
        if !makers.is_empty() {
            ui.add_space(16.0);
            ui.label(RichText::new("From the device makers").font(bold(16.0)));
            ui.label(RichText::new("Often newer than Windows Update. These are the makers' official pages and tools — download only from them.").font(regular(12.5)).color(MID_GREY()));
            ui.add_space(4.0);
            w::card(ui, |ui| {
                for m in &makers {
                    ui.horizontal(|ui| {
                        ui.label(RichText::new(&m.title).font(bold(13.0)));
                        ui.label(RichText::new(&m.detail).font(regular(12.5)).color(MID_GREY()));
                    });
                    if w::link(ui, m.url, 12.5).clicked() {
                        system::open_url(m.url);
                    }
                    ui.add_space(6.0);
                }
            });
        }
    }

    ui.add_space(16.0);
    ui.label(RichText::new("Install from a driver folder").font(bold(16.0)));
    ui.label(
        RichText::new("Choose a folder with drivers — for example one downloaded from the maker and unzipped. Flash Cleaner matches every driver in it to your devices the way Windows ranks drivers, offers only better or newer ones, checks each one's digital signature, and makes a restore point before installing.")
            .font(regular(12.5))
            .color(MID_GREY()),
    );
    ui.add_space(6.0);
    ui.horizontal(|ui| {
        let busy = app.drv.scanning_folder || app.drv.local_installing;
        if w::small(ui, if app.drv.folder.is_some() { "Choose another folder…" } else { "Choose folder…" }, true).clicked() && !busy {
            app.drv.scanning_folder = true;
            app.spawn(|| Msg::DriverFolderPicked(crate::drivers_local::pick_folder()));
        }
        if let Some(f) = &app.drv.folder {
            if w::small(ui, "Scan again", false).clicked() && !busy {
                let f2 = f.clone();
                app.drv.scanning_folder = true;
                app.spawn(move || Msg::DriverFolderScanned(crate::drivers_local::scan_folder(&f2)));
            }
            ui.label(RichText::new(f).font(regular(12.5)).color(MID_GREY()));
        }
    });
    ui.add_space(6.0);
    if let Some((msg, ok)) = app.drv.local_message.clone() {
        ui.horizontal_wrapped(|ui| {
            ui.label(RichText::new(msg).font(bold(13.5)).color(if ok { GREEN() } else { RED() }));
            if app.drv.reboot && w::small(ui, "Restart now", true).clicked() {
                restart = true;
            }
        });
        if !app.drv.local_failures.is_empty() {
            w::card(ui, |ui| {
                for (title, reason) in &app.drv.local_failures {
                    ui.label(RichText::new(title).font(bold(12.5)));
                    ui.label(RichText::new(reason).font(regular(12.5)).color(MID_GREY()));
                    ui.add_space(4.0);
                }
            });
        }
        ui.add_space(6.0);
    }
    if app.drv.local_installing {
        ui.label(RichText::new("Making a restore point and installing… devices may flicker or reconnect.").font(regular(13.0)).color(MID_GREY()));
        w::busy(ui, 300.0);
    } else if app.drv.scanning_folder {
        ui.label(RichText::new("Reading drivers and matching them to your devices…").font(regular(13.0)).color(MID_GREY()));
        w::busy(ui, 300.0);
    } else if let Some(scan) = app.drv.folder_scan.clone() {
        if let Some(e) = &scan.error {
            ui.label(RichText::new(e).font(regular(13.0)).color(RED()));
        } else if scan.candidates.is_empty() {
            w::card(ui, |ui| {
                ui.label(RichText::new("Nothing better or newer in this folder").font(bold(15.0)).color(GREEN()));
                ui.label(RichText::new(format!("{} driver files read, {} made for this version of Windows.", scan.infs_read, scan.infs_for_pc)).font(regular(12.5)).color(MID_GREY()));
            });
        } else {
            ui.horizontal(|ui| {
                ui.label(RichText::new(format!("{} driver(s) fit your devices · {} files read", scan.candidates.len(), scan.infs_read)).font(bold(14.0)));
                ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                    let n = app.drv.picked_local.len();
                    if w::small(ui, &format!("Install selected ({n})"), true).clicked() && n > 0 {
                        ask_local = Some(n);
                    }
                });
            });
            ui.add_space(4.0);
            let wcol = ui.available_width();
            let dev_w = (wcol - 26.0 - 150.0 - 150.0 - 130.0 - 150.0 - 40.0).max(160.0);
            header_row(ui, &[("", 26.0), ("Device", dev_w), ("Installed", 150.0), ("In folder", 150.0), ("Result", 130.0), ("Signed by", 150.0)]);
            for c in &scan.candidates {
                ui.horizontal(|ui| {
                    ui.add_space(8.0);
                    let mut on = app.drv.picked_local.contains(&c.inf);
                    if c.installable() {
                        if w::check(ui, &mut on, "", regular(13.0)) {
                            if on {
                                app.drv.picked_local.insert(c.inf.clone());
                            } else {
                                app.drv.picked_local.remove(&c.inf);
                            }
                        }
                    } else {
                        ui.add_space(22.0);
                    }
                    cell(ui, dev_w, &c.device, regular(13.0), TEXT());
                    cell(ui, 150.0, &c.current, regular(12.5), MID_GREY());
                    cell(ui, 150.0, &format!("{} ({})", c.ver.version_text(), c.ver.date_text()), regular(12.5), TEXT());
                    let vc = if c.verdict.recommended() { GREEN() } else { ORANGE() };
                    cell(ui, 130.0, c.verdict.text(), bold(12.5), vc);
                    match (&c.signer, &c.blocked) {
                        (_, Some(why)) => cell(ui, 150.0, why, regular(12.5), RED()),
                        (Some(s), None) => cell(ui, 150.0, s, regular(12.5), MID_GREY()),
                        _ => cell(ui, 150.0, "", regular(12.5), MID_GREY()),
                    }
                });
            }
        }
    }
    if let Some(n) = ask_local {
        app.ask(
            "Install drivers",
            &format!("Install {n} driver(s) from this folder? Flash Cleaner makes a restore point first, then Windows installs each one (it asks for permission once). Devices may briefly disconnect."),
            "Install",
            Pending::InstallLocalDrivers,
        );
    }
    if restart {
        app.ask("Restart", "Restart your PC in 30 seconds to finish installing drivers? Save your work first.", "Restart", Pending::Restart);
    }
}

pub fn start_driver_install(app: &mut App) {
    let ids: Vec<String> = app.drv.picked.iter().cloned().collect();
    if ids.is_empty() {
        return;
    }
    app.drv.installing = true;
    app.drv.message = None;
    app.drv.failures.clear();
    app.spawn(move || Msg::DriversInstalled(system::install_and_verify_drivers(&ids)));
}

pub fn drivers_installed(app: &mut App, rep: system::DriverInstallReport) {
    app.drv.installing = false;
    if rep.cancelled {
        app.drv.message = Some(("Nothing was installed — the permission prompt was cancelled or Windows Update stopped.".into(), false));
        return;
    }
    // Windows Update result codes: 2 succeeded, 3 succeeded with errors, 4 failed, 5 aborted.
    // "Not needed" codes (device absent / better driver already in use) aren't failures.
    let not_needed = |hr: u32| hr == 0x8024_0017 || hr == 0x8007_0103;
    let ok = rep.results.iter().filter(|r| r.ok()).count();
    let skipped = rep.results.iter().filter(|r| !r.ok() && not_needed(r.hresult)).count();
    let title_of = |id: &str| -> String {
        app.driver_updates.as_ref().and_then(|u| u.as_ref()).and_then(|l| l.iter().find(|u| u.id == id)).map(|u| u.title.clone()).unwrap_or_else(|| id.to_string())
    };
    let failures: Vec<(String, String)> = rep.results.iter().filter(|r| !r.ok()).map(|r| (title_of(&r.id), system::wu_reason(r.hresult, &r.phase))).collect();
    let failed = rep.results.len() - ok - skipped;
    let verified = ok.saturating_sub(rep.unverified);
    let mut msg = format!("Update complete: {verified} driver update(s) installed and verified");
    if rep.restore_point == Some(true) {
        msg += " · restore point made first";
    }
    if let Some((n, _)) = &rep.backup {
        if *n > 0 {
            msg += &format!(" · {n} current driver(s) backed up");
        }
    }
    if rep.unverified > 0 {
        msg += &format!(" · {} still pending (may need a restart)", rep.unverified);
    }
    if skipped > 0 {
        msg += &format!(" · {skipped} not needed on this PC");
    }
    if failed > 0 {
        msg += &format!(" · {failed} couldn't be installed (reasons below)");
    }
    if rep.pending_restart && failed > 0 {
        msg += " · Windows had a restart waiting — restarting first often fixes this";
    }
    if let Some(e) = &rep.error {
        msg += &format!(" · Windows Update stopped: {e}");
    }
    if rep.reboot {
        msg += " · restart your PC to finish";
    }
    app.drv.failures = failures;
    app.drv.reboot = rep.reboot;
    app.drv.message = Some((msg.clone(), failed == 0));
    app.drv.picked.clear();
    app.toast(msg);
    if let Some(after) = rep.after {
        app.driver_updates = Some(Some(after));
        app.drv.last_scan = Some(system::local_time_text());
    }
    app.drivers = None;
    app.spawn(|| Msg::Drivers(system::drivers()));
}

pub fn drivers_page(app: &mut App, ui: &mut Ui) {
    w::heading(ui, "Driver Updater");
    w::sub(ui, "Driver updates come from Windows Update, the device makers, or a driver folder you choose — all signed, with a restore point before installing.");
    ui.add_space(10.0);
    let mut ask: Option<usize> = None;
    let mut restart = false;
    ui.horizontal(|ui| {
        if w::small(ui, "Scan again", true).clicked() && !app.drv.installing {
            app.load_drivers();
        }
        if let Some(t) = &app.drv.last_scan {
            ui.label(RichText::new(format!("Last scan: {t}")).font(regular(12.5)).color(MID_GREY()));
        }
        ui.add_space(10.0);
        let bdir = crate::drivers_local::backup_dir();
        if w::link(ui, "Driver backups", 12.5)
            .on_hover_text("The drivers each update replaced. To go back to one: Device Manager › right-click the device › Update driver › Browse my computer › pick the backup folder.")
            .clicked()
        {
            let _ = std::fs::create_dir_all(&bdir);
            system::open_in_explorer(&bdir.to_string_lossy());
        }
    });
    ui.add_space(10.0);
    if let Some((msg, ok)) = app.drv.message.clone() {
        ui.horizontal_wrapped(|ui| {
            ui.label(RichText::new(msg).font(bold(13.5)).color(if ok { GREEN() } else { RED() }));
            if app.drv.reboot && w::small(ui, "Restart now", true).clicked() {
                restart = true;
            }
        });
        if !app.drv.failures.is_empty() {
            ui.add_space(6.0);
            w::card(ui, |ui| {
                ui.label(RichText::new("Why some drivers weren't updated").font(bold(14.0)));
                ui.add_space(4.0);
                for (title, reason) in &app.drv.failures {
                    ui.label(RichText::new(title).font(bold(12.5)));
                    ui.label(RichText::new(reason).font(regular(12.5)).color(MID_GREY()));
                    ui.add_space(4.0);
                }
            });
        }
        ui.add_space(8.0);
    }
    ui.label(RichText::new("Available driver updates").font(bold(16.0)));
    ui.add_space(4.0);
    if app.drv.installing {
        ui.label(RichText::new("Downloading, installing and verifying… this can take a few minutes.").font(regular(13.0)).color(MID_GREY()));
        w::busy(ui, 300.0);
    } else {
        match app.driver_updates.clone() {
            None => {
                ui.label(RichText::new("Checking Windows Update for driver updates…").font(regular(13.0)).color(MID_GREY()));
                w::busy(ui, 300.0);
            }
            Some(None) => {
                w::card(ui, |ui| {
                    ui.label(RichText::new("Couldn't reach Windows Update").font(bold(15.0)));
                    w::body(ui, "Check your internet connection, then press Scan again.");
                });
            }
            Some(Some(list)) if list.is_empty() => {
                w::card(ui, |ui| {
                    ui.label(RichText::new("All your drivers are up to date").font(bold(15.0)).color(GREEN()));
                });
            }
            Some(Some(list)) => {
                ui.horizontal(|ui| {
                    let mut all = list.iter().all(|u| app.drv.picked.contains(&u.id));
                    if w::check(ui, &mut all, &format!("{} driver updates found", list.len()), bold(14.0)) {
                        app.drv.picked.clear();
                        if all {
                            app.drv.picked.extend(list.iter().map(|u| u.id.clone()));
                        }
                    }
                    ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                        let n = app.drv.picked.len();
                        if w::small(ui, &format!("Update selected ({n})"), true).clicked() && n > 0 {
                            ask = Some(n);
                        }
                    });
                });
                ui.add_space(4.0);
                let wcol = ui.available_width();
                let title_w = (wcol - 26.0 - 150.0 - 90.0 - 70.0 - 100.0 - 40.0).max(160.0);
                header_row(ui, &[("", 26.0), ("Driver", title_w), ("Maker", 150.0), ("Date", 90.0), ("Size", 70.0), ("", 100.0)]);
                for u in &list {
                    ui.horizontal(|ui| {
                        ui.add_space(8.0);
                        let mut on = app.drv.picked.contains(&u.id);
                        if w::check(ui, &mut on, "", regular(13.0)) {
                            if on {
                                app.drv.picked.insert(u.id.clone());
                            } else {
                                app.drv.picked.remove(&u.id);
                            }
                        }
                        cell(ui, title_w, &u.title, regular(13.0), TEXT());
                        cell(ui, 150.0, &u.maker, regular(12.5), MID_GREY());
                        cell(ui, 90.0, &u.date, regular(12.5), MID_GREY());
                        cell(ui, 70.0, &format!("{:.1} MB", u.size_mb), regular(12.5), MID_GREY());
                        if w::small(ui, "Update", false).clicked() {
                            app.drv.picked.clear();
                            app.drv.picked.insert(u.id.clone());
                            ask = Some(1);
                        }
                    });
                }
            }
        }
    }
    if let Some(n) = ask {
        app.ask("Update drivers", &format!("Install {n} driver update(s) from Windows Update? A restore point is made first. Windows will ask for permission, and some devices may briefly stop while they update."), "Update", Pending::InstallDrivers);
    }
    if restart {
        app.ask("Restart", "Restart your PC in 30 seconds to finish installing drivers? Save your work first.", "Restart", Pending::Restart);
    }

    other_driver_sources(app, ui);

    ui.add_space(16.0);
    let Some(list) = app.drivers.clone() else { return };
    let old = list.iter().filter(|d| d.years_old > OLD_DRIVER_YEARS).count();
    egui::CollapsingHeader::new(RichText::new(format!("Installed drivers ({} · {} older than {} years)", list.len(), old, OLD_DRIVER_YEARS as u32)).font(bold(14.0)))
        .id_salt("installed_drivers")
        .default_open(false)
        .show(ui, |ui| {
            let wcol = ui.available_width();
            let dev_w = (wcol - 150.0 - 130.0 - 90.0 - 110.0 - 30.0).max(160.0);
            header_row(ui, &[("Device", dev_w), ("Maker", 150.0), ("Version", 130.0), ("Date", 90.0), ("", 100.0)]);
            for d in &list {
                ui.horizontal(|ui| {
                    ui.add_space(8.0);
                    cell(ui, dev_w, &d.device, regular(13.0), TEXT());
                    cell(ui, 150.0, &d.maker, regular(12.5), MID_GREY());
                    cell(ui, 130.0, &d.version, regular(12.5), MID_GREY());
                    cell(ui, 90.0, &d.date, regular(12.5), MID_GREY());
                    if d.years_old > OLD_DRIVER_YEARS {
                        w::chip(ui, &format!("{} yrs old", d.years_old as u32), WHITE, ORANGE());
                    }
                });
            }
        });
}
// ---------------- Software Updater ----------------

pub fn software_page(app: &mut App, ui: &mut Ui) {
    w::heading(ui, "Software Updater");
    w::sub(ui, "Outdated programs can cause security risks. Updates come from Windows Package Manager (winget).");
    ui.add_space(10.0);
    let mut update_one: Option<(String, bool)> = None;
    if w::small(ui, "Scan again", true).clicked() {
        app.upgrades = None;
        app.load_upgrades();
    }
    ui.add_space(10.0);
    match app.upgrades.clone() {
        None => {
            ui.label("Checking for updates…");
            w::busy(ui, 300.0);
        }
        Some(None) => {
            w::card(ui, |ui| {
                ui.label(RichText::new("Windows Package Manager isn't available").font(bold(15.0)));
                w::body(ui, "Install \"App Installer\" from the Microsoft Store to check for software updates.");
                if w::link(ui, "Open App Installer in the Store", 13.0).clicked() {
                    system::open_url("ms-windows-store://pdp/?productid=9NBLGGH4NNS1");
                }
            });
        }
        Some(Some(list)) => {
            if list.is_empty() {
                w::card(ui, |ui| {
                    ui.label(RichText::new("All your programs are up to date").font(bold(15.0)).color(GREEN()));
                });
            } else {
                let mut ask_n = 0;
                ui.horizontal(|ui| {
                    let mut all = list.iter().all(|u| app.soft.picked.contains(&u.id));
                    if w::check(ui, &mut all, &format!("{} programs can be updated", list.len()), bold(14.0)) {
                        app.soft.picked.clear();
                        if all {
                            app.soft.picked.extend(list.iter().map(|u| u.id.clone()));
                        }
                    }
                    ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                        let n = app.soft.picked.len();
                        if w::small(ui, &format!("Update selected ({n})"), true).clicked() && n > 0 {
                            ask_n = n;
                        }
                    });
                });
                if ask_n > 0 {
                    app.ask("Update programs", &format!("{ask_n} programs will be updated. Some may close while they update."), "Update", Pending::UpdateSelected);
                }
                ui.add_space(6.0);
                let wcol = ui.available_width();
                let name_w = (wcol - 26.0 - 110.0 - 110.0 - 200.0).max(140.0);
                header_row(ui, &[("", 26.0), ("Program", name_w), ("Installed", 110.0), ("Available", 110.0), ("", 200.0)]);
                for u in &list {
                    ui.horizontal(|ui| {
                        ui.add_space(8.0);
                        let mut on = app.soft.picked.contains(&u.id);
                        if w::check(ui, &mut on, "", regular(13.0)) {
                            if on {
                                app.soft.picked.insert(u.id.clone());
                            } else {
                                app.soft.picked.remove(&u.id);
                            }
                        }
                        cell(ui, name_w, &u.name, regular(13.0), TEXT());
                        cell(ui, 110.0, &u.current, regular(12.5), MID_GREY());
                        cell(ui, 110.0, &u.available, regular(12.5), TEXT());
                        if app.soft.running.contains(&u.id) {
                            ui.spinner();
                            ui.label(RichText::new("Updating…").font(regular(12.0)).color(MID_GREY()));
                        } else if app.soft.done.get(&u.id) == Some(&false) {
                            if w::small(ui, "Retry", false).clicked() {
                                update_one = Some((u.id.clone(), false));
                            }
                            if w::small(ui, "Update with installer", false).on_hover_text("Shows the program's own installer window — use this when a silent update fails").clicked() {
                                update_one = Some((u.id.clone(), true));
                            }
                        } else if w::small(ui, "Update", false).clicked() {
                            update_one = Some((u.id.clone(), false));
                        }
                    });
                    if let Some(reason) = app.soft.reasons.get(&u.id) {
                        let failed = app.soft.done.get(&u.id) == Some(&false);
                        ui.horizontal(|ui| {
                            ui.add_space(34.0);
                            ui.label(RichText::new(format!("{} {}", if failed { "Couldn't update:" } else { "Note:" }, reason)).font(regular(12.0)).color(if failed { RED() } else { MID_GREY() }));
                        });
                    }
                }
            }
            let done_ok: Vec<String> = app.soft.done.iter().filter(|x| *x.1).map(|x| x.0.clone()).collect();
            if !done_ok.is_empty() {
                ui.add_space(10.0);
                ui.label(RichText::new(format!("Updated: {}", done_ok.join(", "))).font(regular(12.5)).color(GREEN()));
            }
        }
    }
    if let Some((id, interactive)) = update_one {
        crate::pages::start_updates(app, vec![id], interactive);
    }
}

// ---------------- Tools ----------------

const TOOLS: [&str; 11] = ["Uninstall", "Registry Cleaner", "Startup", "Disk Analyzer", "Duplicate Finder", "Drive Wiper", "Repair Windows", "Storage Space", "Manage Pools", "System Restore", "Windows Clean-up"];
pub const TOOL_STORAGE: usize = 7;
pub const TOOL_POOLS: usize = 8;
pub const TOOL_RESTORE: usize = 9;
pub const TOOL_WINCLEANUP: usize = 10;

fn submenu(tab: &mut usize, ui: &mut Ui, rect: Rect, items: &[&str]) -> Rect {
    let left = Rect::from_min_size(rect.min, vec2(160.0, rect.height()));
    ui.painter().rect_filled(left, Rounding::ZERO, PANEL());
    ui.painter().line_segment([pos2(left.right(), left.top()), pos2(left.right(), left.bottom())], Stroke::new(1.0, LINE_GREY()));
    for (i, name) in items.iter().enumerate() {
        let r = Rect::from_min_size(pos2(left.left(), left.top() + 10.0 + i as f32 * 40.0), vec2(left.width(), 40.0));
        let resp = ui.interact(r, ui.id().with(("sub", *name)), Sense::click()).on_hover_cursor(egui::CursorIcon::PointingHand);
        let sel = *tab == i;
        if sel {
            let pill = r.shrink2(vec2(8.0, 3.0));
            ui.painter().rect_filled(pill, Rounding::same(RADIUS), LIGHT_BLUE());
            ui.painter().rect_filled(Rect::from_center_size(pos2(pill.left() + 4.0, pill.center().y), vec2(3.0, 18.0)), Rounding::same(1.5), SELECTED());
        } else if resp.hovered() {
            ui.painter().rect_filled(r.shrink2(vec2(8.0, 3.0)), Rounding::same(RADIUS), LIGHT_GREY());
        }
        ui.painter().text(pos2(r.left() + 20.0, r.center().y), Align2::LEFT_CENTER, *name, if sel { bold(14.0) } else { regular(14.0) }, TEXT());
        if resp.clicked() {
            *tab = i;
        }
    }
    Rect::from_min_max(pos2(left.right(), rect.top()), rect.max)
}

pub fn tools_page(app: &mut App, ui: &mut Ui, rect: Rect) {
    let mut tab = app.tools.tab;
    let content = submenu(&mut tab, ui, rect, &TOOLS);
    if tab != app.tools.tab {
        app.tools.tab = tab;
        app.tools.selected = None;
        app.tools.search.clear();
    }
    match app.tools.tab {
        0 => padded(ui, content, |ui| uninstall_tool(app, ui)),
        1 => padded(ui, content, |ui| registry_tool(app, ui)),
        2 => padded(ui, content, |ui| startup_tool(app, ui)),
        3 => padded(ui, content, |ui| disk_tool(app, ui)),
        4 => padded(ui, content, |ui| dup_tool(app, ui)),
        5 => padded(ui, content, |ui| wiper_tool(app, ui)),
        6 => padded(ui, content, |ui| repair_tool(app, ui)),
        TOOL_POOLS => padded(ui, content, |ui| pools_tool(app, ui)),
        TOOL_RESTORE => padded(ui, content, |ui| restore_tool(app, ui)),
        TOOL_WINCLEANUP => padded(ui, content, |ui| wincleanup_tool(app, ui)),
        _ => padded(ui, content, |ui| storage_tool(app, ui)),
    }
}

pub struct WipeUi {
    /// After wiping an SSD, tell it to erase the freed blocks (TRIM).
    pub trim: bool,
    pub entire: bool,
    pub method: WipeMethod,
    pub mft: bool,
    pub picked: std::collections::BTreeSet<char>,
    pub understood: bool,
    pub drives: Option<Vec<crate::wiper::DriveInfo>>,
    pub status: crate::wiper::Shared,
    pub cancel: std::sync::Arc<std::sync::atomic::AtomicBool>,
}

impl Default for WipeUi {
    fn default() -> Self {
        WipeUi {
            trim: true,
            entire: false,
            method: WipeMethod::Simple,
            // WipeMFTFreeSpace defaults to on in the original.
            mft: true,
            picked: Default::default(),
            understood: false,
            drives: None,
            status: Default::default(),
            cancel: Default::default(),
        }
    }
}

pub fn start_wipe(app: &mut App) {
    use std::sync::atomic::Ordering;
    let w = &mut app.tools.wipe;
    let Some(drives) = w.drives.clone() else { return };
    let targets: Vec<crate::wiper::DriveInfo> = drives.into_iter().filter(|d| w.picked.contains(&d.letter) && !(w.entire && d.protected)).collect();
    if targets.is_empty() {
        return;
    }
    let (entire, passes, mft, method, trim) = (w.entire, w.method.passes(), w.mft, w.method, w.trim);
    let ssds = ssd_letters(app);
    let w = &mut app.tools.wipe;
    w.cancel.store(false, Ordering::Relaxed);
    if let Ok(mut s) = w.status.lock() {
        *s = crate::wiper::WipeStatus { running: true, passes, ..Default::default() };
    }
    let status = w.status.clone();
    let cancel = w.cancel.clone();
    let ctx = app.ctx.clone();
    std::thread::spawn(move || {
        let mut lines = Vec::new();
        let mut ok_all = true;
        for d in &targets {
            if cancel.load(Ordering::Relaxed) {
                break;
            }
            let ssd = ssds.contains(&d.letter);
            let res = if entire {
                // Every sector of the volume, written directly (VeraCrypt-style), then formatted.
                crate::rawwipe::run(d, method, ssd && trim, &status, &cancel)
            } else {
                crate::wiper::wipe_free_space(d.letter, method, mft, &status, &cancel).and_then(|_| {
                    if ssd && trim {
                        if let Ok(mut s) = status.lock() {
                            s.phase = "Telling the SSD to erase the freed blocks (TRIM)".into();
                            s.total = 0;
                        }
                        // NIST SP 800-88: on flash, let the drive itself erase what was freed.
                        let _ = crate::system::run_admin_script("fc_retrim", &format!("Optimize-Volume -DriveLetter {} -ReTrim -ErrorAction Stop\n'OK' | Out-File -Encoding utf8 $out", d.letter));
                    }
                    Ok(())
                })
            };
            match res {
                Ok(_) => lines.push(format!("{}: {} with {} pass{} ({})", d.letter, if entire { "entire drive erased" } else { "free space wiped" }, passes, if passes == 1 { "" } else { "es" }, method.label())),
                Err(e) => {
                    ok_all = false;
                    lines.push(format!("{}: not finished — {}", d.letter, e));
                }
            }
        }
        if let Ok(mut s) = status.lock() {
            s.running = false;
            s.result = Some((format!("Drive Wiped · {}", lines.join(" · ")), ok_all));
        }
        ctx.request_repaint();
    });
}

/// Drive letters on solid-state drives (from the Storage Space drive list).
fn ssd_letters(app: &App) -> Vec<char> {
    app.tools.vols.as_ref().map(|v| v.iter().filter(|x| x.is_ssd()).map(|x| x.letter).collect()).unwrap_or_default()
}

fn wiper_tool(app: &mut App, ui: &mut Ui) {
    use std::sync::atomic::Ordering;
    w::heading(ui, "Drive Wiper");
    w::sub(ui, "Overwrite a drive so deleted files can't be recovered.");
    ui.add_space(10.0);
    // Which drives are SSDs (shared with Storage Space).
    if app.tools.vols.is_none() && !app.tools.vols_loading {
        app.tools.vols_loading = true;
        app.spawn(|| Msg::Volumes(crate::storage::volumes(), crate::storage::pools()));
    }
    let ssds = ssd_letters(app);
    if app.tools.wipe.drives.is_none() {
        app.tools.wipe.drives = Some(crate::wiper::drives());
    }
    let status = app.tools.wipe.status.lock().map(|s| s.clone()).unwrap_or_default();
    let mut ask = false;
    let wu = &mut app.tools.wipe;
    ui.add_enabled_ui(!status.running, |ui| {
        w::card(ui, |ui| {
            ui.label(RichText::new("Wipe").font(bold(15.0)));
            ui.add_space(4.0);
            ui.radio_value(&mut wu.entire, false, "Free Space Only");
            ui.radio_value(&mut wu.entire, true, "Entire Drive (all data will be erased)");
            ui.add_space(10.0);
            ui.label(RichText::new("Security").font(bold(15.0)));
            ui.add_space(4.0);
            egui::ComboBox::from_id_salt("wipe_method").width(ui.available_width().min(380.0)).selected_text(wu.method.label()).height(520.0).show_ui(ui, |ui| {
                if let Some(m) = w::wipe_methods(ui, Some(wu.method)) {
                    wu.method = m;
                }
            });
            ui.label(RichText::new(wu.method.about()).font(regular(12.5)).color(MID_GREY()));
            if !wu.entire {
                ui.add_space(6.0);
                w::check(ui, &mut wu.mft, "Also wipe the file table's free space (MFT)", regular(13.5));
            }
        });
        ui.add_space(10.0);
        w::card(ui, |ui| {
            ui.horizontal(|ui| {
                ui.label(RichText::new("Drives").font(bold(15.0)));
                ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                    if w::small(ui, "Refresh", false).clicked() {
                        wu.drives = Some(crate::wiper::drives());
                    }
                });
            });
            ui.add_space(4.0);
            for d in wu.drives.clone().unwrap_or_default() {
                let blocked = wu.entire && d.protected;
                ui.horizontal(|ui| {
                    let mut on = wu.picked.contains(&d.letter) && !blocked;
                    let name = format!("{}:  {}", d.letter, if d.label.is_empty() { d.kind.to_string() } else { d.label.clone() });
                    ui.add_enabled_ui(!blocked, |ui| {
                        if w::check(ui, &mut on, &name, regular(14.0)) {
                            if on {
                                wu.picked.insert(d.letter);
                            } else {
                                wu.picked.remove(&d.letter);
                            }
                        }
                    });
                    if ssds.contains(&d.letter) {
                        w::chip(ui, "SSD", ACCENT_TEXT(), LIGHT_BLUE());
                    }
                    ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                        let note = if blocked { "Windows drive — free space only".to_string() } else { format!("{} free of {} · {} · {}", human(d.free), human(d.total), d.fs, d.kind) };
                        ui.label(RichText::new(note).font(regular(12.5)).color(MID_GREY()));
                    });
                });
            }
            if wu.entire {
                ui.add_space(8.0);
                w::check(ui, &mut wu.understood, "I understand everything on the selected drives will be permanently erased", bold(13.0));
            }
        });
        // SSD advice (NIST SP 800-88): flash drives move data around internally, so overwriting
        // can't reach every cell; one pass plus TRIM lets the drive erase freed blocks itself.
        if wu.picked.iter().any(|c| ssds.contains(c)) {
            ui.add_space(10.0);
            w::card(ui, |ui| {
                ui.label(RichText::new("You picked an SSD").font(bold(15.0)));
                ui.label(
                    RichText::new("SSDs move data around inside the drive, so overwriting can't reach every flash cell, and extra passes only add wear. NIST SP 800-88 recommends one pass, then letting the SSD erase the freed blocks itself (TRIM).")
                        .font(regular(12.5))
                        .color(MID_GREY()),
                );
                ui.add_space(4.0);
                w::check(ui, &mut wu.trim, "Tell SSDs to erase the freed space afterwards (TRIM — one permission prompt)", regular(13.5));
                if wu.method.passes() > 1 {
                    ui.horizontal(|ui| {
                        ui.label(RichText::new(format!("{} passes is more than an SSD needs.", wu.method.passes())).font(regular(12.5)).color(ORANGE()));
                        if w::small(ui, "Use 1 pass", false).clicked() {
                            wu.method = WipeMethod::Random1;
                        }
                    });
                }
            });
        }
    });
    ui.add_space(12.0);
    let picked_ok: Vec<char> = wu.drives.clone().unwrap_or_default().into_iter().filter(|d| wu.picked.contains(&d.letter) && !(wu.entire && d.protected)).map(|d| d.letter).collect();
    ui.horizontal(|ui| {
        if status.running {
            if w::small(ui, "Cancel", false).clicked() {
                wu.cancel.store(true, Ordering::Relaxed);
            }
        } else {
            let can = !picked_ok.is_empty() && (!wu.entire || wu.understood);
            if w::primary(ui, "Wipe", can).clicked() {
                ask = true;
            }
            ui.label(RichText::new(format!("{} pass{} per drive", wu.method.passes(), if wu.method.passes() == 1 { "" } else { "es" })).font(regular(13.0)).color(MID_GREY()));
        }
    });
    ui.add_space(10.0);
    if status.running {
        ui.label(RichText::new(format!("{}:  {} — pass {} of {}", status.drive, status.phase, status.pass.max(1), status.passes)).font(bold(14.0)));
        if status.total > 0 {
            w::progress(ui, status.done as f32 / status.total as f32, 420.0);
            // "x of y" plus time remaining, as the original's progress text.
            let remaining = status.started.map(|t| t.elapsed().as_secs_f64()).filter(|e| *e > 2.0 && status.done > 0).map(|e| {
                let rate = status.done as f64 / e;
                crate::wiper::format_remaining(((status.total - status.done.min(status.total)) as f64 / rate) as u64)
            });
            let line = match remaining {
                Some(r) => format!("{} of {} written · {} remaining", human(status.done), human(status.total), r),
                None => format!("{} of {} written", human(status.done), human(status.total)),
            };
            ui.label(RichText::new(line).font(regular(12.5)).color(MID_GREY()));
        } else {
            w::busy(ui, 420.0);
        }
        ui.ctx().request_repaint_after(std::time::Duration::from_millis(250));
    } else if let Some((msg, ok)) = &status.result {
        ui.label(RichText::new(msg).font(bold(14.0)).color(if *ok { GREEN() } else { RED() }));
    }
    if ask {
        let letters: Vec<String> = picked_ok.iter().map(|c| format!("{c}:")).collect();
        let passes = wu.method.passes();
        let text = if wu.entire {
            format!("Every sector of {} will be overwritten with {} pass(es), straight to the drive, then it's formatted empty. This can't be undone and can take hours. Windows will ask for permission.", letters.join(", "), passes)
        } else {
            format!("Free space on {} will be overwritten {} time(s). Your files stay, but the drive will be completely full for a while — close other programs first.", letters.join(", "), passes)
        };
        app.ask("Wipe drives", &text, "Wipe", Pending::WipeDrives);
    }
}

fn storage_tool(app: &mut App, ui: &mut Ui) {
    use crate::storage::Job;
    w::heading(ui, "Storage Space");
    w::sub(ui, "Tick drives, pick how to optimise them (Windows' Optimize-Volume) or run an Offline repair. Storage Sense is below.");
    ui.add_space(10.0);
    if app.tools.vols.is_none() && !app.tools.vols_loading {
        app.tools.vols_loading = true;
        app.spawn(|| Msg::Volumes(crate::storage::volumes(), crate::storage::pools()));
    }
    let status = app.tools.storage.lock().map(|s| s.clone()).unwrap_or_default();
    let mut run: Option<Job> = None;
    let mut refresh = false;
    let Some(vols) = app.tools.vols.clone() else {
        ui.label(RichText::new("Reading your drives…").font(regular(13.0)).color(MID_GREY()));
        w::busy(ui, 300.0);
        return;
    };
    w::card(ui, |ui| {
        ui.horizontal(|ui| {
            ui.label(RichText::new(format!("{} drives", vols.len())).font(bold(15.0)));
            ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                if w::small(ui, "Refresh", false).clicked() {
                    refresh = true;
                }
            });
        });
        ui.add_space(6.0);
        for v in &vols {
            ui.horizontal(|ui| {
                let mut on = app.tools.vol_pick.contains(&v.letter);
                let name = format!("{}:  {}", v.letter, if v.label.is_empty() { "Local Disk".to_string() } else { v.label.clone() });
                ui.add_enabled_ui(!status.running, |ui| {
                    if w::check(ui, &mut on, &name, bold(14.0)) {
                        if on {
                            app.tools.vol_pick.insert(v.letter);
                        } else {
                            app.tools.vol_pick.remove(&v.letter);
                        }
                    }
                });
                w::chip(ui, &v.type_label(), ACCENT_TEXT(), LIGHT_BLUE());
                let healthy = v.health.eq_ignore_ascii_case("Healthy");
                w::chip(ui, if v.health.is_empty() { "Unknown" } else { &v.health }, if healthy { GREEN() } else { ORANGE() }, if healthy { LIGHT_GREEN() } else { LIGHT_GREY() });
                ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                    ui.label(RichText::new(format!("{} free of {}", human(v.free), human(v.size))).font(regular(12.5)).color(MID_GREY()));
                });
            });
            // What this drive is and what Automatic will do on it.
            let detail = match &v.space {
                Some(s) => format!("{} · pool \"{}\" on {} · {}", s.resiliency, s.pool, if s.pool_media.is_empty() { "unknown drives".to_string() } else { s.pool_media.replace('+', " + ") }, v.auto_plan()),
                None => format!("{} · {}", v.fs, v.auto_plan()),
            };
            ui.horizontal(|ui| {
                ui.add_space(26.0);
                ui.label(RichText::new(detail).font(regular(12.0)).color(MID_GREY()));
            });
            // Used-space bar.
            let used = if v.size > 0 { 1.0 - v.free as f32 / v.size as f32 } else { 0.0 };
            let (bar, _) = ui.allocate_exact_size(vec2(ui.available_width(), 6.0), Sense::hover());
            ui.painter().rect_filled(bar, Rounding::same(3.0), LIGHT_GREY());
            let mut fillr = bar;
            fillr.set_width(bar.width() * used.clamp(0.0, 1.0));
            ui.painter().rect_filled(fillr, Rounding::same(3.0), if used > 0.9 { RED() } else { SELECTED() });
            ui.add_space(8.0);
        }
    });
    if refresh {
        app.tools.vols = None;
    }
    ui.add_space(12.0);
    let n = app.tools.vol_pick.len();
    let can = n > 0 && !status.running;
    let mode = &mut app.tools.opt_mode;
    // Every option with what it does and what it's for — pick one row.
    w::card(ui, |ui| {
        ui.label(RichText::new("How to optimise").font(bold(15.0)));
        ui.add_space(4.0);
        let wcol = ui.available_width();
        for m in crate::storage::OptMode::ALL {
            let selected = *mode == m;
            let text_w = wcol - 36.0;
            let title = ui.fonts(|f| f.layout_no_wrap(m.label().to_string(), bold(13.5), TEXT()));
            let best = ui.fonts(|f| f.layout_no_wrap(format!("Best for: {}", m.best_for()), regular(12.0), ACCENT_TEXT()));
            let body = ui.fonts(|f| f.layout(m.explain().to_string(), regular(12.0), MID_GREY(), text_w));
            let h = 10.0 + title.size().y + 2.0 + best.size().y + 2.0 + body.size().y + 10.0;
            let (r, resp) = ui.allocate_exact_size(vec2(wcol, h), Sense::click());
            let resp = resp.on_hover_cursor(egui::CursorIcon::PointingHand);
            if resp.clicked() && !status.running {
                *mode = m;
            }
            let bg = if selected { LIGHT_GREEN() } else if resp.hovered() { SECONDARY_HOVER() } else { Color32::TRANSPARENT };
            ui.painter().rect_filled(r, Rounding::same(RADIUS), bg);
            // Radio dot.
            let c = pos2(r.left() + 16.0, r.top() + 10.0 + title.size().y / 2.0);
            ui.painter().circle_stroke(c, 7.0, Stroke::new(1.5, if selected { GREEN() } else { MID_GREY() }));
            if selected {
                ui.painter().circle_filled(c, 4.0, GREEN());
            }
            let x = r.left() + 32.0;
            let mut y = r.top() + 10.0;
            let th = title.size().y;
            ui.painter().galley(pos2(x, y), title, TEXT());
            y += th + 2.0;
            let bh = best.size().y;
            ui.painter().galley(pos2(x, y), best, ACCENT_TEXT());
            y += bh + 2.0;
            ui.painter().galley(pos2(x, y), body, MID_GREY());
        }
    });
    // Warn about ticked drives the chosen job doesn't suit (Windows would refuse or skip them).
    for v in vols.iter().filter(|v| app.tools.vol_pick.contains(&v.letter)) {
        if let Some(why) = v.unsuited(*mode) {
            ui.label(RichText::new(format!("{}: {} won't help here — {why}.", v.letter, mode.title())).font(regular(12.5)).color(ORANGE()));
        }
    }
    ui.add_space(8.0);
    ui.horizontal(|ui| {
        if w::primary(ui, mode.title(), can).clicked() {
            run = Some(Job::Optimise(*mode));
        }
        ui.add_space(6.0);
        if w::outline(ui, "Offline repair", can).clicked() {
            run = Some(Job::OfflineRepair);
        }
        ui.label(RichText::new(format!("{n} drive(s) selected")).font(regular(12.5)).color(MID_GREY()));
    });
    ui.add_space(4.0);
    ui.label(RichText::new("Offline repair checks the drive's file system for errors and fixes them. The drive is unavailable for a moment, and the Windows drive is repaired at the next restart.").font(regular(12.0)).color(MID_GREY()));
    ui.add_space(12.0);
    if status.running {
        let cur = status.current.map(|c| format!("Working on {c}:")).unwrap_or_else(|| "Waiting for permission…".into());
        ui.label(RichText::new(cur).font(bold(14.0)));
        w::busy(ui, 360.0);
        if !status.last_line.is_empty() {
            ui.label(RichText::new(&status.last_line).font(regular(12.0)).color(MID_GREY()));
        }
        ui.ctx().request_repaint_after(std::time::Duration::from_millis(500));
    }
    if status.cancelled {
        ui.label(RichText::new("Nothing was run — the Windows permission prompt was cancelled.").font(bold(13.5)).color(RED()));
    }
    if !status.results.is_empty() {
        w::card(ui, |ui| {
            ui.label(RichText::new("Results").font(bold(15.0)));
            for (l, ok, msg) in &status.results {
                ui.label(RichText::new(format!("{l}:  {msg}")).font(regular(13.5)).color(if *ok { GREEN() } else { RED() }));
            }
        });
    }
    if let Some(job) = run {
        let letters: Vec<String> = app.tools.vol_pick.iter().map(|c| format!("{c}:")).collect();
        let text = match job {
            Job::Optimise(m) => format!("{} {}? {} Windows will ask for permission.", m.title(), letters.join(", "), m.explain()),
            Job::OfflineRepair => format!("Run an offline repair on {}? The drive is briefly taken offline, so close programs using it first. The Windows drive may need a restart to finish. Windows will ask for permission.", letters.join(", ")),
        };
        app.tools.storage_job = Some(job);
        app.ask(job.label(), &text, "Start", Pending::StorageRun);
    }
    ui.add_space(14.0);
    storage_pools_card(app, ui);
    ui.add_space(14.0);
    storage_sense_card(app, ui);
}

/// Storage Space page: pools now have their own page (Tools > Manage Pools).
fn storage_pools_card(app: &mut App, ui: &mut Ui) {
    if app.tools.pools.is_empty() {
        return;
    }
    let n = app.tools.pools.len();
    let unhealthy = app.tools.pools.iter().filter(|p| !p.healthy()).count();
    let mut go = false;
    w::card(ui, |ui| {
        ui.horizontal(|ui| {
            ui.label(RichText::new(if n == 1 { "1 storage pool".to_string() } else { format!("{n} storage pools") }).font(bold(15.0)));
            if unhealthy > 0 {
                w::chip(ui, "Needs attention", ORANGE(), LIGHT_GREY());
            } else {
                w::chip(ui, "Healthy", GREEN(), LIGHT_GREEN());
            }
            ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                if w::small(ui, "Manage Pools", true).clicked() {
                    go = true;
                }
            });
        });
        ui.label(RichText::new("Add or remove pool drives, rebalance and repair in Tools › Manage Pools.").font(regular(12.5)).color(MID_GREY()));
    });
    if go {
        app.tools.tab = TOOL_POOLS;
    }
}

/// Windows Storage Sense: its own settings (HKCU, applied straight away) and "Optimise" to run it now.
fn storage_sense_card(app: &mut App, ui: &mut Ui) {
    if app.tools.sense.is_none() {
        app.tools.sense = Some(crate::storage::sense_settings());
    }
    let status = app.tools.sense_status.lock().map(|s| s.clone()).unwrap_or_default();
    let mut s = app.tools.sense.clone().unwrap_or_else(|| crate::storage::sense_settings());
    let before = s.clone();
    let mut optimise = false;
    w::card(ui, |ui| {
        ui.horizontal(|ui| {
            ui.label(RichText::new("Storage Sense").font(bold(15.0)));
            w::chip(ui, if s.on { "On" } else { "Off" }, if s.on { GREEN() } else { MID_GREY() }, if s.on { LIGHT_GREEN() } else { LIGHT_GREY() });
            ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                ui.add_enabled_ui(!status.running, |ui| {
                    w::toggle(ui, &mut s.on);
                });
            });
        });
        ui.label(RichText::new("Windows frees space automatically by removing temporary files and old items in the Recycle Bin and Downloads.").font(regular(12.5)).color(MID_GREY()));
        ui.add_space(8.0);
        let label_w = 210.0;
        let row = |ui: &mut Ui, label: &str, add: &mut dyn FnMut(&mut Ui)| {
            ui.horizontal(|ui| {
                let (r, _) = ui.allocate_exact_size(vec2(label_w, 26.0), Sense::hover());
                ui.painter().text(pos2(r.left(), r.center().y), Align2::LEFT_CENTER, label, regular(13.5), TEXT());
                add(ui);
            });
        };
        const FREQ: [(u32, &str); 4] = [(1, "Every day"), (7, "Every week"), (30, "Every month"), (0, "When disk space is low")];
        const DAYS: [(u32, &str); 5] = [(0, "Never"), (1, "Over 1 day"), (14, "Over 14 days"), (30, "Over 30 days"), (60, "Over 60 days")];
        let name = |list: &[(u32, &str)], v: u32| list.iter().find(|(k, _)| *k == v).map(|(_, n)| n.to_string()).unwrap_or_else(|| format!("{v} days"));
        ui.add_enabled_ui(!status.running, |ui| {
            row(ui, "Run Storage Sense", &mut |ui| {
                egui::ComboBox::from_id_salt("sense_freq").width(220.0).selected_text(name(&FREQ, s.frequency)).show_ui(ui, |ui| {
                    for (v, n) in FREQ {
                        ui.selectable_value(&mut s.frequency, v, n);
                    }
                });
            });
            row(ui, "Temporary files", &mut |ui| {
                w::check(ui, &mut s.temp_files, "Clean up temporary system and app files", regular(13.5));
            });
            row(ui, "Recycle Bin files", &mut |ui| {
                egui::ComboBox::from_id_salt("sense_rb").width(220.0).selected_text(name(&DAYS, s.recycle_days)).show_ui(ui, |ui| {
                    for (v, n) in DAYS {
                        ui.selectable_value(&mut s.recycle_days, v, n);
                    }
                });
            });
            row(ui, "Downloads folder files", &mut |ui| {
                egui::ComboBox::from_id_salt("sense_dl").width(220.0).selected_text(name(&DAYS, s.downloads_days)).show_ui(ui, |ui| {
                    for (v, n) in DAYS {
                        ui.selectable_value(&mut s.downloads_days, v, n);
                    }
                });
            });
        });
        ui.add_space(10.0);
        ui.horizontal(|ui| {
            if w::outline(ui, "Run Storage Sense", !status.running).clicked() {
                optimise = true;
            }
            ui.label(RichText::new("Frees space now with these settings").font(regular(12.5)).color(MID_GREY()));
        });
        if status.running {
            ui.add_space(8.0);
            ui.label(RichText::new("Storage Sense is running…").font(bold(13.5)));
            w::busy(ui, 360.0);
            ui.ctx().request_repaint_after(std::time::Duration::from_millis(500));
        }
        if let Some((msg, ok)) = &status.result {
            ui.add_space(8.0);
            ui.label(RichText::new(msg).font(bold(13.5)).color(if *ok { GREEN() } else { RED() }));
        }
        if app.tools.sense_error {
            ui.label(RichText::new("Couldn't save the Storage Sense settings.").font(regular(12.5)).color(RED()));
        }
    });
    if s != before {
        app.tools.sense_error = !crate::storage::save_sense_settings(&s);
    }
    app.tools.sense = Some(s.clone());
    if optimise {
        let text = if s.on {
            "Run Windows Storage Sense now? It removes files using the settings shown (temporary files, and Recycle Bin and Downloads items past their age).".to_string()
        } else {
            "Storage Sense is off, so it will be turned on first. Then it runs now and removes files using the settings shown.".to_string()
        };
        app.ask("Run Storage Sense", &text, "Run", Pending::StorageSense);
    }
}

fn repair_tool(app: &mut App, ui: &mut Ui) {
    use crate::repair::Job;
    w::heading(ui, "Repair Windows");
    w::sub(ui, "Fix damaged Windows system files with Windows' own repair tools. Windows asks for permission once.");
    ui.add_space(12.0);
    let status = app.tools.repair.lock().map(|s| s.clone()).unwrap_or_default();
    let mut run: Option<Job> = None;
    w::card(ui, |ui| {
        ui.label(RichText::new("Recommended: run both").font(bold(15.0)));
        w::body(ui, "1.  DISM RestoreHealth — repairs Windows' own store of good system files (downloads fixes from Windows Update).");
        w::body(ui, "2.  SFC /scannow — checks every protected system file and replaces damaged ones from that store.");
        ui.add_space(4.0);
        ui.label(RichText::new("Together they usually take 10–30 minutes. You can keep using your PC.").font(regular(12.5)).color(MID_GREY()));
        ui.add_space(10.0);
        ui.add_enabled_ui(!status.running, |ui| {
            ui.horizontal(|ui| {
                if w::primary(ui, "Run both", true).clicked() {
                    run = Some(Job::Both);
                }
                ui.add_space(6.0);
                if w::outline(ui, "SFC only", true).clicked() {
                    run = Some(Job::Sfc);
                }
                ui.add_space(6.0);
                if w::outline(ui, "DISM only", true).clicked() {
                    run = Some(Job::Dism);
                }
            });
        });
    });
    ui.add_space(12.0);
    if status.running {
        w::card(ui, |ui| {
            ui.label(RichText::new(&status.step).font(bold(15.0)));
            ui.add_space(6.0);
            match status.percent {
                Some(p) => {
                    w::progress(ui, p / 100.0, ui.available_width().min(520.0));
                    ui.label(RichText::new(format!("{p:.1}%")).font(regular(12.5)).color(MID_GREY()));
                }
                None => w::busy(ui, ui.available_width().min(520.0)),
            }
            if !status.last_line.is_empty() {
                ui.label(RichText::new(&status.last_line).font(regular(12.0)).color(MID_GREY()));
            }
        });
        ui.ctx().request_repaint_after(std::time::Duration::from_millis(500));
    } else if let Some((head, details, ok)) = &status.result {
        w::card(ui, |ui| {
            ui.label(RichText::new(head).font(bold(16.0)).color(if *ok { GREEN() } else { RED() }));
            ui.add_space(4.0);
            for d in details {
                w::body(ui, d);
            }
            ui.add_space(8.0);
            ui.horizontal(|ui| {
                if w::small(ui, "Open repair logs", false).clicked() {
                    system::open_in_explorer(&PathBuf::from(std::env::var("SystemRoot").unwrap_or_else(|_| "C:\\Windows".into())).join("Logs").to_string_lossy());
                }
            });
        });
    }
    if let Some(job) = run {
        let what = match job {
            Job::Both => "DISM RestoreHealth and then SFC /scannow",
            Job::Sfc => "SFC /scannow",
            Job::Dism => "DISM RestoreHealth",
        };
        app.tools.repair_job = Some(job);
        app.ask("Repair Windows", &format!("Run {what}? Windows will ask for permission. It's safe to keep working while it runs."), "Start", Pending::RepairWindows);
    }
}

fn registry_tool(app: &mut App, ui: &mut Ui) {
    use crate::registry::{backup_dir, scan, CATEGORIES};
    let t = &mut app.tools;
    if t.reg_on.len() != CATEGORIES.len() {
        // Every category is ticked by default, like the original (Default=True for all 15).
        t.reg_on = vec![true; CATEGORIES.len()];
        // Options > Advanced > "Prompt to back up registry changes" (BackupPrompt = 1).
        t.reg_backup = app.settings.backup_prompt;
    }
    let backup_prompt = app.settings.backup_prompt;
    w::heading(ui, "Registry Cleaner");
    w::sub(ui, "Finds leftover registry entries that point to files and programs that no longer exist.");
    ui.add_space(10.0);
    w::card(ui, |ui| {
        ui.horizontal(|ui| {
            ui.label(RichText::new("Registry Cleaner").font(bold(14.5)));
            ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                let mut all = t.reg_on.iter().all(|x| *x);
                if w::check(ui, &mut all, "Select all", regular(13.0)) {
                    t.reg_on.iter_mut().for_each(|x| *x = all);
                }
            });
        });
        ui.add_space(4.0);
        egui::Grid::new("reg_cats").num_columns(3).spacing(vec2(18.0, 2.0)).show(ui, |ui| {
            for (i, name) in CATEGORIES.iter().enumerate() {
                let _ = w::check_r(ui, &mut t.reg_on[i], name, regular(13.0)).on_hover_text(crate::registry::CATEGORY_HELP[i]);
                if i % 3 == 2 {
                    ui.end_row();
                }
            }
        });
    });
    ui.add_space(10.0);
    let mut start_scan = false;
    let mut ask_fix = 0usize;
    let picked = t.reg_issues.as_ref().map(|v| v.iter().filter(|i| i.selected).count()).unwrap_or(0);
    ui.horizontal(|ui| {
        if w::small(ui, "Scan For Issues", true).clicked() && !t.reg_busy {
            start_scan = true;
        }
        if w::small(ui, &format!("Fix selected issues... ({picked})"), false).clicked() && !t.reg_busy && picked > 0 {
            ask_fix = picked;
        }
        ui.add_space(8.0);
        w::check(ui, &mut t.reg_backup, "Back up first (recommended)", regular(13.0));
        ui.add_space(6.0);
        if w::link(ui, "Open backups", 13.0).on_hover_text("Double-click a backup file to put the entries back").clicked() {
            let dir = backup_dir();
            let _ = std::fs::create_dir_all(&dir);
            system::open_in_explorer(&dir.to_string_lossy());
        }
    });
    if start_scan {
        t.reg_busy = true;
        t.reg_issues = None;
        t.reg_status = "Scanning…".into();
        t.reg_failed.clear();
        t.reg_open = None;
        let on = t.reg_on.clone();
        let tx = app.tx.clone();
        let ctx = app.ctx.clone();
        app.spawn(move || {
            let issues = scan(&on, |c| {
                let _ = tx.send(Msg::RegStatus(format!("Scanning {}…", CATEGORIES[c])));
                ctx.request_repaint();
            });
            Msg::RegScanned(issues)
        });
        return;
    }
    if ask_fix > 0 {
        let note = if t.reg_backup {
            " A backup .reg file is saved first so you can undo."
        } else if backup_prompt {
            " Backup is turned off, so these changes can't be undone. Tick \"Back up first\" if you want a way back."
        } else {
            " No backup will be made."
        };
        app.ask("Fix registry issues", &format!("Remove {ask_fix} selected registry entries?{note}"), "Fix", Pending::FixRegistry);
        return;
    }
    let t = &mut app.tools;
    ui.add_space(8.0);
    if t.reg_busy {
        ui.label(RichText::new(&t.reg_status).font(regular(13.0)).color(MID_GREY()));
        w::busy(ui, 300.0);
        return;
    }
    if !t.reg_status.is_empty() {
        let ok = t.reg_failed.is_empty();
        ui.label(RichText::new(&t.reg_status).font(regular(13.0)).color(if ok { GREEN() } else { ORANGE() }));
        ui.add_space(4.0);
    }
    let failed = t.reg_failed.clone();
    let Some(issues) = t.reg_issues.as_mut() else { return };
    if issues.is_empty() {
        ui.label(RichText::new("No issues found — your registry looks clean").font(bold(14.0)).color(GREEN()));
        return;
    }
    let admin = system::is_admin();
    let need_admin = issues.iter().filter(|i| i.needs_admin && !admin).count();
    let mut relaunch = false;
    if need_admin > 0 {
        w::card(ui, |ui| {
            ui.label(RichText::new(format!("{need_admin} of these are in the system-wide part of the registry")).font(bold(14.0)));
            ui.label(RichText::new("Windows only lets administrators change them. Restart Flash Cleaner as administrator, scan again and fix them; until then they'll be reported as not fixed.").font(regular(12.5)).color(MID_GREY()));
            ui.add_space(4.0);
            if w::small(ui, "Restart as administrator", true).clicked() {
                relaunch = true;
            }
        });
        ui.add_space(8.0);
    }
    // Search across problem, data and key.
    let mut all = issues.iter().filter(|i| !i.protected).all(|i| i.selected);
    ui.horizontal(|ui| {
        if w::check(ui, &mut all, &format!("{} issues found", issues.len()), bold(14.0)) {
            issues.iter_mut().filter(|i| !i.protected).for_each(|i| i.selected = all);
        }
        ui.add_space(12.0);
        ui.add(egui::TextEdit::singleline(&mut t.reg_filter).hint_text("Search results").desired_width(220.0));
    });
    ui.add_space(6.0);
    let q = t.reg_filter.trim().to_lowercase();
    let shown = |i: &crate::registry::Issue| q.is_empty() || i.problem.to_lowercase().contains(&q) || i.data.to_lowercase().contains(&q) || i.key_path().to_lowercase().contains(&q);
    let mut exclude: Option<String> = None;
    let mut regedit: Option<usize> = None;
    let mut toggle_open: Option<usize> = None;
    let mut toggle_cat: Option<usize> = None;
    let open_row = t.reg_open;
    let text_w = (ui.available_width() - 40.0).max(240.0);
    for (cat, name) in CATEGORIES.iter().enumerate() {
        let idx: Vec<usize> = (0..issues.len()).filter(|n| issues[*n].category == cat && shown(&issues[*n])).collect();
        if idx.is_empty() {
            continue;
        }
        let collapsed = t.reg_collapsed.contains(&cat);
        // Category header: tick all in the group, count, and what the category means.
        ui.add_space(4.0);
        ui.horizontal(|ui| {
            let mut on = idx.iter().filter(|n| !issues[**n].protected).all(|n| issues[*n].selected);
            if w::check(ui, &mut on, "", regular(13.0)) {
                for n in &idx {
                    if !issues[*n].protected {
                        issues[*n].selected = on;
                    }
                }
            }
            let arrow = if collapsed { "▸" } else { "▾" };
            if ui.add(egui::Label::new(RichText::new(format!("{arrow} {name} ({})", idx.len())).font(bold(14.0))).sense(Sense::click())).on_hover_cursor(egui::CursorIcon::PointingHand).clicked() {
                toggle_cat = Some(cat);
            }
        });
        ui.horizontal(|ui| {
            ui.add_space(30.0);
            ui.add(egui::Label::new(RichText::new(crate::registry::CATEGORY_HELP[cat]).font(regular(12.0)).color(MID_GREY())).wrap());
        });
        if collapsed {
            continue;
        }
        for n in idx.into_iter().take(1500) {
            let issue = &mut issues[n];
            let bg = ui.painter().add(egui::Shape::Noop);
            let resp = ui
                .vertical(|ui| {
                    ui.horizontal(|ui| {
                        ui.add_space(14.0);
                        ui.add_enabled_ui(!issue.protected, |ui| {
                            w::check(ui, &mut issue.selected, "", regular(12.0));
                        });
                        ui.label(RichText::new(&issue.problem).font(bold(13.0)).color(TEXT()));
                        if let Some(c) = issue.caution {
                            w::chip(ui, c, WHITE, ORANGE());
                        }
                        if issue.protected {
                            w::chip(ui, "Protected by Windows", WHITE, MID_GREY());
                        } else if issue.needs_admin && !admin {
                            w::chip(ui, "Needs administrator", ACCENT_TEXT(), LIGHT_BLUE());
                        }
                        ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                            if w::link(ui, if open_row == Some(n) { "Less" } else { "Details" }, 12.5).clicked() {
                                toggle_open = Some(n);
                            }
                        });
                    });
                    // Full text, wrapped — nothing is cut off. Select it to copy.
                    ui.horizontal(|ui| {
                        ui.add_space(44.0);
                        ui.set_max_width(text_w);
                        ui.add(egui::Label::new(RichText::new(&issue.data).font(regular(12.5)).color(TEXT())).wrap());
                    });
                    ui.horizontal(|ui| {
                        ui.add_space(44.0);
                        ui.set_max_width(text_w);
                        ui.add(egui::Label::new(RichText::new(issue.entry_path()).font(regular(11.5)).color(MID_GREY())).wrap());
                    });
                    if let Some((_, why)) = failed.iter().find(|(p, _)| *p == issue.entry_path()) {
                        ui.horizontal(|ui| {
                            ui.add_space(44.0);
                            ui.add(egui::Label::new(RichText::new(format!("Not fixed: {why}")).font(regular(12.5)).color(RED())).wrap());
                        });
                    }
                    if open_row == Some(n) {
                        ui.horizontal(|ui| {
                            ui.add_space(44.0);
                            ui.label(RichText::new(issue.fix_text()).font(regular(12.5)).color(MID_GREY()));
                        });
                        ui.horizontal(|ui| {
                            ui.add_space(44.0);
                            if w::small(ui, "Open in Registry Editor", false).clicked() {
                                regedit = Some(n);
                            }
                            if w::small(ui, "Never report this entry", false).on_hover_text("Adds it to Options > Exclude").clicked() {
                                exclude = Some(issue.entry_path());
                            }
                            if w::small(ui, "Copy", false).clicked() {
                                ui.ctx().copy_text(format!("{}\r\n{}\r\n{}", issue.problem, issue.data, issue.entry_path()));
                            }
                        });
                    }
                    ui.add_space(4.0);
                })
                .response;
            if resp.hovered() {
                ui.painter().set(bg, egui::Shape::rect_filled(resp.rect.expand2(vec2(4.0, 0.0)), Rounding::same(6.0), LIGHT_GREY()));
            }
        }
    }
    if let Some(c) = toggle_cat {
        if !t.reg_collapsed.insert(c) {
            t.reg_collapsed.remove(&c);
        }
    }
    if let Some(n) = toggle_open {
        t.reg_open = if t.reg_open == Some(n) { None } else { Some(n) };
    }
    if let Some(n) = regedit {
        if let Some(i) = t.reg_issues.as_ref().and_then(|v| v.get(n)) {
            crate::registry::open_in_regedit(i);
        }
    }
    if let Some(e) = exclude {
        if let Some(v) = t.reg_issues.as_mut() {
            v.retain(|i| i.entry_path() != e);
        }
        t.reg_open = None;
        if !app.settings.excludes.iter().any(|x| x.eq_ignore_ascii_case(&e)) {
            app.settings.excludes.push(e);
            app.settings.save();
        }
        app.toast("Added to Options > Exclude — it won't be reported again");
    }
    if relaunch {
        app.settings.save();
        if system::relaunch_as_admin() {
            ui.ctx().send_viewport_cmd(egui::ViewportCommand::Close);
        } else {
            app.toast("Windows didn't allow it");
        }
    }
}

fn uninstall_tool(app: &mut App, ui: &mut Ui) {
    w::heading(ui, "Uninstall");
    w::sub(ui, "Remove programs you no longer use.");
    ui.add_space(8.0);
    let mut refresh = false;
    let mut ask = 0usize;
    let picked = app.tools.un_pick.len();
    ui.horizontal(|ui| {
        ui.add(egui::TextEdit::singleline(&mut app.tools.search).hint_text("Search programs").desired_width(240.0));
        ui.add_space(8.0);
        let label = format!("Uninstall selected ({picked})");
        if w::small(ui, &label, true).clicked() && !app.tools.un_running {
            if picked == 0 {
                app.toast("Tick one or more programs first");
            } else {
                ask = picked;
            }
        }
        if w::small(ui, "Refresh", false).clicked() {
            refresh = true;
        }
    });
    if refresh {
        app.programs = None;
        load_programs(app);
    }
    ui.add_space(6.0);
    if app.tools.un_running {
        ui.label(RichText::new("Uninstalling… silent where possible; otherwise the program's own uninstaller opens.").font(regular(12.5)).color(MID_GREY()));
        w::busy(ui, 300.0);
    }
    if !app.tools.un_results.is_empty() {
        w::card(ui, |ui| {
            for o in &app.tools.un_results {
                ui.label(RichText::new(format!("{} — {}", o.name, o.note)).font(regular(12.5)).color(if o.removed { GREEN() } else { RED() }));
            }
        });
        ui.add_space(6.0);
    }
    let Some(list) = app.programs.clone() else {
        w::busy(ui, 300.0);
        return;
    };
    let q = app.tools.search.to_lowercase();
    let wcol = ui.available_width();
    let name_w = (wcol - 26.0 - 130.0 - 84.0 - 70.0 - 70.0 - 24.0).max(140.0);
    header_row(ui, &[("", 26.0), ("Program", name_w), ("Publisher", 130.0), ("Installed", 84.0), ("Size", 70.0), ("", 70.0)]);
    for p in list.iter() {
        if !q.is_empty() && !p.name.to_lowercase().contains(&q) && !p.publisher.to_lowercase().contains(&q) {
            continue;
        }
        // Reserve a background slot first so the highlight is drawn *behind* the text.
        let bg = ui.painter().add(egui::Shape::Noop);
        let mut on = app.tools.un_pick.contains(&p.key);
        let resp = ui
            .horizontal(|ui| {
                ui.add_space(8.0);
                if w::check(ui, &mut on, "", regular(13.0)) {
                    if on {
                        app.tools.un_pick.insert(p.key.clone());
                    } else {
                        app.tools.un_pick.remove(&p.key);
                    }
                }
                cell(ui, name_w, &p.name, regular(13.0), TEXT());
                cell(ui, 130.0, &p.publisher, regular(12.5), MID_GREY());
                cell(ui, 84.0, &p.installed, regular(12.5), MID_GREY());
                cell(ui, 70.0, &if p.size_kb > 0 { human(p.size_kb * 1024) } else { String::new() }, regular(12.5), MID_GREY());
                if p.quiet.is_some() {
                    w::chip(ui, "Silent", ACCENT_TEXT(), LIGHT_BLUE());
                }
            })
            .response;
        let click = ui.interact(resp.rect, ui.id().with(("prog", &p.key)), Sense::click());
        let fill = if app.tools.un_pick.contains(&p.key) { Some(LIGHT_BLUE()) } else if click.hovered() { Some(LIGHT_GREY()) } else { None };
        if let Some(c) = fill {
            ui.painter().set(bg, egui::Shape::rect_filled(resp.rect.expand2(vec2(4.0, 1.0)), Rounding::same(6.0), c));
        }
        if click.clicked() {
            if !app.tools.un_pick.remove(&p.key) {
                app.tools.un_pick.insert(p.key.clone());
            }
        }
    }
    if ask > 0 {
        let names: Vec<String> = list.iter().filter(|p| app.tools.un_pick.contains(&p.key)).map(|p| p.name.clone()).collect();
        let silent = list.iter().filter(|p| app.tools.un_pick.contains(&p.key) && p.quiet.is_some()).count();
        app.ask(
            "Uninstall programs",
            &format!("Remove {}? {} can be removed silently; the rest open their own uninstaller. Windows will ask for permission once.", names.join(", "), silent),
            "Uninstall",
            Pending::UninstallSelected,
        );
    }
}

fn startup_tool(app: &mut App, ui: &mut Ui) {
    w::heading(ui, "Startup");
    w::sub(ui, "Programs that run when Windows starts.");
    ui.add_space(8.0);
    if w::small(ui, "Refresh", false).clicked() {
        app.reload_startup();
    }
    ui.add_space(8.0);
    let Some(items) = app.startup.clone() else {
        w::busy(ui, 300.0);
        return;
    };
    // Two-line rows so everything fits: name, then where it starts from and its command.
    let mut changed = false;
    let mut failed = false;
    w::card(ui, |ui| {
        let wcol = ui.available_width();
        let text_w = (wcol - 190.0).max(160.0);
        for (n, it) in items.iter().enumerate() {
            if n > 0 {
                ui.add_space(2.0);
                let (r, _) = ui.allocate_exact_size(vec2(wcol, 1.0), Sense::hover());
                ui.painter().rect_filled(r, Rounding::ZERO, LINE_GREY());
                ui.add_space(2.0);
            }
            ui.horizontal(|ui| {
                ui.allocate_ui_with_layout(vec2(text_w, 40.0), Layout::top_down(Align::Min), |ui| {
                    ui.set_width(text_w);
                    cell(ui, text_w, &it.name, bold(13.5), TEXT());
                    let detail = if it.command.trim().is_empty() { it.source.to_string() } else { format!("{} · {}", it.source, it.command) };
                    cell(ui, text_w, &detail, regular(11.5), MID_GREY());
                });
                ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                    if w::small(ui, if it.enabled { "Disable" } else { "Enable" }, false).clicked() {
                        if system::set_startup_enabled(it, !it.enabled) {
                            changed = true;
                        } else {
                            failed = true;
                        }
                    }
                    if it.enabled {
                        w::chip(ui, "Enabled", GREEN(), LIGHT_GREEN());
                    } else {
                        w::chip(ui, "Disabled", MID_GREY(), LIGHT_GREY());
                    }
                });
            });
        }
    });
    if failed {
        app.toast("Run Flash Cleaner as administrator to change this entry");
    }
    if changed {
        app.startup = Some(system::startup_items());
    }
}

const CATEGORIES: [(&str, &[&str]); 6] = [
    ("Pictures", &["jpg", "jpeg", "png", "gif", "bmp", "tif", "tiff", "webp", "heic", "raw", "svg", "ico"]),
    ("Music", &["mp3", "wav", "flac", "aac", "ogg", "wma", "m4a", "mid"]),
    ("Documents", &["doc", "docx", "xls", "xlsx", "ppt", "pptx", "pdf", "txt", "rtf", "odt", "ods", "odp", "csv", "md"]),
    ("Video", &["mp4", "mkv", "avi", "mov", "wmv", "flv", "webm", "m4v", "mpg", "mpeg"]),
    ("Compressed", &["zip", "rar", "7z", "gz", "tar", "bz2", "xz", "cab", "iso"]),
    ("Email", &["eml", "msg", "pst", "ost", "mbox"]),
];

fn disk_scan(root: PathBuf, ex: Vec<String>) -> DiskReport {
    let mut cats: Vec<(String, u64, u64)> = CATEGORIES.iter().map(|c| (c.0.to_string(), 0, 0)).collect();
    cats.push(("Other".into(), 0, 0));
    let mut largest: Vec<(PathBuf, u64)> = Vec::new();
    let mut stack = vec![root];
    while let Some(dir) = stack.pop() {
        let Ok(rd) = std::fs::read_dir(&dir) else { continue };
        for e in rd.flatten() {
            let Ok(ft) = e.file_type() else { continue };
            if crate::settings::is_excluded(&ex, &e.path().to_string_lossy()) {
                continue;
            }
            if ft.is_symlink() {
                continue;
            }
            if ft.is_dir() {
                stack.push(e.path());
                continue;
            }
            let size = e.metadata().map(|m| m.len()).unwrap_or(0);
            let ext = e.path().extension().map(|x| x.to_string_lossy().to_lowercase()).unwrap_or_default();
            let idx = CATEGORIES.iter().position(|c| c.1.contains(&ext.as_str())).unwrap_or(CATEGORIES.len());
            cats[idx].1 += size;
            cats[idx].2 += 1;
            if largest.len() < 25 || size > largest.last().map(|l| l.1).unwrap_or(0) {
                largest.push((e.path(), size));
                largest.sort_by(|a, b| b.1.cmp(&a.1));
                largest.truncate(25);
            }
        }
    }
    let total = cats.iter().map(|c| c.1).sum();
    DiskReport { categories: cats, largest, total }
}

fn disk_tool(app: &mut App, ui: &mut Ui) {
    w::heading(ui, "Disk Analyzer");
    w::sub(ui, "See what kinds of files take up space in a folder or drive.");
    ui.add_space(8.0);
    if app.tools.disk_path.is_empty() {
        app.tools.disk_path = DISK_ANALYZER_DEFAULT.to_string();
    }
    let mut start = false;
    ui.horizontal(|ui| {
        ui.add(egui::TextEdit::singleline(&mut app.tools.disk_path).desired_width(360.0));
        if w::small(ui, "Analyze", true).clicked() && !app.tools.disk_busy {
            start = true;
        }
    });
    if start {
        app.tools.disk_busy = true;
        let root = PathBuf::from(app.tools.disk_path.trim());
        let ex = app.settings.excludes.clone();
        app.spawn(move || Msg::Disk(disk_scan(root, ex)));
    }
    ui.add_space(10.0);
    if app.tools.disk_busy {
        ui.label("Analyzing… this can take a while for a whole drive.");
        w::busy(ui, 300.0);
        return;
    }
    let Some(rep) = &app.tools.disk else { return };
    ui.label(RichText::new(format!("{} in total", human(rep.total))).font(bold(15.0)));
    ui.add_space(6.0);
    let colors = [SELECTED(), Color32::from_rgb(113, 204, 159), ORANGE(), Color32::from_rgb(56, 189, 248), Color32::from_rgb(220, 90, 90), Color32::from_rgb(70, 170, 200), MID_GREY()];
    let width = ui.available_width().min(700.0);
    let (bar, _) = ui.allocate_exact_size(vec2(width, 22.0), Sense::hover());
    let mut x = bar.left();
    for (i, c) in rep.categories.iter().enumerate() {
        let wdt = if rep.total > 0 { bar.width() * c.1 as f32 / rep.total as f32 } else { 0.0 };
        ui.painter().rect_filled(Rect::from_min_size(pos2(x, bar.top()), vec2(wdt, bar.height())), Rounding::ZERO, colors[i % colors.len()]);
        x += wdt;
    }
    ui.add_space(8.0);
    for (i, c) in rep.categories.iter().enumerate() {
        ui.horizontal(|ui| {
            let (r, _) = ui.allocate_exact_size(vec2(14.0, 14.0), Sense::hover());
            ui.painter().rect_filled(r, Rounding::same(3.0), colors[i % colors.len()]);
            cell(ui, 140.0, &c.0, bold(13.0), TEXT());
            cell(ui, 110.0, &human(c.1), regular(13.0), TEXT());
            let pct = if rep.total > 0 { c.1 as f64 * 100.0 / rep.total as f64 } else { 0.0 };
            cell(ui, 80.0, &format!("{pct:.1}%"), regular(13.0), MID_GREY());
            cell(ui, 120.0, &format!("{} files", c.2), regular(13.0), MID_GREY());
        });
    }
    ui.add_space(12.0);
    ui.label(RichText::new("Largest files").font(bold(15.0)));
    let wcol = ui.available_width();
    for (path, size) in &rep.largest {
        ui.horizontal(|ui| {
            cell(ui, 100.0, &human(*size), regular(12.5), TEXT());
            cell(ui, wcol - 200.0, &path.to_string_lossy(), regular(12.0), MID_GREY());
            if w::small(ui, "Show", false).clicked() {
                let _ = std::process::Command::new("explorer").arg(format!("/select,{}", path.to_string_lossy())).spawn();
            }
        });
    }
}

/// Duplicate Finder rules. Defaults are the original's settings: MatchByName 1, MatchBySize 1, MatchByDate 1, MatchByContent 0,
/// IgnoreEmptyFiles 1, IgnoreReadOnlyFiles 1, IgnoreFileSizeUnder 1 (value 1),
/// IgnoreFileSizeOver 0 (value 1000), IgnoreSystemFiles 1, IgnoreHiddenFiles 1.
#[derive(Clone, Debug)]
pub struct DupOptions {
    pub by_name: bool,
    pub by_size: bool,
    pub by_date: bool,
    pub by_content: bool,
    pub ignore_empty: bool,
    pub ignore_read_only: bool,
    pub ignore_system: bool,
    pub ignore_hidden: bool,
    pub under_on: bool,
    /// MB
    pub under_mb: u32,
    pub over_on: bool,
    /// MB
    pub over_mb: u32,
}

pub const DUP_UNDER_MB: u32 = 1;
pub const DUP_OVER_MB: u32 = 1000;
/// Disk Analyzer's starting drive: the original's SystemAnalyzerDrives default "C:\".
pub const DISK_ANALYZER_DEFAULT: &str = "C:\\";

/// Default file name of the saved list.
pub const DUP_LIST_NAME: &str = "duplicate.txt";

impl Default for DupOptions {
    fn default() -> Self {
        DupOptions {
            by_name: true,
            by_size: true,
            by_date: true,
            by_content: false,
            ignore_empty: true,
            ignore_read_only: true,
            ignore_system: true,
            ignore_hidden: true,
            under_on: true,
            under_mb: DUP_UNDER_MB,
            over_on: false,
            over_mb: DUP_OVER_MB,
        }
    }
}

/// Hash of a file's contents; `limit` reads only the first that many bytes (a quick first pass).
fn file_hash(p: &std::path::Path, limit: Option<u64>) -> Option<u64> {
    use std::hash::Hasher;
    use std::io::Read;
    let f = std::fs::File::open(p).ok()?;
    let mut r: Box<dyn Read> = match limit {
        Some(l) => Box::new(f.take(l)),
        None => Box::new(f),
    };
    let mut h = std::collections::hash_map::DefaultHasher::new();
    let mut buf = vec![0u8; 1 << 16];
    loop {
        let n = r.read(&mut buf).ok()?;
        if n == 0 {
            break;
        }
        h.write(&buf[..n]);
    }
    Some(h.finish())
}

/// Split same-size files into groups with the same contents. Only the first 64 KB is read at
/// first; files are read in full only when their starts match, so big different files (videos,
/// photos) are told apart after a tiny read.
fn split_by_content(v: Vec<(PathBuf, u64)>) -> Vec<Vec<(PathBuf, u64)>> {
    use std::collections::HashMap;
    const QUICK: u64 = 64 * 1024;
    let mut quick: HashMap<u64, Vec<(PathBuf, u64)>> = HashMap::new();
    for f in v {
        if let Some(h) = file_hash(&f.0, Some(QUICK)) {
            quick.entry(h).or_default().push(f);
        }
    }
    let mut out = Vec::new();
    for group in quick.into_values().filter(|g| g.len() > 1) {
        if group[0].1 <= QUICK {
            out.push(group);
            continue;
        }
        let mut full: HashMap<u64, Vec<(PathBuf, u64)>> = HashMap::new();
        for f in group {
            if let Some(h) = file_hash(&f.0, None) {
                full.entry(h).or_default().push(f);
            }
        }
        out.extend(full.into_values());
    }
    out
}

fn dup_scan(root: PathBuf, o: DupOptions, ex: Vec<String>) -> Vec<DupGroup> {
    use std::collections::HashMap;
    use std::os::windows::fs::MetadataExt;
    const MB: u64 = 1024 * 1024;
    let min_bytes = if o.under_on { o.under_mb as u64 * MB } else { 0 };
    let max_bytes = if o.over_on { o.over_mb as u64 * MB } else { u64::MAX };
    // key: (name, size, modified secs) with unused parts blanked.
    let mut map: HashMap<(String, u64, u64), Vec<(PathBuf, u64)>> = HashMap::new();
    let mut stack = vec![root];
    while let Some(dir) = stack.pop() {
        let Ok(rd) = std::fs::read_dir(&dir) else { continue };
        for e in rd.flatten() {
            let Ok(ft) = e.file_type() else { continue };
            if crate::settings::is_excluded(&ex, &e.path().to_string_lossy()) {
                continue;
            }
            if ft.is_symlink() {
                continue;
            }
            if ft.is_dir() {
                let n = e.file_name().to_string_lossy().to_string();
                if n.starts_with('.') || n == "AppData" || n == "node_modules" {
                    continue;
                }
                stack.push(e.path());
                continue;
            }
            let Ok(md) = e.metadata() else { continue };
            let size = md.len();
            let attr = md.file_attributes();
            if (o.ignore_empty && size == 0)
                || (o.ignore_read_only && attr & 0x1 != 0)
                || (o.ignore_hidden && attr & 0x2 != 0)
                || (o.ignore_system && attr & 0x4 != 0)
                || size < min_bytes
                || size > max_bytes
            {
                continue;
            }
            let modified = md.modified().ok().and_then(|t| t.duration_since(std::time::UNIX_EPOCH).ok()).map(|d| d.as_secs()).unwrap_or(0);
            let key = (
                if o.by_name { e.file_name().to_string_lossy().to_lowercase() } else { String::new() },
                if o.by_size || o.by_content { size } else { 0 },
                if o.by_date { modified } else { 0 },
            );
            map.entry(key).or_default().push((e.path(), size));
        }
    }
    let mut groups: Vec<DupGroup> = Vec::new();
    for (key, v) in map.into_iter().filter(|(_, v)| v.len() > 1) {
        // Matching by content splits each group by the files' contents.
        let parts: Vec<Vec<(PathBuf, u64)>> = if o.by_content {
            split_by_content(v)
        } else {
            vec![v]
        };
        for mut part in parts.into_iter().filter(|p| p.len() > 1) {
            part.sort();
            let size = part[0].1;
            let name = if key.0.is_empty() { part[0].0.file_name().map(|n| n.to_string_lossy().to_string()).unwrap_or_default() } else { key.0.clone() };
            groups.push(DupGroup { name, size, files: part.into_iter().map(|(p, _)| (p, false)).collect() });
        }
    }
    groups.sort_by(|a, b| (b.size * b.files.len() as u64).cmp(&(a.size * a.files.len() as u64)));
    groups.truncate(300);
    groups
}

fn dup_tool(app: &mut App, ui: &mut Ui) {
    w::heading(ui, "Duplicate Finder");
    w::sub(ui, "Find files that match on the rules you pick. Removed files go to the Recycle Bin.");
    ui.add_space(8.0);
    if app.tools.dup_path.is_empty() {
        app.tools.dup_path = default_folder().to_string_lossy().to_string();
    }
    let mut start = false;
    let o = &mut app.tools.dup_opts;
    let busy = app.tools.dup_busy;
    w::card(ui, |ui| {
        ui.add(egui::TextEdit::singleline(&mut app.tools.dup_path).hint_text("Folder to search").desired_width(ui.available_width()));
        ui.add_space(8.0);
        let f = regular(13.0);
        ui.horizontal_wrapped(|ui| {
            ui.label(RichText::new("Match by").font(bold(13.0)));
            ui.add_space(4.0);
            w::check(ui, &mut o.by_name, "Name", f.clone());
            w::check(ui, &mut o.by_size, "Size", f.clone());
            w::check(ui, &mut o.by_date, "Modified date", f.clone());
            w::check(ui, &mut o.by_content, "Content", f.clone());
        });
        ui.add_space(4.0);
        ui.horizontal_wrapped(|ui| {
            ui.label(RichText::new("Ignore").font(bold(13.0)));
            ui.add_space(4.0);
            w::check(ui, &mut o.ignore_empty, "Zero-byte files", f.clone());
            w::check(ui, &mut o.ignore_read_only, "Read-only", f.clone());
            w::check(ui, &mut o.ignore_system, "System", f.clone());
            w::check(ui, &mut o.ignore_hidden, "Hidden", f.clone());
        });
        ui.add_space(4.0);
        ui.horizontal_wrapped(|ui| {
            w::check(ui, &mut o.under_on, "Smaller than", f.clone());
            ui.add_enabled(o.under_on, egui::DragValue::new(&mut o.under_mb).range(0..=1_000_000).suffix(" MB"));
            ui.add_space(10.0);
            w::check(ui, &mut o.over_on, "Larger than", f.clone());
            ui.add_enabled(o.over_on, egui::DragValue::new(&mut o.over_mb).range(1..=10_000_000).suffix(" MB"));
        });
        ui.add_space(8.0);
        let can = !busy && (o.by_name || o.by_size || o.by_content);
        ui.horizontal(|ui| {
            if w::primary(ui, "Search", can).clicked() {
                start = true;
            }
            if !(o.by_name || o.by_size || o.by_content) {
                ui.label(RichText::new("Tick Name, Size or Content to search").font(regular(12.5)).color(MID_GREY()));
            }
        });
    });
    if start {
        app.tools.dup_busy = true;
        let root = PathBuf::from(app.tools.dup_path.trim());
        let opts = app.tools.dup_opts.clone();
        let ex = app.settings.excludes.clone();
        app.spawn(move || Msg::Dups(dup_scan(root, opts, ex)));
    }
    ui.add_space(10.0);
    if app.tools.dup_busy {
        ui.label("Searching…");
        w::busy(ui, 300.0);
        return;
    }
    let mut delete = 0usize;
    let mut save: Option<String> = None;
    {
        let Some(groups) = app.tools.dups.as_mut() else { return };
        if groups.is_empty() {
            w::body(ui, "No duplicates found.");
            return;
        }
        let picked: usize = groups.iter().map(|g| g.files.iter().filter(|f| f.1).count()).sum();
        ui.horizontal(|ui| {
            ui.label(RichText::new(format!("{} groups of duplicates", groups.len())).font(bold(14.0)));
            if w::small(ui, "Select all but the first", false).clicked() {
                for g in groups.iter_mut() {
                    for (i, f) in g.files.iter_mut().enumerate() {
                        f.1 = i > 0;
                    }
                }
            }
            if w::small(ui, &format!("Delete selected ({picked})"), true).clicked() && picked > 0 {
                delete = picked;
            }
            // The original's "Save to text file...".
            if w::small(ui, "Save to text file…", false).clicked() {
                let mut text = String::new();
                for g in groups.iter() {
                    text += &format!("{} ({})\r\n", g.name, human(g.size));
                    for (p, _) in &g.files {
                        text += &format!("    {}\r\n", p.display());
                    }
                    text += "\r\n";
                }
                save = Some(text);
            }
        });
        if let Some((msg, ok)) = &app.tools.dup_saved {
            ui.label(RichText::new(msg).font(regular(12.5)).color(if *ok { GREEN() } else { RED() }));
        }
        ui.add_space(6.0);
        let wcol = ui.available_width();
        for g in groups.iter_mut() {
            ui.label(RichText::new(format!("{} · {} each", g.name, human(g.size))).font(bold(13.0)).color(TEXT()));
            for (path, on) in g.files.iter_mut() {
                ui.horizontal(|ui| {
                    ui.add_space(12.0);
                    w::check(ui, on, "", regular(12.0));
                    cell(ui, wcol - 60.0, &path.to_string_lossy(), regular(12.0), MID_GREY());
                });
            }
            ui.add_space(4.0);
        }
    }
    if let Some(text) = save {
        app.tools.dup_saved = None;
        app.spawn(move || {
            Msg::DupSaved(system::pick_save_txt(DUP_LIST_NAME).map(|p| std::fs::write(&p, text.as_bytes()).map(|_| p).map_err(|e| e.to_string())))
        });
    }
    if delete > 0 {
        app.ask("Delete duplicates", &format!("Move {delete} files to the Recycle Bin?"), "Delete", Pending::DeleteDups);
    }
}

// ---------------- Options ----------------

const OPTIONS: [&str; 9] = ["Settings", "Advanced", "Include", "Exclude", "Cookies", "Users", "Schedule", "History", "About"];
pub const OPT_EXCLUDE: usize = 3;
pub const OPT_ABOUT: usize = 8;

pub fn options_page(app: &mut App, ui: &mut Ui, rect: Rect) {
    let mut tab = app.options_tab;
    let content = submenu(&mut tab, ui, rect, &OPTIONS);
    app.options_tab = tab;
    let before = format!("{:?}", app.settings);
    let mut restore = false;
    padded(ui, content, |ui| match app.options_tab {
        0 => {
            w::heading(ui, "Settings");
            ui.add_space(10.0);
            ui.label(RichText::new("Start menu").font(bold(15.0)));
            ui.add_space(4.0);
            let by_setup = system::installer_shortcut_exists();
            let mut sm = app.settings.start_menu || by_setup;
            if by_setup {
                ui.add_enabled_ui(false, |ui| {
                    w::check(ui, &mut sm, "Show Flash Cleaner (with its icon) in the Start menu", regular(14.0));
                });
                ui.horizontal(|ui| {
                    ui.add_space(26.0);
                    ui.label(RichText::new("Added by Setup for everyone on this PC. It's removed when Flash Cleaner is uninstalled.").font(regular(12.0)).color(MID_GREY()));
                });
            } else if w::check(ui, &mut sm, "Show Flash Cleaner (with its icon) in the Start menu", regular(14.0)) {
                app.settings.start_menu = sm;
                let ok = if sm { system::ensure_start_menu_shortcut() } else { system::remove_start_menu_shortcut() };
                app.toast(match (sm, ok) {
                    (true, true) => "Flash Cleaner is now in the Start menu",
                    (false, true) => "Removed from the Start menu",
                    _ => "Couldn't change the Start menu shortcut",
                });
            }
            ui.add_space(16.0);
            ui.label(RichText::new("Appearance").font(bold(15.0)));
            ui.add_space(4.0);
            let mut mode = app.settings.dark_mode;
            ui.horizontal(|ui| {
                ui.radio_value(&mut mode, None, "Same as Windows (default)");
                ui.radio_value(&mut mode, Some(false), "Light");
                ui.radio_value(&mut mode, Some(true), "Dark");
            });
            if mode != app.settings.dark_mode {
                app.settings.dark_mode = mode;
                crate::theme::set_dark(mode.unwrap_or_else(system::windows_prefers_dark_fast));
                crate::theme::set_follow_system(mode.is_none());
                crate::apply_style(ui.ctx());
                crate::apply_theme_icon(ui.ctx());
            }
            ui.add_space(16.0);
            ui.label(RichText::new("Secure Deletion").font(bold(15.0)));
            ui.add_space(4.0);
            ui.radio_value(&mut app.settings.secure_delete, false, "Normal file deletion (Faster)");
            ui.radio_value(&mut app.settings.secure_delete, true, "Secure file deletion (Slower)");
            ui.add_enabled_ui(app.settings.secure_delete, |ui| {
                ui.horizontal(|ui| {
                    ui.add_space(24.0);
                    egui::ComboBox::from_id_salt("wipe").width(340.0).height(520.0).selected_text(app.settings.wipe_method.label()).show_ui(ui, |ui| {
                        if let Some(m) = w::wipe_methods(ui, Some(app.settings.wipe_method)) {
                            app.settings.wipe_method = m;
                        }
                    });
                });
                ui.horizontal(|ui| {
                    ui.add_space(24.0);
                    ui.label(RichText::new(app.settings.wipe_method.about()).font(regular(12.5)).color(MID_GREY()));
                });
            });
        }
        1 => {
            w::heading(ui, "Advanced");
            w::sub(ui, "Fine-tune how cleaning behaves. Every option takes effect straight away.");
            ui.add_space(10.0);
            let s = &mut app.settings;
            let row = |ui: &mut Ui, v: &mut bool, title: &str, help: &str| {
                w::check(ui, v, title, regular(14.0));
                ui.horizontal(|ui| {
                    ui.add_space(26.0);
                    ui.label(RichText::new(help).font(regular(12.0)).color(MID_GREY()));
                });
                ui.add_space(6.0);
            };
            w::card(ui, |ui| {
                ui.label(RichText::new("Cleaning").font(bold(15.0)));
                ui.add_space(4.0);
                row(ui, &mut s.delay_temp, "Only delete files in Windows Temp folders older than 24 hours", "Files programs are still using are left alone.");
                row(ui, &mut s.delay_rb, "Only delete files in Recycle Bin older than 24 hours", "Gives you a day to get back something deleted by mistake.");
                row(ui, &mut s.show_time_taken, "Show how long analysis and cleaning took", "Adds the time to Custom Clean's results.");
                row(ui, &mut s.delete_at_reboot, "Remove files in use when Windows restarts", "Files a program has open can't be deleted straight away; Windows removes them at the next restart instead.");
                row(ui, &mut s.warn_browsers, "Offer to close open browsers before cleaning them", "An open browser locks its history, cookies and session files, so most of them would be skipped.");
            });
            ui.add_space(10.0);
            w::card(ui, |ui| {
                ui.label(RichText::new("When cleaning finishes").font(bold(15.0)));
                ui.add_space(4.0);
                row(ui, &mut s.auto_close, "Close Flash Cleaner after cleaning", "Closes a few seconds after Custom Clean or Health Check has cleaned.");
                row(ui, &mut s.shutdown_after_clean, "Shut down the PC after cleaning", "Windows shuts down once Custom Clean has finished.");
            });
            ui.add_space(10.0);
            w::card(ui, |ui| {
                ui.label(RichText::new("Messages").font(bold(15.0)));
                ui.add_space(4.0);
                row(ui, &mut s.hide_warnings, "Hide warning messages", "Actions run without asking \"Are you sure?\" first.");
                row(ui, &mut s.backup_prompt, "Prompt to back up registry changes", "The Registry Cleaner starts with \"Back up first\" ticked and warns if you untick it.");
            });
            ui.add_space(10.0);
            if w::small(ui, "Restore default cleaning ticks", false).clicked() {
                restore = true;
            }
        }
        2 => include_options(app, ui),
        4 => cookie_options(app, ui),
        5 => user_options(app, ui),
        6 => schedule_options(app, ui),
        7 => history_options(app, ui),
        3 => {
            w::heading(ui, "Exclude");
            w::sub(ui, "Folders, files, file types (folder\\*.ext) and registry keys here are never scanned or cleaned — by Health Check, Custom Clean, the Registry Cleaner, Disk Analyzer or Duplicate Finder.");
            ui.add_space(10.0);
            ui.horizontal(|ui| {
                let field_w = (ui.available_width() - 70.0).clamp(160.0, 460.0);
                ui.add(egui::TextEdit::singleline(&mut app.exclude_input).hint_text(r"Folder, file, folder\*.ext or registry key (HKCU\…)").desired_width(field_w));
                let typed = app.exclude_input.trim().to_string();
                if w::small(ui, "Add", true).clicked() && !typed.is_empty() {
                    if !app.settings.excludes.iter().any(|e| e.eq_ignore_ascii_case(&typed)) {
                        app.settings.excludes.push(typed);
                    }
                    app.exclude_input.clear();
                }
            });
            ui.add_space(6.0);
            ui.horizontal(|ui| {
                if w::small(ui, "Browse folder…", false).clicked() {
                    app.spawn(|| Msg::ExcludePicked(system::pick_path(true)));
                }
                if w::small(ui, "Browse file…", false).clicked() {
                    app.spawn(|| Msg::ExcludePicked(system::pick_path(false)));
                }
            });
            ui.add_space(10.0);
            if app.settings.excludes.is_empty() {
                ui.label(RichText::new("Nothing is excluded yet.").font(regular(13.0)).color(MID_GREY()));
            } else {
                let mut remove: Option<usize> = None;
                w::card(ui, |ui| {
                    for (i, e) in app.settings.excludes.iter().enumerate() {
                        ui.horizontal(|ui| {
                            let kind = if crate::settings::is_registry_entry(e) { "Registry key" } else if e.contains('*') || e.contains('?') { "Files of type" } else if std::path::Path::new(e).is_file() { "File" } else { "Folder" };
                            w::chip(ui, kind, ACCENT_TEXT(), LIGHT_BLUE());
                            let tw = (ui.available_width() - 90.0).max(60.0);
                            cell(ui, tw, e, regular(13.5), TEXT());
                            ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                                if w::small(ui, "Remove", false).clicked() {
                                    remove = Some(i);
                                }
                            });
                        });
                    }
                });
                if let Some(i) = remove {
                    app.settings.excludes.remove(i);
                }
            }
        }
        _ => {
            w::heading(ui, "About");
            ui.add_space(6.0);
            w::body(ui, &format!("{} {}", crate::APP_NAME, crate::VERSION));
            ui.add_space(8.0);
            updates_card(app, ui);
            ui.add_space(8.0);
            w::card(ui, |ui| {
                ui.label(RichText::new("This PC").font(bold(15.0)));
                w::body(ui, &app.facts.os_line);
                w::body(ui, &app.facts.hw_line);
            });
            ui.add_space(8.0);
            w::body(ui, "Settings are saved in %APPDATA%\\FlashCleaner\\settings.ini");
            ui.add_space(10.0);
            if w::small(ui, "Open settings folder", false).clicked() {
                if let Some(a) = std::env::var_os("APPDATA") {
                    system::open_in_explorer(&PathBuf::from(a).join("FlashCleaner").to_string_lossy());
                }
            }
        }
    });
    if restore {
        app.settings.checked.clear();
        for (i, r) in app.rules.iter().enumerate() {
            app.custom.checked[i] = r.default_on;
        }
        app.toast("Default cleaning ticks restored");
    }
    if format!("{:?}", app.settings) != before {
        app.settings.save();
    }
}


// ---------------- Tools > System Restore ----------------

fn restore_tool(app: &mut App, ui: &mut Ui) {
    w::heading(ui, "System Restore");
    w::sub(ui, "Windows' own restore points: snapshots of system files and settings you can go back to if something breaks. Your documents aren't affected.");
    ui.add_space(10.0);
    let busy = app.tools.rp_busy;
    w::card(ui, |ui| {
        ui.label(RichText::new("Make a restore point now").font(bold(15.0)));
        ui.label(RichText::new("Good to do before installing drivers or big programs.").font(regular(12.5)).color(MID_GREY()));
        ui.add_space(6.0);
        if app.tools.rp_desc.is_empty() {
            app.tools.rp_desc = "Flash Cleaner restore point".into();
        }
        ui.horizontal(|ui| {
            ui.add(egui::TextEdit::singleline(&mut app.tools.rp_desc).desired_width((ui.available_width() - 120.0).clamp(160.0, 360.0)));
            if w::small(ui, "Create", true).clicked() && !busy {
                let d = app.tools.rp_desc.trim().to_string();
                app.tools.rp_busy = true;
                app.tools.rp_status = None;
                app.spawn(move || Msg::RestoreDone(crate::restore::create(&d)));
            }
        });
    });
    ui.add_space(10.0);
    ui.horizontal(|ui| {
        if w::primary(ui, "Restore my PC…", !busy).on_hover_text("Opens Windows' System Restore to go back to a restore point").clicked() {
            crate::restore::open_wizard();
        }
        ui.add_space(6.0);
        if w::outline(ui, "System Protection settings", !busy).on_hover_text("Turn restore points on or off and choose how much space they may use").clicked() {
            crate::restore::open_protection_settings();
        }
    });
    ui.add_space(10.0);
    if let Some((msg, ok)) = &app.tools.rp_status {
        ui.label(RichText::new(msg).font(bold(13.5)).color(if *ok { GREEN() } else { RED() }));
        ui.add_space(6.0);
    }
    if busy {
        ui.label(RichText::new("Working… (Windows may ask for permission)").font(regular(13.0)).color(MID_GREY()));
        w::busy(ui, 300.0);
        return;
    }
    let Some(points) = app.tools.rp_points.clone() else {
        w::card(ui, |ui| {
            ui.label(RichText::new("Restore points on this PC").font(bold(15.0)));
            ui.label(RichText::new("Windows only shows restore points to administrators, so it will ask for permission.").font(regular(12.5)).color(MID_GREY()));
            ui.add_space(6.0);
            if w::small(ui, "Show restore points", true).clicked() {
                app.tools.rp_busy = true;
                app.tools.rp_status = None;
                app.spawn(|| Msg::RestoreList(crate::restore::list()));
            }
        });
        return;
    };
    let mut remove = false;
    w::card(ui, |ui| {
        ui.horizontal(|ui| {
            ui.label(RichText::new(format!("Restore points ({})", points.len())).font(bold(15.0)));
            ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                if w::small(ui, &format!("Remove selected ({})", app.tools.rp_pick.len()), false).clicked() && !app.tools.rp_pick.is_empty() {
                    remove = true;
                }
                if w::small(ui, "Refresh", false).clicked() {
                    app.tools.rp_busy = true;
                    app.spawn(|| Msg::RestoreList(crate::restore::list()));
                }
            });
        });
        ui.add_space(4.0);
        if points.is_empty() {
            ui.label(RichText::new("There are no restore points. If System Protection is off for the Windows drive, turn it on in System Protection settings.").font(regular(13.0)).color(MID_GREY()));
        }
        let wcol = ui.available_width();
        for (i, p) in points.iter().enumerate() {
            ui.horizontal(|ui| {
                // The newest point can't be removed, so there's always one to go back to.
                let newest = i == 0;
                let mut on = app.tools.rp_pick.contains(&p.seq);
                ui.add_enabled_ui(!newest, |ui| {
                    if w::check(ui, &mut on, "", regular(12.0)) {
                        if on {
                            app.tools.rp_pick.insert(p.seq);
                        } else {
                            app.tools.rp_pick.remove(&p.seq);
                        }
                    }
                });
                cell(ui, 130.0, &p.created, regular(13.0), TEXT());
                cell(ui, 120.0, &p.kind, regular(12.5), MID_GREY());
                cell(ui, (wcol - 330.0).max(120.0), &p.description, regular(13.0), TEXT());
                if newest {
                    w::chip(ui, "Newest — kept", GREEN(), LIGHT_GREEN());
                }
            });
        }
    });
    if remove {
        let n = app.tools.rp_pick.len();
        app.ask("Remove restore points", &format!("Remove {n} restore point(s)? You won't be able to go back to them. The newest one is always kept. Windows will ask for permission."), "Remove", Pending::RemoveRestorePoints);
    }
}

// ---------------- Options > Include / Cookies / Users ----------------

fn include_options(app: &mut App, ui: &mut Ui) {
    w::heading(ui, "Include");
    w::sub(ui, "Extra folders and files to clean. They appear in Custom Clean as Windows › Advanced › Custom Files and Folders.");
    ui.add_space(10.0);
    if app.tools.inc_mask.is_empty() {
        app.tools.inc_mask = "*.*".into();
    }
    let mut changed = false;
    w::card(ui, |ui| {
        ui.add(egui::TextEdit::singleline(&mut app.tools.inc_path).hint_text(r"Folder or file, e.g. C:\Logs").desired_width(ui.available_width()));
        ui.add_space(6.0);
        ui.horizontal(|ui| {
            if w::small(ui, "Browse folder…", false).clicked() {
                app.spawn(|| Msg::IncludePicked(system::pick_path(true)));
            }
            if w::small(ui, "Browse file…", false).clicked() {
                app.spawn(|| Msg::IncludePicked(system::pick_path(false)));
            }
        });
        ui.add_space(6.0);
        let is_file = std::path::Path::new(app.tools.inc_path.trim()).is_file();
        ui.add_enabled_ui(!is_file, |ui| {
            ui.horizontal(|ui| {
                ui.label(RichText::new("Files").font(regular(13.5)));
                ui.add(egui::TextEdit::singleline(&mut app.tools.inc_mask).desired_width(110.0)).on_hover_text("*.* for every file, or e.g. *.log or *.tmp");
                ui.add_space(10.0);
                w::check(ui, &mut app.tools.inc_sub, "Include subfolders", regular(13.5));
            });
        });
        ui.add_space(8.0);
        let path = app.tools.inc_path.trim().trim_end_matches('\\').to_string();
        let ok = !path.is_empty() && std::path::Path::new(&path).exists();
        ui.horizontal(|ui| {
            if w::primary(ui, "Add", ok).clicked() {
                let inc = crate::settings::Include { path: path.clone(), mask: app.tools.inc_mask.trim().to_string(), subfolders: app.tools.inc_sub };
                if !app.settings.includes.iter().any(|i| i.path.eq_ignore_ascii_case(&inc.path) && i.mask == inc.mask) {
                    app.settings.includes.push(inc);
                    changed = true;
                }
                app.tools.inc_path.clear();
            }
            if !path.is_empty() && !ok {
                ui.label(RichText::new("That folder or file doesn't exist.").font(regular(12.5)).color(ORANGE()));
            }
        });
    });
    ui.add_space(10.0);
    if app.settings.includes.is_empty() {
        ui.label(RichText::new("Nothing is included yet.").font(regular(13.0)).color(MID_GREY()));
    } else {
        let mut remove = None;
        w::card(ui, |ui| {
            for (i, inc) in app.settings.includes.iter().enumerate() {
                ui.horizontal(|ui| {
                    w::chip(ui, &inc.describe(), ACCENT_TEXT(), LIGHT_BLUE());
                    let tw = (ui.available_width() - 90.0).max(60.0);
                    cell(ui, tw, &inc.path, regular(13.5), TEXT());
                    ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                        if w::small(ui, "Remove", false).clicked() {
                            remove = Some(i);
                        }
                    });
                });
            }
        });
        if let Some(i) = remove {
            app.settings.includes.remove(i);
            changed = true;
        }
    }
    ui.add_space(8.0);
    ui.label(RichText::new("Files are deleted for good (or overwritten first if secure deletion is on) — only include things you don't need.").font(regular(12.0)).color(MID_GREY()));
    if changed {
        app.refresh_custom_rule();
    }
}

fn cookie_options(app: &mut App, ui: &mut Ui) {
    w::heading(ui, "Cookies");
    w::sub(ui, "Cookies for sites on the right are kept when browsers' cookies are cleaned, so you stay signed in there.");
    ui.add_space(10.0);
    if app.tools.ck_sites.is_none() && !app.tools.ck_loading {
        app.tools.ck_loading = true;
        app.spawn(|| {
            let (s, p) = crate::cookies::sites();
            Msg::Cookies(s, p)
        });
    }
    let Some(sites) = app.tools.ck_sites.clone() else {
        ui.label(RichText::new("Reading your browsers' cookies…").font(regular(13.0)).color(MID_GREY()));
        w::busy(ui, 300.0);
        return;
    };
    let keep = app.settings.cookies_keep.clone();
    ui.horizontal(|ui| {
        ui.add(egui::TextEdit::singleline(&mut app.tools.ck_filter).hint_text("Search sites").desired_width(220.0));
        if w::small(ui, "Refresh", false).clicked() {
            app.tools.ck_sites = None;
        }
        if w::small(ui, "Intelligent scan", false).on_hover_text("Keep cookies for well-known sign-in sites (Google, Microsoft, Yahoo, Facebook…)").clicked() {
            let mut added = 0;
            for s in &sites {
                if crate::cookies::ICS_SITES.iter().any(|k| crate::settings::cookie_kept(&[k.to_string()], &s.host)) && !app.settings.cookies_keep.contains(&s.host) {
                    app.settings.cookies_keep.push(s.host.clone());
                    added += 1;
                }
            }
            app.toast(if added > 0 { format!("Keeping {added} sign-in site(s)") } else { "No other sign-in sites found".to_string() });
        }
    });
    ui.add_space(8.0);
    let filter = app.tools.ck_filter.trim().to_lowercase();
    let full_w = ui.available_width();
    // Two lists with the buttons between them; the frames add margins, so leave room for those.
    let col_w = ((full_w - 140.0) / 2.0).max(150.0);
    let list_h = 320.0;
    let mut move_right = false;
    let mut move_left = false;
    ui.horizontal_top(|ui| {
        // Left: every site with cookies (not kept).
        ui.vertical(|ui| {
            ui.set_width(col_w);
            let left: Vec<&crate::cookies::Site> = sites.iter().filter(|s| !crate::settings::cookie_kept(&keep, &s.host) && (filter.is_empty() || s.host.contains(&filter))).collect();
            ui.label(RichText::new(format!("Cookies on this PC ({})", left.len())).font(bold(13.5)));
            egui::Frame::none().fill(SURFACE()).rounding(Rounding::same(RADIUS)).stroke(Stroke::new(1.0, LINE_GREY())).inner_margin(6.0).show(ui, |ui| {
                egui::ScrollArea::vertical().id_salt("ck_left").max_height(list_h).min_scrolled_height(list_h).auto_shrink([false, false]).show(ui, |ui| {
                    if left.is_empty() {
                        ui.label(RichText::new(if sites.is_empty() { "No cookies could be read. Close your browsers and press Refresh." } else { "Every site is in the keep list." }).font(regular(12.5)).color(MID_GREY()));
                    }
                    for s in left {
                        let on = app.tools.ck_pick.contains(&s.host);
                        let r = ui.selectable_label(on, format!("{}  ({})", s.host, s.count)).on_hover_text(s.browsers.join(", "));
                        if r.clicked() {
                            if on {
                                app.tools.ck_pick.remove(&s.host);
                            } else {
                                app.tools.ck_pick.insert(s.host.clone());
                            }
                        }
                        if r.double_clicked() {
                            app.tools.ck_pick.insert(s.host.clone());
                            move_right = true;
                        }
                    }
                });
            });
        });
        ui.vertical(|ui| {
            ui.add_space(list_h / 2.0);
            if w::small(ui, "Keep →", true).clicked() {
                move_right = true;
            }
            ui.add_space(6.0);
            if w::small(ui, "← Remove", false).clicked() {
                move_left = true;
            }
        });
        // Right: kept sites.
        ui.vertical(|ui| {
            ui.set_width(col_w);
            ui.label(RichText::new(format!("Cookies to keep ({})", keep.len())).font(bold(13.5)));
            egui::Frame::none().fill(SURFACE()).rounding(Rounding::same(RADIUS)).stroke(Stroke::new(1.0, LINE_GREY())).inner_margin(6.0).show(ui, |ui| {
                egui::ScrollArea::vertical().id_salt("ck_right").max_height(list_h).min_scrolled_height(list_h).auto_shrink([false, false]).show(ui, |ui| {
                    for k in &keep {
                        let on = app.tools.ck_keep_pick.contains(k);
                        let r = ui.selectable_label(on, k);
                        if r.clicked() {
                            if on {
                                app.tools.ck_keep_pick.remove(k);
                            } else {
                                app.tools.ck_keep_pick.insert(k.clone());
                            }
                        }
                        if r.double_clicked() {
                            app.tools.ck_keep_pick.insert(k.clone());
                            move_left = true;
                        }
                    }
                });
            });
        });
    });
    if move_right {
        for h in std::mem::take(&mut app.tools.ck_pick) {
            if !app.settings.cookies_keep.contains(&h) {
                app.settings.cookies_keep.push(h);
            }
        }
        app.settings.cookies_keep.sort();
    }
    if move_left {
        let gone = std::mem::take(&mut app.tools.ck_keep_pick);
        app.settings.cookies_keep.retain(|k| !gone.contains(k));
    }
    ui.add_space(8.0);
    for p in &app.tools.ck_problems {
        ui.label(RichText::new(p).font(regular(12.0)).color(ORANGE()));
    }
    ui.label(RichText::new("Click sites to select them, then Keep → (or double-click). Browsers must be closed while cookies are cleaned.").font(regular(12.0)).color(MID_GREY()));
}

fn user_options(app: &mut App, ui: &mut Ui) {
    w::heading(ui, "Users");
    w::sub(ui, "Choose whose files Custom Clean and Health Check clean: just you, or other people's accounts on this PC too.");
    ui.add_space(10.0);
    let me = std::env::var("USERNAME").unwrap_or_default();
    let profiles = system::user_profiles();
    w::card(ui, |ui| {
        ui.radio_value(&mut app.settings.users_method, 0, format!("Only me ({me})"));
        ui.radio_value(&mut app.settings.users_method, 1, "All users on this PC");
        ui.radio_value(&mut app.settings.users_method, 2, "Selected users");
        if app.settings.users_method == 2 {
            ui.add_space(4.0);
            for (name, path) in &profiles {
                ui.horizontal(|ui| {
                    ui.add_space(26.0);
                    let mine = std::env::var_os("USERPROFILE").map(PathBuf::from).as_deref() == Some(path.as_path());
                    let mut on = mine || app.settings.selected_users.iter().any(|s| s.eq_ignore_ascii_case(name));
                    ui.add_enabled_ui(!mine, |ui| {
                        if w::check(ui, &mut on, &format!("{name}{}", if mine { " (you — always cleaned)" } else { "" }), regular(13.5)) {
                            if on {
                                app.settings.selected_users.push(name.clone());
                            } else {
                                app.settings.selected_users.retain(|s| !s.eq_ignore_ascii_case(name));
                            }
                        }
                    });
                });
            }
        }
    });
    ui.add_space(10.0);
    let others = app.settings.other_profiles();
    if !others.is_empty() {
        if system::is_admin() {
            ui.label(RichText::new(format!("Also cleaning {} other account(s).", others.len())).font(regular(13.0)).color(GREEN()));
        } else {
            ui.label(RichText::new("Windows only lets Flash Cleaner reach other people's files when it runs as administrator.").font(regular(13.0)).color(ORANGE()));
            ui.add_space(6.0);
            if w::small(ui, "Restart as administrator", true).clicked() {
                app.settings.save();
                if system::relaunch_as_admin() {
                    ui.ctx().send_viewport_cmd(egui::ViewportCommand::Close);
                } else {
                    app.toast("Windows didn't allow it");
                }
            }
        }
    } else if app.settings.users_method != 0 {
        ui.label(RichText::new("There are no other accounts to clean.").font(regular(13.0)).color(MID_GREY()));
    }
}

// ---------------- dialogs ----------------

pub fn dialogs(app: &mut App, ctx: &egui::Context) {
    if let Some((text, until)) = app.toast.clone() {
        let now = ctx.input(|i| i.time);
        if now > until {
            app.toast = None;
        } else {
            let screen = ctx.screen_rect();
            egui::Area::new(egui::Id::new("toast")).order(egui::Order::Foreground).fixed_pos(pos2(screen.center().x - 200.0, screen.bottom() - 110.0)).show(ctx, |ui| {
                egui::Frame::none().fill(TOAST()).rounding(Rounding::same(RADIUS)).inner_margin(egui::Margin::symmetric(16.0, 10.0)).show(ui, |ui| {
                    ui.set_max_width(480.0);
                    ui.label(RichText::new(text).font(regular(13.5)).color(WHITE));
                });
            });
            ctx.request_repaint();
        }
    }
    if app.browser_ask.is_some() {
        browser_dialog(app, ctx);
        return;
    }
    let Some(c) = &app.confirm else { return };
    let (title, text, ok) = (c.title.clone(), c.text.clone(), c.ok.clone());
    let screen = ctx.screen_rect();
    egui::Area::new(egui::Id::new("dim")).order(egui::Order::Middle).fixed_pos(screen.min).show(ctx, |ui| {
        ui.painter().rect_filled(screen, Rounding::ZERO, Color32::from_black_alpha(90));
        ui.allocate_rect(screen, Sense::click());
    });
    let mut result: Option<bool> = None;
    egui::Area::new(egui::Id::new("confirm")).order(egui::Order::Foreground).anchor(Align2::CENTER_CENTER, vec2(0.0, 0.0)).show(ctx, |ui| {
        egui::Frame::none().fill(SURFACE()).rounding(Rounding::same(CARD_RADIUS)).stroke(Stroke::new(1.0, LINE_GREY())).shadow(egui::epaint::Shadow { offset: vec2(0.0, 8.0), blur: 28.0, spread: 0.0, color: Color32::from_black_alpha(40) }).inner_margin(egui::Margin::same(24.0)).show(ui, |ui| {
            ui.set_width(420.0);
            ui.label(RichText::new(title).font(bold(19.0)));
            ui.add_space(8.0);
            ui.label(RichText::new(text).font(regular(14.5)));
            ui.add_space(20.0);
            ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                if w::primary(ui, &ok, true).clicked() {
                    result = Some(true);
                }
                ui.add_space(8.0);
                if w::outline(ui, "Cancel", true).clicked() {
                    result = Some(false);
                }
            });
        });
    });
    if ctx.input(|i| i.key_pressed(egui::Key::Escape)) {
        result = Some(false);
    }
    if let Some(go) = result {
        if let Some(c) = app.confirm.take() {
            if go {
                crate::pages::run_pending(app, c.action);
            }
        }
    }
}


/// "These browsers are open" — close them and clean, clean anyway, or cancel.
fn browser_dialog(app: &mut App, ctx: &egui::Context) {
    let Some(ask) = &app.browser_ask else { return };
    let names: Vec<String> = ask.running.iter().map(|r| r.name.clone()).collect();
    let screen = ctx.screen_rect();
    egui::Area::new(egui::Id::new("dim_browsers")).order(egui::Order::Middle).fixed_pos(screen.min).show(ctx, |ui| {
        ui.painter().rect_filled(screen, Rounding::ZERO, Color32::from_black_alpha(90));
        ui.allocate_rect(screen, Sense::click());
    });
    // 0 cancel, 1 clean anyway, 2 close and clean
    let mut choice: Option<u8> = None;
    let mut never = !app.settings.warn_browsers;
    egui::Area::new(egui::Id::new("browsers")).order(egui::Order::Foreground).anchor(Align2::CENTER_CENTER, vec2(0.0, 0.0)).show(ctx, |ui| {
        egui::Frame::none().fill(SURFACE()).rounding(Rounding::same(CARD_RADIUS)).stroke(Stroke::new(1.0, LINE_GREY())).inner_margin(egui::Margin::same(24.0)).show(ui, |ui| {
            ui.set_width(460.0);
            ui.label(RichText::new(format!("Close {} first?", names.join(", "))).font(bold(19.0)));
            ui.add_space(8.0);
            ui.label(
                RichText::new("While a browser is open it keeps its history, cookies and session files locked, so most of them would be skipped. Flash Cleaner can close it for you the normal way — your tabs come back next time you open it.")
                    .font(regular(14.0)),
            );
            ui.add_space(10.0);
            w::check(ui, &mut never, "Don't ask again (change this in Options > Advanced)", regular(12.5));
            ui.add_space(14.0);
            ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                if w::primary(ui, "Close and clean", true).clicked() {
                    choice = Some(2);
                }
                ui.add_space(8.0);
                if w::outline(ui, "Clean anyway", true).clicked() {
                    choice = Some(1);
                }
                ui.add_space(8.0);
                if w::outline(ui, "Cancel", true).clicked() {
                    choice = Some(0);
                }
            });
        });
    });
    if never == app.settings.warn_browsers {
        app.settings.warn_browsers = !never;
        app.settings.save();
    }
    if ctx.input(|i| i.key_pressed(egui::Key::Escape)) {
        choice = Some(0);
    }
    let Some(c) = choice else { return };
    let Some(ask) = app.browser_ask.take() else { return };
    match c {
        2 => {
            app.toast(format!("Closing {}…", names.join(", ")));
            let running = ask.running;
            let then = ask.then;
            app.spawn(move || {
                let still = crate::browsers::close(&running);
                Msg::BrowsersClosed(still, then)
            });
        }
        1 => {
            app.browser_skip_once = true;
            crate::pages::run_pending(app, ask.then);
        }
        _ => {}
    }
}


// ---------------- Tools > Windows Clean-up ----------------

pub fn wincleanup_msg(app: &mut App, m: crate::wincleanup::Msg) {
    use crate::wincleanup::Msg as W;
    let st = &mut app.tools.wc;
    match m {
        W::Old(v) => {
            st.old_loading = false;
            st.remove_old = false;
            st.old = Some(v);
        }
        W::Store(r) => {
            st.analysing = false;
            if let Ok(info) = &r {
                st.do_store = info.recommended;
            }
            st.store = Some(r);
        }
        W::Done(r) => {
            let (msg, ok) = match r {
                Ok(t) => (format!("Done: {t}"), true),
                Err(e) => (e, false),
            };
            st.cleaning = false;
            st.result = Some((msg.clone(), ok));
            st.store = None;
            st.old = None;
            st.old_loading = true;
            app.toast(msg);
            app.spawn(|| Msg::WinCleanup(crate::wincleanup::Msg::Old(crate::wincleanup::old_installs())));
        }
    }
}

fn wincleanup_tool(app: &mut App, ui: &mut Ui) {
    use crate::wincleanup::Msg as W;
    w::heading(ui, "Windows Clean-up");
    w::sub(ui, "Removes what Windows Update leaves behind, using Windows' own clean-up tools. Windows asks for permission once.");
    ui.add_space(10.0);
    if !app.tools.wc.init {
        app.tools.wc.init = true;
        app.tools.wc.do_store = true;
        app.tools.wc.old_loading = true;
        app.spawn(|| Msg::WinCleanup(W::Old(crate::wincleanup::old_installs())));
    }
    let busy = app.tools.wc.cleaning || app.tools.wc.analysing;
    let mut analyse = false;
    let mut run = false;
    let st = &mut app.tools.wc;
    w::card(ui, |ui| {
        ui.label(RichText::new("Windows Update files (component store)").font(bold(15.0)));
        ui.label(RichText::new("Old versions of system files kept after updates. Windows' DISM tool removes the ones no longer needed.").font(regular(12.5)).color(MID_GREY()));
        ui.add_space(6.0);
        match &st.store {
            None if st.analysing => {
                ui.label(RichText::new("Analysing the component store… this can take a few minutes.").font(regular(13.0)).color(MID_GREY()));
                w::busy(ui, 300.0);
            }
            None => {
                if w::small(ui, "Analyse", false).clicked() && !busy {
                    analyse = true;
                }
            }
            Some(Err(e)) => {
                ui.label(RichText::new(e).font(regular(13.0)).color(RED()));
                if w::small(ui, "Try again", false).clicked() && !busy {
                    analyse = true;
                }
            }
            Some(Ok(info)) => {
                for (k, v) in &info.lines {
                    ui.horizontal(|ui| {
                        cell(ui, 300.0, k, regular(12.5), MID_GREY());
                        ui.label(RichText::new(v).font(bold(12.5)));
                    });
                }
                ui.add_space(4.0);
                ui.label(RichText::new(if info.recommended { "Windows recommends a clean-up." } else { "Windows doesn't think a clean-up is needed right now." }).font(bold(13.0)).color(if info.recommended { ORANGE() } else { GREEN() }));
            }
        }
        ui.add_space(6.0);
        w::check(ui, &mut st.do_store, "Clean up the component store", regular(13.5));
        ui.horizontal(|ui| {
            ui.add_space(26.0);
            w::check(ui, &mut st.reset_base, "Also remove superseded versions completely (/ResetBase)", regular(12.5));
        });
        ui.horizontal(|ui| {
            ui.add_space(52.0);
            ui.label(RichText::new("Frees more space, but updates already installed can no longer be uninstalled.").font(regular(12.0)).color(MID_GREY()));
        });
    });
    ui.add_space(10.0);
    w::card(ui, |ui| {
        ui.label(RichText::new("Previous Windows installation").font(bold(15.0)));
        ui.label(RichText::new("After a big Windows upgrade, the old Windows is kept for 10 days so you can go back. Removing it frees space but you can no longer go back.").font(regular(12.5)).color(MID_GREY()));
        ui.add_space(6.0);
        match &st.old {
            None => {
                ui.label(RichText::new("Measuring…").font(regular(13.0)).color(MID_GREY()));
                w::busy(ui, 200.0);
            }
            Some(v) if v.is_empty() => {
                ui.label(RichText::new("None on this PC").font(bold(13.0)).color(GREEN()));
            }
            Some(v) => {
                for o in v {
                    ui.horizontal(|ui| {
                        cell(ui, 340.0, o.label, regular(13.0), TEXT());
                        ui.label(RichText::new(format!("{}{}", if o.partial { "at least " } else { "" }, human(o.bytes))).font(bold(13.0)));
                    });
                }
                ui.add_space(4.0);
                w::check(ui, &mut st.remove_old, "Remove them (you won't be able to go back to the previous Windows)", regular(13.5));
            }
        }
    });
    ui.add_space(12.0);
    ui.horizontal(|ui| {
        let can = (st.do_store || st.remove_old) && !busy;
        if w::primary(ui, "Clean up", can).clicked() && can {
            run = true;
        }
        if st.cleaning {
            ui.label(RichText::new("Cleaning… this can take 10–30 minutes. You can keep using your PC.").font(regular(13.0)).color(MID_GREY()));
        }
    });
    if st.cleaning {
        w::busy(ui, 420.0);
    }
    if let Some((msg, ok)) = &st.result {
        ui.add_space(6.0);
        ui.label(RichText::new(msg).font(bold(13.5)).color(if *ok { GREEN() } else { RED() }));
    }
    if analyse {
        app.tools.wc.analysing = true;
        app.spawn(|| Msg::WinCleanup(W::Store(crate::wincleanup::analyse_store())));
    }
    if run {
        let (a, b, c) = (app.tools.wc.do_store, app.tools.wc.reset_base && app.tools.wc.do_store, app.tools.wc.remove_old);
        app.tools.wc.cleaning = true;
        app.tools.wc.result = None;
        app.spawn(move || Msg::WinCleanup(W::Done(crate::wincleanup::clean(a, b, c))));
    }
}


// ---------------- Options > Schedule ----------------

fn schedule_options(app: &mut App, ui: &mut Ui) {
    w::heading(ui, "Schedule");
    w::sub(ui, "Clean automatically with Windows Task Scheduler. The items ticked in Custom Clean are cleaned in the background; open browsers are skipped and cleaned next time.");
    ui.add_space(10.0);
    if app.tools.sched_next.is_none() && !app.tools.sched_busy {
        app.tools.sched_busy = true;
        app.spawn(|| Msg::ScheduleStatus(crate::schedule::next_run()));
    }
    let mut save = false;
    let s = &mut app.settings;
    w::card(ui, |ui| {
        ui.label(RichText::new("Run Custom Clean").font(bold(15.0)));
        ui.add_space(4.0);
        ui.horizontal(|ui| {
            ui.radio_value(&mut s.schedule, 0, "Never");
            ui.radio_value(&mut s.schedule, 1, "Every day");
            ui.radio_value(&mut s.schedule, 2, "Every week");
        });
        if s.schedule > 0 {
            ui.add_space(6.0);
            ui.horizontal(|ui| {
                if s.schedule == 2 {
                    ui.label(RichText::new("on").font(regular(13.5)));
                    egui::ComboBox::from_id_salt("sched_day").width(130.0).selected_text(crate::schedule::DAYS[(s.schedule_day as usize).min(6)]).show_ui(ui, |ui| {
                        for (i, d) in crate::schedule::DAYS.iter().enumerate() {
                            ui.selectable_value(&mut s.schedule_day, i as u8, *d);
                        }
                    });
                }
                ui.label(RichText::new("at").font(regular(13.5)));
                ui.add(egui::DragValue::new(&mut s.schedule_hour).range(0..=23).custom_formatter(|v, _| format!("{:02}", v as u8)));
                ui.label(":");
                ui.add(egui::DragValue::new(&mut s.schedule_min).range(0..=59).speed(0.5).custom_formatter(|v, _| format!("{:02}", v as u8)));
            });
            ui.add_space(4.0);
            ui.label(RichText::new("If the PC is off at that time, the clean runs the next time it's on. It doesn't start while the laptop is on battery.").font(regular(12.0)).color(MID_GREY()));
            if !crate::system::is_admin() {
                ui.label(RichText::new("Tip: save the schedule while Flash Cleaner runs as administrator so scheduled cleans can also clean system folders and remove files in use at restart.").font(regular(12.0)).color(MID_GREY()));
            }
        }
        ui.add_space(8.0);
        ui.horizontal(|ui| {
            if w::small(ui, "Save schedule", true).clicked() {
                save = true;
            }
            match &app.tools.sched_next {
                Some(Some(t)) => {
                    ui.label(RichText::new(format!("Scheduled — {t}")).font(regular(12.5)).color(GREEN()));
                }
                Some(None) => {
                    ui.label(RichText::new("No schedule is set").font(regular(12.5)).color(MID_GREY()));
                }
                None => {}
            }
        });
        if let Some((m, ok)) = &app.tools.sched_msg {
            ui.label(RichText::new(m).font(regular(12.5)).color(if *ok { GREEN() } else { RED() }));
        }
    });
    if save && !app.tools.sched_busy {
        app.settings.save();
        let snapshot = app.settings.clone();
        app.tools.sched_busy = true;
        app.tools.sched_msg = None;
        app.spawn(move || Msg::ScheduleApplied(crate::schedule::apply(&snapshot)));
    }
}

// ---------------- Options > History ----------------

fn history_options(app: &mut App, ui: &mut Ui) {
    w::heading(ui, "History");
    w::sub(ui, "Every clean — Custom Clean, Health Check and scheduled — with what it removed.");
    ui.add_space(10.0);
    if app.history.is_none() {
        app.history = Some(crate::history::load());
    }
    let list = app.history.clone().unwrap_or_default();
    let total: u64 = list.iter().map(|e| e.bytes).sum();
    let mut clear = false;
    ui.horizontal(|ui| {
        ui.label(RichText::new(format!("{} freed in {} clean{}", human(total), list.len(), if list.len() == 1 { "" } else { "s" })).font(bold(15.0)));
        ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
            if w::small(ui, "Clear history", false).clicked() {
                clear = true;
            }
            if w::small(ui, "Refresh", false).clicked() {
                app.history = None;
            }
        });
    });
    ui.add_space(6.0);
    if list.is_empty() {
        w::body(ui, "Nothing cleaned yet.");
    }
    for (n, e) in list.iter().enumerate().take(300) {
        let mut head = format!("{}  ·  {}  ·  {} removed  ·  {} files", e.when, e.source, human(e.bytes), e.files);
        if e.at_restart > 0 {
            head += &format!("  ·  {} at restart", e.at_restart);
        }
        if e.skipped > 0 {
            head += &format!("  ·  {} skipped", e.skipped);
        }
        egui::CollapsingHeader::new(RichText::new(head).font(regular(13.0))).id_salt(("hist", n)).default_open(false).show(ui, |ui| {
            if e.items.is_empty() {
                ui.label(RichText::new("Nothing needed cleaning.").font(regular(12.5)).color(MID_GREY()));
            }
            for (t, b, c) in &e.items {
                ui.horizontal(|ui| {
                    cell(ui, 360.0, t, regular(12.5), TEXT());
                    cell(ui, 90.0, &human(*b), regular(12.5), MID_GREY());
                    cell(ui, 90.0, &format!("{c} files"), regular(12.5), MID_GREY());
                });
            }
        });
    }
    if clear {
        crate::history::clear();
        app.history = None;
        app.toast("Clean history cleared");
    }
}


// ---------------- Tools > Manage Pools ----------------

pub enum PoolDialog {
    Add { pool: String, picks: std::collections::BTreeSet<String>, rebalance: bool, understood: bool },
    Remove { pool: String, id: String },
}

fn load_pools(app: &mut App) {
    if app.tools.pools_loading {
        return;
    }
    app.tools.pools_loading = true;
    app.spawn(|| {
        let (p, f) = crate::storage::pool_info();
        Msg::Pools(p, f)
    });
}

const GB: u64 = 1024 * 1024 * 1024;

/// Sizes for pools and drives: TB once they're that big.
fn sz(b: u64) -> String {
    crate::storage::size_text(b)
}

fn plural(n: usize, one: &str, many: &str) -> String {
    format!("{n} {}", if n == 1 { one } else { many })
}

fn pools_tool(app: &mut App, ui: &mut Ui) {
    w::heading(ui, "Manage Pools");
    w::sub(ui, "Add drives to a Windows Storage Spaces pool, or take one out safely. Flash Cleaner checks that every file keeps its copies before anything is removed.");
    ui.add_space(10.0);
    let status = app.tools.pool_status.lock().map(|s| s.clone()).unwrap_or_default();
    if app.tools.pool_free.is_none() || status.finished != app.tools.pool_seen_done {
        app.tools.pool_seen_done = status.finished;
        load_pools(app);
    }
    let Some(free) = app.tools.pool_free.clone() else {
        ui.label(RichText::new("Reading your storage pools…").font(regular(13.0)).color(MID_GREY()));
        ui.add_space(6.0);
        w::busy(ui, 260.0);
        return;
    };
    let pools = app.tools.pools.clone();
    let loading = app.tools.pools_loading;
    let addable = free.iter().filter(|f| f.can_pool).count();
    let running = status.running;
    let mut open: Option<PoolDialog> = None;
    let mut rebalance: Option<String> = None;
    let mut repair: Option<String> = None;
    let mut refresh = false;
    let mut stop = false;

    ui.horizontal(|ui| {
        ui.label(RichText::new(if pools.is_empty() { "No pools".to_string() } else { plural(pools.len(), "pool", "pools") }).font(bold(15.0)));
        ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
            if w::small(ui, "Refresh", false).clicked() && !loading {
                refresh = true;
            }
            if loading {
                ui.label(RichText::new("Reading…").font(regular(12.5)).color(MID_GREY()));
            }
        });
    });
    ui.add_space(6.0);

    if pools.is_empty() {
        w::card(ui, |ui| {
            ui.label(RichText::new("There are no storage pools on this PC").font(bold(15.0)));
            ui.label(
                RichText::new("Make one in Settings › System › Storage › Advanced storage settings › Storage Spaces (on Windows Server: Server Manager › File and Storage Services › Storage Pools). It then shows here so you can add and remove its drives.")
                    .font(regular(13.0))
                    .color(MID_GREY()),
            );
            if addable > 0 {
                ui.label(RichText::new(format!("{} here could go in a new pool.", plural(addable, "empty drive", "empty drives"))).font(regular(13.0)));
            }
        });
    }

    for p in &pools {
        w::card(ui, |ui| {
            let healthy = p.healthy();
            let can = !running && !p.view_only();
            // Buttons sit on the title row when there's room, otherwise on their own row.
            let narrow = ui.available_width() < 640.0;
            let mut buttons = |ui: &mut Ui| {
                if p.view_only() {
                    return;
                }
                if w::small(ui, "Add drives…", true).clicked() && can {
                    open = Some(PoolDialog::Add { pool: p.name.clone(), picks: Default::default(), rebalance: true, understood: false });
                }
                ui.add_space(4.0);
                if !healthy {
                    if w::small(ui, "Repair pool", false).clicked() && can {
                        repair = Some(p.name.clone());
                    }
                    ui.add_space(4.0);
                }
                if w::small(ui, "Rebalance pool", false).clicked() && can {
                    rebalance = Some(p.name.clone());
                }
            };
            ui.horizontal(|ui| {
                ui.label(RichText::new(&p.name).font(bold(16.0)));
                let h = if healthy { "Healthy".to_string() } else if p.health.eq_ignore_ascii_case("Healthy") { "Needs attention".to_string() } else { p.health.clone() };
                w::chip(ui, &h, if healthy { GREEN() } else { RED() }, if healthy { LIGHT_GREEN() } else { LIGHT_GREY() });
                if p.view_only() {
                    w::chip(ui, if p.clustered { "Cluster · view only" } else { "Read-only" }, MID_GREY(), LIGHT_GREY());
                } else if p.imbalance() >= crate::storage::REBALANCE_SUGGEST_GAP {
                    w::chip(ui, "Rebalance suggested", ORANGE(), LIGHT_GREY());
                } else if p.disks.len() > 1 {
                    w::chip(ui, "Evenly spread", GREEN(), LIGHT_GREEN());
                }
                if !narrow {
                    ui.with_layout(Layout::right_to_left(Align::Center), |ui| buttons(ui));
                }
            });
            ui.label(
                RichText::new(format!("{} used of {} · {}", sz(p.used), sz(p.size), plural(p.disks.len(), "drive", "drives")))
                    .font(regular(12.5))
                    .color(MID_GREY()),
            );
            if narrow {
                ui.horizontal(|ui| buttons(ui));
            }
            if p.clustered {
                ui.label(RichText::new("This is a Storage Spaces Direct (cluster) pool. Its drives are managed by the cluster — use Failover Cluster Manager or Windows Admin Center to change them.").font(regular(12.5)).color(MID_GREY()));
            }
            ui.add_space(6.0);

            // Storage spaces made from the pool.
            for sp in &p.spaces {
                let need = sp.min_drives();
                ui.horizontal_wrapped(|ui| {
                    ui.label(RichText::new(sp.display()).font(bold(13.5)));
                    ui.label(
                        RichText::new(format!("{} · needs {} · {}{} · {} used", sp.kind(), plural(need, "drive", "drives"), sz(sp.size), if sp.thin { " (thin)" } else { "" }, sz(sp.footprint)))
                            .font(regular(12.5))
                            .color(MID_GREY()),
                    );
                    if !sp.healthy() {
                        w::chip(ui, &sp.health, RED(), LIGHT_GREY());
                    }
                });
            }
            let promised = p.promised();
            if promised > p.size {
                ui.label(
                    RichText::new(format!("Thin storage spaces here can grow to {}, more than the pool's {}. If the pool fills up Windows takes them offline, so add drives before it gets full.", sz(promised), sz(p.size)))
                        .font(regular(12.5))
                        .color(ORANGE()),
                );
            }
            ui.add_space(8.0);

            // The pool's drives: name and details on the left, fill bar, then the button.
            let wcol = ui.available_width();
            for (i, d) in p.disks.iter().enumerate() {
                if i > 0 {
                    let y = ui.cursor().top() - 2.0;
                    ui.painter().line_segment([pos2(ui.max_rect().left(), y), pos2(ui.max_rect().right(), y)], Stroke::new(1.0, LINE_GREY()));
                }
                let fill = if d.size > 0 { d.used as f32 / d.size as f32 } else { 0.0 };
                let chip_text: Option<(String, Color32)> = if let Some(prob) = d.problem() {
                    Some((prob, RED()))
                } else if d.retired() {
                    Some((if d.used < GB { "Ready to remove".to_string() } else { "Retired".to_string() }, ORANGE()))
                } else if !d.takes_data() {
                    Some((d.usage.clone(), MID_GREY()))
                } else {
                    None
                };
                let chip_w = if chip_text.is_some() { 130.0 } else { 0.0 };
                let left_w = (wcol - 280.0 - chip_w).max(170.0);
                ui.horizontal(|ui| {
                    ui.allocate_ui_with_layout(vec2(left_w, 44.0), Layout::top_down(Align::Min), |ui| {
                        ui.spacing_mut().item_spacing.y = 0.0;
                        cell(ui, left_w, &format!("{} · {}", d.label(), d.name), bold(13.5), TEXT());
                        cell(ui, left_w, &format!("{} {} · {} of {} used", d.bus, d.media, sz(d.used), sz(d.size)), regular(12.0), MID_GREY());
                    });
                    let (bar, _) = ui.allocate_exact_size(vec2(110.0, 6.0), Sense::hover());
                    ui.painter().rect_filled(bar, Rounding::same(3.0), LIGHT_GREY());
                    let mut fr = bar;
                    fr.set_width(bar.width() * fill.clamp(0.0, 1.0));
                    ui.painter().rect_filled(fr, Rounding::same(3.0), SELECTED());
                    ui.label(RichText::new(format!("{:.0}%", fill * 100.0)).font(bold(12.5)).color(TEXT()));
                    if let Some((t, c)) = &chip_text {
                        w::chip(ui, t, *c, LIGHT_GREY());
                    }
                    ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                        if !p.view_only() {
                            let label = if d.retired() && d.used < GB { "Take out…" } else { "Remove…" };
                            if w::small(ui, label, false).clicked() && !running {
                                open = Some(PoolDialog::Remove { pool: p.name.clone(), id: d.id.clone() });
                            }
                        }
                    });
                });
                ui.add_space(4.0);
            }

            if status.pool == p.name && (running || status.result.is_some()) {
                ui.add_space(8.0);
                pool_progress(ui, &status, &mut stop);
            }
            if addable > 0 && !p.view_only() {
                ui.add_space(4.0);
                if w::link(ui, &format!("{} can be added", plural(addable, "more drive", "more drives")), 13.0).clicked() && can {
                    open = Some(PoolDialog::Add { pool: p.name.clone(), picks: Default::default(), rebalance: true, understood: false });
                }
            }
        });
        ui.add_space(10.0);
    }
    ui.label(RichText::new("Optimise, TRIM and Offline repair of the drive letters stay in Tools › Storage Space.").font(regular(12.5)).color(MID_GREY()));

    if refresh {
        load_pools(app);
    }
    if stop {
        crate::storage::stop_pool_job(&app.tools.pool_status);
    }
    if let Some(d) = open {
        app.tools.pool_dialog = Some(d);
    }
    if let Some(name) = rebalance {
        app.tools.pool_pick = Some(name.clone());
        app.ask(
            "Rebalance pool",
            &format!("Spread the data in \"{name}\" evenly across its drives? Nothing is deleted and you can keep using it; large pools can take hours. Windows will ask for permission."),
            "Rebalance",
            Pending::RebalancePool,
        );
    }
    if let Some(name) = repair {
        app.tools.pool_pick = Some(name.clone());
        app.ask(
            "Repair pool",
            &format!("Rebuild the missing copies in \"{name}\" on its working drives? Nothing is deleted and you can keep using it. Windows will ask for permission."),
            "Repair",
            Pending::RepairPool,
        );
    }
    let ctx = ui.ctx().clone();
    pool_dialog(app, &ctx);
}

/// Progress of the running pool job (or its result) inside the pool's card.
fn pool_progress(ui: &mut Ui, st: &crate::storage::PoolStatus, stop: &mut bool) {
    use crate::storage::PoolAction;
    if !st.running {
        if let Some((msg, ok)) = &st.result {
            ui.label(RichText::new(msg).font(bold(13.5)).color(if *ok { GREEN() } else { RED() }));
        }
        return;
    }
    let title = match st.action {
        PoolAction::Rebalance => "Rebalancing the pool".to_string(),
        PoolAction::Add => format!("Adding {}", st.disk),
        PoolAction::Remove => format!("Taking {} out", st.disk),
        PoolAction::Repair => "Repairing — rebuilding missing copies".to_string(),
    };
    ui.label(RichText::new(title).font(bold(14.0)));
    if st.action == PoolAction::Remove {
        ui.horizontal(|ui| {
            for (i, name) in ["Prepare", "Move data", "Take out"].iter().enumerate() {
                let n = i as u8 + 1;
                let text = format!("{n} · {name}");
                if st.step > n {
                    w::chip(ui, &format!("{text} · done"), GREEN(), LIGHT_GREEN());
                } else if st.step == n {
                    w::chip(ui, &text, WHITE, SELECTED());
                } else {
                    w::chip(ui, &text, MID_GREY(), LIGHT_GREY());
                }
            }
        });
    }
    match st.percent {
        Some(p) if st.step >= 2 => {
            ui.horizontal(|ui| {
                w::progress(ui, p / 100.0, 420.0);
                ui.label(RichText::new(format!("{p:.0}%")).font(bold(13.0)));
            });
        }
        _ => w::busy(ui, 420.0),
    }
    let note = if st.step == 0 {
        "Waiting for the Windows permission prompt…"
    } else {
        match st.action {
            PoolAction::Remove => "You can keep using the pool; its files keep their copies the whole time. Big pools can take hours.",
            PoolAction::Add => "Windows is adding the drive to the pool.",
            _ => "You can keep using the pool while this runs; big pools can take hours.",
        }
    };
    ui.label(RichText::new(note).font(regular(12.5)).color(MID_GREY()));
    if st.stopping {
        ui.label(RichText::new("Stopping — putting the drive back in use…").font(bold(13.0)).color(ORANGE()));
    } else if matches!(st.action, PoolAction::Remove | PoolAction::Rebalance) && st.step >= 1 {
        let label = if st.action == PoolAction::Remove { format!("Stop and keep {}", st.disk) } else { "Stop".to_string() };
        if w::small(ui, &label, false).clicked() {
            *stop = true;
        }
    }
    ui.ctx().request_repaint_after(std::time::Duration::from_millis(800));
}

/// Pass / warning / fail mark for the safety checks.
fn check_mark(ui: &mut Ui, level: crate::storage::Level) {
    use crate::storage::Level;
    let (r, _) = ui.allocate_exact_size(vec2(18.0, 18.0), Sense::hover());
    let p = ui.painter();
    let c = r.center();
    let ink = Stroke::new(2.2, WHITE);
    match level {
        Level::Pass => {
            p.circle_filled(c, 9.0, GREEN());
            p.line_segment([c + vec2(-4.0, 0.5), c + vec2(-1.2, 3.3)], ink);
            p.line_segment([c + vec2(-1.2, 3.3), c + vec2(4.2, -2.8)], ink);
        }
        Level::Fail => {
            p.circle_filled(c, 9.0, RED());
            p.line_segment([c + vec2(-3.5, -3.5), c + vec2(3.5, 3.5)], ink);
            p.line_segment([c + vec2(3.5, -3.5), c + vec2(-3.5, 3.5)], ink);
        }
        Level::Warn => {
            p.circle_filled(c, 9.0, ORANGE());
            p.line_segment([c + vec2(0.0, -4.5), c + vec2(0.0, 1.5)], ink);
            p.circle_filled(c + vec2(0.0, 4.5), 1.3, WHITE);
        }
    }
}

enum PoolAct {
    Add { pool: String, ids: Vec<String>, labels: String, rebalance: bool },
    Remove { pool: String, id: String, label: String },
    Repair(String),
    OpenAdd(String),
}

/// The Add drives and Remove drive dialogs.
fn pool_dialog(app: &mut App, ctx: &egui::Context) {
    let Some(mut dlg) = app.tools.pool_dialog.take() else { return };
    let pools = app.tools.pools.clone();
    let free = app.tools.pool_free.clone().unwrap_or_default();
    let screen = ctx.screen_rect();
    egui::Area::new(egui::Id::new("dim_pool")).order(egui::Order::Middle).fixed_pos(screen.min).show(ctx, |ui| {
        ui.painter().rect_filled(screen, Rounding::ZERO, Color32::from_black_alpha(90));
        ui.allocate_rect(screen, Sense::click());
    });
    let mut close = false;
    let mut act: Option<PoolAct> = None;
    egui::Area::new(egui::Id::new("pool_dialog")).order(egui::Order::Foreground).anchor(Align2::CENTER_CENTER, vec2(0.0, 0.0)).show(ctx, |ui| {
        egui::Frame::none()
            .fill(SURFACE())
            .rounding(Rounding::same(CARD_RADIUS))
            .stroke(Stroke::new(1.0, LINE_GREY()))
            .shadow(egui::epaint::Shadow { offset: vec2(0.0, 8.0), blur: 28.0, spread: 0.0, color: Color32::from_black_alpha(40) })
            .inner_margin(egui::Margin::same(24.0))
            .show(ui, |ui| {
                ui.set_width(560.0);
                ui.spacing_mut().item_spacing.y = 8.0;
                match &mut dlg {
                    PoolDialog::Add { pool, picks, rebalance, understood } => {
                        let Some(p) = pools.iter().find(|x| x.name == *pool) else {
                            close = true;
                            return;
                        };
                        picks.retain(|id| free.iter().any(|f| f.id == *id && f.can_pool));
                        ui.label(RichText::new(format!("Add drives to “{}”", p.name)).font(bold(19.0)));
                        ui.label(RichText::new("Only empty drives that aren't in a pool can be added. The Windows drive is never listed.").font(regular(13.5)).color(MID_GREY()));
                        if free.is_empty() {
                            ui.label(RichText::new("No other drives were found. Plug in or attach an empty drive, then press Refresh.").font(regular(13.5)));
                        }
                        egui::Frame::none().stroke(Stroke::new(1.0, LINE_GREY())).rounding(Rounding::same(RADIUS)).inner_margin(egui::Margin::same(10.0)).show(ui, |ui| {
                            ui.set_min_width(ui.available_width());
                            for f in &free {
                                let text = format!("{} · {} · {} {} · {}", f.label(), f.name, f.bus, f.media, sz(f.size));
                                if f.can_pool {
                                    let mut on = picks.contains(&f.id);
                                    if w::check(ui, &mut on, &text, regular(13.5)) {
                                        if on {
                                            picks.insert(f.id.clone());
                                        } else {
                                            picks.remove(&f.id);
                                        }
                                        *understood = false;
                                    }
                                } else {
                                    ui.label(RichText::new(format!("{text} — can't be added: {}", if f.reason.is_empty() { "Windows won't pool it" } else { &f.reason })).font(regular(13.0)).color(MID_GREY()));
                                }
                            }
                        });
                        let chosen: Vec<&crate::storage::FreeDisk> = free.iter().filter(|f| picks.contains(&f.id)).collect();
                        let added: u64 = chosen.iter().map(|f| f.size).sum();
                        let labels = chosen.iter().map(|f| f.label()).collect::<Vec<_>>().join(", ");
                        ui.label(RichText::new("Everything on the drives you add is erased — Windows makes them part of the pool.").font(bold(13.0)).color(RED()));
                        if chosen.iter().any(|f| f.usb()) {
                            ui.label(RichText::new("USB drives can disconnect when the PC sleeps or a cable is knocked, which leaves the pool degraded. Only use one that stays plugged in.").font(regular(13.0)).color(ORANGE()));
                        }
                        if !chosen.is_empty() {
                            let mut lines = vec![format!("After adding: pool {} → {}.", sz(p.size), sz(p.size + added))];
                            for sp in &p.spaces {
                                if sp.is_mirror() {
                                    lines.push(format!("{} keeps {} copies of each file, so about {} more protected space.", sp.display(), sp.copies.max(2), sz(added / sp.copies.max(2) as u64)));
                                } else if sp.is_parity() {
                                    lines.push(format!("{} uses parity, so a bit less than that is usable.", sp.display()));
                                }
                            }
                            egui::Frame::none().fill(LIGHT_GREY()).rounding(Rounding::same(RADIUS)).inner_margin(egui::Margin::same(10.0)).show(ui, |ui| {
                                ui.set_min_width(ui.available_width());
                                for l in lines {
                                    ui.label(RichText::new(l).font(regular(13.0)));
                                }
                            });
                        }
                        w::check(ui, rebalance, "Rebalance afterwards so the new drives share the work", regular(13.5));
                        if !chosen.is_empty() {
                            w::check(ui, understood, &format!("I understand {labels} will be erased"), bold(13.5));
                        }
                        ui.add_space(6.0);
                        ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                            let go = !chosen.is_empty() && *understood;
                            let n = chosen.len();
                            if w::primary(ui, &format!("Add {}", plural(n.max(1), "drive", "drives")), go).clicked() && go {
                                act = Some(PoolAct::Add { pool: pool.clone(), ids: chosen.iter().map(|f| f.id.clone()).collect(), labels: labels.clone(), rebalance: *rebalance });
                            }
                            ui.add_space(8.0);
                            if w::outline(ui, "Cancel", true).clicked() {
                                close = true;
                            }
                        });
                    }
                    PoolDialog::Remove { pool, id } => {
                        let Some(p) = pools.iter().find(|x| x.name == *pool) else {
                            close = true;
                            return;
                        };
                        let (Some(d), Some(plan)) = (p.disks.iter().find(|x| x.id == *id), crate::storage::removal_plan(p, id)) else {
                            close = true;
                            return;
                        };
                        let title = if plan.blocked { format!("{} can't be removed right now", d.label()) } else { format!("Remove {} from “{}”?", d.label(), p.name) };
                        ui.label(RichText::new(title).font(bold(19.0)));
                        ui.label(RichText::new(format!("{} · {} · holds {} of pool data", d.name, sz(d.size), sz(d.used))).font(regular(13.5)).color(MID_GREY()));
                        for c in &plan.checks {
                            ui.horizontal(|ui| {
                                check_mark(ui, c.level);
                                ui.horizontal_wrapped(|ui| {
                                    ui.spacing_mut().item_spacing.x = 4.0;
                                    ui.label(RichText::new(&c.title).font(bold(13.5)));
                                    ui.label(RichText::new(format!("— {}", c.detail)).font(regular(13.5)));
                                });
                            });
                        }
                        let degraded = plan.reasons.contains(&"degraded");
                        let cluster = plan.reasons.contains(&"cluster");
                        if plan.blocked {
                            let mut steps: Vec<&str> = Vec::new();
                            if cluster {
                                steps.push("Manage this pool's drives with Failover Cluster Manager or Windows Admin Center.");
                            }
                            if degraded {
                                steps.push("Reconnect the drive that isn't working (cable, power, or the VM's disk setting), then press Repair pool.");
                                steps.push("Or add a new drive, then press Repair pool, so Windows rebuilds the missing copies on it.");
                            }
                            if plan.reasons.contains(&"drives") {
                                steps.push("Add another drive first, then remove this one.");
                            }
                            if plan.reasons.contains(&"space") {
                                steps.push("Add a drive, or delete files from the storage space so there's room, then try again.");
                            }
                            if !cluster {
                                steps.push("When every check is green, the drive can be removed.");
                            }
                            egui::Frame::none().fill(LIGHT_GREY()).stroke(Stroke::new(1.0, RED())).rounding(Rounding::same(RADIUS)).inner_margin(egui::Margin::same(12.0)).show(ui, |ui| {
                                ui.set_min_width(ui.available_width());
                                ui.label(RichText::new("Removing it now could lose files, so Flash Cleaner won't do it. To fix it:").font(bold(13.0)).color(RED()));
                                for (i, s) in steps.iter().enumerate() {
                                    ui.label(RichText::new(format!("{}. {s}", i + 1)).font(regular(13.0)));
                                }
                            });
                            ui.add_space(6.0);
                            ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                                if degraded && !cluster {
                                    if w::primary(ui, "Repair pool", true).clicked() {
                                        act = Some(PoolAct::Repair(pool.clone()));
                                    }
                                    ui.add_space(8.0);
                                }
                                if !cluster && free.iter().any(|f| f.can_pool) {
                                    if w::outline(ui, "Add a drive…", true).clicked() {
                                        act = Some(PoolAct::OpenAdd(pool.clone()));
                                    }
                                    ui.add_space(8.0);
                                }
                                if w::outline(ui, "Close", true).clicked() {
                                    close = true;
                                }
                            });
                        } else {
                            let label = d.label();
                            egui::Frame::none().fill(LIGHT_GREY()).rounding(Rounding::same(RADIUS)).inner_margin(egui::Margin::same(12.0)).show(ui, |ui| {
                                ui.set_min_width(ui.available_width());
                                ui.columns(3, |cols| {
                                    let steps = [
                                        ("1 · Prepare", format!("No new data goes to {label}.")),
                                        ("2 · Move data", "Copied to the other drives; the pool stays usable the whole time.".to_string()),
                                        ("3 · Take out", format!("{label} leaves the pool, empty.")),
                                    ];
                                    for (col, (t, d)) in cols.iter_mut().zip(steps.iter()) {
                                        col.label(RichText::new(*t).font(bold(13.0)).color(ACCENT_TEXT()));
                                        col.label(RichText::new(d).font(regular(12.5)).color(MID_GREY()));
                                    }
                                });
                            });
                            ui.label(
                                RichText::new("Big pools can take hours. Windows asks for permission once. You can stop at any time — the drive is put back in use and nothing is lost.")
                                    .font(regular(12.5))
                                    .color(MID_GREY()),
                            );
                            ui.add_space(6.0);
                            ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                                if w::primary(ui, "Move data and remove", true).clicked() {
                                    act = Some(PoolAct::Remove { pool: pool.clone(), id: id.clone(), label: label.clone() });
                                }
                                ui.add_space(8.0);
                                if w::outline(ui, "Cancel", true).clicked() {
                                    close = true;
                                }
                            });
                        }
                    }
                }
            });
    });
    if ctx.input(|i| i.key_pressed(egui::Key::Escape)) {
        close = true;
    }
    let status = app.tools.pool_status.clone();
    let c = app.ctx.clone();
    match act {
        Some(PoolAct::Add { pool, ids, labels, rebalance }) => crate::storage::add_pool_disks(pool, ids, labels, rebalance, status, c),
        Some(PoolAct::Remove { pool, id, label }) => crate::storage::remove_pool_disk(pool, id, label, status, c),
        Some(PoolAct::Repair(pool)) => crate::storage::repair_pool(pool, status, c),
        Some(PoolAct::OpenAdd(pool)) => {
            app.tools.pool_dialog = Some(PoolDialog::Add { pool, picks: Default::default(), rebalance: true, understood: false });
            return;
        }
        None => {
            if !close {
                app.tools.pool_dialog = Some(dlg);
            }
        }
    }
}


// ---------------- Options > About > Updates ----------------

/// Flash Cleaner's own updates from GitHub releases (same as Flash Title Cards), plus the two
/// background-check switches.
fn updates_card(app: &mut App, ui: &mut Ui) {
    use crate::update::{self, State};
    let state = app.update.lock().map(|s| s.clone()).unwrap_or(State::Idle);
    let busy = matches!(state, State::Checking | State::Downloading(..) | State::Installing);
    if busy {
        ui.ctx().request_repaint_after(std::time::Duration::from_millis(300));
    }
    let mut check = false;
    let mut install: Option<update::Release> = None;
    w::card(ui, |ui| {
        ui.label(RichText::new("Updates").font(bold(15.0)));
        ui.add_space(2.0);
        match &state {
            State::Idle => {
                ui.label(RichText::new(format!("Version {} — not checked yet.", update::VERSION)).font(regular(13.5)).color(MID_GREY()));
            }
            State::Checking => {
                ui.label(RichText::new("Checking GitHub…").font(regular(13.5)).color(MID_GREY()));
            }
            State::UpToDate => {
                ui.label(RichText::new(format!("You're up to date (version {}).", update::VERSION)).font(bold(13.5)).color(GREEN()));
            }
            State::Available(r) => {
                ui.label(RichText::new(format!("Version {} is out — you have {}.", r.version, update::VERSION)).font(bold(13.5)).color(ORANGE()));
                ui.label(
                    RichText::new("Downloads the new Setup from GitHub and installs it. Flash Cleaner closes, updates and opens again; your settings are kept.")
                        .font(regular(12.5))
                        .color(MID_GREY()),
                );
            }
            State::Downloading(got, total) => {
                let mb = |b: u64| b as f64 / 1_048_576.0;
                let frac = if *total > 0 { *got as f32 / *total as f32 } else { 0.0 };
                ui.label(RichText::new(if *total > 0 { format!("Downloading… {:.1} of {:.1} MB", mb(*got), mb(*total)) } else { format!("Downloading… {:.1} MB", mb(*got)) }).font(regular(13.5)));
                w::progress(ui, frac, 360.0);
                ui.label(RichText::new("Flash Cleaner will close and reopen once it's installed.").font(regular(12.5)).color(MID_GREY()));
            }
            State::Installing => {
                ui.label(RichText::new("Installing — Flash Cleaner will close and open again.").font(regular(13.5)).color(MID_GREY()));
            }
            State::Failed(e) => {
                ui.label(RichText::new(format!("Couldn't check: {e}")).font(regular(13.5)).color(RED()));
            }
        }
        ui.add_space(6.0);
        ui.horizontal(|ui| {
            if let State::Available(r) = &state {
                if w::primary(ui, &format!("Install {}", r.version), true).clicked() {
                    install = Some(r.clone());
                }
                ui.add_space(6.0);
                if w::small(ui, "What's new", false).clicked() {
                    system::open_url(&r.page);
                }
            } else if w::small(ui, "Check for updates", false).clicked() && !busy {
                check = true;
            }
            ui.add_space(6.0);
            if w::small(ui, "GitHub page", false).clicked() {
                system::open_url(update::REPO_PAGE);
            }
        });
        ui.add_space(8.0);
        w::check(ui, &mut app.settings.check_app_updates, "Check for Flash Cleaner updates when it starts", regular(14.0));
        ui.horizontal(|ui| {
            ui.add_space(26.0);
            ui.label(RichText::new("Looks quietly in the background; the badge in the title bar appears when one is out.").font(regular(12.0)).color(MID_GREY()));
        });
        ui.add_space(4.0);
        w::check(ui, &mut app.settings.update_check, "Check my other programs for updates (Software Updater)", regular(14.0));
        ui.horizontal(|ui| {
            ui.add_space(26.0);
            ui.label(RichText::new("Runs winget in the background shortly after Flash Cleaner opens.").font(regular(12.0)).color(MID_GREY()));
        });
    });
    let c = app.ctx.clone();
    if check {
        update::check_in_background(app.update.clone(), move || c.request_repaint());
    } else if let Some(r) = install {
        update::install_in_background(r, app.update.clone(), move || c.request_repaint());
    }
}
