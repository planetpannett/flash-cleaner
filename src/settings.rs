//! Options, with the same defaults as the original.
use std::collections::BTreeMap;
use std::path::PathBuf;

/// The overwrite methods live in wipe_std.rs (checked against VeraCrypt's wipe modes).
pub use crate::wipe_std::{fill_pass, WipeMethod, WipeRng};

#[derive(Clone, Debug)]
pub struct Settings {
    pub delay_temp: bool,          // DelayTemp = 1
    pub delay_rb: bool,            // DelayRB = 0
    pub hide_warnings: bool,       // HideWarnings = 0
    pub secure_delete: bool,       // SecureDeleteType = 0
    pub wipe_method: WipeMethod,   // SecureDeleteMethod
    pub shutdown_after_clean: bool, // ShutdownAfterClean = 0
    pub show_time_taken: bool,     // ShowTimeTaken = 0
    pub update_check: bool,        // UpdateCheck = 1
    /// Look on GitHub for a newer Flash Cleaner when it starts (Options > About > Updates).
    pub check_app_updates: bool,
    pub monitoring: bool,          // Monitoring = 1
    pub browser_monitoring: bool,  // BrowserMonitoring = 0
    pub system_monitoring: bool,   // SystemMonitoring = 0
    pub checked: BTreeMap<String, bool>, // Custom Clean ticks
    /// Dark mode; None = follow Windows' app colour mode.
    pub dark_mode: Option<bool>,
    /// Start menu shortcut wanted (default yes).
    pub start_menu: bool,
    /// Folders and files left out of every scan and clean.
    pub excludes: Vec<String>,
    pub auto_close: bool,          // AutoClose = 0
    pub backup_prompt: bool,       // BackupPrompt = 1
    /// Sites whose cookies are kept (CookiesToSave, empty list).
    pub cookies_keep: Vec<String>,
    /// Run the intelligent cookie scan when the cookie list is first opened (RunICS = 1).
    pub run_ics: bool,
    /// Extra folders/files to clean (CustomFolders / CustomFiles, empty).
    pub includes: Vec<Include>,
    /// Which Windows users to clean (UsersMethod): 0 current, 1 all, 2 selected.
    pub users_method: u8,
    /// Profile folder names for "selected users" (SelectedUsers).
    pub selected_users: Vec<String>,
    /// Files in use are removed when Windows next starts (needs administrator rights), like
    /// BleachBit's delete_locked_file.
    pub delete_at_reboot: bool,
    /// Ask to close open browsers before cleaning their history, cookies or cache.
    pub warn_browsers: bool,
    /// Scheduled clean: 0 off, 1 daily, 2 weekly.
    pub schedule: u8,
    /// Weekly day, 0 = Monday … 6 = Sunday.
    pub schedule_day: u8,
    pub schedule_hour: u8,
    pub schedule_min: u8,
}

/// One Include entry: a folder with a file mask (and whether to go into subfolders), or a file.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Include {
    pub path: String,
    /// "*.*" for every file; ignored for a single file.
    pub mask: String,
    pub subfolders: bool,
}

impl Include {
    fn encode(&self) -> String {
        format!("{}|{}|{}", self.path, self.mask, if self.subfolders { 1 } else { 0 })
    }
    fn decode(v: &str) -> Option<Include> {
        let mut it = v.split('|');
        let path = it.next()?.trim().to_string();
        if path.is_empty() {
            return None;
        }
        let mask = it.next().map(|m| m.trim().to_string()).filter(|m| !m.is_empty()).unwrap_or_else(|| "*.*".into());
        let subfolders = it.next().map(|s| s.trim() == "1").unwrap_or(false);
        Some(Include { path, mask, subfolders })
    }
    pub fn describe(&self) -> String {
        if std::path::Path::new(&self.path).is_file() {
            "File".into()
        } else {
            format!("{}{}", if self.mask == "*.*" || self.mask == "*" { "All files".to_string() } else { self.mask.clone() }, if self.subfolders { " · with subfolders" } else { "" })
        }
    }
}

/// True when a cookie host belongs to a kept site ("google.com" keeps "accounts.google.com").
pub fn cookie_kept(keep: &[String], host: &str) -> bool {
    let h = host.trim_start_matches('.').to_lowercase();
    keep.iter().any(|k| {
        let k = k.trim().trim_start_matches('.').to_lowercase();
        !k.is_empty() && (h == k || h.ends_with(&format!(".{k}")))
    })
}

impl Default for Settings {
    fn default() -> Self {
        Settings {
            delay_temp: true,
            delay_rb: false,
            hide_warnings: false,
            secure_delete: false,
            wipe_method: WipeMethod::Simple,
            shutdown_after_clean: false,
            show_time_taken: false,
            update_check: true,
            check_app_updates: true,
            monitoring: true,
            browser_monitoring: false,
            system_monitoring: false,
            checked: BTreeMap::new(),
            dark_mode: None,
            start_menu: true,
            excludes: Vec::new(),
            auto_close: false,
            backup_prompt: true,
            cookies_keep: Vec::new(),
            run_ics: true,
            includes: Vec::new(),
            users_method: 0,
            selected_users: Vec::new(),
            delete_at_reboot: true,
            warn_browsers: true,
            schedule: 0,
            schedule_day: 0,
            schedule_hour: 19,
            schedule_min: 0,
        }
    }
}

fn file() -> Option<PathBuf> {
    let base = std::env::var_os("APPDATA")?;
    Some(PathBuf::from(base).join("FlashCleaner").join("settings.ini"))
}

fn b(v: &str) -> bool {
    v.trim() == "1"
}

impl Settings {
    pub fn load() -> Settings {
        let mut s = Settings::default();
        let Some(path) = file() else { return s };
        let Ok(text) = std::fs::read_to_string(path) else { return s };
        for line in text.lines() {
            let Some((k, v)) = line.split_once('=') else { continue };
            match k.trim() {
                "DelayTemp" => s.delay_temp = b(v),
                "DelayRB" => s.delay_rb = b(v),
                "HideWarnings" => s.hide_warnings = b(v),
                "SecureDeleteType" => s.secure_delete = b(v),
                "SecureDeleteMethod" => {
                    s.wipe_method = WipeMethod::from_code(v.trim().parse().unwrap_or(0));
                }
                "ShutdownAfterClean" => s.shutdown_after_clean = b(v),
                "ShowTimeTaken" => s.show_time_taken = b(v),
                "UpdateCheck" => s.update_check = b(v),
                "CheckAppUpdates" => s.check_app_updates = b(v),
                "Monitoring" => s.monitoring = b(v),
                "BrowserMonitoring" => s.browser_monitoring = b(v),
                "SystemMonitoring" => s.system_monitoring = b(v),
                "DarkMode" => s.dark_mode = Some(b(v)),
                "StartMenuShortcut" => s.start_menu = b(v),
                "Exclude" => {
                    let p = v.trim().to_string();
                    if !p.is_empty() && !s.excludes.contains(&p) {
                        s.excludes.push(p);
                    }
                }
                "AutoClose" => s.auto_close = b(v),
                "BackupPrompt" => s.backup_prompt = b(v),
                "RunICS" => s.run_ics = b(v),
                "UsersMethod" => s.users_method = v.trim().parse::<u8>().unwrap_or(0).min(2),
                "DeleteAtReboot" => s.delete_at_reboot = b(v),
                "WarnBrowsers" => s.warn_browsers = b(v),
                "Schedule" => s.schedule = v.trim().parse::<u8>().unwrap_or(0).min(2),
                "ScheduleDay" => s.schedule_day = v.trim().parse::<u8>().unwrap_or(0).min(6),
                "ScheduleTime" => {
                    if let Some((h, m)) = v.trim().split_once(':') {
                        s.schedule_hour = h.trim().parse::<u8>().unwrap_or(19).min(23);
                        s.schedule_min = m.trim().parse::<u8>().unwrap_or(0).min(59);
                    }
                }
                "CookieToSave" => {
                    let c = v.trim().to_string();
                    if !c.is_empty() && !s.cookies_keep.contains(&c) {
                        s.cookies_keep.push(c);
                    }
                }
                "Include" => {
                    if let Some(i) = Include::decode(v) {
                        s.includes.push(i);
                    }
                }
                "SelectedUser" => {
                    let u = v.trim().to_string();
                    if !u.is_empty() && !s.selected_users.contains(&u) {
                        s.selected_users.push(u);
                    }
                }
                key if key.starts_with("Rule.") => {
                    s.checked.insert(key[5..].to_string(), b(v));
                }
                _ => {}
            }
        }
        s
    }

    pub fn save(&self) {
        let Some(path) = file() else { return };
        if let Some(dir) = path.parent() {
            let _ = std::fs::create_dir_all(dir);
        }
        let f = |x: bool| if x { "1" } else { "0" };
        let mut out = String::from("[Options]\n");
        out += &format!("DelayTemp={}\n", f(self.delay_temp));
        out += &format!("DelayRB={}\n", f(self.delay_rb));
        out += &format!("HideWarnings={}\n", f(self.hide_warnings));
        out += &format!("SecureDeleteType={}\n", f(self.secure_delete));
        out += &format!("SecureDeleteMethod={}\n", self.wipe_method.code());
        out += &format!("ShutdownAfterClean={}\n", f(self.shutdown_after_clean));
        out += &format!("ShowTimeTaken={}\n", f(self.show_time_taken));
        out += &format!("UpdateCheck={}\n", f(self.update_check));
        out += &format!("CheckAppUpdates={}\n", f(self.check_app_updates));
        out += &format!("Monitoring={}\n", f(self.monitoring));
        out += &format!("BrowserMonitoring={}\n", f(self.browser_monitoring));
        out += &format!("SystemMonitoring={}\n", f(self.system_monitoring));
        out += &format!("StartMenuShortcut={}\n", f(self.start_menu));
        for e in &self.excludes {
            out += &format!("Exclude={}\n", e);
        }
        out += &format!("AutoClose={}\n", f(self.auto_close));
        out += &format!("BackupPrompt={}\n", f(self.backup_prompt));
        out += &format!("RunICS={}\n", f(self.run_ics));
        out += &format!("UsersMethod={}\n", self.users_method);
        out += &format!("DeleteAtReboot={}\n", f(self.delete_at_reboot));
        out += &format!("WarnBrowsers={}\n", f(self.warn_browsers));
        out += &format!("Schedule={}\n", self.schedule);
        out += &format!("ScheduleDay={}\n", self.schedule_day);
        out += &format!("ScheduleTime={:02}:{:02}\n", self.schedule_hour, self.schedule_min);
        for c in &self.cookies_keep {
            out += &format!("CookieToSave={}\n", c);
        }
        for i in &self.includes {
            out += &format!("Include={}\n", i.encode());
        }
        for u in &self.selected_users {
            out += &format!("SelectedUser={}\n", u);
        }
        if let Some(d) = self.dark_mode {
            out += &format!("DarkMode={}\n", f(d));
        }
        for (k, v) in &self.checked {
            out += &format!("Rule.{}={}\n", k, f(*v));
        }
        // A new file, then swapped in, so a crash or full disk can't leave half a settings file.
        let tmp = path.with_extension("tmp");
        if std::fs::write(&tmp, out).is_ok() {
            let _ = std::fs::rename(&tmp, path);
        }
    }
}

/// True when `path` is one of the excluded folders/files or inside an excluded folder.
pub fn is_excluded(excludes: &[String], path: &str) -> bool {
    if excludes.is_empty() {
        return false;
    }
    let p = path.trim_end_matches('\\').to_lowercase();
    excludes.iter().any(|e| {
        let e = e.trim_end_matches('\\').to_lowercase();
        if e.is_empty() || is_registry_entry(&e) {
            return false;
        }
        // Folder + file mask, as the original builds folder exclusions with PathAppendW(folder, mask)
        // "C:\Folder\*.log" excludes matching files in that folder and below.
        if let Some((folder, mask)) = e.rsplit_once('\\').filter(|(_, m)| m.contains('*') || m.contains('?')) {
            let name = p.rsplit('\\').next().unwrap_or("");
            return p.starts_with(&format!("{folder}\\")) && wildcard(mask, name);
        }
        p == e || p.starts_with(&format!("{e}\\"))
    })
}

/// Registry exclusions (the original's item types 3/4 — key, or key plus value): "HKEY_…" / "HKCU\…".
pub fn is_registry_entry(e: &str) -> bool {
    let u = e.to_uppercase();
    ["HKEY_", "HKCU\\", "HKLM\\", "HKCR\\"].iter().any(|p| u.starts_with(p))
}

/// True when a registry key path (e.g. "HKEY_CURRENT_USER\Software\…") is excluded.
pub fn is_registry_excluded(excludes: &[String], key_path: &str) -> bool {
    let full = |s: &str| -> String {
        let u = s.trim_end_matches('\\').to_uppercase();
        u.replacen("HKCU\\", "HKEY_CURRENT_USER\\", 1).replacen("HKLM\\", "HKEY_LOCAL_MACHINE\\", 1).replacen("HKCR\\", "HKEY_CLASSES_ROOT\\", 1)
    };
    let k = full(key_path);
    excludes.iter().filter(|e| is_registry_entry(e)).any(|e| {
        let e = full(e);
        k == e || k.starts_with(&format!("{e}\\"))
    })
}

/// Simple `*` / `?` wildcard match (case already lowered by the caller).
pub fn wildcard(pattern: &str, text: &str) -> bool {
    let (p, t): (Vec<char>, Vec<char>) = (pattern.chars().collect(), text.chars().collect());
    let (mut pi, mut ti, mut star, mut mark) = (0usize, 0usize, None::<usize>, 0usize);
    while ti < t.len() {
        if pi < p.len() && (p[pi] == '?' || p[pi] == t[ti]) {
            pi += 1;
            ti += 1;
        } else if pi < p.len() && p[pi] == '*' {
            star = Some(pi);
            mark = ti;
            pi += 1;
        } else if let Some(s) = star {
            pi = s + 1;
            mark += 1;
            ti = mark;
        } else {
            return false;
        }
    }
    while pi < p.len() && p[pi] == '*' {
        pi += 1;
    }
    pi == p.len()
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn exclusions_follow_folder_mask_and_registry_rules() {
        let ex = vec![r"C:\Keep".to_string(), r"C:\Logs\*.log".to_string(), r"HKCU\Software\MyApp".to_string()];
        assert!(is_excluded(&ex, r"C:\Keep\a\b.txt"));
        assert!(is_excluded(&ex, r"C:\Logs\x\today.log"));
        assert!(!is_excluded(&ex, r"C:\Logs\today.txt"));
        assert!(!is_excluded(&ex, r"C:\Other\a.log"));
        assert!(is_registry_excluded(&ex, r"HKEY_CURRENT_USER\Software\MyApp\Settings"));
        assert!(!is_registry_excluded(&ex, r"HKEY_CURRENT_USER\Software\Other"));
    }
}

impl Settings {
    /// Other Windows users' profile folders to clean too (Options > Users).
    pub fn other_profiles(&self) -> Vec<PathBuf> {
        if self.users_method == 0 {
            return Vec::new();
        }
        let me = std::env::var_os("USERPROFILE").map(PathBuf::from).unwrap_or_default();
        crate::system::user_profiles()
            .into_iter()
            .filter(|(_, p)| !p.eq(&me))
            .filter(|(n, _)| self.users_method == 1 || self.selected_users.iter().any(|s| s.eq_ignore_ascii_case(n)))
            .map(|(_, p)| p)
            .collect()
    }

    pub fn excluded(&self, path: &std::path::Path) -> bool {
        is_excluded(&self.excludes, &path.to_string_lossy())
    }
}