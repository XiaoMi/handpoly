//! The internal lease methods over the real serve loop.
//!
//! `channel.lend` and `channel.release` are not a public CLI surface: these
//! tests speak raw JSON-RPC over the platform's real endpoint (tests/common) and
//! pin the dispatch contract -
//! the per-connection owner, the exact parameters and results, `channel-lent`
//! conflicts within and across connections, id-less rejections, malformed and
//! unknown input, global failures, and the absence of partial effects.
//!
//! The channel boundary is a scripted fake that mirrors the manager's ownership
//! rules (one owner per connection, one active token per group, per-owner
//! completed-token replay) and its cleanup contract: a normal end awaits the
//! release and disarms the guard, an aborted task drops an armed guard that only
//! queues the owner, and a queued owner is released by the final drain. The fake
//! also mirrors the one observable recovery effect - a release attempts recovery
//! unless the manager is stopping - so "cleanup never reopens during shutdown" is
//! assertable without USB hardware. The manager's own unit tests remain the
//! authority on acquisition, recovery and lifecycle semantics.

mod common;

use std::time::Duration;

use std::sync::{Arc, Mutex};

use tokio::sync::mpsc;

use hand_contracts::channel::{
    ChannelLeasePort, ChannelLendParams, ChannelLendResult, ChannelReleaseParams,
    ChannelReleaseResult, METHOD_CHANNEL_LEND, METHOD_CHANNEL_RELEASE,
};
use hand_contracts::{
    CallSource, CanonicalChannel, ChannelData, ChannelEntryFile, ChannelList, ChannelReadResult,
    ChannelSendResult, ChannelTail, Download, ErrorKind, LendDocument, Request, RequestId,
    Response, Target, DOMAIN_ERROR, JSONRPC_VERSION,
};

use hand_daemon::channel::manager::Owner;
use hand_daemon::server::ConnectionGuard;
use hand_daemon::{
    AttachmentDelivery, AttachmentInput, AttachmentStream, ChannelFuture, ChannelService,
    DiscoveryError, Endpoint,
};
use serde_json::{json, Value};

use common::{
    case_local, scratch, shut_down, start_daemon_channels, Client, HW_ID, SERIAL0, SERIAL1,
    SERIAL2, SERIAL3, SWD0,
};

/// DUT alias the fake reports.
const DUT: &str = "front-lock";

/// The OS ports the fake hands out, one per canonical channel.
const PORTS: [(CanonicalChannel, &str); 5] = [
    (SERIAL0, "/dev/ttyLEASE0"),
    (SERIAL1, "/dev/ttyLEASE1"),
    (SERIAL2, "/dev/ttyLEASE2"),
    (SERIAL3, "/dev/ttyLEASE3"),
    (SWD0, "/dev/ttyLEASEDUT"),
];

fn port_for(channel: CanonicalChannel) -> &'static str {
    PORTS
        .iter()
        .find_map(|&(candidate, port)| (candidate == channel).then_some(port))
        .expect("a fake port for the channel")
}

/// An absolute working directory the lease requests carry on this host.
#[cfg(unix)]
const CWD: &str = "/work/product";

/// An absolute working directory the lease requests carry on this host.
#[cfg(windows)]
const CWD: &str = r"C:\work\product";

/// One decoded lease call the fake received, with the owner it arrived under.
#[derive(Debug, Clone, PartialEq, Eq)]
enum Call {
    Lend {
        owner: Owner,
        dut: Option<String>,
        /// The requested group, or `None` for automatic download mode.
        channels: Option<Vec<String>>,
        target: Option<String>,
        holder: String,
    },
    Release {
        owner: Owner,
        lease: String,
    },
}

impl Call {
    /// The owner the request arrived under.
    fn owner(&self) -> Owner {
        match self {
            Call::Lend { owner, .. } | Call::Release { owner, .. } => *owner,
        }
    }
}

/// One committed lease the fake holds.
#[derive(Debug, Clone)]
struct ActiveLease {
    token: String,
    owner: Owner,
    ports: Vec<ChannelLeasePort>,
    /// Whether this lease is an automatic download, which owns its whole board.
    board: bool,
}

/// How a connection's leases were released.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum How {
    /// The connection ran its epilogue and awaited the release itself.
    Normal,
    /// Its task was gone, so its guard queued the owner for the manager.
    Queued,
}

/// One automatic release the fake performed, and what it did besides.
#[derive(Debug, Clone, PartialEq, Eq)]
struct Release {
    owner: Owner,
    /// Channels the owner still held; empty when it had nothing to release.
    channels: Vec<CanonicalChannel>,
    how: How,
    /// Whether a recovery attempt followed, i.e. it was not suppressed.
    reopened: bool,
}

/// The fake's lease registry: active tokens plus each owner's completed results.
#[derive(Default)]
struct Model {
    next: u64,
    active: Vec<ActiveLease>,
    completed: Vec<(Owner, ChannelReleaseResult)>,
    /// Owners whose armed guard was dropped without a completed release.
    queued: Vec<Owner>,
    /// Every automatic release, in the order the fake performed them.
    releases: Vec<Release>,
    /// Guards dropped while still armed: only an aborted task does this.
    armed_drops: usize,
    /// Recovery attempts a release made, suppressed while stopping.
    recovery_opens: usize,
    /// Whether the daemon marked itself stopping before the connection drain.
    stopping: bool,
}

impl Model {
    /// Whether `channel` is held by an active lease.
    fn is_lent(&self, channel: CanonicalChannel) -> bool {
        self.active
            .iter()
            .any(|lease| lease.ports.iter().any(|port| port.channel == channel))
    }
}

/// A channel boundary that answers leases from a small in-memory registry.
struct FakeLeases {
    calls: Mutex<Vec<Call>>,
    model: Arc<Mutex<Model>>,
    lend_failure: Mutex<Option<DiscoveryError>>,
    release_failure: Mutex<Option<DiscoveryError>>,
    /// The channel the fake's selected download target declares, or `None` for a
    /// no-UART target. Automatic mode lends exactly this and never invents one.
    target_channel: Mutex<Option<String>>,
    /// Release events, so a test waits for cleanup instead of polling for it.
    events: mpsc::UnboundedSender<Release>,
    received: tokio::sync::Mutex<mpsc::UnboundedReceiver<Release>>,
}

/// One connection's identity in the fake, plus its abort-safe fallback.
struct FakeGuard {
    owner: Owner,
    model: Arc<Mutex<Model>>,
    armed: bool,
}

impl ConnectionGuard for FakeGuard {
    fn owner(&self) -> Owner {
        self.owner
    }

    fn disarm(&mut self) {
        self.armed = false;
    }
}

impl Drop for FakeGuard {
    fn drop(&mut self) {
        if !self.armed {
            return;
        }
        // Exactly what the manager's guard does: a synchronous queue push, with
        // no await and no lock a running request could be holding.
        let mut model = self
            .model
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner);
        model.armed_drops += 1;
        model.queued.push(self.owner);
    }
}

impl FakeLeases {
    fn new() -> Arc<Self> {
        let (events, received) = mpsc::unbounded_channel();
        Arc::new(Self {
            calls: Mutex::new(Vec::new()),
            model: Arc::new(Mutex::new(Model::default())),
            lend_failure: Mutex::new(None),
            release_failure: Mutex::new(None),
            target_channel: Mutex::new(Some("burn".to_owned())),
            events,
            received: tokio::sync::Mutex::new(received),
        })
    }

    /// Make the selected target declare `channel`, or no channel when `None`.
    fn set_target_channel(&self, channel: Option<&str>) {
        *self.target_channel.lock().expect("the target channel") = channel.map(str::to_owned);
    }

    /// The next automatic release, waiting up to five seconds for one.
    async fn next_release(&self) -> Release {
        tokio::time::timeout(Duration::from_secs(5), self.received.lock().await.recv())
            .await
            .expect("a connection release within five seconds")
            .expect("a live release channel")
    }

    /// Every automatic release so far.
    fn releases(&self) -> Vec<Release> {
        self.model.lock().expect("the lease model").releases.clone()
    }

    /// Guards dropped while still armed.
    fn armed_drops(&self) -> usize {
        self.model.lock().expect("the lease model").armed_drops
    }

    /// Recovery attempts a release made.
    fn recovery_opens(&self) -> usize {
        self.model.lock().expect("the lease model").recovery_opens
    }

    /// Release everything `owner` holds, then report it.
    ///
    /// A release with nothing to release reports empty channels: it is still an
    /// observable cleanup, and it must not attempt recovery.
    fn release_owned(&self, owner: Owner, how: How) {
        let event = {
            let mut model = self.model.lock().expect("the lease model");
            let mut channels = Vec::new();
            let mut index = 0;
            while index < model.active.len() {
                if model.active[index].owner == owner {
                    let lease = model.active.remove(index);
                    let result = ChannelReleaseResult {
                        lease: lease.token,
                        channels: lease.ports.iter().map(|port| port.channel).collect(),
                    };
                    let channels_of_lease = result.channels.clone();
                    model.completed.push((owner, result));
                    channels.extend(channels_of_lease);
                } else {
                    index += 1;
                }
            }
            // Recovery is the manager's next reconciliation; the one effect this
            // fake models is that it opens no port while the daemon is stopping.
            let reopened = !channels.is_empty() && !model.stopping;
            if reopened {
                model.recovery_opens += 1;
            }
            let event = Release {
                owner,
                channels,
                how,
                reopened,
            };
            model.releases.push(event.clone());
            event
        };
        let _ = self.events.send(event);
    }

    fn calls(&self) -> Vec<Call> {
        self.calls.lock().expect("the call log").clone()
    }

    /// The tokens and owners the fake currently holds, in commit order.
    fn active(&self) -> Vec<(String, Owner, Vec<CanonicalChannel>)> {
        self.model
            .lock()
            .expect("the lease model")
            .active
            .iter()
            .map(|lease| {
                (
                    lease.token.clone(),
                    lease.owner,
                    lease.ports.iter().map(|port| port.channel).collect(),
                )
            })
            .collect()
    }

    fn fail_lend_with(&self, kind: ErrorKind, message: &str) {
        *self.lend_failure.lock().expect("the lend failure") = Some(DiscoveryError {
            kind,
            message: message.to_owned(),
            hint: None,
        });
    }

    fn fail_release_with(&self, kind: ErrorKind, message: &str) {
        *self.release_failure.lock().expect("the release failure") = Some(DiscoveryError {
            kind,
            message: message.to_owned(),
            hint: None,
        });
    }

    fn clear_failures(&self) {
        *self.lend_failure.lock().expect("the lend failure") = None;
        *self.release_failure.lock().expect("the release failure") = None;
    }
}

/// Resolve a canonical name, or the `burn` alias for `serial:1`.
fn resolve(name: &str) -> Option<CanonicalChannel> {
    match name {
        "serial:0" => Some(SERIAL0),
        "serial:1" => Some(SERIAL1),
        "serial:2" => Some(SERIAL2),
        "serial:3" => Some(SERIAL3),
        "swd:0" => Some(SWD0),
        "burn" => Some(SERIAL1),
        _ => None,
    }
}

fn invalid_request(message: impl Into<String>) -> DiscoveryError {
    DiscoveryError {
        kind: ErrorKind::InvalidRequest,
        message: message.into(),
        hint: None,
    }
}

fn channel_not_found(message: impl Into<String>) -> DiscoveryError {
    DiscoveryError {
        kind: ErrorKind::ChannelNotFound,
        message: message.into(),
        hint: None,
    }
}

fn channel_lent(message: impl Into<String>) -> DiscoveryError {
    DiscoveryError {
        kind: ErrorKind::ChannelLent,
        message: message.into(),
        hint: None,
    }
}

impl ChannelService for FakeLeases {
    fn list<'a>(&'a self, _dut: Option<&'a str>) -> ChannelFuture<'a, ChannelList> {
        Box::pin(async { Ok(ChannelList::empty()) })
    }

    fn read<'a>(
        &'a self,
        _dut: Option<&'a str>,
        channel: &'a str,
        _tail: ChannelTail,
    ) -> ChannelFuture<'a, ChannelReadResult> {
        let channel = resolve(channel).expect("a canonical channel name");
        Box::pin(async move {
            Ok(ChannelReadResult {
                dut: DUT.to_owned(),
                channel,
                data: ChannelData::from_bytes(b""),
            })
        })
    }

    fn send<'a>(
        &'a self,
        _dut: Option<&'a str>,
        channel: &'a str,
        _data: Vec<u8>,
        _append_line_ending: bool,
    ) -> ChannelFuture<'a, ChannelSendResult> {
        let channel = resolve(channel).expect("a canonical channel name");
        let lent = self.model.lock().expect("the lease model").is_lent(channel);
        Box::pin(async move {
            if lent {
                return Err(channel_lent("the channel is lent"));
            }
            Ok(ChannelSendResult {
                dut: DUT.to_owned(),
                channel,
                sent: 0,
            })
        })
    }

    fn input<'a>(
        &'a self,
        _hw_id: &'a str,
        _channel: CanonicalChannel,
        _data: Vec<u8>,
        _delivery: &'a AttachmentDelivery,
    ) -> ChannelFuture<'a, AttachmentInput> {
        Box::pin(async { Ok(AttachmentInput::Written) })
    }

    fn attach<'a>(
        &'a self,
        _dut: Option<&'a str>,
        _channel: &'a str,
        _tail: ChannelTail,
    ) -> ChannelFuture<'a, Box<dyn AttachmentStream>> {
        Box::pin(async { Err(channel_not_found("no attachment here")) })
    }

    fn lend<'a>(
        &'a self,
        owner: Owner,
        params: &'a ChannelLendParams,
    ) -> ChannelFuture<'a, ChannelLendResult> {
        self.calls.lock().expect("the call log").push(Call::Lend {
            owner,
            dut: params.dut.clone(),
            channels: params.channels.clone(),
            target: params.target.clone(),
            holder: params.holder.clone(),
        });
        let answer = self.lend_answer(owner, params);
        Box::pin(async move { answer })
    }

    fn release<'a>(
        &'a self,
        owner: Owner,
        params: &'a ChannelReleaseParams,
    ) -> ChannelFuture<'a, ChannelReleaseResult> {
        self.calls
            .lock()
            .expect("the call log")
            .push(Call::Release {
                owner,
                lease: params.lease.clone(),
            });
        let answer = self.release_answer(owner, params);
        Box::pin(async move { answer })
    }

    fn connection_guard(&self) -> Box<dyn ConnectionGuard> {
        Box::new(FakeGuard {
            owner: Owner::mint(),
            model: Arc::clone(&self.model),
            armed: true,
        })
    }

    fn mark_stopping(&self) {
        self.model.lock().expect("the lease model").stopping = true;
    }

    fn release_connection<'a>(&'a self, owner: Owner) -> ChannelFuture<'a, usize> {
        let held = self
            .model
            .lock()
            .expect("the lease model")
            .active
            .iter()
            .filter(|lease| lease.owner == owner)
            .count();
        self.release_owned(owner, How::Normal);
        Box::pin(async move { Ok(held) })
    }

    fn finish_connection_cleanup<'a>(&'a self) -> ChannelFuture<'a, usize> {
        let queued: Vec<Owner> = {
            let mut model = self.model.lock().expect("the lease model");
            std::mem::take(&mut model.queued)
        };
        for owner in &queued {
            self.release_owned(*owner, How::Queued);
        }
        Box::pin(async move { Ok(queued.len()) })
    }
}

impl FakeLeases {
    /// The fake's `channel.lend`: request shape, then the global failure, then
    /// resolution, conflicts and one commit, mirroring the manager's order.
    fn lend_answer(
        &self,
        owner: Owner,
        params: &ChannelLendParams,
    ) -> Result<ChannelLendResult, DiscoveryError> {
        // The array form alone decides the mode: an absent member is automatic
        // download mode, an explicit array is a direct group, and an explicit empty
        // array asked for nothing.
        let automatic = params.channels.is_none();
        let names = match params.channels.clone() {
            Some(channels) if channels.is_empty() => {
                return Err(invalid_request(
                    "a lease must omit `channels` for automatic download mode or name at \
                     least one channel",
                ))
            }
            Some(channels) => channels,
            None => match self
                .target_channel
                .lock()
                .expect("the target channel")
                .clone()
            {
                Some(channel) => vec![channel],
                None => Vec::new(),
            },
        };
        if params.holder.is_empty() {
            return Err(invalid_request("a lease must name the holder"));
        }
        if let Some(failure) = self.lend_failure.lock().expect("the lend failure").clone() {
            return Err(failure);
        }
        let mut group = Vec::with_capacity(names.len());
        for name in &names {
            let channel = resolve(name)
                .ok_or_else(|| channel_not_found(format!("no channel is named `{name}`")))?;
            if group.contains(&channel) {
                return Err(invalid_request(format!(
                    "channel `{channel}` is named more than once"
                )));
            }
            group.push(channel);
        }
        group.sort_unstable();
        let mut model = self.model.lock().expect("the lease model");
        // An automatic download owns its board until release or cleanup, so even a
        // different target or no UART at all is refused while one holds it.
        if automatic && model.active.iter().any(|lease| lease.board) {
            return Err(channel_lent(format!(
                "the board {HW_ID} is already held by an automatic download"
            )));
        }
        for channel in &group {
            if model.is_lent(*channel) {
                return Err(channel_lent(format!("channel `{channel}` is already lent")));
            }
        }
        model.next += 1;
        let token = format!("lease-{:016x}", model.next);
        let ports: Vec<ChannelLeasePort> = group
            .iter()
            .map(|channel| ChannelLeasePort {
                channel: *channel,
                port: port_for(*channel).to_owned(),
            })
            .collect();
        model.active.push(ActiveLease {
            token: token.clone(),
            owner,
            ports: ports.clone(),
            board: automatic,
        });
        Ok(ChannelLendResult {
            lease: token,
            hw_id: HW_ID.to_owned(),
            dut: params.dut.clone().unwrap_or_else(|| DUT.to_owned()),
            channels: ports,
            document: self.document(params.target.as_deref()),
        })
    }

    /// The document facts the fake reports, built from the target channel it was
    /// asked to serve so the IPC shape is exercised end to end.
    fn document(&self, target: Option<&str>) -> LendDocument {
        let channel = self
            .target_channel
            .lock()
            .expect("the target channel")
            .clone();
        LendDocument {
            source: CallSource::Local,
            target: target.unwrap_or("app").to_owned(),
            download: Download {
                targets: vec![Target {
                    name: target.unwrap_or("app").to_owned(),
                    channel: channel.clone(),
                    command: vec!["prog".to_owned(), "{image}".to_owned()],
                    image: Some(std::path::PathBuf::from("app.bin")),
                    pre_download: None,
                    post_download: None,
                    success: None,
                }],
            },
            image_base: Some("/work/product".to_owned()),
            channels: channel
                .as_deref()
                .and_then(resolve)
                .map(|channel| {
                    vec![ChannelEntryFile {
                        channel: channel.to_string(),
                        alias: Some("burn".to_owned()),
                        baud_rate: Some(921_600),
                        data_bits: None,
                        parity: None,
                        stop_bits: None,
                        flow_control: None,
                        line_ending: None,
                        buffer_bytes: None,
                    }]
                })
                .unwrap_or_default(),
        }
    }

    /// The fake's `channel.release`: token validation, owner check, one removal,
    /// and the owning connection's completed-token replay.
    fn release_answer(
        &self,
        owner: Owner,
        params: &ChannelReleaseParams,
    ) -> Result<ChannelReleaseResult, DiscoveryError> {
        if params.lease.is_empty() {
            return Err(invalid_request("a release must name the lease token"));
        }
        if let Some(failure) = self
            .release_failure
            .lock()
            .expect("the release failure")
            .clone()
        {
            return Err(failure);
        }
        let mut model = self.model.lock().expect("the lease model");
        let Some(index) = model
            .active
            .iter()
            .position(|lease| lease.token == params.lease)
        else {
            return match model
                .completed
                .iter()
                .rev()
                .find(|(holder, result)| *holder == owner && result.lease == params.lease)
            {
                Some((_, result)) => Ok(result.clone()),
                None => Err(invalid_request("no such lease token")),
            };
        };
        if model.active[index].owner != owner {
            return Err(channel_lent("the lease belongs to another connection"));
        }
        let lease = model.active.remove(index);
        let result = ChannelReleaseResult {
            lease: lease.token,
            channels: lease.ports.iter().map(|port| port.channel).collect(),
        };
        model.completed.push((owner, result.clone()));
        Ok(result)
    }
}

/// Send one request with an explicit `params` value and read its answer.
async fn call(client: &mut Client, method: &str, id: i64, params: Value) -> Response {
    let request = Request {
        jsonrpc: JSONRPC_VERSION.to_owned(),
        id: Some(RequestId::Number(id)),
        method: method.to_owned(),
        params: Some(params),
    };
    client
        .send_raw(&serde_json::to_string(&request).expect("a request serializes"))
        .await;
    client.read().await
}

/// Send one `channel.lend` for `channels` with no DUT selector.
async fn lend(client: &mut Client, id: i64, channels: &[&str], holder: &str) -> Response {
    call(
        client,
        METHOD_CHANNEL_LEND,
        id,
        json!({"channels": channels, "holder": holder, "cwd": CWD}),
    )
    .await
}

/// Send one automatic-download `channel.lend`: the `channels` member is omitted,
/// which is the whole mode decision.
async fn automatic_lend(client: &mut Client, id: i64, holder: &str) -> Response {
    call(
        client,
        METHOD_CHANNEL_LEND,
        id,
        json!({"holder": holder, "cwd": CWD, "target": "app"}),
    )
    .await
}

/// Send one `channel.release` for `token`.
async fn release(client: &mut Client, id: i64, token: &str) -> Response {
    call(client, METHOD_CHANNEL_RELEASE, id, json!({"lease": token})).await
}

/// The token of a successful lend answer.
fn token_of(response: &Response) -> String {
    assert!(response.error.is_none(), "the lend failed: {response:?}");
    response.result.as_ref().expect("a lend result")["lease"]
        .as_str()
        .expect("a string token")
        .to_owned()
}

/// A failed answer: its JSON-RPC code, structured kind and detail, and summary.
struct Failure {
    code: i64,
    kind: String,
    detail: String,
    summary: String,
}

/// The parts of a failed answer these tests branch on.
///
/// `error.data` carries the precise kind and detail; `error.message` is the
/// rewordable top-level summary a human reads.
fn failure_of(response: &Response) -> Failure {
    let error = response.error.as_ref().expect("an error");
    let data = error.data.as_ref().expect("structured error data");
    Failure {
        code: error.code,
        kind: data.kind.to_string(),
        detail: data.message.clone(),
        summary: error.message.clone(),
    }
}

/// Assert a failed answer is the domain failure `kind` with `detail` and
/// `summary`.
fn assert_domain_failure(response: &Response, kind: &str, summary: &str) -> String {
    let failure = failure_of(response);
    assert_eq!(failure.code, DOMAIN_ERROR, "a domain failure is -32000");
    assert_eq!(failure.kind, kind);
    assert_eq!(failure.summary, summary);
    failure.detail
}

async fn lend_answers_the_exact_result_and_release_repeats_it() {
    let base = scratch("lease-round-trip");
    let fake = FakeLeases::new();
    let (endpoint, task, _log) =
        start_daemon_channels(&base, Arc::new(hand_daemon::SystemDiscovery), fake.clone()).await;
    let mut client = Client::connect(&endpoint).await;

    // A group named out of order comes back in canonical locator order, with the
    // board's own port lent last.
    let response = lend(
        &mut client,
        1,
        &["serial:2", "swd:0", "serial:0"],
        "downloader",
    )
    .await;
    assert_eq!(response.id, Some(RequestId::Number(1)));
    let token = token_of(&response);
    assert_eq!(
        response.result.expect("a lend result"),
        json!({
            "lease": token,
            "hw_id": HW_ID,
            "dut": DUT,
            "channels": [
                {"channel": "serial:0", "port": port_for(SERIAL0)},
                {"channel": "serial:2", "port": port_for(SERIAL2)},
                {"channel": "swd:0", "port": port_for(SWD0)},
            ],
            "document": {
                "source": "local",
                "target": "app",
                "download": {
                    "targets": [{
                        "name": "app",
                        "channel": "burn",
                        "command": ["prog", "{image}"],
                        "image": "app.bin",
                    }],
                },
                "image_base": "/work/product",
                "channels": [{
                    "channel": "serial:1",
                    "alias": "burn",
                    "baud_rate": 921600,
                }],
            },
        }),
        "the lend result carries lease, hw_id, dut, per-channel ports and the document"
    );
    let calls = fake.calls();
    assert_eq!(calls.len(), 1, "one lend reached the boundary: {calls:?}");
    let Call::Lend {
        owner,
        dut,
        channels,
        target,
        holder,
    } = calls[0].clone()
    else {
        panic!("expected a lend call, got {calls:?}");
    };
    assert_eq!(dut, None, "an omitted DUT stays omitted");
    assert_eq!(
        channels,
        Some(vec![
            "serial:2".to_owned(),
            "swd:0".to_owned(),
            "serial:0".to_owned(),
        ]),
        "the request order reaches the boundary unchanged"
    );
    assert_eq!(target, None, "an omitted target stays omitted");
    assert_eq!(holder, "downloader");

    // Release repeats the token and the canonical channel list.
    let response = release(&mut client, 2, &token).await;
    assert!(response.error.is_none(), "{response:?}");
    assert_eq!(
        response.result.expect("a release result"),
        json!({"lease": token, "channels": ["serial:0", "serial:2", "swd:0"]})
    );

    // The same connection presents the same owner for both calls.
    let calls = fake.calls();
    let Call::Release {
        owner: release_owner,
        lease,
    } = calls[1].clone()
    else {
        panic!("expected a release call, got {calls:?}");
    };
    assert_eq!(lease, token);
    assert_eq!(owner, release_owner, "one connection, one owner");

    // Two lends never reuse a token.
    let first = token_of(&lend(&mut client, 3, &["serial:3"], "tool").await);
    let second = token_of(&lend(&mut client, 4, &["serial:1"], "tool").await);
    assert_ne!(first, second);

    drop(client);
    shut_down(&endpoint).await;
    task.await.expect("the daemon task").expect("a clean stop");
}

async fn every_connection_has_its_own_owner_and_a_foreign_release_is_refused() {
    let base = scratch("lease-foreign");
    let fake = FakeLeases::new();
    let (endpoint, task, _log) =
        start_daemon_channels(&base, Arc::new(hand_daemon::SystemDiscovery), fake.clone()).await;
    let mut owner_connection = Client::connect(&endpoint).await;
    let mut other_connection = Client::connect(&endpoint).await;

    let token = token_of(&lend(&mut owner_connection, 1, &["serial:0"], "tool").await);
    let foreign = release(&mut other_connection, 2, &token).await;
    let detail = assert_domain_failure(
        &foreign,
        "channel-lent",
        "channel is lent to another client",
    );
    assert!(
        detail.contains("another connection"),
        "the detail names the cause: {detail}"
    );
    assert_eq!(
        fake.active(),
        vec![(
            token.clone(),
            fake.calls()[0].clone().owner(),
            vec![SERIAL0]
        )],
        "a foreign release changes no lease"
    );

    // Both connections lease the same group independently: the owners differ.
    let other = token_of(&lend(&mut other_connection, 3, &["serial:1"], "other-tool").await);
    assert_ne!(token, other);
    assert_eq!(fake.active().len(), 2);
    assert_ne!(
        fake.calls()[0].clone().owner(),
        fake.calls()[2].clone().owner(),
        "each connection gets its own process-unique owner"
    );

    // Each connection releases only its own token.
    assert!(release(&mut other_connection, 4, &other)
        .await
        .error
        .is_none());
    assert_eq!(fake.active().len(), 1);
    let released = release(&mut owner_connection, 5, &token).await;
    assert!(released.error.is_none(), "{released:?}");
    assert!(fake.active().is_empty());

    drop(owner_connection);
    drop(other_connection);
    shut_down(&endpoint).await;
    task.await.expect("the daemon task").expect("a clean stop");
}

async fn an_identical_retry_by_the_same_owner_is_a_conflict() {
    let base = scratch("lease-retry");
    let fake = FakeLeases::new();
    let (endpoint, task, _log) =
        start_daemon_channels(&base, Arc::new(hand_daemon::SystemDiscovery), fake.clone()).await;
    let mut client = Client::connect(&endpoint).await;

    let token = token_of(&lend(&mut client, 1, &["serial:0", "serial:1"], "tool").await);
    let retry = lend(&mut client, 2, &["serial:0", "serial:1"], "tool").await;
    assert_domain_failure(&retry, "channel-lent", "channel is lent to another client");
    assert_eq!(
        fake.active(),
        vec![(
            token.clone(),
            fake.calls()[0].clone().owner(),
            vec![SERIAL0, SERIAL1]
        )],
        "a retry issues no second token"
    );

    // Overlapping a subset conflicts too, and nothing is revoked.
    let subset = lend(&mut client, 3, &["serial:1"], "tool").await;
    assert_eq!(failure_of(&subset).kind, "channel-lent");
    assert_eq!(fake.active().len(), 1);

    // The original geometry is still releasable as one group.
    let released = release(&mut client, 4, &token).await;
    assert_eq!(
        released.result.expect("a release result"),
        json!({"lease": token, "channels": ["serial:0", "serial:1"]})
    );

    drop(client);
    shut_down(&endpoint).await;
    task.await.expect("the daemon task").expect("a clean stop");
}

async fn a_conflicting_group_lends_nothing() {
    let base = scratch("lease-group-conflict");
    let fake = FakeLeases::new();
    let (endpoint, task, _log) =
        start_daemon_channels(&base, Arc::new(hand_daemon::SystemDiscovery), fake.clone()).await;
    let mut first = Client::connect(&endpoint).await;
    let mut second = Client::connect(&endpoint).await;

    let token = token_of(&lend(&mut first, 1, &["serial:0"], "tool").await);
    let conflicting = lend(&mut second, 2, &["serial:1", "serial:0"], "other-tool").await;
    assert_eq!(failure_of(&conflicting).kind, "channel-lent");
    assert_eq!(
        fake.active().len(),
        1,
        "the non-conflicting member of a rejected group is not lent"
    );

    // The other member is still free, which proves the rejected group reserved
    // nothing.
    assert!(lend(&mut second, 3, &["serial:1"], "other-tool")
        .await
        .error
        .is_none());
    assert!(release(&mut first, 4, &token).await.error.is_none());

    drop(first);
    drop(second);
    shut_down(&endpoint).await;
    task.await.expect("the daemon task").expect("a clean stop");
}

async fn release_is_idempotent_for_its_owner_and_rejects_unknown_tokens() {
    let base = scratch("lease-idempotent");
    let fake = FakeLeases::new();
    let (endpoint, task, _log) =
        start_daemon_channels(&base, Arc::new(hand_daemon::SystemDiscovery), fake.clone()).await;
    let mut client = Client::connect(&endpoint).await;

    let token = token_of(&lend(&mut client, 1, &["serial:2"], "tool").await);
    let first = release(&mut client, 2, &token).await;
    assert!(first.error.is_none(), "{first:?}");
    let replay = release(&mut client, 3, &token).await;
    assert_eq!(
        replay.result, first.result,
        "the owning connection replays its recorded result"
    );
    assert!(fake.active().is_empty());

    // A newer lease of the same channel is not affected by the stale replay.
    let newer = token_of(&lend(&mut client, 4, &["serial:2"], "tool").await);
    assert_ne!(newer, token);
    let stale = release(&mut client, 5, &token).await;
    assert_eq!(stale.result, first.result, "the replay is unchanged");
    assert_eq!(
        fake.active().len(),
        1,
        "releasing a stale token ends no newer lease"
    );
    assert!(release(&mut client, 6, &newer).await.error.is_none());

    // Empty and unknown tokens are `invalid-request` domain failures: the token
    // is well-formed JSON, so this is not a protocol error.
    let empty = release(&mut client, 7, "").await;
    let detail = assert_domain_failure(&empty, "invalid-request", "invalid request");
    assert!(
        detail.contains("token"),
        "the empty token is explained: {detail}"
    );
    let unknown = release(&mut client, 8, "lease-00000000000000ff").await;
    let detail = assert_domain_failure(&unknown, "invalid-request", "invalid request");
    assert!(detail.contains("token"), "{detail}");
    assert!(fake.active().is_empty(), "no token was created or removed");

    drop(client);
    shut_down(&endpoint).await;
    task.await.expect("the daemon task").expect("a clean stop");
}

async fn lease_notifications_are_answered_with_a_null_id_and_no_dispatch() {
    let base = scratch("lease-notification");
    let fake = FakeLeases::new();
    let (endpoint, task, _log) =
        start_daemon_channels(&base, Arc::new(hand_daemon::SystemDiscovery), fake.clone()).await;
    let mut client = Client::connect(&endpoint).await;

    client
        .send_raw(
            &json!({
                "jsonrpc": JSONRPC_VERSION,
                "method": METHOD_CHANNEL_LEND,
                "params": {"channels": ["serial:0"], "holder": "tool"}
            })
            .to_string(),
        )
        .await;
    let response = client.read().await;
    assert_eq!(response.id, None, "an id-less lease request answers null");
    let failure = failure_of(&response);
    assert_eq!(
        failure.code, -32600,
        "an id-less lease request is a protocol error"
    );
    assert_eq!(failure.kind, "invalid-request");
    assert_eq!(failure.detail, "channel.lend requires an id");
    assert_eq!(failure.summary, "invalid request");

    client
        .send_raw(
            &json!({
                "jsonrpc": JSONRPC_VERSION,
                "method": METHOD_CHANNEL_RELEASE,
                "params": {"lease": "lease-0000000000000001"}
            })
            .to_string(),
        )
        .await;
    let response = client.read().await;
    assert_eq!(response.id, None);
    assert_eq!(
        failure_of(&response).detail,
        "channel.release requires an id"
    );

    // Neither notification reached the boundary, and the connection is still
    // usable with the same owner.
    assert!(fake.calls().is_empty(), "a notification has no side effect");
    let token = token_of(&lend(&mut client, 1, &["serial:0"], "tool").await);
    assert!(release(&mut client, 2, &token).await.error.is_none());
    assert_eq!(fake.calls().len(), 2);

    drop(client);
    shut_down(&endpoint).await;
    task.await.expect("the daemon task").expect("a clean stop");
}

async fn an_omitted_channels_member_is_automatic_download_mode() {
    let base = scratch("lease-automatic");
    let fake = FakeLeases::new();
    let (endpoint, task, _log) =
        start_daemon_channels(&base, Arc::new(hand_daemon::SystemDiscovery), fake.clone()).await;
    let mut client = Client::connect(&endpoint).await;

    // The fake's target declares `burn`, so automatic mode borrows exactly the one
    // canonical channel that alias names and reports the document it resolved.
    let response = automatic_lend(&mut client, 1, "downloader").await;
    assert!(response.error.is_none(), "{response:?}");
    let token = token_of(&response);
    let result = response.result.expect("a lend result");
    assert_eq!(
        result["channels"],
        json!([{"channel": "serial:1", "port": port_for(SERIAL1)}]),
        "automatic mode borrows the selected target's one channel"
    );
    assert_eq!(
        result["document"]["target"],
        json!("app"),
        "the result names the selected target"
    );
    assert_eq!(
        result["document"]["channels"],
        json!([{"channel": "serial:1", "alias": "burn", "baud_rate": 921600}]),
        "the result carries the document's declared entries"
    );
    let Call::Lend {
        channels, target, ..
    } = fake.calls()[0].clone()
    else {
        panic!("expected a lend call");
    };
    assert_eq!(
        channels, None,
        "the omitted member reaches the boundary as absence, not an empty group"
    );
    assert_eq!(target.as_deref(), Some("app"));

    assert!(release(&mut client, 2, &token).await.error.is_none());
    drop(client);
    shut_down(&endpoint).await;
    task.await.expect("the daemon task").expect("a clean stop");
}

async fn a_no_uart_download_owns_the_board_and_lends_no_channel() {
    let base = scratch("lease-board-only");
    let fake = FakeLeases::new();
    fake.set_target_channel(None);
    let (endpoint, task, _log) =
        start_daemon_channels(&base, Arc::new(hand_daemon::SystemDiscovery), fake.clone()).await;
    let mut client = Client::connect(&endpoint).await;
    let mut other = Client::connect(&endpoint).await;

    let response = automatic_lend(&mut client, 1, "downloader").await;
    assert!(response.error.is_none(), "{response:?}");
    let token = token_of(&response);
    let result = response.result.expect("a lend result");
    assert_eq!(
        result["channels"],
        json!([]),
        "a no-UART download lends no port and fabricates none"
    );
    assert_eq!(result["document"]["channels"], json!([]));

    // The board itself is owned: another download - another connection - is
    // refused before it could close anything, even though no channel is lent.
    let competing = automatic_lend(&mut other, 2, "other-download").await;
    let failure = failure_of(&competing);
    assert_eq!(failure.kind, "channel-lent");
    assert!(
        failure.detail.contains(HW_ID),
        "the refusal names the board: {}",
        failure.detail
    );
    assert_eq!(fake.active().len(), 1, "no second token was issued");

    // A wrong owner cannot release it, the owner can, and a repeated release
    // replays the same empty channel list.
    let foreign = release(&mut other, 3, &token).await;
    assert_eq!(failure_of(&foreign).kind, "channel-lent");
    assert_eq!(
        release(&mut client, 4, &token)
            .await
            .result
            .expect("a release result"),
        json!({"lease": token, "channels": []})
    );
    assert_eq!(
        release(&mut client, 5, &token)
            .await
            .result
            .expect("the replay"),
        json!({"lease": token, "channels": []}),
        "a board-only release is idempotent"
    );

    // The board is free again, so a later download of it is allowed.
    let later = automatic_lend(&mut other, 6, "other-download").await;
    assert!(later.error.is_none(), "{later:?}");

    drop(other);
    drop(client);
    shut_down(&endpoint).await;
    task.await.expect("the daemon task").expect("a clean stop");
}

async fn a_disconnected_board_only_download_is_released_by_cleanup() {
    let base = scratch("lease-board-only-cleanup");
    let fake = FakeLeases::new();
    fake.set_target_channel(None);
    let (endpoint, task, _log) =
        start_daemon_channels(&base, Arc::new(hand_daemon::SystemDiscovery), fake.clone()).await;
    let mut client = Client::connect(&endpoint).await;

    let response = automatic_lend(&mut client, 1, "downloader").await;
    assert!(response.error.is_none(), "{response:?}");
    drop(client);

    // The connection's cleanup releases the board lease without a timer and
    // without reopening anything: the release reports no channel at all.
    let release = fake.next_release().await;
    assert_eq!(release.channels, Vec::new());
    assert_eq!(release.how, How::Normal);
    assert!(fake.active().is_empty(), "the board reservation is gone");

    shut_down(&endpoint).await;
    task.await.expect("the daemon task").expect("a clean stop");
}

async fn malformed_lease_parameters_are_rejected_before_dispatch() {
    let base = scratch("lease-malformed");
    let fake = FakeLeases::new();
    let (endpoint, task, _log) =
        start_daemon_channels(&base, Arc::new(hand_daemon::SystemDiscovery), fake.clone()).await;
    let mut client = Client::connect(&endpoint).await;

    let missing = Request::new(RequestId::Number(1), METHOD_CHANNEL_LEND);
    client
        .send_raw(&serde_json::to_string(&missing).expect("a request serializes"))
        .await;
    let response = client.read().await;
    let failure = failure_of(&response);
    assert_eq!(
        failure.code, -32600,
        "a missing parameter list is a protocol error"
    );
    assert_eq!(failure.summary, "invalid request");
    assert_eq!(failure.detail, "channel.lend requires parameters");

    let cases = [
        (METHOD_CHANNEL_LEND, Value::Null),
        (
            METHOD_CHANNEL_LEND,
            json!({"channels": "serial:0", "holder": "tool", "cwd": CWD}),
        ),
        (
            METHOD_CHANNEL_LEND,
            json!({"channels": ["serial:0"], "holder": 5, "cwd": CWD}),
        ),
        (METHOD_CHANNEL_LEND, json!([{"channels": ["serial:0"]}])),
        // An explicit empty group and an explicit `null` are the two shapes that
        // must never be read as the omitted member, so both are refused here and
        // reach no channel state.
        (
            METHOD_CHANNEL_LEND,
            json!({"channels": [], "holder": "tool", "cwd": CWD}),
        ),
        (
            METHOD_CHANNEL_LEND,
            json!({"channels": null, "holder": "tool", "cwd": CWD}),
        ),
        (
            METHOD_CHANNEL_LEND,
            json!({"channels": ["serial:0"], "holder": "tool"}),
        ),
        (METHOD_CHANNEL_RELEASE, json!({"lease": 5})),
        (
            METHOD_CHANNEL_RELEASE,
            json!({"lease": ["lease-0000000000000001"]}),
        ),
        (METHOD_CHANNEL_RELEASE, Value::Null),
    ];
    for (index, (method, params)) in cases.iter().enumerate() {
        let response = call(&mut client, method, 10 + index as i64, params.clone()).await;
        let failure = failure_of(&response);
        assert_eq!(
            failure.code, -32600,
            "{method} {params} must be a request error"
        );
        assert_eq!(failure.kind, "invalid-request");
        assert_eq!(
            failure.summary, "invalid request",
            "{method} {params} gets the protocol summary"
        );
        assert!(
            failure.detail.contains("invalid") || failure.detail.contains("requires"),
            "{method} {params} reports its shape: {}",
            failure.detail
        );
    }
    assert!(
        fake.calls().is_empty(),
        "a malformed lease request reaches no channel state"
    );

    // The connection survives every rejection.
    let token = token_of(&lend(&mut client, 30, &["serial:0"], "tool").await);
    assert!(release(&mut client, 31, &token).await.error.is_none());

    drop(client);
    shut_down(&endpoint).await;
    task.await.expect("the daemon task").expect("a clean stop");
}

async fn empty_duplicate_and_unknown_groups_have_no_side_effects() {
    let base = scratch("lease-invalid-group");
    let fake = FakeLeases::new();
    let (endpoint, task, _log) =
        start_daemon_channels(&base, Arc::new(hand_daemon::SystemDiscovery), fake.clone()).await;
    let mut client = Client::connect(&endpoint).await;

    // An explicit empty group is not automatic mode: it is refused when the
    // parameters are decoded, so it reaches no channel state at all.
    let empty = lend(&mut client, 1, &[], "tool").await;
    let failure = failure_of(&empty);
    assert_eq!(
        failure.code, -32600,
        "an explicit empty group is a request error"
    );
    assert_eq!(failure.kind, "invalid-request");
    assert!(
        failure.detail.contains("channels"),
        "the refusal names the member: {}",
        failure.detail
    );
    assert!(
        fake.calls().is_empty(),
        "no empty group reached the boundary"
    );
    let no_holder = lend(&mut client, 2, &["serial:0"], "").await;
    let detail = assert_domain_failure(&no_holder, "invalid-request", "invalid request");
    assert!(detail.contains("holder"), "{detail}");
    // A canonical name and its alias resolve to one channel, so naming both is
    // a duplicate rather than a two-channel group.
    let duplicate = lend(&mut client, 3, &["serial:1", "burn"], "tool").await;
    let detail = assert_domain_failure(&duplicate, "invalid-request", "invalid request");
    assert!(detail.contains("more than once"), "{detail}");
    let unknown = lend(&mut client, 4, &["serial:9"], "tool").await;
    let detail = assert_domain_failure(&unknown, "channel-not-found", "channel not found");
    assert!(detail.contains("serial:9"), "the detail names it: {detail}");
    assert!(fake.active().is_empty());

    // One unknown member rejects the whole group, and the known member stays
    // free afterwards.
    let mixed = lend(&mut client, 5, &["serial:0", "serial:9"], "tool").await;
    assert_eq!(failure_of(&mixed).kind, "channel-not-found");
    let token = token_of(&lend(&mut client, 6, &["serial:0"], "tool").await);
    assert!(release(&mut client, 7, &token).await.error.is_none());

    drop(client);
    shut_down(&endpoint).await;
    task.await.expect("the daemon task").expect("a clean stop");
}

async fn global_failures_answer_the_lease_request_and_leave_no_lease() {
    let base = scratch("lease-global-failure");
    let fake = FakeLeases::new();
    let (endpoint, task, _log) =
        start_daemon_channels(&base, Arc::new(hand_daemon::SystemDiscovery), fake.clone()).await;
    let mut client = Client::connect(&endpoint).await;

    fake.fail_lend_with(
        ErrorKind::DeviceDiscoveryFailed,
        "the USB bus is unreadable",
    );
    let failed = lend(&mut client, 1, &["serial:0"], "tool").await;
    let detail = assert_domain_failure(
        &failed,
        "device-discovery-failed",
        "device discovery failed",
    );
    assert!(detail.contains("USB"), "the detail is preserved: {detail}");
    assert!(fake.active().is_empty(), "a failed lend commits nothing");

    fake.fail_lend_with(ErrorKind::ChannelAttributionAmbiguous, "two boards");
    let ambiguous = lend(&mut client, 2, &["serial:0"], "tool").await;
    assert_domain_failure(
        &ambiguous,
        "channel-attribution-ambiguous",
        "channel attribution is ambiguous",
    );

    fake.clear_failures();
    let token = token_of(&lend(&mut client, 3, &["serial:0"], "tool").await);

    // A failure during release never reports success, and the lease survives it.
    fake.fail_release_with(ErrorKind::ConfigInvalid, "the DUT file is invalid");
    let refused = release(&mut client, 4, &token).await;
    assert_domain_failure(&refused, "config-invalid", "invalid identity configuration");
    assert_eq!(fake.active().len(), 1, "the lease is still held");
    fake.clear_failures();
    assert!(release(&mut client, 5, &token).await.error.is_none());

    // An internal failure keeps its own summary.
    fake.fail_lend_with(ErrorKind::Internal, "the registry is unavailable");
    let internal = lend(&mut client, 6, &["serial:0"], "tool").await;
    assert_domain_failure(&internal, "internal", "internal daemon error");

    drop(client);
    shut_down(&endpoint).await;
    task.await.expect("the daemon task").expect("a clean stop");
}

async fn a_lease_connection_keeps_serving_ordinary_requests() {
    let base = scratch("lease-ordinary");
    let fake = FakeLeases::new();
    let (endpoint, task, _log) =
        start_daemon_channels(&base, Arc::new(hand_daemon::SystemDiscovery), fake.clone()).await;
    let mut client = Client::connect(&endpoint).await;

    let token = token_of(&lend(&mut client, 1, &["serial:0"], "tool").await);

    // The connection is not dedicated: list still answers on it.
    let list = client.call(hand_contracts::METHOD_CHANNEL_LIST, 2).await;
    assert!(list.error.is_none(), "{list:?}");
    assert_eq!(list.result.expect("a list result"), json!({"channels": []}));

    // The lent channel refuses writes while the others keep working.
    let lent = call(
        &mut client,
        hand_contracts::METHOD_CHANNEL_SEND,
        3,
        json!({"channel": "serial:0", "data": "AQ==", "append_line_ending": false}),
    )
    .await;
    assert_eq!(failure_of(&lent).kind, "channel-lent");
    let other = call(
        &mut client,
        hand_contracts::METHOD_CHANNEL_SEND,
        4,
        json!({"channel": "serial:1", "data": "AQ==", "append_line_ending": false}),
    )
    .await;
    assert!(other.error.is_none(), "{other:?}");

    // An intervening ordinary request does not change the owner.
    assert!(release(&mut client, 5, &token).await.error.is_none());
    let lease_calls: Vec<Owner> = fake.calls().iter().map(Call::owner).collect();
    assert_eq!(lease_calls.len(), 2);
    assert_eq!(
        lease_calls[0], lease_calls[1],
        "ordinary requests do not mint a new owner"
    );

    drop(client);
    shut_down(&endpoint).await;
    task.await.expect("the daemon task").expect("a clean stop");
}

/// Speak one `channel.lend` over its own connection, then drop it the way an
/// exiting process does, with no shutdown handshake and no protocol ending.
async fn lend_then_exit(endpoint: &Endpoint, id: i64, channel: &str, holder: &str) {
    let mut client = Client::connect(endpoint).await;
    let response = lend(&mut client, id, &[channel], holder).await;
    let _token = token_of(&response);
    // The connection closes here, exactly as it would when its process exits.
}

/// The owner of the last lease call the fake received.
fn last_owner(fake: &FakeLeases) -> Owner {
    fake.calls()
        .last()
        .map(Call::owner)
        .expect("at least one lease call")
}

async fn a_disconnected_owner_releases_its_lease() {
    let base = scratch("lease-eof");
    let fake = FakeLeases::new();
    let (endpoint, task, _log) =
        start_daemon_channels(&base, Arc::new(hand_daemon::SystemDiscovery), fake.clone()).await;
    let mut first = Client::connect(&endpoint).await;
    let token = token_of(&lend(&mut first, 1, &["serial:0", "serial:1"], "tool").await);
    let owner = last_owner(&fake);
    let mut second = Client::connect(&endpoint).await;
    let blocked = lend(&mut second, 2, &["serial:0"], "other-tool").await;
    assert_eq!(
        failure_of(&blocked).kind,
        "channel-lent",
        "the group is held while the owner is connected"
    );

    // A normal end: the connection task awaits the release, then disarms.
    drop(first);
    let cleaned = fake.next_release().await;
    assert_eq!(cleaned.owner, owner, "the right connection was cleaned up");
    assert_eq!(cleaned.how, How::Normal, "the epilogue ran");
    assert_eq!(
        cleaned.channels,
        [SERIAL0, SERIAL1],
        "every channel of the group came back"
    );
    assert!(cleaned.reopened, "a live daemon recovers the released port");
    assert_eq!(fake.armed_drops(), 0, "a normal end disarms its guard");

    // The same recovery path makes the group lendable again, and the old token is
    // no longer an active lease for anybody.
    let again = lend(&mut second, 3, &["serial:0", "serial:1"], "other-tool").await;
    let renewed = token_of(&again);
    assert_ne!(renewed, token, "a freed group gets a new token");
    let stale = release(&mut second, 4, &token).await;
    assert_eq!(
        failure_of(&stale).kind,
        "invalid-request",
        "the gone owner's token is unknown here"
    );

    drop(second);
    shut_down(&endpoint).await;
    task.await.expect("the daemon task").expect("a clean stop");
}

async fn a_dropped_socket_releases_the_lease_like_an_exit() {
    let base = scratch("lease-exit");
    let fake = FakeLeases::new();
    let (endpoint, task, _log) =
        start_daemon_channels(&base, Arc::new(hand_daemon::SystemDiscovery), fake.clone()).await;

    // A process that lends and then exits: the connection closes with no protocol
    // ending.
    lend_then_exit(&endpoint, 1, "serial:2", "exiting-tool").await;
    let owner = last_owner(&fake);

    let cleaned = fake.next_release().await;
    assert_eq!(cleaned.owner, owner);
    assert_eq!(
        cleaned.how,
        How::Normal,
        "the daemon saw EOF and cleaned up"
    );
    assert_eq!(cleaned.channels, [SERIAL2]);

    // The channel is free again, so the exit cannot have leaked the lease.
    let mut client = Client::connect(&endpoint).await;
    let again = lend(&mut client, 2, &["serial:2"], "next-tool").await;
    assert!(again.error.is_none(), "{again:?}");

    drop(client);
    shut_down(&endpoint).await;
    task.await.expect("the daemon task").expect("a clean stop");
}

async fn an_idle_owner_keeps_its_lease() {
    let base = scratch("lease-idle");
    let fake = FakeLeases::new();
    let (endpoint, task, _log) =
        start_daemon_channels(&base, Arc::new(hand_daemon::SystemDiscovery), fake.clone()).await;
    let mut owner_client = Client::connect(&endpoint).await;
    let token = token_of(&lend(&mut owner_client, 1, &["serial:0"], "slow-tool").await);
    let owner = last_owner(&fake);

    // No lease timer exists: quiet time changes nothing.
    tokio::time::sleep(Duration::from_millis(400)).await;
    let active = fake.active();
    assert_eq!(active.len(), 1, "the lease is still held: {active:?}");
    assert_eq!(active[0].0, token);
    assert_eq!(active[0].1, owner);
    assert!(fake.releases().is_empty(), "nothing was released");

    // It is still the owner's to release.
    assert!(release(&mut owner_client, 2, &token).await.error.is_none());
    drop(owner_client);

    let cleaned = fake.next_release().await;
    assert_eq!(
        cleaned.owner, owner,
        "the disconnect after an explicit release"
    );
    assert!(
        cleaned.channels.is_empty(),
        "the lease was already released, so this cleanup frees nothing"
    );

    shut_down(&endpoint).await;
    task.await.expect("the daemon task").expect("a clean stop");
}

async fn closing_one_connection_leaves_another_owners_lease_alone() {
    let base = scratch("lease-unrelated");
    let fake = FakeLeases::new();
    let (endpoint, task, _log) =
        start_daemon_channels(&base, Arc::new(hand_daemon::SystemDiscovery), fake.clone()).await;
    let mut leaving = Client::connect(&endpoint).await;
    let mut staying = Client::connect(&endpoint).await;
    token_of(&lend(&mut leaving, 1, &["serial:0"], "leaving-tool").await);
    let leaving_owner = last_owner(&fake);
    let staying_token = token_of(&lend(&mut staying, 2, &["serial:1"], "staying-tool").await);
    let staying_owner = last_owner(&fake);
    assert_ne!(leaving_owner, staying_owner);

    drop(leaving);
    let cleaned = fake.next_release().await;
    assert_eq!(cleaned.owner, leaving_owner);
    assert_eq!(cleaned.channels, [SERIAL0]);

    // The other owner still holds its lease and its connection keeps serving.
    let active = fake.active();
    assert_eq!(active.len(), 1, "{active:?}");
    assert_eq!(active[0].0, staying_token);
    assert_eq!(active[0].1, staying_owner);
    let held = call(
        &mut staying,
        hand_contracts::METHOD_CHANNEL_SEND,
        3,
        json!({"channel": "serial:1", "data": "AQ==", "append_line_ending": false}),
    )
    .await;
    assert_eq!(
        failure_of(&held).kind,
        "channel-lent",
        "the surviving lease still owns its channel"
    );
    let freed = call(
        &mut staying,
        hand_contracts::METHOD_CHANNEL_SEND,
        4,
        json!({"channel": "serial:0", "data": "AQ==", "append_line_ending": false}),
    )
    .await;
    assert!(freed.error.is_none(), "the gone owner's channel is free");

    // The surviving owner releases its own token, and a replay still answers.
    let released = release(&mut staying, 5, &staying_token).await;
    assert!(released.error.is_none(), "{released:?}");
    let replay = release(&mut staying, 6, &staying_token).await;
    assert!(replay.error.is_none(), "{replay:?}");
    assert_eq!(replay.result, released.result);

    drop(staying);
    let cleaned = fake.next_release().await;
    assert_eq!(cleaned.owner, staying_owner);
    assert!(cleaned.channels.is_empty(), "nothing was left to free");

    shut_down(&endpoint).await;
    task.await.expect("the daemon task").expect("a clean stop");
    assert_eq!(
        fake.armed_drops(),
        0,
        "every connection, including the freed one, ended normally"
    );
}

async fn shutdown_releases_an_idle_lease_without_reopening() {
    let base = scratch("lease-shutdown");
    let fake = FakeLeases::new();
    let (endpoint, task, _log) =
        start_daemon_channels(&base, Arc::new(hand_daemon::SystemDiscovery), fake.clone()).await;

    // An owner that lends and then stays silent: nothing on this connection will
    // ever run its epilogue except a shutdown drain.
    let mut idle = Client::connect(&endpoint).await;
    let _token = token_of(&lend(&mut idle, 1, &["serial:0", "serial:1"], "idle-tool").await);
    let idle_owner = last_owner(&fake);

    // A second connection asks for the stop, then leaves so the idle owner is the
    // only task the drain has to wait for.
    let mut stopper = Client::connect(&endpoint).await;
    let response = stopper.call(hand_contracts::METHOD_DAEMON_STOP, 99).await;
    assert!(response.error.is_none(), "{response:?}");
    drop(stopper);

    // The idle connection outlives the shutdown grace, so its task is aborted and
    // only the guard's queue can release the lease. Nothing may hang: the drain
    // must finish, and it must do so without opening the port again.
    let finished = tokio::time::timeout(Duration::from_secs(10), task)
        .await
        .expect("shutdown finishes within ten seconds")
        .expect("the connection tasks join");
    finished.expect("the serve loop returns cleanly");

    let releases = fake.releases();
    let idle_release = releases
        .iter()
        .find(|release| release.owner == idle_owner)
        .expect("the idle owner was released");
    assert_eq!(
        idle_release.how,
        How::Queued,
        "an aborted task cannot run its epilogue; its guard queued the owner"
    );
    assert_eq!(idle_release.channels, [SERIAL0, SERIAL1]);
    assert!(
        !idle_release.reopened,
        "shutdown cleanup never opens a port the daemon is closing"
    );
    assert_eq!(fake.recovery_opens(), 0, "no recovery was attempted");
    assert_eq!(
        fake.armed_drops(),
        1,
        "only the aborted connection dropped armed"
    );
    assert!(fake.active().is_empty(), "the lease is gone, not leaked");
    assert!(
        releases
            .iter()
            .filter(|release| release.owner != idle_owner)
            .all(|release| release.channels.is_empty()),
        "the connections without a lease freed nothing: {releases:?}"
    );

    // The idle client's socket is still open in this process; the daemon closed
    // its side, which proves the release above did not wait for this end.
    assert!(
        idle.closes_within(Duration::from_secs(5)).await,
        "the daemon closed the aborted connection"
    );
}

async fn a_connection_that_never_leased_queues_nothing() {
    let base = scratch("lease-clean");
    let fake = FakeLeases::new();
    let (endpoint, task, _log) =
        start_daemon_channels(&base, Arc::new(hand_daemon::SystemDiscovery), fake.clone()).await;
    let mut client = Client::connect(&endpoint).await;
    let list = client.call(hand_contracts::METHOD_CHANNEL_LIST, 1).await;
    assert!(list.error.is_none(), "{list:?}");

    drop(client);
    // Cleanup still runs, but it is quiet: it releases nothing and recovers nothing.
    let cleaned = fake.next_release().await;
    assert!(cleaned.channels.is_empty());
    assert_eq!(cleaned.how, How::Normal);
    assert!(!cleaned.reopened, "an empty cleanup attempts no recovery");
    assert_eq!(fake.recovery_opens(), 0);
    assert_eq!(fake.armed_drops(), 0);

    shut_down(&endpoint).await;
    task.await.expect("the daemon task").expect("a clean stop");
}

// ---- merged tables ----
//
// Each case keeps its original body, its own daemon and its own checked shutdown.

/// A lend answers the exact result and its release repeats it.
#[tokio::test]
async fn lend_and_release_answer_the_exact_result() {
    case_local(
        "the exact result and a repeated release",
        lend_answers_the_exact_result_and_release_repeats_it(),
    )
    .await;
}

/// Ownership: a foreign release is refused, a same-owner retry is a conflict, and a
/// conflicting group lends nothing.
#[tokio::test]
async fn ownership_and_conflicts_refuse_the_whole_group() {
    case_local(
        "a foreign release",
        every_connection_has_its_own_owner_and_a_foreign_release_is_refused(),
    )
    .await;
    case_local(
        "an identical retry by the same owner",
        an_identical_retry_by_the_same_owner_is_a_conflict(),
    )
    .await;
    case_local("a conflicting group", a_conflicting_group_lends_nothing()).await;
}

/// Release is idempotent for its owner and rejects unknown tokens, while a lease
/// notification is answered with a null id and no dispatch.
#[tokio::test]
async fn release_and_notifications_answer_without_dispatch() {
    case_local(
        "an idempotent release",
        release_is_idempotent_for_its_owner_and_rejects_unknown_tokens(),
    )
    .await;
    case_local(
        "a lease notification",
        lease_notifications_are_answered_with_a_null_id_and_no_dispatch(),
    )
    .await;
}

/// An omitted `channels` member is automatic download mode, and the target's
/// optional channel is the only port borrowed.
#[tokio::test]
async fn automatic_download_mode_borrows_the_target_channel() {
    case_local(
        "the target's declared channel",
        an_omitted_channels_member_is_automatic_download_mode(),
    )
    .await;
}

/// A no-UART target owns its board but lends no port: competing downloads fail,
/// release is idempotent and owner-checked, and cleanup releases the board.
#[tokio::test]
async fn a_board_only_download_owns_the_board() {
    case_local(
        "a board-only lease and its conflicts",
        a_no_uart_download_owns_the_board_and_lends_no_channel(),
    )
    .await;
    case_local(
        "board-only cleanup",
        a_disconnected_board_only_download_is_released_by_cleanup(),
    )
    .await;
}

/// Malformed parameters, empty/duplicate/unknown groups and global failures all stop
/// before a lease exists.
#[tokio::test]
async fn unusable_lease_requests_leave_no_lease() {
    case_local(
        "malformed parameters",
        malformed_lease_parameters_are_rejected_before_dispatch(),
    )
    .await;
    case_local(
        "empty, duplicate and unknown groups",
        empty_duplicate_and_unknown_groups_have_no_side_effects(),
    )
    .await;
    case_local(
        "global failures",
        global_failures_answer_the_lease_request_and_leave_no_lease(),
    )
    .await;
}

/// A lease connection keeps serving ordinary requests.
#[tokio::test]
async fn ordinary_requests_are_served_beside_a_lease() {
    case_local(
        "ordinary requests beside a lease",
        a_lease_connection_keeps_serving_ordinary_requests(),
    )
    .await;
}

/// An owner that exits or drops its socket releases its lease.
#[tokio::test]
async fn a_vanished_owner_releases_its_lease() {
    case_local(
        "a disconnected owner",
        a_disconnected_owner_releases_its_lease(),
    )
    .await;
    case_local(
        "a dropped socket",
        a_dropped_socket_releases_the_lease_like_an_exit(),
    )
    .await;
}

/// An idle owner keeps its lease, and closing another connection leaves it alone.
#[tokio::test]
async fn an_idle_owner_and_a_neighbour_keep_their_leases() {
    case_local("an idle owner", an_idle_owner_keeps_its_lease()).await;
    case_local(
        "another connection closing",
        closing_one_connection_leaves_another_owners_lease_alone(),
    )
    .await;
}

/// Shutdown releases an idle lease without reopening, and a connection that never
/// leased queues nothing.
#[tokio::test]
async fn shutdown_and_an_unleased_connection() {
    case_local(
        "shutdown",
        shutdown_releases_an_idle_lease_without_reopening(),
    )
    .await;
    case_local(
        "a connection that never leased",
        a_connection_that_never_leased_queues_nothing(),
    )
    .await;
}
