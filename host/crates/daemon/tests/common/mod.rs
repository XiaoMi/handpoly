#![allow(dead_code)]

use std::path::{Path, PathBuf};
use std::time::Duration;

use hand_contracts::{
    CanonicalChannel, ChannelList, ChannelReadResult, ChannelSendResult, ChannelTail, ErrorKind,
    Request, RequestId, Response,
};
use hand_daemon::channel::config::DeclaredChannel;
use hand_daemon::{
    claim_with, AttachmentDelivery, AttachmentFuture, AttachmentInput, AttachmentStream,
    ChannelFuture, ChannelService, Claimed, DeliveryItem, Diagnostics, DiscoveryError, Endpoint,
    EndpointGuard,
};
use tokio::io::{AsyncBufReadExt, AsyncWriteExt, BufReader, ReadHalf, WriteHalf};

pub const HW_ID: &str = "05B8FFD649769855";

pub const OTHER_HW_ID: &str = "1111111111111111";

pub const SERIAL0: CanonicalChannel = CanonicalChannel::new("serial", 0);

pub const SERIAL1: CanonicalChannel = CanonicalChannel::new("serial", 1);

pub const SERIAL2: CanonicalChannel = CanonicalChannel::new("serial", 2);

pub const SERIAL3: CanonicalChannel = CanonicalChannel::new("serial", 3);

pub const SWD0: CanonicalChannel = CanonicalChannel::new("swd", 0);

pub struct Scratch {
    path: PathBuf,
}

impl Scratch {
    pub fn path(&self) -> &Path {
        &self.path
    }
}

impl std::ops::Deref for Scratch {
    type Target = Path;

    fn deref(&self) -> &Path {
        &self.path
    }
}

impl AsRef<Path> for Scratch {
    fn as_ref(&self) -> &Path {
        &self.path
    }
}

impl AsRef<std::ffi::OsStr> for Scratch {
    fn as_ref(&self) -> &std::ffi::OsStr {
        self.path.as_os_str()
    }
}

impl Drop for Scratch {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.path);
    }
}

pub fn scratch(name: &str) -> Scratch {
    Scratch {
        path: hand_test_support::scratch::root("hand-daemon-test", name, endpoint_fits),
    }
}

fn endpoint_fits(base: &Path) -> bool {
    #[cfg(unix)]
    {
        std::os::unix::net::SocketAddr::from_pathname(base.join("daemon.sock")).is_ok()
    }
    #[cfg(not(unix))]
    {
        let _ = base;
        true
    }
}

pub async fn start_daemon(
    base: &std::path::Path,
) -> (
    Endpoint,
    tokio::task::JoinHandle<std::io::Result<()>>,
    PathBuf,
) {
    start_daemon_with(base, std::sync::Arc::new(hand_daemon::SystemDiscovery)).await
}

pub async fn start_daemon_with(
    base: &std::path::Path,
    discovery: std::sync::Arc<dyn hand_daemon::Discovery>,
) -> (
    Endpoint,
    tokio::task::JoinHandle<std::io::Result<()>>,
    PathBuf,
) {
    start_daemon_channels(base, discovery, std::sync::Arc::new(NoChannels)).await
}

pub async fn start_daemon_channels(
    base: &std::path::Path,
    discovery: std::sync::Arc<dyn hand_daemon::Discovery>,
    channels: std::sync::Arc<dyn ChannelService>,
) -> (
    Endpoint,
    tokio::task::JoinHandle<std::io::Result<()>>,
    PathBuf,
) {
    start_daemon_all(
        base,
        discovery,
        channels,
        std::sync::Arc::new(hand_daemon::Control::system()),
        None,
    )
    .await
}

pub async fn start_daemon_control(
    base: &std::path::Path,
    control: std::sync::Arc<hand_daemon::Control>,
) -> (
    Endpoint,
    tokio::task::JoinHandle<std::io::Result<()>>,
    PathBuf,
) {
    start_daemon_all(
        base,
        std::sync::Arc::new(hand_daemon::SystemDiscovery),
        std::sync::Arc::new(NoChannels),
        control,
        None,
    )
    .await
}

pub async fn start_daemon_control_channels(
    base: &std::path::Path,
    channels: std::sync::Arc<dyn ChannelService>,
    control: std::sync::Arc<hand_daemon::Control>,
) -> (
    Endpoint,
    tokio::task::JoinHandle<std::io::Result<()>>,
    PathBuf,
) {
    start_daemon_all(
        base,
        std::sync::Arc::new(hand_daemon::SystemDiscovery),
        channels,
        control,
        None,
    )
    .await
}

pub async fn start_daemon_control_warming(
    base: &std::path::Path,
    discovery: std::sync::Arc<dyn hand_daemon::Discovery>,
    control: std::sync::Arc<hand_daemon::Control>,
    interval: Duration,
) -> (
    Endpoint,
    tokio::task::JoinHandle<std::io::Result<()>>,
    PathBuf,
) {
    start_daemon_all(
        base,
        discovery,
        std::sync::Arc::new(NoChannels),
        control,
        Some(interval),
    )
    .await
}

async fn start_daemon_all(
    base: &std::path::Path,
    discovery: std::sync::Arc<dyn hand_daemon::Discovery>,
    channels: std::sync::Arc<dyn ChannelService>,
    control: std::sync::Arc<hand_daemon::Control>,
    warming: Option<Duration>,
) -> (
    Endpoint,
    tokio::task::JoinHandle<std::io::Result<()>>,
    PathBuf,
) {
    let (endpoint, guard, diagnostics, log) = claimed(base);
    let task = match warming {
        Some(interval) => tokio::spawn(hand_daemon::serve_control_warming_with(
            guard,
            diagnostics,
            discovery,
            channels,
            control,
            interval,
        )),
        None => tokio::spawn(hand_daemon::serve_control_with(
            guard,
            diagnostics,
            discovery,
            channels,
            control,
        )),
    };
    (endpoint, task, log)
}

pub async fn start_daemon_control_warming_steps(
    base: &std::path::Path,
    discovery: std::sync::Arc<dyn hand_daemon::Discovery>,
    control: std::sync::Arc<hand_daemon::Control>,
    interval: Duration,
) -> (
    Endpoint,
    tokio::task::JoinHandle<std::io::Result<()>>,
    PathBuf,
    SweepSteps,
) {
    let (endpoint, guard, diagnostics, log) = claimed(base);
    let (source, steps) = tokio::sync::mpsc::channel(1);
    let task = tokio::spawn(hand_daemon::serve_control_warming_steps_with(
        guard,
        diagnostics,
        discovery,
        std::sync::Arc::new(NoChannels),
        control,
        interval,
        steps,
    ));
    (
        endpoint,
        task,
        log,
        SweepSteps {
            source: Some(source),
            requested: 0,
        },
    )
}

fn claimed(base: &std::path::Path) -> (Endpoint, EndpointGuard, Diagnostics, PathBuf) {
    let endpoint = Endpoint::in_dir(base).expect("an endpoint");
    let log = base.join("daemon.log");
    let diagnostics = Diagnostics::file(&log).expect("a log file");
    let lock = base.join("daemon.lock");
    let guard: EndpointGuard = match claim_with(&endpoint, &lock).expect("a claim") {
        Claimed::Acquired(guard) => guard,
        Claimed::AlreadyRunning => panic!("a fresh endpoint must not be claimed already"),
    };
    (endpoint, guard, diagnostics, log)
}

const STEP_WAIT: Duration = Duration::from_secs(5);

pub struct SweepSteps {
    source: Option<tokio::sync::mpsc::Sender<tokio::sync::oneshot::Sender<()>>>,
    requested: usize,
}

impl SweepSteps {
    pub async fn step(&mut self) -> Result<(), String> {
        self.requested += 1;
        let label = format!("sweep step {}", self.requested);
        let Some(source) = self.source.as_ref() else {
            return Err(format!("{label} was refused: the step source is closed"));
        };
        let deadline = tokio::time::Instant::now() + STEP_WAIT;
        let (scanned, completion) = tokio::sync::oneshot::channel();
        tokio::time::timeout_at(deadline, source.send(scanned))
            .await
            .map_err(|_| format!("{label} was not submitted within {STEP_WAIT:?}"))?
            .map_err(|_| format!("{label} was refused: the sweep driver is gone"))?;
        tokio::time::timeout_at(deadline, completion)
            .await
            .map_err(|_| format!("{label} was not acknowledged within {STEP_WAIT:?}"))?
            .map_err(|_| format!("{label} was not acknowledged: the sweep driver finished first"))
    }

    pub fn close(&mut self) {
        self.source = None;
    }
}

struct NoChannels;

fn channel_not_found() -> DiscoveryError {
    DiscoveryError {
        kind: ErrorKind::ChannelNotFound,
        message: "no board is bound".to_owned(),
        hint: None,
    }
}

impl ChannelService for NoChannels {
    fn list<'a>(&'a self, _dut: Option<&'a str>) -> ChannelFuture<'a, ChannelList> {
        Box::pin(async { Ok(ChannelList::empty()) })
    }

    fn read<'a>(
        &'a self,
        _dut: Option<&'a str>,
        _channel: &'a str,
        _tail: ChannelTail,
    ) -> ChannelFuture<'a, ChannelReadResult> {
        Box::pin(async { Err(channel_not_found()) })
    }

    fn send<'a>(
        &'a self,
        _dut: Option<&'a str>,
        _channel: &'a str,
        _data: Vec<u8>,
        _append_line_ending: bool,
    ) -> ChannelFuture<'a, ChannelSendResult> {
        Box::pin(async { Err(channel_not_found()) })
    }

    fn input<'a>(
        &'a self,
        _hw_id: &'a str,
        _channel: hand_contracts::CanonicalChannel,
        _data: Vec<u8>,
        _delivery: &'a AttachmentDelivery,
    ) -> ChannelFuture<'a, AttachmentInput> {
        Box::pin(async { Err(channel_not_found()) })
    }

    fn attach<'a>(
        &'a self,
        _dut: Option<&'a str>,
        _channel: &'a str,
        _tail: ChannelTail,
    ) -> ChannelFuture<'a, Box<dyn AttachmentStream>> {
        Box::pin(async { Err(channel_not_found()) })
    }
}

pub struct ConflictedChannels {
    conflict: DiscoveryError,
}

impl ConflictedChannels {
    pub fn new(conflict: DiscoveryError) -> std::sync::Arc<Self> {
        std::sync::Arc::new(Self { conflict })
    }
}

impl ChannelService for ConflictedChannels {
    fn list<'a>(&'a self, _dut: Option<&'a str>) -> ChannelFuture<'a, ChannelList> {
        Box::pin(async { Ok(ChannelList::empty()) })
    }

    fn read<'a>(
        &'a self,
        _dut: Option<&'a str>,
        _channel: &'a str,
        _tail: ChannelTail,
    ) -> ChannelFuture<'a, ChannelReadResult> {
        Box::pin(async { Err(channel_not_found()) })
    }

    fn send<'a>(
        &'a self,
        _dut: Option<&'a str>,
        _channel: &'a str,
        _data: Vec<u8>,
        _append_line_ending: bool,
    ) -> ChannelFuture<'a, ChannelSendResult> {
        Box::pin(async { Err(channel_not_found()) })
    }

    fn input<'a>(
        &'a self,
        _hw_id: &'a str,
        _channel: CanonicalChannel,
        _data: Vec<u8>,
        _delivery: &'a AttachmentDelivery,
    ) -> ChannelFuture<'a, AttachmentInput> {
        Box::pin(async { Err(channel_not_found()) })
    }

    fn attach<'a>(
        &'a self,
        _dut: Option<&'a str>,
        _channel: &'a str,
        _tail: ChannelTail,
    ) -> ChannelFuture<'a, Box<dyn AttachmentStream>> {
        Box::pin(async { Err(channel_not_found()) })
    }

    fn settings_conflict<'a>(
        &'a self,
        _hw_id: &'a str,
    ) -> ChannelFuture<'a, Option<DiscoveryError>> {
        let conflict = self.conflict.clone();
        Box::pin(async move { Ok(Some(conflict)) })
    }
}

pub struct DeclaredChannels {
    declared: Vec<(CanonicalChannel, DeclaredChannel)>,
}

impl DeclaredChannels {
    pub fn new(declared: Vec<(CanonicalChannel, DeclaredChannel)>) -> std::sync::Arc<Self> {
        std::sync::Arc::new(Self { declared })
    }
}

impl ChannelService for DeclaredChannels {
    fn list<'a>(&'a self, _dut: Option<&'a str>) -> ChannelFuture<'a, ChannelList> {
        Box::pin(async { Ok(ChannelList::empty()) })
    }

    fn read<'a>(
        &'a self,
        _dut: Option<&'a str>,
        _channel: &'a str,
        _tail: ChannelTail,
    ) -> ChannelFuture<'a, ChannelReadResult> {
        Box::pin(async { Err(channel_not_found()) })
    }

    fn send<'a>(
        &'a self,
        _dut: Option<&'a str>,
        _channel: &'a str,
        _data: Vec<u8>,
        _append_line_ending: bool,
    ) -> ChannelFuture<'a, ChannelSendResult> {
        Box::pin(async { Err(channel_not_found()) })
    }

    fn input<'a>(
        &'a self,
        _hw_id: &'a str,
        _channel: CanonicalChannel,
        _data: Vec<u8>,
        _delivery: &'a AttachmentDelivery,
    ) -> ChannelFuture<'a, AttachmentInput> {
        Box::pin(async { Err(channel_not_found()) })
    }

    fn attach<'a>(
        &'a self,
        _dut: Option<&'a str>,
        _channel: &'a str,
        _tail: ChannelTail,
    ) -> ChannelFuture<'a, Box<dyn AttachmentStream>> {
        Box::pin(async { Err(channel_not_found()) })
    }

    fn declared_channels<'a>(
        &'a self,
        _hw_id: &'a str,
    ) -> ChannelFuture<'a, Option<Vec<(CanonicalChannel, DeclaredChannel)>>> {
        let declared = self.declared.clone();
        Box::pin(async move { Ok(Some(declared)) })
    }
}

pub struct IdleAttachment;

impl AttachmentStream for IdleAttachment {
    fn dut(&self) -> String {
        "unused".to_owned()
    }

    fn hw_id(&self) -> &str {
        "unused"
    }

    fn channel(&self) -> hand_contracts::CanonicalChannel {
        hand_contracts::CanonicalChannel::new("serial", 0)
    }

    fn replay(&self) -> &[u8] {
        b""
    }

    fn delivery(&self) -> AttachmentDelivery {
        AttachmentDelivery::detached()
    }

    fn recv<'a>(&'a mut self) -> AttachmentFuture<'a, DeliveryItem> {
        Box::pin(async {
            Err(DiscoveryError {
                kind: ErrorKind::ChannelOffline,
                message: "nothing is attached".to_owned(),
                hint: None,
            })
        })
    }

    fn try_recv(&mut self) -> Result<Option<DeliveryItem>, DiscoveryError> {
        Ok(None)
    }
}

#[cfg(unix)]
pub type ClientStream = tokio::net::UnixStream;

#[cfg(windows)]
pub type ClientStream = tokio::net::windows::named_pipe::NamedPipeClient;

pub struct Client {
    reader: BufReader<ReadHalf<ClientStream>>,
    writer: WriteHalf<ClientStream>,
}

impl Client {
    pub async fn connect(endpoint: &Endpoint) -> Self {
        let (reader, writer) = tokio::io::split(open(endpoint).await);
        Self {
            reader: BufReader::new(reader),
            writer,
        }
    }

    pub fn into_parts(self) -> (BufReader<ReadHalf<ClientStream>>, WriteHalf<ClientStream>) {
        (self.reader, self.writer)
    }

    async fn read_line(&mut self, line: &mut String) -> std::io::Result<usize> {
        match self.reader.read_line(line).await {
            Err(error) if is_disconnect(&error) => Ok(0),
            other => other,
        }
    }

    pub async fn send_raw(&mut self, line: &str) {
        self.send_bytes(format!("{line}\n").as_bytes()).await;
    }

    pub async fn send_bytes(&mut self, bytes: &[u8]) {
        self.writer
            .write_all(bytes)
            .await
            .expect("a writable connection");
        self.writer.flush().await.expect("a flushed connection");
    }

    pub async fn call(&mut self, method: &str, id: i64) -> Response {
        let request = Request::new(RequestId::Number(id), method);
        self.send_raw(&serde_json::to_string(&request).expect("a request serializes"))
            .await;
        self.read().await
    }

    pub async fn call_with(
        &mut self,
        method: &str,
        params: serde_json::Value,
        id: i64,
    ) -> Response {
        let mut request = Request::new(RequestId::Number(id), method);
        request.params = Some(params);
        self.send_raw(&serde_json::to_string(&request).expect("a request serializes"))
            .await;
        self.read().await
    }

    pub async fn send_with(&mut self, method: &str, params: serde_json::Value, id: i64) {
        let mut request = Request::new(RequestId::Number(id), method);
        request.params = Some(params);
        self.send_raw(&serde_json::to_string(&request).expect("a request serializes"))
            .await;
    }

    pub async fn send_request(&mut self, method: &str, id: i64) {
        let request = Request::new(RequestId::Number(id), method);
        self.send_raw(&serde_json::to_string(&request).expect("a request serializes"))
            .await;
    }

    pub async fn read_optional(&mut self, timeout: std::time::Duration) -> Option<Response> {
        let mut line = String::new();
        match tokio::time::timeout(timeout, self.read_line(&mut line)).await {
            Err(_elapsed) => None,
            Ok(Ok(0)) => None,
            Ok(Ok(_)) => Some(serde_json::from_str(&line).expect("a response line")),
            Ok(Err(error)) => panic!("the connection failed: {error}"),
        }
    }

    pub async fn read(&mut self) -> Response {
        let mut line = String::new();
        let read = self
            .read_line(&mut line)
            .await
            .expect("a readable connection");
        assert!(read > 0, "the daemon closed the connection unexpectedly");
        serde_json::from_str(&line).expect("a response line")
    }

    pub async fn read_json(&mut self) -> serde_json::Value {
        let mut line = String::new();
        let read = self
            .read_line(&mut line)
            .await
            .expect("a readable connection");
        assert!(read > 0, "the daemon closed the connection unexpectedly");
        serde_json::from_str(&line).expect("a JSON line")
    }

    pub async fn closes_within(&mut self, timeout: std::time::Duration) -> bool {
        let mut line = String::new();
        match tokio::time::timeout(timeout, self.read_line(&mut line)).await {
            Ok(Ok(0)) => true,
            Ok(Ok(_)) => panic!("the daemon sent an unexpected line: {line}"),
            Ok(Err(error)) => panic!("the connection failed: {error}"),
            Err(_elapsed) => false,
        }
    }
}

async fn open(endpoint: &Endpoint) -> ClientStream {
    #[cfg(unix)]
    {
        tokio::net::UnixStream::connect(endpoint.socket_path())
            .await
            .expect("the daemon must be listening")
    }
    #[cfg(windows)]
    {
        use tokio::net::windows::named_pipe::ClientOptions;

        const ERROR_PIPE_BUSY: i32 = 231;

        let deadline = std::time::Instant::now() + Duration::from_secs(5);
        loop {
            match ClientOptions::new().open(endpoint.socket_path()) {
                Ok(client) => return client,
                Err(error)
                    if error.raw_os_error() == Some(ERROR_PIPE_BUSY)
                        && std::time::Instant::now() < deadline =>
                {
                    tokio::time::sleep(Duration::from_millis(1)).await;
                }
                Err(error) => panic!(
                    "cannot open the endpoint {}: {error}",
                    endpoint.socket_path().display()
                ),
            }
        }
    }
}

pub fn is_disconnect(error: &std::io::Error) -> bool {
    #[cfg(windows)]
    {
        matches!(
            error.kind(),
            std::io::ErrorKind::ConnectionReset | std::io::ErrorKind::BrokenPipe
        ) || matches!(error.raw_os_error(), Some(109) | Some(232) | Some(233))
    }
    #[cfg(not(windows))]
    {
        matches!(
            error.kind(),
            std::io::ErrorKind::ConnectionReset | std::io::ErrorKind::BrokenPipe
        )
    }
}

pub fn case(name: &str, run: impl FnOnce()) {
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

pub async fn case_local(name: &str, run: impl std::future::Future<Output = ()> + 'static) {
    let local = tokio::task::LocalSet::new();
    let outcome = local
        .run_until(async move { tokio::task::spawn_local(run).await })
        .await;
    if let Err(error) = outcome {
        panic!("case `{name}` failed: {error}");
    }
}

pub async fn shut_down(endpoint: &Endpoint) {
    let mut client = Client::connect(endpoint).await;
    let response = client.call(hand_contracts::METHOD_DAEMON_STOP, 9_999).await;
    assert!(response.error.is_none(), "stop failed: {response:?}");
}

#[cfg(test)]
mod tests {
    use super::{case, is_disconnect};
    use std::io::{Error, ErrorKind};

    /// Every error the host reports as a peer that went away is a disconnect,
    /// including the Windows named-pipe codes on the host that has them.
    #[test]
    fn disconnect_classification_accepts_the_disconnect_kinds() {
        case("reset and broken pipe", || {
            for kind in [ErrorKind::ConnectionReset, ErrorKind::BrokenPipe] {
                assert!(
                    is_disconnect(&Error::new(kind, "peer closed")),
                    "{kind:?} is a disconnect"
                );
            }
        });

        #[cfg(windows)]
        case("the Windows pipe errors", || {
            for code in [109, 232, 233] {
                assert!(
                    is_disconnect(&Error::from_raw_os_error(code)),
                    "Windows named-pipe error {code} is a disconnect"
                );
            }
        });

        #[cfg(not(windows))]
        case("the Windows pipe codes off Windows", || {
            for code in [109, 232, 233] {
                assert!(
                    !is_disconnect(&Error::from_raw_os_error(code)),
                    "Windows-only pipe code {code} is not a disconnect on this host"
                );
            }
        });
    }

    #[test]
    fn disconnect_classification_rejects_unrelated_errors() {
        for kind in [
            ErrorKind::InvalidData,
            ErrorKind::TimedOut,
            ErrorKind::PermissionDenied,
            ErrorKind::NotFound,
        ] {
            assert!(
                !is_disconnect(&Error::new(kind, "unrelated")),
                "{kind:?} is not a disconnect"
            );
        }
        assert!(
            !is_disconnect(&Error::from_raw_os_error(5)),
            "an unrelated raw OS error is not a disconnect"
        );
    }
}
