//! Place Me database layer.
//!
//! Bundled SQLite with FTS5 and WAL, migrations embedded in the binary, and one
//! repository per entity. Everything above this crate talks to the domain traits
//! in `place-me-core`, never to SQL directly.

#![forbid(unsafe_code)]

pub mod error;
pub mod mcp_tools;
pub mod pool;
pub mod repo_activity;
pub mod repo_agent;
pub mod repo_apps;
pub mod repo_college;
pub mod repo_events;
pub mod repo_growth;
pub mod repo_hackathons;
pub mod repo_learning;
pub mod repo_memory;
pub mod repo_opportunity;
pub mod repo_ops;
pub mod repo_preferences;
pub mod repo_profile;
pub mod repo_roadmap;
pub mod repo_schedule;
pub mod repo_skills;
pub mod repo_track;
pub mod repo_trust;
pub mod repo_workspace;
pub mod row;
pub mod secret_box;
pub mod verify;

pub use error::{DbError, Result};
