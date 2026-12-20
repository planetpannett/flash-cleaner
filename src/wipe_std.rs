//! Secure overwrite methods: what each pass writes, and where its random data comes from.
//!
//! Checked against VeraCrypt 1.26 (src/Common/Wipe.c and how Format/InPlace.c and
//! Driver/DriveFilter.c call it):
//!
//! * 3-pass US DoD 5220.22-M: pass 1 = 0x00, pass 2 = 0xFF, pass 3 = random.
//! * 7-pass US DoD 5220.22-M (ECE): pass 1 = random byte R0, pass 2 = its complement !R0,
//!   pass 3 = random, pass 4 = random byte R1, pass 5 = random byte R2, pass 6 = !R2,
//!   pass 7 = random. R0..R2 are picked fresh from the secure random generator for every
//!   wipe (VeraCrypt's `randChars[TC_WIPE_RAND_CHAR_COUNT]`).
//! * 35-pass Gutmann: passes 1–4 random, 5 = 0x55, 6 = 0xAA, 7–9 = 92 49 24 rotations,
//!   10–25 = 0x00, 0x11 … 0xFF, 26–28 = 92 49 24 rotations again, 29–31 = the inverted
//!   pattern (6D B6 DB rotations), 32–35 random.
//! * "Random" passes are cryptographically strong random data. VeraCrypt never uses a simple
//!   number generator for wiping (it uses its RNG pool or ChaCha20); this module asks Windows'
//!   system random generator (BCryptGenRandom), the same source Windows itself uses for keys.
//!
//! The other standards (HMG IS5, NSA 130-2, VSITR, RCMP TSSIT OPS-II, Schneier, Pfitzner) are
//! not in VeraCrypt; their passes follow each standard's published description.

/// What one overwrite pass writes.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Pass {
    /// The same byte everywhere.
    Byte(u8),
    /// A repeating three-byte pattern (Gutmann's MFM/RLL patterns).
    Three([u8; 3]),
    /// Fresh random data.
    Random,
    /// One random byte value, chosen once per wipe and repeated (DoD 7-pass; index 0–2).
    RandChar(u8),
    /// The complement (all bits flipped) of that chosen random byte.
    NotRandChar(u8),
}

use Pass::{Byte, NotRandChar, RandChar, Random, Three};

/// Secure overwrite methods. The first four are the original's (saved as 0–3); the rest are other published standards so every pass level has several choices.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum WipeMethod {
    Simple,
    Dod,
    Nsa,
    Gutmann,
    Random1,
    Hmg,
    Nsa1302,
    DodEce,
    Schneier,
    Vsitr,
    Rcmp,
    Pfitzner,
}

/// Gutmann's 35 passes, in the order VeraCrypt's Wipe35Gutmann writes them.
pub const GUTMANN: [Pass; 35] = [
    Random, Random, Random, Random,
    Byte(0x55), Byte(0xAA),
    Three([0x92, 0x49, 0x24]), Three([0x49, 0x24, 0x92]), Three([0x24, 0x92, 0x49]),
    Byte(0x00), Byte(0x11), Byte(0x22), Byte(0x33), Byte(0x44), Byte(0x55), Byte(0x66), Byte(0x77),
    Byte(0x88), Byte(0x99), Byte(0xAA), Byte(0xBB), Byte(0xCC), Byte(0xDD), Byte(0xEE), Byte(0xFF),
    Three([0x92, 0x49, 0x24]), Three([0x49, 0x24, 0x92]), Three([0x24, 0x92, 0x49]),
    Three([0x6D, 0xB6, 0xDB]), Three([0xB6, 0xDB, 0x6D]), Three([0xDB, 0x6D, 0xB6]),
    Random, Random, Random, Random,
];

impl WipeMethod {
    /// Shown grouped by pass level (1, 3, 7, 33–35); several standards at each level.
    pub const ALL: [WipeMethod; 12] = [
        WipeMethod::Simple,
        WipeMethod::Random1,
        WipeMethod::Dod,
        WipeMethod::Hmg,
        WipeMethod::Nsa1302,
        WipeMethod::Nsa,
        WipeMethod::DodEce,
        WipeMethod::Schneier,
        WipeMethod::Vsitr,
        WipeMethod::Rcmp,
        WipeMethod::Pfitzner,
        WipeMethod::Gutmann,
    ];

    /// Saved number: the original's 0–3 stay the same, newer methods follow.
    pub fn code(self) -> usize {
        match self {
            WipeMethod::Simple => 0,
            WipeMethod::Dod => 1,
            WipeMethod::Nsa => 2,
            WipeMethod::Gutmann => 3,
            WipeMethod::Random1 => 4,
            WipeMethod::Hmg => 5,
            WipeMethod::Nsa1302 => 6,
            WipeMethod::DodEce => 7,
            WipeMethod::Schneier => 8,
            WipeMethod::Vsitr => 9,
            WipeMethod::Rcmp => 10,
            WipeMethod::Pfitzner => 11,
        }
    }

    pub fn from_code(c: usize) -> WipeMethod {
        WipeMethod::ALL.into_iter().find(|m| m.code() == c).unwrap_or(WipeMethod::Simple)
    }

    /// Method name without the pass count.
    pub fn name(self) -> &'static str {
        match self {
            WipeMethod::Simple => "Simple Overwrite (zeros, NIST 800-88 Clear)",
            WipeMethod::Random1 => "Random Data",
            WipeMethod::Dod => "US DoD 5220.22-M",
            WipeMethod::Hmg => "HMG IS5 Enhanced (UK)",
            WipeMethod::Nsa1302 => "NSA 130-2",
            WipeMethod::Nsa => "NSA",
            WipeMethod::DodEce => "US DoD 5220.22-M ECE",
            WipeMethod::Schneier => "Bruce Schneier",
            WipeMethod::Vsitr => "VSITR (Germany)",
            WipeMethod::Rcmp => "RCMP TSSIT OPS-II (Canada)",
            WipeMethod::Pfitzner => "Pfitzner",
            WipeMethod::Gutmann => "Gutmann",
        }
    }

    pub fn label(self) -> String {
        let p = self.passes();
        format!("{} ({} pass{})", self.name(), p, if p == 1 { "" } else { "es" })
    }

    /// The passes, in order, as each standard describes them.
    pub fn pattern(self) -> Vec<Pass> {
        match self {
            WipeMethod::Simple => vec![Byte(0x00)],
            WipeMethod::Random1 => vec![Random],
            // VeraCrypt Wipe3Dod5220; HMG IS5 Enhanced uses the same three passes.
            WipeMethod::Dod | WipeMethod::Hmg => vec![Byte(0x00), Byte(0xFF), Random],
            WipeMethod::Nsa1302 => vec![Random, Random, Byte(0x00)],
            WipeMethod::Nsa => vec![Random, Random, Byte(0x00), Random, Random, Byte(0x00), Random],
            // VeraCrypt Wipe7Dod5220: R0, !R0, random, R1, R2, !R2, random.
            WipeMethod::DodEce => vec![RandChar(0), NotRandChar(0), Random, RandChar(1), RandChar(2), NotRandChar(2), Random],
            WipeMethod::Schneier => vec![Byte(0xFF), Byte(0x00), Random, Random, Random, Random, Random],
            WipeMethod::Vsitr => vec![Byte(0x00), Byte(0xFF), Byte(0x00), Byte(0xFF), Byte(0x00), Byte(0xFF), Byte(0xAA)],
            WipeMethod::Rcmp => vec![Byte(0x00), Byte(0xFF), Byte(0x00), Byte(0xFF), Byte(0x00), Byte(0xFF), Random],
            WipeMethod::Pfitzner => vec![Random; 33],
            WipeMethod::Gutmann => GUTMANN.to_vec(),
        }
    }

    /// Pass counts. The original's four come from its secure-delete context builder:
    /// 1 → method 0, 3 → 1, 7 → 2, 35 (0x23) → 3.
    pub fn passes(self) -> u32 {
        self.pattern().len() as u32
    }

    /// One plain sentence on what the method does.
    pub fn about(self) -> &'static str {
        match self {
            WipeMethod::Simple => "One pass of zeros — what NIST SP 800-88 accepts for modern drives.",
            WipeMethod::Random1 => "One pass of secure random data (VeraCrypt's 1-pass mode).",
            WipeMethod::Dod => "Zeros, ones, then secure random data (US Department of Defense; VeraCrypt's 3-pass mode).",
            WipeMethod::Hmg => "Zeros, ones, then secure random data (UK government standard).",
            WipeMethod::Nsa1302 => "Two random passes, then zeros (US National Security Agency).",
            WipeMethod::Nsa => "Random and zero passes alternating, ending with random data.",
            WipeMethod::DodEce => "A random byte and its complement, random data, two more random bytes, a complement, then random data (VeraCrypt's 7-pass DoD mode).",
            WipeMethod::Schneier => "Ones, zeros, then five random passes.",
            WipeMethod::Vsitr => "Six alternating zero/one passes, then a final 0xAA pattern (German BSI).",
            WipeMethod::Rcmp => "Six alternating zero/one passes, then random data (Royal Canadian Mounted Police).",
            WipeMethod::Pfitzner => "33 passes of random data.",
            WipeMethod::Gutmann => "35 passes made for old magnetic disks: random, 27 fixed patterns, random (VeraCrypt's 35-pass mode).",
        }
    }
}

/// Plain description of one pass, for progress text.
pub fn pass_text(pass: Pass, rng: &WipeRng) -> String {
    match pass {
        Byte(b) => format!("pattern 0x{b:02X}"),
        Three(p) => format!("pattern {:02X} {:02X} {:02X}", p[0], p[1], p[2]),
        Random => "random data".into(),
        RandChar(i) => format!("pattern 0x{:02X}", rng.chars[(i as usize) % 3]),
        NotRandChar(i) => format!("pattern 0x{:02X}", !rng.chars[(i as usize) % 3]),
    }
}

/// Whether a pass writes the same bytes in every block (so a buffer can be filled once).
pub fn is_constant(pass: Pass) -> bool {
    matches!(pass, Byte(_) | RandChar(_) | NotRandChar(_))
}

/// Random data for one wipe: secure random bytes from Windows, plus the three random byte
/// values the DoD 7-pass method repeats. Create one per file or per drive wipe.
pub struct WipeRng {
    pub chars: [u8; 3],
    /// Only used when the system generator can't be reached (never expected on Windows).
    fallback: u64,
}

impl WipeRng {
    pub fn new() -> WipeRng {
        let mut fallback = random_seed();
        let mut chars = [0u8; 3];
        if !system_random(&mut chars) {
            xorshift_fill(&mut chars, &mut fallback);
        }
        WipeRng { chars, fallback }
    }

    /// Fill with secure random data.
    pub fn fill(&mut self, buf: &mut [u8]) {
        if !system_random(buf) {
            xorshift_fill(buf, &mut self.fallback);
        }
    }
}

impl Default for WipeRng {
    fn default() -> Self {
        WipeRng::new()
    }
}

/// Fill `buf` with one pass's data. `offset` keeps three-byte patterns aligned across chunks.
pub fn fill_pass(buf: &mut [u8], pass: Pass, offset: u64, rng: &mut WipeRng) {
    match pass {
        Byte(b) => buf.fill(b),
        RandChar(i) => buf.fill(rng.chars[(i as usize) % 3]),
        NotRandChar(i) => buf.fill(!rng.chars[(i as usize) % 3]),
        Three(p) => {
            for (i, x) in buf.iter_mut().enumerate() {
                *x = p[((offset + i as u64) % 3) as usize];
            }
        }
        Random => rng.fill(buf),
    }
}

fn xorshift_fill(buf: &mut [u8], seed: &mut u64) {
    for chunk in buf.chunks_mut(8) {
        *seed ^= *seed << 13;
        *seed ^= *seed >> 7;
        *seed ^= *seed << 17;
        let b = seed.to_le_bytes();
        chunk.copy_from_slice(&b[..chunk.len()]);
    }
}

pub fn random_seed() -> u64 {
    0x9E37_79B9_7F4A_7C15 ^ (std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map(|d| d.as_nanos() as u64).unwrap_or(1))
}

/// Windows' system-preferred random generator (the CNG DRBG behind every Windows key).
#[cfg(windows)]
fn system_random(buf: &mut [u8]) -> bool {
    #[link(name = "bcrypt")]
    extern "system" {
        fn BCryptGenRandom(alg: *mut core::ffi::c_void, buf: *mut u8, len: u32, flags: u32) -> i32;
    }
    const BCRYPT_USE_SYSTEM_PREFERRED_RNG: u32 = 0x0000_0002;
    for chunk in buf.chunks_mut(u32::MAX as usize) {
        let status = unsafe { BCryptGenRandom(std::ptr::null_mut(), chunk.as_mut_ptr(), chunk.len() as u32, BCRYPT_USE_SYSTEM_PREFERRED_RNG) };
        if status != 0 {
            return false;
        }
    }
    true
}

/// Non-Windows builds (tests): the OS random device.
#[cfg(not(windows))]
fn system_random(buf: &mut [u8]) -> bool {
    use std::io::Read;
    std::fs::File::open("/dev/urandom").and_then(|mut f| f.read_exact(buf)).is_ok()
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Straight port of VeraCrypt's WipeBuffer for one pass (src/Common/Wipe.c). Returns None
    /// where VeraCrypt fills the buffer with random data.
    fn veracrypt_pass(algorithm: u32, rand_chars: [u8; 3], pass: i32, size: usize) -> Option<Vec<u8>> {
        let mut b = vec![0u8; size];
        match algorithm {
            100 => None,
            300 => match pass {
                1 => Some(vec![0; size]),
                2 => Some(vec![0xff; size]),
                _ => None,
            },
            700 => {
                let c = match pass {
                    1 => rand_chars[0],
                    2 => !rand_chars[0],
                    4 => rand_chars[1],
                    5 => rand_chars[2],
                    6 => !rand_chars[2],
                    _ => return None,
                };
                Some(vec![c; size])
            }
            3500 => {
                let mut pat3 = [0x92u8, 0x49, 0x24];
                let pos = match pass {
                    5 => return Some(vec![0x55; size]),
                    6 => return Some(vec![0xaa; size]),
                    7 | 26 | 29 => 0,
                    8 | 27 | 30 => 1,
                    9 | 28 | 31 => 2,
                    10..=25 => return Some(vec![((pass - 10) * 0x11) as u8; size]),
                    _ => return None,
                };
                if pass >= 29 {
                    pat3 = [!pat3[0], !pat3[1], !pat3[2]];
                }
                let mut p = pos;
                for x in b.iter_mut() {
                    *x = pat3[p % 3];
                    p += 1;
                }
                Some(b)
            }
            _ => None,
        }
    }

    fn check(method: WipeMethod, algorithm: u32, passes: i32) {
        let pattern = method.pattern();
        assert_eq!(pattern.len() as i32, passes, "{method:?} pass count");
        let mut rng = WipeRng::new();
        let rc = rng.chars;
        for (i, p) in pattern.iter().enumerate() {
            let n = (i + 1) as i32;
            let mut ours = vec![0u8; 99];
            fill_pass(&mut ours, *p, 0, &mut rng);
            match veracrypt_pass(algorithm, rc, n, 99) {
                Some(theirs) => assert_eq!(ours, theirs, "{method:?} pass {n}"),
                None => assert_eq!(*p, Random, "{method:?} pass {n} should be random"),
            }
        }
    }

    #[test]
    fn matches_veracrypt_wipe_modes() {
        check(WipeMethod::Random1, 100, 1);
        check(WipeMethod::Dod, 300, 3);
        check(WipeMethod::DodEce, 700, 7);
        check(WipeMethod::Gutmann, 3500, 35);
    }

    #[test]
    fn random_is_not_constant_and_chars_complement() {
        let mut rng = WipeRng::new();
        let mut a = vec![0u8; 4096];
        let mut b = vec![0u8; 4096];
        fill_pass(&mut a, Random, 0, &mut rng);
        fill_pass(&mut b, Random, 0, &mut rng);
        assert_ne!(a, b);
        let mut c = [0u8; 4];
        let mut d = [0u8; 4];
        fill_pass(&mut c, RandChar(0), 0, &mut rng);
        fill_pass(&mut d, NotRandChar(0), 0, &mut rng);
        assert!(c.iter().zip(d.iter()).all(|(x, y)| *x == !*y));
    }

    #[test]
    fn three_byte_patterns_stay_aligned_across_chunks() {
        let mut rng = WipeRng::new();
        let mut whole = vec![0u8; 10];
        fill_pass(&mut whole, Three([1, 2, 3]), 0, &mut rng);
        let mut a = vec![0u8; 4];
        let mut b = vec![0u8; 6];
        fill_pass(&mut a, Three([1, 2, 3]), 0, &mut rng);
        fill_pass(&mut b, Three([1, 2, 3]), 4, &mut rng);
        a.extend(b);
        assert_eq!(whole, a);
    }
}
