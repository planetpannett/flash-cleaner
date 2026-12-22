#![windows_subsystem = "windows"]
//! Flash Cleaner Setup — a small wizard installer (Welcome, Location, Options, Install, Finish).
//!
//! The finished "FlashCleaner-Setup-<version>.exe" is this program with flash-cleaner.exe joined
//! on the end (build-release.bat does that): [setup][app][app length: u64 LE]["FCSETUP1"].
//! Setup reads the app back out of its own file. The same program is copied to the install
//! folder as uninstall.exe (without the app part) and removes Flash Cleaner with --uninstall.
//!
//! Installs per-machine to Program Files\Flash Cleaner (same place as the old .msi, so the
//! scheduled clean keeps working), replaces an older .msi install, and adds the app to
//! Settings > Apps. Settings in %APPDATA%\FlashCleaner are never touched unless the person asks
//! the uninstaller to remove them.
use eframe::egui::{self, pos2, vec2, Align2, Color32, FontData, FontDefinitions, FontFamily, FontId, Rect, RichText, Rounding, Sense, Stroke};
use std::os::windows::process::CommandExt;
use std::path::{Path, PathBuf};
use std::process::Command;
use std::sync::{Arc, Mutex};

const APP_NAME: &str = "Flash Cleaner";
const VERSION: &str = env!("CARGO_PKG_VERSION");
const PUBLISHER: &str = "Anthony Pannett";
const EXE: &str = "flash-cleaner.exe";
const UNINSTALLER: &str = "uninstall.exe";
const UNINSTALL_KEY: &str = r"HKLM\SOFTWARE\Microsoft\Windows\CurrentVersion\Uninstall\FlashCleaner";
const MAGIC: &[u8; 8] = b"FCSETUP1";
const NO_WINDOW: u32 = 0x0800_0000;

// Colours (dark, like the app's dark mode).
const BG: Color32 = Color32::from_rgb(28, 31, 36);
const SIDE: Color32 = Color32::from_rgb(20, 22, 26);
const LINE: Color32 = Color32::from_rgb(48, 53, 60);
const TEXT: Color32 = Color32::from_rgb(229, 231, 235);
const MUTED: Color32 = Color32::from_rgb(156, 163, 175);
const GREEN: Color32 = Color32::from_rgb(22, 163, 74);
const GREEN_HOVER: Color32 = Color32::from_rgb(21, 128, 61);
const GREEN_INK: Color32 = Color32::from_rgb(74, 222, 128);
const GREEN_SOFT: Color32 = Color32::from_rgb(20, 61, 38);
const GREY_BTN: Color32 = Color32::from_rgb(58, 63, 70);
const GREY_HOVER: Color32 = Color32::from_rgb(75, 85, 99);
const RED: Color32 = Color32::from_rgb(248, 113, 113);
const ORANGE: Color32 = Color32::from_rgb(251, 191, 36);

fn regular(s: f32) -> FontId {
    FontId::proportional(s)
}
fn bold(s: f32) -> FontId {
    FontId::new(s, FontFamily::Name("bold".into()))
}

// ---------------- helpers ----------------

fn hidden(program: &str, args: &[&str]) -> Option<std::process::Output> {
    Command::new(program).args(args).creation_flags(NO_WINDOW).output().ok()
}

fn powershell(script: &str) -> String {
    hidden("powershell", &["-NoProfile", "-NonInteractive", "-ExecutionPolicy", "Bypass", "-Command", script])
        .map(|o| String::from_utf8_lossy(&o.stdout).to_string())
        .unwrap_or_default()
}

fn ps_quote(s: &str) -> String {
    s.replace('\'', "''")
}

fn is_admin() -> bool {
    unsafe { windows_sys::Win32::UI::Shell::IsUserAnAdmin() != 0 }
}

/// Start this program again with admin rights. False when the prompt was cancelled.
fn relaunch_elevated(args: &str) -> bool {
    let Ok(me) = std::env::current_exe() else { return false };
    let arg_part = if args.is_empty() { String::new() } else { format!(" -ArgumentList '{}'", ps_quote(args)) };
    let out = powershell(&format!("try {{ Start-Process -FilePath '{}'{arg_part} -Verb RunAs; 'OK' }} catch {{ 'CANCELLED' }}", ps_quote(&me.display().to_string())));
    out.contains("OK")
}

fn free_space(path: &Path) -> Option<u64> {
    // Walk up to a folder that exists (the install folder may not exist yet).
    let mut p = path.to_path_buf();
    while !p.exists() {
        if !p.pop() {
            return None;
        }
    }
    let wide: Vec<u16> = p.as_os_str().encode_wide_null();
    let mut free = 0u64;
    let ok = unsafe { windows_sys::Win32::Storage::FileSystem::GetDiskFreeSpaceExW(wide.as_ptr(), &mut free, std::ptr::null_mut(), std::ptr::null_mut()) };
    (ok != 0).then_some(free)
}

trait WideNull {
    fn encode_wide_null(&self) -> Vec<u16>;
}
impl WideNull for std::ffi::OsStr {
    fn encode_wide_null(&self) -> Vec<u16> {
        use std::os::windows::ffi::OsStrExt;
        self.encode_wide().chain(std::iter::once(0)).collect()
    }
}

fn human(b: u64) -> String {
    let f = b as f64;
    if f >= 1e9 {
        format!("{:.1} GB", f / 1e9)
    } else if f >= 1e6 {
        format!("{:.1} MB", f / 1e6)
    } else {
        format!("{:.0} KB", f / 1e3)
    }
}

/// (setup part, app part) of this program's own file.
fn split_self() -> Result<(Vec<u8>, Vec<u8>), String> {
    let me = std::env::current_exe().map_err(|e| e.to_string())?;
    let bytes = std::fs::read(&me).map_err(|e| format!("couldn't read Setup itself: {e}"))?;
    let n = bytes.len();
    if n < 16 || &bytes[n - 8..] != MAGIC {
        return Err("this Setup has no Flash Cleaner inside — build it with build-release.bat".into());
    }
    let mut len = [0u8; 8];
    len.copy_from_slice(&bytes[n - 16..n - 8]);
    let app_len = u64::from_le_bytes(len) as usize;
    if app_len == 0 || app_len > n - 16 {
        return Err("Setup's file is damaged — download or build it again".into());
    }
    let start = n - 16 - app_len;
    Ok((bytes[..start].to_vec(), bytes[start..n - 16].to_vec()))
}

fn program_files() -> PathBuf {
    let base = std::env::var_os("ProgramW6432").or_else(|| std::env::var_os("ProgramFiles")).unwrap_or_else(|| "C:\\Program Files".into());
    PathBuf::from(base).join(APP_NAME)
}

fn start_menu_link() -> PathBuf {
    let pd = std::env::var_os("ProgramData").unwrap_or_else(|| "C:\\ProgramData".into());
    PathBuf::from(pd).join(r"Microsoft\Windows\Start Menu\Programs").join(format!("{APP_NAME}.lnk"))
}

fn desktop_link() -> PathBuf {
    let p = std::env::var_os("PUBLIC").unwrap_or_else(|| "C:\\Users\\Public".into());
    PathBuf::from(p).join("Desktop").join(format!("{APP_NAME}.lnk"))
}

/// A Flash Cleaner that is already installed (this Setup's own, or the older .msi).
#[derive(Clone, Debug, Default)]
struct Existing {
    version: String,
    /// Product code when it was installed by the .msi.
    msi: Option<String>,
    location: Option<PathBuf>,
}

fn find_existing() -> Option<Existing> {
    let out = powershell(
        "Get-ItemProperty 'HKLM:\\SOFTWARE\\Microsoft\\Windows\\CurrentVersion\\Uninstall\\*' -ErrorAction SilentlyContinue | Where-Object { $_.DisplayName -eq 'Flash Cleaner' } | ForEach-Object { \"$($_.PSChildName)|$($_.DisplayVersion)|$($_.InstallLocation)|$($_.WindowsInstaller)\" }",
    );
    let mut found: Option<Existing> = None;
    for line in out.lines() {
        let f: Vec<&str> = line.trim().split('|').collect();
        if f.len() < 4 {
            continue;
        }
        let msi = f[3].trim() == "1" || f[0].starts_with('{');
        let e = Existing {
            version: f[1].trim().to_string(),
            msi: msi.then(|| f[0].trim().to_string()),
            location: (!f[2].trim().is_empty()).then(|| PathBuf::from(f[2].trim().trim_end_matches('\\'))),
        };
        // Prefer the .msi entry (it must be removed properly first).
        if found.is_none() || e.msi.is_some() {
            found = Some(e);
        }
    }
    found
}

fn reg_set(name: &str, kind: &str, value: &str) -> bool {
    hidden("reg", &["add", UNINSTALL_KEY, "/v", name, "/t", kind, "/d", value, "/f", "/reg:64"]).map(|o| o.status.success()).unwrap_or(false)
}

fn make_shortcut(link: &Path, target: &Path) -> bool {
    let dir = target.parent().map(|p| p.display().to_string()).unwrap_or_default();
    let out = powershell(&format!(
        "try {{ $s = (New-Object -ComObject WScript.Shell).CreateShortcut('{l}'); $s.TargetPath = '{t}'; $s.WorkingDirectory = '{d}'; $s.IconLocation = '{t},0'; $s.Description = 'Clean, update and repair your PC'; $s.Save(); 'OK' }} catch {{ 'ERR' }}",
        l = ps_quote(&link.display().to_string()),
        t = ps_quote(&target.display().to_string()),
        d = ps_quote(&dir)
    ));
    out.contains("OK")
}

fn app_running() -> bool {
    let filter = format!("IMAGENAME eq {EXE}");
    hidden("tasklist", &["/FI", &filter, "/NH"]).map(|o| String::from_utf8_lossy(&o.stdout).to_lowercase().contains(EXE)).unwrap_or(false)
}

/// Close Flash Cleaner (and its helper processes) and wait until Windows has really let go.
fn close_app() {
    let _ = hidden("taskkill", &["/F", "/T", "/IM", EXE]);
    for _ in 0..30 {
        if !app_running() {
            break;
        }
        std::thread::sleep(std::time::Duration::from_millis(250));
    }
    std::thread::sleep(std::time::Duration::from_millis(500));
}

/// Write a file, replacing the old one even while it's still open or being scanned: Windows
/// won't delete a program that's in use (or that antivirus is holding), but it does let it be
/// renamed, so the old one is moved aside (deleted next time) and the new one put in its place.
fn write_retry(path: &Path, data: &[u8]) -> Result<(), String> {
    let tmp = path.with_extension("new");
    let mut last: Option<std::io::Error> = None;
    for attempt in 0..20 {
        let r = (|| -> std::io::Result<()> {
            std::fs::write(&tmp, data)?;
            if path.exists() {
                if let Ok(m) = std::fs::metadata(path) {
                    let mut perm = m.permissions();
                    if perm.readonly() {
                        #[allow(clippy::permissions_set_readonly_false)]
                        perm.set_readonly(false);
                        let _ = std::fs::set_permissions(path, perm);
                    }
                }
                if std::fs::remove_file(path).is_err() {
                    let old = path.with_extension(format!("old{attempt}"));
                    let _ = std::fs::remove_file(&old);
                    std::fs::rename(path, &old)?;
                }
            }
            std::fs::rename(&tmp, path)
        })();
        match r {
            Ok(_) => return Ok(()),
            Err(e) => last = Some(e),
        }
        if attempt == 5 {
            close_app();
        }
        std::thread::sleep(std::time::Duration::from_millis(400));
    }
    let _ = std::fs::remove_file(&tmp);
    let name = path.file_name().map(|n| n.to_string_lossy().to_string()).unwrap_or_default();
    Err(match last {
        Some(e) if e.kind() == std::io::ErrorKind::PermissionDenied => format!(
            "Windows wouldn't let Setup replace {name} — it's still open somewhere, or your antivirus is checking it. Close Flash Cleaner (check the system tray), wait a few seconds and press Try again."
        ),
        Some(e) => format!("couldn't write {}: {e}", path.display()),
        None => format!("couldn't write {}", path.display()),
    })
}

/// Delete old copies that were moved aside by an earlier update.
fn remove_old_copies(dir: &Path) {
    if let Ok(rd) = std::fs::read_dir(dir) {
        for e in rd.flatten() {
            let n = e.file_name().to_string_lossy().to_lowercase();
            if (n.starts_with("flash-cleaner.old") || n.starts_with("uninstall.old")) && e.path().is_file() {
                let _ = std::fs::remove_file(e.path());
            }
        }
    }
}

// ---------------- install / uninstall ----------------

#[derive(Clone, Debug, Default)]
struct Progress {
    frac: f32,
    line: String,
    log: Vec<String>,
    /// Some(Ok) finished, Some(Err(reason)) failed.
    done: Option<Result<(), String>>,
    warnings: Vec<String>,
}

type Shared = Arc<Mutex<Progress>>;

fn say(p: &Shared, frac: f32, line: &str, ctx: &egui::Context) {
    if let Ok(mut s) = p.lock() {
        s.frac = frac;
        s.line = line.to_string();
        s.log.push(line.to_string());
    }
    ctx.request_repaint();
}

fn warn(p: &Shared, w: String) {
    if let Ok(mut s) = p.lock() {
        s.warnings.push(w);
    }
}

#[derive(Clone)]
struct Plan {
    dir: PathBuf,
    start_menu: bool,
    desktop: bool,
    existing: Option<Existing>,
}

fn install(plan: Plan, p: Shared, ctx: egui::Context) {
    std::thread::spawn(move || {
        let r = do_install(&plan, &p, &ctx);
        if let Ok(mut s) = p.lock() {
            s.frac = 1.0;
            s.done = Some(r);
        }
        ctx.request_repaint();
    });
}

fn do_install(plan: &Plan, p: &Shared, ctx: &egui::Context) -> Result<(), String> {
    let (stub, app) = split_self()?;
    if !is_admin() {
        return Err("Setup isn't running as administrator, so it can't write to Program Files. Close Setup, right-click it and choose Run as administrator.".into());
    }
    say(p, 0.05, "Closing Flash Cleaner if it's open", ctx);
    close_app();

    if let Some(code) = plan.existing.as_ref().and_then(|e| e.msi.clone()) {
        // The .msi removes the scheduled clean on uninstall, so keep a copy and put it back.
        say(p, 0.12, "Saving your scheduled clean", ctx);
        let xml = std::env::temp_dir().join("FlashCleaner-schedule.xml");
        let _ = std::fs::remove_file(&xml);
        powershell(&format!(
            "try {{ Export-ScheduledTask -TaskPath '\\Flash Cleaner\\' -TaskName 'Scheduled Clean' -ErrorAction Stop | Out-File -Encoding unicode '{}' }} catch {{}}",
            ps_quote(&xml.display().to_string())
        ));
        say(p, 0.2, &format!("Removing the old version ({})", plan.existing.as_ref().map(|e| e.version.clone()).unwrap_or_default()), ctx);
        let st = hidden("msiexec", &["/x", code.as_str(), "/qn", "/norestart"]).map(|o| o.status.code().unwrap_or(-1)).unwrap_or(-1);
        if ![0, 1605, 1614, 3010].contains(&st) {
            return Err(format!("couldn't remove the old version (Windows Installer error {st}). Remove Flash Cleaner in Settings › Apps, then run Setup again."));
        }
        if xml.exists() {
            say(p, 0.35, "Putting your scheduled clean back", ctx);
            let out = powershell(&format!(
                "try {{ Register-ScheduledTask -TaskPath '\\Flash Cleaner\\' -TaskName 'Scheduled Clean' -Xml (Get-Content -Raw '{}') -Force -ErrorAction Stop | Out-Null; 'OK' }} catch {{ 'ERR' }}",
                ps_quote(&xml.display().to_string())
            ));
            if !out.contains("OK") {
                warn(p, "Your scheduled clean couldn't be put back — set it again in Options › Schedule.".into());
            }
            let _ = std::fs::remove_file(&xml);
        }
    }

    say(p, 0.45, "Copying Flash Cleaner", ctx);
    std::fs::create_dir_all(&plan.dir).map_err(|e| format!("couldn't make the folder {}: {e}", plan.dir.display()))?;
    remove_old_copies(&plan.dir);
    let exe = plan.dir.join(EXE);
    write_retry(&exe, &app)?;
    write_retry(&plan.dir.join(UNINSTALLER), &stub)?;

    // Moved to a new folder: tidy the old one.
    if let Some(old) = plan.existing.as_ref().and_then(|e| e.location.clone()) {
        if old != plan.dir && old.join(EXE).exists() {
            let _ = std::fs::remove_file(old.join(EXE));
            let _ = std::fs::remove_file(old.join(UNINSTALLER));
            let _ = std::fs::remove_dir(&old);
        }
    }

    say(p, 0.65, "Adding shortcuts", ctx);
    if plan.start_menu {
        if !make_shortcut(&start_menu_link(), &exe) {
            warn(p, "The Start menu shortcut couldn't be made.".into());
        }
    } else {
        let _ = std::fs::remove_file(start_menu_link());
    }
    if plan.desktop {
        if !make_shortcut(&desktop_link(), &exe) {
            warn(p, "The desktop shortcut couldn't be made.".into());
        }
    } else {
        let _ = std::fs::remove_file(desktop_link());
    }

    say(p, 0.85, "Adding Flash Cleaner to Settings › Apps", ctx);
    let dir = plan.dir.display().to_string();
    let un = plan.dir.join(UNINSTALLER).display().to_string();
    let size_kb = ((app.len() + stub.len()) / 1024).to_string();
    let ok = [
        reg_set("DisplayName", "REG_SZ", APP_NAME),
        reg_set("DisplayVersion", "REG_SZ", VERSION),
        reg_set("Publisher", "REG_SZ", PUBLISHER),
        reg_set("DisplayIcon", "REG_SZ", &format!("{},0", exe.display())),
        reg_set("InstallLocation", "REG_SZ", &dir),
        reg_set("UninstallString", "REG_SZ", &format!("\"{un}\" --uninstall")),
        reg_set("QuietUninstallString", "REG_SZ", &format!("\"{un}\" --uninstall --quiet")),
        reg_set("NoModify", "REG_DWORD", "1"),
        reg_set("NoRepair", "REG_DWORD", "1"),
        reg_set("EstimatedSize", "REG_DWORD", &size_kb),
    ]
    .iter()
    .all(|b| *b);
    if !ok {
        warn(p, "Flash Cleaner works, but it may not show in Settings › Apps.".into());
    }
    say(p, 1.0, "Done", ctx);
    Ok(())
}

fn uninstall(dir: PathBuf, remove_settings: bool, p: Shared, ctx: egui::Context) {
    std::thread::spawn(move || {
        say(&p, 0.1, "Closing Flash Cleaner if it's open", &ctx);
        close_app();
        say(&p, 0.3, "Removing the scheduled clean", &ctx);
        let _ = hidden("schtasks", &["/Delete", "/TN", r"\Flash Cleaner\Scheduled Clean", "/F"]);
        say(&p, 0.5, "Removing shortcuts", &ctx);
        let _ = std::fs::remove_file(start_menu_link());
        let _ = std::fs::remove_file(desktop_link());
        say(&p, 0.7, "Removing Flash Cleaner from Settings › Apps", &ctx);
        let _ = hidden("reg", &["delete", UNINSTALL_KEY, "/f", "/reg:64"]);
        say(&p, 0.85, "Deleting files", &ctx);
        let _ = std::fs::remove_file(dir.join(EXE));
        let _ = std::fs::remove_file(dir.join("IMPROVEMENTS.md"));
        remove_old_copies(&dir);
        if remove_settings {
            if let Some(a) = std::env::var_os("APPDATA") {
                let _ = std::fs::remove_dir_all(PathBuf::from(a).join("FlashCleaner"));
            }
            let _ = std::fs::remove_dir_all(std::env::temp_dir().join("FlashCleaner"));
            // Work folders (see work_dir in system.rs)
            if let Some(rd) = std::env::var_os("ProgramData").and_then(|p| std::fs::read_dir(p).ok()) {
                for e in rd.flatten().filter(|e| e.file_name().to_string_lossy().starts_with("FlashCleaner-work-")) {
                    let _ = std::fs::remove_dir_all(e.path());
                }
            }
        }
        // uninstall.exe is running, so delete it (and the folder) just after it closes.
        let cmd = format!("ping 127.0.0.1 -n 3 >nul & del /f /q \"{}\" & rmdir \"{}\"", dir.join(UNINSTALLER).display(), dir.display());
        let _ = Command::new("cmd").args(["/C", &cmd]).creation_flags(NO_WINDOW).spawn();
        say(&p, 1.0, "Done", &ctx);
        if let Ok(mut s) = p.lock() {
            s.done = Some(Ok(()));
        }
        ctx.request_repaint();
    });
}

// ---------------- the window ----------------

#[derive(PartialEq, Eq, Clone, Copy)]
enum Mode {
    Install,
    Uninstall,
}

struct SetupApp {
    mode: Mode,
    step: usize,
    dir: String,
    start_menu: bool,
    desktop: bool,
    launch: bool,
    remove_settings: bool,
    existing: Option<Existing>,
    admin: bool,
    admin_note: bool,
    payload_size: u64,
    payload_error: Option<String>,
    progress: Shared,
    started: bool,
    logo: Option<egui::TextureHandle>,
}

impl SetupApp {
    fn new(cc: &eframe::CreationContext, mode: Mode, admin_note: bool) -> Self {
        install_fonts(&cc.egui_ctx);
        let mut style = (*cc.egui_ctx.style()).clone();
        style.visuals = egui::Visuals::dark();
        style.visuals.selection.bg_fill = GREEN;
        style.visuals.extreme_bg_color = Color32::from_rgb(17, 19, 22);
        let style = std::sync::Arc::new(style);
        cc.egui_ctx.set_style_of(egui::Theme::Dark, style.clone());
        cc.egui_ctx.set_style_of(egui::Theme::Light, style);
        let logo = image::load_from_memory_with_format(include_bytes!("../assets/logo_96.png"), image::ImageFormat::Png).ok().map(|img| {
            let rgba = img.to_rgba8();
            let ci = egui::ColorImage::from_rgba_unmultiplied([rgba.width() as usize, rgba.height() as usize], rgba.as_raw());
            cc.egui_ctx.load_texture("logo", ci, egui::TextureOptions::LINEAR)
        });
        let existing = find_existing();
        let here = std::env::current_exe().ok().and_then(|p| p.parent().map(|d| d.to_path_buf()));
        let dir = match mode {
            Mode::Uninstall => here.clone().unwrap_or_else(program_files),
            Mode::Install => existing.as_ref().and_then(|e| e.location.clone()).unwrap_or_else(program_files),
        };
        let (payload_size, payload_error) = match mode {
            Mode::Install => match split_self() {
                Ok((_, app)) => (app.len() as u64, None),
                Err(e) => (0, Some(e)),
            },
            Mode::Uninstall => (0, None),
        };
        SetupApp {
            mode,
            step: 0,
            dir: dir.display().to_string(),
            start_menu: true,
            desktop: !desktop_link().exists() && existing.is_none() || desktop_link().exists(),
            launch: true,
            remove_settings: false,
            existing,
            admin: is_admin(),
            admin_note,
            payload_size,
            payload_error,
            progress: Default::default(),
            started: false,
            logo,
        }
    }

    fn steps(&self) -> &'static [&'static str] {
        match self.mode {
            Mode::Install => &["Welcome", "Location", "Options", "Install", "Finish"],
            Mode::Uninstall => &["Remove", "Finish"],
        }
    }

    fn installing_step(&self) -> usize {
        match self.mode {
            Mode::Install => 3,
            Mode::Uninstall => 0,
        }
    }

    fn finish_step(&self) -> usize {
        self.steps().len() - 1
    }
}

fn install_fonts(ctx: &egui::Context) {
    let mut fonts = FontDefinitions::default();
    let dir = PathBuf::from(std::env::var_os("WINDIR").unwrap_or_else(|| "C:\\Windows".into())).join("Fonts");
    let regular = std::fs::read(dir.join("segoeui.ttf")).ok();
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
    ctx.set_fonts(fonts);
}

#[derive(Clone, Copy, PartialEq)]
enum Btn {
    Primary,
    Grey,
}

fn button(ui: &mut egui::Ui, rect: Rect, text: &str, kind: Btn, enabled: bool) -> bool {
    let resp = ui.interact(rect, ui.id().with(("btn", text)), if enabled { Sense::click() } else { Sense::hover() });
    let fill = match (kind, enabled, resp.hovered()) {
        (Btn::Primary, false, _) => Color32::from_rgb(40, 80, 55),
        (Btn::Primary, true, true) => GREEN_HOVER,
        (Btn::Primary, true, false) => GREEN,
        (Btn::Grey, _, true) if enabled => GREY_HOVER,
        (Btn::Grey, _, _) => GREY_BTN,
    };
    ui.painter().rect_filled(rect, Rounding::same(6.0), fill);
    let ink = if enabled { Color32::WHITE } else { Color32::from_rgb(150, 160, 155) };
    ui.painter().text(rect.center(), Align2::CENTER_CENTER, text, bold(14.0), ink);
    if enabled {
        resp.clone().on_hover_cursor(egui::CursorIcon::PointingHand);
    }
    enabled && resp.clicked()
}

fn check(ui: &mut egui::Ui, value: &mut bool, label: &str, sub: &str) {
    let w = ui.available_width();
    let h = if sub.is_empty() { 26.0 } else { 44.0 };
    let (rect, resp) = ui.allocate_exact_size(vec2(w, h), Sense::click());
    if resp.clicked() {
        *value = !*value;
    }
    let bx = Rect::from_min_size(pos2(rect.left(), rect.top() + 4.0), vec2(18.0, 18.0));
    let p = ui.painter();
    if *value {
        p.rect_filled(bx, Rounding::same(4.0), GREEN);
        let s = Stroke::new(2.2, Color32::WHITE);
        p.line_segment([bx.center() + vec2(-4.5, 0.5), bx.center() + vec2(-1.2, 3.8)], s);
        p.line_segment([bx.center() + vec2(-1.2, 3.8), bx.center() + vec2(4.8, -3.2)], s);
    } else {
        p.rect_stroke(bx, Rounding::same(4.0), Stroke::new(1.5, if resp.hovered() { GREEN_INK } else { MUTED }));
    }
    p.text(pos2(bx.right() + 10.0, bx.center().y), Align2::LEFT_CENTER, label, bold(14.0), TEXT);
    if !sub.is_empty() {
        p.text(pos2(bx.right() + 10.0, bx.center().y + 20.0), Align2::LEFT_CENTER, sub, regular(13.0), MUTED);
    }
    resp.on_hover_cursor(egui::CursorIcon::PointingHand);
}

fn feature(ui: &mut egui::Ui, title: &str, sub: &str) {
    let (rect, _) = ui.allocate_exact_size(vec2(ui.available_width(), 46.0), Sense::hover());
    let tile = Rect::from_min_size(pos2(rect.left(), rect.top() + 6.0), vec2(30.0, 30.0));
    let p = ui.painter();
    p.rect_filled(tile, Rounding::same(7.0), GREEN_SOFT);
    p.circle_filled(tile.center(), 5.5, GREEN_INK);
    p.text(pos2(tile.right() + 14.0, rect.top() + 13.0), Align2::LEFT_CENTER, title, bold(14.0), TEXT);
    p.text(pos2(tile.right() + 14.0, rect.top() + 33.0), Align2::LEFT_CENTER, sub, regular(13.0), MUTED);
}

fn info_box(ui: &mut egui::Ui, title: &str, text: &str, accent: Color32) {
    egui::Frame::none()
        .fill(Color32::from_rgb(22, 40, 30))
        .stroke(Stroke::new(1.0, accent.gamma_multiply(0.6)))
        .rounding(Rounding::same(8.0))
        .inner_margin(egui::Margin::symmetric(14.0, 10.0))
        .show(ui, |ui| {
            ui.set_min_width(ui.available_width());
            ui.label(RichText::new(title).font(bold(14.0)).color(TEXT));
            if !text.is_empty() {
                ui.label(RichText::new(text).font(regular(13.0)).color(Color32::from_rgb(209, 213, 219)));
            }
        });
}

impl eframe::App for SetupApp {
    fn update(&mut self, ctx: &egui::Context, _frame: &mut eframe::Frame) {
        let prog = self.progress.lock().map(|s| s.clone()).unwrap_or_default();
        // Move on to Finish when the job ends well.
        if self.started && self.step == self.installing_step() && matches!(prog.done, Some(Ok(()))) {
            self.step = self.finish_step();
        }
        let mut next = false;
        let mut back = false;
        let mut cancel = false;

        egui::CentralPanel::default().frame(egui::Frame::none().fill(BG)).show(ctx, |ui| {
            let full = ui.max_rect();
            let bar_h = 58.0;
            let bar = Rect::from_min_max(pos2(full.left(), full.bottom() - bar_h), full.max);
            let side = Rect::from_min_max(full.min, pos2(full.left() + 195.0, bar.top()));
            let p = ui.painter().clone();
            p.rect_filled(side, Rounding::ZERO, SIDE);
            p.line_segment([pos2(side.right(), side.top()), pos2(side.right(), side.bottom())], Stroke::new(1.0, LINE));
            p.rect_filled(bar, Rounding::ZERO, SIDE);
            p.line_segment([bar.left_top(), bar.right_top()], Stroke::new(1.0, LINE));

            // Brand.
            let logo_r = Rect::from_min_size(pos2(side.left() + 16.0, side.top() + 22.0), vec2(38.0, 38.0));
            if let Some(t) = &self.logo {
                p.image(t.id(), logo_r, Rect::from_min_max(pos2(0.0, 0.0), pos2(1.0, 1.0)), Color32::WHITE);
            }
            p.text(pos2(logo_r.right() + 10.0, logo_r.top() + 10.0), Align2::LEFT_CENTER, APP_NAME, bold(15.0), TEXT);
            p.text(pos2(logo_r.right() + 10.0, logo_r.top() + 29.0), Align2::LEFT_CENTER, format!("Version {VERSION}"), regular(12.0), MUTED);

            // Steps.
            for (i, name) in self.steps().iter().enumerate() {
                let y = side.top() + 98.0 + i as f32 * 35.0;
                let c = pos2(side.left() + 24.0, y);
                if i < self.step {
                    p.circle_filled(c, 11.0, GREEN_SOFT);
                    let s = Stroke::new(2.0, GREEN_INK);
                    p.line_segment([c + vec2(-4.5, 0.5), c + vec2(-1.3, 3.6)], s);
                    p.line_segment([c + vec2(-1.3, 3.6), c + vec2(4.6, -3.0)], s);
                } else if i == self.step {
                    p.circle_filled(c, 11.0, GREEN);
                    p.text(c, Align2::CENTER_CENTER, (i + 1).to_string(), bold(12.0), Color32::WHITE);
                } else {
                    p.circle_stroke(c, 10.5, Stroke::new(1.3, Color32::from_rgb(75, 85, 99)));
                    p.text(c, Align2::CENTER_CENTER, (i + 1).to_string(), regular(12.0), MUTED);
                }
                p.text(pos2(c.x + 23.0, y), Align2::LEFT_CENTER, *name, if i == self.step { bold(14.0) } else { regular(14.0) }, if i == self.step { TEXT } else { MUTED });
            }

            // Bottom bar.
            p.text(pos2(bar.left() + 12.0, bar.center().y), Align2::LEFT_CENTER, "Free · No ads · No data collected", regular(12.0), MUTED);
            let bw = vec2(96.0, 34.0);
            let cancel_r = Rect::from_center_size(pos2(bar.right() - 22.0 - bw.x / 2.0, bar.center().y), bw);
            let next_r = cancel_r.translate(vec2(-(bw.x + 10.0), 0.0));
            let back_r = next_r.translate(vec2(-(bw.x + 10.0), 0.0));
            let working = self.started && prog.done.is_none();
            let failed = matches!(prog.done, Some(Err(_)));
            let at_finish = self.step == self.finish_step();
            let next_label = if at_finish {
                "Finish"
            } else if failed {
                "Try again"
            } else if self.mode == Mode::Install && self.step == 2 {
                "Install"
            } else if self.mode == Mode::Uninstall && self.step == 0 {
                "Remove"
            } else {
                "Next"
            };
            let next_ok = !working && !(self.mode == Mode::Install && self.payload_error.is_some() && !at_finish) && !(self.mode == Mode::Install && self.step == 1 && !valid_dir(&self.dir));
            if button(ui, next_r, next_label, Btn::Primary, next_ok) {
                next = true;
            }
            if !at_finish && button(ui, cancel_r, if failed { "Close" } else { "Cancel" }, Btn::Grey, !working) {
                cancel = true;
            }
            if self.mode == Mode::Install && (1..=2).contains(&self.step) && button(ui, back_r, "Back", Btn::Grey, true) {
                back = true;
            }

            // Page.
            let page = Rect::from_min_max(pos2(side.right() + 30.0, full.top() + 22.0), pos2(full.right() - 30.0, bar.top() - 12.0));
            ui.allocate_new_ui(egui::UiBuilder::new().max_rect(page), |ui| {
                ui.spacing_mut().item_spacing.y = 10.0;
                self.page(ui, &prog);
            });
        });

        if cancel {
            ctx.send_viewport_cmd(egui::ViewportCommand::Close);
        }
        if back && self.step > 0 {
            self.step -= 1;
        }
        if next {
            self.go_next(ctx, &prog);
        }
        if self.started && prog.done.is_none() {
            ctx.request_repaint_after(std::time::Duration::from_millis(200));
        }
    }
}

fn valid_dir(d: &str) -> bool {
    let p = Path::new(d.trim());
    p.is_absolute() && d.trim().len() > 3 && !d.contains(['*', '?', '"', '<', '>', '|'])
}

impl SetupApp {
    fn go_next(&mut self, ctx: &egui::Context, prog: &Progress) {
        // Failed: try the install again (same choices); a failed removal just closes.
        if matches!(prog.done, Some(Err(_))) && self.step != self.finish_step() {
            if self.mode == Mode::Install {
                if let Ok(mut s) = self.progress.lock() {
                    *s = Progress::default();
                }
                let plan = Plan { dir: PathBuf::from(self.dir.trim()), start_menu: self.start_menu, desktop: self.desktop, existing: self.existing.clone() };
                install(plan, self.progress.clone(), ctx.clone());
            } else {
                ctx.send_viewport_cmd(egui::ViewportCommand::Close);
            }
            return;
        }
        if self.step == self.finish_step() {
            if self.step == self.finish_step() && self.mode == Mode::Install && self.launch && matches!(prog.done, Some(Ok(()))) {
                // Through Explorer, so the app opens as the signed-in user, not as admin.
                let exe = PathBuf::from(self.dir.trim()).join(EXE);
                let _ = Command::new("explorer.exe").arg(exe).spawn();
            }
            ctx.send_viewport_cmd(egui::ViewportCommand::Close);
            return;
        }
        // Installing or removing needs admin rights: ask Windows (once) by starting again.
        let needs_admin = self.step == 0 || self.step + 1 == self.installing_step() || self.mode == Mode::Uninstall;
        if !self.admin && needs_admin {
            let args = if self.mode == Mode::Uninstall { "--uninstall" } else { "" };
            if relaunch_elevated(args) {
                ctx.send_viewport_cmd(egui::ViewportCommand::Close);
            } else {
                self.admin_note = true;
            }
            return;
        }
        match self.mode {
            Mode::Install => {
                if self.step == 2 {
                    self.started = true;
                    self.step = 3;
                    let plan = Plan { dir: PathBuf::from(self.dir.trim()), start_menu: self.start_menu, desktop: self.desktop, existing: self.existing.clone() };
                    install(plan, self.progress.clone(), ctx.clone());
                } else {
                    self.step += 1;
                }
            }
            Mode::Uninstall => {
                self.started = true;
                uninstall(PathBuf::from(self.dir.trim()), self.remove_settings, self.progress.clone(), ctx.clone());
            }
        }
    }

    fn h1(ui: &mut egui::Ui, t: &str) {
        ui.label(RichText::new(t).font(bold(25.0)).color(TEXT));
    }

    fn para(ui: &mut egui::Ui, t: &str) {
        ui.label(RichText::new(t).font(regular(14.0)).color(Color32::from_rgb(209, 213, 219)));
    }

    fn page(&mut self, ui: &mut egui::Ui, prog: &Progress) {
        if self.admin_note && !self.admin {
            info_box(ui, "Setup needs administrator permission", "Windows asks before Flash Cleaner can be installed for everyone on this PC. Press the button below to ask again.", ORANGE);
        }
        match (self.mode, self.step) {
            (Mode::Install, 0) => {
                Self::h1(ui, "Welcome to Flash Cleaner");
                if let Some(e) = &self.existing {
                    let how = if e.version == VERSION { format!("Setup will close it and reinstall {VERSION}.") } else { format!("Setup will close it, remove it and update to {VERSION}.") };
                    info_box(ui, &format!("Flash Cleaner {} is already installed.", e.version), &format!("{how} Your settings are kept."), GREEN_INK);
                }
                if let Some(err) = &self.payload_error {
                    info_box(ui, "Setup can't continue", err, RED);
                }
                Self::para(ui, "Flash Cleaner clears out junk and privacy traces, keeps drivers and apps up to date, and has tools to look after your drives.");
                ui.add_space(2.0);
                feature(ui, "Clean safely", "Browsers, Windows and apps — you choose what's removed.");
                feature(ui, "Keep things up to date", "Driver and software updates from safe sources.");
                feature(ui, "Look after your drives", "Storage Space, Manage Pools, Drive Wiper and more.");
            }
            (Mode::Install, 1) => {
                Self::h1(ui, "Where to install");
                Self::para(ui, "Flash Cleaner will be installed in this folder.");
                ui.horizontal(|ui| {
                    ui.add(egui::TextEdit::singleline(&mut self.dir).font(regular(14.0)).desired_width(ui.available_width() - 90.0).margin(vec2(8.0, 7.0)));
                    if ui.add(egui::Button::new(RichText::new("Default").font(regular(13.5)))).clicked() {
                        self.dir = program_files().display().to_string();
                    }
                });
                if !valid_dir(&self.dir) {
                    ui.label(RichText::new("Enter a full folder path, like C:\\Program Files\\Flash Cleaner.").font(regular(13.0)).color(RED));
                }
                let free = free_space(Path::new(self.dir.trim()));
                ui.label(
                    RichText::new(format!(
                        "Space needed: {}{}",
                        human(self.payload_size.max(1)),
                        free.map(|f| format!(" · Free on this drive: {}", human(f))).unwrap_or_default()
                    ))
                    .font(regular(13.0))
                    .color(MUTED),
                );
                if free.map(|f| f < self.payload_size + 50_000_000).unwrap_or(false) {
                    ui.label(RichText::new("This drive is nearly full — pick another or free some space first.").font(regular(13.0)).color(ORANGE));
                }
            }
            (Mode::Install, 2) => {
                Self::h1(ui, "Options");
                check(ui, &mut self.start_menu, "Start menu shortcut", "Find Flash Cleaner by typing its name in Start.");
                check(ui, &mut self.desktop, "Desktop shortcut", "An icon on everyone's desktop.");
                ui.add_space(4.0);
                Self::para(ui, "Your settings, ticked items and scheduled clean are kept.");
            }
            (Mode::Install, 3) | (Mode::Uninstall, 0) if self.started => {
                Self::h1(ui, if self.mode == Mode::Install { "Installing" } else { "Removing" });
                Self::para(ui, &prog.line);
                let (r, _) = ui.allocate_exact_size(vec2(ui.available_width(), 8.0), Sense::hover());
                ui.painter().rect_filled(r, Rounding::same(4.0), LINE);
                let mut f = r;
                f.set_width(r.width() * prog.frac.clamp(0.0, 1.0));
                ui.painter().rect_filled(f, Rounding::same(4.0), GREEN);
                for l in prog.log.iter().rev().skip(1).take(6) {
                    ui.label(RichText::new(format!("✓ {l}")).font(regular(12.5)).color(MUTED));
                }
                if let Some(Err(e)) = &prog.done {
                    info_box(ui, "Setup couldn't finish", e, RED);
                }
            }
            (Mode::Install, _) => {
                Self::h1(ui, "Flash Cleaner is ready");
                Self::para(ui, &format!("Version {VERSION} is installed in {}.", self.dir.trim()));
                for w in &prog.warnings {
                    ui.label(RichText::new(w).font(regular(13.0)).color(ORANGE));
                }
                ui.add_space(4.0);
                check(ui, &mut self.launch, "Open Flash Cleaner now", "");
            }
            (Mode::Uninstall, 0) => {
                Self::h1(ui, "Remove Flash Cleaner");
                Self::para(ui, &format!("This removes Flash Cleaner from {}, with its shortcuts and its scheduled clean.", self.dir.trim()));
                check(ui, &mut self.remove_settings, "Also delete my settings and cleaning history", "Leave this off if you might install Flash Cleaner again.");
            }
            (Mode::Uninstall, _) => {
                Self::h1(ui, "Flash Cleaner was removed");
                Self::para(ui, "Thanks for using it. The last files are deleted when this window closes.");
            }
        }
    }
}

fn main() -> eframe::Result<()> {
    let args: Vec<String> = std::env::args().collect();
    let mode = if args.iter().any(|a| a == "--uninstall") { Mode::Uninstall } else { Mode::Install };
    let quiet = args.iter().any(|a| a == "--quiet");

    // Silent uninstall (Settings > Apps "QuietUninstallString", or scripts).
    if mode == Mode::Uninstall && quiet {
        if let Some(dir) = std::env::current_exe().ok().and_then(|p| p.parent().map(|d| d.to_path_buf())) {
            let p: Shared = Default::default();
            let ctx = egui::Context::default();
            uninstall(dir, false, p.clone(), ctx);
            for _ in 0..600 {
                if p.lock().map(|s| s.done.is_some()).unwrap_or(true) {
                    break;
                }
                std::thread::sleep(std::time::Duration::from_millis(100));
            }
        }
        return Ok(());
    }

    // Silent install, used by Flash Cleaner's own "Install update" (Options > Settings > Updates):
    // no window; keeps the current folder and shortcuts, closes Flash Cleaner, updates it and,
    // with --launch, opens it again.
    if mode == Mode::Install && args.iter().any(|a| a == "--silent") {
        let launch = args.iter().any(|a| a == "--launch");
        if !is_admin() {
            relaunch_elevated(if launch { "--silent --launch" } else { "--silent" });
            return Ok(());
        }
        let existing = find_existing();
        let dir = existing.as_ref().and_then(|e| e.location.clone()).unwrap_or_else(program_files);
        let plan = Plan { dir: dir.clone(), start_menu: true, desktop: desktop_link().exists(), existing };
        let p: Shared = Default::default();
        let ctx = egui::Context::default();
        let ok = do_install(&plan, &p, &ctx).is_ok();
        if ok && launch {
            // Through Explorer, so it opens as the signed-in user.
            let _ = Command::new("explorer.exe").arg(dir.join(EXE)).spawn();
        }
        return Ok(());
    }

    // Ask for admin rights straight away, like other installers. If the prompt is cancelled the
    // window still opens and explains; the button asks again.
    let mut admin_note = false;
    if !is_admin() {
        let a = if mode == Mode::Uninstall { "--uninstall" } else { "" };
        if relaunch_elevated(a) {
            return Ok(());
        }
        admin_note = true;
    }

    let icon = image::load_from_memory_with_format(include_bytes!("../assets/icon_256.png"), image::ImageFormat::Png)
        .map(|img| {
            let rgba = img.to_rgba8();
            let (width, height) = rgba.dimensions();
            egui::IconData { rgba: rgba.into_raw(), width, height }
        })
        .unwrap_or_default();
    let title = if mode == Mode::Uninstall { "Flash Cleaner Uninstall" } else { "Flash Cleaner Setup" };
    let options = eframe::NativeOptions {
        viewport: egui::ViewportBuilder::default().with_title(title).with_inner_size([720.0, 500.0]).with_resizable(false).with_maximize_button(false).with_icon(icon),
        centered: true,
        ..Default::default()
    };
    eframe::run_native(title, options, Box::new(move |cc| Ok(Box::new(SetupApp::new(cc, mode, admin_note)))))
}
