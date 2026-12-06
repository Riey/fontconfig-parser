//! Writes what the parser read back out as a fontconfig document. Every
//! attribute is written out, so the reprint never leans on a default; where
//! the parser's model has a name fontconfig does not use, the reprint uses
//! fontconfig's (`Cecil` is written `ceil`).

use crate::gen::{escape_into, CONSTANTS, PROPERTIES};
use fontconfig_parser::*;
use std::fmt::Write as _;

pub fn document(parts: &[ConfigPart]) -> String {
    let mut out = String::from("<fontconfig>");
    for p in parts {
        part(&mut out, p);
    }
    out.push_str("</fontconfig>");
    out
}

fn text(out: &mut String, tag: &str, s: &str) {
    let _ = write!(out, "<{tag}>");
    escape_into(out, s);
    let _ = write!(out, "</{tag}>");
}

fn attribute(out: &mut String, name: &str, value: &str) {
    let _ = write!(out, " {name}=\"");
    escape_into(out, value);
    out.push('"');
}

fn prefix(out: &mut String, prefix: DirPrefix) {
    match prefix {
        // the parser reads a missing prefix and prefix="default" the same way
        DirPrefix::Default => {}
        DirPrefix::Cwd => attribute(out, "prefix", "cwd"),
        DirPrefix::Xdg => attribute(out, "prefix", "xdg"),
        DirPrefix::Relative => attribute(out, "prefix", "relative"),
    }
}

fn binding(binding: EditBinding) -> &'static str {
    match binding {
        EditBinding::Strong => "strong",
        EditBinding::Weak => "weak",
        EditBinding::Same => "same",
    }
}

fn part(out: &mut String, part: &ConfigPart) {
    match part {
        ConfigPart::Description(s) => text(out, "description", s),
        ConfigPart::SelectFont(s) => {
            out.push_str("<selectfont>");
            for (tag, matches) in [("rejectfont", &s.rejects), ("acceptfont", &s.accepts)] {
                if matches.is_empty() {
                    continue;
                }
                let _ = write!(out, "<{tag}>");
                for m in matches {
                    match m {
                        FontMatch::Glob(g) => text(out, "glob", g),
                        FontMatch::Pattern(props) => {
                            out.push_str("<pattern>");
                            for p in props {
                                let (name, e) = property(p);
                                out.push_str("<patelt");
                                attribute(out, "name", name);
                                out.push('>');
                                expr(out, e);
                                out.push_str("</patelt>");
                            }
                            out.push_str("</pattern>");
                        }
                    }
                }
                let _ = write!(out, "</{tag}>");
            }
            out.push_str("</selectfont>");
        }
        ConfigPart::Dir(d) => {
            out.push_str("<dir");
            prefix(out, d.prefix);
            if !d.salt.is_empty() {
                attribute(out, "salt", &d.salt);
            }
            out.push('>');
            escape_into(out, &d.path);
            out.push_str("</dir>");
        }
        ConfigPart::CacheDir(d) => {
            out.push_str("<cachedir");
            prefix(out, d.prefix);
            out.push('>');
            escape_into(out, &d.path);
            out.push_str("</cachedir>");
        }
        ConfigPart::Include(i) => {
            out.push_str("<include");
            prefix(out, i.prefix);
            if i.ignore_missing {
                attribute(out, "ignore_missing", "yes");
            }
            out.push('>');
            escape_into(out, &i.path);
            out.push_str("</include>");
        }
        ConfigPart::Match(m) => {
            out.push_str("<match");
            attribute(
                out,
                "target",
                match m.target {
                    MatchTarget::Pattern => "pattern",
                    MatchTarget::Font => "font",
                    MatchTarget::Scan => "scan",
                },
            );
            out.push('>');
            for t in &m.tests {
                let (name, e) = property(&t.value);
                out.push_str("<test");
                attribute(out, "name", name);
                attribute(
                    out,
                    "qual",
                    match t.qual {
                        TestQual::Any => "any",
                        TestQual::All => "all",
                    },
                );
                attribute(
                    out,
                    "target",
                    match t.target {
                        TestTarget::Default => "default",
                        TestTarget::Pattern => "pattern",
                        TestTarget::Font => "font",
                        TestTarget::Scan => "scan",
                    },
                );
                attribute(out, "compare", compare(t.compare));
                out.push('>');
                expr(out, e);
                out.push_str("</test>");
            }
            for edit in &m.edits {
                let (name, e) = property(&edit.value);
                out.push_str("<edit");
                attribute(out, "name", name);
                attribute(
                    out,
                    "mode",
                    match edit.mode {
                        EditMode::Assign => "assign",
                        EditMode::AssignReplace => "assign_replace",
                        EditMode::Prepend => "prepend",
                        EditMode::PrependFirst => "prepend_first",
                        EditMode::Append => "append",
                        EditMode::AppendLast => "append_last",
                        EditMode::Delete => "delete",
                        EditMode::DeleteAll => "delete_all",
                    },
                );
                attribute(out, "binding", binding(edit.binding));
                out.push('>');
                expr(out, e);
                out.push_str("</edit>");
            }
            out.push_str("</match>");
        }
        ConfigPart::Config(c) => {
            out.push_str("<config>");
            for r in &c.rescans {
                let _ = write!(out, "<rescan><int>{r}</int></rescan>");
            }
            for b in &c.blanks {
                out.push_str("<blank>");
                int_or_range(out, b);
                out.push_str("</blank>");
            }
            out.push_str("</config>");
        }
        ConfigPart::Alias(a) => {
            out.push_str("<alias");
            attribute(out, "binding", binding(a.binding));
            out.push('>');
            text(out, "family", &a.alias);
            for (tag, families) in [
                ("prefer", &a.prefer),
                ("accept", &a.accept),
                ("default", &a.default),
            ] {
                if families.is_empty() {
                    continue;
                }
                let _ = write!(out, "<{tag}>");
                for f in families {
                    text(out, "family", f);
                }
                let _ = write!(out, "</{tag}>");
            }
            out.push_str("</alias>");
        }
        ConfigPart::RemapDir(r) => {
            out.push_str("<remap-dir");
            prefix(out, r.prefix);
            attribute(out, "as-path", &r.as_path);
            if !r.salt.is_empty() {
                attribute(out, "salt", &r.salt);
            }
            out.push('>');
            escape_into(out, &r.path);
            out.push_str("</remap-dir>");
        }
        ConfigPart::ResetDirs => out.push_str("<reset-dirs/>"),
    }
}

fn compare(c: TestCompare) -> &'static str {
    match c {
        TestCompare::Eq => "eq",
        TestCompare::NotEq => "not_eq",
        TestCompare::Less => "less",
        TestCompare::LessEq => "less_eq",
        TestCompare::More => "more",
        TestCompare::MoreEq => "more_eq",
        TestCompare::Contains => "contains",
        TestCompare::NotContains => "not_contains",
    }
}

fn int_or_range(out: &mut String, v: &IntOrRange) {
    match v {
        IntOrRange::Int(i) => {
            let _ = write!(out, "<int>{i}</int>");
        }
        IntOrRange::Range(a, b) => {
            let _ = write!(out, "<range><int>{a}</int><int>{b}</int></range>");
        }
    }
}

/// The `name=` of a property and its expression.
pub fn property(p: &Property) -> (&str, &Expression) {
    use Property::*;
    let e = match p {
        Family(e)
        | FamilyLang(e)
        | Style(e)
        | StyleLang(e)
        | FullName(e)
        | FullNameLang(e)
        | Slant(e)
        | Weight(e)
        | Size(e)
        | Width(e)
        | Aspect(e)
        | PixelSize(e)
        | Spacing(e)
        | Foundry(e)
        | Antialias(e)
        | Hinting(e)
        | HintStyle(e)
        | VerticalLayout(e)
        | AutoHint(e)
        | GlobalAdvance(e)
        | File(e)
        | Index(e)
        | Rasterizer(e)
        | Outline(e)
        | Scalable(e)
        | Color(e)
        | Scale(e)
        | Dpi(e)
        | Rgba(e)
        | Lcdfilter(e)
        | Minspace(e)
        | Charset(e)
        | Lang(e)
        | Fontversion(e)
        | Capability(e)
        | Fontformat(e)
        | Embolden(e)
        | Embeddedbitmap(e)
        | Decorative(e)
        | Fontfeatures(e)
        | Namelang(e)
        | Prgname(e)
        | Postscriptname(e)
        | Fonthashint(e)
        | Order(e)
        | Matrix(e)
        | PixelSizeFixupFactor(e)
        | ScalingNotNeeded(e)
        | Dynamic(_, e) => e,
    };
    let name = match p {
        Dynamic(name, _) => name.as_str(),
        p => kind_name(&p.kind()),
    };
    (name, e)
}

pub fn kind_name(kind: &PropertyKind) -> &'static str {
    PROPERTIES
        .iter()
        .find(|name| name.parse::<PropertyKind>().ok().as_ref() == Some(kind))
        .unwrap_or_else(|| panic!("harness: no name for {kind:?}; add it to gen::PROPERTIES"))
}

fn constant_name(c: Constant) -> &'static str {
    CONSTANTS
        .iter()
        .find(|name| name.parse::<Constant>().ok() == Some(c))
        .unwrap_or_else(|| panic!("harness: no name for {c:?}; add it to gen::CONSTANTS"))
}

pub fn value(out: &mut String, v: &Value) {
    match v {
        Value::Int(i) => {
            let _ = write!(out, "<int>{i}</int>");
        }
        // Display writes the shortest text that reads back to the same f64
        // (and NaN, inf, -inf, which strtod reads).
        Value::Double(d) => {
            let _ = write!(out, "<double>{d}</double>");
        }
        Value::String(s) => text(out, "string", s),
        Value::Constant(c) => text(out, "const", constant_name(*c)),
        Value::Bool(b) => {
            let _ = write!(out, "<bool>{b}</bool>");
        }
        Value::Range(a, b) => {
            let _ = write!(out, "<range><int>{a}</int><int>{b}</int></range>");
        }
        // fonts.dtd: a langset holds strings
        Value::LangSet(s) => {
            out.push_str("<langset>");
            text(out, "string", s);
            out.push_str("</langset>");
        }
        Value::CharSet(set) => {
            out.push_str("<charset>");
            for v in set {
                int_or_range(out, v);
            }
            out.push_str("</charset>");
        }
        Value::Property(target, kind) => {
            out.push_str("<name");
            attribute(
                out,
                "target",
                match target {
                    PropertyTarget::Default => "default",
                    PropertyTarget::Font => "font",
                    PropertyTarget::Pattern => "pattern",
                },
            );
            out.push('>');
            let name = match kind {
                PropertyKind::Dynamic(name) => name.as_str(),
                kind => kind_name(kind),
            };
            escape_into(out, name);
            out.push_str("</name>");
        }
    }
}

pub fn expr(out: &mut String, e: &Expression) {
    let (tag, operands): (&str, &[Expression]) = match e {
        Expression::Simple(v) => return value(out, v),
        Expression::Unary(op, e) => (
            match op {
                UnaryOp::Not => "not",
                UnaryOp::Cecil => "ceil",
                UnaryOp::Floor => "floor",
                UnaryOp::Round => "round",
                UnaryOp::Trunc => "trunc",
            },
            std::slice::from_ref(&**e),
        ),
        Expression::Binary(op, operands) => (compare_op(*op), &operands[..]),
        Expression::Ternary(TernaryOp::If, operands) => ("if", &operands[..]),
        Expression::List(op, operands) => (
            match op {
                ListOp::Times => "times",
                ListOp::Divide => "divide",
                ListOp::Or => "or",
                ListOp::And => "and",
                ListOp::Plus => "plus",
                ListOp::Minus => "minus",
            },
            &operands[..],
        ),
        Expression::Matrix(operands) => ("matrix", &operands[..]),
    };
    let _ = write!(out, "<{tag}>");
    for e in operands {
        expr(out, e);
    }
    let _ = write!(out, "</{tag}>");
}

fn compare_op(op: BinaryOp) -> &'static str {
    match op {
        BinaryOp::Eq => "eq",
        BinaryOp::NotEq => "not_eq",
        BinaryOp::Less => "less",
        BinaryOp::LessEq => "less_eq",
        BinaryOp::More => "more",
        BinaryOp::MoreEq => "more_eq",
        BinaryOp::Contains => "contains",
        BinaryOp::NotContains => "not_contains",
    }
}
