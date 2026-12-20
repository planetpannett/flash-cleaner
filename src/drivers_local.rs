//! Driver Updater — safe sources besides Windows Update, following Snappy Driver Installer
//! Origin (SDIO r889):
//!
//! * **Every device, including ones with no driver.** SDIO lists devices by their hardware and
//!   compatible IDs and flags missing drivers. Windows Update's list only names updates, so
//!   devices with a problem (no driver, failed to start…) are shown here too.
//! * **A driver folder.** SDIO installs from driver packs; here the source is a folder the person
//!   chooses — usually a driver downloaded and unzipped from the device maker's website. Every
//!   .inf in it is matched to this PC's devices and ranked exactly as SDIO/Windows do
//!   (driver_match.rs), and only better or newer drivers are offered.
//! * **Signature check first.** Each package's catalog (.cat) signature is checked with Windows'
//!   Authenticode verification; unsigned or invalid packages are listed but can't be installed.
//!   Windows checks the catalog again when it installs the package.
//! * **Restore point first.** Like SDIO 2.0.5 ("prompt to create restore point prior to driver
//!   installation"), a restore point is made before anything is installed.
//! * **Installed by Windows.** pnputil adds the package to the driver store and installs it on
//!   matching devices; Windows itself makes the final choice, so it never forces a worse driver.
//! * **The makers' own update tools.** For the graphics card and the motherboard, the official
//!   download pages are linked — SDIO's driver packs come from those same makers.
//!
//! SDIO's own driver packs are downloaded by torrent from third parties; Flash Cleaner doesn't
//! download packs, so the only sources are Windows Update, the makers, and folders you choose.
use crate::driver_match::{self as dm, DrvVer, OsTarget, Verdict};
use crate::system::run_hidden;
use std::path::{Path, PathBuf};

/// One Plug and Play device and its installed driver (if any).
#[derive(Clone, Debug, Default)]
pub struct Device {
    pub instance_id: String,
    pub name: String,
    pub hw_ids: Vec<String>,
    pub compat_ids: Vec<String>,
    /// Windows' device problem code (0 = working).
    pub problem: u32,
    /// The ID the installed driver matched on (empty = no driver).
    pub matching_id: String,
    pub version: String,
    pub date: String,
    pub signed: bool,
    /// oemNN.inf / xxx.inf in C:\Windows\INF.
    pub inf_name: String,
    pub provider: String,
}

impl Device {
    pub fn has_driver(&self) -> bool {
        !self.matching_id.is_empty() || !self.version.is_empty()
    }

    pub fn driver_ver(&self) -> DrvVer {
        DrvVer { date: dm::parse_iso_date(&self.date), version: dm::parse_version(&self.version) }
    }

    /// Plain words for Windows' device problem codes.
    pub fn problem_text(&self) -> Option<&'static str> {
        Some(match self.problem {
            0 | 45 => return None, // working / not plugged in right now
            1 => "Not set up correctly",
            3 => "Driver may be damaged or the PC is low on memory",
            10 => "Can't start",
            12 => "Not enough free resources",
            14 | 18 => "Needs a restart (or reinstall) to work",
            19 => "Settings in the registry are damaged",
            21 | 47 => "Being removed / prepared for removal",
            22 => "Turned off (disabled)",
            24 => "Not present or not working properly",
            28 => "No driver installed",
            29 => "Turned off by the firmware",
            31 => "Driver couldn't be loaded",
            32 => "Driver service is turned off",
            37 | 39 | 41 => "Driver failed to load or is damaged",
            43 => "Stopped after reporting a problem",
            48 => "Driver blocked (known problems with this Windows)",
            52 => "Driver signature couldn't be verified",
            _ => "Has a problem",
        })
    }
}

#[derive(Clone, Debug, Default)]
pub struct Inventory {
    pub devices: Vec<Device>,
    /// Motherboard / PC maker and model.
    pub board: Option<(String, String)>,
}

/// This PC as INF decorations describe it.
pub fn os_target() -> OsTarget {
    let arch_env = std::env::var("PROCESSOR_ARCHITEW6432").or_else(|_| std::env::var("PROCESSOR_ARCHITECTURE")).unwrap_or_default().to_ascii_uppercase();
    let arch = match arch_env.as_str() {
        "ARM64" => "arm64",
        "X86" => "x86",
        _ => "amd64",
    };
    let build = crate::system::reg_query(r"HKLM\SOFTWARE\Microsoft\Windows NT\CurrentVersion", false)
        .into_iter()
        .flat_map(|(_, v)| v)
        .find(|v| v.name.eq_ignore_ascii_case("CurrentBuildNumber"))
        .and_then(|v| v.data.trim().parse().ok())
        .unwrap_or(19041);
    OsTarget { arch: arch.into(), major: 10, minor: 0, build, product_type: 1 }
}

/// Every device with its IDs and installed driver (two WMI queries joined by device ID).
pub fn inventory() -> Inventory {
    let script = r#"[Console]::OutputEncoding = [Text.Encoding]::UTF8
$ErrorActionPreference = 'SilentlyContinue'
$drv = @{}
Get-CimInstance Win32_PnPSignedDriver | ForEach-Object { if ($_.DeviceID) { $drv[$_.DeviceID] = $_ } }
Get-CimInstance Win32_PnPEntity | ForEach-Object {
  $d = $drv[$_.PNPDeviceID]
  $date = ''; $mid = ''; $ver = ''; $sig = ''; $inf = ''; $prov = ''
  if ($d) { if ($d.DriverDate) { $date = $d.DriverDate.ToString('yyyy-MM-dd') }; $mid = $d.HardWareID; $ver = $d.DriverVersion; $sig = $d.IsSigned; $inf = $d.InfName; $prov = $d.DriverProviderName }
  'DEV' + "`t" + (@($_.PNPDeviceID, $_.Name, ($_.HardwareID -join '|'), ($_.CompatibleID -join '|'), $_.ConfigManagerErrorCode, $mid, $ver, $date, $sig, $inf, $prov) -join "`t")
}
$b = Get-CimInstance Win32_BaseBoard | Select-Object -First 1
$c = Get-CimInstance Win32_ComputerSystem | Select-Object -First 1
'BOARD' + "`t" + $b.Manufacturer + "`t" + $b.Product + "`t" + $c.Manufacturer + "`t" + $c.Model
"#;
    let Some(text) = run_hidden("powershell", &["-NoProfile", "-NonInteractive", "-Command", script]) else { return Inventory::default() };
    parse_inventory(&text)
}

fn parse_inventory(text: &str) -> Inventory {
    let mut inv = Inventory::default();
    let list = |s: &str| -> Vec<String> { s.split('|').map(|x| x.trim().to_ascii_uppercase()).filter(|x| !x.is_empty()).collect() };
    for line in text.lines() {
        let f: Vec<&str> = line.trim_end_matches(['\r', '\n']).split('\t').collect();
        match f.first().copied() {
            Some("DEV") if f.len() >= 12 => inv.devices.push(Device {
                instance_id: f[1].trim().to_string(),
                name: f[2].trim().to_string(),
                hw_ids: list(f[3]),
                compat_ids: list(f[4]),
                problem: f[5].trim().parse().unwrap_or(0),
                matching_id: f[6].trim().to_ascii_uppercase(),
                version: f[7].trim().to_string(),
                date: f[8].trim().to_string(),
                signed: f[9].trim().eq_ignore_ascii_case("true"),
                inf_name: f[10].trim().to_string(),
                provider: f[11].trim().to_string(),
            }),
            Some("BOARD") if f.len() >= 5 => {
                // Branded PCs (Dell, HP, Lenovo…) are best found by the PC model; self-built PCs
                // report placeholders there, so the motherboard is used instead.
                let (bm, bp, cm, cmodel) = (f[1].trim(), f[2].trim(), f[3].trim(), f[4].trim());
                let generic = |s: &str| {
                    let l = s.to_lowercase();
                    l.is_empty() || l.contains("to be filled") || l.contains("system manufacturer") || l.contains("system product name") || l == "default string"
                };
                inv.board = if !generic(cm) && !generic(cmodel) && maker_page(cm).is_some() {
                    Some((cm.to_string(), cmodel.to_string()))
                } else if !generic(bm) {
                    Some((bm.to_string(), if generic(bp) { String::new() } else { bp.to_string() }))
                } else {
                    None
                };
            }
            _ => {}
        }
    }
    inv.devices.sort_by(|a, b| a.name.to_lowercase().cmp(&b.name.to_lowercase()));
    inv
}

/// Devices that need attention (no driver, failed to start…).
pub fn problem_devices(inv: &Inventory) -> Vec<&Device> {
    inv.devices.iter().filter(|d| d.problem_text().is_some() && d.problem != 22).collect()
}

/// An official place to get drivers for something in this PC.
#[derive(Clone, Debug)]
pub struct MakerSource {
    pub title: String,
    pub detail: String,
    pub url: &'static str,
}

/// The board/PC maker's driver download page.
fn maker_page(maker: &str) -> Option<(&'static str, &'static str)> {
    let m = maker.to_lowercase();
    let table: [(&str, &str, &str); 10] = [
        ("asus", "ASUS", "https://www.asus.com/support/download-center/"),
        ("micro-star", "MSI", "https://www.msi.com/support/download"),
        ("msi", "MSI", "https://www.msi.com/support/download"),
        ("gigabyte", "GIGABYTE", "https://www.gigabyte.com/Support"),
        ("asrock", "ASRock", "https://www.asrock.com/support/index.asp"),
        ("dell", "Dell", "https://www.dell.com/support/home"),
        ("hewlett", "HP", "https://support.hp.com/drivers"),
        ("hp", "HP", "https://support.hp.com/drivers"),
        ("lenovo", "Lenovo", "https://pcsupport.lenovo.com"),
        ("acer", "Acer", "https://www.acer.com/support"),
    ];
    table.iter().find(|(k, _, _)| if k.len() <= 3 { m.split(|c: char| !c.is_alphanumeric()).any(|w| w == *k) } else { m.contains(k) }).map(|(_, n, u)| (*n, *u))
}

/// Official driver tools for the graphics card(s) and the motherboard / PC.
pub fn maker_sources(inv: &Inventory) -> Vec<MakerSource> {
    let mut out = Vec::new();
    let has_ven = |ven: &str, class_hint: &str| {
        inv.devices.iter().any(|d| d.hw_ids.iter().any(|h| h.starts_with(&format!("PCI\\VEN_{ven}"))) && (class_hint.is_empty() || d.compat_ids.iter().any(|c| c.contains(class_hint))))
    };
    // PCI class 03 = display controller.
    if has_ven("10DE", "CC_03") {
        out.push(MakerSource { title: "NVIDIA graphics".into(), detail: "Game Ready / Studio drivers from the NVIDIA app (signed by NVIDIA)".into(), url: "https://www.nvidia.com/en-us/software/nvidia-app/" });
    }
    if has_ven("1002", "CC_03") {
        out.push(MakerSource { title: "AMD graphics / chipset".into(), detail: "AMD Software: Adrenalin Edition and chipset drivers".into(), url: "https://www.amd.com/en/support/download/drivers.html" });
    }
    if has_ven("8086", "") {
        out.push(MakerSource { title: "Intel".into(), detail: "Intel Driver & Support Assistant finds Intel graphics, Wi-Fi, Bluetooth and chipset drivers".into(), url: "https://www.intel.com/content/www/us/en/support/detect.html" });
    }
    if let Some((maker, model)) = &inv.board {
        if let Some((name, url)) = maker_page(maker) {
            out.push(MakerSource { title: format!("{name} {model}").trim().to_string(), detail: "Chipset, network, audio and BIOS downloads for your motherboard / PC".into(), url });
        }
    }
    out
}

/// One driver from the chosen folder that fits a device on this PC.
#[derive(Clone, Debug)]
pub struct Candidate {
    pub device: String,
    pub instance_id: String,
    pub inf: PathBuf,
    pub desc: String,
    pub provider: String,
    pub ver: DrvVer,
    pub current: String,
    pub verdict: Verdict,
    /// The driver package the device uses now (oemNN.inf), backed up before installing.
    pub current_inf: String,
    pub catalog: Option<PathBuf>,
    /// Authenticode result for the catalog: Some(signer) when valid.
    pub signer: Option<String>,
    /// Why it can't be installed (unsigned, invalid signature…).
    pub blocked: Option<String>,
}

impl Candidate {
    pub fn installable(&self) -> bool {
        self.blocked.is_none()
    }
}

#[derive(Clone, Debug, Default)]
pub struct FolderScan {
    pub folder: String,
    pub infs_read: usize,
    pub infs_for_pc: usize,
    pub candidates: Vec<Candidate>,
    pub error: Option<String>,
}

fn find_infs(dir: &Path, out: &mut Vec<PathBuf>, depth: u32) {
    if depth > 12 || out.len() > 20_000 {
        return;
    }
    let Ok(rd) = std::fs::read_dir(dir) else { return };
    for e in rd.flatten() {
        let Ok(ft) = e.file_type() else { continue };
        if ft.is_symlink() {
            continue;
        }
        let p = e.path();
        if ft.is_dir() {
            find_infs(&p, out, depth + 1);
        } else if p.extension().map(|x| x.eq_ignore_ascii_case("inf")).unwrap_or(false) {
            out.push(p);
        }
    }
}

/// The installed driver's rank, as SDIO computes it: where its matching ID sits in the device's
/// lists, where that ID sits in the installed INF's line, and whether it's signed.
fn current_rank(dev: &Device, os: &OsTarget) -> Option<(u32, DrvVer)> {
    if !dev.has_driver() {
        return None;
    }
    let ver = dev.driver_ver();
    let Some((dp, is_hw)) = dm::device_pos(&dev.hw_ids, &dev.compat_ids, &dev.matching_id) else {
        // Matched on an ID the device no longer reports: treat as the weakest signed match.
        return Some((dm::rank(dev.signed, 0x3FFF), ver));
    };
    let mut inf_pos = 0usize;
    if !dev.inf_name.is_empty() {
        let windir = std::env::var("WINDIR").unwrap_or_else(|_| r"C:\Windows".into());
        if let Ok(bytes) = std::fs::read(Path::new(&windir).join("INF").join(&dev.inf_name)) {
            if let Some(inf) = dm::parse_inf(&dm::decode_inf(&bytes), os) {
                if let Some(p) = inf.models.iter().find_map(|m| m.ids.iter().position(|i| i.eq_ignore_ascii_case(&dev.matching_id))) {
                    inf_pos = p;
                }
            }
        }
    }
    Some((dm::rank(dev.signed, dm::identifier_score(dp, is_hw, inf_pos)), ver))
}

/// Check every catalog's Authenticode signature in one PowerShell run: path → (status, signer).
fn check_catalogs(paths: &[PathBuf]) -> std::collections::HashMap<PathBuf, (String, String)> {
    let mut map = std::collections::HashMap::new();
    if paths.is_empty() {
        return map;
    }
    let dir = std::env::temp_dir().join("FlashCleaner");
    let _ = std::fs::create_dir_all(&dir);
    let list = dir.join("driver_catalogs.txt");
    let text: String = paths.iter().map(|p| format!("{}\r\n", p.display())).collect();
    if std::fs::write(&list, text.as_bytes()).is_err() {
        return map;
    }
    let script = format!(
        "[Console]::OutputEncoding = [Text.Encoding]::UTF8; Get-Content -LiteralPath '{}' -Encoding UTF8 | Where-Object {{ $_ }} | ForEach-Object {{ $s = Get-AuthenticodeSignature -LiteralPath $_; $n = ''; if ($s.SignerCertificate) {{ $n = $s.SignerCertificate.GetNameInfo('SimpleName', $false) }}; 'SIG' + \"`t\" + $_ + \"`t\" + $s.Status + \"`t\" + $n }}",
        list.display().to_string().replace('\'', "''")
    );
    if let Some(out) = run_hidden("powershell", &["-NoProfile", "-NonInteractive", "-Command", &script]) {
        for line in out.lines() {
            let f: Vec<&str> = line.trim_end().split('\t').collect();
            if f.len() >= 4 && f[0] == "SIG" {
                map.insert(PathBuf::from(f[1].trim()), (f[2].trim().to_string(), f[3].trim().to_string()));
            }
        }
    }
    map
}

/// Find drivers in `folder` that are better or newer for this PC's devices (SDIO's matching).
pub fn scan_folder(folder: &str) -> FolderScan {
    let mut scan = FolderScan { folder: folder.to_string(), ..Default::default() };
    let os = os_target();
    let inv = inventory();
    if inv.devices.is_empty() {
        scan.error = Some("Couldn't read this PC's device list.".into());
        return scan;
    }
    let mut infs = Vec::new();
    find_infs(Path::new(folder), &mut infs, 0);
    scan.infs_read = infs.len();
    // Best candidate per device: (rank, candidate).
    let mut best: std::collections::HashMap<String, (u32, Candidate)> = std::collections::HashMap::new();
    // Installed drivers' ranks, worked out once per device.
    let mut current: std::collections::HashMap<String, Option<(u32, DrvVer)>> = std::collections::HashMap::new();
    for path in &infs {
        let Ok(meta) = std::fs::metadata(path) else { continue };
        if meta.len() > 8 * 1024 * 1024 {
            continue;
        }
        let Ok(bytes) = std::fs::read(path) else { continue };
        let Some(inf) = dm::parse_inf(&dm::decode_inf(&bytes), &os) else { continue };
        scan.infs_for_pc += 1;
        let catalog = inf.catalog.as_ref().map(|c| path.parent().unwrap_or(Path::new("")).join(c)).filter(|c| c.exists());
        let signed = catalog.is_some();
        for dev in &inv.devices {
            if dev.hw_ids.is_empty() && dev.compat_ids.is_empty() {
                continue;
            }
            let mut found: Option<(u32, &dm::InfModel)> = None;
            for m in &inf.models {
                if let Some((r, _)) = dm::model_rank(m, signed, &dev.hw_ids, &dev.compat_ids) {
                    if found.map(|(b, _)| r < b).unwrap_or(true) {
                        found = Some((r, m));
                    }
                }
            }
            let Some((r, model)) = found else { continue };
            let cur = *current.entry(dev.instance_id.clone()).or_insert_with(|| current_rank(dev, &os));
            let verdict = dm::verdict(r, &inf.ver, cur);
            if matches!(verdict, Verdict::NotNewer | Verdict::Worse) {
                continue;
            }
            let cand = Candidate {
                device: dev.name.clone(),
                instance_id: dev.instance_id.clone(),
                inf: path.clone(),
                desc: model.desc.clone(),
                provider: inf.provider.clone(),
                ver: inf.ver,
                current: if dev.has_driver() { format!("{} ({})", dev.version, dev.date).replace(" ()", "") } else { "none".into() },
                verdict,
                current_inf: dev.inf_name.clone(),
                catalog: catalog.clone(),
                signer: None,
                blocked: None,
            };
            let keep = match best.get(&dev.instance_id) {
                Some((br, bc)) => dm::better_candidate((r, &cand.ver), (*br, &bc.ver)) == std::cmp::Ordering::Less,
                None => true,
            };
            if keep {
                best.insert(dev.instance_id.clone(), (r, cand));
            }
        }
    }
    let mut cands: Vec<Candidate> = best.into_values().map(|(_, c)| c).collect();
    // Signatures: only packages with a valid catalog can be installed.
    let cats: Vec<PathBuf> = {
        let mut v: Vec<PathBuf> = cands.iter().filter_map(|c| c.catalog.clone()).collect();
        v.sort();
        v.dedup();
        v
    };
    let sigs = check_catalogs(&cats);
    for c in &mut cands {
        match &c.catalog {
            None => c.blocked = Some("Unsigned package (no catalog file)".into()),
            Some(cat) => match sigs.get(cat) {
                Some((status, signer)) if status.eq_ignore_ascii_case("Valid") => c.signer = Some(if signer.is_empty() { "Valid signature".into() } else { signer.clone() }),
                Some((status, _)) => c.blocked = Some(format!("Signature not valid ({status})")),
                None => c.blocked = Some("Signature couldn't be checked".into()),
            },
        }
    }
    cands.sort_by(|a, b| b.verdict.recommended().cmp(&a.verdict.recommended()).then_with(|| a.device.to_lowercase().cmp(&b.device.to_lowercase())));
    scan.candidates = cands;
    scan
}

/// Windows' folder picker, worded for drivers.
pub fn pick_folder() -> Option<String> {
    let script = "Add-Type -AssemblyName System.Windows.Forms; $d = New-Object System.Windows.Forms.FolderBrowserDialog; $d.Description = 'Choose a folder with drivers (for example, a driver download from your device maker, unzipped)'; if ($d.ShowDialog() -eq 'OK') { $d.SelectedPath }";
    let out = run_hidden("powershell", &["-NoProfile", "-STA", "-Command", script])?;
    let p = out.lines().map(|l| l.trim()).filter(|l| !l.is_empty()).last()?.to_string();
    (p.len() > 2 && p.chars().nth(1) == Some(':') || p.starts_with("\\\\")).then_some(p)
}

/// PowerShell lines that make a restore point before drivers are installed (SDIO 2.0.5 does the
/// same). Windows normally allows one restore point a day, so the limit is lifted for this one
/// point and put back afterwards. Writes "restore|True/False" to $lines.
pub const RESTORE_POINT_PS: &str = r#"
  $rp = $false
  try {
    $k = 'HKLM:\SOFTWARE\Microsoft\Windows NT\CurrentVersion\SystemRestore'
    $old = (Get-ItemProperty -Path $k -Name SystemRestorePointCreationFrequency -ErrorAction SilentlyContinue).SystemRestorePointCreationFrequency
    New-ItemProperty -Path $k -Name SystemRestorePointCreationFrequency -Value 0 -PropertyType DWord -Force | Out-Null
    try { Checkpoint-Computer -Description 'Flash Cleaner: before driver install' -RestorePointType DEVICE_DRIVER_INSTALL -ErrorAction Stop; $rp = $true } catch {}
    if ($null -eq $old) { Remove-ItemProperty -Path $k -Name SystemRestorePointCreationFrequency -ErrorAction SilentlyContinue } else { Set-ItemProperty -Path $k -Name SystemRestorePointCreationFrequency -Value $old }
  } catch {}
  $lines += "restore|$rp"
"#;

/// Where the current drivers are copied before an update (Documents\Flash Cleaner Backups\Drivers).
pub fn backup_dir() -> PathBuf {
    crate::registry::documents_dir().join("Flash Cleaner Backups").join("Drivers")
}

/// PowerShell functions that copy the drivers in use out of Windows' driver store with
/// `pnputil /export-driver` before anything is updated, into a dated folder in $bk. Only
/// third-party packages (oemNN.inf) are copied — Windows' own drivers are always kept by Windows.
/// To go back, point Device Manager's "Update driver › Browse my computer" at the folder.
pub const DRIVER_BACKUP_PS: &str = r#"
  $bk = Join-Path ([Environment]::GetFolderPath('MyDocuments')) ('Flash Cleaner Backups\Drivers\' + (Get-Date -Format 'yyyy-MM-dd_HHmmss'))
  function Backup-Infs([string[]]$infs) {
    $n = 0
    foreach ($inf in (@($infs) | Where-Object { $_ -like 'oem*.inf' } | Sort-Object -Unique)) {
      New-Item -ItemType Directory -Force -Path $bk | Out-Null
      & pnputil.exe /export-driver $inf "$bk" | Out-Null
      if ($LASTEXITCODE -eq 0) { $n++ }
    }
    return $n
  }
  function Infs-ForHardwareIds([string[]]$hws) {
    $want = @(@($hws) | Where-Object { $_ } | ForEach-Object { $_.ToUpper() })
    if ($want.Count -eq 0) { return @() }
    $ids = @(Get-CimInstance Win32_PnPEntity | Where-Object { $e = $_; @(@($e.HardwareID) + @($e.CompatibleID) | Where-Object { $_ -and ($want -contains $_.ToUpper()) }).Count -gt 0 } | ForEach-Object { $_.PNPDeviceID })
    return @(Get-CimInstance Win32_PnPSignedDriver | Where-Object { $ids -contains $_.DeviceID } | ForEach-Object { $_.InfName })
  }
"#;

/// Result for one installed package.
#[derive(Clone, Debug)]
pub struct LocalResult {
    pub inf: PathBuf,
    pub code: i64,
    pub detail: String,
}

impl LocalResult {
    /// pnputil: 0 installed, 3010 installed (restart needed).
    pub fn ok(&self) -> bool {
        self.code == 0 || self.code == 3010
    }
    /// 259: added to the driver store, but Windows kept a better driver on the device.
    pub fn not_needed(&self) -> bool {
        self.code == 259
    }
    pub fn reason(&self) -> String {
        match self.code {
            259 => "Windows kept the driver already on the device (it ranks equal or better).".into(),
            5 => "Access was denied — approve the Windows permission prompt and try again.".into(),
            0xE000_0247 | -536_870_329 => "Windows rejected the package's signature.".into(),
            _ if !self.detail.is_empty() => self.detail.clone(),
            c => format!("pnputil error {c}"),
        }
    }
}

#[derive(Clone, Debug, Default)]
pub struct LocalInstallReport {
    pub results: Vec<LocalResult>,
    pub cancelled: bool,
    pub reboot: bool,
    pub restore_point: Option<bool>,
    /// Current drivers backed up first: (how many, folder).
    pub backup: Option<(u32, String)>,
}

/// Install the chosen packages with Windows' pnputil (one permission prompt), after a restore
/// point. Each .inf is added to the driver store and installed on the devices it fits.
pub fn install(infs: &[PathBuf], current_infs: &[String]) -> LocalInstallReport {
    let mut rep = LocalInstallReport::default();
    let dir = std::env::temp_dir().join("FlashCleaner");
    let _ = std::fs::create_dir_all(&dir);
    let list = dir.join("local_drivers.txt");
    let out = dir.join("local_drivers_result.txt");
    let script_path = dir.join("local_drivers.ps1");
    let backup_list = dir.join("local_drivers_backup.txt");
    let backup_text: String = current_infs.iter().map(|p| format!("{p}\r\n")).collect();
    let _ = std::fs::write(&backup_list, backup_text.as_bytes());
    let _ = std::fs::remove_file(&out);
    let text: String = infs.iter().map(|p| format!("{}\r\n", p.display())).collect();
    let script = format!(
        r#"$lines = @()
try {{
{DRIVER_BACKUP_PS}
  $bn = Backup-Infs @(Get-Content -LiteralPath '{blist}' -Encoding UTF8 | Where-Object {{ $_ }})
  $lines += "backup|$bn|$bk"
{RESTORE_POINT_PS}
  $i = 0
  foreach ($inf in (Get-Content -LiteralPath '{list}' -Encoding UTF8 | Where-Object {{ $_ }})) {{
    $o = & pnputil.exe /add-driver "$inf" /install 2>&1 | Out-String
    $code = $LASTEXITCODE
    $last = (($o -split "`r?`n") | Where-Object {{ $_.Trim() }} | Select-Object -Last 1)
    if ($last) {{ $last = $last.Trim() -replace '\|', '/' }}
    $lines += "res|$i|$code|$last"
    $i++
  }}
}} catch {{ $lines += "error|$($_.Exception.Message)" }}
$lines += "done|1"
$lines | Out-File -Encoding utf8 -LiteralPath '{out}'
"#,
        list = list.display().to_string().replace('\'', "''"),
        out = out.display().to_string().replace('\'', "''"),
        blist = backup_list.display().to_string().replace('\'', "''"),
    );
    if std::fs::write(&list, text.as_bytes()).is_err() || std::fs::write(&script_path, script).is_err() {
        rep.cancelled = true;
        return rep;
    }
    let inner = format!("-NoProfile -ExecutionPolicy Bypass -WindowStyle Hidden -File \"{}\"", script_path.display());
    let _ = crate::system::run_elevated("powershell", &inner, true);
    let result = std::fs::read_to_string(&out).unwrap_or_default();
    let result = result.trim_start_matches('\u{feff}');
    rep.cancelled = !result.contains("done|");
    for line in result.lines() {
        let f: Vec<&str> = line.trim().splitn(4, '|').collect();
        match f.first().copied() {
            Some("restore") => rep.restore_point = f.get(1).map(|v| v.eq_ignore_ascii_case("true")),
            Some("backup") if f.len() >= 3 => rep.backup = Some((f[1].trim().parse().unwrap_or(0), f[2].trim().to_string())),
            Some("res") if f.len() >= 3 => {
                let idx: usize = f[1].parse().unwrap_or(usize::MAX);
                let code: i64 = f[2].trim().parse().unwrap_or(-1);
                if code == 3010 {
                    rep.reboot = true;
                }
                if let Some(inf) = infs.get(idx) {
                    rep.results.push(LocalResult { inf: inf.clone(), code, detail: f.get(3).unwrap_or(&"").trim().to_string() });
                }
            }
            _ => {}
        }
    }
    rep
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn inventory_lines_parse() {
        let text = "DEV\tPCI\\VEN_10DE&DEV_2786\\4&1\tNVIDIA GeForce RTX 4070\tPCI\\VEN_10DE&DEV_2786&SUBSYS_1\tPCI\\VEN_10DE&CC_030000|PCI\\VEN_10DE&CC_0300\t0\tPCI\\VEN_10DE&DEV_2786&SUBSYS_1\t32.0.15.6094\t2024-08-14\tTrue\toem12.inf\tNVIDIA\r\nDEV\tUSB\\X\tUnknown device\tUSB\\VID_1234\t\t28\t\t\t\t\t\t\r\nBOARD\tASUSTeK COMPUTER INC.\tROG STRIX B550-F GAMING\tSystem manufacturer\tSystem Product Name\r\n";
        let inv = parse_inventory(text);
        assert_eq!(inv.devices.len(), 2);
        let gpu = inv.devices.iter().find(|d| d.name.contains("RTX")).unwrap();
        assert!(gpu.signed && gpu.has_driver());
        assert_eq!(gpu.compat_ids.len(), 2);
        let unk = inv.devices.iter().find(|d| d.name == "Unknown device").unwrap();
        assert!(!unk.has_driver());
        assert_eq!(unk.problem_text(), Some("No driver installed"));
        assert_eq!(inv.board.as_ref().map(|b| b.0.as_str()), Some("ASUSTeK COMPUTER INC."));
        let src = maker_sources(&inv);
        assert!(src.iter().any(|s| s.title == "NVIDIA graphics"));
        assert!(src.iter().any(|s| s.title.starts_with("ASUS ROG STRIX")));
    }
}
