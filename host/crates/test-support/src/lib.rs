//! Dev-only process fixtures and readiness-based capture for integration tests.
//!
//! Cleanup deadlines are absolute; callers must reserve cleanup time inside their
//! original execution budget. This crate is not a product dependency.

pub mod capture;
pub mod control_board;
pub mod fixtures;
pub mod scratch;
