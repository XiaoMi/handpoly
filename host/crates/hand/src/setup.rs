use std::path::Path;

use hand_contracts::{
    Bytes, DeviceProvisionParams, DeviceProvisionResult, METHOD_DEVICE_PROVISION,
};
use hand_daemon::channel::config::prepare;

use crate::error::CliError;
use crate::ipc::{self, CallMode};
use crate::output;

pub use hand_daemon::PACKAGE_PATH;

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SetupResult {
    pub dut: String,
    pub hw_id: String,
    pub path: String,
    pub size: usize,
}

pub fn run(from: &Path, device: &str, json: bool) -> Result<(), CliError> {
    let prepared = prepare(from).map_err(to_cli)?;
    let endpoint = ipc::endpoint()?;
    let params = serde_json::to_value(DeviceProvisionParams {
        hw_id: device.to_owned(),
        path: PACKAGE_PATH.to_owned(),
        data: Bytes::from_bytes(prepared.package()),
        document: Some(from.display().to_string()),
    })
    .map_err(|error| CliError::internal(format!("cannot encode the provision: {error}")))?;
    let value = ipc::call(
        &endpoint,
        METHOD_DEVICE_PROVISION,
        Some(params),
        CallMode::Board,
    )?;
    let answer: DeviceProvisionResult = ipc::decode_answer(value, "provision")?;
    let size = usize::try_from(answer.size).map_err(|_| {
        CliError::internal(format!(
            "the daemon confirmed a size this host cannot address: {}",
            answer.size
        ))
    })?;
    output::device_setup(
        &SetupResult {
            dut: prepared.model().to_owned(),
            hw_id: device.to_owned(),
            path: answer.path,
            size,
        },
        json,
    )
}

fn to_cli(error: hand_daemon::DiscoveryError) -> CliError {
    CliError::daemon(error.payload())
}

#[cfg(test)]
mod tests {
    use std::path::Path;

    use hand_contracts::ErrorKind;
    use hand_daemon::paths::readable;

    use super::run;
    use crate::test_support::HW_ID;

    /// A missing document and a broken one are both `config-invalid`, and each is
    /// decided before any daemon is asked: the real entry point returns them
    /// without a board or a daemon, and the failure names the document a caller
    /// must fix.
    #[test]
    fn every_document_fault_is_config_invalid_before_any_daemon_request() {
        let broken = std::env::temp_dir().join(format!(
            "hand-setup-broken-{}-plugin.json",
            std::process::id()
        ));
        std::fs::write(&broken, "{ \"model\": ").expect("a broken document");

        let cases = [
            (
                "a missing document",
                Path::new("/nonexistent/plugin.json").to_path_buf(),
                "no document was read",
            ),
            ("a broken document", broken.clone(), "the broken bytes"),
        ];
        for (case, from, _note) in cases {
            let failure = run(&from, HW_ID, true).expect_err("a fault fails the command");
            assert_eq!(
                failure.payload().kind,
                ErrorKind::ConfigInvalid,
                "{case}: {failure:?}"
            );
            let named = std::fs::canonicalize(&from)
                .map_or_else(|_| readable(&from), |canonical| readable(&canonical));
            assert!(
                failure.payload().message.contains(&named),
                "{case}: the failure names the document: {failure:?}"
            );
        }
        std::fs::remove_file(&broken).expect("the scratch document");
    }
}
