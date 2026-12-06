#![allow(clippy::useless_format)]

use crate::*;
use roxmltree::Node;
use std::borrow::Cow;
use std::convert::TryFrom;

pub fn parse_config<'a>(
    xml_doc: &'a roxmltree::Document,
) -> Result<impl Iterator<Item = Result<ConfigPart>> + 'a> {
    let fontconfig = xml_doc.root_element();

    if fontconfig.tag_name().name() != "fontconfig" {
        return Err(Error::NoFontconfig);
    }

    Ok(fontconfig
        .children()
        .filter_map(|c| parse_config_part(c).transpose()))
}

/// Reads an attribute that must hold a value fontconfig knows into
/// `$lvalue`, returning `Ok(None)` (the element is ignored, as fontconfig
/// does) for any other value.
macro_rules! known_attr {
    ($node:expr, $attr:expr, $lvalue:expr) => {
        match attr($node, $attr) {
            Some(Ok(value)) => $lvalue = value,
            Some(Err(_)) => return Ok(None),
            None => {}
        }
    };
}

fn parse_config_part(child: Node) -> Result<Option<ConfigPart>> {
    let part = match child.tag_name().name() {
        "description" => ConfigPart::Description(text(child).into()),
        "alias" => {
            let mut alias = Alias::default();
            let mut has_family = false;

            // fontconfig drops an alias with a binding it does not know
            known_attr!(child, "binding", alias.binding);

            for child in child.children() {
                let families = child
                    .children()
                    .filter(|family| family.tag_name().name() == "family")
                    .map(|family| String::from(text(family)));

                // Of several <prefer>, <accept> or <default>, fontconfig
                // uses the first of each that holds a family (FcParseAlias;
                // one without any leaves nothing behind).
                match child.tag_name().name() {
                    "family" => {
                        has_family = true;
                        alias.alias = text(child).into();
                    }
                    "prefer" if alias.prefer.is_empty() => {
                        alias.prefer.extend(families);
                    }
                    "accept" if alias.accept.is_empty() => {
                        alias.accept.extend(families);
                    }
                    "default" if alias.default.is_empty() => {
                        alias.default.extend(families);
                    }
                    _ => {}
                }
            }

            // fontconfig drops an alias without a family ("missing family in alias")
            if !has_family {
                return Ok(None);
            }

            ConfigPart::Alias(alias)
        }
        "dir" => {
            let path = text(child);

            // "empty font directory name ignored"
            if path.is_empty() {
                return Ok(None);
            }

            ConfigPart::Dir(Dir {
                prefix: prefix(child),
                salt: child.attribute("salt").unwrap_or_default().into(),
                path: path.into(),
            })
        }
        "reset-dirs" => ConfigPart::ResetDirs,
        "remap-dir" => {
            let path = text(child);

            // fontconfig ignores a remap without a directory or without as-path
            let as_path = match child.attribute("as-path") {
                Some(as_path) if !path.is_empty() => as_path,
                _ => return Ok(None),
            };

            ConfigPart::RemapDir(RemapDir {
                prefix: prefix(child),
                as_path: as_path.into(),
                salt: child.attribute("salt").unwrap_or_default().into(),
                path: path.into(),
            })
        }
        "cachedir" => {
            let path = text(child);

            // "empty cache directory name ignored"
            if path.is_empty() {
                return Ok(None);
            }

            ConfigPart::CacheDir(CacheDir {
                prefix: prefix(child),
                path: path.into(),
            })
        }
        "include" => {
            let path = text(child);

            if path.is_empty() {
                return Err(Error::InvalidFormat(format!("Empty include")));
            }

            ConfigPart::Include(Include {
                prefix: prefix(child),
                // fontconfig reads "don't care" as true here
                ignore_missing: child
                    .attribute("ignore_missing")
                    .map_or(false, |b| matches!(lex_bool(b), Lex::True | Lex::DontCare)),
                path: path.into(),
            })
        }
        "config" => {
            let mut config = Config::default();

            for child in child.children() {
                match child.tag_name().name() {
                    "rescan" => {
                        config.rescans.extend(parse_rescan(child)?);
                    }
                    "blank" => {
                        if let Some(child) = child.first_element_child() {
                            config.blanks.push(parse_int_or_range(child)?);
                        }
                    }
                    _ => {}
                }
            }

            ConfigPart::Config(config)
        }
        // fontconfig takes a <rescan> outside <config> as well
        "rescan" => ConfigPart::Config(Config {
            rescans: parse_rescan(child)?,
            ..Config::default()
        }),
        "selectfont" => {
            let mut s = SelectFont::default();

            for child in child.children() {
                let matches = child.children().filter_map(|c| match c.tag_name().name() {
                    "pattern" => {
                        let patelts = c.children().filter_map(|patelt| {
                            if patelt.tag_name().name() == "patelt" {
                                // fontconfig ignores a <patelt> without name
                                let kind: PropertyKind = patelt.attribute("name")?.parse().ok()?;
                                parse_expr(patelt.first_element_child()?)
                                    .ok()
                                    .map(|expr| kind.make_property(expr))
                            } else {
                                None
                            }
                        });
                        Some(FontMatch::Pattern(patelts.collect()))
                    }
                    "glob" => Some(FontMatch::Glob(text(c).into())),
                    _ => None,
                });

                match child.tag_name().name() {
                    "acceptfont" => {
                        s.accepts.extend(matches);
                    }
                    "rejectfont" => {
                        s.rejects.extend(matches);
                    }
                    _ => {}
                }
            }

            ConfigPart::SelectFont(s)
        }
        "match" => {
            let mut m = Match::default();

            // fontconfig ignores a <match> with a target it does not know
            m.target = match attr(child, "target") {
                Some(Ok(target)) => target,
                Some(Err(_)) => return Ok(None),
                None => MatchTarget::default(),
            };

            for child in child.children() {
                match child.tag_name().name() {
                    "test" => {
                        if let Some(t) = parse_test(child)? {
                            m.tests.push(t);
                        }
                    }
                    "edit" => {
                        if let Some(e) = parse_edit(child)? {
                            m.edits.push(e);
                        }
                    }
                    _ => {}
                }
            }

            ConfigPart::Match(m)
        }
        _ => {
            return Ok(None);
        }
    };

    Ok(Some(part))
}

/// A `<test>`, or `None` where fontconfig ignores it (FcParseTest): without
/// name or value, or with an attribute value it does not know.
fn parse_test(node: Node) -> Result<Option<Test>> {
    let mut t = Test::default();

    let kind: PropertyKind = match node.attribute("name") {
        Some(name) => name.parse()?,
        None => return Ok(None),
    };

    known_attr!(node, "target", t.target);
    match node.attribute("qual") {
        // fontconfig knows these but the parser has nowhere to put them;
        // dropping the test would apply the edits more widely than meant
        Some(qual @ ("first" | "not_first")) => {
            return Err(Error::InvalidFormat(format!(
                "Unsupported test qual {:?}",
                qual
            )));
        }
        _ => known_attr!(node, "qual", t.qual),
    }
    known_attr!(node, "compare", t.compare);

    let value = match node.first_element_child() {
        Some(value) => value,
        // "missing test expression"
        None => return Ok(None),
    };
    t.value = kind.make_property(parse_expr(value)?);

    Ok(Some(t))
}

/// An `<edit>`, or `None` where fontconfig ignores it (FcParseEdit): without
/// name, or with a mode or binding it does not know.
fn parse_edit(node: Node) -> Result<Option<Edit>> {
    let mut e = Edit::default();

    let kind: PropertyKind = match node.attribute("name") {
        Some(name) => name.parse()?,
        None => return Ok(None),
    };

    known_attr!(node, "mode", e.mode);
    known_attr!(node, "binding", e.binding);

    e.value = kind.make_property(parse_expr(
        node.first_element_child()
            .ok_or_else(|| Error::InvalidFormat(format!("Empty edit value")))?,
    )?);

    Ok(Some(e))
}

/// The intervals of a `<rescan>`: fontconfig reads each `<int>` in it and
/// keeps the last.
fn parse_rescan(node: Node) -> Result<Vec<Int>> {
    node.children()
        .filter(|c| c.tag_name().name() == "int")
        .map(|c| parse_int(&text(c)))
        .collect()
}

/// What fontconfig reads as an element's text: all of its character data,
/// joined, whatever comments, CDATA sections or child elements split it
/// into.
fn text<'a>(node: Node<'a, '_>) -> Cow<'a, str> {
    let mut texts = node
        .children()
        .filter(|c| c.is_text())
        .filter_map(|c| c.text());

    match (texts.next(), texts.next()) {
        (None, _) => Cow::Borrowed(""),
        (Some(t), None) => Cow::Borrowed(t),
        (Some(first), Some(second)) => {
            let mut joined = String::from(first);
            joined.push_str(second);
            joined.extend(texts);
            Cow::Owned(joined)
        }
    }
}

/// An attribute that must hold one of the values fontconfig knows.
fn attr<T: core::str::FromStr<Err = Error>>(node: Node, name: &str) -> Option<Result<T>> {
    node.attribute(name).map(str::parse)
}

/// The prefix= of a directory element. fontconfig takes a prefix it does not
/// know as no prefix at all.
fn prefix(node: Node) -> DirPrefix {
    attr(node, "prefix")
        .and_then(Result::ok)
        .unwrap_or_default()
}

/// An `<int>` the way fontconfig reads it (FcParseInt): `strtol(s, 0)`,
/// which takes leading white space, a sign, `0x` for hex and a leading `0`
/// for octal (`010` is 8) and reads "" as 0, cut to a C `int`. A negative
/// value does not fit [`Int`].
fn parse_int(s: &str) -> Result<Int> {
    let invalid = || Error::InvalidFormat(format!("Invalid int {:?}", s));

    if s.is_empty() {
        return Ok(0);
    }

    let t = s.trim_start_matches(|c| matches!(c, ' ' | '\t' | '\n' | '\x0b' | '\x0c' | '\r'));
    let (negative, t) = match t.as_bytes().first() {
        Some(b'-') => (true, &t[1..]),
        Some(b'+') => (false, &t[1..]),
        _ => (false, t),
    };
    let (radix, digits) = match t.strip_prefix("0x").or_else(|| t.strip_prefix("0X")) {
        Some(hex) => (16, hex),
        None if t.len() > 1 && t.starts_with('0') => (8, &t[1..]),
        None => (10, t),
    };

    if digits.is_empty() || !digits.chars().all(|c| c.is_digit(radix)) {
        return Err(invalid());
    }

    // strtol saturates at the bounds of a long, and the cast to int keeps
    // the low 32 bits
    let magnitude = digits.chars().fold(0u64, |n, c| {
        n.saturating_mul(u64::from(radix))
            .saturating_add(u64::from(c.to_digit(radix).unwrap()))
    });
    let signed = if negative {
        -i128::from(magnitude)
    } else {
        i128::from(magnitude)
    };
    let long = signed.max(i128::from(i64::MIN)).min(i128::from(i64::MAX)) as i64;

    Int::try_from(long as i32).map_err(|_| invalid())
}

/// fontconfig reads an empty `<double>` as 0 (strtod of "").
fn parse_double(s: &str) -> Result<Double> {
    if s.is_empty() {
        Ok(0.0)
    } else {
        Ok(s.parse()?)
    }
}

enum Lex {
    True,
    False,
    DontCare,
    Unknown,
}

/// How fontconfig reads a boolean (FcNameBool): by its first letter, or its
/// first two for on, off and or.
fn lex_bool(s: &str) -> Lex {
    let mut chars = s.chars().map(|c| c.to_ascii_lowercase());
    match (chars.next(), chars.next()) {
        (Some('t' | 'y' | '1'), _) | (Some('o'), Some('n')) => Lex::True,
        (Some('f' | 'n' | '0'), _) | (Some('o'), Some('f')) => Lex::False,
        (Some('d' | 'x' | '2'), _) | (Some('o'), Some('r')) => Lex::DontCare,
        _ => Lex::Unknown,
    }
}

fn parse_int_or_range(node: Node) -> Result<IntOrRange> {
    match node.tag_name().name() {
        "int" => Ok(IntOrRange::Int(parse_int(&text(node))?)),
        "range" => {
            let mut ints = node
                .children()
                .filter(Node::is_element)
                .map(|n| parse_int(&text(n)));
            Ok(IntOrRange::Range(
                try_next!(ints, "Expect int")?,
                try_next!(ints, "Expect int")?,
            ))
        }
        _ => Err(Error::InvalidFormat(format!("Expect IntOrRange"))),
    }
}

fn parse_expr(node: Node) -> Result<Expression> {
    let mut exprs = get_exprs(&node);

    macro_rules! next {
        ($iter:expr) => {
            try_next!($iter, "Expect expression")
        };
    }

    match node.tag_name().name() {
        "string" => Ok(Value::String(text(node).into()).into()),
        "langset" => {
            let langset = text(node);
            // fontconfig makes no value of a <langset> without languages
            if langset.is_empty() {
                return Err(Error::InvalidFormat(format!("Empty langset")));
            }
            Ok(Value::LangSet(langset.into()).into())
        }
        "double" => Ok(Value::Double(parse_double(&text(node))?).into()),
        "int" => Ok(Value::Int(parse_int(&text(node))?).into()),
        "bool" => match lex_bool(&text(node)) {
            Lex::True => Ok(Value::Bool(true).into()),
            // fontconfig warns about what it does not know and reads it as false
            Lex::False | Lex::Unknown => Ok(Value::Bool(false).into()),
            Lex::DontCare => Err(Error::InvalidFormat(format!(
                "Unsupported bool {:?}",
                text(node)
            ))),
        },
        "const" => Ok(Value::Constant(text(node).parse()?).into()),
        "matrix" => Ok(Expression::Matrix(Box::new([
            next!(exprs)?,
            next!(exprs)?,
            next!(exprs)?,
            next!(exprs)?,
        ]))),
        "charset" => {
            let charset = node
                .children()
                .filter_map(|c| parse_int_or_range(c).ok())
                .collect();

            Ok(Value::CharSet(charset).into())
        }
        "range" => {
            let mut ints = node
                .children()
                .filter(Node::is_element)
                .map(|n| parse_int(&text(n)));
            Ok(Value::Range(next!(ints)?, next!(ints)?).into())
        }
        "name" => {
            let mut target = PropertyTarget::default();
            parse_attrs!(node, {
                "target" => target,
            });
            let kind = text(node).parse()?;

            Ok(Value::Property(target, kind).into())
        }
        // UnaryOp reads cecil as well as ceil, fontconfig only knows ceil
        "cecil" => Err(Error::InvalidFormat(format!(
            "Unknown expression: {:?}",
            node.tag_name(),
        ))),
        name => {
            if let Ok(list_op) = name.parse() {
                Ok(Expression::List(
                    list_op,
                    exprs.collect::<Result<Vec<_>>>()?,
                ))
            } else if let Ok(unary_op) = name.parse() {
                Ok(Expression::Unary(unary_op, Box::new(next!(exprs)?)))
            } else if let Ok(binary_op) = name.parse() {
                Ok(Expression::Binary(
                    binary_op,
                    Box::new([next!(exprs)?, next!(exprs)?]),
                ))
            } else if let Ok(ternary_op) = name.parse() {
                Ok(Expression::Ternary(
                    ternary_op,
                    Box::new([next!(exprs)?, next!(exprs)?, next!(exprs)?]),
                ))
            } else {
                Err(Error::InvalidFormat(format!(
                    "Unknown expression: {:?}",
                    node.tag_name(),
                )))
            }
        }
    }
}

fn get_exprs<'a>(node: &'a Node) -> impl Iterator<Item = Result<Expression>> + 'a {
    node.children().filter_map(|n| {
        if n.is_element() {
            Some(parse_expr(n))
        } else {
            None
        }
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    macro_rules! make_parse_failed_test {
        ($name:ident, $test_fn:ident, $text:expr,) => {
            #[test]
            #[should_panic]
            fn $name() {
                let doc = roxmltree::Document::parse($text).expect("Parsing xml");
                let node = doc.root_element();
                $test_fn(node).expect("Run parse");
            }
        };
    }

    macro_rules! make_parse_test {
        ($name:ident, $test_fn:ident, $text:expr, $value:expr,) => {
            #[test]
            fn $name() {
                let doc = roxmltree::Document::parse($text).expect("Parsing xml");
                let node = doc.root_element();
                let ret = $test_fn(node).expect("Run parse");
                let expected = $value;
                k9::assert_equal!(expected, ret);
            }
        };
    }

    make_parse_test!(
        test_parse_charset,
        parse_expr,
        "<charset><range><int>0</int><int>123</int></range></charset>",
        Expression::from(vec![IntOrRange::Range(0, 123)]),
    );

    make_parse_test!(
        test_parse_int,
        parse_expr,
        "<int>123</int>",
        Expression::from(123),
    );

    make_parse_failed_test!(test_parse_invalid_int, parse_expr, "<int>123f</int>",);

    make_parse_test!(
        test_parse_range,
        parse_expr,
        "<range><int>0</int><int>10</int></range>",
        Expression::from(Value::Range(0, 10)),
    );

    make_parse_failed_test!(
        test_parse_invalid_range,
        parse_expr,
        "<range>0<int>10</int></range>",
    );

    make_parse_test!(
        test_langset,
        parse_expr,
        "<langset>ko-KR</langset>",
        Expression::from(Value::LangSet("ko-KR".into())),
    );
}
