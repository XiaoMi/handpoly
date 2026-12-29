use std::sync::Arc;

use std::time::Duration;

use hand_contracts::{
    Bytes, DeviceProvisionParams, DeviceReadParams, DeviceReadResult, ErrorKind, DOMAIN_ERROR,
    INVALID_REQUEST, METHOD_DEVICE_PROVISION, METHOD_DEVICE_READ, METHOD_DEVICE_STATUS,
};

use hand_daemon::control::ReadError;

use serde_json::json;

use tokio::time::Instant;

use crate::common::{scratch, start_daemon_control, Client};

use crate::fixtures::{
    call, control, failure, finish, status_devices, wait_until, FakeBench, FakeFactory, HW_ID,
    OTHER_HW_ID, OTHER_PORT, PACKAGE_PATH, PORT, QUIET, WAIT,
};

/// A board that disappears from the bench costs its session: the observing
/// request closes the held handle, and a returning board opens a new one.
pub(super) async fn device_status_forgets_a_session_when_the_board_disappears() {
    let base = scratch("control-status-disappears");
    let factory = Arc::new(FakeFactory::default());
    let bench = FakeBench::new(&[(HW_ID, PORT)]);
    let (endpoint, task, _log) = start_daemon_control(&base, control(&factory, &bench)).await;
    let mut client = Client::connect(&endpoint).await;
    let board = factory.board(PORT);

    let first = status_devices(&mut client, json!({"dut": HW_ID}), 1).await;
    assert_eq!(first[0]["reachable"], json!(true));
    assert_eq!(board.with(|state| state.opens), 1);

    bench.set_ports(&[]);
    let second = failure(call(&mut client, METHOD_DEVICE_STATUS, json!({"dut": HW_ID}), 2).await);
    assert_eq!(second.kind, ErrorKind::ChannelNotFound);
    wait_until("the vanished board's handle to close", || {
        board.with(|state| state.drops) == 1
    })
    .await;
    assert_eq!(
        board.with(|state| state.opens),
        1,
        "nothing reopens while the board is absent"
    );

    bench.set_ports(&[(HW_ID, PORT)]);
    let third = status_devices(&mut client, json!({"dut": HW_ID}), 3).await;
    assert_eq!(third[0]["reachable"], json!(true));
    assert_eq!(
        board.with(|state| state.opens),
        2,
        "the returning board opens a new session"
    );

    finish(&endpoint, task, &base).await;
}

/// The provision path makes the same observation and forgets the session too.
pub(super) async fn device_provision_forgets_a_session_when_the_board_disappears() {
    let base = scratch("control-provision-disappears");
    let factory = Arc::new(FakeFactory::default());
    let bench = FakeBench::new(&[(HW_ID, PORT)]);
    let (endpoint, task, _log) = start_daemon_control(&base, control(&factory, &bench)).await;
    let mut client = Client::connect(&endpoint).await;
    let board = factory.board(PORT);
    let params = json!({"hw_id": HW_ID, "path": PACKAGE_PATH, "data": "SFBLUg=="});

    status_devices(&mut client, json!({}), 1).await;
    assert_eq!(board.with(|state| state.opens), 1);

    bench.set_ports(&[]);
    let payload = failure(call(&mut client, METHOD_DEVICE_PROVISION, params.clone(), 2).await);
    assert_eq!(payload.kind, ErrorKind::DeviceProvisionFailed);
    assert!(payload.message.contains(HW_ID), "{payload:?}");
    wait_until("the vanished board's handle to close", || {
        board.with(|state| state.drops) == 1
    })
    .await;

    bench.set_ports(&[(HW_ID, PORT)]);
    let response = call(&mut client, METHOD_DEVICE_PROVISION, params, 3).await;
    assert!(response.error.is_none(), "{response:?}");
    assert_eq!(
        board.with(|state| state.opens),
        2,
        "the returning board opens a new session"
    );

    finish(&endpoint, task, &base).await;
}

/// A provision that fails after its client has gone ends its worker; the next
/// request must open a new session instead of finding the dead one.
pub(super) async fn a_failed_abandoned_provision_leaves_no_session_behind() {
    let base = scratch("control-abandoned-failure");
    let factory = Arc::new(FakeFactory::default());
    let bench = FakeBench::new(&[(HW_ID, PORT)]);
    let board = factory.board(PORT);
    let params = json!({"hw_id": HW_ID, "path": PACKAGE_PATH, "data": "SFBLUg=="});
    board.with_mut(|state| {
        state.get = Some(Err(ReadError::board(
            "path-unknown",
            "path-unknown: no such file",
        )));
    });
    board.gate.hold();
    let (endpoint, task, _log) = start_daemon_control(&base, control(&factory, &bench)).await;

    let mut abandoned = Client::connect(&endpoint).await;
    abandoned
        .send_with(METHOD_DEVICE_PROVISION, params.clone(), 1)
        .await;
    wait_until("the write to start", || {
        board.with(|state| state.events.contains(&"put"))
    })
    .await;
    drop(abandoned);
    board.gate.release();
    wait_until("the failed session to close", || {
        board.with(|state| state.drops) == 1
    })
    .await;

    board.with_mut(|state| state.get = None);
    let mut client = Client::connect(&endpoint).await;
    let response = call(&mut client, METHOD_DEVICE_PROVISION, params, 2).await;
    assert!(
        response.error.is_none(),
        "the next request must succeed on a new session: {response:?}"
    );
    assert_eq!(
        board.with(|state| state.opens),
        2,
        "the dead entry is replaced, not reused"
    );

    finish(&endpoint, task, &base).await;
}

/// A read answers the file's bytes in the contract shape, after one exchange on
/// the board's session, and writes nothing.
pub(super) async fn device_read_answers_the_published_file() {
    let base = scratch("control-read-bytes");
    let factory = Arc::new(FakeFactory::default());
    let bench = FakeBench::new(&[(HW_ID, PORT)]);
    let board = factory.board(PORT);
    let package = b"HPKG a published package";
    board.with_mut(|state| state.get = Some(Ok(package.to_vec())));
    let (endpoint, task, _log) = start_daemon_control(&base, control(&factory, &bench)).await;
    let mut client = Client::connect(&endpoint).await;

    let params = serde_json::to_value(DeviceReadParams {
        device: Some(HW_ID.to_owned()),
        path: PACKAGE_PATH.to_owned(),
    })
    .expect("read parameters");
    let response = call(&mut client, METHOD_DEVICE_READ, params, 1).await;
    assert!(response.error.is_none(), "{response:?}");
    let result = response.result.expect("a result");
    assert_eq!(result.as_object().expect("an object").len(), 3, "{result}");
    let answer: DeviceReadResult = serde_json::from_value(result).expect("a read result");
    assert_eq!(answer.hw_id, HW_ID);
    assert_eq!(answer.path, PACKAGE_PATH);
    assert_eq!(answer.data.decode().expect("valid base64"), package);

    assert_eq!(
        board.with(|state| state.events.clone()),
        ["get"],
        "a read is one exchange and no write"
    );
    assert_eq!(board.with(|state| state.puts), 0);
    assert_eq!(board.with(|state| state.opens), 1);

    finish(&endpoint, task, &base).await;
}

/// A board that answered `path-unknown` is reporting what is stored, so the
/// answer is `config-invalid` naming the path and no bytes travel with it.
pub(super) async fn device_read_reports_nothing_published_as_config_invalid() {
    let base = scratch("control-read-unknown-path");
    let factory = Arc::new(FakeFactory::default());
    let bench = FakeBench::new(&[(HW_ID, PORT)]);
    factory.board(PORT).with_mut(|state| {
        state.get = Some(Err(ReadError::board(
            "path-unknown",
            "path-unknown: no such file",
        )));
    });
    let (endpoint, task, _log) = start_daemon_control(&base, control(&factory, &bench)).await;
    let mut client = Client::connect(&endpoint).await;

    let response = call(
        &mut client,
        METHOD_DEVICE_READ,
        json!({"device": HW_ID, "path": PACKAGE_PATH}),
        1,
    )
    .await;
    let error = response.error.expect("an error response");
    assert_eq!(error.code, DOMAIN_ERROR);
    assert!(
        response.result.is_none(),
        "a refused read carries no partial bytes"
    );
    let payload = error.data.expect("a structured payload");
    assert_eq!(payload.kind, ErrorKind::ConfigInvalid);
    assert!(
        payload.message.contains(PACKAGE_PATH),
        "the failure names the path: {payload:?}"
    );
    assert!(
        payload.message.contains("stores no file"),
        "the failure says nothing is stored: {payload:?}"
    );
    let hint = payload.hint.expect("the absence suggests how to publish");
    assert!(
        hint.contains("hand device setup --from <FILE> --device"),
        "the hint names the publishing command: {hint}"
    );
    assert!(hint.contains(HW_ID), "the hint names this board: {hint}");

    finish(&endpoint, task, &base).await;
}

/// Any other board error is `channel-offline` carrying the board's own text, not
/// a package fault.
pub(super) async fn device_read_reports_another_board_kind_as_channel_offline() {
    let base = scratch("control-read-board-kind");
    let factory = Arc::new(FakeFactory::default());
    let bench = FakeBench::new(&[(HW_ID, PORT)]);
    factory.board(PORT).with_mut(|state| {
        state.get = Some(Err(ReadError::board(
            "malformed-frame",
            "malformed-frame: the block is not a frame",
        )));
    });
    let (endpoint, task, _log) = start_daemon_control(&base, control(&factory, &bench)).await;
    let mut client = Client::connect(&endpoint).await;

    let payload = failure(
        call(
            &mut client,
            METHOD_DEVICE_READ,
            json!({"device": HW_ID, "path": PACKAGE_PATH}),
            1,
        )
        .await,
    );
    assert_eq!(payload.kind, ErrorKind::ChannelOffline);
    assert!(payload.message.contains(HW_ID), "{payload:?}");
    assert!(payload.message.contains(PACKAGE_PATH), "{payload:?}");
    assert!(
        payload.message.contains("malformed-frame"),
        "the board's own text survives: {payload:?}"
    );

    finish(&endpoint, task, &base).await;
}

/// A failure with no board answer is the control port not doing its job, so it is
/// `channel-offline` naming the board and the reason.
pub(super) async fn device_read_reports_a_transport_failure_as_channel_offline() {
    let base = scratch("control-read-transport");
    let factory = Arc::new(FakeFactory::default());
    let bench = FakeBench::new(&[(HW_ID, PORT)]);
    factory.board(PORT).with_mut(|state| {
        state.get = Some(Err(ReadError::transport("no response within 1000 ms")));
    });
    let (endpoint, task, _log) = start_daemon_control(&base, control(&factory, &bench)).await;
    let mut client = Client::connect(&endpoint).await;

    let payload = failure(
        call(
            &mut client,
            METHOD_DEVICE_READ,
            json!({"device": HW_ID, "path": PACKAGE_PATH}),
            1,
        )
        .await,
    );
    assert_eq!(payload.kind, ErrorKind::ChannelOffline);
    assert!(payload.message.contains(HW_ID), "{payload:?}");
    assert!(
        payload.message.contains("no response within 1000 ms"),
        "{payload:?}"
    );

    finish(&endpoint, task, &base).await;
}

/// A port that cannot be opened is `channel-offline` naming the board and the
/// open error.
pub(super) async fn device_read_reports_an_open_failure_as_channel_offline() {
    let base = scratch("control-read-open");
    let factory = Arc::new(FakeFactory::default());
    let bench = FakeBench::new(&[(HW_ID, PORT)]);
    factory
        .board(PORT)
        .with_mut(|state| state.open_error = Some("the port is occupied".to_owned()));
    let (endpoint, task, _log) = start_daemon_control(&base, control(&factory, &bench)).await;
    let mut client = Client::connect(&endpoint).await;

    let payload = failure(
        call(
            &mut client,
            METHOD_DEVICE_READ,
            json!({"device": HW_ID, "path": PACKAGE_PATH}),
            1,
        )
        .await,
    );
    assert_eq!(payload.kind, ErrorKind::ChannelOffline);
    assert!(payload.message.contains(HW_ID), "{payload:?}");
    assert!(
        payload
            .message
            .contains("cannot open the control port /dev/hand-control-a"),
        "{payload:?}"
    );
    assert!(payload.message.contains("occupied"), "{payload:?}");

    finish(&endpoint, task, &base).await;
}

/// A selector that names no board is `channel-not-found` under the selector rule
/// `device.run` states, naming the spelling and the step that selects one board,
/// and no port is opened.
pub(super) async fn device_read_rejects_a_board_with_no_control_port() {
    let base = scratch("control-read-no-port");
    let factory = Arc::new(FakeFactory::default());
    let bench = FakeBench::new(&[(OTHER_HW_ID, OTHER_PORT)]);
    let (endpoint, task, _log) = start_daemon_control(&base, control(&factory, &bench)).await;
    let mut client = Client::connect(&endpoint).await;

    let payload = failure(
        call(
            &mut client,
            METHOD_DEVICE_READ,
            json!({"device": HW_ID, "path": PACKAGE_PATH}),
            1,
        )
        .await,
    );
    assert_eq!(payload.kind, ErrorKind::ChannelNotFound);
    assert!(payload.message.contains(HW_ID), "{payload:?}");
    assert!(
        payload
            .message
            .contains("it is not the hw_id of a board that enumerates"),
        "the failure carries the selection rule's own message: {payload:?}"
    );
    let hint = payload.hint.expect("a hint");
    assert!(
        hint.contains("--device <hw_id>"),
        "the hint names the spelling the method accepts: {hint}"
    );
    assert_eq!(factory.board(PORT).with(|state| state.opens), 0);
    assert_eq!(factory.board(OTHER_PORT).with(|state| state.opens), 0);

    finish(&endpoint, task, &base).await;
}

/// An absent selector reads the bench's only board, and the answer names the board
/// it resolved to rather than any text the client sent.
#[tokio::test]
async fn device_read_without_a_selector_reads_the_only_board() {
    let base = scratch("control-read-only-board");
    let factory = Arc::new(FakeFactory::default());
    let bench = FakeBench::new(&[(HW_ID, PORT)]);
    let board = factory.board(PORT);
    let package = b"HPKG the only board's package";
    board.with_mut(|state| state.get = Some(Ok(package.to_vec())));
    let (endpoint, task, _log) = start_daemon_control(&base, control(&factory, &bench)).await;
    let mut client = Client::connect(&endpoint).await;

    let response = call(
        &mut client,
        METHOD_DEVICE_READ,
        json!({"path": PACKAGE_PATH}),
        1,
    )
    .await;
    assert!(response.error.is_none(), "{response:?}");
    let answer: DeviceReadResult =
        serde_json::from_value(response.result.expect("a result")).expect("a read result");
    assert_eq!(
        answer.hw_id, HW_ID,
        "the answer names the board it resolved"
    );
    assert_eq!(answer.data.decode().expect("valid base64"), package);
    assert_eq!(
        board.with(|state| state.events.clone()),
        ["get"],
        "the only board is read once and written never"
    );

    finish(&endpoint, task, &base).await;
}

/// The pre-change request - a `hw_id` member instead of `device` - is refused as
/// an invalid request before any turn, so a stale client can never be read as
/// naming no board and read the bench's only one.
#[tokio::test]
async fn device_read_refuses_the_retired_hw_id_member() {
    let base = scratch("control-read-hw-id-member");
    let factory = Arc::new(FakeFactory::default());
    let bench = FakeBench::new(&[(HW_ID, PORT)]);
    let board = factory.board(PORT);
    board.with_mut(|state| state.get = Some(Ok(b"HPKG never read".to_vec())));
    let (endpoint, task, _log) = start_daemon_control(&base, control(&factory, &bench)).await;
    let mut client = Client::connect(&endpoint).await;

    let response = call(
        &mut client,
        METHOD_DEVICE_READ,
        json!({"hw_id": HW_ID, "path": PACKAGE_PATH}),
        1,
    )
    .await;
    let error = response.error.expect("an error response");
    assert_eq!(error.code, INVALID_REQUEST, "{error:?}");
    let payload = error.data.expect("a structured payload");
    assert_eq!(payload.kind, ErrorKind::InvalidRequest);
    assert!(payload.message.contains("device.read"), "{payload:?}");
    assert_eq!(
        board.with(|state| state.opens),
        0,
        "a refused request serves no turn"
    );
    assert!(board.with(|state| state.events.is_empty()));

    finish(&endpoint, task, &base).await;
}

/// A path the link would refuse is `invalid-request`, decided before any port is
/// opened.
pub(super) async fn device_read_rejects_a_path_the_link_refuses() {
    let base = scratch("control-read-invalid-path");
    let factory = Arc::new(FakeFactory::default());
    let bench = FakeBench::new(&[(HW_ID, PORT)]);
    let board = factory.board(PORT);
    let (endpoint, task, _log) = start_daemon_control(&base, control(&factory, &bench)).await;
    let mut client = Client::connect(&endpoint).await;

    let response = call(
        &mut client,
        METHOD_DEVICE_READ,
        json!({"device": HW_ID, "path": "product/plugin.pkg"}),
        1,
    )
    .await;
    let error = response.error.expect("an error response");
    assert_eq!(error.code, INVALID_REQUEST);
    let payload = error.data.expect("a structured payload");
    assert_eq!(payload.kind, ErrorKind::InvalidRequest);
    assert!(
        payload.message.contains("path must begin with `/`"),
        "the link's own rule decides: {payload:?}"
    );
    assert_eq!(board.with(|state| state.opens), 0);
    assert!(board.with(|state| state.events.is_empty()));

    finish(&endpoint, task, &base).await;
}

/// A read waits behind the turn already queued for the same board, so it cannot
/// land between a provision's write and its read-back.
pub(super) async fn device_read_waits_for_the_same_boards_provision() {
    let base = scratch("control-read-serialized");
    let factory = Arc::new(FakeFactory::default());
    let bench = FakeBench::new(&[(HW_ID, PORT)]);
    let board = factory.board(PORT);
    board.gate.hold();
    let (endpoint, task, _log) = start_daemon_control(&base, control(&factory, &bench)).await;

    let package = b"HPKG provision";
    let mut provisioning = Client::connect(&endpoint).await;
    provisioning
        .send_with(
            METHOD_DEVICE_PROVISION,
            json!({"hw_id": HW_ID, "path": PACKAGE_PATH, "data": "SFBLRyBwcm92aXNpb24="}),
            1,
        )
        .await;
    wait_until("the write to start", || {
        board.with(|state| state.events.contains(&"put"))
    })
    .await;

    let mut reading = Client::connect(&endpoint).await;
    reading
        .send_with(
            METHOD_DEVICE_READ,
            json!({"device": HW_ID, "path": PACKAGE_PATH}),
            2,
        )
        .await;
    assert!(
        reading.read_optional(QUIET).await.is_none(),
        "the read may not be served inside the provision turn"
    );

    board.gate.release();
    let provisioned = provisioning
        .read_optional(WAIT)
        .await
        .expect("the provision answers");
    assert!(provisioned.error.is_none(), "{provisioned:?}");
    let answer = reading.read_optional(WAIT).await.expect("the read answers");
    assert!(answer.error.is_none(), "{answer:?}");
    let answer: DeviceReadResult =
        serde_json::from_value(answer.result.expect("a result")).expect("a read result");
    assert_eq!(answer.data.decode().expect("valid base64"), package);
    assert_eq!(
        board.with(|state| state.events.clone()),
        ["put", "get", "get"],
        "the provision turn finished before the read started"
    );

    finish(&endpoint, task, &base).await;
}

/// The `device.read` scenario "The read waits for the board's queue": the read
/// queued for a busy board is served after that board's turn, while a request for
/// another board is answered without waiting.
pub(super) async fn device_read_waits_for_the_boards_queue_and_not_for_another_board() {
    let base = scratch("control-read-other-board");
    let factory = Arc::new(FakeFactory::default());
    let bench = FakeBench::new(&[(HW_ID, PORT), (OTHER_HW_ID, OTHER_PORT)]);
    let busy = factory.board(PORT);
    let free = factory.board(OTHER_PORT);
    busy.with_mut(|state| state.get = Some(Ok(b"HPKG busy".to_vec())));
    free.with_mut(|state| state.get = Some(Ok(b"HPKG free".to_vec())));
    busy.gate.hold();
    let (endpoint, task, _log) = start_daemon_control(&base, control(&factory, &bench)).await;

    let mut held = Client::connect(&endpoint).await;
    held.send_with(
        METHOD_DEVICE_READ,
        json!({"device": HW_ID, "path": PACKAGE_PATH}),
        1,
    )
    .await;
    wait_until("the busy board's read to start", || {
        busy.with(|state| state.events.contains(&"get"))
    })
    .await;

    let mut asking = Client::connect(&endpoint).await;
    let answer = tokio::time::timeout(
        WAIT,
        call(
            &mut asking,
            METHOD_DEVICE_READ,
            json!({"device": OTHER_HW_ID, "path": PACKAGE_PATH}),
            2,
        ),
    )
    .await
    .expect("the other board must not wait for the busy one");
    assert!(answer.error.is_none(), "{answer:?}");
    let answer: DeviceReadResult =
        serde_json::from_value(answer.result.expect("a result")).expect("a read result");
    assert_eq!(answer.hw_id, OTHER_HW_ID);
    assert_eq!(answer.data.decode().expect("valid base64"), b"HPKG free");
    assert!(
        held.read_optional(QUIET).await.is_none(),
        "the busy board's read is still waiting when the other board answers"
    );
    assert_eq!(
        busy.with(|state| state.events.clone()),
        ["get"],
        "the free board's read did not touch the busy board"
    );

    busy.gate.release();
    let answer = held
        .read_optional(WAIT)
        .await
        .expect("the held read answers");
    assert!(answer.error.is_none(), "{answer:?}");
    let answer: DeviceReadResult =
        serde_json::from_value(answer.result.expect("a result")).expect("a read result");
    assert_eq!(answer.data.decode().expect("valid base64"), b"HPKG busy");

    finish(&endpoint, task, &base).await;
}

/// A client that disconnects leaves its queued request behind: it never touches
/// the board, and the request ahead of it still answers.
pub(super) async fn a_disconnected_client_abandons_its_queued_work() {
    let base = scratch("control-abandon-queued");
    let factory = Arc::new(FakeFactory::default());
    let bench = FakeBench::new(&[(HW_ID, PORT)]);
    let board = factory.board(PORT);
    board.gate.hold();
    let (endpoint, task, _log) = start_daemon_control(&base, control(&factory, &bench)).await;

    let mut first = Client::connect(&endpoint).await;
    first.send_with(METHOD_DEVICE_STATUS, json!({}), 1).await;
    wait_until("the ping to start", || {
        board.with(|state| state.events.contains(&"ping"))
    })
    .await;

    let mut queued = Client::connect(&endpoint).await;
    queued
        .send_with(
            METHOD_DEVICE_PROVISION,
            json!({"hw_id": HW_ID, "path": PACKAGE_PATH, "data": "SFBLUg=="}),
            2,
        )
        .await;
    tokio::time::sleep(Duration::from_millis(40)).await;
    drop(queued);
    let mut probe = Client::connect(&endpoint).await;
    let deadline = Instant::now() + WAIT;
    loop {
        let status = probe.call(hand_contracts::METHOD_DAEMON_STATUS, 99).await;
        let open = status.result.expect("a result")["connections"]
            .as_u64()
            .expect("a connection count");
        if open == 2 {
            break;
        }
        assert!(
            Instant::now() < deadline,
            "the daemon kept the disconnected connection open: {open}"
        );
        tokio::time::sleep(Duration::from_millis(2)).await;
    }

    board.gate.release();
    let answer = first
        .read_optional(WAIT)
        .await
        .expect("the first request answers");
    assert!(answer.error.is_none(), "{answer:?}");
    tokio::time::sleep(Duration::from_millis(40)).await;
    assert_eq!(
        board.with(|state| state.puts),
        0,
        "work queued by a gone client touches no port"
    );
    assert_eq!(board.with(|state| state.gets), 0);

    finish(&endpoint, task, &base).await;
}

/// A provision that already started runs to its end after its client goes: the
/// write, the read-back and the comparison all complete, and the answer is
/// discarded.
pub(super) async fn a_started_provision_finishes_after_its_client_disconnects() {
    let base = scratch("control-started-provision");
    let factory = Arc::new(FakeFactory::default());
    let bench = FakeBench::new(&[(HW_ID, PORT)]);
    let board = factory.board(PORT);
    board.gate.hold();
    let (endpoint, task, _log) = start_daemon_control(&base, control(&factory, &bench)).await;

    let package = b"HPKG started";
    let mut client = Client::connect(&endpoint).await;
    client
        .send_with(
            METHOD_DEVICE_PROVISION,
            serde_json::to_value(DeviceProvisionParams {
                hw_id: HW_ID.to_owned(),
                path: PACKAGE_PATH.to_owned(),
                data: Bytes::from_bytes(package),
                document: None,
            })
            .expect("provision parameters"),
            1,
        )
        .await;
    wait_until("the write to start", || {
        board.with(|state| state.events.contains(&"put"))
    })
    .await;
    drop(client);
    board.gate.release();

    wait_until("the started provision to finish", || {
        board.with(|state| state.gets) == 1
    })
    .await;
    assert_eq!(
        board.with(|state| state.stored.clone()),
        package.to_vec(),
        "the write completed even though its client was gone"
    );
    assert_eq!(board.with(|state| state.events.clone()), ["put", "get"]);

    finish(&endpoint, task, &base).await;
}
