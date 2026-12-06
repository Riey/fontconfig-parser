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
        name: "K33: fontconfig before 2.18 reads freed memory when it substitutes with a <test> without name (AddressSanitizer: heap-use-after-free), which both sides otherwise ignore",
        hit: |n| crate::fc::version() < 21800 && n.has_tag_name("test") && n.attribute("name").is_none(),
    },
    Known {
        name: "K34: fontconfig reads past an <if> with an even number of operands (FcTypecheckExpr takes the last operand for the then/else pair: SEGV); an <if> whose operands push no value counts too, so every <if> stays away from fontconfig",
        hit: |n| n.has_tag_name("if"),
    },
    Known {
        name: "K3: fontconfig applies a config element anywhere, the parser only under the root",
        hit: |n| {
            n.is_element()
                && PARTS.contains(&n.tag_name().name())
                && n.parent_element().is_some_and(|p| {
                    p.parent_element().is_some() && !(n.has_tag_name("rescan") && p.has_tag_name("config"))
                })
        },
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
        name: "K9: fontconfig ignores prefix=\"relative\" on <cachedir> and reads the path against the working directory, the parser against the file, as it does for <dir>",
        hit: |n| n.has_tag_name("cachedir") && n.attribute("prefix") == Some("relative"),
    },
    Known {
        name: "K13: fontconfig honors <alias binding=…>, the parser drops the attribute",
        hit: |n| n.has_tag_name("alias") && n.attribute("binding").is_some(),
    },
    Known {
        name: "K16: fontconfig ignores prefix=\"cwd\" on <include> and searches FONTCONFIG_PATH, the parser reads the path against the working directory, as it does for <dir>",
        hit: |n| n.has_tag_name("include") && n.attribute("prefix") == Some("cwd"),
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
        name: "K25: fontconfig 2.15 drops a trailing .. of a path instead of going up a directory (2.18.4 goes up), the parser keeps it",
        hit: |n| {
            crate::fc::version() < 21800
                && ["dir", "cachedir", "remap-dir", "include"].contains(&n.tag_name().name())
                && n.text().map(|t| t.trim_end_matches('/')).is_some_and(|t| t == ".." || t.ends_with("/.."))
        },
    },
    Known {
        name: "K32: fontconfig leaves values on its stack where an element pushes its own without taking all of its children's: one inside <string>, <int>, <double>, <bool>, <const>, <name>, <family> or <glob>, or those under a <glob>, <test>, <edit>, <pattern> or <patelt> in an operator, <test> or <edit> (the pop stops there); a later element takes them, or a <match> stops at them and is dropped. The parser ignores them",
        hit: |n| {
            const PUSH_ONLY: &[&str] = &["string", "int", "double", "bool", "const", "name", "family", "glob"];
            const POP_ALL: &[&str] = &[
                "test", "edit", "or", "and", "eq", "not_eq", "less", "less_eq", "more", "more_eq", "contains",
                "not_contains", "plus", "minus", "times", "divide", "if",
            ];
            const STOP_POP: &[&str] = &["glob", "test", "edit", "pattern", "patelt"];
            n.is_element()
                && n.parent_element().is_some_and(|p| {
                    let parent = p.tag_name().name();
                    PUSH_ONLY.contains(&parent)
                        || (POP_ALL.contains(&parent) && STOP_POP.contains(&n.tag_name().name()))
                })
        },
    },
];

/// Known differences that hang on the environment, decided by diff_dirs.
pub const EMPTY_XDG: &str =
    "K29: with prefix=\"xdg\", fontconfig takes an empty XDG_CONFIG_HOME or XDG_DATA_HOME as it is, the parser as unset, as the XDG spec says";
pub const RELATIVE_XDG: &str =
    "K19: with prefix=\"xdg\", fontconfig uses a relative XDG_*_HOME against the working directory, the parser ignores it as the XDG spec says";

/// Known differences that span the files of a tree, decided by diff_dirs.
pub const REJECTED_INCLUDE: &str =
    "K26: the parser rejects a file fontconfig reads with warnings (an <edit> without a value, an expression it does not know, a value it cannot hold such as qual=\"first\", …), and merge_config skips such a file without an error when it is included";

pub const RELATIVE_INCLUDE: &str =
    "K28: fontconfig ignores prefix=\"relative\" on <include> and searches FONTCONFIG_PATH, the parser reads the path against the including file's directory, as it does for <dir> (the two meet for a main file in FONTCONFIG_PATH)";

/// Known differences that show in the result only, decided by diff_dirs.
pub const READ_TWICE: &str =
    "K20: fontconfig reads a file again when an include names it another way (a/../b.conf after b.conf; it compares names, not files), the parser once";
pub const INCLUDED_ERROR: &str =
    "K30: an error in an included file (a missing <include> without ignore_missing, an <alias> without <family>, an <int> it cannot read, …) makes fontconfig skip the rest of that file's directory and fail the files that include it, up to an ignore_missing <include>; the parser reads on";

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
