//! Place Me domain core.
//!
//! Pure logic only: no database, no network, no filesystem. Every function here
//! is unit-testable in isolation, which is what lets the pipeline and connectors
//! be tested without a running server.
//!
//! # Layout
//!
//! - [`error`] — one error enum for the workspace, with stable codes
//! - [`ids`] — newtype identifiers so ids cannot be swapped
//! - [`enums`] — closed sets, each with a single `TEXT` representation
//! - [`models`] — the entities from PRD section 7
//! - [`traits`] — the seams between crates
//! - [`dates`] — date parsing with explicit ambiguity handling (F-39)
//! - [`urls`] — URL canonicalization and the SSRF prescreen (F-36, F-47)
//! - [`dedupe`] — record matching and merging (F-36)
//! - [`streak`] — streak derivation (F-50)
//! - [`skills`] — the embedded taxonomy and Aho-Corasick extraction (F-40)
//! - [`scoring`] — explainable relevance scoring (F-41)
//! - [`config`] — layered configuration (F-01)
//! - [`validate`] — input rules shared by the API and the CLI

#![forbid(unsafe_code)]

pub mod agent;
pub mod apps;
pub mod backup;
pub mod clock;
pub mod college;
pub mod config;
pub mod courses;
pub mod cron;
pub mod dates;
pub mod dedupe;
pub mod eligibility;
pub mod enums;
pub mod error;
pub mod evidence;
pub mod gap;
pub mod growth;
pub mod hackathons;
pub mod ids;
pub mod learning_rules;
pub mod location;
pub mod mission;
pub mod models;
pub mod outcomes;
pub mod paths;
pub mod preferences;
pub mod profile_doc;
pub mod regions;
pub mod resume_doc;
pub mod resume_export;
pub mod resume_tailor;
pub mod resume_template;
pub mod roadmap;
pub mod schedule;
pub mod scoring;
pub mod skills;
pub mod streak;
pub mod traits;
pub mod urls;
pub mod validate;

/// Convenience re-export so downstream crates need one import.
pub use error::{Error, Result};
