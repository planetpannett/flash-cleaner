//! Cleaning rules (names and ids from the original's Rule script, folders from
//! Windows' standard locations), plus analyse and clean.
use crate::settings::Settings;
use std::path::{Path, PathBuf};
use std::time::{Duration, SystemTime};

/// Rule type from the original: Privacy 1, Junk 2.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Kind {
    Privacy,
    Junk,
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Tab {
    Windows,
    Applications,
}

#[derive(Clone, Debug)]
pub enum Filter {
    All,
    Ext(&'static [&'static str]),
    Names(&'static [&'static str]),
    Prefix(&'static str),
    /// A wildcard file mask typed by the person (Options > Include), e.g. "*.log".
    Mask(String),
}

/// Options > Include as a Custom Clean item ("Custom Files and Folders", Windows tab, Advanced).
pub const CUSTOM_KEY: &str = "adv.custom";

pub fn custom_rule(includes: &[crate::settings::Include]) -> Option<Rule> {
    if includes.is_empty() {
        return None;
    }
    let specs = includes
        .iter()
        .map(|i| {
            let p = PathBuf::from(&i.path);
            if p.is_file() {
                let name = p.file_name().map(|n| n.to_string_lossy().to_string()).unwrap_or_default();
                spec(p.parent().map(Path::to_path_buf).unwrap_or_default(), Filter::Mask(name), false)
            } else {
                spec(p, Filter::Mask(i.mask.clone()), i.subfolders)
            }
        })
        .collect();
    Some(Rule {
        key: CUSTOM_KEY.into(),
        id: 0,
        group: "Advanced".into(),
        tab: Tab::Windows,
        name: "Custom Files and Folders",
        kind: Kind::Junk,
        default_on: true,
        action: Action::Files(specs),
        temp_rule: false,
    })
}

#[derive(Clone, Debug)]
pub struct Spec {
    pub dir: PathBuf,
    pub filter: Filter,
    pub recursive: bool,
}

#[derive(Clone, Debug)]
pub enum Action {
    Files(Vec<Spec>),
    RecycleBin,
    Clipboard,
    FlushDns,
    /// Empty these current-user registry history keys (values and subkeys).
    Registry(Vec<&'static str>),
    /// Clear Windows' clipboard history (Win+V).
    ClipboardHistory,
    /// Firefox browsing history inside these places.sqlite databases, removed with SQL so
    /// bookmarks stay (BleachBit's mozilla.url.history).
    FirefoxHistory(Vec<PathBuf>),
}

#[derive(Clone, Debug)]
pub struct Rule {
    pub key: String,
    pub id: u32,
    pub group: String,
    pub tab: Tab,
    pub name: &'static str,
    pub kind: Kind,
    pub default_on: bool,
    pub action: Action,
    /// Obeys "only delete files in Windows Temp folders older than 24 hours".
    pub temp_rule: bool,
}

/// 24 hours (the original's "older than 24 hours" options; one day = 864000000000 x 100ns).
pub const AGE_LIMIT: Duration = Duration::from_secs(864_000_000_000 / 10_000_000);

fn env(name: &str) -> PathBuf {
    std::env::var_os(name).map(PathBuf::from).unwrap_or_default()
}

fn spec(dir: PathBuf, filter: Filter, recursive: bool) -> Spec {
    Spec { dir, filter, recursive }
}

fn chromium_profiles(user_data: &Path) -> Vec<PathBuf> {
    let mut out = Vec::new();
    if let Ok(rd) = std::fs::read_dir(user_data) {
        for e in rd.flatten() {
            let n = e.file_name().to_string_lossy().to_string();
            if e.path().is_dir() && (n == "Default" || n.starts_with("Profile ")) {
                out.push(e.path());
            }
        }
    }
    out
}

fn sub_dirs(dir: &Path) -> Vec<PathBuf> {
    std::fs::read_dir(dir)
        .map(|rd| rd.flatten().map(|e| e.path()).filter(|p| p.is_dir()).collect())
        .unwrap_or_default()
}

#[allow(clippy::too_many_arguments)]
fn push(
    rules: &mut Vec<Rule>,
    key: &str,
    id: u32,
    group: &str,
    tab: Tab,
    name: &'static str,
    kind: Kind,
    on: bool,
    action: Action,
) {
    rules.push(Rule {
        key: key.to_string(),
        id,
        group: group.to_string(),
        tab,
        name,
        kind,
        default_on: on,
        action,
        temp_rule: false,
    });
}

fn chromium(rules: &mut Vec<Rule>, prefix: &str, group: &str, tab: Tab, user_data: PathBuf) {
    if !user_data.exists() {
        return;
    }
    let profiles = chromium_profiles(&user_data);
    let per = |f: &dyn Fn(&Path) -> Vec<Spec>| -> Vec<Spec> { profiles.iter().flat_map(|p| f(p)).collect() };
    // Caches, including the GPU/WebGPU shader caches and the browser-wide caches BleachBit
    // cleans (chromium.xml / google_chrome.xml / microsoft_edge.xml "cache" option).
    let mut cache = per(&|p| {
        let mut v: Vec<Spec> = ["Cache", "Code Cache", "GPUCache", "Media Cache", "DawnCache", "DawnGraphiteCache", "DawnWebGPUCache"]
            .iter()
            .map(|d| spec(p.join(d), Filter::All, true))
            .collect();
        v.push(spec(p.join("Service Worker").join("CacheStorage"), Filter::All, true));
        v
    });
    for d in ["ShaderCache", "GrShaderCache", "GraphiteDawnCache", "GPUPersistentCache", "component_crx_cache", "extensions_crx_cache"] {
        cache.push(spec(user_data.join(d), Filter::All, true));
    }
    // History: BleachBit's list of the history-related databases next to "History".
    let history = per(&|p| {
        let mut v = vec![
            spec(
                p.to_path_buf(),
                Filter::Names(&[
                    "History", "History-journal", "Visited Links", "Top Sites", "Top Sites-journal", "Shortcuts", "Shortcuts-journal",
                    "Archived History", "Archived History-journal", "History Provider Cache", "DownloadMetadata",
                    "Network Action Predictor", "Network Action Predictor-journal", "Reporting and NEL", "Reporting and NEL-journal",
                    "MediaDeviceSalts", "MediaDeviceSalts-journal", "DIPS", "DIPS-journal",
                ]),
                false,
            ),
            spec(p.to_path_buf(), Filter::Prefix("History Index "), false),
        ];
        // Taskbar jump list icons of visited sites.
        for d in ["JumpListIcons", "JumpListIconsMostVisited", "JumpListIconsOld", "JumpListIconsRecentClosed"] {
            v.push(spec(p.join(d), Filter::All, true));
        }
        v
    });
    let cookies = per(&|p| {
        vec![
            spec(p.join("Network"), Filter::Names(&["Cookies", "Cookies-journal"]), false),
            spec(p.to_path_buf(), Filter::Names(&["Cookies", "Cookies-journal", "Extension Cookies", "Extension Cookies-journal"]), false),
        ]
    });
    let session = per(&|p| {
        vec![
            spec(p.join("Sessions"), Filter::All, false),
            spec(p.to_path_buf(), Filter::Names(&["Current Session", "Current Tabs", "Last Session", "Last Tabs"]), false),
        ]
    });
    let forms = per(&|p| vec![spec(p.to_path_buf(), Filter::Names(&["Web Data", "Web Data-journal"]), false)]);
    let passwords = per(&|p| vec![spec(p.to_path_buf(), Filter::Names(&["Login Data", "Login Data-journal", "Login Data For Account", "Login Data For Account-journal"]), false)]);
    let crashes = vec![spec(user_data.join("Crashpad").join("reports"), Filter::All, true), spec(user_data.join("Crash Reports"), Filter::All, true)];
    let k = |s: &str| format!("{prefix}.{s}");
    push(rules, &k("cache"), 3161, group, tab, "Internet Cache", Kind::Privacy, true, Action::Files(cache));
    push(rules, &k("history"), 3162, group, tab, "Internet History", Kind::Privacy, true, Action::Files(history));
    push(rules, &k("cookies"), 3102, group, tab, "Cookies", Kind::Privacy, false, Action::Files(cookies));
    push(rules, &k("session"), 3167, group, tab, "Session", Kind::Privacy, false, Action::Files(session));
    push(rules, &k("forms"), 3164, group, tab, "Saved Form Information", Kind::Privacy, false, Action::Files(forms));
    push(rules, &k("passwords"), 3109, group, tab, "Saved Passwords", Kind::Privacy, false, Action::Files(passwords));
    push(rules, &k("crashes"), 0, group, tab, "Crash Reports", Kind::Junk, true, Action::Files(crashes));
}

pub fn catalogue() -> Vec<Rule> {
    let local = env("LOCALAPPDATA");
    let roaming = env("APPDATA");
    let windir = env("WINDIR");
    let progdata = env("PROGRAMDATA");
    let temp = env("TEMP");
    let mut r = Vec::new();

    // ---- Windows tab ----
    chromium(&mut r, "edge", "Microsoft Edge", Tab::Windows, local.join("Microsoft").join("Edge").join("User Data"));

    let inet = local.join("Microsoft").join("Windows").join("INetCache");
    let group = "Internet Explorer";
    push(&mut r, "ie.cache", 3101, group, Tab::Windows, "Temporary Internet Files", Kind::Privacy, true, Action::Files(vec![spec(inet.clone(), Filter::All, true)]));
    push(&mut r, "ie.history", 3103, group, Tab::Windows, "History", Kind::Privacy, true, Action::Files(vec![spec(local.join("Microsoft").join("Windows").join("History"), Filter::All, true)]));
    push(&mut r, "ie.cookies", 3102, group, Tab::Windows, "Cookies", Kind::Privacy, false, Action::Files(vec![spec(local.join("Microsoft").join("Windows").join("INetCookies"), Filter::All, true)]));

    let recent = roaming.join("Microsoft").join("Windows").join("Recent");
    let group = "Windows Explorer";
    push(&mut r, "exp.recent", 3121, group, Tab::Windows, "Recent Documents", Kind::Privacy, false, Action::Files(vec![spec(recent.clone(), Filter::Ext(&["lnk"]), false)]));
    push(&mut r, "exp.jumplists", 3124, group, Tab::Windows, "Taskbar Jump Lists", Kind::Privacy, false, Action::Files(vec![spec(recent.join("AutomaticDestinations"), Filter::All, false), spec(recent.join("CustomDestinations"), Filter::All, false)]));
    push(&mut r, "exp.thumbs", 3131, group, Tab::Windows, "Thumbnail Cache", Kind::Junk, true, Action::Files(vec![spec(local.join("Microsoft").join("Windows").join("Explorer"), Filter::Prefix("thumbcache_"), false)]));
    // Machine history kept in the registry (ids from the original's rule list: 3122 Run in Start
    // Menu, 3123 Search Autocomplete, 3124 Other Explorer MRUs, 3127 Window Size/Location Cache).
    push(&mut r, "exp.runmru", 3122, group, Tab::Windows, "Run (in Start Menu)", Kind::Privacy, true, Action::Registry(vec![r"Software\Microsoft\Windows\CurrentVersion\Explorer\RunMRU"]));
    push(&mut r, "exp.typed", 3123, group, Tab::Windows, "Typed Paths & Search History", Kind::Privacy, false, Action::Registry(vec![r"Software\Microsoft\Windows\CurrentVersion\Explorer\TypedPaths", r"Software\Microsoft\Windows\CurrentVersion\Explorer\WordWheelQuery", r"Software\Microsoft\Search Assistant\ACMru"]));
    // BleachBit windows_explorer.xml "mru": every open/save dialog, search and mapping history.
    push(
        &mut r,
        "exp.mru",
        3124,
        group,
        Tab::Windows,
        "Other Explorer MRUs",
        Kind::Privacy,
        false,
        Action::Registry(vec![
            r"Software\Microsoft\Windows\CurrentVersion\Explorer\ComDlg32\OpenSavePidlMRU",
            r"Software\Microsoft\Windows\CurrentVersion\Explorer\ComDlg32\LastVisitedPidlMRU",
            r"Software\Microsoft\Windows\CurrentVersion\Explorer\ComDlg32\OpenSaveMRU",
            r"Software\Microsoft\Windows\CurrentVersion\Explorer\ComDlg32\LastVisitedMRU",
            r"Software\Microsoft\Windows\CurrentVersion\Explorer\RecentDocs",
            r"Software\Microsoft\Windows\CurrentVersion\Explorer\Doc Find Spec MRU",
            r"Software\Microsoft\Windows\CurrentVersion\Explorer\FindComputerMRU",
            r"Software\Microsoft\Windows\CurrentVersion\Explorer\Map Network Drive MRU",
            r"Software\Microsoft\Windows\CurrentVersion\Explorer\PrnPortsMRU",
        ]),
    );
    // Shell bags in every place Windows keeps them (BleachBit "shellbags").
    push(
        &mut r,
        "exp.bags",
        3127,
        group,
        Tab::Windows,
        "Window Size/Location Cache",
        Kind::Junk,
        false,
        Action::Registry(vec![
            r"Software\Classes\Local Settings\Software\Microsoft\Windows\Shell\Bags",
            r"Software\Classes\Local Settings\Software\Microsoft\Windows\Shell\BagMRU",
            r"Software\Classes\Wow6432Node\Local Settings\Software\Microsoft\Windows\Shell\Bags",
            r"Software\Classes\Wow6432Node\Local Settings\Software\Microsoft\Windows\Shell\BagMRU",
            r"Software\Microsoft\Windows\Shell\Bags",
            r"Software\Microsoft\Windows\Shell\BagMRU",
            r"Software\Microsoft\Windows\ShellNoRoam\Bags",
            r"Software\Microsoft\Windows\ShellNoRoam\BagMRU",
        ]),
    );
    // Which programs were run and how often (Start menu "most used" is rebuilt over time).
    push(
        &mut r,
        "exp.userassist",
        0,
        group,
        Tab::Windows,
        "Program Usage History",
        Kind::Privacy,
        false,
        Action::Registry(vec![
            r"Software\Microsoft\Windows\CurrentVersion\Explorer\UserAssist\{CEBFF5CD-ACE2-4F4F-9178-9926F41749EA}\Count",
            r"Software\Microsoft\Windows\CurrentVersion\Explorer\UserAssist\{F4E57C4B-2036-45F0-A9AB-443BCFE33D9F}\Count",
            r"Software\Microsoft\Windows\CurrentVersion\Explorer\UserAssist\{5E6AB780-7743-11CF-A12B-00AA004AE837}\Count",
            r"Software\Microsoft\Windows\CurrentVersion\Explorer\UserAssist\{75048700-EF1F-11D0-9888-006097DEACF9}\Count",
        ]),
    );
    // Names of programs that have been run, cached by the shell (BleachBit "MUICache").
    push(&mut r, "exp.muicache", 0, group, Tab::Windows, "MUI Cache", Kind::Privacy, false, Action::Registry(vec![r"Software\Classes\Local Settings\Software\Microsoft\Windows\Shell\MuiCache", r"Software\Microsoft\Windows\ShellNoRoam\MUICache"]));
    push(&mut r, "exp.iconcache", 0, group, Tab::Windows, "Icon Cache", Kind::Junk, false, Action::Files(vec![spec(local.join("Microsoft").join("Windows").join("Explorer"), Filter::Prefix("iconcache_"), false)]));

    let group = "System";
    push(&mut r, "sys.recycle", 3141, group, Tab::Windows, "Empty Recycle Bin", Kind::Junk, true, Action::RecycleBin);
    let mut t = Rule {
        key: "sys.temp".into(),
        id: 3142,
        group: group.into(),
        tab: Tab::Windows,
        name: "Temporary Files",
        kind: Kind::Junk,
        default_on: true,
        action: Action::Files(vec![spec(temp.clone(), Filter::All, true), spec(windir.join("Temp"), Filter::All, true)]),
        temp_rule: true,
    };
    if temp == windir.join("Temp") {
        t.action = Action::Files(vec![spec(temp, Filter::All, true)]);
    }
    r.push(t);
    push(&mut r, "sys.clipboard", 3148, group, Tab::Windows, "Clipboard", Kind::Privacy, true, Action::Clipboard);
    push(&mut r, "sys.dumps", 3143, group, Tab::Windows, "Memory Dumps", Kind::Junk, true, Action::Files(vec![spec(windir.clone(), Filter::Names(&["MEMORY.DMP"]), false), spec(windir.join("Minidump"), Filter::All, false), spec(local.join("CrashDumps"), Filter::All, false)]));
    push(&mut r, "sys.chkdsk", 3144, group, Tab::Windows, "Chkdsk File Fragments", Kind::Junk, true, Action::Files(found_dirs()));
    push(&mut r, "sys.logs", 3145, group, Tab::Windows, "Windows Log Files", Kind::Junk, true, Action::Files(windows_logs(&windir)));
    push(&mut r, "sys.wer", 3149, group, Tab::Windows, "Windows Error Reporting", Kind::Junk, true, Action::Files(vec![spec(progdata.join("Microsoft").join("Windows").join("WER").join("ReportArchive"), Filter::All, true), spec(progdata.join("Microsoft").join("Windows").join("WER").join("ReportQueue"), Filter::All, true), spec(local.join("Microsoft").join("Windows").join("WER"), Filter::All, true)]));
    push(&mut r, "sys.dns", 0, group, Tab::Windows, "DNS Cache", Kind::Privacy, true, Action::FlushDns);
    push(&mut r, "sys.prefetch", 3147, group, Tab::Windows, "Old Prefetch Data", Kind::Junk, false, Action::Files(vec![spec(windir.join("Prefetch"), Filter::Ext(&["pf"]), false)]));
    push(&mut r, "sys.cliphist", 3148, group, Tab::Windows, "Clipboard History (Win+V)", Kind::Privacy, false, Action::ClipboardHistory);
    push(&mut r, "sys.pshistory", 0, group, Tab::Windows, "PowerShell Command History", Kind::Privacy, false, Action::Files(vec![spec(roaming.join(r"Microsoft\Windows\PowerShell\PSReadLine"), Filter::Ext(&["txt"]), false)]));
    push(&mut r, "sys.wucache", 0, group, Tab::Windows, "Windows Update Cache", Kind::Junk, false, Action::Files(vec![spec(windir.join(r"SoftwareDistribution\Download"), Filter::All, true)]));
    push(&mut r, "sys.dooptim", 0, group, Tab::Windows, "Delivery Optimization Files", Kind::Junk, false, Action::Files(vec![spec(windir.join(r"ServiceProfiles\NetworkService\AppData\Local\Microsoft\Windows\DeliveryOptimization\Cache"), Filter::All, true)]));
    push(&mut r, "sys.dxcache", 0, group, Tab::Windows, "Downloaded Program Files", Kind::Junk, false, Action::Files(vec![spec(windir.join("Downloaded Program Files"), Filter::All, false)]));

    // ---- Applications tab ----
    chromium(&mut r, "chrome", "Google Chrome", Tab::Applications, local.join("Google").join("Chrome").join("User Data"));
    chromium(&mut r, "brave", "Brave", Tab::Applications, local.join("BraveSoftware").join("Brave-Browser").join("User Data"));
    chromium(&mut r, "vivaldi", "Vivaldi", Tab::Applications, local.join("Vivaldi").join("User Data"));
    let opera = roaming.join("Opera Software").join("Opera Stable");
    if opera.exists() {
        let g = "Opera";
        push(&mut r, "opera.cache", 3161, g, Tab::Applications, "Internet Cache", Kind::Privacy, true, Action::Files(vec![spec(local.join("Opera Software").join("Opera Stable").join("Cache"), Filter::All, true)]));
        push(&mut r, "opera.history", 3162, g, Tab::Applications, "Internet History", Kind::Privacy, true, Action::Files(vec![spec(opera.clone(), Filter::Names(&["History", "History-journal", "Visited Links"]), false)]));
        push(&mut r, "opera.cookies", 3102, g, Tab::Applications, "Cookies", Kind::Privacy, false, Action::Files(vec![spec(opera.join("Network"), Filter::Names(&["Cookies", "Cookies-journal"]), false)]));
    }
    let ff_roam = roaming.join("Mozilla").join("Firefox").join("Profiles");
    let ff_local = local.join("Mozilla").join("Firefox").join("Profiles");
    if ff_roam.exists() {
        let g = "Firefox";
        let cache: Vec<Spec> = sub_dirs(&ff_local)
            .into_iter()
            .flat_map(|p| vec![spec(p.join("cache2"), Filter::All, true), spec(p.join("startupCache"), Filter::All, true), spec(p.join("jumpListCache"), Filter::All, true), spec(p.join("OfflineCache"), Filter::All, true)])
            .collect();
        let cookies: Vec<Spec> = sub_dirs(&ff_roam).into_iter().map(|p| spec(p, Filter::Names(&["cookies.sqlite", "cookies.sqlite-wal", "cookies.sqlite-shm"]), false)).collect();
        let session: Vec<Spec> = sub_dirs(&ff_roam).into_iter().flat_map(|p| vec![spec(p.clone(), Filter::Names(&["sessionstore.jsonlz4", "sessionCheckpoints.json"]), false), spec(p.join("sessionstore-backups"), Filter::All, false)]).collect();
        let forms: Vec<Spec> = sub_dirs(&ff_roam).into_iter().map(|p| spec(p, Filter::Names(&["formhistory.sqlite"]), false)).collect();
        let places: Vec<PathBuf> = sub_dirs(&ff_roam).into_iter().map(|p| p.join("places.sqlite")).filter(|p| p.exists()).collect();
        let passwords: Vec<Spec> = sub_dirs(&ff_roam).into_iter().map(|p| spec(p, Filter::Names(&["logins.json", "logins-backup.json", "signons.sqlite"]), false)).collect();
        let mut crashes: Vec<Spec> = sub_dirs(&ff_roam).into_iter().map(|p| spec(p.join("minidumps"), Filter::Ext(&["dmp", "extra"]), false)).collect();
        crashes.push(spec(roaming.join(r"Mozilla\Firefox\Crash Reports\pending"), Filter::All, false));
        crashes.push(spec(roaming.join(r"Mozilla\Firefox\Crash Reports\submitted"), Filter::All, false));
        push(&mut r, "ff.cache", 3161, g, Tab::Applications, "Internet Cache", Kind::Privacy, true, Action::Files(cache));
        if !places.is_empty() {
            push(&mut r, "ff.history", 3162, g, Tab::Applications, "Internet History", Kind::Privacy, true, Action::FirefoxHistory(places));
        }
        push(&mut r, "ff.cookies", 3102, g, Tab::Applications, "Cookies", Kind::Privacy, false, Action::Files(cookies));
        push(&mut r, "ff.session", 3167, g, Tab::Applications, "Session", Kind::Privacy, false, Action::Files(session));
        push(&mut r, "ff.forms", 3164, g, Tab::Applications, "Saved Form Information", Kind::Privacy, false, Action::Files(forms));
        push(&mut r, "ff.passwords", 3109, g, Tab::Applications, "Saved Passwords", Kind::Privacy, false, Action::Files(passwords));
        push(&mut r, "ff.crashes", 0, g, Tab::Applications, "Crash Reports", Kind::Junk, true, Action::Files(crashes));
    }
    let g = "Applications";
    let discord = roaming.join("discord");
    if discord.exists() {
        push(&mut r, "app.discord", 3021, g, Tab::Applications, "Discord cache", Kind::Junk, true, Action::Files(vec![spec(discord.join("Cache"), Filter::All, true), spec(discord.join("Code Cache"), Filter::All, true), spec(discord.join("GPUCache"), Filter::All, true)]));
    }
    let spotify = local.join("Spotify").join("Data");
    if spotify.exists() {
        push(&mut r, "app.spotify", 3036, g, Tab::Applications, "Spotify cache", Kind::Junk, true, Action::Files(vec![spec(spotify, Filter::All, true)]));
    }
    more_apps(&mut r, &local, &roaming, &progdata);
    let dx = local.join("D3DSCache");
    push(&mut r, "app.d3d", 3024, "Utilities", Tab::Applications, "DirectX Shader Cache", Kind::Junk, true, Action::Files(vec![spec(dx, Filter::All, true)]));
    push(&mut r, "app.officecache", 3024, "Utilities", Tab::Applications, "Office Document Cache", Kind::Junk, false, Action::Files(vec![spec(local.join("Microsoft").join("Office").join("16.0").join("OfficeFileCache"), Filter::All, true)]));
    r
}

/// Recommended caches and logs of popular apps — only listed when the app is installed.
fn more_apps(r: &mut Vec<Rule>, local: &Path, roaming: &Path, progdata: &Path) {
    let tab = Tab::Applications;
    let any = |dirs: &[PathBuf]| dirs.iter().any(|d| d.exists());
    let all = |dirs: Vec<PathBuf>| -> Action { Action::Files(dirs.into_iter().map(|d| spec(d, Filter::All, true)).collect()) };
    let locallow = local.parent().map(|p| p.join("LocalLow")).unwrap_or_default();

    // Microsoft Teams (classic and new).
    let classic = roaming.join(r"Microsoft\Teams");
    let mut teams: Vec<PathBuf> = ["Cache", "Code Cache", "GPUCache", "tmp"].iter().map(|s| classic.join(s)).collect();
    let ebwv = local.join(r"Packages\MSTeams_8wekyb3d8bbwe\LocalCache\Microsoft\MSTeams\EBWebView");
    for prof in sub_dirs(&ebwv) {
        teams.extend(["Cache", "Code Cache", "GPUCache"].iter().map(|s| prof.join(s)));
    }
    if any(&teams) {
        push(r, "app.teams", 0, "Microsoft Teams", tab, "Cache", Kind::Junk, true, all(teams));
    }
    // Visual Studio Code.
    let code = roaming.join("Code");
    // BleachBit vscode.xml "cache", "logs" and "crash_reports".
    let vsc: Vec<PathBuf> = ["Cache", "CachedData", "Code Cache", "GPUCache", "logs", "CachedExtensionVSIXs", "CachedProfilesData", "CachedConfigurations", "blob_storage", "DawnGraphiteCache", "DawnWebGPUCache", r"Crashpad\reports"]
        .iter()
        .map(|s| code.join(s))
        .collect();
    if code.exists() {
        push(r, "app.vscode", 0, "Visual Studio Code", tab, "Cache and Logs", Kind::Junk, true, all(vsc));
    }
    // Slack.
    let slack = roaming.join("Slack");
    if slack.exists() {
        push(r, "app.slack", 0, "Slack", tab, "Cache and Logs", Kind::Junk, true, all(["Cache", "Code Cache", "GPUCache", "logs"].iter().map(|s| slack.join(s)).collect()));
    }
    // Zoom.
    let zoom = roaming.join(r"Zoom\logs");
    if zoom.exists() {
        push(r, "app.zoom", 0, "Zoom", tab, "Logs", Kind::Junk, true, all(vec![zoom]));
    }
    // Steam.
    let pf86 = PathBuf::from(std::env::var_os("ProgramFiles(x86)").unwrap_or_default());
    let steam = pf86.join("Steam");
    if steam.exists() {
        push(r, "app.steam", 0, "Steam", tab, "Web Cache, Logs and Crash Dumps", Kind::Junk, true, all(vec![steam.join(r"appcache\httpcache"), steam.join("logs"), steam.join("dumps")]));
    }
    // Epic Games Launcher.
    let epic = local.join(r"EpicGamesLauncher\Saved");
    if epic.exists() {
        let mut dirs: Vec<PathBuf> = sub_dirs(&epic).into_iter().filter(|d| d.file_name().map(|n| n.to_string_lossy().to_lowercase().starts_with("webcache")).unwrap_or(false)).collect();
        dirs.push(epic.join("Logs"));
        push(r, "app.epic", 0, "Epic Games Launcher", tab, "Web Cache and Logs", Kind::Junk, true, all(dirs));
    }
    // Battle.net.
    let bnet = local.join("Battle.net");
    if bnet.exists() {
        push(r, "app.bnet", 0, "Battle.net", tab, "Cache", Kind::Junk, true, all(vec![bnet.join("Cache"), bnet.join("BrowserCaches")]));
    }
    // Graphics driver shader caches (rebuilt automatically by the driver).
    let shaders = vec![
        local.join(r"NVIDIA\DXCache"),
        local.join(r"NVIDIA\GLCache"),
        locallow.join(r"NVIDIA\PerDriverVersion\DXCache"),
        local.join(r"AMD\DxCache"),
        local.join(r"AMD\DxcCache"),
        local.join(r"AMD\VkCache"),
        local.join(r"AMD\GLCache"),
    ];
    if any(&shaders) {
        push(r, "app.shaders", 3024, "Utilities", tab, "GPU Shader Cache", Kind::Junk, false, all(shaders));
    }
    // Java.
    let java = vec![locallow.join(r"Sun\Java\Deployment\cache"), roaming.join(r"Sun\Java\Deployment\cache")];
    if any(&java) {
        push(r, "app.java", 0, "Utilities", tab, "Java Cache", Kind::Junk, true, all(java));
    }
    // Microsoft Store.
    let store = local.join(r"Packages\Microsoft.WindowsStore_8wekyb3d8bbwe\LocalCache");
    if store.exists() {
        push(r, "app.store", 0, "Windows", tab, "Microsoft Store Cache", Kind::Junk, false, all(vec![store]));
    }
    bleachbit_apps(r, local, roaming);
    let _ = progdata;
}

/// More applications from BleachBit's cleaner definitions (cleaners/*.xml, Windows parts).
/// Each one is listed only when the program is on this PC.
fn bleachbit_apps(r: &mut Vec<Rule>, local: &Path, roaming: &Path) {
    let tab = Tab::Applications;
    let all = |dirs: Vec<PathBuf>| -> Action { Action::Files(dirs.into_iter().map(|d| spec(d, Filter::All, true)).collect()) };
    let has_key = |k: &str| crate::registry::hkcu_entry_count(k) > 0;

    // Thunderbird (thunderbird.xml "cache").
    let tb = local.join(r"Thunderbird\Profiles");
    if tb.exists() {
        let dirs: Vec<PathBuf> = sub_dirs(&tb).into_iter().flat_map(|p| vec![p.join("cache2"), p.join("startupCache")]).collect();
        push(r, "app.thunderbird", 0, "Thunderbird", tab, "Cache", Kind::Junk, true, all(dirs));
    }
    // Microsoft Office (microsoft_office.xml "debug_logs" and "mru").
    let offdiag = local.join(r"Microsoft\Office\OffDiag");
    if offdiag.exists() {
        push(r, "app.office.logs", 0, "Microsoft Office", tab, "Diagnostic Logs", Kind::Junk, true, all(vec![offdiag]));
    }
    let office_recent = roaming.join(r"Microsoft\Office\Recent");
    if office_recent.exists() {
        push(r, "app.office.recent", 0, "Microsoft Office", tab, "Recent Files List", Kind::Privacy, false, Action::Files(vec![spec(office_recent, Filter::All, false)]));
    }
    // Windows Media Player (windows_media_player.xml).
    let wmp = local.join(r"Microsoft\Media Player");
    if wmp.exists() {
        let mut dirs: Vec<PathBuf> = sub_dirs(&wmp).into_iter().filter(|d| d.file_name().map(|n| n.to_string_lossy().to_lowercase().starts_with("cache")).unwrap_or(false)).collect();
        dirs.push(wmp.join("Transcoded Files Cache"));
        push(r, "app.wmp.cache", 0, "Windows Media Player", tab, "Cache", Kind::Junk, true, all(dirs));
    }
    let wmp_mru = [r"Software\Microsoft\MediaPlayer\Player\RecentFileList", r"Software\Microsoft\MediaPlayer\Player\RecentURLList"];
    if wmp_mru.iter().any(|k| has_key(*k)) {
        push(r, "app.wmp.mru", 0, "Windows Media Player", tab, "Recent Files", Kind::Privacy, false, Action::Registry(wmp_mru.to_vec()));
    }
    // Paint and WordPad (paint.xml, wordpad.xml).
    let applets = [r"Software\Microsoft\Windows\CurrentVersion\Applets\Paint\Recent File List", r"Software\Microsoft\Windows\CurrentVersion\Applets\Wordpad\Recent File List"];
    if applets.iter().any(|k| has_key(*k)) {
        push(r, "app.applets.mru", 0, "Windows", tab, "Paint & WordPad Recent Files", Kind::Privacy, false, Action::Registry(applets.to_vec()));
    }
    // WinRAR (winrar.xml "history").
    let winrar = [
        r"Software\WinRAR\ArcHistory",
        r"Software\WinRAR\DialogEditHistory\ArcName",
        r"Software\WinRAR\DialogEditHistory\ArcCmtName",
        r"Software\WinRAR\DialogEditHistory\ExtrPath",
        r"Software\WinRAR\DialogEditHistory\FindArcNames",
        r"Software\WinRAR\DialogEditHistory\FindNames",
        r"Software\WinRAR\DialogEditHistory\FindText",
        r"Software\WinRAR\DialogEditHistory\WizArcName",
    ];
    if winrar.iter().any(|k| has_key(*k)) {
        push(r, "app.winrar", 0, "WinRAR", tab, "History", Kind::Privacy, false, Action::Registry(winrar.to_vec()));
    }
    // Adobe Acrobat / Reader (adobe_reader.xml "cache").
    let acrobat = local.join(r"Adobe\Acrobat");
    if acrobat.exists() {
        let dirs: Vec<PathBuf> = sub_dirs(&acrobat).into_iter().map(|v| v.join("Cache")).collect();
        push(r, "app.acrobat", 0, "Adobe Acrobat", tab, "Cache", Kind::Junk, true, all(dirs));
    }
    // FileZilla (filezilla.xml "mru").
    let fz = roaming.join("FileZilla");
    if fz.exists() {
        push(r, "app.filezilla", 0, "FileZilla", tab, "Recent Servers", Kind::Privacy, false, Action::Files(vec![spec(fz, Filter::Names(&["recentservers.xml"]), false)]));
    }
}

/// Windows' own log files: the original's folders plus BleachBit's list (Cleaner.py, Windows
/// "logs"). Locked logs (in use by a running service) are simply skipped.
fn windows_logs(windir: &Path) -> Vec<Spec> {
    let sys32 = windir.join("System32");
    let mut v = vec![
        spec(windir.to_path_buf(), Filter::Ext(&["log"]), false),
        spec(windir.join("Logs"), Filter::Ext(&["log", "etl", "cab"]), true),
        spec(windir.join("Panther"), Filter::Ext(&["log"]), false),
        spec(windir.join("Debug"), Filter::Ext(&["log", "bak"]), true),
        spec(windir.join(r"security\logs"), Filter::Ext(&["log", "old"]), false),
        spec(windir.join("SoftwareDistribution"), Filter::Ext(&["log"]), false),
        spec(sys32.join(r"wbem\Logs"), Filter::Ext(&["log", "lo_"]), false),
        spec(windir.to_path_buf(), Filter::Names(&["setuplog.txt", "ntbtlog.txt", "OEWABLog.txt", "SchedLgU.txt"]), false),
    ];
    // .NET Framework install/ngen logs.
    for fw in ["Framework", "Framework64"] {
        for ver in sub_dirs(&windir.join("Microsoft.NET").join(fw)) {
            v.push(spec(ver, Filter::Ext(&["log"]), false));
        }
    }
    v
}

fn found_dirs() -> Vec<Spec> {
    let mut out = Vec::new();
    let sys = std::env::var("SystemDrive").unwrap_or_else(|_| "C:".into());
    let root = PathBuf::from(format!("{sys}\\"));
    if let Ok(rd) = std::fs::read_dir(&root) {
        for e in rd.flatten() {
            let n = e.file_name().to_string_lossy().to_uppercase();
            if n.starts_with("FOUND.") && e.path().is_dir() {
                out.push(spec(e.path(), Filter::Ext(&["chk"]), false));
            }
        }
    }
    out
}

impl Rule {
    pub fn title(&self) -> String {
        format!("{} - {}", self.group, self.name)
    }
}

fn matches(filter: &Filter, name: &str) -> bool {
    match filter {
        Filter::All => true,
        Filter::Ext(exts) => {
            let lower = name.to_lowercase();
            exts.iter().any(|e| lower.ends_with(&format!(".{e}")))
        }
        Filter::Names(names) => names.iter().any(|n| n.eq_ignore_ascii_case(name)),
        Filter::Prefix(p) => name.to_lowercase().starts_with(&p.to_lowercase()),
        Filter::Mask(m) => {
            let m = m.to_lowercase();
            m == "*.*" || m == "*" || crate::settings::wildcard(&m, &name.to_lowercase())
        }
    }
}

fn walk(dir: &Path, filter: &Filter, recursive: bool, older_than: Option<SystemTime>, out: &mut Vec<(PathBuf, u64)>, depth: u32) {
    walk_skip(dir, filter, recursive, older_than, out, depth, &|_| false);
}

/// Like `walk`, but never goes into (or lists) anything `skip` says to leave out — Options >
/// Exclude, so an excluded folder isn't read at all.
fn walk_skip(dir: &Path, filter: &Filter, recursive: bool, older_than: Option<SystemTime>, out: &mut Vec<(PathBuf, u64)>, depth: u32, skip: &dyn Fn(&Path) -> bool) {
    let Ok(rd) = std::fs::read_dir(dir) else { return };
    for e in rd.flatten() {
        let Ok(ft) = e.file_type() else { continue };
        if ft.is_symlink() {
            continue;
        }
        let path = e.path();
        if skip(&path) {
            continue;
        }
        if ft.is_dir() {
            if recursive && depth < 32 {
                walk_skip(&path, filter, recursive, older_than, out, depth + 1, skip);
            }
            continue;
        }
        let name = e.file_name().to_string_lossy().to_string();
        if !matches(filter, &name) {
            continue;
        }
        let Ok(md) = e.metadata() else { continue };
        if let Some(limit) = older_than {
            let newest = md.modified().ok().max(md.created().ok());
            if let Some(t) = newest {
                if t > limit {
                    continue;
                }
            }
        }
        out.push((path, md.len()));
    }
}

#[derive(Clone, Debug, Default)]
pub struct Found {
    pub files: Vec<(PathBuf, u64)>,
    pub bytes: u64,
    pub count: u64,
    /// For rules without files (clipboard, DNS): whether there is something to do.
    pub has_action: bool,
}

pub fn analyse(rule: &Rule, s: &Settings) -> Found {
    let mut f = Found::default();
    match &rule.action {
        Action::Files(specs) => {
            let older = if rule.temp_rule && s.delay_temp { SystemTime::now().checked_sub(AGE_LIMIT) } else { None };
            // Options > Users: the same places in the other chosen Windows users' profiles.
            let me = env("USERPROFILE");
            let others = s.other_profiles();
            let skip = |p: &Path| !s.excludes.is_empty() && s.excluded(p);
            for sp in specs {
                if skip(&sp.dir) {
                    continue;
                }
                walk_skip(&sp.dir, &sp.filter, sp.recursive, older, &mut f.files, 0, &skip);
                if let Ok(rest) = sp.dir.strip_prefix(&me) {
                    for other in &others {
                        walk_skip(&other.join(rest), &sp.filter, sp.recursive, older, &mut f.files, 0, &skip);
                    }
                }
            }
            // Options > Exclude: never touch excluded folders/files.
            f.files.retain(|(p, _)| !s.excluded(p));
            f.files.sort();
            f.files.dedup();
            f.bytes = f.files.iter().map(|x| x.1).sum();
            f.count = f.files.len() as u64;
        }
        Action::RecycleBin => {
            if s.delay_rb {
                f.files = recycle_old_files();
                f.bytes = f.files.iter().map(|x| x.1).sum();
                f.count = f.files.len() as u64;
            } else {
                let (b, n) = crate::system::recycle_bin_size();
                f.bytes = b;
                f.count = n;
            }
        }
        Action::Clipboard => f.has_action = crate::system::clipboard_has_data(),
        Action::FlushDns => f.has_action = true,
        Action::ClipboardHistory => f.has_action = true,
        Action::Registry(keys) => {
            f.count = keys.iter().map(|k| crate::registry::hkcu_entry_count(k)).sum();
            f.has_action = f.count > 0;
        }
        Action::FirefoxHistory(dbs) => {
            f.count = dbs.iter().map(|d| crate::cookies::firefox_history_count(d)).sum();
            f.has_action = f.count > 0;
        }
    }
    f
}

/// Recycle Bin items older than 24 hours ($I info file date), across fixed drives.
fn recycle_old_files() -> Vec<(PathBuf, u64)> {
    let limit = SystemTime::now().checked_sub(AGE_LIMIT);
    let mut out = Vec::new();
    for letter in b'C'..=b'Z' {
        let bin = PathBuf::from(format!("{}:\\$Recycle.Bin", letter as char));
        for sid in sub_dirs(&bin) {
            let Ok(rd) = std::fs::read_dir(&sid) else { continue };
            for e in rd.flatten() {
                let n = e.file_name().to_string_lossy().to_string();
                if !n.starts_with("$I") {
                    continue;
                }
                let old = e.metadata().ok().and_then(|m| m.modified().ok()).zip(limit).map(|(t, l)| t <= l).unwrap_or(false);
                if !old {
                    continue;
                }
                let data = sid.join(format!("$R{}", &n[2..]));
                let mut items = Vec::new();
                if data.is_dir() {
                    walk(&data, &Filter::All, true, None, &mut items, 0);
                } else if let Ok(m) = data.metadata() {
                    items.push((data.clone(), m.len()));
                }
                out.extend(items);
                out.push((e.path(), e.metadata().map(|m| m.len()).unwrap_or(0)));
            }
        }
    }
    out
}

#[derive(Clone, Debug, Default)]
pub struct Cleaned {
    pub bytes: u64,
    pub count: u64,
    pub skipped: u64,
    /// Files in use that Windows will remove at the next restart.
    pub at_restart: u64,
    pub restart_bytes: u64,
    /// Deleted (and counted above), but secure deletion couldn't overwrite them first.
    pub not_overwritten: u64,
}

/// What happened to one file.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Outcome {
    Deleted,
    /// Deleted, but its contents couldn't be overwritten first (secure deletion only).
    NotOverwritten,
    /// In use now; Windows deletes it when it next starts.
    AtRestart,
    Failed,
}

/// Ask Windows to delete a file when it next starts (BleachBit's delete_locked_file:
/// MoveFileEx with MOVEFILE_DELAY_UNTIL_REBOOT). Only works with administrator rights.
#[cfg(windows)]
fn delete_at_restart(path: &Path) -> bool {
    #[link(name = "kernel32")]
    extern "system" {
        fn MoveFileExW(existing: *const u16, new: *const u16, flags: u32) -> i32;
    }
    const MOVEFILE_DELAY_UNTIL_REBOOT: u32 = 0x4;
    use std::os::windows::ffi::OsStrExt;
    let w: Vec<u16> = path.as_os_str().encode_wide().chain(std::iter::once(0)).collect();
    unsafe { MoveFileExW(w.as_ptr(), std::ptr::null(), MOVEFILE_DELAY_UNTIL_REBOOT) != 0 }
}

#[cfg(not(windows))]
fn delete_at_restart(_path: &Path) -> bool {
    false
}

fn add_outcome(c: &mut Cleaned, o: Outcome, size: u64) {
    match o {
        Outcome::Deleted => {
            c.bytes += size;
            c.count += 1;
        }
        Outcome::NotOverwritten => {
            c.bytes += size;
            c.count += 1;
            c.not_overwritten += 1;
        }
        Outcome::AtRestart => {
            c.at_restart += 1;
            c.restart_bytes += size;
        }
        Outcome::Failed => c.skipped += 1,
    }
}

/// Overwrite a file with every pass of `method`, flushing each pass to disk, then read the file
/// back to check the final pass really landed (as DoD 5220.22-M asks). Returns false when the
/// overwrite or the check failed. Random passes use Windows' secure random generator and the
/// patterns follow VeraCrypt's wipe modes (see wipe_std.rs).
pub fn overwrite(path: &Path, method: crate::settings::WipeMethod) -> bool {
    use std::io::{Read, Seek, SeekFrom, Write};
    let Ok(mut f) = std::fs::OpenOptions::new().read(true).write(true).open(path) else { return false };
    let len = f.metadata().map(|m| m.len()).unwrap_or(0);
    let mut buf = vec![0u8; 64 * 1024];
    let mut seed = crate::settings::WipeRng::new();
    let passes = method.pattern();
    let mut last_written: Vec<u8> = Vec::new();
    for (i, pass) in passes.iter().enumerate() {
        if f.seek(SeekFrom::Start(0)).is_err() {
            return false;
        }
        let mut done = 0u64;
        let last = i + 1 == passes.len();
        if last {
            last_written.clear();
        }
        while done < len {
            let n = (len - done).min(buf.len() as u64) as usize;
            crate::settings::fill_pass(&mut buf[..n], *pass, done, &mut seed);
            if f.write_all(&buf[..n]).is_err() {
                return false;
            }
            // Keep the final pass's data (small files only) to compare after reading back.
            if last && len <= 16 * 1024 * 1024 {
                last_written.extend_from_slice(&buf[..n]);
            }
            done += n as u64;
        }
        if f.sync_all().is_err() {
            return false;
        }
    }
    if len == 0 || len > 16 * 1024 * 1024 {
        return true;
    }
    let mut back = Vec::with_capacity(len as usize);
    f.seek(SeekFrom::Start(0)).is_ok() && f.read_to_end(&mut back).is_ok() && back == last_written
}

/// Number of hard links to a file (NTFS lets one file have several names). Overwriting a
/// hard-linked file would destroy the data under its other names too, so BleachBit skips
/// shredding those (FileUtilities._delete_file_impl: `if shred and not is_hard_link(path)`).
#[cfg(windows)]
fn link_count(path: &Path) -> u32 {
    use std::os::windows::io::AsRawHandle;
    use windows_sys::Win32::Storage::FileSystem::{GetFileInformationByHandle, BY_HANDLE_FILE_INFORMATION};
    let Ok(f) = std::fs::File::open(path) else { return 1 };
    let mut info: BY_HANDLE_FILE_INFORMATION = unsafe { std::mem::zeroed() };
    if unsafe { GetFileInformationByHandle(f.as_raw_handle() as _, &mut info) } == 0 {
        return 1;
    }
    info.nNumberOfLinks.max(1)
}

#[cfg(not(windows))]
fn link_count(_path: &Path) -> u32 {
    1
}

/// A random file name of the same length (letters and digits), like BleachBit's wipe_name:
/// renaming before deleting stops the old name lingering in the file table, and keeping the
/// length the same avoids leaving the old, longer name's bytes behind.
/// A name made only of z's, the same length as the original (with a number on the end if one is
/// taken), as CCleaner does. Random names would hide the name just as well, but overwriting files
/// and giving them random names is exactly what ransomware does, so antivirus flags it.
fn plain_name(len: usize, n: usize) -> String {
    let tail = if n == 0 { String::new() } else { n.to_string() };
    format!("{}{}", "z".repeat(len.saturating_sub(tail.len()).max(1)), tail)
}

/// After overwriting: cut the file to zero length (hides its size) and rename it to z's of the
/// same length (hides its name), then return the path to delete. Falls back to the original
/// path if renaming isn't possible.
fn hide_name_and_size(path: &Path) -> PathBuf {
    if let Ok(f) = std::fs::OpenOptions::new().write(true).open(path) {
        let _ = f.set_len(0);
        let _ = f.sync_all();
    }
    let Some(parent) = path.parent() else { return path.to_path_buf() };
    let len = path.file_name().map(|n| n.to_string_lossy().chars().count()).unwrap_or(8);
    for n in 0..20 {
        let target = parent.join(plain_name(len, n));
        if target.exists() {
            continue;
        }
        if std::fs::rename(path, &target).is_ok() {
            return target;
        }
        break;
    }
    path.to_path_buf()
}

fn delete_file(path: &Path, s: &Settings) -> Outcome {
    if let Some(outcome) = delete_now(path, s) {
        return outcome;
    }
    // Still there and in use (sharing violation): let Windows remove it at the next restart.
    let in_use = std::fs::OpenOptions::new().write(true).open(path).map_err(|e| e.raw_os_error() == Some(32) || e.raw_os_error() == Some(33)).err().unwrap_or(false);
    if path.exists() && in_use && s.delete_at_reboot && crate::system::is_admin() && delete_at_restart(path) {
        return Outcome::AtRestart;
    }
    Outcome::Failed
}

fn delete_now(path: &Path, s: &Settings) -> Option<Outcome> {
    let mut path = path.to_path_buf();
    if s.secure_delete {
        // Read-only files can't be overwritten until the flag is cleared (BleachBit does the same).
        if let Ok(md) = std::fs::metadata(&path) {
            if md.permissions().readonly() {
                let mut p = md.permissions();
                #[allow(clippy::permissions_set_readonly_false)]
                p.set_readonly(false);
                let _ = std::fs::set_permissions(&path, p);
            }
        }
    }
    let mut done = Outcome::Deleted;
    if s.secure_delete {
        if link_count(&path) <= 1 && overwrite(&path, s.wipe_method) {
            path = hide_name_and_size(&path);
        } else {
            done = Outcome::NotOverwritten;
        }
    }
    let path = path.as_path();
    if std::fs::remove_file(path).is_ok() {
        return Some(done);
    }
    // Read-only files: clear the flag and try again.
    if let Ok(md) = std::fs::metadata(path) {
        let mut p = md.permissions();
        #[allow(clippy::permissions_set_readonly_false)]
        p.set_readonly(false);
        let _ = std::fs::set_permissions(path, p);
        return std::fs::remove_file(path).is_ok().then_some(done);
    }
    None
}

/// Folders that must stay even when empty. BleachBit keeps %TEMP%\Low (Cleaner.py "tmp"):
/// low-integrity programs (browser sandboxes, Protected Mode) write there and can't recreate it.
fn keep_dir(dir: &Path) -> bool {
    let name = dir.file_name().map(|n| n.to_string_lossy().to_lowercase()).unwrap_or_default();
    let parent = dir.parent().and_then(|p| p.file_name()).map(|n| n.to_string_lossy().to_lowercase()).unwrap_or_default();
    name == "low" && parent == "temp"
}

fn remove_empty_dirs(dir: &Path, is_base: bool) {
    if let Ok(rd) = std::fs::read_dir(dir) {
        for e in rd.flatten() {
            if e.file_type().map(|t| t.is_dir() && !t.is_symlink()).unwrap_or(false) {
                remove_empty_dirs(&e.path(), false);
            }
        }
    }
    if !is_base && !keep_dir(dir) {
        let _ = std::fs::remove_dir(dir); // only succeeds when empty
    }
}

pub fn clean(rule: &Rule, found: &Found, s: &Settings) -> Cleaned {
    let mut c = Cleaned::default();
    match &rule.action {
        Action::Files(specs) => {
            // Options > Cookies: with sites to keep, cookie databases are trimmed instead of deleted.
            let keep_cookies = rule.key.ends_with("cookies") && !s.cookies_keep.is_empty();
            for (p, size) in &found.files {
                if keep_cookies {
                    let n = p.file_name().map(|n| n.to_string_lossy().to_lowercase()).unwrap_or_default();
                    if let Some(ff) = crate::cookies::database_kind(p) {
                        match crate::cookies::delete_except(p, ff, &s.cookies_keep) {
                            Ok(n) => c.count += n,
                            Err(_) => c.skipped += 1,
                        }
                        continue;
                    }
                    // Leave the databases' journal files alone; they belong to the kept cookies.
                    if n.contains("journal") || n.ends_with("-wal") || n.ends_with("-shm") {
                        continue;
                    }
                }
                add_outcome(&mut c, delete_file(p, s), *size);
            }
            for sp in specs.iter().filter(|sp| sp.recursive) {
                remove_empty_dirs(&sp.dir, true);
            }
        }
        Action::RecycleBin => {
            if s.delay_rb {
                for (p, size) in &found.files {
                    add_outcome(&mut c, delete_file(p, s), *size);
                }
                for letter in b'C'..=b'Z' {
                    let bin = PathBuf::from(format!("{}:\\$Recycle.Bin", letter as char));
                    for sid in sub_dirs(&bin) {
                        remove_empty_dirs(&sid, true);
                    }
                }
            } else if found.count > 0 && crate::system::empty_recycle_bin() {
                c.bytes = found.bytes;
                c.count = found.count;
            }
        }
        Action::Clipboard => {
            if crate::system::clear_clipboard() {
                c.count = 1;
            }
        }
        Action::FlushDns => {
            if crate::system::run_hidden("ipconfig", &["/flushdns"]).is_some() {
                c.count = 1;
            }
        }
        Action::ClipboardHistory => {
            if crate::system::clear_clipboard_history() {
                c.count = 1;
            }
        }
        Action::Registry(keys) => {
            c.count = keys.iter().map(|k| crate::registry::hkcu_clear(k)).sum();
        }
        Action::FirefoxHistory(dbs) => {
            for d in dbs {
                match crate::cookies::firefox_clear_history(d) {
                    Ok(n) => c.count += n,
                    Err(_) => c.skipped += 1,
                }
            }
        }
    }
    c
}

pub fn human(bytes: u64) -> String {
    let b = bytes as f64;
    if b >= 1024.0 * 1024.0 * 1024.0 {
        format!("{:.2} GB", b / 1024.0 / 1024.0 / 1024.0)
    } else if b >= 1024.0 * 1024.0 {
        format!("{:.1} MB", b / 1024.0 / 1024.0)
    } else if b >= 1024.0 {
        format!("{:.0} KB", b / 1024.0)
    } else {
        format!("{} bytes", bytes)
    }
}

#[cfg(all(test, windows))]
mod delete_tests {
    use super::*;

    #[test]
    fn says_when_a_file_could_not_be_overwritten() {
        let d = std::env::temp_dir().join(format!("flash-cleaner-delete-{}", std::process::id()));
        std::fs::create_dir_all(&d).unwrap();
        let s = Settings { secure_delete: true, ..Default::default() };
        let (plain, linked, other) = (d.join("plain.txt"), d.join("linked.txt"), d.join("other.txt"));
        std::fs::write(&plain, "secret").unwrap();
        std::fs::write(&linked, "shared").unwrap();
        std::fs::hard_link(&linked, &other).unwrap();
        assert_eq!(delete_file(&plain, &s), Outcome::Deleted);
        assert_eq!(delete_file(&linked, &s), Outcome::NotOverwritten);
        assert!(!linked.exists());
        assert_eq!(std::fs::read_to_string(&other).unwrap(), "shared");
        let _ = std::fs::remove_dir_all(&d);
    }
}
