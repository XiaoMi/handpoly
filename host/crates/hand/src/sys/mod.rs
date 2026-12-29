//! The platform implementations behind the CLI's shared types.
//!
//! Each shared module names the same item on every host - `client::Connection`,
//! `client::connect`, `attach::RawTerminal`, `spawn::Child`,
//! `download::status_message` and the end-of-input half-close - and this module points
//! those names at the file for the host. Selecting the platform once here is what keeps
//! `client.rs`, `attach.rs`, `spawn.rs`, `cli.rs` and `download.rs` free of a
//! per-platform `cfg` arm of their own, so a Unix backend and a Windows backend evolve
//! in separate files.
//!
//! The selection is compile-time: exactly one of the two submodules exists in a given
//! build, so there is no dispatch cost and no trait object on the hot path.
//!
//! The two audited product `unsafe` sites keep their own module paths: `spawn::detached`
//! stays in `spawn.rs` (this module calls it) and `console` stays in `lib.rs`. Alongside
//! the separate pseudo-console test, the remaining workspace allowance is the dev-only
//! `hand-test-support` crate, whose only unsafe operation is a capture-pipe readiness
//! probe; it adds no product unsafe site or platform dispatch. `unsafe_code` stays
//! denied outside those sites.

#[cfg(unix)]
mod unix;
#[cfg(unix)]
pub use unix::*;

#[cfg(windows)]
mod windows;
#[cfg(windows)]
pub use windows::*;
