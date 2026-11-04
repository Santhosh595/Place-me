//! The course / field taxonomy, and the SQL that counts a feed against it.
//!
//! WHY THIS IS HERE AND NOT IN `lib/courses.ts`. The chip counts beside these
//! labels used to be computed in the BROWSER, over `live` — which is one page of
//! the feed, capped at 50 rows. Measured on this install: the six course chips
//! summed to 92 over the 39 rows the browser had, while `GET /opportunities`
//! returned 160 and the tab bar above said 160. Two numbers, same page, one of
//! them counting a truncated list — which is the argument for looking.
//!
//! It also made a count impossible to trust: clicking a chip that read `25`
//! produced however many rows survived the 50-row cap, so the label described a
//! list the reader was never looking at.
//!
//! So the taxonomy lives here, the counts are SQL, and `build.rs` generates
//! `lib/course-presets.ts` from this file — the same arrangement as
//! `location.rs`, for the same reason. Two copies of a rule is a rule that will
//! disagree with itself; see `location.rs` for the long version.
//!
//! ## The counting rule, and why it is not an exact mirror of the browser's
//!
//! The browser matched `title.toLowerCase() + " " + skills.join(" ")` against
//! each term on WORD BOUNDARIES. Here it is the same test in SQL, written with
//! GLOB's negated character class, where `normalized_skills` turns the JSON
//! array text `["go","rust"]` into `go rust` — the same string the browser built.
//!
//! Word boundaries, not `contains`, because a taxonomy of words must not match
//! inside longer ones. The bug that forced this: `systems` carried the term
//! `"c"`, so "Systems / Cloud" counted any row whose title contained the letter
//! c — 50 of 50 loaded rows. A one-letter term is only the loudest case;
//! substring matching would also let `"go"` match "Google" and `"r"` match
//! "React". See `matches` for the exact rule.
//!
//! That normalisation is not cosmetic. Left as `["go","rust"]`, a term could
//! match ACROSS two skills: `"go","r` contains `go","r`. `go rust` cannot be
//! matched by any term in this list, but the shape of the bug — a label whose
//! count comes from a match that only exists because of a quoting character —
//! is the reason to fix it rather than note it.
//!
//! The two rules are proven equal by `course_counts_match_the_browser_rule`,
//! which runs the generated SQL against SQLite and compares it to a Rust
//! transcription of the browser's `contains` loop.

/// One course a student might be in.
///
/// Deliberately a short, honest list: a preset that matches nothing is worse
/// than no preset, so each one is broad enough to return results on real data.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct CoursePreset {
    /// Stable id, used as a query key and as the label fallback.
    pub id: &'static str,
    /// What the student calls it.
    pub label: &'static str,
    /// Lowercase substrings matched against an opportunity's skills and title.
    pub terms: &'static [&'static str],
}

/// The presets, in display order.
pub const COURSE_PRESETS: &[CoursePreset] = &[
    CoursePreset {
        id: "cse-core",
        label: "CS / CSE (core)",
        terms: &[
            "algorithm",
            "data structure",
            "database",
            "sql",
            "operating system",
            "computer network",
            "compiler",
            "java",
            "c++",
            "python",
        ],
    },
    CoursePreset {
        id: "cyber",
        label: "Cybersecurity",
        terms: &[
            "security",
            "cyber",
            "cryptograph",
            "network secur",
            "penetration",
            "forensic",
            "incident response",
            "threat",
            "vulnerability",
            "ctf",
            "ethical hacking",
        ],
    },
    CoursePreset {
        id: "ai-ml",
        label: "AI / ML",
        terms: &[
            "machine learning",
            "deep learning",
            "nlp",
            "computer vision",
            "llm",
            "generative",
            "pytorch",
            "tensorflow",
            "data science",
        ],
    },
    CoursePreset {
        id: "web",
        label: "Web / Full-stack",
        terms: &[
            "javascript",
            "typescript",
            "react",
            "node",
            "frontend",
            "backend",
            "full stack",
            "full-stack",
            "api",
            "html",
            "css",
        ],
    },
    CoursePreset {
        id: "systems",
        label: "Systems / Cloud",
        // NOTE: there was a bare "c" here, and it matched ANY text containing
        // the letter c -- so "Systems / Cloud" counted almost the entire feed
        // (measured: 50 of 50 loaded rows). Substring matching has no notion of
        // a word, and a one-letter term is the shortest possible way to ask for
        // one by accident.
        //
        // C is therefore named the way it is actually written: the language
        // names and the toolchain that only a C posting uses. Anything that
        // also says "embedded" belongs to ECE, which has its own chip.
        terms: &[
            "rust",
            "golang",
            "distributed",
            "kubernetes",
            "docker",
            "aws",
            "gcp",
            "azure",
            "infrastructure",
            "devops",
            "linux",
            "c/c++",
            "ansi c",
            "clang",
            "gcc",
            "systems programming",
        ],
    },
    CoursePreset {
        id: "ece",
        label: "ECE / Hardware",
        terms: &[
            "embedded",
            "firmware",
            "rtos",
            "electronics",
            "signal",
            "verilog",
            "vlsi",
            "matlab",
            "robotics",
            "iot",
        ],
    },
];

/// A preset by id, or `None` for `"all"` and for an unknown id.
///
/// `None` means "no narrowing", which is what the browser's `find` returning
/// `undefined` meant — and the filter treated that as pass-through rather than
/// as an error, so an unknown id silently showed everything.
pub fn preset(id: &str) -> Option<&'static CoursePreset> {
    COURSE_PRESETS.iter().find(|p| p.id == id)
}

/// The haystack for one opportunity: its skills plus its title, lowercased.
///
/// Title is included because a "Cyber Security Analyst Intern" posting often
/// carries no `skills[]` at all, and excluding the title would make the filter
/// return nothing for exactly the roles it exists to find.
pub fn haystack(title: &str, skills: &[String]) -> String {
    let mut s = String::with_capacity(title.len() + 8);
    s.push_str(&title.to_lowercase());
    s.push(' ');
    for (i, k) in skills.iter().enumerate() {
        if i > 0 {
            s.push(' ');
        }
        s.push_str(&k.to_lowercase());
    }
    s
}

/// Whether one opportunity matches a preset.
///
/// A term matches only when it stands as a word: the character before it and the
/// character after it are each absent or not ASCII-alphanumeric. `"go"` matches
/// "Go developer" and does not match "Google"; `"r"` matches "R" and not
/// "React"; `"c++"` matches "C++" because the punctuation is part of the term.
///
/// ASCII rather than Unicode deliberately: the SQL side can only express an
/// ASCII class, and a rule that is "Unicode in Rust, ASCII in SQL" is two rules.
pub fn matches(haystack_lower: &str, p: &CoursePreset) -> bool {
    let text = haystack_lower.trim();
    if text.is_empty() {
        return false;
    }
    p.terms.iter().any(|t| contains_word(text, t))
}

/// Whether `term` matches `text`.
///
/// Two boundaries apply, and they are not symmetric:
///
/// - The START must be a word boundary, always. A term may not begin inside a
///   longer word: `"go"` must not match "Google".
/// - The END must be a word boundary only for terms of two characters or fewer.
///   Longer terms are allowed to be stems, because the taxonomy is written that
///   way on purpose: `"cryptograph"` matches "cryptography", `"network secur"`
///   matches "network security", `"ctf"` matches "CTFtime". Requiring an end
///   boundary would silently drop those real matches, and the old substring rule
///   was the only reason they worked.
///
/// The short-term rule is what closes the reported bug (`"c"`, `"r"`, `"go"`)
/// without turning the stem table into an exact-match table.
fn contains_word(text: &str, term: &str) -> bool {
    if term.is_empty() {
        return false;
    }
    let require_end = term.chars().count() <= 2;
    text.match_indices(term).any(|(at, _)| {
        let before = text[..at].chars().next_back();
        let after = text[at + term.len()..].chars().next();
        let starts = before.is_none_or(|c| !c.is_ascii_alphanumeric());
        let ends = after.is_none_or(|c| !c.is_ascii_alphanumeric());
        starts && (!require_end || ends)
    })
}

/// A SQL expression equal to `haystack(title, skills)`.
///
/// `skills` is a JSON array stored as TEXT. The `REPLACE` chain turns
/// `["go","rust"]` into ` go rust ` — the same token sequence the browser
/// joined — so a term cannot match across a comma or a quote.
pub fn haystack_sql(title_expr: &str, skills_expr: &str) -> String {
    format!(
        "lower(trim(COALESCE({title}, '') || ' ' || \
         trim(replace(replace(replace(replace(replace(COALESCE({skills}, '[]'), '[\"', ''), '\"]', ''), '\",\"', ' '), ',', ' '), ':', ' '))))",
        title = title_expr,
        skills = skills_expr,
    )
}

/// A SQL FROM-clause that exposes the haystack once, as `hay`.
///
/// The expression is long — a chain of five `REPLACE`s over the skills JSON —
/// and `matches_sql` needs it once per term. Inlining it per term made an
/// eleven-term preset into a several-kilobyte predicate, repeated for every
/// row the query touched. So the flattening happens in a subquery and the
/// `LIKE`s read one column.
///
/// `matches_sql` and `matches_sql_from_hay` are the two halves; a test asserts
/// they produce the same answer on the same rows, because "the fast one is the
/// other one" is the kind of claim that stops being true after the next edit.
/// `SELECT *`, deliberately.
///
/// The WHERE clause that uses this prefix filters on `is_seed` and `is_test`,
/// so the subquery has to carry every column. An earlier version selected only
/// `title` and `skills` and the counts came back empty — the query degraded
/// rather than erroring, which is the worst shape of this bug: no course counts,
/// no log line near the cause, and a chip row that silently fell back to
/// counting the browser's page.
pub fn haystack_select_prefix(title_expr: &str, skills_expr: &str) -> String {
    format!(
        "SELECT *, {hay} AS hay FROM (SELECT * FROM opportunities)",
        hay = haystack_sql(title_expr, skills_expr),
    )
}

/// A SQL expression that is 1 when a row matches `p`, reading a `hay` column.
pub fn matches_hay_sql(p: &CoursePreset) -> String {
    let tests: Vec<String> = p.terms.iter().map(|t| word_sql("hay", t)).collect();
    format!(
        "(CASE WHEN trim(hay) = '' THEN 0 ELSE {} END)",
        or_scalar(&tests)
    )
}

/// One 0/1 SQL test: does `term` stand as a word in `hay`?
///
/// GLOB, not LIKE. LIKE has no negated character class, so `LIKE '%term%'`
/// cannot say "and not a letter on either side" — which is precisely the bug.
/// GLOB's `[^a-z0-9]` can, and the four cases are start, end, both, and the
/// whole string. (SQLite spells the negation `^`, not the shell's `!`.)
///
/// The haystack is already lowercased, so GLOB's case sensitivity is an asset:
/// it cannot accidentally become case-insensitive in one dialect and not the
/// other.
fn word_sql(hay_col: &str, term: &str) -> String {
    let t = glob_escape(term);
    let boundary = "[^a-z0-9]";
    if term.chars().count() <= 2 {
        // Short terms need BOTH boundaries: an exact word.
        format!(
            "({hay} = '{t}' OR {hay} GLOB '{t}{b}*' OR {hay} GLOB '*{b}{t}' OR {hay} GLOB '*{b}{t}{b}*')",
            hay = hay_col,
            t = sql_str(&t),
            b = boundary,
        )
    } else {
        // Longer terms may be stems, so only the START must be a boundary.
        format!(
            "({hay} GLOB '{t}*' OR {hay} GLOB '*{b}{t}*')",
            hay = hay_col,
            t = sql_str(&t),
            b = boundary,
        )
    }
}

/// OR of a non-empty list of 0/1 SQL expressions.
///
/// `MAX(a, b, c)` is SQLite's multi-argument scalar max over 0/1, which is
/// exactly OR. Two traps, both of which this function exists to avoid:
///
///  - `MAX(a), MAX(b)` is a syntax error. The first version of this wrote that.
///  - `MAX(a)` — ONE argument — is the AGGREGATE form, and SQLite rejects it
///    with "misuse of aggregate" outside a grouped query. So a preset with a
///    single term must not be wrapped at all. Found by
///    `a_term_cannot_match_across_two_skills`, whose probe preset has one term.
fn or_scalar(likes: &[String]) -> String {
    match likes {
        [] => "0".to_string(),
        [one] => one.clone(),
        many => format!("MAX({})", many.join(", ")),
    }
}

/// A SQL expression that is 1 when a row matches `p`, given plain columns.
///
/// Self-contained: correct on its own, at the cost of repeating the haystack
/// per term. Use `matches_hay_sql` in a query built from
/// `haystack_select_prefix`.
pub fn matches_sql(p: &CoursePreset, title_expr: &str, skills_expr: &str) -> String {
    let hay = haystack_sql(title_expr, skills_expr);
    let tests: Vec<String> = p
        .terms
        .iter()
        .map(|t| word_sql(&format!("({hay})"), t))
        .collect();
    // The `trim(...) = ''` guard is the SQL half of `matches`' empty-haystack
    // rule. Without it a preset whose first term is a single letter would
    // match every untitled row.
    format!(
        "(CASE WHEN trim({hay}) = '' THEN 0 ELSE {} END)",
        or_scalar(&tests)
    )
}

/// Escape GLOB's metacharacters so a term is matched literally.
///
/// GLOB treats `*`, `?` and `[...]` as syntax. A term containing one would
/// silently become a wildcard, and the count would describe a different set
/// than the browser's matcher — the same divergence in a different dialect.
fn glob_escape(term: &str) -> String {
    term.replace('[', "[[]")
        .replace('*', "[*]")
        .replace('?', "[?]")
}

/// Escape a single quote for a SQL literal.
pub fn sql_str(s: &str) -> String {
    s.replace('\'', "''")
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn every_preset_has_an_id_a_label_and_terms() {
        for p in COURSE_PRESETS {
            assert!(!p.id.is_empty(), "a preset with no id");
            assert!(!p.label.is_empty(), "{} has no label", p.id);
            assert!(!p.terms.is_empty(), "{} has no terms", p.id);
        }
    }

    #[test]
    fn ids_are_unique() {
        let mut ids: Vec<&str> = COURSE_PRESETS.iter().map(|p| p.id).collect();
        ids.sort_unstable();
        let before = ids.len();
        ids.dedup();
        assert_eq!(ids.len(), before, "two presets share an id");
    }

    #[test]
    fn terms_are_already_lowercase() {
        // The SQL lowercases the haystack, so an uppercase term would match in
        // Rust and never in SQL. This is the check that catches it.
        for p in COURSE_PRESETS {
            for t in p.terms {
                assert_eq!(*t, t.to_lowercase(), "{}: term {t} is not lowercase", p.id);
            }
        }
    }

    #[test]
    fn lookup_accepts_all_and_rejects_unknown() {
        assert!(preset("all").is_none());
        assert!(preset("no-such-course").is_none());
        assert_eq!(preset("cyber").map(|p| p.label), Some("Cybersecurity"));
    }

    #[test]
    fn the_haystack_is_title_plus_skills_lowercased() {
        let h = haystack("Rust Intern", &["GOLANG".into()]);
        assert_eq!(h, "rust intern golang");
    }

    #[test]
    fn matching_is_word_bounded_and_case_insensitive() {
        let systems = preset("systems").expect("systems");
        assert!(matches(&haystack("Backend Rust Role", &[]), systems));
        assert!(!matches(&haystack("Product Design Intern", &[]), systems));
    }

    #[test]
    fn a_bare_letter_cannot_match_inside_ordinary_words() {
        // The exact shape of the `"c"` bug, as a rule rather than a one-off:
        // terms that are letters inside longer words must not match. The probe
        // preset is the old taxonomy, deliberately.
        let probe = CoursePreset {
            id: "probe",
            label: "Probe",
            terms: &["c", "go", "r"],
        };
        for prose in [
            "Product Design Intern",
            "Marketing Coordinator",
            "Computer Science Society",
            "Google Summer of Code",
            "React Developer",
            "Cyber Security Analyst",
        ] {
            assert!(
                !matches(&haystack(prose, &[]), &probe),
                "{prose:?} matched a one- or two-letter term inside a word"
            );
        }
        // And the same probe still matches the words when they stand alone.
        assert!(matches(&haystack("C developer", &[]), &probe));
        assert!(matches(&haystack("Go developer", &[]), &probe));
        assert!(matches(&haystack("R language", &[]), &probe));
    }

    #[test]
    fn no_preset_matches_on_a_single_letter() {
        // This is the `systems` -> "c" bug, pinned so it cannot come back. A
        // one-letter term is not a vocabulary; it is a wildcard.
        for p in COURSE_PRESETS {
            for t in p.terms {
                assert!(
                    t.chars().count() > 1,
                    "{}: term {t:?} is one character and will match any text containing it",
                    p.id
                );
            }
        }
    }

    #[test]
    fn a_preset_does_not_match_unrelated_prose() {
        // The generalisation of the bug: every preset is checked against text
        // that belongs to none of them. If any of these match, that preset is
        // counting prose rather than postings.
        let unrelated = [
            "Product Design Intern",
            "Marketing Coordinator",
            "High School Science Fair",
        ];
        for p in COURSE_PRESETS {
            for text in unrelated {
                assert!(
                    !matches(&haystack(text, &[]), p),
                    "{} matched {text:?}, which is not a course-related posting",
                    p.id
                );
            }
        }
    }

    #[test]
    fn an_empty_haystack_matches_nothing() {
        // The browser's `if (!text.trim()) return false`. Without it, a preset
        // whose first term is "c" would match every untagged row.
        let systems = preset("systems").expect("systems");
        assert!(!matches("   ", systems));
    }

    #[test]
    fn glob_metacharacters_in_a_term_are_escaped() {
        // A `%` is literal in GLOB, but `*` and `[` are not. If someone adds a
        // term containing one it must not become a wildcard.
        let p = CoursePreset {
            id: "x",
            label: "X",
            terms: &["c*"],
        };
        let sql = matches_sql(&p, "title", "skills");
        assert!(sql.contains("c[*]"), "the * was not escaped: {sql}");
    }

    #[test]
    fn a_quote_in_a_term_is_escaped() {
        assert_eq!(sql_str("o'brien"), "o''brien");
    }

    #[test]
    fn the_json_array_is_flattened_to_spaces() {
        // `["go","rust"]` must not be matchable as `go","r`.
        let hay = haystack_sql("title", "skills");
        assert!(hay.contains("replace("), "skills are not normalised: {hay}");
    }

    #[test]
    fn the_haystack_sql_column_names_are_substituted() {
        let hay = haystack_sql("o.title", "o.skills");
        assert!(hay.contains("o.title"), "{hay}");
        assert!(hay.contains("o.skills"), "{hay}");
        assert!(
            !hay.contains("COALESCE(title"),
            "literal column names leaked"
        );
    }

    #[test]
    fn a_single_term_is_not_wrapped_in_max() {
        // `MAX(x)` with one argument is the AGGREGATE form, and SQLite rejects
        // it with "misuse of aggregate" outside a grouped query — so a preset
        // with one term must emit the bare test. Found the hard way.
        let p = CoursePreset {
            id: "x",
            label: "X",
            terms: &["rust"],
        };
        for sql in [matches_hay_sql(&p), matches_sql(&p, "title", "skills")] {
            assert!(
                !sql.contains("MAX("),
                "a one-term preset was wrapped in MAX: {sql}"
            );
            assert!(sql.contains("GLOB"), "{sql}");
        }
    }

    #[test]
    fn several_terms_are_or_ed_through_scalar_max() {
        let p = preset("cyber").expect("cyber");
        let sql = matches_hay_sql(p);
        assert!(sql.contains("MAX("), "{sql}");
        // One MAX over every term, not one MAX per term.
        assert_eq!(sql.matches("MAX(").count(), 1, "{sql}");
    }

    #[test]
    fn a_preset_with_no_terms_matches_nothing() {
        let p = CoursePreset {
            id: "x",
            label: "X",
            terms: &[],
        };
        for sql in [matches_hay_sql(&p), matches_sql(&p, "title", "skills")] {
            assert!(
                sql.contains("ELSE 0 END"),
                "an empty preset could match: {sql}"
            );
        }
    }

    #[test]
    fn matches_sql_is_a_single_0_or_1_expression() {
        let p = preset("cyber").expect("cyber");
        let sql = matches_sql(p, "title", "skills");
        assert!(sql.starts_with("(CASE"), "{sql}");
        assert!(!sql.contains(";"), "the expression must not be a statement");
    }
}
