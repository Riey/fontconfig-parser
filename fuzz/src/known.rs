//! Differences already found and understood. When `FUZZ_FC_SKIP_KNOWN` is
//! set, a divergence whose input holds one of these is skipped instead of
//! reported, so a run reaches differences that are not yet known. Each entry
//! names the construct that triggers it; remove the entry when the parser is
//! fixed.

use roxmltree::{Document, Node};

pub struct Known {
    pub name: &'static str,
    /// Whether this element, in a document the parser accepted, triggers it.
    pub hit: fn(Node) -> bool,
}

/// Elements whose effect fontconfig applies wherever they appear.
const PARTS: &[&str] = &[
    "dir", "cachedir", "remap-dir", "reset-dirs", "include", "match", "alias", "selectfont",
    "config", "rescan", "description", "fontconfig",
];

pub const KNOWN: &[Known] = &[
    Known {
        name: "K1: <remap-dir> without as-path is ignored by fontconfig, kept by the parser",
        hit: |n| n.has_tag_name("remap-dir") && n.attribute("as-path").is_none(),
    },
    Known {
        name: "K2: <test>/<edit>/<patelt> without name is ignored by fontconfig, read as family by the parser",
        hit: |n| {
            (n.has_tag_name("test") || n.has_tag_name("edit") || n.has_tag_name("patelt"))
                && n.attribute("name").is_none()
        },
    },
    Known {
        name: "K3: fontconfig applies a config element anywhere, the parser only under the root",
        hit: |n| {
            n.is_element()
                && PARTS.contains(&n.tag_name().name())
                && n.parent_element().is_some_and(|p| p.parent_element().is_some())
        },
    },
    Known {
        name: "K4: fontconfig joins all the text of an element, the parser takes the text before the first child element",
        hit: |n| n.children().filter(|c| c.is_text()).count() > 1,
    },
    Known {
        name: "K5: fontconfig applies <rescan> anywhere, the parser only inside <config>",
        hit: |n| n.has_tag_name("rescan") && !n.parent_element().is_some_and(|p| p.has_tag_name("config")),
    },
    Known {
        name: "K6: fontconfig reads a <langset> from its <string> children, the parser from its text",
        hit: |n| n.has_tag_name("langset") && n.children().any(|c| c.is_text()),
    },
    Known {
        name: "K7: fontconfig uses every value of a <test>/<edit>/<patelt>, the parser only the first",
        hit: |n| {
            (n.has_tag_name("test") || n.has_tag_name("edit") || n.has_tag_name("patelt"))
                && n.children().filter(|c| c.is_element()).count() > 1
        },
    },
    Known {
        name: "K8: fontconfig adds $XDG_DATA_DIRS/<path> for <dir prefix=\"xdg\">, the parser only $XDG_DATA_HOME/<path>",
        hit: |n| n.has_tag_name("dir") && n.attribute("prefix") == Some("xdg"),
    },
    Known {
        name: "K9: fontconfig reads <cachedir prefix=\"relative\"> against the working directory, the parser against the file",
        hit: |n| n.has_tag_name("cachedir") && n.attribute("prefix") == Some("relative"),
    },
    Known {
        name: "K11: fontconfig reads an empty <int> or <double> as 0, the parser rejects it (or drops it from a <charset> or an operator)",
        hit: |n| (n.has_tag_name("int") || n.has_tag_name("double")) && n.text().is_none(),
    },
    Known {
        name: "K12: fontconfig ignores an <alias> without <family>, the parser keeps it as the family \"\"",
        hit: |n| n.has_tag_name("alias") && !n.children().any(|c| c.has_tag_name("family")),
    },
    Known {
        name: "K13: fontconfig honors <alias binding=…>, the parser drops the attribute",
        hit: |n| n.has_tag_name("alias") && n.attribute("binding").is_some(),
    },
    Known {
        name: "K14: <remap-dir prefix=\"xdg\"> is under $XDG_DATA_HOME to fontconfig, under $XDG_CONFIG_HOME to the parser",
        hit: |n| n.has_tag_name("remap-dir") && n.attribute("prefix") == Some("xdg"),
    },
    Known {
        name: "K15: fontconfig reads ~name as $HOME followed by name, the parser as a relative path",
        hit: |n| {
            ["dir", "cachedir", "remap-dir", "include"].contains(&n.tag_name().name())
                && n.text().is_some_and(|t| t.starts_with('~') && t != "~" && !t.starts_with("~/"))
        },
    },
    Known {
        name: "K16: fontconfig ignores <include prefix=\"cwd\"> and searches FONTCONFIG_PATH, the parser reads it against the working directory",
        hit: |n| n.has_tag_name("include") && n.attribute("prefix") == Some("cwd"),
    },
    Known {
        name: "K17: fontconfig adds an empty <family> of <prefer>/<accept>/<default> as the family \"\", the parser drops it",
        hit: |n| {
            n.has_tag_name("family")
                && n.text().is_none()
                && n.parent_element().is_some_and(|p| ["prefer", "accept", "default"].contains(&p.tag_name().name()))
        },
    },
    Known {
        name: "K18: fontconfig reads the path / (also /. and the like) as the working directory, the parser as /",
        hit: |n| {
            ["dir", "cachedir", "remap-dir", "include"].contains(&n.tag_name().name())
                && n.text().is_some_and(|t| t.starts_with('/') && crate::canon(t) == "/")
        },
    },
    Known {
        name: "K21: fontconfig drops a whole <match> when an element other than <test>/<edit> in it holds elements, the parser ignores that element",
        hit: |n| {
            n.is_element()
                && !n.has_tag_name("test")
                && !n.has_tag_name("edit")
                && n.parent_element().is_some_and(|p| p.has_tag_name("match"))
                && n.children().any(|c| c.is_element())
        },
    },
    Known {
        name: "K22: with prefix=\"xdg\" or \"relative\", fontconfig appends even an absolute or ~ path to the prefix directory, the parser takes it as it is",
        hit: |n| {
            ["dir", "cachedir", "remap-dir", "include"].contains(&n.tag_name().name())
                && matches!(n.attribute("prefix"), Some("xdg" | "relative"))
                && n.text().is_some_and(|t| t.starts_with('/') || t.starts_with('~'))
        },
    },
    Known {
        name: "K23: fontconfig folds every operand of a comparison or unary operator, the parser takes the first two (one)",
        hit: |n| {
            let operands = n.children().filter(|c| c.is_element()).count();
            let name = n.tag_name().name();
            (["eq", "not_eq", "less", "less_eq", "more", "more_eq", "contains", "not_contains"].contains(&name)
                && operands > 2)
                || (["not", "floor", "ceil", "cecil", "round", "trunc"].contains(&name) && operands > 1)
        },
    },
    Known {
        name: "K24: a carriage return in text becomes a line feed in fontconfig (expat, as XML requires), the parser keeps it",
        hit: |n| n.is_text() && n.text().is_some_and(|t| t.contains('\r')),
    },
    Known {
        name: "K25: fontconfig 2.15 drops a trailing .. of a path instead of going up a directory (2.18.4 goes up), the parser keeps it",
        hit: |n| {
            crate::fc::version() < 21800
                && ["dir", "cachedir", "remap-dir", "include"].contains(&n.tag_name().name())
                && n.text().map(|t| t.trim_end_matches('/')).is_some_and(|t| t == ".." || t.ends_with("/.."))
        },
    },
    Known {
        name: "K31: of several <prefer>/<accept>/<default> in an <alias>, fontconfig uses the first of each (and warns), the parser joins them",
        hit: |n| {
            n.has_tag_name("alias")
                && ["prefer", "accept", "default"]
                    .iter()
                    .any(|tag| n.children().filter(|c| c.has_tag_name(*tag)).count() > 1)
        },
    },
    Known {
        name: "K32: an element inside <string>/<int>/<double>/<bool>/<const>/<name> is another value to fontconfig, the parser ignores it",
        hit: |n| {
            n.is_element()
                && n.parent_element()
                    .is_some_and(|p| ["string", "int", "double", "bool", "const", "name"].contains(&p.tag_name().name()))
        },
    },
];

/// Known differences that hang on the environment, decided by diff_dirs.
pub const EMPTY_XDG_CONFIG: &str =
    "K29: with prefix=\"xdg\", fontconfig takes an empty XDG_CONFIG_HOME as it is, the parser as unset, as the XDG spec says";
pub const RELATIVE_XDG: &str =
    "K19: with prefix=\"xdg\", fontconfig uses a relative XDG_*_HOME against the working directory, the parser ignores it as the XDG spec says";

/// Known differences that span the files of a tree, decided by diff_dirs.
pub const REJECTED_INCLUDE: &str =
    "K26: the parser rejects a file fontconfig only warns about (an unknown prefix=, an empty <dir>, a bad <match target>, …), and merge_config skips such a file without an error when it is included";
pub const RESET_REMAPS: &str =
    "K27: <reset-dirs/> also drops the <remap-dir>s before it in fontconfig, the parser keeps them";

pub const RELATIVE_INCLUDE: &str =
    "K28: <include prefix=\"relative\"> in an included file is found under the main file's directory by fontconfig, under the including file's by the parser";

/// Known differences that show in the result only, decided by diff_dirs.
pub const READ_TWICE: &str =
    "K20: fontconfig reads a file each time it is included (twice over, or in a cycle), the parser once";
pub const MISSING_INCLUDE: &str =
    "K30: a missing <include> without ignore_missing is an error to fontconfig, which stops reading that file and the rest of its directory (an ignore_missing <include> above it swallows the error), the parser reads on";

/// Known differences that hang on the files of a tree rather than on what
/// they hold.
pub fn find_in_paths<'a>(paths: impl IntoIterator<Item = &'a str>) -> Option<&'static str> {
    paths.into_iter().any(|p| p.contains(".conf/")).then_some(
        "K10: fontconfig loads a directory named like a config file (50-x.conf/) from an included directory, the parser skips it",
    )
}

/// The line a report ends with when its input holds a known difference.
pub fn note(known: Option<&str>) -> String {
    known
        .map(|k| format!("\n--- known difference\n{k}"))
        .unwrap_or_default()
}

pub fn skipping() -> bool {
    static SKIP: std::sync::OnceLock<bool> = std::sync::OnceLock::new();
    *SKIP.get_or_init(|| std::env::var_os("FUZZ_FC_SKIP_KNOWN").is_some())
}

/// The first known difference any of `docs` holds.
pub fn find<'a>(docs: impl IntoIterator<Item = &'a str>) -> Option<&'static str> {
    for xml in docs {
        let Ok(doc) = Document::parse_with_options(
            xml,
            roxmltree::ParsingOptions {
                allow_dtd: true,
                ..Default::default()
            },
        ) else {
            continue;
        };
        for node in doc.descendants() {
            if let Some(k) = KNOWN.iter().find(|k| (k.hit)(node)) {
                return Some(k.name);
            }
        }
    }
    None
}
