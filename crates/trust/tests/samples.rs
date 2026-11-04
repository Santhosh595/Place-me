//! Integration test target: the labeled sample set and the per-rule tests.
//!
//! This file exists only so cargo discovers `tests/samples/` as a test target --
//! cargo treats `tests/<name>.rs` as an entry point and `#[path]`s it here.

#[path = "samples/mod.rs"]
mod samples;
