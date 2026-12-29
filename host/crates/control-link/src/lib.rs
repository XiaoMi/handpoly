//! Host half of the HAND board control link.
//!
//! The protocol is defined by `openspec/specs/control-link/spec.md`, and the
//! canonical byte vectors are generated at test time by
//! `scripts/generate-control-link-fixtures.py` from its pinned values. Both
//! are read in place: the protocol text is never copied into this crate, and
//! no vector is vendored, so there is exactly one authoritative definition.
//!
//! The layers mirror the contract: [`cobs`] encodes payloads so no `0x00`
//! survives, [`frame`] delimits frames and enforces the size bound, [`cbor`]
//! implements the strict payload subset, [`message`] holds the envelope and
//! result shapes, and [`path`] holds the file-path grammar the transfer methods
//! share; [`link`] is the session over `Read + Write`, and [`serial`] is the only
//! seam that opens an operating-system port.

pub mod cbor;
pub mod cobs;
pub mod frame;
pub mod link;
pub mod message;
pub mod path;
pub mod serial;
