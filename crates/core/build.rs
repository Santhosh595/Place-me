//! Generates `lib/location-markers.ts` from this crate's marker lists.
//!
//! WHY THIS EXISTS. `core::location` is the one definition of the location
//! buckets, and the server counts with a SQL predicate generated from its
//! constants. The browser needs the same two lists to filter the tab it is
//! showing, because refetching 200 rows to switch tabs would be absurd.
//!
//! That makes two copies — and two copies of a rule is precisely the failure
//! this repository keeps paying for. check:forms measured one palette under
//! nine names; check:buttons reported "0 filled buttons" while one was
//! rendering. A tab whose count disagrees with the rows under it would be the
//! same defect wearing different clothes.
//!
//! So this writes the TypeScript from the Rust on every build. There is no
//! hand-maintained list to fall out of step, and the failure mode of a stale
//! check-in is a diff on a generated file rather than a wrong tab bar.
//!
//! It writes only when the content actually changes, so it does not dirty the
//! tree on every `cargo build`.

use std::path::{Path, PathBuf};

fn main() {
    println!("cargo:rerun-if-changed=build.rs");
    println!("cargo:rerun-if-changed=src/location.rs");
    println!("cargo:rerun-if-changed=src/courses.rs");

    let manifest = PathBuf::from(std::env::var("CARGO_MANIFEST_DIR").expect("manifest dir"));
    // The TypeScript lives at the repo root.
    write_if_changed(
        &manifest.join("../../lib/location-markers.ts"),
        render_markers(),
    );
    write_if_changed(
        &manifest.join("../../lib/course-presets.ts"),
        render_courses(),
    );
}

/// Writes only when the content differs, so a build does not dirty the tree.
fn write_if_changed(dest: &Path, out: String) {
    if let Some(parent) = dest.parent() {
        let _ = std::fs::create_dir_all(parent);
    }
    if std::fs::read_to_string(dest).ok().as_deref() == Some(out.as_str()) {
        return;
    }
    std::fs::write(dest, out).unwrap_or_else(|e| panic!("write {}: {e}", dest.display()));
}

fn render_markers() -> String {
    let src = std::fs::read_to_string("src/location.rs").expect("read src/location.rs");
    let india = extract(&src, "INDIA_MARKERS");
    let online = extract(&src, "ONLINE_MARKERS");
    format!(
        "{HEADER}\n{india}\n{online}",
        HEADER = HEADER.trim_end(),
        india = render("INDIA_MARKERS", &india),
        online = render("ONLINE_MARKERS", &online),
    )
}

/// `lib/course-presets.ts`, from `src/courses.rs`.
///
/// Same reasoning as the location markers above: the server counts courses with
/// SQL generated from these terms, and the browser has to apply the same terms
/// to decide which rows to show. Two hand-maintained lists would drift, and a
/// chip count that disagrees with its own filter is the defect this repository
/// has now paid for three times.
fn render_courses() -> String {
    let src = std::fs::read_to_string("src/courses.rs").expect("read src/courses.rs");
    let presets = extract_presets(&src);
    assert!(
        !presets.is_empty(),
        "no presets found in src/courses.rs -- the parser has gone out of step"
    );
    let mut out = format!(
        "{}\n\nexport const COURSE_PRESETS: readonly CoursePreset[] = [\n",
        COURSE_HEADER.trim_end()
    );
    for (id, label, terms) in presets {
        out.push_str(&format!(
            "  {{\n    id: {id},\n    label: {label},\n    terms: [\n"
        ));
        for t in terms {
            out.push_str(&format!("      {t},\n"));
        }
        out.push_str("    ],\n  },\n");
    }
    out.push_str("];\n");
    out
}

/// Pulls `(id, label, terms)` out of each `CoursePreset { ... }` literal in the
/// `COURSE_PRESETS` table.
///
/// This is a text scrape rather than a `use` of the module, because a build
/// script cannot depend on the crate it builds. The alternative — a second
/// hand-written list — is the thing this is here to avoid, so the scrape is
/// deliberately STRICT: anything it does not recognise is a panic at build
/// time, not a silently shorter list. A parser that quietly drops a preset is
/// worse than no parser.
#[allow(clippy::type_complexity)]
fn extract_presets(src: &str) -> Vec<(String, String, Vec<String>)> {
    let start = src
        .find("pub const COURSE_PRESETS")
        .unwrap_or_else(|| panic!("could not find COURSE_PRESETS in src/courses.rs"));
    let body = &src[start..];
    // Stop at the end of the table. Without this the scrape walks past `];`
    // into the test module, finds `CoursePreset { id: "x", ... }` in a test,
    // and fails on a preset that does not exist. Bounding it is also the
    // honest description of what is being parsed.
    let table_end = body
        .find("\n];")
        .unwrap_or_else(|| panic!("COURSE_PRESETS has no closing `];`"));
    let table = &body[..table_end];

    let mut out = Vec::new();
    let mut rest = table;
    while let Some(at) = rest.find("CoursePreset {") {
        rest = &rest[at + "CoursePreset {".len()..];
        let end = rest
            .find("},")
            .unwrap_or_else(|| panic!("unterminated CoursePreset literal"));
        let block = &rest[..end];
        out.push((field(block, "id"), field(block, "label"), terms(block)));
        rest = &rest[end..];
    }
    out
}

/// The string literal for `field: "value"`, rendered as a TS string literal.
fn field(block: &str, name: &str) -> String {
    let key = format!("{name}: \"");
    let at = block
        .find(&key)
        .unwrap_or_else(|| panic!("CoursePreset has no `{name}` field"))
        .checked_add(key.len())
        .expect("non-empty");
    let end = block[at..]
        .find('"')
        .unwrap_or_else(|| panic!("unterminated `{name}` string"));
    format!("\"{}\"", &block[at..at + end])
}

/// The `&[...]` term list, rendered as TS string literals.
fn terms(block: &str) -> Vec<String> {
    let key = "terms: &[";
    let at = block
        .find(key)
        .unwrap_or_else(|| panic!("CoursePreset has no `terms`"))
        .checked_add(key.len())
        .expect("non-empty");
    let rest = &block[at..];
    let end = rest
        .find("]")
        .unwrap_or_else(|| panic!("unterminated `terms` list"));
    let items: Vec<String> = rest[..end]
        .lines()
        .filter_map(|l| {
            let a = l.find('"')?;
            let b = l[a + 1..].find('"')?;
            Some(format!("\"{}\"", &l[a + 1..a + 1 + b]))
        })
        .filter(|s| s != "\"\"")
        .collect();
    assert!(
        !items.is_empty(),
        "a preset parsed with zero terms -- the parser has gone out of step"
    );
    items
}

/// Pulls the `&[&str]` literals out of a `pub const NAME: &[&str] = &[ ... ];`.
fn extract(src: &str, name: &str) -> Vec<String> {
    let start = src
        .find(&format!("pub const {name}: &[&str] = &["))
        .unwrap_or_else(|| panic!("could not find {name} in src/location.rs"));
    let body = &src[start..];
    let end = body.find("];").expect("unterminated marker list");
    body[..end]
        .lines()
        .filter_map(|l| {
            let a = l.find('"')?;
            let b = l[a + 1..].find('"')?;
            Some(l[a + 1..a + 1 + b].to_string())
        })
        .filter(|s| !s.is_empty())
        .collect()
}

fn render(name: &str, items: &[String]) -> String {
    let mut out = format!("export const {name}: readonly string[] = [\n");
    let mut line = String::from("   ");
    for it in items {
        let piece = format!(" \"{it}\",");
        if line.len() + piece.len() > 76 {
            out.push_str(line.trim_end());
            out.push('\n');
            line = String::from("   ");
        }
        line.push_str(&piece);
    }
    if line.trim() != "" {
        out.push_str(line.trim_end());
        out.push('\n');
    }
    out.push_str("];\n");
    out
}

const HEADER: &str = r#"/**
 * The city and online markers behind the location buckets.
 *
 * GENERATED by crates/core/build.rs from crates/core/src/location.rs — do not
 * edit. `cargo build` rewrites it whenever the Rust side changes.
 *
 * Why a generated copy exists at all: `core::location` is the one definition of
 * the buckets, and the server counts with a SQL predicate generated from these
 * same lists. The browser needs them too, to filter the tab it is showing
 * without a round trip over the whole feed. Two copies of one rule is the
 * failure this repository keeps paying for — check:forms measured one palette
 * under nine names, check:buttons reported "0 filled buttons" while one was
 * rendering. A tab whose count disagrees with the rows under it would be the
 * same defect in new clothes, so the copy has an owner.
 */

/* eslint-disable */
// @generated — crates/core/src/location.rs is the source of truth.
"#;

const COURSE_HEADER: &str = r#"/**
 * The course / field presets, generated from crates/core/src/courses.rs.
 *
 * GENERATED by crates/core/build.rs — do not edit. `cargo build` rewrites it
 * whenever the Rust side changes.
 *
 * The server counts a feed against these terms in SQL, and the browser applies
 * the same terms to decide which rows to show. When both were hand-written they
 * disagreed, and a chip could advertise a number its own filter could not
 * reproduce. There is now one list, and
 * `repo_opportunity::tests::course_counts_match_the_browser_rule` runs the
 * generated SQL against SQLite and compares it to a transcription of the
 * browser's matching loop.
 */

/** A course the student might be in. Mirrors `core::courses::CoursePreset`. */
export interface CoursePreset {
  id: string;
  label: string;
  /** Lowercase substrings matched against an opportunity's skills and title. */
  terms: readonly string[];
}

/* eslint-disable */
// @generated — crates/core/src/courses.rs is the source of truth.
"#;
