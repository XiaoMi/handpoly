mod common;

use std::collections::{HashMap, VecDeque};
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::{Arc, Mutex};

use hand_contracts::{
    Bytes, Device, DeviceList, ErrorKind, RequestId, DOMAIN_ERROR, INVALID_REQUEST,
    METHOD_DEVICE_LIST, METHOD_DEVICE_PROVISION, METHOD_NOT_FOUND,
};
use hand_daemon::{Discovery, DiscoveryError, PACKAGE_PATH};
use hand_test_support::fixtures::package;

use common::{
    case_local, scratch, shut_down, start_daemon_control, start_daemon_with, Client, Scratch, HW_ID,
};

struct FakeDiscovery {
    snapshots: Mutex<VecDeque<Result<DeviceList, DiscoveryError>>>,
    calls: AtomicUsize,
}

impl FakeDiscovery {
    fn new(snapshots: Vec<Result<DeviceList, DiscoveryError>>) -> Arc<Self> {
        Arc::new(Self {
            snapshots: Mutex::new(snapshots.into()),
            calls: AtomicUsize::new(0),
        })
    }

    fn calls(&self) -> usize {
        self.calls.load(Ordering::SeqCst)
    }
}

impl Discovery for FakeDiscovery {
    fn snapshot(&self, _boards: &[hand_daemon::Board]) -> Result<DeviceList, DiscoveryError> {
        self.calls.fetch_add(1, Ordering::SeqCst);
        let mut snapshots = self.snapshots.lock().expect("an unpoisoned queue");
        if snapshots.len() > 1 {
            snapshots.pop_front().expect("a scripted snapshot")
        } else {
            snapshots
                .front()
                .cloned()
                .expect("at least one scripted snapshot")
        }
    }
}

fn device(dut: &str, hw_id: &str, online: bool, configured: bool) -> Device {
    Device {
        dut: dut.to_owned(),
        hw_id: hw_id.to_owned(),
        online,
        configured,
    }
}

fn board(hw_id: &str) -> Device {
    device(hw_id, hw_id, true, false)
}

async fn device_list_ipc_success_returns_the_shared_list() {
    let base = scratch("device-list-success");
    let list = DeviceList::new(vec![
        board("05B8FFD649769855"),
        device("bench-lock", "1111111111111111", false, true),
    ]);
    let fake = FakeDiscovery::new(vec![Ok(list.clone())]);
    let (endpoint, task, _log) = start_daemon_with(&base, fake.clone()).await;
    let mut client = Client::connect(&endpoint).await;

    let response = client.call(METHOD_DEVICE_LIST, 1).await;
    let result = response.result.expect("a result");
    let decoded: DeviceList = serde_json::from_value(result.clone()).expect("a device list");
    assert_eq!(decoded, list);
    assert_eq!(
        result,
        serde_json::json!({"devices": [
            {"dut": "05B8FFD649769855", "hw_id": "05B8FFD649769855",
             "online": true, "configured": false},
            {"dut": "bench-lock", "hw_id": "1111111111111111",
             "online": false, "configured": true}
        ]}),
        "the answer is the shared {{devices}} shape"
    );
    assert_eq!(fake.calls(), 1);

    drop(client);
    shut_down(&endpoint).await;
    task.await.expect("the daemon task").expect("a clean stop");
    let _ = std::fs::remove_dir_all(&base);
}

async fn device_list_ipc_config_error_answers_minus_32000_with_data() {
    let base = scratch("device-list-config-error");
    let failure = DiscoveryError::config_invalid("duplicate hw_id in a.json and b.json")
        .with_hint("edit one of the two files");
    let fake = FakeDiscovery::new(vec![Err(failure.clone())]);
    let (endpoint, task, _log) = start_daemon_with(&base, fake).await;
    let mut client = Client::connect(&endpoint).await;

    let response = client.call(METHOD_DEVICE_LIST, 2).await;
    assert!(response.result.is_none(), "a failure has no result");
    let error = response.error.expect("an error response");
    assert_eq!(error.code, DOMAIN_ERROR);
    assert_eq!(error.code, -32000);
    assert_eq!(error.message, failure.rpc_message());
    let data = error.data.expect("a structured payload");
    assert_eq!(data.kind, ErrorKind::ConfigInvalid);
    assert_eq!(data.kind.as_str(), "config-invalid");
    assert_eq!(data.message, failure.message);
    assert_eq!(data.hint.as_deref(), Some("edit one of the two files"));

    drop(client);
    shut_down(&endpoint).await;
    task.await.expect("the daemon task").expect("a clean stop");
    let _ = std::fs::remove_dir_all(&base);
}

async fn device_list_ipc_discovery_error_answers_minus_32000_with_data() {
    let base = scratch("device-list-discovery-error");
    let failure = DiscoveryError::discovery_failed("cannot enumerate USB serial interfaces");
    let fake = FakeDiscovery::new(vec![Err(failure.clone())]);
    let (endpoint, task, _log) = start_daemon_with(&base, fake).await;
    let mut client = Client::connect(&endpoint).await;

    let response = client.call(METHOD_DEVICE_LIST, 3).await;
    assert!(response.result.is_none(), "a failure has no result");
    let error = response.error.expect("an error response");
    assert_eq!(error.code, DOMAIN_ERROR);
    assert_eq!(error.message, failure.rpc_message());
    let data = error.data.expect("a structured payload");
    assert_eq!(data.kind, ErrorKind::DeviceDiscoveryFailed);
    assert_eq!(data.kind.as_str(), "device-discovery-failed");
    assert_eq!(data.message, failure.message);
    assert_eq!(data.hint, None);

    drop(client);
    shut_down(&endpoint).await;
    task.await.expect("the daemon task").expect("a clean stop");
    let _ = std::fs::remove_dir_all(&base);
}

async fn device_list_ipc_unknown_method_stays_method_not_found() {
    let base = scratch("device-list-unknown");
    let fake = FakeDiscovery::new(vec![Ok(DeviceList::new(Vec::new()))]);
    let (endpoint, task, _log) = start_daemon_with(&base, fake.clone()).await;
    let mut client = Client::connect(&endpoint).await;

    let response = client.call("device.unknown", 4).await;
    let error = response.error.expect("an error response");
    assert_eq!(error.code, METHOD_NOT_FOUND);
    let data = error.data.expect("a structured payload");
    assert_eq!(data.kind.as_str(), "unknown-method");
    assert!(data.message.contains("device.unknown"), "{}", data.message);
    assert_eq!(fake.calls(), 0, "an unknown method must not discover");

    drop(client);
    shut_down(&endpoint).await;
    task.await.expect("the daemon task").expect("a clean stop");
    let _ = std::fs::remove_dir_all(&base);
}

async fn device_list_ipc_second_snapshot_changes() {
    let base = scratch("device-list-fresh");
    let first = DeviceList::new(vec![board("05B8FFD649769855")]);
    let second = DeviceList::new(vec![device("bench-lock", "05B8FFD649769855", true, true)]);
    let fake = FakeDiscovery::new(vec![Ok(first.clone()), Ok(second.clone())]);
    let (endpoint, task, _log) = start_daemon_with(&base, fake.clone()).await;
    let mut client = Client::connect(&endpoint).await;

    let first_answer: DeviceList = serde_json::from_value(
        client
            .call(METHOD_DEVICE_LIST, 5)
            .await
            .result
            .expect("a result"),
    )
    .expect("a device list");
    let second_answer: DeviceList = serde_json::from_value(
        client
            .call(METHOD_DEVICE_LIST, 6)
            .await
            .result
            .expect("a result"),
    )
    .expect("a device list");

    assert_eq!(first_answer, first);
    assert_eq!(second_answer, second);
    assert_ne!(first_answer, second_answer);
    assert_eq!(fake.calls(), 2, "each request takes a fresh snapshot");

    drop(client);
    shut_down(&endpoint).await;
    task.await.expect("the daemon task").expect("a clean stop");
    let _ = std::fs::remove_dir_all(&base);
}

/// A request that omits `params` is the normal parameter-free call.
async fn device_list_ipc_accepts_omitted_params() {
    let base = scratch("device-list-params-omitted");
    let list = DeviceList::new(vec![board("05B8FFD649769855")]);
    let fake = FakeDiscovery::new(vec![Ok(list.clone())]);
    let (endpoint, task, _log) = start_daemon_with(&base, fake.clone()).await;
    let mut client = Client::connect(&endpoint).await;

    client
        .send_raw(r#"{"jsonrpc":"2.0","id":21,"method":"device.list"}"#)
        .await;
    let response = client.read().await;
    assert_eq!(response.id, Some(RequestId::Number(21)));
    let decoded: DeviceList =
        serde_json::from_value(response.result.expect("a result")).expect("a device list");
    assert_eq!(decoded, list);
    assert_eq!(fake.calls(), 1);

    drop(client);
    shut_down(&endpoint).await;
    task.await.expect("the daemon task").expect("a clean stop");
    let _ = std::fs::remove_dir_all(&base);
}

/// An explicit `"params": null` is the same parameter-free call.
async fn device_list_ipc_accepts_explicit_null_params() {
    let base = scratch("device-list-params-null");
    let list = DeviceList::new(vec![board("05B8FFD649769855")]);
    let fake = FakeDiscovery::new(vec![Ok(list.clone())]);
    let (endpoint, task, _log) = start_daemon_with(&base, fake.clone()).await;
    let mut client = Client::connect(&endpoint).await;

    client
        .send_raw(r#"{"jsonrpc":"2.0","id":22,"method":"device.list","params":null}"#)
        .await;
    let response = client.read().await;
    assert_eq!(response.id, Some(RequestId::Number(22)));
    let decoded: DeviceList =
        serde_json::from_value(response.result.expect("a result")).expect("a device list");
    assert_eq!(decoded, list);
    assert_eq!(fake.calls(), 1);

    drop(client);
    shut_down(&endpoint).await;
    task.await.expect("the daemon task").expect("a clean stop");
    let _ = std::fs::remove_dir_all(&base);
}

/// Any other `params` value is rejected as `invalid-request` before discovery.
async fn device_list_ipc_rejects_non_null_params() {
    let base = scratch("device-list-params-present");
    let fake = FakeDiscovery::new(vec![Ok(DeviceList::new(vec![board("05B8FFD649769855")]))]);
    let (endpoint, task, _log) = start_daemon_with(&base, fake.clone()).await;
    let mut client = Client::connect(&endpoint).await;

    client
        .send_raw(r#"{"jsonrpc":"2.0","id":23,"method":"device.list","params":{"verbose":true}}"#)
        .await;
    let response = client.read().await;
    assert_eq!(response.id, Some(RequestId::Number(23)));
    assert!(
        response.result.is_none(),
        "a rejected request has no result"
    );
    let error = response.error.expect("an error response");
    assert_eq!(error.code, INVALID_REQUEST);
    assert_eq!(error.code, -32600);
    let data = error.data.expect("a structured payload");
    assert_eq!(data.kind.as_str(), "invalid-request");
    assert!(
        data.message.contains("takes no parameters"),
        "{}",
        data.message
    );
    assert_eq!(fake.calls(), 0, "a parameterized request must not discover");

    drop(client);
    shut_down(&endpoint).await;
    task.await.expect("the daemon task").expect("a clean stop");
    let _ = std::fs::remove_dir_all(&base);
}

const PORT: &str = "/dev/hand-control-stand-in";

#[derive(Default, Clone)]
struct StandInState {
    stored: Vec<u8>,
    gets: usize,
}

struct StandInPort {
    state: Arc<Mutex<StandInState>>,
}

impl hand_daemon::ControlBackend for StandInPort {
    fn ping(&mut self) -> Result<hand_daemon::PingReading, String> {
        Err("not scripted".to_owned())
    }

    fn describe(
        &mut self,
    ) -> Result<hand_control_link::message::DescribeResult, hand_daemon::DescribeError> {
        Err(hand_daemon::DescribeError::transport("not scripted"))
    }

    fn put_file(&mut self, _path: &str, data: &[u8]) -> Result<(), String> {
        self.state.lock().expect("the stand-in").stored = data.to_vec();
        Ok(())
    }

    fn get_file(&mut self, _path: &str) -> Result<Vec<u8>, hand_daemon::ReadError> {
        let mut state = self.state.lock().expect("the stand-in");
        state.gets += 1;
        Ok(state.stored.clone())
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

#[derive(Default)]
struct StandInFactory {
    boards: Mutex<HashMap<String, Arc<Mutex<StandInState>>>>,
}

impl StandInFactory {
    fn board(&self, port: &str) -> Arc<Mutex<StandInState>> {
        self.boards
            .lock()
            .expect("the stand-in factory")
            .entry(port.to_owned())
            .or_default()
            .clone()
    }
}

impl hand_daemon::ControlBackendFactory for StandInFactory {
    fn open(
        &self,
        port: &str,
        _sink: std::sync::Arc<dyn hand_control_link::link::StreamSink>,
    ) -> Result<Box<dyn hand_daemon::ControlBackend>, String> {
        Ok(Box::new(StandInPort {
            state: self.board(port),
        }))
    }
}

struct StandInBench(Mutex<Vec<hand_daemon::Board>>);

impl hand_daemon::BenchSource for StandInBench {
    fn bench(&self) -> Result<hand_daemon::Bench, DiscoveryError> {
        Ok(hand_daemon::Bench {
            boards: self.0.lock().expect("the stand-in bench").clone(),
        })
    }
}

/// The board's package decides `dut` and `configured`, from any directory, with
/// no file written and no control read on the list path.
async fn device_list_derives_dut_and_configured_from_the_stand_in_package() {
    let base: Scratch = scratch("device-list-stand-in");
    let factory = Arc::new(StandInFactory::default());
    let bench = Arc::new(StandInBench(Mutex::new(vec![hand_daemon::Board {
        hw_id: HW_ID.to_owned(),
        control_port: PORT.to_owned(),
        model: None,
    }])));
    let backends: Arc<dyn hand_daemon::ControlBackendFactory> = factory.clone();
    let source: Arc<dyn hand_daemon::BenchSource> = bench.clone();
    let control = Arc::new(hand_daemon::Control::with(backends, source));
    let (endpoint, task, _log) = start_daemon_control(&base, control).await;
    let mut client = Client::connect(&endpoint).await;

    let decoded: DeviceList = serde_json::from_value(
        client
            .call(METHOD_DEVICE_LIST, 1)
            .await
            .result
            .expect("a result"),
    )
    .expect("a device list");
    assert_eq!(decoded.devices, [device(HW_ID, HW_ID, true, false)]);
    assert_eq!(
        factory.board(PORT).lock().expect("the stand-in").gets,
        0,
        "device.list performs no control read"
    );

    let published = package(&[
        (
            hand_daemon::plugin_package::MANIFEST_TYPE,
            br#"{"model":"lock","script":"actions.py"}"#,
        ),
        (hand_daemon::plugin_package::SCRIPT_TYPE, b"print(1)\n"),
        (hand_daemon::plugin_package::CHANNELS_TYPE, b"\x80"),
    ]);
    let params = serde_json::json!({
        "hw_id": HW_ID,
        "path": PACKAGE_PATH,
        "data": Bytes::from_bytes(&published).as_str(),
    });
    let response = client.call_with(METHOD_DEVICE_PROVISION, params, 2).await;
    assert!(response.error.is_none(), "{response:?}");
    let decoded: DeviceList = serde_json::from_value(
        client
            .call(METHOD_DEVICE_LIST, 3)
            .await
            .result
            .expect("a result"),
    )
    .expect("a device list");
    assert_eq!(decoded.devices, [device("lock", HW_ID, true, true)]);
    let gets_after_provision = factory.board(PORT).lock().expect("the stand-in").gets;

    let decoded: DeviceList = serde_json::from_value(
        client
            .call(METHOD_DEVICE_LIST, 4)
            .await
            .result
            .expect("a result"),
    )
    .expect("a device list");
    assert_eq!(decoded.devices, [device("lock", HW_ID, true, true)]);
    assert_eq!(
        factory.board(PORT).lock().expect("the stand-in").gets,
        gets_after_provision,
        "device.list reads the cache only, never the board"
    );

    assert!(
        !base.join("config").exists(),
        "no configuration home exists"
    );
    let stray: Vec<_> = std::fs::read_dir(&base)
        .expect("the scratch root")
        .filter_map(Result::ok)
        .map(|entry| entry.file_name().to_string_lossy().into_owned())
        .filter(|name| name.ends_with(".json"))
        .collect();
    assert!(stray.is_empty(), "no DUT file was written: {stray:?}");

    drop(client);
    shut_down(&endpoint).await;
    task.await.expect("the daemon task").expect("a clean stop");
    let _ = std::fs::remove_dir_all(&base);
}

/// `device.list` answers the shared list for an omitted, `null` or explicit
/// parameter object, and the stand-in's package decides `dut` and `configured`.
#[tokio::test]
async fn device_list_answers_the_shared_list() {
    case_local(
        "the shared list",
        device_list_ipc_success_returns_the_shared_list(),
    )
    .await;
    case_local("omitted params", device_list_ipc_accepts_omitted_params()).await;
    case_local(
        "explicit null params",
        device_list_ipc_accepts_explicit_null_params(),
    )
    .await;
    case_local(
        "the stand-in's package decides",
        device_list_derives_dut_and_configured_from_the_stand_in_package(),
    )
    .await;
}

/// Each source failure is answered as `-32000` with its own data.
#[tokio::test]
async fn device_list_answers_each_source_failure_with_minus_32000() {
    case_local(
        "a configuration error",
        device_list_ipc_config_error_answers_minus_32000_with_data(),
    )
    .await;
    case_local(
        "a discovery error",
        device_list_ipc_discovery_error_answers_minus_32000_with_data(),
    )
    .await;
}

/// An unknown method stays `method-not-found`, and a non-null parameter object is
/// refused.
#[tokio::test]
async fn device_list_keeps_method_not_found_and_refuses_non_null_params() {
    case_local(
        "an unknown method",
        device_list_ipc_unknown_method_stays_method_not_found(),
    )
    .await;
    case_local("non-null params", device_list_ipc_rejects_non_null_params()).await;
}

/// Consecutive requests see a changed snapshot.
#[tokio::test]
async fn device_list_snapshot_changes_between_requests() {
    case_local(
        "a second snapshot",
        device_list_ipc_second_snapshot_changes(),
    )
    .await;
}
