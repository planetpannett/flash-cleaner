//! Drive Wiper › Entire Drive: overwrite every sector of the volume directly, the way VeraCrypt
//! wipes a partition (it writes to the device, not through files). Writing through files after a
//! quick format can't reach the areas the new file system reserves for itself, so this writes the
//! raw volume, then formats it so the drive can be used again.
//!
//! Raw writes need administrator rights, so the Drive Wiper starts a second copy of Flash Cleaner
//! with `--raw-wipe` through the Windows permission prompt. The two talk through small files:
//! the wiping copy writes its progress to a status file and stops when a cancel file appears.
use crate::wipe_std::{fill_pass, is_constant, pass_text, WipeMethod, WipeRng};
use std::io::{Seek, SeekFrom, Write};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};

#[cfg(windows)]
mod ffi {
    #[link(name = "kernel32")]
    extern "system" {
        pub fn DeviceIoControl(h: *mut core::ffi::c_void, code: u32, inb: *const core::ffi::c_void, insz: u32, outb: *mut core::ffi::c_void, outsz: u32, ret: *mut u32, ov: *mut core::ffi::c_void) -> i32;
    }
    /// CTL_CODE(FILE_DEVICE_FILE_SYSTEM, 6, METHOD_BUFFERED, FILE_ANY_ACCESS)
    pub const FSCTL_LOCK_VOLUME: u32 = 0x0009_0018;
    /// CTL_CODE(FILE_DEVICE_FILE_SYSTEM, 7, …)
    pub const FSCTL_UNLOCK_VOLUME: u32 = 0x0009_001C;
    /// CTL_CODE(FILE_DEVICE_FILE_SYSTEM, 8, …)
    pub const FSCTL_DISMOUNT_VOLUME: u32 = 0x0009_0020;
    /// CTL_CODE(IOCTL_DISK_BASE, 0x17, METHOD_BUFFERED, FILE_READ_ACCESS)
    pub const IOCTL_DISK_GET_LENGTH_INFO: u32 = 0x0007_405C;
}

#[cfg(windows)]
fn ioctl(f: &std::fs::File, code: u32, out: Option<&mut [u8]>) -> bool {
    use std::os::windows::io::AsRawHandle;
    let mut ret = 0u32;
    let (ptr, len) = match out {
        Some(b) => (b.as_mut_ptr() as *mut core::ffi::c_void, b.len() as u32),
        None => (std::ptr::null_mut(), 0),
    };
    unsafe { ffi::DeviceIoControl(f.as_raw_handle() as _, code, std::ptr::null(), 0, ptr, len, &mut ret, std::ptr::null_mut()) != 0 }
}

fn write_status(path: &Path, text: &str) {
    let tmp = path.with_extension("tmp");
    if std::fs::write(&tmp, text).is_ok() {
        let _ = std::fs::rename(&tmp, path);
    }
}

/// The elevated copy: `--raw-wipe <letter> <method code> <status file> <cancel file> <fs> <ssd 0/1>`.
pub fn child_main(args: &[String]) {
    let get = |i: usize| args.get(i).cloned().unwrap_or_default();
    let letter = get(0).chars().next().unwrap_or('?').to_ascii_uppercase();
    let method = WipeMethod::from_code(get(1).parse().unwrap_or(0));
    let status = PathBuf::from(get(2));
    let cancel = PathBuf::from(get(3));
    let fs = match get(4).as_str() {
        "exFAT" => "exFAT",
        "FAT32" => "FAT32",
        _ => "NTFS",
    };
    let ssd = get(5) == "1";
    write_status(&status, "START");
    let result = wipe_volume(letter, method, &status, &cancel).and_then(|_| {
        write_status(&status, &format!("PROG\t0\t0\t0\t0\tCreating a new empty {fs} file system"));
        format_volume(letter, fs)
    });
    let msg = match result {
        Ok(()) => {
            if ssd {
                write_status(&status, "PROG\t0\t0\t0\t0\tTelling the SSD to erase freed blocks (TRIM)");
                let _ = crate::system::run_hidden("powershell", &["-NoProfile", "-NonInteractive", "-Command", &format!("Optimize-Volume -DriveLetter {letter} -ReTrim")]);
            }
            "DONE\t1\tok".to_string()
        }
        Err(e) => format!("DONE\t0\t{}", e.replace(['\t', '\n', '\r'], " ")),
    };
    write_status(&status, &msg);
}

fn format_volume(letter: char, fs: &str) -> Result<(), String> {
    let out = crate::system::run_hidden("cmd", &["/c", &format!("format {letter}: /FS:{fs} /Q /V:Wiped /Y")]).unwrap_or_default();
    // format prints its own success text; check the volume is readable again instead.
    std::thread::sleep(std::time::Duration::from_secs(2));
    if Path::new(&format!("{letter}:\\")).exists() {
        Ok(())
    } else {
        Err(format!("wiped, but formatting didn't finish — format the drive in File Explorer ({})", out.lines().map(|l| l.trim()).filter(|l| !l.is_empty()).last().unwrap_or("no details")))
    }
}

#[cfg(windows)]
fn wipe_volume(letter: char, method: WipeMethod, status: &Path, cancel: &Path) -> Result<(), String> {
    use std::os::windows::fs::OpenOptionsExt;
    let device = format!(r"\\.\{letter}:");
    let mut f = std::fs::OpenOptions::new().read(true).write(true).share_mode(3).open(&device).map_err(|e| format!("can't open the drive ({e})"))?;
    // Lock the volume; if something has files open, dismount it (closes them) and lock again.
    if !ioctl(&f, ffi::FSCTL_LOCK_VOLUME, None) {
        if !ioctl(&f, ffi::FSCTL_DISMOUNT_VOLUME, None) || !ioctl(&f, ffi::FSCTL_LOCK_VOLUME, None) {
            return Err("the drive is in use — close programs and windows using it and try again".into());
        }
    } else {
        let _ = ioctl(&f, ffi::FSCTL_DISMOUNT_VOLUME, None);
    }
    let mut len_buf = [0u8; 8];
    if !ioctl(&f, ffi::IOCTL_DISK_GET_LENGTH_INFO, Some(&mut len_buf)) {
        let _ = ioctl(&f, ffi::FSCTL_UNLOCK_VOLUME, None);
        return Err("couldn't read the drive's size".into());
    }
    let total = u64::from_le_bytes(len_buf);
    let pattern = method.pattern();
    let passes = pattern.len();
    let mut rng = WipeRng::new();
    let mut buf = vec![0u8; 4 * 1024 * 1024];
    let mut last_report = std::time::Instant::now();
    let result = (|| -> Result<(), String> {
        for (i, pass) in pattern.iter().copied().enumerate() {
            f.seek(SeekFrom::Start(0)).map_err(|e| e.to_string())?;
            let what = pass_text(pass, &rng);
            fill_pass(&mut buf, pass, 0, &mut rng);
            let mut done = 0u64;
            while done < total {
                if cancel.exists() {
                    return Err("cancelled — the drive is only partly wiped; format it before use".into());
                }
                let n = (total - done).min(buf.len() as u64) as usize;
                if !is_constant(pass) {
                    fill_pass(&mut buf[..n], pass, done, &mut rng);
                }
                f.write_all(&buf[..n]).map_err(|e| format!("write failed at {} MB ({e})", done / 1_048_576))?;
                done += n as u64;
                if last_report.elapsed().as_millis() > 400 {
                    last_report = std::time::Instant::now();
                    write_status(status, &format!("PROG\t{}\t{}\t{}\t{}\tWiping the whole drive ({what})", i + 1, passes, i as u64 * total + done, total * passes as u64));
                }
            }
            f.flush().map_err(|e| e.to_string())?;
            let _ = f.sync_all();
        }
        Ok(())
    })();
    let _ = ioctl(&f, ffi::FSCTL_UNLOCK_VOLUME, None);
    drop(f);
    result
}

#[cfg(not(windows))]
fn wipe_volume(_letter: char, _method: WipeMethod, _status: &Path, _cancel: &Path) -> Result<(), String> {
    Err("only on Windows".into())
}

/// Run an entire-drive wipe through the elevated copy, mirroring its progress into `status`.
pub fn run(d: &crate::wiper::DriveInfo, method: WipeMethod, ssd: bool, status: &crate::wiper::Shared, cancel: &AtomicBool) -> Result<(), String> {
    if d.protected {
        return Err("This drive holds Windows or Flash Cleaner and can't be wiped completely.".into());
    }
    let dir = crate::system::work_dir("").map_err(|e| format!("Nothing was wiped — couldn't make a work folder ({e})."))?;
    let status_file = dir.join(format!("rawwipe_{}.txt", d.letter));
    let cancel_file = dir.join(format!("rawwipe_{}.cancel", d.letter));
    let _ = std::fs::remove_file(&status_file);
    let _ = std::fs::remove_file(&cancel_file);
    let exe = std::env::current_exe().map_err(|e| e.to_string())?;
    let fs = if ["NTFS", "exFAT", "FAT32"].contains(&d.fs.as_str()) { d.fs.clone() } else { "NTFS".into() };
    let arglist = format!("--raw-wipe {} {} \"{}\" \"{}\" {} {}", d.letter, method.code(), status_file.display(), cancel_file.display(), fs, if ssd { 1 } else { 0 });
    let started = crate::system::run_elevated(&exe.display().to_string(), &arglist, false);
    if !started {
        return Err("Nothing was wiped — the permission prompt was cancelled.".into());
    }
    let set = |f: &dyn Fn(&mut crate::wiper::WipeStatus)| {
        if let Ok(mut s) = status.lock() {
            f(&mut s);
        }
    };
    set(&|s| {
        s.drive = d.letter;
        s.passes = method.passes();
        s.phase = "Starting".into();
        s.done = 0;
        s.total = 0;
        s.started = Some(std::time::Instant::now());
    });
    let mut last_change = std::time::Instant::now();
    let mut last_text = String::new();
    loop {
        std::thread::sleep(std::time::Duration::from_millis(500));
        if cancel.load(Ordering::Relaxed) && !cancel_file.exists() {
            let _ = std::fs::write(&cancel_file, "cancel");
        }
        let text = std::fs::read_to_string(&status_file).unwrap_or_default();
        if text != last_text {
            last_text = text.clone();
            last_change = std::time::Instant::now();
        } else if last_change.elapsed().as_secs() > 180 {
            return Err("the wiping process stopped responding".into());
        }
        let f: Vec<&str> = text.trim().split('\t').collect();
        match f.first().copied() {
            Some("DONE") => {
                let _ = std::fs::remove_file(&status_file);
                let _ = std::fs::remove_file(&cancel_file);
                return if f.get(1) == Some(&"1") { Ok(()) } else { Err(f.get(2).unwrap_or(&"failed").to_string()) };
            }
            Some("PROG") if f.len() >= 6 => {
                let (pass, passes, done, total) = (f[1].parse().unwrap_or(0), f[2].parse().unwrap_or(0), f[3].parse().unwrap_or(0), f[4].parse().unwrap_or(0));
                let phase = f[5].to_string();
                set(&|s| {
                    if passes > 0 {
                        s.pass = pass;
                        s.passes = passes;
                        s.done = done;
                        s.total = total;
                    } else {
                        s.total = 0;
                    }
                    s.phase = phase.clone();
                });
            }
            _ => {}
        }
    }
}
