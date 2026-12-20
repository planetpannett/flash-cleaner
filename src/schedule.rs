//! Scheduled cleaning through Windows Task Scheduler (like the Android version's daily/weekly
//! schedule). The task runs `flash-cleaner.exe --auto-clean`, which cleans the items ticked in
//! Custom Clean without opening a window, skips browsers that are open (their files are locked),
//! and writes the result to the clean history.
use crate::settings::Settings;

const TASK_PATH: &str = r"\Flash Cleaner\";
const TASK_NAME: &str = "Scheduled Clean";
pub const DAYS: [&str; 7] = ["Monday", "Tuesday", "Wednesday", "Thursday", "Friday", "Saturday", "Sunday"];

/// Create, change or remove the scheduled task to match the settings. Returns the next run time.
pub fn apply(s: &Settings) -> Result<Option<String>, String> {
    let exe = std::env::current_exe().map_err(|e| e.to_string())?;
    let q = |t: &str| t.replace('\'', "''");
    let script = if s.schedule == 0 {
        format!("Unregister-ScheduledTask -TaskPath '{TASK_PATH}' -TaskName '{TASK_NAME}' -Confirm:$false -ErrorAction SilentlyContinue; 'OK'")
    } else {
        let at = format!("{:02}:{:02}", s.schedule_hour, s.schedule_min);
        let trigger = if s.schedule == 1 {
            format!("New-ScheduledTaskTrigger -Daily -At '{at}'")
        } else {
            format!("New-ScheduledTaskTrigger -Weekly -DaysOfWeek {} -At '{at}'", DAYS[(s.schedule_day as usize).min(6)])
        };
        // Highest privileges: Flash Cleaner needs administrator rights to start (and can then
        // remove files in use at restart). Registering such a task needs administrator rights,
        // which Flash Cleaner has.
        let level = if crate::system::is_admin() { "Highest" } else { "Limited" };
        format!(
            "$ErrorActionPreference = 'Stop'
$a = New-ScheduledTaskAction -Execute '{exe}' -Argument '--auto-clean'
$t = {trigger}
$st = New-ScheduledTaskSettingsSet -StartWhenAvailable -DontStopIfGoingOnBatteries -ExecutionTimeLimit (New-TimeSpan -Hours 2)
$p = New-ScheduledTaskPrincipal -UserId ([System.Security.Principal.WindowsIdentity]::GetCurrent().Name) -LogonType Interactive -RunLevel {level}
Register-ScheduledTask -TaskPath '{TASK_PATH}' -TaskName '{TASK_NAME}' -Action $a -Trigger $t -Settings $st -Principal $p -Description 'Cleans the items ticked in Flash Cleaner Custom Clean.' -Force | Out-Null
'OK'",
            exe = q(&exe.to_string_lossy()),
        )
    };
    let out = crate::system::run_hidden("powershell", &["-NoProfile", "-NonInteractive", "-Command", &script]).unwrap_or_default();
    if !out.contains("OK") {
        let msg = out.lines().map(|l| l.trim()).find(|l| !l.is_empty()).unwrap_or("Task Scheduler didn't accept the schedule").to_string();
        return Err(msg);
    }
    Ok(next_run())
}

/// Flash Cleaner now always runs as administrator, and Windows won't start a program that needs
/// administrator rights from a task made without them. A schedule set up by an older version
/// (run level "Limited") is made again with highest privileges; nothing happens otherwise.
pub fn refresh_if_limited(s: &Settings) {
    if s.schedule == 0 || !crate::system::is_admin() {
        return;
    }
    let tn = format!("{TASK_PATH}{TASK_NAME}");
    let Some(xml) = crate::system::run_hidden("schtasks", &["/Query", "/TN", &tn, "/XML"]) else { return };
    let xml = xml.replace('\0', "");
    if xml.contains("<Task") && !xml.contains("HighestAvailable") {
        let _ = apply(s);
    }
}

/// Next run of the scheduled clean, or None when there is no schedule.
pub fn next_run() -> Option<String> {
    let script = format!(
        "$i = Get-ScheduledTaskInfo -TaskPath '{TASK_PATH}' -TaskName '{TASK_NAME}' -ErrorAction SilentlyContinue; if ($i) {{ 'NEXT|' + $(if ($i.NextRunTime) {{ $i.NextRunTime.ToString('yyyy-MM-dd HH:mm') }} else {{ '' }}) + '|' + $(if ($i.LastRunTime -and $i.LastRunTime.Year -gt 2000) {{ $i.LastRunTime.ToString('yyyy-MM-dd HH:mm') }} else {{ '' }}) }}"
    );
    let out = crate::system::run_hidden("powershell", &["-NoProfile", "-NonInteractive", "-Command", &script])?;
    let line = out.lines().find_map(|l| l.trim().strip_prefix("NEXT|").map(|s| s.to_string()))?;
    let (next, last) = line.split_once('|').unwrap_or((line.as_str(), ""));
    let mut text = if next.is_empty() { "scheduled".to_string() } else { format!("next clean {next}") };
    if !last.is_empty() {
        text += &format!(" · last ran {last}");
    }
    Some(text)
}

/// `flash-cleaner.exe --auto-clean`: clean the ticked Custom Clean items with no window.
pub fn run_auto_clean() {
    let settings = Settings::load();
    let mut rules = crate::rules::catalogue();
    rules.extend(crate::rules::custom_rule(&settings.includes));
    let mut sel: Vec<usize> = (0..rules.len()).filter(|i| *settings.checked.get(&rules[*i].key).unwrap_or(&rules[*i].default_on)).collect();
    // Never close the person's browsers unasked: their items wait for the next run instead.
    let open = crate::browsers::running_for(&rules, &sel);
    let open_names: Vec<String> = open.iter().map(|b| b.name.clone()).collect();
    if !open_names.is_empty() {
        sel.retain(|i| !open_names.iter().any(|n| rules[*i].group == *n));
    }
    let mut cleaned = Vec::new();
    for i in sel {
        let found = crate::rules::analyse(&rules[i], &settings);
        cleaned.push((i, crate::rules::clean(&rules[i], &found, &settings)));
    }
    let source = if open_names.is_empty() { "Scheduled clean".to_string() } else { format!("Scheduled clean ({} open — skipped)", open_names.join(", ")) };
    crate::history::append(&crate::history::entry(&source, &rules, &cleaned));
}
