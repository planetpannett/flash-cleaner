//! Storage Space (Tools, person's request): Windows Storage Sense settings plus "Optimise", which
//! runs Windows' own Storage Sense task now. Below that, drives are listed with PowerShell's
//! Get-Volume and ticked drives can get `Repair-Volume -OfflineScanAndFix`, which needs
//! administrator rights, so it runs in an elevated hidden PowerShell while the app follows the output.
use std::path::PathBuf;
use std::sync::{Arc, Mutex};

#[derive(Clone, Debug)]
pub struct Volume {
    pub letter: char,
    pub label: String,
    pub fs: String,
    pub size: u64,
    pub free: u64,
    pub health: String,
    pub kind: String,
    pub media: String,
    pub space: Option<Space>,
}

/// A drive that lives on a Windows Storage Space (virtual disk in a storage pool).
#[derive(Clone, Debug)]
pub struct Space {
    pub pool: String,
    /// "Thin" or "Fixed".
    pub provisioning: String,
    /// "Simple", "Mirror" or "Parity".
    pub resiliency: String,
    pub tiered: bool,
    /// Media of the pool's drives, e.g. "SSD" or "SSD+HDD".
    pub pool_media: String,
}

impl Space {
    pub fn thin(&self) -> bool {
        self.provisioning.eq_ignore_ascii_case("Thin")
    }
}

impl Volume {
    pub fn is_ssd(&self) -> bool {
        self.media.eq_ignore_ascii_case("SSD")
    }

    pub fn is_hdd(&self) -> bool {
        self.media.eq_ignore_ascii_case("HDD")
    }

    /// Short drive type shown on its chip.
    pub fn type_label(&self) -> String {
        match &self.space {
            Some(s) => format!("Storage Space · {}{}", s.provisioning, if s.tiered { " · Tiered" } else { "" }),
            None if self.is_ssd() || self.is_hdd() => self.media.clone(),
            None => self.kind.clone(),
        }
    }

    /// What "Automatic" does on this drive (Microsoft's per-type rules for Optimize-Volume).
    pub fn auto_plan(&self) -> &'static str {
        match &self.space {
            Some(s) if s.tiered => "Automatic: tier optimisation",
            Some(s) if s.thin() => "Automatic: analyse, slab consolidation, then TRIM",
            Some(_) => "Automatic: analyse, then defragment if needed",
            None if self.is_ssd() => "Automatic: TRIM",
            None if self.is_hdd() => "Automatic: analyse, then defragment if needed",
            None if self.kind.eq_ignore_ascii_case("Removable") => "Automatic: nothing (removable drive)",
            None => "Automatic: Windows decides (drive type unknown)",
        }
    }

    /// Whether an operation suits this drive; None = fine, Some(reason) = why it won't help.
    pub fn unsuited(&self, m: OptMode) -> Option<&'static str> {
        let space = self.space.as_ref();
        match m {
            OptMode::Auto | OptMode::Analyze => None,
            OptMode::ReTrim if self.is_hdd() && space.is_none() => Some("hard disks don't use TRIM"),
            OptMode::Defrag if self.is_ssd() && space.is_none() => Some("SSDs shouldn't be defragmented"),
            OptMode::Defrag if space.map(|s| s.pool_media == "SSD").unwrap_or(false) => Some("this Storage Space is on SSDs — use TRIM"),
            OptMode::SlabConsolidate if !space.map(|s| s.thin()).unwrap_or(false) => Some("only for thin Storage Spaces"),
            OptMode::TierOptimize if !space.map(|s| s.tiered).unwrap_or(false) => Some("only for tiered Storage Spaces"),
            _ => None,
        }
    }
}

pub fn volumes() -> Vec<Volume> {
    // Drive letter → partition → disk; disks on the "Spaces" bus are Storage Spaces, so read the
    // virtual disk (provisioning, resiliency, tiers) and its pool's drive media too.
    let script = r#"Get-Volume | Where-Object { $_.DriveLetter } | Sort-Object DriveLetter | ForEach-Object { $v = $_; $m = ''; $pool = ''; $prov = ''; $res = ''; $tier = 0; $pm = ''; try { $p = Get-Partition -DriveLetter $v.DriveLetter -ErrorAction Stop; $disk = Get-Disk -Number $p.DiskNumber -ErrorAction Stop; if ("$($disk.BusType)" -eq 'Spaces') { $vd = $disk | Get-VirtualDisk -ErrorAction Stop; $prov = "$($vd.ProvisioningType)"; $res = "$($vd.ResiliencySettingName)"; $sp = $vd | Get-StoragePool -ErrorAction SilentlyContinue | Where-Object { -not $_.IsPrimordial } | Select-Object -First 1; $pool = "$($sp.FriendlyName)"; $tier = @(Get-StorageTier -VirtualDisk $vd -ErrorAction SilentlyContinue).Count; if ($sp) { $pm = (@($sp | Get-PhysicalDisk | ForEach-Object { "$($_.MediaType)" }) | Sort-Object -Unique) -join '+' }; $m = 'Space' } else { $m = (Get-PhysicalDisk | Where-Object { $_.DeviceId -eq "$($p.DiskNumber)" } | Select-Object -First 1).MediaType } } catch {}; [pscustomobject]@{L=$v.DriveLetter; N=$v.FileSystemLabel; F=$v.FileSystem; S=$v.Size; R=$v.SizeRemaining; H=$v.HealthStatus; T=$v.DriveType; M=$m; P=$pool; V=$prov; E=$res; I=$tier; Q=$pm} } | ConvertTo-Csv -NoTypeInformation"#;
    let Some(text) = crate::system::run_hidden("powershell", &["-NoProfile", "-NonInteractive", "-Command", script]) else { return vec![] };
    let mut out = Vec::new();
    for line in text.lines().skip(1) {
        let f = crate::system::csv_fields(line.trim());
        if f.len() < 13 {
            continue;
        }
        let space = (f[7] == "Space").then(|| Space {
            pool: f[8].clone(),
            provisioning: if f[9].is_empty() { "Fixed".into() } else { f[9].clone() },
            resiliency: f[10].clone(),
            tiered: f[11].parse::<u32>().unwrap_or(0) > 0,
            pool_media: f[12].clone(),
        });
        let Some(letter) = f[0].chars().next() else { continue };
        // Only real disks: skip CD/DVD drives and empty card readers.
        if f[6].eq_ignore_ascii_case("CD-ROM") || f[3].parse::<u64>().unwrap_or(0) == 0 {
            continue;
        }
        out.push(Volume {
            letter,
            label: f[1].clone(),
            fs: f[2].clone(),
            size: f[3].parse().unwrap_or(0),
            free: f[4].parse().unwrap_or(0),
            health: f[5].clone(),
            kind: f[6].clone(),
            media: if space.is_some() { String::new() } else { f[7].clone() },
            space,
        });
    }
    out
}

// ---------------- Storage pools ----------------
//
// Read with Get-StoragePool / Get-PhysicalDisk / Get-VirtualDisk (Windows 11 and Windows Server
// share the same Storage module). Changes run elevated as one PowerShell script per job that
// writes STEP| / PROGRESS| / RESULT| lines to a log the app follows (same pattern as Optimise).

#[derive(Clone, Debug, Default)]
pub struct PoolDisk {
    pub name: String,
    pub media: String,
    pub size: u64,
    pub used: u64,
    /// Get-PhysicalDisk UniqueId — how jobs find this exact drive.
    pub id: String,
    /// Disk number (DeviceId), as in Disk Management.
    pub number: String,
    pub bus: String,
    /// Auto-Select, Manual-Select, Hot Spare, Journal or Retired.
    pub usage: String,
    pub health: String,
    /// OperationalStatus, e.g. "OK" or "Lost Communication".
    pub status: String,
}

impl PoolDisk {
    pub fn ok(&self) -> bool {
        self.health.eq_ignore_ascii_case("Healthy") && (self.status.is_empty() || self.status.split(',').all(|s| s.trim().eq_ignore_ascii_case("OK")))
    }
    pub fn retired(&self) -> bool {
        self.usage.eq_ignore_ascii_case("Retired")
    }
    /// Takes new data (not retired, a hot spare or a journal drive).
    pub fn takes_data(&self) -> bool {
        let u = self.usage.to_ascii_lowercase();
        u.is_empty() || u.contains("select")
    }
    pub fn label(&self) -> String {
        if self.number.is_empty() {
            self.name.clone()
        } else {
            format!("Disk {}", self.number)
        }
    }
    /// Plain words for a drive that isn't working.
    pub fn problem(&self) -> Option<String> {
        if self.ok() {
            return None;
        }
        let st = self.status.split(',').map(|s| s.trim()).find(|s| !s.eq_ignore_ascii_case("OK")).unwrap_or("").to_string();
        Some(if st.to_lowercase().contains("lost communication") {
            "not responding".into()
        } else if !st.is_empty() {
            st.to_lowercase()
        } else {
            self.health.to_lowercase()
        })
    }
}

/// A storage space (virtual disk) made from the pool.
#[derive(Clone, Debug, Default)]
pub struct PoolSpace {
    pub name: String,
    pub resiliency: String,
    pub copies: u32,
    pub redundancy: u32,
    pub columns: u32,
    pub size: u64,
    pub footprint: u64,
    pub thin: bool,
    pub health: String,
    /// Drive letters, e.g. "E:".
    pub letters: String,
}

impl PoolSpace {
    pub fn is_mirror(&self) -> bool {
        self.resiliency.eq_ignore_ascii_case("Mirror")
    }
    pub fn is_parity(&self) -> bool {
        self.resiliency.eq_ignore_ascii_case("Parity")
    }
    pub fn kind(&self) -> String {
        if self.is_mirror() {
            if self.copies >= 3 { "Three-way mirror".into() } else { "Two-way mirror".into() }
        } else if self.is_parity() {
            if self.redundancy >= 2 { "Dual parity".into() } else { "Parity".into() }
        } else if self.resiliency.eq_ignore_ascii_case("Simple") {
            "Simple (no copies)".into()
        } else {
            self.resiliency.clone()
        }
    }
    /// Keeps a second copy (or parity), so a failed drive can be rebuilt.
    pub fn redundant(&self) -> bool {
        self.is_mirror() || self.is_parity()
    }
    /// Fewest working drives this space needs (Microsoft's minimums: two-way mirror 2, three-way
    /// mirror 5, parity 3, dual parity 7, simple 1), and never fewer than its columns use.
    pub fn min_drives(&self) -> usize {
        let base = if self.is_mirror() {
            if self.copies >= 3 { 5 } else { 2 }
        } else if self.is_parity() {
            if self.redundancy >= 2 { 7 } else { 3 }
        } else {
            1
        };
        let cols = self.columns.max(1) as usize;
        let by_cols = if self.is_mirror() { cols * self.copies.max(2) as usize } else { cols };
        base.max(by_cols)
    }
    pub fn display(&self) -> String {
        if self.letters.is_empty() { self.name.clone() } else { format!("{} {}", self.letters, self.name) }
    }
    pub fn healthy(&self) -> bool {
        self.health.eq_ignore_ascii_case("Healthy")
    }
}

#[derive(Clone, Debug, Default)]
pub struct Pool {
    pub name: String,
    pub health: String,
    pub size: u64,
    pub used: u64,
    pub disks: Vec<PoolDisk>,
    pub spaces: Vec<PoolSpace>,
    /// Storage Spaces Direct / cluster pool: drives are managed by the cluster, so view only.
    pub clustered: bool,
    pub read_only: bool,
}

impl Pool {
    /// Difference between the fullest and emptiest drive, in percentage points. A big gap means
    /// one drive does most of the work, which a rebalance fixes.
    pub fn imbalance(&self) -> f32 {
        let fills: Vec<f32> = self.disks.iter().filter(|d| d.size > 0 && d.takes_data()).map(|d| d.used as f32 / d.size as f32 * 100.0).collect();
        if fills.len() < 2 {
            return 0.0;
        }
        let max = fills.iter().cloned().fold(0.0, f32::max);
        let min = fills.iter().cloned().fold(100.0, f32::min);
        max - min
    }
    pub fn healthy(&self) -> bool {
        self.health.eq_ignore_ascii_case("Healthy") && self.disks.iter().all(|d| d.ok()) && self.spaces.iter().all(|s| s.healthy())
    }
    pub fn view_only(&self) -> bool {
        self.clustered || self.read_only
    }
    /// Thin spaces can promise more than the pool holds.
    pub fn promised(&self) -> u64 {
        self.spaces.iter().filter(|s| s.thin).map(|s| s.size).sum()
    }
}

/// A drive that isn't in a pool (never the Windows or boot drive).
#[derive(Clone, Debug, Default)]
pub struct FreeDisk {
    pub name: String,
    pub media: String,
    pub size: u64,
    pub id: String,
    pub number: String,
    pub bus: String,
    pub can_pool: bool,
    /// Why Windows won't add it (CannotPoolReason), in plain words.
    pub reason: String,
}

impl FreeDisk {
    pub fn label(&self) -> String {
        if self.number.is_empty() { self.name.clone() } else { format!("Disk {}", self.number) }
    }
    pub fn usb(&self) -> bool {
        self.bus.eq_ignore_ascii_case("USB")
    }
}

fn reason_words(r: &str) -> String {
    let l = r.to_lowercase();
    if l.is_empty() {
        String::new()
    } else if l.contains("insufficient capacity") || l.contains("other") {
        "has partitions or files on it — clear it in Disk Management first".into()
    } else if l.contains("removable") {
        "removable media can't be pooled".into()
    } else if l.contains("not healthy") {
        "the drive isn't healthy".into()
    } else if l.contains("offline") {
        "the drive is offline — bring it online in Disk Management".into()
    } else if l.contains("cluster") || l.contains("direct") {
        "used by a cluster".into()
    } else {
        r.to_lowercase()
    }
}

/// Pool and drive sizes: "3.72 TB" once a terabyte or more, otherwise as elsewhere in the app.
pub fn size_text(b: u64) -> String {
    const TB: u64 = 1u64 << 40;
    if b >= TB {
        format!("{:.2} TB", b as f64 / TB as f64)
    } else {
        crate::rules::human(b)
    }
}

/// Points of fill difference between drives above which a rebalance is suggested (**estimated**).
pub const REBALANCE_SUGGEST_GAP: f32 = 10.0;

/// Screenshots only ("--demo pools"): show an example pool instead of reading this PC's.
pub static DEMO_POOLS: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);

fn demo_pool_info() -> (Vec<Pool>, Vec<FreeDisk>) {
    const GB: u64 = 1 << 30;
    let disk = |n: &str, name: &str, media: &str, bus: &str, size: u64, used: u64| PoolDisk {
        name: name.into(),
        media: media.into(),
        size,
        used,
        id: format!("demo-{n}"),
        number: n.into(),
        bus: bus.into(),
        usage: "Auto-Select".into(),
        health: "Healthy".into(),
        status: "OK".into(),
    };
    let disks = vec![
        disk("1", "Samsung SSD 870 EVO 2TB", "SSD", "SATA", 1863 * GB, 1012 * GB),
        disk("2", "Crucial MX500 2TB", "SSD", "SATA", 1863 * GB, 988 * GB),
        disk("3", "WDC WD40EFRX 4TB", "HDD", "SATA", 3726 * GB, 1003 * GB),
    ];
    let used = disks.iter().map(|d| d.used).sum();
    let size = disks.iter().map(|d| d.size).sum();
    let pool = Pool {
        name: "Storage pool".into(),
        health: "Healthy".into(),
        size,
        used,
        disks,
        spaces: vec![PoolSpace {
            name: "Storage space".into(),
            resiliency: "Mirror".into(),
            copies: 2,
            redundancy: 1,
            columns: 1,
            size: 3600 * GB,
            footprint: used,
            thin: true,
            health: "Healthy".into(),
            letters: "E:".into(),
        }],
        clustered: false,
        read_only: false,
    };
    let free = vec![FreeDisk { name: "Seagate IronWolf 8TB".into(), media: "HDD".into(), size: 7452 * GB, id: "demo-4".into(), number: "4".into(), bus: "SATA".into(), can_pool: true, reason: String::new() }];
    (vec![pool], free)
}

/// Storage pools (without the primordial pool) and their drives.
pub fn pools() -> Vec<Pool> {
    pool_info().0
}

/// Pools with their drives and storage spaces, plus drives not in any pool.
pub fn pool_info() -> (Vec<Pool>, Vec<FreeDisk>) {
    if DEMO_POOLS.load(std::sync::atomic::Ordering::Relaxed) {
        return demo_pool_info();
    }
    let script = r#"$rows = @(); Get-StoragePool -IsPrimordial $false -ErrorAction SilentlyContinue | ForEach-Object { $sp = $_; $rows += [pscustomobject]@{K='P'; A=$sp.FriendlyName; B="$($sp.HealthStatus)"; C=$sp.Size; D=$sp.AllocatedSize; E="$($sp.IsClustered)"; F="$($sp.IsReadOnly)"; G=''; H=''; I=''; J=''}; foreach ($pd in @($sp | Get-PhysicalDisk -ErrorAction SilentlyContinue)) { $rows += [pscustomobject]@{K='D'; A=$pd.FriendlyName; B="$($pd.MediaType)"; C=$pd.Size; D=$pd.AllocatedSize; E="$($pd.UniqueId)"; F="$($pd.DeviceId)"; G="$($pd.BusType)"; H="$($pd.Usage)"; I="$($pd.HealthStatus)"; J="$(@($pd.OperationalStatus) -join ',')"} }; foreach ($vd in @($sp | Get-VirtualDisk -ErrorAction SilentlyContinue)) { $l = ''; try { $l = (@($vd | Get-Disk -ErrorAction Stop | Get-Partition -ErrorAction Stop | Where-Object { $_.DriveLetter } | ForEach-Object { "$($_.DriveLetter):" }) -join ' ') } catch {}; $rows += [pscustomobject]@{K='V'; A=$vd.FriendlyName; B="$($vd.ResiliencySettingName)"; C=$vd.Size; D=$vd.FootprintOnPool; E="$($vd.NumberOfDataCopies)|$($vd.PhysicalDiskRedundancy)|$($vd.NumberOfColumns)"; F="$($vd.ProvisioningType)"; G="$($vd.HealthStatus)"; H=$l; I=''; J=''} } }; $boot = @(Get-Disk -ErrorAction SilentlyContinue | Where-Object { $_.IsBoot -or $_.IsSystem } | ForEach-Object { "$($_.Number)" }); foreach ($pd in @(Get-PhysicalDisk -ErrorAction SilentlyContinue)) { $why = "$(@($pd.CannotPoolReason) -join ', ')"; if ($why -match 'In a Pool' -or $boot -contains "$($pd.DeviceId)") { continue }; $rows += [pscustomobject]@{K='F'; A=$pd.FriendlyName; B="$($pd.MediaType)"; C=$pd.Size; D=0; E="$($pd.UniqueId)"; F="$($pd.DeviceId)"; G="$($pd.BusType)"; H="$($pd.CanPool)"; I=$why; J=''} }; $rows | ConvertTo-Csv -NoTypeInformation"#;
    let Some(text) = crate::system::run_hidden("powershell", &["-NoProfile", "-NonInteractive", "-Command", script]) else { return (vec![], vec![]) };
    let mut pools: Vec<Pool> = Vec::new();
    let mut free: Vec<FreeDisk> = Vec::new();
    for line in text.lines().skip(1) {
        let f = crate::system::csv_fields(line.trim());
        if f.len() < 11 {
            continue;
        }
        let num = |s: &str| s.parse::<u64>().unwrap_or(0);
        let (size, used) = (num(&f[3]), num(&f[4]));
        match f[0].as_str() {
            "P" => pools.push(Pool {
                name: f[1].clone(),
                health: f[2].clone(),
                size,
                used,
                clustered: f[5].eq_ignore_ascii_case("True"),
                read_only: f[6].eq_ignore_ascii_case("True"),
                ..Default::default()
            }),
            "D" => {
                if let Some(p) = pools.last_mut() {
                    p.disks.push(PoolDisk {
                        name: f[1].clone(),
                        media: f[2].clone(),
                        size,
                        used,
                        id: f[5].clone(),
                        number: f[6].clone(),
                        bus: f[7].clone(),
                        usage: f[8].clone(),
                        health: f[9].clone(),
                        status: f[10].clone(),
                    });
                }
            }
            "V" => {
                if let Some(p) = pools.last_mut() {
                    let mut it = f[5].split('|').map(|v| v.trim().parse::<u32>().unwrap_or(0));
                    let (copies, redundancy, columns) = (it.next().unwrap_or(0), it.next().unwrap_or(0), it.next().unwrap_or(0));
                    p.spaces.push(PoolSpace {
                        name: f[1].clone(),
                        resiliency: f[2].clone(),
                        copies,
                        redundancy,
                        columns,
                        size,
                        footprint: used,
                        thin: f[6].eq_ignore_ascii_case("Thin"),
                        health: f[7].clone(),
                        letters: f[8].clone(),
                    });
                }
            }
            "F" => free.push(FreeDisk {
                name: f[1].clone(),
                media: f[2].clone(),
                size,
                id: f[5].clone(),
                number: f[6].clone(),
                bus: f[7].clone(),
                can_pool: f[8].eq_ignore_ascii_case("True"),
                reason: reason_words(&f[9]),
            }),
            _ => {}
        }
    }
    (pools, free)
}

// ---------------- Safety checks before removing a drive ----------------

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Level {
    Pass,
    Warn,
    Fail,
}

#[derive(Clone, Debug)]
pub struct Check {
    pub level: Level,
    pub title: String,
    pub detail: String,
}

#[derive(Clone, Debug, Default)]
pub struct RemovalPlan {
    pub checks: Vec<Check>,
    /// Removing now could lose data (or the cluster owns the drives): no way to go ahead.
    pub blocked: bool,
    /// Why it's blocked: "degraded", "drives", "space", "cluster".
    pub reasons: Vec<&'static str>,
    pub new_size: u64,
}

/// Can `id` leave `pool` without losing anything? Every Fail blocks the removal outright.
pub fn removal_plan(pool: &Pool, id: &str) -> Option<RemovalPlan> {
    let human = size_text;
    let d = pool.disks.iter().find(|d| d.id == id)?;
    let mut plan = RemovalPlan { new_size: pool.size.saturating_sub(d.size), ..Default::default() };
    let add = |plan: &mut RemovalPlan, level: Level, title: String, detail: String, why: &'static str| {
        if level == Level::Fail {
            plan.blocked = true;
            if !plan.reasons.contains(&why) {
                plan.reasons.push(why);
            }
        }
        plan.checks.push(Check { level, title, detail });
    };

    if pool.clustered {
        add(&mut plan, Level::Fail, "This is a cluster pool".into(), "Storage Spaces Direct drives are managed by the cluster — use Failover Cluster Manager or Windows Admin Center.".into(), "cluster");
    } else if pool.read_only {
        add(&mut plan, Level::Fail, "The pool is read-only".into(), "Windows has locked it, so drives can't be changed.".into(), "cluster");
    }

    // 1. Health: every file must still have its copies somewhere else.
    let broken: Vec<String> = pool.disks.iter().filter(|x| x.id != id && !x.ok()).map(|x| format!("{} is {}", x.label(), x.problem().unwrap_or_default())).collect();
    let simple_spaces: Vec<String> = pool.spaces.iter().filter(|s| !s.redundant()).map(|s| s.display()).collect();
    if !broken.is_empty() {
        add(&mut plan, Level::Fail, "The pool is degraded".into(), format!("{}, so some files may already have only one copy — taking out another drive could lose them.", broken.join(" and ")), "degraded");
    } else if !d.ok() {
        if simple_spaces.is_empty() {
            add(&mut plan, Level::Warn, "This drive isn't working properly".into(), format!("It's {}. Its copies will be rebuilt on the other drives from the copies they already hold.", d.problem().unwrap_or_default()), "");
        } else {
            add(&mut plan, Level::Fail, "This drive is failing and some data has no copy".into(), format!("{} keep only one copy, so what's on this drive can't be rebuilt. Copy those files somewhere safe first.", simple_spaces.join(", ")), "degraded");
        }
    } else if let Some(s) = pool.spaces.iter().find(|s| !s.healthy()) {
        add(&mut plan, Level::Fail, "A storage space needs a repair".into(), format!("{} is {} — repair the pool first.", s.display(), s.health.to_lowercase()), "degraded");
    } else {
        add(&mut plan, Level::Pass, "Pool is healthy".into(), if simple_spaces.is_empty() { "Every file has all its copies.".into() } else { "Its data will be moved, so nothing is lost.".into() }, "");
    }

    // 2. Enough working drives must stay for every space's layout.
    let stay: Vec<&PoolDisk> = pool.disks.iter().filter(|x| x.id != id && x.ok() && x.takes_data()).collect();
    let mut short = false;
    for s in &pool.spaces {
        let need = s.min_drives();
        if stay.len() < need {
            short = true;
            add(&mut plan, Level::Fail, "Not enough drives would stay".into(), format!("{} is a {} and needs {} working drives; only {} would be left.", s.display(), s.kind().to_lowercase(), need, stay.len()), "drives");
        }
    }
    if !short {
        let names: Vec<String> = stay.iter().map(|x| x.label()).collect();
        let need = pool.spaces.iter().map(|s| s.min_drives()).max().unwrap_or(1);
        if pool.spaces.is_empty() {
            add(&mut plan, Level::Pass, "No storage spaces use this pool yet".into(), "Nothing needs moving.".into(), "");
        } else {
            add(&mut plan, Level::Pass, "Enough drives stay".into(), format!("The storage spaces need {need}; {} stay.", if names.is_empty() { "none".to_string() } else { names.join(", ") }), "");
        }
    }

    // 3. Free space on the drives that stay must hold what's on this one.
    let free_others: u64 = stay.iter().map(|x| x.size.saturating_sub(x.used)).sum();
    if d.used > free_others {
        add(&mut plan, Level::Fail, "Not enough free space".into(), format!("Its {} won't fit in the {} free on the other drives.", human(d.used), human(free_others)), "space");
    } else {
        add(&mut plan, Level::Pass, "Enough free space".into(), format!("Its {} fits in the {} free on the other drives.", human(d.used), human(free_others)), "");
    }

    // 4. The pool gets smaller (a warning, not a block).
    let after_free = free_others.saturating_sub(d.used);
    let promised = pool.promised();
    let thin_note = if promised > plan.new_size {
        let names: Vec<String> = pool.spaces.iter().filter(|s| s.thin).map(|s| s.display()).collect();
        format!(" {} can grow to {} (thin), more than the pool will hold — keep an eye on free space.", names.join(", "), human(promised))
    } else {
        String::new()
    };
    let shrink = format!("{} → {}, about {} free afterwards.{}", human(pool.size), human(plan.new_size), human(after_free), thin_note);
    add(&mut plan, Level::Warn, "The pool gets smaller".into(), shrink, "");
    Some(plan)
}

// ---------------- Pool jobs (elevated) ----------------

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum PoolAction {
    #[default]
    Rebalance,
    Add,
    Remove,
    Repair,
}

#[derive(Clone, Debug, Default)]
pub struct PoolStatus {
    pub running: bool,
    pub percent: Option<f32>,
    /// (message, success)
    pub result: Option<(String, bool)>,
    pub action: PoolAction,
    pub pool: String,
    /// Drive(s) being added or removed, e.g. "Disk 2".
    pub disk: String,
    /// 1 Prepare, 2 Move data / rebuild, 3 Take out.
    pub step: u8,
    pub stopping: bool,
    /// Goes up each time a job ends, so the page knows to re-read the pools.
    pub finished: u32,
}

pub type PoolShared = Arc<Mutex<PoolStatus>>;

fn ps_quote(s: &str) -> String {
    s.replace('\'', "''")
}

fn pool_stop_file() -> PathBuf {
    dir().unwrap_or_default().join("pool_stop")
}

/// Ask a running remove/rebalance to stop. Data stays safe: the drive is put back in use.
pub fn stop_pool_job(status: &PoolShared) {
    let _ = std::fs::write(pool_stop_file(), "stop");
    if let Ok(mut s) = status.lock() {
        s.stopping = true;
    }
}

/// Rebalance a pool with Optimize-StoragePool, then follow its storage job to the end.
pub fn rebalance_pool(name: String, status: PoolShared, ctx: eframe::egui::Context) {
    let body = format!("$sp = Get-StoragePool -FriendlyName '{}' -ErrorAction Stop\nSay 'STEP|2'\nOptimize-StoragePool -InputObject $sp -ErrorAction Stop | Out-Null\nif (-not (Wait-Jobs)) {{ Say 'RESULT|STOPPED'; return }}\nSay 'RESULT|OK'\n", ps_quote(&name));
    run_pool_job(PoolAction::Rebalance, name.clone(), String::new(), body, format!("Pool \"{name}\" is rebalanced — data is now spread across its drives"), status, ctx);
}

/// Add empty drives (by UniqueId) to a pool, optionally rebalancing afterwards.
pub fn add_pool_disks(pool: String, ids: Vec<String>, labels: String, rebalance: bool, status: PoolShared, ctx: eframe::egui::Context) {
    let list = ids.iter().map(|i| format!("'{}'", ps_quote(i))).collect::<Vec<_>>().join(",");
    let body = format!(
        "$ids = @({list})\n$pds = @(Get-PhysicalDisk -CanPool $true -ErrorAction Stop | Where-Object {{ $ids -contains \"$($_.UniqueId)\" }})\nif ($pds.Count -ne $ids.Count) {{ throw 'A chosen drive can no longer be added (it may have been used or unplugged). Nothing was changed.' }}\nSay 'STEP|1'\nAdd-PhysicalDisk -StoragePoolFriendlyName '{p}' -PhysicalDisks $pds -ErrorAction Stop\nSay 'STEP|2'\nif (${reb}) {{ $sp = Get-StoragePool -FriendlyName '{p}' -ErrorAction Stop; Optimize-StoragePool -InputObject $sp -ErrorAction SilentlyContinue | Out-Null; Wait-Jobs | Out-Null }}\nSay 'RESULT|OK'\n",
        p = ps_quote(&pool),
        reb = if rebalance { "true" } else { "false" }
    );
    let ok = format!("{labels} added to \"{pool}\"{}", if rebalance { " and the pool is rebalanced" } else { "" });
    run_pool_job(PoolAction::Add, pool, labels, body, ok, status, ctx);
}

/// Take a drive out of a pool safely: retire it (no new data), move/rebuild its data onto the
/// other drives, check nothing is left on it, then remove it. If anything fails or the person
/// stops it, the drive is put back in use and nothing is removed.
pub fn remove_pool_disk(pool: String, id: String, label: String, status: PoolShared, ctx: eframe::egui::Context) {
    let body = format!(
        r#"$pd = Get-PhysicalDisk -UniqueId '{id}' -ErrorAction Stop
$was = "$($pd.Usage)"
$back = $was -replace '[- ]', ''
if ($back -eq '' -or $back -eq 'Retired') {{ $back = 'AutoSelect' }}
$retiredHere = $false
try {{
  Say 'STEP|1'
  if ($was -ne 'Retired') {{ Set-PhysicalDisk -UniqueId '{id}' -Usage Retired -ErrorAction Stop; $retiredHere = $true }}
  Say 'STEP|2'
  $pd = Get-PhysicalDisk -UniqueId '{id}' -ErrorAction Stop
  foreach ($vd in @(Get-VirtualDisk -PhysicalDisk $pd -ErrorAction SilentlyContinue)) {{ Repair-VirtualDisk -InputObject $vd -AsJob -ErrorAction Stop | Out-Null }}
  Start-Sleep -Seconds 3
  if (-not (Wait-Jobs)) {{ throw 'STOPPED' }}
  $pd = Get-PhysicalDisk -UniqueId '{id}' -ErrorAction Stop
  if (@(Get-VirtualDisk -PhysicalDisk $pd -ErrorAction SilentlyContinue).Count -gt 0) {{
    $sp = Get-StoragePool -FriendlyName '{p}' -ErrorAction Stop
    Optimize-StoragePool -InputObject $sp -ErrorAction SilentlyContinue | Out-Null
    Start-Sleep -Seconds 3
    if (-not (Wait-Jobs)) {{ throw 'STOPPED' }}
    $pd = Get-PhysicalDisk -UniqueId '{id}' -ErrorAction Stop
  }}
  if (@(Get-VirtualDisk -PhysicalDisk $pd -ErrorAction SilentlyContinue).Count -gt 0) {{ throw 'Some data could not be moved off this drive, so it was put back in use and nothing was removed.' }}
  Say 'STEP|3'
  Remove-PhysicalDisk -StoragePoolFriendlyName '{p}' -PhysicalDisks $pd -Confirm:$false -ErrorAction Stop
  Say 'RESULT|OK'
}} catch {{
  if ($retiredHere) {{ try {{ Set-PhysicalDisk -UniqueId '{id}' -Usage $back -ErrorAction Stop }} catch {{}} }}
  throw
}}
"#,
        id = ps_quote(&id),
        p = ps_quote(&pool)
    );
    let ok = format!("{label} was taken out of \"{pool}\" — it's empty and can be unplugged or reused");
    run_pool_job(PoolAction::Remove, pool, label, body, ok, status, ctx);
}

/// Rebuild missing copies (Repair-VirtualDisk on every space that isn't healthy).
pub fn repair_pool(pool: String, status: PoolShared, ctx: eframe::egui::Context) {
    let body = format!(
        "$sp = Get-StoragePool -FriendlyName '{p}' -ErrorAction Stop\nSay 'STEP|2'\nforeach ($vd in @($sp | Get-VirtualDisk -ErrorAction SilentlyContinue)) {{ if (\"$($vd.HealthStatus)\" -ne 'Healthy' -or \"$(@($vd.OperationalStatus) -join ',')\" -ne 'OK') {{ Repair-VirtualDisk -InputObject $vd -AsJob -ErrorAction Stop | Out-Null }} }}\nStart-Sleep -Seconds 3\nif (-not (Wait-Jobs)) {{ Say 'RESULT|STOPPED'; return }}\nSay 'RESULT|OK'\n",
        p = ps_quote(&pool)
    );
    let ok = format!("\"{pool}\" is repaired — missing copies were rebuilt");
    run_pool_job(PoolAction::Repair, pool, String::new(), body, ok, status, ctx);
}

/// Runs one pool script elevated and follows its log until RESULT.
fn run_pool_job(action: PoolAction, pool: String, disk: String, body: String, ok_msg: String, status: PoolShared, ctx: eframe::egui::Context) {
    if let Ok(mut s) = status.lock() {
        let finished = s.finished;
        *s = PoolStatus { running: true, action, pool: pool.clone(), disk: disk.clone(), finished, ..Default::default() };
    }
    std::thread::spawn(move || {
        let Ok(d) = dir() else {
            if let Ok(mut s) = status.lock() {
                s.running = false;
                s.stopping = false;
                s.result = Some(("Couldn't prepare the job".into(), false));
                s.finished += 1;
            }
            ctx.request_repaint();
            return;
        };
        let log = d.join("pool.txt");
        let stop = pool_stop_file();
        let _ = std::fs::remove_file(&log);
        let _ = std::fs::remove_file(&stop);
        let script = format!(
            "$log = '{log}'\n$stop = '{stop}'\nfunction Say($t) {{ $t | Out-File -Append -Encoding utf8 $log }}\nfunction Wait-Jobs {{ $t = Get-Date; do {{ $j = @(Get-StorageJob -ErrorAction SilentlyContinue | Where-Object {{ \"$($_.JobState)\" -eq 'Running' }}); if ($j.Count -gt 0) {{ Say \"PROGRESS|$(($j | Measure-Object PercentComplete -Average).Average)\"; if (Test-Path $stop) {{ return $false }}; Start-Sleep -Seconds 5 }} }} while ($j.Count -gt 0 -and ((Get-Date) - $t).TotalHours -lt 72); return $true }}\ntry {{\n{body}}} catch {{ $m = \"$($_.Exception.Message)\"; if ($m -eq 'STOPPED') {{ Say 'RESULT|STOPPED' }} else {{ Say \"RESULT|ERR|$m\" }} }}\n",
            log = ps_quote(&log.display().to_string()),
            stop = ps_quote(&stop.display().to_string()),
        );
        let sp = d.join("pool.ps1");
        let finish = |res: (String, bool)| {
            if let Ok(mut s) = status.lock() {
                s.running = false;
                s.stopping = false;
                s.result = Some(res);
                s.finished += 1;
            }
        };
        // UTF-8 with BOM so Windows PowerShell 5.1 reads names with accents correctly.
        let mut bytes = vec![0xEF, 0xBB, 0xBF];
        bytes.extend_from_slice(script.as_bytes());
        if std::fs::write(&sp, bytes).is_err() {
            finish(("Couldn't prepare the job".into(), false));
            ctx.request_repaint();
            return;
        }
        let started = crate::system::run_elevated("powershell", &format!("-NoProfile -ExecutionPolicy Bypass -File \"{}\"", sp.display()), false);
        if !started {
            finish(("Nothing was changed — the Windows permission prompt was cancelled.".into(), false));
            ctx.request_repaint();
            return;
        }
        let t0 = std::time::Instant::now();
        loop {
            std::thread::sleep(std::time::Duration::from_secs(1));
            let text = read(&log);
            let pct = text.lines().filter_map(|l| l.trim().strip_prefix("PROGRESS|")).filter_map(|v| v.trim().parse::<f32>().ok()).last();
            let step = text.lines().filter_map(|l| l.trim().strip_prefix("STEP|")).filter_map(|v| v.trim().parse::<u8>().ok()).last();
            if let Some(r) = text.lines().find_map(|l| l.trim().strip_prefix("RESULT|")) {
                let r = r.trim();
                let res = if r.starts_with("OK") {
                    (ok_msg.clone(), true)
                } else if r.starts_with("STOPPED") {
                    (if disk.is_empty() { "Stopped — nothing was lost".to_string() } else { format!("Stopped — {disk} is back in use and nothing was removed") }, false)
                } else {
                    let msg = r.trim_start_matches("ERR|").trim();
                    let low = msg.to_lowercase();
                    let why = if low.contains("execution") && low.contains("policy") || low.contains("not digitally signed") {
                        "this PC only allows signed PowerShell scripts (a domain policy), so Windows blocked the job".to_string()
                    } else {
                        msg.to_string()
                    };
                    (format!("Couldn't finish: {why}"), false)
                };
                finish(res);
                break;
            }
            if let Ok(mut s) = status.lock() {
                s.percent = pct;
                if let Some(st) = step {
                    s.step = st;
                }
            }
            ctx.request_repaint();
            if t0.elapsed().as_secs() > 73 * 3600 {
                finish(("No result was reported".into(), false));
                break;
            }
        }
        let _ = std::fs::remove_file(&stop);
        ctx.request_repaint();
    });
}

// ---------------- Windows Storage Sense ----------------
//
// Settings live in HKCU\Software\Microsoft\Windows\CurrentVersion\StorageSense\Parameters\StoragePolicy
// (no admin rights needed): "01" on/off, "2048" run frequency (1 daily, 7 weekly, 30 monthly,
// 0 when disk space is low), "04" delete temporary files, "08"/"256" Recycle Bin on/after N days,
// "32"/"512" Downloads on/after N days. "Optimise" runs Windows' own Storage Sense task
// \Microsoft\Windows\DiskFootprint\StorageSense.

const SENSE_KEY: &str = r"HKCU\Software\Microsoft\Windows\CurrentVersion\StorageSense\Parameters\StoragePolicy";

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct SenseSettings {
    pub on: bool,
    /// 1, 7, 30, or 0 = when disk space is low.
    pub frequency: u32,
    pub temp_files: bool,
    /// 0 = never, otherwise days (1, 14, 30, 60).
    pub recycle_days: u32,
    /// 0 = never, otherwise days (1, 14, 30, 60).
    pub downloads_days: u32,
}

pub fn sense_settings() -> SenseSettings {
    let vals: Vec<(String, u32)> = crate::system::reg_query(SENSE_KEY, false)
        .into_iter()
        .flat_map(|(_, v)| v)
        .map(|v| (v.name, u32::from_str_radix(v.data.trim().trim_start_matches("0x"), 16).unwrap_or(0)))
        .collect();
    let get = |n: &str| vals.iter().find(|(k, _)| k == n).map(|(_, v)| *v);
    SenseSettings {
        on: get("01") == Some(1),
        frequency: get("2048").unwrap_or(0),
        temp_files: get("04").unwrap_or(1) == 1,
        recycle_days: if get("08") == Some(1) { get("256").unwrap_or(30) } else { 0 },
        downloads_days: if get("32") == Some(1) { get("512").unwrap_or(0) } else { 0 },
    }
}

fn set_dword(name: &str, v: u32) -> bool {
    crate::system::run_hidden_ok("reg", &["add", SENSE_KEY, "/v", name, "/t", "REG_DWORD", "/d", &v.to_string(), "/f"])
}

pub fn save_sense_settings(s: &SenseSettings) -> bool {
    let mut ok = set_dword("01", s.on as u32);
    ok &= set_dword("2048", s.frequency);
    ok &= set_dword("04", s.temp_files as u32);
    ok &= set_dword("08", (s.recycle_days > 0) as u32);
    if s.recycle_days > 0 {
        ok &= set_dword("256", s.recycle_days);
    }
    ok &= set_dword("32", (s.downloads_days > 0) as u32);
    if s.downloads_days > 0 {
        ok &= set_dword("512", s.downloads_days);
    }
    ok
}

/// Free space on the Windows drive, in bytes.
fn system_free() -> u64 {
    let sys = std::env::var("SystemDrive").unwrap_or_else(|_| "C:".into()).chars().next().unwrap_or('C');
    crate::wiper::drives().into_iter().find(|d| d.letter.eq_ignore_ascii_case(&sys)).map(|d| d.free).unwrap_or(0)
}

#[derive(Clone, Debug, Default)]
pub struct SenseStatus {
    pub running: bool,
    /// (message, success)
    pub result: Option<(String, bool)>,
}

pub type SenseShared = Arc<Mutex<SenseStatus>>;

/// Run Storage Sense now (Windows' own task) and report the space it freed on the Windows drive.
pub fn run_storage_sense(status: SenseShared, ctx: eframe::egui::Context) {
    if let Ok(mut s) = status.lock() {
        *s = SenseStatus { running: true, result: None };
    }
    std::thread::spawn(move || {
        let before = system_free();
        let ps = |cmd: &str| crate::system::run_hidden("powershell", &["-NoProfile", "-NonInteractive", "-Command", cmd]).unwrap_or_default();
        let started = ps("try { Start-ScheduledTask -TaskPath '\\Microsoft\\Windows\\DiskFootprint\\' -TaskName 'StorageSense' -ErrorAction Stop; 'OK' } catch { 'ERR ' + $_.Exception.Message }");
        let result = if !started.contains("OK") {
            (format!("Couldn't start Storage Sense: {}", started.trim().trim_start_matches("ERR ")), false)
        } else {
            // Wait for the task to finish (it returns to 'Ready'), up to 15 minutes.
            let t0 = std::time::Instant::now();
            std::thread::sleep(std::time::Duration::from_secs(3));
            while t0.elapsed().as_secs() < 900 {
                let state = ps("(Get-ScheduledTask -TaskPath '\\Microsoft\\Windows\\DiskFootprint\\' -TaskName 'StorageSense').State");
                if !state.to_lowercase().contains("running") {
                    break;
                }
                std::thread::sleep(std::time::Duration::from_secs(2));
            }
            let after = system_free();
            let freed = after.saturating_sub(before);
            if freed > 0 {
                (format!("Storage Sense finished — {} freed on the Windows drive", crate::rules::human(freed)), true)
            } else {
                ("Storage Sense finished — nothing more to clean with the current settings".to_string(), true)
            }
        };
        if let Ok(mut s) = status.lock() {
            s.running = false;
            s.result = Some(result);
        }
        ctx.request_repaint();
    });
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Job {
    Optimise(OptMode),
    OfflineRepair,
}

impl Job {
    pub fn label(self) -> &'static str {
        match self {
            Job::Optimise(m) => m.title(),
            Job::OfflineRepair => "Offline repair",
        }
    }
}

/// Optimize-Volume operations (Microsoft's documented switches). Automatic passes no switch, so
/// Windows picks per drive type: HDD / fixed VHD / Storage Space → -Analyze -Defrag; tiered
/// Storage Space → -TierOptimize; SSD with TRIM → -ReTrim; thinly provisioned / dynamic VHD →
/// -Analyze -SlabConsolidate -ReTrim; SSD without TRIM, removable FAT, unknown → nothing.
#[derive(Clone, Copy, PartialEq, Eq, Debug, Default)]
pub enum OptMode {
    #[default]
    Auto,
    Analyze,
    ReTrim,
    Defrag,
    SlabConsolidate,
    TierOptimize,
}

impl OptMode {
    pub const ALL: [OptMode; 6] = [OptMode::Auto, OptMode::Analyze, OptMode::ReTrim, OptMode::Defrag, OptMode::SlabConsolidate, OptMode::TierOptimize];

    pub fn switch(self) -> &'static str {
        match self {
            OptMode::Auto => "",
            OptMode::Analyze => "-Analyze",
            OptMode::ReTrim => "-ReTrim",
            OptMode::Defrag => "-Defrag",
            OptMode::SlabConsolidate => "-SlabConsolidate",
            OptMode::TierOptimize => "-TierOptimize",
        }
    }

    pub fn label(self) -> &'static str {
        match self {
            OptMode::Auto => "Automatic (recommended)",
            OptMode::Analyze => "Analyse only",
            OptMode::ReTrim => "TRIM",
            OptMode::Defrag => "Defragment",
            OptMode::SlabConsolidate => "Slab consolidation",
            OptMode::TierOptimize => "Tier optimisation",
        }
    }

    pub fn best_for(self) -> &'static str {
        match self {
            OptMode::Auto => "Any drive",
            OptMode::Analyze => "Checking before you optimise",
            OptMode::ReTrim => "SSDs and thin Storage Spaces",
            OptMode::Defrag => "Hard disks and Storage Spaces on hard disks",
            OptMode::SlabConsolidate => "Thin Storage Spaces",
            OptMode::TierOptimize => "Tiered Storage Spaces (SSD + HDD)",
        }
    }

    pub fn title(self) -> &'static str {
        match self {
            OptMode::Auto => "Optimise",
            OptMode::Analyze => "Analyze",
            OptMode::ReTrim => "TRIM",
            OptMode::Defrag => "Defragment",
            OptMode::SlabConsolidate => "Slab consolidation",
            OptMode::TierOptimize => "Tier optimisation",
        }
    }

    pub fn explain(self) -> &'static str {
        match self {
            OptMode::Auto => "Windows does the right job for each drive type — shown under each drive above.",
            OptMode::Analyze => "Checks how fragmented each drive is and reports it. Nothing is changed.",
            OptMode::ReTrim => "Tells the drive which space is free so it can clear it ahead of time. Keeps SSDs fast and gives unused space in a thin Storage Space back to the pool.",
            OptMode::Defrag => "Puts the pieces of each file back together so a hard disk reads them in one go. Not needed for SSDs.",
            OptMode::SlabConsolidate => "Packs a thin Storage Space's data into fewer blocks (slabs) so emptied blocks go back to the pool for other drives to use.",
            OptMode::TierOptimize => "Moves the files you use most onto the fast SSD part of a tiered Storage Space and the rest onto the hard disks.",
        }
    }
}

#[derive(Clone, Debug, Default)]
pub struct StorageStatus {
    pub running: bool,
    pub current: Option<char>,
    pub last_line: String,
    /// (drive, success, plain result)
    pub results: Vec<(char, bool, String)>,
    pub cancelled: bool,
}

pub type Shared = Arc<Mutex<StorageStatus>>;

fn dir() -> std::io::Result<PathBuf> {
    crate::system::work_dir("storage")
}

fn read(p: &PathBuf) -> String {
    let Ok(b) = std::fs::read(p) else { return String::new() };
    if b.starts_with(&[0xFF, 0xFE]) {
        let v: Vec<u16> = b[2..].chunks_exact(2).map(|c| u16::from_le_bytes([c[0], c[1]])).collect();
        String::from_utf16_lossy(&v)
    } else {
        String::from_utf8_lossy(b.strip_prefix(&[0xEF, 0xBB, 0xBF]).unwrap_or(&b)).to_string()
    }
}

fn last_line(t: &str) -> String {
    t.lines().map(|l| l.trim()).filter(|l| !l.is_empty() && !l.starts_with("RESULT|")).last().unwrap_or("").chars().take(160).collect()
}

/// Plain result from the RESULT line and output.
fn verdict(job: Job, text: &str) -> (bool, String) {
    let result = text.lines().find_map(|l| l.trim().strip_prefix("RESULT|")).unwrap_or("").trim().to_string();
    match job {
        Job::Optimise(m) => {
            if !result.starts_with("OK") {
                let msg = result.trim_start_matches("ERR|").trim();
                let low = msg.to_lowercase();
                let why = if low.contains("not supported") || low.contains("hardware") {
                    format!("{} isn't supported on this drive", m.title())
                } else {
                    format!("Couldn't run {}: {msg}", m.title())
                };
                return (false, why);
            }
            (true, optimise_summary(m, text))
        }
        Job::OfflineRepair => match result.as_str() {
            "NoErrorsFound" => (true, "No errors found".into()),
            "ErrorsFixed" | "Fixed" => (true, "Errors were found and fixed".into()),
            "ErrorsNotFixed" => (false, "Errors were found but couldn't all be fixed".into()),
            "SpotFixRequired" | "ScanRequired" => (false, "Windows needs a scan/fix at the next restart — restart your PC".into()),
            r if r.starts_with("ERR|") => {
                let msg = r.trim_start_matches("ERR|");
                if msg.to_lowercase().contains("in use") || msg.to_lowercase().contains("access") {
                    (false, "The drive is in use (e.g. the Windows drive) — close programs using it or run the repair after a restart".into())
                } else {
                    (false, format!("Couldn't repair: {msg}"))
                }
            }
            r => (!r.is_empty(), if r.is_empty() { "No result was reported".into() } else { r.to_string() }),
        },
    }
}

/// Plain summary of Optimize-Volume's verbose report: which steps ran and the fragmentation left.
fn optimise_summary(m: OptMode, text: &str) -> String {
    let low = text.to_lowercase();
    let mut done = Vec::new();
    if low.contains("invoking analysis") || low.contains("analysis:") {
        done.push("analysed");
    }
    if low.contains("invoking defragmentation") || low.contains("defragmentation:") {
        done.push("defragmented");
    }
    if low.contains("invoking retrim") || low.contains("retrim:") {
        done.push("TRIM sent");
    }
    if low.contains("slab consolidation") {
        done.push("slabs consolidated");
    }
    if low.contains("tier optimization") || low.contains("tier optimisation") {
        done.push("tiers optimised");
    }
    // Last "fragmented space = N%" in the report (after defrag if it ran).
    let frag = text
        .lines()
        .filter_map(|l| {
            let l = l.to_lowercase();
            let i = l.find("fragmented space")?;
            let tail = &l[i..];
            let num: String = tail.chars().skip_while(|c| !c.is_ascii_digit()).take_while(|c| c.is_ascii_digit()).collect();
            num.parse::<u32>().ok()
        })
        .last();
    let mut s = if done.is_empty() {
        if m == OptMode::Auto { "Nothing needed for this drive type".to_string() } else { format!("{} finished", m.title()) }
    } else {
        let mut d = done.join(", ");
        if let Some(c) = d.get_mut(0..1) {
            c.make_ascii_uppercase();
        }
        d
    };
    if let Some(f) = frag {
        s += &format!(" · {f}% fragmented");
    }
    s
}

pub fn start(job: Job, letters: Vec<char>, status: Shared, ctx: eframe::egui::Context) {
    if let Ok(mut s) = status.lock() {
        *s = StorageStatus { running: true, ..Default::default() };
    }
    std::thread::spawn(move || {
        let Ok(d) = dir() else {
            if let Ok(mut s) = status.lock() {
                s.running = false;
                s.cancelled = true;
            }
            ctx.request_repaint();
            return;
        };
        for l in &letters {
            let _ = std::fs::remove_file(d.join(format!("{l}.txt")));
        }
        let done = d.join("done.txt");
        let _ = std::fs::remove_file(&done);
        let mut script = String::new();
        for l in &letters {
            let log = d.join(format!("{l}.txt"));
            let cmd = match job {
                // -Verbose (stream 4) carries the report, e.g. "fragmented space" and "Retrim".
                Job::Optimise(m) => format!("Optimize-Volume -DriveLetter {l} {} -Verbose -ErrorAction Stop 4>&1 | Out-String", m.switch()),
                Job::OfflineRepair => format!("(Repair-Volume -DriveLetter {l} -OfflineScanAndFix -ErrorAction Stop | Out-String).Trim()"),
            };
            let ok_line = match job {
                Job::Optimise(_) => "'RESULT|OK'".to_string(),
                Job::OfflineRepair => "\"RESULT|$($r.Trim())\"".to_string(),
            };
            script += &format!(
                "try {{ $r = {cmd}; $r | Out-File -Encoding utf8 '{log}'; {ok} | Out-File -Append -Encoding utf8 '{log}' }} catch {{ \"RESULT|ERR|$($_.Exception.Message)\" | Out-File -Encoding utf8 '{log}' }}\n",
                cmd = cmd,
                log = log.display(),
                ok = ok_line
            );
        }
        script += &format!("'done' | Out-File -Encoding ascii '{}'\n", done.display());
        let sp = d.join("storage.ps1");
        if std::fs::write(&sp, script).is_err() {
            if let Ok(mut s) = status.lock() {
                s.running = false;
                s.cancelled = true;
            }
            return;
        }
        let started = crate::system::run_elevated("powershell", &format!("-NoProfile -ExecutionPolicy Bypass -File \"{}\"", sp.display()), false);
        if !started {
            if let Ok(mut s) = status.lock() {
                s.running = false;
                s.cancelled = true;
            }
            ctx.request_repaint();
            return;
        }
        let t0 = std::time::Instant::now();
        let mut pending = letters.clone();
        while !pending.is_empty() && t0.elapsed().as_secs() < 6 * 3600 {
            std::thread::sleep(std::time::Duration::from_millis(800));
            let cur = pending[0];
            let text = read(&d.join(format!("{cur}.txt")));
            if text.contains("RESULT|") {
                let (ok, msg) = verdict(job, &text);
                if let Ok(mut s) = status.lock() {
                    s.results.push((cur, ok, msg));
                }
                pending.remove(0);
            } else if let Ok(mut s) = status.lock() {
                s.current = Some(cur);
                s.last_line = last_line(&text);
            }
            if done.exists() && pending.iter().all(|l| !read(&d.join(format!("{l}.txt"))).contains("RESULT|")) {
                // Finished without a result for the rest.
                for l in pending.drain(..) {
                    if let Ok(mut s) = status.lock() {
                        s.results.push((l, false, "No result was reported".into()));
                    }
                }
            }
            ctx.request_repaint();
        }
        if let Ok(mut s) = status.lock() {
            s.running = false;
            s.current = None;
        }
        ctx.request_repaint();
    });
}
