//! Clean history: one line per clean in %APPDATA%\FlashCleaner\history.log, so you can see what
//! each Custom Clean, Health Check or scheduled clean removed and how much space it freed.
//!
//! Line format (tab separated):
//! `date time \t source \t bytes \t files \t skipped \t at_restart \t item=bytes/files;item=…`
use std::path::PathBuf;

/// Entries kept (oldest are dropped).
const KEEP: usize = 500;

#[derive(Clone, Debug, Default)]
pub struct Entry {
    pub when: String,
    pub source: String,
    pub bytes: u64,
    pub files: u64,
    pub skipped: u64,
    pub at_restart: u64,
    /// (item title, bytes, files)
    pub items: Vec<(String, u64, u64)>,
}

fn file() -> Option<PathBuf> {
    let base = std::env::var_os("APPDATA")?;
    Some(PathBuf::from(base).join("FlashCleaner").join("history.log"))
}

fn clean_text(s: &str) -> String {
    s.replace(['\t', '\n', '\r', ';', '='], " ")
}

impl Entry {
    fn encode(&self) -> String {
        let items: Vec<String> = self.items.iter().map(|(t, b, n)| format!("{}={}/{}", clean_text(t), b, n)).collect();
        format!("{}\t{}\t{}\t{}\t{}\t{}\t{}", self.when, clean_text(&self.source), self.bytes, self.files, self.skipped, self.at_restart, items.join(";"))
    }

    fn decode(line: &str) -> Option<Entry> {
        let f: Vec<&str> = line.split('\t').collect();
        if f.len() < 6 {
            return None;
        }
        let items = f
            .get(6)
            .map(|s| {
                s.split(';')
                    .filter_map(|it| {
                        let (t, rest) = it.split_once('=')?;
                        let (b, n) = rest.split_once('/')?;
                        Some((t.to_string(), b.parse().ok()?, n.parse().ok()?))
                    })
                    .collect()
            })
            .unwrap_or_default();
        Some(Entry {
            when: f[0].to_string(),
            source: f[1].to_string(),
            bytes: f[2].parse().unwrap_or(0),
            files: f[3].parse().unwrap_or(0),
            skipped: f[4].parse().unwrap_or(0),
            at_restart: f[5].parse().unwrap_or(0),
            items,
        })
    }
}

/// Build an entry from a finished clean.
pub fn entry(source: &str, rules: &[crate::rules::Rule], cleaned: &[(usize, crate::rules::Cleaned)]) -> Entry {
    let mut e = Entry { when: crate::system::local_time_text(), source: source.to_string(), ..Default::default() };
    for (i, c) in cleaned {
        e.bytes += c.bytes;
        e.files += c.count;
        e.skipped += c.skipped;
        e.at_restart += c.at_restart;
        if c.bytes > 0 || c.count > 0 {
            let title = rules.get(*i).map(|r| r.title()).unwrap_or_default();
            e.items.push((title, c.bytes, c.count));
        }
    }
    e.items.sort_by(|a, b| b.1.cmp(&a.1));
    e
}

/// Add an entry to the log (keeps the newest 500).
pub fn append(e: &Entry) {
    let Some(path) = file() else { return };
    if let Some(dir) = path.parent() {
        let _ = std::fs::create_dir_all(dir);
    }
    let mut lines: Vec<String> = std::fs::read_to_string(&path).unwrap_or_default().lines().filter(|l| !l.trim().is_empty()).map(|l| l.to_string()).collect();
    lines.push(e.encode());
    if lines.len() > KEEP {
        lines.drain(..lines.len() - KEEP);
    }
    let _ = std::fs::write(&path, lines.join("\n") + "\n");
}

/// Every entry, newest first.
pub fn load() -> Vec<Entry> {
    let Some(path) = file() else { return vec![] };
    let mut v: Vec<Entry> = std::fs::read_to_string(path).unwrap_or_default().lines().filter_map(Entry::decode).collect();
    v.reverse();
    v
}

pub fn clear() {
    if let Some(p) = file() {
        let _ = std::fs::remove_file(p);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn round_trip() {
        let e = Entry { when: "2026-11-05 13:00".into(), source: "Custom Clean".into(), bytes: 10, files: 2, skipped: 1, at_restart: 3, items: vec![("Google Chrome - Internet Cache".into(), 10, 2)] };
        let d = Entry::decode(&e.encode()).unwrap();
        assert_eq!(d.items, e.items);
        assert_eq!((d.bytes, d.files, d.skipped, d.at_restart), (10, 2, 1, 3));
    }
}
