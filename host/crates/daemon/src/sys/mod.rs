//! The platform implementations behind the daemon's shared types.
//!
//! Each shared module names the same item on every host - `server::Listener`,
//! `server::Connection`, `log::state_dir`,
//! `paths::render_readable_path` and the `Endpoint` methods that resolve or clear an
//! endpoint - and this module points those names at the file for the host. Selecting
//! the platform once here is what keeps `server.rs`, `log.rs`,
//! `paths.rs` and `endpoint.rs` free of a per-platform `cfg` arm of their own, so a
//! Unix backend and a Windows backend evolve in separate files.
//!
//! The selection is compile-time: exactly one of the two submodules exists in a given
//! build, so there is no dispatch cost and no trait object on the hot path.

/// The directory under the state location that holds the daemon's files.
pub(crate) const STATE_SUBDIR: &str = "hand";

#[cfg(unix)]
mod unix;
#[cfg(unix)]
pub use unix::*;

#[cfg(windows)]
mod windows;
#[cfg(windows)]
pub use windows::*;
