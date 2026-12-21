//! Shared code of the fontconfig-parser fuzz targets.

// a weak reference to AddressSanitizer's __sanitizer_set_report_fd (fc.rs);
// cargo fuzz needs nightly anyway
#![feature(linkage)]

pub mod fc;
pub mod gen;
pub mod known;
pub mod print;

use std::ffi::c_int;
use std::path::{Path, PathBuf};
use std::sync::OnceLock;

static ROOT: OnceLock<PathBuf> = OnceLock::new();

extern "C" {
    fn atexit(f: extern "C" fn()) -> c_int;
}

extern "C" fn remove_scratch() {
    if let Some(root) = ROOT.get() {
        if let Some(base) = root.parent() {
            let _ = std::fs::remove_dir_all(base);
        }
    }
}

const SCRATCH_PREFIX: &str = "fontconfig-parser-fuzz-";

/// A process that dies on a finding (a panic aborts, so atexit never runs)
/// leaves its scratch directory behind, and with -fork=N every finding is
/// such a process: remove those of processes that no longer exist.
fn remove_stale_scratch() {
    if !cfg!(target_os = "linux") {
        return;
    }
    let Ok(entries) = std::fs::read_dir(std::env::temp_dir()) else {
        return;
    };
    for entry in entries.flatten() {
        let name = entry.file_name();
        let Some(pid) = name.to_str().and_then(|n| n.strip_prefix(SCRATCH_PREFIX)) else {
            continue;
        };
        if pid.parse::<u32>().is_ok() && !Path::new("/proc").join(pid).exists() {
            let _ = std::fs::remove_dir_all(entry.path());
        }
    }
}

/// Sets up the process once and returns the scratch directory the targets
/// write config trees into. Both implementations read the environment at
/// call time; this pins what the targets do not vary themselves:
/// - `HOME` (for `~`) and `FONTCONFIG_PATH` (where an `<include>` without a
///   prefix is looked up) point into the scratch directory, so nothing under
///   test reads the system's configuration;
/// - the XDG variables start unset (diff_dirs sets them per input).
pub fn init() -> &'static Path {
    ROOT.get_or_init(|| {
        remove_stale_scratch();
        let base = std::env::temp_dir().join(format!("{SCRATCH_PREFIX}{}", std::process::id()));
        std::fs::create_dir_all(&base).unwrap();
        // canonical, so paths built from it compare equal to what
        // canonicalize() and fontconfig's realpath-free joins produce
        let base = std::fs::canonicalize(&base).unwrap();
        let root = base.join("t");
        std::env::set_var("HOME", root.join("home"));
        std::env::set_var("FONTCONFIG_PATH", &root);
        for v in [
            "XDG_DATA_HOME", "XDG_CACHE_HOME", "XDG_CONFIG_HOME",
            // fontconfig adds $XDG_DATA_DIRS/<path> for <dir prefix="xdg">;
            // unset, it falls back to /usr/local/share:/usr/share
            "XDG_DATA_DIRS", "FONTCONFIG_FILE", "FONTCONFIG_SYSROOT",
        ] {
            std::env::remove_var(v);
        }
        unsafe { atexit(remove_scratch) };
        root
    })
}

/// A path as fontconfig stores it (`FcStrCopyFilename`, then
/// `FcStrCanonFilename`): absolute against the working directory, with `.`,
/// `..`, repeated and trailing `/` removed. Applied to both sides, so only
/// a difference in which directory is meant remains, not in how it is
/// spelled.
pub fn canon(path: &str) -> String {
    let absolute = if path.starts_with('/') {
        path.to_owned()
    } else {
        format!("{}/{path}", std::env::current_dir().unwrap().display())
    };
    let mut parts: Vec<&str> = Vec::new();
    for c in absolute.split('/') {
        match c {
            "" | "." => {}
            ".." => {
                parts.pop();
            }
            c => parts.push(c),
        }
    }
    format!("/{}", parts.join("/"))
}

/// `canon` over a list, keeping the first of duplicates the way
/// fontconfig keeps cache dirs.
pub fn canon_list<S: AsRef<str>>(paths: impl IntoIterator<Item = S>) -> Vec<String> {
    let mut out: Vec<String> = Vec::new();
    for p in paths {
        let p = canon(p.as_ref());
        if !out.contains(&p) {
            out.push(p);
        }
    }
    out
}

pub fn path_str(p: &Path) -> String {
    p.to_string_lossy().into_owned()
}

/// `canon` over a list, keeping the last of duplicates: fontconfig moves a
/// font dir that is added again to the end of its list.
pub fn canon_list_last<S: AsRef<str>>(paths: impl IntoIterator<Item = S>) -> Vec<String> {
    let mut out: Vec<String> = Vec::new();
    for p in paths {
        let p = canon(p.as_ref());
        out.retain(|q| *q != p);
        out.push(p);
    }
    out
}
