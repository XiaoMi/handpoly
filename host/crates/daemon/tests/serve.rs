//! The serve loop, driven over this platform's real endpoint in this process.

mod common;

use std::sync::Arc;
use std::time::Duration;

use hand_contracts::{
    ChannelList, ChannelReadResult, ChannelSendResult, ChannelTail, DaemonStatus, ErrorKind,
    RequestId, INVALID_REQUEST, METHOD_CHANNEL_LIST, METHOD_DAEMON_STATUS, METHOD_DAEMON_STOP,
    METHOD_NOT_FOUND, PARSE_ERROR,
};
use hand_daemon::{
    AttachmentDelivery, AttachmentInput, ChannelFuture, ChannelService, DiscoveryError,
};

use common::{case_local, scratch, shut_down, start_daemon, start_daemon_channels, Client};

/// How long the fake `channel.list` dispatch runs, so a fragment written after the
/// request lands while that dispatch is still pending and its read gets cancelled.
const SLOW_DISPATCH: Duration = Duration::from_millis(150);

fn refused() -> DiscoveryError {
    DiscoveryError {
        kind: ErrorKind::ChannelNotFound,
        message: "not used by this test".to_owned(),
        hint: None,
    }
}

/// A channel service whose only live method runs long enough that the serve loop
/// arms a read beside it and drops that read when the dispatch completes.
struct SlowChannels;

impl ChannelService for SlowChannels {
    fn list<'a>(&'a self, _dut: Option<&'a str>) -> ChannelFuture<'a, ChannelList> {
        Box::pin(async {
            tokio::time::sleep(SLOW_DISPATCH).await;
            Ok(ChannelList::empty())
        })
    }

    fn read<'a>(
        &'a self,
        _dut: Option<&'a str>,
        _channel: &'a str,
        _tail: ChannelTail,
    ) -> ChannelFuture<'a, ChannelReadResult> {
        Box::pin(async { Err(refused()) })
    }

    fn send<'a>(
        &'a self,
        _dut: Option<&'a str>,
        _channel: &'a str,
        _data: Vec<u8>,
        _append_line_ending: bool,
    ) -> ChannelFuture<'a, ChannelSendResult> {
        Box::pin(async { Err(refused()) })
    }

    fn input<'a>(
        &'a self,
        _hw_id: &'a str,
        _channel: hand_contracts::CanonicalChannel,
        _data: Vec<u8>,
        _delivery: &'a AttachmentDelivery,
    ) -> ChannelFuture<'a, AttachmentInput> {
        Box::pin(async { Err(refused()) })
    }

    fn attach<'a>(
        &'a self,
        _dut: Option<&'a str>,
        _channel: &'a str,
        _tail: ChannelTail,
    ) -> ChannelFuture<'a, Box<dyn hand_daemon::AttachmentStream>> {
        Box::pin(async { Err(refused()) })
    }
}

async fn status_answers_the_six_key_payload() {
    let base = scratch("status-payload");
    let (endpoint, task, _log) = start_daemon(&base).await;
    let mut client = Client::connect(&endpoint).await;
    let response = client.call(METHOD_DAEMON_STATUS, 1).await;

    let result = response.result.expect("a result");
    let status: DaemonStatus = serde_json::from_value(result).expect("a status payload");
    assert!(status.running);
    assert_eq!(status.pid, Some(std::process::id()));
    assert_eq!(status.protocol, Some(1));
    assert_eq!(
        status.endpoint.as_deref(),
        Some(endpoint.display().as_str())
    );
    assert!(
        status
            .started_at
            .as_deref()
            .is_some_and(|stamp| stamp.len() == 20 && stamp.ends_with('Z')),
        "started_at is not RFC 3339 UTC: {:?}",
        status.started_at
    );
    assert_eq!(status.connections, Some(1));

    drop(client);
    shut_down(&endpoint).await;
    task.await.expect("the daemon task").expect("a clean stop");
    let _ = std::fs::remove_dir_all(&base);
}

async fn unknown_method_answers_with_method_not_found() {
    let base = scratch("unknown-method");
    let (endpoint, task, _log) = start_daemon(&base).await;
    let mut client = Client::connect(&endpoint).await;
    let response = client.call("nope.nope", 2).await;

    assert!(response.result.is_none());
    let error = response.error.expect("an error");
    assert_eq!(error.code, METHOD_NOT_FOUND);
    let data = error.data.expect("a structured payload");
    assert_eq!(data.kind.as_str(), "unknown-method");
    assert!(data.message.contains("nope.nope"), "{}", data.message);

    drop(client);
    shut_down(&endpoint).await;
    task.await.expect("the daemon task").expect("a clean stop");
    let _ = std::fs::remove_dir_all(&base);
}

async fn malformed_line_answers_parse_error_and_keeps_the_connection() {
    let base = scratch("malformed");
    let (endpoint, task, _log) = start_daemon(&base).await;
    let mut client = Client::connect(&endpoint).await;

    client.send_raw("this is not json").await;
    let failure = client.read().await;
    let error = failure.error.expect("an error");
    assert_eq!(error.code, PARSE_ERROR);
    assert_eq!(error.data.expect("a payload").kind.as_str(), "parse-error");

    let response = client.call(METHOD_DAEMON_STATUS, 3).await;
    let status: DaemonStatus =
        serde_json::from_value(response.result.expect("a result")).expect("a status payload");
    assert!(status.running, "the connection did not survive -32700");

    drop(client);
    shut_down(&endpoint).await;
    task.await.expect("the daemon task").expect("a clean stop");
    let _ = std::fs::remove_dir_all(&base);
}

async fn two_connections_answer_independently_and_survive_each_other() {
    let base = scratch("two-clients");
    let (endpoint, task, _log) = start_daemon(&base).await;
    let mut first = Client::connect(&endpoint).await;
    let mut second = Client::connect(&endpoint).await;

    let first_answer = first.call(METHOD_DAEMON_STATUS, 10).await;
    let second_answer = second.call(METHOD_DAEMON_STATUS, 20).await;
    assert_eq!(
        first_answer.id,
        Some(hand_contracts::RequestId::Number(10)),
        "the first client got the wrong response"
    );
    assert_eq!(
        second_answer.id,
        Some(hand_contracts::RequestId::Number(20)),
        "the second client got the wrong response"
    );
    assert!(first_answer.result.is_some());
    assert!(second_answer.result.is_some());

    drop(first);
    let still_there = second.call(METHOD_DAEMON_STATUS, 21).await;
    assert!(
        still_there.result.is_some(),
        "closing one connection took the other down: {still_there:?}"
    );

    drop(second);
    shut_down(&endpoint).await;
    task.await.expect("the daemon task").expect("a clean stop");
    let _ = std::fs::remove_dir_all(&base);
}

async fn an_unparsable_jsonrpc_field_is_answered_with_invalid_request() {
    let base = scratch("invalid-request");
    let (endpoint, task, _log) = start_daemon(&base).await;
    let mut client = Client::connect(&endpoint).await;

    client
        .send_raw(r#"{"jsonrpc":"1.0","id":1,"method":"daemon.status"}"#)
        .await;
    let response = client.read().await;
    let error = response.error.expect("an error");
    assert_eq!(error.code, INVALID_REQUEST);
    assert_eq!(
        error.data.expect("a payload").kind.as_str(),
        "invalid-request"
    );
    assert_eq!(response.id, Some(hand_contracts::RequestId::Number(1)));

    // The connection survives the rejection.
    let status = client.call(METHOD_DAEMON_STATUS, 2).await;
    assert!(
        status.result.is_some(),
        "the connection did not survive -32600"
    );

    drop(client);
    shut_down(&endpoint).await;
    task.await.expect("the daemon task").expect("a clean stop");
    let _ = std::fs::remove_dir_all(&base);
}

async fn a_request_without_id_is_never_answered() {
    let base = scratch("notification");
    let (endpoint, task, _log) = start_daemon(&base).await;
    let mut client = Client::connect(&endpoint).await;

    client
        .send_raw(r#"{"jsonrpc":"2.0","method":"daemon.status"}"#)
        .await;
    client.send_request(METHOD_DAEMON_STATUS, 5).await;

    let response = client.read().await;
    assert_eq!(
        response.id,
        Some(hand_contracts::RequestId::Number(5)),
        "the notification must produce no line of its own"
    );
    assert!(
        client
            .read_optional(std::time::Duration::from_millis(250))
            .await
            .is_none(),
        "a notification must not be answered"
    );

    drop(client);
    shut_down(&endpoint).await;
    task.await.expect("the daemon task").expect("a clean stop");
    let _ = std::fs::remove_dir_all(&base);
}

async fn a_request_pipelined_behind_stop_is_still_answered() {
    let base = scratch("pipelined-stop");
    let (endpoint, task, _log) = start_daemon(&base).await;
    let mut client = Client::connect(&endpoint).await;

    client.send_request(METHOD_DAEMON_STOP, 60).await;
    client.send_request(METHOD_DAEMON_STATUS, 61).await;
    let stop = client.read().await;
    let status = client.read().await;
    assert_eq!(stop.id, Some(hand_contracts::RequestId::Number(60)));
    assert_eq!(status.id, Some(hand_contracts::RequestId::Number(61)));
    assert!(stop.result.is_some(), "the stop was not answered: {stop:?}");
    assert!(
        status.result.is_some(),
        "the pipelined request was dropped: {status:?}"
    );

    drop(client);
    task.await
        .expect("the daemon task")
        .expect("a clean shutdown");
    let _ = std::fs::remove_dir_all(&base);
}

// ---- merged tables ----
//
// Each case keeps its original body, its own daemon and its own checked shutdown;
// the merged test that calls it is the one `#[tokio::test]` function for its
// request/response family.

/// The two whole-payload answers: the six-key status, and an unknown method.
#[tokio::test]
async fn serve_answers_status_and_an_unknown_method() {
    case_local(
        "the six-key status payload",
        status_answers_the_six_key_payload(),
    )
    .await;
    case_local(
        "an unknown method",
        unknown_method_answers_with_method_not_found(),
    )
    .await;
}

/// A malformed line is a parse error that keeps the connection, and two connections
/// answer independently.
#[tokio::test]
async fn serve_keeps_a_connection_through_a_malformed_line() {
    case_local(
        "a malformed line",
        malformed_line_answers_parse_error_and_keeps_the_connection(),
    )
    .await;
    case_local(
        "two independent connections",
        two_connections_answer_independently_and_survive_each_other(),
    )
    .await;
}

/// An unusable JSON-RPC field is answered with `invalid-request`.
#[tokio::test]
async fn serve_answers_an_unparsable_jsonrpc_field() {
    case_local(
        "an unparsable jsonrpc field",
        an_unparsable_jsonrpc_field_is_answered_with_invalid_request(),
    )
    .await;
}

/// A request without an id is never answered, while one pipelined behind `stop` is.
#[tokio::test]
async fn serve_answers_a_pipelined_request_but_not_a_notification() {
    case_local(
        "a request without an id",
        a_request_without_id_is_never_answered(),
    )
    .await;
    case_local(
        "a request pipelined behind stop",
        a_request_pipelined_behind_stop_is_still_answered(),
    )
    .await;
}

/// A partly read request survives the dispatch it was written behind, over this
/// platform's real transport: the fragment stays buffered, and finishing the line
/// yields exactly one ordered response with no lost or duplicated bytes.
#[tokio::test]
async fn serve_keeps_a_partly_read_request_across_a_slow_dispatch() {
    case_local(
        "a partly read request survives a completed dispatch",
        a_partly_read_request_survives_a_completed_dispatch(),
    )
    .await;
}

async fn a_partly_read_request_survives_a_completed_dispatch() {
    let base = scratch("partial-request");
    let (endpoint, task, _log) = start_daemon_channels(
        &base,
        Arc::new(hand_daemon::SystemDiscovery),
        Arc::new(SlowChannels),
    )
    .await;
    let mut client = Client::connect(&endpoint).await;

    client.send_request(METHOD_CHANNEL_LIST, 1).await;
    client
        .send_bytes(br#"{"jsonrpc":"2.0","id":2,"method""#)
        .await;
    let first = client.read().await;
    assert_eq!(first.id, Some(RequestId::Number(1)));
    assert!(
        first.result.is_some(),
        "the running request is answered before the fragment is served"
    );

    client.send_raw(r#":"daemon.status"}"#).await;
    let second = client.read().await;
    assert_eq!(
        second.id,
        Some(RequestId::Number(2)),
        "the completed line is answered as its own request"
    );
    assert!(second.result.is_some());
    assert!(
        client
            .read_optional(Duration::from_millis(200))
            .await
            .is_none(),
        "the request is answered exactly once, without a duplicate"
    );

    let third = client.call(METHOD_DAEMON_STATUS, 3).await;
    assert_eq!(third.id, Some(RequestId::Number(3)));
    assert!(third.result.is_some(), "the connection stays usable");

    drop(client);
    shut_down(&endpoint).await;
    task.await.expect("the daemon task").expect("a clean stop");
    let _ = std::fs::remove_dir_all(&base);
}
