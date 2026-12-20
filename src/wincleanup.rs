//! Tools > Windows Clean-up: the large leftovers of Windows Update, removed with Windows' own
//! tools so nothing is deleted that Windows still needs.
//!
//! * Component store (WinSxS): `DISM /Online /Cleanup-Image /AnalyzeComponentStore` shows what
//!   can be reclaimed; `/StartComponentCleanup` removes superseded update files, and the optional
//!   `/ResetBase` also removes the ability to uninstall updates already installed.
//! * Previous Windows installation (Windows.old) and upgrade leftovers ($Windows.~BT / ~WS):
//!   removed through Disk Clean-up's own handlers ("Previous Installations", "Temporary Setup
//!   Files", "Windows Upgrade Log Files") with `cleanmgr /sagerun`, which is how Microsoft
//!   supports removing them — they are owned by TrustedInstaller and can't simply be deleted.
use std::path::PathBuf;

#[derive(Clone, Debug)]
pub struct OldInstall {
    pub label: &'static str,
    pub path: PathBuf,
    pub bytes: u64,
    /// Some folders couldn't be measured without administrator rights.
    pub partial: bool,
}

#[derive(Clone, Debug, Default)]
pub struct StoreInfo {
    /// "Name : value" lines from DISM, as shown by Windows.
    pub lines: Vec<(String, String)>,
    pub recommended: bool,
}

#[derive(Default)]
pub struct State {
    pub old: Option<Vec<OldInstall>>,
    pub old_loading: bool,
    pub store: Option<Result<StoreInfo, String>>,
    pub analysing: bool,
    pub cleaning: bool,
    pub do_store: bool,
    pub reset_base: bool,
    pub remove_old: bool,
    pub result: Option<(String, bool)>,
    pub init: bool,
}

pub enum Msg {
    Old(Vec<OldInstall>),
    Store(Result<StoreInfo, String>),
    Done(Result<String, String>),
}

fn size_of(dir: &std::path::Path, partial: &mut bool, depth: u32) -> u64 {
    let Ok(rd) = std::fs::read_dir(dir) else {
        *partial = true;
        return 0;
    };
    let mut total = 0;
    for e in rd.flatten() {
        let Ok(ft) = e.file_type() else { continue };
        if ft.is_symlink() {
            continue;
        }
        if ft.is_dir() {
            if depth < 64 {
                total += size_of(&e.path(), partial, depth + 1);
            }
        } else if let Ok(m) = e.metadata() {
            total += m.len();
        }
    }
    total
}

/// Leftover Windows installations and upgrade folders on the Windows drive.
pub fn old_installs() -> Vec<OldInstall> {
    let sys = std::env::var("SystemDrive").unwrap_or_else(|_| "C:".into());
    let root = PathBuf::from(format!("{sys}\\"));
    let mut out = Vec::new();
    for (label, name) in [("Previous Windows installation (Windows.old)", "Windows.old"), ("Windows upgrade files ($Windows.~BT)", "$Windows.~BT"), ("Windows upgrade files ($Windows.~WS)", "$Windows.~WS"), ("Windows upgrade files ($GetCurrent)", "$GetCurrent")] {
        let path = root.join(name);
        if path.is_dir() {
            let mut partial = false;
            let bytes = size_of(&path, &mut partial, 0);
            out.push(OldInstall { label, path, bytes, partial });
        }
    }
    out
}

/// Ask DISM what the component store holds and whether a clean-up is recommended.
pub fn analyse_store() -> Result<StoreInfo, String> {
    let text = crate::system::run_admin_script(
        "fc_dism_analyse",
        "$o = & Dism.exe /Online /Cleanup-Image /AnalyzeComponentStore /English 2>&1 | Out-String\n\"CODE|$LASTEXITCODE\" | Out-File -Encoding utf8 $out\n$o | Out-File -Append -Encoding utf8 $out",
    )?;
    let code: i64 = text.lines().find_map(|l| l.trim().strip_prefix("CODE|").and_then(|c| c.trim().parse().ok())).unwrap_or(-1);
    if code != 0 {
        return Err(format!("DISM couldn't analyse the component store (error {code})."));
    }
    let mut info = StoreInfo::default();
    for line in text.lines() {
        let Some((k, v)) = line.split_once(" : ") else { continue };
        let (k, v) = (k.trim().to_string(), v.trim().to_string());
        if k.is_empty() || k.starts_with("CODE") {
            continue;
        }
        if k.to_lowercase().contains("cleanup recommended") {
            info.recommended = v.to_lowercase().starts_with('y');
        }
        info.lines.push((k, v));
    }
    Ok(info)
}

/// Run the chosen clean-ups with administrator rights. Returns a summary.
pub fn clean(store: bool, reset_base: bool, remove_old: bool) -> Result<String, String> {
    let mut body = String::from("$r = @()\n");
    if remove_old {
        // Disk Clean-up handlers, flagged for run number 4242 and then run silently.
        body += r#"$vc = 'HKLM:\SOFTWARE\Microsoft\Windows\CurrentVersion\Explorer\VolumeCaches'
foreach ($h in @('Previous Installations', 'Temporary Setup Files', 'Windows Upgrade Log Files', 'Setup Log Files')) {
  if (Test-Path "$vc\$h") { New-ItemProperty -Path "$vc\$h" -Name 'StateFlags4242' -Value 2 -PropertyType DWord -Force | Out-Null }
}
Start-Process -FilePath "$env:WINDIR\System32\cleanmgr.exe" -ArgumentList '/sagerun:4242' -Wait
foreach ($h in @('Previous Installations', 'Temporary Setup Files', 'Windows Upgrade Log Files', 'Setup Log Files')) {
  Remove-ItemProperty -Path "$vc\$h" -Name 'StateFlags4242' -ErrorAction SilentlyContinue
}
$left = @()
foreach ($d in @('Windows.old', '$Windows.~BT', '$Windows.~WS')) { if (Test-Path -LiteralPath "$env:SystemDrive\$d") { $left += $d } }
$r += "old|$($left -join ',')"
"#;
    }
    if store {
        let extra = if reset_base { " /ResetBase" } else { "" };
        body += &format!("& Dism.exe /Online /Cleanup-Image /StartComponentCleanup{extra} /Quiet /NoRestart | Out-Null\n$r += \"dism|$LASTEXITCODE\"\n");
    }
    body += "$r | Out-File -Encoding utf8 $out\n";
    let text = crate::system::run_admin_script("fc_wincleanup", &body)?;
    let mut parts = Vec::new();
    let mut ok = true;
    for line in text.lines() {
        let line = line.trim();
        if let Some(left) = line.strip_prefix("old|") {
            if left.trim().is_empty() {
                parts.push("previous Windows installation and upgrade files removed".to_string());
            } else {
                ok = false;
                parts.push(format!("some upgrade folders are still there ({left}) — Windows may still need them for a pending update"));
            }
        } else if let Some(code) = line.strip_prefix("dism|") {
            match code.trim() {
                "0" => parts.push(if reset_base { "component store cleaned (updates can no longer be uninstalled)".into() } else { "component store cleaned".into() }),
                "3010" => parts.push("component store cleaned — restart to finish".into()),
                c => {
                    ok = false;
                    parts.push(format!("component store clean-up stopped (DISM error {c}); a pending update or restart may be blocking it"));
                }
            }
        }
    }
    if parts.is_empty() {
        return Err("Nothing was reported back — the clean-up may have been interrupted.".into());
    }
    let text = parts.join(" · ");
    if ok {
        Ok(text)
    } else {
        Err(text)
    }
}
