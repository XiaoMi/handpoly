mod common;

use std::collections::VecDeque;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::{Arc, Mutex};
use std::time::Duration;

use hand_contracts::{
    CanonicalChannel, ChannelData, ChannelDataParams, ChannelEntry, ChannelLeaseParams,
    ChannelLeasePhase, ChannelList, ChannelReadResult, ChannelSendResult, ChannelState,
    ChannelTail, ChannelTransport, ErrorKind, Request, RequestId, Response, DOMAIN_ERROR,
    INVALID_REQUEST, JSONRPC_VERSION, METHOD_CHANNEL_ATTACH, METHOD_CHANNEL_LIST,
    METHOD_CHANNEL_READ, METHOD_CHANNEL_SEND, METHOD_DAEMON_STATUS, NOTIFICATION_CHANNEL_INPUT,
    NOTIFICATION_CHANNEL_INPUT_END, NOTIFICATION_CHANNEL_INPUT_REFUSED, NOTIFICATION_CHANNEL_LEASE,
};
use hand_daemon::{
    AttachmentDelivery, AttachmentFuture, AttachmentInput, AttachmentStream, ChannelFuture,
    ChannelService, DeliveryItem, DescribeError, DiscoveryError,
};
use hand_test_support::fixtures::package;
use serde_json::{json, Value};
use tokio::io::{AsyncBufReadExt, AsyncWriteExt};
use tokio::sync::mpsc;

use common::{
    case_local, scratch, shut_down, start_daemon_channels, Client, HW_ID, SERIAL0, SERIAL1, SWD0,
};

type AttachmentSender = mpsc::UnboundedSender<Result<DeliveryItem, DiscoveryError>>;

type IssuedQueue = Arc<Mutex<VecDeque<Result<DeliveryItem, DiscoveryError>>>>;

#[derive(Debug, Clone, PartialEq, Eq)]
enum Call {
    List {
        dut: Option<String>,
    },
    Read {
        dut: Option<String>,
        channel: String,
        tail: ChannelTail,
    },
    Send {
        dut: Option<String>,
        channel: String,
        data: Vec<u8>,
        append_line_ending: bool,
    },
    Input {
        hw_id: String,
        channel: CanonicalChannel,
        data: Vec<u8>,
    },
    Attach {
        dut: Option<String>,
        channel: String,
        tail: ChannelTail,
    },
}

struct FakeChannels {
    calls: Mutex<Vec<Call>>,
    list: ChannelList,
    read_result: Mutex<ChannelReadResult>,
    send_result: Mutex<ChannelSendResult>,
    attach_dut: Mutex<String>,
    attach_replay: Mutex<Vec<u8>>,
    attachment_duts: Mutex<Vec<Arc<Mutex<String>>>>,
    attachment_senders: Mutex<Vec<AttachmentSender>>,
    attachment_issued: Mutex<Vec<IssuedQueue>>,
    dropped_attachments: Arc<AtomicUsize>,
    failure: Mutex<Option<DiscoveryError>>,
}

impl FakeChannels {
    fn new(list: ChannelList) -> Arc<Self> {
        Arc::new(Self {
            calls: Mutex::new(Vec::new()),
            list,
            read_result: Mutex::new(ChannelReadResult {
                dut: "front-lock".to_owned(),
                channel: SERIAL0,
                data: ChannelData::from_bytes(b""),
            }),
            send_result: Mutex::new(ChannelSendResult {
                dut: "front-lock".to_owned(),
                channel: SERIAL0,
                sent: 0,
            }),
            attach_dut: Mutex::new("front-lock".to_owned()),
            attach_replay: Mutex::new(Vec::new()),
            attachment_duts: Mutex::new(Vec::new()),
            attachment_senders: Mutex::new(Vec::new()),
            attachment_issued: Mutex::new(Vec::new()),
            dropped_attachments: Arc::new(AtomicUsize::new(0)),
            failure: Mutex::new(None),
        })
    }

    fn calls(&self) -> Vec<Call> {
        self.calls.lock().expect("the call log").clone()
    }

    fn answer_read(&self, result: ChannelReadResult) {
        *self.read_result.lock().expect("the read answer") = result;
    }

    fn answer_attach(&self, dut: &str, replay: &[u8]) {
        *self.attach_dut.lock().expect("the attach DUT") = dut.to_owned();
        *self.attach_replay.lock().expect("the attach replay") = replay.to_vec();
    }

    fn rename_attachment(&self, index: usize, dut: &str) {
        *self.attachment_duts.lock().expect("the attachment DUTs")[index]
            .lock()
            .expect("an attachment DUT") = dut.to_owned();
    }

    fn fail_with(&self, kind: ErrorKind, message: &str) {
        *self.failure.lock().expect("the failure slot") = Some(DiscoveryError {
            kind,
            message: message.to_owned(),
            hint: None,
        });
    }

    fn clear_failure(&self) {
        *self.failure.lock().expect("the failure slot") = None;
    }

    fn attachment_sender(&self, index: usize) -> AttachmentSender {
        self.attachment_senders
            .lock()
            .expect("the attachment senders")[index]
            .clone()
    }

    fn dropped_attachments(&self) -> usize {
        self.dropped_attachments.load(Ordering::SeqCst)
    }

    fn issue(&self, index: usize, item: DeliveryItem) {
        self.attachment_issued.lock().expect("the issued queues")[index]
            .lock()
            .expect("an issued queue")
            .push_back(Ok(item));
    }

    fn issue_bytes(&self, index: usize, bytes: &[u8]) {
        self.issue(index, DeliveryItem::Data(bytes.to_vec()));
    }

    fn issued_bytes(&self, index: usize) -> Vec<Vec<u8>> {
        self.attachment_issued.lock().expect("the issued queues")[index]
            .lock()
            .expect("an issued queue")
            .iter()
            .filter_map(|queued| match queued.as_ref() {
                Ok(DeliveryItem::Data(bytes)) => Some(bytes.clone()),
                _ => None,
            })
            .collect()
    }

    fn failure(&self) -> Option<DiscoveryError> {
        self.failure.lock().expect("the failure slot").clone()
    }
}

impl ChannelService for FakeChannels {
    fn list<'a>(&'a self, dut: Option<&'a str>) -> ChannelFuture<'a, ChannelList> {
        let dut = dut.map(str::to_owned);
        self.calls
            .lock()
            .expect("the call log")
            .push(Call::List { dut: dut.clone() });
        let list = self.list.clone();
        let failure = self.failure();
        Box::pin(async move { failure.map_or(Ok(list), Err) })
    }

    fn read<'a>(
        &'a self,
        dut: Option<&'a str>,
        channel: &'a str,
        tail: ChannelTail,
    ) -> ChannelFuture<'a, ChannelReadResult> {
        let dut = dut.map(str::to_owned);
        self.calls.lock().expect("the call log").push(Call::Read {
            dut,
            channel: channel.to_owned(),
            tail,
        });
        let result = self.read_result.lock().expect("the read answer").clone();
        let failure = self.failure();
        Box::pin(async move { failure.map_or(Ok(result), Err) })
    }

    fn send<'a>(
        &'a self,
        dut: Option<&'a str>,
        channel: &'a str,
        data: Vec<u8>,
        append_line_ending: bool,
    ) -> ChannelFuture<'a, ChannelSendResult> {
        let dut = dut.map(str::to_owned);
        self.calls.lock().expect("the call log").push(Call::Send {
            dut,
            channel: channel.to_owned(),
            data,
            append_line_ending,
        });
        let result = self.send_result.lock().expect("the send answer").clone();
        let failure = self.failure();
        Box::pin(async move { failure.map_or(Ok(result), Err) })
    }

    fn input<'a>(
        &'a self,
        hw_id: &'a str,
        channel: CanonicalChannel,
        data: Vec<u8>,
        _delivery: &'a AttachmentDelivery,
    ) -> ChannelFuture<'a, AttachmentInput> {
        self.calls.lock().expect("the call log").push(Call::Input {
            hw_id: hw_id.to_owned(),
            channel,
            data,
        });
        let failure = self.failure();
        Box::pin(async move { failure.map_or(Ok(AttachmentInput::Written), Err) })
    }

    fn attach<'a>(
        &'a self,
        dut: Option<&'a str>,
        channel: &'a str,
        tail: ChannelTail,
    ) -> ChannelFuture<'a, Box<dyn AttachmentStream>> {
        self.calls.lock().expect("the call log").push(Call::Attach {
            dut: dut.map(str::to_owned),
            channel: channel.to_owned(),
            tail,
        });
        if let Some(failure) = self.failure() {
            return Box::pin(async move { Err(failure) });
        }
        let (sender, receiver) = mpsc::unbounded_channel();
        self.attachment_senders
            .lock()
            .expect("the attachment senders")
            .push(sender);
        let dut = Arc::new(Mutex::new(
            self.attach_dut.lock().expect("the attach DUT").clone(),
        ));
        self.attachment_duts
            .lock()
            .expect("the attachment DUTs")
            .push(Arc::clone(&dut));
        let issued = Arc::new(Mutex::new(VecDeque::new()));
        self.attachment_issued
            .lock()
            .expect("the issued queues")
            .push(Arc::clone(&issued));
        let attachment = FakeAttachment {
            dut,
            hw_id: HW_ID.to_owned(),
            channel: SERIAL0,
            replay: self
                .attach_replay
                .lock()
                .expect("the attach replay")
                .clone(),
            receiver,
            issued,
            dropped: Arc::clone(&self.dropped_attachments),
        };
        Box::pin(async move { Ok(Box::new(attachment) as Box<dyn AttachmentStream>) })
    }
}

struct FakeAttachment {
    dut: Arc<Mutex<String>>,
    hw_id: String,
    channel: CanonicalChannel,
    replay: Vec<u8>,
    receiver: mpsc::UnboundedReceiver<Result<DeliveryItem, DiscoveryError>>,
    issued: IssuedQueue,
    dropped: Arc<AtomicUsize>,
}

impl AttachmentStream for FakeAttachment {
    fn dut(&self) -> String {
        self.dut.lock().expect("the attachment DUT").clone()
    }

    fn hw_id(&self) -> &str {
        &self.hw_id
    }

    fn channel(&self) -> CanonicalChannel {
        self.channel
    }

    fn replay(&self) -> &[u8] {
        &self.replay
    }

    fn delivery(&self) -> AttachmentDelivery {
        AttachmentDelivery::detached()
    }

    fn recv<'a>(&'a mut self) -> AttachmentFuture<'a, DeliveryItem> {
        Box::pin(async move {
            match self.receiver.recv().await {
                Some(result) => result,
                None => Err(DiscoveryError {
                    kind: ErrorKind::ChannelOffline,
                    message: "the fake attachment ended".to_owned(),
                    hint: None,
                }),
            }
        })
    }

    fn try_recv(&mut self) -> Result<Option<DeliveryItem>, DiscoveryError> {
        match self.issued.lock().expect("an issued queue").pop_front() {
            Some(result) => result.map(Some),
            None => Ok(None),
        }
    }
}

impl Drop for FakeAttachment {
    fn drop(&mut self) {
        self.dropped.fetch_add(1, Ordering::SeqCst);
    }
}

fn entry(
    channel: CanonicalChannel,
    alias: Option<&str>,
    port: Option<&str>,
    state: ChannelState,
) -> ChannelEntry {
    ChannelEntry {
        dut: "front-lock".to_owned(),
        channel,
        alias: alias.map(str::to_owned),
        port: port.map(str::to_owned),
        transport: ChannelTransport::Uart,
        state,
        tx_bytes_per_sec: (state == ChannelState::Capturing).then_some(120),
        rx_bytes_per_sec: (state == ChannelState::Capturing).then_some(60),
    }
}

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

async fn list_returns_the_five_field_rows_in_locator_order() {
    let base = scratch("channel-list");
    let fake = FakeChannels::new(ChannelList {
        channels: vec![
            entry(
                SERIAL0,
                Some("burn"),
                Some("/dev/ttyUSB0"),
                ChannelState::Capturing,
            ),
            entry(SERIAL1, None, None, ChannelState::Offline),
            entry(SWD0, None, Some("COM5"), ChannelState::Capturing),
        ],
    });
    let (endpoint, task, _log) =
        start_daemon_channels(&base, Arc::new(hand_daemon::SystemDiscovery), fake.clone()).await;
    let mut client = Client::connect(&endpoint).await;

    let response = client.call(METHOD_CHANNEL_LIST, 1).await;
    assert_eq!(response.id, Some(RequestId::Number(1)));
    let result = response.result.expect("a list result");
    assert_eq!(
        result,
        json!({
            "channels": [
                {
                    "dut": "front-lock",
                    "channel": "serial:0",
                    "alias": "burn",
                    "port": "/dev/ttyUSB0",
                    "transport": "uart",
                    "state": "capturing",
                    "tx_bytes_per_sec": 120,
                    "rx_bytes_per_sec": 60
                },
                {
                    "dut": "front-lock",
                    "channel": "serial:1",
                    "alias": null,
                    "port": null,
                    "transport": "uart",
                    "state": "offline",
                    "tx_bytes_per_sec": null,
                    "rx_bytes_per_sec": null
                },
                {
                    "dut": "front-lock",
                    "channel": "swd:0",
                    "alias": null,
                    "port": "COM5",
                    "transport": "uart",
                    "state": "capturing",
                    "tx_bytes_per_sec": 120,
                    "rx_bytes_per_sec": 60
                }
            ]
        }),
        "list rows carry exactly dut, channel, alias, port, transport, state and the two rates"
    );
    assert_eq!(fake.calls(), vec![Call::List { dut: None }]);

    let response = call(
        &mut client,
        METHOD_CHANNEL_LIST,
        2,
        json!({"dut": "front-lock"}),
    )
    .await;
    assert!(response.error.is_none(), "{response:?}");
    assert_eq!(
        fake.calls(),
        vec![
            Call::List { dut: None },
            Call::List {
                dut: Some("front-lock".to_owned())
            }
        ]
    );

    drop(client);
    shut_down(&endpoint).await;
    task.await.expect("the daemon task").expect("a clean stop");
    let _ = std::fs::remove_dir_all(&base);
}

async fn empty_list_is_a_success_with_only_a_channels_member() {
    let base = scratch("channel-empty");
    let fake = FakeChannels::new(ChannelList::empty());
    let (endpoint, task, _log) =
        start_daemon_channels(&base, Arc::new(hand_daemon::SystemDiscovery), fake).await;
    let mut client = Client::connect(&endpoint).await;

    let response = client.call(METHOD_CHANNEL_LIST, 3).await;
    assert!(response.error.is_none(), "{response:?}");
    assert_eq!(
        response.result.expect("a list result"),
        json!({"channels": []})
    );

    drop(client);
    shut_down(&endpoint).await;
    task.await.expect("the daemon task").expect("a clean stop");
    let _ = std::fs::remove_dir_all(&base);
}

async fn read_forwards_the_alias_and_tail_and_returns_canonical_base64() {
    let base = scratch("channel-read");
    let fake = FakeChannels::new(ChannelList::empty());
    fake.answer_read(ChannelReadResult {
        dut: "front-lock".to_owned(),
        channel: SERIAL0,
        data: ChannelData::from_bytes(b"\x00\xff"),
    });
    let (endpoint, task, _log) =
        start_daemon_channels(&base, Arc::new(hand_daemon::SystemDiscovery), fake.clone()).await;
    let mut client = Client::connect(&endpoint).await;

    let response = call(
        &mut client,
        METHOD_CHANNEL_READ,
        4,
        json!({"dut": "front-lock", "channel": "burn", "tail": "4k"}),
    )
    .await;
    assert!(response.error.is_none(), "{response:?}");
    assert_eq!(
        response.result.expect("a read result"),
        json!({"dut": "front-lock", "channel": "serial:0", "data": "AP8="})
    );
    assert_eq!(
        fake.calls(),
        vec![Call::Read {
            dut: Some("front-lock".to_owned()),
            channel: "burn".to_owned(),
            tail: ChannelTail::Bytes(4096),
        }]
    );

    drop(client);
    shut_down(&endpoint).await;
    task.await.expect("the daemon task").expect("a clean stop");
    let _ = std::fs::remove_dir_all(&base);
}

async fn malformed_parameters_are_invalid_requests_without_a_channel_call() {
    let base = scratch("channel-invalid");
    let fake = FakeChannels::new(ChannelList::empty());
    let (endpoint, task, _log) =
        start_daemon_channels(&base, Arc::new(hand_daemon::SystemDiscovery), fake.clone()).await;
    let mut client = Client::connect(&endpoint).await;

    let response = call(
        &mut client,
        METHOD_CHANNEL_READ,
        5,
        json!({"channel": "serial:0", "tail": "4x"}),
    )
    .await;
    let error = response.error.expect("an error");
    assert_eq!(error.code, INVALID_REQUEST);
    let data = error.data.expect("a structured payload");
    assert_eq!(data.kind.as_str(), "invalid-request");
    assert!(data.message.contains("tail"), "{}", data.message);

    let response = client.call(METHOD_CHANNEL_READ, 6).await;
    assert_eq!(
        response.error.expect("an error").code,
        INVALID_REQUEST,
        "read without parameters is invalid"
    );
    let response = call(&mut client, METHOD_CHANNEL_LIST, 7, json!({"dut": 5})).await;
    assert_eq!(
        response.error.expect("an error").code,
        INVALID_REQUEST,
        "a non-string dut is invalid"
    );
    assert!(
        fake.calls().is_empty(),
        "no malformed request reached the channel boundary"
    );

    drop(client);
    shut_down(&endpoint).await;
    task.await.expect("the daemon task").expect("a clean stop");
    let _ = std::fs::remove_dir_all(&base);
}

async fn send_forwards_decoded_bytes_and_the_line_ending_flag() {
    let base = scratch("channel-send");
    let fake = FakeChannels::new(ChannelList::empty());
    let (endpoint, task, _log) =
        start_daemon_channels(&base, Arc::new(hand_daemon::SystemDiscovery), fake.clone()).await;
    let mut client = Client::connect(&endpoint).await;

    let response = call(
        &mut client,
        METHOD_CHANNEL_SEND,
        8,
        json!({
            "dut": "front-lock",
            "channel": "burn",
            "data": "QVQ=",
            "append_line_ending": true
        }),
    )
    .await;
    assert!(response.error.is_none(), "{response:?}");
    assert_eq!(
        response.result.expect("a send result"),
        json!({"dut": "front-lock", "channel": "serial:0", "sent": 0})
    );
    assert_eq!(
        fake.calls(),
        vec![Call::Send {
            dut: Some("front-lock".to_owned()),
            channel: "burn".to_owned(),
            data: b"AT".to_vec(),
            append_line_ending: true,
        }]
    );

    drop(client);
    shut_down(&endpoint).await;
    task.await.expect("the daemon task").expect("a clean stop");
    let _ = std::fs::remove_dir_all(&base);
}

async fn send_rejects_invalid_base64_before_the_channel_boundary() {
    let base = scratch("channel-base64");
    let fake = FakeChannels::new(ChannelList::empty());
    let (endpoint, task, _log) =
        start_daemon_channels(&base, Arc::new(hand_daemon::SystemDiscovery), fake.clone()).await;
    let mut client = Client::connect(&endpoint).await;

    let response = call(
        &mut client,
        METHOD_CHANNEL_SEND,
        9,
        json!({
            "channel": "serial:0",
            "data": "not base64!",
            "append_line_ending": false
        }),
    )
    .await;
    let error = response.error.expect("an error");
    assert_eq!(error.code, INVALID_REQUEST);
    assert_eq!(
        error.data.expect("a structured payload").kind.as_str(),
        "invalid-request"
    );
    assert!(fake.calls().is_empty());

    drop(client);
    shut_down(&endpoint).await;
    task.await.expect("the daemon task").expect("a clean stop");
    let _ = std::fs::remove_dir_all(&base);
}

async fn channel_domain_failures_use_minus_32000_and_their_error_kind() {
    let base = scratch("channel-domain-errors");
    let fake = FakeChannels::new(ChannelList::empty());
    let (endpoint, task, _log) =
        start_daemon_channels(&base, Arc::new(hand_daemon::SystemDiscovery), fake.clone()).await;
    let mut client = Client::connect(&endpoint).await;

    let cases = [
        (
            ErrorKind::ChannelAttributionAmbiguous,
            "channel-attribution-ambiguous",
            "channel attribution is ambiguous",
        ),
        (
            ErrorKind::ChannelNotFound,
            "channel-not-found",
            "channel not found",
        ),
        (
            ErrorKind::ChannelOffline,
            "channel-offline",
            "channel is offline",
        ),
        (
            ErrorKind::ChannelClientTooSlow,
            "channel-client-too-slow",
            "channel client cannot keep up",
        ),
        (
            ErrorKind::ConfigInvalid,
            "config-invalid",
            "invalid identity configuration",
        ),
        (
            ErrorKind::DeviceDiscoveryFailed,
            "device-discovery-failed",
            "device discovery failed",
        ),
    ];
    for (index, (kind, wire, summary)) in cases.into_iter().enumerate() {
        fake.fail_with(kind, "the manager refused the command");
        let response = client.call(METHOD_CHANNEL_LIST, 10 + index as i64).await;
        let error = response.error.expect("an error");
        assert_eq!(error.code, hand_contracts::DOMAIN_ERROR);
        assert_eq!(error.message, summary);
        let data = error.data.expect("a structured payload");
        assert_eq!(data.kind.as_str(), wire);
        assert_eq!(data.message, "the manager refused the command");
    }

    fake.fail_with(ErrorKind::ChannelOffline, "serial:0 has no open port");
    let response = call(
        &mut client,
        METHOD_CHANNEL_READ,
        20,
        json!({"channel": "serial:0", "tail": "0"}),
    )
    .await;
    let error = response.error.expect("an error");
    assert_eq!(error.code, hand_contracts::DOMAIN_ERROR);
    let data = error.data.expect("a structured payload");
    assert_eq!(data.kind.as_str(), "channel-offline");
    assert!(data.message.contains("no open port"), "{}", data.message);

    drop(client);
    shut_down(&endpoint).await;
    task.await.expect("the daemon task").expect("a clean stop");
    let _ = std::fs::remove_dir_all(&base);
}

fn data_notification(dut: &str, channel: &str, bytes: &[u8]) -> Value {
    json!({
        "jsonrpc": JSONRPC_VERSION,
        "method": "channel.data",
        "params": {
            "dut": dut,
            "channel": channel,
            "data": ChannelData::from_bytes(bytes).as_str(),
        },
    })
}

fn assert_data(value: &Value, dut: &str, channel: &str, bytes: &[u8]) {
    assert_eq!(
        *value,
        data_notification(dut, channel, bytes),
        "channel.data carries only dut, canonical channel and base64 data"
    );
    assert!(
        value.get("id").is_none(),
        "a notification never carries an id"
    );
}

fn lease_notification(dut: &str, channel: &str, phase: &str, holder: Option<&str>) -> Value {
    let mut params = json!({"dut": dut, "channel": channel, "phase": phase});
    if let Some(holder) = holder {
        params["holder"] = json!(holder);
    }
    json!({
        "jsonrpc": JSONRPC_VERSION,
        "method": NOTIFICATION_CHANNEL_LEASE,
        "params": params,
    })
}

fn assert_lease(value: &Value, dut: &str, channel: &str, phase: &str, holder: Option<&str>) {
    assert_eq!(
        *value,
        lease_notification(dut, channel, phase, holder),
        "channel.lease carries only dut, canonical channel, phase and the lent holder"
    );
    assert!(
        value.get("id").is_none(),
        "a notification never carries an id"
    );
}

fn input_refused_notification(dut: &str, channel: &str) -> Value {
    json!({
        "jsonrpc": JSONRPC_VERSION,
        "method": NOTIFICATION_CHANNEL_INPUT_REFUSED,
        "params": {"dut": dut, "channel": channel},
    })
}

fn assert_refused(value: &Value, dut: &str, channel: &str) {
    assert_eq!(
        *value,
        input_refused_notification(dut, channel),
        "channel.inputRefused carries only dut and canonical channel"
    );
    assert!(
        value.get("id").is_none(),
        "a refusal is a notification, not an answer"
    );
}

fn lease(dut: &str, channel: CanonicalChannel, phase: ChannelLeasePhase) -> DeliveryItem {
    DeliveryItem::Lease(ChannelLeaseParams {
        dut: dut.to_owned(),
        channel,
        phase,
    })
}

async fn wait_for_calls(fake: &FakeChannels, predicate: impl Fn(&[Call]) -> bool) {
    let deadline = tokio::time::Instant::now() + Duration::from_secs(2);
    loop {
        if predicate(&fake.calls()) {
            return;
        }
        assert!(
            tokio::time::Instant::now() < deadline,
            "the expected channel call did not arrive: {:?}",
            fake.calls()
        );
        tokio::time::sleep(Duration::from_millis(5)).await;
    }
}

async fn wait_for_dropped(fake: &FakeChannels, expected: usize) {
    let deadline = tokio::time::Instant::now() + Duration::from_secs(2);
    while fake.dropped_attachments() != expected {
        assert!(
            tokio::time::Instant::now() < deadline,
            "expected {expected} detached attachment(s), saw {}",
            fake.dropped_attachments()
        );
        tokio::time::sleep(Duration::from_millis(5)).await;
    }
}

async fn attach_acknowledges_then_replays_then_streams_live_in_order() {
    let base = scratch("attach-order");
    let fake = FakeChannels::new(ChannelList::empty());
    fake.answer_attach("front-lock", b"old");
    let (endpoint, task, _log) =
        start_daemon_channels(&base, Arc::new(hand_daemon::SystemDiscovery), fake.clone()).await;
    let mut client = Client::connect(&endpoint).await;

    let ack = call(
        &mut client,
        METHOD_CHANNEL_ATTACH,
        1,
        json!({"channel": "serial:0", "tail": "all"}),
    )
    .await;
    assert!(ack.error.is_none(), "{ack:?}");
    assert_eq!(
        ack.result.expect("an attach acknowledgement"),
        json!({"dut": "front-lock", "channel": "serial:0"})
    );

    let live = fake.attachment_sender(0);
    live.send(Ok(DeliveryItem::Data(b"live".to_vec())))
        .expect("a delivery");
    live.send(Ok(DeliveryItem::Data(vec![0x00, 0xff, 0x0a])))
        .expect("a delivery");

    let replay = client.read_json().await;
    assert_data(&replay, "front-lock", "serial:0", b"old");
    let first = client.read_json().await;
    assert_data(&first, "front-lock", "serial:0", b"live");
    let binary = client.read_json().await;
    assert_data(&binary, "front-lock", "serial:0", &[0x00, 0xff, 0x0a]);

    live.send(Ok(DeliveryItem::Data(b"more".to_vec())))
        .expect("a delivery");
    let more = client.read_json().await;
    assert_data(&more, "front-lock", "serial:0", b"more");

    assert_eq!(
        fake.calls(),
        vec![Call::Attach {
            dut: None,
            channel: "serial:0".to_owned(),
            tail: ChannelTail::All,
        }]
    );

    drop(client);
    shut_down(&endpoint).await;
    task.await.expect("the daemon task").expect("a clean stop");
    let _ = std::fs::remove_dir_all(&base);
}

async fn attachment_input_writes_raw_bytes_without_a_line_ending() {
    let base = scratch("attach-input");
    let fake = FakeChannels::new(ChannelList::empty());
    fake.answer_attach("front-lock", b"");
    let (endpoint, task, _log) =
        start_daemon_channels(&base, Arc::new(hand_daemon::SystemDiscovery), fake.clone()).await;
    let mut client = Client::connect(&endpoint).await;

    let ack = call(
        &mut client,
        METHOD_CHANNEL_ATTACH,
        1,
        json!({"dut": "front-lock", "channel": "serial:0", "tail": "0"}),
    )
    .await;
    assert!(ack.error.is_none(), "{ack:?}");

    let input = json!({
        "jsonrpc": JSONRPC_VERSION,
        "method": NOTIFICATION_CHANNEL_INPUT,
        "params": {"data": ChannelData::from_bytes(b"\x00\xff").as_str()},
    });
    client.send_raw(&input.to_string()).await;
    wait_for_calls(&fake, |calls| {
        calls.iter().any(|call| {
            matches!(
                call,
                Call::Input { hw_id, channel, data }
                    if hw_id == HW_ID
                        && *channel == SERIAL0
                        && data == &vec![0x00, 0xff]
            )
        })
    })
    .await;

    let live = fake.attachment_sender(0);
    live.send(Ok(DeliveryItem::Data(b"after".to_vec())))
        .expect("a delivery");
    let data = client.read_json().await;
    assert_data(&data, "front-lock", "serial:0", b"after");

    fake.fail_with(ErrorKind::ChannelOffline, "the channel went offline");
    let input = json!({
        "jsonrpc": JSONRPC_VERSION,
        "method": NOTIFICATION_CHANNEL_INPUT,
        "params": {"data": ChannelData::from_bytes(b"more").as_str()},
    });
    client.send_raw(&input.to_string()).await;
    let error = client.read_json().await;
    assert!(error["id"].is_null());
    assert_eq!(error["error"]["code"], DOMAIN_ERROR);
    assert_eq!(error["error"]["data"]["kind"], "channel-offline");
    fake.clear_failure();
    live.send(Ok(DeliveryItem::Data(b"resumed".to_vec())))
        .expect("a delivery");
    let data = client.read_json().await;
    assert_data(&data, "front-lock", "serial:0", b"resumed");

    drop(client);
    shut_down(&endpoint).await;
    task.await.expect("the daemon task").expect("a clean stop");
    let _ = std::fs::remove_dir_all(&base);
}

fn input_end() -> Value {
    json!({
        "jsonrpc": JSONRPC_VERSION,
        "method": NOTIFICATION_CHANNEL_INPUT_END,
    })
}

fn input_notification(bytes: &[u8]) -> Value {
    json!({
        "jsonrpc": JSONRPC_VERSION,
        "method": NOTIFICATION_CHANNEL_INPUT,
        "params": {"data": ChannelData::from_bytes(bytes).as_str()},
    })
}

/// The announcement finishes the delivery: everything already issued is written
/// before the connection closes.
async fn input_end_drains_queued_bytes_before_the_close() {
    let base = scratch("attach-input-end-drain");
    let fake = FakeChannels::new(ChannelList::empty());
    fake.answer_attach("front-lock", b"");
    let (endpoint, task, _log) =
        start_daemon_channels(&base, Arc::new(hand_daemon::SystemDiscovery), fake.clone()).await;
    let mut client = Client::connect(&endpoint).await;

    let ack = call(
        &mut client,
        METHOD_CHANNEL_ATTACH,
        1,
        json!({"channel": "serial:0", "tail": "0"}),
    )
    .await;
    assert!(ack.error.is_none(), "{ack:?}");

    fake.issue_bytes(0, b"first");
    fake.issue_bytes(0, b"second");
    client.send_raw(&input_end().to_string()).await;

    let first = client.read_json().await;
    assert_data(&first, "front-lock", "serial:0", b"first");
    let second = client.read_json().await;
    assert_data(&second, "front-lock", "serial:0", b"second");
    assert!(
        client.closes_within(Duration::from_secs(5)).await,
        "an empty queue is what closes the announced attachment"
    );
    wait_for_dropped(&fake, 1).await;
    assert_eq!(
        fake.calls(),
        vec![Call::Attach {
            dut: None,
            channel: "serial:0".to_owned(),
            tail: ChannelTail::Bytes(0),
        }],
        "the announcement is not a channel call"
    );

    drop(client);
    shut_down(&endpoint).await;
    task.await.expect("the daemon task").expect("a clean stop");
    let _ = std::fs::remove_dir_all(&base);
}

/// An end of file without the announcement keeps today's meaning: the subscription is
/// removed and nothing further is delivered.
async fn connection_end_without_input_end_delivers_nothing() {
    let base = scratch("attach-input-end-missing");
    let fake = FakeChannels::new(ChannelList::empty());
    fake.answer_attach("front-lock", b"");
    let (endpoint, task, _log) =
        start_daemon_channels(&base, Arc::new(hand_daemon::SystemDiscovery), fake.clone()).await;
    let mut client = Client::connect(&endpoint).await;

    let ack = call(
        &mut client,
        METHOD_CHANNEL_ATTACH,
        1,
        json!({"channel": "serial:0", "tail": "0"}),
    )
    .await;
    assert!(ack.error.is_none(), "{ack:?}");

    fake.issue_bytes(0, b"never");
    drop(client);
    wait_for_dropped(&fake, 1).await;

    assert_eq!(
        fake.issued_bytes(0),
        vec![b"never".to_vec()],
        "a connection that ends without announcing delivers nothing further"
    );

    shut_down(&endpoint).await;
    task.await.expect("the daemon task").expect("a clean stop");
    let _ = std::fs::remove_dir_all(&base);
}

/// A `channel.input` after the announcement is refused, and never reaches the port.
async fn channel_input_after_input_end_is_refused() {
    let base = scratch("attach-input-end-refused");
    let fake = FakeChannels::new(ChannelList::empty());
    fake.answer_attach("front-lock", b"");
    let (endpoint, task, _log) =
        start_daemon_channels(&base, Arc::new(hand_daemon::SystemDiscovery), fake.clone()).await;
    let mut client = Client::connect(&endpoint).await;

    let ack = call(
        &mut client,
        METHOD_CHANNEL_ATTACH,
        1,
        json!({"channel": "serial:0", "tail": "0"}),
    )
    .await;
    assert!(ack.error.is_none(), "{ack:?}");

    let mut both = input_end().to_string();
    both.push('\n');
    both.push_str(&input_notification(b"AT").to_string());
    both.push('\n');
    client.send_bytes(both.as_bytes()).await;

    let refused = client.read_json().await;
    assert!(refused["id"].is_null());
    assert_eq!(refused["error"]["code"], INVALID_REQUEST);
    assert_eq!(refused["error"]["data"]["kind"], "invalid-request");
    assert!(
        client.closes_within(Duration::from_secs(5)).await,
        "the refused line does not keep the connection open"
    );
    assert_eq!(
        fake.calls(),
        vec![Call::Attach {
            dut: None,
            channel: "serial:0".to_owned(),
            tail: ChannelTail::Bytes(0),
        }],
        "input after the announcement never reaches the port"
    );

    drop(client);
    shut_down(&endpoint).await;
    task.await.expect("the daemon task").expect("a clean stop");
    let _ = std::fs::remove_dir_all(&base);
}

const WRITES: usize = 10_000;

/// A client that keeps writing `channel.input` after the announcement cannot hold the
/// connection open: the drain still delivers what was already issued and closes under the
/// writer.
async fn input_end_is_not_starved_by_a_writing_client() {
    let base = scratch("attach-input-end-writing");
    let fake = FakeChannels::new(ChannelList::empty());
    fake.answer_attach("front-lock", b"");
    let (endpoint, task, _log) =
        start_daemon_channels(&base, Arc::new(hand_daemon::SystemDiscovery), fake.clone()).await;

    let client = Client::connect(&endpoint).await;
    let (mut lines, mut writer) = client.into_parts();

    let request = json!({
        "jsonrpc": JSONRPC_VERSION,
        "id": 1,
        "method": METHOD_CHANNEL_ATTACH,
        "params": {"channel": "serial:0", "tail": "0"},
    });
    writer
        .write_all(format!("{request}\n").as_bytes())
        .await
        .expect("a writable connection");
    writer.flush().await.expect("a flushed connection");
    let mut ack = String::new();
    lines
        .read_line(&mut ack)
        .await
        .expect("the attach acknowledgement");
    let ack: Value = serde_json::from_str(ack.trim()).expect("a JSON line");
    assert!(ack.get("error").is_none(), "{ack}");

    fake.issue_bytes(0, b"first");
    fake.issue_bytes(0, b"second");
    writer
        .write_all(format!("{}\n", input_end()).as_bytes())
        .await
        .expect("a writable connection");
    writer.flush().await.expect("a flushed connection");

    let writing = async move {
        let line = format!("{}\n", input_notification(b"late"));
        for _ in 0..WRITES {
            if writer.write_all(line.as_bytes()).await.is_err() || writer.flush().await.is_err() {
                return true;
            }
        }
        false
    };
    let reading = async move {
        let mut delivered: Vec<Vec<u8>> = Vec::new();
        loop {
            let mut line = String::new();
            let read = tokio::time::timeout(Duration::from_secs(5), lines.read_line(&mut line))
                .await
                .expect("the connection stays open no longer than the drain needs");
            let read = match read {
                Ok(read) => read,
                Err(error) if common::is_disconnect(&error) => return delivered,
                Err(error) => panic!("a readable connection: {error}"),
            };
            if read == 0 {
                return delivered;
            }
            let value: Value = serde_json::from_str(line.trim()).expect("a JSON line");
            if value.get("error").is_none() {
                let params: ChannelDataParams =
                    serde_json::from_value(value["params"].clone()).expect("channel data");
                delivered.push(params.data.decode().expect("base64 channel data"));
            }
        }
    };
    let (closed, delivered) = tokio::join!(writing, reading);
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
        fake.issued_bytes(0).is_empty(),
        "the drain took every queued chunk"
    );

    shut_down(&endpoint).await;
    task.await.expect("the daemon task").expect("a clean stop");
    let _ = std::fs::remove_dir_all(&base);
}

/// A split `channel.input` line survives while `channel.data` wins the select.
///
/// `read_line` is not cancel safe: it owns a temporary `String`, so a delivery
/// branch that completes after a prefix was consumed drops that prefix. This
/// test writes only the first half of one notification, drains two live data
/// chunks (forcing the delivery branch to complete), waits for the read side to
/// park on the prefix, and only then sends the rest. The exact binary payload
/// must still be written and the attachment must stay usable.
async fn split_channel_input_survives_live_delivery_winning_the_select() {
    let base = scratch("attach-split-input");
    let fake = FakeChannels::new(ChannelList::empty());
    fake.answer_attach("front-lock", b"");
    let (endpoint, task, _log) =
        start_daemon_channels(&base, Arc::new(hand_daemon::SystemDiscovery), fake.clone()).await;
    let mut client = Client::connect(&endpoint).await;

    let ack = call(
        &mut client,
        METHOD_CHANNEL_ATTACH,
        1,
        json!({"channel": "serial:0", "tail": "0"}),
    )
    .await;
    assert!(ack.error.is_none(), "{ack:?}");

    let payload = vec![0x00, 0xff, 0x0a, 0x41, 0x00, 0x7f, 0x80, 0x42];
    let notification = json!({
        "jsonrpc": JSONRPC_VERSION,
        "method": NOTIFICATION_CHANNEL_INPUT,
        "params": {"data": ChannelData::from_bytes(&payload).as_str()},
    });
    let line = format!("{notification}\n");
    let split = line.len() / 2;
    let (prefix, rest) = line.split_at(split);

    client.send_bytes(prefix.as_bytes()).await;
    tokio::time::sleep(Duration::from_millis(50)).await;

    let live = fake.attachment_sender(0);
    for chunk in [b"first".as_slice(), b"second".as_slice()] {
        live.send(Ok(DeliveryItem::Data(chunk.to_vec())))
            .expect("a delivery");
        let data = client.read_json().await;
        assert_data(&data, "front-lock", "serial:0", chunk);
    }
    tokio::time::sleep(Duration::from_millis(50)).await;
    client.send_bytes(rest.as_bytes()).await;

    wait_for_calls(&fake, |calls| {
        calls.iter().any(|call| {
            matches!(
                call,
                Call::Input { hw_id, channel, data }
                    if hw_id == HW_ID
                        && *channel == SERIAL0
                        && data == &payload
            )
        })
    })
    .await;

    live.send(Ok(DeliveryItem::Data(b"after".to_vec())))
        .expect("a delivery");
    let data = client.read_json().await;
    assert_data(&data, "front-lock", "serial:0", b"after");

    drop(client);
    shut_down(&endpoint).await;
    task.await.expect("the daemon task").expect("a clean stop");
    let _ = std::fs::remove_dir_all(&base);
}

/// A live alias rename is projected into channel.data, while input uses hw_id.
async fn live_alias_rename_updates_data_and_input_keeps_the_stable_identity() {
    let base = scratch("attach-rename");
    let fake = FakeChannels::new(ChannelList::empty());
    fake.answer_attach("front-lock", b"");
    let (endpoint, task, _log) =
        start_daemon_channels(&base, Arc::new(hand_daemon::SystemDiscovery), fake.clone()).await;
    let mut client = Client::connect(&endpoint).await;

    let ack = call(
        &mut client,
        METHOD_CHANNEL_ATTACH,
        1,
        json!({"channel": "serial:0", "tail": "0"}),
    )
    .await;
    assert_eq!(
        ack.result.expect("an attach acknowledgement"),
        json!({"dut": "front-lock", "channel": "serial:0"})
    );

    fake.rename_attachment(0, "bench-lock");
    let live = fake.attachment_sender(0);
    live.send(Ok(DeliveryItem::Data(b"live".to_vec())))
        .expect("a delivery");
    assert_data(&client.read_json().await, "bench-lock", "serial:0", b"live");

    let input = json!({
        "jsonrpc": JSONRPC_VERSION,
        "method": NOTIFICATION_CHANNEL_INPUT,
        "params": {"data": ChannelData::from_bytes(b"raw").as_str()},
    });
    client.send_raw(&input.to_string()).await;
    wait_for_calls(&fake, |calls| {
        calls.iter().any(|call| {
            matches!(
                call,
                Call::Input { hw_id, channel, data }
                    if hw_id == HW_ID
                        && *channel == SERIAL0
                        && data == b"raw"
            )
        })
    })
    .await;
    assert!(
        !fake
            .calls()
            .iter()
            .any(|call| matches!(call, Call::Send { .. })),
        "attachment input never re-resolves the mutable alias through send"
    );

    drop(client);
    shut_down(&endpoint).await;
    task.await.expect("the daemon task").expect("a clean stop");
    let _ = std::fs::remove_dir_all(&base);
}

async fn dedicated_connections_reject_other_requests_and_malformed_input() {
    let base = scratch("attach-dedicated");
    let fake = FakeChannels::new(ChannelList::empty());
    fake.answer_attach("front-lock", b"");
    let (endpoint, task, _log) =
        start_daemon_channels(&base, Arc::new(hand_daemon::SystemDiscovery), fake.clone()).await;
    let mut client = Client::connect(&endpoint).await;

    let ack = call(
        &mut client,
        METHOD_CHANNEL_ATTACH,
        1,
        json!({"channel": "serial:0", "tail": "0"}),
    )
    .await;
    assert!(ack.error.is_none(), "{ack:?}");

    let list = json!({
        "jsonrpc": JSONRPC_VERSION,
        "id": 2,
        "method": METHOD_CHANNEL_LIST,
        "params": {"dut": "front-lock"},
    });
    client.send_raw(&list.to_string()).await;
    let refused = client.read_json().await;
    assert_eq!(refused["id"], 2);
    assert_eq!(refused["error"]["code"], INVALID_REQUEST);
    assert_eq!(refused["error"]["data"]["kind"], "invalid-request");

    let with_id = json!({
        "jsonrpc": JSONRPC_VERSION,
        "id": 3,
        "method": NOTIFICATION_CHANNEL_INPUT,
        "params": {"data": "QVQ="},
    });
    client.send_raw(&with_id.to_string()).await;
    let refused = client.read_json().await;
    assert_eq!(refused["id"], 3);
    assert_eq!(refused["error"]["code"], INVALID_REQUEST);

    let stop = json!({
        "jsonrpc": JSONRPC_VERSION,
        "id": 4,
        "method": hand_contracts::METHOD_DAEMON_STOP,
    });
    client.send_raw(&stop.to_string()).await;
    let refused = client.read_json().await;
    assert_eq!(refused["id"], 4);
    assert_eq!(refused["error"]["code"], INVALID_REQUEST);

    let bad_base64 = json!({
        "jsonrpc": JSONRPC_VERSION,
        "method": NOTIFICATION_CHANNEL_INPUT,
        "params": {"data": "not base64!"},
    });
    client.send_raw(&bad_base64.to_string()).await;
    let refused = client.read_json().await;
    assert!(refused["id"].is_null());
    assert_eq!(refused["error"]["code"], INVALID_REQUEST);
    assert_eq!(refused["error"]["data"]["kind"], "invalid-request");

    let unknown = json!({
        "jsonrpc": JSONRPC_VERSION,
        "method": "channel.unknown",
        "params": {},
    });
    client.send_raw(&unknown.to_string()).await;
    let refused = client.read_json().await;
    assert!(refused["id"].is_null());
    assert_eq!(refused["error"]["code"], INVALID_REQUEST);

    client.send_raw("this is not JSON").await;
    let refused = client.read_json().await;
    assert!(refused["id"].is_null());
    assert_eq!(refused["error"]["code"], hand_contracts::PARSE_ERROR);

    assert_eq!(
        fake.calls(),
        vec![Call::Attach {
            dut: None,
            channel: "serial:0".to_owned(),
            tail: ChannelTail::Bytes(0),
        }],
        "rejected messages never reach the channel boundary"
    );

    let live = fake.attachment_sender(0);
    live.send(Ok(DeliveryItem::Data(b"still".to_vec())))
        .expect("a delivery");
    let data = client.read_json().await;
    assert_data(&data, "front-lock", "serial:0", b"still");

    drop(client);
    shut_down(&endpoint).await;
    task.await.expect("the daemon task").expect("a clean stop");
    let _ = std::fs::remove_dir_all(&base);
}

/// Lifecycle notices cross the attachment connection with exactly the members
/// their phase requires, and only for the attachment's own channel.
async fn lease_notices_carry_only_the_members_their_phase_requires() {
    let base = scratch("attach-lease-frames");
    let fake = FakeChannels::new(ChannelList::empty());
    fake.answer_attach("front-lock", b"");
    let (endpoint, task, _log) =
        start_daemon_channels(&base, Arc::new(hand_daemon::SystemDiscovery), fake.clone()).await;
    let mut client = Client::connect(&endpoint).await;

    let ack = call(
        &mut client,
        METHOD_CHANNEL_ATTACH,
        1,
        json!({"channel": "serial:0", "tail": "0"}),
    )
    .await;
    assert!(ack.error.is_none(), "{ack:?}");

    let live = fake.attachment_sender(0);
    live.send(Ok(lease(
        "front-lock",
        SERIAL0,
        ChannelLeasePhase::Lent {
            holder: "download".to_owned(),
        },
    )))
    .expect("a delivery");
    let lent = client.read_json().await;
    assert_lease(&lent, "front-lock", "serial:0", "lent", Some("download"));
    assert_eq!(
        lent["params"].as_object().expect("a params object").len(),
        4,
        "a lent notice adds the holder to the three common members"
    );

    live.send(Ok(lease(
        "front-lock",
        SERIAL0,
        ChannelLeasePhase::Released,
    )))
    .expect("a delivery");
    let released = client.read_json().await;
    assert_lease(&released, "front-lock", "serial:0", "released", None);
    assert_eq!(
        released["params"]
            .as_object()
            .expect("a params object")
            .len(),
        3,
        "a released notice carries no holder"
    );

    live.send(Ok(lease("front-lock", SERIAL0, ChannelLeasePhase::Resumed)))
        .expect("a delivery");
    let resumed = client.read_json().await;
    assert_lease(&resumed, "front-lock", "serial:0", "resumed", None);

    assert_eq!(
        fake.calls(),
        vec![Call::Attach {
            dut: None,
            channel: "serial:0".to_owned(),
            tail: ChannelTail::Bytes(0),
        }],
        "a lifecycle notice is not a channel call"
    );

    drop(client);
    shut_down(&endpoint).await;
    task.await.expect("the daemon task").expect("a clean stop");
    let _ = std::fs::remove_dir_all(&base);
}

/// A refused input is answered after the lease context it belongs to, so the CLI
/// never sees a pause it was told about before the notice that explains it.
async fn a_refused_input_waits_behind_the_lease_context_it_belongs_to() {
    let base = scratch("attach-lease-refusal");
    let fake = FakeChannels::new(ChannelList::empty());
    fake.answer_attach("front-lock", b"");
    let (endpoint, task, _log) =
        start_daemon_channels(&base, Arc::new(hand_daemon::SystemDiscovery), fake.clone()).await;
    let mut client = Client::connect(&endpoint).await;

    let ack = call(
        &mut client,
        METHOD_CHANNEL_ATTACH,
        1,
        json!({"channel": "serial:0", "tail": "0"}),
    )
    .await;
    assert!(ack.error.is_none(), "{ack:?}");

    fake.issue(
        0,
        lease(
            "front-lock",
            SERIAL0,
            ChannelLeasePhase::Lent {
                holder: "gate-tool".to_owned(),
            },
        ),
    );
    fake.issue(0, DeliveryItem::InputRefused);
    client.send_raw(&input_end().to_string()).await;

    let lent = client.read_json().await;
    assert_lease(&lent, "front-lock", "serial:0", "lent", Some("gate-tool"));
    let refused = client.read_json().await;
    assert_refused(&refused, "front-lock", "serial:0");
    assert!(
        client.closes_within(Duration::from_secs(5)).await,
        "the announced input ends after the queued refusal"
    );
    wait_for_dropped(&fake, 1).await;

    drop(client);
    shut_down(&endpoint).await;
    task.await.expect("the daemon task").expect("a clean stop");
    let _ = std::fs::remove_dir_all(&base);
}

/// An end of input while lent drains what was already issued and never waits for
/// the lease to end.
async fn input_end_drains_lease_notices_while_lent() {
    let base = scratch("attach-lease-eof");
    let fake = FakeChannels::new(ChannelList::empty());
    fake.answer_attach("front-lock", b"");
    let (endpoint, task, _log) =
        start_daemon_channels(&base, Arc::new(hand_daemon::SystemDiscovery), fake.clone()).await;
    let mut client = Client::connect(&endpoint).await;

    let ack = call(
        &mut client,
        METHOD_CHANNEL_ATTACH,
        1,
        json!({"channel": "serial:0", "tail": "0"}),
    )
    .await;
    assert!(ack.error.is_none(), "{ack:?}");

    fake.issue(
        0,
        lease(
            "front-lock",
            SERIAL0,
            ChannelLeasePhase::Lent {
                holder: "burn-tool".to_owned(),
            },
        ),
    );
    client.send_raw(&input_end().to_string()).await;

    let lent = client.read_json().await;
    assert_lease(&lent, "front-lock", "serial:0", "lent", Some("burn-tool"));
    assert!(
        client.closes_within(Duration::from_secs(5)).await,
        "an end of input ends the attachment without waiting for the release"
    );
    wait_for_dropped(&fake, 1).await;

    drop(client);
    shut_down(&endpoint).await;
    task.await.expect("the daemon task").expect("a clean stop");
    let _ = std::fs::remove_dir_all(&base);
}

/// A client cannot send the daemon's own lifecycle notification on its
/// attachment connection.
async fn channel_lease_from_a_client_is_refused() {
    let base = scratch("attach-lease-client");
    let fake = FakeChannels::new(ChannelList::empty());
    fake.answer_attach("front-lock", b"");
    let (endpoint, task, _log) =
        start_daemon_channels(&base, Arc::new(hand_daemon::SystemDiscovery), fake.clone()).await;
    let mut client = Client::connect(&endpoint).await;

    let ack = call(
        &mut client,
        METHOD_CHANNEL_ATTACH,
        1,
        json!({"channel": "serial:0", "tail": "0"}),
    )
    .await;
    assert!(ack.error.is_none(), "{ack:?}");

    let forged = json!({
        "jsonrpc": JSONRPC_VERSION,
        "id": 2,
        "method": NOTIFICATION_CHANNEL_LEASE,
        "params": {"dut": "front-lock", "channel": "serial:0", "phase": "lent", "holder": "me"},
    });
    client.send_raw(&forged.to_string()).await;
    let refused = client.read_json().await;
    assert_eq!(refused["id"], 2);
    assert_eq!(refused["error"]["code"], INVALID_REQUEST);
    assert_eq!(refused["error"]["data"]["kind"], "invalid-request");
    assert_eq!(
        fake.calls(),
        vec![Call::Attach {
            dut: None,
            channel: "serial:0".to_owned(),
            tail: ChannelTail::Bytes(0),
        }],
        "a forged notice changes no lease and writes no channel bytes"
    );

    drop(client);
    shut_down(&endpoint).await;
    task.await.expect("the daemon task").expect("a clean stop");
    let _ = std::fs::remove_dir_all(&base);
}

async fn slow_attachments_get_a_structured_error_and_close_only_themselves() {
    let base = scratch("attach-slow");
    let fake = FakeChannels::new(ChannelList::empty());
    fake.answer_attach("front-lock", b"");
    let (endpoint, task, _log) =
        start_daemon_channels(&base, Arc::new(hand_daemon::SystemDiscovery), fake.clone()).await;
    let mut slow = Client::connect(&endpoint).await;

    let ack = call(
        &mut slow,
        METHOD_CHANNEL_ATTACH,
        1,
        json!({"channel": "serial:0", "tail": "0"}),
    )
    .await;
    assert!(ack.error.is_none(), "{ack:?}");
    fake.attachment_sender(0)
        .send(Err(DiscoveryError {
            kind: ErrorKind::ChannelClientTooSlow,
            message: "the attachment cannot keep up".to_owned(),
            hint: None,
        }))
        .expect("a closure");

    let error = slow.read_json().await;
    assert!(error["id"].is_null());
    assert_eq!(error["error"]["code"], DOMAIN_ERROR);
    assert_eq!(error["error"]["message"], "channel client cannot keep up");
    assert_eq!(error["error"]["data"]["kind"], "channel-client-too-slow");
    assert!(slow.closes_within(Duration::from_secs(1)).await);
    wait_for_dropped(&fake, 1).await;

    let mut other = Client::connect(&endpoint).await;
    let list = other.call(METHOD_CHANNEL_LIST, 2).await;
    assert!(list.error.is_none(), "{list:?}");
    let ack = call(
        &mut other,
        METHOD_CHANNEL_ATTACH,
        3,
        json!({"channel": "serial:0", "tail": "0"}),
    )
    .await;
    assert!(ack.error.is_none(), "{ack:?}");
    fake.attachment_sender(1)
        .send(Ok(DeliveryItem::Data(b"next".to_vec())))
        .expect("a delivery");
    let data = other.read_json().await;
    assert_data(&data, "front-lock", "serial:0", b"next");

    let mut ended = Client::connect(&endpoint).await;
    let ack = call(
        &mut ended,
        METHOD_CHANNEL_ATTACH,
        4,
        json!({"channel": "serial:0", "tail": "0"}),
    )
    .await;
    assert!(ack.error.is_none(), "{ack:?}");
    fake.attachment_sender(2)
        .send(Err(DiscoveryError {
            kind: ErrorKind::ChannelOffline,
            message: "the channel binding ended, so the attachment is closed".to_owned(),
            hint: None,
        }))
        .expect("a closure");
    let error = ended.read_json().await;
    assert!(error["id"].is_null());
    assert_eq!(error["error"]["code"], DOMAIN_ERROR);
    assert_eq!(error["error"]["data"]["kind"], "channel-offline");
    assert_eq!(
        error["error"]["data"]["message"],
        "the channel binding ended, so the attachment is closed"
    );
    assert!(ended.closes_within(Duration::from_secs(1)).await);
    wait_for_dropped(&fake, 2).await;

    drop(other);
    shut_down(&endpoint).await;
    task.await.expect("the daemon task").expect("a clean stop");
    let _ = std::fs::remove_dir_all(&base);
}

async fn closing_an_attachment_connection_detaches_only_its_owner() {
    let base = scratch("attach-detach");
    let fake = FakeChannels::new(ChannelList::empty());
    fake.answer_attach("front-lock", b"");
    let (endpoint, task, _log) =
        start_daemon_channels(&base, Arc::new(hand_daemon::SystemDiscovery), fake.clone()).await;

    let mut first = Client::connect(&endpoint).await;
    let ack = call(
        &mut first,
        METHOD_CHANNEL_ATTACH,
        1,
        json!({"channel": "serial:0", "tail": "0"}),
    )
    .await;
    assert!(ack.error.is_none(), "{ack:?}");
    drop(first);
    wait_for_dropped(&fake, 1).await;

    let mut second = Client::connect(&endpoint).await;
    let list = second.call(METHOD_CHANNEL_LIST, 2).await;
    assert!(list.error.is_none(), "the daemon keeps serving: {list:?}");
    let ack = call(
        &mut second,
        METHOD_CHANNEL_ATTACH,
        3,
        json!({"channel": "serial:0", "tail": "0"}),
    )
    .await;
    assert!(ack.error.is_none(), "{ack:?}");
    fake.attachment_sender(1)
        .send(Ok(DeliveryItem::Data(b"alive".to_vec())))
        .expect("a delivery");
    let data = second.read_json().await;
    assert_data(&data, "front-lock", "serial:0", b"alive");
    assert_eq!(fake.dropped_attachments(), 1);

    drop(second);
    shut_down(&endpoint).await;
    task.await.expect("the daemon task").expect("a clean stop");
    let _ = std::fs::remove_dir_all(&base);
}

async fn failed_attach_leaves_the_connection_in_ordinary_mode() {
    let base = scratch("attach-failure");
    let fake = FakeChannels::new(ChannelList::empty());
    let (endpoint, task, _log) =
        start_daemon_channels(&base, Arc::new(hand_daemon::SystemDiscovery), fake.clone()).await;
    let mut client = Client::connect(&endpoint).await;

    let malformed = call(
        &mut client,
        METHOD_CHANNEL_ATTACH,
        1,
        json!({"channel": "serial:0", "tail": "4x"}),
    )
    .await;
    assert_eq!(malformed.error.expect("an error").code, INVALID_REQUEST);

    fake.fail_with(
        ErrorKind::ChannelAttributionAmbiguous,
        "two boards are online",
    );
    let refused = call(
        &mut client,
        METHOD_CHANNEL_ATTACH,
        2,
        json!({"channel": "serial:0", "tail": "0"}),
    )
    .await;
    let error = refused.error.expect("an error");
    assert_eq!(error.code, DOMAIN_ERROR);
    assert_eq!(
        error.data.expect("a payload").kind.as_str(),
        "channel-attribution-ambiguous"
    );

    let status = client.call(METHOD_DAEMON_STATUS, 3).await;
    assert!(status.error.is_none(), "{status:?}");
    assert_eq!(status.result.expect("a status")["running"], true);

    fake.clear_failure();
    fake.answer_attach("front-lock", b"");
    let ack = call(
        &mut client,
        METHOD_CHANNEL_ATTACH,
        4,
        json!({"channel": "serial:0", "tail": "0"}),
    )
    .await;
    assert!(ack.error.is_none(), "{ack:?}");
    fake.attachment_sender(0)
        .send(Ok(DeliveryItem::Data(b"ok".to_vec())))
        .expect("a delivery");
    let data = client.read_json().await;
    assert_data(&data, "front-lock", "serial:0", b"ok");

    drop(client);
    shut_down(&endpoint).await;
    task.await.expect("the daemon task").expect("a clean stop");
    let _ = std::fs::remove_dir_all(&base);
}

async fn concurrent_attachments_receive_data_and_write_independently() {
    let base = scratch("attach-concurrent");
    let fake = FakeChannels::new(ChannelList::empty());
    fake.answer_attach("front-lock", b"");
    let (endpoint, task, _log) =
        start_daemon_channels(&base, Arc::new(hand_daemon::SystemDiscovery), fake.clone()).await;
    let mut first = Client::connect(&endpoint).await;
    let mut second = Client::connect(&endpoint).await;
    for (client, id) in [(&mut first, 1), (&mut second, 2)] {
        let ack = call(
            client,
            METHOD_CHANNEL_ATTACH,
            id,
            json!({"channel": "serial:0", "tail": "0"}),
        )
        .await;
        assert!(ack.error.is_none(), "{ack:?}");
    }

    let one = fake.attachment_sender(0);
    let two = fake.attachment_sender(1);
    one.send(Ok(DeliveryItem::Data(b"same".to_vec())))
        .expect("a delivery");
    two.send(Ok(DeliveryItem::Data(b"same".to_vec())))
        .expect("a delivery");
    assert_data(&first.read_json().await, "front-lock", "serial:0", b"same");
    assert_data(&second.read_json().await, "front-lock", "serial:0", b"same");

    let input = json!({
        "jsonrpc": JSONRPC_VERSION,
        "method": NOTIFICATION_CHANNEL_INPUT,
        "params": {"data": ChannelData::from_bytes(b"one").as_str()},
    });
    first.send_raw(&input.to_string()).await;
    wait_for_calls(&fake, |calls| {
        calls
            .iter()
            .any(|call| matches!(call, Call::Input { data, .. } if data == &b"one".to_vec()))
    })
    .await;

    one.send(Ok(DeliveryItem::Data(b"later".to_vec())))
        .expect("a delivery");
    two.send(Ok(DeliveryItem::Data(b"later".to_vec())))
        .expect("a delivery");
    assert_data(&first.read_json().await, "front-lock", "serial:0", b"later");
    assert_data(
        &second.read_json().await,
        "front-lock",
        "serial:0",
        b"later",
    );
    assert_eq!(
        fake.calls()
            .iter()
            .filter(|call| matches!(call, Call::Input { .. }))
            .count(),
        1,
        "only the first attachment's input reached the channel"
    );

    drop(first);
    drop(second);
    shut_down(&endpoint).await;
    task.await.expect("the daemon task").expect("a clean stop");
    let _ = std::fs::remove_dir_all(&base);
}

const ROUND_TRIP_PORTS: [&str; 4] = [
    "/dev/hand-serve-round-trip-0",
    "/dev/hand-serve-round-trip-1",
    "/dev/hand-serve-round-trip-2",
    "/dev/hand-serve-round-trip-3",
];

const ROUND_TRIP_DUT_PORT: &str = "/dev/hand-serve-round-trip-dut";

const ROUND_TRIP_INTERFACES: [u8; 4] = [0, 2, 4, 6];

fn round_trip_ports(hw_id: &str) -> Vec<serialport::SerialPortInfo> {
    let mut ports = vec![serialport::SerialPortInfo {
        port_name: "/dev/hand-serve-round-trip-control".to_owned(),
        port_type: serialport::SerialPortType::UsbPort(serialport::UsbPortInfo {
            vid: hand_daemon::HAND_VID,
            pid: hand_daemon::HAND_PID,
            serial_number: Some(hw_id.to_owned()),
            manufacturer: Some("Raspberry Pi".to_owned()),
            product: Some("HANDPoly".to_owned()),
            location: None,
            interface: Some(hand_daemon::CONTROL_INTERFACE),
        }),
    }];
    for (index, port) in ROUND_TRIP_PORTS.iter().enumerate() {
        ports.push(serialport::SerialPortInfo {
            port_name: (*port).to_owned(),
            port_type: serialport::SerialPortType::UsbPort(serialport::UsbPortInfo {
                vid: 0x9876,
                pid: 0x5432,
                serial_number: Some("0123456789".to_owned()),
                manufacturer: Some("Test Bridge".to_owned()),
                product: Some("USB Quad Serial".to_owned()),
                location: None,
                interface: Some(ROUND_TRIP_INTERFACES[index]),
            }),
        });
    }
    ports.push(serialport::SerialPortInfo {
        port_name: ROUND_TRIP_DUT_PORT.to_owned(),
        port_type: serialport::SerialPortType::UsbPort(serialport::UsbPortInfo {
            vid: hand_daemon::HAND_VID,
            pid: hand_daemon::HAND_PID,
            serial_number: Some(hw_id.to_owned()),
            manufacturer: Some("Raspberry Pi".to_owned()),
            product: Some("HANDPoly".to_owned()),
            location: None,
            interface: Some(6),
        }),
    });
    ports
}

struct RoundTripWorld {
    ports: Mutex<Vec<serialport::SerialPortInfo>>,
}

impl hand_daemon::PortEnumerator for RoundTripWorld {
    fn snapshot(&self) -> Result<Vec<serialport::SerialPortInfo>, serialport::Error> {
        Ok(self.ports.lock().expect("the fake ports").clone())
    }
}

#[derive(Default)]
struct RoundTripBackends {
    opened: Mutex<Vec<(String, hand_daemon::SerialSettings)>>,
}

impl RoundTripBackends {
    fn last_baud(&self, port: &str) -> Option<u32> {
        self.opened
            .lock()
            .expect("the recorded opens")
            .iter()
            .rev()
            .find(|(opened, _)| opened == port)
            .map(|(_, settings)| settings.baud_rate)
    }
}

impl hand_daemon::SerialBackendFactory for RoundTripBackends {
    fn open(
        &self,
        port: &str,
        settings: &hand_daemon::SerialSettings,
    ) -> Result<Box<dyn hand_daemon::SerialBackend>, String> {
        self.opened
            .lock()
            .expect("the recorded opens")
            .push((port.to_owned(), *settings));
        Ok(Box::new(IdlePort))
    }
}

struct IdlePort;

impl hand_daemon::SerialBackend for IdlePort {
    fn read(&mut self, _buffer: &mut [u8]) -> std::io::Result<usize> {
        std::thread::sleep(Duration::from_millis(5));
        Ok(0)
    }

    fn write_all(&mut self, _bytes: &[u8]) -> std::io::Result<()> {
        Ok(())
    }
}

async fn wait_for_baud(backends: &RoundTripBackends, port: &str, baud: u32) {
    let deadline = tokio::time::Instant::now() + Duration::from_secs(2);
    while backends.last_baud(port) != Some(baud) {
        assert!(
            tokio::time::Instant::now() < deadline,
            "port {port} was never opened at {baud}: {:?}",
            backends.opened.lock().expect("the recorded opens")
        );
        tokio::time::sleep(Duration::from_millis(5)).await;
    }
}

struct PackageFactory {
    bytes: Arc<Mutex<Vec<u8>>>,
    gets: Arc<AtomicUsize>,
    describes: Arc<AtomicUsize>,
    describe_result: Arc<Mutex<Result<hand_control_link::message::DescribeResult, DescribeError>>>,
}

impl PackageFactory {
    fn with_bytes(bytes: &[u8]) -> Arc<Self> {
        Self::with_bytes_and_describe(bytes, Ok(five_channel_describe()))
    }

    fn with_bytes_and_describe(
        bytes: &[u8],
        describe_result: Result<hand_control_link::message::DescribeResult, DescribeError>,
    ) -> Arc<Self> {
        Arc::new(Self {
            bytes: Arc::new(Mutex::new(bytes.to_vec())),
            gets: Arc::new(AtomicUsize::new(0)),
            describes: Arc::new(AtomicUsize::new(0)),
            describe_result: Arc::new(Mutex::new(describe_result)),
        })
    }

    fn gets(&self) -> usize {
        self.gets.load(Ordering::SeqCst)
    }

    fn describes(&self) -> usize {
        self.describes.load(Ordering::SeqCst)
    }
}

impl hand_daemon::ControlBackendFactory for PackageFactory {
    fn open(
        &self,
        _port: &str,
        _sink: std::sync::Arc<dyn hand_control_link::link::StreamSink>,
    ) -> Result<Box<dyn hand_daemon::ControlBackend>, String> {
        Ok(Box::new(PackagePort {
            bytes: Arc::clone(&self.bytes),
            gets: Arc::clone(&self.gets),
            describes: Arc::clone(&self.describes),
            describe_result: Arc::clone(&self.describe_result),
        }))
    }
}

struct PackagePort {
    bytes: Arc<Mutex<Vec<u8>>>,
    gets: Arc<AtomicUsize>,
    describes: Arc<AtomicUsize>,
    describe_result: Arc<Mutex<Result<hand_control_link::message::DescribeResult, DescribeError>>>,
}

fn five_channel_describe() -> hand_control_link::message::DescribeResult {
    use hand_control_link::message::{
        ChannelDeclaration, DescribeResult, Endpoint, EndpointDevice, Transport,
    };
    DescribeResult {
        refused: Vec::new(),
        board: "hand_rp2354b".to_owned(),
        channels: ROUND_TRIP_INTERFACES
            .iter()
            .enumerate()
            .map(|(index, interface)| ChannelDeclaration {
                channel: format!("serial:{index}"),
                transport: Transport::Uart,
                endpoint: Endpoint::Usb {
                    device: EndpointDevice::Attached,
                    interface: *interface,
                    vid: Some(0x9876),
                    pid: Some(0x5432),
                    serial: None,
                },
            })
            .chain(std::iter::once(ChannelDeclaration {
                channel: "swd:0".to_owned(),
                transport: Transport::Uart,
                endpoint: Endpoint::Usb {
                    device: EndpointDevice::Board,
                    interface: 6,
                    vid: None,
                    pid: None,
                    serial: None,
                },
            }))
            .collect(),
    }
}

impl hand_daemon::ControlBackend for PackagePort {
    fn ping(&mut self) -> Result<hand_daemon::PingReading, String> {
        Ok(hand_daemon::PingReading {
            protocol: 0,
            firmware: "package-test".to_owned(),
            uptime: 0,
            heartbeat: 0,
        })
    }

    fn describe(&mut self) -> Result<hand_control_link::message::DescribeResult, DescribeError> {
        self.describes.fetch_add(1, Ordering::SeqCst);
        self.describe_result
            .lock()
            .expect("describe result")
            .clone()
    }

    fn put_file(&mut self, _path: &str, _data: &[u8]) -> Result<(), String> {
        Ok(())
    }

    fn get_file(&mut self, path: &str) -> Result<Vec<u8>, hand_daemon::ReadError> {
        if path != hand_daemon::PACKAGE_PATH {
            return Err(hand_daemon::ReadError::board(
                "path-unknown",
                format!("{path} is not published"),
            ));
        }
        self.gets.fetch_add(1, Ordering::SeqCst);
        Ok(self.bytes.lock().expect("the package bytes").clone())
    }

    fn stream_open(
        &mut self,
        _stream: u16,
    ) -> Result<hand_control_link::message::StreamOpenResult, String> {
        Err("not scripted".to_owned())
    }

    fn stream_close(&mut self, _stream: u16) -> Result<(), String> {
        Err("not scripted".to_owned())
    }

    fn stream_configure(
        &mut self,
        _stream: u16,
        _settings: &hand_control_link::message::UartSettings,
    ) -> Result<(), String> {
        Err("not scripted".to_owned())
    }

    fn stream_write(&mut self, _stream: u16, _data: &[u8]) -> Result<u32, String> {
        Err("not scripted".to_owned())
    }

    fn idle(&mut self, _bound: std::time::Duration) -> Result<(), String> {
        Ok(())
    }
}

struct PackageBench {
    bench: Mutex<hand_daemon::Bench>,
    reads: AtomicUsize,
}

impl PackageBench {
    fn new(hw_id: &str, control_port: &str) -> Arc<Self> {
        let mut bench = hand_daemon::Bench::default();
        bench.boards.push(hand_daemon::Board {
            hw_id: hw_id.to_owned(),
            control_port: control_port.to_owned(),
            model: None,
        });
        Arc::new(Self {
            bench: Mutex::new(bench),
            reads: AtomicUsize::new(0),
        })
    }
}

impl hand_daemon::BenchSource for PackageBench {
    fn bench(&self) -> Result<hand_daemon::Bench, DiscoveryError> {
        self.reads.fetch_add(1, Ordering::SeqCst);
        Ok(self.bench.lock().expect("the bench").clone())
    }
}

async fn wait_for_model(control: &hand_daemon::Control, model: &str) {
    let deadline = tokio::time::Instant::now() + Duration::from_secs(2);
    loop {
        let named = control
            .bench()
            .expect("a bench read")
            .boards
            .first()
            .and_then(|board| board.model.as_deref())
            == Some(model);
        if named {
            return;
        }
        assert!(
            tokio::time::Instant::now() < deadline,
            "the cache never held a valid package for {model}"
        );
        tokio::time::sleep(Duration::from_millis(5)).await;
    }
}

const PACKAGE_CONTROL_PORT: &str = "/dev/hand-serve-round-trip-control";

#[allow(clippy::type_complexity)]
async fn serve_package_round_trip(
    base: &std::path::Path,
    control: Arc<hand_daemon::Control>,
) -> (
    hand_daemon::Endpoint,
    tokio::task::JoinHandle<std::io::Result<()>>,
    Arc<RoundTripBackends>,
    hand_daemon::Background,
) {
    let backends = Arc::new(RoundTripBackends::default());
    let manager = hand_daemon::ChannelManager::new(
        Arc::new(RoundTripWorld {
            ports: Mutex::new(round_trip_ports(HW_ID)),
        }),
        Arc::clone(&control) as Arc<dyn hand_daemon::PackageSource>,
        Arc::clone(&backends) as Arc<dyn hand_daemon::SerialBackendFactory>,
    )
    .with_descriptions(Arc::clone(&control) as Arc<dyn hand_daemon::DescriptionSource>);
    let log = base.join("daemon.log");
    let diagnostics = hand_daemon::Diagnostics::file(&log).expect("a log file");
    let manager = Arc::new(manager.with_diagnostics(diagnostics.clone()));
    let background = Arc::clone(&manager)
        .spawn_background(Duration::from_millis(20))
        .await;
    let endpoint = hand_daemon::Endpoint::in_dir(base).expect("an endpoint");
    let guard =
        match hand_daemon::claim_with(&endpoint, &base.join("daemon.lock")).expect("a claim") {
            hand_daemon::Claimed::Acquired(guard) => guard,
            hand_daemon::Claimed::AlreadyRunning => panic!("a fresh endpoint must not be claimed"),
        };
    let task = tokio::spawn(hand_daemon::serve_control_warming_with(
        guard,
        diagnostics,
        Arc::new(hand_daemon::SystemDiscovery),
        manager,
        control,
        Duration::from_millis(20),
    ));
    (endpoint, task, backends, background)
}

async fn list_wire(client: &mut Client, id: i64) -> Value {
    let response = client.call(METHOD_CHANNEL_LIST, id).await;
    response.result.expect("a list result")
}

async fn wait_for_capturing(client: &mut Client, id: i64) -> ChannelList {
    let deadline = tokio::time::Instant::now() + Duration::from_secs(2);
    loop {
        let result = list_wire(client, id).await;
        assert_eq!(
            result.as_object().expect("a list object").len(),
            1,
            "the list answers only channels, no warning member: {result}"
        );
        let list: ChannelList = serde_json::from_value(result).expect("a list");
        if list
            .channels
            .iter()
            .all(|channel| channel.state == ChannelState::Capturing)
        {
            return list;
        }
        assert!(
            tokio::time::Instant::now() < deadline,
            "the channels never captured: {list:?}"
        );
        tokio::time::sleep(Duration::from_millis(5)).await;
    }
}

/// A valid package's aliases and line settings apply at bind: the board binds
/// under its model, the document's alias reaches the rows, and its baud rate
/// reaches the port - all without any `warning` member on the wire.
async fn a_valid_package_applies_its_entries_at_bind() {
    let manifest = concat!(
        r#"{"model":"front-lock","script":"actions.py","channels":["#,
        r#"{"alias":"burn","channel":"serial:0","baud_rate":9600}]}"#
    );
    let factory = PackageFactory::with_bytes(&package(&[
        (
            hand_daemon::plugin_package::MANIFEST_TYPE,
            manifest.as_bytes(),
        ),
        (hand_daemon::plugin_package::SCRIPT_TYPE, b"print(1)\n"),
        (hand_daemon::plugin_package::CHANNELS_TYPE, b"\x80"),
    ]));
    let control = Arc::new(hand_daemon::Control::with(
        Arc::clone(&factory) as Arc<dyn hand_daemon::ControlBackendFactory>,
        PackageBench::new(HW_ID, PACKAGE_CONTROL_PORT) as Arc<dyn hand_daemon::BenchSource>,
    ));

    let base = scratch("package-bind-valid");
    let (endpoint, task, backends, background) =
        serve_package_round_trip(&base, control.clone()).await;
    let mut client = Client::connect(&endpoint).await;

    wait_for_model(&control, "front-lock").await;
    let list = wait_for_capturing(&mut client, 1).await;
    assert_eq!(list.channels.len(), 5);
    assert_eq!(list.channels[0].dut, "front-lock");
    assert_eq!(list.channels[0].alias.as_deref(), Some("burn"));
    assert_eq!(list.channels[4].channel, SWD0);
    wait_for_baud(&backends, ROUND_TRIP_PORTS[0], 9600).await;

    drop(client);
    shut_down(&endpoint).await;
    task.await.expect("the daemon task").expect("a clean stop");
    background.abort();
}

/// A board whose package fails to validate binds four channels at the defaults
/// and answers under its `hw_id`, with no `warning` member and no refusal: the
/// board stays usable.
async fn an_invalid_package_binds_the_defaults_without_a_warning() {
    let factory = PackageFactory::with_bytes(b"this is not a package\n");
    let control = Arc::new(hand_daemon::Control::with(
        Arc::clone(&factory) as Arc<dyn hand_daemon::ControlBackendFactory>,
        PackageBench::new(HW_ID, PACKAGE_CONTROL_PORT) as Arc<dyn hand_daemon::BenchSource>,
    ));

    let base = scratch("package-bind-invalid");
    let (endpoint, task, backends, background) =
        serve_package_round_trip(&base, control.clone()).await;
    let mut client = Client::connect(&endpoint).await;

    let deadline = tokio::time::Instant::now() + Duration::from_secs(2);
    while factory.gets() == 0 {
        assert!(
            tokio::time::Instant::now() < deadline,
            "the sweep never read the package"
        );
        tokio::time::sleep(Duration::from_millis(5)).await;
    }
    tokio::time::sleep(Duration::from_millis(100)).await;

    let list = wait_for_capturing(&mut client, 1).await;
    assert_eq!(
        list.channels.len(),
        5,
        "the defaults bind every canonical port"
    );
    for channel in &list.channels {
        assert_eq!(channel.dut, HW_ID, "no model names the board");
        assert_eq!(channel.alias, None, "the defaults carry no alias");
    }
    wait_for_baud(&backends, ROUND_TRIP_PORTS[0], 115_200).await;

    drop(client);
    shut_down(&endpoint).await;
    task.await.expect("the daemon task").expect("a clean stop");
    background.abort();
}

/// `channel list` returns the eight-field rows in locator order, and an empty list is
/// a success carrying only `channels`.
#[tokio::test]
async fn list_returns_locator_ordered_rows() {
    case_local(
        "the eight-field rows in locator order",
        list_returns_the_five_field_rows_in_locator_order(),
    )
    .await;
    case_local(
        "an empty list",
        empty_list_is_a_success_with_only_a_channels_member(),
    )
    .await;
}

/// `channel read` forwards the alias and tail and answers canonical base64, while
/// malformed parameters never reach the channel boundary.
#[tokio::test]
async fn read_forwards_and_malformed_parameters_stop_before_the_boundary() {
    case_local(
        "the alias, the tail and canonical base64",
        read_forwards_the_alias_and_tail_and_returns_canonical_base64(),
    )
    .await;
    case_local(
        "malformed parameters",
        malformed_parameters_are_invalid_requests_without_a_channel_call(),
    )
    .await;
}

/// `channel send` forwards decoded bytes with the line-ending flag, and refuses
/// invalid base64 before the boundary.
#[tokio::test]
async fn send_forwards_decoded_bytes_and_refuses_invalid_base64() {
    case_local(
        "decoded bytes and the line-ending flag",
        send_forwards_decoded_bytes_and_the_line_ending_flag(),
    )
    .await;
    case_local(
        "invalid base64",
        send_rejects_invalid_base64_before_the_channel_boundary(),
    )
    .await;
}

/// Channel-domain failures answer `-32000` with their own error kind.
#[tokio::test]
async fn channel_domain_failures_use_minus_32000() {
    case_local(
        "the channel domain",
        channel_domain_failures_use_minus_32000_and_their_error_kind(),
    )
    .await;
}

/// An attach acknowledges, replays and then streams live in order.
#[tokio::test]
async fn attach_acknowledges_replays_and_streams_live() {
    case_local(
        "acknowledge, replay, live",
        attach_acknowledges_then_replays_then_streams_live_in_order(),
    )
    .await;
}

/// Attachment input writes raw bytes, and `input.end` drains what is queued before
/// the close while a bare connection end delivers nothing.
#[tokio::test]
async fn attachment_input_writes_raw_bytes_and_input_end_drains() {
    case_local(
        "raw bytes without a line ending",
        attachment_input_writes_raw_bytes_without_a_line_ending(),
    )
    .await;
    case_local(
        "input end drains queued bytes",
        input_end_drains_queued_bytes_before_the_close(),
    )
    .await;
    case_local(
        "a connection end without input end",
        connection_end_without_input_end_delivers_nothing(),
    )
    .await;
}

/// Input after `input.end` is refused, `input.end` is not starved by a writing
/// client, and split input survives live delivery winning the select.
#[tokio::test]
async fn channel_input_respects_input_end() {
    case_local(
        "input after input end",
        channel_input_after_input_end_is_refused(),
    )
    .await;
    case_local(
        "input end is not starved",
        input_end_is_not_starved_by_a_writing_client(),
    )
    .await;
    case_local(
        "split input across a winning select",
        split_channel_input_survives_live_delivery_winning_the_select(),
    )
    .await;
}

/// A live alias rename updates data while input keeps the stable identity, and a
/// dedicated connection refuses other requests and malformed input.
#[tokio::test]
async fn live_rename_updates_data_and_dedicated_connections_stay_dedicated() {
    case_local(
        "a live alias rename",
        live_alias_rename_updates_data_and_input_keeps_the_stable_identity(),
    )
    .await;
    case_local(
        "a dedicated connection",
        dedicated_connections_reject_other_requests_and_malformed_input(),
    )
    .await;
}

/// Lifecycle notices carry exactly their phase members, an input refusal follows
/// the pause it belongs to, an end of input drains them while lent, and a client
/// cannot forge a notice.
#[tokio::test]
async fn lease_notices_are_exact_ordered_and_not_client_writable() {
    case_local(
        "exact phase members",
        lease_notices_carry_only_the_members_their_phase_requires(),
    )
    .await;
    case_local(
        "a refusal behind its pause",
        a_refused_input_waits_behind_the_lease_context_it_belongs_to(),
    )
    .await;
    case_local(
        "input end drains a lease notice",
        input_end_drains_lease_notices_while_lent(),
    )
    .await;
    case_local(
        "a client-forged notice",
        channel_lease_from_a_client_is_refused(),
    )
    .await;
}

/// A slow attachment gets a structured error and closes only itself, a closing
/// connection detaches only its owner, and a failed attach leaves the connection in
/// ordinary mode.
#[tokio::test]
async fn slow_and_failed_attachments_close_only_themselves() {
    case_local(
        "a slow attachment",
        slow_attachments_get_a_structured_error_and_close_only_themselves(),
    )
    .await;
    case_local(
        "a closing attachment connection",
        closing_an_attachment_connection_detaches_only_its_owner(),
    )
    .await;
    case_local(
        "a failed attach",
        failed_attach_leaves_the_connection_in_ordinary_mode(),
    )
    .await;
}

/// Concurrent attachments receive data and write independently.
#[tokio::test]
async fn concurrent_attachments_are_independent() {
    case_local(
        "concurrent attachments",
        concurrent_attachments_receive_data_and_write_independently(),
    )
    .await;
}

/// The manager binds a board's channels from the shared control cache alone:
/// a valid package's entries apply at bind, and an invalid package binds the
/// defaults under the `hw_id` - both with no `warning` member on the wire.
#[tokio::test]
async fn the_package_cache_binds_the_channels() {
    case_local(
        "a valid package applies its entries at bind",
        a_valid_package_applies_its_entries_at_bind(),
    )
    .await;
    case_local(
        "an invalid package binds the defaults without a warning",
        an_invalid_package_binds_the_defaults_without_a_warning(),
    )
    .await;
}

/// A one-channel board declaring only `swd:0` lists only `swd:0`, ignores any
/// enumerated bridge, and refuses foreign or malformed locators naming `swd:0`.
async fn a_swd_only_board_lists_only_swd0_and_refuses_foreign_locators() {
    use hand_control_link::message::{
        ChannelDeclaration, DescribeResult, Endpoint, EndpointDevice, Transport,
    };
    let factory = PackageFactory::with_bytes_and_describe(
        b"this is not a package\n",
        Ok(DescribeResult {
            refused: Vec::new(),
            board: "mcu_only".to_owned(),
            channels: vec![ChannelDeclaration {
                channel: "swd:0".to_owned(),
                transport: Transport::Uart,
                endpoint: Endpoint::Usb {
                    device: EndpointDevice::Board,
                    interface: 6,
                    vid: None,
                    pid: None,
                    serial: None,
                },
            }],
        }),
    );
    let control = Arc::new(hand_daemon::Control::with(
        Arc::clone(&factory) as Arc<dyn hand_daemon::ControlBackendFactory>,
        PackageBench::new(HW_ID, PACKAGE_CONTROL_PORT) as Arc<dyn hand_daemon::BenchSource>,
    ));

    let base = scratch("swd-only-serve");
    let (endpoint, task, _backends, background) = serve_package_round_trip(&base, control).await;
    let mut client = Client::connect(&endpoint).await;

    let list = wait_for_capturing(&mut client, 1).await;
    assert_eq!(list.channels.len(), 1);
    assert_eq!(list.channels[0].channel, SWD0);
    assert_eq!(list.channels[0].state, ChannelState::Capturing);

    for (id, requested) in [(2, "serial:0"), (3, "burn"), (4, "serial:00")] {
        let response = client
            .call_with(
                METHOD_CHANNEL_READ,
                json!({ "channel": requested, "tail": "all" }),
                id,
            )
            .await;
        let error = response.error.expect("foreign or malformed locator fails");
        let data = error.data.expect("domain payload");
        assert_eq!(
            data.kind,
            ErrorKind::ChannelNotFound,
            "{requested}: {data:?}"
        );
        assert!(
            data.message.contains("swd:0"),
            "{requested}: expected declared locator swd:0 in {}",
            data.message
        );
    }

    drop(client);
    shut_down(&endpoint).await;
    task.await.expect("the daemon task").expect("a clean stop");
    background.abort();
}

/// `board.describe` refusals over the real control session and JSON-RPC serve
/// loop: `unsupported-method` names the firmware upgrade, while silence, any
/// other wire error, and a non-description answer name the connection and board
/// state.
async fn description_refusals_over_wire() {
    for (name, refusal, expected) in [
        (
            "unsupported-describe-serve",
            DescribeError::board(
                hand_control_link::message::ErrorKind::UnsupportedMethod,
                "unsupported-method: method: unsupported",
            ),
            format!(
                "board {HW_ID} firmware does not support channel description and needs \
                 upgrading: unsupported-method: method: unsupported"
            ),
        ),
        (
            "silent-describe-serve",
            DescribeError::transport("no response within 50 ms"),
            format!(
                "board {HW_ID} description could not be obtained: no response within 50 ms; check \
                 the connection and the board state"
            ),
        ),
        (
            "other-error-describe-serve",
            DescribeError::board(
                hand_control_link::message::ErrorKind::InvalidParams,
                "invalid-params: params: expected a map",
            ),
            format!(
                "board {HW_ID} description could not be obtained: invalid-params: params: \
                 expected a map; check the connection and the board state"
            ),
        ),
        (
            "non-description-serve",
            DescribeError::transport(
                "board reply: board.describe: expected a map without unsupported-method",
            ),
            format!(
                "board {HW_ID} description could not be obtained: board reply: board.describe: \
                 expected a map without unsupported-method; check the connection and the board \
                 state"
            ),
        ),
    ] {
        let factory =
            PackageFactory::with_bytes_and_describe(b"this is not a package\n", Err(refusal));
        let control = Arc::new(hand_daemon::Control::with(
            Arc::clone(&factory) as Arc<dyn hand_daemon::ControlBackendFactory>,
            PackageBench::new(HW_ID, PACKAGE_CONTROL_PORT) as Arc<dyn hand_daemon::BenchSource>,
        ));

        let base = scratch(name);
        let (endpoint, task, _backends, background) =
            serve_package_round_trip(&base, control).await;
        let mut client = Client::connect(&endpoint).await;

        let response = client.call(METHOD_CHANNEL_LIST, 1).await;
        let error = response.error.expect("a describe refusal fails list");
        let data = error.data.expect("domain payload");
        assert_eq!(
            data.kind,
            ErrorKind::ChannelAttributionAmbiguous,
            "{name}: {data:?}"
        );
        assert_eq!(data.message, expected, "{name}");
        assert_eq!(factory.describes(), 1, "{name}");

        drop(client);
        shut_down(&endpoint).await;
        task.await.expect("the daemon task").expect("a clean stop");
        background.abort();
    }
}

/// Two distinct enumerated HAND boards short-circuit as
/// `channel-attribution-ambiguous` with zero `board.describe` requests sent.
async fn two_hand_boards_short_circuit_with_zero_describes_over_wire() {
    let factory = PackageFactory::with_bytes(b"this is not a package\n");
    let control = Arc::new(hand_daemon::Control::with(
        Arc::clone(&factory) as Arc<dyn hand_daemon::ControlBackendFactory>,
        PackageBench::new(HW_ID, PACKAGE_CONTROL_PORT) as Arc<dyn hand_daemon::BenchSource>,
    ));

    let mut ports = round_trip_ports(HW_ID);
    ports.push(serialport::SerialPortInfo {
        port_name: "/dev/hand-serve-second-board-control".to_owned(),
        port_type: serialport::SerialPortType::UsbPort(serialport::UsbPortInfo {
            vid: hand_daemon::HAND_VID,
            pid: hand_daemon::HAND_PID,
            serial_number: Some("1111111111111111".to_owned()),
            manufacturer: Some("Raspberry Pi".to_owned()),
            product: Some("HANDPoly".to_owned()),
            location: None,
            interface: Some(hand_daemon::CONTROL_INTERFACE),
        }),
    });

    let base = scratch("two-boards-serve");
    let backends = Arc::new(RoundTripBackends::default());
    let manager = hand_daemon::ChannelManager::new(
        Arc::new(RoundTripWorld {
            ports: Mutex::new(ports),
        }),
        Arc::clone(&control) as Arc<dyn hand_daemon::PackageSource>,
        Arc::clone(&backends) as Arc<dyn hand_daemon::SerialBackendFactory>,
    )
    .with_descriptions(Arc::clone(&control) as Arc<dyn hand_daemon::DescriptionSource>);
    let log = base.join("daemon.log");
    let diagnostics = hand_daemon::Diagnostics::file(&log).expect("a log file");
    let manager = Arc::new(manager.with_diagnostics(diagnostics.clone()));
    let background = Arc::clone(&manager)
        .spawn_background(Duration::from_millis(20))
        .await;
    let endpoint = hand_daemon::Endpoint::in_dir(&base).expect("an endpoint");
    let guard =
        match hand_daemon::claim_with(&endpoint, &base.join("daemon.lock")).expect("a claim") {
            hand_daemon::Claimed::Acquired(guard) => guard,
            hand_daemon::Claimed::AlreadyRunning => panic!("a fresh endpoint must not be claimed"),
        };
    let task = tokio::spawn(hand_daemon::serve_control_warming_with(
        guard,
        diagnostics,
        Arc::new(hand_daemon::SystemDiscovery),
        manager,
        control,
        Duration::from_millis(20),
    ));
    let mut client = Client::connect(&endpoint).await;

    let response = client.call(METHOD_CHANNEL_LIST, 1).await;
    let error = response.error.expect("two HAND boards fail channel.list");
    let data = error.data.expect("domain payload");
    assert_eq!(
        data.kind,
        ErrorKind::ChannelAttributionAmbiguous,
        "{data:?}"
    );
    assert_eq!(
        factory.describes(),
        0,
        "two distinct HAND boards must send zero board.describe requests"
    );

    drop(client);
    shut_down(&endpoint).await;
    task.await.expect("the daemon task").expect("a clean stop");
    background.abort();
}

/// `board.describe` wire rules over the real control session and JSON-RPC serve
/// loop: single-channel board, `unsupported-method` refusal, and multi-board
/// short-circuit with zero describe requests.
#[tokio::test]
async fn board_describe_binds_declared_channels_and_refuses_untrusted_or_multi_board() {
    case_local(
        "swd-only board lists swd:0 alone and refuses foreign or malformed locators",
        a_swd_only_board_lists_only_swd0_and_refuses_foreign_locators(),
    )
    .await;
    case_local(
        "description refusals fail as ambiguous with upgrade or connection guidance",
        description_refusals_over_wire(),
    )
    .await;
    case_local(
        "two HAND boards short-circuit with zero describes",
        two_hand_boards_short_circuit_with_zero_describes_over_wire(),
    )
    .await;
}
