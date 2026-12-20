//! Driver matching the way Snappy Driver Installer Origin (SDIO r889) does it — which is the
//! way Windows' own Plug and Play ranks drivers:
//!
//! * Read each driver's .inf: the [Version] date/version (DriverVer), its catalog (signature),
//!   and the [Models] lines (hardware ID first, then compatible IDs) from the models section
//!   decorated for this PC's architecture and Windows version (NTamd64.10.0...build).
//! * Score each possible match like SDIO's `calc_identifierscore` + `calc_signature`
//!   (source/enum.cpp): lower is better.
//!     - device hardware ID  ↔ INF hardware ID     0x0000 + position in the device's list
//!     - device hardware ID  ↔ INF compatible ID   0x1000 + position + 0x100 × INF position
//!     - device compatible ID ↔ INF hardware ID    0x2000 + position
//!     - device compatible ID ↔ INF compatible ID  0x3000 + position + 0x100 × INF position
//!     - unsigned driver (no catalog) adds 0x8000 << 16, so any signed match wins.
//! * Compare a found driver with the one installed like SDIO's `calc_status`: a lower score is
//!   a *better* match; the same score with a newer DriverVer (date first, then version, as
//!   SDIO's `cmpdate`) is a *newer* driver. Only better or newer drivers are recommended —
//!   SDIO marks "newer but worse match" drivers as worse, and so does this.
//!
//! This file is plain logic (no Windows calls) so it can be tested anywhere.
use std::cmp::Ordering;
use std::collections::HashMap;

/// A driver's DriverVer: date (year, month, day) then version. Ordered like SDIO's cmpdate.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, PartialOrd, Ord)]
pub struct DrvVer {
    pub date: (u16, u8, u8),
    pub version: [u32; 4],
}

impl DrvVer {
    pub fn date_text(&self) -> String {
        if self.date.0 == 0 {
            return String::new();
        }
        format!("{:04}-{:02}-{:02}", self.date.0, self.date.1, self.date.2)
    }
    pub fn version_text(&self) -> String {
        let v = self.version;
        if v == [0; 4] {
            return String::new();
        }
        format!("{}.{}.{}.{}", v[0], v[1], v[2], v[3])
    }
}

/// "a.b.c.d" (missing parts are 0).
pub fn parse_version(s: &str) -> [u32; 4] {
    let mut v = [0u32; 4];
    for (i, part) in s.trim().split('.').take(4).enumerate() {
        v[i] = part.trim().parse().unwrap_or(0);
    }
    v
}

/// INF DriverVer value: "mm/dd/yyyy[,version]".
pub fn parse_driver_ver(s: &str) -> Option<DrvVer> {
    let mut parts = s.splitn(2, ',');
    let date = parts.next()?.trim();
    let mut d = date.split(['/', '-']);
    let m: u8 = d.next()?.trim().parse().ok()?;
    let day: u8 = d.next()?.trim().parse().ok()?;
    let y: u16 = d.next()?.trim().parse().ok()?;
    let version = parts.next().map(parse_version).unwrap_or_default();
    Some(DrvVer { date: (y, m, day), version })
}

/// "yyyy-mm-dd" (as Flash Cleaner reads installed drivers).
pub fn parse_iso_date(s: &str) -> (u16, u8, u8) {
    let y = s.get(0..4).and_then(|x| x.parse().ok()).unwrap_or(0);
    let m = s.get(5..7).and_then(|x| x.parse().ok()).unwrap_or(0);
    let d = s.get(8..10).and_then(|x| x.parse().ok()).unwrap_or(0);
    (y, m, d)
}

/// This PC, as INF decorations describe it.
#[derive(Clone, Debug)]
pub struct OsTarget {
    /// "amd64", "arm64" or "x86".
    pub arch: String,
    pub major: u32,
    pub minor: u32,
    pub build: u32,
    /// 1 = workstation (Windows 10/11).
    pub product_type: u32,
}

impl Default for OsTarget {
    fn default() -> Self {
        OsTarget { arch: "amd64".into(), major: 10, minor: 0, build: 19041, product_type: 1 }
    }
}

/// How well a models-section decoration fits this PC: None when it doesn't apply, otherwise a
/// specificity key (bigger = more specific), following Windows' INF [Manufacturer] rules:
/// `NT<arch>[.major[.minor[.product[.suite[.build]]]]]`. 64-bit Windows only uses sections
/// decorated for its own architecture; an undecorated section only counts on 32-bit.
pub fn decoration_fit(deco: &str, os: &OsTarget) -> Option<(u32, u32, u32, u32)> {
    let d = deco.trim().to_ascii_lowercase();
    if d.is_empty() {
        return (os.arch == "x86").then_some((0, 0, 0, 0));
    }
    let mut fields = d.split('.');
    let platform = fields.next()?;
    let arch = platform.strip_prefix("nt")?;
    let arch_ok = if arch.is_empty() { os.arch == "x86" } else { arch == os.arch };
    if !arch_ok {
        return None;
    }
    let num = |s: Option<&str>| -> Option<u32> {
        match s.map(|x| x.trim()) {
            None | Some("") => None,
            Some(x) => {
                let x = x.trim_start_matches("0x");
                x.parse().ok().or_else(|| u32::from_str_radix(x, 16).ok())
            }
        }
    };
    let major = num(fields.next());
    let minor = num(fields.next());
    let product = num(fields.next());
    let _suite = fields.next();
    let build = num(fields.next());
    if let Some(p) = product {
        if p != os.product_type {
            return None;
        }
    }
    let (ma, mi, bu) = (major.unwrap_or(0), minor.unwrap_or(0), build.unwrap_or(0));
    if (ma, mi) > (os.major, os.minor) {
        return None;
    }
    if (ma, mi) == (os.major, os.minor) && bu > os.build {
        return None;
    }
    Some((1, ma, mi, bu))
}

/// One device line from a [Models] section.
#[derive(Clone, Debug)]
pub struct InfModel {
    pub desc: String,
    /// ids[0] is the INF's hardware ID, the rest are its compatible IDs (upper case).
    pub ids: Vec<String>,
}

/// A parsed driver package.
#[derive(Clone, Debug)]
pub struct InfDriver {
    pub provider: String,
    pub class: String,
    pub ver: DrvVer,
    /// Catalog file named for this PC (None = unsigned package).
    pub catalog: Option<String>,
    pub models: Vec<InfModel>,
}

/// INF files are UTF-16 (with or without a byte-order mark), UTF-8 or ANSI.
pub fn decode_inf(bytes: &[u8]) -> String {
    if bytes.starts_with(&[0xFF, 0xFE]) {
        let v: Vec<u16> = bytes[2..].chunks_exact(2).map(|c| u16::from_le_bytes([c[0], c[1]])).collect();
        return String::from_utf16_lossy(&v);
    }
    if bytes.starts_with(&[0xFE, 0xFF]) {
        let v: Vec<u16> = bytes[2..].chunks_exact(2).map(|c| u16::from_be_bytes([c[0], c[1]])).collect();
        return String::from_utf16_lossy(&v);
    }
    if let Some(b) = bytes.strip_prefix(&[0xEF, 0xBB, 0xBF]) {
        return String::from_utf8_lossy(b).to_string();
    }
    // UTF-16LE without a mark: every other byte is zero.
    let sample = &bytes[..bytes.len().min(400)];
    if sample.len() >= 4 && sample.iter().skip(1).step_by(2).filter(|b| **b == 0).count() * 10 >= (sample.len() / 2) * 9 {
        let v: Vec<u16> = bytes.chunks_exact(2).map(|c| u16::from_le_bytes([c[0], c[1]])).collect();
        return String::from_utf16_lossy(&v);
    }
    match std::str::from_utf8(bytes) {
        Ok(s) => s.to_string(),
        // ANSI: treat as Latin-1 (close enough for names and IDs).
        Err(_) => bytes.iter().map(|b| *b as char).collect(),
    }
}

/// Split an INF line on commas that aren't inside quotes; trims and drops surrounding quotes.
fn split_values(s: &str) -> Vec<String> {
    let mut out = Vec::new();
    let mut cur = String::new();
    let mut quoted = false;
    for c in s.chars() {
        match c {
            '"' => quoted = !quoted,
            ',' if !quoted => out.push(std::mem::take(&mut cur).trim().to_string()),
            _ => cur.push(c),
        }
    }
    out.push(cur.trim().to_string());
    out
}

/// Remove a ';' comment that isn't inside quotes.
fn strip_comment(line: &str) -> &str {
    let mut quoted = false;
    for (i, c) in line.char_indices() {
        match c {
            '"' => quoted = !quoted,
            ';' if !quoted => return &line[..i],
            _ => {}
        }
    }
    line
}

/// Sections: lower-case name → lines (comments removed, continuations joined).
fn sections(text: &str) -> HashMap<String, Vec<String>> {
    let mut map: HashMap<String, Vec<String>> = HashMap::new();
    let mut current = String::new();
    let mut pending = String::new();
    for raw in text.lines() {
        let line = strip_comment(raw).trim_end();
        // A trailing backslash continues the line.
        if let Some(stripped) = line.strip_suffix('\\') {
            pending.push_str(stripped);
            continue;
        }
        let full = if pending.is_empty() { line.trim().to_string() } else { format!("{}{}", std::mem::take(&mut pending), line).trim().to_string() };
        if full.is_empty() {
            continue;
        }
        if full.starts_with('[') {
            if let Some(end) = full.find(']') {
                current = full[1..end].trim().to_ascii_lowercase();
                map.entry(current.clone()).or_default();
                continue;
            }
        }
        if !current.is_empty() {
            map.entry(current.clone()).or_default().push(full);
        }
    }
    map
}

fn key_value(line: &str) -> (String, String) {
    match line.find('=') {
        Some(i) => (line[..i].trim().to_string(), line[i + 1..].trim().to_string()),
        None => (String::new(), line.trim().to_string()),
    }
}

/// Replace %token% with [Strings] values (%% stays a percent sign).
fn substitute(s: &str, strings: &HashMap<String, String>) -> String {
    if !s.contains('%') {
        return s.to_string();
    }
    let mut out = String::new();
    let mut rest = s;
    while let Some(start) = rest.find('%') {
        out.push_str(&rest[..start]);
        let after = &rest[start + 1..];
        match after.find('%') {
            Some(0) => {
                out.push('%');
                rest = &after[1..];
            }
            Some(end) => {
                let key = after[..end].to_ascii_lowercase();
                match strings.get(&key) {
                    Some(v) => out.push_str(v),
                    None => out.push_str(&after[..end]),
                }
                rest = &after[end + 1..];
            }
            None => {
                out.push('%');
                rest = after;
            }
        }
    }
    out.push_str(rest);
    out.trim_matches('"').to_string()
}

/// Parse a driver package's .inf text for this PC. None when it has no device lines for it.
pub fn parse_inf(text: &str, os: &OsTarget) -> Option<InfDriver> {
    let secs = sections(text);
    // [Strings] first, then any localised [Strings.xxxx] for tokens it lacks.
    let mut strings: HashMap<String, String> = HashMap::new();
    let mut names: Vec<&String> = secs.keys().filter(|k| k.as_str() == "strings" || k.starts_with("strings.")).collect();
    names.sort_by_key(|k| if k.as_str() == "strings" { 0 } else if k.ends_with(".0409") { 1 } else { 2 });
    for n in names {
        for line in &secs[n] {
            let (k, v) = key_value(line);
            strings.entry(k.to_ascii_lowercase()).or_insert_with(|| v.trim().trim_matches('"').to_string());
        }
    }
    let version = secs.get("version")?;
    let mut ver = DrvVer::default();
    let mut provider = String::new();
    let mut class = String::new();
    let mut catalogs: HashMap<String, String> = HashMap::new();
    for line in version {
        let (k, v) = key_value(line);
        let k = k.to_ascii_lowercase();
        let v = substitute(&v, &strings);
        if k == "driverver" {
            ver = parse_driver_ver(&v).unwrap_or_default();
        } else if k == "provider" {
            provider = v;
        } else if k == "class" {
            class = v;
        } else if k == "catalogfile" || k.starts_with("catalogfile.") {
            catalogs.insert(k, v);
        }
    }
    let catalog = catalogs
        .get(&format!("catalogfile.nt{}", os.arch))
        .or_else(|| catalogs.get("catalogfile.nt"))
        .or_else(|| catalogs.get("catalogfile"))
        .filter(|c| !c.is_empty())
        .cloned();

    let mut models = Vec::new();
    for line in secs.get("manufacturer").map(|v| v.as_slice()).unwrap_or(&[]) {
        let (_, v) = key_value(line);
        let vals = split_values(&v);
        let Some(base) = vals.first().map(|b| b.trim().to_string()).filter(|b| !b.is_empty()) else { continue };
        // Pick the most specific decoration that applies to this PC.
        let mut best: Option<((u32, u32, u32, u32), String)> = decoration_fit("", os).map(|f| (f, base.clone()));
        for deco in vals.iter().skip(1) {
            if let Some(fit) = decoration_fit(deco, os) {
                if best.as_ref().map(|(b, _)| fit > *b).unwrap_or(true) {
                    best = Some((fit, format!("{}.{}", base, deco.trim())));
                }
            }
        }
        let Some((_, section)) = best else { continue };
        for mline in secs.get(&section.to_ascii_lowercase()).map(|v| v.as_slice()).unwrap_or(&[]) {
            let (k, v) = key_value(mline);
            let vals = split_values(&v);
            let ids: Vec<String> = vals.iter().skip(1).map(|x| substitute(x, &strings).trim().to_ascii_uppercase()).filter(|x| !x.is_empty()).collect();
            if ids.is_empty() {
                continue;
            }
            models.push(InfModel { desc: substitute(&k, &strings), ids });
        }
    }
    if models.is_empty() {
        return None;
    }
    Some(InfDriver { provider, class, ver, catalog, models })
}

/// SDIO's calc_identifierscore.
pub fn identifier_score(dev_pos: usize, dev_is_hw: bool, inf_pos: usize) -> u32 {
    let (dp, ip) = (dev_pos as u32, inf_pos as u32);
    match (dev_is_hw, inf_pos == 0) {
        (true, true) => dp,
        (true, false) => 0x1000 + dp + 0x100 * ip,
        (false, true) => 0x2000 + dp,
        (false, false) => 0x3000 + dp + 0x100 * ip,
    }
}

/// SDIO's calc_score for Windows Vista and later: signature in the high word.
pub fn rank(signed: bool, identifier: u32) -> u32 {
    let sig: u32 = if signed { 0 } else { 0x8000 };
    (sig << 16) + identifier
}

/// Where an ID sits in a device's lists: (position, is hardware ID).
pub fn device_pos(hw: &[String], compat: &[String], id: &str) -> Option<(usize, bool)> {
    if let Some(p) = hw.iter().position(|h| h.eq_ignore_ascii_case(id)) {
        return Some((p, true));
    }
    compat.iter().position(|c| c.eq_ignore_ascii_case(id)).map(|p| (p, false))
}

/// Best (lowest) score of one INF device line against a device, with the ID that matched.
pub fn model_rank(model: &InfModel, signed: bool, hw: &[String], compat: &[String]) -> Option<(u32, String)> {
    let mut best: Option<(u32, String)> = None;
    for (inf_pos, id) in model.ids.iter().enumerate() {
        if let Some((dp, is_hw)) = device_pos(hw, compat, id) {
            let r = rank(signed, identifier_score(dp, is_hw, inf_pos));
            if best.as_ref().map(|(b, _)| r < *b).unwrap_or(true) {
                best = Some((r, id.clone()));
            }
        }
    }
    best
}

/// How a found driver compares with the installed one.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Verdict {
    /// The device has no driver at all.
    Missing,
    /// Better match (lower score) and not older.
    Better,
    /// Same match, newer date/version.
    Newer,
    /// Better match but an older date (Windows would still prefer it; not ticked by default).
    BetterButOlder,
    /// Same match and same or older version.
    NotNewer,
    /// Worse match than the installed driver (SDIO: STATUS_WORSE).
    Worse,
}

impl Verdict {
    pub fn recommended(self) -> bool {
        matches!(self, Verdict::Missing | Verdict::Better | Verdict::Newer)
    }
    pub fn text(self) -> &'static str {
        match self {
            Verdict::Missing => "Missing driver",
            Verdict::Better => "Better match",
            Verdict::Newer => "Newer",
            Verdict::BetterButOlder => "Better match, older",
            Verdict::NotNewer => "Not newer",
            Verdict::Worse => "Worse match",
        }
    }
}

/// SDIO calc_status, simplified to one verdict. `current` is None when no driver is installed.
pub fn verdict(cand_rank: u32, cand: &DrvVer, current: Option<(u32, DrvVer)>) -> Verdict {
    let Some((cur_rank, cur_ver)) = current else { return Verdict::Missing };
    match cand_rank.cmp(&cur_rank) {
        Ordering::Less => {
            if *cand >= cur_ver {
                Verdict::Better
            } else {
                Verdict::BetterButOlder
            }
        }
        Ordering::Equal => {
            if *cand > cur_ver {
                Verdict::Newer
            } else {
                Verdict::NotNewer
            }
        }
        Ordering::Greater => Verdict::Worse,
    }
}

/// SDIO Hwidmatch::cmp: lower score first, then newer driver first.
pub fn better_candidate(a: (u32, &DrvVer), b: (u32, &DrvVer)) -> Ordering {
    a.0.cmp(&b.0).then_with(|| b.1.cmp(a.1))
}

#[cfg(test)]
mod tests {
    use super::*;

    const INF: &str = "\u{feff}; sample\r\n[Version]\r\nSignature=\"$WINDOWS NT$\"\r\nClass=Net\r\nProvider=%Mfg%\r\nDriverVer=03/15/2024,10.68.315.2024\r\nCatalogFile.NTamd64=sample64.cat\r\n\r\n[Manufacturer]\r\n%Mfg% = Sample, NTamd64.10.0...19041, NTamd64.10.0...99999, NTx86\r\n\r\n[Sample.NTamd64.10.0...19041]\r\n%Dev.Desc% = Inst, PCI\\VEN_10EC&DEV_8125&SUBSYS_86721043, PCI\\VEN_10EC&DEV_8125\r\n\r\n[Sample.NTamd64.10.0...99999]\r\n%Dev.Future% = Inst, PCI\\VEN_10EC&DEV_9999\r\n\r\n[Sample.NTx86]\r\n%Dev.Desc% = Inst, PCI\\VEN_10EC&DEV_8125\r\n\r\n[Strings]\r\nMfg = \"Realtek\"\r\nDev.Desc = \"Realtek Gaming 2.5GbE Family Controller\"\r\nDev.Future = \"Future\"\r\n";

    fn os() -> OsTarget {
        OsTarget { arch: "amd64".into(), major: 10, minor: 0, build: 22631, product_type: 1 }
    }

    #[test]
    fn parses_version_strings_and_decorated_models() {
        let d = parse_inf(INF, &os()).expect("parsed");
        assert_eq!(d.provider, "Realtek");
        assert_eq!(d.class, "Net");
        assert_eq!(d.ver.date, (2024, 3, 15));
        assert_eq!(d.ver.version, [10, 68, 315, 2024]);
        assert_eq!(d.catalog.as_deref(), Some("sample64.cat"));
        // Only the 10.0...19041 section applies (99999 is a future build, NTx86 the wrong arch).
        assert_eq!(d.models.len(), 1);
        assert_eq!(d.models[0].desc, "Realtek Gaming 2.5GbE Family Controller");
        assert_eq!(d.models[0].ids, vec!["PCI\\VEN_10EC&DEV_8125&SUBSYS_86721043", "PCI\\VEN_10EC&DEV_8125"]);
    }

    #[test]
    fn decorations_follow_windows_rules() {
        let o = os();
        assert!(decoration_fit("", &o).is_none(), "undecorated is 32-bit only");
        assert!(decoration_fit("NT", &o).is_none());
        assert!(decoration_fit("NTx86", &o).is_none());
        assert!(decoration_fit("NTamd64", &o).is_some());
        assert!(decoration_fit("NTamd64.10.0", &o).unwrap() > decoration_fit("NTamd64", &o).unwrap());
        assert!(decoration_fit("NTamd64.10.0...22000", &o).unwrap() > decoration_fit("NTamd64.10.0", &o).unwrap());
        assert!(decoration_fit("NTamd64.10.0...26100", &o).is_none(), "newer build than this PC");
        assert!(decoration_fit("NTamd64.10.0.3", &o).is_none(), "server product type");
        assert!(decoration_fit("NTamd64.6.3", &o).is_some());
    }

    #[test]
    fn utf16_inf_decodes() {
        let mut bytes = vec![0xFF, 0xFE];
        for u in "[Version]\r\nDriverVer=01/02/2023,1.0.0.1\r\n".encode_utf16() {
            bytes.extend_from_slice(&u.to_le_bytes());
        }
        assert!(decode_inf(&bytes).contains("DriverVer=01/02/2023"));
        let no_bom: Vec<u8> = bytes[2..].to_vec();
        assert!(decode_inf(&no_bom).contains("DriverVer=01/02/2023"));
    }

    #[test]
    fn scores_match_sdio() {
        assert_eq!(identifier_score(0, true, 0), 0x0000);
        assert_eq!(identifier_score(2, true, 1), 0x1000 + 2 + 0x100);
        assert_eq!(identifier_score(1, false, 0), 0x2001);
        assert_eq!(identifier_score(1, false, 2), 0x3000 + 1 + 0x200);
        assert!(rank(true, 0x3fff) < rank(false, 0), "any signed match beats unsigned");
    }

    #[test]
    fn ranking_and_verdicts() {
        let d = parse_inf(INF, &os()).unwrap();
        let hw = vec!["PCI\\VEN_10EC&DEV_8125&SUBSYS_86721043&REV_05".to_string(), "PCI\\VEN_10EC&DEV_8125&SUBSYS_86721043".to_string()];
        let compat = vec!["PCI\\VEN_10EC&DEV_8125&REV_05".to_string(), "PCI\\VEN_10EC&DEV_8125".to_string()];
        let (r, id) = model_rank(&d.models[0], true, &hw, &compat).unwrap();
        assert_eq!(id, "PCI\\VEN_10EC&DEV_8125&SUBSYS_86721043");
        assert_eq!(r, 1); // device hardware ID #1 ↔ INF hardware ID
        // Installed: generic compatible-ID match, older.
        let old = DrvVer { date: (2022, 1, 1), version: [10, 50, 0, 0] };
        let cur_rank = rank(true, identifier_score(1, false, 0));
        assert_eq!(verdict(r, &d.ver, Some((cur_rank, old))), Verdict::Better);
        // Installed: same match, older → newer.
        assert_eq!(verdict(r, &d.ver, Some((r, old))), Verdict::Newer);
        // Installed: same match, same → not newer.
        assert_eq!(verdict(r, &d.ver, Some((r, d.ver))), Verdict::NotNewer);
        // Installed: better match → found one is worse even though newer.
        assert_eq!(verdict(r, &d.ver, Some((0, old))), Verdict::Worse);
        assert_eq!(verdict(r, &d.ver, None), Verdict::Missing);
        assert!(Verdict::Newer.recommended() && !Verdict::Worse.recommended() && !Verdict::BetterButOlder.recommended());
    }

    #[test]
    fn dates_compare_before_versions() {
        let a = DrvVer { date: (2024, 1, 1), version: [1, 0, 0, 0] };
        let b = DrvVer { date: (2023, 12, 31), version: [9, 0, 0, 0] };
        assert!(a > b);
        assert_eq!(better_candidate((5, &a), (5, &b)), Ordering::Less);
        assert_eq!(better_candidate((4, &b), (5, &a)), Ordering::Less);
    }
}
