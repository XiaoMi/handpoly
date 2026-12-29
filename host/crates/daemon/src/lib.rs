//! Resident daemon runtime for the HAND PC SDK.
//!
//! The daemon owns the endpoint: [`endpoint::claim`] decides whether this
//! process becomes the one daemon for the endpoint, [`server::serve`] answers
//! JSON-RPC lines until a client asks for `daemon.stop`, and [`log`] decides
//! where its lifecycle lines go. [`discovery`] enumerates USB serial metadata
//! and names each enumerated board by the package the daemon cached for it;
//! discovery never opens a port, so it leaves every board link untouched.
//! [`channel`] reads the channel settings the product documents declare; it is
//! a separate projection so `device.list` stays a pure enumeration report.
//! [`paths`] renders a stored path for the person reading a diagnostic.

pub mod channel;
pub mod control;
pub mod discovery;
pub mod endpoint;
pub mod log;
pub mod paths;
pub mod plugin;
pub mod plugin_package;
pub mod repl;
pub mod server;
pub(crate) mod sys;
pub mod time;

pub use channel::attribution::{
    attribute, Attributed, AttributionError, Binding, MissingAttribution, UsbPort,
};
pub use channel::config::{
    ChannelSettings, DutChannels, FlowControl, Parity, SerialSettings, StopBits, DEFAULT_BAUD_RATE,
    DEFAULT_BUFFER_BYTES, DEFAULT_DATA_BITS, DEFAULT_LINE_ENDING, DEFAULT_STOP_BITS,
};
pub use channel::manager::{
    Attachment, AttachmentDelivery, AttachmentInput, Background, ChannelManager, ChannelStatus,
    DeliveryItem, DescriptionSource, PackageSource, PortEnumerator, ATTACHMENT_QUEUE_BYTES,
    POLL_INTERVAL,
};
pub use channel::ring::{Ring, CHUNK_SIZE};
pub use channel::serial::{SerialBackend, SerialBackendFactory, SystemBackends, READ_TIMEOUT};
pub use control::{
    Bench, BenchSource, Board, CachedPackage, CallFailure, CallOutput, CallScript, Control,
    ControlBackend, ControlBackendFactory, DescribeError, PingReading, ReadError, SystemBench,
    SystemControlBackends, PACKAGE_PATH,
};
pub use discovery::{
    discover_port_map, is_hw_id, project_port_map, project_ports, reconcile, Discovery,
    DiscoveryError, SystemDiscovery, CONTROL_INTERFACE, HAND_PID, HAND_VID,
};
pub use endpoint::{
    claim, claim_with, remove_socket, Claimed, Endpoint, EndpointError, EndpointGuard,
    STATE_DIR_HINT,
};
pub use log::{lock_path, log_path, prepare_private_dir, state_dir, Diagnostics, LogPathError};
pub use server::{
    serve, serve_control_warming_steps_with, serve_control_warming_with, serve_control_with,
    serve_with, AttachmentFuture, AttachmentStream, ChannelFuture, ChannelService, Connection,
    Listener, ReadHalf, WriteHalf,
};
pub use time::{format_rfc3339, now_rfc3339};

/// Shared fixtures for unit tests that mutate process environment variables.
///
/// The environment is process-wide, so the precedence tests for the state,
/// configuration and endpoint paths have to serialize against each other even
/// though they live in different modules.
#[cfg(test)]
pub(crate) mod test_support {
    use std::ffi::OsString;
    use std::sync::{Mutex, MutexGuard, PoisonError};

    /// The board fixture's `hw_id`: 16 hexadecimal digits, the only shape the
    /// identity tests fix; the digits themselves carry no meaning.
    pub(crate) const HW_ID: &str = "05B8FFD649769855";

    /// A second board's `hw_id`, for tests that need two distinct boards.
    pub(crate) const OTHER_HW_ID: &str = "1111111111111111";

    /// Held by every test that sets or clears a variable.
    static ENV_LOCK: Mutex<()> = Mutex::new(());

    /// Serialize against the other environment tests for as long as it lives.
    pub(crate) fn lock_env() -> MutexGuard<'static, ()> {
        ENV_LOCK.lock().unwrap_or_else(PoisonError::into_inner)
    }

    /// The current value of each of `keys`, for [`env_restore`].
    pub(crate) fn env_snapshot(keys: &[&str]) -> Vec<(String, Option<OsString>)> {
        keys.iter()
            .map(|key| ((*key).to_owned(), std::env::var_os(key)))
            .collect()
    }

    /// Put every captured value back.
    pub(crate) fn env_restore(snapshot: Vec<(String, Option<OsString>)>) {
        for (key, value) in snapshot {
            match value {
                Some(value) => std::env::set_var(&key, value),
                None => std::env::remove_var(&key),
            }
        }
    }

    /// Run one case of a merged table-driven test, naming it if it fails.
    ///
    /// Folding same-fixture cases into one test must not cost the reader the name
    /// of the case that broke: the panic is caught, labelled with the case and
    /// re-raised, so the failure names its case and the message keeps the original
    /// assertion text. It is deliberately fail-fast: the first failing case ends
    /// the test rather than collecting every failure, because a case can own state
    /// the remaining cases would then observe in a half-applied form.
    pub(crate) fn case(name: &str, run: impl FnOnce()) {
        let payload = match std::panic::catch_unwind(std::panic::AssertUnwindSafe(run)) {
            Ok(()) => return,
            Err(payload) => payload,
        };
        let detail = payload
            .downcast_ref::<String>()
            .cloned()
            .or_else(|| {
                payload
                    .downcast_ref::<&str>()
                    .map(|text| (*text).to_owned())
            })
            .unwrap_or_else(|| "the case failed".to_owned());
        panic!("case `{name}` failed: {detail}");
    }

    /// Run one async case of a merged table-driven test, naming it if it fails.
    ///
    /// [`case`] is for a synchronous case; an async case runs as its own task so a
    /// panic is caught by the task and can be labelled with the case instead of
    /// escaping into the harness unnamed. Like [`case`] it fails fast.
    pub(crate) async fn case_async(
        name: &str,
        run: impl std::future::Future<Output = ()> + Send + 'static,
    ) {
        if let Err(error) = tokio::task::spawn(run).await {
            panic!("case `{name}` failed: {error}");
        }
    }

    /// [`case_async`] for a case whose future cannot leave its thread.
    ///
    /// A case that holds a non-`Send` fixture across an await cannot be spawned on
    /// the multi-threaded pool, so it runs on a local set: the panic is still caught
    /// and labelled with the case, which is what the merge must preserve.
    pub(crate) async fn case_local(
        name: &str,
        run: impl std::future::Future<Output = ()> + 'static,
    ) {
        let local = tokio::task::LocalSet::new();
        let outcome = local
            .run_until(async move { tokio::task::spawn_local(run).await })
            .await;
        if let Err(error) = outcome {
            panic!("case `{name}` failed: {error}");
        }
    }
}
