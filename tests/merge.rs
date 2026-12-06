use fontconfig_parser::*;

#[test]
fn merge_full() {
    let mut c = FontConfig::default();
    c.merge_config("./test-conf/fonts.conf").unwrap();

    // 00-5_reset-dirs.conf
    assert!(!c.dirs.contains(&DirData {
        path: "/before/reset".into(),
        salt: "".into(),
    }));
    assert!(c.dirs.contains(&DirData {
        path: "/after/reset".into(),
        salt: "".into(),
    }));

    // 00-6_reset-dirs-lex-order.conf
    assert!(c.dirs.contains(&DirData {
        path: "/after/after/reset".into(),
        salt: "".into(),
    }));

    // 00-nixos-cache.conf
    assert!(c.dirs.contains(&DirData {
        path: "/nix/store/i1yhgnfvaihqzs079lcx4zjnrdzcvaak-noto-fonts-2020-01-23".into(),
        salt: "".into(),
    }));

    // 69-unifont.yaml
    assert!(c.aliases.contains(&Alias {
        alias: "serif".into(),
        prefer: vec!["FreeSerif".into(), "Code2000".into(), "Code2001".into(),],
        accept: vec![],
        default: vec![],
        binding: EditBinding::Weak,
    }));
}

#[test]
fn dir_include_filters_conf_files_and_xdg_ignores_empty_or_relative() {
    let tmp = std::env::temp_dir().join(format!("fc_parser_test_{}", std::process::id()));
    let conf_d = tmp.join("conf.d");
    let _ = std::fs::remove_dir_all(&tmp);
    std::fs::create_dir_all(&conf_d).unwrap();

    std::fs::write(
        tmp.join("fonts.conf"),
        r#"<?xml version="1.0"?><fontconfig><include prefix="relative">conf.d</include></fontconfig>"#,
    )
    .unwrap();
    std::fs::write(
        conf_d.join("10-active.conf"),
        r#"<?xml version="1.0"?><fontconfig><dir>/active/fonts</dir></fontconfig>"#,
    )
    .unwrap();
    std::fs::write(
        conf_d.join("10-disabled.conf.bak"),
        r#"<?xml version="1.0"?><fontconfig><dir>/disabled/backup</dir></fontconfig>"#,
    )
    .unwrap();
    std::fs::write(
        conf_d.join("local.conf"),
        r#"<?xml version="1.0"?><fontconfig><dir>/unnumbered/local</dir></fontconfig>"#,
    )
    .unwrap();
    std::fs::write(conf_d.join("README"), "not xml").unwrap();

    let mut fc = FontConfig::default();
    fc.merge_config(&tmp.join("fonts.conf")).unwrap();
    assert!(fc.dirs.iter().any(|d| d.path == std::path::Path::new("/active/fonts")));
    assert!(!fc.dirs.iter().any(|d| d.path == std::path::Path::new("/disabled/backup")));
    assert!(!fc.dirs.iter().any(|d| d.path == std::path::Path::new("/unnumbered/local")));

    // Empty or relative XDG_DATA_HOME must fall back to ~/.local/share per XDG spec
    let prev_xdg = std::env::var_os("XDG_DATA_HOME");
    std::env::set_var("XDG_DATA_HOME", "");
    let d = Dir {
        prefix: DirPrefix::Xdg,
        salt: String::new(),
        path: "fonts".into(),
    };
    let calc_empty = d.calculate_path("fonts.conf");
    assert!(calc_empty.ends_with("fonts") && calc_empty != std::path::Path::new("fonts"));

    std::env::set_var("XDG_DATA_HOME", "relative/not/allowed");
    let calc_rel = d.calculate_path("fonts.conf");
    assert_eq!(calc_rel, calc_empty);

    match prev_xdg {
        Some(v) => std::env::set_var("XDG_DATA_HOME", v),
        None => std::env::remove_var("XDG_DATA_HOME"),
    }
    let _ = std::fs::remove_dir_all(&tmp);
}
