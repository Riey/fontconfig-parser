#![no_main]
//! FontConfig::merge_config must find what fontconfig finds in the same tree
//! of config files: the same font dirs, cache dirs, loaded files and rescan
//! interval, with every <include> followed and every prefix resolved under
//! the same environment.
//!
//! The tree is written into a scratch directory that HOME and
//! FONTCONFIG_PATH point into (lib.rs `init`); include paths come from a
//! fixed list, so nothing outside the scratch directory is read. The XDG
//! variables vary per input. Compared only when both sides load the main
//! file: the parser may be stricter about it than fontconfig.
//!
//! Spelling is normalized on both sides (`canon`: absolute, `.`/`..`/`//`
//! resolved, duplicates dropped where fontconfig drops them: a repeated font
//! dir moves to the end, a repeated cache dir stays first), since fontconfig stores what the parser
//! returns as e.g. `./fonts` as an absolute path. `<remap-dir>` paths count
//! as font dirs, as they do in fontconfig; the parser keeps them in a list of
//! their own, so with any remap the dirs compare as sets.
use arbitrary::Arbitrary;
use fontconfig_parser::FontConfig;
use fontconfig_parser_fuzz::{canon, canon_list, canon_list_last, fc, gen, init, known, path_str};
use libfuzzer_sys::fuzz_target;
use std::fmt::Debug;
use std::path::Path;

const MAIN: &str = "fz-main.conf";

/// Where the other files of a tree go. Names start with fz- so that an
/// include fontconfig does not find under FONTCONFIG_PATH is not found in
/// /etc/fonts either, which fontconfig searches next.
const PLACES: &[&str] = &[
    "fz-conf.d/10-a.conf", "fz-conf.d/20-b.conf", "fz-conf.d/5-c.conf", "fz-conf.d/x-d.conf",
    "fz-conf.d/30-e.txt", "fz-conf.d/50-nest.conf/60-f.conf", "fz-sub/b.conf", "fz-sub/40-g.conf",
    "home/fz-home.conf", "home/.config/fontconfig/fonts.conf", "home/.config/fz.conf",
    "home/xdg-config/fontconfig/fonts.conf",
];

/// What an <include> names; `{ROOT}` is the scratch directory.
const INCLUDES: &[&str] = &[
    "fz-conf.d", "fz-conf.d/", "fz-conf.d/10-a.conf", "fz-conf.d/50-nest.conf", "fz-sub",
    "fz-sub/b.conf", "b.conf", "40-g.conf", "fz-main.conf", "fz-missing.conf", "~/fz-home.conf",
    "fontconfig/fonts.conf", "fz.conf", "{ROOT}/fz-sub/b.conf", "{ROOT}/fz-conf.d",
    "../fz-main.conf", "./fz-sub/b.conf", "fz-sub//b.conf",
];

/// What a <dir>, <cachedir> or <remap-dir> names. These are never read.
const DIRS: &[&str] = &[
    "fonts", "/usr/share/fonts", "/usr/share/fonts/", "~/.fonts", "~/fonts", "~", "~fonts", ".",
    "..", "a/../b", "a/./b", "/a//b", "fontconfig", "{ROOT}/x", "rel/", "",
];

const PREFIXES: &[&str] = &["default", "cwd", "xdg", "relative"];
const BOOLS: &[&str] = &["yes", "no", "true", "false", "1", "0", "on", "off"];

#[derive(Arbitrary, Debug)]
enum Xdg {
    Unset,
    Empty,
    /// a directory in the scratch tree
    Root,
    Relative,
    Tilde,
}

#[derive(Arbitrary, Debug)]
enum Part {
    Dir {
        prefix: Option<gen::Text>,
        salt: Option<gen::Text>,
        path: gen::Text,
    },
    CacheDir {
        prefix: Option<gen::Text>,
        path: gen::Text,
    },
    RemapDir {
        prefix: Option<gen::Text>,
        as_path: Option<gen::Text>,
        salt: Option<gen::Text>,
        path: gen::Text,
    },
    Include {
        prefix: Option<gen::Text>,
        ignore_missing: Option<gen::Text>,
        path: u8,
    },
    ResetDirs,
    Rescan {
        in_config: bool,
        value: gen::Text,
    },
    /// anything else of fonts.dtd, minus <include>
    Other(gen::Element),
}

#[derive(Arbitrary, Debug)]
struct Input {
    data_home: Xdg,
    cache_home: Xdg,
    config_home: Xdg,
    main: Vec<Part>,
    files: Vec<(u8, Vec<Part>)>,
}

fn attribute(out: &mut String, name: &str, value: &str) {
    out.push(' ');
    out.push_str(name);
    out.push_str("=\"");
    gen::escape_into(out, value);
    out.push('"');
}

fn write_part(out: &mut String, part: &Part, root: &str) {
    let path = |t: &gen::Text| t.resolve(DIRS).replace("{ROOT}", root);
    match part {
        Part::Dir {
            prefix,
            salt,
            path: p,
        } => {
            out.push_str("<dir");
            if let Some(prefix) = prefix {
                attribute(out, "prefix", &prefix.resolve(PREFIXES));
            }
            if let Some(salt) = salt {
                attribute(out, "salt", &salt.value());
            }
            out.push('>');
            gen::escape_into(out, &path(p));
            out.push_str("</dir>");
        }
        Part::CacheDir { prefix, path: p } => {
            out.push_str("<cachedir");
            if let Some(prefix) = prefix {
                attribute(out, "prefix", &prefix.resolve(PREFIXES));
            }
            out.push('>');
            gen::escape_into(out, &path(p));
            out.push_str("</cachedir>");
        }
        Part::RemapDir {
            prefix,
            as_path,
            salt,
            path: p,
        } => {
            out.push_str("<remap-dir");
            if let Some(prefix) = prefix {
                attribute(out, "prefix", &prefix.resolve(PREFIXES));
            }
            if let Some(as_path) = as_path {
                attribute(out, "as-path", &path(as_path));
            }
            if let Some(salt) = salt {
                attribute(out, "salt", &salt.value());
            }
            out.push('>');
            gen::escape_into(out, &path(p));
            out.push_str("</remap-dir>");
        }
        Part::Include {
            prefix,
            ignore_missing,
            path: p,
        } => {
            out.push_str("<include");
            if let Some(prefix) = prefix {
                attribute(out, "prefix", &prefix.resolve(PREFIXES));
            }
            if let Some(ignore_missing) = ignore_missing {
                attribute(out, "ignore_missing", &ignore_missing.resolve(BOOLS));
            }
            out.push('>');
            gen::escape_into(out, &gen::pick(INCLUDES, *p).replace("{ROOT}", root));
            out.push_str("</include>");
        }
        Part::ResetDirs => out.push_str("<reset-dirs/>"),
        Part::Rescan { in_config, value } => {
            if *in_config {
                out.push_str("<config>");
            }
            out.push_str("<rescan><int>");
            gen::escape_into(out, &value.value());
            out.push_str("</int></rescan>");
            if *in_config {
                out.push_str("</config>");
            }
        }
        Part::Other(element) => gen::write_element(out, element, &["include"], 1),
    }
}

fn document(parts: &[Part], root: &str) -> String {
    let mut out = String::from("<fontconfig>");
    for part in parts {
        write_part(&mut out, part, root);
    }
    out.push_str("</fontconfig>");
    out
}

fn set_xdg(var: &str, xdg: &Xdg, root: &Path, name: &str) {
    match xdg {
        Xdg::Unset => std::env::remove_var(var),
        Xdg::Empty => std::env::set_var(var, ""),
        Xdg::Root => std::env::set_var(var, root.join("home").join(name)),
        Xdg::Relative => std::env::set_var(var, "fz-relative-xdg"),
        Xdg::Tilde => std::env::set_var(var, format!("~/{name}")),
    }
}

/// Whether an <include> of the tree leads back to the file it is in: to
/// the file itself, to a directory holding it, or to the main file. Include
/// targets come from INCLUDES, so resolving them against the scratch
/// directory (FONTCONFIG_PATH) and against the including file's directory
/// covers how either side may read them.
fn include_cycle(tree: &[(String, String)]) -> bool {
    let root = path_str(init());
    let rel = |p: &str| {
        canon(p)
            .strip_prefix(&format!("{root}/"))
            .map(str::to_owned)
    };
    tree.iter().any(|(place, xml)| {
        let Ok(doc) = roxmltree::Document::parse(xml) else {
            return false;
        };
        let dir = Path::new(place).parent().map(path_str).unwrap_or_default();
        doc.descendants()
            .filter(|n| n.has_tag_name("include"))
            .any(|n| {
                let target = n.text().unwrap_or("").replacen("~/", "home/", 1);
                [
                    format!("{root}/{target}"),
                    format!("{root}/{dir}/{target}"),
                    target.clone(),
                ]
                .iter()
                .filter_map(|t| rel(t))
                .any(|t| t == *place || t == MAIN || place.starts_with(&format!("{t}/")))
            })
    })
}

/// Whether an <include> without ignore_missing names nothing that exists,
/// looked up the ways include_cycle resolves it.
fn missing_include(tree: &[(String, String)]) -> bool {
    let root = path_str(init());
    tree.iter().any(|(place, xml)| {
        let Ok(doc) = roxmltree::Document::parse(xml) else {
            return false;
        };
        let dir = Path::new(place).parent().map(path_str).unwrap_or_default();
        doc.descendants()
            .filter(|n| n.has_tag_name("include"))
            .filter(|n| {
                !matches!(
                    n.attribute("ignore_missing"),
                    Some("yes" | "true" | "1" | "on")
                )
            })
            .any(|n| {
                let target = n.text().unwrap_or("").replacen("~/", "home/", 1);
                ![
                    format!("{root}/{target}"),
                    format!("{root}/{dir}/{target}"),
                    target,
                ]
                .iter()
                .any(|t| Path::new(t).exists())
            })
    })
}

fn differ(what: &str, a: &dyn Debug, b: &dyn Debug, tree: &[(String, String)]) -> String {
    let mut files = String::new();
    for (path, xml) in tree {
        files.push_str(&format!("--- {path}\n{xml}\n"));
    }
    let env: Vec<_> = [
        "XDG_DATA_HOME", "XDG_CACHE_HOME", "XDG_CONFIG_HOME", "HOME", "FONTCONFIG_PATH",
    ]
    .iter()
    .map(|v| (v, std::env::var(v).ok()))
    .collect();
    format!(
        "{what} differ\n{files}--- environment\n{env:?}\n--- fontconfig\n{a:#?}\n--- FontConfig::merge_config\n{b:#?}\n\
         --- fontconfig {}",
        fc::version()
    )
}

fuzz_target!(|input: Input| {
    let mut tree = Vec::new();
    if let Err((report, known)) = check(&input, &mut tree) {
        let known = known
            .or_else(|| {
                // the main file the parser rejects is never compared
                let rejected = tree[1..]
                    .iter()
                    .any(|(_, xml)| fontconfig_parser::parse_config_parts(xml).is_err());
                rejected.then_some(known::REJECTED_INCLUDE)
            })
            .or_else(|| known::find(tree.iter().map(|(_, xml)| xml.as_str())))
            .or_else(|| known::find_in_paths(tree.iter().map(|(path, _)| path.as_str())))
            .or_else(|| {
                let relative = [&input.data_home, &input.cache_home, &input.config_home]
                    .iter()
                    .any(|x| matches!(x, Xdg::Relative));
                let xdg = tree.iter().any(|(_, xml)| xml.contains("prefix=\"xdg\""));
                if relative && xdg {
                    Some(known::RELATIVE_XDG)
                } else {
                    (matches!(input.config_home, Xdg::Empty) && xdg)
                        .then_some(known::EMPTY_XDG_CONFIG)
                }
            })
            .or_else(|| include_cycle(&tree).then_some(known::READ_TWICE))
            .or_else(|| missing_include(&tree).then_some(known::MISSING_INCLUDE))
            .or_else(|| {
                let has = |tag: &str| tree.iter().any(|(_, xml)| xml.contains(tag));
                (has("<remap-dir") && has("<reset-dirs")).then_some(known::RESET_REMAPS)
            })
            .or_else(|| {
                let nested = tree[1..]
                    .iter()
                    .any(|(_, xml)| xml.contains("<include prefix=\"relative\""));
                nested.then_some(known::RELATIVE_INCLUDE)
            });
        if known::skipping() && known.is_some() {
            return;
        }
        panic!("{report}{}", known::note(known));
    }
});

/// `Err((report, known))`, where `known` names a known difference that only
/// the result shows.
fn check(
    input: &Input,
    tree: &mut Vec<(String, String)>,
) -> Result<(), (String, Option<&'static str>)> {
    let root = init();
    let root_str = path_str(root);
    let _ = std::fs::remove_dir_all(root);
    std::fs::create_dir_all(root.join("home")).unwrap();

    tree.push((MAIN.to_owned(), document(&input.main, &root_str)));
    for (place, parts) in &input.files {
        tree.push((
            gen::pick(PLACES, *place).to_owned(),
            document(parts, &root_str),
        ));
    }
    for (place, xml) in tree.iter() {
        let path = root.join(place);
        std::fs::create_dir_all(path.parent().unwrap()).unwrap();
        std::fs::write(path, xml).unwrap();
    }
    set_xdg("XDG_DATA_HOME", &input.data_home, root, "xdg-data");
    set_xdg("XDG_CACHE_HOME", &input.cache_home, root, "xdg-cache");
    set_xdg("XDG_CONFIG_HOME", &input.config_home, root, "xdg-config");

    let main = root.join(MAIN);
    // with skipping on, a tree with a known difference in its files is
    // skipped whatever the result: fontconfig need not load it
    if known::skipping()
        && (known::find(tree.iter().map(|(_, xml)| xml.as_str())).is_some()
            || known::find_in_paths(tree.iter().map(|(path, _)| path.as_str())).is_some())
    {
        let _ = FontConfig::default().merge_config(&main);
        return Ok(());
    }

    let Some(theirs) = fc::Config::from_file(&main) else {
        return Ok(());
    };
    let mut ours = FontConfig::default();
    if ours.merge_config(&main).is_err() {
        return Ok(());
    }

    // fontconfig lists the directories it loaded too; the parser only files
    let mut files_theirs: Vec<String> = theirs
        .config_files()
        .into_iter()
        .filter(|p| Path::new(p).is_file())
        .map(|p| canon(&p))
        .collect();
    let mut files_ours: Vec<String> = ours
        .config_files
        .iter()
        .map(|p| canon(&path_str(p)))
        .collect();
    files_theirs.sort();
    files_ours.sort();
    // a file fontconfig read twice applies twice: whatever differs, that may be why
    let (mut once_theirs, mut once_ours) = (files_theirs.clone(), files_ours.clone());
    once_theirs.dedup();
    once_ours.dedup();
    let twice = (once_theirs.len() < files_theirs.len() && once_theirs == once_ours)
        .then_some(known::READ_TWICE);

    let mut dirs_theirs = canon_list_last(theirs.font_dirs());
    let mut dirs_ours = canon_list_last(
        ours.dirs
            .iter()
            .map(|d| path_str(&d.path))
            .chain(ours.remap_dirs.iter().map(|r| path_str(&r.path))),
    );
    if !ours.remap_dirs.is_empty() {
        dirs_theirs.sort();
        dirs_ours.sort();
    }
    if dirs_theirs != dirs_ours {
        return Err((differ("font dirs", &dirs_theirs, &dirs_ours, tree), twice));
    }

    let cache_theirs = canon_list(theirs.cache_dirs());
    let cache_ours = canon_list(ours.cache_dirs.iter().map(|p| path_str(p)));
    if cache_theirs != cache_ours {
        return Err((
            differ("cache dirs", &cache_theirs, &cache_ours, tree),
            twice,
        ));
    }

    if files_theirs != files_ours {
        return Err((
            differ("loaded files", &files_theirs, &files_ours, tree),
            twice,
        ));
    }

    // FcConfigCreate starts the interval at 30 seconds; the last <rescan> wins
    let rescan_theirs = i64::from(theirs.rescan_interval());
    let rescan_ours = ours.config.rescans.last().map_or(30, |&r| i64::from(r));
    if rescan_theirs != rescan_ours {
        return Err((
            differ("rescan intervals", &rescan_theirs, &rescan_ours, tree),
            twice,
        ));
    }
    Ok(())
}
