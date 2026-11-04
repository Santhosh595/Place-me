//! Skill extraction (F-40).
//!
//! Offline keyword matching against an embedded taxonomy, using Aho-Corasick so
//! a single pass over a blob finds every skill rather than one per keyword.
//! Precompiling the automaton once at startup is what keeps this fast enough to
//! run on every item of every sync (PRD 3's 2s CPU budget for 5,000 items).
//!
//! Word-boundary matching matters: without it, "Go" matches inside "Google" and
//! "R" inside "Rust", and every listing picks up junk skills that then distort
//! the relevance score.

use aho_corasick::{AhoCorasick, MatchKind};
use serde::Deserialize;
use std::collections::BTreeMap;
use std::sync::Arc;

/// The taxonomy, embedded in the binary so a release artifact needs no data
/// files next to it (PRD 5).
pub const SKILLS_JSON: &str = include_str!("../../../data/skills.json");

#[derive(Debug, Clone, Deserialize)]
struct TaxonomyFile {
    #[serde(default)]
    version: u32,
    categories: BTreeMap<String, Vec<TaxonomyEntry>>,
}

#[derive(Debug, Clone, Deserialize)]
struct TaxonomyEntry {
    name: String,
    #[serde(default)]
    aliases: Vec<String>,
}

/// A compiled taxonomy: the automaton plus the mapping from matched surface form
/// back to the canonical skill name and its category.
///
/// Cheap to clone (one `Arc`), so each pipeline stage can hold its own copy
/// without paying to rebuild the automaton.
#[derive(Clone)]
pub struct Taxonomy {
    inner: Arc<TaxonomyInner>,
}

impl std::fmt::Debug for Taxonomy {
    /// Hand-written because `AhoCorasick` has no useful `Debug`: it would print
    /// its entire transition table, and a taxonomy log line should say how many
    /// patterns were loaded.
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Taxonomy")
            .field("version", &self.inner.version)
            .field("skills", &self.inner.category_of.len())
            .field("patterns", &self.inner.patterns.len())
            .finish()
    }
}

struct TaxonomyInner {
    version: u32,
    automaton: AhoCorasick,
    /// pattern id -> (canonical name, category)
    canonical: Vec<(String, String)>,
    /// pattern id -> the surface form, needed to tell a name match from an
    /// alias match and to check for the space in a multi-word pattern.
    patterns: Vec<String>,
    /// Canonical name -> category.
    category_of: BTreeMap<String, String>,
    /// lowercased name or alias -> canonical spelling, so a user-typed
    /// `"rust"` and a feed's `"Rust"` resolve to one row.
    canonical_of: BTreeMap<String, String>,
}

/// Why a skill was matched, exposed through the scoring breakdown so a surprising
/// relevance score can be explained (F-41).
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum MatchedVia {
    /// The canonical name itself appeared.
    Name,
    /// An alias appeared.
    Alias,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SkillMatch {
    pub canonical: String,
    pub category: String,
    pub via: MatchedVia,
}

impl Taxonomy {
    /// Compiles the embedded taxonomy.
    ///
    /// # Panics
    /// Only if the embedded `skills.json` is malformed, which is a build-time
    /// constant rather than runtime input — the check exists to turn a silent
    /// extraction failure into an immediate, obvious one during development.
    pub fn embedded() -> Self {
        Self::parse(SKILLS_JSON).expect("embedded data/skills.json must be valid")
    }

    /// Compiles a taxonomy from a JSON string. Used by tests and by
    /// `xtask fixtures` when validating a user-supplied taxonomy.
    pub fn parse(json: &str) -> Result<Self, TaxonomyError> {
        let parsed: TaxonomyFile =
            serde_json::from_str(json).map_err(|e| TaxonomyError::Parse(e.to_string()))?;

        // Parallel vectors of (lowercased surface form, canonical name +
        // category), index-aligned with the compiled automaton's pattern ids.
        let mut candidates: Vec<(String, (String, String))> = Vec::new();
        let mut category_of: BTreeMap<String, String> = BTreeMap::new();
        let mut canonical_of: BTreeMap<String, String> = BTreeMap::new();

        for (category, entries) in &parsed.categories {
            for entry in entries {
                if entry.name.trim().is_empty() {
                    return Err(TaxonomyError::Parse(format!(
                        "empty skill name in category `{category}`"
                    )));
                }

                // Canonical name as a pattern.
                candidates.push((
                    entry.name.to_ascii_lowercase(),
                    (entry.name.clone(), category.clone()),
                ));
                category_of.insert(entry.name.clone(), category.clone());
                canonical_of.insert(entry.name.to_ascii_lowercase(), entry.name.clone());

                for alias in &entry.aliases {
                    let a = alias.trim().to_ascii_lowercase();
                    if a.is_empty() {
                        continue;
                    }
                    candidates.push((a.clone(), (entry.name.clone(), category.clone())));
                    canonical_of.insert(a, entry.name.clone());
                }
            }
        }

        // Order the surface forms longest-first so the automaton prefers
        // "react native" over "react" when both match at the same position.
        //
        // `candidates` is sorted as pairs and then zipped, so the pattern table
        // and the canonical table cannot drift out of index alignment. Sorting
        // the two separately would desynchronise them and silently relabel every
        // extracted skill — which is exactly the bug this shape exists to prevent.
        candidates.sort_by(|a, b| b.0.len().cmp(&a.0.len()).then_with(|| a.0.cmp(&b.0)));
        candidates.dedup_by(|a, b| a.0 == b.0);

        let patterns: Vec<String> = candidates.iter().map(|(p, _)| p.clone()).collect();
        let canonical: Vec<(String, String)> = candidates.iter().map(|(_, c)| c.clone()).collect();

        debug_assert_eq!(
            patterns.len(),
            canonical.len(),
            "pattern and canonical tables must stay the same length"
        );

        let automaton = AhoCorasick::builder()
            // `Standard` rather than `LeftmostLongest`: the default match kind
            // is required by `find_overlapping_iter`, which we use below, and
            // reporting *every* occurrence is what lets the word-boundary guard
            // run on each one. Preference between overlapping candidates is then
            // resolved in `extract`, which has the byte offsets needed to do it
            // correctly.
            .match_kind(MatchKind::Standard)
            .build(&patterns)
            .map_err(|e| TaxonomyError::Parse(e.to_string()))?;

        Ok(Self {
            inner: Arc::new(TaxonomyInner {
                version: parsed.version,
                automaton,
                canonical,
                patterns,
                category_of,
                canonical_of,
            }),
        })
    }

    pub fn version(&self) -> u32 {
        self.inner.version
    }

    /// Every canonical skill in the taxonomy, grouped by category.
    pub fn categories(&self) -> &BTreeMap<String, String> {
        &self.inner.category_of
    }

    /// Whether a canonical name or alias exists in the taxonomy.
    /// Case-insensitive, so callers can check a user-typed skill name.
    pub fn knows(&self, name: &str) -> bool {
        self.inner
            .canonical_of
            .contains_key(&name.to_ascii_lowercase())
    }

    /// Canonical spelling of a skill name, if the taxonomy knows it.
    ///
    /// This is what callers should store: `"rust"` normalizes to `"Rust"`, so a
    /// user who types a skill in lowercase does not end up with a duplicate row
    /// that the taxonomy then fails to match.
    pub fn canonical_name(&self, name: &str) -> Option<&str> {
        self.inner
            .canonical_of
            .get(&name.to_ascii_lowercase())
            .map(String::as_str)
    }

    /// Category for a skill name, resolved through the canonical spelling.
    pub fn category_of(&self, name: &str) -> Option<&str> {
        self.canonical_name(name)
            .and_then(|c| self.inner.category_of.get(c))
            .map(String::as_str)
    }

    /// Extracts canonical skills from free text.
    ///
    /// Returns matches sorted by canonical name so the output is deterministic —
    /// an unstable order would make relevance scores jitter between syncs.
    pub fn extract(&self, text: &str) -> Vec<SkillMatch> {
        let accepted = self.accepted_spans(text);
        let patterns = &self.inner.patterns;
        let mut out: Vec<SkillMatch> = accepted
            .into_iter()
            .filter_map(|(_, _, idx)| {
                let (name, category) = self.inner.canonical.get(idx)?;
                let pattern = patterns.get(idx)?;
                let via = if *pattern == name.to_ascii_lowercase() {
                    MatchedVia::Name
                } else {
                    MatchedVia::Alias
                };
                Some(SkillMatch {
                    canonical: name.clone(),
                    category: category.clone(),
                    via,
                })
            })
            .collect();

        out.sort_by(|a, b| a.canonical.cmp(&b.canonical));
        out.dedup_by(|a, b| a.canonical == b.canonical);
        out
    }

    /// How many times each canonical skill appears, NOT deduplicated.
    ///
    /// The gap analyzer ranks next actions by "frequency in the job
    /// description", and `extract` cannot supply that: it deliberately returns
    /// each skill once, so a description that says Python three times still
    /// counts as one. This runs the same matching and only counts, so the
    /// frequency and the skill list can never come from two different passes
    /// that disagree.
    pub fn count_occurrences(&self, text: &str) -> std::collections::BTreeMap<String, usize> {
        let mut out: std::collections::BTreeMap<String, usize> = Default::default();
        for (_, _, idx) in self.accepted_spans(text) {
            if let Some((name, _)) = self.inner.canonical.get(idx) {
                *out.entry(name.clone()).or_insert(0) += 1;
            }
        }
        out
    }

    /// The shared matching pass: `(start, end, pattern_index)` for every hit
    /// that survives the boundary and longest-match rules.
    fn accepted_spans(&self, text: &str) -> Vec<(usize, usize, usize)> {
        if text.is_empty() {
            return Vec::new();
        }

        let haystack = text.to_lowercase();
        let bytes = haystack.as_bytes();
        let patterns = &self.inner.patterns;

        // Overlapping candidates, longest first at each position. `React Native`
        // and `React` both match that span, but only the longer one is wanted.
        let mut candidates: Vec<(usize, usize, usize)> = Vec::new();

        for m in self.inner.automaton.find_overlapping_iter(&haystack) {
            let idx = m.pattern().as_usize();
            if !self.inner.canonical.get(idx).is_some() {
                continue;
            }

            let start = m.start();
            let end = m.end();
            let len = end - start;

            // Word-boundary guard: the characters either side must not be word
            // characters, so `Go` does not fire inside `Google` and a stray `re`
            // alias does not fire inside `Rust`. Multi-word surface forms carry
            // their own interior boundaries, so only single-token ones are
            // checked.
            let is_multiword = patterns[idx].contains(' ');
            if !is_multiword {
                let before_ok = start == 0 || !is_word_char(bytes[start - 1]);
                let after_ok = end >= bytes.len() || !is_word_char(bytes[end]);
                if !before_ok || !after_ok {
                    continue;
                }
            }

            // At a given start offset only the longest match is a candidate:
            // `React` yields to `React Native` rather than both being reported.
            let dominated = candidates
                .iter()
                .any(|(cs, ce, _)| *cs == start && ce - cs > len);
            if !dominated {
                candidates.push((start, end, idx));
            }
        }

        // Drop anything fully covered by an already-accepted longer match, then
        // keep the first match at each start offset.
        candidates.sort_by(|a, b| a.0.cmp(&b.0).then_with(|| b.1.cmp(&a.1)));
        let mut accepted: Vec<(usize, usize, usize)> = Vec::new();
        for cand in candidates {
            let covered = accepted
                .iter()
                .any(|(s, e, _)| cand.0 >= *s && cand.1 <= *e);
            let same_start = accepted.iter().any(|(s, _, _)| *s == cand.0);
            if !covered && !same_start {
                accepted.push(cand);
            }
        }

        accepted
    }

    /// Same as [`extract`](Self::extract) but records which field of the listing
    /// each hit came from, used for the score breakdown.
    ///
    /// `field` is carried through to the caller rather than mixed into the
    /// matching: a connector calls this once per field and the pipeline merges
    /// the results, which keeps the byte offsets of each field independent.
    pub fn extract_from(&self, text: &str, field: &str) -> Vec<(SkillMatch, String)> {
        self.extract(text)
            .into_iter()
            .map(|m| (m, field.to_string()))
            .collect()
    }

    /// Extracts and returns just the canonical names, which is what gets stored
    /// on the opportunity row.
    pub fn extract_names(&self, text: &str) -> Vec<String> {
        self.extract(text)
            .into_iter()
            .map(|m| m.canonical)
            .collect()
    }

    /// Number of patterns compiled, for `/verify` and the perf report.
    pub fn pattern_count(&self) -> usize {
        self.inner.patterns.len()
    }
}

fn is_word_char(b: u8) -> bool {
    b.is_ascii_alphanumeric() || b == b'_'
}

#[derive(Debug, thiserror::Error)]
pub enum TaxonomyError {
    #[error("could not parse skill taxonomy: {0}")]
    Parse(String),
}

#[cfg(test)]
mod tests {
    use super::*;

    fn tax() -> Taxonomy {
        Taxonomy::embedded()
    }

    #[test]
    fn embedded_taxonomy_compiles() {
        let t = tax();
        assert!(t.pattern_count() > 50, "got {}", t.pattern_count());
        assert!(t.knows("Rust"));
        assert!(t.knows("rust"));
        assert!(!t.knows("Underwater Basket Weaving"));
    }

    #[test]
    fn category_lookup_works() {
        assert_eq!(tax().category_of("Rust"), Some("languages"));
        assert_eq!(tax().category_of("Docker"), Some("backend"));
        assert_eq!(tax().category_of("nope"), None);
    }

    #[test]
    fn extracts_canonical_names() {
        let found = tax().extract_names("We need Rust and PostgreSQL for this role");
        assert!(found.contains(&"Rust".to_string()));
        assert!(found.contains(&"PostgreSQL".to_string()));
        // `PostgreSQL` is one match on its own span: the longest-match rule
        // suppresses the overlapping `SQL` inside it. Reporting both would double
        // count the requirement and inflate the relevance score.
        assert!(!found.contains(&"SQL".to_string()), "{found:?}");
    }

    #[test]
    fn standalone_sql_is_still_matched() {
        let found = tax().extract_names("Strong SQL and noSQL experience");
        assert!(found.contains(&"SQL".to_string()), "{found:?}");
    }

    #[test]
    fn word_boundaries_prevent_false_positives() {
        // "Go" must not fire inside "Google", "R" must not fire inside "Rust".
        let found = tax().extract_names("Google engineers wanted");
        assert!(
            !found.iter().any(|s| s == "Go"),
            "Go matched inside Google: {found:?}"
        );

        let found = tax().extract_names("We use Ruby and Rust");
        assert!(found.contains(&"Ruby".to_string()));
        assert!(found.contains(&"Rust".to_string()));
        assert!(
            !found.iter().any(|s| s == "R"),
            "single-letter R must never match: {found:?}"
        );
    }

    #[test]
    fn multiword_patterns_win_over_their_prefixes() {
        let found = tax().extract_names("Experience with React Native required");
        assert!(found.contains(&"React Native".to_string()), "{found:?}");
        // React is a substring of React Native; longest-first must suppress it.
        assert!(!found.contains(&"React".to_string()), "{found:?}");
    }

    #[test]
    fn aliases_resolve_to_canonical_names() {
        let found = tax().extract_names("Proficiency in k8s and PSQL and ML");
        assert!(found.contains(&"Kubernetes".to_string()), "{found:?}");
        assert!(found.contains(&"PostgreSQL".to_string()), "{found:?}");
        assert!(found.contains(&"Machine Learning".to_string()), "{found:?}");
    }

    #[test]
    fn extraction_is_deterministic_and_deduplicated() {
        let t = tax();
        let text = "Rust Rust Rust, Python, and more Rust";
        let a = t.extract_names(text);
        let b = t.extract_names(text);
        assert_eq!(a, b);
        assert_eq!(
            a.iter().filter(|s| *s == "Rust").count(),
            1,
            "duplicates collapse: {a:?}"
        );
    }

    #[test]
    fn empty_text_extracts_nothing() {
        assert!(tax().extract_names("").is_empty());
        assert!(tax().extract_names("   ").is_empty());
    }

    #[test]
    fn match_kind_is_reported() {
        let found = tax().extract("Rust and k8s");
        let rust = found.iter().find(|m| m.canonical == "Rust").expect("Rust");
        assert_eq!(rust.via, MatchedVia::Name);

        let k8s = found
            .iter()
            .find(|m| m.canonical == "Kubernetes")
            .expect("k8s");
        assert_eq!(k8s.via, MatchedVia::Alias);
    }

    #[test]
    fn a_malformed_taxonomy_is_an_error_not_a_panic() {
        assert!(Taxonomy::parse("not json").is_err());
        assert!(Taxonomy::parse(r#"{"categories":{"x":[{"name":""}]}}"#).is_err());
    }

    /// The ambiguous names the brief names, against the REAL embedded
    /// dictionary rather than the small fixture above.
    ///
    /// A fixture test can pass while the shipped data file is wrong, so these
    /// exercise `data/skills.json` itself. Each case is a pair: a string that
    /// must produce the skill, and a string that must NOT.
    #[test]
    fn ambiguous_single_letters_never_match_on_the_real_dictionary() {
        let t = Taxonomy::embedded();
        // "C" is a one-letter skill in the dictionary. It must still require a
        // boundary on both sides.
        assert_eq!(
            t.extract_names("C and C++"),
            vec!["C".to_string(), "C++".to_string()]
        );
        // Only the leading C is inside a word; the string must not invent one.
        assert!(
            t.extract_names("Certified").is_empty(),
            "C fired inside 'Certified'"
        );
        // ...and a genuinely standalone one still matches.
        assert_eq!(t.extract_names("Certified in C"), vec!["C".to_string()]);
        assert!(
            t.extract_names("C2C sales").is_empty(),
            "C fired inside 'C2C'"
        );
        // "Go" against words that merely start with it.
        assert!(!t.extract_names("Google Drive").contains(&"Go".to_string()));
        assert!(!t
            .extract_names("Going to the office")
            .contains(&"Go".to_string()));
        assert_eq!(
            t.extract_names("Golang"),
            vec!["Go".to_string()],
            "the golang alias must resolve"
        );
        // "R" must never appear as a match. It is not in the dictionary, and a
        // stray "r" alias would make every sentence mention it.
        assert!(!t
            .extract_names("We use Ruby and Rust")
            .contains(&"R".to_string()));
    }

    #[test]
    fn java_and_javascript_do_not_confuse_each_other() {
        let t = Taxonomy::embedded();
        let js = t.extract_names("Strong JavaScript and TypeScript");
        assert!(js.contains(&"JavaScript".to_string()), "{js:?}");
        assert!(
            !js.contains(&"Java".to_string()),
            "Java fired inside JavaScript: {js:?}"
        );

        let java = t.extract_names("Backend role in Java");
        assert_eq!(java, vec!["Java".to_string()]);
        // "Javanese" and "javascript-like" must not manufacture a Java.
        assert!(t.extract_names("Javanese coffee").is_empty());
    }

    #[test]
    fn git_and_github_resolve_to_one_canonical_skill() {
        let t = Taxonomy::embedded();
        // github/gitlab are aliases of Git in the shipped data, so both must
        // report the same canonical name rather than inventing a second skill.
        for text in ["Git", "GitHub", "GitLab", "git"] {
            let found = t.extract_names(text);
            assert!(
                found.iter().any(|s| s == "Git"),
                "{text:?} did not resolve to Git: {found:?}"
            );
        }
        let both = t.extract_names("GitHub Actions and GitLab CI");
        let gits = both.iter().filter(|s| *s == "Git").count();
        assert_eq!(gits, 1, "two spellings must not count twice: {both:?}");
        assert!(
            !both.contains(&"GitHub".to_string()),
            "GitHub is an alias, not a skill"
        );
    }

    #[test]
    fn rust_is_not_matched_by_a_stray_substring() {
        let t = Taxonomy::embedded();
        assert_eq!(
            t.extract_names("Systems built in Rust"),
            vec!["Rust".to_string()]
        );
        for text in ["Trust", "Brussels", "restore", "Russell"] {
            assert!(
                !t.extract_names(text).contains(&"Rust".to_string()),
                "Rust fired inside {text:?}"
            );
        }
    }

    #[test]
    fn extraction_is_case_insensitive() {
        let lower = tax().extract_names("rust docker kubernetes");
        let upper = tax().extract_names("RUST DOCKER KUBERNETES");
        assert_eq!(lower, upper);
    }
}
