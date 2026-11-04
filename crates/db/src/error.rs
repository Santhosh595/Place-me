//! Database errors.

/// Everything that can go wrong below the HTTP layer.
#[derive(Debug, thiserror::Error)]
pub enum DbError {
    #[error("database configuration error: {0}")]
    Config(String),

    #[error("migration failed: {0}")]
    Migrate(String),

    #[error("query failed: {0}")]
    Query(String),

    /// A value the repository refused, carrying the field that failed.
    ///
    /// Kept separate from `Query` so it maps to a 422 rather than a 500: a bad
    /// cursor or an out-of-range level is a client mistake, and reporting it as an
    /// internal error both pages the operator and hides the field name from the
    /// caller who has to fix it.
    #[error("invalid {entity}.{field}: {reason}")]
    Validation {
        entity: &'static str,
        field: &'static str,
        reason: String,
    },

    #[error("io error: {0}")]
    Io(String),

    /// An enum value in the database that the code does not recognise. Treated as
    /// a hard error rather than defaulted, because defaulting would turn a
    /// partially-migrated or corrupted row into plausible-looking wrong output.
    #[error("corrupt value in `{entity}.{field}`: {value}")]
    Corrupt {
        entity: &'static str,
        field: &'static str,
        value: String,
    },

    #[error("not found: {entity} {id}")]
    NotFound { entity: &'static str, id: String },

    /// The request is well-formed but clashes with state that already exists --
    /// a second app of the same name, for instance.
    ///
    /// Separate from `Query` because the two mean opposite things to whoever is
    /// watching. A duplicate name is the reader's mistake and is fixed by
    /// renaming; reporting it as an internal error pages whoever is on call and
    /// tells the reader nothing they can act on.
    #[error("conflict: {0}")]
    Conflict(String),
}

impl DbError {
    pub fn corrupt(
        entity: &'static str,
        field: &'static str,
        value: impl std::fmt::Display,
    ) -> Self {
        DbError::Corrupt {
            entity,
            field,
            value: value.to_string(),
        }
    }

    pub fn not_found(entity: &'static str, id: impl std::fmt::Display) -> Self {
        DbError::NotFound {
            entity,
            id: id.to_string(),
        }
    }
}

impl From<sqlx::Error> for DbError {
    fn from(e: sqlx::Error) -> Self {
        match &e {
            sqlx::Error::RowNotFound => DbError::NotFound {
                entity: "row",
                id: String::new(),
            },
            _ => DbError::Query(e.to_string()),
        }
    }
}

impl From<sqlx::migrate::MigrateError> for DbError {
    fn from(e: sqlx::migrate::MigrateError) -> Self {
        DbError::Migrate(e.to_string())
    }
}

pub type Result<T> = std::result::Result<T, DbError>;
/// Repositories return `core::Error` from trait methods and `DbError` from their
/// own, so both directions must convert for `.map_err(DbError::from)` to compose.
impl From<career_os_core::Error> for DbError {
    fn from(e: career_os_core::Error) -> Self {
        match e {
            career_os_core::Error::NotFound { entity, id } => DbError::NotFound { entity, id },
            career_os_core::Error::Validation {
                entity,
                field,
                reason,
            } => DbError::Validation {
                entity,
                field,
                reason,
            },
            // A conflict is a client-visible state, not an internal fault, so it
            // keeps its own variant and becomes a 409 rather than a 500.
            career_os_core::Error::Conflict(detail) => DbError::Conflict(detail),
            other => DbError::Query(other.to_string()),
        }
    }
}

impl DbError {
    /// A value the caller supplied is unacceptable.
    pub fn validation(
        entity: &'static str,
        field: &'static str,
        reason: impl std::fmt::Display,
    ) -> Self {
        DbError::Validation {
            entity,
            field,
            reason: reason.to_string(),
        }
    }

    /// The field that failed, when this is a validation failure.
    pub fn field(&self) -> Option<(&'static str, &'static str)> {
        match self {
            DbError::Validation { entity, field, .. } => Some((entity, field)),
            _ => None,
        }
    }
}

impl From<DbError> for career_os_core::Error {
    /// Maps a storage failure onto the domain error the traits speak.
    ///
    /// Internal detail (SQL text, paths) is preserved in the message for logs and
    /// for the dev-mode error envelope, but `career-os-api` decides whether that
    /// reaches a client — in production it does not.
    fn from(e: DbError) -> Self {
        match e {
            DbError::NotFound { entity, id } => career_os_core::Error::NotFound { entity, id },
            // Preserved as a validation error so the status code survives the round
            // trip; collapsing it to `Internal` would turn every 422 into a 500.
            DbError::Validation {
                entity,
                field,
                reason,
            } => career_os_core::Error::Validation {
                entity,
                field,
                reason,
            },
            // Same reasoning as `Validation` above: the 409 has to survive the
            // round trip or a duplicate becomes an internal error further up.
            DbError::Conflict(detail) => career_os_core::Error::Conflict(detail),
            DbError::Query(msg) => career_os_core::Error::Internal(msg),
            DbError::Io(msg) => career_os_core::Error::Io(msg),
            DbError::Config(msg) | DbError::Migrate(msg) => career_os_core::Error::Internal(msg),
            DbError::Corrupt {
                entity,
                field,
                value,
            } => career_os_core::Error::Internal(format!(
                "corrupt value in {entity}.{field}: {value}"
            )),
        }
    }
}
