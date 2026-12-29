use std::sync::Arc;

use hand_contracts::{ErrorKind, DOMAIN_ERROR, METHOD_DEVICE_PROVISION, METHOD_DEVICE_STATUS};

use hand_daemon::DiscoveryError;

use serde_json::{json, Value};

use crate::common::{scratch, start_daemon_control, Client};

use crate::fixtures::{
    call, control, finish, published_package, read_package, status_devices, wait_until, FakeBench,
    FakeFactory, HW_ID, OTHER_HW_ID, OTHER_PORT, PACKAGE_PATH, PORT, WAIT,
};

// ---- device.status ----

/// One entry per enumerated board, in the CLI's exact shape and order, each
/// with one `ping` on its own port.
pub(super) async fn device_status_answers_one_live_reading_per_board() {
    let base = scratch("control-status-live");
    let factory = Arc::new(FakeFactory::default());
    let bench = FakeBench::new(&[(HW_ID, PORT), (OTHER_HW_ID, OTHER_PORT)]);
    // The board whose package the stand-in cache holds is named by that
    // package's model; the other board forms its implicit DUT.
    factory.board(PORT).with_mut(|state| {
        state.get = Some(Ok(published_package(b"def step():\n    print('board')\n")));
    });
    let (endpoint, task, _log) = start_daemon_control(&base, control(&factory, &bench)).await;
    let mut client = Client::connect(&endpoint).await;

    read_package(&mut client, HW_ID, 1).await;

    let devices = status_devices(&mut client, json!({}), 2).await;
    assert_eq!(
        Value::Array(devices),
        json!([
            {
                "dut": OTHER_HW_ID,
                "hw_id": OTHER_HW_ID,
                "online": true,
                "configured": false,
                "reachable": true,
                "protocol": 0,
                "firmware": "0.1.0+fixture",
                "uptime": 4_296_201_863_u64,
                "mp_runtime": {"heartbeat": 4242}
            },
            {
                "dut": "lock",
                "hw_id": HW_ID,
                "online": true,
                "configured": true,
                "reachable": true,
                "protocol": 0,
                "firmware": "0.1.0+fixture",
                "uptime": 4_296_201_863_u64,
                "mp_runtime": {"heartbeat": 4242}
            }
        ])
    );
    assert_eq!(factory.board(PORT).with(|state| state.pings), 1);
    assert_eq!(factory.board(OTHER_PORT).with(|state| state.pings), 1);

    finish(&endpoint, task, &base).await;
}

/// `--device` selection: the enumerated `hw_id` of a board whose cached package
/// names its `dut`, and a selector that names no enumerated board.
pub(super) async fn device_status_selects_one_board_by_hw_id() {
    let base = scratch("control-status-select");
    let factory = Arc::new(FakeFactory::default());
    let bench = FakeBench::new(&[(HW_ID, PORT)]);
    factory.board(PORT).with_mut(|state| {
        state.get = Some(Ok(published_package(b"def step():\n    print('board')\n")));
    });
    let (endpoint, task, _log) = start_daemon_control(&base, control(&factory, &bench)).await;
    let mut client = Client::connect(&endpoint).await;

    read_package(&mut client, HW_ID, 1).await;

    let by_hw_id = status_devices(&mut client, json!({"dut": HW_ID}), 2).await;
    assert_eq!(by_hw_id.len(), 1);
    assert_eq!(by_hw_id[0]["dut"], json!("lock"));
    assert_eq!(by_hw_id[0]["configured"], json!(true));

    let response = call(
        &mut client,
        METHOD_DEVICE_STATUS,
        json!({"dut": "ghost-lock"}),
        3,
    )
    .await;
    let payload = response
        .error
        .expect("a selector that names no enumerated board is refused")
        .data
        .expect("a structured payload");
    assert_eq!(payload.kind, ErrorKind::ChannelNotFound);
    assert!(payload.message.contains("ghost-lock"), "{payload:?}");

    finish(&endpoint, task, &base).await;
}

/// A selector that names neither a configured alias nor an enumerated `hw_id`
/// is `channel-not-found` with the hint the CLI gave, and no port is opened.
pub(super) async fn device_status_rejects_a_selector_that_names_nothing() {
    let base = scratch("control-status-no-match");
    let factory = Arc::new(FakeFactory::default());
    let bench = FakeBench::new(&[(HW_ID, PORT)]);
    let (endpoint, task, _log) = start_daemon_control(&base, control(&factory, &bench)).await;
    let mut client = Client::connect(&endpoint).await;

    let response = call(
        &mut client,
        METHOD_DEVICE_STATUS,
        json!({"dut": "missing"}),
        1,
    )
    .await;
    let error = response.error.expect("an error response");
    assert_eq!(error.code, DOMAIN_ERROR);
    let payload = error.data.expect("a structured payload");
    assert_eq!(payload.kind, ErrorKind::ChannelNotFound);
    assert!(payload.message.contains("missing"), "{payload:?}");
    let hint = payload.hint.expect("a hint");
    assert!(
        hint.contains("hw_id") && hint.contains("16-digit"),
        "the hint names the spelling the method accepts: {hint}"
    );
    assert_eq!(factory.board(PORT).with(|state| state.opens), 0);

    finish(&endpoint, task, &base).await;
}

/// The session outlives the request: a second status reads through the session
/// the daemon already holds, and neither request is served from a cached
/// reading.
pub(super) async fn device_status_reuses_the_session_and_pings_each_time() {
    let base = scratch("control-status-reuse");
    let factory = Arc::new(FakeFactory::default());
    let bench = FakeBench::new(&[(HW_ID, PORT)]);
    let (endpoint, task, _log) = start_daemon_control(&base, control(&factory, &bench)).await;
    let mut client = Client::connect(&endpoint).await;

    let first = status_devices(&mut client, json!({}), 1).await;
    let second = status_devices(&mut client, json!({}), 2).await;
    assert_eq!(first, second);
    let board = factory.board(PORT);
    assert_eq!(
        board.with(|state| state.opens),
        1,
        "one open for both readings"
    );
    assert_eq!(
        board.with(|state| state.pings),
        2,
        "each request pings once"
    );

    finish(&endpoint, task, &base).await;
}

/// An exchange failure is an unreachable entry, and the session is gone: the
/// next request enumerates again and opens a new one.
pub(super) async fn device_status_reports_an_unreachable_board_and_reopens_next_time() {
    let base = scratch("control-status-unreachable");
    let factory = Arc::new(FakeFactory::default());
    let bench = FakeBench::new(&[(HW_ID, PORT)]);
    let board = factory.board(PORT);
    board.with_mut(|state| state.ping = Some(Err("no response within 1000 ms".to_owned())));
    let (endpoint, task, _log) = start_daemon_control(&base, control(&factory, &bench)).await;
    let mut client = Client::connect(&endpoint).await;

    let devices = status_devices(&mut client, json!({}), 1).await;
    assert_eq!(devices.len(), 1);
    assert_eq!(devices[0]["online"], json!(true));
    assert_eq!(devices[0]["reachable"], json!(false));
    assert_eq!(devices[0]["error"], json!("no response within 1000 ms"));

    board.with_mut(|state| state.ping = None);
    let devices = status_devices(&mut client, json!({}), 2).await;
    assert_eq!(devices[0]["reachable"], json!(true));
    assert_eq!(
        board.with(|state| state.opens),
        2,
        "the failed session was forgotten, not retried"
    );

    finish(&endpoint, task, &base).await;
}

/// A replug is a new session: the port the fresh enumeration answers is opened
/// and the old handle is dropped.
pub(super) async fn device_status_opens_the_newly_enumerated_port_after_a_replug() {
    let base = scratch("control-status-replug");
    let factory = Arc::new(FakeFactory::default());
    let bench = FakeBench::new(&[(HW_ID, PORT)]);
    let (endpoint, task, _log) = start_daemon_control(&base, control(&factory, &bench)).await;
    let mut client = Client::connect(&endpoint).await;

    status_devices(&mut client, json!({}), 1).await;
    bench.set_ports(&[(HW_ID, OTHER_PORT)]);
    status_devices(&mut client, json!({}), 2).await;

    assert_eq!(factory.board(PORT).with(|state| state.opens), 1);
    assert_eq!(factory.board(OTHER_PORT).with(|state| state.opens), 1);
    let replaced = factory.board(PORT);
    wait_until("the old handle to close", || {
        replaced.with(|state| state.drops) == 1
    })
    .await;

    finish(&endpoint, task, &base).await;
}

/// A bench-read failure keeps its kind instead of becoming a reading.
pub(super) async fn device_status_answers_a_bench_failure_with_its_kind() {
    let base = scratch("control-status-bench-failure");
    let factory = Arc::new(FakeFactory::default());
    let bench = FakeBench::new(&[(HW_ID, PORT)]);
    bench.fail_once(DiscoveryError::discovery_failed(
        "cannot enumerate USB serial interfaces",
    ));
    let (endpoint, task, _log) = start_daemon_control(&base, control(&factory, &bench)).await;
    let mut client = Client::connect(&endpoint).await;

    let response = call(&mut client, METHOD_DEVICE_STATUS, json!({}), 1).await;
    let error = response.error.expect("an error response");
    assert_eq!(error.code, DOMAIN_ERROR);
    let payload = error.data.expect("a structured payload");
    assert_eq!(payload.kind, ErrorKind::DeviceDiscoveryFailed);
    assert!(payload.message.contains("cannot enumerate"), "{payload:?}");
    assert_eq!(factory.board(PORT).with(|state| state.opens), 0);

    finish(&endpoint, task, &base).await;
}

/// A status for another board is answered while one board is provisioning.
pub(super) async fn device_status_does_not_wait_for_another_boards_provision() {
    let base = scratch("control-status-other-board");
    let factory = Arc::new(FakeFactory::default());
    let bench = FakeBench::new(&[(HW_ID, PORT), (OTHER_HW_ID, OTHER_PORT)]);
    let busy = factory.board(PORT);
    busy.gate.hold();
    let (endpoint, task, _log) = start_daemon_control(&base, control(&factory, &bench)).await;

    let mut provisioning = Client::connect(&endpoint).await;
    provisioning
        .send_with(
            METHOD_DEVICE_PROVISION,
            json!({"hw_id": HW_ID, "path": PACKAGE_PATH, "data": "SFBLRw=="}),
            1,
        )
        .await;
    wait_until("the write to start", || {
        busy.with(|state| state.events.contains(&"put"))
    })
    .await;

    let mut asking = Client::connect(&endpoint).await;
    let devices = tokio::time::timeout(
        WAIT,
        status_devices(&mut asking, json!({"dut": OTHER_HW_ID}), 2),
    )
    .await
    .expect("the other board must not wait");
    assert_eq!(devices[0]["reachable"], json!(true));

    busy.gate.release();
    let answer = tokio::time::timeout(WAIT, provisioning.read_optional(WAIT))
        .await
        .expect("an answer within the budget")
        .expect("the provision answers");
    assert!(answer.error.is_none(), "{answer:?}");

    finish(&endpoint, task, &base).await;
}
