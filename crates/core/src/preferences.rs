//! F5: server-owned preferences.
//!
//! One object, stored as a single row, with the JSON columns validated here
//! rather than trusted because it came from the client's own storage. The client
//! is not hostile, but localStorage is editable by anyone with the app open, and
//! a 4 MB string in a column that later renders into a style block is worth
//! refusing at the boundary.

use serde::{Deserialize, Serialize};
use utoipa::ToSchema;

/// Size ceilings. Chosen to be far above any real theme or saved view, and far
/// below anything that could make the API slow or the database unpleasant.
///
/// Not expressed as a single "max request body" alone: the interesting limit is
/// per-field, because a legitimate 20 KB dashboard view and a legitimate 2 KB
/// theme should not share a budget.
pub const MAX_CUSTOM_THEMES: usize = 24;
pub const MAX_CUSTOM_THEME_BYTES: usize = 24 * 1024;
pub const MAX_DASHBOARD_VIEWS: usize = 50;
pub const MAX_DASHBOARD_VIEW_BYTES: usize = 64 * 1024;
pub const MAX_SIDEBAR_CONFIG_BYTES: usize = 16 * 1024;
pub const MAX_LABEL_CHARS: usize = 80;

/// Motion preference (PRD 5.4). Server-owned so the OS setting and
/// `prefers-reduced-motion` cannot disagree.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, ToSchema)]
#[serde(rename_all = "lowercase")]
pub enum Motion {
    Full,
    Reduced,
    None,
}

impl Motion {
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Full => "full",
            Self::Reduced => "reduced",
            Self::None => "none",
        }
    }

    pub fn parse(s: &str) -> Option<Self> {
        match s {
            "full" => Some(Self::Full),
            "reduced" => Some(Self::Reduced),
            "none" => Some(Self::None),
            _ => None,
        }
    }
}

/// Light/dark preference (F2), independent of the palette.
///
/// `System` follows the OS via `prefers-color-scheme`, the same way the motion
/// axis follows `prefers-reduced-motion`: one rule for both, so a reader who
/// sets something at the OS level is not overridden by an app default.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, ToSchema)]
#[serde(rename_all = "lowercase")]
pub enum ColorMode {
    Light,
    Dark,
    System,
}

impl ColorMode {
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Light => "light",
            Self::Dark => "dark",
            Self::System => "system",
        }
    }

    pub fn parse(s: &str) -> Option<Self> {
        match s {
            "light" => Some(Self::Light),
            "dark" => Some(Self::Dark),
            "system" => Some(Self::System),
            _ => None,
        }
    }
}

/// A user-supplied theme.
#[derive(Debug, Clone, Serialize, Deserialize, ToSchema)]
#[serde(rename_all = "camelCase")]
pub struct CustomTheme {
    pub id: String,
    /// CSS custom-property map, e.g. `{"--bg": "#101014"}`.
    pub tokens: serde_json::Map<String, serde_json::Value>,
}

/// A saved dashboard view.
#[derive(Debug, Clone, Serialize, Deserialize, ToSchema)]
#[serde(rename_all = "camelCase")]
pub struct DashboardView {
    pub id: String,
    pub label: String,
    /// Opaque filter object passed back to the feed by the client.
    #[serde(default, skip_serializing_if = "serde_json::Map::is_empty")]
    pub filters: serde_json::Map<String, serde_json::Value>,
}

/// The full preferences object as stored and returned (API_CONTRACT §5).
#[derive(Debug, Clone, Serialize, Deserialize, ToSchema)]
#[serde(rename_all = "camelCase")]
pub struct Preferences {
    pub user_id: String,
    pub schema_version: i64,
    pub template: String,
    /// A concrete theme (`ember`, `ocean`, `orchid`, `daylight`), a custom theme
    /// id, or `system`.
    pub theme_id: String,
    pub custom_themes: Vec<CustomTheme>,
    pub dashboard_views: Vec<DashboardView>,
    /// Always serialised, including as `null`.
    ///
    /// A `skip_serializing_if` here would make "no active view" and "this server
    /// does not know about active views" indistinguishable to the client, and the
    /// contract shows the key explicitly. `null` is the honest answer for both
    /// "nothing selected" and "cleared".
    pub active_view: Option<String>,
    pub sidebar_config: serde_json::Map<String, serde_json::Value>,
    pub motion: Motion,
    /// `None` means "never chosen", which is not the same as "light": the client
    /// keeps its own default when the server has no answer, and conflating the
    /// two would reset a reader's choice on every load.
    pub color_mode: Option<ColorMode>,
    /// `#rrggbb`. Optional for the same reason as `color_mode`.
    pub accent: Option<String>,
    /// Updates-page auto-update toggle. Serialised so every reader sees
    /// one value; `#[serde(default)]` keeps pre-toggle JSON readable.
    #[serde(default)]
    pub auto_update: bool,
    /// Notification channel settings (Settings → Notifications).
    /// Stored sealed at rest (see `notification_settings` column); the
    /// API only ever returns configured/empty state, never values.
    #[serde(default, skip_serializing)]
    pub notification_settings: Option<String>,
    /// Cloud backup settings (Settings → Backup). Sealed like the
    /// notification blob for the same reason: it holds a Google refresh
    /// token. Never serialised; `/settings/backup` answers derived
    /// state only.
    #[serde(default, skip_serializing)]
    pub backup_settings: Option<String>,
}

/// A partial update. Every field optional; `None` means "leave it alone".
///
/// `schema_version` is `Option<i64>` rather than being dropped, because the
/// client sends it and a *lower* version must be rejected rather than ignored.
#[derive(Debug, Clone, Default, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct PreferencesPatch {
    pub schema_version: Option<i64>,
    pub template: Option<String>,
    pub theme_id: Option<String>,
    pub custom_themes: Option<Vec<CustomTheme>>,
    pub dashboard_views: Option<Vec<DashboardView>>,
    #[serde(default, deserialize_with = "crate::validate::double_option")]
    pub active_view: Option<Option<String>>,
    pub sidebar_config: Option<serde_json::Map<String, serde_json::Value>>,
    pub motion: Option<Motion>,
    /// Added in migration 0012, and the spelling is the interesting part.
    ///
    /// The client had been sending `color_mode` (snake_case) since the
    /// appearance panel shipped, while this struct -- like every other field in
    /// it -- declares camelCase. With `deny_unknown_fields` that meant every
    /// save carrying the field was rejected 422 and the client's own "a failed
    /// fetch is not an error state" silently turned it into a cache-only
    /// preference. So the field accepts BOTH spellings: the contract's camelCase
    /// and the snake_case a shipped client actually sends. An alias is the
    /// honest answer here; a rename would keep refusing the existing client,
    /// and the response keeps the contract's spelling for consistency with every
    /// other key in it.
    #[serde(
        default,
        rename = "color_mode",
        alias = "colorMode",
        deserialize_with = "crate::validate::double_option"
    )]
    pub color_mode: Option<Option<ColorMode>>,
    #[serde(default)]
    pub auto_update: Option<bool>,
    /// Sealed JSON blob for notification channels; write-only from the
    /// client (sealed server-side). `Some("")` clears it.
    #[serde(default)]
    pub notification_settings: Option<String>,
    /// Sealed JSON blob for cloud backup settings; same contract as
    /// `notification_settings`. Only ever written by the backup routes.
    #[serde(default)]
    pub backup_settings: Option<String>,
    #[serde(
        default,
        rename = "accent",
        alias = "accent",
        deserialize_with = "crate::validate::double_option"
    )]
    pub accent: Option<Option<String>>,
}

/// Is this a `#rrggbb` accent? The exact shape the CSS custom property needs,
/// so a value that cannot be used is refused here rather than in a style block.
pub fn is_accent_hex(value: &str) -> bool {
    let bytes = value.as_bytes();
    bytes.len() == 7 && bytes[0] == b'#' && bytes[1..].iter().all(|b| b.is_ascii_hexdigit())
}

/// The theme ids that exist without being defined by the user.
///
/// Checked in the API layer rather than in a SQL CHECK, because this list is the
/// one that grows when a theme is added and a CHECK would need its own migration
/// each time.
/// The theme ids the app ships. The four F2 additions (forest, sunset, mono,
/// rose) and the redesign's violet were missing from this list, which is not
/// cosmetic: the picker writes the id to preferences and a validate step that
/// does not know it answers 422. Read from `lib/theme.ts` rather than trusting
/// either side alone — a test asserts the two agree, because a dropdown option
/// the backend rejects is a dead option.
pub const BUILT_IN_THEMES: [&str; 10] = [
    "violet", "ember", "ocean", "orchid", "daylight", "forest", "sunset", "mono", "rose",
    // `system` resolves to a concrete theme at read time, so it is always valid.
    "system",
];

/// Rejects a value that is not a built-in theme and not a defined custom theme.
///
/// `system` resolves to a concrete theme at read time, so it is always valid.
/// An unknown id is refused rather than passed through: a dangling `theme_id`
/// leaves the client with no way to render anything, and refusing at PUT is
/// where the user can still be told which id was wrong.
pub fn validate_theme_id(theme_id: &str, custom: &[CustomTheme]) -> Result<(), String> {
    if BUILT_IN_THEMES.contains(&theme_id) || custom.iter().any(|t| t.id == theme_id) {
        return Ok(());
    }
    Err(format!(
        "`{theme_id}` is not a theme; expected one of {} or a custom theme id",
        BUILT_IN_THEMES.join(", ")
    ))
}

/// Validates the free-form JSON blobs and the bounded arrays.
///
/// Returns the offending key so the API can answer `422` naming it, which is what
/// the contract promises.
pub fn validate_patch(patch: &PreferencesPatch) -> Result<(), (&'static str, String)> {
    if let Some(v) = patch.schema_version {
        if v < 1 {
            return Err(("schema_version", format!("must be 1 or higher, got {v}")));
        }
    }

    if let Some(t) = &patch.template {
        if t.trim().is_empty() {
            return Err(("template", "must not be blank".into()));
        }
        if t.len() > MAX_LABEL_CHARS {
            return Err((
                "template",
                format!("must be at most {MAX_LABEL_CHARS} characters"),
            ));
        }
    }

    if let Some(Some(accent)) = &patch.accent {
        if !is_accent_hex(accent) {
            return Err(("accent", format!("`{accent}` is not a #rrggbb colour")));
        }
    }

    if let Some(list) = &patch.custom_themes {
        if list.len() > MAX_CUSTOM_THEMES {
            return Err((
                "custom_themes",
                format!("at most {MAX_CUSTOM_THEMES} themes, got {}", list.len()),
            ));
        }
        let mut seen = std::collections::BTreeSet::new();
        for theme in list {
            if theme.id.trim().is_empty() {
                return Err(("custom_themes", "a theme id must not be blank".into()));
            }
            if !seen.insert(&theme.id) {
                return Err((
                    "custom_themes",
                    format!("duplicate theme id `{}`", theme.id),
                ));
            }
            let bytes = serde_json::to_vec(theme).map(|v| v.len()).unwrap_or(0);
            if bytes > MAX_CUSTOM_THEME_BYTES {
                return Err((
                    "custom_themes",
                    format!(
                        "theme `{}` is {bytes} bytes; the limit is {MAX_CUSTOM_THEME_BYTES}",
                        theme.id
                    ),
                ));
            }
        }
    }

    if let Some(views) = &patch.dashboard_views {
        if views.len() > MAX_DASHBOARD_VIEWS {
            return Err((
                "dashboard_views",
                format!("at most {MAX_DASHBOARD_VIEWS} views, got {}", views.len()),
            ));
        }
        let mut seen = std::collections::BTreeSet::new();
        for view in views {
            if view.id.trim().is_empty() {
                return Err(("dashboard_views", "a view id must not be blank".into()));
            }
            if !seen.insert(&view.id) {
                return Err((
                    "dashboard_views",
                    format!("duplicate view id `{}`", view.id),
                ));
            }
            if view.label.chars().count() > MAX_LABEL_CHARS {
                return Err((
                    "dashboard_views",
                    format!("label for `{}` is too long", view.id),
                ));
            }
            let bytes = serde_json::to_vec(view).map(|v| v.len()).unwrap_or(0);
            if bytes > MAX_DASHBOARD_VIEW_BYTES {
                return Err((
                    "dashboard_views",
                    format!(
                        "view `{}` is {bytes} bytes; the limit is {MAX_DASHBOARD_VIEW_BYTES}",
                        view.id
                    ),
                ));
            }
        }
    }

    // `active_view` is checked against the *new* view list when both are sent,
    // and against the stored list otherwise. A pointer to a view that does not
    // exist is the kind of thing that is invisible until the dashboard renders
    // blank.
    if let Some(Some(active)) = &patch.active_view {
        if let Some(views) = &patch.dashboard_views {
            if !active.is_empty() && !views.iter().any(|v| &v.id == active) {
                return Err((
                    "active_view",
                    format!("`{active}` is not among the supplied dashboard_views"),
                ));
            }
        }
    }

    if let Some(cfg) = &patch.sidebar_config {
        let bytes = serde_json::to_vec(cfg).map(|v| v.len()).unwrap_or(0);
        if bytes > MAX_SIDEBAR_CONFIG_BYTES {
            return Err((
                "sidebar_config",
                format!("is {bytes} bytes; the limit is {MAX_SIDEBAR_CONFIG_BYTES}"),
            ));
        }
    }

    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn theme(id: &str) -> CustomTheme {
        let mut tokens = serde_json::Map::new();
        tokens.insert("--bg".into(), serde_json::json!("#101014"));
        CustomTheme {
            id: id.into(),
            tokens,
        }
    }

    #[test]
    fn a_blank_template_is_refused() {
        let p = PreferencesPatch {
            template: Some("   ".into()),
            ..Default::default()
        };
        let (key, _) = validate_patch(&p).expect_err("must refuse");
        assert_eq!(key, "template");
    }

    #[test]
    fn a_zero_schema_version_is_refused() {
        let p = PreferencesPatch {
            schema_version: Some(0),
            ..Default::default()
        };
        let (key, _) = validate_patch(&p).expect_err("must refuse");
        assert_eq!(key, "schema_version");
    }

    #[test]
    fn too_many_themes_are_refused() {
        let p = PreferencesPatch {
            custom_themes: Some(
                (0..=MAX_CUSTOM_THEMES)
                    .map(|i| theme(&format!("t{i}")))
                    .collect(),
            ),
            ..Default::default()
        };
        let (key, _) = validate_patch(&p).expect_err("must refuse");
        assert_eq!(key, "custom_themes");
    }

    #[test]
    fn a_duplicate_theme_id_is_refused() {
        let p = PreferencesPatch {
            custom_themes: Some(vec![theme("dup"), theme("dup")]),
            ..Default::default()
        };
        let (key, detail) = validate_patch(&p).expect_err("must refuse");
        assert_eq!(key, "custom_themes");
        assert!(detail.contains("duplicate"), "{detail}");
    }

    #[test]
    fn an_oversized_sidebar_config_is_refused() {
        let mut cfg = serde_json::Map::new();
        cfg.insert(
            "blob".into(),
            serde_json::json!("x".repeat(MAX_SIDEBAR_CONFIG_BYTES + 1)),
        );
        let p = PreferencesPatch {
            sidebar_config: Some(cfg),
            ..Default::default()
        };
        let (key, _) = validate_patch(&p).expect_err("must refuse");
        assert_eq!(key, "sidebar_config");
    }

    #[test]
    fn an_active_view_outside_the_supplied_list_is_refused() {
        let p = PreferencesPatch {
            dashboard_views: Some(vec![DashboardView {
                id: "v1".into(),
                label: "One".into(),
                filters: Default::default(),
            }]),
            active_view: Some(Some("v2".into())),
            ..Default::default()
        };
        let (key, _) = validate_patch(&p).expect_err("must refuse");
        assert_eq!(key, "active_view");
    }

    #[test]
    fn an_active_view_inside_the_supplied_list_is_accepted() {
        let p = PreferencesPatch {
            dashboard_views: Some(vec![DashboardView {
                id: "v1".into(),
                label: "One".into(),
                filters: Default::default(),
            }]),
            active_view: Some(Some("v1".into())),
            ..Default::default()
        };
        assert!(validate_patch(&p).is_ok());
    }

    #[test]
    fn clearing_the_active_view_is_allowed() {
        // `null` is a real instruction -- show nothing -- and must not be
        // confused with "field absent".
        let p = PreferencesPatch {
            active_view: Some(None),
            ..Default::default()
        };
        assert!(validate_patch(&p).is_ok());
    }

    #[test]
    fn motion_round_trips_through_its_string_form() {
        for (text, want) in [
            ("full", Motion::Full),
            ("reduced", Motion::Reduced),
            ("none", Motion::None),
        ] {
            assert_eq!(Motion::parse(text), Some(want), "{text}");
        }
        assert_eq!(Motion::parse("partial"), None);
    }

    #[test]
    fn a_built_in_theme_is_valid_and_a_dangling_one_is_not() {
        assert!(validate_theme_id("ember", &[]).is_ok());
        assert!(validate_theme_id("system", &[]).is_ok());
        assert!(validate_theme_id("mine", &[theme("mine")]).is_ok());
        let err = validate_theme_id("nope", &[]).expect_err("must refuse");
        assert!(err.contains("nope"), "{err}");
    }
}

#[cfg(test)]
mod theme_list_agreement {
    use super::{validate_theme_id, BUILT_IN_THEMES};

    /// The picker's ids, as the frontend declares them in `lib/theme.ts`. Read
    /// here as a literal because a Rust test importing the TypeScript source
    /// would be a build dependency; the check that keeps the two honest is
    /// `scripts/check-theme-list.mjs`, which parses the real file and fails the
    /// build on a difference.
    const FRONTEND_THEMES: &[&str] = &[
        "violet", "ember", "ocean", "orchid", "daylight", "forest", "sunset", "mono", "rose",
        "system",
    ];

    #[test]
    fn every_picker_option_is_a_theme_the_backend_accepts() {
        for id in FRONTEND_THEMES {
            assert!(
                BUILT_IN_THEMES.contains(id),
                "`{id}` is offered by the picker but refused by the backend"
            );
            assert!(
                validate_theme_id(id, &[]).is_ok(),
                "`{id}` is offered by the picker but rejected by validation"
            );
        }
    }

    #[test]
    fn the_lists_are_the_same_length_so_nothing_is_missing() {
        assert_eq!(
            BUILT_IN_THEMES.len(),
            FRONTEND_THEMES.len(),
            "the two theme lists have drifted: backend {:?} vs frontend {:?}",
            BUILT_IN_THEMES,
            FRONTEND_THEMES
        );
    }
}
