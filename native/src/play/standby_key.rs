//! Shared zero-dependency standby identity, `boot_key` digest, and pipe/mutex naming.
//!
//! Compiled into both `r-interface` (`play::standby`) and the zero-dependency `r-interface-launch`
//! binary so client and server always derive identical pipe names and `boot_key` hashes.

use std::path::{Path, PathBuf};
use std::time::{SystemTime, UNIX_EPOCH};

/// Pure-Rust FIPS 180-4 SHA-256 (zero external crate dependencies for `r-interface-launch`).
pub(crate) struct Sha256 {
    state: [u32; 8],
    buf: [u8; 64],
    buf_len: usize,
    total_len: u64,
}

impl Sha256 {
    pub(crate) fn new() -> Self {
        Self {
            state: [
                0x6a09_e667,
                0xbb67_ae85,
                0x3c6e_f372,
                0xa54f_f53a,
                0x510e_527f,
                0x9b05_688c,
                0x1f83_d9ab,
                0x5be0_cd19,
            ],
            buf: [0u8; 64],
            buf_len: 0,
            total_len: 0,
        }
    }

    pub(crate) fn update(&mut self, mut data: &[u8]) {
        self.total_len = self.total_len.wrapping_add(data.len() as u64);
        if self.buf_len > 0 {
            let take = (64 - self.buf_len).min(data.len());
            self.buf[self.buf_len..self.buf_len + take].copy_from_slice(&data[..take]);
            self.buf_len += take;
            data = &data[take..];
            if self.buf_len == 64 {
                let block = self.buf;
                self.compress(&block);
                self.buf_len = 0;
            }
        }
        while data.len() >= 64 {
            let mut block = [0u8; 64];
            block.copy_from_slice(&data[..64]);
            self.compress(&block);
            data = &data[64..];
        }
        if !data.is_empty() {
            self.buf[..data.len()].copy_from_slice(data);
            self.buf_len = data.len();
        }
    }

    pub(crate) fn update_field(&mut self, tag: &str, bytes: &[u8]) {
        self.update(tag.as_bytes());
        self.update(&(bytes.len() as u64).to_le_bytes());
        self.update(bytes);
    }

    pub(crate) fn update_u64(&mut self, tag: &str, value: u64) {
        self.update_field(tag, &value.to_le_bytes());
    }

    pub(crate) fn finalize(mut self) -> [u8; 32] {
        let bit_len = self.total_len.wrapping_mul(8);
        self.update(&[0x80]);
        if self.buf_len > 56 {
            let zeros = [0u8; 64];
            let pad = 64 - self.buf_len;
            self.update(&zeros[..pad]);
        }
        let zeros = [0u8; 56];
        let pad = 56 - self.buf_len;
        self.update(&zeros[..pad]);
        self.update(&bit_len.to_be_bytes());
        let mut out = [0u8; 32];
        for (i, word) in self.state.iter().enumerate() {
            out[i * 4..i * 4 + 4].copy_from_slice(&word.to_be_bytes());
        }
        out
    }

    fn compress(&mut self, block: &[u8; 64]) {
        const K: [u32; 64] = [
            0x428a_2f98, 0x7137_4491, 0xb5c0_fbcf, 0xe9b5_dba5, 0x3956_c25b, 0x59f1_11f1, 0x923f_82a4, 0xab1c_5ed5,
            0xd807_aa98, 0x1283_5b01, 0x2431_85be, 0x550c_7dc3, 0x72be_5d74, 0x80de_b1fe, 0x9bdc_06a7, 0xc19b_f174,
            0xe49b_69c1, 0xefbe_4786, 0x0fc1_9dc6, 0x240c_a1cc, 0x2de9_2c6f, 0x4a74_84aa, 0x5cb0_a9dc, 0x76f9_88da,
            0x983e_5152, 0xa831_c66d, 0xb003_27c8, 0xbf59_7fc7, 0xc6e0_0bf3, 0xd5a7_9147, 0x06ca_6351, 0x1429_2967,
            0x27b7_0a85, 0x2e1b_2138, 0x4d2c_6dfc, 0x5338_0d13, 0x650a_7354, 0x766a_0abb, 0x81c2_c92e, 0x9272_2c85,
            0xa2bf_e8a1, 0xa81a_664b, 0xc24b_8b70, 0xc76c_51a3, 0xd192_e819, 0xd699_0624, 0xf40e_3585, 0x106a_a070,
            0x19a4_c116, 0x1e37_6c08, 0x2748_774c, 0x34b0_bcb5, 0x391c_0cb3, 0x4ed8_aa4a, 0x5b9c_ca4f, 0x682e_6ff3,
            0x748f_82ee, 0x78a5_636f, 0x84c8_7814, 0x8cc7_0208, 0x90be_fffa, 0xa450_6ceb, 0xbef9_a3f7, 0xc671_78f2,
        ];
        let mut w = [0u32; 64];
        for i in 0..16 {
            w[i] = u32::from_be_bytes([block[i * 4], block[i * 4 + 1], block[i * 4 + 2], block[i * 4 + 3]]);
        }
        for i in 16..64 {
            let s0 = w[i - 15].rotate_right(7) ^ w[i - 15].rotate_right(18) ^ (w[i - 15] >> 3);
            let s1 = w[i - 2].rotate_right(17) ^ w[i - 2].rotate_right(19) ^ (w[i - 2] >> 10);
            w[i] = w[i - 16].wrapping_add(s0).wrapping_add(w[i - 7]).wrapping_add(s1);
        }
        let [mut a, mut b, mut c, mut d, mut e, mut f, mut g, mut h] = self.state;
        for i in 0..64 {
            let s1 = e.rotate_right(6) ^ e.rotate_right(11) ^ e.rotate_right(25);
            let ch = (e & f) ^ ((!e) & g);
            let t1 = h.wrapping_add(s1).wrapping_add(ch).wrapping_add(K[i]).wrapping_add(w[i]);
            let s0 = a.rotate_right(2) ^ a.rotate_right(13) ^ a.rotate_right(22);
            let maj = (a & b) ^ (a & c) ^ (b & c);
            let t2 = s0.wrapping_add(maj);
            h = g;
            g = f;
            f = e;
            e = d.wrapping_add(t1);
            d = c;
            c = b;
            b = a;
            a = t1.wrapping_add(t2);
        }
        self.state[0] = self.state[0].wrapping_add(a);
        self.state[1] = self.state[1].wrapping_add(b);
        self.state[2] = self.state[2].wrapping_add(c);
        self.state[3] = self.state[3].wrapping_add(d);
        self.state[4] = self.state[4].wrapping_add(e);
        self.state[5] = self.state[5].wrapping_add(f);
        self.state[6] = self.state[6].wrapping_add(g);
        self.state[7] = self.state[7].wrapping_add(h);
    }
}

pub(crate) fn hex_lower(bytes: &[u8]) -> String {
    const HEX: &[u8; 16] = b"0123456789abcdef";
    let mut out = String::with_capacity(bytes.len() * 2);
    for &b in bytes {
        out.push(HEX[(b >> 4) as usize] as char);
        out.push(HEX[(b & 0x0f) as usize] as char);
    }
    out
}

pub(crate) fn canonical_key_path(path: &Path) -> String {
    let resolved = std::fs::canonicalize(path).unwrap_or_else(|_| path.to_path_buf());
    let s = resolved.to_string_lossy().replace('\\', "/");
    let trimmed = s.strip_prefix("//?/").unwrap_or(&s).trim_end_matches('/');
    if cfg!(windows) { trimmed.to_ascii_lowercase() } else { trimmed.to_string() }
}

pub(crate) fn app_hash16(app_dir: &Path) -> String {
    let mut h = Sha256::new();
    h.update_field("standby-app-v1", canonical_key_path(app_dir).as_bytes());
    let digest = h.finalize();
    hex_lower(&digest[..8])
}

pub(crate) fn pipe_name(app_dir: &Path) -> String {
    format!(r"\\.\pipe\r-interface-play-standby-{}", app_hash16(app_dir))
}

/// Current UTC civil date `YYYY-MM-DD` (Howard Hinnant's algorithm from Unix epoch days).
pub(crate) fn utc_date_ymd() -> String {
    let secs = SystemTime::now().duration_since(UNIX_EPOCH).unwrap_or_default().as_secs();
    utc_date_from_unix_secs(secs)
}

pub(crate) fn utc_date_from_unix_secs(secs: u64) -> String {
    let days = (secs / 86_400) as i64;
    let z = days + 719_468;
    let era = if z >= 0 { z } else { z - 146_096 } / 146_097;
    let doe = (z - era * 146_097) as u64;
    let yoe = (doe - doe / 1_460 + doe / 36_524 - doe / 146_096) / 365;
    let y = yoe as i64 + era * 400;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let d = doy - (153 * mp + 2) / 5 + 1;
    let m = if mp < 10 { mp + 3 } else { mp - 9 };
    let year = y + i64::from(m <= 2);
    format!("{year:04}-{m:02}-{d:02}")
}

/// Environment variables that alter boot behavior, determinism, or window rendering; included in `boot_key`.
const KEY_ENV_VARS: &[&str] = &[
    "R_ENGINE_HOST_BACKSTOP",
    "R_ENGINE_SCRIPT_TIMEOUT",
    "R_INTERFACE_EPOCH",
    "R_INTERFACE_BOOT_PACK",
    "R_INTERFACE_FAST_BOOT",
    "R_INTERFACE_PLAY_EFRAME",
    "R_INTERFACE_PLAY_FIXED_SERVER",
    "R_INTERFACE_PLAY_PIPELINE",
    "R_INTERFACE_PLAY_STREAM_MAPS",
    "R_INTERFACE_NO_ACTIVATE",
    "R_INTERFACE_PLAY_OFFSCREEN",
    "R_INTERFACE_PLAY_OWN_DESKTOP",
    "R_INTERFACE_STATE_DIR",
    "R_OBJECT_CPU_PREWARM",
    "R_OBJECT_PARALLEL_PREWARM",
    "R_OBJECT_PIPELINE_CACHE",
    "R_OBJECT_STREAM_MAPS",
    "R_OBJECT_STATE_DIR",
];

/// The variables an Open Cloud API key may come from: the key itself, and the file that may hold it
const API_KEY_SOURCES: [&str; 2] = ["ROBLOX_ASSET_DELIVERY_API_KEY", "R_INTERFACE_COOKIE_ENV"];

/// Whether a start with this environment (`env`: a variable's value, None when unset) may have an Open Cloud API key. Such a
/// start neither wakes a standby nor leaves one: a parked process is never given the key, so a window woken from it would go
/// without private assets. The file is not opened, so one that holds no key counts too. The answer, like the key, is never
/// part of the boot key, the pipe's name or a request.
pub fn may_have_api_key(env: &dyn Fn(&str) -> Option<std::ffi::OsString>) -> bool {
    may_have_api_key_with(&|name| env(name).is_some_and(|value| !value.is_empty()))
}

pub(crate) fn may_have_api_key_with(is_set: &dyn Fn(&str) -> bool) -> bool {
    API_KEY_SOURCES.iter().any(|name| is_set(name))
}

fn hash_file_stamp(h: &mut Sha256, tag: &str, path: &Path, header_bytes: usize) {
    h.update_field("path-tag", tag.as_bytes());
    h.update_field("path-norm", canonical_key_path(path).as_bytes());
    match std::fs::metadata(path) {
        Ok(meta) => {
            h.update_u64("present", 1);
            h.update_u64("len", meta.len());
            let mtime_ns = meta
                .modified()
                .ok()
                .and_then(|t| t.duration_since(UNIX_EPOCH).ok())
                .map_or(0u64, |d| d.as_nanos() as u64);
            h.update_u64("mtime_ns", mtime_ns);
            if header_bytes > 0
                && let Ok(mut f) = std::fs::File::open(path)
            {
                use std::io::Read as _;
                let mut buf = vec![0u8; header_bytes];
                let n = f.read(&mut buf).unwrap_or(0);
                h.update_field("head", &buf[..n]);
            }
        }
        Err(_) => {
            h.update_u64("present", 0);
        }
    }
}

fn hash_file_bytes(h: &mut Sha256, tag: &str, path: &Path) {
    h.update_field("bytes-tag", tag.as_bytes());
    match std::fs::read(path) {
        Ok(bytes) => {
            h.update_u64("present", 1);
            h.update_field("content", &bytes);
        }
        Err(_) => {
            h.update_u64("present", 0);
        }
    }
}

/// `args` with every `--option=value` as two words, as the engine's own parser reads them, so that what looks an option up
/// finds it however it was typed.
pub(crate) fn option_words(args: &[String]) -> Vec<String> {
    let mut words = Vec::with_capacity(args.len());
    for arg in args {
        match arg.split_once('=') {
            Some((option, value)) if option.starts_with("--") => words.extend([option.to_string(), value.to_string()]),
            _ => words.push(arg.clone()),
        }
    }
    words
}

fn arg_value<'a>(args: &'a [String], flag: &str) -> Option<&'a str> {
    args.windows(2).find(|w| w[0] == flag).map(|w| w[1].as_str())
}

/// Computes the deterministic SHA-256 `boot_key` hex string for a standby instance or wake request.
///
/// Covers: canonical `app_dir`, `utc_date` (`YYYY-MM-DD`), engine binary stamp, `launch.json` /
/// `options.txt` / `VERSION` contents, `--boot-pack` stamp + 128-byte header, `--snapshot` stamp,
/// `--boot-ready` bytes, project anchor files (`.game-commit`, `r-interface.json`,
/// `default.project.json`), normalized launch args (excluding `--session`/`--no-standby` and the
/// leading `"play"`/`"play-standby"` verb), and boot-affecting env vars.
pub(crate) fn compute_boot_key(app_dir: &Path, engine_path: &Path, args: &[String], utc_date: &str) -> String {
    let args = &option_words(args);
    let mut h = Sha256::new();
    h.update_field("schema", b"r-interface-standby-key/1");
    h.update_field("app_dir", canonical_key_path(app_dir).as_bytes());
    h.update_field("utc_date", utc_date.as_bytes());
    hash_file_stamp(&mut h, "engine", engine_path, 0);
    hash_file_bytes(&mut h, "launch.json", &app_dir.join("launch.json"));
    hash_file_bytes(&mut h, "options.txt", &app_dir.join("options.txt"));
    hash_file_bytes(&mut h, "VERSION", &app_dir.join("VERSION"));

    // Normalize command args: drop leading subcommand ("play" | "play-standby") and standby-only / session flags
    let mut i = usize::from(args.first().is_some_and(|a| a == "play" || a == "play-standby"));
    while i < args.len() {
        let a = args[i].as_str();
        if a == "--session" || a == "--no-standby" || a == "--headless" {
            i += 1;
            continue;
        }
        if a == "--standby-app" {
            i += 2;
            continue;
        }
        h.update_field("arg", a.as_bytes());
        i += 1;
    }

    if let Some(pack) = arg_value(args, "--boot-pack") {
        hash_file_stamp(&mut h, "boot-pack", Path::new(pack), 128);
    }
    if let Some(snap) = arg_value(args, "--snapshot") {
        hash_file_stamp(&mut h, "snapshot", Path::new(snap), 0);
    }
    if let Some(ready) = arg_value(args, "--boot-ready") {
        hash_file_bytes(&mut h, "boot-ready", Path::new(ready));
    }
    let project_root: Option<PathBuf> = arg_value(args, "--project")
        .map(PathBuf::from)
        .or_else(|| arg_value(args, "--rojo").and_then(|p| Path::new(p).parent().map(Path::to_path_buf)));
    if let Some(project) = project_root {
        hash_file_bytes(&mut h, "game-commit", &project.join(".game-commit"));
        hash_file_stamp(&mut h, "r-interface.json", &project.join("r-interface.json"), 0);
        hash_file_stamp(&mut h, "default.project.json", &project.join("default.project.json"), 0);
    }

    for &var in KEY_ENV_VARS {
        h.update_field("env-name", var.as_bytes());
        match std::env::var(var) {
            Ok(val) => {
                h.update_u64("env-set", 1);
                h.update_field("env-val", val.as_bytes());
            }
            Err(_) => {
                h.update_u64("env-set", 0);
            }
        }
    }

    hex_lower(&h.finalize())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn sha256_matches_nist_abc_vector() {
        let mut h = Sha256::new();
        h.update(b"abc");
        assert_eq!(hex_lower(&h.finalize()), "ba7816bf8f01cfea414140de5dae2223b00361a396177a9cb410ff61f20015ad");
    }

    #[test]
    fn utc_date_from_unix_secs_matches_known_dates() {
        assert_eq!(utc_date_from_unix_secs(0), "1970-01-01");
        assert_eq!(utc_date_from_unix_secs(1_735_689_600), "2025-01-01");
        assert_eq!(utc_date_from_unix_secs(1_797_120_000), "2026-12-13");
    }

    #[test]
    fn an_api_key_s_variables_are_seen_and_stay_out_of_the_boot_key() {
        let with = |set: &'static str, value: &'static str| move |name: &str| (name == set).then(|| std::ffi::OsString::from(value));
        for name in API_KEY_SOURCES {
            assert!(may_have_api_key(&with(name, "dummy")), "{name}");
            assert!(!may_have_api_key(&with(name, "")), "{name}: empty is unset");
            assert!(!KEY_ENV_VARS.contains(&name), "{name} in the boot key");
        }
        assert!(!may_have_api_key(&|_| None));
        assert!(!may_have_api_key(&with("R_INTERFACE_STATE_DIR", "dummy")));
    }

    #[test]
    fn standby_boot_key_changes_on_any_input() {
        let nanos = SystemTime::now().duration_since(UNIX_EPOCH).unwrap_or_default().as_nanos();
        let dir = std::env::temp_dir().join(format!("r-interface-standby-key-test-{}-{nanos}", std::process::id()));
        let proj = dir.join("game");
        let bin = dir.join("bin");
        std::fs::create_dir_all(&proj).unwrap();
        std::fs::create_dir_all(&bin).unwrap();
        let engine = bin.join("r-interface.exe");
        let pack = dir.join("boot.rurboot");
        let snap = dir.join("lobby.rbxl");
        let ready = dir.join("ready.luau");
        std::fs::write(&engine, b"exe-v1").unwrap();
        std::fs::write(dir.join("launch.json"), b"{\"args\":[\"play\"]}").unwrap();
        std::fs::write(dir.join("options.txt"), b"# default\n").unwrap();
        std::fs::write(dir.join("VERSION"), b"r-interface=abc\n").unwrap();
        std::fs::write(&pack, b"RINTBOOT-header-v1").unwrap();
        std::fs::write(&snap, b"rbxl-v1").unwrap();
        std::fs::write(&ready, b"return true\n").unwrap();
        std::fs::write(proj.join(".game-commit"), b"1111111\n").unwrap();

        let args = vec![
            "play".to_string(),
            "--project".to_string(),
            proj.to_string_lossy().into_owned(),
            "--boot-pack".to_string(),
            pack.to_string_lossy().into_owned(),
            "--snapshot".to_string(),
            snap.to_string_lossy().into_owned(),
            "--boot-ready".to_string(),
            ready.to_string_lossy().into_owned(),
        ];
        let k0 = compute_boot_key(&dir, &engine, &args, "2026-12-13");
        // Identical inputs with "play-standby" verb + --session give identical key
        let mut standby_args = args.clone();
        standby_args[0] = "play-standby".to_string();
        standby_args.push("--session".to_string());
        assert_eq!(compute_boot_key(&dir, &engine, &standby_args, "2026-12-13"), k0);
        // `--option=value` is the same launch, and the files it names count as well
        let one_word: Vec<String> = std::iter::once("play".to_string()).chain(args[1..].chunks(2).map(|pair| pair.join("="))).collect();
        assert_eq!(compute_boot_key(&dir, &engine, &one_word, "2026-12-13"), k0);
        std::fs::write(proj.join(".game-commit"), b"0000000\n").unwrap();
        assert_ne!(compute_boot_key(&dir, &engine, &one_word, "2026-12-13"), k0);
        std::fs::write(proj.join(".game-commit"), b"1111111\n").unwrap();

        assert_ne!(compute_boot_key(&dir, &engine, &args, "2026-12-14"), k0);

        std::fs::write(dir.join("options.txt"), b"--quality 10\n").unwrap();
        assert_ne!(compute_boot_key(&dir, &engine, &args, "2026-12-13"), k0);
        std::fs::write(dir.join("options.txt"), b"# default\n").unwrap();
        assert_eq!(compute_boot_key(&dir, &engine, &args, "2026-12-13"), k0);

        std::fs::write(&engine, b"exe-v2!").unwrap();
        assert_ne!(compute_boot_key(&dir, &engine, &args, "2026-12-13"), k0);
        std::fs::write(&engine, b"exe-v1").unwrap();

        std::fs::write(proj.join(".game-commit"), b"1111112\n").unwrap();
        assert_ne!(compute_boot_key(&dir, &engine, &args, "2026-12-13"), k0);
        std::fs::write(proj.join(".game-commit"), b"1111111\n").unwrap();

        std::fs::write(&pack, b"RINTBOOT-header-v2").unwrap();
        assert_ne!(compute_boot_key(&dir, &engine, &args, "2026-12-13"), k0);

        std::fs::write(&pack, b"RINTBOOT-header-v1").unwrap();
        std::fs::write(&snap, b"rbxl-v2!").unwrap();
        assert_ne!(compute_boot_key(&dir, &engine, &args, "2026-12-13"), k0);

        let mut args_q = args.clone();
        args_q.push("--fullscreen".to_string());
        std::fs::write(&snap, b"rbxl-v1").unwrap();
        assert_ne!(compute_boot_key(&dir, &engine, &args_q, "2026-12-13"), k0);

        let _ = std::fs::remove_dir_all(&dir);
    }
}
