//! Repair Windows (Tools, person's request — not a feature of the original):
//! `DISM /Online /Cleanup-Image /RestoreHealth` repairs Windows' component store, then
//! `sfc /scannow` checks and repairs protected system files from it. Both need administrator
//! rights, so they run in one elevated, hidden console (one permission prompt) while the app
//! follows their output in a log file.
use std::path::PathBuf;
use std::sync::{Arc, Mutex};

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Job {
    Both,
    Sfc,
    Dism,
}

#[derive(Clone, Debug, Default)]
pub struct RepairStatus {
    pub running: bool,
    pub step: String,
    pub percent: Option<f32>,
    pub last_line: String,
    /// Finished: (headline, details, success)
    pub result: Option<(String, Vec<String>, bool)>,
}

pub type Shared = Arc<Mutex<RepairStatus>>;

fn log_dir() -> std::io::Result<PathBuf> {
    crate::system::work_dir("")
}

/// sfc writes UTF-16 when redirected, DISM writes the console code page: handle both.
fn read_log(path: &PathBuf) -> String {
    let Ok(bytes) = std::fs::read(path) else { return String::new() };
    let zeros = bytes.iter().skip(1).step_by(2).take(400).filter(|b| **b == 0).count();
    let text = if zeros > 50 {
        let start = if bytes.starts_with(&[0xFF, 0xFE]) { 2 } else { 0 };
        let v: Vec<u16> = bytes[start..].chunks_exact(2).map(|c| u16::from_le_bytes([c[0], c[1]])).collect();
        String::from_utf16_lossy(&v)
    } else {
        String::from_utf8_lossy(&bytes).to_string()
    };
    text.replace('\0', "")
}

/// Latest percentage shown in the tool's progress text ("[== 45.3% ==]" or "Verification 45% complete").
fn last_percent(text: &str) -> Option<f32> {
    let i = text.rfind('%')?;
    let head = &text[..i];
    let start = head.rfind(|c: char| !(c.is_ascii_digit() || c == '.')).map(|j| j + 1).unwrap_or(0);
    head[start..].parse::<f32>().ok().filter(|p| (0.0..=100.0).contains(p))
}

fn last_line(text: &str) -> String {
    text.split(['\r', '\n'])
        .map(|l| l.trim())
        .filter(|l| !l.is_empty() && !l.starts_with("STEP") && !l.starts_with("EXIT"))
        .last()
        .unwrap_or("")
        .chars()
        .take(160)
        .collect()
}

fn sfc_verdict(text: &str) -> (String, bool) {
    let t = text.to_lowercase();
    if t.contains("did not find any integrity violations") {
        ("System File Checker: no problems found".into(), true)
    } else if t.contains("successfully repaired") {
        ("System File Checker: damaged files were found and repaired (restart to finish)".into(), true)
    } else if t.contains("unable to fix") {
        ("System File Checker: some damaged files couldn't be repaired — see CBS.log".into(), false)
    } else if t.contains("could not perform") || t.contains("pending") {
        ("System File Checker couldn't run — restart the PC and try again".into(), false)
    } else {
        ("System File Checker finished (see the log for details)".into(), !t.contains("error"))
    }
}

fn dism_verdict(text: &str, exit_ok: bool) -> (String, bool) {
    let t = text.to_lowercase();
    if t.contains("restore operation completed successfully") || (exit_ok && t.contains("operation completed successfully")) {
        ("DISM: Windows image is healthy / repaired".into(), true)
    } else if t.contains("source files could not be found") {
        ("DISM couldn't download repair files — check your internet connection".into(), false)
    } else {
        (format!("DISM finished with an error: {}", last_line(text)), false)
    }
}

pub fn start(job: Job, status: Shared, ctx: eframe::egui::Context) {
    if let Ok(mut s) = status.lock() {
        *s = RepairStatus { running: true, step: "Waiting for permission…".into(), ..Default::default() };
    }
    std::thread::spawn(move || {
        let dir = match log_dir() {
            Ok(d) => d,
            Err(e) => {
                if let Ok(mut s) = status.lock() {
                    s.running = false;
                    s.result = Some((format!("Nothing was run — couldn't make a work folder ({e})."), vec![], false));
                }
                ctx.request_repaint();
                return;
            }
        };
        let dism_log = dir.join("repair_dism.txt");
        let sfc_log = dir.join("repair_sfc.txt");
        let done = dir.join("repair_done.txt");
        for f in [&dism_log, &sfc_log, &done] {
            let _ = std::fs::remove_file(f);
        }
        let mut parts = Vec::new();
        if job != Job::Sfc {
            parts.push(format!("DISM /Online /Cleanup-Image /RestoreHealth > \"{}\" 2>&1 & echo EXIT !errorlevel! >> \"{}\"", dism_log.display(), dism_log.display()));
        }
        if job != Job::Dism {
            parts.push(format!("sfc /scannow > \"{}\" 2>&1", sfc_log.display()));
        }
        parts.push(format!("echo done > \"{}\"", done.display()));
        let cmd = parts.join(" & ");
        // Start elevated without waiting, so the app can follow the logs while the tools run.
        let started = crate::system::run_elevated("cmd", &format!("/v:on /c {cmd}"), false);
        if !started {
            if let Ok(mut s) = status.lock() {
                s.running = false;
                s.result = Some(("Nothing was run — the permission prompt was cancelled.".into(), vec![], false));
            }
            ctx.request_repaint();
            return;
        }
        // Follow progress until the elevated console writes its "done" marker (max 3 hours).
        let started_at = std::time::Instant::now();
        while !done.exists() && started_at.elapsed().as_secs() < 3 * 3600 {
            std::thread::sleep(std::time::Duration::from_millis(700));
            let (step, text) = if sfc_log.exists() { ("Checking system files (SFC)…", read_log(&sfc_log)) } else if dism_log.exists() { ("Repairing the Windows image (DISM)…", read_log(&dism_log)) } else { ("Starting…", String::new()) };
            if let Ok(mut s) = status.lock() {
                s.step = step.into();
                s.percent = last_percent(&text);
                s.last_line = last_line(&text);
            }
            ctx.request_repaint();
        }
        let mut details = Vec::new();
        let mut ok = true;
        if job != Job::Sfc {
            let t = read_log(&dism_log);
            let (msg, good) = dism_verdict(&t, t.contains("EXIT 0"));
            ok &= good;
            details.push(msg);
        }
        if job != Job::Dism {
            let (msg, good) = sfc_verdict(&read_log(&sfc_log));
            ok &= good;
            details.push(msg);
        }
        if let Ok(mut s) = status.lock() {
            s.running = false;
            s.percent = None;
            let head = if !done.exists() { "Repair stopped before it finished".to_string() } else if ok { "Repair complete".to_string() } else { "Repair finished with problems".to_string() };
            s.result = Some((head, details, ok && done.exists()));
        }
        ctx.request_repaint();
    });
}
