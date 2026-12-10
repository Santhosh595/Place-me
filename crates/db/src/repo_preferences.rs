//! F5: preferences storage.
//!
//! One row, read-modify-write. The default row is materialised on first read
//! rather than seeded by migration, so a fresh install and an install that was
//! migrated from an older schema both take the same path.

use place_me_core::dates::to_wire;
use place_me_core::preferences::{
    validate_patch, validate_theme_id, CustomTheme, DashboardView, Motion, Preferences,
    PreferencesPatch,
};
use sqlx::sqlite::SqliteRow;

use crate::error::{DbError, Result};
use crate::row::{int, opt_string, string};
use place_me_core::preferences::ColorMode;

/// The single profile's id, fixed so it is stable across installs and can be
/// referenced in the contract without a lookup. Matches the migration default.
pub const USER_ID: &str = "72f9a295-4cbc-4299-919a-8d37aee4c416";

pub struct SqlitePreferencesRepo {
    pool: sqlx::SqlitePool,
}

impl SqlitePreferencesRepo {
    /// Persisted auto-update toggle (Updates page). Default off.
    pub async fn auto_update(&self) -> Result<bool> {
        let row = sqlx::query("SELECT auto_update FROM user_preferences WHERE user_id = ?")
            .bind(USER_ID)
            .fetch_optional(&self.pool)
            .await?;
        Ok(row.map(|r| int(&r, "auto_update") != 0).unwrap_or(false))
    }

    pub async fn set_auto_update(&self, enabled: bool) -> Result<()> {
        // Row is materialised on first read; insert-or-update keeps this
        // callable before any preferences read has happened.
        let now = to_wire(chrono::Utc::now());
        sqlx::query(
            "INSERT INTO user_preferences (user_id, auto_update, created_at, updated_at)
             VALUES (?, ?, ?, ?)
             ON CONFLICT(user_id) DO UPDATE SET
                 auto_update = excluded.auto_update, updated_at = excluded.updated_at",
        )
        .bind(USER_ID)
        .bind(i64::from(enabled))
        .bind(&now)
        .bind(&now)
        .execute(&self.pool)
        .await?;
        Ok(())
    }

    /// The sealed cloud-backup blob (raw stored string), if configured.
    /// Read-modify-write of the *decoded* settings happens in the API
    /// layer, which owns the sealing key; this is the stored form.
    pub async fn backup_settings_sealed(&self) -> Result<Option<String>> {
        let row = sqlx::query("SELECT backup_settings FROM user_preferences WHERE user_id = ?")
            .bind(USER_ID)
            .fetch_optional(&self.pool)
            .await?;
        Ok(row.and_then(|r| opt_string(&r, "backup_settings")))
    }

    /// Persists the sealed cloud-backup blob. `None` clears it (the
    /// disconnect path). Goes through `update` so the read-modify-write
    /// stays in one transaction and `updated_at` moves with it.
    pub async fn set_backup_settings_sealed(&self, sealed: Option<&str>) -> Result<()> {
        self.update(&PreferencesPatch {
            backup_settings: Some(sealed.unwrap_or("").to_string()),
            ..Default::default()
        })
        .await?;
        Ok(())
    }

    pub fn new(pool: sqlx::SqlitePool) -> Self {
        Self { pool }
    }

    /// Reads the preferences row, creating it with defaults if absent.
    ///
    /// Creating on read rather than migrating in a default row: a migration that
    /// inserts data has to be careful about `ON CONFLICT` against an existing
    /// install, and this is one fewer thing the schema has to be right about.
    pub async fn get(&self) -> Result<Preferences> {
        let row = sqlx::query(
            "SELECT user_id, schema_version, template, theme_id, custom_themes,
                    dashboard_views, active_view, sidebar_config, motion,
                    color_mode, accent, auto_update, notification_settings, backup_settings
               FROM user_preferences WHERE user_id = ?",
        )
        .bind(USER_ID)
        .fetch_optional(&self.pool)
        .await?;

        match row {
            Some(r) => Ok(map(&r)),
            None => {
                self.insert_default().await?;
                let r = sqlx::query(
                    "SELECT user_id, schema_version, template, theme_id, custom_themes,
                            dashboard_views, active_view, sidebar_config, motion,
                            color_mode, accent, auto_update, notification_settings, backup_settings
                       FROM user_preferences WHERE user_id = ?",
                )
                .bind(USER_ID)
                .fetch_one(&self.pool)
                .await?;
                Ok(map(&r))
            }
        }
    }

    async fn insert_default(&self) -> Result<()> {
        sqlx::query(
            "INSERT INTO user_preferences (user_id, created_at, updated_at)
             VALUES (?, ?, ?)
             ON CONFLICT (user_id) DO NOTHING",
        )
        .bind(USER_ID)
        .bind(to_wire(chrono::Utc::now()))
        .bind(to_wire(chrono::Utc::now()))
        .execute(&self.pool)
        .await?;
        Ok(())
    }

    /// Applies a partial update and returns the full stored object.
    ///
    /// Read-modify-write in one transaction so two concurrent PUTs cannot
    /// interleave into a half-merged row: the second waits, then re-reads.
    pub async fn update(&self, patch: &PreferencesPatch) -> Result<Preferences> {
        validate_patch(patch)
            .map_err(|(field, reason)| DbError::validation("preferences", field, &reason))?;

        let mut tx = self.pool.begin().await?;

        let row = sqlx::query(
            "SELECT user_id, schema_version, template, theme_id, custom_themes,
                    dashboard_views, active_view, sidebar_config, motion,
                    color_mode, accent, auto_update, notification_settings, backup_settings
               FROM user_preferences WHERE user_id = ?",
        )
        .bind(USER_ID)
        .fetch_optional(&mut *tx)
        .await?;

        let current = match row {
            Some(r) => map(&r),
            None => {
                sqlx::query(
                    "INSERT INTO user_preferences (user_id, created_at, updated_at)
                     VALUES (?, ?, ?) ON CONFLICT (user_id) DO NOTHING",
                )
                .bind(USER_ID)
                .bind(to_wire(chrono::Utc::now()))
                .bind(to_wire(chrono::Utc::now()))
                .execute(&mut *tx)
                .await?;
                default_preferences()
            }
        };

        // A client may send its version; a lower one means it is trying to write
        // with stale knowledge of the shape. Refusing is the only safe answer --
        // accepting would silently drop keys it still sends.
        if let Some(v) = patch.schema_version {
            if v < current.schema_version {
                return Err(DbError::validation(
                    "preferences",
                    "schema_version",
                    format!(
                        "client sent version {v}, server is at {}",
                        current.schema_version
                    ),
                ));
            }
        }

        let next_custom = patch
            .custom_themes
            .clone()
            .unwrap_or_else(|| current.custom_themes.clone());
        let next_views = patch
            .dashboard_views
            .clone()
            .unwrap_or_else(|| current.dashboard_views.clone());

        let next = Preferences {
            user_id: current.user_id.clone(),
            // Server-owned. A client can only confirm the current version, never
            // raise it; raising it is a migration that knows how to coerce.
            schema_version: current.schema_version,
            template: patch
                .template
                .clone()
                .unwrap_or_else(|| current.template.clone()),
            theme_id: patch
                .theme_id
                .clone()
                .unwrap_or_else(|| current.theme_id.clone()),
            custom_themes: next_custom.clone(),
            dashboard_views: next_views.clone(),
            active_view: match &patch.active_view {
                Some(v) => v.clone(),
                None => current.active_view.clone(),
            },
            sidebar_config: patch
                .sidebar_config
                .clone()
                .unwrap_or_else(|| current.sidebar_config.clone()),
            motion: patch.motion.unwrap_or(current.motion),
            // `Some(None)` is a deliberate clear, `None` is "leave it alone":
            // the double-option is the only shape that can say both.
            color_mode: match &patch.color_mode {
                Some(next) => *next,
                None => current.color_mode,
            },
            accent: match &patch.accent {
                Some(next) => next.clone(),
                None => current.accent.clone(),
            },
            auto_update: patch.auto_update.unwrap_or(current.auto_update),
            notification_settings: match &patch.notification_settings {
                Some(v) if v.trim().is_empty() => None,
                Some(v) => Some(v.clone()),
                None => current.notification_settings.clone(),
            },
            backup_settings: match &patch.backup_settings {
                Some(v) if v.trim().is_empty() => None,
                Some(v) => Some(v.clone()),
                None => current.backup_settings.clone(),
            },
        };

        // Checked against the *merged* custom themes, so a PUT that points at a
        // custom theme in the same request is accepted.
        validate_theme_id(&next.theme_id, &next.custom_themes)
            .map_err(|reason| DbError::validation("preferences", "theme_id", &reason))?;

        if let Some(active) = &next.active_view {
            if !active.is_empty() && !next.dashboard_views.iter().any(|v| &v.id == active) {
                return Err(DbError::validation(
                    "preferences",
                    "active_view",
                    format!("`{active}` is not among the stored dashboard_views"),
                ));
            }
        }

        sqlx::query(
            "INSERT INTO user_preferences (
                 user_id, schema_version, template, theme_id, custom_themes,
                 dashboard_views, active_view, sidebar_config, motion,
                 color_mode, accent, auto_update, notification_settings,
                 backup_settings, created_at, updated_at
             ) VALUES (?,?,?,?,?,?,?,?,?,?,?,?,?,?,?,?)
             ON CONFLICT (user_id) DO UPDATE SET
                 schema_version = excluded.schema_version,
                 template = excluded.template,
                 theme_id = excluded.theme_id,
                 custom_themes = excluded.custom_themes,
                 dashboard_views = excluded.dashboard_views,
                 active_view = excluded.active_view,
                 sidebar_config = excluded.sidebar_config,
                 motion = excluded.motion,
                 color_mode = excluded.color_mode,
                 accent = excluded.accent,
                 auto_update = excluded.auto_update,
                 notification_settings = excluded.notification_settings,
                 backup_settings = excluded.backup_settings,
                 updated_at = excluded.updated_at",
        )
        .bind(&next.user_id)
        .bind(next.schema_version)
        .bind(&next.template)
        .bind(&next.theme_id)
        .bind(encode(&next.custom_themes))
        .bind(encode(&next.dashboard_views))
        .bind(next.active_view.as_deref())
        .bind(encode(&next.sidebar_config))
        .bind(next.motion.as_str())
        .bind(next.color_mode.map(|m| m.as_str()))
        .bind(next.accent.as_deref())
        .bind(i64::from(next.auto_update))
        .bind(next.notification_settings.as_deref())
        .bind(next.backup_settings.as_deref())
        .bind(to_wire(chrono::Utc::now()))
        .bind(to_wire(chrono::Utc::now()))
        .execute(&mut *tx)
        .await?;

        tx.commit().await?;
        Ok(next)
    }
}

fn encode<T: serde::Serialize>(value: &T) -> String {
    // The columns are declared `json_valid`, so a failure here would be a bug
    // rather than bad input. Falling back to the empty container keeps the row
    // writable instead of turning a serialisation slip into a 500 on every PUT.
    serde_json::to_string(value).unwrap_or_else(|_| "[]".to_string())
}

fn decode_list<T: serde::de::DeserializeOwned>(row: &SqliteRow, col: &str) -> Vec<T> {
    let raw = string(row, col);
    serde_json::from_str(&raw).unwrap_or_default()
}

fn decode_object(row: &SqliteRow, col: &str) -> serde_json::Map<String, serde_json::Value> {
    let raw = string(row, col);
    serde_json::from_str(&raw).unwrap_or_default()
}

fn map(row: &SqliteRow) -> Preferences {
    Preferences {
        user_id: string(row, "user_id"),
        schema_version: int(row, "schema_version"),
        template: string(row, "template"),
        theme_id: string(row, "theme_id"),
        custom_themes: decode_list::<CustomTheme>(row, "custom_themes"),
        dashboard_views: decode_list::<DashboardView>(row, "dashboard_views"),
        active_view: opt_string(row, "active_view"),
        sidebar_config: decode_object(row, "sidebar_config"),
        // A stored value outside the closed set is impossible (the CHECK refuses
        // it), so the fallback is unreachable in practice and only stops a
        // hand-edited database from rendering an unstyled app.
        motion: Motion::parse(&string(row, "motion")).unwrap_or(Motion::Full),
        // Optional columns: `None` means the reader has never chosen, which is
        // the case for every row that predates migration 0012. That is a real
        // state to preserve, not a missing value to invent.
        color_mode: opt_string(row, "color_mode").and_then(|s| ColorMode::parse(&s)),
        accent: opt_string(row, "accent"),
        auto_update: int(row, "auto_update") != 0,
        notification_settings: opt_string(row, "notification_settings"),
        backup_settings: opt_string(row, "backup_settings"),
    }
}

fn default_preferences() -> Preferences {
    Preferences {
        user_id: USER_ID.to_string(),
        // No appearance choice yet, which is what the client falls back from.
        color_mode: None,
        accent: None,
        schema_version: 1,
        template: "default".to_string(),
        theme_id: "ember".to_string(),
        custom_themes: Vec::new(),
        dashboard_views: Vec::new(),
        active_view: None,
        sidebar_config: serde_json::Map::new(),
        motion: Motion::Full,
        auto_update: false,
        notification_settings: None,
        backup_settings: None,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::pool::open_in_memory;

    async fn repo() -> SqlitePreferencesRepo {
        SqlitePreferencesRepo::new(open_in_memory().await.expect("db"))
    }

    #[tokio::test]
    async fn a_fresh_install_reads_the_documented_defaults() {
        let r = repo().await;
        let p = r.get().await.expect("get");

        assert_eq!(p.user_id, USER_ID);
        assert_eq!(p.schema_version, 1);
        assert_eq!(p.template, "default");
        assert_eq!(p.theme_id, "ember");
        assert!(p.custom_themes.is_empty());
        assert!(p.dashboard_views.is_empty());
        assert!(p.active_view.is_none());
        assert_eq!(p.motion, Motion::Full);
    }

    #[tokio::test]
    async fn reading_twice_does_not_create_a_second_row() {
        let r = repo().await;
        r.get().await.expect("first");
        r.get().await.expect("second");
        let n: i64 = sqlx::query_scalar("SELECT COUNT(*) FROM user_preferences")
            .fetch_one(&r.pool)
            .await
            .expect("count");
        assert_eq!(n, 1, "one profile means one preferences row");
    }

    #[tokio::test]
    async fn a_partial_update_leaves_absent_fields_alone() {
        let r = repo().await;
        let updated = r
            .update(&PreferencesPatch {
                theme_id: Some("ocean".into()),
                ..Default::default()
            })
            .await
            .expect("update");

        assert_eq!(updated.theme_id, "ocean");
        assert_eq!(
            updated.template, "default",
            "untouched field keeps its value"
        );

        let reread = r.get().await.expect("get");
        assert_eq!(reread.theme_id, "ocean", "and the change was persisted");
    }

    #[tokio::test]
    async fn an_unknown_field_is_rejected_rather_than_silently_dropped() {
        // Silently dropping it would mean the client believes it stored something.
        let body = r#"{"themeId":"ocean","colour":"blue"}"#;
        let parsed = serde_json::from_str::<PreferencesPatch>(body);
        assert!(parsed.is_err(), "unknown keys must not be accepted");
    }

    #[tokio::test]
    async fn a_client_cannot_lower_the_schema_version() {
        let r = repo().await;
        // The row has to exist before it can be bumped -- `get()` is what
        // materialises it.
        r.get().await.expect("materialise the row");
        sqlx::query("UPDATE user_preferences SET schema_version = 2 WHERE user_id = ?")
            .bind(USER_ID)
            .execute(&r.pool)
            .await
            .expect("bump");

        let err = r
            .update(&PreferencesPatch {
                schema_version: Some(1),
                theme_id: Some("ocean".into()),
                ..Default::default()
            })
            .await
            .expect_err("must refuse a stale write");
        assert!(err.to_string().contains("schema_version"), "{err}");
    }

    #[tokio::test]
    async fn an_unknown_theme_id_is_refused() {
        let r = repo().await;
        let err = r
            .update(&PreferencesPatch {
                theme_id: Some("not-a-theme".into()),
                ..Default::default()
            })
            .await
            .expect_err("must refuse");
        assert!(err.to_string().contains("theme_id"), "{err}");
    }

    #[tokio::test]
    async fn a_custom_theme_can_be_created_and_selected_in_one_request() {
        let r = repo().await;
        let mut tokens = serde_json::Map::new();
        tokens.insert("--bg".into(), serde_json::json!("#123456"));

        let p = r
            .update(&PreferencesPatch {
                theme_id: Some("mine".into()),
                custom_themes: Some(vec![CustomTheme {
                    id: "mine".into(),
                    tokens,
                }]),
                ..Default::default()
            })
            .await
            .expect("update");

        assert_eq!(p.theme_id, "mine");
        assert_eq!(p.custom_themes.len(), 1);

        let reread = r.get().await.expect("get");
        assert_eq!(
            reread.custom_themes[0].id, "mine",
            "tokens survive a round trip"
        );
    }

    #[tokio::test]
    async fn a_dashboard_view_round_trips_and_active_view_is_checked() {
        let r = repo().await;
        let view = DashboardView {
            id: "remote".into(),
            label: "Remote only".into(),
            filters: serde_json::Map::from_iter([("remote".into(), serde_json::json!(true))]),
        };

        r.update(&PreferencesPatch {
            dashboard_views: Some(vec![view.clone()]),
            active_view: Some(Some("remote".into())),
            ..Default::default()
        })
        .await
        .expect("update");

        let p = r.get().await.expect("get");
        assert_eq!(p.dashboard_views.len(), 1);
        assert_eq!(
            p.dashboard_views[0].filters.get("remote"),
            Some(&serde_json::json!(true))
        );
        assert_eq!(p.active_view.as_deref(), Some("remote"));

        // Pointing at a view that does not exist would render a blank dashboard.
        let err = r
            .update(&PreferencesPatch {
                active_view: Some(Some("ghost".into())),
                ..Default::default()
            })
            .await
            .expect_err("must refuse a dangling active_view");
        assert!(err.to_string().contains("active_view"), "{err}");
    }

    #[tokio::test]
    async fn clearing_the_active_view_is_persisted() {
        let r = repo().await;
        let view = DashboardView {
            id: "v".into(),
            label: "V".into(),
            filters: Default::default(),
        };
        r.update(&PreferencesPatch {
            dashboard_views: Some(vec![view]),
            active_view: Some(Some("v".into())),
            ..Default::default()
        })
        .await
        .expect("set");

        r.update(&PreferencesPatch {
            active_view: Some(None),
            ..Default::default()
        })
        .await
        .expect("clear");

        assert!(r.get().await.expect("get").active_view.is_none());
    }

    #[tokio::test]
    async fn motion_is_stored_as_the_server_value() {
        let r = repo().await;
        r.update(&PreferencesPatch {
            motion: Some(Motion::Reduced),
            ..Default::default()
        })
        .await
        .expect("update");
        assert_eq!(r.get().await.expect("get").motion, Motion::Reduced);
    }

    #[tokio::test]
    async fn backup_settings_blob_round_trips_and_clears() {
        let r = repo().await;
        assert_eq!(
            r.backup_settings_sealed().await.expect("read"),
            None,
            "a fresh install has no backup settings"
        );

        r.set_backup_settings_sealed(Some("enc:v1:abc"))
            .await
            .expect("set");
        assert_eq!(
            r.backup_settings_sealed().await.expect("reread"),
            Some("enc:v1:abc".to_string())
        );
        // A normal preferences patch must not disturb the sealed blob.
        r.update(&PreferencesPatch {
            theme_id: Some("ocean".into()),
            ..Default::default()
        })
        .await
        .expect("patch");
        assert_eq!(
            r.backup_settings_sealed().await.expect("after patch"),
            Some("enc:v1:abc".to_string())
        );

        r.set_backup_settings_sealed(None).await.expect("clear");
        assert_eq!(r.backup_settings_sealed().await.expect("cleared"), None);
    }

    #[tokio::test]
    async fn an_oversized_custom_theme_is_refused_at_the_repository() {
        let r = repo().await;
        let mut tokens = serde_json::Map::new();
        tokens.insert(
            "--blob".into(),
            serde_json::json!("x".repeat(place_me_core::preferences::MAX_CUSTOM_THEME_BYTES)),
        );
        let err = r
            .update(&PreferencesPatch {
                custom_themes: Some(vec![CustomTheme {
                    id: "big".into(),
                    tokens,
                }]),
                ..Default::default()
            })
            .await
            .expect_err("must refuse");
        assert!(err.to_string().contains("custom_themes"), "{err}");
    }
}
