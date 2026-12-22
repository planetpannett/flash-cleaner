//! Drive Wiper (Tools): wipe a drive's free space, or the entire drive, with the same four
//! security levels as the original (passes 1 / 3 / 7 / 35). Like the original's
//! CWipeManager ("Wiping Free Space for drive" then "Wiping MFT for drive"), a free-space wipe
//! can also fill the file table's free records (WipeMFTFreeSpace, default on).
use std::io::Write;
use std::path::PathBuf;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};

#[derive(Clone, Debug)]
pub struct DriveInfo {
    pub letter: char,
    pub label: String,
    pub fs: String,
    pub kind: &'static str,
    pub total: u64,
    pub free: u64,
    /// The Windows drive or the drive this app runs from: never offered for an entire wipe.
    pub protected: bool,
}

fn wide(s: &str) -> Vec<u16> {
    s.encode_utf16().chain(std::iter::once(0)).collect()
}

pub fn drives() -> Vec<DriveInfo> {
    use windows_sys::Win32::Storage::FileSystem::{GetDiskFreeSpaceExW, GetDriveTypeW, GetLogicalDrives, GetVolumeInformationW};
    let mask = unsafe { GetLogicalDrives() };
    let system = std::env::var("SystemDrive").unwrap_or_else(|_| "C:".into()).chars().next().unwrap_or('C').to_ascii_uppercase();
    let exe_drive = std::env::current_exe().ok().and_then(|p| p.to_string_lossy().chars().next()).map(|c| c.to_ascii_uppercase()).unwrap_or(system);
    let mut out = Vec::new();
    for i in 0..26u32 {
        if mask & (1 << i) == 0 {
            continue;
        }
        let letter = (b'A' + i as u8) as char;
        let root = wide(&format!("{letter}:\\"));
        let kind = match unsafe { GetDriveTypeW(root.as_ptr()) } {
            2 => "Removable",
            3 => "Fixed",
            _ => continue, // skip network, CD/DVD and RAM drives
        };
        let (mut avail, mut total, mut free) = (0u64, 0u64, 0u64);
        if unsafe { GetDiskFreeSpaceExW(root.as_ptr(), &mut avail, &mut total, &mut free) } == 0 {
            continue; // e.g. card reader with no card
        }
        let mut label = vec![0u16; 261];
        let mut fs = vec![0u16; 261];
        unsafe {
            GetVolumeInformationW(root.as_ptr(), label.as_mut_ptr(), 261, std::ptr::null_mut(), std::ptr::null_mut(), std::ptr::null_mut(), fs.as_mut_ptr(), 261);
        }
        let s = |v: &[u16]| String::from_utf16_lossy(&v[..v.iter().position(|c| *c == 0).unwrap_or(0)]);
        out.push(DriveInfo { letter, label: s(&label), fs: s(&fs), kind, total, free: avail, protected: letter == system || letter == exe_drive });
    }
    out
}

/// Live progress shared with the window.
#[derive(Clone, Debug, Default)]
pub struct WipeStatus {
    pub running: bool,
    pub drive: char,
    pub pass: u32,
    pub passes: u32,
    pub phase: String,
    pub done: u64,
    pub total: u64,
    /// Finished: (message, success)
    pub result: Option<(String, bool)>,
    /// When the current drive's wipe started (for the time-remaining estimate).
    pub started: Option<std::time::Instant>,
}

/// Time-remaining text, following the original's wipe progress formatter:
/// days = s / 86400, hours = s / 3600 − days·24, minutes, seconds. Shown parts:
/// days ≥ 1 → days, hours, minutes (+ seconds when non-zero); else hours ≥ 1 → hours, minutes
/// (+ seconds); else minutes ≥ 1 → minutes (+ seconds); else seconds. A unit is singular when
/// its value is below 2 (the original picks string ids 0x150/0x151, 0x149/0x14A, 0x14B/0x14C,
/// 0x14D/0x14E by "value < 2").
pub fn format_remaining(total_secs: u64) -> String {
    let days = total_secs / 86_400;
    let hours = total_secs / 3_600 - days * 24;
    let minutes = total_secs / 60 - (total_secs / 3_600) * 60;
    let seconds = total_secs - (total_secs / 60) * 60;
    let unit = |n: u64, one: &str, many: &str| format!("{n} {}", if n < 2 { one } else { many });
    let mut parts = Vec::new();
    if days >= 1 {
        parts.push(unit(days, "day", "days"));
        parts.push(unit(hours, "hour", "hours"));
        parts.push(unit(minutes, "minute", "minutes"));
    } else if hours >= 1 {
        parts.push(unit(hours, "hour", "hours"));
        parts.push(unit(minutes, "minute", "minutes"));
    } else if minutes >= 1 {
        parts.push(unit(minutes, "minute", "minutes"));
    }
    if seconds >= 1 || parts.is_empty() {
        parts.push(unit(seconds, "second", "seconds"));
    }
    parts.join(" ")
}

pub type Shared = Arc<Mutex<WipeStatus>>;

fn set(status: &Shared, f: impl FnOnce(&mut WipeStatus)) {
    if let Ok(mut s) = status.lock() {
        f(&mut s);
    }
}


/// Overwrite a drive's free space with every pass of `method` (its published pattern, in order),
/// then (optionally) the file table's free records.
pub fn wipe_free_space(letter: char, method: crate::settings::WipeMethod, wipe_mft: bool, status: &Shared, cancel: &AtomicBool) -> Result<u64, String> {
    use crate::settings::fill_pass;
    let pattern = method.pattern();
    let passes = pattern.len() as u32;
    let dir = PathBuf::from(format!("{letter}:\\FlashCleanerWipe"));
    std::fs::create_dir_all(&dir).map_err(|e| format!("can't write to {letter}: ({e})"))?;
    let free_at_start = drives().into_iter().find(|d| d.letter == letter).map(|d| d.free).unwrap_or(0);
    set(status, |s| {
        s.drive = letter;
        s.passes = passes;
        s.total = free_at_start.saturating_mul(passes as u64);
        s.done = 0;
        s.started = Some(std::time::Instant::now());
    });
    // Secure random data and the DoD 7-pass random bytes, fresh for this wipe (as VeraCrypt).
    let mut seed = crate::settings::WipeRng::new();
    let mut buf = vec![0u8; 4 * 1024 * 1024];
    let mut written_total = 0u64;
    let result = (|| -> Result<(), String> {
        for (pass, kind) in pattern.iter().copied().enumerate() {
            let pass = pass as u32;
            let what = crate::wipe_std::pass_text(kind, &seed);
            set(status, |s| {
                s.pass = pass + 1;
                s.phase = format!("Wiping free space ({what})");
            });
            let path = dir.join(format!("wipe_{pass}.tmp"));
            let mut f = std::fs::OpenOptions::new().create(true).write(true).truncate(true).open(&path).map_err(|e| e.to_string())?;
            let mut offset = 0u64;
            fill_pass(&mut buf, kind, offset, &mut seed);
            let mut chunk = buf.len();
            loop {
                if cancel.load(Ordering::Relaxed) {
                    drop(f);
                    let _ = std::fs::remove_file(&path);
                    return Err("cancelled".into());
                }
                // Random data is fresh for every block; three-byte patterns stay aligned.
                if !crate::wipe_std::is_constant(kind) {
                    fill_pass(&mut buf[..chunk], kind, offset, &mut seed);
                }
                match f.write_all(&buf[..chunk]) {
                    Ok(()) => {
                        written_total += chunk as u64;
                        offset += chunk as u64;
                        set(status, |s| s.done += chunk as u64);
                    }
                    // Disk full: finish the last bit with smaller blocks, then stop.
                    Err(_) if chunk > 4096 => chunk /= 4,
                    Err(_) => break,
                }
            }
            let _ = f.sync_all();
            let last = pass + 1 == passes;
            if last && wipe_mft && !cancel.load(Ordering::Relaxed) {
                // While the disk is full, small files land in the file table's free records.
                set(status, |s| s.phase = "Wiping file table free space".into());
                let mft = dir.join("mft");
                let _ = std::fs::create_dir_all(&mft);
                let mut rec = [0u8; 512];
                for n in 0..100_000u32 {
                    if cancel.load(Ordering::Relaxed) {
                        break;
                    }
                    fill_pass(&mut rec, kind, 0, &mut seed);
                    if std::fs::write(mft.join(format!("{n:06}")), rec).is_err() {
                        break;
                    }
                }
                let _ = std::fs::remove_dir_all(&mft);
            }
            drop(f);
            let _ = std::fs::remove_file(&path);
        }
        Ok(())
    })();
    let _ = std::fs::remove_dir_all(&dir);
    result.map(|_| written_total)
}

/// Erase an entire (non-Windows) drive, step 1: Windows' own quick format removes every file
/// (needs administrator rights — one permission prompt). Step 2 is done by the caller: the whole,
/// now empty, drive is overwritten with every pass of the chosen method (`wipe_free_space`), so
/// the method's real patterns are used rather than format's zeros + random.
pub fn wipe_entire_drive(d: &DriveInfo) -> Result<(), String> {
    if d.protected {
        return Err("This drive holds Windows or Flash Cleaner and can't be wiped completely.".into());
    }
    let dir = crate::system::work_dir("").map_err(|e| format!("Nothing was wiped — couldn't make a work folder ({e})."))?;
    let out = dir.join("format_result.txt");
    let _ = std::fs::remove_file(&out);
    let fs = if ["NTFS", "exFAT", "FAT32"].contains(&d.fs.as_str()) { d.fs.clone() } else { "NTFS".into() };
    // format asks for the current label when the drive has one; answer it from a pipe.
    let label = d.label.replace(['"', '&', '|', '<', '>', '^'], "");
    let cmd = format!(
        "echo {}| format {}: /FS:{} /Q /V:Wiped /Y > \"{}\" 2>&1 & echo EXIT !errorlevel! >> \"{}\"",
        if label.is_empty() { String::new() } else { label },
        d.letter,
        fs,
        out.display(),
        out.display()
    );
    let _ = crate::system::run_elevated("cmd", &format!("/v:on /c {cmd}"), true);
    let text = std::fs::read_to_string(&out).unwrap_or_default();
    if text.is_empty() {
        return Err("Nothing was wiped — the permission prompt was cancelled.".into());
    }
    if text.contains("EXIT 0") {
        Ok(())
    } else {
        let last = text.lines().map(|l| l.trim()).filter(|l| !l.is_empty() && !l.starts_with("EXIT")).last().unwrap_or("format failed").to_string();
        Err(last)
    }
}

#[cfg(test)]
mod tests {
    use super::format_remaining;
    #[test]
    fn remaining_text_follows_original_rule() {
        assert_eq!(format_remaining(45), "45 seconds");
        assert_eq!(format_remaining(1), "1 second");
        assert_eq!(format_remaining(120), "2 minutes");
        assert_eq!(format_remaining(61), "1 minute 1 second");
        assert_eq!(format_remaining(3_600 + 120), "1 hour 2 minutes");
        assert_eq!(format_remaining(2 * 86_400 + 3 * 3_600 + 4 * 60 + 5), "2 days 3 hours 4 minutes 5 seconds");
    }
}