#![no_main]
//! What the parser reads must mean to fontconfig what the document means.
//!
//! The parser does not evaluate rules, so the system libfontconfig judges
//! both sides: config A is the generated document as fontconfig loads it;
//! config B is what parse_config_parts returned, written back out as XML
//! (src/print.rs) and loaded the same way. A and B must substitute every
//! probe pattern alike, for <match target="pattern|font|scan">, and agree on
//! font dirs, cache dirs and the rescan interval.
//!
//! Compared only when both fontconfig and the parser accept the document:
//! the parser may be stricter than fontconfig, which reports most problems
//! and goes on. Documents hold no <include>, so nothing on disk is read.
use arbitrary::Arbitrary;
use fontconfig_parser::{ConfigPart, Expression, Value};
use fontconfig_parser_fuzz::{canon_list, fc, gen, init, known, print};
use libfuzzer_sys::fuzz_target;
use std::fmt::Debug;

#[derive(Arbitrary, Debug)]
struct Input {
    nodes: Vec<gen::Node>,
    /// object=value pairs of one more probe pattern
    probe: Vec<(u8, gen::Text)>,
}

const PROBES: &[&str] = &[
    ":",
    ":family=sans-serif",
    ":family=monospace:size=12:weight=80:lang=ko",
    ":family=DejaVu Sans:style=Bold:slant=100:antialias=true:pixelsize=16",
];

/// Escapes a value for FcNameParse.
fn name_value(out: &mut String, s: &str) {
    for c in s.chars() {
        if matches!(c, '\\' | ':' | ',' | '=' | '-') {
            out.push('\\');
        }
        out.push(c);
    }
}

fn probe_entry(out: &mut String, object: &str, value: &str) {
    out.push(':');
    name_value(out, object);
    out.push('=');
    name_value(out, value);
}

fn simple_value(e: &Expression) -> Option<String> {
    match e {
        Expression::Simple(Value::String(s)) => Some(s.clone()),
        Expression::Simple(Value::Int(i)) => Some(i.to_string()),
        Expression::Simple(Value::Double(d)) => Some(d.to_string()),
        Expression::Simple(Value::Bool(b)) => Some(b.to_string()),
        _ => None,
    }
}

/// A probe holding the values the rules test for, so their edits run.
fn derived_probe(parts: &[ConfigPart]) -> String {
    let mut out = String::new();
    for part in parts {
        match part {
            ConfigPart::Alias(a) => probe_entry(&mut out, "family", &a.alias),
            ConfigPart::Match(m) => {
                for t in &m.tests {
                    let (name, e) = print::property(&t.value);
                    if let Some(v) = simple_value(e) {
                        probe_entry(&mut out, name, &v);
                    }
                }
            }
            _ => {}
        }
    }
    out
}

fn differ(what: &str, a: &dyn Debug, b: &dyn Debug, xml: &str, reprint: &str) -> String {
    format!(
        "{what} differ\n--- document (A)\n{xml}\n--- reprint of what the parser read (B)\n{reprint}\n\
         --- A\n{a:#?}\n--- B\n{b:#?}\n--- fontconfig {}",
        fc::version()
    )
}

fuzz_target!(|input: Input| {
    init();
    if let Err((xml, report)) = check(&input) {
        let known = known::find([xml.as_str()]);
        if known::skipping() && known.is_some() {
            return;
        }
        panic!("{report}{}", known::note(known));
    }
});

/// `Err((document, report))` when A and B differ.
fn check(input: &Input) -> Result<(), (String, String)> {
    let xml = gen::document(&input.nodes, &["include"]);
    // every divergence of a document with a known difference in it is
    // skipped, so with skipping on, fontconfig need not see it at all (which
    // also keeps fontconfig 2.15 off its use after free on a <test> without
    // name, K33)
    if known::skipping() && known::find([xml.as_str()]).is_some() {
        let _ = fontconfig_parser::parse_config_parts(&xml);
        return Ok(());
    }
    let Some(a) = fc::Config::from_memory(&xml) else {
        return Ok(());
    };
    let Ok(parts) = fontconfig_parser::parse_config_parts(&xml) else {
        return Ok(());
    };
    let reprint = print::document(&parts);
    let Some(b) = fc::Config::from_memory(&reprint) else {
        let report = format!("fontconfig rejects the reprint\n--- document\n{xml}\n--- reprint\n{reprint}\n--- parts\n{parts:#?}");
        return Err((xml, report));
    };

    let (dirs_a, dirs_b) = (canon_list(a.font_dirs()), canon_list(b.font_dirs()));
    if dirs_a != dirs_b {
        let report = differ("font dirs", &dirs_a, &dirs_b, &xml, &reprint);
        return Err((xml, report));
    }
    let (cache_a, cache_b) = (canon_list(a.cache_dirs()), canon_list(b.cache_dirs()));
    if cache_a != cache_b {
        let report = differ("cache dirs", &cache_a, &cache_b, &xml, &reprint);
        return Err((xml, report));
    }
    if a.rescan_interval() != b.rescan_interval() {
        let report = differ(
            "rescan intervals",
            &a.rescan_interval(),
            &b.rescan_interval(),
            &xml,
            &reprint,
        );
        return Err((xml, report));
    }

    let mut extra = String::new();
    for (object, value) in &input.probe {
        probe_entry(
            &mut extra,
            gen::pick(gen::PROPERTIES, *object),
            &value.value(),
        );
    }
    let derived = derived_probe(&parts);
    let probes = PROBES
        .iter()
        .copied()
        .chain([extra.as_str(), derived.as_str()]);
    for probe in probes {
        let probe = if probe.is_empty() { ":" } else { probe };
        let Some(pattern) = fc::Pattern::parse(probe) else {
            continue;
        };
        for kind in [fc::Kind::Pattern, fc::Kind::Font, fc::Kind::Scan] {
            let (after_a, after_b) = (
                a.substitute(kind, &pattern).dump(),
                b.substitute(kind, &pattern).dump(),
            );
            if after_a != after_b {
                let what = format!("substitutions of {probe:?} ({kind:?})");
                let report = differ(&what, &after_a, &after_b, &xml, &reprint);
                return Err((xml, report));
            }
        }
    }
    Ok(())
}
