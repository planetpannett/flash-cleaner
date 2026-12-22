//! Talking to Windows: commands, registry (through reg.exe), recycle bin, clipboard,
//! system facts, startup programs, installed programs, drivers and winget.
use std::os::windows::process::CommandExt;
use std::path::PathBuf;
use std::process::Command;

const CREATE_NO_WINDOW: u32 = 0x0800_0000;

/// Run a program without a console window; returns its output when it ran.
pub fn run_hidden(exe: &str, args: &[&str]) -> Option<String> {
    let out = Command::new(exe).args(args).creation_flags(CREATE_NO_WINDOW).output().ok()?;
    let mut text = String::from_utf8_lossy(&out.stdout).to_string();
    if text.trim().is_empty() {
        text = String::from_utf8_lossy(&out.stderr).to_string();
    }
    Some(text)
}

/// A folder only administrators and Windows itself can open, for the scripts Flash Cleaner runs
/// with administrator rights, their results and downloaded updates. In %TEMP% any program could
/// swap a script between it being written and being run. New for each run, with a name nobody can
/// have made beforehand; ones left by earlier runs go after a week.
pub fn work_dir(sub: &str) -> std::io::Result<PathBuf> {
    static DIR: std::sync::OnceLock<PathBuf> = std::sync::OnceLock::new();
    static MAKING: std::sync::Mutex<()> = std::sync::Mutex::new(());
    let _one = MAKING.lock();
    let base = match DIR.get() {
        Some(d) if d.is_dir() => d.clone(),
        _ => {
            let d = make_work_dir()?;
            DIR.get_or_init(|| d).clone()
        }
    };
    let dir = if sub.is_empty() { base } else { base.join(sub) };
    std::fs::create_dir_all(&dir)?;
    Ok(dir)
}

/// Delete what's in a work folder (results of the last run), not the folder.
fn clear_dir(dir: &std::path::Path) {
    if dir.as_os_str().is_empty() {
        return;
    }
    for e in std::fs::read_dir(dir).into_iter().flatten().flatten() {
        let _ = std::fs::remove_file(e.path());
    }
}

const WORK_PREFIX: &str = "FlashCleaner-work-";

fn make_work_dir() -> std::io::Result<PathBuf> {
    use std::os::windows::ffi::OsStrExt;
    use windows_sys::Win32::Foundation::LocalFree;
    use windows_sys::Win32::Security::Authorization::ConvertStringSecurityDescriptorToSecurityDescriptorW;
    use windows_sys::Win32::Security::SECURITY_ATTRIBUTES;
    use windows_sys::Win32::Storage::FileSystem::CreateDirectoryW;
    let data = std::env::var_os("ProgramData").map(PathBuf::from).unwrap_or_else(|| PathBuf::from(r"C:\ProgramData"));
    if let Ok(rd) = std::fs::read_dir(&data) {
        for e in rd.flatten().filter(|e| e.file_name().to_string_lossy().starts_with(WORK_PREFIX)) {
            let old = e.metadata().and_then(|m| m.modified()).ok().and_then(|t| t.elapsed().ok()).is_some_and(|a| a.as_secs() > 7 * 86_400);
            if old && e.file_type().is_ok_and(|t| t.is_dir()) {
                let _ = std::fs::remove_dir_all(e.path());
            }
        }
    }
    let sddl: Vec<u16> = "D:P(A;OICI;FA;;;SY)(A;OICI;FA;;;BA)".encode_utf16().chain([0]).collect();
    let mut sd = std::ptr::null_mut();
    if unsafe { ConvertStringSecurityDescriptorToSecurityDescriptorW(sddl.as_ptr(), 1, &mut sd, std::ptr::null_mut()) } == 0 {
        return Err(std::io::Error::last_os_error());
    }
    let sa = SECURITY_ATTRIBUTES { nLength: std::mem::size_of::<SECURITY_ATTRIBUTES>() as u32, lpSecurityDescriptor: sd, bInheritHandle: 0 };
    let now = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map(|d| d.as_nanos()).unwrap_or(0);
    let mut result = Err(std::io::Error::other("no free name for the work folder"));
    for n in 0..50u128 {
        let dir = data.join(format!("{WORK_PREFIX}{}-{:x}", std::process::id(), now + n));
        let w: Vec<u16> = dir.as_os_str().encode_wide().chain([0]).collect();
        // Fails if the folder is already there, so it's always one made here with these rights.
        if unsafe { CreateDirectoryW(w.as_ptr(), &sa) } != 0 {
            result = Ok(dir);
            break;
        }
        let e = std::io::Error::last_os_error();
        if e.kind() != std::io::ErrorKind::AlreadyExists {
            result = Err(e);
            break;
        }
    }
    unsafe { LocalFree(sd as _) };
    result
}

/// Run a PowerShell script body with administrator rights (one Windows permission prompt, none
/// when Flash Cleaner already runs as administrator). The body writes its result to the file
/// in `$out`; that text is returned. Err when the prompt was cancelled or the script failed.
pub fn run_admin_script(name: &str, body: &str) -> Result<String, String> {
    let d = work_dir("").map_err(|e| e.to_string())?;
    let out = d.join(format!("{name}_out.txt"));
    let _ = std::fs::remove_file(&out);
    let script = format!(
        "$out = '{}'\ntry {{\n{body}\n}} catch {{ \"ERR|$($_.Exception.Message)\" | Out-File -Append -Encoding utf8 $out }}\n",
        out.display().to_string().replace('\'', "''")
    );
    let sp = d.join(format!("{name}.ps1"));
    std::fs::write(&sp, script).map_err(|e| e.to_string())?;
    if !run_elevated("powershell", &format!("-NoProfile -ExecutionPolicy Bypass -File \"{}\"", sp.display()), true) {
        return Err("The Windows permission prompt was cancelled.".into());
    }
    let text = read_text_file(&out);
    if let Some(e) = text.lines().find_map(|l| l.trim().strip_prefix("ERR|")) {
        return Err(e.trim().to_string());
    }
    Ok(text)
}

/// Read a text file written by PowerShell (UTF-16 or UTF-8, with or without a byte-order mark).
pub fn read_text_file(p: &std::path::Path) -> String {
    let Ok(b) = std::fs::read(p) else { return String::new() };
    if b.starts_with(&[0xFF, 0xFE]) {
        let v: Vec<u16> = b[2..].chunks_exact(2).map(|c| u16::from_le_bytes([c[0], c[1]])).collect();
        String::from_utf16_lossy(&v)
    } else {
        String::from_utf8_lossy(b.strip_prefix(&[0xEF, 0xBB, 0xBF]).unwrap_or(&b)).to_string()
    }
}

/// Names of running programs (lower case, without ".exe").
pub fn running_processes() -> Vec<String> {
    let Some(text) = run_hidden("tasklist", &["/fo", "csv", "/nh"]) else { return vec![] };
    let mut out: Vec<String> = text
        .lines()
        .filter_map(|l| parse_csv_line(l.trim()).into_iter().next())
        .map(|n| n.trim().to_lowercase().trim_end_matches(".exe").to_string())
        .filter(|n| !n.is_empty())
        .collect();
    out.sort();
    out.dedup();
    out
}

pub fn run_hidden_ok(exe: &str, args: &[&str]) -> bool {
    Command::new(exe)
        .args(args)
        .creation_flags(CREATE_NO_WINDOW)
        .status()
        .map(|s| s.success())
        .unwrap_or(false)
}

// ---------------- recycle bin / clipboard ----------------

pub fn recycle_bin_size() -> (u64, u64) {
    use windows_sys::Win32::UI::Shell::{SHQueryRecycleBinW, SHQUERYRBINFO};
    let mut info = SHQUERYRBINFO { cbSize: std::mem::size_of::<SHQUERYRBINFO>() as u32, i64Size: 0, i64NumItems: 0 };
    let hr = unsafe { SHQueryRecycleBinW(std::ptr::null(), &mut info) };
    if hr == 0 {
        (info.i64Size.max(0) as u64, info.i64NumItems.max(0) as u64)
    } else {
        (0, 0)
    }
}

pub fn empty_recycle_bin() -> bool {
    use windows_sys::Win32::UI::Shell::{SHEmptyRecycleBinW, SHERB_NOCONFIRMATION, SHERB_NOPROGRESSUI, SHERB_NOSOUND};
    let hr = unsafe { SHEmptyRecycleBinW(std::ptr::null_mut(), std::ptr::null(), SHERB_NOCONFIRMATION | SHERB_NOPROGRESSUI | SHERB_NOSOUND) };
    hr == 0
}

pub fn clipboard_has_data() -> bool {
    use windows_sys::Win32::System::DataExchange::CountClipboardFormats;
    unsafe { CountClipboardFormats() > 0 }
}

pub fn clear_clipboard() -> bool {
    use windows_sys::Win32::System::DataExchange::{CloseClipboard, EmptyClipboard, OpenClipboard};
    unsafe {
        if OpenClipboard(std::ptr::null_mut()) == 0 {
            return false;
        }
        let ok = EmptyClipboard() != 0;
        CloseClipboard();
        ok
    }
}

/// Clear Windows' clipboard history (Win+V) through the Windows Runtime clipboard API.
pub fn clear_clipboard_history() -> bool {
    let script = "[Windows.ApplicationModel.DataTransfer.Clipboard,Windows.ApplicationModel.DataTransfer,ContentType=WindowsRuntime] | Out-Null; [Windows.ApplicationModel.DataTransfer.Clipboard]::ClearHistory()";
    run_hidden("powershell", &["-NoProfile", "-NonInteractive", "-Command", script]).map(|o| o.to_lowercase().contains("true")).unwrap_or(false)
}

/// Send files to the Recycle Bin (so the person can undo).
pub fn recycle_files(paths: &[PathBuf]) -> bool {
    use windows_sys::Win32::UI::Shell::{SHFileOperationW, FOF_ALLOWUNDO, FOF_NOCONFIRMATION, FOF_NOERRORUI, FOF_SILENT, FO_DELETE, SHFILEOPSTRUCTW};
    if paths.is_empty() {
        return true;
    }
    let mut list: Vec<u16> = Vec::new();
    for p in paths {
        list.extend(p.to_string_lossy().encode_utf16());
        list.push(0);
    }
    list.push(0);
    let mut op = SHFILEOPSTRUCTW {
        hwnd: std::ptr::null_mut(),
        wFunc: FO_DELETE,
        pFrom: list.as_ptr(),
        pTo: std::ptr::null(),
        fFlags: (FOF_ALLOWUNDO | FOF_NOCONFIRMATION | FOF_NOERRORUI | FOF_SILENT) as u16,
        fAnyOperationsAborted: 0,
        hNameMappings: std::ptr::null_mut(),
        lpszProgressTitle: std::ptr::null(),
    };
    unsafe { SHFileOperationW(&mut op) == 0 }
}

pub fn open_in_explorer(path: &str) {
    let _ = Command::new("explorer").arg(path).spawn();
}

/// Open a link (settings pages, Store pages) with the Windows shell.
pub fn open_url(url: &str) {
    let _ = Command::new("explorer").arg(url).spawn();
}

// ---------------- registry via reg.exe ----------------

#[derive(Clone, Debug)]
#[allow(dead_code)]
pub struct RegValue {
    pub name: String,
    pub kind: String,
    pub data: String,
}

/// Values of every key under `key` (with /s) or of the key itself.
pub fn reg_query(key: &str, recursive: bool) -> Vec<(String, Vec<RegValue>)> {
    let mut args = vec!["query", key];
    if recursive {
        args.push("/s");
    }
    let Some(text) = run_hidden("reg", &args) else { return vec![] };
    let mut out: Vec<(String, Vec<RegValue>)> = Vec::new();
    for line in text.lines() {
        if line.starts_with("HKEY_") {
            out.push((line.trim().to_string(), Vec::new()));
            continue;
        }
        if !line.starts_with("    ") {
            continue;
        }
        let body = &line[4..];
        let Some(idx) = body.find("    REG_") else { continue };
        let name = body[..idx].to_string();
        let rest = &body[idx + 4..];
        let (kind, data) = match rest.find("    ") {
            Some(j) => (rest[..j].to_string(), rest[j + 4..].to_string()),
            None => (rest.trim().to_string(), String::new()),
        };
        if let Some(last) = out.last_mut() {
            last.1.push(RegValue { name, kind, data });
        }
    }
    out
}

/// Windows user accounts with a profile folder (ProfileList), as (folder name, profile path).
/// Service accounts (system, LocalService, NetworkService) are left out. Read once and cached.
pub fn user_profiles() -> Vec<(String, PathBuf)> {
    static CACHE: std::sync::OnceLock<Vec<(String, PathBuf)>> = std::sync::OnceLock::new();
    CACHE
        .get_or_init(|| {
            let mut out = Vec::new();
            for (key, vals) in reg_query(r"HKLM\SOFTWARE\Microsoft\Windows NT\CurrentVersion\ProfileList", true) {
                // Real people's accounts have SIDs starting S-1-5-21-.
                if !key.rsplit('\\').next().unwrap_or("").starts_with("S-1-5-21-") {
                    continue;
                }
                let Some(v) = vals.iter().find(|v| v.name.eq_ignore_ascii_case("ProfileImagePath")) else { continue };
                let mut p = v.data.trim().to_string();
                if let Ok(sd) = std::env::var("SystemDrive") {
                    p = p.replace("%SystemDrive%", &sd);
                }
                let path = PathBuf::from(&p);
                if path.is_dir() {
                    let name = path.file_name().map(|n| n.to_string_lossy().to_string()).unwrap_or(p.clone());
                    out.push((name, path));
                }
            }
            out.sort_by(|a, b| a.0.to_lowercase().cmp(&b.0.to_lowercase()));
            out
        })
        .clone()
}

/// True when Flash Cleaner runs with administrator rights (needed to read other users' files).
/// Start a program with administrator rights and no window. `args` is its command line as one
/// string. Flash Cleaner itself runs as administrator (its manifest asks Windows once when it
/// opens), so this normally just starts the program: no extra prompt, and no hidden
/// "Start-Process -Verb RunAs" PowerShell in between, which is a pattern antivirus programs
/// watch for. Only if Flash Cleaner isn't elevated does Windows ask first. With `wait`, returns
/// once it has finished. False when it couldn't be started (or the prompt was cancelled).
pub fn run_elevated(program: &str, args: &str, wait: bool) -> bool {
    if is_admin() {
        let mut c = Command::new(program);
        c.raw_arg(args).creation_flags(CREATE_NO_WINDOW);
        return if wait { c.output().is_ok() } else { c.spawn().is_ok() };
    }
    let launcher = format!(
        "try {{ Start-Process -FilePath '{}' -Verb RunAs{} -WindowStyle Hidden -ArgumentList '{}'; 'OK' }} catch {{ 'CANCELLED' }}",
        program.replace('\'', "''"),
        if wait { " -Wait" } else { "" },
        args.replace('\'', "''")
    );
    run_hidden("powershell", &["-NoProfile", "-NonInteractive", "-Command", &launcher]).map(|o| o.contains("OK")).unwrap_or(false)
}

pub fn is_admin() -> bool {
    unsafe { windows_sys::Win32::UI::Shell::IsUserAnAdmin() != 0 }
}

/// Start Flash Cleaner again with administrator rights (Windows asks first); true if it started.
pub fn relaunch_as_admin() -> bool {
    let Ok(exe) = std::env::current_exe() else { return false };
    let script = format!("try {{ Start-Process -FilePath '{}' -Verb RunAs; 'OK' }} catch {{ 'NO' }}", exe.display().to_string().replace('\'', "''"));
    run_hidden("powershell", &["-NoProfile", "-NonInteractive", "-Command", &script]).map(|o| o.contains("OK")).unwrap_or(false)
}

fn reg_value(key: &str, name: &str) -> Option<String> {
    reg_query(key, false).into_iter().flat_map(|(_, v)| v).find(|v| v.name.eq_ignore_ascii_case(name)).map(|v| v.data)
}

/// Windows' own folder or file picker (run in a separate PowerShell so the window stays responsive).
pub fn pick_path(folder: bool) -> Option<String> {
    let script = if folder {
        "Add-Type -AssemblyName System.Windows.Forms; $d = New-Object System.Windows.Forms.FolderBrowserDialog; $d.Description = 'Choose a folder to exclude'; if ($d.ShowDialog() -eq 'OK') { $d.SelectedPath }"
    } else {
        "Add-Type -AssemblyName System.Windows.Forms; $d = New-Object System.Windows.Forms.OpenFileDialog; $d.Title = 'Choose a file to exclude'; if ($d.ShowDialog() -eq 'OK') { $d.FileName }"
    };
    let out = run_hidden("powershell", &["-NoProfile", "-STA", "-Command", script])?;
    let p = out.lines().map(|l| l.trim()).filter(|l| !l.is_empty()).last()?.to_string();
    (p.len() > 2 && p.chars().nth(1) == Some(':') || p.starts_with("\\\\")).then_some(p)
}

/// Save dialog for a text file; returns the chosen path.
pub fn pick_save_txt(default_name: &str) -> Option<String> {
    let script = format!(
        "Add-Type -AssemblyName System.Windows.Forms; $d = New-Object System.Windows.Forms.SaveFileDialog; $d.Filter = 'Text files (*.txt)|*.txt'; $d.FileName = '{}'; if ($d.ShowDialog() -eq 'OK') {{ $d.FileName }}",
        default_name.replace('\'', "")
    );
    let out = run_hidden("powershell", &["-NoProfile", "-STA", "-Command", &script])?;
    let p = out.lines().map(|l| l.trim()).filter(|l| !l.is_empty()).last()?.to_string();
    (p.len() > 2 && p.chars().nth(1) == Some(':') || p.starts_with("\\\\")).then_some(p)
}

/// Where the Start menu shortcut lives (the current user's Start menu, no admin rights needed).
pub fn start_menu_shortcut_path() -> Option<PathBuf> {
    let appdata = std::env::var_os("APPDATA")?;
    Some(PathBuf::from(appdata).join(r"Microsoft\Windows\Start Menu\Programs\Flash Cleaner.lnk"))
}

/// Create or refresh the Start menu shortcut so Flash Cleaner (with its icon) appears in Start.
/// The shortcut points at the running program and takes its icon from it.
/// The shortcut the Flash Cleaner installer (.msi) puts in everyone's Start menu.
pub fn installer_shortcut_exists() -> bool {
    let Some(pd) = std::env::var_os("ProgramData") else { return false };
    PathBuf::from(pd).join(r"Microsoft\Windows\Start Menu\Programs\Flash Cleaner.lnk").exists()
}

pub fn ensure_start_menu_shortcut() -> bool {
    // Installed with the .msi: its Start menu entry is already there, so don't add a second one.
    if installer_shortcut_exists() {
        return true;
    }
    let (Some(lnk), Ok(exe)) = (start_menu_shortcut_path(), std::env::current_exe()) else { return false };
    let q = |p: &std::path::Path| p.to_string_lossy().replace('\'', "''");
    let dir = exe.parent().map(|d| q(d)).unwrap_or_default();
    let script = format!(
        "$s = (New-Object -ComObject WScript.Shell).CreateShortcut('{lnk}'); $s.TargetPath = '{exe}'; $s.WorkingDirectory = '{dir}'; $s.IconLocation = '{exe},0'; $s.Description = 'Flash Cleaner — clean, update and repair your PC'; $s.Save()",
        lnk = q(&lnk),
        exe = q(&exe),
        dir = dir
    );
    run_hidden_ok("powershell", &["-NoProfile", "-NonInteractive", "-Command", &script]) && lnk.exists()
}

pub fn remove_start_menu_shortcut() -> bool {
    match start_menu_shortcut_path() {
        Some(p) if p.exists() => std::fs::remove_file(p).is_ok(),
        _ => true,
    }
}

/// Windows' "Choose your app mode" setting: true when apps should be dark.
/// Same as `windows_prefers_dark`, read straight from the registry (cheap enough to poll).
pub fn windows_prefers_dark_fast() -> bool {
    use windows_sys::Win32::System::Registry::{RegGetValueW, HKEY_CURRENT_USER, RRF_RT_REG_DWORD};
    let key: Vec<u16> = r"Software\Microsoft\Windows\CurrentVersion\Themes\Personalize".encode_utf16().chain([0]).collect();
    let name: Vec<u16> = "AppsUseLightTheme".encode_utf16().chain([0]).collect();
    let mut data: u32 = 1;
    let mut size: u32 = 4;
    let rc = unsafe { RegGetValueW(HKEY_CURRENT_USER, key.as_ptr(), name.as_ptr(), RRF_RT_REG_DWORD, std::ptr::null_mut(), &mut data as *mut u32 as *mut _, &mut size) };
    rc == 0 && data == 0
}

pub fn windows_prefers_dark() -> bool {
    reg_value(r"HKCU\Software\Microsoft\Windows\CurrentVersion\Themes\Personalize", "AppsUseLightTheme")
        .map(|v| v.trim().trim_start_matches("0x") == "0")
        .unwrap_or(false)
}

// ---------------- system facts ----------------

#[derive(Clone, Debug, Default)]
pub struct SysFacts {
    pub os_line: String,
    pub hw_line: String,
}

pub fn facts() -> SysFacts {
    let cv = r"HKLM\SOFTWARE\Microsoft\Windows NT\CurrentVersion";
    let mut product = reg_value(cv, "ProductName").unwrap_or_else(|| "Windows".into());
    let build: u32 = reg_value(cv, "CurrentBuildNumber").and_then(|b| b.trim().parse().ok()).unwrap_or(0);
    if build >= 22000 {
        product = product.replace("Windows 10", "Windows 11");
    }
    let admin = unsafe { windows_sys::Win32::UI::Shell::IsUserAnAdmin() } != 0;
    let bits = if cfg!(target_pointer_width = "64") { "64-bit" } else { "32-bit" };
    let os_line = format!("{product} {bits}{}", if admin { " (Admin)" } else { "" });
    let cpu = reg_value(r"HKLM\HARDWARE\DESCRIPTION\System\CentralProcessor\0", "ProcessorNameString").map(|s| s.trim().to_string()).unwrap_or_else(|| "Unknown processor".into());
    let ram = total_ram_gb();
    SysFacts { os_line, hw_line: format!("{cpu}, {ram:.1}GB RAM") }
}

fn total_ram_gb() -> f64 {
    use windows_sys::Win32::System::SystemInformation::{GlobalMemoryStatusEx, MEMORYSTATUSEX};
    let mut m: MEMORYSTATUSEX = unsafe { std::mem::zeroed() };
    m.dwLength = std::mem::size_of::<MEMORYSTATUSEX>() as u32;
    if unsafe { GlobalMemoryStatusEx(&mut m) } != 0 {
        (m.ullTotalPhys as f64 / 1024.0 / 1024.0 / 1024.0).round()
    } else {
        0.0
    }
}

// ---------------- startup programs ----------------

#[derive(Clone, Debug)]
pub struct StartupItem {
    pub name: String,
    pub command: String,
    pub source: &'static str,
    approved_key: &'static str,
    pub enabled: bool,
    pub needs_admin: bool,
}

const RUN_SOURCES: [(&str, &str, &str, bool); 4] = [
    (r"HKCU\Software\Microsoft\Windows\CurrentVersion\Run", "Current user", r"HKCU\Software\Microsoft\Windows\CurrentVersion\Explorer\StartupApproved\Run", false),
    (r"HKLM\Software\Microsoft\Windows\CurrentVersion\Run", "All users", r"HKLM\Software\Microsoft\Windows\CurrentVersion\Explorer\StartupApproved\Run", true),
    (r"HKLM\Software\WOW6432Node\Microsoft\Windows\CurrentVersion\Run", "All users (32-bit)", r"HKLM\Software\Microsoft\Windows\CurrentVersion\Explorer\StartupApproved\Run32", true),
    ("", "Startup folder", r"HKCU\Software\Microsoft\Windows\CurrentVersion\Explorer\StartupApproved\StartupFolder", false),
];

fn approved_map(key: &str) -> Vec<RegValue> {
    reg_query(key, false).into_iter().flat_map(|(_, v)| v).collect()
}

fn is_enabled(approved: &[RegValue], name: &str) -> bool {
    match approved.iter().find(|v| v.name.eq_ignore_ascii_case(name)) {
        // First byte even (02 / 06) = enabled, odd (03) = disabled — Windows' own Task Manager format.
        Some(v) => u8::from_str_radix(v.data.get(0..2).unwrap_or("02"), 16).map(|b| b % 2 == 0).unwrap_or(true),
        None => true,
    }
}

pub fn startup_items() -> Vec<StartupItem> {
    let mut out = Vec::new();
    for (run, source, approved, admin) in RUN_SOURCES {
        let ap = approved_map(approved);
        if run.is_empty() {
            let dir = PathBuf::from(std::env::var_os("APPDATA").unwrap_or_default()).join(r"Microsoft\Windows\Start Menu\Programs\Startup");
            if let Ok(rd) = std::fs::read_dir(&dir) {
                for e in rd.flatten() {
                    let name = e.file_name().to_string_lossy().to_string();
                    if name.eq_ignore_ascii_case("desktop.ini") {
                        continue;
                    }
                    out.push(StartupItem { enabled: is_enabled(&ap, &name), command: e.path().to_string_lossy().to_string(), name, source, approved_key: approved, needs_admin: admin });
                }
            }
            continue;
        }
        for (_, vals) in reg_query(run, false) {
            for v in vals {
                if v.name.is_empty() || v.name == "(Default)" {
                    continue;
                }
                out.push(StartupItem { enabled: is_enabled(&ap, &v.name), name: v.name, command: v.data, source, approved_key: approved, needs_admin: admin });
            }
        }
    }
    out.sort_by_key(|i| i.name.to_lowercase());
    out
}

pub fn set_startup_enabled(item: &StartupItem, enabled: bool) -> bool {
    let data = if enabled { "020000000000000000000000" } else { "030000000000000000000000" };
    run_hidden_ok("reg", &["add", item.approved_key, "/v", &item.name, "/t", "REG_BINARY", "/d", data, "/f"])
}

// ---------------- installed programs ----------------

#[derive(Clone, Debug)]
pub struct Program {
    pub name: String,
    pub publisher: String,
    pub version: String,
    pub size_kb: u64,
    pub installed: String,
    pub uninstall: String,
    /// Silent uninstall command when one is known (QuietUninstallString, MSI /qn, Inno /VERYSILENT).
    pub quiet: Option<String>,
    /// Registry key of the entry — gone once the program is removed.
    pub key: String,
}

/// A silent uninstall command for an entry, when the installer type supports one.
fn quiet_uninstall(quiet_value: &str, uninstall: &str) -> Option<String> {
    if !quiet_value.trim().is_empty() {
        return Some(quiet_value.trim().to_string());
    }
    let low = uninstall.to_lowercase();
    if low.contains("msiexec") {
        if let (Some(a), Some(b)) = (uninstall.find('{'), uninstall.find('}')) {
            if b > a {
                return Some(format!("MsiExec.exe /X{} /qn /norestart", &uninstall[a..=b]));
            }
        }
    }
    // Inno Setup uninstallers are named unins000.exe, unins001.exe, …
    let exe = low.trim_matches('"').split('"').next().unwrap_or("").to_string();
    let file = exe.rsplit('\\').next().unwrap_or("");
    if file.starts_with("unins") && file.ends_with(".exe") && file[5..file.len() - 4].chars().all(|c| c.is_ascii_digit()) {
        let base = uninstall.trim();
        return Some(format!("{base} /VERYSILENT /SUPPRESSMSGBOXES /NORESTART"));
    }
    None
}

pub fn installed_programs() -> Vec<Program> {
    let roots = [
        r"HKLM\Software\Microsoft\Windows\CurrentVersion\Uninstall",
        r"HKLM\Software\WOW6432Node\Microsoft\Windows\CurrentVersion\Uninstall",
        r"HKCU\Software\Microsoft\Windows\CurrentVersion\Uninstall",
    ];
    let mut out: Vec<Program> = Vec::new();
    for root in roots {
        for (key, vals) in reg_query(root, true) {
            let get = |n: &str| vals.iter().find(|v| v.name.eq_ignore_ascii_case(n)).map(|v| v.data.clone()).unwrap_or_default();
            let name = get("DisplayName");
            if name.is_empty() || get("SystemComponent").ends_with('1') || !get("ParentKeyName").is_empty() {
                continue;
            }
            let uninstall = {
                let q = get("QuietUninstallString");
                let u = get("UninstallString");
                if u.is_empty() { q } else { u }
            };
            if uninstall.is_empty() {
                continue;
            }
            let size_kb = u64::from_str_radix(get("EstimatedSize").trim_start_matches("0x"), 16).unwrap_or(0);
            let d = get("InstallDate");
            let installed = if d.len() == 8 { format!("{}-{}-{}", &d[0..4], &d[4..6], &d[6..8]) } else { String::new() };
            if out.iter().any(|p| p.name == name && p.version == get("DisplayVersion")) {
                continue;
            }
            let quiet = quiet_uninstall(&get("QuietUninstallString"), &get("UninstallString"));
            out.push(Program { name, publisher: get("Publisher"), version: get("DisplayVersion"), size_kb, installed, uninstall, quiet, key });
        }
    }
    out.sort_by_key(|p| p.name.to_lowercase());
    out
}

pub fn run_uninstaller(cmdline: &str) -> bool {
    Command::new("cmd").raw_arg(format!("/C \"{cmdline}\"")).creation_flags(CREATE_NO_WINDOW).spawn().is_ok()
}

/// Result of removing one program.
#[derive(Clone, Debug)]
pub struct UninstallOutcome {
    pub name: String,
    pub removed: bool,
    /// "silent" or "normal": how it was finally removed (or last tried).
    pub mode: String,
    pub note: String,
}

/// Uninstall several programs in one elevated session (one permission prompt). Each is first
/// removed silently when a silent command is known; if that isn't possible or the program is still
/// installed afterwards, its normal uninstaller runs (so the person can finish it). Removal is
/// confirmed by its uninstall registry entry disappearing.
pub fn uninstall_batch(programs: &[Program], mut on_done: impl FnMut(UninstallOutcome)) {
    let dir = work_dir("uninstall").unwrap_or_default();
    clear_dir(&dir);
    let q = |s: &str| s.replace('\'', "''");
    let mut script = String::from("$ErrorActionPreference='Continue'\nfunction Gone($k) { -not (Test-Path ('Registry::' + $k)) }\nfunction Run($c) { try { (Start-Process cmd -ArgumentList ('/c \"' + $c + '\"') -WindowStyle Hidden -Wait -PassThru).ExitCode } catch { -1 } }\n");
    for (i, p) in programs.iter().enumerate() {
        let out = dir.join(format!("{i}.txt"));
        let quiet = p.quiet.as_deref().map(q).unwrap_or_default();
        script += &format!(
            "$k = '{key}'; $mode = 'silent'; $code = ''\n\
             if ('{quiet}' -ne '') {{ $code = Run '{quiet}'; Start-Sleep -Seconds 2 }}\n\
             if (-not (Gone $k)) {{ $mode = 'normal'; $code = Run '{normal}'; for ($t = 0; $t -lt 90 -and -not (Gone $k); $t++) {{ Start-Sleep -Seconds 2 }} }}\n\
             \"RESULT|$mode|$code|$(Gone $k)\" | Out-File -Encoding ascii '{out}'\n",
            key = q(&p.key),
            quiet = quiet,
            normal = q(&p.uninstall),
            out = out.display()
        );
    }
    script += &format!("'done' | Out-File -Encoding ascii '{}'\n", dir.join("done.txt").display());
    let sp = dir.join("uninstall.ps1");
    let fail_all = |on_done: &mut dyn FnMut(UninstallOutcome), note: &str| {
        for p in programs {
            on_done(UninstallOutcome { name: p.name.clone(), removed: false, mode: String::new(), note: note.into() });
        }
    };
    if dir.as_os_str().is_empty() || std::fs::write(&sp, script).is_err() {
        fail_all(&mut on_done, "Couldn't prepare the uninstall.");
        return;
    }
    let started = run_elevated("powershell", &format!("-NoProfile -ExecutionPolicy Bypass -File \"{}\"", sp.display()), false);
    if !started {
        fail_all(&mut on_done, "Not removed — the Windows permission prompt was cancelled.");
        return;
    }
    let mut pending: Vec<usize> = (0..programs.len()).collect();
    let t0 = std::time::Instant::now();
    while !pending.is_empty() && t0.elapsed().as_secs() < 6 * 3600 {
        pending.retain(|&i| {
            let Ok(text) = std::fs::read_to_string(dir.join(format!("{i}.txt"))) else { return true };
            let f: Vec<&str> = text.trim().trim_start_matches('\u{feff}').split('|').collect();
            if f.len() < 4 {
                return true;
            }
            let removed = f[3].trim().eq_ignore_ascii_case("true");
            let mode = f[1].to_string();
            let note = if removed {
                if mode == "silent" { "Removed silently".to_string() } else { "Removed with its own uninstaller".to_string() }
            } else if mode == "normal" {
                "Still installed — its uninstaller may still be open or was cancelled".to_string()
            } else {
                format!("Still installed (exit code {})", f[2])
            };
            on_done(UninstallOutcome { name: programs[i].name.clone(), removed, mode, note });
            false
        });
        if dir.join("done.txt").exists() && !pending.is_empty() {
            // Give the last result file a moment, then stop.
            std::thread::sleep(std::time::Duration::from_millis(500));
            if pending.iter().all(|i| !dir.join(format!("{i}.txt")).exists()) {
                break;
            }
        }
        std::thread::sleep(std::time::Duration::from_millis(800));
    }
    for i in pending {
        on_done(UninstallOutcome { name: programs[i].name.clone(), removed: false, mode: String::new(), note: "No result was reported".into() });
    }
}

// ---------------- running apps (Optimizer) ----------------

#[derive(Clone, Debug)]
pub struct AppUsage {
    pub name: String,
    /// Share of the whole CPU right now, in percent.
    pub cpu: f32,
    /// Private memory in MB.
    pub mem_mb: f32,
    pub processes: u32,
}

impl AppUsage {
    /// Simple impact score: CPU percent plus 1 point per 200 MB of memory.
    pub fn score(&self) -> f32 {
        self.cpu + self.mem_mb / 200.0
    }
    pub fn impact(&self) -> &'static str {
        if self.cpu >= 10.0 || self.mem_mb >= 1000.0 {
            "High"
        } else if self.cpu >= 3.0 || self.mem_mb >= 300.0 {
            "Medium"
        } else {
            "Low"
        }
    }
}

/// Windows parts that should never be closed from here.
pub fn is_system_process(name: &str) -> bool {
    const SYS: [&str; 22] = [
        "system", "registry", "smss", "csrss", "wininit", "services", "lsass", "svchost", "fontdrvhost", "dwm", "winlogon",
        "memory compression", "msmpeng", "explorer", "sihost", "ctfmon", "searchhost", "startmenuexperiencehost", "runtimebroker",
        "taskhostw", "securityhealthservice", "flash-cleaner",
    ];
    SYS.contains(&name.to_lowercase().as_str())
}

/// The heaviest running apps right now (by CPU and memory), grouped by program name.
pub fn heavy_apps() -> Vec<AppUsage> {
    let script = r#"$n = (Get-CimInstance Win32_ComputerSystem).NumberOfLogicalProcessors; if (-not $n) { $n = 1 }; Get-CimInstance Win32_PerfFormattedData_PerfProc_Process | Where-Object { $_.Name -ne '_Total' -and $_.Name -ne 'Idle' -and $_.IDProcess -ne 0 } | ForEach-Object { [pscustomobject]@{ N = ($_.Name -replace '#\d+$',''); C = [double]$_.PercentProcessorTime / $n; M = [double]$_.WorkingSetPrivate / 1MB } } | Group-Object N | ForEach-Object { [pscustomobject]@{ N = $_.Name; C = [math]::Round(($_.Group | Measure-Object C -Sum).Sum, 1); M = [math]::Round(($_.Group | Measure-Object M -Sum).Sum, 0); K = $_.Count } } | ConvertTo-Csv -NoTypeInformation"#;
    let Some(text) = run_hidden("powershell", &["-NoProfile", "-NonInteractive", "-Command", script]) else { return vec![] };
    let mut out: Vec<AppUsage> = text
        .lines()
        .skip(1)
        .filter_map(|l| {
            let f = parse_csv_line(l.trim());
            (f.len() >= 4).then(|| AppUsage {
                name: f[0].clone(),
                cpu: f[1].replace(',', ".").parse().unwrap_or(0.0),
                mem_mb: f[2].replace(',', ".").parse().unwrap_or(0.0),
                processes: f[3].parse().unwrap_or(1),
            })
        })
        .collect();
    out.sort_by(|a, b| b.score().partial_cmp(&a.score()).unwrap_or(std::cmp::Ordering::Equal));
    out.truncate(12);
    out
}

/// Ask a program to close (like clicking its X), without forcing it.
pub fn close_app(name: &str) -> bool {
    run_hidden_ok("taskkill", &["/IM", &format!("{name}.exe")])
}

// ---------------- drivers ----------------

#[derive(Clone, Debug)]
pub struct Driver {
    pub device: String,
    pub version: String,
    pub maker: String,
    pub date: String,
    pub years_old: f32,
}

pub fn csv_fields(line: &str) -> Vec<String> {
    parse_csv_line(line)
}

fn parse_csv_line(line: &str) -> Vec<String> {
    let mut out = Vec::new();
    let mut cur = String::new();
    let mut quoted = false;
    let mut chars = line.chars().peekable();
    while let Some(c) = chars.next() {
        match c {
            '"' if quoted && chars.peek() == Some(&'"') => {
                cur.push('"');
                chars.next();
            }
            '"' => quoted = !quoted,
            ',' if !quoted => out.push(std::mem::take(&mut cur)),
            _ => cur.push(c),
        }
    }
    out.push(cur);
    out
}

pub fn drivers() -> Vec<Driver> {
    let script = "Get-CimInstance Win32_PnPSignedDriver | Where-Object { $_.DeviceName -and $_.DriverVersion } | ForEach-Object { [pscustomobject]@{N=$_.DeviceName;V=$_.DriverVersion;M=$_.Manufacturer;D=$(if($_.DriverDate){$_.DriverDate.ToString('yyyy-MM-dd')}else{''})} } | ConvertTo-Csv -NoTypeInformation";
    let Some(text) = run_hidden("powershell", &["-NoProfile", "-NonInteractive", "-Command", script]) else { return vec![] };
    let now_year = current_year_fraction();
    let mut out: Vec<Driver> = Vec::new();
    for line in text.lines().skip(1) {
        let f = parse_csv_line(line.trim());
        if f.len() < 4 {
            continue;
        }
        let date = f[3].clone();
        // Windows' own in-box drivers carry fixed old dates (e.g. 2006-06-21) and update through
        // Windows Update, so only third-party drivers are aged.
        let maker = f[2].to_lowercase();
        let inbox = maker.contains("microsoft") || maker.starts_with("(standard") || maker.starts_with("standard") || maker.is_empty();
        let years_old = if inbox { 0.0 } else { date_year_fraction(&date).map(|d| (now_year - d).max(0.0)).unwrap_or(0.0) };
        if out.iter().any(|d| d.device == f[0] && d.version == f[1]) {
            continue;
        }
        out.push(Driver { device: f[0].clone(), version: f[1].clone(), maker: f[2].clone(), date, years_old });
    }
    out.sort_by(|a, b| b.years_old.partial_cmp(&a.years_old).unwrap_or(std::cmp::Ordering::Equal));
    out
}

fn date_year_fraction(d: &str) -> Option<f32> {
    let y: f32 = d.get(0..4)?.parse().ok()?;
    let m: f32 = d.get(5..7)?.parse().ok()?;
    Some(y + (m - 1.0) / 12.0)
}

fn current_year_fraction() -> f32 {
    let secs = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map(|d| d.as_secs()).unwrap_or(0);
    1970.0 + secs as f32 / 31_557_600.0
}

/// Local date and time as "YYYY-MM-DD HH:MM" (the original stores the time of each driver scan,
/// ProcessNewState state 3 → _time64).
pub fn local_time_text() -> String {
    use windows_sys::Win32::System::SystemInformation::GetLocalTime;
    let mut t = unsafe { std::mem::zeroed() };
    unsafe { GetLocalTime(&mut t) };
    format!("{}-{:02}-{:02} {:02}:{:02}", t.wYear, t.wMonth, t.wDay, t.wHour, t.wMinute)
}

// ---------------- driver updates through Windows Update ----------------

#[derive(Clone, Debug)]
pub struct DriverUpdate {
    pub id: String,
    pub title: String,
    pub maker: String,
    pub date: String,
    pub size_mb: f32,
}

/// Ask Windows Update (Windows Update Agent COM API) for driver updates that aren't installed.
/// None when Windows Update couldn't be reached.
pub fn driver_updates() -> Option<Vec<DriverUpdate>> {
    let script = r#"$ErrorActionPreference='Stop'; try { $s = New-Object -ComObject Microsoft.Update.Session; $r = $s.CreateUpdateSearcher().Search("IsInstalled=0 and Type='Driver' and IsHidden=0"); 'OK'; foreach($u in $r.Updates){ $d=''; if($u.DriverVerDate){ $d=([datetime]$u.DriverVerDate).ToString('yyyy-MM-dd') }; [pscustomobject]@{I=$u.Identity.UpdateID;T=$u.Title;M=$u.DriverManufacturer;D=$d;S=[math]::Round($u.MaxDownloadSize/1MB,1)} | ConvertTo-Csv -NoTypeInformation | Select-Object -Skip 1 } } catch { 'ERR' }"#;
    let text = run_hidden("powershell", &["-NoProfile", "-NonInteractive", "-Command", script])?;
    let mut lines = text.lines().map(|l| l.trim()).filter(|l| !l.is_empty());
    if lines.next()? != "OK" {
        return None;
    }
    let mut out = Vec::new();
    for line in lines {
        let f = parse_csv_line(line);
        if f.len() < 5 {
            continue;
        }
        out.push(DriverUpdate { id: f[0].clone(), title: f[1].clone(), maker: f[2].clone(), date: f[3].clone(), size_mb: f[4].replace(',', ".").parse().unwrap_or(0.0) });
    }
    Some(out)
}

/// Result for one driver update.
#[derive(Clone, Debug)]
pub struct DriverResult {
    pub id: String,
    /// Windows Update OperationResultCode: 2 succeeded, 3 succeeded with errors, 4 failed, 5 aborted.
    pub code: u32,
    /// Windows Update HRESULT (0 when fine).
    pub hresult: u32,
    /// "download" or "install": where it stopped.
    pub phase: String,
}

impl DriverResult {
    pub fn ok(&self) -> bool {
        self.code == 2 || self.code == 3
    }
}

#[derive(Clone, Debug)]
pub struct DriverInstallReport {
    pub results: Vec<DriverResult>,
    pub reboot: bool,
    pub cancelled: bool,
    /// Windows already had a restart pending before installing.
    pub pending_restart: bool,
    /// Script-level error text, if any.
    pub error: Option<String>,
    /// Updates reported as installed that Windows Update still lists after verification.
    pub unverified: usize,
    /// Fresh list from the verification scan.
    pub after: Option<Vec<DriverUpdate>>,
    /// Whether a restore point was made before installing (None = not attempted).
    pub restore_point: Option<bool>,
    /// Current drivers backed up first: (how many, folder).
    pub backup: Option<(u32, String)>,
}

/// Plain-language reason for a Windows Update error code.
pub fn wu_reason(hr: u32, phase: &str) -> String {
    let text = match hr {
        0x8024_0016 => "Another update is already installing — wait for it to finish, then try again.",
        0x8024_A105 | 0x8024_0030 => "Windows needs a restart before it can install this — restart, then try again.",
        0x8024_0017 => "Not needed on this PC (the device isn't present or a newer driver is already installed).",
        0x8007_0103 => "Windows says this driver is already installed or a better match is in use — nothing to do.",
        0x800F_020B => "The device isn't connected — plug it in, then try again.",
        0x8024_200B | 0x8007_0643 => "The driver's own installer failed — the device may be in use; close programs using it and try again.",
        0x8007_0005 => "Access was denied — approve the Windows permission prompt and try again.",
        0x8024_6007 | 0x8024_6008 | 0x8024_402C | 0x8024_4022 | 0x8007_2EE2 | 0x8007_2EFD | 0x8007_2EE7 => "Couldn't download it from Windows Update — check your internet connection.",
        0x8024_200D => "The download was incomplete — try again.",
        0x8024_001E => "The Windows Update service was shutting down — try again in a minute.",
        0x8007_0422 => "The Windows Update service is turned off — turn it on in Services and try again.",
        0x8024_002E | 0x8024_0025 => "Windows Update is blocked by a policy on this PC.",
        0x8024_000B => "The update was cancelled.",
        0x800F_0922 => "Windows couldn't finish the install (often a full system reserved partition).",
        0 if phase == "download" => "The download didn't finish — try again.",
        0 => "Windows Update didn't say why — try again after a restart.",
        _ => "",
    };
    if text.is_empty() {
        format!("Windows Update error 0x{hr:08X} while trying to {phase} — try again after a restart.")
    } else {
        text.to_string()
    }
}

/// The original waits 2 seconds after UPDATE_FINISHED before verifying
/// (CDriverUpdaterSciterCtrl::ProcessNewState: SetTimer(hwnd, 1, 2000)).
pub const DRIVER_VERIFY_DELAY_MS: u64 = 2000;

/// Install, wait, then verify by scanning Windows Update again (like the original's
/// ProcessNewState → OnTimer → "Update Complete" only after verification).
pub fn install_and_verify_drivers(ids: &[String]) -> DriverInstallReport {
    let mut rep = install_driver_updates(ids);
    if rep.cancelled {
        return rep;
    }
    std::thread::sleep(std::time::Duration::from_millis(DRIVER_VERIFY_DELAY_MS));
    rep.after = driver_updates();
    if let Some(after) = &rep.after {
        rep.unverified = rep.results.iter().filter(|r| r.ok() && after.iter().any(|u| u.id == r.id)).count();
    }
    rep
}

/// Download and install the chosen driver updates one at a time (so one bad driver can't stop the
/// others), recording each step's Windows Update result and error code. Installing needs
/// administrator rights, so it runs in an elevated PowerShell (Windows asks once).
pub fn install_driver_updates(ids: &[String]) -> DriverInstallReport {
    let dir = work_dir("").unwrap_or_default();
    let script_path = dir.join("install_drivers.ps1");
    let out_path = dir.join("install_drivers.txt");
    let _ = std::fs::remove_file(&out_path);
    let script = r#"param([string]$Out, [string]$Ids)
$want = $Ids.Split(',')
$lines = @()
try {
  $s = New-Object -ComObject Microsoft.Update.Session
  $s.ClientApplicationID = 'Flash Cleaner'
#BACKUPFN#
#RESTORE#
  try { $lines += "pending|$((New-Object -ComObject Microsoft.Update.SystemInfo).RebootRequired)" } catch {}
  $r = $s.CreateUpdateSearcher().Search("IsInstalled=0 and Type='Driver' and IsHidden=0")
  # Copy the drivers these updates replace before installing anything.
  $hws = @()
  foreach ($u in $r.Updates) { if ($want -contains $u.Identity.UpdateID) { try { $hws += $u.DriverHardwareID } catch {} } }
  $bn = Backup-Infs (Infs-ForHardwareIds $hws)
  $lines += "backup|$bn|$bk"
  $reboot = $false
  foreach ($u in $r.Updates) {
    $id = $u.Identity.UpdateID
    if (-not ($want -contains $id)) { continue }
    $one = New-Object -ComObject Microsoft.Update.UpdateColl
    try { if (-not $u.EulaAccepted) { $u.AcceptEula() } } catch {}
    [void]$one.Add($u)
    $phase = 'download'
    try {
      if (-not $u.IsDownloaded) {
        $d = $s.CreateUpdateDownloader(); $d.Updates = $one
        $dres = $d.Download().GetUpdateResult(0)
        if ($dres.ResultCode -ne 2 -and $dres.ResultCode -ne 3) { $lines += "res|$id|$($dres.ResultCode)|$('{0:X8}' -f $dres.HResult)|download"; continue }
      }
      $phase = 'install'
      $i = $s.CreateUpdateInstaller()
      if ($i.IsBusy) { $lines += "res|$id|4|80240016|install"; continue }
      $i.ForceQuiet = $true
      $i.AllowSourcePrompts = $false
      $i.Updates = $one
      $ir = $i.Install()
      $ires = $ir.GetUpdateResult(0)
      if ($ir.RebootRequired) { $reboot = $true }
      $lines += "res|$id|$($ires.ResultCode)|$('{0:X8}' -f $ires.HResult)|install"
    } catch {
      $lines += "res|$id|4|$('{0:X8}' -f $_.Exception.HResult)|$phase"
    }
  }
  $lines += "reboot|$reboot"
} catch { $lines += "error|$('{0:X8}' -f $_.Exception.HResult)|$($_.Exception.Message)" }
$lines += "done|1"
$lines | Out-File -Encoding utf8 $Out
"#
    // A restore point first, as Snappy Driver Installer Origin does before installing drivers.
    .replace("#RESTORE#", crate::drivers_local::RESTORE_POINT_PS)
    .replace("#BACKUPFN#", crate::drivers_local::DRIVER_BACKUP_PS);
    let empty = |cancelled: bool| DriverInstallReport { results: vec![], reboot: false, cancelled, pending_restart: false, error: None, unverified: 0, after: None, restore_point: None, backup: None };
    if dir.as_os_str().is_empty() || std::fs::write(&script_path, script).is_err() {
        return empty(true);
    }
    let inner = format!(
        "-NoProfile -ExecutionPolicy Bypass -WindowStyle Hidden -File \"{}\" -Out \"{}\" -Ids \"{}\"",
        script_path.display(),
        out_path.display(),
        ids.join(",")
    );
    let _ = run_elevated("powershell", &inner, true);
    let text = std::fs::read_to_string(&out_path).unwrap_or_default();
    let text = text.trim_start_matches('\u{feff}');
    let mut rep = empty(!text.contains("done|"));
    for line in text.lines() {
        let f: Vec<&str> = line.trim().split('|').collect();
        match f.first().copied() {
            Some("reboot") => rep.reboot = f.get(1).map(|v| v.eq_ignore_ascii_case("true")).unwrap_or(false),
            Some("pending") => rep.pending_restart = f.get(1).map(|v| v.eq_ignore_ascii_case("true")).unwrap_or(false),
            Some("restore") => rep.restore_point = f.get(1).map(|v| v.eq_ignore_ascii_case("true")),
            Some("backup") if f.len() >= 3 => rep.backup = Some((f[1].trim().parse().unwrap_or(0), f[2].trim().to_string())),
            Some("error") => rep.error = Some(f.get(2).unwrap_or(&"").to_string()),
            Some("res") if f.len() >= 5 => rep.results.push(DriverResult {
                id: f[1].to_string(),
                code: f[2].trim().parse().unwrap_or(4),
                hresult: u32::from_str_radix(f[3].trim(), 16).unwrap_or(0),
                phase: f[4].trim().to_string(),
            }),
            _ => {}
        }
    }
    // Asked for but not reported: Windows Update no longer offers it (installed or superseded).
    for id in ids {
        if !rep.cancelled && !rep.results.iter().any(|r| &r.id == id) {
            rep.results.push(DriverResult { id: id.clone(), code: 4, hresult: 0x8024_0017, phase: "install".into() });
        }
    }
    rep
}

// ---------------- winget ----------------

#[derive(Clone, Debug)]
pub struct Upgrade {
    pub name: String,
    pub id: String,
    pub current: String,
    pub available: String,
}

pub fn winget_available() -> bool {
    run_hidden("winget", &["--version"]).map(|v| v.trim().starts_with('v')).unwrap_or(false)
}

pub fn winget_upgrades() -> Option<Vec<Upgrade>> {
    let text = run_hidden("winget", &["upgrade", "--accept-source-agreements", "--disable-interactivity"])?;
    // winget draws a spinner with carriage returns; keep only the final text of each line.
    let lines: Vec<String> = text.lines().map(|l| l.rsplit('\r').next().unwrap_or("").to_string()).collect();
    let header_idx = lines.iter().position(|l| l.contains("Name") && l.contains(" Id ") && l.contains("Version") && l.contains("Available"))?;
    let header: Vec<char> = lines[header_idx].chars().collect();
    let hs: String = header.iter().collect();
    let col = |word: &str| hs.find(word).map(|b| hs[..b].chars().count());
    let name_c = col("Name")?;
    let id_c = col(" Id ").map(|c| c + 1)?;
    let ver_c = col("Version")?;
    let avail_c = col("Available")?;
    let src_c = col("Source").unwrap_or(usize::MAX);
    let mut out = Vec::new();
    for l in lines.iter().skip(header_idx + 1) {
        if l.trim().is_empty() {
            break;
        }
        if l.trim_start().starts_with("---") {
            continue;
        }
        let ch: Vec<char> = l.chars().collect();
        if ch.len() < avail_c {
            break;
        }
        let cut = |a: usize, b: usize| -> String { ch.iter().skip(a).take(b.saturating_sub(a)).collect::<String>().trim().to_string() };
        let up = Upgrade { name: cut(name_c, id_c), id: cut(id_c, ver_c), current: cut(ver_c, avail_c), available: cut(avail_c, src_c.min(ch.len())) };
        if up.id.is_empty() || up.id.contains(' ') {
            continue;
        }
        out.push(up);
    }
    Some(out)
}

/// Outcome of one winget upgrade.
#[derive(Clone, Debug)]
pub struct UpgradeOutcome {
    pub id: String,
    pub ok: bool,
    /// Plain reason when it didn't work (or a note such as "restart to finish").
    pub reason: Option<String>,
}

/// Plain-language meaning of winget's exit codes (and the installer's own output when the code
/// alone doesn't say). Returns (counts as success, reason).
pub fn winget_reason(code: i64, output: &str) -> (bool, Option<String>) {
    let c = code as u32;
    let r = |s: &str| Some(s.to_string());
    match c {
        0 => (true, None),
        0x8A15_0109 => (true, r("Updated — restart your PC to finish.")),
        0x8A15_010B => (true, r("Updated — the installer started a restart.")),
        0x8A15_010D => (true, r("Already up to date.")),
        0x8A15_002B => (false, r("No update applies to this PC (a different installer type or architecture is needed). Try updating from the program itself.")),
        0x8A15_0101 | 0x8A15_0111 => (false, r("The program is running — close it, then try again.")),
        0x8A15_0102 => (false, r("Another installation is in progress — wait for it to finish, then try again.")),
        0x8A15_0103 => (false, r("One of its files is in use — close the program (check the system tray), then try again.")),
        0x8A15_0104 | 0x8A15_0110 => (false, r("A component it needs is missing.")),
        0x8A15_0105 => (false, r("Not enough free disk space.")),
        0x8A15_0106 => (false, r("Not enough memory to install.")),
        0x8A15_0107 => (false, r("No internet connection.")),
        0x8A15_0108 => (false, r("The program's installer reported an error — the publisher's support may help.")),
        0x8A15_010A => (false, r("Restart your PC first, then try again.")),
        0x8A15_010C => (false, r("The update was cancelled.")),
        0x8A15_010E => (false, r("The 'update' would be an older version.")),
        0x8A15_010F => (false, r("Blocked by a policy on this PC.")),
        0x8A15_0112 => (false, r("The installer didn't accept silent mode — use 'Update with installer'.")),
        0x8A15_0113 => (false, r("Not supported on this version of Windows.")),
        0x8A15_0114 => (false, r("Can't be updated in place — uninstall the old version, then install the new one.")),
        0x8A15_0011 => (false, r("The download didn't match its checksum (the publisher changed the file) — try again later.")),
        0x8A15_0014 => (false, r("The package is no longer in the winget catalogue.")),
        0x8A15_0008 => (false, r("The download failed — check your connection and try again.")),
        _ => {
            // Fall back to what winget printed, e.g. "Installer failed with exit code: 1603".
            let lines: Vec<&str> = output.split(['\r', '\n']).map(|l| l.trim()).filter(|l| l.len() > 3 && !l.chars().all(|c| "-\\|/█▒ ".contains(c))).collect();
            if let Some(l) = lines.iter().rev().find(|l| l.to_lowercase().contains("exit code")) {
                let code_txt = l.rsplit(':').next().unwrap_or("").trim();
                let hint = match code_txt {
                    "1603" => " (a general installer error — often the program is running or an older version is damaged)",
                    "1618" => " (another installation is running)",
                    "1638" => " (another version is already installed — uninstall it first)",
                    "1641" | "3010" => " (it worked — restart to finish)",
                    _ => "",
                };
                if code_txt == "1641" || code_txt == "3010" {
                    return (true, r("Updated — restart your PC to finish."));
                }
                return (false, Some(format!("The program's own installer failed (code {code_txt}){hint}.")));
            }
            let last = lines.last().copied().unwrap_or("");
            (false, Some(if last.is_empty() { format!("winget error 0x{c:08X}.") } else { format!("{last} (winget 0x{c:08X})") }))
        }
    }
}

/// Update programs with winget in one elevated session (one permission prompt), so installers
/// that need administrator rights don't fail silently. Each program's output and exit code are
/// kept; `on_done` is called as each finishes. `interactive` shows the program's own installer
/// window instead of a silent install (some installers refuse silent mode).
pub fn winget_update_batch(ids: &[String], interactive: bool, mut on_done: impl FnMut(UpgradeOutcome)) {
    let dir = work_dir("winget").unwrap_or_default();
    clear_dir(&dir);
    let safe = |id: &str| id.chars().map(|c| if c.is_ascii_alphanumeric() || c == '.' || c == '-' { c } else { '_' }).collect::<String>();
    let mode = if interactive { "--interactive" } else { "--silent" };
    let mut script = String::from("$ErrorActionPreference='Continue'\n");
    for id in ids {
        let s = safe(id);
        script += &format!(
            "& winget upgrade --id '{id}' -e {mode} --include-unknown --accept-package-agreements --accept-source-agreements --disable-interactivity *> \"{d}\\{s}.out\"\n\"$LASTEXITCODE\" | Out-File -Encoding ascii \"{d}\\{s}.code\"\n",
            id = id.replace('\'', "''"),
            d = dir.display()
        );
    }
    script += &format!("'done' | Out-File -Encoding ascii \"{}\\done.txt\"\n", dir.display());
    let script_path = dir.join("update.ps1");
    let report_all = |on_done: &mut dyn FnMut(UpgradeOutcome), reason: &str| {
        for id in ids {
            on_done(UpgradeOutcome { id: id.clone(), ok: false, reason: Some(reason.to_string()) });
        }
    };
    if dir.as_os_str().is_empty() || std::fs::write(&script_path, script).is_err() {
        report_all(&mut on_done, "Couldn't prepare the update.");
        return;
    }
    let started = run_elevated("powershell", &format!("-NoProfile -ExecutionPolicy Bypass -File \"{}\"", script_path.display()), false);
    if !started {
        report_all(&mut on_done, "Not updated — the Windows permission prompt was cancelled.");
        return;
    }
    let mut pending: Vec<String> = ids.to_vec();
    let t0 = std::time::Instant::now();
    loop {
        pending.retain(|id| {
            let s = safe(id);
            let Ok(code_txt) = std::fs::read_to_string(dir.join(format!("{s}.code"))) else { return true };
            let code: i64 = code_txt.trim().trim_start_matches('\u{feff}').parse().unwrap_or(-1);
            let out = std::fs::read(dir.join(format!("{s}.out"))).map(|b| decode_any(&b)).unwrap_or_default();
            let (ok, reason) = winget_reason(code, &out);
            on_done(UpgradeOutcome { id: id.clone(), ok, reason });
            false
        });
        if pending.is_empty() || dir.join("done.txt").exists() || t0.elapsed().as_secs() > 4 * 3600 {
            break;
        }
        std::thread::sleep(std::time::Duration::from_millis(700));
    }
    for id in pending {
        on_done(UpgradeOutcome { id, ok: false, reason: Some("The update didn't report back — try again.".into()) });
    }
}

/// Text from a file that may be UTF-16 (PowerShell redirection) or UTF-8.
fn decode_any(b: &[u8]) -> String {
    if b.starts_with(&[0xFF, 0xFE]) {
        let v: Vec<u16> = b[2..].chunks_exact(2).map(|c| u16::from_le_bytes([c[0], c[1]])).collect();
        String::from_utf16_lossy(&v)
    } else {
        String::from_utf8_lossy(b.strip_prefix(&[0xEF, 0xBB, 0xBF]).unwrap_or(b)).to_string()
    }
}

#[cfg(test)]
mod work_dir_tests {
    use super::*;

    #[test]
    fn only_administrators_can_open_the_work_folder() {
        let d = work_dir("scripts").unwrap();
        let f = d.join("x.ps1");
        std::fs::write(&f, "'hello'").unwrap();
        for p in [d.parent().unwrap().to_path_buf(), d.clone(), f.clone()] {
            let text = run_hidden("icacls", &[&p.to_string_lossy()]).unwrap();
            assert_eq!(text.matches(":(").count(), 2, "{text}");
            assert!(text.contains("SYSTEM:") && text.contains("Administrators:"), "{text}");
        }
        assert_eq!(work_dir("scripts").unwrap(), d);
        let _ = std::fs::remove_dir_all(d.parent().unwrap());
    }
}
