//! Tools > System Restore — Windows' own restore points, like the original's
//! CToolsSystemRestoreCtrl / CSystemRestoreManager: the list comes from Windows' SystemRestore
//! WMI class (RestorePointType, Description, CreationTime), points are removed with
//! SrClient.dll's SRRemoveRestorePoint, new points are made
//! with Checkpoint-Computer, and restoring is done by Windows' own System Restore (rstrui.exe).
//! Windows only shows restore points to administrators, so each action asks for permission
//! (one prompt) unless Flash Cleaner already runs as administrator.
use std::path::PathBuf;

#[derive(Clone, Debug)]
pub struct Point {
    pub seq: u32,
    pub description: String,
    pub kind: String,
    pub created: String,
}

/// Windows' RestorePointType numbers.
fn kind_name(t: &str) -> String {
    match t.trim() {
        "0" => "App install".into(),
        "1" => "App removal".into(),
        "10" => "Driver install".into(),
        "12" => "Settings change".into(),
        "13" => "Cancelled change".into(),
        "" => "System".into(),
        _ => "System".into(),
    }
}

fn dir() -> PathBuf {
    let d = std::env::temp_dir().join("FlashCleaner").join("restore");
    let _ = std::fs::create_dir_all(&d);
    d
}

fn read_text(p: &PathBuf) -> String {
    let Ok(b) = std::fs::read(p) else { return String::new() };
    if b.starts_with(&[0xFF, 0xFE]) {
        let v: Vec<u16> = b[2..].chunks_exact(2).map(|c| u16::from_le_bytes([c[0], c[1]])).collect();
        String::from_utf16_lossy(&v)
    } else {
        String::from_utf8_lossy(b.strip_prefix(&[0xEF, 0xBB, 0xBF]).unwrap_or(&b)).to_string()
    }
}

/// Run a PowerShell script with administrator rights and return what it wrote to `$out`.
fn run_admin(body: &str) -> Result<String, String> {
    let d = dir();
    let out = d.join("out.txt");
    let _ = std::fs::remove_file(&out);
    let script = format!("$out = '{}'\ntry {{\n{body}\n}} catch {{ \"ERR|$($_.Exception.Message)\" | Out-File -Encoding utf8 $out }}\n", out.display());
    let sp = d.join("restore.ps1");
    std::fs::write(&sp, script).map_err(|e| e.to_string())?;
    if !crate::system::run_elevated("powershell", &format!("-NoProfile -ExecutionPolicy Bypass -File \"{}\"", sp.display()), true) {
        return Err("The Windows permission prompt was cancelled.".into());
    }
    let text = read_text(&out);
    if let Some(e) = text.lines().find_map(|l| l.trim().strip_prefix("ERR|")) {
        return Err(e.trim().to_string());
    }
    Ok(text)
}

/// Restore points, newest first.
pub fn list() -> Result<Vec<Point>, String> {
    let text = run_admin(
        "Get-ComputerRestorePoint -ErrorAction Stop | ForEach-Object { [pscustomobject]@{S=$_.SequenceNumber; D=$_.Description; T=$_.RestorePointType; C=$_.ConvertToDateTime($_.CreationTime).ToString('yyyy-MM-dd HH:mm')} } | ConvertTo-Csv -NoTypeInformation | Out-File -Encoding utf8 $out\nif (-not (Test-Path $out)) { 'S' | Out-File -Encoding utf8 $out }",
    )?;
    let mut pts: Vec<Point> = text
        .lines()
        .skip(1)
        .filter_map(|l| {
            let f = crate::system::csv_fields(l.trim());
            (f.len() >= 4).then(|| Point { seq: f[0].parse().unwrap_or(0), description: f[1].clone(), kind: kind_name(&f[2]), created: f[3].clone() })
        })
        .filter(|p| p.seq > 0)
        .collect();
    pts.sort_by(|a, b| b.seq.cmp(&a.seq));
    Ok(pts)
}

/// Make a new restore point. Windows allows one every 24 hours unless told otherwise; that case
/// is reported plainly.
pub fn create(description: &str) -> Result<String, String> {
    let d = description.replace('\'', "''");
    let text = run_admin(&format!(
        "$w = $null; Checkpoint-Computer -Description '{d}' -RestorePointType MODIFY_SETTINGS -WarningVariable w -WarningAction SilentlyContinue -ErrorAction Stop; if ($w) {{ \"WARN|$w\" | Out-File -Encoding utf8 $out }} else {{ 'OK' | Out-File -Encoding utf8 $out }}"
    ))?;
    if let Some(w) = text.lines().find_map(|l| l.trim().strip_prefix("WARN|")) {
        if w.contains("1440") || w.to_lowercase().contains("past") {
            return Err("Windows only makes one restore point every 24 hours, and one was made recently.".into());
        }
        return Err(w.trim().to_string());
    }
    if text.contains("OK") {
        Ok(format!("Restore point \"{description}\" created"))
    } else {
        Err("No result was reported — System Protection may be turned off for the Windows drive.".into())
    }
}

/// Remove restore points by sequence number with SrClient.dll's SRRemoveRestorePoint.
pub fn remove(seqs: &[u32]) -> Result<usize, String> {
    let list = seqs.iter().map(|s| s.to_string()).collect::<Vec<_>>().join(",");
    let text = run_admin(&format!(
        "Add-Type -Namespace FC -Name SR -MemberDefinition '[DllImport(\"SrClient.dll\")] public static extern int SRRemoveRestorePoint(int index);'\n$ok = 0; foreach ($s in @({list})) {{ if ([FC.SR]::SRRemoveRestorePoint($s) -eq 0) {{ $ok++ }} }}\n\"DONE|$ok\" | Out-File -Encoding utf8 $out"
    ))?;
    text.lines().find_map(|l| l.trim().strip_prefix("DONE|")).and_then(|n| n.trim().parse().ok()).ok_or_else(|| "No result was reported".to_string())
}

/// Start a Windows program that needs permission (Start-Process lets Windows show its prompt).
fn start_windows_tool(exe: &'static str) {
    std::thread::spawn(move || {
        crate::system::run_hidden("powershell", &["-NoProfile", "-NonInteractive", "-Command", &format!("try {{ Start-Process '{exe}' }} catch {{ }}")]);
    });
}

/// Windows' own System Restore wizard (it asks for permission itself).
pub fn open_wizard() {
    start_windows_tool("rstrui.exe");
}

/// Windows' System Protection settings (turn protection on, disk space for restore points).
pub fn open_protection_settings() {
    start_windows_tool("SystemPropertiesProtection.exe");
}
