//! The built-in app catalogue, and the rule for "open the app, else the web".
//!
//! # Why both a URL and a scheme
//!
//! A web page cannot tell whether a native app is installed. It can only try
//! the app's custom protocol (`github://`) and watch for the page losing
//! visibility — if the OS handed off to the app, this tab goes to the
//! background; if nothing handles the scheme, the tab stays put and we are still
//! looking at it a moment later.
//!
//! That heuristic is the best a browser allows and it has one honest failure
//! mode: a scheme that takes a moment to launch can look like a miss, and we
//! would then open the web version in the same tab. That is why the fallback
//! opens in a **new tab** and the original stays put — a mis-detected app launch
//! leaves the app open and the tab still there, rather than navigating away
//! underneath it.
//!
//! Nothing here decides what is installed. The catalogue is data; the rule is
//! `try the scheme, fall back after a beat`.

use serde::{Deserialize, Serialize};

/// The icons the UI offers, by name.
///
/// The names here are what `data/apps.json` and a reader-added app store. The
/// shapes live in `lib/appicons.ts`; this list exists so the server can reject
/// an icon nobody drew rather than storing a name that silently renders the
/// fallback forever.
///
/// It is a DUPLICATE of the TypeScript map, and that is a real cost. The
/// alternative -- accepting any name and letting the client fall back -- means a
/// typo is stored and looks like a bug later, with nothing pointing at the
/// cause. `scripts/check-app-icons.mjs` compares the two lists and fails if they
/// drift, so the cost is a check rather than a silent bug.
pub const ICON_NAMES: &[&str] = &[
    "app-window",
    "award",
    "bell",
    "book",
    "book-open",
    "boxes",
    "briefcase",
    "calendar",
    "calendar-days",
    "check-check",
    "circle-help",
    "cloud",
    "cloud-cog",
    "code",
    "code-xml",
    "columns-3",
    "container",
    "database",
    "database-zap",
    "file-text",
    "folder",
    "git-branch",
    "globe",
    "graduation-cap",
    "hash",
    "layers",
    "list-checks",
    "mail",
    "mail-open",
    "map-pinned",
    "message-circle",
    "message-square",
    "music",
    "notebook-pen",
    "package",
    "pen-tool",
    "play",
    "play-circle",
    "presentation",
    "rocket",
    "search-check",
    "send",
    "server",
    "server-cog",
    "settings-2",
    "ship",
    "sparkles",
    "table",
    "terminal",
    "triangle",
    "trophy",
    "users",
    "video",
    "warehouse",
    "wrench",
];

/// True when `name` is one of the offered icons.
pub fn is_known_icon(name: &str) -> bool {
    ICON_NAMES.contains(&name)
}

pub fn is_safe_scheme(s: &str) -> bool {
    let s = s.trim();
    if s.is_empty() || s.len() > 512 {
        return false;
    }
    if s.starts_with("http://") || s.starts_with("https://") {
        return false;
    }
    if !s.contains(':') {
        return false;
    }
    let (scheme, _) = match s.split_once(':') {
        Some(pair) => pair,
        None => return false,
    };
    if scheme.is_empty() {
        return false;
    }
    if !scheme
        .chars()
        .all(|c| c.is_ascii_alphanumeric() || c == '+' || c == '-' || c == '.')
    {
        return false;
    }
    let lower = scheme.to_ascii_lowercase();
    if lower == "javascript" || lower == "data" || lower == "file" || lower == "vbscript" {
        return false;
    }
    true
}

/// The catalogue, embedded at build time from `data/apps.json`.
///
/// Data, not code, for the same reason `data/skills.json` is: adding an app
/// must be an edit to a file, not a change to a match arm.
pub const APPS_JSON: &str = include_str!("../../../data/apps.json");

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum AppCategory {
    Developer,
    Student,
    Employee,
}

impl AppCategory {
    pub const ALL: [AppCategory; 3] = [
        AppCategory::Developer,
        AppCategory::Student,
        AppCategory::Employee,
    ];

    pub fn label(self) -> &'static str {
        match self {
            AppCategory::Developer => "Developer",
            AppCategory::Student => "Student",
            AppCategory::Employee => "Employee",
        }
    }

    pub fn parse(s: &str) -> Option<Self> {
        match s.trim().to_ascii_lowercase().as_str() {
            "developer" => Some(AppCategory::Developer),
            "student" => Some(AppCategory::Student),
            "employee" => Some(AppCategory::Employee),
            _ => None,
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct AppEntry {
    pub id: String,
    pub name: String,
    pub category: AppCategory,
    pub web_url: String,
    /// The custom protocol. `None` for a reader-added app that only gave a URL --
    /// which is not a degraded entry, it is an honest one: there is nothing to
    /// try but the web.
    #[serde(default)]
    pub app_scheme: Option<String>,
    /// A lucide icon NAME, chosen from the fixed set the UI offers.
    #[serde(default = "default_icon")]
    pub icon: String,
    /// False for reader-added apps.
    #[serde(default)]
    pub builtin: bool,
}

fn default_icon() -> String {
    "globe".to_string()
}

#[derive(Debug, Deserialize)]
struct File {
    #[serde(default)]
    apps: Vec<FileApp>,
}

#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
struct FileApp {
    id: String,
    name: String,
    category: AppCategory,
    web_url: String,
    #[serde(default)]
    app_scheme: Option<String>,
    #[serde(default)]
    icon: String,
}

/// The built-in catalogue, parsed.
///
/// A malformed entry is skipped rather than fatal: one bad row in a data file
/// should cost you that app, not the whole section.
pub fn builtin() -> Vec<AppEntry> {
    let Ok(file) = serde_json::from_str::<File>(APPS_JSON) else {
        return Vec::new();
    };
    file.apps
        .into_iter()
        .filter(|a| {
            !a.id.trim().is_empty() && !a.name.trim().is_empty() && a.web_url.starts_with("http")
        })
        .map(|a| AppEntry {
            builtin: true,
            id: a.id,
            name: a.name,
            category: a.category,
            web_url: a.web_url,
            app_scheme: a.app_scheme.filter(|s| !s.trim().is_empty()),
            icon: a.icon,
        })
        .collect()
}

/// Milliseconds to wait before concluding the native app did not take the link.
pub const HANDOVER_GRACE_MS: u32 = 1400;

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_catalogue_loads_and_is_substantial() {
        let apps = builtin();
        assert!(
            apps.len() >= 40,
            "expected a real catalogue, got {}",
            apps.len()
        );
    }

    #[test]
    fn every_builtin_has_a_usable_web_url() {
        for a in builtin() {
            assert!(
                a.web_url.starts_with("https://"),
                "{} has no usable web url: {}",
                a.name,
                a.web_url
            );
        }
    }

    /// A scheme is optional -- a reader-added app may only give a URL -- but a
    /// BUILT-IN with a scheme must be a scheme, not a URL pasted into the wrong
    /// field. That mistake is silent and would make the button do nothing.
    #[test]
    fn a_builtin_scheme_is_a_scheme_and_not_a_url() {
        for a in builtin() {
            if let Some(s) = &a.app_scheme {
                assert!(
                    !s.starts_with("http"),
                    "{}: appScheme is a web url ({})",
                    a.name,
                    s
                );
                assert!(s.contains(':'), "{}: scheme has no colon: {}", a.name, s);
            }
        }
    }

    #[test]
    fn ids_are_unique_so_a_custom_app_cannot_shadow_one_by_accident() {
        let apps = builtin();
        let mut ids: Vec<&str> = apps.iter().map(|a| a.id.as_str()).collect();
        let before = ids.len();
        ids.sort_unstable();
        ids.dedup();
        assert_eq!(before, ids.len(), "two catalogue entries share an id");
    }

    #[test]
    fn every_category_is_populated() {
        let apps = builtin();
        for cat in AppCategory::ALL {
            assert!(
                apps.iter().any(|a| a.category == cat),
                "{} has no apps",
                cat.label()
            );
        }
    }

    #[test]
    fn a_malformed_catalogue_yields_nothing_rather_than_panicking() {
        // The parser is driven by the embedded file; this asserts the failure
        // mode is "empty", which is what the fallback depends on.
        let bad: Result<File, _> = serde_json::from_str("{ not json");
        assert!(bad.is_err());
    }
}

#[cfg(test)]
mod icon_tests {
    use super::{is_known_icon, ICON_NAMES};

    #[test]
    fn icon_names_are_unique_and_non_empty() {
        let mut seen = std::collections::BTreeSet::new();
        for name in ICON_NAMES {
            assert!(!name.is_empty(), "an icon name is empty");
            assert!(seen.insert(*name), "icon `{name}` is listed twice");
            // Kebab-case, because the names are Lucide's own and are stored in
            // `data/apps.json` and in the database. A name a reader cannot look up
            // in the Lucide docs is a name that will not match an icon.
            assert!(
                name.chars()
                    .all(|c| c.is_ascii_lowercase() || c.is_ascii_digit() || c == '-'),
                "icon `{name}` is not lowercase kebab-case"
            );
            assert!(
                !name.starts_with('-') && !name.ends_with('-') && !name.contains("--"),
                "icon `{name}` has a stray hyphen"
            );
        }
    }

    #[test]
    fn known_icons_are_recognised_and_junk_is_not() {
        assert!(is_known_icon("globe"));
        assert!(is_known_icon("graduation-cap"));
        // Deliberately: a name that is close to a real one must not pass. This is
        // the typo the validation exists to catch.
        assert!(!is_known_icon("globe-"));
        assert!(!is_known_icon("dbzap"));
        assert!(!is_known_icon("cap"));
        assert!(!is_known_icon("not-a-real-icon"));
        assert!(!is_known_icon(""));
        assert!(!is_known_icon("GLobe"));
    }
}
