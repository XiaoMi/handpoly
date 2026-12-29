use std::collections::HashMap;

use std::sync::atomic::{AtomicUsize, Ordering};

use std::sync::{Arc, Mutex};

use std::time::Duration;

use hand_contracts::{
    render_call_expression, CallArg, DeviceList, DeviceReadResult, ErrorPayload, Response,
    METHOD_DEVICE_READ, METHOD_DEVICE_RUN, METHOD_DEVICE_STATUS,
};

use hand_daemon::plugin_package::{CHANNELS_TYPE, MANIFEST_TYPE, SCRIPT_TYPE};

use hand_daemon::repl::{ReplBackend, ReplBackendFactory, ReplError, ReplReply, ReplTransport};

use hand_daemon::{
    Bench, BenchSource, Control, ControlBackendFactory, Discovery, DiscoveryError, Endpoint,
};

use hand_test_support::control_board::Gate;
use hand_test_support::fixtures::package;

use serde_json::{json, Value};

use tokio::time::Instant;

use crate::common::{
    shut_down, start_daemon_control_warming, start_daemon_control_warming_steps, Client, Scratch,
    SweepSteps,
};

pub(super) use crate::common::{HW_ID, OTHER_HW_ID};
pub(super) use hand_test_support::control_board::FakeFactory;
pub(super) const PORT: &str = "/dev/hand-control-a";
pub(super) const OTHER_PORT: &str = "/dev/hand-control-b";
pub(super) const PACKAGE_PATH: &str = "/product/plugin.pkg";
pub(super) const WAIT: Duration = Duration::from_secs(5);
pub(super) const QUIET: Duration = Duration::from_millis(80);

pub(super) struct HeldGate(Arc<Gate>);

impl HeldGate {
    pub(super) fn hold(gate: Arc<Gate>) -> Self {
        gate.hold();
        Self(gate)
    }
}

impl Drop for HeldGate {
    fn drop(&mut self) {
        self.0.release();
    }
}

pub(super) struct FakeBench {
    bench: Mutex<Bench>,
    failure: Mutex<Option<DiscoveryError>>,
    reads: AtomicUsize,
}

impl FakeBench {
    pub(super) fn new(ports: &[(&str, &str)]) -> Arc<Self> {
        let mut bench = Bench::default();
        for (hw_id, port) in ports {
            bench.boards.push(hand_daemon::Board {
                hw_id: (*hw_id).to_owned(),
                control_port: (*port).to_owned(),
                model: None,
            });
        }
        Arc::new(Self {
            bench: Mutex::new(bench),
            failure: Mutex::new(None),
            reads: AtomicUsize::new(0),
        })
    }

    pub(super) fn reads(&self) -> usize {
        self.reads.load(Ordering::SeqCst)
    }

    pub(super) fn set_ports(&self, ports: &[(&str, &str)]) {
        let mut bench = self.bench.lock().expect("the bench");
        bench.boards.clear();
        for (hw_id, port) in ports {
            bench.boards.push(hand_daemon::Board {
                hw_id: (*hw_id).to_owned(),
                control_port: (*port).to_owned(),
                model: None,
            });
        }
    }

    pub(super) fn fail_once(&self, error: DiscoveryError) {
        *self.failure.lock().expect("the bench") = Some(error);
    }
}

impl BenchSource for FakeBench {
    fn bench(&self) -> Result<Bench, DiscoveryError> {
        self.reads.fetch_add(1, Ordering::SeqCst);
        if let Some(error) = self.failure.lock().expect("the bench").take() {
            return Err(error);
        }
        Ok(self.bench.lock().expect("the bench").clone())
    }
}

pub(super) fn control(factory: &Arc<FakeFactory>, bench: &Arc<FakeBench>) -> Arc<Control> {
    let backends: Arc<dyn ControlBackendFactory> = factory.clone();
    let bench: Arc<dyn BenchSource> = bench.clone();
    Arc::new(Control::with(backends, bench))
}

#[derive(Default)]
pub(super) struct ReplState {
    pub(super) open_error: Option<String>,
    pub(super) answer: Option<Result<ReplReply, ReplError>>,
    delivery_failed: bool,
    delivery_delay: Duration,
    call_delay: Duration,
    pub(super) delivery_gate: Arc<Gate>,
    reset_error: Option<String>,
    pub(super) resets: usize,
    pub(super) scripts: Vec<Vec<u8>>,
    pub(super) functions: Vec<String>,
    pub(super) calls: Vec<String>,
    pub(super) opens: usize,
    pub(super) drops: usize,
}

#[derive(Clone, Default)]
pub(super) struct ReplBoard {
    state: Arc<Mutex<ReplState>>,
}

impl ReplBoard {
    pub(super) fn with<R>(&self, read: impl FnOnce(&ReplState) -> R) -> R {
        read(&self.state.lock().expect("the repl board"))
    }

    pub(super) fn with_mut<R>(&self, write: impl FnOnce(&mut ReplState) -> R) -> R {
        write(&mut self.state.lock().expect("the repl board"))
    }

    pub(super) fn answer(&self, reply: Result<ReplReply, ReplError>) {
        self.with_mut(|state| state.answer = Some(reply));
    }

    pub(super) fn answer_delivery_failure(&self, reply: ReplReply) {
        self.with_mut(|state| {
            state.delivery_failed = true;
            state.answer = Some(Ok(reply));
        });
    }

    pub(super) fn set_delivery_delay(&self, delay: Duration) {
        self.with_mut(|state| state.delivery_delay = delay);
    }

    pub(super) fn set_call_delay(&self, delay: Duration) {
        self.with_mut(|state| state.call_delay = delay);
    }

    pub(super) fn hold_delivery(&self) {
        self.with(|state| state.delivery_gate.hold());
    }

    pub(super) fn release_delivery(&self) {
        self.with(|state| state.delivery_gate.release());
    }

    pub(super) fn fail_next_reset(&self, detail: &str) {
        self.with_mut(|state| state.reset_error = Some(detail.to_owned()));
    }
}

struct FakeRepl {
    board: ReplBoard,
}

impl FakeRepl {
    fn reset(&self) -> Result<(), ReplError> {
        self.board
            .with_mut(|state| {
                state.resets += 1;
                state.reset_error.take()
            })
            .map_or(Ok(()), |detail| Err(ReplError::Offline(detail)))
    }
}

impl ReplBackend for FakeRepl {
    fn call(
        &mut self,
        _transport: &mut dyn ReplTransport,
        script: Option<&[u8]>,
        function: &str,
        args: &[CallArg],
        budget: Duration,
    ) -> Result<hand_daemon::repl::CallReply, ReplError> {
        let board = &self.board;
        if script.is_some() {
            self.reset()?;
        }
        let (scripted, delivery_failed, delay) = board.with_mut(|state| {
            if let Some(script) = script {
                state.scripts.push(script.to_vec());
            }
            state.functions.push(function.to_owned());
            state.calls.push(render_call_expression(function, args));
            (
                state.answer.take(),
                std::mem::take(&mut state.delivery_failed),
                state.call_delay,
            )
        });
        if !delay.is_zero() {
            if delay > budget {
                return Err(ReplError::Expired {
                    delivered: script.is_some(),
                });
            }
            std::thread::sleep(delay);
        }
        let injected = script.is_some();
        scripted
            .unwrap_or_else(|| {
                Ok(ReplReply {
                    stdout: b"hello\n".to_vec(),
                    ..ReplReply::default()
                })
            })
            .map(|reply| hand_daemon::repl::CallReply {
                injected,
                delivery_failed: injected && delivery_failed,
                reply,
            })
    }

    fn deliver(
        &mut self,
        _transport: &mut dyn ReplTransport,
        script: &[u8],
        budget: Duration,
    ) -> Result<ReplReply, ReplError> {
        let board = &self.board;
        self.reset()?;
        let (scripted, delay, gate) = board.with_mut(|state| {
            state.scripts.push(script.to_vec());
            (
                state.answer.take(),
                state.delivery_delay,
                Arc::clone(&state.delivery_gate),
            )
        });
        gate.wait();
        if !delay.is_zero() {
            if delay > budget {
                return Err(ReplError::Expired { delivered: false });
            }
            std::thread::sleep(delay);
        }
        scripted.unwrap_or_else(|| Ok(ReplReply::default()))
    }
}

impl Drop for FakeRepl {
    fn drop(&mut self) {
        self.board.with_mut(|state| state.drops += 1);
    }
}

#[derive(Default)]
pub(super) struct FakeRepls {
    boards: Mutex<HashMap<String, ReplBoard>>,
}

impl FakeRepls {
    pub(super) fn board(&self, port: &str) -> ReplBoard {
        self.boards
            .lock()
            .expect("the fake repls")
            .entry(port.to_owned())
            .or_default()
            .clone()
    }
}

impl ReplBackendFactory for FakeRepls {
    fn open(&self, port: &str) -> Result<Box<dyn ReplBackend>, String> {
        let board = self.board(port);
        let refused = board.with_mut(|state| {
            state.opens += 1;
            state.open_error.take()
        });
        match refused {
            Some(detail) => Err(detail),
            None => Ok(Box::new(FakeRepl { board })),
        }
    }
}

pub(super) fn control_with_repl(
    factory: &Arc<FakeFactory>,
    bench: &Arc<FakeBench>,
    repls: &Arc<FakeRepls>,
) -> Arc<Control> {
    let backends: Arc<dyn ControlBackendFactory> = factory.clone();
    let bench_source: Arc<dyn BenchSource> = bench.clone();
    let repls: Arc<dyn ReplBackendFactory> = repls.clone();
    Arc::new(Control::with_repl(backends, bench_source, repls))
}

pub(super) fn local_cwd(
    base: &Scratch,
    name: &str,
    model: &str,
    script: &[u8],
) -> std::path::PathBuf {
    let cwd = base.path().join(name);
    let directory = cwd.join(".hand");
    std::fs::create_dir_all(&directory).expect("a document directory");
    std::fs::write(directory.join("actions.py"), script).expect("a script");
    std::fs::write(
        directory.join("plugin.json"),
        serde_json::json!({"model": model, "script": "actions.py"}).to_string(),
    )
    .expect("a document");
    cwd
}

pub(super) fn plain_cwd(base: &Scratch, name: &str) -> std::path::PathBuf {
    let cwd = base.path().join(name);
    std::fs::create_dir_all(&cwd).expect("a working directory");
    cwd
}

pub(super) async fn call_from(
    client: &mut Client,
    cwd: &std::path::Path,
    device: Option<&str>,
    id: i64,
) -> Response {
    call_function_from(client, "step", cwd, device, &[], id).await
}

pub(super) async fn call_function_from(
    client: &mut Client,
    function: &str,
    cwd: &std::path::Path,
    device: Option<&str>,
    args: &[Value],
    id: i64,
) -> Response {
    let mut params = json!({"function": function, "cwd": cwd.display().to_string()});
    if let Some(device) = device {
        params["device"] = json!(device);
    }
    if !args.is_empty() {
        params["args"] = json!(args);
    }
    call(client, METHOD_DEVICE_RUN, params, id).await
}

pub(super) async fn read_package(client: &mut Client, hw_id: &str, id: i64) -> Vec<u8> {
    let response = call(
        client,
        METHOD_DEVICE_READ,
        json!({"device": hw_id, "path": PACKAGE_PATH}),
        id,
    )
    .await;
    assert!(response.error.is_none(), "{response:?}");
    let answer: DeviceReadResult =
        serde_json::from_value(response.result.expect("a result")).expect("a read result");
    answer.data.decode().expect("valid base64")
}

pub(super) async fn wait_until(what: &str, mut done: impl FnMut() -> bool) {
    let deadline = Instant::now() + WAIT;
    while !done() {
        assert!(Instant::now() < deadline, "timed out waiting for {what}");
        tokio::time::sleep(Duration::from_millis(2)).await;
    }
}

pub(super) async fn call(client: &mut Client, method: &str, params: Value, id: i64) -> Response {
    tokio::time::timeout(WAIT, client.call_with(method, params, id))
        .await
        .expect("an answer within the budget")
}

pub(super) fn failure(response: Response) -> ErrorPayload {
    response
        .error
        .expect("an error response")
        .data
        .expect("a structured payload")
}

pub(super) async fn status_devices(client: &mut Client, params: Value, id: i64) -> Vec<Value> {
    let response = call(client, METHOD_DEVICE_STATUS, params, id).await;
    assert!(response.error.is_none(), "{response:?}");
    let result = response.result.expect("a result");
    assert_eq!(result.as_object().expect("an object").len(), 1, "{result}");
    result["devices"]
        .as_array()
        .expect("a devices array")
        .clone()
}

pub(super) async fn finish(
    endpoint: &Endpoint,
    task: tokio::task::JoinHandle<std::io::Result<()>>,
    base: &Scratch,
) {
    shut_down(endpoint).await;
    task.await.expect("the daemon task").expect("a clean stop");
    let _ = std::fs::remove_dir_all(base.path());
}

pub(super) const WARM: Duration = Duration::from_millis(20);

pub(super) const NEVER: Duration = Duration::from_secs(3_600);

pub(super) const NOMINAL: Duration = Duration::from_millis(200);

pub(super) const TICK: Duration = Duration::from_millis(20);

pub(super) struct FakeDiscovery(pub(super) DeviceList);

impl Discovery for FakeDiscovery {
    fn snapshot(&self, _boards: &[hand_daemon::Board]) -> Result<DeviceList, DiscoveryError> {
        Ok(self.0.clone())
    }
}

pub(super) async fn start_warming(
    base: &Scratch,
    control: Arc<Control>,
) -> (
    Endpoint,
    tokio::task::JoinHandle<std::io::Result<()>>,
    std::path::PathBuf,
) {
    start_daemon_control_warming(base, Arc::new(hand_daemon::SystemDiscovery), control, WARM).await
}

pub(super) async fn start_stepped(
    base: &Scratch,
    factory: &Arc<FakeFactory>,
    bench: &Arc<FakeBench>,
    repls: &Arc<FakeRepls>,
    interval: Duration,
) -> (
    Endpoint,
    tokio::task::JoinHandle<std::io::Result<()>>,
    std::path::PathBuf,
    SweepSteps,
) {
    start_daemon_control_warming_steps(
        base,
        Arc::new(hand_daemon::SystemDiscovery),
        control_with_repl(factory, bench, repls),
        interval,
    )
    .await
}

pub(super) fn published_package(script: &[u8]) -> Vec<u8> {
    package(&[
        (
            MANIFEST_TYPE,
            b"{\"model\":\"lock\",\"script\":\"actions.py\"}",
        ),
        (SCRIPT_TYPE, script),
        (CHANNELS_TYPE, b"\x80"),
    ])
}
