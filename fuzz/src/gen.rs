//! Fontconfig documents built from fontconfig's own vocabulary. Every
//! document is well-formed XML, so inputs reach src/parser.rs instead of
//! dying in roxmltree.

use arbitrary::Arbitrary;
use std::borrow::Cow;

/// Elements of fonts.dtd (and `cecil`, the parser's spelling of `ceil`).
pub const ELEMENTS: &[&str] = &[
    "fontconfig", "match", "test", "edit", "alias", "family", "prefer", "accept", "default",
    "selectfont", "acceptfont", "rejectfont", "glob", "pattern", "patelt", "description", "config",
    "rescan", "blank", "dir", "cachedir", "remap-dir", "reset-dirs", "include", "int", "double",
    "string", "bool", "const", "name", "matrix", "range", "charset", "langset", "plus", "minus",
    "times", "divide", "or", "and", "not", "if", "eq", "not_eq", "less", "less_eq", "more",
    "more_eq", "contains", "not_contains", "floor", "ceil", "cecil", "round", "trunc",
];

pub const ATTRIBUTES: &[&str] = &[
    "target", "name", "qual", "compare", "mode", "binding", "ignore-blanks", "prefix", "salt",
    "as-path", "ignore_missing",
];

/// The `name=` values the parser knows, in the order of src/types/property.rs.
pub const PROPERTIES: &[&str] = &[
    "family", "familylang", "style", "stylelang", "fullname", "fullnamelang", "slant", "weight",
    "size", "width", "aspect", "pixelsize", "spacing", "foundry", "antialias", "hinting",
    "hintstyle", "verticallayout", "autohint", "globaladvance", "file", "index", "rasterizer",
    "outline", "scalable", "color", "scale", "dpi", "rgba", "lcdfilter", "minspace", "charset",
    "lang", "fontversion", "capability", "fontformat", "embolden", "embeddedbitmap", "decorative",
    "fontfeatures", "namelang", "prgname", "postscriptname", "fonthashint", "order", "matrix",
    "pixelsizefixupfactor", "scalingnotneeded",
];

/// The `<const>` names the parser knows, in the order of src/types/constant.rs.
pub const CONSTANTS: &[&str] = &[
    "thin", "extralight", "ultralight", "light", "demilight", "semilight", "book", "regular",
    "normal", "medium", "demibold", "semibold", "bold", "extrabold", "black", "heavy", "roman",
    "italic", "oblique", "ultracondensed", "extracondensed", "condensed", "semicondensed",
    "semiexpanded", "expanded", "extraexpanded", "ultraexpanded", "proportional", "dual", "mono",
    "charcell", "unknown", "rgb", "bgr", "vrgb", "vbgr", "none", "lcdnone", "lcddefault",
    "lcdlight", "lcdlegacy", "hintnone", "hintslight", "hintmedium", "hintfull",
];

/// Attribute values and text: the enumerations of src/types, then literals
/// at the edges of what the parser and fontconfig read differently (`010`
/// is octal to fontconfig's strtol, `yes` is a bool to fontconfig only, …).
const WORDS: &[&str] = &[
    "pattern", "font", "scan", "default", "any", "all", "eq", "not_eq", "less", "less_eq", "more",
    "more_eq", "contains", "not_contains", "assign", "assign_replace", "prepend", "prepend_first",
    "append", "append_last", "delete", "delete_all", "strong", "weak", "same", "cwd", "xdg",
    "relative", "true", "false", "yes", "no", "on", "off", "1", "0", "010", "08", "-1", "+5", "12",
    "65536", "4294967295", "4294967296", "1.5", ".5", "-0.25", "1e3", "1e400", "nan", "inf",
    "0x10", " 12", "sans-serif", "serif", "monospace", "DejaVu Sans", "Noto Sans CJK KR", "a b",
    "ko", "ja", "en-us", "zh-tw", "*.pcf.gz", "/usr/share/fonts", "~/.fonts", "fonts", "~", "",
];

pub fn pick<'a>(list: &[&'a str], i: u8) -> &'a str {
    list[usize::from(i) % list.len()]
}

/// A word from a list, or any string.
#[derive(Arbitrary, Debug, Clone)]
pub enum Text {
    Known(u8),
    Raw(String),
}

impl Text {
    pub fn resolve<'a>(&'a self, list: &[&'a str]) -> Cow<'a, str> {
        match self {
            Text::Known(i) => Cow::Borrowed(pick(list, *i)),
            Text::Raw(s) => Cow::Borrowed(s),
        }
    }

    /// Text and attribute values come from all of the vocabulary.
    pub fn value(&self) -> Cow<'_, str> {
        match self {
            Text::Known(i) => {
                let i = usize::from(*i);
                let all = WORDS.len() + PROPERTIES.len() + CONSTANTS.len();
                Cow::Borrowed(match i % all {
                    i if i < WORDS.len() => WORDS[i],
                    i if i < WORDS.len() + PROPERTIES.len() => PROPERTIES[i - WORDS.len()],
                    i => CONSTANTS[i - WORDS.len() - PROPERTIES.len()],
                })
            }
            Text::Raw(s) => Cow::Borrowed(s),
        }
    }
}

#[derive(Arbitrary, Debug)]
pub struct Element {
    pub name: u8,
    pub attributes: Vec<(u8, Text)>,
    pub children: Vec<Node>,
}

#[derive(Arbitrary, Debug)]
pub enum Node {
    Element(Element),
    Text(Text),
}

const MAX_DEPTH: usize = 12;

/// Escapes for text and attribute values, dropping what XML 1.0 cannot hold.
pub fn escape_into(out: &mut String, s: &str) {
    for c in s.chars() {
        match c {
            '<' => out.push_str("&lt;"),
            '>' => out.push_str("&gt;"),
            '&' => out.push_str("&amp;"),
            '"' => out.push_str("&quot;"),
            '\'' => out.push_str("&apos;"),
            '\t'
            | '\n'
            | '\r'
            | '\u{20}'..='\u{D7FF}'
            | '\u{E000}'..='\u{FFFD}'
            | '\u{10000}'.. => out.push(c),
            _ => {}
        }
    }
}

/// Writes `nodes`, leaving out elements named in `exclude` with everything
/// under them.
pub fn write_nodes(out: &mut String, nodes: &[Node], exclude: &[&str], depth: usize) {
    if depth > MAX_DEPTH {
        return;
    }
    for node in nodes {
        match node {
            Node::Text(t) => escape_into(out, &t.value()),
            Node::Element(e) => write_element(out, e, exclude, depth),
        }
    }
}

pub fn write_element(out: &mut String, element: &Element, exclude: &[&str], depth: usize) {
    let name = pick(ELEMENTS, element.name);
    if exclude.contains(&name) {
        return;
    }
    out.push('<');
    out.push_str(name);
    let mut seen = Vec::new();
    for (attribute, value) in &element.attributes {
        let attribute = pick(ATTRIBUTES, *attribute);
        // a repeated attribute is not well-formed
        if seen.contains(&attribute) {
            continue;
        }
        seen.push(attribute);
        out.push(' ');
        out.push_str(attribute);
        out.push_str("=\"");
        escape_into(out, &value.value());
        out.push('"');
    }
    out.push('>');
    write_nodes(out, &element.children, exclude, depth + 1);
    out.push_str("</");
    out.push_str(name);
    out.push('>');
}

pub fn document(nodes: &[Node], exclude: &[&str]) -> String {
    let mut out = String::from("<fontconfig>");
    write_nodes(&mut out, nodes, exclude, 0);
    out.push_str("</fontconfig>");
    out
}
