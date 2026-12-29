use std::collections::HashMap;
use std::path::Path;
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::{Arc, Mutex, Weak};
use std::time::{Duration, Instant};

use tokio::sync::mpsc::{UnboundedReceiver, UnboundedSender};
use tokio::sync::{oneshot, watch};

use crate::channel::config::DeclaredChannel;
use hand_contracts::{CallArg, CanonicalChannel, ChannelTransport, ErrorKind};
use hand_control_link::link::StreamSink as LinkStreamSink;
use hand_control_link::message::{
    DescribeResult, StreamFrame, StreamFrames, StreamOpenResult, Transport, UartSettings,
};

use crate::discovery::{discover_interface_maps, DiscoveryError};
use crate::plugin::{self, Manifest};
use crate::plugin_package::{inspect, MANIFEST_TYPE, SCRIPT_TYPE};
use crate::repl::{
    ReplBackend, ReplBackendFactory, ReplError, SessionReplFactory, TransportError, CALL_BUDGET,
    REPL_STREAM,
};

pub const PACKAGE_PATH: &str = "/product/plugin.pkg";

/// The board's answer when a stream is opened a second time: one session owns
/// one open, so this answer means the stream is already the session's.
const ALREADY_OPEN: &str = "stream: already open";

/// What the board answers a `stream.open` for the REPL stream.
const REPL_STREAM_OPEN: StreamOpenResult = StreamOpenResult {
    transport: Transport::Uart,
    frames: StreamFrames::Bytes,
};

/// The detail a refused `repl:0` open carries to the caller.
fn repl_stream_refused(hw_id: &str, detail: &str) -> String {
    format!("the repl:0 stream of board {hw_id} cannot open: {detail}")
}

pub(crate) fn publish_hint(hw_id: &str) -> String {
    format!("run `hand device setup --from <FILE> --device {hw_id}` to publish it")
}

pub(crate) fn republish_hint(hw_id: &str) -> String {
    format!("publish the package again with `hand device setup --from <FILE> --device {hw_id}`")
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PingReading {
    pub protocol: u32,
    pub firmware: String,
    pub uptime: u64,
    pub heartbeat: u32,
}

pub trait ControlBackend: Send {
    fn ping(&mut self) -> Result<PingReading, String>;

    fn describe(&mut self) -> Result<DescribeResult, DescribeError>;

    fn put_file(&mut self, path: &str, data: &[u8]) -> Result<(), String>;

    fn get_file(&mut self, path: &str) -> Result<Vec<u8>, ReadError>;

    fn stream_open(&mut self, stream: u16) -> Result<StreamOpenResult, String>;

    fn stream_close(&mut self, stream: u16) -> Result<(), String>;

    fn stream_configure(&mut self, stream: u16, settings: &UartSettings) -> Result<(), String>;

    fn stream_write(&mut self, stream: u16, data: &[u8]) -> Result<u32, String>;

    fn idle(&mut self, bound: std::time::Duration) -> Result<(), String>;
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct DescribeError {
    pub kind: Option<hand_control_link::message::ErrorKind>,
    pub detail: String,
}

impl DescribeError {
    #[must_use]
    pub fn transport(detail: impl Into<String>) -> Self {
        Self {
            kind: None,
            detail: detail.into(),
        }
    }

    #[must_use]
    pub fn board(kind: hand_control_link::message::ErrorKind, detail: impl Into<String>) -> Self {
        Self {
            kind: Some(kind),
            detail: detail.into(),
        }
    }
}

impl std::fmt::Display for DescribeError {
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        formatter.write_str(&self.detail)
    }
}

impl std::error::Error for DescribeError {}

impl From<String> for DescribeError {
    fn from(detail: String) -> Self {
        Self::transport(detail)
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ReadError {
    pub kind: Option<&'static str>,
    pub detail: String,
}

const PATH_UNKNOWN: &str = "path-unknown";

impl ReadError {
    #[must_use]
    pub fn transport(detail: impl Into<String>) -> Self {
        Self {
            kind: None,
            detail: detail.into(),
        }
    }

    #[must_use]
    pub fn board(kind: &'static str, detail: impl Into<String>) -> Self {
        Self {
            kind: Some(kind),
            detail: detail.into(),
        }
    }

    #[must_use]
    pub fn is_path_unknown(&self) -> bool {
        self.kind == Some(PATH_UNKNOWN)
    }
}

impl std::fmt::Display for ReadError {
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        formatter.write_str(&self.detail)
    }
}

impl std::error::Error for ReadError {}

impl From<String> for ReadError {
    fn from(detail: String) -> Self {
        Self::transport(detail)
    }
}

pub trait ControlBackendFactory: Send + Sync {
    fn open(
        &self,
        port: &str,
        sink: Arc<dyn LinkStreamSink>,
    ) -> Result<Box<dyn ControlBackend>, String>;
}

#[derive(Debug, Default, Clone, Copy)]
pub struct SystemControlBackends;

impl ControlBackendFactory for SystemControlBackends {
    fn open(
        &self,
        port: &str,
        sink: Arc<dyn LinkStreamSink>,
    ) -> Result<Box<dyn ControlBackend>, String> {
        let stream = hand_control_link::serial::open(port).map_err(|error| error.to_string())?;
        let mut link = hand_control_link::link::Link::new(stream);
        link.set_stream_sink(Some(sink));
        Ok(Box::new(LinkBackend { link }))
    }
}

struct LinkBackend {
    link: hand_control_link::link::Link<hand_control_link::serial::Port>,
}

impl ControlBackend for LinkBackend {
    fn ping(&mut self) -> Result<PingReading, String> {
        self.link
            .ping()
            .map_err(|error| error.to_string())
            .map(|result| PingReading {
                protocol: result.protocol,
                firmware: result.firmware,
                uptime: result.uptime,
                heartbeat: result.mp_runtime.heartbeat,
            })
    }

    fn describe(&mut self) -> Result<DescribeResult, DescribeError> {
        self.link.describe().map_err(|error| {
            let detail = error.to_string();
            match error {
                hand_control_link::link::Error::Wire(wire) => {
                    DescribeError::board(wire.kind, detail)
                }
                _ => DescribeError::transport(detail),
            }
        })
    }

    fn put_file(&mut self, path: &str, data: &[u8]) -> Result<(), String> {
        self.link
            .put_file(path, data)
            .map_err(|error| error.to_string())
    }

    fn get_file(&mut self, path: &str) -> Result<Vec<u8>, ReadError> {
        self.link.get_file(path).map_err(|error| {
            let detail = error.to_string();
            match error {
                hand_control_link::link::Error::Wire(wire) => {
                    ReadError::board(wire.kind.as_str(), detail)
                }
                _ => ReadError::transport(detail),
            }
        })
    }

    fn stream_open(&mut self, stream: u16) -> Result<StreamOpenResult, String> {
        self.link
            .stream_open(stream)
            .map_err(|error| error.to_string())
    }

    fn stream_close(&mut self, stream: u16) -> Result<(), String> {
        self.link
            .stream_close(stream)
            .map_err(|error| error.to_string())
    }

    fn stream_configure(&mut self, stream: u16, settings: &UartSettings) -> Result<(), String> {
        self.link
            .stream_configure(stream, settings)
            .map_err(|error| error.to_string())
    }

    fn stream_write(&mut self, stream: u16, data: &[u8]) -> Result<u32, String> {
        self.link
            .stream_write(stream, data)
            .map_err(|error| error.to_string())
    }

    fn idle(&mut self, bound: std::time::Duration) -> Result<(), String> {
        self.link.idle(bound).map_err(|error| error.to_string())
    }
}

#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Bench {
    pub boards: Vec<Board>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Board {
    pub hw_id: String,
    pub control_port: String,
    pub model: Option<String>,
}

impl Bench {
    fn board(&self, hw_id: &str) -> Option<&Board> {
        self.boards.iter().find(|board| board.hw_id == hw_id)
    }

    #[must_use]
    pub fn port(&self, hw_id: &str) -> Option<&str> {
        self.board(hw_id).map(|board| board.control_port.as_str())
    }

    pub fn select(&self, selector: Option<&str>) -> Result<Selected, DiscoveryError> {
        match selector {
            Some(selector) => {
                if let Some(board) = self.board(selector) {
                    return Ok(Selected {
                        hw_id: board.hw_id.clone(),
                        dut: self.dut(&board.hw_id),
                        port: board.control_port.clone(),
                    });
                }
                Err(selector_not_found(selector, SELECT_HINT))
            }
            None => match self.boards.as_slice() {
                [] => Err(DiscoveryError::channel(
                    ErrorKind::ChannelNotFound,
                    "no board enumerates a control port",
                )
                .with_hint(SELECT_HINT)),
                [only] => Ok(Selected {
                    hw_id: only.hw_id.clone(),
                    dut: self.dut(&only.hw_id),
                    port: only.control_port.clone(),
                }),
                several => {
                    let candidates: Vec<String> = several
                        .iter()
                        .map(|board| match &board.model {
                            Some(model) => format!("{} (model {model})", board.hw_id),
                            None => board.hw_id.clone(),
                        })
                        .collect();
                    Err(DiscoveryError::channel(
                        ErrorKind::ChannelAttributionAmbiguous,
                        format!(
                            "more than one board enumerates a control port: {}; this request \
                             names none of them",
                            candidates.join(", ")
                        ),
                    )
                    .with_hint(SELECT_HINT))
                }
            },
        }
    }

    #[must_use]
    pub fn dut(&self, hw_id: &str) -> String {
        self.board(hw_id)
            .and_then(|board| board.model.clone())
            .unwrap_or_else(|| hw_id.to_owned())
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Selected {
    pub hw_id: String,
    pub dut: String,
    pub port: String,
}

const SELECT_HINT: &str =
    "name one board with `--device <hw_id>`; `hand device list` reports the boards that \
     enumerate";

pub(crate) fn selector_not_found(selector: &str, hint: &'static str) -> DiscoveryError {
    DiscoveryError::channel(
        ErrorKind::ChannelNotFound,
        format!("no board matches `{selector}`: it is not the hw_id of a board that enumerates"),
    )
    .with_hint(hint)
}

pub trait BenchSource: Send + Sync {
    fn bench(&self) -> Result<Bench, DiscoveryError>;
}

#[derive(Debug, Default, Clone, Copy)]
pub struct SystemBench;

impl BenchSource for SystemBench {
    fn bench(&self) -> Result<Bench, DiscoveryError> {
        let maps = discover_interface_maps()?;
        Ok(Bench {
            boards: maps
                .ports
                .iter()
                .map(|(hw_id, port)| Board {
                    hw_id: hw_id.clone(),
                    control_port: port.clone(),
                    model: None,
                })
                .collect(),
        })
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum CallScript {
    Local(Arc<[u8]>),
    Board,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct CallOutput {
    pub stdout: Vec<u8>,
    pub truncated: bool,
    pub injected: bool,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum CallFailure {
    Offline(String),
    Expired,
    PackageAbsent(String),
    PackageInvalid(String),
    Raised {
        injection: bool,
        traceback: String,
        truncated: bool,
    },
}

impl std::fmt::Display for CallFailure {
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            CallFailure::Offline(detail) => formatter.write_str(detail),
            CallFailure::Expired => {
                write!(
                    formatter,
                    "the {} s call budget expired and the exchange was interrupted",
                    CALL_BUDGET.as_secs()
                )
            }
            CallFailure::PackageAbsent(detail) => formatter.write_str(detail),
            CallFailure::PackageInvalid(detail) => formatter.write_str(detail),
            CallFailure::Raised { traceback, .. } => formatter.write_str(traceback),
        }
    }
}

impl std::error::Error for CallFailure {}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum CachedPackage {
    Valid {
        bytes: Arc<[u8]>,
        manifest: Manifest,
    },
    Invalid {
        bytes: Arc<[u8]>,
        reason: String,
    },
}

impl CachedPackage {
    #[must_use]
    pub fn model(&self) -> Option<&str> {
        match self {
            CachedPackage::Valid { manifest, .. } => Some(&manifest.model),
            CachedPackage::Invalid { .. } => None,
        }
    }
}

fn classify_package(bytes: Arc<[u8]>) -> CachedPackage {
    match read_manifest(&bytes) {
        Ok(manifest) => {
            let declared = manifest.channels.iter().map(|entry| {
                (
                    CanonicalChannel::parse(&entry.channel)
                        .expect("document rules checked the locator"),
                    DeclaredChannel {
                        transport: ChannelTransport::Uart,
                        firmware_driven: false,
                        stream: None,
                    },
                )
            });
            match crate::channel::config::settings_for(declared, Some(&manifest)) {
                Ok(_) => CachedPackage::Valid { bytes, manifest },
                Err(error) => CachedPackage::Invalid {
                    bytes,
                    reason: error.message,
                },
            }
        }
        Err(reason) => CachedPackage::Invalid { bytes, reason },
    }
}

pub(crate) fn read_manifest(bytes: &[u8]) -> Result<Manifest, String> {
    let layout = inspect(bytes).map_err(|error| error.to_string())?;
    let section = layout
        .sections
        .iter()
        .find(|section| section.kind == MANIFEST_TYPE)
        .ok_or_else(|| "the package carries no manifest section".to_owned())?;
    let start = section.offset as usize;
    let end = start + section.length as usize;
    let text = std::str::from_utf8(&bytes[start..end])
        .map_err(|error| format!("the manifest section is not UTF-8 text: {error}"))?;
    plugin::validate_manifest(Path::new(PACKAGE_PATH), text).map_err(|error| error.message)
}

#[derive(Debug, Clone, PartialEq, Eq)]
struct CachedDescription {
    port: String,
    description: DescribeResult,
}

pub trait StreamRoute: Send + Sync {
    fn frame(&self, data: &[u8]);

    fn ended(&self);

    fn written(&self, bytes: u64, at: std::time::Instant);
}

/// The session's stream routes, in two lifetimes.
///
/// Each stream carries at most one bound route - the channel's delivery route
/// the manager installs with [`StreamRoutes::bind`] and replaces whenever it
/// rebinds, periodically or on a settings change. Beside it, an exchange
/// attaches a capture for its own lifetime with [`StreamRoutes::attach`]: the
/// frames the session dispatches during the exchange reach the framing beside
/// any channel route that is bound. The two are kept apart because a rebind
/// replaces the channel's route, never the exchange's capture - an exchange
/// whose stream is re-bound mid-turn keeps reading the frames it is waiting
/// for.
#[derive(Default)]
struct StreamRoutes {
    bound: Mutex<HashMap<u16, Arc<dyn StreamRoute>>>,
    captures: Mutex<HashMap<u16, Vec<Arc<dyn StreamRoute>>>>,
}

impl StreamRoutes {
    fn end_all(&self) {
        let mut bound = self.bound.lock().expect("the stream routes");
        for (_, route) in bound.drain() {
            route.ended();
        }
        let mut captures = self.captures.lock().expect("the stream routes");
        for (_, routes) in captures.drain() {
            for route in routes {
                route.ended();
            }
        }
    }

    fn bind(&self, stream: u16, route: Arc<dyn StreamRoute>) {
        self.bound
            .lock()
            .expect("the stream routes")
            .insert(stream, route);
    }

    fn bound_route(&self, stream: u16) -> Option<Arc<dyn StreamRoute>> {
        self.bound
            .lock()
            .expect("the stream routes")
            .get(&stream)
            .cloned()
    }

    fn attach(&self, stream: u16, route: Arc<dyn StreamRoute>) {
        self.captures
            .lock()
            .expect("the stream routes")
            .entry(stream)
            .or_default()
            .push(route);
    }

    fn detach(&self, stream: u16, route: &Arc<dyn StreamRoute>) {
        if let Some(routes) = self
            .captures
            .lock()
            .expect("the stream routes")
            .get_mut(&stream)
        {
            routes.retain(|held| !Arc::ptr_eq(held, route));
        }
    }

    /// The routes one stream's frame reaches now: the stream's bound route,
    /// then the captures attached for running exchanges.
    fn targets(&self, stream: u16) -> Vec<Arc<dyn StreamRoute>> {
        let bound = self.bound.lock().expect("the stream routes");
        let captures = self.captures.lock().expect("the stream routes");
        let mut targets = Vec::new();
        if let Some(route) = bound.get(&stream) {
            targets.push(Arc::clone(route));
        }
        if let Some(routes) = captures.get(&stream) {
            targets.extend(routes.iter().cloned());
        }
        targets
    }
}

struct SessionSink {
    routes: Arc<StreamRoutes>,
}

impl LinkStreamSink for SessionSink {
    fn stream_frame(&self, frame: &StreamFrame) {
        let targets = self.routes.targets(frame.stream);
        for route in targets {
            route.frame(&frame.data);
        }
    }
}

/// The boards whose REPL exchange is running right now: the daemon-internal
/// reservation a call or a warm-up holds on its board's `repl:0` while its
/// exchange runs, consulted by the channel surfaces that must refuse input on
/// a channel an exchange is using.
#[derive(Default)]
pub struct Reservations(Mutex<HashMap<String, HeldBoard>>);

#[derive(Default)]
struct HeldBoard {
    last_epoch: u64,
    held: bool,
}

impl Reservations {
    pub fn hold(&self, hw_id: &str) {
        let mut held = self.0.lock().expect("the exchange reservations");
        let board = held.entry(hw_id.to_owned()).or_default();
        board.last_epoch += 1;
        board.held = true;
    }

    pub fn release(&self, hw_id: &str) {
        if let Some(board) = self
            .0
            .lock()
            .expect("the exchange reservations")
            .get_mut(hw_id)
        {
            board.held = false;
        }
    }

    #[must_use]
    pub fn is_held(&self, hw_id: &str) -> bool {
        self.0
            .lock()
            .expect("the exchange reservations")
            .get(hw_id)
            .is_some_and(|board| board.held)
    }

    /// Which exchange currently holds the board: a counter that advances on
    /// every hold and survives the release, so a refusal notice latched for
    /// one exchange cannot silence the next exchange's first refusal. Zero
    /// names no exchange.
    #[must_use]
    pub fn epoch(&self, hw_id: &str) -> u64 {
        self.0
            .lock()
            .expect("the exchange reservations")
            .get(hw_id)
            .filter(|board| board.held)
            .map(|board| board.last_epoch)
            .unwrap_or(0)
    }
}

enum StreamOp {
    Open(oneshot::Sender<Result<StreamOpenResult, String>>),
    Close(oneshot::Sender<Result<(), String>>),
    Configure(UartSettings, oneshot::Sender<Result<(), String>>),
    Write {
        data: Vec<u8>,
        reply: oneshot::Sender<Result<u32, String>>,
    },
}

enum Turn {
    Status(oneshot::Sender<Result<PingReading, String>>),
    Describe(oneshot::Sender<Result<DescribeResult, DescribeError>>),
    Provision {
        path: String,
        data: Arc<[u8]>,
        reply: oneshot::Sender<Result<usize, String>>,
    },
    Read {
        path: String,
        reply: oneshot::Sender<Result<Vec<u8>, ReadError>>,
    },
    Call {
        source: CallScript,
        function: String,
        args: Vec<CallArg>,
        reply: oneshot::Sender<Result<CallOutput, CallFailure>>,
    },
    Warm {
        source: CallScript,
    },
    Stream {
        stream: u16,
        op: StreamOp,
    },
}

impl Turn {
    fn reply_is_closed(&self) -> bool {
        match self {
            Turn::Status(reply) => reply.is_closed(),
            Turn::Describe(reply) => reply.is_closed(),
            Turn::Provision { reply, .. } => reply.is_closed(),
            Turn::Read { reply, .. } => reply.is_closed(),
            Turn::Call { reply, .. } => reply.is_closed(),
            Turn::Stream { op, .. } => match op {
                StreamOp::Open(reply) => reply.is_closed(),
                StreamOp::Close(reply) => reply.is_closed(),
                StreamOp::Configure(_, reply) => reply.is_closed(),
                StreamOp::Write { reply, .. } => reply.is_closed(),
            },
            Turn::Warm { .. } => false,
        }
    }

    fn is_warm(&self) -> bool {
        matches!(self, Turn::Warm { .. })
    }

    fn fail(self, detail: String) {
        match self {
            Turn::Status(reply) => {
                let _ = reply.send(Err(detail));
            }
            Turn::Describe(reply) => {
                let _ = reply.send(Err(DescribeError::transport(detail)));
            }
            Turn::Provision { reply, .. } => {
                let _ = reply.send(Err(detail));
            }
            Turn::Read { reply, .. } => {
                let _ = reply.send(Err(ReadError::transport(detail)));
            }
            Turn::Call { reply, .. } => {
                let _ = reply.send(Err(CallFailure::Offline(detail)));
            }
            Turn::Stream { op, .. } => match op {
                StreamOp::Open(reply) => {
                    let _ = reply.send(Err(detail));
                }
                StreamOp::Close(reply) => {
                    let _ = reply.send(Err(detail));
                }
                StreamOp::Configure(_, reply) => {
                    let _ = reply.send(Err(detail));
                }
                StreamOp::Write { reply, .. } => {
                    let _ = reply.send(Err(detail));
                }
            },
            Turn::Warm { .. } => {}
        }
    }
}

struct Session {
    port: String,
    generation: u64,
    commands: UnboundedSender<Turn>,
    warmed: AtomicBool,
    package_judged: AtomicBool,
    repl_open: Arc<AtomicBool>,
    routes: Arc<StreamRoutes>,
}

pub struct Control {
    backends: Arc<dyn ControlBackendFactory>,
    bench: Arc<dyn BenchSource>,
    repls: Arc<dyn ReplBackendFactory>,
    sessions: Arc<Mutex<HashMap<String, Arc<Session>>>>,
    packages: Arc<Mutex<HashMap<String, CachedPackage>>>,
    descriptions: Arc<Mutex<HashMap<String, CachedDescription>>>,
    stored: watch::Sender<u64>,
    generations: AtomicU64,
    reservations: Arc<Reservations>,
}

impl Control {
    pub fn with(backends: Arc<dyn ControlBackendFactory>, bench: Arc<dyn BenchSource>) -> Self {
        Self::with_repl(backends, bench, Arc::new(SessionReplFactory))
    }

    pub fn with_repl(
        backends: Arc<dyn ControlBackendFactory>,
        bench: Arc<dyn BenchSource>,
        repls: Arc<dyn ReplBackendFactory>,
    ) -> Self {
        Self {
            backends,
            bench,
            repls,
            sessions: Arc::new(Mutex::new(HashMap::new())),
            packages: Arc::new(Mutex::new(HashMap::new())),
            descriptions: Arc::new(Mutex::new(HashMap::new())),
            stored: watch::channel(0u64).0,
            generations: AtomicU64::new(0),
            reservations: Arc::new(Reservations::default()),
        }
    }

    /// The reservation map this control holds for its boards' REPL exchanges;
    /// the channel surfaces consult it to refuse input on `repl:0` while an
    /// exchange runs.
    #[must_use]
    pub fn reservations(&self) -> Arc<Reservations> {
        Arc::clone(&self.reservations)
    }

    pub fn system() -> Self {
        Self::with(Arc::new(SystemControlBackends), Arc::new(SystemBench))
    }

    pub fn bench(&self) -> Result<Bench, DiscoveryError> {
        let mut bench = self.bench.bench()?;
        self.forget_absent(&bench.boards);
        for board in &mut bench.boards {
            board.model = self
                .package(&board.hw_id)
                .and_then(|entry| entry.model().map(str::to_owned));
        }
        Ok(bench)
    }

    fn forget_absent(&self, boards: &[Board]) {
        let enumerated = |hw_id: &str| boards.iter().any(|board| board.hw_id == hw_id);
        {
            let mut sessions = self.sessions.lock().expect("the control session map");
            sessions.retain(|hw_id, _| enumerated(hw_id));
        }
        {
            let mut packages = self.packages.lock().expect("the package cache");
            packages.retain(|hw_id, _| enumerated(hw_id));
        }
        {
            let mut descriptions = self.descriptions.lock().expect("the description cache");
            descriptions.retain(|hw_id, entry| {
                boards
                    .iter()
                    .any(|board| board.hw_id == *hw_id && board.control_port == entry.port)
            });
        }
    }

    #[must_use]
    pub fn cached_description(&self, hw_id: &str, port: &str) -> Option<DescribeResult> {
        let mut descriptions = self.descriptions.lock().expect("the description cache");
        match descriptions.get(hw_id) {
            Some(entry) if entry.port == port => Some(entry.description.clone()),
            Some(_) => {
                descriptions.remove(hw_id);
                None
            }
            None => None,
        }
    }

    pub async fn describe(&self, hw_id: &str, port: &str) -> Result<DescribeResult, DescribeError> {
        if let Some(description) = self.cached_description(hw_id, port) {
            return Ok(description);
        }
        let (reply, answer) = oneshot::channel();
        let session = self.enqueue(hw_id, port, Turn::Describe(reply))?;
        self.answer(hw_id, session, answer, |_| true).await
    }

    #[must_use]
    pub fn package(&self, hw_id: &str) -> Option<CachedPackage> {
        self.packages
            .lock()
            .expect("the package cache")
            .get(hw_id)
            .cloned()
    }

    #[must_use]
    pub fn packages(&self) -> HashMap<String, CachedPackage> {
        self.packages.lock().expect("the package cache").clone()
    }

    pub async fn package_or_fill(&self, hw_id: &str, bound: Duration) -> Option<CachedPackage> {
        let mut stored = self.stored.subscribe();
        let deadline = tokio::time::Instant::now() + bound;
        loop {
            if let Some(package) = self.package(hw_id) {
                return Some(package);
            }
            let remaining = deadline.saturating_duration_since(tokio::time::Instant::now());
            if remaining.is_zero() {
                return None;
            }
            if tokio::time::timeout(remaining, stored.changed())
                .await
                .is_err()
            {
                return None;
            }
        }
    }

    #[must_use]
    pub fn package_needs_fill(&self, hw_id: &str, control_port: &str) -> bool {
        let sessions = self.sessions.lock().expect("the control session map");
        sessions.get(hw_id).is_none_or(|session| {
            session.port != control_port
                || session.commands.is_closed()
                || !session.package_judged.load(Ordering::SeqCst)
        })
    }

    pub async fn ping(&self, hw_id: &str, port: &str) -> Result<PingReading, String> {
        let (reply, answer) = oneshot::channel();
        let session = self.enqueue(hw_id, port, Turn::Status(reply))?;
        self.answer(hw_id, session, answer, |_| true).await
    }

    pub async fn provision(
        &self,
        hw_id: &str,
        port: &str,
        path: &str,
        data: Arc<[u8]>,
    ) -> Result<usize, String> {
        let (reply, answer) = oneshot::channel();
        let turn = Turn::Provision {
            path: path.to_owned(),
            data: Arc::clone(&data),
            reply,
        };
        let session = self.enqueue(hw_id, port, turn)?;
        self.answer(hw_id, Arc::clone(&session), answer, |_| true)
            .await
    }

    pub async fn read(&self, hw_id: &str, port: &str, path: &str) -> Result<Vec<u8>, ReadError> {
        let (reply, answer) = oneshot::channel();
        let turn = Turn::Read {
            path: path.to_owned(),
            reply,
        };
        let session = self.enqueue(hw_id, port, turn).map_err(ReadError::from)?;
        self.answer(hw_id, Arc::clone(&session), answer, |error: &ReadError| {
            error.kind.is_none()
        })
        .await
    }

    pub async fn call(
        &self,
        hw_id: &str,
        control_port: &str,
        source: CallScript,
        function: &str,
        args: &[CallArg],
    ) -> Result<CallOutput, CallFailure> {
        let (reply, answer) = oneshot::channel();
        let turn = Turn::Call {
            source,
            function: function.to_owned(),
            args: args.to_vec(),
            reply,
        };
        let session = self
            .enqueue(hw_id, control_port, turn)
            .map_err(CallFailure::Offline)?;
        session.warmed.store(true, Ordering::SeqCst);
        match answer.await {
            Ok(result) => result,
            Err(_) => Err(CallFailure::Offline(SESSION_ENDED.to_owned())),
        }
    }

    #[must_use]
    pub fn warm_needed(&self, hw_id: &str, port: &str) -> bool {
        let sessions = self.sessions.lock().expect("the control session map");
        sessions.get(hw_id).is_none_or(|session| {
            session.port != port
                || session.commands.is_closed()
                || !session.warmed.load(Ordering::SeqCst)
        })
    }

    pub fn warm(&self, hw_id: &str, control_port: &str, source: CallScript) {
        let session = self.session(hw_id, control_port);
        if session.warmed.swap(true, Ordering::SeqCst) {
            return;
        }
        let turn = Turn::Warm { source };
        if let Ok(taken) = self.enqueue(hw_id, control_port, turn) {
            if !Arc::ptr_eq(&session, &taken) {
                taken.warmed.store(true, Ordering::SeqCst);
            }
        }
    }

    pub fn warm_published(&self, hw_id: &str, control_port: &str, source: CallScript) {
        let turn = Turn::Warm { source };
        let _ = self.enqueue(hw_id, control_port, turn);
    }

    pub fn shutdown(&self) {
        self.sessions
            .lock()
            .expect("the control session map")
            .clear();
        self.packages.lock().expect("the package cache").clear();
        self.descriptions
            .lock()
            .expect("the description cache")
            .clear();
    }

    fn enqueue(&self, hw_id: &str, port: &str, turn: Turn) -> Result<Arc<Session>, String> {
        let session = self.session(hw_id, port);
        match session.commands.send(turn) {
            Ok(()) => Ok(session),
            Err(error) => {
                self.forget(hw_id, &session);
                let fresh = self.session(hw_id, port);
                fresh
                    .commands
                    .send(error.0)
                    .map_err(|_| SESSION_ENDED.to_owned())?;
                Ok(fresh)
            }
        }
    }

    fn session(&self, hw_id: &str, port: &str) -> Arc<Session> {
        let mut sessions = self.sessions.lock().expect("the control session map");
        if let Some(held) = sessions.get(hw_id) {
            if held.port == port && !held.commands.is_closed() {
                return Arc::clone(held);
            }
            self.packages
                .lock()
                .expect("the package cache")
                .remove(hw_id);
            if held.port != port {
                self.descriptions
                    .lock()
                    .expect("the description cache")
                    .remove(hw_id);
            }
        }
        let generation = self.generations.fetch_add(1, Ordering::SeqCst) + 1;
        let (commands, receiver) = tokio::sync::mpsc::unbounded_channel();
        let routes = Arc::new(StreamRoutes::default());
        let repl_open = Arc::new(AtomicBool::new(false));
        let session = Arc::new(Session {
            port: port.to_owned(),
            generation,
            commands,
            warmed: AtomicBool::new(false),
            package_judged: AtomicBool::new(false),
            repl_open: Arc::clone(&repl_open),
            routes: Arc::clone(&routes),
        });
        let backends = Arc::clone(&self.backends);
        let repls = Arc::clone(&self.repls);
        let reservations = Arc::clone(&self.reservations);
        let sessions_for_worker = Arc::downgrade(&self.sessions);
        let routes_for_worker = Arc::clone(&routes);
        let repl_open_for_worker = Arc::clone(&repl_open);
        let packages = Arc::clone(&self.packages);
        let descriptions = Arc::clone(&self.descriptions);
        let stored = self.stored.clone();
        let opened_port = port.to_owned();
        let board = hw_id.to_owned();
        let session_for_worker = Arc::downgrade(&session);
        std::thread::Builder::new()
            .name("hand-control".to_owned())
            .spawn(move || {
                let mut receiver = receiver;
                run(
                    opened_port,
                    board,
                    Cache {
                        sessions: sessions_for_worker,
                        packages,
                        descriptions,
                        stored,
                        generation,
                    },
                    &mut receiver,
                    backends.as_ref(),
                    repls.as_ref(),
                    &SessionRefs {
                        routes: &routes_for_worker,
                        repl_open: &repl_open_for_worker,
                        package_judged: session_for_worker,
                        reservations: &reservations,
                    },
                );
            })
            .expect("a control session thread");
        sessions.insert(hw_id.to_owned(), Arc::clone(&session));
        session
    }

    fn forget(&self, hw_id: &str, session: &Arc<Session>) {
        let mut sessions = self.sessions.lock().expect("the control session map");
        if sessions
            .get(hw_id)
            .is_some_and(|held| held.generation == session.generation)
        {
            sessions.remove(hw_id);
        }
    }

    pub fn bind_stream(
        &self,
        hw_id: &str,
        port: &str,
        stream: u16,
        route: Arc<dyn StreamRoute>,
    ) -> Option<u64> {
        let sessions = self.sessions.lock().expect("the control session map");
        let session = sessions.get(hw_id)?;
        if session.port != port || session.commands.is_closed() {
            return None;
        }
        session.routes.bind(stream, route);
        Some(session.generation)
    }

    pub async fn stream_open(
        &self,
        hw_id: &str,
        port: &str,
        stream: u16,
    ) -> Result<StreamOpenResult, String> {
        if stream == REPL_STREAM {
            let session = self.session(hw_id, port);
            if session.repl_open.load(Ordering::SeqCst) {
                return Ok(REPL_STREAM_OPEN);
            }
        }
        self.stream_turn(hw_id, port, stream, StreamOp::Open).await
    }

    pub async fn stream_close(&self, hw_id: &str, port: &str, stream: u16) -> Result<(), String> {
        self.stream_turn(hw_id, port, stream, StreamOp::Close).await
    }

    async fn stream_turn<T>(
        &self,
        hw_id: &str,
        port: &str,
        stream: u16,
        op: impl FnOnce(oneshot::Sender<Result<T, String>>) -> StreamOp,
    ) -> Result<T, String> {
        let (reply, answer) = oneshot::channel();
        let session = self.enqueue(
            hw_id,
            port,
            Turn::Stream {
                stream,
                op: op(reply),
            },
        )?;
        self.answer(hw_id, session, answer, |_| true).await
    }

    pub async fn stream_configure(
        &self,
        hw_id: &str,
        port: &str,
        stream: u16,
        settings: UartSettings,
    ) -> Result<(), String> {
        let (reply, answer) = oneshot::channel();
        let session = self.enqueue(
            hw_id,
            port,
            Turn::Stream {
                stream,
                op: StreamOp::Configure(settings, reply),
            },
        )?;
        self.answer(hw_id, session, answer, |_| true).await
    }

    pub async fn stream_write(
        &self,
        hw_id: &str,
        port: &str,
        stream: u16,
        data: Vec<u8>,
    ) -> Result<u32, String> {
        let (reply, answer) = oneshot::channel();
        let session = self.enqueue(
            hw_id,
            port,
            Turn::Stream {
                stream,
                op: StreamOp::Write { data, reply },
            },
        )?;
        self.answer(hw_id, session, answer, |_| true).await
    }

    async fn answer<T, E: From<String>>(
        &self,
        hw_id: &str,
        session: Arc<Session>,
        answer: oneshot::Receiver<Result<T, E>>,
        fatal: impl FnOnce(&E) -> bool,
    ) -> Result<T, E> {
        match answer.await {
            Ok(Ok(value)) => Ok(value),
            Ok(Err(error)) => {
                if fatal(&error) {
                    self.forget(hw_id, &session);
                }
                Err(error)
            }
            Err(_) => {
                self.forget(hw_id, &session);
                Err(SESSION_ENDED.to_owned().into())
            }
        }
    }
}

fn with_live_session(
    sessions: &Mutex<HashMap<String, Arc<Session>>>,
    hw_id: &str,
    generation: u64,
    mutate: impl FnOnce(),
) {
    let sessions = sessions.lock().expect("the control session map");
    if sessions
        .get(hw_id)
        .is_some_and(|held| held.generation == generation)
    {
        mutate();
    }
}

fn store_fenced(
    sessions: &Mutex<HashMap<String, Arc<Session>>>,
    packages: &Mutex<HashMap<String, CachedPackage>>,
    stored: &watch::Sender<u64>,
    hw_id: &str,
    generation: u64,
    entry: CachedPackage,
) {
    with_live_session(sessions, hw_id, generation, || {
        packages
            .lock()
            .expect("the package cache")
            .insert(hw_id.to_owned(), entry);
        stored.send_modify(|count| *count += 1);
    });
}

struct Cache {
    sessions: Weak<Mutex<HashMap<String, Arc<Session>>>>,
    packages: Arc<Mutex<HashMap<String, CachedPackage>>>,
    descriptions: Arc<Mutex<HashMap<String, CachedDescription>>>,
    stored: watch::Sender<u64>,
    generation: u64,
}

fn store_description_fenced(
    sessions: &Mutex<HashMap<String, Arc<Session>>>,
    descriptions: &Mutex<HashMap<String, CachedDescription>>,
    hw_id: &str,
    generation: u64,
    port: String,
    description: DescribeResult,
) {
    with_live_session(sessions, hw_id, generation, || {
        descriptions
            .lock()
            .expect("the description cache")
            .insert(hw_id.to_owned(), CachedDescription { port, description });
    });
}

/// The session-scoped state a served turn uses: the routes its frames fan
/// out to, whether its stream 0 is open, the exchange reservations the
/// channel surfaces consult, and the `Weak<Session>` handle to its own
/// `package_judged` flag, which the worker sets before replying.
struct SessionRefs<'a> {
    routes: &'a Arc<StreamRoutes>,
    repl_open: &'a Arc<AtomicBool>,
    package_judged: Weak<Session>,
    reservations: &'a Reservations,
}

impl SessionRefs<'_> {
    fn mark_package_judged(&self) {
        if let Some(session) = self.package_judged.upgrade() {
            session.package_judged.store(true, Ordering::SeqCst);
        }
    }
}

fn run(
    port: String,
    hw_id: String,
    cache: Cache,
    commands: &mut UnboundedReceiver<Turn>,
    backends: &dyn ControlBackendFactory,
    repls: &dyn ReplBackendFactory,
    refs: &SessionRefs<'_>,
) {
    serve(&port, &hw_id, cache, commands, backends, repls, refs);
    refs.routes.end_all();
}

fn serve(
    port: &str,
    hw_id: &str,
    cache: Cache,
    commands: &mut UnboundedReceiver<Turn>,
    backends: &dyn ControlBackendFactory,
    repls: &dyn ReplBackendFactory,
    refs: &SessionRefs<'_>,
) {
    let mut backend: Option<Box<dyn ControlBackend>> = None;
    let mut repl: Option<HeldRepl> = None;
    while let Some(turn) = next_turn(commands, &mut backend) {
        if turn.reply_is_closed() {
            continue;
        }
        if backend.is_none() {
            match backends.open(
                port,
                Arc::new(SessionSink {
                    routes: Arc::clone(refs.routes),
                }),
            ) {
                Ok(opened) => backend = Some(opened),
                Err(detail) => {
                    let warming = turn.is_warm();
                    turn.fail(format!("cannot open the control port {port}: {detail}"));
                    if warming {
                        continue;
                    }
                    return;
                }
            }
        }
        let mut control = backend.as_deref_mut();
        let failed = match turn {
            Turn::Status(reply) => match control
                .as_deref_mut()
                .expect("a control backend was opened for a status turn")
                .ping()
            {
                Ok(reading) => {
                    let _ = reply.send(Ok(reading));
                    false
                }
                Err(detail) => {
                    let _ = reply.send(Err(detail));
                    true
                }
            },
            Turn::Describe(reply) => match control
                .as_deref_mut()
                .expect("a control backend was opened for a describe turn")
                .describe()
            {
                Ok(description) => {
                    if let Some(sessions) = cache.sessions.upgrade() {
                        store_description_fenced(
                            &sessions,
                            &cache.descriptions,
                            hw_id,
                            cache.generation,
                            port.to_owned(),
                            description.clone(),
                        );
                    }
                    let _ = reply.send(Ok(description));
                    false
                }
                Err(error) => {
                    let _ = reply.send(Err(error));
                    true
                }
            },
            Turn::Provision { path, data, reply } => {
                let open = control.expect("a control backend was opened for a provision turn");
                match publish(open, &path, data.as_ref()) {
                    Ok(size) => {
                        if path == PACKAGE_PATH {
                            refs.mark_package_judged();
                            if let Some(sessions) = cache.sessions.upgrade() {
                                store_fenced(
                                    &sessions,
                                    &cache.packages,
                                    &cache.stored,
                                    hw_id,
                                    cache.generation,
                                    classify_package(Arc::clone(&data)),
                                );
                            }
                        }
                        let _ = reply.send(Ok(size));
                        false
                    }
                    Err(detail) => {
                        let _ = reply.send(Err(detail));
                        true
                    }
                }
            }
            Turn::Stream { stream, op } => {
                let open = control
                    .as_deref_mut()
                    .expect("a control backend was opened for a stream turn");
                serve_stream_turn(open, stream, op, refs.repl_open)
            }
            Turn::Read { path, reply } => {
                let open = control.expect("a control backend was opened for a read turn");
                match open.get_file(&path) {
                    Ok(bytes) => {
                        if path == PACKAGE_PATH {
                            refs.mark_package_judged();
                            if let Some(sessions) = cache.sessions.upgrade() {
                                store_fenced(
                                    &sessions,
                                    &cache.packages,
                                    &cache.stored,
                                    hw_id,
                                    cache.generation,
                                    classify_package(Arc::from(bytes.as_slice())),
                                );
                            }
                        }
                        let _ = reply.send(Ok(bytes));
                        false
                    }
                    Err(error) => {
                        if path == PACKAGE_PATH && error.is_path_unknown() {
                            refs.mark_package_judged();
                        }
                        let failed = error.kind.is_none();
                        let _ = reply.send(Err(error));
                        failed
                    }
                }
            }
            Turn::Call {
                source,
                function,
                args,
                reply,
            } => {
                let open = control
                    .as_deref_mut()
                    .expect("a control backend was opened for a call turn");
                let (result, keep_session) = match repl_stream_ready(open, refs.repl_open, hw_id) {
                    Ok(()) => {
                        refs.reservations.hold(hw_id);
                        let outcome = run_turn(
                            &mut repl,
                            repls,
                            open,
                            &TurnCtx {
                                routes: refs.routes,
                                control_port: port,
                                hw_id,
                                packages: &cache.packages,
                            },
                            source,
                            CallRequest {
                                function: &function,
                                args: &args,
                            },
                        );
                        refs.reservations.release(hw_id);
                        outcome
                    }
                    Err(detail) => (Err(CallFailure::Offline(detail)), true),
                };
                let _ = reply.send(result);
                !keep_session
            }
            Turn::Warm { source } => {
                let open = control.expect("a control backend was opened for a warm turn");
                if repl_stream_ready(open, refs.repl_open, hw_id).is_ok() {
                    refs.reservations.hold(hw_id);
                    warm_turn(
                        &mut repl,
                        repls,
                        open,
                        &TurnCtx {
                            routes: refs.routes,
                            control_port: port,
                            hw_id,
                            packages: &cache.packages,
                        },
                        source,
                    );
                    refs.reservations.release(hw_id);
                }
                false
            }
        };
        if failed {
            return;
        }
    }
}

const IDLE_BOUND: Duration = Duration::from_millis(100);

fn next_turn(
    commands: &mut UnboundedReceiver<Turn>,
    backend: &mut Option<Box<dyn ControlBackend>>,
) -> Option<Turn> {
    loop {
        match commands.try_recv() {
            Ok(turn) => return Some(turn),
            Err(tokio::sync::mpsc::error::TryRecvError::Disconnected) => return None,
            Err(tokio::sync::mpsc::error::TryRecvError::Empty) => {}
        }
        match backend {
            Some(open) => {
                if open.idle(IDLE_BOUND).is_err() {
                    return None;
                }
            }
            None => return commands.blocking_recv(),
        }
    }
}

fn serve_stream_turn(
    backend: &mut dyn ControlBackend,
    stream: u16,
    op: StreamOp,
    repl_open: &AtomicBool,
) -> bool {
    match op {
        StreamOp::Open(reply) => match backend.stream_open(stream) {
            Ok(answer) => {
                if stream == REPL_STREAM {
                    repl_open.store(true, Ordering::SeqCst);
                }
                let _ = reply.send(Ok(answer));
                false
            }
            Err(detail) if stream == REPL_STREAM && detail.contains(ALREADY_OPEN) => {
                repl_open.store(true, Ordering::SeqCst);
                let _ = reply.send(Ok(REPL_STREAM_OPEN));
                false
            }
            Err(detail) => {
                let _ = reply.send(Err(detail));
                true
            }
        },
        StreamOp::Close(reply) => match backend.stream_close(stream) {
            Ok(()) => {
                let _ = reply.send(Ok(()));
                false
            }
            Err(detail) => {
                let _ = reply.send(Err(detail));
                true
            }
        },
        StreamOp::Configure(settings, reply) => match backend.stream_configure(stream, &settings) {
            Ok(()) => {
                let _ = reply.send(Ok(()));
                false
            }
            Err(detail) => {
                let _ = reply.send(Err(detail));
                true
            }
        },
        StreamOp::Write { data, reply } => match backend.stream_write(stream, &data) {
            Ok(accepted) => {
                let _ = reply.send(Ok(accepted));
                false
            }
            Err(detail) => {
                let _ = reply.send(Err(detail));
                true
            }
        },
    }
}

struct HeldRepl {
    backend: Box<dyn ReplBackend>,
    loaded: Option<u64>,
}

/// Open the board's `repl:0` stream once per session: the exchange and a
/// channel binding share the session's one open, and a board that refuses it
/// refuses the exchange before any byte travels.
fn repl_stream_ready(
    control: &mut dyn ControlBackend,
    repl_open: &AtomicBool,
    hw_id: &str,
) -> Result<(), String> {
    if repl_open.load(Ordering::SeqCst) {
        return Ok(());
    }
    match control.stream_open(REPL_STREAM) {
        Ok(_) => {
            repl_open.store(true, Ordering::SeqCst);
            Ok(())
        }
        Err(detail) if detail.contains(ALREADY_OPEN) => {
            repl_open.store(true, Ordering::SeqCst);
            Ok(())
        }
        Err(detail) => Err(repl_stream_refused(hw_id, &detail)),
    }
}

/// The capture one exchange registers on the session's routes, so the frames
/// the session dispatches during the exchange reach the framing beside any
/// channel ring that is bound.
#[derive(Default)]
struct ExchangeCapture {
    queue: Mutex<Vec<u8>>,
    ended: AtomicBool,
}

impl ExchangeCapture {
    fn take(&self) -> Option<Vec<u8>> {
        let mut queue = self.queue.lock().expect("the exchange capture");
        if queue.is_empty() {
            None
        } else {
            Some(std::mem::take(&mut *queue))
        }
    }

    fn is_ended(&self) -> bool {
        self.ended.load(Ordering::SeqCst)
    }
}

impl StreamRoute for ExchangeCapture {
    fn frame(&self, data: &[u8]) {
        self.queue
            .lock()
            .expect("the exchange capture")
            .extend_from_slice(data);
    }

    fn ended(&self) {
        self.ended.store(true, Ordering::SeqCst);
    }

    fn written(&self, _bytes: u64, _at: std::time::Instant) {}
}

/// How long one pump wait between capture checks.
const PUMP_POLL: Duration = Duration::from_millis(10);

/// One exchange's transport: writes travel the control backend's `repl:0`
/// stream, and the session's frames for that stream are teed into the
/// exchange's capture for the exchange's lifetime.
struct Exchange<'a> {
    control: &'a mut dyn ControlBackend,
    routes: Arc<StreamRoutes>,
    capture: Arc<ExchangeCapture>,
}

impl<'a> Exchange<'a> {
    fn new(control: &'a mut dyn ControlBackend, routes: &Arc<StreamRoutes>) -> Self {
        let capture = Arc::new(ExchangeCapture::default());
        routes.attach(REPL_STREAM, Arc::clone(&capture) as Arc<dyn StreamRoute>);
        Self {
            control,
            routes: Arc::clone(routes),
            capture,
        }
    }
}

impl Drop for Exchange<'_> {
    fn drop(&mut self) {
        let capture: Arc<dyn StreamRoute> = Arc::clone(&self.capture) as Arc<dyn StreamRoute>;
        self.routes.detach(REPL_STREAM, &capture);
    }
}

impl crate::repl::ReplTransport for Exchange<'_> {
    fn write(&mut self, data: &[u8]) -> Result<u32, TransportError> {
        let route = self.routes.bound_route(REPL_STREAM);
        let accepted = self
            .control
            .stream_write(REPL_STREAM, data)
            .map_err(TransportError::Refused)?;
        if let Some(route) = route {
            route.written(u64::from(accepted), Instant::now());
        }
        Ok(accepted)
    }

    fn pump(&mut self, bound: Duration) -> Result<Vec<u8>, TransportError> {
        if let Some(bytes) = self.capture.take() {
            return Ok(bytes);
        }
        if self.capture.is_ended() {
            return Err(TransportError::Lost(
                "the repl:0 stream ended with the control session".to_owned(),
            ));
        }
        let deadline = Instant::now() + bound;
        loop {
            let now = Instant::now();
            if now >= deadline {
                return Ok(Vec::new());
            }
            if self.capture.is_ended() {
                return Err(TransportError::Lost(
                    "the repl:0 stream ended with the control session".to_owned(),
                ));
            }
            let wait = deadline.saturating_duration_since(now).min(PUMP_POLL);
            if self.control.idle(wait).is_err() {
                return Err(TransportError::Lost(
                    "the control link failed during the exchange".to_owned(),
                ));
            }
            if let Some(bytes) = self.capture.take() {
                if !bytes.is_empty() {
                    return Ok(bytes);
                }
            }
        }
    }
}

fn script_digest(bytes: &[u8]) -> u64 {
    use std::collections::hash_map::DefaultHasher;
    use std::hash::{Hash, Hasher};

    let mut hasher = DefaultHasher::new();
    bytes.hash(&mut hasher);
    hasher.finish()
}

struct CallRequest<'a> {
    function: &'a str,
    args: &'a [CallArg],
}

/// What one call or warm-up turn needs beside the control backend: the routes
/// the exchange tees into, the board's control port and identity, and the
/// package cache its board script resolves from.
struct TurnCtx<'a> {
    routes: &'a Arc<StreamRoutes>,
    control_port: &'a str,
    hw_id: &'a str,
    packages: &'a Mutex<HashMap<String, CachedPackage>>,
}

fn run_turn(
    repl: &mut Option<HeldRepl>,
    repls: &dyn ReplBackendFactory,
    control: &mut dyn ControlBackend,
    ctx: &TurnCtx<'_>,
    source: CallScript,
    call: CallRequest<'_>,
) -> (Result<CallOutput, CallFailure>, bool) {
    let bytes = match source {
        CallScript::Local(bytes) => bytes,
        CallScript::Board => match board_script(ctx.hw_id, ctx.packages) {
            Ok(bytes) => bytes,
            Err(failure) => return (Err(failure), true),
        },
    };
    let mut drop_state = false;
    let mut dead_session = false;
    let outcome = {
        let held = match held_repl(repl, repls, ctx.control_port) {
            Ok(held) => held,
            Err(detail) => return (Err(CallFailure::Offline(detail)), true),
        };
        let digest = script_digest(&bytes);
        let deliver = held.loaded != Some(digest);
        if deliver {
            held.loaded = None;
        }
        let script = deliver.then_some(bytes.as_ref());
        let mut transport = Exchange::new(control, ctx.routes);
        match held.backend.call(
            &mut transport,
            script,
            call.function,
            call.args,
            CALL_BUDGET,
        ) {
            Ok(answer) if answer.delivery_failed => Err(CallFailure::Raised {
                injection: true,
                traceback: String::from_utf8_lossy(&answer.reply.stderr).into_owned(),
                truncated: answer.reply.stderr_truncated,
            }),
            Ok(answer) => {
                if answer.injected {
                    held.loaded = Some(digest);
                }
                if answer.reply.stderr.is_empty() {
                    Ok(CallOutput {
                        stdout: answer.reply.stdout,
                        truncated: answer.reply.truncated,
                        injected: answer.injected,
                    })
                } else {
                    Err(CallFailure::Raised {
                        injection: false,
                        traceback: String::from_utf8_lossy(&answer.reply.stderr).into_owned(),
                        truncated: answer.reply.stderr_truncated,
                    })
                }
            }
            Err(ReplError::Expired { delivered }) => {
                if delivered {
                    held.loaded = Some(digest);
                }
                Err(CallFailure::Expired)
            }
            Err(ReplError::Offline(detail)) => {
                drop_state = true;
                Err(CallFailure::Offline(detail))
            }
            Err(ReplError::Lost(detail)) => {
                drop_state = true;
                dead_session = true;
                Err(CallFailure::Offline(detail))
            }
        }
    };
    if drop_state {
        *repl = None;
    }
    (outcome, !dead_session)
}

fn warm_turn(
    repl: &mut Option<HeldRepl>,
    repls: &dyn ReplBackendFactory,
    control: &mut dyn ControlBackend,
    ctx: &TurnCtx<'_>,
    source: CallScript,
) {
    let bytes = match source {
        CallScript::Local(bytes) => bytes,
        CallScript::Board => match board_script(ctx.hw_id, ctx.packages) {
            Ok(bytes) => bytes,
            Err(_) => return,
        },
    };
    let digest = script_digest(&bytes);
    let mut drop_state = false;
    {
        let held = match held_repl(repl, repls, ctx.control_port) {
            Ok(held) => held,
            Err(_) => return,
        };
        if held.loaded == Some(digest) {
            return;
        }
        held.loaded = None;
        let mut transport = Exchange::new(control, ctx.routes);
        match held.backend.deliver(&mut transport, &bytes, CALL_BUDGET) {
            Ok(reply) if reply.stderr.is_empty() => held.loaded = Some(digest),
            Ok(_) | Err(ReplError::Expired { .. }) => {}
            Err(ReplError::Offline(_)) => drop_state = true,
            Err(ReplError::Lost(_)) => drop_state = true,
        }
    }
    if drop_state {
        *repl = None;
    }
}

fn held_repl<'a>(
    repl: &'a mut Option<HeldRepl>,
    repls: &dyn ReplBackendFactory,
    port: &str,
) -> Result<&'a mut HeldRepl, String> {
    if repl.is_none() {
        let opened = repls.open(port)?;
        *repl = Some(HeldRepl {
            backend: opened,
            loaded: None,
        });
    }
    Ok(repl.as_mut().expect("a REPL handle was just opened"))
}

fn board_script(
    hw_id: &str,
    packages: &Mutex<HashMap<String, CachedPackage>>,
) -> Result<Arc<[u8]>, CallFailure> {
    let entry = packages
        .lock()
        .expect("the package cache")
        .get(hw_id)
        .cloned();
    let bytes = match entry {
        Some(CachedPackage::Valid { bytes, .. }) => bytes,
        Some(CachedPackage::Invalid { reason, .. }) => {
            return Err(CallFailure::PackageInvalid(reason));
        }
        None => {
            return Err(CallFailure::PackageAbsent(String::from(
                "nothing is published at that path",
            )));
        }
    };
    let layout = inspect(&bytes).map_err(|error| CallFailure::PackageInvalid(error.to_string()))?;
    let section = layout
        .sections
        .iter()
        .find(|section| section.kind == SCRIPT_TYPE)
        .expect("inspect guarantees exactly one script section");
    let start = section.offset as usize;
    let end = start + section.length as usize;
    Ok(Arc::from(&bytes[start..end]))
}

fn publish(backend: &mut dyn ControlBackend, path: &str, data: &[u8]) -> Result<usize, String> {
    backend.put_file(path, data)?;
    let read_back = backend.get_file(path).map_err(|error| error.detail)?;
    if read_back != data {
        return Err(format!(
            "the {size}-byte package read back differs: the board returned {read} bytes",
            size = data.len(),
            read = read_back.len()
        ));
    }
    Ok(data.len())
}

const SESSION_ENDED: &str =
    "the control session for this board ended before the request reached it";

#[cfg(test)]
mod tests;
