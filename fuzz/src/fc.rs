//! The system libfontconfig, as far as the differential targets read it.

use std::ffi::{c_char, c_int, c_void, CStr, CString};
use std::fmt::Write as _;
use std::fs::File;
use std::os::fd::AsRawFd;
use std::os::unix::ffi::OsStrExt;
use std::path::Path;
use std::ptr::null_mut;
use std::sync::OnceLock;

#[repr(C)]
struct FcConfig {
    _private: [u8; 0],
}

#[repr(C)]
struct FcPattern {
    _private: [u8; 0],
}

#[repr(C)]
struct FcStrList {
    _private: [u8; 0],
}

#[repr(C)]
struct FcPatternIter {
    dummy1: *mut c_void,
    dummy2: *mut c_void,
}

/// `FcValue`: an `FcType` tag, then a union of pointer-sized members.
#[repr(C)]
struct FcValue {
    ty: c_int,
    u: u64,
}

extern "C" {
    /// Where AddressSanitizer writes its reports; present when the target is
    /// built with it (cargo fuzz's default), null otherwise.
    #[linkage = "extern_weak"]
    static __sanitizer_set_report_fd: Option<unsafe extern "C" fn(*mut c_void)>;
}

extern "C" {
    fn FcGetVersion() -> c_int;
    fn FcConfigCreate() -> *mut FcConfig;
    fn FcConfigDestroy(config: *mut FcConfig);
    fn FcConfigParseAndLoad(config: *mut FcConfig, file: *const u8, complain: c_int) -> c_int;
    fn FcConfigParseAndLoadFromMemory(
        config: *mut FcConfig,
        buffer: *const u8,
        complain: c_int,
    ) -> c_int;
    fn FcConfigGetFontDirs(config: *mut FcConfig) -> *mut FcStrList;
    fn FcConfigGetCacheDirs(config: *mut FcConfig) -> *mut FcStrList;
    fn FcConfigGetConfigFiles(config: *mut FcConfig) -> *mut FcStrList;
    fn FcConfigGetRescanInterval(config: *mut FcConfig) -> c_int;
    fn FcConfigSubstituteWithPat(
        config: *mut FcConfig,
        p: *mut FcPattern,
        p_pat: *mut FcPattern,
        kind: c_int,
    ) -> c_int;
    fn FcStrListNext(list: *mut FcStrList) -> *mut u8;
    fn FcStrListDone(list: *mut FcStrList);
    fn FcStrFree(s: *mut u8);
    fn FcNameParse(name: *const u8) -> *mut FcPattern;
    fn FcNameUnparse(pat: *mut FcPattern) -> *mut u8;
    fn FcPatternDuplicate(p: *const FcPattern) -> *mut FcPattern;
    fn FcPatternDestroy(p: *mut FcPattern);
    fn FcPatternIterStart(pat: *const FcPattern, iter: *mut FcPatternIter);
    fn FcPatternIterNext(pat: *const FcPattern, iter: *mut FcPatternIter) -> c_int;
    fn FcPatternIterIsValid(pat: *const FcPattern, iter: *mut FcPatternIter) -> c_int;
    fn FcPatternIterGetObject(pat: *const FcPattern, iter: *mut FcPatternIter) -> *const c_char;
    fn FcPatternIterValueCount(pat: *const FcPattern, iter: *mut FcPatternIter) -> c_int;
    fn FcPatternIterGetValue(
        pat: *const FcPattern,
        iter: *mut FcPatternIter,
        id: c_int,
        v: *mut FcValue,
        b: *mut c_int,
    ) -> c_int;

    fn dup(fd: c_int) -> c_int;
    fn dup2(fd: c_int, fd2: c_int) -> c_int;
    fn close(fd: c_int) -> c_int;
}

/// `FcGetVersion`, e.g. 21804 for 2.18.4.
pub fn version() -> i32 {
    unsafe { FcGetVersion() }
}

fn verbose() -> bool {
    static VERBOSE: OnceLock<bool> = OnceLock::new();
    *VERBOSE.get_or_init(|| std::env::var_os("FUZZ_FC_VERBOSE").is_some())
}

/// Runs `f` with stderr pointed at /dev/null. fontconfig reports every
/// problem in a config on stderr, which at thousands of runs a second buries
/// libFuzzer's own output. Set `FUZZ_FC_VERBOSE` to see the messages when
/// triaging. Only fontconfig calls run in here: a panic inside would lose
/// its message. AddressSanitizer keeps writing to the real stderr, so a
/// memory error inside fontconfig is still reported; a crash that leaves no
/// message at all happened in here, so replay it with `FUZZ_FC_VERBOSE`.
fn quiet<R>(f: impl FnOnce() -> R) -> R {
    static DEV_NULL: OnceLock<File> = OnceLock::new();
    if verbose() {
        return f();
    }
    let null = DEV_NULL.get_or_init(|| {
        unsafe {
            if let Some(set_report_fd) = __sanitizer_set_report_fd {
                set_report_fd(dup(2) as isize as *mut c_void);
            }
        }
        File::options().write(true).open("/dev/null").unwrap()
    });
    unsafe {
        let saved = dup(2);
        dup2(null.as_raw_fd(), 2);
        let r = f();
        dup2(saved, 2);
        close(saved);
        r
    }
}

fn str_list(list: *mut FcStrList) -> Vec<String> {
    let mut out = Vec::new();
    if list.is_null() {
        return out;
    }
    unsafe {
        loop {
            let s = FcStrListNext(list);
            if s.is_null() {
                break;
            }
            out.push(CStr::from_ptr(s.cast()).to_string_lossy().into_owned());
        }
        FcStrListDone(list);
    }
    out
}

pub struct Config(*mut FcConfig);

impl Drop for Config {
    fn drop(&mut self) {
        unsafe { FcConfigDestroy(self.0) }
    }
}

#[derive(Clone, Copy, Debug)]
pub enum Kind {
    Pattern,
    Font,
    Scan,
}

impl Config {
    fn new() -> Config {
        let config = unsafe { FcConfigCreate() };
        assert!(!config.is_null(), "FcConfigCreate failed");
        Config(config)
    }

    /// `FcConfigParseAndLoadFromMemory`; `None` when fontconfig rejects it.
    pub fn from_memory(xml: &str) -> Option<Config> {
        // for a crash inside fontconfig, which leaves no report of its own
        if verbose() {
            eprintln!("--- fontconfig loads\n{xml}");
        }
        let xml = CString::new(xml).ok()?;
        let config = Config::new();
        let ok =
            quiet(|| unsafe { FcConfigParseAndLoadFromMemory(config.0, xml.as_ptr().cast(), 1) });
        (ok != 0).then_some(config)
    }

    /// `FcConfigParseAndLoad`; `None` when fontconfig rejects it.
    pub fn from_file(path: &Path) -> Option<Config> {
        let path = CString::new(path.as_os_str().as_bytes()).ok()?;
        let config = Config::new();
        let ok = quiet(|| unsafe { FcConfigParseAndLoad(config.0, path.as_ptr().cast(), 1) });
        (ok != 0).then_some(config)
    }

    pub fn font_dirs(&self) -> Vec<String> {
        str_list(unsafe { FcConfigGetFontDirs(self.0) })
    }

    pub fn cache_dirs(&self) -> Vec<String> {
        str_list(unsafe { FcConfigGetCacheDirs(self.0) })
    }

    /// Every file and directory loaded, the first one included.
    pub fn config_files(&self) -> Vec<String> {
        str_list(unsafe { FcConfigGetConfigFiles(self.0) })
    }

    pub fn rescan_interval(&self) -> i32 {
        unsafe { FcConfigGetRescanInterval(self.0) }
    }

    /// Runs this config's rules of `kind` over a copy of `probe`. For `Font`
    /// the probe is both the font and the pattern it was matched for.
    pub fn substitute(&self, kind: Kind, probe: &Pattern) -> Pattern {
        let p = probe.duplicate();
        let (p_pat, kind) = match kind {
            Kind::Pattern => (null_mut(), 0),
            Kind::Font => (probe.0, 1),
            Kind::Scan => (null_mut(), 2),
        };
        quiet(|| unsafe { FcConfigSubstituteWithPat(self.0, p.0, p_pat, kind) });
        p
    }
}

pub struct Pattern(*mut FcPattern);

impl Drop for Pattern {
    fn drop(&mut self) {
        unsafe { FcPatternDestroy(self.0) }
    }
}

impl Pattern {
    /// `FcNameParse`, e.g. `:family=serif:size=12`.
    pub fn parse(name: &str) -> Option<Pattern> {
        let name = CString::new(name).ok()?;
        let p = quiet(|| unsafe { FcNameParse(name.as_ptr().cast()) });
        (!p.is_null()).then_some(Pattern(p))
    }

    fn duplicate(&self) -> Pattern {
        let p = unsafe { FcPatternDuplicate(self.0) };
        assert!(!p.is_null(), "FcPatternDuplicate failed");
        Pattern(p)
    }

    /// `FcNameUnparse`, which carries the values but not their bindings,
    /// followed by each object's bindings (w weak, s strong, = same).
    pub fn dump(&self) -> String {
        let mut out = String::new();
        unsafe {
            let s = FcNameUnparse(self.0);
            if !s.is_null() {
                out.push_str(&CStr::from_ptr(s.cast()).to_string_lossy());
                FcStrFree(s);
            }
            out.push_str("  bindings:");
            let mut iter = FcPatternIter {
                dummy1: null_mut(),
                dummy2: null_mut(),
            };
            FcPatternIterStart(self.0, &mut iter);
            if FcPatternIterIsValid(self.0, &mut iter) == 0 {
                return out;
            }
            loop {
                let object = FcPatternIterGetObject(self.0, &mut iter);
                if !object.is_null() {
                    let _ = write!(out, " {}=", CStr::from_ptr(object).to_string_lossy());
                }
                for id in 0..FcPatternIterValueCount(self.0, &mut iter) {
                    let mut v = FcValue { ty: 0, u: 0 };
                    let mut binding = -1;
                    FcPatternIterGetValue(self.0, &mut iter, id, &mut v, &mut binding);
                    out.push(match binding {
                        0 => 'w',
                        1 => 's',
                        2 => '=',
                        _ => '?',
                    });
                }
                if FcPatternIterNext(self.0, &mut iter) == 0 {
                    break;
                }
            }
        }
        out
    }
}
