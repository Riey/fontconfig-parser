#![no_main]
use libfuzzer_sys::fuzz_target;

// Arbitrary text -> parse_config_parts returns Ok or Err and never panics.
// Most mutations die in roxmltree; the corpus (the configs under test-conf/)
// and fontconfig.dict are what carry inputs through to src/parser.rs.
fuzz_target!(|data: &[u8]| {
    if let Ok(s) = std::str::from_utf8(data) {
        let _ = fontconfig_parser::parse_config_parts(s);
    }
});
