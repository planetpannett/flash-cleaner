//! Registry Cleaner: the original's 15 issue types (registry rule resource,
//! all "Default=True"), scanned through the Windows registry API. Before fixing, the keys
//! involved are exported to a dated .reg file (the original names it cc_%d%02d%02d_%02d%02d%02d.reg;
//! here "fc_" for Flash Cleaner).
use std::path::{Path, PathBuf};
use windows_sys::Win32::System::Registry::*;

pub const CATEGORIES: [&str; 15] = [
    "Missing Shared DLLs",
    "Invalid File Extensions",
    "ActiveX and Class Issues",
    "Interface (Type Libraries)",
    "Applications",
    "Fonts",
    "Application Paths",
    "Help Files",
    "Installer",
    "Obsolete Software",
    "Run At Startup",
    "Start Menu Ordering",
    "MUI Cache",
    "Sound Events",
    "Windows Services",
];

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Root {
    Hkcr,
    Hkcu,
    Hklm,
}

impl Root {
    fn handle(self) -> HKEY {
        match self {
            Root::Hkcr => HKEY_CLASSES_ROOT,
            Root::Hkcu => HKEY_CURRENT_USER,
            Root::Hklm => HKEY_LOCAL_MACHINE,
        }
    }
    pub fn name(self) -> &'static str {
        match self {
            Root::Hkcr => "HKEY_CLASSES_ROOT",
            Root::Hkcu => "HKEY_CURRENT_USER",
            Root::Hklm => "HKEY_LOCAL_MACHINE",
        }
    }
}

#[derive(Clone, Debug)]
pub enum Fix {
    DeleteValue(String),
    DeleteKey,
}

#[derive(Clone, Debug)]
pub struct Issue {
    pub category: usize,
    pub problem: String,
    pub data: String,
    pub root: Root,
    pub key: String,
    pub fix: Fix,
    pub selected: bool,
    /// Why this one deserves a second look (not ticked by default).
    pub caution: Option<&'static str>,
    /// System-wide entry: fixing it needs administrator rights.
    pub needs_admin: bool,
    /// Windows doesn't allow changing it even as administrator (owned by TrustedInstaller…).
    pub protected: bool,
}

impl Issue {
    pub fn key_path(&self) -> String {
        format!("{}\\{}", self.root.name(), self.key)
    }

    /// The exact entry: the key, or the key plus the value name for value fixes. Options >
    /// Exclude accepts this, so one entry can be excluded without the whole key.
    pub fn entry_path(&self) -> String {
        match &self.fix {
            Fix::DeleteKey => self.key_path(),
            Fix::DeleteValue(n) => format!("{}\\{}", self.key_path(), if n.is_empty() { "(Default)" } else { n }),
        }
    }

    /// What fixing it does, in plain words.
    pub fn fix_text(&self) -> String {
        match &self.fix {
            Fix::DeleteKey => "Removes this key and everything under it".into(),
            Fix::DeleteValue(n) if n.is_empty() => "Clears the key's default value".into(),
            Fix::DeleteValue(n) => format!("Removes the value \"{n}\""),
        }
    }
}

/// Plain explanation of each category, shown with the results.
pub const CATEGORY_HELP: [&str; 15] = [
    "Programs registered shared DLL files that are no longer on the disk.",
    "File types linked to a program type that no longer exists.",
    "COM/ActiveX components whose program file is gone.",
    "Type libraries whose files are gone.",
    "\"Open with\" entries for programs that are no longer installed.",
    "Fonts listed in the registry whose font file is missing.",
    "Program shortcuts (App Paths) pointing to missing programs.",
    "Help files that no longer exist.",
    "Installer folders that no longer exist.",
    "Uninstall entries for programs whose uninstaller is gone.",
    "Startup entries for programs that no longer exist.",
    "Start menu sort order for folders that were removed.",
    "Cached names of programs that are no longer on the disk.",
    "Sound events pointing to missing sound files.",
    "Services whose program file is missing. Check these first: a service can belong to a program on a drive that isn't connected right now.",
];

// ---------------- small registry wrapper ----------------

/// Name limits of the original's registry enumerator: subkeys 500 chars, values 16383.
const MAX_SUBKEY_NAME: usize = 500;
const MAX_VALUE_NAME: usize = 16383;

fn w(s: &str) -> Vec<u16> {
    s.encode_utf16().chain(std::iter::once(0)).collect()
}

struct Key(HKEY);

impl Drop for Key {
    fn drop(&mut self) {
        unsafe {
            RegCloseKey(self.0);
        }
    }
}

fn open(root: Root, path: &str) -> Option<Key> {
    let mut h: HKEY = std::ptr::null_mut();
    let p = w(path);
    let r = unsafe { RegOpenKeyExW(root.handle(), p.as_ptr(), 0, KEY_READ, &mut h) };
    (r == 0).then_some(Key(h))
}

fn exists(root: Root, path: &str) -> bool {
    open(root, path).is_some()
}

impl Key {
    fn subkeys(&self) -> Vec<String> {
        let mut out = Vec::new();
        let mut buf = vec![0u16; MAX_SUBKEY_NAME + 1];
        for i in 0.. {
            let mut len = buf.len() as u32;
            let r = unsafe { RegEnumKeyExW(self.0, i, buf.as_mut_ptr(), &mut len, std::ptr::null(), std::ptr::null_mut(), std::ptr::null_mut(), std::ptr::null_mut()) };
            if r != 0 {
                break;
            }
            out.push(String::from_utf16_lossy(&buf[..len as usize]));
        }
        out
    }

    /// String values (REG_SZ / REG_EXPAND_SZ) as (name, data); other types give None data.
    fn values(&self) -> Vec<(String, Option<String>)> {
        let mut out = Vec::new();
        let mut name = vec![0u16; MAX_VALUE_NAME + 1];
        let mut data = vec![0u8; 4096];
        let mut i = 0;
        loop {
            let mut nlen = name.len() as u32;
            let mut dlen = data.len() as u32;
            let mut kind = 0u32;
            let r = unsafe { RegEnumValueW(self.0, i, name.as_mut_ptr(), &mut nlen, std::ptr::null(), &mut kind, data.as_mut_ptr(), &mut dlen) };
            if r == 234 {
                // ERROR_MORE_DATA: grow and retry the same index.
                data.resize(data.len() * 4, 0);
                continue;
            }
            if r != 0 {
                break;
            }
            let n = String::from_utf16_lossy(&name[..nlen as usize]);
            let d = if kind == REG_SZ || kind == REG_EXPAND_SZ { Some(utf16_bytes(&data[..dlen as usize])) } else { None };
            out.push((n, d));
            i += 1;
        }
        out
    }

    fn value(&self, name: &str) -> Option<String> {
        self.values().into_iter().find(|(n, _)| n.eq_ignore_ascii_case(name)).and_then(|(_, d)| d)
    }

    fn dword(&self, name: &str) -> Option<u32> {
        let n = w(name);
        let mut data = 0u32;
        let mut len = 4u32;
        let mut kind = 0u32;
        let r = unsafe { RegQueryValueExW(self.0, n.as_ptr(), std::ptr::null(), &mut kind, &mut data as *mut u32 as *mut u8, &mut len) };
        (r == 0 && kind == REG_DWORD).then_some(data)
    }
}

fn utf16_bytes(b: &[u8]) -> String {
    let v: Vec<u16> = b.chunks_exact(2).map(|c| u16::from_le_bytes([c[0], c[1]])).collect();
    String::from_utf16_lossy(&v).trim_end_matches('\0').to_string()
}

fn subkey_value(root: Root, path: &str, name: &str) -> Option<String> {
    open(root, path)?.value(name)
}

// ---------------- paths ----------------

fn expand(s: &str) -> String {
    use windows_sys::Win32::System::Environment::ExpandEnvironmentStringsW;
    let src = w(s);
    let mut buf = vec![0u16; 2048];
    let n = unsafe { ExpandEnvironmentStringsW(src.as_ptr(), buf.as_mut_ptr(), buf.len() as u32) };
    if n == 0 || n as usize > buf.len() {
        return s.to_string();
    }
    String::from_utf16_lossy(&buf[..(n as usize).saturating_sub(1)])
}

/// A full local path, or None when the text isn't one (relative names, URLs, missing drives).
fn normalize(p: &str) -> Option<String> {
    let mut p = expand(p.trim().trim_matches('"'));
    if let Some(rest) = p.strip_prefix(r"\??\") {
        p = rest.to_string();
    }
    let lower = p.to_lowercase();
    let windir = std::env::var("SystemRoot").unwrap_or_else(|_| r"C:\Windows".into());
    if lower.starts_with(r"\systemroot\") {
        p = format!("{}{}", windir, &p[11..]);
    } else if lower.starts_with(r"system32\") {
        p = format!("{}\\{}", windir, p);
    }
    let b = p.as_bytes();
    if b.len() < 4 || b[1] != b':' || b[2] != b'\\' || !b[0].is_ascii_alphabetic() {
        return None;
    }
    // Skip drives that aren't there right now (unplugged USB disks, etc.).
    if !Path::new(&p[..3]).exists() {
        return None;
    }
    Some(p)
}

/// The program or file at the start of a command line.
fn command_path(cmd: &str) -> Option<String> {
    let c = cmd.trim();
    if c.is_empty() {
        return None;
    }
    if let Some(rest) = c.strip_prefix('"') {
        return normalize(rest.split('"').next()?);
    }
    let lower = c.to_lowercase();
    for ext in [".exe", ".dll", ".ocx", ".cpl", ".sys", ".com", ".bat", ".cmd"] {
        if let Some(i) = lower.find(ext) {
            return normalize(&c[..i + ext.len()]);
        }
    }
    normalize(c)
}

fn missing(p: &str) -> bool {
    if Path::new(p).exists() {
        return false;
    }
    // 32-bit entries may point at System32 meaning SysWOW64.
    let lower = p.to_lowercase();
    if let Some(i) = lower.find(r"\system32\") {
        let alt = format!("{}\\SysWOW64\\{}", &p[..i], &p[i + 10..]);
        if Path::new(&alt).exists() {
            return false;
        }
    }
    // 32-bit entries often say "Program Files" for "Program Files (x86)", and the other way round.
    for (a, b) in [(r"\program files\", r"\program files (x86)\"), (r"\program files (x86)\", r"\program files\")] {
        if let Some(i) = lower.find(a) {
            let alt = format!("{}{}{}", &p[..i], b, &p[i + a.len()..]);
            if Path::new(&alt).exists() {
                return false;
            }
        }
    }
    // Type library paths may end with a resource number: "...\file.dll\3".
    if let Some((head, tail)) = p.rsplit_once('\\') {
        if !tail.is_empty() && tail.chars().all(|c| c.is_ascii_digit()) && Path::new(head).exists() {
            return false;
        }
    }
    true
}

// ---------------- scan ----------------

struct Scan<'a> {
    out: Vec<Issue>,
    on: &'a [bool],
}

impl Scan<'_> {
    fn add(&mut self, category: usize, problem: &str, data: String, root: Root, key: String, fix: Fix) {
        // Services are part of how Windows and drivers start; leave them for the person to decide.
        let caution = (category == 14).then_some("Service — check before removing");
        self.out.push(Issue { category, problem: problem.to_string(), data, root, key, fix, selected: caution.is_none(), caution, needs_admin: root != Root::Hkcu, protected: false });
    }
}

const UNINSTALL: [(Root, &str); 3] = [
    (Root::Hklm, r"SOFTWARE\Microsoft\Windows\CurrentVersion\Uninstall"),
    (Root::Hklm, r"SOFTWARE\WOW6432Node\Microsoft\Windows\CurrentVersion\Uninstall"),
    (Root::Hkcu, r"Software\Microsoft\Windows\CurrentVersion\Uninstall"),
];

const RUN: [(Root, &str); 3] = [
    (Root::Hkcu, r"Software\Microsoft\Windows\CurrentVersion\Run"),
    (Root::Hklm, r"SOFTWARE\Microsoft\Windows\CurrentVersion\Run"),
    (Root::Hklm, r"SOFTWARE\WOW6432Node\Microsoft\Windows\CurrentVersion\Run"),
];

/// Scan the ticked categories; `progress(category)` is called as each one starts.
pub fn scan(on: &[bool], mut progress: impl FnMut(usize)) -> Vec<Issue> {
    let mut s = Scan { out: Vec::new(), on };
    let windir = std::env::var("SystemRoot").unwrap_or_else(|_| r"C:\Windows".into());
    for cat in 0..CATEGORIES.len() {
        if !s.on.get(cat).copied().unwrap_or(false) {
            continue;
        }
        progress(cat);
        match cat {
            0 => {
                let k = r"SOFTWARE\Microsoft\Windows\CurrentVersion\SharedDLLs";
                if let Some(key) = open(Root::Hklm, k) {
                    for (name, _) in key.values() {
                        if let Some(p) = normalize(&name) {
                            if missing(&p) {
                                s.add(0, "Missing Shared DLL", p, Root::Hklm, k.into(), Fix::DeleteValue(name));
                            }
                        }
                    }
                }
            }
            1 => {
                let base = r"Software\Classes";
                if let Some(key) = open(Root::Hkcu, base) {
                    for ext in key.subkeys().into_iter().filter(|e| e.starts_with('.')) {
                        let path = format!("{base}\\{ext}");
                        if let Some(progid) = subkey_value(Root::Hkcu, &path, "") {
                            if !progid.is_empty() && !exists(Root::Hkcr, &progid) {
                                s.add(1, "Unused File Extension", format!("{ext} → {progid}"), Root::Hkcu, path, Fix::DeleteValue(String::new()));
                            }
                        }
                    }
                }
            }
            2 => {
                // 64-bit components, then the 32-bit ones (WOW6432Node), which HKCR doesn't show.
                for (root, base) in [(Root::Hkcr, "CLSID"), (Root::Hklm, r"SOFTWARE\Classes\WOW6432Node\CLSID")] {
                    let Some(clsid) = open(root, base) else { continue };
                    for id in clsid.subkeys() {
                        for server in ["InprocServer32", "LocalServer32"] {
                            let sp = format!("{base}\\{id}\\{server}");
                            if let Some(cmd) = subkey_value(root, &sp, "") {
                                if let Some(p) = command_path(&cmd) {
                                    if missing(&p) {
                                        s.add(2, "ActiveX/COM Issue", p, root, format!("{base}\\{id}"), Fix::DeleteKey);
                                        break;
                                    }
                                }
                            }
                        }
                    }
                }
            }
            3 => {
                // The original reads type libraries from HKLM\SOFTWARE\Classes\TypeLib\.
                let tlbase = r"SOFTWARE\Classes\TypeLib";
                if let Some(tl) = open(Root::Hklm, tlbase) {
                    for id in tl.subkeys() {
                        let Some(idk) = open(Root::Hklm, &format!("{tlbase}\\{id}")) else { continue };
                        for ver in idk.subkeys() {
                            let vp = format!("{tlbase}\\{id}\\{ver}");
                            let Some(vk) = open(Root::Hklm, &vp) else { continue };
                            let mut found_any = false;
                            let mut all_missing = true;
                            let mut first = String::new();
                            for lcid in vk.subkeys().into_iter().filter(|l| l.chars().all(|c| c.is_ascii_hexdigit())) {
                                for arch in ["win32", "win64"] {
                                    if let Some(p) = subkey_value(Root::Hklm, &format!("{vp}\\{lcid}\\{arch}"), "").and_then(|v| normalize(&v)) {
                                        found_any = true;
                                        if missing(&p) {
                                            if first.is_empty() {
                                                first = p;
                                            }
                                        } else {
                                            all_missing = false;
                                        }
                                    }
                                }
                            }
                            if found_any && all_missing {
                                s.add(3, "Invalid Type Library", first, Root::Hklm, vp, Fix::DeleteKey);
                            }
                        }
                    }
                }
            }
            4 => {
                if let Some(apps) = open(Root::Hkcr, "Applications") {
                    for app in apps.subkeys() {
                        let cp = format!("Applications\\{app}\\shell\\open\\command");
                        if let Some(p) = subkey_value(Root::Hkcr, &cp, "").and_then(|c| command_path(&c)) {
                            if missing(&p) {
                                s.add(4, "Missing Application", p, Root::Hkcr, format!("Applications\\{app}"), Fix::DeleteKey);
                            }
                        }
                    }
                }
            }
            5 => {
                let k = r"SOFTWARE\Microsoft\Windows NT\CurrentVersion\Fonts";
                for root in [Root::Hklm, Root::Hkcu] {
                    let Some(key) = open(root, k) else { continue };
                    for (name, data) in key.values() {
                        let Some(file) = data else { continue };
                        let full = if file.contains('\\') { normalize(&file) } else { Some(format!("{windir}\\Fonts\\{file}")) };
                        if let Some(p) = full {
                            if missing(&p) {
                                s.add(5, "Missing Font", format!("{name} ({p})"), root, k.into(), Fix::DeleteValue(name));
                            }
                        }
                    }
                }
            }
            6 => {
                for (root, k) in [
                    (Root::Hklm, r"SOFTWARE\Microsoft\Windows\CurrentVersion\App Paths"),
                    (Root::Hklm, r"SOFTWARE\WOW6432Node\Microsoft\Windows\CurrentVersion\App Paths"),
                    (Root::Hkcu, r"Software\Microsoft\Windows\CurrentVersion\App Paths"),
                ] {
                    let Some(key) = open(root, k) else { continue };
                    for exe in key.subkeys() {
                        let kp = format!("{k}\\{exe}");
                        if let Some(p) = subkey_value(root, &kp, "").and_then(|v| command_path(&v)) {
                            if missing(&p) {
                                s.add(6, "Invalid Application Path", p, root, kp, Fix::DeleteKey);
                            }
                        }
                    }
                }
            }
            7 => {
                for k in [r"SOFTWARE\Microsoft\Windows\Help", r"SOFTWARE\Microsoft\Windows\HTML Help"] {
                    let Some(key) = open(Root::Hklm, k) else { continue };
                    for (name, data) in key.values() {
                        let Some(dir) = data.and_then(|d| normalize(&d)) else { continue };
                        let p = format!("{}\\{}", dir.trim_end_matches('\\'), name);
                        if missing(&p) {
                            s.add(7, "Missing Help File", p, Root::Hklm, k.into(), Fix::DeleteValue(name));
                        }
                    }
                }
            }
            8 => {
                let k = r"SOFTWARE\Microsoft\Windows\CurrentVersion\Installer\Folders";
                if let Some(key) = open(Root::Hklm, k) {
                    for (name, _) in key.values() {
                        if let Some(p) = normalize(&name) {
                            if missing(&p) {
                                s.add(8, "Obsolete Installer Folder", p, Root::Hklm, k.into(), Fix::DeleteValue(name));
                            }
                        }
                    }
                }
            }
            9 => {
                for (root, k) in UNINSTALL {
                    let Some(key) = open(root, k) else { continue };
                    for id in key.subkeys() {
                        let kp = format!("{k}\\{id}");
                        let Some(sub) = open(root, &kp) else { continue };
                        let Some(cmd) = sub.value("UninstallString") else { continue };
                        if cmd.to_lowercase().contains("msiexec") {
                            continue;
                        }
                        if let Some(p) = command_path(&cmd) {
                            if missing(&p) {
                                let name = sub.value("DisplayName").unwrap_or_else(|| id.clone());
                                s.add(9, "Obsolete Software", format!("{name} ({p})"), root, kp, Fix::DeleteKey);
                            }
                        }
                    }
                }
            }
            10 => {
                for (root, k) in RUN {
                    let Some(key) = open(root, k) else { continue };
                    for (name, data) in key.values() {
                        if let Some(p) = data.and_then(|d| command_path(&d)) {
                            if missing(&p) {
                                s.add(10, "Missing Startup Program", format!("{name} ({p})"), root, k.into(), Fix::DeleteValue(name));
                            }
                        }
                    }
                }
            }
            11 => {
                // CStartUpMenuOrderRule: walk every subkey of
                // MenuOrder\Start Menu2\Programs; a subkey is an issue when its folder exists in
                // neither the user's Programs folder (CSIDL 2) nor All Users' (CSIDL 0x17).
                let base = r"Software\Microsoft\Windows\CurrentVersion\Explorer\MenuOrder\Start Menu2\Programs";
                let user = PathBuf::from(std::env::var("APPDATA").unwrap_or_default()).join(r"Microsoft\Windows\Start Menu\Programs");
                let common = PathBuf::from(std::env::var("ProgramData").unwrap_or_default()).join(r"Microsoft\Windows\Start Menu\Programs");
                menu_order(&mut s, base, "", &user, &common);
            }
            12 => {
                // CMUICacheRule: enumerates value *names* only, both the
                // current and the legacy ShellNoRoam MUI cache keys.
                for k in [r"Software\Classes\Local Settings\Software\Microsoft\Windows\Shell\MuiCache", r"Software\Microsoft\Windows\ShellNoRoam\MUICache"] {
                let Some(key) = open(Root::Hkcu, k) else { continue };
                {
                    for (name, _) in key.values() {
                        if name.starts_with('@') {
                            continue;
                        }
                        let lower = name.to_lowercase();
                        let Some(i) = lower.find(".exe") else { continue };
                        if let Some(p) = normalize(&name[..i + 4]) {
                            if missing(&p) {
                                s.add(12, "MUI Cache Entry", p, Root::Hkcu, k.into(), Fix::DeleteValue(name));
                            }
                        }
                    }
                }
                }
            }
            13 => {
                let base = r"AppEvents\Schemes\Apps";
                if let Some(apps) = open(Root::Hkcu, base) {
                    for app in apps.subkeys() {
                        let ap = format!("{base}\\{app}");
                        let Some(ak) = open(Root::Hkcu, &ap) else { continue };
                        for ev in ak.subkeys() {
                            let cp = format!("{ap}\\{ev}\\.Current");
                            if let Some(p) = subkey_value(Root::Hkcu, &cp, "").and_then(|v| normalize(&v)) {
                                if missing(&p) {
                                    s.add(13, "Missing Sound File", format!("{ev} ({p})"), Root::Hkcu, cp, Fix::DeleteValue(String::new()));
                                }
                            }
                        }
                    }
                }
            }
            _ => {
                let base = r"SYSTEM\CurrentControlSet\Services";
                if let Some(svcs) = open(Root::Hklm, base) {
                    for svc in svcs.subkeys() {
                        let sp = format!("{base}\\{svc}");
                        let Some(sk) = open(Root::Hklm, &sp) else { continue };
                        // Only programs that run as services (own / shared process), never drivers.
                        let ty = sk.dword("Type").unwrap_or(0);
                        if ty & 0x30 == 0 {
                            continue;
                        }
                        let Some(img) = sk.value("ImagePath") else { continue };
                        if img.to_lowercase().contains("svchost") {
                            continue;
                        }
                        if let Some(p) = command_path(&img) {
                            if missing(&p) {
                                s.add(14, "Missing Service Program", format!("{svc} ({p})"), Root::Hklm, sp, Fix::DeleteKey);
                            }
                        }
                    }
                }
            }
        }
    }
    let admin = crate::system::is_admin();
    for i in s.out.iter_mut() {
        // Current-user entries can always be tested; system-wide ones only when running as admin.
        if i.root == Root::Hkcu || admin {
            i.protected = !writable(i);
            if i.protected {
                i.selected = false;
            }
        }
    }
    s.out
}

/// Can this issue's fix be written? Opens the key with the rights the fix needs.
fn writable(issue: &Issue) -> bool {
    let path = w(&issue.key);
    let access = match issue.fix {
        Fix::DeleteValue(_) => KEY_SET_VALUE,
        // DELETE plus enough to walk and empty the subkeys.
        Fix::DeleteKey => 0x0001_0000 | KEY_ENUMERATE_SUB_KEYS | KEY_QUERY_VALUE | KEY_SET_VALUE,
    };
    let mut h: HKEY = std::ptr::null_mut();
    let r = unsafe { RegOpenKeyExW(issue.root.handle(), path.as_ptr(), 0, access, &mut h) };
    if r == 0 {
        drop(Key(h));
        true
    } else {
        r == 2 // already gone: nothing to protect
    }
}

/// Open Registry Editor at an issue's key (Registry Editor reopens the last key it showed).
pub fn open_in_regedit(issue: &Issue) {
    let target = format!("Computer\\{}", issue.key_path());
    let _ = crate::system::run_hidden("reg", &["add", r"HKCU\Software\Microsoft\Windows\CurrentVersion\Applets\Regedit", "/v", "LastKey", "/t", "REG_SZ", "/d", &target, "/f"]);
    let _ = std::process::Command::new("cmd").args(["/c", "start", "", "regedit.exe", "-m"]).spawn();
}

/// Start Menu Ordering, as the original does: for each subkey (recursively) build the relative
/// folder path and test it in both Programs folders; missing from both → issue; always recurse.
fn menu_order(s: &mut Scan, key: &str, rel: &str, user: &Path, common: &Path) {
    let Some(k) = open(Root::Hkcu, key) else { return };
    for name in k.subkeys() {
        let sub_rel = if rel.is_empty() { name.clone() } else { format!("{rel}\\{name}") };
        let sub_key = format!("{key}\\{name}");
        if !user.join(&sub_rel).exists() && !common.join(&sub_rel).exists() {
            s.add(11, "Start Menu Order Entry", sub_rel.clone(), Root::Hkcu, sub_key.clone(), Fix::DeleteKey);
        }
        menu_order(s, &sub_key, &sub_rel, user, common);
    }
}

// ---------------- history keys for Custom Clean ----------------

/// Number of values plus subkeys under a current-user key (0 when it doesn't exist).
pub fn hkcu_entry_count(path: &str) -> u64 {
    match open(Root::Hkcu, path) {
        Some(k) => (k.values().len() + k.subkeys().len()) as u64,
        None => 0,
    }
}

/// Empty a current-user history key (all values and subkeys; the key itself stays so Windows can
/// keep using it). Returns how many entries were removed.
pub fn hkcu_clear(path: &str) -> u64 {
    let n = hkcu_entry_count(path);
    if n == 0 {
        return 0;
    }
    let p = w(path);
    let mut h: HKEY = std::ptr::null_mut();
    if unsafe { RegOpenKeyExW(HKEY_CURRENT_USER, p.as_ptr(), 0, KEY_ALL_ACCESS, &mut h) } != 0 {
        return 0;
    }
    let k = Key(h);
    let r = unsafe { RegDeleteTreeW(k.0, std::ptr::null()) };
    if r == 0 {
        n
    } else {
        0
    }
}

// ---------------- backup and fix ----------------

pub fn documents_dir() -> PathBuf {
    if let Some(p) = subkey_value(Root::Hkcu, r"Software\Microsoft\Windows\CurrentVersion\Explorer\Shell Folders", "Personal") {
        return PathBuf::from(p);
    }
    PathBuf::from(std::env::var("USERPROFILE").unwrap_or_default()).join("Documents")
}

pub fn backup_dir() -> PathBuf {
    documents_dir().join("Flash Cleaner Backups")
}

fn stamp() -> String {
    use windows_sys::Win32::System::SystemInformation::GetLocalTime;
    let mut t = unsafe { std::mem::zeroed() };
    unsafe { GetLocalTime(&mut t) };
    format!("fc_{}{:02}{:02}_{:02}{:02}{:02}.reg", t.wYear, t.wMonth, t.wDay, t.wHour, t.wMinute, t.wSecond)
}

/// Export every key the fixes touch into one .reg file. Returns its path, or why the backup
/// isn't complete (then nothing may be changed).
pub fn backup(issues: &[&Issue]) -> Result<PathBuf, String> {
    let dir = backup_dir();
    std::fs::create_dir_all(&dir).map_err(|e| format!("couldn't make the folder {} ({e})", dir.display()))?;
    let target = dir.join(stamp());
    let tmp = crate::system::work_dir("").map_err(|e| format!("couldn't make a work folder ({e})"))?.join("export.reg");
    // A key that has gone since the scan has nothing to back up.
    let mut keys: Vec<String> = issues.iter().filter(|i| still_there(i)).map(|i| i.key_path()).collect();
    keys.sort();
    keys.dedup();
    let mut combined = String::from("Windows Registry Editor Version 5.00\r\n");
    for k in keys {
        let _ = std::fs::remove_file(&tmp);
        if !crate::system::run_hidden_ok("reg", &["export", &k, &tmp.to_string_lossy(), "/y"]) {
            return Err(format!("Windows couldn't export {k}"));
        }
        let bytes = std::fs::read(&tmp).map_err(|e| format!("couldn't read the export of {k} ({e})"))?;
        let text = if bytes.starts_with(&[0xFF, 0xFE]) { utf16_bytes(&bytes[2..]) } else { String::from_utf8_lossy(&bytes).to_string() };
        for line in text.lines().skip(1) {
            combined.push_str(line);
            combined.push_str("\r\n");
        }
    }
    let _ = std::fs::remove_file(&tmp);
    let mut out: Vec<u8> = vec![0xFF, 0xFE];
    for u in combined.encode_utf16() {
        out.extend_from_slice(&u.to_le_bytes());
    }
    use std::io::Write;
    let save = || -> std::io::Result<()> {
        let mut f = std::fs::File::create(&target)?;
        f.write_all(&out)?;
        f.sync_all()
    };
    save().map_err(|e| format!("couldn't save {} ({e})", target.display()))?;
    Ok(target)
}

/// False only when Windows says the key doesn't exist.
fn still_there(i: &Issue) -> bool {
    let p = w(&i.key);
    let mut h: HKEY = std::ptr::null_mut();
    let r = unsafe { RegOpenKeyExW(i.root.handle(), p.as_ptr(), 0, KEY_READ, &mut h) };
    if r == 0 {
        drop(Key(h));
    }
    r != 2
}

/// Apply one fix; Err(Windows error code) when it couldn't be done.
fn apply(issue: &Issue) -> Result<(), u32> {
    let path = w(&issue.key);
    match &issue.fix {
        Fix::DeleteKey => {
            let r = unsafe { RegDeleteTreeW(issue.root.handle(), path.as_ptr()) };
            if r != 0 && r != 2 {
                return Err(r);
            }
            // RegDeleteTree empties the key; make sure the key itself is gone too.
            if open(issue.root, &issue.key).is_none() {
                return Ok(());
            }
            let r2 = unsafe { RegDeleteKeyW(issue.root.handle(), path.as_ptr()) };
            if r2 == 0 || r2 == 2 {
                Ok(())
            } else {
                Err(r2)
            }
        }
        Fix::DeleteValue(name) => {
            let mut h: HKEY = std::ptr::null_mut();
            let r = unsafe { RegOpenKeyExW(issue.root.handle(), path.as_ptr(), 0, KEY_SET_VALUE, &mut h) };
            if r == 2 {
                return Ok(()); // the key is already gone
            }
            if r != 0 {
                return Err(r);
            }
            let k = Key(h);
            let n = w(name);
            let r = unsafe { RegDeleteValueW(k.0, n.as_ptr()) };
            if r == 0 || r == 2 {
                Ok(())
            } else {
                Err(r)
            }
        }
    }
}

/// Plain words for registry error codes.
fn reason(code: u32, issue: &Issue) -> String {
    match code {
        5 if issue.needs_admin && !crate::system::is_admin() => "Needs administrator rights — restart Flash Cleaner as administrator and fix again.".into(),
        5 => "Windows protects this entry (it belongs to Windows itself), so it can't be removed.".into(),
        32 | 33 => "In use by a running program — close it and try again.".into(),
        c => format!("Windows refused (error {c})."),
    }
}

pub struct FixReport {
    pub fixed: usize,
    pub failed: usize,
    pub backup: Option<PathBuf>,
    /// Why nothing was changed: the backup that was asked for couldn't be made.
    pub stopped: Option<String>,
    /// The issues that couldn't be fixed, with the reason.
    pub failures: Vec<(Issue, String)>,
}

pub fn fix(issues: &[Issue], make_backup: bool) -> FixReport {
    let chosen: Vec<&Issue> = issues.iter().filter(|i| i.selected).collect();
    let backup = if make_backup {
        match backup(&chosen) {
            Ok(p) => Some(p),
            Err(why) => return FixReport { fixed: 0, failed: 0, backup: None, stopped: Some(why), failures: vec![] },
        }
    } else {
        None
    };
    let mut fixed = 0;
    let mut failures = Vec::new();
    for i in chosen {
        match apply(i) {
            Ok(()) => fixed += 1,
            Err(code) => {
                let mut left = i.clone();
                left.selected = false;
                let why = reason(code, i);
                failures.push((left, why));
            }
        }
    }
    FixReport { fixed, failed: failures.len(), backup, stopped: None, failures }
}
