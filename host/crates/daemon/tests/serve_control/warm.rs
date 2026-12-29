use std::sync::Arc;

use std::time::Duration;

use hand_contracts::{
    Bytes, CallSource, Device, DeviceList, DeviceProvisionParams, DeviceReadResult,
    DeviceRunResult, ErrorKind, METHOD_DEVICE_LIST, METHOD_DEVICE_PROVISION, METHOD_DEVICE_READ,
    METHOD_DEVICE_RUN, METHOD_DEVICE_STATUS,
};

use hand_daemon::control::ReadError;

use hand_daemon::repl::ReplReply;

use hand_daemon::{Discovery, DiscoveryError};

use serde_json::{json, Value};

use tokio::time::Instant;

use crate::common::{scratch, shut_down, start_daemon_control_warming, Client};

use crate::fixtures::{
    call, call_from, control_with_repl, failure, finish, local_cwd, plain_cwd, published_package,
    read_package, start_stepped, start_warming, status_devices, wait_until, FakeBench,
    FakeDiscovery, FakeFactory, FakeRepls, HeldGate, HW_ID, NEVER, NOMINAL, OTHER_HW_ID,
    OTHER_PORT, PACKAGE_PATH, PORT, QUIET, TICK, WAIT,
};

/// The sweep identifies a board through the same bench read a request performs
/// and delivers its package script, so the first call finds it loaded and reports
/// no injection.
pub(super) async fn a_sweep_warms_the_board_before_the_first_call() {
    let base = scratch("warm-sweep-before-call");
    let cwd = plain_cwd(&base, "work");
    let factory = Arc::new(FakeFactory::default());
    let bench = FakeBench::new(&[(HW_ID, PORT)]);
    let repls = Arc::new(FakeRepls::default());
    let repl = repls.board(PORT);
    factory.board(PORT).with_mut(|state| {
        state.get = Some(Ok(published_package(b"def step():\n    print('board')\n")));
    });
    let (endpoint, task, _log) =
        start_warming(&base, control_with_repl(&factory, &bench, &repls)).await;

    wait_until("the sweep to warm the board", || {
        repl.with(|state| state.scripts.len()) == 1
    })
    .await;
    assert!(
        repl.with(|state| state.functions.is_empty()),
        "a warm-up sends no function"
    );
    assert_eq!(
        repl.with(|state| state.scripts.clone()),
        [b"def step():\n    print('board')\n".to_vec()],
        "the sweep delivered the package script the call would have delivered"
    );

    let mut client = Client::connect(&endpoint).await;
    let response = call_from(&mut client, &cwd, Some(HW_ID), 1).await;
    assert!(response.error.is_none(), "{response:?}");
    let answer: DeviceRunResult =
        serde_json::from_value(response.result.expect("a result")).expect("a call result");
    assert!(!answer.injected, "the sweep was this session's delivery");
    assert_eq!(
        answer.stdout, "hello\n",
        "the function answered from the state the warm-up built"
    );
    assert_eq!(
        repl.with(|state| state.scripts.len()),
        1,
        "the call delivered nothing a second time"
    );
    assert_eq!(
        repl.with(|state| state.functions.clone()),
        ["step".to_owned()]
    );
    assert_eq!(repl.with(|state| state.opens), 1, "one REPL for both turns");

    finish(&endpoint, task, &base).await;
}

/// A board the sweep already warmed delivers the request's own script when the
/// request's directory declares the same model over different bytes: the warm-up's
/// board bytes stay the first delivery, and the call adds exactly one local
/// delivery without reading the package again.
pub(super) async fn a_warmed_board_delivers_a_different_local_script() {
    let base = scratch("warm-different-local");
    let board_script = b"def step():\n    print('board')\n";
    let local_script = b"def step():\n    print('local')\n";
    let cwd = local_cwd(&base, "work", "lock", local_script);
    let factory = Arc::new(FakeFactory::default());
    let bench = FakeBench::new(&[(HW_ID, PORT)]);
    let repls = Arc::new(FakeRepls::default());
    let repl = repls.board(PORT);
    let board = factory.board(PORT);
    board.with_mut(|state| {
        state.get = Some(Ok(published_package(board_script)));
    });
    let (endpoint, task, _log) =
        start_warming(&base, control_with_repl(&factory, &bench, &repls)).await;

    wait_until("the sweep to warm the board", || {
        repl.with(|state| state.scripts.len()) == 1
    })
    .await;
    assert_eq!(
        repl.with(|state| state.scripts.clone()),
        [board_script.to_vec()],
        "the warm-up delivered the board's bytes"
    );
    assert_eq!(
        board.with(|state| state.gets),
        1,
        "exactly one package read filled the cache"
    );

    let mut client = Client::connect(&endpoint).await;
    let answer: DeviceRunResult = serde_json::from_value(
        call_from(&mut client, &cwd, Some(HW_ID), 1)
            .await
            .result
            .expect("a result"),
    )
    .expect("a call result");
    assert_eq!(
        answer.source,
        CallSource::Local,
        "the request's own document decided the script"
    );
    assert_eq!(
        answer.document,
        cwd.join(".hand").join("plugin.json").display().to_string()
    );
    assert_eq!(
        answer.script,
        cwd.join(".hand").join("actions.py").display().to_string()
    );
    assert!(
        answer.injected,
        "bytes the warm-up did not deliver are a delivery"
    );
    assert_eq!(answer.stdout, "hello\n", "the fake REPL's own answer");
    assert_eq!(
        repl.with(|state| state.scripts.clone()),
        [board_script.to_vec(), local_script.to_vec()],
        "the board's bytes first, then the request's own"
    );
    assert_eq!(
        board.with(|state| state.gets),
        1,
        "the call read no package of its own"
    );
    assert_eq!(repl.with(|state| state.opens), 1, "one REPL for both turns");

    finish(&endpoint, task, &base).await;
}

/// A warm-up's one delivery resets the VM, and the call the warm-up prepared
/// resets nothing because it delivers nothing.
pub(super) async fn a_warm_up_resets_the_vm_and_the_call_behind_it_does_not() {
    let base = scratch("warm-reset");
    let cwd = plain_cwd(&base, "work");
    let factory = Arc::new(FakeFactory::default());
    let bench = FakeBench::new(&[(HW_ID, PORT)]);
    let repls = Arc::new(FakeRepls::default());
    let repl = repls.board(PORT);
    factory.board(PORT).with_mut(|state| {
        state.get = Some(Ok(published_package(b"def step():\n    print('board')\n")));
    });
    let (endpoint, task, _log) =
        start_warming(&base, control_with_repl(&factory, &bench, &repls)).await;

    wait_until("the sweep to warm the board", || {
        repl.with(|state| state.scripts.len()) == 1
    })
    .await;
    assert_eq!(
        repl.with(|state| state.resets),
        1,
        "the warm-up's delivery reset the VM once"
    );

    let mut client = Client::connect(&endpoint).await;
    let answer: DeviceRunResult = serde_json::from_value(
        call_from(&mut client, &cwd, Some(HW_ID), 1)
            .await
            .result
            .expect("a result"),
    )
    .expect("a call result");
    assert!(!answer.injected, "the warm-up was this session's delivery");
    assert_eq!(
        repl.with(|state| state.resets),
        1,
        "the call behind the warm-up reset nothing"
    );
    assert_eq!(repl.with(|state| state.scripts.len()), 1);

    finish(&endpoint, task, &base).await;
}

/// `device.list` answers from discovery, which opens no session, so it warms
/// nothing; the request that reads the bench for its own work does warm the same
/// board on the same daemon.
pub(super) async fn device_list_warms_nothing_while_a_status_does() {
    let base = scratch("warm-list-nothing");
    let factory = Arc::new(FakeFactory::default());
    let bench = FakeBench::new(&[(HW_ID, PORT)]);
    let repls = Arc::new(FakeRepls::default());
    let repl = repls.board(PORT);
    factory.board(PORT).with_mut(|state| {
        state.get = Some(Ok(published_package(b"def step():\n    print('board')\n")));
    });
    let discovery: Arc<dyn Discovery> = Arc::new(FakeDiscovery(DeviceList::new(vec![Device {
        dut: "front-lock".to_owned(),
        hw_id: HW_ID.to_owned(),
        online: true,
        configured: true,
    }])));
    let (endpoint, task, _log) = start_daemon_control_warming(
        &base,
        discovery,
        control_with_repl(&factory, &bench, &repls),
        NEVER,
    )
    .await;
    let mut client = Client::connect(&endpoint).await;

    let response = client.call(METHOD_DEVICE_LIST, 1).await;
    assert!(response.error.is_none(), "{response:?}");
    assert_eq!(
        response.result.expect("a result"),
        json!({"devices": [
            {"dut": "front-lock", "hw_id": HW_ID, "online": true, "configured": true}
        ]})
    );
    assert!(
        repl.with(|state| state.scripts.is_empty()),
        "the list named the board and delivered nothing"
    );
    assert_eq!(repl.with(|state| state.opens), 0, "no session was opened");
    assert_eq!(
        factory.board(PORT).with(|state| state.opens),
        0,
        "no control exchange happened"
    );

    status_devices(&mut client, json!({}), 2).await;
    assert_eq!(
        repl.with(|state| state.scripts.len()),
        1,
        "the status warmed the board it enumerated"
    );

    finish(&endpoint, task, &base).await;
}

/// A publish warms the bytes it compared, so the call that follows claims nothing
/// from the local document and nothing from the board copy.
pub(super) async fn device_provision_warms_the_bytes_it_compared() {
    let base = scratch("warm-provision");
    let shared = b"def step():\n    print('shared')\n";
    let local = local_cwd(&base, "local", "lock", shared);
    let board_cwd = plain_cwd(&base, "board");

    let factory = Arc::new(FakeFactory::default());
    let bench = FakeBench::new(&[(HW_ID, PORT)]);
    let repls = Arc::new(FakeRepls::default());
    let repl = repls.board(PORT);
    let (endpoint, task, _log) = start_daemon_control_warming(
        &base,
        Arc::new(hand_daemon::SystemDiscovery),
        control_with_repl(&factory, &bench, &repls),
        NEVER,
    )
    .await;
    let mut client = Client::connect(&endpoint).await;

    let package = published_package(shared);
    let params = serde_json::to_value(DeviceProvisionParams {
        hw_id: HW_ID.to_owned(),
        path: PACKAGE_PATH.to_owned(),
        data: Bytes::from_bytes(&package),
        document: None,
    })
    .expect("provision parameters");
    let response = call(&mut client, METHOD_DEVICE_PROVISION, params, 1).await;
    assert!(response.error.is_none(), "{response:?}");
    assert_eq!(
        response.result.expect("a result"),
        json!({
            "hw_id": HW_ID,
            "path": PACKAGE_PATH,
            "size": package.len(),
        }),
        "the answer keeps its three members and waits for no warm-up"
    );

    let first: DeviceRunResult = serde_json::from_value(
        call_from(&mut client, &local, Some(HW_ID), 2)
            .await
            .result
            .expect("a result"),
    )
    .expect("a call result");
    assert_eq!(first.source, CallSource::Local);
    assert!(!first.injected, "the publish warmed the bytes it compared");
    assert_eq!(
        repl.with(|state| state.scripts.clone()),
        [shared.to_vec()],
        "exactly the script section of the compared bytes was delivered"
    );
    assert_eq!(
        repl.with(|state| state.functions.clone()),
        ["step".to_owned()],
        "the warm-up called nothing"
    );
    assert_eq!(
        repl.with(|state| state.resets),
        1,
        "the publish's warm-up was the delivery, and the call behind it reset nothing"
    );

    let second: DeviceRunResult = serde_json::from_value(
        call_from(&mut client, &board_cwd, Some(HW_ID), 3)
            .await
            .result
            .expect("a result"),
    )
    .expect("a call result");
    assert_eq!(second.source, CallSource::Board);
    assert!(
        !second.injected,
        "the board copy is the script the publish already loaded"
    );
    assert_eq!(
        repl.with(|state| state.scripts.len()),
        1,
        "one delivery covered both sources"
    );

    let params = serde_json::to_value(DeviceProvisionParams {
        hw_id: HW_ID.to_owned(),
        path: PACKAGE_PATH.to_owned(),
        data: Bytes::from_bytes(&package),
        document: None,
    })
    .expect("provision parameters");
    let response = call(&mut client, METHOD_DEVICE_PROVISION, params, 4).await;
    assert!(response.error.is_none(), "{response:?}");
    let third: DeviceRunResult = serde_json::from_value(
        call_from(&mut client, &board_cwd, Some(HW_ID), 5)
            .await
            .result
            .expect("a result"),
    )
    .expect("a call result");
    assert!(
        !third.injected,
        "the re-publish delivered nothing, so nothing was due"
    );
    assert_eq!(
        repl.with(|state| state.resets),
        1,
        "an identical re-publish adds no reset"
    );
    assert_eq!(
        repl.with(|state| state.scripts.len()),
        1,
        "and it delivers no script"
    );

    finish(&endpoint, task, &base).await;
}

/// A board the sweep no longer sees loses its session and its REPL state, and
/// the board that returns is warmed again in a new session.
pub(super) async fn a_sweep_forgets_an_absent_board_and_warms_the_returning_one() {
    let base = scratch("warm-sweep-forget");
    let script = b"def step():\n    print('board')\n";
    let factory = Arc::new(FakeFactory::default());
    let bench = FakeBench::new(&[(HW_ID, PORT)]);
    let repls = Arc::new(FakeRepls::default());
    let repl = repls.board(PORT);
    let board = factory.board(PORT);
    board.with_mut(|state| state.get = Some(Ok(published_package(script))));
    let (endpoint, task, _log) =
        start_warming(&base, control_with_repl(&factory, &bench, &repls)).await;

    wait_until("the sweep to warm the board", || {
        repl.with(|state| state.scripts.len()) == 1
    })
    .await;
    assert_eq!(repl.with(|state| state.opens), 1);
    assert_eq!(
        board.with(|state| state.opens),
        1,
        "the warm-up read the package over the control port"
    );

    bench.set_ports(&[]);
    wait_until("the sweep to forget the session", || {
        repl.with(|state| state.drops) == 1 && board.with(|state| state.drops) == 1
    })
    .await;

    bench.set_ports(&[(HW_ID, PORT)]);
    wait_until("the returning board to be warmed again", || {
        repl.with(|state| state.opens) == 2 && repl.with(|state| state.scripts.len()) == 2
    })
    .await;

    let mut client = Client::connect(&endpoint).await;
    let answer: DeviceRunResult = serde_json::from_value(
        call_from(&mut client, &base.path().join("work"), Some(HW_ID), 1)
            .await
            .result
            .expect("a result"),
    )
    .expect("a call result");
    assert!(
        !answer.injected,
        "the new session's warm-up already delivered the script"
    );
    assert_eq!(
        repl.with(|state| state.opens),
        2,
        "the call reused the handle the new session's warm-up opened"
    );

    finish(&endpoint, task, &base).await;
}

/// A session whose delivery already happened is not warmed again by a later
/// sweep: a warm-up would deliver over the digest that delivery recorded.
///
/// The order is the fixture's: a read, the first call, two acknowledged scans and the
/// call that observes them, so no wall-clock interval takes part in it.
pub(super) async fn a_sweep_after_a_call_leaves_the_digest_alone() {
    let base = scratch("warm-after-call");
    let cwd = plain_cwd(&base, "work");
    let delivered = b"def step():\n    print('board')\n";
    let factory = Arc::new(FakeFactory::default());
    let bench = FakeBench::new(&[(HW_ID, PORT)]);
    let repls = Arc::new(FakeRepls::default());
    let repl = repls.board(PORT);
    let board = factory.board(PORT);
    board.with_mut(|state| {
        state.get = Some(Ok(published_package(delivered)));
    });
    let (endpoint, task, _log, mut steps) =
        start_stepped(&base, &factory, &bench, &repls, NOMINAL).await;
    let mut client = Client::connect(&endpoint).await;
    let _ = read_package(&mut client, HW_ID, 1).await;
    assert_eq!(
        repl.with(|state| state.scripts.len()),
        0,
        "a read delivers nothing"
    );

    let first: DeviceRunResult = serde_json::from_value(
        call_from(&mut client, &cwd, Some(HW_ID), 2)
            .await
            .result
            .expect("a result"),
    )
    .expect("a call result");
    assert!(
        first.injected,
        "the call was the session's first delivery: `device.run` warms nothing"
    );
    assert_eq!(
        repl.with(|state| state.scripts.clone()),
        [delivered.to_vec()]
    );

    let reads = bench.reads();
    steps
        .step()
        .await
        .expect("the first scan after the delivery");
    steps
        .step()
        .await
        .expect("the second scan after the delivery");
    assert_eq!(
        bench.reads(),
        reads + 2,
        "exactly the two requested scans ran"
    );

    let second: DeviceRunResult = serde_json::from_value(
        call_from(&mut client, &cwd, Some(HW_ID), 3)
            .await
            .result
            .expect("a result"),
    )
    .expect("a call result");
    assert!(
        !second.injected,
        "the digest the call recorded still stands"
    );
    assert_eq!(
        repl.with(|state| state.scripts.clone()),
        [delivered.to_vec()],
        "still exactly one delivery"
    );
    assert_eq!(
        board.with(|state| state.gets),
        1,
        "the filled cache is not read again by the sweeps"
    );

    finish(&endpoint, task, &base).await;
}

/// No sweep runs until one is requested, and each step is exactly one scan.
pub(super) async fn only_requested_steps_sweep() {
    let base = scratch("warm-steps-count");
    let factory = Arc::new(FakeFactory::default());
    let bench = FakeBench::new(&[(HW_ID, PORT)]);
    let repls = Arc::new(FakeRepls::default());
    let repl = repls.board(PORT);
    let board = factory.board(PORT);
    board.with_mut(|state| {
        state.get = Some(Ok(published_package(b"def step():\n    print('board')\n")));
    });
    let (endpoint, task, _log, mut steps) =
        start_stepped(&base, &factory, &bench, &repls, TICK).await;

    tokio::time::sleep(QUIET).await;
    assert_eq!(bench.reads(), 0, "no sweep runs while no step is requested");

    steps.step().await.expect("the first step's scan");
    assert_eq!(bench.reads(), 1, "one step is one scan");
    steps.step().await.expect("the second step's scan");
    assert_eq!(bench.reads(), 2, "two steps are two scans");
    assert_eq!(
        board.with(|state| state.gets),
        1,
        "the two scans filled and then reused one cached package"
    );

    tokio::time::sleep(QUIET).await;
    assert_eq!(
        bench.reads(),
        2,
        "no unsolicited sweep follows the requested ones"
    );
    wait_until("the warm-up the first scan queued", || {
        repl.with(|state| state.scripts.len()) == 1
    })
    .await;

    finish(&endpoint, task, &base).await;
}

/// A scan still filling its cache has not finished, so its step is not acknowledged.
pub(super) async fn a_gated_fill_withholds_the_acknowledgement() {
    let base = scratch("warm-steps-fill");
    let factory = Arc::new(FakeFactory::default());
    let bench = FakeBench::new(&[(HW_ID, PORT)]);
    let repls = Arc::new(FakeRepls::default());
    let board = factory.board(PORT);
    board.with_mut(|state| {
        state.get = Some(Ok(published_package(b"def step():\n    print('board')\n")));
    });
    let held = HeldGate::hold(Arc::clone(&board.gate));
    let (endpoint, task, _log, mut steps) =
        start_stepped(&base, &factory, &bench, &repls, TICK).await;

    {
        let scan = steps.step();
        tokio::pin!(scan);
        tokio::select! {
            outcome = &mut scan => {
                panic!("a scan still filling its package cache acknowledged: {outcome:?}")
            }
            () = wait_until("the scan's enumeration to reach the bench", || bench.reads() == 1) => {}
        }
        let withheld = tokio::time::timeout(QUIET, &mut scan).await;
        assert!(
            withheld.is_err(),
            "a scan still filling its package cache acknowledges nothing"
        );
    }
    assert_eq!(
        bench.reads(),
        1,
        "the enumeration itself finished while the fill was held"
    );

    drop(held);
    steps.step().await.expect("the next step's scan");
    assert_eq!(
        bench.reads(),
        2,
        "the released scan and the next one are two scans"
    );
    assert_eq!(
        board.with(|state| state.gets),
        1,
        "the released fill ran once and the next scan reused its cache entry"
    );

    finish(&endpoint, task, &base).await;
}

/// A step-driven fixture starts no periodic sweep, yet the request that warms still
/// warms, and a cold request is still refused by its own rule for a board that stores
/// no package.
pub(super) async fn a_step_fixture_still_warms_on_request() {
    let base = scratch("warm-steps-request");
    let cwd = plain_cwd(&base, "work");
    let delivered = b"def step():\n    print('board')\n";
    let factory = Arc::new(FakeFactory::default());
    let bench = FakeBench::new(&[(HW_ID, PORT), (OTHER_HW_ID, OTHER_PORT)]);
    let repls = Arc::new(FakeRepls::default());
    let repl = repls.board(PORT);
    let other_repl = repls.board(OTHER_PORT);
    factory.board(PORT).with_mut(|state| {
        state.get = Some(Ok(published_package(delivered)));
    });
    let stored_nothing = factory.board(OTHER_PORT);
    stored_nothing.with_mut(|state| {
        state.get = Some(Err(ReadError::board(
            "path-unknown",
            "path-unknown: no such file",
        )));
    });
    let (endpoint, task, _log, _steps) =
        start_stepped(&base, &factory, &bench, &repls, NOMINAL).await;
    let mut client = Client::connect(&endpoint).await;

    let devices = status_devices(&mut client, json!({}), 1).await;
    assert_eq!(devices[0]["reachable"], json!(true));
    wait_until("the status-triggered warm-up", || {
        repl.with(|state| state.scripts.len()) == 1
    })
    .await;
    assert_eq!(
        bench.reads(),
        1,
        "no step was requested, so the timer enumerated nothing of its own"
    );

    let gets = stored_nothing.with(|state| state.gets);
    let payload = failure(call_from(&mut client, &cwd, Some(OTHER_HW_ID), 2).await);
    assert_eq!(payload.kind, ErrorKind::ConfigInvalid);
    assert!(
        payload.message.contains(PACKAGE_PATH) && payload.message.contains("stores no"),
        "the cold call is refused by its own rule for a board that stores no package: {payload:?}"
    );
    assert_eq!(
        stored_nothing.with(|state| state.gets),
        gets,
        "the call read nothing of its own"
    );
    assert!(
        other_repl.with(|state| state.scripts.is_empty()),
        "the call delivered nothing either"
    );

    finish(&endpoint, task, &base).await;
}

/// Acknowledging a scan does not claim the board work it queued; the next completed
/// call on that session is what observes the queued delivery.
pub(super) async fn a_queued_delivery_does_not_hold_the_acknowledgement() {
    let base = scratch("warm-steps-delivery");
    let cwd = plain_cwd(&base, "work");
    let delivered = b"def step():\n    print('board')\n";
    let factory = Arc::new(FakeFactory::default());
    let bench = FakeBench::new(&[(HW_ID, PORT)]);
    let repls = Arc::new(FakeRepls::default());
    let repl = repls.board(PORT);
    let board = factory.board(PORT);
    board.with_mut(|state| {
        state.get = Some(Ok(published_package(delivered)));
    });
    let held = HeldGate::hold(repl.with(|state| Arc::clone(&state.delivery_gate)));
    let (endpoint, task, _log, mut steps) =
        start_stepped(&base, &factory, &bench, &repls, TICK).await;

    steps
        .step()
        .await
        .expect("the scan answers although its warm-up is still held");
    assert_eq!(bench.reads(), 1, "one requested step is one scan");
    wait_until("the queued delivery to be issued", || {
        repl.with(|state| state.scripts.len()) == 1
    })
    .await;
    drop(held);

    let mut client = Client::connect(&endpoint).await;
    let called: DeviceRunResult = serde_json::from_value(
        call_from(&mut client, &cwd, Some(HW_ID), 1)
            .await
            .result
            .expect("a result"),
    )
    .expect("a call result");
    assert!(
        !called.injected,
        "the queued warm-up already delivered the script"
    );
    assert_eq!(
        repl.with(|state| state.scripts.clone()),
        [delivered.to_vec()],
        "the warm-up delivered once and the call sent nothing over its digest"
    );

    finish(&endpoint, task, &base).await;
}

/// An enumeration failure finishes and is acknowledged like the periodic loop's, and
/// that acknowledgement claims no warm-up.
pub(super) async fn a_failed_enumeration_is_acknowledged_with_no_warm_up() {
    let base = scratch("warm-steps-enumeration");
    let factory = Arc::new(FakeFactory::default());
    let bench = FakeBench::new(&[(HW_ID, PORT)]);
    let repls = Arc::new(FakeRepls::default());
    let repl = repls.board(PORT);
    let board = factory.board(PORT);
    board.with_mut(|state| {
        state.get = Some(Ok(published_package(b"def step():\n    print('board')\n")));
    });
    bench.fail_once(DiscoveryError::discovery_failed(
        "cannot enumerate USB serial interfaces",
    ));
    let (endpoint, task, _log, mut steps) =
        start_stepped(&base, &factory, &bench, &repls, TICK).await;

    steps
        .step()
        .await
        .expect("a failed enumeration still ends its attempt");
    assert_eq!(bench.reads(), 1, "the attempt read the bench and gave up");
    assert_eq!(
        board.with(|state| state.gets),
        0,
        "the failed attempt warmed nothing"
    );

    steps.step().await.expect("the next step's scan");
    wait_until("the warm-up the second scan queued", || {
        repl.with(|state| state.scripts.len()) == 1
    })
    .await;

    finish(&endpoint, task, &base).await;
}

/// A closed step source starts no further sweep and refuses the next step by name.
pub(super) async fn a_closed_source_refuses_the_next_step() {
    let base = scratch("warm-steps-closed");
    let factory = Arc::new(FakeFactory::default());
    let bench = FakeBench::new(&[(HW_ID, PORT)]);
    let repls = Arc::new(FakeRepls::default());
    let (endpoint, task, _log, mut steps) =
        start_stepped(&base, &factory, &bench, &repls, TICK).await;

    steps.close();
    tokio::time::sleep(QUIET).await;
    assert_eq!(
        bench.reads(),
        0,
        "a closed source starts no background sweep"
    );
    let error = steps
        .step()
        .await
        .expect_err("a closed source offers no step");
    assert!(
        error.contains("sweep step 1") && error.contains("the step source is closed"),
        "the failure names the incomplete step: {error}"
    );
    assert_eq!(bench.reads(), 0, "a refused step is not a scan");

    finish(&endpoint, task, &base).await;
}

/// A daemon that already stopped has no driver to accept a step.
pub(super) async fn a_step_after_the_daemon_stopped_is_refused() {
    let base = scratch("warm-steps-stopped");
    let factory = Arc::new(FakeFactory::default());
    let bench = FakeBench::new(&[(HW_ID, PORT)]);
    let repls = Arc::new(FakeRepls::default());
    let (endpoint, task, _log, mut steps) =
        start_stepped(&base, &factory, &bench, &repls, TICK).await;

    finish(&endpoint, task, &base).await;

    let error = steps
        .step()
        .await
        .expect_err("a stopped daemon accepts no step");
    assert!(
        error.contains("sweep step 1") && error.contains("the sweep driver is gone"),
        "the failure names the incomplete step: {error}"
    );
}

/// A fixture stopping while its driver waits for a step neither ticks nor hangs.
pub(super) async fn shutdown_releases_an_idle_step_driver() {
    let base = scratch("warm-steps-idle");
    let factory = Arc::new(FakeFactory::default());
    let bench = FakeBench::new(&[(HW_ID, PORT)]);
    let repls = Arc::new(FakeRepls::default());
    let (endpoint, task, _log, _steps) = start_stepped(&base, &factory, &bench, &repls, TICK).await;

    tokio::time::sleep(QUIET).await;
    assert_eq!(bench.reads(), 0, "an idle driver sweeps nothing");

    shut_down(&endpoint).await;
    let stopped = tokio::time::timeout(WAIT, task).await;
    let _ = std::fs::remove_dir_all(base.path());
    stopped
        .expect("a bounded stop")
        .expect("the daemon task")
        .expect("a clean stop");
}

/// A scan the daemon stops is never acknowledged as a finished one.
pub(super) async fn shutdown_does_not_acknowledge_an_unfinished_scan() {
    let base = scratch("warm-steps-unfinished");
    let factory = Arc::new(FakeFactory::default());
    let bench = FakeBench::new(&[(HW_ID, PORT)]);
    let repls = Arc::new(FakeRepls::default());
    let board = factory.board(PORT);
    board.with_mut(|state| {
        state.get = Some(Ok(published_package(b"def step():\n    print('board')\n")));
    });
    let held = HeldGate::hold(Arc::clone(&board.gate));
    let (endpoint, task, _log, mut steps) =
        start_stepped(&base, &factory, &bench, &repls, TICK).await;

    let pending = tokio::task::spawn_local(async move { steps.step().await });
    let filling = board.clone();
    wait_until("the scan's fill to reach the board", || {
        filling.with(|state| state.events.contains(&"get"))
    })
    .await;

    shut_down(&endpoint).await;
    let stopped = tokio::time::timeout(WAIT, task).await;
    drop(held);
    let _ = std::fs::remove_dir_all(base.path());
    stopped
        .expect("a bounded stop")
        .expect("the daemon task")
        .expect("a clean stop");

    let error = pending
        .await
        .expect("the step task")
        .expect_err("an aborted scan is not acknowledged");
    assert!(
        error.contains("sweep step 1")
            && error.contains("was not acknowledged: the sweep driver finished first"),
        "the failure names the incomplete step: {error}"
    );
}

/// A warm-up whose script raises reports nothing and records no digest, so the next
/// call delivers again and reports the raise as its own.
pub(super) async fn a_warm_up_that_raises_leaves_the_next_call_to_report_it() {
    let base = scratch("warm-raised");
    let cwd = plain_cwd(&base, "work");
    let factory = Arc::new(FakeFactory::default());
    let bench = FakeBench::new(&[(HW_ID, PORT)]);
    let repls = Arc::new(FakeRepls::default());
    let repl = repls.board(PORT);
    repl.answer(Ok(ReplReply {
        stderr: b"Traceback (most recent call last):\nValueError: bad\n".to_vec(),
        ..ReplReply::default()
    }));
    factory.board(PORT).with_mut(|state| {
        state.get = Some(Ok(published_package(b"def step():\n    print('board')\n")));
    });
    let (endpoint, task, _log) =
        start_warming(&base, control_with_repl(&factory, &bench, &repls)).await;

    wait_until("the sweep's warm-up to raise", || {
        repl.with(|state| state.scripts.len()) == 1
    })
    .await;

    let mut client = Client::connect(&endpoint).await;
    let devices = status_devices(&mut client, json!({}), 1).await;
    assert_eq!(devices[0]["reachable"], json!(true));

    repl.answer_delivery_failure(ReplReply {
        stderr: b"Traceback (most recent call last):\nValueError: bad\n".to_vec(),
        ..ReplReply::default()
    });
    let payload = failure(call_from(&mut client, &cwd, Some(HW_ID), 2).await);
    assert_eq!(payload.kind, ErrorKind::ConfigInvalid);
    assert!(
        payload.message.contains("ValueError: bad"),
        "the raise travels with the call: {payload:?}"
    );
    assert!(
        payload.message.contains("the script"),
        "the failure names the script, not the warm-up: {payload:?}"
    );
    assert_eq!(
        repl.with(|state| state.scripts.len()),
        2,
        "the raised warm-up recorded no digest, so the call delivered again"
    );

    finish(&endpoint, task, &base).await;
}

/// A board that stores no package is read once on its session: further sweeps
/// and requests issue no package read or reopen, and the call still reports
/// the absence without delivering a script.
pub(super) async fn a_warm_up_with_no_board_package_leaves_the_call_to_report_it() {
    let base = scratch("warm-package-absent");
    let factory = Arc::new(FakeFactory::default());
    let bench = FakeBench::new(&[(HW_ID, PORT)]);
    let repls = Arc::new(FakeRepls::default());
    let repl = repls.board(PORT);
    let board = factory.board(PORT);
    board.with_mut(|state| {
        state.get = Some(Err(ReadError::board(
            "path-unknown",
            "path-unknown: no such file",
        )));
    });
    let (endpoint, task, _log, mut steps) =
        start_stepped(&base, &factory, &bench, &repls, TICK).await;

    steps.step().await.expect("the first sweep fills the cache");
    assert_eq!(board.with(|state| state.gets), 1);
    assert!(
        repl.with(|state| state.scripts.is_empty()),
        "nothing was delivered over a board with no package"
    );

    for _ in 0..3 {
        steps.step().await.expect("a further sweep completes");
    }

    let mut client = Client::connect(&endpoint).await;
    let devices = status_devices(&mut client, json!({}), 1).await;
    assert_eq!(devices[0]["configured"], json!(false));

    let cwd = base.path().join("work");
    for id in [2, 3] {
        let payload = failure(call_from(&mut client, &cwd, Some(HW_ID), id).await);
        assert_eq!(payload.kind, ErrorKind::ConfigInvalid);
        assert!(
            payload.message.contains(PACKAGE_PATH) && payload.message.contains("stores no"),
            "the call reports the absence by its own rule: {payload:?}"
        );
    }

    assert_eq!(
        board.with(|state| (state.gets, state.opens, state.drops)),
        (1, 1, 0),
        "one package read filled the session, which further sweeps and requests reuse"
    );
    assert!(
        repl.with(|state| state.scripts.is_empty()),
        "no script was delivered by the sweeps or the calls"
    );

    finish(&endpoint, task, &base).await;
}

/// A fill whose control read fails ends that session like any read's failure, so
/// the next sweep retries it on a fresh session; no request's answer changes
/// because nobody asked the fill anything.
pub(super) async fn a_warm_ups_failed_control_read_leaves_the_session_for_the_next_request() {
    let base = scratch("warm-control-failure");
    let factory = Arc::new(FakeFactory::default());
    let bench = FakeBench::new(&[(HW_ID, PORT)]);
    let repls = Arc::new(FakeRepls::default());
    let repl = repls.board(PORT);
    let board = factory.board(PORT);
    board.with_mut(|state| {
        state.get = Some(Err(ReadError::transport("no response within 1000 ms")));
    });
    let (endpoint, task, _log) =
        start_warming(&base, control_with_repl(&factory, &bench, &repls)).await;

    wait_until("the fill to read the package", || {
        board.with(|state| state.gets) >= 1
    })
    .await;
    assert!(
        repl.with(|state| state.scripts.is_empty()),
        "no script was delivered: the failed read cached nothing to deliver"
    );

    wait_until("the sweep to retry the fill on a new session", || {
        board.with(|state| state.opens) >= 2 && board.with(|state| state.drops) >= 1
    })
    .await;

    let mut client = Client::connect(&endpoint).await;
    let devices = status_devices(&mut client, json!({}), 1).await;
    assert_eq!(devices[0]["reachable"], json!(true));

    let payload = failure(
        call(
            &mut client,
            METHOD_DEVICE_READ,
            json!({"device": HW_ID, "path": PACKAGE_PATH}),
            2,
        )
        .await,
    );
    assert_eq!(payload.kind, ErrorKind::ChannelOffline);
    assert!(
        payload.message.contains("no response within 1000 ms"),
        "{payload:?}"
    );

    finish(&endpoint, task, &base).await;
}

/// A board that enumerates only its control port is warmed at its first
/// enumeration like any board: the sweep delivers the cached script over the
/// control session's `repl:0` stream.
pub(super) async fn a_control_only_board_is_warmed_at_its_enumeration() {
    let base = scratch("warm-control-only");
    let factory = Arc::new(FakeFactory::default());
    let bench = FakeBench::new(&[(HW_ID, PORT)]);
    let repls = Arc::new(FakeRepls::default());
    let repl = repls.board(PORT);
    let board = factory.board(PORT);
    board.with_mut(|state| {
        state.get = Some(Ok(published_package(b"def step():\n    print('board')\n")));
    });
    let (endpoint, task, _log) =
        start_warming(&base, control_with_repl(&factory, &bench, &repls)).await;

    wait_until("the sweep to warm the board", || {
        repl.with(|state| state.scripts.len()) == 1
    })
    .await;

    let mut client = Client::connect(&endpoint).await;
    let devices = status_devices(&mut client, json!({}), 1).await;
    assert_eq!(devices[0]["reachable"], json!(true));
    assert_eq!(
        board.with(|state| state.gets),
        1,
        "exactly one fill was read over the control port, whatever the sweeps"
    );
    assert_eq!(
        repl.with(|state| state.opens),
        1,
        "the warm-up opened the session's one REPL"
    );
    assert!(
        repl.with(|state| state.functions.is_empty()),
        "a warm-up sends no function"
    );

    finish(&endpoint, task, &base).await;
}

/// The sweep's own bench failure is silent: no request's answer changes, because
/// nobody asked the sweep anything.
pub(super) async fn a_failed_sweep_changes_no_request_answer() {
    let base = scratch("warm-sweep-failure");
    let factory = Arc::new(FakeFactory::default());
    let bench = FakeBench::new(&[(HW_ID, PORT)]);
    let repls = Arc::new(FakeRepls::default());
    let (endpoint, task, _log) =
        start_warming(&base, control_with_repl(&factory, &bench, &repls)).await;

    let reads = bench.reads();
    bench.fail_once(DiscoveryError::discovery_failed(
        "cannot enumerate USB serial interfaces",
    ));
    wait_until("the sweep to meet the failure", || {
        bench.reads() >= reads + 2
    })
    .await;

    let mut client = Client::connect(&endpoint).await;
    let devices = status_devices(&mut client, json!({}), 1).await;
    assert_eq!(
        Value::Array(devices),
        json!([{
            "dut": HW_ID,
            "hw_id": HW_ID,
            "online": true,
            "configured": false,
            "reachable": true,
            "protocol": 0,
            "firmware": "0.1.0+fixture",
            "uptime": 4_296_201_863_u64,
            "mp_runtime": {"heartbeat": 4242}
        }]),
        "the failed sweep changed nothing a request reports"
    );

    finish(&endpoint, task, &base).await;
}

/// A read stays a pure read: `hand plugin info` sends one, so warming it would
/// execute a script that requirement says is never executed.
pub(super) async fn device_read_warms_nothing() {
    let base = scratch("warm-read-nothing");
    let factory = Arc::new(FakeFactory::default());
    let bench = FakeBench::new(&[(HW_ID, PORT)]);
    let repls = Arc::new(FakeRepls::default());
    let repl = repls.board(PORT);
    let package = published_package(b"def step():\n    print('board')\n");
    let board = factory.board(PORT);
    board.with_mut(|state| state.get = Some(Ok(package.clone())));
    let (endpoint, task, _log) = start_daemon_control_warming(
        &base,
        Arc::new(hand_daemon::SystemDiscovery),
        control_with_repl(&factory, &bench, &repls),
        NEVER,
    )
    .await;
    let mut client = Client::connect(&endpoint).await;

    let response = call(
        &mut client,
        METHOD_DEVICE_READ,
        json!({"device": HW_ID, "path": PACKAGE_PATH}),
        1,
    )
    .await;
    assert!(response.error.is_none(), "{response:?}");
    let answer: DeviceReadResult =
        serde_json::from_value(response.result.expect("a result")).expect("a read result");
    assert_eq!(answer.data.decode().expect("valid base64"), package);
    assert_eq!(
        repl.with(|state| state.opens),
        0,
        "the read opened no session"
    );
    assert!(
        repl.with(|state| state.scripts.is_empty()),
        "the read delivered no script"
    );

    let answer: DeviceRunResult = serde_json::from_value(
        call_from(&mut client, &base.path().join("work"), Some(HW_ID), 2)
            .await
            .result
            .expect("a result"),
    )
    .expect("a call result");
    assert_eq!(answer.source, CallSource::Board);
    assert!(
        answer.injected,
        "the call delivered, because no enumeration of its own warmed the board"
    );
    assert_eq!(
        repl.with(|state| state.scripts.len()),
        1,
        "one delivery, the call's: neither the read nor the call's enumeration warmed"
    );
    assert_eq!(
        board.with(|state| state.gets),
        1,
        "the call performed no package read of its own"
    );

    finish(&endpoint, task, &base).await;
}

/// A provision's answer carries its confirmed size without waiting for the
/// warm-up it enqueued, however slow that delivery answers.
pub(super) async fn a_provisions_answer_does_not_wait_for_its_warm_up() {
    let base = scratch("warm-provision-async");
    let factory = Arc::new(FakeFactory::default());
    let bench = FakeBench::new(&[(HW_ID, PORT)]);
    let repls = Arc::new(FakeRepls::default());
    let repl = repls.board(PORT);
    let board = factory.board(PORT);
    repl.set_delivery_delay(Duration::from_millis(600));
    board.with_mut(|state| {
        state.get = Some(Ok(published_package(b"def step():\n    print('board')\n")));
    });
    let (endpoint, task, _log) = start_daemon_control_warming(
        &base,
        Arc::new(hand_daemon::SystemDiscovery),
        control_with_repl(&factory, &bench, &repls),
        NEVER,
    )
    .await;
    let mut client = Client::connect(&endpoint).await;

    let package = published_package(b"def step():\n    print('board')\n");
    let started = std::time::Instant::now();
    let params = serde_json::to_value(DeviceProvisionParams {
        hw_id: HW_ID.to_owned(),
        path: PACKAGE_PATH.to_owned(),
        data: Bytes::from_bytes(&package),
        document: None,
    })
    .expect("provision parameters");
    let response = call(&mut client, METHOD_DEVICE_PROVISION, params, 1).await;
    assert!(response.error.is_none(), "{response:?}");
    assert_eq!(
        response.result.expect("a result"),
        json!({
            "hw_id": HW_ID,
            "path": PACKAGE_PATH,
            "size": package.len(),
        }),
        "the answer keeps its three members"
    );
    assert!(
        started.elapsed() < Duration::from_millis(400),
        "the answer answered before the slow warm-up: {:?}",
        started.elapsed()
    );

    wait_until("the enqueued warm-up to deliver", || {
        repl.with(|state| state.scripts.len()) == 1
    })
    .await;
    assert_eq!(
        board.with(|state| state.puts),
        1,
        "the warm-up delivered without reading the board back"
    );

    finish(&endpoint, task, &base).await;
}

/// A warm-up's reply output is discarded, so the next call's answer carries only
/// what its function printed.
pub(super) async fn a_warm_delivery_output_is_discarded() {
    let base = scratch("warm-output-discarded");
    let cwd = plain_cwd(&base, "work");
    let factory = Arc::new(FakeFactory::default());
    let bench = FakeBench::new(&[(HW_ID, PORT)]);
    let repls = Arc::new(FakeRepls::default());
    let repl = repls.board(PORT);
    factory.board(PORT).with_mut(|state| {
        state.get = Some(Ok(published_package(b"def step():\n    print('board')\n")));
    });
    repl.answer(Ok(ReplReply {
        stdout: b"warmed up\n".to_vec(),
        ..ReplReply::default()
    }));
    let (endpoint, task, _log) =
        start_warming(&base, control_with_repl(&factory, &bench, &repls)).await;
    wait_until("the sweep's warm-up to deliver", || {
        repl.with(|state| state.scripts.len()) == 1
    })
    .await;

    repl.answer(Ok(ReplReply {
        stdout: b"only mine\n".to_vec(),
        ..ReplReply::default()
    }));
    let mut client = Client::connect(&endpoint).await;
    let answer: DeviceRunResult = serde_json::from_value(
        call_from(&mut client, &cwd, Some(HW_ID), 1)
            .await
            .result
            .expect("a result"),
    )
    .expect("a call result");
    assert!(!answer.injected, "the warm-up was the delivery");
    assert_eq!(answer.stdout, "only mine\n");
    assert!(
        !answer.stdout.contains("warmed up"),
        "the delivery's output was discarded: {answer:?}"
    );

    finish(&endpoint, task, &base).await;
}

/// A call queued behind a warm-up is not charged for the wait: its budget starts at
/// its own first byte, so the two slow turns together outlast one 5 s budget and the
/// call still answers.
pub(super) async fn a_call_behind_a_slow_warm_up_keeps_its_budget() {
    let base = scratch("warm-slow-budget");
    let cwd = plain_cwd(&base, "work");
    let factory = Arc::new(FakeFactory::default());
    let bench = FakeBench::new(&[(HW_ID, PORT)]);
    let repls = Arc::new(FakeRepls::default());
    let repl = repls.board(PORT);
    factory.board(PORT).with_mut(|state| {
        state.get = Some(Ok(published_package(b"def step():\n    print('board')\n")));
    });
    let slow = Duration::from_millis(2_800);
    repl.set_delivery_delay(slow);
    repl.set_call_delay(slow);
    let (endpoint, task, _log) = start_daemon_control_warming(
        &base,
        Arc::new(hand_daemon::SystemDiscovery),
        control_with_repl(&factory, &bench, &repls),
        NEVER,
    )
    .await;

    let mut asking = Client::connect(&endpoint).await;
    asking.send_with(METHOD_DEVICE_STATUS, json!({}), 1).await;
    wait_until("the warm-up to start delivering", || {
        repl.with(|state| state.scripts.len()) == 1
    })
    .await;

    let mut calling = Client::connect(&endpoint).await;
    let started = Instant::now();
    calling
        .send_with(
            METHOD_DEVICE_RUN,
            json!({"device": HW_ID, "function": "step", "cwd": cwd.display().to_string()}),
            2,
        )
        .await;
    let status = asking
        .read_optional(Duration::from_secs(15))
        .await
        .expect("the status answers after the warm-up");
    assert!(status.error.is_none(), "{status:?}");
    let answer = calling
        .read_optional(Duration::from_secs(15))
        .await
        .expect("the queued call answers");
    let elapsed = started.elapsed();

    assert!(
        answer.error.is_none(),
        "the queueing time is not charged to the call: {answer:?}"
    );
    let answer: DeviceRunResult =
        serde_json::from_value(answer.result.expect("a result")).expect("a call result");
    assert_eq!(answer.function, "step");
    assert!(!answer.injected, "the warm-up was the delivery");
    assert_eq!(answer.stdout, "hello\n", "the function's own output");
    assert!(
        elapsed > Duration::from_secs(5),
        "the call waited out more than its whole budget behind the warm-up: {elapsed:?}"
    );

    finish(&endpoint, task, &base).await;
}

/// `device.provision` enqueues its warm-up without awaiting it: the answer arrives
/// with its three members while that delivery is still blocked on the board.
pub(super) async fn the_provision_answer_does_not_wait_for_the_warm_up() {
    let base = scratch("warm-provision-not-awaited");
    let factory = Arc::new(FakeFactory::default());
    let bench = FakeBench::new(&[(HW_ID, PORT)]);
    let repls = Arc::new(FakeRepls::default());
    let repl = repls.board(PORT);
    repl.hold_delivery();
    let (endpoint, task, _log) = start_daemon_control_warming(
        &base,
        Arc::new(hand_daemon::SystemDiscovery),
        control_with_repl(&factory, &bench, &repls),
        NEVER,
    )
    .await;
    let mut client = Client::connect(&endpoint).await;

    let package = published_package(b"def step():\n    print('board')\n");
    let params = serde_json::to_value(DeviceProvisionParams {
        hw_id: HW_ID.to_owned(),
        path: PACKAGE_PATH.to_owned(),
        data: Bytes::from_bytes(&package),
        document: None,
    })
    .expect("provision parameters");
    let response = call(&mut client, METHOD_DEVICE_PROVISION, params, 1).await;
    assert!(response.error.is_none(), "{response:?}");
    assert_eq!(
        response.result.expect("a result"),
        json!({
            "hw_id": HW_ID,
            "path": PACKAGE_PATH,
            "size": package.len(),
        }),
        "the answer keeps its three members and waits for no warm-up"
    );
    wait_until("the blocked warm-up to start delivering", || {
        repl.with(|state| state.scripts.len()) == 1
    })
    .await;
    assert_eq!(
        repl.with(|state| state.drops),
        0,
        "the exchange is still in flight, not abandoned"
    );

    repl.release_delivery();
    let answer: DeviceRunResult = serde_json::from_value(
        call_from(&mut client, &base.path().join("work"), Some(HW_ID), 2)
            .await
            .result
            .expect("a result"),
    )
    .expect("a call result");
    assert!(!answer.injected, "the released warm-up delivered the bytes");

    finish(&endpoint, task, &base).await;
}
