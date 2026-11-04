//! Strongly-typed identifiers.
//!
//! Each entity gets a distinct newtype so a `SkillId` can never be passed where
//! an `OpportunityId` is expected — the compiler rejects the mistake instead of
//! the database rejecting it at 3am.

use serde::{Deserialize, Serialize};
use std::fmt;
use utoipa::ToSchema;
use uuid::Uuid;

/// A parseable identifier.
///
/// Route handlers take ids as strings and need one helper to convert them, rather
/// than thirteen near-identical blocks. Returning `Result` rather than `Option`
/// lets `parse` explain what it expected.
pub trait Id: Sized {
    fn parse(raw: &str) -> Result<Self, String>;
}

macro_rules! string_id {
    ($name:ident, $doc:literal) => {
        #[doc = $doc]
        #[derive(
            Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize,
        )]
        #[serde(transparent)]
        pub struct $name(pub Uuid);

        // OpenAPI: IDs are documented as plain UUID strings rather than deriving
        // a `uuid` schema. That keeps the generated spec in step with the
        // TypeScript types, which treat every id as `string`, and avoids
        // enabling utoipa's `uuid` feature just for thirteen newtypes.
        impl utoipa::PartialSchema for $name {
            fn schema() -> utoipa::openapi::RefOr<utoipa::openapi::schema::Schema> {
                // `format: uuid` is an open value in OpenAPI 3.1, so a custom
                // string is correct here and avoids the feature-gated enum.
                utoipa::openapi::ObjectBuilder::new()
                    .schema_type(utoipa::openapi::Type::String)
                    .format(Some(utoipa::openapi::SchemaFormat::Custom(
                        "uuid".to_string(),
                    )))
                    .into()
            }
        }

        impl utoipa::ToSchema for $name {}

        impl Id for $name {
            fn parse(raw: &str) -> Result<Self, String> {
                Uuid::parse_str(raw.trim())
                    .map(Self)
                    .map_err(|e| format!("`{raw}` is not a valid {}: {e}", stringify!($name)))
            }
        }

        impl $name {
            #[doc = concat!("Generates a fresh random ", stringify!($name), ".")]
            pub fn new() -> Self {
                Self(Uuid::new_v4())
            }

            #[doc = "Parses from the canonical hyphenated UUID string."]
            pub fn parse(s: &str) -> Result<Self, uuid::Error> {
                Ok(Self(Uuid::parse_str(s)?))
            }
        }

        impl Default for $name {
            fn default() -> Self {
                Self::new()
            }
        }

        impl fmt::Display for $name {
            fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
                fmt::Display::fmt(&self.0, f)
            }
        }
    };
}

string_id!(ProfileId, "Identifier of the single local profile.");
string_id!(SkillId, "Identifier of a tracked skill.");
string_id!(ResourceId, "Identifier of a saved learning resource.");
string_id!(
    OpportunityId,
    "Identifier of an opportunity (internship, event, hackathon, ...)."
);
string_id!(ActivityId, "Identifier of an activity record.");
string_id!(ReminderId, "Identifier of a reminder.");
string_id!(ApplicationId, "Identifier of an application-tracker entry.");
string_id!(EventId, "Identifier of an activity-log event.");
string_id!(UploadId, "Identifier of an uploaded profile file.");
string_id!(CompanyId, "Identifier of a target company.");
string_id!(GoalId, "Identifier of a learning goal.");
string_id!(MilestoneId, "Identifier of a roadmap milestone.");
string_id!(SourceId, "Identifier of a configured data source.");
string_id!(JobId, "Identifier of a queued job.");
string_id!(DeliveryId, "Identifier of a notification delivery attempt.");
string_id!(RejectId, "Identifier of a rejected raw item.");
string_id!(RepoId, "Identifier of a cached repository row.");
string_id!(ProviderId, "Identifier of a configured AI provider.");
string_id!(AgentRunId, "Identifier of one agent generation run.");
string_id!(AgentSessionId, "Identifier of one saved Copilot session.");
string_id!(
    AgentMessageId,
    "Identifier of one stored agent chat message."
);
string_id!(AgentMemoryId, "Identifier of one durable Copilot memory.");
string_id!(AgentScheduleId, "Identifier of one scheduled Copilot task.");
string_id!(
    ContentBatchId,
    "Identifier of one generated weekly content batch."
);
string_id!(ContentPostId, "Identifier of one planned content post.");
string_id!(
    ContentScheduleId,
    "Identifier of one content-generation schedule."
);

/// Actor recorded in the audit log (F-67). Single-user today, but the column
/// exists so multi-user does not require a migration.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, ToSchema)]
#[serde(rename_all = "snake_case")]
pub enum Actor {
    /// The human owner, acting through the API.
    User,
    /// A background job (identified by name, e.g. `sync:github`).
    System(String),
}

impl fmt::Display for Actor {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Actor::User => write!(f, "user"),
            Actor::System(what) => write!(f, "system:{what}"),
        }
    }
}
