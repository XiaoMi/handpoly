use std::collections::BTreeMap;
use std::collections::{HashMap, VecDeque};
use std::future::Future;
use std::path::Path;
use std::pin::Pin;
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::{Arc, Mutex as StdMutex, Weak};
use std::time::{Duration, Instant};

use hand_contracts::channel::{
    ChannelLeaseParams, ChannelLeasePhase, ChannelLeasePort, ChannelLendParams, ChannelLendResult,
    ChannelReleaseParams, ChannelReleaseResult,
};
use hand_contracts::{
    CallSource, CanonicalChannel, ChannelData, ChannelEntry, ChannelList, ChannelReadResult,
    ChannelSendResult, ChannelState, ChannelTail, ChannelTransport, ErrorKind, LendDocument,
    Target,
};
use serialport::{SerialPortInfo, SerialPortType};
use tokio::sync::{mpsc, oneshot, Mutex, Notify};
use tokio::task::JoinHandle;

use super::attribution::{attribute, overlay, AttributionError, Binding, UsbPort};
use super::config::{self, ChannelSettings, DeclaredChannel, DutChannels, Parity, SerialSettings};
use super::ring::{Ring, CHUNK_SIZE};
use super::serial::SerialBackendFactory;
use super::throughput::ThroughputWindow;
use super::worker::{self, WorkerCommand, WorkerEvent, WorkerEventKind};
use crate::control::{
    publish_hint, republish_hint, Board, CachedPackage, Control, DescribeError, StreamRoute,
    PACKAGE_PATH,
};
use crate::discovery::DiscoveryError;
use crate::log::Diagnostics;
use crate::plugin::{self, Manifest, Published, Resolved as PluginResolved};
use hand_control_link::message::{
    DescribeRefusal, ErrorKind as WireErrorKind, StreamOpenResult, UartParity, UartSettings,
};

pub const POLL_INTERVAL: Duration = Duration::from_secs(1);

pub const THROUGHPUT_WINDOW: Duration = Duration::from_secs(3);

pub(crate) const PACKAGE_WAIT: Duration = Duration::from_secs(1);

const STOPPING_DETAIL: &str = "the daemon is stopping, so the port stays closed";

const PORT_ABSENT_DETAIL: &str = "the board enumerates no interface for this channel";

const SETTLE_QUIET: Duration = Duration::from_millis(20);

const OPEN_SETTLE: Duration = Duration::from_millis(300);

pub const ATTACHMENT_QUEUE_BYTES: usize = 4 * 1024 * 1024;

pub trait PortEnumerator: Send + Sync {
    fn snapshot(&self) -> Result<Vec<SerialPortInfo>, serialport::Error>;
}

#[derive(Debug, Default, Clone, Copy)]
pub struct SystemEnumerator;

impl PortEnumerator for SystemEnumerator {
    fn snapshot(&self) -> Result<Vec<SerialPortInfo>, serialport::Error> {
        serialport::available_ports()
    }
}

pub trait PackageSource: Send + Sync {
    fn packages(&self) -> std::collections::HashMap<String, crate::control::CachedPackage>;

    fn wait_for_package<'a>(
        &'a self,
        hw_id: &'a str,
        bound: Duration,
    ) -> Pin<Box<dyn Future<Output = Option<crate::control::CachedPackage>> + Send + 'a>>;
}

impl PackageSource for Control {
    fn packages(&self) -> std::collections::HashMap<String, crate::control::CachedPackage> {
        self.packages()
    }

    fn wait_for_package<'a>(
        &'a self,
        hw_id: &'a str,
        bound: Duration,
    ) -> Pin<Box<dyn Future<Output = Option<crate::control::CachedPackage>> + Send + 'a>> {
        Box::pin(async move { self.package_or_fill(hw_id, bound).await })
    }
}

pub trait DescriptionSource: Send + Sync {
    fn describe<'a>(
        &'a self,
        hw_id: &'a str,
        port: &'a str,
        bound: Duration,
    ) -> Pin<
        Box<
            dyn Future<Output = Result<hand_control_link::message::DescribeResult, DescribeError>>
                + Send
                + 'a,
        >,
    >;
}

fn description_failure_message(hw_id: &str, error: &DescribeError) -> String {
    if error.kind == Some(WireErrorKind::UnsupportedMethod) {
        format!(
            "board {hw_id} firmware does not support channel description and needs \
             upgrading: {}",
            error.detail
        )
    } else {
        format!(
            "board {hw_id} description could not be obtained: {}; check the connection and \
             the board state",
            error.detail
        )
    }
}

impl DescriptionSource for Control {
    fn describe<'a>(
        &'a self,
        hw_id: &'a str,
        port: &'a str,
        bound: Duration,
    ) -> Pin<
        Box<
            dyn Future<Output = Result<hand_control_link::message::DescribeResult, DescribeError>>
                + Send
                + 'a,
        >,
    > {
        let hw_id = hw_id.to_owned();
        let port = port.to_owned();
        Box::pin(async move {
            match tokio::time::timeout(bound, Control::describe(self, &hw_id, &port)).await {
                Ok(result) => result,
                Err(_) => Err(DescribeError::transport(format!(
                    "no board.describe answer within {} ms",
                    bound.as_millis()
                ))),
            }
        })
    }
}

#[derive(Debug, Default)]
pub struct EmptyDescriptions;

impl DescriptionSource for EmptyDescriptions {
    fn describe<'a>(
        &'a self,
        _hw_id: &'a str,
        _port: &'a str,
        _bound: Duration,
    ) -> Pin<
        Box<
            dyn Future<Output = Result<hand_control_link::message::DescribeResult, DescribeError>>
                + Send
                + 'a,
        >,
    > {
        Box::pin(async {
            Err(DescribeError::transport(
                "no control-link description source configured",
            ))
        })
    }
}

type SharedStreams = Arc<dyn StreamSource>;

pub trait StreamSource: Send + Sync {
    fn stream_open<'a>(
        &'a self,
        hw_id: &'a str,
        port: &'a str,
        stream: u16,
    ) -> Pin<Box<dyn Future<Output = Result<StreamOpenResult, String>> + Send + 'a>>;

    fn stream_configure<'a>(
        &'a self,
        hw_id: &'a str,
        port: &'a str,
        stream: u16,
        settings: UartSettings,
    ) -> Pin<Box<dyn Future<Output = Result<(), String>> + Send + 'a>>;

    fn stream_write<'a>(
        &'a self,
        hw_id: &'a str,
        port: &'a str,
        stream: u16,
        data: Vec<u8>,
    ) -> Pin<Box<dyn Future<Output = Result<u32, String>> + Send + 'a>>;

    fn bind_stream(
        &self,
        hw_id: &str,
        port: &str,
        stream: u16,
        route: Arc<dyn StreamRoute>,
    ) -> Option<u64>;
}

impl StreamSource for Control {
    fn stream_open<'a>(
        &'a self,
        hw_id: &'a str,
        port: &'a str,
        stream: u16,
    ) -> Pin<Box<dyn Future<Output = Result<StreamOpenResult, String>> + Send + 'a>> {
        Box::pin(Control::stream_open(self, hw_id, port, stream))
    }

    fn stream_configure<'a>(
        &'a self,
        hw_id: &'a str,
        port: &'a str,
        stream: u16,
        settings: UartSettings,
    ) -> Pin<Box<dyn Future<Output = Result<(), String>> + Send + 'a>> {
        Box::pin(Control::stream_configure(
            self, hw_id, port, stream, settings,
        ))
    }

    fn stream_write<'a>(
        &'a self,
        hw_id: &'a str,
        port: &'a str,
        stream: u16,
        data: Vec<u8>,
    ) -> Pin<Box<dyn Future<Output = Result<u32, String>> + Send + 'a>> {
        Box::pin(Control::stream_write(self, hw_id, port, stream, data))
    }

    fn bind_stream(
        &self,
        hw_id: &str,
        port: &str,
        stream: u16,
        route: Arc<dyn StreamRoute>,
    ) -> Option<u64> {
        Control::bind_stream(self, hw_id, port, stream, route)
    }
}

#[derive(Debug, Default)]
pub struct EmptyStreams;

impl StreamSource for EmptyStreams {
    fn stream_open<'a>(
        &'a self,
        _hw_id: &'a str,
        _port: &'a str,
        _stream: u16,
    ) -> Pin<Box<dyn Future<Output = Result<StreamOpenResult, String>> + Send + 'a>> {
        Box::pin(async { Err("no control-link stream source configured".to_owned()) })
    }

    fn stream_configure<'a>(
        &'a self,
        _hw_id: &'a str,
        _port: &'a str,
        _stream: u16,
        _settings: UartSettings,
    ) -> Pin<Box<dyn Future<Output = Result<(), String>> + Send + 'a>> {
        Box::pin(async { Err("no control-link stream source configured".to_owned()) })
    }

    fn stream_write<'a>(
        &'a self,
        _hw_id: &'a str,
        _port: &'a str,
        _stream: u16,
        _data: Vec<u8>,
    ) -> Pin<Box<dyn Future<Output = Result<u32, String>> + Send + 'a>> {
        Box::pin(async { Err("no control-link stream source configured".to_owned()) })
    }

    fn bind_stream(
        &self,
        _hw_id: &str,
        _port: &str,
        _stream: u16,
        _route: Arc<dyn StreamRoute>,
    ) -> Option<u64> {
        None
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ChannelStatus {
    pub dut: String,
    pub channel: CanonicalChannel,
    pub alias: Option<String>,
    pub transport: ChannelTransport,
    pub state: ChannelState,
    pub detail: Option<String>,
}

pub struct Background {
    events: JoinHandle<()>,
    poll: JoinHandle<()>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub struct Owner(u64);

impl Owner {
    #[must_use]
    pub fn mint() -> Self {
        static NEXT: AtomicU64 = AtomicU64::new(1);
        Self(NEXT.fetch_add(1, Ordering::Relaxed))
    }
}

#[derive(Debug)]
enum OwnerCommand {
    ConnectionClosed(Owner),
}

#[derive(Debug)]
pub struct OwnerGuard {
    owner: Owner,
    commands: std::sync::mpsc::Sender<OwnerCommand>,
    armed: bool,
}

impl OwnerGuard {
    #[must_use]
    pub fn owner(&self) -> Owner {
        self.owner
    }

    pub fn disarm(&mut self) {
        self.armed = false;
    }
}

impl Drop for OwnerGuard {
    fn drop(&mut self) {
        if self.armed {
            let _ = self
                .commands
                .send(OwnerCommand::ConnectionClosed(self.owner));
        }
    }
}

impl Background {
    pub fn abort(&self) {
        self.events.abort();
        self.poll.abort();
    }
}

#[derive(Debug)]
pub enum DeliveryItem {
    Data(Vec<u8>),
    Lease(ChannelLeaseParams),
    InputRefused,
}

impl DeliveryItem {
    fn charge(&self) -> usize {
        match self {
            DeliveryItem::Data(bytes) => bytes.len(),
            DeliveryItem::Lease(params) => {
                serde_json::to_string(params).map_or(1, |encoded| encoded.len())
            }
            DeliveryItem::InputRefused => 1,
        }
    }
}

#[derive(Debug, Clone)]
pub struct AttachmentDelivery {
    subscription: Arc<Subscription>,
}

impl AttachmentDelivery {
    #[must_use]
    pub fn detached() -> Self {
        Self {
            subscription: Arc::new(Subscription::new(0)),
        }
    }

    fn refuse(&self) {
        let mut queue = self.subscription.lock();
        if !queue.refuse() {
            return;
        }
        drop(queue);
        self.subscription.wake.notify_one();
    }

    /// Refuse input on behalf of the exchange identified by `epoch`: the
    /// notice is latched per exchange, so this exchange's later refusals send
    /// nothing and a fresh exchange's first refusal notifies again.
    fn refuse_exchange(&self, epoch: u64) {
        let mut queue = self.subscription.lock();
        if !queue.refuse_exchange(epoch) {
            return;
        }
        drop(queue);
        self.subscription.wake.notify_one();
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum AttachmentInput {
    Written,
    Refused,
}

#[derive(Debug)]
pub struct Attachment {
    subscription: Arc<Subscription>,
    hw_id: String,
    dut: Arc<StdMutex<String>>,
    channel: CanonicalChannel,
    replay: Vec<u8>,
    position: u64,
}

impl Attachment {
    #[must_use]
    pub fn dut(&self) -> String {
        lock_name(&self.dut).clone()
    }

    #[must_use]
    pub fn hw_id(&self) -> &str {
        &self.hw_id
    }

    #[must_use]
    pub fn channel(&self) -> CanonicalChannel {
        self.channel
    }

    #[must_use]
    pub fn replay(&self) -> &[u8] {
        &self.replay
    }

    #[must_use]
    pub fn position(&self) -> u64 {
        self.position
    }

    #[must_use]
    pub fn delivery(&self) -> AttachmentDelivery {
        AttachmentDelivery {
            subscription: Arc::clone(&self.subscription),
        }
    }

    pub async fn recv(&mut self) -> Result<DeliveryItem, DiscoveryError> {
        loop {
            {
                let mut queue = self.subscription.lock();
                if let Some(queued) = queue.items.pop_front() {
                    queue.queued -= queued.charge;
                    return Ok(queued.item);
                }
                if let Some(error) = &queue.closed {
                    return Err(error.clone());
                }
            }
            self.subscription.wake.notified().await;
        }
    }

    pub fn try_recv(&mut self) -> Result<Option<DeliveryItem>, DiscoveryError> {
        let mut queue = self.subscription.lock();
        if let Some(queued) = queue.items.pop_front() {
            queue.queued -= queued.charge;
            return Ok(Some(queued.item));
        }
        match &queue.closed {
            Some(error) => Err(error.clone()),
            None => Ok(None),
        }
    }
}

#[derive(Debug)]
struct Subscription {
    queue: std::sync::Mutex<AttachmentQueue>,
    wake: Notify,
}

impl Subscription {
    fn new(cursor: u64) -> Self {
        Self {
            queue: StdMutex::new(AttachmentQueue {
                items: VecDeque::new(),
                queued: 0,
                cursor,
                closed: None,
                lease: LeaseCycle::Idle,
                refused: false,
                refused_epoch: None,
            }),
            wake: Notify::new(),
        }
    }

    fn lock(&self) -> std::sync::MutexGuard<'_, AttachmentQueue> {
        self.queue
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner)
    }

    fn deliver(&self, ring: &Ring, from: u64, to: u64, captured: &[u8], exchange_held: bool) {
        let mut queue = self.lock();
        if queue.closed.is_some() || queue.cursor == to || queue.cursor > to {
            return;
        }
        let resume = queue.lease == LeaseCycle::Idle && !exchange_held;
        let cursor = queue.cursor;
        let pending = if cursor == from {
            Vec::new()
        } else if cursor < from && cursor >= ring.start() {
            ring.bytes(cursor, from)
        } else {
            queue.close(could_not_keep_up(
                "it fell behind the retained capture history",
            ));
            drop(queue);
            self.wake.notify_one();
            return;
        };

        let mut queued_any = false;
        'deliver: for piece in [pending.as_slice(), captured] {
            for chunk in piece.chunks(CHUNK_SIZE) {
                if !queue.push(DeliveryItem::Data(chunk.to_vec()), resume) {
                    break 'deliver;
                }
                queued_any = true;
            }
        }
        if queue.closed.is_none() {
            queue.cursor = to;
        }
        drop(queue);
        if queued_any {
            self.wake.notify_one();
        }
    }

    fn announce(&self, next: LeaseCycle, params: ChannelLeaseParams) {
        let mut queue = self.lock();
        if !queue.lease.advances_to(next) {
            return;
        }
        queue.lease = next;
        if next == LeaseCycle::Idle {
            queue.refused = false;
        }
        queue.push(DeliveryItem::Lease(params), false);
        drop(queue);
        self.wake.notify_one();
    }

    fn close(&self, error: DiscoveryError) {
        self.lock().close(error);
        self.wake.notify_one();
    }

    /// Clear the input-refused latch: the exchange reservation released, so
    /// the next exchange may send its one notice again.
    fn resume(&self) {
        let mut queue = self.lock();
        queue.refused = false;
        queue.refused_epoch = None;
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum LeaseCycle {
    Idle,
    Lent,
    Recovering,
}

impl LeaseCycle {
    fn advances_to(self, next: LeaseCycle) -> bool {
        matches!(
            (self, next),
            (LeaseCycle::Idle | LeaseCycle::Recovering, LeaseCycle::Lent)
                | (LeaseCycle::Lent, LeaseCycle::Recovering)
                | (LeaseCycle::Recovering, LeaseCycle::Idle)
        )
    }
}

#[derive(Debug)]
struct Queued {
    item: DeliveryItem,
    charge: usize,
}

#[derive(Debug)]
struct AttachmentQueue {
    items: VecDeque<Queued>,
    queued: usize,
    cursor: u64,
    closed: Option<DiscoveryError>,
    lease: LeaseCycle,
    refused: bool,
    refused_epoch: Option<u64>,
}

impl AttachmentQueue {
    fn push(&mut self, item: DeliveryItem, resume: bool) -> bool {
        if self.closed.is_some() {
            return false;
        }
        let charge = item.charge();
        if self.queued + charge > ATTACHMENT_QUEUE_BYTES {
            self.close(could_not_keep_up("its 4 MiB delivery queue overflowed"));
            return false;
        }
        if matches!(item, DeliveryItem::Data(_)) && resume {
            self.refused = false;
        }
        self.items.push_back(Queued { item, charge });
        self.queued += charge;
        true
    }

    fn refuse(&mut self) -> bool {
        if self.refused || self.closed.is_some() {
            return false;
        }
        if !self.push(DeliveryItem::InputRefused, false) {
            return false;
        }
        self.refused = true;
        true
    }

    /// Latch the refusal to the exchange's epoch: at most one notice per
    /// exchange, and a new exchange's epoch always notifies.
    fn refuse_exchange(&mut self, epoch: u64) -> bool {
        if self.refused_epoch == Some(epoch) || self.closed.is_some() {
            return false;
        }
        if !self.push(DeliveryItem::InputRefused, false) {
            return false;
        }
        self.refused_epoch = Some(epoch);
        true
    }

    fn close(&mut self, error: DiscoveryError) {
        self.items.clear();
        self.queued = 0;
        self.refused = false;
        self.closed.get_or_insert(error);
    }
}

fn could_not_keep_up(detail: &str) -> DiscoveryError {
    DiscoveryError::channel(
        ErrorKind::ChannelClientTooSlow,
        format!("the attachment cannot keep up: {detail}"),
    )
}

pub struct ChannelManager {
    reconciliation: Mutex<()>,
    state: Mutex<State>,
    events: Mutex<Option<mpsc::UnboundedReceiver<WorkerEvent>>>,
    events_tx: mpsc::UnboundedSender<WorkerEvent>,
    enumerator: Arc<dyn PortEnumerator>,
    packages: Arc<dyn PackageSource>,
    descriptions: Arc<dyn DescriptionSource>,
    streams: Arc<dyn StreamSource>,
    backends: Arc<dyn SerialBackendFactory>,
    reservations: Arc<crate::control::Reservations>,
    diagnostics: Option<Diagnostics>,
    stopping: AtomicBool,
    owner_commands: std::sync::mpsc::Sender<OwnerCommand>,
    owner_closures: StdMutex<std::sync::mpsc::Receiver<OwnerCommand>>,
    open_outcomes: Notify,
}

impl ChannelManager {
    #[must_use]
    pub fn new(
        enumerator: Arc<dyn PortEnumerator>,
        packages: Arc<dyn PackageSource>,
        backends: Arc<dyn SerialBackendFactory>,
    ) -> Self {
        let (events_tx, events) = mpsc::unbounded_channel();
        let (owner_commands, owner_closures) = std::sync::mpsc::channel();
        Self {
            reconciliation: Mutex::new(()),
            state: Mutex::new(State::default()),
            events: Mutex::new(Some(events)),
            events_tx,
            enumerator,
            packages,
            descriptions: Arc::new(EmptyDescriptions),
            streams: Arc::new(EmptyStreams),
            backends,
            reservations: Arc::new(crate::control::Reservations::default()),
            diagnostics: None,
            stopping: AtomicBool::new(false),
            owner_commands,
            owner_closures: StdMutex::new(owner_closures),
            open_outcomes: Notify::new(),
        }
    }

    #[must_use]
    pub fn with_descriptions(mut self, descriptions: Arc<dyn DescriptionSource>) -> Self {
        self.descriptions = descriptions;
        self
    }

    #[must_use]
    pub fn with_streams(mut self, streams: Arc<dyn StreamSource>) -> Self {
        self.streams = streams;
        self
    }

    #[must_use]
    pub fn with_reservations(mut self, reservations: Arc<crate::control::Reservations>) -> Self {
        self.reservations = reservations;
        self
    }

    #[must_use]
    pub fn with_diagnostics(mut self, diagnostics: Diagnostics) -> Self {
        self.diagnostics = Some(diagnostics);
        self
    }

    #[must_use]
    pub fn connection_guard(&self) -> OwnerGuard {
        OwnerGuard {
            owner: Owner::mint(),
            commands: self.owner_commands.clone(),
            armed: true,
        }
    }

    pub fn begin_shutdown(&self) {
        self.stopping.store(true, Ordering::SeqCst);
    }

    fn is_stopping(&self) -> bool {
        self.stopping.load(Ordering::SeqCst)
    }

    pub async fn reconcile(&self) {
        self.reconcile_snapshot(true).await;
        self.settle_open_attempts().await;
    }

    async fn reconcile_without_wait(&self) {
        self.resume_exchange_refusals().await;
        self.reconcile_snapshot(true).await;
    }

    /// Clear the input-refused latch of the board's `repl:0` once its exchange
    /// reservation released: the latch belongs to the exchange's lifetime, so
    /// the next exchange sends its one notice again.
    async fn resume_exchange_refusals(&self) {
        let state = self.state.lock().await;
        let Some(lifecycle) = state.binding.as_ref() else {
            return;
        };
        if self.reservations.is_held(&lifecycle.hw_id) {
            return;
        }
        for slot in lifecycle.channels.values() {
            if slot.stream == Some(crate::repl::REPL_STREAM) {
                for weak in &slot.subscriptions {
                    if let Some(subscription) = weak.upgrade() {
                        subscription.resume();
                    }
                }
            }
        }
    }

    async fn reconcile_snapshot(&self, retry_offline: bool) {
        let _serialized = self.reconciliation.lock().await;
        let _released = self.drain_connection_closures().await;
        let stopping = self.is_stopping();
        let packages = Arc::clone(&self.packages);
        let enumerator = Arc::clone(&self.enumerator);
        let loaded = tokio::task::spawn_blocking(move || {
            let packages = packages.packages();
            let snapshot = enumerator.snapshot().map_err(|error| {
                DiscoveryError::discovery_failed(format!(
                    "cannot enumerate USB serial interfaces: {error}"
                ))
                .with_hint("check that this host exposes USB serial metadata, then retry")
            });
            let outcome = snapshot.and_then(|raw_ports| {
                let boards = crate::discovery::project_port_map(&raw_ports)?;
                let usb_ports = usb_ports_from_serial(&raw_ports);
                Ok((boards, usb_ports))
            });
            (packages, outcome)
        })
        .await;

        let (packages, outcome) = match loaded {
            Ok(loaded) => loaded,
            Err(_panic) => {
                self.state.lock().await.enumeration_error = Some(DiscoveryError::internal(
                    "the channel reconciliation task failed",
                ));
                return;
            }
        };

        let (boards, usb_ports) = {
            let mut state = self.state.lock().await;
            let outcome = match outcome {
                Ok(outcome) => outcome,
                Err(error) => {
                    state.boards.clear();
                    state.enumeration_error = Some(error);
                    return;
                }
            };
            state.enumeration_error = None;
            state.overlay_conflict = None;
            state.settings_conflict = None;
            state.refused = Vec::new();
            state.boards = outcome.0.clone();
            outcome
        };

        if boards.is_empty() {
            let mut state = self.state.lock().await;
            state.ambiguity = None;
            state.offline_current(&packages);
            return;
        }

        if boards.len() > 1 {
            let names = boards.keys().cloned().collect::<Vec<_>>().join(", ");
            let detail = format!(
                "{} distinct HAND boards are online ({names}); exactly one is required",
                boards.len()
            );
            let mut state = self.state.lock().await;
            state.offline_current(&packages);
            state.ambiguity = Some(detail);
            return;
        }

        let (hw_id, control_port) = boards.into_iter().next().expect("exactly one board");
        let description = self
            .descriptions
            .describe(&hw_id, &control_port, PACKAGE_WAIT)
            .await;

        let description = match description {
            Ok(description) => description,
            Err(error) => {
                let mut state = self.state.lock().await;
                state.offline_current(&packages);
                state.ambiguity = Some(description_failure_message(&hw_id, &error));
                return;
            }
        };

        let board = Board {
            hw_id: hw_id.clone(),
            model: None,
            control_port,
        };

        {
            let mut state = self.state.lock().await;
            state.refused = description.refused.clone();
        }

        let carriers = match packages.get(&hw_id) {
            Some(CachedPackage::Valid { manifest, .. }) => manifest.carriers.as_slice(),
            _ => &[] as &[crate::plugin::CarrierEntry],
        };
        let description = match overlay(&description, carriers) {
            Ok(description) => description,
            Err(error) => {
                let mut state = self.state.lock().await;
                state.offline_current(&packages);
                state.ambiguity = None;
                state.overlay_conflict = Some(error);
                state.settings_conflict = None;
                return;
            }
        };

        match attribute(&board, &description, &usb_ports) {
            Ok(attributed) => {
                let mut state = self.state.lock().await;
                apply_binding_snapshot(
                    &mut state,
                    &packages,
                    BindingApply {
                        binding: attributed.binding,
                        missing_reasons: None,
                        retry_offline,
                        control_port: board.control_port.clone(),
                    },
                    &self.backends,
                    &self.events_tx,
                    &self.streams,
                    stopping,
                );
            }
            Err(AttributionError::Missing(missing)) => {
                let mut state = self.state.lock().await;
                if state
                    .binding
                    .as_ref()
                    .is_some_and(|lifecycle| lifecycle.hw_id == missing.binding.hw_id)
                {
                    apply_binding_snapshot(
                        &mut state,
                        &packages,
                        BindingApply {
                            binding: missing.binding,
                            missing_reasons: Some(&missing.reasons),
                            retry_offline,
                            control_port: board.control_port.clone(),
                        },
                        &self.backends,
                        &self.events_tx,
                        &self.streams,
                        stopping,
                    );
                    return;
                }
                state.offline_current(&packages);
                state.ambiguity = Some(missing.error.message);
            }
            Err(AttributionError::Conflict(error)) => {
                let mut state = self.state.lock().await;
                state.offline_current(&packages);
                state.ambiguity = Some(error.message);
            }
        }
    }

    pub async fn channels(&self) -> Result<Vec<ChannelStatus>, DiscoveryError> {
        self.reconcile().await;
        let state = self.state.lock().await;
        state.failure()?;
        Ok(state.rows())
    }

    pub async fn declared_channels(
        &self,
        hw_id: &str,
    ) -> Option<Vec<(CanonicalChannel, DeclaredChannel)>> {
        self.reconcile_without_wait().await;
        let state = self.state.lock().await;
        if let Some(lifecycle) = state
            .binding
            .as_ref()
            .filter(|lifecycle| lifecycle.hw_id == hw_id)
        {
            return Some(
                lifecycle
                    .default_channels
                    .channels
                    .iter()
                    .map(|(channel, settings)| (*channel, settings.declared))
                    .collect(),
            );
        }
        let port = state.boards.get(hw_id)?.clone();
        drop(state);
        let description = self
            .descriptions
            .describe(hw_id, &port, PACKAGE_WAIT)
            .await
            .ok()?;
        Some(
            description
                .channels
                .iter()
                .filter_map(|declaration| {
                    Some((
                        CanonicalChannel::parse(&declaration.channel)?,
                        crate::channel::attribution::declared_channel(declaration),
                    ))
                })
                .collect(),
        )
    }

    pub async fn settings_conflict(&self, hw_id: &str) -> Option<DiscoveryError> {
        self.reconcile_without_wait().await;
        let state = self.state.lock().await;
        state.settings_conflict_for(hw_id)
    }

    pub async fn list(&self, dut: Option<&str>) -> Result<ChannelList, DiscoveryError> {
        self.reconcile().await;
        let state = self.state.lock().await;
        state.failure()?;
        let Some(lifecycle) = state.binding.as_ref() else {
            return match dut {
                None => Ok(ChannelList {
                    channels: Vec::new(),
                }),
                Some(dut) => Err(unknown_dut(dut)),
            };
        };
        if let Some(dut) = dut {
            check_dut(lifecycle, dut)?;
        }
        let now = Instant::now();
        let divisor = THROUGHPUT_WINDOW.as_secs();
        let dut_name = lifecycle.dut();
        let channels = lifecycle
            .channels
            .values()
            .map(|slot| {
                let (tx_bytes_per_sec, rx_bytes_per_sec) = if slot.state == ChannelState::Capturing
                {
                    (
                        Some(slot.tx_window.bytes(now) / divisor),
                        Some(slot.rx_window.bytes(now) / divisor),
                    )
                } else {
                    (None, None)
                };
                ChannelEntry {
                    dut: dut_name.clone(),
                    channel: slot.settings.channel,
                    alias: slot.settings.alias.clone(),
                    port: slot.port.clone(),
                    transport: slot.settings.declared.transport,
                    state: slot.state,
                    tx_bytes_per_sec,
                    rx_bytes_per_sec,
                }
            })
            .collect();
        Ok(ChannelList { channels })
    }

    pub async fn read(
        &self,
        dut: Option<&str>,
        channel: &str,
        tail: ChannelTail,
    ) -> Result<ChannelReadResult, DiscoveryError> {
        self.reconcile_without_wait().await;
        let state = self.state.lock().await;
        state.failure()?;
        let (lifecycle, channel) = target(&state, dut, channel)?;
        let data = lifecycle
            .channels
            .get(&channel)
            .expect("a resolved channel is bound")
            .ring
            .tail(tail);
        Ok(ChannelReadResult {
            dut: lifecycle.dut(),
            channel,
            data: ChannelData::from_bytes(&data),
        })
    }

    pub async fn send(
        &self,
        dut: Option<&str>,
        channel: &str,
        data: &[u8],
        append_line_ending: bool,
    ) -> Result<ChannelSendResult, DiscoveryError> {
        self.reconcile().await;
        let (dut, channel, line_ending, target) = {
            let state = self.state.lock().await;
            state.failure()?;
            let (lifecycle, channel) = target(&state, dut, channel)?;
            let slot = lifecycle
                .channels
                .get(&channel)
                .expect("a resolved channel is bound");
            if slot.is_leased() {
                return Err(lent(channel, "it is lent or reserved for a pending lease"));
            }
            if slot.stream == Some(crate::repl::REPL_STREAM)
                && self.reservations.is_held(&lifecycle.hw_id)
            {
                return Err(lent(
                    channel,
                    "the REPL exchange of a call or warm-up is running on it",
                ));
            }
            if slot.state != ChannelState::Capturing {
                return Err(offline(channel, "it has no open port"));
            }
            (
                lifecycle.dut(),
                channel,
                slot.settings.line_ending.clone(),
                write_target(lifecycle, slot),
            )
        };
        let mut bytes = data.to_vec();
        if append_line_ending {
            bytes.extend_from_slice(&line_ending);
        }
        let generation = target.generation();
        let sent = match target {
            WriteTarget::Port { worker, generation } => {
                self.write_worker(channel, worker, generation, &bytes)
                    .await?
            }
            WriteTarget::Stream {
                hw_id,
                control_port,
                stream,
                ..
            } => {
                self.write_stream(channel, &hw_id, &control_port, stream, bytes)
                    .await?
            }
        };
        self.record_written(channel, generation, sent).await;
        Ok(ChannelSendResult { dut, channel, sent })
    }

    pub async fn input(
        &self,
        hw_id: &str,
        channel: CanonicalChannel,
        data: &[u8],
        delivery: &AttachmentDelivery,
    ) -> Result<AttachmentInput, DiscoveryError> {
        let target = {
            let state = self.state.lock().await;
            state.failure()?;
            let Some(lifecycle) = state.binding.as_ref() else {
                return Err(unknown_dut(hw_id));
            };
            if lifecycle.hw_id != hw_id {
                return Err(DiscoveryError::channel(
                    ErrorKind::ChannelNotFound,
                    format!("the attachment's board `{hw_id}` is no longer bound"),
                ));
            }
            let Some(slot) = lifecycle.channels.get(&channel) else {
                return Err(channel_not_bound(lifecycle, &channel.to_string()));
            };
            if slot.is_leased() || slot.state != ChannelState::Capturing {
                delivery.refuse();
                return Ok(AttachmentInput::Refused);
            }
            if slot.stream == Some(crate::repl::REPL_STREAM)
                && self.reservations.is_held(&lifecycle.hw_id)
            {
                delivery.refuse_exchange(self.reservations.epoch(&lifecycle.hw_id));
                return Ok(AttachmentInput::Refused);
            }
            write_target(lifecycle, slot)
        };
        let generation = target.generation();
        let written = match target {
            WriteTarget::Port { worker, generation } => {
                self.write_worker(channel, worker, generation, data).await?
            }
            WriteTarget::Stream {
                hw_id,
                control_port,
                stream,
                ..
            } => {
                self.write_stream(channel, &hw_id, &control_port, stream, data.to_vec())
                    .await?
            }
        };
        self.record_written(channel, generation, written).await;
        Ok(AttachmentInput::Written)
    }

    async fn record_written(&self, channel: CanonicalChannel, generation: u64, written: usize) {
        let now = Instant::now();
        let mut state = self.state.lock().await;
        if let Some(slot) = state
            .binding
            .as_mut()
            .and_then(|lifecycle| lifecycle.channels.get_mut(&channel))
        {
            if slot.generation == generation
                && slot.state == ChannelState::Capturing
                && !slot.is_leased()
            {
                slot.tx_window.record(now, written as u64);
            }
        }
    }

    async fn write_stream(
        &self,
        channel: CanonicalChannel,
        hw_id: &str,
        control_port: &str,
        stream: u16,
        bytes: Vec<u8>,
    ) -> Result<usize, DiscoveryError> {
        match self
            .streams
            .stream_write(hw_id, control_port, stream, bytes)
            .await
        {
            Ok(accepted) => Ok(accepted as usize),
            Err(detail) => Err(offline(channel, &detail)),
        }
    }

    async fn write_worker(
        &self,
        channel: CanonicalChannel,
        worker: std::sync::mpsc::Sender<WorkerCommand>,
        generation: u64,
        bytes: &[u8],
    ) -> Result<usize, DiscoveryError> {
        let (reply, reply_rx) = tokio::sync::oneshot::channel();
        worker
            .send(WorkerCommand::Write {
                generation,
                bytes: bytes.to_vec(),
                reply,
            })
            .map_err(|_| offline(channel, "its worker stopped"))?;
        match reply_rx.await {
            Ok(Ok(written)) => Ok(written),
            Ok(Err(message)) => Err(offline(channel, &message)),
            Err(_) => Err(offline(channel, "its worker stopped")),
        }
    }

    pub async fn write(
        &self,
        channel: CanonicalChannel,
        bytes: &[u8],
    ) -> Result<usize, DiscoveryError> {
        let name = channel.to_string();
        self.send(None, &name, bytes, false)
            .await
            .map(|result| result.sent)
    }

    pub async fn attach(
        &self,
        dut: Option<&str>,
        channel: &str,
        tail: ChannelTail,
    ) -> Result<Attachment, DiscoveryError> {
        self.reconcile_without_wait().await;
        let mut state = self.state.lock().await;
        state.failure()?;
        let (hw_id, dut, channel) = {
            let (lifecycle, channel) = target(&state, dut, channel)?;
            let slot = lifecycle
                .channels
                .get(&channel)
                .expect("a resolved channel is bound");
            if slot.is_leased() {
                return Err(lent(channel, "it is lent or reserved for a pending lease"));
            }
            (lifecycle.hw_id.clone(), Arc::clone(&lifecycle.dut), channel)
        };
        let lifecycle = state
            .binding
            .as_mut()
            .expect("a resolved target has a binding");
        let slot = lifecycle
            .channels
            .get_mut(&channel)
            .expect("a resolved channel is bound");
        let replay = slot.ring.tail(tail);
        let position = slot.ring.end();
        let subscription = Arc::new(Subscription::new(position));
        slot.subscriptions.retain(|weak| weak.strong_count() > 0);
        slot.subscriptions.push(Arc::downgrade(&subscription));
        Ok(Attachment {
            subscription,
            hw_id,
            dut,
            channel,
            replay,
            position,
        })
    }

    pub async fn lend(
        &self,
        owner: Owner,
        params: &ChannelLendParams,
    ) -> Result<ChannelLendResult, DiscoveryError> {
        let automatic = validate_lend_shape(params)?;
        self.reconcile_snapshot(false).await;
        let hw_id = {
            let state = self.state.lock().await;
            if let Some(error) = state.enumeration_error.clone() {
                return Err(error);
            }
            select_board(&state.boards, params.dut.as_deref())?
        };

        let prepared = self.prepare_lend(params, &hw_id).await?;
        let group = prepared.group;

        if automatic {
            let state = self.state.lock().await;
            if state.leases.reserves_board(&hw_id) {
                return Err(board_lent(&hw_id));
            }
        }

        if group.is_empty() {
            return self
                .commit_board_lease(
                    owner,
                    &params.holder,
                    hw_id,
                    prepared.model,
                    prepared.document,
                )
                .await;
        }

        let mut state = self.state.lock().await;
        state.failure()?;
        let (dut, ports) = lease_ports(&state, &hw_id, &group, automatic)?;
        let acquisition = LendAcquisition {
            owner,
            holder: params.holder.clone(),
            automatic,
            hw_id,
            dut,
            ports,
            document: prepared.document,
            group: Arc::<[CanonicalChannel]>::from(group),
        };

        let replies = reserve_and_close(&mut state, &acquisition);
        drop(state);
        await_close_replies(replies).await?;

        let mut state = self.state.lock().await;
        let commit = commit_lend(&mut state, &acquisition);
        drop(state);
        match commit {
            Commit::Lent(result) => {
                self.log_lease_acquired(&result, &params.holder);
                Ok(result)
            }
            Commit::Abandoned(error) => {
                self.reconcile_without_wait().await;
                Err(error)
            }
            Commit::RolledBack(error) => {
                self.reconcile_without_wait().await;
                Err(error)
            }
            Commit::Lost(error) => Err(error),
        }
    }

    async fn commit_board_lease(
        &self,
        owner: Owner,
        holder: &str,
        hw_id: String,
        dut: String,
        document: LendDocument,
    ) -> Result<ChannelLendResult, DiscoveryError> {
        let mut state = self.state.lock().await;
        if !state.boards.contains_key(&hw_id) {
            return Err(board_changed(&hw_id));
        }
        if state.leases.reserves_board(&hw_id) {
            return Err(board_lent(&hw_id));
        }
        let token = state.leases.next_token();
        let result = ChannelLendResult {
            lease: token,
            hw_id,
            dut,
            channels: Vec::new(),
            document,
        };
        state.leases.active.push(ActiveLease {
            result: result.clone(),
            owner,
            holder: holder.to_owned(),
            automatic: true,
        });
        drop(state);
        self.log_lease_acquired(&result, holder);
        Ok(result)
    }

    async fn prepare_lend(
        &self,
        params: &ChannelLendParams,
        hw_id: &str,
    ) -> Result<LendPreparation, DiscoveryError> {
        let package = self.packages.wait_for_package(hw_id, PACKAGE_WAIT).await;
        let (manifest, model) = match package {
            Some(CachedPackage::Valid { manifest, .. }) => {
                let state = self.state.lock().await;
                if let Some(error) = state.settings_conflict_for(hw_id) {
                    return Err(lend_settings_conflict(hw_id, &error));
                }
                let model = manifest.model.clone();
                (manifest, model)
            }
            Some(CachedPackage::Invalid { reason, .. }) => {
                return Err(lend_package_invalid(hw_id, &reason))
            }
            None => return Err(lend_package_missing(hw_id)),
        };
        let resolved = plugin::resolve(
            Path::new(&params.cwd),
            &Published {
                model: model.clone(),
            },
        )?;
        let document = lend_document(&resolved, &manifest, params.target.as_deref())?;
        let refused_declared = {
            let refused = {
                let state = self.state.lock().await;
                state.refusals_for(hw_id).to_vec()
            };
            if refused.is_empty() {
                Vec::new()
            } else {
                let declared = document_declared_channels(&resolved, &manifest);
                refused
                    .iter()
                    .filter(|refusal| declared.contains(&refusal.channel))
                    .map(|refusal| format!("{}: {}", refusal.channel, refusal.reason))
                    .collect::<Vec<String>>()
            }
        };
        if !refused_declared.is_empty() {
            let name = match &resolved {
                PluginResolved::Board => PACKAGE_PATH.to_owned(),
                PluginResolved::Local(plugin) => plugin.document().display().to_string(),
            };
            return Err(lend_refused_carrier(
                hw_id,
                &name,
                &refused_declared.join("; "),
            ));
        }
        let group = match params.channels.as_deref() {
            None => match selected_target(&document).channel.as_deref() {
                Some(name) => vec![document_channel(&document, name)?],
                None => Vec::new(),
            },
            Some(names) => {
                let mut group = Vec::with_capacity(names.len());
                for name in names {
                    let channel = document_channel(&document, name)?;
                    if group.contains(&channel) {
                        return Err(invalid_request(format!(
                            "`{name}` resolves to {channel}, which the group already names"
                        )));
                    }
                    group.push(channel);
                }
                group.sort_unstable();
                group
            }
        };
        Ok(LendPreparation {
            model,
            document,
            group,
        })
    }

    pub async fn release(
        &self,
        owner: Owner,
        params: &ChannelReleaseParams,
    ) -> Result<ChannelReleaseResult, DiscoveryError> {
        let token = params.lease.as_str();
        if token.is_empty() {
            return Err(invalid_request(
                "a release must name the lease token".to_owned(),
            ));
        }
        let (result, lease) = {
            let mut state = self.state.lock().await;
            let State {
                binding,
                leases,
                next_generation,
                ..
            } = &mut *state;
            let Some(index) = leases
                .active
                .iter()
                .position(|lease| lease.result.lease == token)
            else {
                return match leases
                    .completed
                    .iter()
                    .rev()
                    .find(|record| record.owner == owner && record.result.lease == token)
                {
                    Some(record) => Ok(record.result.clone()),
                    None => Err(unknown_lease(token)),
                };
            };
            if leases.active[index].owner != owner {
                return Err(foreign_lease(token));
            }
            let lease = leases.active.remove(index);
            let result = released_result(&lease);
            leases.completed.push(CompletedLease {
                owner,
                result: result.clone(),
            });
            end_lease_slots(binding, &lease, next_generation);
            (result, lease)
        };
        self.log_lease_released(&lease, LeaseEnd::Explicit);
        if !lease.result.channels.is_empty() {
            self.reconcile_without_wait().await;
        }
        Ok(result)
    }

    pub async fn release_owner(&self, owner: Owner) -> usize {
        let ended = self.end_owner(owner).await;
        for lease in &ended {
            self.log_lease_released(lease, LeaseEnd::ConnectionClosed);
        }
        if ended.iter().any(|lease| !lease.result.channels.is_empty()) {
            self.reconcile_without_wait().await;
        }
        ended.len()
    }

    async fn end_owner(&self, owner: Owner) -> Vec<ActiveLease> {
        let mut state = self.state.lock().await;
        let State {
            binding,
            leases,
            next_generation,
            ..
        } = &mut *state;
        let mut ended = Vec::new();
        let mut index = 0;
        while index < leases.active.len() {
            if leases.active[index].owner == owner {
                let lease = leases.active.remove(index);
                leases.completed.push(CompletedLease {
                    owner,
                    result: released_result(&lease),
                });
                end_lease_slots(binding, &lease, next_generation);
                ended.push(lease);
            } else {
                index += 1;
            }
        }
        if let Some(lifecycle) = binding.as_mut() {
            for slot in lifecycle.channels.values_mut() {
                if let Some(reservation) = slot.reservation.as_mut() {
                    if reservation.owner == owner {
                        reservation.abandoned = true;
                    }
                }
            }
        }
        ended
    }

    pub async fn release_queued_owners(&self) -> usize {
        self.drain_connection_closures().await
    }

    async fn drain_connection_closures(&self) -> usize {
        let mut owners = 0;
        loop {
            let queued = {
                let closures = self
                    .owner_closures
                    .lock()
                    .unwrap_or_else(std::sync::PoisonError::into_inner);
                closures.try_recv()
            };
            match queued {
                Ok(OwnerCommand::ConnectionClosed(owner)) => {
                    owners += 1;
                    let ended = self.end_owner(owner).await;
                    for lease in &ended {
                        self.log_lease_released(lease, LeaseEnd::ConnectionClosed);
                    }
                }
                Err(_) => return owners,
            }
        }
    }

    fn log_lease(
        &self,
        event: &str,
        lease: &ChannelLendResult,
        holder: &str,
        end: Option<LeaseEnd>,
    ) {
        let Some(diagnostics) = self.diagnostics.as_ref() else {
            return;
        };
        let channels = lease
            .channels
            .iter()
            .map(|port| port.channel.to_string())
            .collect::<Vec<_>>()
            .join(",");
        let mut line = format!(
            "channel.{event} lease={} hw_id={} channels={channels} holder={}",
            lease.lease,
            lease.hw_id,
            quoted(holder)
        );
        if let Some(end) = end {
            line.push_str(" reason=");
            line.push_str(end.field());
        }
        diagnostics.line("INFO", &line);
    }

    fn log_lease_acquired(&self, lease: &ChannelLendResult, holder: &str) {
        self.log_lease("lease-acquired", lease, holder, None);
    }

    fn log_lease_released(&self, lease: &ActiveLease, end: LeaseEnd) {
        self.log_lease("lease-released", &lease.result, &lease.holder, Some(end));
    }

    pub async fn attachment_count(&self, channel: CanonicalChannel) -> usize {
        let mut state = self.state.lock().await;
        let Some(lifecycle) = state.binding.as_mut() else {
            return 0;
        };
        let Some(slot) = lifecycle.channels.get_mut(&channel) else {
            return 0;
        };
        slot.subscriptions.retain(|weak| weak.strong_count() > 0);
        slot.subscriptions.len()
    }

    pub async fn settle(&self) {
        loop {
            let event = {
                let mut events = self.events.lock().await;
                let Some(events) = events.as_mut() else {
                    return;
                };
                match events.try_recv() {
                    Ok(event) => Some(event),
                    Err(mpsc::error::TryRecvError::Empty) => {
                        match tokio::time::timeout(SETTLE_QUIET, events.recv()).await {
                            Ok(Some(event)) => Some(event),
                            _ => None,
                        }
                    }
                    Err(mpsc::error::TryRecvError::Disconnected) => None,
                }
            };
            match event {
                Some(event) => self.apply(event).await,
                None => return,
            }
        }
    }

    pub async fn spawn_background(self: Arc<Self>, interval: Duration) -> Background {
        let receiver = self.events.lock().await.take();
        let events = match receiver {
            Some(mut receiver) => {
                let manager = Arc::clone(&self);
                tokio::spawn(async move {
                    while let Some(event) = receiver.recv().await {
                        manager.apply(event).await;
                    }
                })
            }
            None => tokio::spawn(async {}),
        };
        let poll = tokio::spawn(async move {
            loop {
                tokio::time::sleep(interval).await;
                self.reconcile_without_wait().await;
            }
        });
        Background { events, poll }
    }

    async fn apply(&self, event: WorkerEvent) {
        self.resume_exchange_refusals().await;
        let mut state = self.state.lock().await;
        let Some(lifecycle) = state.binding.as_mut() else {
            return;
        };
        let dut = lifecycle.dut();
        let Some(slot) = lifecycle.channels.get_mut(&event.channel) else {
            return;
        };
        if slot.generation != event.generation {
            return;
        }
        let was_pending = slot.pending_open;
        match event.kind {
            WorkerEventKind::Opened => {
                slot.set_state(ChannelState::Capturing);
                slot.pending_open = false;
                slot.offline_reason = None;
                slot.announce_lease(ChannelLeasePhase::Resumed, &dut);
            }
            WorkerEventKind::OpenFailed(reason)
            | WorkerEventKind::ReadFailed(reason)
            | WorkerEventKind::WriteFailed(reason) => {
                slot.set_state(ChannelState::Offline);
                slot.pending_open = false;
                slot.offline_reason = Some(reason);
            }
            WorkerEventKind::Data { bytes, at } => {
                let exchange_held = slot.stream == Some(crate::repl::REPL_STREAM)
                    && self.reservations.is_held(&lifecycle.hw_id);
                slot.capture(&bytes, at, exchange_held);
            }
            WorkerEventKind::Written { bytes, at } => {
                if slot.state == ChannelState::Capturing && !slot.is_leased() {
                    slot.tx_window.record(at, bytes);
                }
            }
        }
        if was_pending && !slot.pending_open {
            drop(state);
            self.open_outcomes.notify_waiters();
        }
    }

    async fn settle_open_attempts(&self) {
        let deadline = tokio::time::Instant::now() + OPEN_SETTLE;
        loop {
            let notified = self.open_outcomes.notified();
            tokio::pin!(notified);
            notified.as_mut().enable();
            {
                let state = self.state.lock().await;
                let pending = state.binding.as_ref().is_some_and(|lifecycle| {
                    lifecycle.channels.values().any(|slot| slot.pending_open)
                });
                if !pending {
                    return;
                }
            }
            let remaining = deadline.saturating_duration_since(tokio::time::Instant::now());
            if remaining.is_zero() {
                return;
            }
            if tokio::time::timeout(remaining, notified).await.is_err() {
                return;
            }
        }
    }
}

fn unknown_dut(dut: &str) -> DiscoveryError {
    DiscoveryError::channel(
        ErrorKind::ChannelNotFound,
        format!("`{dut}` is not the bound DUT"),
    )
}

fn no_board_to_lend() -> DiscoveryError {
    DiscoveryError::channel(
        ErrorKind::ChannelNotFound,
        "no board is bound, so no channel can be lent",
    )
}

fn no_board_enumerated() -> DiscoveryError {
    DiscoveryError::channel(
        ErrorKind::ChannelNotFound,
        "no HAND board enumerates, so no lease can be named",
    )
}

fn lent(channel: CanonicalChannel, detail: &str) -> DiscoveryError {
    DiscoveryError::channel(
        ErrorKind::ChannelLent,
        format!("cannot use {channel}: {detail}"),
    )
}

fn invalid_request(detail: String) -> DiscoveryError {
    DiscoveryError::channel(ErrorKind::InvalidRequest, detail)
}

fn close_unresolved(channel: CanonicalChannel) -> DiscoveryError {
    DiscoveryError::internal(format!(
        "the lease cannot be committed: {channel} did not acknowledge that its port is closed"
    ))
}

fn reservation_lost(channel: CanonicalChannel) -> DiscoveryError {
    DiscoveryError::internal(format!(
        "the lease cannot be committed: the reservation of {channel} ended during acquisition"
    ))
}

fn owner_abandoned(channel: CanonicalChannel) -> DiscoveryError {
    DiscoveryError::internal(format!(
        "the lease was rolled back: its owner closed the connection while {channel} was being \
         acquired"
    ))
}

fn unknown_lease(token: &str) -> DiscoveryError {
    DiscoveryError::channel(
        ErrorKind::InvalidRequest,
        format!("`{token}` is not a lease of this connection"),
    )
}

fn foreign_lease(token: &str) -> DiscoveryError {
    DiscoveryError::channel(
        ErrorKind::ChannelLent,
        format!("lease `{token}` belongs to another connection"),
    )
}

fn quoted(text: &str) -> String {
    let mut field = String::with_capacity(text.len() + 2);
    field.push('"');
    for character in text.chars() {
        match character {
            '"' => field.push_str("\\\""),
            '\\' => field.push_str("\\\\"),
            '\n' => field.push_str("\\n"),
            '\r' => field.push_str("\\r"),
            '\t' => field.push_str("\\t"),
            control if control.is_control() => {
                field.push_str(&format!("\\u{{{:x}}}", u32::from(control)));
            }
            other => field.push(other),
        }
    }
    field.push('"');
    field
}

fn released_result(lease: &ActiveLease) -> ChannelReleaseResult {
    ChannelReleaseResult {
        lease: lease.result.lease.clone(),
        channels: lease
            .result
            .channels
            .iter()
            .map(|port| port.channel)
            .collect(),
    }
}

fn end_lease_slots(
    binding: &mut Option<Lifecycle>,
    lease: &ActiveLease,
    next_generation: &mut u64,
) {
    let Some(lifecycle) = binding.as_mut() else {
        return;
    };
    if lifecycle.hw_id != lease.result.hw_id {
        return;
    }
    let dut = lifecycle.dut();
    for port in &lease.result.channels {
        let slot = lifecycle
            .channels
            .get_mut(&port.channel)
            .expect("a lent channel is bound");
        if slot.is_lent() {
            slot.end_lease(next_generation);
            slot.announce_lease(ChannelLeasePhase::Released, &dut);
        }
    }
}

fn check_dut(lifecycle: &Lifecycle, dut: &str) -> Result<(), DiscoveryError> {
    if dut == lifecycle.hw_id {
        Ok(())
    } else {
        Err(unknown_dut(dut))
    }
}

fn select_board(
    boards: &BTreeMap<String, String>,
    dut: Option<&str>,
) -> Result<String, DiscoveryError> {
    if let Some(dut) = dut {
        return if boards.contains_key(dut) {
            Ok(dut.to_owned())
        } else {
            Err(DiscoveryError::channel(
                ErrorKind::ChannelNotFound,
                format!("`{dut}` is not an enumerated board"),
            ))
        };
    }
    match boards.len() {
        1 => Ok(boards.keys().next().expect("one enumerated board").clone()),
        0 => Err(no_board_enumerated()),
        several => {
            let names = boards.keys().cloned().collect::<Vec<_>>().join(", ");
            Err(DiscoveryError::channel(
                ErrorKind::ChannelAttributionAmbiguous,
                format!(
                    "{several} distinct HAND boards are online ({names}); exactly one is required"
                ),
            ))
        }
    }
}

fn target<'a>(
    state: &'a State,
    dut: Option<&str>,
    channel: &str,
) -> Result<(&'a Lifecycle, CanonicalChannel), DiscoveryError> {
    let Some(lifecycle) = state.binding.as_ref() else {
        return Err(DiscoveryError::channel(
            ErrorKind::ChannelNotFound,
            format!("no board is bound, so `{channel}` is not available"),
        ));
    };
    if let Some(dut) = dut {
        check_dut(lifecycle, dut)?;
    }
    let channel = resolve_channel(lifecycle, channel)?;
    Ok((lifecycle, channel))
}

fn channel_not_bound(lifecycle: &Lifecycle, channel: &str) -> DiscoveryError {
    DiscoveryError::channel(
        ErrorKind::ChannelNotFound,
        format!(
            "unknown channel `{channel}`: this board has {}",
            lifecycle.channels_listed()
        ),
    )
}

fn resolve_channel(
    lifecycle: &Lifecycle,
    channel: &str,
) -> Result<CanonicalChannel, DiscoveryError> {
    if let Some(locator) = CanonicalChannel::parse(channel) {
        if lifecycle.channels.contains_key(&locator) {
            return Ok(locator);
        }
        return Err(channel_not_bound(lifecycle, channel));
    }
    lifecycle
        .channels
        .values()
        .find(|slot| slot.settings.alias.as_deref() == Some(channel))
        .map(|slot| slot.settings.channel)
        .ok_or_else(|| channel_not_bound(lifecycle, channel))
}

fn lease_offline(channel: CanonicalChannel, detail: Option<&str>) -> DiscoveryError {
    DiscoveryError::channel(
        ErrorKind::ChannelOffline,
        format!(
            "cannot lend {channel}: {}",
            detail.unwrap_or("the channel is offline")
        ),
    )
}

fn board_lent(hw_id: &str) -> DiscoveryError {
    DiscoveryError::channel(
        ErrorKind::ChannelLent,
        format!("cannot lend board {hw_id}: an automatic download already holds it"),
    )
}

fn board_changed(hw_id: &str) -> DiscoveryError {
    DiscoveryError::channel(
        ErrorKind::ChannelOffline,
        format!("cannot lend board {hw_id}: the bound board changed during the request"),
    )
}

fn lend_package_invalid(hw_id: &str, reason: &str) -> DiscoveryError {
    DiscoveryError::config_invalid(format!(
        "cannot lend from board {hw_id}: {PACKAGE_PATH} breaks a package rule: {reason}"
    ))
    .with_hint(republish_hint(hw_id))
}

fn lend_package_missing(hw_id: &str) -> DiscoveryError {
    DiscoveryError::config_invalid(format!(
        "cannot lend from board {hw_id}: the board stores no {PACKAGE_PATH}"
    ))
    .with_hint(publish_hint(hw_id))
}

fn lend_refused_carrier(hw_id: &str, document: &str, detail: &str) -> DiscoveryError {
    DiscoveryError::config_invalid(format!(
        "cannot lend from board {hw_id}: the document {document} declares a carrier the board \
         refused at boot: {detail}"
    ))
    .with_hint(format!(
        "correct the carrier or the resource conflict the board named, publish the corrected \
         package with `hand device setup --from <FILE> --device {hw_id}`, and restart the board"
    ))
}

fn lend_settings_conflict(hw_id: &str, conflict: &DiscoveryError) -> DiscoveryError {
    DiscoveryError::config_invalid(format!(
        "cannot lend from board {hw_id}: {}",
        conflict.message
    ))
    .with_hint(republish_hint(hw_id))
}

fn lend_no_port(channel: CanonicalChannel) -> DiscoveryError {
    DiscoveryError::config_invalid(format!(
        "cannot lend {channel}: it runs on the board's control link, so it has no port to hand \
         over"
    ))
}

fn selected_target(document: &LendDocument) -> &Target {
    document
        .download
        .targets
        .iter()
        .find(|target| target.name == document.target)
        .expect("a lease document names one of its own targets")
}

fn document_channel(
    document: &LendDocument,
    name: &str,
) -> Result<CanonicalChannel, DiscoveryError> {
    if let Some(channel) = CanonicalChannel::parse(name) {
        return Ok(channel);
    }
    match document
        .channels
        .iter()
        .find(|entry| entry.alias.as_deref() == Some(name))
    {
        Some(entry) => CanonicalChannel::parse(&entry.channel).ok_or_else(|| {
            DiscoveryError::config_invalid(format!(
                "the resolved document's entry for `{name}` names `{}`, which is not a canonical \
                 channel",
                entry.channel
            ))
        }),
        None => Err(DiscoveryError::channel(
            ErrorKind::ChannelNotFound,
            format!(
                "unknown channel `{name}`: the document this lease resolved declares no such \
                 alias"
            ),
        )),
    }
}

fn document_declared_channels(resolved: &PluginResolved, manifest: &Manifest) -> Vec<String> {
    match resolved {
        PluginResolved::Board => manifest
            .channels
            .iter()
            .map(|entry| entry.channel.clone())
            .chain(manifest.carriers.iter().map(|entry| entry.channel.clone()))
            .collect(),
        PluginResolved::Local(plugin) => plugin
            .channels()
            .iter()
            .map(|entry| entry.channel.clone())
            .chain(plugin.carriers().iter().map(|entry| entry.channel.clone()))
            .collect(),
    }
}

fn validate_lend_shape(params: &ChannelLendParams) -> Result<bool, DiscoveryError> {
    let automatic = match params.channels.as_deref() {
        None => true,
        Some([]) => {
            return Err(invalid_request(
                "a lease must omit `channels` for automatic download mode or name at \
                 least one channel for a direct group"
                    .to_owned(),
            ))
        }
        Some(_) => false,
    };
    if params.holder.is_empty() {
        return Err(invalid_request(
            "a lease must name the holder that receives the ports".to_owned(),
        ));
    }
    Ok(automatic)
}

fn lease_ports(
    state: &State,
    hw_id: &str,
    group: &[CanonicalChannel],
    automatic: bool,
) -> Result<(String, Vec<String>), DiscoveryError> {
    let lifecycle = state.binding.as_ref().ok_or_else(no_board_to_lend)?;
    if lifecycle.hw_id != hw_id {
        return Err(no_board_enumerated());
    }
    let mut ports = Vec::with_capacity(group.len());
    for channel in group {
        if state.leases.is_active(*channel) {
            return Err(lent(*channel, "it is lent for an active lease"));
        }
        let Some(slot) = lifecycle.channels.get(channel) else {
            return Err(channel_not_bound(lifecycle, &channel.to_string()));
        };
        if slot.is_reserved() {
            return Err(lent(*channel, "it is lent or reserved for a pending lease"));
        }
        if slot.stream.is_some() {
            return Err(lend_no_port(*channel));
        }
        if automatic && slot.state != ChannelState::Capturing {
            return Err(lease_offline(*channel, slot.offline_reason.as_deref()));
        }
        let Some(port) = slot.port.clone() else {
            return Err(lease_offline(*channel, slot.offline_reason.as_deref()));
        };
        ports.push(port);
    }
    Ok((lifecycle.dut(), ports))
}

fn reserve_and_close(state: &mut State, acquisition: &LendAcquisition) -> Vec<CloseReply> {
    let State {
        binding,
        next_generation,
        ..
    } = &mut *state;
    let lifecycle = binding
        .as_mut()
        .expect("the reservation follows a resolved binding");
    let mut replies = Vec::with_capacity(acquisition.group.len());
    for channel in acquisition.group.iter() {
        let slot = lifecycle
            .channels
            .get_mut(channel)
            .expect("a resolved channel is bound");
        slot.reservation = Some(Reservation {
            owner: acquisition.owner,
            group: Arc::clone(&acquisition.group),
            abandoned: false,
        });
        slot.bump_generation(next_generation);
        let (reply, reply_rx) = oneshot::channel();
        let _ = slot.worker.send(WorkerCommand::Close { reply });
        replies.push((*channel, reply_rx));
    }
    replies
}

async fn await_close_replies(replies: Vec<CloseReply>) -> Result<(), DiscoveryError> {
    for (channel, reply) in replies {
        if reply.await.is_err() {
            return Err(close_unresolved(channel));
        }
    }
    Ok(())
}

fn end_reserved_group(
    lifecycle: &mut Lifecycle,
    group: &[CanonicalChannel],
    next_generation: &mut u64,
) {
    for channel in group.iter() {
        let slot = lifecycle
            .channels
            .get_mut(channel)
            .expect("a reserved channel is bound");
        slot.end_lease(next_generation);
    }
}

fn commit_lend(state: &mut State, acquisition: &LendAcquisition) -> Commit {
    let State {
        binding,
        leases,
        next_generation,
        ..
    } = &mut *state;
    match binding.as_mut() {
        None => Commit::Lost(reservation_lost(acquisition.group[0])),
        Some(lifecycle) => {
            let mut abandoned = None;
            let mut lost = None;
            for channel in acquisition.group.iter() {
                let slot = lifecycle
                    .channels
                    .get_mut(channel)
                    .expect("a reserved channel is bound");
                let reservation = slot.reservation.as_ref();
                match reservation {
                    Some(reservation)
                        if reservation.owner == acquisition.owner
                            && Arc::ptr_eq(&reservation.group, &acquisition.group) =>
                    {
                        if reservation.abandoned {
                            abandoned = Some(*channel);
                        }
                    }
                    _ => lost = Some(*channel),
                }
            }
            if let Some(channel) = lost {
                Commit::Lost(reservation_lost(channel))
            } else if let Some(channel) = abandoned {
                end_reserved_group(lifecycle, &acquisition.group, next_generation);
                Commit::Abandoned(owner_abandoned(channel))
            } else if acquisition.automatic && leases.reserves_board(&acquisition.hw_id) {
                end_reserved_group(lifecycle, &acquisition.group, next_generation);
                Commit::RolledBack(board_lent(&acquisition.hw_id))
            } else {
                let token = leases.next_token();
                let dut = lifecycle.dut();
                for channel in acquisition.group.iter() {
                    let slot = lifecycle
                        .channels
                        .get_mut(channel)
                        .expect("a resolved channel is bound");
                    slot.reservation = None;
                    slot.set_state(ChannelState::Lent);
                    slot.pending_open = false;
                    slot.offline_reason = None;
                    slot.announce_lease(
                        ChannelLeasePhase::Lent {
                            holder: acquisition.holder.clone(),
                        },
                        &dut,
                    );
                }
                let result = ChannelLendResult {
                    lease: token,
                    hw_id: acquisition.hw_id.clone(),
                    dut: acquisition.dut.clone(),
                    channels: acquisition
                        .group
                        .iter()
                        .zip(acquisition.ports.clone())
                        .map(|(channel, port)| ChannelLeasePort {
                            channel: *channel,
                            port,
                        })
                        .collect(),
                    document: acquisition.document.clone(),
                };
                leases.active.push(ActiveLease {
                    result: result.clone(),
                    owner: acquisition.owner,
                    holder: acquisition.holder.clone(),
                    automatic: acquisition.automatic,
                });
                Commit::Lent(result)
            }
        }
    }
}

fn lend_document(
    resolved: &PluginResolved,
    manifest: &Manifest,
    target: Option<&str>,
) -> Result<LendDocument, DiscoveryError> {
    let (source, name, image_base, channels, download) = match resolved {
        PluginResolved::Board => (
            CallSource::Board,
            PACKAGE_PATH.to_owned(),
            None::<String>,
            &manifest.channels[..],
            manifest.download.as_ref(),
        ),
        PluginResolved::Local(plugin) => {
            let document = plugin.document();
            (
                CallSource::Local,
                document.display().to_string(),
                document
                    .parent()
                    .map(|directory| directory.display().to_string()),
                plugin.channels(),
                plugin.download(),
            )
        }
    };
    let Some(download) = download else {
        return Err(DiscoveryError::config_invalid(format!(
            "the document {name} declares no `download` block: a lease needs the target it runs"
        )));
    };
    let declared = download
        .targets
        .iter()
        .map(|target| target.name.as_str())
        .collect::<Vec<_>>()
        .join(", ");
    let selected = match target {
        Some(requested) => download
            .targets
            .iter()
            .find(|target| target.name == requested)
            .ok_or_else(|| {
                DiscoveryError::config_invalid(format!(
                    "the request names `target` `{requested}`, which the document {name} does not \
                     declare: it declares {declared}"
                ))
            })?,
        None if download.targets.len() == 1 => &download.targets[0],
        None => {
            return Err(DiscoveryError::config_invalid(format!(
                "the request names no `target` and the document {name} declares {} targets \
                 ({declared}): name one",
                download.targets.len()
            )))
        }
    };
    Ok(LendDocument {
        source,
        target: selected.name.clone(),
        download: download.clone(),
        image_base,
        channels: channels.to_vec(),
    })
}

fn offline(channel: CanonicalChannel, detail: &str) -> DiscoveryError {
    DiscoveryError::channel(
        ErrorKind::ChannelOffline,
        format!("cannot write {channel}: {detail}"),
    )
}

#[derive(Debug, Default)]
struct State {
    binding: Option<Lifecycle>,
    boards: BTreeMap<String, String>,
    enumeration_error: Option<DiscoveryError>,
    overlay_conflict: Option<DiscoveryError>,
    settings_conflict: Option<DiscoveryError>,
    refused: Vec<DescribeRefusal>,
    ambiguity: Option<String>,
    leases: Leases,
    next_generation: u64,
}

impl State {
    fn failure(&self) -> Result<(), DiscoveryError> {
        if let Some(error) = &self.enumeration_error {
            return Err(error.clone());
        }
        if let Some(error) = &self.overlay_conflict {
            return Err(error.clone());
        }
        if let Some(detail) = &self.ambiguity {
            return Err(DiscoveryError::channel(
                ErrorKind::ChannelAttributionAmbiguous,
                detail.clone(),
            ));
        }
        Ok(())
    }

    fn settings_conflict_for(&self, hw_id: &str) -> Option<DiscoveryError> {
        if self
            .binding
            .as_ref()
            .is_some_and(|lifecycle| lifecycle.hw_id == hw_id)
        {
            self.settings_conflict.clone()
        } else {
            None
        }
    }

    fn refusals_for(&self, hw_id: &str) -> &[DescribeRefusal] {
        if self
            .binding
            .as_ref()
            .is_some_and(|lifecycle| lifecycle.hw_id == hw_id)
        {
            &self.refused
        } else {
            &[]
        }
    }

    fn rows(&self) -> Vec<ChannelStatus> {
        let Some(lifecycle) = &self.binding else {
            return Vec::new();
        };
        let dut = lifecycle.dut();
        lifecycle
            .channels
            .iter()
            .map(|(&channel, slot)| ChannelStatus {
                dut: dut.clone(),
                channel,
                alias: slot.settings.alias.clone(),
                transport: slot.settings.declared.transport,
                state: slot.state,
                detail: slot.offline_reason.clone(),
            })
            .collect()
    }

    fn offline_current(&mut self, packages: &HashMap<String, CachedPackage>) {
        if let Some(lifecycle) = self.binding.as_mut() {
            let declared: Vec<(CanonicalChannel, DeclaredChannel)> = lifecycle
                .default_channels
                .channels
                .iter()
                .map(|(channel, settings)| (*channel, settings.declared))
                .collect();
            let resolved = match resolve(packages, &lifecycle.hw_id, &declared) {
                Ok(resolved) => resolved,
                Err(_) => Resolved {
                    dut: lifecycle.hw_id.clone(),
                    channels: lifecycle.default_channels.clone(),
                },
            };
            lifecycle.apply_offline(&resolved, &mut self.next_generation);
        }
    }
}

fn lock_name(name: &StdMutex<String>) -> std::sync::MutexGuard<'_, String> {
    name.lock()
        .unwrap_or_else(std::sync::PoisonError::into_inner)
}

#[derive(Debug, Clone)]
struct Reservation {
    owner: Owner,
    group: Arc<[CanonicalChannel]>,
    abandoned: bool,
}

#[derive(Debug)]
struct ActiveLease {
    result: ChannelLendResult,
    owner: Owner,
    holder: String,
    automatic: bool,
}

#[derive(Debug)]
struct CompletedLease {
    owner: Owner,
    result: ChannelReleaseResult,
}

#[derive(Debug, Clone, Copy)]
enum LeaseEnd {
    Explicit,
    ConnectionClosed,
}

impl LeaseEnd {
    fn field(self) -> &'static str {
        match self {
            Self::Explicit => "explicit",
            Self::ConnectionClosed => "connection-closed",
        }
    }
}

struct LendPreparation {
    model: String,
    document: LendDocument,
    group: Vec<CanonicalChannel>,
}

type CloseReply = (CanonicalChannel, oneshot::Receiver<()>);

struct LendAcquisition {
    owner: Owner,
    holder: String,
    automatic: bool,
    hw_id: String,
    dut: String,
    ports: Vec<String>,
    document: LendDocument,
    group: Arc<[CanonicalChannel]>,
}

#[derive(Debug)]
enum Commit {
    Lent(ChannelLendResult),
    Abandoned(DiscoveryError),
    Lost(DiscoveryError),
    RolledBack(DiscoveryError),
}

#[derive(Debug, Default)]
struct Leases {
    next_number: u64,
    active: Vec<ActiveLease>,
    completed: Vec<CompletedLease>,
}

impl Leases {
    fn is_active(&self, channel: CanonicalChannel) -> bool {
        self.active.iter().any(|lease| {
            lease
                .result
                .channels
                .iter()
                .any(|port| port.channel == channel)
        })
    }

    fn reserves_board(&self, hw_id: &str) -> bool {
        self.active
            .iter()
            .any(|lease| lease.automatic && lease.result.hw_id == hw_id)
    }

    fn next_token(&mut self) -> String {
        self.next_number += 1;
        format!("lease-{:016x}", self.next_number)
    }
}

#[derive(Debug)]
struct Lifecycle {
    hw_id: String,
    dut: Arc<StdMutex<String>>,
    control_port: String,
    default_channels: DutChannels,
    channels: BTreeMap<CanonicalChannel, Channel>,
}

impl Lifecycle {
    fn new(
        binding: &Binding,
        resolved: &Resolved,
        control_port: &str,
        backends: &Arc<dyn SerialBackendFactory>,
        events: &mpsc::UnboundedSender<WorkerEvent>,
    ) -> Self {
        let channels = binding
            .channels()
            .map(|(channel, attributed)| {
                let settings = resolved
                    .channels
                    .settings(channel)
                    .expect("every bound locator has settings")
                    .clone();
                (
                    channel,
                    spawn_channel(
                        channel,
                        attributed.port.as_deref(),
                        settings,
                        backends,
                        events,
                    ),
                )
            })
            .collect();
        Self {
            hw_id: binding.hw_id.clone(),
            dut: Arc::new(StdMutex::new(resolved.dut.clone())),
            control_port: control_port.to_owned(),
            default_channels: DutChannels::default(),
            channels,
        }
    }

    fn dut(&self) -> String {
        lock_name(&self.dut).clone()
    }

    fn channels_listed(&self) -> String {
        self.channels
            .keys()
            .map(ToString::to_string)
            .collect::<Vec<_>>()
            .join(", ")
    }

    fn set_dut(&self, dut: &str) {
        *lock_name(&self.dut) = dut.to_owned();
    }

    #[allow(clippy::too_many_arguments)]
    fn apply_binding(
        &mut self,
        resolved: &Resolved,
        apply: &BindingApply<'_>,
        next_generation: &mut u64,
        stopping: bool,
        backends: &Arc<dyn SerialBackendFactory>,
        events: &mpsc::UnboundedSender<WorkerEvent>,
        streams: &SharedStreams,
    ) {
        let binding = &apply.binding;
        self.set_dut(&resolved.dut);
        self.default_channels = binding.dut_channels();
        let declared: std::collections::BTreeSet<CanonicalChannel> =
            binding.channels().map(|(channel, _)| channel).collect();
        let mut retired = Vec::new();
        for (&channel, slot) in &mut self.channels {
            if !declared.contains(&channel) && !slot.is_leased() {
                slot.close(next_generation);
                retired.push(channel);
            }
        }
        for channel in retired {
            self.channels.remove(&channel);
        }
        for (channel, attributed) in binding.channels() {
            let port = attributed.port.as_deref();
            let target = resolved
                .channels
                .settings(channel)
                .expect("every bound locator has settings");
            let slot = self
                .channels
                .entry(channel)
                .or_insert_with(|| spawn_channel(channel, port, target.clone(), backends, events));
            if slot.is_leased() {
                continue;
            }
            let serial_changed = slot.apply_settings(target);
            if let Some(stream) = target.declared.stream {
                bind_control_stream(
                    slot,
                    channel,
                    streams,
                    &self.hw_id,
                    &self.control_port,
                    stream,
                    serial_changed,
                    apply.retry_offline,
                    stopping,
                    events,
                    next_generation,
                );
                continue;
            }
            slot.stream = None;
            slot.stream_session = None;
            let Some(port) = port else {
                slot.close(next_generation);
                slot.port = None;
                slot.offline_reason = Some(
                    apply
                        .missing_reasons
                        .and_then(|reasons| reasons.get(&channel).cloned())
                        .unwrap_or_else(|| PORT_ABSENT_DETAIL.to_owned()),
                );
                continue;
            };
            slot.offline_reason = None;
            let port_changed = slot.port.as_deref() != Some(port);
            if serial_changed || port_changed {
                slot.close(next_generation);
                slot.port = Some(port.to_owned());
                slot.open_unless_stopping(port, next_generation, stopping);
            } else if apply.retry_offline
                && slot.state == ChannelState::Offline
                && !slot.pending_open
            {
                slot.open_unless_stopping(port, next_generation, stopping);
            }
        }
    }

    fn has_leases(&self) -> bool {
        self.channels.values().any(Channel::is_leased)
    }

    fn apply_offline(&mut self, resolved: &Resolved, next_generation: &mut u64) {
        self.set_dut(&resolved.dut);
        for (&channel, slot) in &mut self.channels {
            if slot.is_leased() {
                continue;
            }
            if let Some(target) = resolved.channels.settings(channel) {
                slot.apply_settings(target);
            }
            slot.close(next_generation);
        }
    }
}

fn spawn_channel(
    channel: CanonicalChannel,
    port: Option<&str>,
    settings: ChannelSettings,
    backends: &Arc<dyn SerialBackendFactory>,
    events: &mpsc::UnboundedSender<WorkerEvent>,
) -> Channel {
    let (worker, commands) = std::sync::mpsc::channel();
    drop(worker::spawn(
        channel,
        commands,
        events.clone(),
        Arc::clone(backends),
    ));
    Channel {
        ring: Ring::new(settings.buffer_bytes),
        rx_window: ThroughputWindow::new(),
        tx_window: ThroughputWindow::new(),
        state: ChannelState::Offline,
        stream: settings.declared.stream,
        stream_session: None,
        settings,
        port: port.map(str::to_owned),
        worker,
        generation: 0,
        pending_open: false,
        offline_reason: None,
        reservation: None,
        subscriptions: Vec::new(),
    }
}

struct RouteDelivery {
    events: mpsc::UnboundedSender<WorkerEvent>,
    channel: CanonicalChannel,
    generation: u64,
}

impl StreamRoute for RouteDelivery {
    fn frame(&self, data: &[u8]) {
        let _ = self.events.send(WorkerEvent {
            channel: self.channel,
            generation: self.generation,
            kind: WorkerEventKind::Data {
                at: Instant::now(),
                bytes: data.to_vec(),
            },
        });
    }

    fn ended(&self) {
        let _ = self.events.send(WorkerEvent {
            channel: self.channel,
            generation: self.generation,
            kind: WorkerEventKind::OpenFailed(format!(
                "the control session carrying {} ended",
                self.channel
            )),
        });
    }

    fn written(&self, bytes: u64, at: std::time::Instant) {
        let _ = self.events.send(WorkerEvent {
            channel: self.channel,
            generation: self.generation,
            kind: WorkerEventKind::Written { at, bytes },
        });
    }
}

#[allow(clippy::too_many_arguments)]
fn bind_control_stream(
    slot: &mut Channel,
    channel: CanonicalChannel,
    streams: &Arc<dyn StreamSource>,
    hw_id: &str,
    control_port: &str,
    stream: u16,
    serial_changed: bool,
    retry_offline: bool,
    stopping: bool,
    events: &mpsc::UnboundedSender<WorkerEvent>,
    next_generation: &mut u64,
) {
    slot.port = None;
    slot.stream = Some(stream);
    let route: Arc<dyn StreamRoute> = Arc::new(RouteDelivery {
        events: events.clone(),
        channel,
        generation: slot.generation,
    });
    let Some(session) = streams.bind_stream(hw_id, control_port, stream, route) else {
        if slot.state == ChannelState::Capturing {
            slot.set_state(ChannelState::Offline);
            slot.pending_open = false;
            slot.offline_reason = Some(format!("the control session of board {hw_id} is gone"));
        }
        return;
    };
    let due = serial_changed
        || slot.stream_session != Some(session)
        || (retry_offline && slot.state == ChannelState::Offline && !slot.pending_open);
    slot.stream_session = Some(session);
    if !due || stopping {
        return;
    }
    *next_generation += 1;
    slot.generation = *next_generation;
    slot.clear_windows();
    slot.pending_open = true;
    slot.offline_reason = None;
    let open_route: Arc<dyn StreamRoute> = Arc::new(RouteDelivery {
        events: events.clone(),
        channel,
        generation: slot.generation,
    });
    let _ = streams.bind_stream(hw_id, control_port, stream, open_route);
    spawn_stream_open(
        Arc::clone(streams),
        hw_id.to_owned(),
        control_port.to_owned(),
        stream,
        slot.settings.serial,
        events.clone(),
        channel,
        slot.generation,
    );
}

#[allow(clippy::too_many_arguments)]
fn spawn_stream_open(
    streams: Arc<dyn StreamSource>,
    hw_id: String,
    control_port: String,
    stream: u16,
    settings: SerialSettings,
    events: mpsc::UnboundedSender<WorkerEvent>,
    channel: CanonicalChannel,
    generation: u64,
) {
    tokio::spawn(async move {
        if let Err(detail) = streams.stream_open(&hw_id, &control_port, stream).await {
            let _ = events.send(WorkerEvent {
                channel,
                generation,
                kind: WorkerEventKind::OpenFailed(format!(
                    "stream {stream} of {hw_id} cannot open: {detail}"
                )),
            });
            return;
        }
        if channel == crate::channel::config::REPL_CHANNEL {
            let _ = events.send(WorkerEvent {
                channel,
                generation,
                kind: WorkerEventKind::Opened,
            });
            return;
        }
        if let Err(detail) = streams
            .stream_configure(&hw_id, &control_port, stream, uart_coding(settings))
            .await
        {
            let _ = events.send(WorkerEvent {
                channel,
                generation,
                kind: WorkerEventKind::OpenFailed(format!(
                    "stream {stream} of {hw_id} cannot configure: {detail}"
                )),
            });
            return;
        }
        let _ = events.send(WorkerEvent {
            channel,
            generation,
            kind: WorkerEventKind::Opened,
        });
    });
}

fn uart_coding(settings: SerialSettings) -> UartSettings {
    UartSettings {
        baud_rate: settings.baud_rate,
        data_bits: settings.data_bits,
        parity: match settings.parity {
            Parity::None => UartParity::None,
            Parity::Odd => UartParity::Odd,
            Parity::Even => UartParity::Even,
        },
        stop_bits: settings.stop_bits.as_u8(),
    }
}

enum WriteTarget {
    Port {
        worker: std::sync::mpsc::Sender<WorkerCommand>,
        generation: u64,
    },
    Stream {
        hw_id: String,
        control_port: String,
        stream: u16,
        generation: u64,
    },
}

impl WriteTarget {
    fn generation(&self) -> u64 {
        match self {
            Self::Port { generation, .. } | Self::Stream { generation, .. } => *generation,
        }
    }
}

fn write_target(lifecycle: &Lifecycle, slot: &Channel) -> WriteTarget {
    match slot.stream {
        Some(stream) => WriteTarget::Stream {
            hw_id: lifecycle.hw_id.clone(),
            control_port: lifecycle.control_port.clone(),
            stream,
            generation: slot.generation,
        },
        None => WriteTarget::Port {
            worker: slot.worker.clone(),
            generation: slot.generation,
        },
    }
}

#[derive(Debug)]
struct Resolved {
    dut: String,
    channels: DutChannels,
}

fn usb_ports_from_serial(ports: &[SerialPortInfo]) -> Vec<UsbPort> {
    let mut result = Vec::with_capacity(ports.len());
    for port in ports {
        let SerialPortType::UsbPort(usb) = &port.port_type else {
            continue;
        };
        let serial = usb.serial_number.clone().unwrap_or_default();
        let converted = UsbPort {
            path: port.port_name.clone(),
            hw_id: serial.clone(),
            vid: usb.vid,
            pid: usb.pid,
            serial,
            interface: usb.interface,
        };
        result.push(converted);
    }
    result
}

fn resolve(
    packages: &HashMap<String, CachedPackage>,
    hw_id: &str,
    declared: &[(CanonicalChannel, DeclaredChannel)],
) -> Result<Resolved, DiscoveryError> {
    let resolved = match packages.get(hw_id) {
        Some(CachedPackage::Valid { manifest, .. }) => {
            let dut = config::settings_for(declared.iter().copied(), Some(manifest))?;
            Resolved {
                dut: manifest.model.clone(),
                channels: dut,
            }
        }
        _ => Resolved {
            dut: hw_id.to_owned(),
            channels: config::DutChannels::for_channels(declared.iter().copied()),
        },
    };
    Ok(resolved)
}

#[derive(Debug)]
struct Channel {
    ring: Ring,
    rx_window: ThroughputWindow,
    tx_window: ThroughputWindow,
    state: ChannelState,
    settings: ChannelSettings,
    port: Option<String>,
    stream: Option<u16>,
    stream_session: Option<u64>,
    worker: std::sync::mpsc::Sender<WorkerCommand>,
    generation: u64,
    pending_open: bool,
    offline_reason: Option<String>,
    reservation: Option<Reservation>,
    subscriptions: Vec<Weak<Subscription>>,
}

impl Channel {
    fn apply_settings(&mut self, target: &ChannelSettings) -> bool {
        let serial_changed = self.settings.serial != target.serial;
        if self.ring.capacity() != target.buffer_bytes {
            self.ring.resize(target.buffer_bytes);
        }
        self.settings = target.clone();
        serial_changed
    }

    fn capture(&mut self, bytes: &[u8], at: Instant, exchange_held: bool) {
        self.rx_window.record(at, bytes.len() as u64);
        let from = self.ring.end();
        self.ring.push(bytes);
        let to = self.ring.end();
        let ring = &self.ring;
        self.subscriptions.retain(|weak| match weak.upgrade() {
            Some(subscription) => {
                subscription.deliver(ring, from, to, bytes, exchange_held);
                true
            }
            None => false,
        });
    }

    fn announce_lease(&mut self, phase: ChannelLeasePhase, dut: &str) {
        let params = ChannelLeaseParams {
            dut: dut.to_owned(),
            channel: self.settings.channel,
            phase,
        };
        let cycle = match params.phase {
            ChannelLeasePhase::Lent { .. } => LeaseCycle::Lent,
            ChannelLeasePhase::Released => LeaseCycle::Recovering,
            ChannelLeasePhase::Resumed => LeaseCycle::Idle,
        };
        self.subscriptions.retain(|weak| match weak.upgrade() {
            Some(subscription) => {
                subscription.announce(cycle, params.clone());
                true
            }
            None => false,
        });
    }

    fn close_subscriptions(&mut self, error: DiscoveryError) {
        for weak in self.subscriptions.drain(..) {
            if let Some(subscription) = weak.upgrade() {
                subscription.close(error.clone());
            }
        }
    }

    fn open(&mut self, port: &str, next_generation: &mut u64) {
        *next_generation += 1;
        self.generation = *next_generation;
        self.clear_windows();
        self.pending_open = true;
        let _ = self.worker.send(WorkerCommand::Open {
            generation: self.generation,
            port: port.to_owned(),
            settings: self.settings.serial,
        });
    }

    fn set_state(&mut self, state: ChannelState) {
        if state != ChannelState::Capturing {
            self.clear_windows();
        }
        self.state = state;
    }

    fn clear_windows(&mut self) {
        self.rx_window.clear();
        self.tx_window.clear();
    }

    fn open_unless_stopping(&mut self, port: &str, next_generation: &mut u64, stopping: bool) {
        if stopping {
            self.set_state(ChannelState::Offline);
            self.pending_open = false;
            self.offline_reason = Some(STOPPING_DETAIL.to_owned());
        } else {
            self.open(port, next_generation);
        }
    }

    fn end_lease(&mut self, next_generation: &mut u64) {
        self.reservation = None;
        self.bump_generation(next_generation);
        self.set_state(ChannelState::Offline);
        self.offline_reason = None;
    }

    fn close(&mut self, next_generation: &mut u64) {
        if self.state != ChannelState::Offline || self.pending_open {
            let (reply, _acknowledgement) = oneshot::channel();
            let _ = self.worker.send(WorkerCommand::Close { reply });
        }
        *next_generation += 1;
        self.generation = *next_generation;
        self.set_state(ChannelState::Offline);
        self.pending_open = false;
        self.offline_reason = None;
    }

    fn bump_generation(&mut self, next_generation: &mut u64) {
        *next_generation += 1;
        self.generation = *next_generation;
        self.pending_open = false;
    }

    fn is_reserved(&self) -> bool {
        self.reservation.is_some()
    }

    fn is_lent(&self) -> bool {
        self.state == ChannelState::Lent
    }

    fn is_leased(&self) -> bool {
        self.is_reserved() || self.is_lent()
    }
}

impl Drop for Channel {
    fn drop(&mut self) {
        self.close_subscriptions(DiscoveryError::channel(
            ErrorKind::ChannelOffline,
            "the channel binding ended, so the attachment is closed",
        ));
    }
}

struct BindingApply<'a> {
    binding: Binding,
    missing_reasons: Option<&'a BTreeMap<CanonicalChannel, String>>,
    retry_offline: bool,
    control_port: String,
}

fn apply_binding_snapshot(
    state: &mut State,
    packages: &HashMap<String, CachedPackage>,
    mut apply: BindingApply<'_>,
    backends: &Arc<dyn SerialBackendFactory>,
    events: &mpsc::UnboundedSender<WorkerEvent>,
    streams: &SharedStreams,
    stopping: bool,
) {
    state.ambiguity = None;
    state.overlay_conflict = None;
    state.settings_conflict = None;
    let different = state
        .binding
        .as_ref()
        .is_some_and(|lifecycle| lifecycle.hw_id != apply.binding.hw_id);
    if different && state.binding.as_ref().is_some_and(Lifecycle::has_leases) {
        state.offline_current(packages);
        return;
    }
    let is_new = state.binding.is_none() || different;
    apply.retry_offline = apply.retry_offline || is_new;
    let declared: Vec<(CanonicalChannel, DeclaredChannel)> = apply
        .binding
        .channels()
        .map(|(channel, attributed)| (channel, attributed.declared))
        .collect();
    let resolved = match resolve(packages, &apply.binding.hw_id, &declared) {
        Ok(resolved) => resolved,
        Err(error) => {
            state.settings_conflict = Some(error);
            Resolved {
                dut: apply.binding.hw_id.clone(),
                channels: apply.binding.dut_channels(),
            }
        }
    };
    if different {
        state.binding = None;
    }
    let control_port = apply.control_port.clone();
    let lifecycle = state.binding.get_or_insert_with(|| {
        Lifecycle::new(&apply.binding, &resolved, &control_port, backends, events)
    });
    lifecycle.apply_binding(
        &resolved,
        &apply,
        &mut state.next_generation,
        stopping,
        backends,
        events,
        streams,
    );
}

#[cfg(test)]
mod tests;
