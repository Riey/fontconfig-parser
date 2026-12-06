use std::path::{Path, PathBuf};

#[derive(Clone, Debug, Default, PartialEq, Eq)]
#[cfg_attr(feature = "serde", derive(serde::Serialize, serde::Deserialize))]
pub struct Dir {
    pub prefix: DirPrefix,
    pub salt: String,
    pub path: String,
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
#[cfg_attr(feature = "serde", derive(serde::Serialize, serde::Deserialize))]
pub struct CacheDir {
    pub prefix: DirPrefix,
    pub path: String,
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
#[cfg_attr(feature = "serde", derive(serde::Serialize, serde::Deserialize))]
pub struct Include {
    pub prefix: DirPrefix,
    pub ignore_missing: bool,
    pub path: String,
}

/// This element contains a directory name where will be mapped as the path 'as-path' in cached information. This is useful if the directory name is an alias (via a bind mount or symlink) to another directory in the system for which cached font information is likely to exist.

/// 'salt' property affects to determine cache filename as same as [`Dir`] element.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
#[cfg_attr(feature = "serde", derive(serde::Serialize, serde::Deserialize))]
pub struct RemapDir {
    pub prefix: DirPrefix,
    pub as_path: String,
    pub salt: String,
    pub path: String,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
#[cfg_attr(feature = "serde", derive(serde::Serialize, serde::Deserialize))]
pub enum DirPrefix {
    Default,
    Cwd,
    Xdg,
    Relative,
}

pub enum PrefixBehavior {
    Config,
    Cwd,
    Xdg,
    Relative,
}

parse_enum! {
    DirPrefix,
    (Default, "default"),
    (Cwd, "cwd"),
    (Xdg, "xdg"),
    (Relative, "relative"),
}

impl Default for DirPrefix {
    fn default() -> Self {
        DirPrefix::Default
    }
}

/// Get the location to user home directory.
///
/// This implementation follows `FcConfigHome` function of freedesktop.org's
/// Fontconfig library.
fn non_empty_var(key: &str) -> Result<String, std::env::VarError> {
    match std::env::var(key) {
        Ok(v) if !v.is_empty() => Ok(v),
        Ok(_) => Err(std::env::VarError::NotPresent),
        Err(e) => Err(e),
    }
}

#[allow(unused_mut, clippy::let_and_return)]
fn config_home() -> Result<String, std::env::VarError> {
    let mut home = non_empty_var("HOME");

    #[cfg(target_os = "windows")]
    {
        home = home.or_else(|_| non_empty_var("USERPROFILE"));
    }

    home
}

/// Given a relative path to a config file, this function returns
/// the complete file name to load.
///
/// This is a simplified version of `FcConfigGetFilename` from the Fontconfig
/// library.
fn config_get_file_name(p: &Path) -> PathBuf {
    if let Ok(fc_path) = non_empty_var("FONTCONFIG_PATH") {
        return Path::new(&fc_path).join(p);
    }
    if cfg!(target_os = "windows") {
        // TODO: get config file path properly for Windows
        p.into()
    } else {
        Path::new("/etc/fonts").join(p)
    }
}

/// `~` the way fontconfig expands it in a font or cache directory
/// (`FcStrCopyFilename`): `$HOME` followed by the rest as it is, so `~fonts`
/// is `$HOME` + `fonts`.
fn expand_tilde(path: &str) -> PathBuf {
    match path.strip_prefix('~') {
        Some(rest) => {
            let home = config_home().unwrap_or_else(|_| "/".to_string());
            PathBuf::from(format!("{}{}", home, rest))
        }
        None => path.into(),
    }
}

/// `~` the way fontconfig expands it in an `<include>`
/// (`FcConfigGetFilename`): `$HOME`, a `/` unless the rest starts with one,
/// and the rest.
fn expand_tilde_include(path: &str) -> PathBuf {
    match path.strip_prefix('~') {
        Some(rest) => {
            let home = config_home().unwrap_or_else(|_| "/".to_string());
            if rest.starts_with('/') || home.ends_with('/') {
                PathBuf::from(format!("{}{}", home, rest))
            } else {
                PathBuf::from(format!("{}/{}", home, rest))
            }
        }
        None => path.into(),
    }
}

/// `base`, a `/` and `path` (`FcStrBuildFilename`). fontconfig puts a prefix
/// directory before any path this way, even an absolute one or one starting
/// with `~`.
fn under(base: &Path, path: &str) -> PathBuf {
    let mut joined = base.as_os_str().to_owned();
    joined.push("/");
    joined.push(path);
    joined.into()
}

/// The base directory an `xdg` prefix puts paths under: `$env` when it is
/// set to an absolute path, `fallback` otherwise. The XDG Base Directory
/// spec has an empty or relative value ignored.
fn xdg_home(env: &str, fallback: &str) -> PathBuf {
    non_empty_var(env)
        .ok()
        .map(|v| expand_tilde(&v))
        .filter(|p| p.is_absolute())
        .unwrap_or_else(|| expand_tilde(fallback))
}

/// `$XDG_DATA_DIRS`, or `/usr/local/share:/usr/share` when it is unset or
/// empty (`FcConfigXdgDataDirs`). Relative entries are ignored, as the XDG
/// Base Directory spec has them.
fn xdg_data_dirs() -> Vec<PathBuf> {
    match non_empty_var("XDG_DATA_DIRS") {
        Ok(dirs) => dirs
            .split(':')
            .filter(|d| !d.is_empty())
            .map(|d| match d.trim_end_matches('/') {
                "" => PathBuf::from("/"),
                d => expand_tilde(d),
            })
            .filter(|d| d.is_absolute())
            .collect(),
        Err(_) => vec!["/usr/local/share".into(), "/usr/share".into()],
    }
}

/// The directory a config file is in, for `prefix="relative"`.
fn config_dir(config_file_path: &Path, realpath: bool) -> PathBuf {
    let real = if realpath {
        std::fs::canonicalize(config_file_path).ok()
    } else {
        None
    };
    match real.as_deref().unwrap_or(config_file_path).parent() {
        Some(parent) => parent.into(),
        None => ".".into(),
    }
}

/// A path without a prefix directory: `~` expanded, and a relative one
/// against the working directory.
fn plain(expanded: PathBuf) -> PathBuf {
    if expanded.is_absolute() {
        expanded
    } else {
        Path::new(".").join(expanded)
    }
}

/// The paths fontconfig adds for a `<dir>` or `<remap-dir>`
/// (`_get_real_paths_from_prefix`), first the one under `xdg_home`.
fn font_dir_paths(
    path: &str,
    prefix: PrefixBehavior,
    xdg_home: PathBuf,
    config_file_path: &Path,
) -> Vec<PathBuf> {
    match prefix {
        PrefixBehavior::Xdg => std::iter::once(under(&xdg_home, path))
            .chain(xdg_data_dirs().iter().map(|d| under(d, path)))
            .collect(),
        PrefixBehavior::Relative => vec![under(&config_dir(config_file_path, true), path)],
        PrefixBehavior::Config => vec![config_get_file_name(&expand_tilde(path))],
        PrefixBehavior::Cwd => vec![plain(expand_tilde(path))],
    }
}

macro_rules! define_calculate_path {
    ($ty:ident, $xdg_env:expr, $xdg_fallback:expr, $default_prefix_behavior:expr) => {
        impl $ty {
            /// Environment variable name which used `xdg` prefix
            pub const XDG_ENV: &'static str = $xdg_env;
            /// Fallback path when `XDG_ENV` is not exists
            pub const XDG_FALLBACK_PATH: &'static str = $xdg_fallback;
            const DEFAULT_PREFIX_BEHAVIOR: PrefixBehavior = $default_prefix_behavior;

            fn get_prefix_behavior(prefix: DirPrefix) -> PrefixBehavior {
                match prefix {
                    DirPrefix::Default => Self::DEFAULT_PREFIX_BEHAVIOR,
                    DirPrefix::Cwd => PrefixBehavior::Cwd,
                    DirPrefix::Xdg => PrefixBehavior::Xdg,
                    DirPrefix::Relative => PrefixBehavior::Relative,
                }
            }

            fn xdg_home() -> PathBuf {
                xdg_home(Self::XDG_ENV, Self::XDG_FALLBACK_PATH)
            }
        }
    };
}

macro_rules! define_font_dir_paths {
    ($ty:ident) => {
        impl $ty {
            /// Calculate actual path
            ///
            /// With `prefix="xdg"` this is the path under `XDG_ENV`;
            /// fontconfig also adds it under each directory of
            /// `$XDG_DATA_DIRS`, which [`calculate_paths`](Self::calculate_paths)
            /// returns too.
            pub fn calculate_path<P: AsRef<Path> + ?Sized>(&self, config_file_path: &P) -> PathBuf {
                self.calculate_paths(config_file_path).swap_remove(0)
            }

            /// Every path fontconfig adds for this element, in its order: with
            /// `prefix="xdg"` the path under `XDG_ENV` and then under each
            /// directory of `$XDG_DATA_DIRS`, otherwise just
            /// [`calculate_path`](Self::calculate_path).
            pub fn calculate_paths<P: AsRef<Path> + ?Sized>(
                &self,
                config_file_path: &P,
            ) -> Vec<PathBuf> {
                font_dir_paths(
                    &self.path,
                    Self::get_prefix_behavior(self.prefix),
                    Self::xdg_home(),
                    config_file_path.as_ref(),
                )
            }
        }
    };
}

define_calculate_path!(Dir, "XDG_DATA_HOME", "~/.local/share", PrefixBehavior::Cwd);
define_calculate_path!(CacheDir, "XDG_CACHE_HOME", "~/.cache", PrefixBehavior::Cwd);
define_calculate_path!(
    Include,
    "XDG_CONFIG_HOME",
    "~/.config",
    PrefixBehavior::Config
);
define_calculate_path!(
    RemapDir,
    "XDG_DATA_HOME",
    "~/.local/share",
    PrefixBehavior::Cwd
);

define_font_dir_paths!(Dir);
define_font_dir_paths!(RemapDir);

impl CacheDir {
    /// Calculate actual path
    ///
    /// fontconfig knows only the `xdg` prefix here and reads any other path
    /// against the working directory; `prefix="relative"` is read against
    /// the directory of `config_file_path`, as for the other elements.
    pub fn calculate_path<P: AsRef<Path> + ?Sized>(&self, config_file_path: &P) -> PathBuf {
        match Self::get_prefix_behavior(self.prefix) {
            PrefixBehavior::Xdg => under(&Self::xdg_home(), &self.path),
            PrefixBehavior::Relative => {
                let expanded = expand_tilde(&self.path);
                if expanded.is_absolute() {
                    expanded
                } else {
                    config_dir(config_file_path.as_ref(), false).join(expanded)
                }
            }
            PrefixBehavior::Config | PrefixBehavior::Cwd => plain(expand_tilde(&self.path)),
        }
    }
}

impl Include {
    /// Calculate actual path
    ///
    /// fontconfig knows only the `xdg` prefix here and looks any other
    /// relative path up in `$FONTCONFIG_PATH`; `prefix="cwd"` and
    /// `prefix="relative"` are read against the working directory and the
    /// directory of `config_file_path`, as for the other elements.
    pub fn calculate_path<P: AsRef<Path> + ?Sized>(&self, config_file_path: &P) -> PathBuf {
        let prefix = Self::get_prefix_behavior(self.prefix);

        if let PrefixBehavior::Xdg = prefix {
            return under(&Self::xdg_home(), &self.path);
        }

        let expanded = expand_tilde_include(&self.path);

        if expanded.is_absolute() {
            return expanded;
        }

        match prefix {
            PrefixBehavior::Config => config_get_file_name(&expanded),
            PrefixBehavior::Relative => config_dir(config_file_path.as_ref(), false).join(expanded),
            PrefixBehavior::Cwd | PrefixBehavior::Xdg => Path::new(".").join(expanded),
        }
    }
}
