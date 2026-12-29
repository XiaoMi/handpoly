use std::sync::Arc;

use hand_contracts::{METHOD_DEVICE_PROVISION, METHOD_DEVICE_STATUS};

use serde_json::json;

use crate::common::{scratch, shut_down, start_daemon_control, Client};

use crate::fixtures::{
    control, finish, status_devices, wait_until, FakeBench, FakeFactory, HW_ID, OTHER_HW_ID,
    OTHER_PORT, PACKAGE_PATH, PORT, WAIT,
};

/// The daemon-lifecycle scenario "An unfinished request reports no success": a
/// request still running when the shutdown grace ends gets no answer, and the
/// session it held is closed.
pub(super) async fn daemon_stop_gives_an_unfinished_request_no_success() {
    let base = scratch("control-stop-unfinished");
    let factory = Arc::new(FakeFactory::default());
    let bench = FakeBench::new(&[(HW_ID, PORT)]);
    let board = factory.board(PORT);
    board.gate.hold();
    let (endpoint, task, _log) = start_daemon_control(&base, control(&factory, &bench)).await;

    let mut running = Client::connect(&endpoint).await;
    running
        .send_with(
            METHOD_DEVICE_PROVISION,
            json!({"hw_id": HW_ID, "path": PACKAGE_PATH, "data": "SFBLUg=="}),
            1,
        )
        .await;
    wait_until("the write to start", || {
        board.with(|state| state.events.contains(&"put"))
    })
    .await;

    // The stop is answered, and the unfinished request is not: the connection
    // closes with no result on it, which the CLI reports as no success.
    shut_down(&endpoint).await;
    assert!(
        running.closes_within(WAIT).await,
        "an unfinished request gets no answer before its connection closes"
    );
    task.await.expect("the daemon task").expect("a clean stop");

    // The session's handle is still held by the worker that is inside the turn;
    // releasing it lets that turn finish and the session close its port.
    board.gate.release();
    wait_until("the unfinished board's handle to close", || {
        board.with(|state| state.drops) == 1
    })
    .await;
    let _ = std::fs::remove_dir_all(base.path());
}
/// `daemon stop` closes every session, so every port it held is free afterwards.
pub(super) async fn daemon_stop_closes_every_session() {
    let base = scratch("control-stop-closes");
    let factory = Arc::new(FakeFactory::default());
    let bench = FakeBench::new(&[(HW_ID, PORT), (OTHER_HW_ID, OTHER_PORT)]);
    let (endpoint, task, _log) = start_daemon_control(&base, control(&factory, &bench)).await;
    let mut client = Client::connect(&endpoint).await;
    status_devices(&mut client, json!({}), 1).await;
    let first = factory.board(PORT);
    let second = factory.board(OTHER_PORT);
    assert_eq!(first.with(|state| state.opens), 1);
    assert_eq!(second.with(|state| state.opens), 1);
    assert_eq!(first.with(|state| state.drops), 0);

    drop(client);
    shut_down(&endpoint).await;
    task.await.expect("the daemon task").expect("a clean stop");

    wait_until("both held ports to close", || {
        first.with(|state| state.drops) == 1 && second.with(|state| state.drops) == 1
    })
    .await;
    let _ = std::fs::remove_dir_all(base.path());
}

/// Requests a client pipelines behind a running command are all answered, in
/// order: reading ahead for the peer's end must never drop a held line.
pub(super) async fn pipelined_requests_behind_a_provision_are_all_answered() {
    let base = scratch("control-pipelined");
    let factory = Arc::new(FakeFactory::default());
    let bench = FakeBench::new(&[(HW_ID, PORT)]);
    let board = factory.board(PORT);
    board.gate.hold();
    let (endpoint, task, _log) = start_daemon_control(&base, control(&factory, &bench)).await;

    let mut client = Client::connect(&endpoint).await;
    client
        .send_with(
            METHOD_DEVICE_PROVISION,
            json!({"hw_id": HW_ID, "path": PACKAGE_PATH, "data": "SFBLUg=="}),
            1,
        )
        .await;
    wait_until("the write to start", || {
        board.with(|state| state.events.contains(&"put"))
    })
    .await;
    client
        .send_with(METHOD_DEVICE_STATUS, json!({"dut": OTHER_HW_ID}), 2)
        .await;
    client
        .send_with(METHOD_DEVICE_STATUS, json!({"dut": OTHER_HW_ID}), 3)
        .await;

    board.gate.release();
    for expected in [1, 2, 3] {
        let answer = client
            .read_optional(WAIT)
            .await
            .unwrap_or_else(|| panic!("answer {expected} within the budget"));
        assert_eq!(
            answer.id,
            Some(hand_contracts::RequestId::Number(expected)),
            "answers keep the request order"
        );
    }

    finish(&endpoint, task, &base).await;
}
