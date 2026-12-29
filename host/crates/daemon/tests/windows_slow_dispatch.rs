//! A Windows pipe connection is answered even when its requests take real time.
//!
//! The read a request loop arms while it awaits a dispatch is the fragile part: a
//! cancelled overlapped read on a named pipe used to leave the loop seeing
//! end-of-file, so a command slower than an instant lost its answer (design D14).
//! Measured before the fix on this host: 20/20 `device list` and 17/20
//! `channel ls` request loops, and 4 of 30 single-request connections, lost their
//! answer; the same request repeated on one long-lived connection never did, which
//! is why both shapes are covered here.
//!
//! Both tests drive the **real** serve loop over a real Windows pipe with a
//! deliberately slow dispatch: an instant dispatch such as `daemon.status` cannot
//! see the defect, which is how it shipped.

#![cfg(windows)]

use std::collections::VecDeque;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use hand_contracts::{
    CanonicalChannel, ChannelData, ChannelDataParams, ChannelList, ChannelReadResult,
    ChannelSendResult, ChannelTail, DeviceList, INVALID_REQUEST, JSONRPC_VERSION,
    METHOD_CHANNEL_ATTACH, METHOD_CHANNEL_LIST, METHOD_DAEMON_STOP, NOTIFICATION_CHANNEL_INPUT,
    NOTIFICATION_CHANNEL_INPUT_END,
};

use hand_daemon::{
    claim_with, serve_with, AttachmentDelivery, AttachmentFuture, AttachmentInput,
    AttachmentStream, ChannelFuture, ChannelService, Claimed, DeliveryItem, Diagnostics, Discovery,
    DiscoveryError, Endpoint,
};
use serde_json::{json, Value};
use tokio::io::{AsyncBufReadExt, AsyncWriteExt, BufReader};
use tokio::net::windows::named_pipe::{ClientOptions, NamedPipeClient};

mod common;
use common::{case, SERIAL0};

/// How long the fake dispatch takes. Long enough that the loop arms a read and sees
/// it cancelled, which is the moment the defect used to close the connection.
const SLOW: Duration = Duration::from_millis(20);

/// How many requests must be answered: one loop and one per-connection repeat, each
/// well past the fifty the change asks for.
const REQUESTS: u32 = 60;

/// How long one request may take before the test calls it a hang.
const DEADLINE: Duration = Duration::from_secs(5);

/// `ERROR_PIPE_BUSY`: every instance is serving another connection.
const ERROR_PIPE_BUSY: i32 = 231;

/// How many `channel.input` lines the starving case writes before it gives up on the
/// daemon closing. A daemon that closes ends the loop with the write that fails under it,
/// so the cap only bounds one that never closes at all.
const WRITES: usize = 10_000;

/// A scratch directory that removes itself.
struct Scratch {
    path: PathBuf,
}

impl Scratch {
    fn new(test: &str) -> Self {
        let path =
            std::env::temp_dir().join(format!("hand-slow-dispatch-{}-{test}", std::process::id()));
        let _ = std::fs::remove_dir_all(&path);
        std::fs::create_dir_all(&path).expect("a scratch directory");
        Self { path }
    }

    fn path(&self) -> &Path {
        &self.path
    }
}

impl Drop for Scratch {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.path);
    }
}

/// No configured DUTs and no board: this test is about the transport, not discovery.
struct NoDevices;

impl Discovery for NoDevices {
    fn snapshot(&self, _boards: &[hand_daemon::Board]) -> Result<DeviceList, DiscoveryError> {
        Ok(DeviceList {
            devices: Vec::new(),
        })
    }
}

/// A channel service whose `channel.list` takes [`SLOW`], so every request has a
/// dispatch that outlives the read the loop arms beside it.
struct SlowChannels;

impl ChannelService for SlowChannels {
    fn list<'a>(&'a self, _dut: Option<&'a str>) -> ChannelFuture<'a, ChannelList> {
        Box::pin(async {
            tokio::time::sleep(SLOW).await;
            Ok(ChannelList {
                channels: Vec::new(),
            })
        })
    }

    fn read<'a>(
        &'a self,
        _dut: Option<&'a str>,
        _channel: &'a str,
        _tail: ChannelTail,
    ) -> ChannelFuture<'a, ChannelReadResult> {
        unimplemented!("this test sends no channel.read")
    }

    fn send<'a>(
        &'a self,
        _dut: Option<&'a str>,
        _channel: &'a str,
        _data: Vec<u8>,
        _append_line_ending: bool,
    ) -> ChannelFuture<'a, ChannelSendResult> {
        unimplemented!("this test sends no channel.send")
    }

    fn input<'a>(
        &'a self,
        _hw_id: &'a str,
        _channel: hand_contracts::CanonicalChannel,
        _data: Vec<u8>,
        _delivery: &'a AttachmentDelivery,
    ) -> ChannelFuture<'a, AttachmentInput> {
        unimplemented!("this test attaches to nothing")
    }

    fn attach<'a>(
        &'a self,
        _dut: Option<&'a str>,
        _channel: &'a str,
        _tail: ChannelTail,
    ) -> ChannelFuture<'a, Box<dyn AttachmentStream>> {
        unimplemented!("this test attaches to nothing")
    }
}

/// One connection to the endpoint, split for the line protocol.
struct Session {
    name: PathBuf,
    writer: tokio::io::WriteHalf<NamedPipeClient>,
    lines: BufReader<tokio::io::ReadHalf<NamedPipeClient>>,
}

impl Session {
    /// Open the endpoint, waiting out an instance that is momentarily unarmed.
    async fn open(name: &Path) -> Self {
        let deadline = Instant::now() + Duration::from_secs(10);
        let client = loop {
            match ClientOptions::new().open(name) {
                Ok(client) => break client,
                Err(error)
                    if error.raw_os_error() == Some(ERROR_PIPE_BUSY)
                        && Instant::now() < deadline =>
                {
                    tokio::time::sleep(Duration::from_millis(5)).await;
                }
                Err(error) => panic!("cannot open {}: {error}", name.display()),
            }
        };
        let (read_half, writer) = tokio::io::split(client);
        Self {
            name: name.to_path_buf(),
            writer,
            lines: BufReader::new(read_half),
        }
    }

    /// Send one request and read its answer, insisting on a result.
    async fn ask(&mut self, id: u32, method: &str) -> Value {
        let request =
            format!("{{\"jsonrpc\":\"{JSONRPC_VERSION}\",\"id\":{id},\"method\":\"{method}\"}}\n");
        self.writer
            .write_all(request.as_bytes())
            .await
            .unwrap_or_else(|error| panic!("request {id} could not be written: {error}"));
        self.writer
            .flush()
            .await
            .unwrap_or_else(|error| panic!("request {id} could not be flushed: {error}"));
        let mut answer = String::new();
        let read = tokio::time::timeout(DEADLINE, self.lines.read_line(&mut answer))
            .await
            .unwrap_or_else(|_| panic!("request {id} was never answered within {DEADLINE:?}"));
        let read = read.unwrap_or_else(|error| panic!("request {id} failed to read: {error}"));
        assert!(
            read > 0,
            "request {id} on {}: the daemon closed the connection instead of answering",
            self.name.display()
        );
        let answer: Value = serde_json::from_str(answer.trim()).unwrap_or_else(|error| {
            panic!("request {id} answered a line this test cannot read: {error}")
        });
        assert_eq!(
            answer["id"],
            serde_json::json!(id),
            "the answer belongs to its own request: {answer}"
        );
        assert!(
            answer.get("result").is_some(),
            "request {id} must be answered with a result, not a failure: {answer}"
        );
        answer
    }

    /// Send one already encoded line and flush it, for requests `ask` cannot build
    /// (notifications, or a call with parameters).
    async fn send(&mut self, line: &str) {
        self.writer
            .write_all(line.as_bytes())
            .await
            .unwrap_or_else(|error| panic!("a line could not be written: {error}"));
        self.writer
            .flush()
            .await
            .unwrap_or_else(|error| panic!("a line could not be flushed: {error}"));
    }

    /// Read one line, or `None` when the daemon closed the connection.
    async fn next_line(&mut self) -> Option<Value> {
        let mut line = String::new();
        let read = tokio::time::timeout(DEADLINE, self.lines.read_line(&mut line))
            .await
            .unwrap_or_else(|_| panic!("the daemon said nothing within {DEADLINE:?}"))
            .unwrap_or_else(|error| panic!("a line could not be read: {error}"));
        if read == 0 {
            return None;
        }
        Some(
            serde_json::from_str(line.trim())
                .unwrap_or_else(|error| panic!("a line this test cannot read: {error}: {line}")),
        )
    }
}

/// Start the serve loop on a scratch endpoint and keep its guard alive.
async fn start(
    test: &str,
) -> (
    Scratch,
    PathBuf,
    tokio::task::JoinHandle<std::io::Result<()>>,
) {
    start_with(test, SlowChannels).await
}

/// Start the serve loop with `channels` on a scratch endpoint and keep its guard
/// alive.
async fn start_with<C: ChannelService + 'static>(
    test: &str,
    channels: C,
) -> (
    Scratch,
    PathBuf,
    tokio::task::JoinHandle<std::io::Result<()>>,
) {
    let scratch = Scratch::new(test);
    let endpoint = Endpoint::in_dir(scratch.path()).expect("a pipe name from the scratch base");
    let lock = scratch.path().join("daemon.lock");
    let diagnostics = Diagnostics::file(&scratch.path().join("daemon.log")).expect("a log file");
    let guard = match claim_with(&endpoint, &lock).expect("a claim") {
        Claimed::Acquired(guard) => guard,
        Claimed::AlreadyRunning => panic!("a fresh endpoint must be claimable"),
    };
    let server = tokio::spawn(serve_with(
        guard,
        diagnostics,
        Arc::new(NoDevices),
        Arc::new(channels),
    ));
    let name = endpoint.socket_path().to_path_buf();
    (scratch, name, server)
}

/// Ask the daemon to stop and let the loop finish; a `daemon.stop` is answered
/// before shutdown begins, and the last client detaching lets the drain end.
async fn finish(name: &Path, server: tokio::task::JoinHandle<std::io::Result<()>>) {
    let mut session = Session::open(name).await;
    session.ask(REQUESTS + 1, METHOD_DAEMON_STOP).await;
    drop(session);
    let served = tokio::time::timeout(DEADLINE, server)
        .await
        .expect("the serve loop stops once the client detaches")
        .expect("the serve task joins");
    served.expect("a clean stop");
}

fn runtime() -> tokio::runtime::Runtime {
    tokio::runtime::Builder::new_current_thread()
        .enable_all()
        .build()
        .expect("a runtime")
}

/// Sixty sequential requests on one connection are all answered, each with its own
/// result, and the connection still serves `daemon.stop` afterwards.
fn a_pipe_connection_is_answered_while_every_dispatch_is_slow() {
    runtime().block_on(async {
        let (_scratch, name, server) = start("one-connection").await;
        let mut session = Session::open(&name).await;
        let started = Instant::now();
        for id in 1..=REQUESTS {
            session.ask(id, METHOD_CHANNEL_LIST).await;
        }
        let elapsed = started.elapsed();
        assert!(
            elapsed >= SLOW * REQUESTS,
            "every dispatch must really have taken {SLOW:?}, so the read was armed and \
             cancelled each time: {elapsed:?} for {REQUESTS} requests"
        );
        drop(session);
        finish(&name, server).await;
    });
}

/// The same request on sixty fresh connections is answered every time: the shape a
/// CLI command uses, and the one that lost answers before the fix.
fn every_slow_request_on_its_own_connection_is_answered() {
    runtime().block_on(async {
        let (_scratch, name, server) = start("each-connection").await;
        let started = Instant::now();
        for id in 1..=REQUESTS {
            let mut session = Session::open(&name).await;
            session.ask(id, METHOD_CHANNEL_LIST).await;
        }
        let elapsed = started.elapsed();
        assert!(
            elapsed >= SLOW * REQUESTS,
            "every dispatch must really have taken {SLOW:?}: {elapsed:?} for {REQUESTS} requests"
        );
        finish(&name, server).await;
    });
}

/// An attachment that already holds issued bytes and has no live delivery.
///
/// `try_recv` is the only way those bytes can reach the client, so a drain test proves
/// the drain delivered them rather than the live path.
struct IssuedAttachment {
    issued: Arc<Mutex<VecDeque<DeliveryItem>>>,
    dropped: Arc<AtomicUsize>,
}

impl AttachmentStream for IssuedAttachment {
    fn dut(&self) -> String {
        "front-lock".to_owned()
    }

    fn hw_id(&self) -> &str {
        "05B8FFD649769855"
    }

    fn channel(&self) -> CanonicalChannel {
        SERIAL0
    }

    fn replay(&self) -> &[u8] {
        &[]
    }

    fn delivery(&self) -> AttachmentDelivery {
        AttachmentDelivery::detached()
    }

    fn recv<'a>(&'a mut self) -> AttachmentFuture<'a, DeliveryItem> {
        // Nothing is live: this attachment only ever has what was issued.
        Box::pin(std::future::pending())
    }

    fn try_recv(&mut self) -> Result<Option<DeliveryItem>, DiscoveryError> {
        Ok(self.issued.lock().expect("the issued queue").pop_front())
    }
}

impl Drop for IssuedAttachment {
    fn drop(&mut self) {
        self.dropped.fetch_add(1, Ordering::SeqCst);
    }
}

/// A channel service whose attachment holds bytes already issued for it, with the port
/// log kept so a refused line can be told apart from a written one.
struct IssuedChannels {
    issued: Arc<Mutex<VecDeque<DeliveryItem>>>,
    dropped: Arc<AtomicUsize>,
    written: Arc<Mutex<Vec<Vec<u8>>>>,
}

impl ChannelService for IssuedChannels {
    fn list<'a>(&'a self, _dut: Option<&'a str>) -> ChannelFuture<'a, ChannelList> {
        Box::pin(async {
            Ok(ChannelList {
                channels: Vec::new(),
            })
        })
    }

    fn read<'a>(
        &'a self,
        _dut: Option<&'a str>,
        _channel: &'a str,
        _tail: ChannelTail,
    ) -> ChannelFuture<'a, ChannelReadResult> {
        unimplemented!("this test attaches only")
    }

    fn send<'a>(
        &'a self,
        _dut: Option<&'a str>,
        _channel: &'a str,
        _data: Vec<u8>,
        _append_line_ending: bool,
    ) -> ChannelFuture<'a, ChannelSendResult> {
        unimplemented!("this test attaches only")
    }

    fn input<'a>(
        &'a self,
        _hw_id: &'a str,
        _channel: CanonicalChannel,
        data: Vec<u8>,
        _delivery: &'a AttachmentDelivery,
    ) -> ChannelFuture<'a, AttachmentInput> {
        self.written.lock().expect("the port log").push(data);
        Box::pin(async { Ok(AttachmentInput::Written) })
    }

    fn attach<'a>(
        &'a self,
        _dut: Option<&'a str>,
        _channel: &'a str,
        _tail: ChannelTail,
    ) -> ChannelFuture<'a, Box<dyn AttachmentStream>> {
        Box::pin(async {
            Ok(Box::new(IssuedAttachment {
                issued: Arc::clone(&self.issued),
                dropped: Arc::clone(&self.dropped),
            }) as Box<dyn AttachmentStream>)
        })
    }
}

/// The attach request for `serial:0` with the tail that replays nothing.
fn attach_line() -> String {
    format!(
        "{}\n",
        json!({
            "jsonrpc": JSONRPC_VERSION,
            "id": 1,
            "method": METHOD_CHANNEL_ATTACH,
            "params": {"channel": "serial:0", "tail": "0"}
        })
    )
}

/// One id-less `channel.inputEnd`.
fn input_end_line() -> String {
    format!(
        "{}\n",
        json!({"jsonrpc": JSONRPC_VERSION, "method": NOTIFICATION_CHANNEL_INPUT_END})
    )
}

/// One id-less `channel.input` carrying `bytes`.
fn input_line(bytes: &[u8]) -> String {
    format!(
        "{}\n",
        json!({
            "jsonrpc": JSONRPC_VERSION,
            "method": NOTIFICATION_CHANNEL_INPUT,
            "params": {"data": ChannelData::from_bytes(bytes).as_str()}
        })
    )
}

/// The bytes one `channel.data` notification carries.
fn data_bytes(value: &Value) -> Vec<u8> {
    assert_eq!(
        value["method"],
        json!(hand_contracts::NOTIFICATION_CHANNEL_DATA),
        "the daemon writes the delivery as channel data: {value}"
    );
    let params: ChannelDataParams = serde_json::from_value(value["params"].clone())
        .unwrap_or_else(|error| panic!("channel data this test can read: {error}"));
    params
        .data
        .decode()
        .unwrap_or_else(|| panic!("channel data is base64: {}", params.data.as_str()))
}

/// Attach to `serial:0` and insist on the acknowledgement.
async fn attach(session: &mut Session) {
    session.send(&attach_line()).await;
    let ack = session
        .next_line()
        .await
        .expect("an attach acknowledgement");
    assert!(
        ack.get("error").is_none(),
        "the attach must be accepted: {ack}"
    );
    assert_eq!(
        ack["result"],
        json!({"dut": "front-lock", "channel": "serial:0"})
    );
}

/// Wait until the daemon has dropped `count` attachments.
async fn wait_for_dropped(dropped: &AtomicUsize, count: usize) {
    let deadline = Instant::now() + DEADLINE;
    while dropped.load(Ordering::SeqCst) < count {
        assert!(
            Instant::now() < deadline,
            "the attachment was never dropped: {} of {count}",
            dropped.load(Ordering::SeqCst)
        );
        tokio::time::sleep(Duration::from_millis(5)).await;
    }
}

/// Write `channel.input` lines until the daemon closes the connection, returning whether
/// it did.
///
/// The writes never pause: every line keeps an input branch of the daemon's select ready
/// to run, which is exactly the condition that used to stop the drain from ever being
/// polled.
async fn write_until_closed(writer: &mut tokio::io::WriteHalf<NamedPipeClient>) -> bool {
    let line = input_line(b"late");
    for _ in 0..WRITES {
        if writer.write_all(line.as_bytes()).await.is_err() || writer.flush().await.is_err() {
            return true;
        }
    }
    false
}

/// Read lines until the daemon closes, keeping every `channel.data` payload it wrote and
/// skipping the refusals the client's own lines earn.
async fn collect_until_closed(
    lines: &mut BufReader<tokio::io::ReadHalf<NamedPipeClient>>,
) -> Vec<Vec<u8>> {
    let mut delivered = Vec::new();
    loop {
        let mut line = String::new();
        let read = tokio::time::timeout(DEADLINE, lines.read_line(&mut line))
            .await
            .unwrap_or_else(|_| {
                panic!("the connection stayed open for {DEADLINE:?} while the client kept writing")
            })
            .unwrap_or_else(|error| panic!("a line could not be read: {error}"));
        if read == 0 {
            return delivered;
        }
        let value: Value = serde_json::from_str(line.trim())
            .unwrap_or_else(|error| panic!("a line this test cannot read: {error}: {line}"));
        if value.get("error").is_none() {
            delivered.push(data_bytes(&value));
        }
    }
}

/// End of input finishes the delivery the daemon already holds: both queued chunks are
/// written before the connection closes, and nothing waits on a timer.
fn input_end_drains_queued_bytes_before_the_close() {
    runtime().block_on(async {
        let issued = Arc::new(Mutex::new(VecDeque::new()));
        let dropped = Arc::new(AtomicUsize::new(0));
        let written = Arc::new(Mutex::new(Vec::new()));
        let channels = IssuedChannels {
            issued: Arc::clone(&issued),
            dropped: Arc::clone(&dropped),
            written: Arc::clone(&written),
        };
        let (_scratch, name, server) = start_with("input-end-drain", channels).await;
        let mut session = Session::open(&name).await;
        attach(&mut session).await;
        // Issued before the announcement, so only the drain can deliver them.
        issued
            .lock()
            .expect("the issued queue")
            .push_back(DeliveryItem::Data(b"first".to_vec()));
        issued
            .lock()
            .expect("the issued queue")
            .push_back(DeliveryItem::Data(b"second".to_vec()));

        session.send(&input_end_line()).await;

        let mut delivered = Vec::new();
        while let Some(line) = session.next_line().await {
            delivered.push(data_bytes(&line));
        }
        assert_eq!(
            delivered,
            vec![b"first".to_vec(), b"second".to_vec()],
            "both already-issued chunks are written, in order, before the close"
        );
        assert!(
            issued.lock().expect("the issued queue").is_empty(),
            "the drain took every queued chunk"
        );
        drop(session);
        finish(&name, server).await;
    });
}

/// A connection that ends without the announcement delivers nothing: the bytes already
/// issued stay queued and the subscription is dropped, so a client that dies
/// mid-attachment leaves nothing behind.
fn connection_end_without_input_end_delivers_nothing() {
    runtime().block_on(async {
        let issued = Arc::new(Mutex::new(VecDeque::new()));
        let dropped = Arc::new(AtomicUsize::new(0));
        let written = Arc::new(Mutex::new(Vec::new()));
        let channels = IssuedChannels {
            issued: Arc::clone(&issued),
            dropped: Arc::clone(&dropped),
            written: Arc::clone(&written),
        };
        let (_scratch, name, server) = start_with("input-end-crash", channels).await;
        let mut session = Session::open(&name).await;
        attach(&mut session).await;
        issued
            .lock()
            .expect("the issued queue")
            .push_back(DeliveryItem::Data(b"never".to_vec()));

        // No announcement: the client dies mid-attachment.
        drop(session);
        wait_for_dropped(&dropped, 1).await;

        {
            let queued = issued.lock().expect("the issued queue");
            assert_eq!(
                queued.len(),
                1,
                "the bytes already issued for that attachment are never delivered"
            );
            assert!(
                matches!(
                    queued.front(),
                    Some(DeliveryItem::Data(bytes)) if bytes == b"never"
                ),
                "the queued item is the issued chunk: {queued:?}"
            );
        }
        finish(&name, server).await;
    });
}

/// A `channel.input` that arrives after the announcement never reaches the port: the
/// drain finishes the delivery, the line is refused, and the connection closes.
fn channel_input_after_input_end_is_refused() {
    runtime().block_on(async {
        let issued = Arc::new(Mutex::new(VecDeque::new()));
        let dropped = Arc::new(AtomicUsize::new(0));
        let written = Arc::new(Mutex::new(Vec::new()));
        let channels = IssuedChannels {
            issued: Arc::clone(&issued),
            dropped: Arc::clone(&dropped),
            written: Arc::clone(&written),
        };
        let (_scratch, name, server) = start_with("input-end-refused", channels).await;
        let mut session = Session::open(&name).await;
        attach(&mut session).await;
        issued
            .lock()
            .expect("the issued queue")
            .push_back(DeliveryItem::Data(b"kept".to_vec()));

        // Both lines in one write, so the second is already framed when the drain
        // starts rather than arriving at a connection that has closed.
        let mut both = input_end_line();
        both.push_str(&input_line(b"late"));
        session.send(&both).await;

        let mut refusal = None;
        let mut delivered = Vec::new();
        while let Some(line) = session.next_line().await {
            if line.get("error").is_some() {
                refusal = Some(line);
            } else {
                delivered.push(data_bytes(&line));
            }
        }
        let refusal = refusal.expect("the line after the announcement is refused");
        assert_eq!(
            refusal["error"]["code"],
            json!(INVALID_REQUEST),
            "a line after the announcement is invalid: {refusal}"
        );
        assert!(
            refusal["error"]["data"]["message"]
                .as_str()
                .is_some_and(|message| message.contains(NOTIFICATION_CHANNEL_INPUT_END)),
            "the refusal names the announcement that ended the input: {refusal}"
        );
        assert_eq!(
            delivered,
            vec![b"kept".to_vec()],
            "the drain still delivers what was already issued"
        );
        assert!(
            written.lock().expect("the port log").is_empty(),
            "the refused input never reached the port"
        );
        drop(session);
        finish(&name, server).await;
    });
}

/// A client that keeps writing `channel.input` after the announcement cannot hold the
/// connection open: the drain still delivers what was already issued and closes under the
/// writer.
fn input_end_is_not_starved_by_a_writing_client() {
    runtime().block_on(async {
        let issued = Arc::new(Mutex::new(VecDeque::new()));
        let dropped = Arc::new(AtomicUsize::new(0));
        let written = Arc::new(Mutex::new(Vec::new()));
        let channels = IssuedChannels {
            issued: Arc::clone(&issued),
            dropped: Arc::clone(&dropped),
            written: Arc::clone(&written),
        };
        let (_scratch, name, server) = start_with("input-end-writing", channels).await;
        let mut session = Session::open(&name).await;
        attach(&mut session).await;
        issued
            .lock()
            .expect("the issued queue")
            .push_back(DeliveryItem::Data(b"first".to_vec()));
        issued
            .lock()
            .expect("the issued queue")
            .push_back(DeliveryItem::Data(b"second".to_vec()));
        session.send(&input_end_line()).await;

        // Writing and reading run at the same time on the connection's own halves, so the
        // client is still sending input while the daemon finishes the delivery.
        let (closed, delivered) = tokio::join!(
            write_until_closed(&mut session.writer),
            collect_until_closed(&mut session.lines)
        );
        assert!(
            closed,
            "the daemon closes the announced connection under a client that keeps writing"
        );
        assert_eq!(
            delivered,
            vec![b"first".to_vec(), b"second".to_vec()],
            "the drain delivers what was already issued even while the client writes"
        );
        assert!(
            issued.lock().expect("the issued queue").is_empty(),
            "the drain took every queued chunk"
        );
        assert!(
            written.lock().expect("the port log").is_empty(),
            "no line after the announcement ever reached the port"
        );
        drop(session);
        finish(&name, server).await;
    });
}

// ---- merged tables ----
//
// Each case keeps its original body, its own pipe and its own checked shutdown.

/// A slow dispatch answers every connection shape: one long-lived loop and one
/// connection per request.
#[test]
fn a_slow_dispatch_answers_every_connection() {
    case(
        "one long-lived connection",
        a_pipe_connection_is_answered_while_every_dispatch_is_slow,
    );
    case(
        "one connection per request",
        every_slow_request_on_its_own_connection_is_answered,
    );
}

/// `input.end` drains queued bytes before the close, while a bare connection end
/// delivers nothing.
#[test]
fn input_end_drains_and_a_connection_end_does_not() {
    case(
        "input end drains",
        input_end_drains_queued_bytes_before_the_close,
    );
    case(
        "a connection end without input end",
        connection_end_without_input_end_delivers_nothing,
    );
}

/// Input after `input.end` is refused, and `input.end` is not starved by a writing
/// client.
#[test]
fn channel_input_respects_input_end() {
    case(
        "input after input end",
        channel_input_after_input_end_is_refused,
    );
    case(
        "input end is not starved",
        input_end_is_not_starved_by_a_writing_client,
    );
}
