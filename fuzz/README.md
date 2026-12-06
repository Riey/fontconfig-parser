# fontconfig-parser-fuzz

cargo-fuzz targets for the parser, two of them differential: the system
libfontconfig is the reference, and whatever it makes of a document, the
parser must make the same of it. Nightly-only, so the crate is its own
workspace (`[workspace]` in `Cargo.toml`) and its lockfile is not tracked,
like the library's.

## Targets

| target | what it checks |
|---|---|
| `parse_str` | `parse_config_parts` never panics on arbitrary text |
| `diff_rules` | what `parse_config_parts` read means to fontconfig what the document means: both substitute every probe pattern alike and agree on font dirs, cache dirs and the rescan interval |
| `diff_dirs` | `FontConfig::merge_config` finds what fontconfig finds in the same tree of files: the same font dirs, cache dirs, loaded files and rescan interval, with every `<include>` followed and every prefix resolved under the same `HOME` and `XDG_*_HOME` |

### How the differential targets judge

The parser does not evaluate rules, so libfontconfig judges both sides.
`diff_rules` generates documents out of fonts.dtd's vocabulary
(`src/gen.rs`: elements, attributes, property and constant names, and
literals at the edges such as `010`, `1e400`, `yes`), always well-formed
so that inputs get past the XML reader. Config A is the document as
fontconfig loads it. Config B is what the parser returned, written back out
as XML with every attribute explicit (`src/print.rs`) and loaded the same
way. Both run `FcConfigSubstituteWithPat` for `<match target="pattern">`,
`"font"` and `"scan"` on a few fixed patterns, on one the input picks, and
on one built from the values the document's rules test for, so their edits
fire. The patterns are compared as `FcNameUnparse` text plus each value's
binding.

`diff_dirs` writes a tree of config files into a scratch directory and
loads its main file with `FcConfigParseAndLoad` and with
`FontConfig::merge_config`. Include paths come from a fixed list
(`fuzz_targets/diff_dirs.rs`), so nothing outside the scratch directory is
read. `HOME` and `FONTCONFIG_PATH` point into it, and the XDG variables
vary per input (`src/lib.rs`, `init`).

Inputs are compared only when both sides accept them. The parser may be
stricter than fontconfig, which reports most problems and goes on. What
differs only in spelling is normalized on both sides: paths go through
`canon` (absolute, `.`, `..` and `//` resolved, as fontconfig stores
them); duplicates are dropped the way fontconfig drops them (a font dir
added again moves to the end of the list, a cache dir added again stays
where it was first); and `<remap-dir>` paths count as font dirs, as they do
in fontconfig. The parser keeps them in a list of their own, so with any
remap the dirs compare as sets.

### Known differences

`src/known.rs` lists the differences already found and understood (K1 and
up), each with the construct that triggers it. With `FUZZ_FC_SKIP_KNOWN`
set, an input that holds one of them is skipped (before fontconfig sees
it, where the entry can be told from the files alone), so a run gets past
them to the differences nobody has seen yet. Entries for parser bugs come
off the list when the bug is fixed, and the target checks that construct
again; numbers are never reused. What stays is of four kinds:

- the parser cannot hold what fontconfig reads yet: several values in a
  `<test>` or `<edit>` (K7), `<langset>` from `<string>`s (K6), `<alias
  binding>` (K13), and documents it rejects where fontconfig only warns
  (K26);
- the parser reads it another way on purpose: it honors `prefix=` on
  `<cachedir>` and `<include>` as it does on `<dir>`, where fontconfig
  ignores all but `xdg` (K9, K16, K28); it reads a file once however it
  is named (K20); it follows the XDG spec on empty and relative
  `XDG_*_HOME` (K19, K29); and it reads on past an error in an included
  file (K30);
- fontconfig quirks: `<dir>/</dir>` read as the working directory (K18),
  a trailing `..` dropped by 2.15 (K25), and what fontconfig's value stack
  does with elements nested where fonts.dtd has none (K3, K21, K23, K32);
- fontconfig crashes, kept away from it: on any `<if>` with an even number
  of operands (K34), and in 2.15 on a `<test>` without name (K33).

Most entries are decided from the document alone; the few that need the
environment, the whole tree or the result (K19, K20, K26, K28 to K30) are
decided in `diff_dirs`, and an entry that only some fontconfig versions
show checks `fc::version()` (K25, K33).

The reference is whatever libfontconfig the machine has. The list was
built against 2.18.4 and checked against 2.15, which CI installs from
Ubuntu 24.04 and logs (`fc-cache --version`). A difference that shows
under one version only is still a difference to look at.

## Running

```sh
rustup toolchain install nightly
cargo install cargo-fuzz
# libfontconfig with its pkg-config file: every target links it
#   Debian/Ubuntu: apt install libfontconfig-dev   Arch: pacman -S fontconfig
cd fuzz
./prepare-corpus.sh parse_str
cargo +nightly fuzz run parse_str -- -dict=fontconfig.dict -max_total_time=600
export ASAN_OPTIONS=detect_leaks=0 FUZZ_FC_SKIP_KNOWN=1
cargo +nightly fuzz run diff_rules -- -detect_leaks=0 -max_total_time=600
cargo +nightly fuzz run diff_dirs -- -detect_leaks=0 -max_total_time=600
```

- Leak checks off for the differential targets, both libFuzzer's
  (`-detect_leaks=0`) and LeakSanitizer's at exit
  (`ASAN_OPTIONS=detect_leaks=0`): libfontconfig itself leaks on some
  malformed documents (`FcParseFamily`), and either check would report
  that as a crash. With `-fork=N` the one at exit records a crash that does
  not replay.
- `fontconfig.dict` is the fonts.dtd vocabulary as XML fragments, for
  `parse_str`. The differential targets build documents out of the same
  vocabulary themselves and do not need it.
- `FUZZ_FC_VERBOSE=1` lets fontconfig's own warnings through to stderr,
  and prints each document before fontconfig loads it. By default the
  warnings are silenced, since nearly every generated document makes
  fontconfig complain. AddressSanitizer still reports to the real stderr;
  a crash that leaves no message at all happened inside a fontconfig call,
  so replay it with `FUZZ_FC_VERBOSE=1` to see the document.
- A failure prints the document (or the tree of files and the
  environment), the reprint the parser's result was written back as, both
  results, and the libfontconfig version. Replaying an artifact is quicker
  with `ASAN_OPTIONS=symbolize=0:detect_leaks=0`.

Starting inputs are assembled into `corpus/<target>/` by
`prepare-corpus.sh`, which CI runs too. It never points cargo-fuzz at
tracked files: cargo-fuzz writes what it discovers into the corpus
directory, which would bury the inputs in thousands of generated files.
`parse_str` starts from the configs under `test-conf/`. The differential
targets take structured input (`arbitrary`) and start empty.

CI (`.github/workflows/fuzz.yml`) runs every target daily at 04:00 KST
(19:00 UTC) on the self-hosted `docker-ci` runner, 900 s per target, with
the known differences skipped. It installs libfontconfig, nightly and
cargo-fuzz on each run, keeps `fuzz/corpus` across runs through
actions/cache, and uploads the crashing inputs and the logs when a run
fails. `workflow_dispatch` takes a target list, a per-target time budget in
seconds, and whether to skip the known differences.

## Triage — a crash artifact appeared

1. Reproduce: `cargo +nightly fuzz run <target> artifacts/<target>/crash-<hash>`
   (with `FUZZ_FC_SKIP_KNOWN=1` if the run had it).
2. Minimize: `cargo +nightly fuzz tmin <target> artifacts/<target>/crash-<hash>`.
3. For a divergence, decide by hand which side is right, against
   fontconfig's documentation (fonts-conf(5)) and its source (`fcxml.c`).
   - The parser is wrong: file an issue with the minimized document, commit
     it as a plain failing `#[test]` on a branch off master, and fix it in
     the same PR, so its CI run shows the red-to-green flip.
   - The harness is wrong (a reprint that does not say what the parser
     read, a normalization that misses a spelling): fix `src/print.rs` or
     `canon`.
   - Not fixed yet, or fontconfig's quirk: add an entry to `src/known.rs`
     naming the construct, so CI moves on to other differences.
