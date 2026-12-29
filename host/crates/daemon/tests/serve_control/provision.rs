use std::sync::Arc;

use hand_contracts::{
    Bytes, DeviceProvisionParams, ErrorKind, DOMAIN_ERROR, INVALID_REQUEST,
    METHOD_DEVICE_PROVISION, METHOD_DEVICE_STATUS,
};

use hand_daemon::control::ReadError;

use serde_json::json;

use crate::common::{
    scratch, start_daemon_control, start_daemon_control_channels, Client, DeclaredChannels, SWD0,
};

use crate::fixtures::{
    call, control, failure, finish, wait_until, FakeBench, FakeFactory, HW_ID, PACKAGE_PATH, PORT,
    QUIET, WAIT,
};

use hand_daemon::channel::config::DeclaredChannel;
use hand_daemon::plugin_package::{CHANNELS_TYPE, MANIFEST_TYPE, SCRIPT_TYPE};

use hand_contracts::ChannelTransport;
use hand_test_support::fixtures::package;

/// A provision publishes and confirms the package inside one turn, then answers
/// the board, path and confirmed size.
pub(super) async fn device_provision_publishes_and_confirms_in_one_turn() {
    let base = scratch("control-provision-success");
    let factory = Arc::new(FakeFactory::default());
    let bench = FakeBench::new(&[(HW_ID, PORT)]);
    let (endpoint, task, _log) = start_daemon_control(&base, control(&factory, &bench)).await;
    let mut client = Client::connect(&endpoint).await;

    let package = b"HPKG a small package";
    let params = serde_json::to_value(DeviceProvisionParams {
        hw_id: HW_ID.to_owned(),
        path: PACKAGE_PATH.to_owned(),
        data: Bytes::from_bytes(package),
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
        })
    );

    let board = factory.board(PORT);
    assert_eq!(
        board.with(|state| state.events.clone()),
        ["put", "get"],
        "the write and the read-back are one turn"
    );
    assert_eq!(board.with(|state| state.stored.clone()), package.to_vec());

    finish(&endpoint, task, &base).await;
}

/// A board with no enumerated port fails as `device-provision-failed`, names the
/// board and the published path, and opens nothing.
pub(super) async fn device_provision_reports_a_missing_port() {
    let base = scratch("control-provision-no-port");
    let factory = Arc::new(FakeFactory::default());
    let bench = FakeBench::new(&[]);
    let (endpoint, task, _log) = start_daemon_control(&base, control(&factory, &bench)).await;
    let mut client = Client::connect(&endpoint).await;

    let response = call(
        &mut client,
        METHOD_DEVICE_PROVISION,
        json!({"hw_id": HW_ID, "path": PACKAGE_PATH, "data": "SFBLRw=="}),
        1,
    )
    .await;
    let error = response.error.expect("an error response");
    assert_eq!(error.code, DOMAIN_ERROR);
    assert_eq!(
        error.message, "device provisioning failed",
        "the summary names this failure, not discovery"
    );
    let payload = error.data.expect("a structured payload");
    assert_eq!(payload.kind, ErrorKind::DeviceProvisionFailed);
    assert!(payload.message.contains(HW_ID), "{payload:?}");
    assert!(payload.message.contains(PACKAGE_PATH), "{payload:?}");
    assert!(payload.hint.is_some(), "the failure suggests a next step");

    finish(&endpoint, task, &base).await;
}

/// An open failure is `device-provision-failed` and names the port and the
/// board.
pub(super) async fn device_provision_reports_an_open_failure() {
    let base = scratch("control-provision-open");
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
            METHOD_DEVICE_PROVISION,
            json!({"hw_id": HW_ID, "path": PACKAGE_PATH, "data": "SFBLRw=="}),
            1,
        )
        .await,
    );
    assert_eq!(payload.kind, ErrorKind::DeviceProvisionFailed);
    assert!(
        payload
            .message
            .contains("cannot open the control port /dev/hand-control-a"),
        "{payload:?}"
    );
    assert!(payload.message.contains("occupied"), "{payload:?}");
    assert!(payload.message.contains(HW_ID), "{payload:?}");

    finish(&endpoint, task, &base).await;
}

/// A refused put carries the board's message and stops before the read-back.
pub(super) async fn device_provision_reports_a_refused_put() {
    let base = scratch("control-provision-put");
    let factory = Arc::new(FakeFactory::default());
    let bench = FakeBench::new(&[(HW_ID, PORT)]);
    let board = factory.board(PORT);
    board.with_mut(|state| state.put = Some(Err("store-full: the store is full".to_owned())));
    let (endpoint, task, _log) = start_daemon_control(&base, control(&factory, &bench)).await;
    let mut client = Client::connect(&endpoint).await;

    let payload = failure(
        call(
            &mut client,
            METHOD_DEVICE_PROVISION,
            json!({"hw_id": HW_ID, "path": PACKAGE_PATH, "data": "SFBLRw=="}),
            1,
        )
        .await,
    );
    assert_eq!(payload.kind, ErrorKind::DeviceProvisionFailed);
    assert!(payload.message.contains("the store is full"), "{payload:?}");
    assert!(payload.message.contains(PACKAGE_PATH), "{payload:?}");
    assert!(payload.message.contains(HW_ID), "{payload:?}");
    assert_eq!(board.with(|state| state.gets), 0, "no read-back follows");

    finish(&endpoint, task, &base).await;
}

/// A failed read-back carries its own reason and reports no success.
pub(super) async fn device_provision_reports_a_failed_read_back() {
    let base = scratch("control-provision-get");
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

    let payload = failure(
        call(
            &mut client,
            METHOD_DEVICE_PROVISION,
            json!({"hw_id": HW_ID, "path": PACKAGE_PATH, "data": "SFBLRw=="}),
            1,
        )
        .await,
    );
    assert_eq!(payload.kind, ErrorKind::DeviceProvisionFailed);
    assert!(payload.message.contains("path-unknown"), "{payload:?}");
    assert!(payload.message.contains(PACKAGE_PATH), "{payload:?}");

    finish(&endpoint, task, &base).await;
}

/// Bytes that read back different fail as `device-provision-failed` and name the
/// sizes and the path.
pub(super) async fn device_provision_reports_a_read_back_mismatch() {
    let base = scratch("control-provision-mismatch");
    let factory = Arc::new(FakeFactory::default());
    let bench = FakeBench::new(&[(HW_ID, PORT)]);
    let board = factory.board(PORT);
    board.with_mut(|state| state.get = Some(Ok(b"HPKG other".to_vec())));
    let (endpoint, task, _log) = start_daemon_control(&base, control(&factory, &bench)).await;
    let mut client = Client::connect(&endpoint).await;

    let payload = failure(
        call(
            &mut client,
            METHOD_DEVICE_PROVISION,
            json!({"hw_id": HW_ID, "path": PACKAGE_PATH, "data": "SFBLUg=="}),
            1,
        )
        .await,
    );
    assert_eq!(payload.kind, ErrorKind::DeviceProvisionFailed);
    assert!(
        payload.message.contains("4-byte package read back differs"),
        "{payload:?}"
    );
    assert!(payload.message.contains(PACKAGE_PATH), "{payload:?}");
    assert_eq!(board.with(|state| state.puts), 1);
    assert_eq!(board.with(|state| state.gets), 1);

    finish(&endpoint, task, &base).await;
}

/// A payload that is not base64 is `invalid-request` before a port is opened,
/// the same contract `channel.send` has.
pub(super) async fn device_provision_rejects_a_malformed_payload() {
    let base = scratch("control-provision-base64");
    let factory = Arc::new(FakeFactory::default());
    let bench = FakeBench::new(&[(HW_ID, PORT)]);
    let (endpoint, task, _log) = start_daemon_control(&base, control(&factory, &bench)).await;
    let mut client = Client::connect(&endpoint).await;

    let response = call(
        &mut client,
        METHOD_DEVICE_PROVISION,
        json!({"hw_id": HW_ID, "path": PACKAGE_PATH, "data": "not base64!"}),
        1,
    )
    .await;
    let error = response.error.expect("an error response");
    assert_eq!(error.code, INVALID_REQUEST);
    let payload = error.data.expect("a structured payload");
    assert_eq!(payload.kind, ErrorKind::InvalidRequest);
    assert!(payload.message.contains("not valid base64"), "{payload:?}");
    assert_eq!(factory.board(PORT).with(|state| state.opens), 0);

    finish(&endpoint, task, &base).await;
}

/// No other request for the board starts between the write and the read-back:
/// a status for the same board waits for the whole provision turn.
pub(super) async fn device_provision_serializes_with_status_for_the_same_board() {
    let base = scratch("control-provision-serialized");
    let factory = Arc::new(FakeFactory::default());
    let bench = FakeBench::new(&[(HW_ID, PORT)]);
    let board = factory.board(PORT);
    board.gate.hold();
    let (endpoint, task, _log) = start_daemon_control(&base, control(&factory, &bench)).await;

    let mut provisioning = Client::connect(&endpoint).await;
    provisioning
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

    let mut asking = Client::connect(&endpoint).await;
    asking
        .send_with(METHOD_DEVICE_STATUS, json!({"dut": HW_ID}), 2)
        .await;
    assert!(
        asking.read_optional(QUIET).await.is_none(),
        "the status may not be served inside the provision turn"
    );
    assert!(
        !board.with(|state| state.events.contains(&"ping")),
        "no ping may land between the write and the read-back"
    );

    board.gate.release();
    let provisioned = provisioning
        .read_optional(WAIT)
        .await
        .expect("the provision answers");
    assert!(provisioned.error.is_none(), "{provisioned:?}");
    let devices = asking
        .read_optional(WAIT)
        .await
        .expect("the queued status answers");
    assert!(devices.error.is_none(), "{devices:?}");
    assert_eq!(
        board.with(|state| state.events.clone()),
        ["put", "get", "ping"],
        "the provision turn finished before the status started"
    );

    finish(&endpoint, task, &base).await;
}

fn document_package(channels: &str) -> Vec<u8> {
    package(&[
        (
            MANIFEST_TYPE,
            format!("{{\"model\":\"lock\",\"script\":\"actions.py\",\"channels\":[{channels}]}}")
                .as_bytes(),
        ),
        (SCRIPT_TYPE, b"def step():\n    print('board')\n"),
        (CHANNELS_TYPE, b"\x80"),
    ])
}

/// The setup-time defence: an entry for a declared channel whose member the
/// live transport does not define - or whose flow control the firmware-driven
/// UART cannot carry - fails the provision as `config-invalid` naming the file,
/// the channel and the member, before anything is published, while an entry for
/// a channel the device does not declare publishes as it always has.
pub(super) async fn device_provision_judges_entries_against_the_live_declarations() {
    let document = "/tmp/bench/product/plugin.json";
    let declared = DeclaredChannels::new(vec![(
        SWD0,
        DeclaredChannel {
            transport: ChannelTransport::Uart,
            firmware_driven: true,
            stream: None,
        },
    )]);

    let base = scratch("setup-judges-refusal");
    let factory = Arc::new(FakeFactory::default());
    let bench = FakeBench::new(&[(HW_ID, PORT)]);
    let package = document_package(r#"{"channel":"swd:0","flow_control":"hardware"}"#);
    let (endpoint, task, _log) =
        start_daemon_control_channels(&base, declared.clone(), control(&factory, &bench)).await;
    let mut client = Client::connect(&endpoint).await;
    let params = serde_json::to_value(DeviceProvisionParams {
        hw_id: HW_ID.to_owned(),
        path: PACKAGE_PATH.to_owned(),
        data: Bytes::from_bytes(&package),
        document: Some(document.to_owned()),
    })
    .expect("provision parameters");
    let payload = failure(call(&mut client, METHOD_DEVICE_PROVISION, params, 1).await);
    assert_eq!(payload.kind, ErrorKind::ConfigInvalid);
    assert!(payload.message.contains(document), "{payload:?}");
    assert!(payload.message.contains("swd:0"), "{payload:?}");
    assert!(payload.message.contains("flow_control"), "{payload:?}");
    assert_eq!(
        factory.board(PORT).with(|state| state.events.clone()),
        Vec::<String>::new(),
        "nothing was published: the device keeps its previously published package"
    );
    finish(&endpoint, task, &base).await;

    let base = scratch("setup-judges-undeclared");
    let factory = Arc::new(FakeFactory::default());
    let bench = FakeBench::new(&[(HW_ID, PORT)]);
    let package = document_package(r#"{"channel":"serial:0"}"#);
    let (endpoint, task, _log) =
        start_daemon_control_channels(&base, declared, control(&factory, &bench)).await;
    let mut client = Client::connect(&endpoint).await;
    let params = serde_json::to_value(DeviceProvisionParams {
        hw_id: HW_ID.to_owned(),
        path: PACKAGE_PATH.to_owned(),
        data: Bytes::from_bytes(&package),
        document: Some(document.to_owned()),
    })
    .expect("provision parameters");
    let response = call(&mut client, METHOD_DEVICE_PROVISION, params, 1).await;
    assert!(response.error.is_none(), "{response:?}");
    assert_eq!(
        factory.board(PORT).with(|state| state.events.clone()),
        ["put", "get"],
        "the undeclared entry publishes and the package is written"
    );
    finish(&endpoint, task, &base).await;
}
