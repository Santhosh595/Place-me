//! HTTP layer (F-09 to F-11).
//!
//! axum routes, the unified error envelope, and the middleware that every request
//! passes through. Handlers stay thin: they parse input, call a service, and hand
//! back a model. Anything that looks like business logic in a handler belongs in
//! `place-me-core` or `place-me-pipeline` instead, so it can be tested without
//! standing up a server.

pub mod activity_query;
pub mod cache;
pub mod csv;
pub mod error;
pub mod hygiene;
pub mod ical;
pub mod import;
pub mod middleware;
pub mod report;
pub mod router;
pub mod routes;
pub mod routes_workspace;
pub mod server;
pub mod state;
pub mod view;

pub use error::{ApiError, ApiResult, ErrorBody, ErrorEnvelope};

pub use router::{router, ROUTES};
pub use server::{serve, BackgroundRunner, ServeError};
pub mod agent_scheduler;
pub mod agent_tools;
pub mod app_lock;
pub mod digest_scheduler;
pub mod routes_agent;
pub mod routes_analyze;
pub mod routes_apps;
pub mod routes_college;
pub mod routes_copilot;
pub mod routes_doctor;
pub mod routes_eligibility;
pub mod routes_evidence;
pub mod routes_extra;
pub mod routes_gap;
pub mod routes_growth;
mod routes_hackathons;
pub mod routes_mission;
pub mod routes_outcomes;
pub mod routes_pipeline;
pub mod routes_profile;
pub mod routes_quarantine;
pub mod routes_roadmap;
pub mod routes_schedules;
pub mod routes_sources;
pub mod routes_trust;
pub mod routes_updates;
pub use state::{AppState, Health};
