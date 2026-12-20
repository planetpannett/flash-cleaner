//! Options > Cookies: which sites have cookies on this PC, and cleaning that keeps chosen sites.
//! Browsers keep cookies in SQLite databases: Chromium browsers in `<profile>\Network\Cookies`
//! (table `cookies`, column `host_key`), Firefox in `cookies.sqlite` (table `moz_cookies`,
//! column `host`). Only site names are read — never cookie values.
use std::collections::BTreeMap;
use std::path::{Path, PathBuf};

/// The original's intelligent cookie scan list ("LatestICS"): sign-in
/// sites whose cookies keep you logged in. The maker's own domains in that list are left out.
pub const ICS_SITES: [&str; 15] = [
    "google.com",
    "accounts.google.com",
    "mail.google.com",
    "yahoo.com",
    "mail.yahoo.com",
    "aol.com",
    "login.live.com",
    "facebook.com",
    "twitter.com",
    "services.adobe.com",
    "auth.me.com",
    "fastmail.fm",
    "mail.lycos.com",
    "webmail.earthlink.net",
    "mail.netscape.com",
];

#[derive(Clone, Debug)]
pub struct Site {
    pub host: String,
    pub count: u32,
    pub browsers: Vec<String>,
}

/// Every cookie database: (browser name, path, is_firefox).
pub fn databases() -> Vec<(String, PathBuf, bool)> {
    let local = PathBuf::from(std::env::var_os("LOCALAPPDATA").unwrap_or_default());
    let roaming = PathBuf::from(std::env::var_os("APPDATA").unwrap_or_default());
    let mut out = Vec::new();
    let chromium = [
        ("Microsoft Edge", local.join(r"Microsoft\Edge\User Data")),
        ("Google Chrome", local.join(r"Google\Chrome\User Data")),
        ("Brave", local.join(r"BraveSoftware\Brave-Browser\User Data")),
        ("Vivaldi", local.join(r"Vivaldi\User Data")),
    ];
    for (name, ud) in chromium {
        let Ok(rd) = std::fs::read_dir(&ud) else { continue };
        for e in rd.flatten() {
            let n = e.file_name().to_string_lossy().to_string();
            if n == "Default" || n.starts_with("Profile ") {
                for p in [e.path().join("Network").join("Cookies"), e.path().join("Cookies")] {
                    if p.is_file() {
                        out.push((name.to_string(), p, false));
                    }
                }
            }
        }
    }
    let opera = roaming.join(r"Opera Software\Opera Stable\Network\Cookies");
    if opera.is_file() {
        out.push(("Opera".into(), opera, false));
    }
    if let Ok(rd) = std::fs::read_dir(roaming.join(r"Mozilla\Firefox\Profiles")) {
        for e in rd.flatten() {
            let p = e.path().join("cookies.sqlite");
            if p.is_file() {
                out.push(("Firefox".into(), p, true));
            }
        }
    }
    out
}

/// Read host names from one database. A copy is read so an open browser isn't disturbed.
fn hosts(db: &Path, firefox: bool) -> Result<Vec<String>, String> {
    let tmp = std::env::temp_dir().join("FlashCleaner").join("cookies_read.sqlite");
    let _ = std::fs::create_dir_all(tmp.parent().unwrap_or(Path::new(".")));
    std::fs::copy(db, &tmp).map_err(|_| "in use — close the browser to see its cookies".to_string())?;
    let conn = rusqlite::Connection::open_with_flags(&tmp, rusqlite::OpenFlags::SQLITE_OPEN_READ_ONLY).map_err(|e| e.to_string())?;
    let sql = if firefox { "SELECT host FROM moz_cookies" } else { "SELECT host_key FROM cookies" };
    let mut stmt = conn.prepare(sql).map_err(|e| e.to_string())?;
    let rows = stmt.query_map([], |r| r.get::<_, String>(0)).map_err(|e| e.to_string())?;
    let out = rows.flatten().map(|h| h.trim_start_matches('.').to_lowercase()).collect();
    drop(stmt);
    drop(conn);
    let _ = std::fs::remove_file(&tmp);
    Ok(out)
}

/// All sites with cookies, grouped by host, plus browsers that couldn't be read.
pub fn sites() -> (Vec<Site>, Vec<String>) {
    let mut map: BTreeMap<String, Site> = BTreeMap::new();
    let mut problems = Vec::new();
    for (browser, db, ff) in databases() {
        match hosts(&db, ff) {
            Ok(hs) => {
                for h in hs {
                    let host = h.strip_prefix("www.").unwrap_or(&h).to_string();
                    let s = map.entry(host.clone()).or_insert(Site { host, count: 0, browsers: vec![] });
                    s.count += 1;
                    if !s.browsers.contains(&browser) {
                        s.browsers.push(browser.clone());
                    }
                }
            }
            Err(e) => {
                let msg = format!("{browser}: {e}");
                if !problems.contains(&msg) {
                    problems.push(msg);
                }
            }
        }
    }
    (map.into_values().collect(), problems)
}

/// Remove every cookie except the kept sites' from one database (the browser must be closed).
/// Returns how many cookies were removed.
pub fn delete_except(db: &Path, firefox: bool, keep: &[String]) -> Result<u64, String> {
    let conn = rusqlite::Connection::open(db).map_err(|e| e.to_string())?;
    conn.busy_timeout(std::time::Duration::from_secs(2)).ok();
    let (table, col) = if firefox { ("moz_cookies", "host") } else { ("cookies", "host_key") };
    let mut stmt = conn.prepare(&format!("SELECT rowid, {col} FROM {table}")).map_err(|e| e.to_string())?;
    let rows: Vec<(i64, String)> = stmt.query_map([], |r| Ok((r.get(0)?, r.get(1)?))).map_err(|e| e.to_string())?.flatten().collect();
    drop(stmt);
    let doomed: Vec<i64> = rows.into_iter().filter(|(_, h)| !crate::settings::cookie_kept(keep, h)).map(|(id, _)| id).collect();
    // Overwrite deleted rows instead of just unlinking them (SQLite secure_delete).
    let _ = conn.execute_batch("PRAGMA secure_delete = ON;");
    let tx = conn.unchecked_transaction().map_err(|e| e.to_string())?;
    for id in &doomed {
        tx.execute(&format!("DELETE FROM {table} WHERE rowid = ?1"), [id]).map_err(|e| e.to_string())?;
    }
    tx.commit().map_err(|_| "in use — close the browser and try again".to_string())?;
    // Rebuild the file so removed cookies leave nothing behind in free pages (BleachBit's
    // "vacuum" option); harmless if it can't run.
    if !doomed.is_empty() {
        let _ = conn.execute_batch("VACUUM;");
    }
    Ok(doomed.len() as u64)
}

fn table_exists(conn: &rusqlite::Connection, name: &str) -> bool {
    conn.query_row("SELECT count(*) FROM sqlite_master WHERE type = 'table' AND name = ?1", [name], |r| r.get::<_, i64>(0)).map(|n| n > 0).unwrap_or(false)
}

/// Visits recorded in a Firefox places.sqlite (0 if it can't be read, e.g. Firefox has it open).
pub fn firefox_history_count(db: &Path) -> u64 {
    let Ok(conn) = rusqlite::Connection::open_with_flags(db, rusqlite::OpenFlags::SQLITE_OPEN_READ_ONLY) else { return 0 };
    conn.busy_timeout(std::time::Duration::from_secs(1)).ok();
    if !table_exists(&conn, "moz_historyvisits") {
        return 0;
    }
    conn.query_row("SELECT count(*) FROM moz_historyvisits", [], |r| r.get::<_, i64>(0)).map(|n| n.max(0) as u64).unwrap_or(0)
}

/// Remove Firefox browsing history but keep bookmarks — the same SQL as BleachBit's
/// delete_mozilla_url_history (Special.py), with SQLite's secure_delete instead of shredding
/// columns by hand, then VACUUM. Firefox must be closed. Returns the visits removed.
pub fn firefox_clear_history(db: &Path) -> Result<u64, String> {
    let visits = firefox_history_count(db);
    let conn = rusqlite::Connection::open(db).map_err(|e| e.to_string())?;
    conn.busy_timeout(std::time::Duration::from_secs(2)).ok();
    if !table_exists(&conn, "moz_places") {
        return Ok(0);
    }
    let mut sql = String::from("PRAGMA secure_delete = ON; BEGIN;");
    // Pages that aren't bookmarked go; bookmarked ones stay but lose their visit statistics.
    sql += "DELETE FROM moz_places WHERE id IN (SELECT moz_places.id FROM moz_places LEFT JOIN moz_bookmarks ON moz_bookmarks.fk = moz_places.id WHERE moz_bookmarks.id IS NULL);";
    sql += "UPDATE moz_places SET visit_count = 0, frecency = -1, last_visit_date = NULL;";
    if table_exists(&conn, "moz_annos") {
        sql += "DELETE FROM moz_annos WHERE id IN (SELECT moz_annos.id FROM moz_annos LEFT JOIN moz_places ON moz_annos.place_id = moz_places.id WHERE moz_places.id IS NULL);";
    }
    if table_exists(&conn, "moz_origins") {
        sql += "DELETE FROM moz_origins WHERE id NOT IN (SELECT DISTINCT origin_id FROM moz_places);";
        sql += "UPDATE moz_origins SET frecency = -1;";
    }
    if table_exists(&conn, "moz_meta") {
        sql += "DELETE FROM moz_meta WHERE key LIKE 'origin_frecency_%';";
    }
    if table_exists(&conn, "moz_historyvisits") {
        sql += "DELETE FROM moz_historyvisits;";
    }
    if table_exists(&conn, "moz_inputhistory") {
        sql += "DELETE FROM moz_inputhistory WHERE place_id NOT IN (SELECT DISTINCT id FROM moz_places);";
    }
    if table_exists(&conn, "moz_hosts") {
        sql += "DELETE FROM moz_hosts;";
    }
    sql += "COMMIT;";
    if let Err(e) = conn.execute_batch(&sql) {
        let _ = conn.execute_batch("ROLLBACK;");
        return Err(if e.to_string().contains("locked") { "in use — close Firefox and try again".into() } else { e.to_string() });
    }
    let _ = conn.execute_batch("VACUUM;");
    Ok(visits)
}

/// Whether a found file is a cookie database this module can trim: Some(is_firefox).
pub fn database_kind(path: &Path) -> Option<bool> {
    let n = path.file_name()?.to_string_lossy().to_lowercase();
    match n.as_str() {
        "cookies" => Some(false),
        "cookies.sqlite" => Some(true),
        _ => None,
    }
}
