//! `plugin info`: read the package one board publishes and report its layout.
//!
//! The command owns no port. It makes sure a daemon answers, sends one
//! `device.read` for the fixed published path, and lets the daemon do the
//! transfer on the control session it already holds for that board - the only
//! process that may open that port. The bytes it answers are then validated
//! here, structurally, by the reader beside the package builder, and reported
//! through the same section helpers the check uses, so the two commands cannot
//! disagree about one package.
//!
//! Nothing is written to the board and nothing is interpreted: the script section
//! is reported as a section, never executed or parsed, and no document, model,
//! version or channel is derived from the manifest.

use hand_contracts::ErrorKind;
use hand_daemon::plugin_package::{inspect, Layout};

use crate::error::CliError;
use crate::ipc;
use crate::output;
use crate::setup::PACKAGE_PATH;

/// What one read found published on the board.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PluginInfo {
    /// The board the package was read from.
    pub hw_id: String,
    /// The published path the bytes were read at.
    pub path: String,
    /// The layout the reader accepted.
    pub package: Layout,
}

/// `plugin info`: read `/product/plugin.pkg` and report its package layout.
///
/// No deadline of this process's own is set: the daemon bounds each board
/// exchange, and the read may wait behind another request for the same board.
///
/// # Errors
/// A daemon that cannot be reached or started keeps the lifecycle kind that
/// describes it, a daemon older than `device.read` is `ipc-unavailable` naming the
/// method, and every board-facing or package failure is forwarded with the kind
/// the daemon decided - `channel-not-found`, `channel-offline`, `config-invalid`
/// or `invalid-request` - while a package that breaks a format rule is
/// `config-invalid` naming the path and the first broken rule. stdout stays empty
/// on every failure because rendering happens last.
pub fn run(device: &str, json: bool) -> Result<(), CliError> {
    let file = ipc::read_board_file(Some(device), PACKAGE_PATH)?;
    let package = inspect(&file.bytes).map_err(|error| {
        CliError::new(
            ErrorKind::ConfigInvalid,
            format!("cannot read {PACKAGE_PATH} from board {device}: {error}"),
        )
    })?;
    output::plugin_info(
        &PluginInfo {
            hw_id: file.hw_id,
            path: file.path,
            package,
        },
        json,
    )
}
