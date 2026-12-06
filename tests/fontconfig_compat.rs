//! Documents the parser used to read differently from fontconfig, found by
//! the differential fuzz targets (fuzz/README.md). Each test names the
//! entry it took off fuzz/src/known.rs.

use fontconfig_parser::*;
use std::path::{Path, PathBuf};
use std::sync::Mutex;

/// Tests that set environment variables hold this: they share the process.
static ENV: Mutex<()> = Mutex::new(());

fn parts(body: &str) -> Vec<ConfigPart> {
    parse_config_parts(&format!("<fontconfig>{}</fontconfig>", body)).expect("parse")
}

fn one(body: &str) -> ConfigPart {
    let mut parts = parts(body);
    assert_eq!(parts.len(), 1, "{:?}", parts);
    parts.remove(0)
}

fn edit_value(body: &str) -> Expression {
    match one(&format!(
        "<match><edit name=\"size\">{}</edit></match>",
        body
    )) {
        ConfigPart::Match(m) => match &m.edits[..] {
            [Edit {
                value: Property::Size(e),
                ..
            }] => e.clone(),
            edits => panic!("{:?}", edits),
        },
        part => panic!("{:?}", part),
    }
}

fn dir(path: &str) -> ConfigPart {
    ConfigPart::Dir(Dir {
        prefix: DirPrefix::Default,
        salt: String::new(),
        path: path.into(),
    })
}

/// K24
#[test]
fn carriage_return_before_a_reference_is_a_line_feed() {
    assert_eq!(one("<dir>a\r&amp;b</dir>"), dir("a\n&b"));
    assert_eq!(one("<dir>a&#13;b</dir>"), dir("a\rb"));
}

/// K4
#[test]
fn text_split_by_a_comment_or_an_element_is_joined() {
    assert_eq!(one("<dir>/usr/<!-- c -->share</dir>"), dir("/usr/share"));
    assert_eq!(one("<dir>/usr/<x/>share</dir>"), dir("/usr/share"));
    assert_eq!(one("<dir><![CDATA[/a]]>/b</dir>"), dir("/a/b"));
}

/// K11
#[test]
fn empty_int_and_double_are_zero() {
    assert_eq!(edit_value("<int></int>"), Expression::from(0));
    assert_eq!(edit_value("<double/>"), Expression::from(0.0));
    assert_eq!(
        edit_value("<charset><int/><range><int/><int>3</int></range></charset>"),
        Expression::from(vec![IntOrRange::Int(0), IntOrRange::Range(0, 3)]),
    );
}

#[test]
fn int_is_read_like_strtol() {
    assert_eq!(edit_value("<int>010</int>"), Expression::from(8));
    assert_eq!(edit_value("<int>0x1f</int>"), Expression::from(31));
    assert_eq!(edit_value("<int> +5</int>"), Expression::from(5));
    assert_eq!(edit_value("<int>0</int>"), Expression::from(0));
    for bad in ["-1", "08", "0x", "5 ", "-+5", "4294967295"] {
        let doc = format!(
            "<fontconfig><match><edit name=\"size\"><int>{}</int></edit></match></fontconfig>",
            bad
        );
        assert!(parse_config_parts(&doc).is_err(), "{:?}", bad);
    }
}

#[test]
fn bool_is_read_like_fontconfig() {
    assert_eq!(edit_value("<bool>yes</bool>"), Expression::from(true));
    assert_eq!(edit_value("<bool>on</bool>"), Expression::from(true));
    assert_eq!(edit_value("<bool>off</bool>"), Expression::from(false));
    assert_eq!(edit_value("<bool>bogus</bool>"), Expression::from(false));
    assert!(parse_config_parts(
        "<fontconfig><match><edit name=\"size\"><bool>dontcare</bool></edit></match></fontconfig>"
    )
    .is_err());
}

#[test]
fn ceil_is_read() {
    assert_eq!(
        edit_value("<ceil><double>1.5</double></ceil>"),
        Expression::Unary(UnaryOp::Cecil, Box::new(Expression::from(1.5))),
    );
    // not an element fontconfig knows
    assert!(parse_config_parts(
        "<fontconfig><match><edit name=\"size\"><cecil><double>1.5</double></cecil></edit></match></fontconfig>"
    )
    .is_err());
}

#[test]
fn empty_langset_is_rejected() {
    assert!(parse_config_parts(
        "<fontconfig><match><edit name=\"lang\"><langset/></edit></match></fontconfig>"
    )
    .is_err());
}

/// K17, K12, K31
#[test]
fn alias_reads_like_fontconfig() {
    assert_eq!(
        one(
            "<alias><family>a</family><prefer><family></family><family>b</family></prefer></alias>"
        ),
        ConfigPart::Alias(Alias {
            alias: "a".into(),
            prefer: vec!["".into(), "b".into()],
            ..Alias::default()
        }),
    );
    assert_eq!(
        parts("<alias><prefer><family>b</family></prefer></alias>"),
        vec![]
    );
    assert_eq!(
        one("<alias><family>a</family><accept/><accept><family>b</family></accept><accept><family>c</family></accept></alias>"),
        ConfigPart::Alias(Alias {
            alias: "a".into(),
            accept: vec!["b".into()],
            ..Alias::default()
        }),
    );
}

/// K13
#[test]
fn alias_binding_is_kept() {
    match one(
        "<alias binding=\"same\"><family>a</family><prefer><family>b</family></prefer></alias>",
    ) {
        ConfigPart::Alias(a) => assert_eq!(a.binding, EditBinding::Same),
        part => panic!("{:?}", part),
    }
    match one("<alias><family>a</family></alias>") {
        ConfigPart::Alias(a) => assert_eq!(a.binding, EditBinding::Weak),
        part => panic!("{:?}", part),
    }
    assert_eq!(
        parts("<alias binding=\"bogus\"><family>a</family></alias>"),
        vec![]
    );
}

/// K1, and the empty directories fontconfig ignores
#[test]
fn ignored_directories() {
    assert_eq!(
        parts("<dir></dir><cachedir/><remap-dir as-path=\"/x\"/>"),
        vec![]
    );
    assert_eq!(parts("<remap-dir>/a</remap-dir>"), vec![]);
}

#[test]
fn unknown_prefix_is_no_prefix() {
    assert_eq!(one("<dir prefix=\"bogus\">a</dir>"), dir("a"));
}

/// K2, and the attribute values fontconfig ignores an element for
#[test]
fn ignored_tests_and_edits() {
    let m = |body: &str| match one(&format!("<match>{}</match>", body)) {
        ConfigPart::Match(m) => (m.tests.len(), m.edits.len()),
        part => panic!("{:?}", part),
    };
    assert_eq!(
        m("<test><string>a</string></test><edit><string>a</string></edit>"),
        (0, 0)
    );
    assert_eq!(
        m("<test name=\"family\" compare=\"bogus\"><string>a</string></test>"),
        (0, 0)
    );
    assert_eq!(
        m("<test name=\"family\" target=\"bogus\"><string>a</string></test>"),
        (0, 0)
    );
    assert_eq!(
        m("<test name=\"family\" qual=\"bogus\"><string>a</string></test>"),
        (0, 0)
    );
    assert_eq!(m("<test name=\"family\"/>"), (0, 0));
    assert_eq!(
        m("<edit name=\"family\" mode=\"bogus\"><string>a</string></edit>"),
        (0, 0)
    );
    assert_eq!(
        m("<edit name=\"family\" binding=\"bogus\"><string>a</string></edit>"),
        (0, 0)
    );
    assert_eq!(
        parts("<match target=\"bogus\"><edit name=\"family\"><string>a</string></edit></match>"),
        vec![]
    );
    // fontconfig knows these, the parser cannot hold them: dropping the test
    // would apply the edit everywhere
    assert!(parse_config_parts(
        "<fontconfig><match><test name=\"family\" qual=\"first\"><string>a</string></test></match></fontconfig>"
    )
    .is_err());
    match one("<selectfont><acceptfont><pattern><patelt><string>a</string></patelt></pattern></acceptfont></selectfont>") {
        ConfigPart::SelectFont(s) => assert_eq!(s.accepts, vec![FontMatch::Pattern(vec![])]),
        part => panic!("{:?}", part),
    }
}

/// K5
#[test]
fn rescan_anywhere_and_every_int_in_it() {
    assert_eq!(
        one("<rescan><int>5</int><int>7</int></rescan>"),
        ConfigPart::Config(Config {
            rescans: vec![5, 7],
            ..Config::default()
        }),
    );
}

#[test]
fn include_ignore_missing_is_read_like_fontconfig() {
    for (value, ignore) in [
        ("yes", true),
        ("true", true),
        ("1", true),
        ("on", true),
        ("no", false),
        ("bogus", false),
    ] {
        match one(&format!(
            "<include ignore_missing=\"{}\">a</include>",
            value
        )) {
            ConfigPart::Include(i) => assert_eq!(i.ignore_missing, ignore, "{:?}", value),
            part => panic!("{:?}", part),
        }
    }
}

fn with_env<R>(vars: &[(&str, Option<&str>)], f: impl FnOnce() -> R) -> R {
    let _guard = ENV.lock().unwrap_or_else(|e| e.into_inner());
    let saved: Vec<_> = vars
        .iter()
        .map(|(k, _)| (*k, std::env::var_os(k)))
        .collect();
    for (k, v) in vars {
        match v {
            Some(v) => std::env::set_var(k, v),
            None => std::env::remove_var(k),
        }
    }
    let r = f();
    for (k, v) in saved {
        match v {
            Some(v) => std::env::set_var(k, v),
            None => std::env::remove_var(k),
        }
    }
    r
}

fn xdg_dir(path: &str) -> Dir {
    Dir {
        prefix: DirPrefix::Xdg,
        salt: String::new(),
        path: path.into(),
    }
}

/// K8
#[test]
fn xdg_dir_is_also_under_xdg_data_dirs() {
    with_env(
        &[
            ("XDG_DATA_HOME", Some("/home")),
            ("XDG_DATA_DIRS", Some("/a/:/b::rel")),
        ],
        || {
            assert_eq!(
                xdg_dir("fonts").calculate_paths("fonts.conf"),
                ["/home/fonts", "/a/fonts", "/b/fonts"]
                    .iter()
                    .map(PathBuf::from)
                    .collect::<Vec<_>>(),
            );
            assert_eq!(
                xdg_dir("fonts").calculate_path("fonts.conf"),
                Path::new("/home/fonts")
            );
        },
    );
    with_env(
        &[("XDG_DATA_HOME", Some("/home")), ("XDG_DATA_DIRS", None)],
        || {
            assert_eq!(
                xdg_dir("fonts").calculate_paths("fonts.conf"),
                ["/home/fonts", "/usr/local/share/fonts", "/usr/share/fonts"]
                    .iter()
                    .map(PathBuf::from)
                    .collect::<Vec<_>>(),
            );
        },
    );
}

/// K14
#[test]
fn xdg_remap_dir_is_under_xdg_data_home() {
    with_env(
        &[
            ("XDG_DATA_HOME", Some("/data")),
            ("XDG_CONFIG_HOME", Some("/config")),
        ],
        || {
            let remap = RemapDir {
                prefix: DirPrefix::Xdg,
                as_path: "/x".into(),
                salt: String::new(),
                path: "fonts".into(),
            };
            assert_eq!(remap.calculate_path("fonts.conf"), Path::new("/data/fonts"));
        },
    );
}

/// K15
#[test]
fn tilde_is_home_followed_by_the_rest() {
    with_env(&[("HOME", Some("/h"))], || {
        let d = |path: &str| Dir {
            prefix: DirPrefix::Default,
            salt: String::new(),
            path: path.into(),
        };
        assert_eq!(
            d("~fonts").calculate_path("fonts.conf"),
            Path::new("/hfonts")
        );
        assert_eq!(
            d("~/fonts").calculate_path("fonts.conf"),
            Path::new("/h/fonts")
        );
        assert_eq!(d("~").calculate_path("fonts.conf"), Path::new("/h"));
        // an include puts a / between them (FcConfigGetFilename)
        let include = Include {
            prefix: DirPrefix::Default,
            ignore_missing: false,
            path: "~x.conf".into(),
        };
        assert_eq!(include.calculate_path("fonts.conf"), Path::new("/h/x.conf"));
    });
}

/// K22
#[test]
fn prefix_goes_before_an_absolute_or_tilde_path() {
    with_env(
        &[
            ("XDG_DATA_HOME", Some("/data")),
            ("XDG_DATA_DIRS", Some("/d")),
            ("HOME", Some("/h")),
        ],
        || {
            assert_eq!(
                xdg_dir("/abs").calculate_paths("fonts.conf"),
                vec![PathBuf::from("/data//abs"), PathBuf::from("/d//abs")],
            );
            assert_eq!(
                xdg_dir("~/x").calculate_path("fonts.conf"),
                Path::new("/data/~/x")
            );
            let relative = Dir {
                prefix: DirPrefix::Relative,
                salt: String::new(),
                path: "/abs".into(),
            };
            assert_eq!(
                relative.calculate_path("/etc/fonts/fonts.conf"),
                Path::new("/etc/fonts//abs")
            );
        },
    );
}

struct TempDir(PathBuf);

impl TempDir {
    fn new(name: &str) -> TempDir {
        let dir = std::env::temp_dir().join(format!("fc_parser_{}_{}", name, std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        TempDir(dir)
    }

    fn write(&self, path: &str, body: &str) {
        let path = self.0.join(path);
        std::fs::create_dir_all(path.parent().unwrap()).unwrap();
        std::fs::write(path, format!("<fontconfig>{}</fontconfig>", body)).unwrap();
    }
}

impl Drop for TempDir {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.0);
    }
}

/// K27
#[test]
fn reset_dirs_drops_remaps_too() {
    let tmp = TempDir::new("reset_remaps");
    tmp.write(
        "fonts.conf",
        "<remap-dir as-path=\"/x\">/a</remap-dir><reset-dirs/><dir>/b</dir>",
    );
    let mut fc = FontConfig::default();
    fc.merge_config(&tmp.0.join("fonts.conf")).unwrap();
    assert_eq!(fc.remap_dirs, vec![]);
    assert_eq!(
        fc.dirs.iter().map(|d| d.path.clone()).collect::<Vec<_>>(),
        vec![PathBuf::from("/b")]
    );
}

/// K10
#[test]
fn directory_named_like_a_config_file_is_included() {
    let tmp = TempDir::new("conf_dir");
    tmp.write(
        "fonts.conf",
        "<include prefix=\"relative\">conf.d</include>",
    );
    tmp.write("conf.d/10-a.conf", "<dir>/a</dir>");
    tmp.write("conf.d/20-b.conf/30-c.conf", "<dir>/c</dir>");
    tmp.write("conf.d/20-b.conf/x.conf", "<dir>/x</dir>");
    let mut fc = FontConfig::default();
    fc.merge_config(&tmp.0.join("fonts.conf")).unwrap();
    assert_eq!(
        fc.dirs.iter().map(|d| d.path.clone()).collect::<Vec<_>>(),
        vec![PathBuf::from("/a"), PathBuf::from("/c")],
    );
}
