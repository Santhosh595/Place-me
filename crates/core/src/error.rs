//! Domain errors.
//!
//! `Internal` deliberately carries a free-form string only. Anything that would
//! leak internals to a client (SQL text, file paths, upstream response bodies)
//! must be flattened into a `Detail` variant that renders a message safe to
//! send over HTTP — see `ApiError` in `career-os-api`.

use std::fmt;

/// Result alias used across the workspace.
pub type Result<T, E = Error> = std::result::Result<T, E>;

#[derive(Debug, thiserror::Error)]
pub enum Error {
    #[error("{entity} not found: {id}")]
    NotFound { entity: &'static str, id: String },

    /// The field name is included in the message rather than only in the
    /// structured payload: a CLI user sees the `Display` form and needs to know
    /// which input to fix.
    #[error("validation failed for {entity}.{field}: {reason}")]
    Validation {
        entity: &'static str,
        field: &'static str,
        reason: String,
    },

    #[error("conflict: {0}")]
    Conflict(String),

    #[error("connector `{connector}` failed: {reason}")]
    Connector {
        connector: String,
        reason: String,
        /// True when retrying cannot help (bad token, 404, parse contract
        /// change). The job runner uses this to stop retrying.
        permanent: bool,
    },

    #[error("normalization failed: {reason}")]
    Normalize {
        reason: String,
        field: Option<String>,
    },

    #[error("upstream returned an error: {0}")]
    Upstream(String),

    #[error("io error: {0}")]
    Io(String),

    #[error(transparent)]
    Json(#[from] serde_json::Error),

    #[error("internal error: {0}")]
    Internal(String),
}

impl Error {
    /// Convenience constructor for validation failures.
    pub fn validation(
        entity: &'static str,
        field: &'static str,
        reason: impl fmt::Display,
    ) -> Self {
        Error::Validation {
            entity,
            field,
            reason: reason.to_string(),
        }
    }

    pub fn not_found(entity: &'static str, id: impl fmt::Display) -> Self {
        Error::NotFound {
            entity,
            id: id.to_string(),
        }
    }

    /// A connector error that will never succeed on retry.
    pub fn connector_permanent(connector: impl fmt::Display, reason: impl fmt::Display) -> Self {
        Error::Connector {
            connector: connector.to_string(),
            reason: reason.to_string(),
            permanent: true,
        }
    }

    /// A connector error worth retrying (rate limit, 5xx, network blip).
    pub fn connector_transient(connector: impl fmt::Display, reason: impl fmt::Display) -> Self {
        Error::Connector {
            connector: connector.to_string(),
            reason: reason.to_string(),
            permanent: false,
        }
    }

    /// Stable machine-readable code for the unified error envelope (F-09).
    pub fn code(&self) -> &'static str {
        match self {
            Error::NotFound { .. } => "not_found",
            Error::Validation { .. } => "validation_failed",
            Error::Conflict(_) => "conflict",
            Error::Connector {
                permanent: true, ..
            } => "connector_permanent_failure",
            Error::Connector { .. } => "connector_failure",
            Error::Normalize { .. } => "normalize_failed",
            Error::Upstream(_) => "upstream_error",
            Error::Io(_) => "io_error",
            Error::Json(_) => "internal_error",
            Error::Internal(_) => "internal_error",
        }
    }

    /// HTTP status this error maps to.
    pub fn status(&self) -> u16 {
        match self {
            Error::NotFound { .. } => 404,
            Error::Validation { .. } => 422,
            Error::Conflict(_) => 409,
            Error::Io(_) => 500,
            _ => 502,
        }
    }

    pub fn is_permanent(&self) -> bool {
        matches!(
            self,
            Error::Validation { .. }
                | Error::NotFound { .. }
                | Error::Connector {
                    permanent: true,
                    ..
                }
        )
    }
}

/// Connector-level error, kept separate so `Connector::fetch` signatures stay
/// readable at the call site.
pub type ConnectorError = Error;

/// Normalization error, kept separate for the same reason.
pub type NormalizeError = Error;
