#![allow(dead_code)]

#[cfg(unix)]
pub mod attach;
pub mod lifecycle;
pub mod process;
pub mod skill_contract;
pub mod threads;
pub use process::{Child, Command};

use std::future::Future;
use std::path::PathBuf;
use std::process::Stdio;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::{Arc, Mutex};
use std::thread;
use std::time::{Duration, Instant};

use hand_daemon::{Connection, Endpoint, Listener};
use tokio::io::{AsyncBufReadExt, AsyncWriteExt, BufReader};

use hand_contracts::CanonicalChannel;

pub const HW_ID: &str = "05B8FFD649769855";

pub const OTHER_HW_ID: &str = "1111111111111111";

pub const SERIAL0: CanonicalChannel = CanonicalChannel::new("serial", 0);

pub fn scratch_root(name: &str) -> PathBuf {
    hand_test_support::scratch::root("hand-test", name, |_| true)
}

pub fn end_stand_in(runtime: tokio::runtime::Runtime) {
    drop(runtime);
}

pub struct Sandbox {
    root: PathBuf,
    config: PathBuf,
    diagnostics: PathBuf,
    life: lifecycle::Lifecycle,
    package: std::sync::Mutex<Option<Vec<u8>>>,
}

impl Sandbox {
    pub fn new(name: &str) -> Self {
        Self::at(hand_test_support::scratch::root("hand-cli", name, |_| true))
    }

    pub fn at(root: PathBuf) -> Self {
        let config = root.join("config");
        let diagnostics = root.join("diagnostics");
        for dir in [&config, &diagnostics] {
            std::fs::create_dir_all(dir).expect("a scratch directory");
        }
        let lock = hand_daemon::lock_path().expect("the daemon lock path");
        let life = lifecycle::Lifecycle::attached(root.clone(), lock);
        Self {
            root,
            config,
            diagnostics,
            life,
            package: std::sync::Mutex::new(None),
        }
    }

    pub fn capture_package(&self, package: Vec<u8>) {
        *self.package.lock().expect("the fixture package lock") = Some(package);
    }

    #[must_use]
    pub fn captured_package(&self) -> Option<Vec<u8>> {
        self.package
            .lock()
            .expect("the fixture package lock")
            .clone()
    }

    pub fn command(&self) -> Command {
        let mut command = Command::new(env!("CARGO_BIN_EXE_hand"));
        command.owned_by(self.life.owners.clone());
        command
            .env("XDG_CONFIG_HOME", &self.config)
            .current_dir(&self.root);
        command
    }

    pub fn own_slot(&self) {
        let mut stop = Command::new(env!("CARGO_BIN_EXE_hand"));
        stop.args(["daemon", "stop", "--json"]);
        let (guard, fresh) = self.life.take_slot();
        if fresh {
            lifecycle::takeover_stop(&mut stop);
        }
        self.life.hold_slot(guard);
    }

    pub fn run(&self, args: &[&str]) -> std::process::Output {
        self.command()
            .args(args)
            .output()
            .unwrap_or_else(|error| panic!("cannot run hand {args:?}: {error}"))
    }

    pub fn json(&self, args: &[&str]) -> serde_json::Value {
        let output = self.run(args);
        assert!(
            output.status.success(),
            "hand {args:?} failed with {:?}: {}",
            output.status.code(),
            String::from_utf8_lossy(&output.stderr)
        );
        serde_json::from_slice(&output.stdout).unwrap_or_else(|error| {
            panic!(
                "hand {args:?} did not print one JSON object ({error}): {:?}",
                String::from_utf8_lossy(&output.stdout)
            )
        })
    }

    pub fn start(&self) -> serde_json::Value {
        self.own_slot();
        self.json(&["daemon", "start", "--json"])
    }

    pub fn status(&self) -> serde_json::Value {
        self.json(&["daemon", "status", "--json"])
    }

    fn status_until(&self, deadline: Instant) -> serde_json::Value {
        let output = self
            .command()
            .args(["daemon", "status", "--json"])
            .deadline(deadline)
            .output()
            .expect("status completes inside enclosing polling deadline");
        assert!(output.status.success(), "status exits successfully");
        serde_json::from_slice(&output.stdout).expect("status JSON")
    }

    pub fn stop(&self) {
        let _ = self.run(&["daemon", "stop", "--json"]);
    }

    pub fn wait_for_running(&self) -> serde_json::Value {
        let deadline = Instant::now() + Duration::from_secs(10);
        loop {
            let status = self.status_until(deadline);
            if status["running"] == serde_json::Value::Bool(true) {
                return status;
            }
            assert!(
                Instant::now() < deadline,
                "no daemon answered within the budget: {status}"
            );
            std::thread::sleep(Duration::from_millis(20));
        }
    }

    pub fn endpoint(&self) -> Endpoint {
        Endpoint::resolve().expect("the endpoint of the daemon slot")
    }

    pub fn socket_path(&self) -> Option<PathBuf> {
        let socket = self.socket_path_or_resolved();
        let published = self.status()["running"] == serde_json::Value::Bool(true);
        published.then_some(socket)
    }

    pub fn socket_path_or_resolved(&self) -> PathBuf {
        self.endpoint().socket_path().to_path_buf()
    }

    pub fn state_dir(&self) -> Option<PathBuf> {
        Some(hand_daemon::state_dir().expect("the daemon state directory"))
    }

    pub fn log_path(&self) -> PathBuf {
        hand_daemon::log_path().expect("the daemon log path")
    }

    pub fn root(&self) -> &std::path::Path {
        &self.root
    }

    pub fn std_command(&self) -> Command {
        self.command()
    }

    pub fn spawn_start(&self) -> Child {
        self.own_slot();
        self.std_command()
            .args(["daemon", "start", "--json"])
            .stdin(Stdio::null())
            .stdout(Stdio::piped())
            .stderr(Stdio::piped())
            .spawn()
            .expect("start spawns")
    }

    pub fn wait_for_not_running(&self) -> serde_json::Value {
        let deadline = Instant::now() + Duration::from_secs(10);
        loop {
            let status = self.status_until(deadline);
            if status["running"] == serde_json::Value::Bool(false) {
                return status;
            }
            assert!(
                Instant::now() < deadline,
                "the daemon kept answering within the budget: {status}"
            );
            std::thread::sleep(Duration::from_millis(20));
        }
    }

    pub fn spawn_foreground(&self) -> Child {
        self.own_slot();
        self.std_command()
            .daemon()
            .args(["daemon", "start", "--foreground"])
            .stdin(Stdio::null())
            .stdout(Stdio::piped())
            .stderr(Stdio::piped())
            .spawn()
            .expect("the foreground daemon starts")
    }

    pub fn foreground(&self) -> Foreground {
        self.own_slot();
        let (stderr, file) = unique_diagnostics(&self.diagnostics, "foreground");
        let mut child = self
            .std_command()
            .daemon()
            .args(["daemon", "start", "--foreground"])
            .stdin(Stdio::null())
            .stdout(Stdio::null())
            .stderr(Stdio::from(file))
            .spawn()
            .expect("the foreground daemon starts");
        let deadline = Instant::now() + Duration::from_secs(10);
        loop {
            let status = self.status_until(deadline);
            if status["running"] == serde_json::Value::Bool(true) {
                assert_eq!(
                    status["pid"].as_u64(),
                    Some(u64::from(child.id())),
                    "another daemon answered the foreground readiness poll: {status}; {}",
                    diagnostics_of(&stderr)
                );
                return Foreground {
                    child,
                    status,
                    stderr,
                };
            }
            if child
                .try_wait()
                .expect("a foreground child observation")
                .is_some()
            {
                panic!(
                    "the foreground daemon exited before it answered: {}",
                    diagnostics_of(&stderr)
                );
            }
            assert!(
                Instant::now() < deadline,
                "no foreground daemon answered within the readiness budget: {status}; {}",
                diagnostics_of(&stderr)
            );
            std::thread::sleep(Duration::from_millis(20));
        }
    }
}

pub fn unique_diagnostics(dir: &std::path::Path, prefix: &str) -> (PathBuf, std::fs::File) {
    static NEXT: AtomicUsize = AtomicUsize::new(0);
    loop {
        let path = dir.join(format!(
            "{prefix}-{}.stderr",
            NEXT.fetch_add(1, Ordering::Relaxed)
        ));
        match std::fs::OpenOptions::new()
            .create_new(true)
            .write(true)
            .open(&path)
        {
            Ok(file) => return (path, file),
            Err(error) if error.kind() == std::io::ErrorKind::AlreadyExists => continue,
            Err(error) => panic!("a diagnostics file: {error}"),
        }
    }
}

pub fn diagnostics_of(path: &std::path::Path) -> String {
    std::fs::read_to_string(path)
        .unwrap_or_else(|error| format!("unreadable {}: {error}", path.display()))
}

pub struct Foreground {
    child: Child,
    status: serde_json::Value,
    stderr: PathBuf,
}

impl Foreground {
    pub fn child(&mut self) -> &mut Child {
        &mut self.child
    }

    pub fn id(&self) -> u32 {
        self.child.id()
    }

    pub fn status(&self) -> &serde_json::Value {
        &self.status
    }

    pub fn stderr_path(&self) -> &std::path::Path {
        &self.stderr
    }

    pub fn diagnostics(&self) -> String {
        diagnostics_of(&self.stderr)
    }
}

impl Sandbox {
    pub fn registry(&self) -> process::Registry {
        self.life.owners.clone()
    }
    pub fn fixture(&self, mode: &str) -> Command {
        let mut command =
            Command::new(hand_test_support::fixtures::process_fixture().expect("native fixture"));
        command.owned_by(self.registry()).arg(mode);
        command
    }
    pub fn shutdown(&self) -> std::io::Result<()> {
        let mut stop = self.std_command();
        stop.args(["daemon", "stop", "--json"]);
        let mut status = self.std_command();
        status.args(["daemon", "status", "--json"]);
        self.life.shutdown(stop, status)
    }

    pub fn shutdown_with(&self, stop: Command, status: Command) -> std::io::Result<()> {
        self.life.shutdown(stop, status)
    }
}

pub fn stderr_json(output: &std::process::Output) -> serde_json::Value {
    let stderr = String::from_utf8_lossy(&output.stderr);
    let trimmed = stderr.trim();
    assert!(
        !trimmed.is_empty(),
        "a failure must carry one JSON error object on stderr"
    );
    assert_eq!(
        trimmed.lines().count(),
        1,
        "stderr must carry exactly one line, got: {trimmed:?}"
    );
    serde_json::from_str(trimmed)
        .unwrap_or_else(|error| panic!("stderr is not one JSON object ({error}): {trimmed:?}"))
}

#[derive(Clone)]
pub enum DeviceAnswer {
    Devices(Vec<serde_json::Value>),
    Error(serde_json::Value),
}

pub fn clear_endpoint(path: &std::path::Path) {
    #[cfg(unix)]
    hand_daemon::remove_socket(path).expect("a removable endpoint");
    #[cfg(not(unix))]
    let _ = path;
}

pub struct StandInServer {
    cleanup: threads::ThreadResource,
    slot: Option<lifecycle::SlotGuard>,
}

impl StandInServer {
    pub fn start<F, Fut>(sandbox: &Sandbox, serve: F) -> Self
    where
        F: Fn(Connection) -> Fut + Send + 'static,
        Fut: Future<Output = ()> + Send + 'static,
    {
        let mut stop = Command::new(env!("CARGO_BIN_EXE_hand"));
        stop.args(["daemon", "stop", "--json"]);
        let (guard, _fresh) = sandbox.life.take_slot();
        lifecycle::takeover_stop(&mut stop);
        let endpoint = sandbox.endpoint();
        hand_daemon::prepare_private_dir(&sandbox.state_dir().expect("the state directory"))
            .expect("a usable state directory");
        let socket = endpoint.socket_path().to_path_buf();
        clear_endpoint(&socket);

        let (stop, stopped) = tokio::sync::oneshot::channel();
        let (ready, bound) = std::sync::mpsc::channel();
        let (completed, completion) = std::sync::mpsc::channel();
        let handle = thread::spawn(move || {
            let bind_path = socket.clone();
            let runtime = tokio::runtime::Builder::new_current_thread()
                .enable_all()
                .build()
                .expect("a stand-in runtime");
            runtime.block_on(async move {
                let mut listener = match Listener::bind(&bind_path) {
                    Ok(listener) => listener,
                    Err(error) => {
                        let _ = ready.send(Err(error));
                        return;
                    }
                };
                let _ = ready.send(Ok(()));
                let mut stopped = stopped;
                let mut connections = tokio::task::JoinSet::new();
                loop {
                    tokio::select! {
                        accepted = listener.accept() => match accepted {
                            Ok(connection) => {
                                connections.spawn(serve(connection));
                            }
                            Err(_error) => break,
                        },
                        _ = &mut stopped => break,
                    }
                }
                connections.shutdown().await;
            });
            drop(runtime);
            clear_endpoint(&socket);
            let _ = completed.send(());
        });
        let cleanup =
            threads::ThreadResource::retain(&sandbox.registry(), handle, completion, move || {
                let _ = stop.send(());
            });
        match bound
            .recv_timeout(process::EXECUTION)
            .expect("the stand-in thread reports binding within its budget")
        {
            Ok(()) => Self {
                cleanup,
                slot: Some(guard),
            },
            Err(error) => panic!("cannot bind the stand-in endpoint: {error}"),
        }
    }
    pub fn shutdown(&mut self) -> std::io::Result<()> {
        let result = self.cleanup.shutdown();
        self.slot = None;
        result
    }
    pub fn shutdown_until(&mut self, deadline: Instant) -> std::io::Result<()> {
        let result = self.cleanup.shutdown_until(deadline);
        self.slot = None;
        result
    }
}

pub struct StandIn {
    server: StandInServer,
    device_calls: Arc<AtomicUsize>,
}

impl StandIn {
    pub fn start(sandbox: &Sandbox, answers: Vec<DeviceAnswer>) -> Self {
        let endpoint = sandbox.endpoint().display();
        let answers = Arc::new(answers);
        let next = Arc::new(AtomicUsize::new(0));
        let device_calls = Arc::new(AtomicUsize::new(0));
        let server_calls = Arc::clone(&device_calls);
        let server = StandInServer::start(sandbox, move |connection| {
            let endpoint = endpoint.clone();
            let answers = Arc::clone(&answers);
            let next = Arc::clone(&next);
            let device_calls = Arc::clone(&server_calls);
            async move {
                serve_one(
                    connection,
                    &endpoint,
                    answers.as_slice(),
                    &next,
                    &device_calls,
                )
                .await;
            }
        });
        Self {
            server,
            device_calls,
        }
    }

    pub fn device_calls(&self) -> usize {
        self.device_calls.load(Ordering::SeqCst)
    }
}

async fn serve_one(
    connection: Connection,
    endpoint: &str,
    answers: &[DeviceAnswer],
    next: &AtomicUsize,
    device_calls: &AtomicUsize,
) {
    let (read_half, mut writer) = tokio::io::split(connection);
    let mut reader = BufReader::new(read_half);
    let mut line = String::new();
    if reader.read_line(&mut line).await.is_err() {
        return;
    }
    let method = serde_json::from_str::<serde_json::Value>(&line)
        .ok()
        .and_then(|value| value.get("method")?.as_str().map(str::to_owned));
    let response = match method.as_deref() {
        Some(hand_contracts::METHOD_DAEMON_STATUS) => serde_json::json!({
            "jsonrpc": "2.0",
            "id": 1,
            "result": {
                "running": true,
                "pid": 4242,
                "started_at": "2026-01-01T00:00:00Z",
                "endpoint": endpoint,
                "protocol": 1,
                "connections": 1
            }
        }),
        Some(hand_contracts::METHOD_DEVICE_LIST) => {
            device_calls.fetch_add(1, Ordering::SeqCst);
            let index = next.fetch_add(1, Ordering::SeqCst);
            let answer = answers.get(index).or_else(|| answers.last()).cloned();
            match answer {
                Some(DeviceAnswer::Devices(devices)) => serde_json::json!({
                    "jsonrpc": "2.0",
                    "id": 1,
                    "result": { "devices": devices }
                }),
                Some(DeviceAnswer::Error(error)) => serde_json::json!({
                    "jsonrpc": "2.0",
                    "id": 1,
                    "error": error
                }),
                None => serde_json::json!({
                    "jsonrpc": "2.0",
                    "id": 1,
                    "error": {"code": -32603, "message": "no scripted answer"}
                }),
            }
        }
        _ => serde_json::json!({
            "jsonrpc": "2.0",
            "id": 1,
            "error": {
                "code": -32601,
                "message": "method not found",
                "data": {"kind": "unknown-method", "message": "method not found"}
            }
        }),
    };
    let mut encoded = response.to_string();
    encoded.push('\n');
    let _ = writer.write_all(encoded.as_bytes()).await;
    let _ = writer.flush().await;
}

#[derive(Clone)]
pub enum ControlAnswer {
    Result(serde_json::Value),
    Error(serde_json::Value),
    UnknownMethod,
    LendFromCwd(DownloadLend),
}

#[derive(Clone)]
pub struct DownloadLend {
    pub lease: String,
    pub hw_id: String,
    pub dut: String,
    pub port: String,
    pub package: Vec<u8>,
}

pub fn capture_package(document: &std::path::Path) -> Result<Vec<u8>, String> {
    let plugin = hand_daemon::plugin::Plugin::load(document)
        .map_err(|error| format!("fixture package {error}"))?;
    hand_daemon::plugin_package::build(&plugin).map_err(|error| format!("fixture package {error}"))
}

pub struct ControlStandIn {
    server: StandInServer,
    requests: Arc<Mutex<Vec<serde_json::Value>>>,
}

impl Drop for ControlStandIn {
    fn drop(&mut self) {
        let _ = self.server.shutdown();
    }
}

#[derive(Clone)]
struct ControlAnswers {
    status: ControlAnswer,
    provision: ControlAnswer,
    read: ControlAnswer,
    run: ControlAnswer,
    list: ControlAnswer,
    channel_list: ControlAnswer,
    lend: ControlAnswer,
    release: ControlAnswer,
}

impl ControlAnswers {
    fn new(status: ControlAnswer, provision: ControlAnswer) -> Self {
        Self {
            status,
            provision,
            read: ControlAnswer::UnknownMethod,
            run: ControlAnswer::UnknownMethod,
            list: ControlAnswer::UnknownMethod,
            channel_list: ControlAnswer::UnknownMethod,
            lend: ControlAnswer::UnknownMethod,
            release: ControlAnswer::UnknownMethod,
        }
    }
}

#[derive(Clone)]
pub struct DownloadAnswers {
    pub list: ControlAnswer,
    pub channel_list: ControlAnswer,
    pub lend: ControlAnswer,
    pub release: ControlAnswer,
    pub run: ControlAnswer,
}

impl Default for DownloadAnswers {
    fn default() -> Self {
        Self {
            list: ControlAnswer::UnknownMethod,
            channel_list: ControlAnswer::UnknownMethod,
            lend: ControlAnswer::UnknownMethod,
            release: ControlAnswer::UnknownMethod,
            run: ControlAnswer::UnknownMethod,
        }
    }
}

impl ControlStandIn {
    pub fn start(sandbox: &Sandbox, status: ControlAnswer, provision: ControlAnswer) -> Self {
        Self::start_scripted(
            sandbox,
            ControlAnswers::new(status, provision),
            Duration::from_secs(0),
        )
    }

    pub fn start_delayed(
        sandbox: &Sandbox,
        status: ControlAnswer,
        provision: ControlAnswer,
        delay: Duration,
    ) -> Self {
        Self::start_scripted(sandbox, ControlAnswers::new(status, provision), delay)
    }

    pub fn start_with_read(
        sandbox: &Sandbox,
        status: ControlAnswer,
        provision: ControlAnswer,
        read: ControlAnswer,
    ) -> Self {
        Self::start_scripted(
            sandbox,
            ControlAnswers {
                read,
                ..ControlAnswers::new(status, provision)
            },
            Duration::from_secs(0),
        )
    }

    pub fn start_with_run(
        sandbox: &Sandbox,
        status: ControlAnswer,
        provision: ControlAnswer,
        read: ControlAnswer,
        run: ControlAnswer,
    ) -> Self {
        Self::start_scripted(
            sandbox,
            ControlAnswers {
                read,
                run,
                ..ControlAnswers::new(status, provision)
            },
            Duration::from_secs(0),
        )
    }

    pub fn start_with_download(sandbox: &Sandbox, mut answers: DownloadAnswers) -> Self {
        if let ControlAnswer::LendFromCwd(facts) = &mut answers.lend {
            facts.package = sandbox
                .captured_package()
                .expect("the fixture captured a board package before starting the stand-in");
        }
        Self::start_scripted(
            sandbox,
            ControlAnswers {
                run: answers.run,
                list: answers.list,
                channel_list: answers.channel_list,
                lend: answers.lend,
                release: answers.release,
                ..ControlAnswers::new(ControlAnswer::UnknownMethod, ControlAnswer::UnknownMethod)
            },
            Duration::from_secs(0),
        )
    }

    fn start_scripted(sandbox: &Sandbox, answers: ControlAnswers, delay: Duration) -> Self {
        let endpoint = sandbox.endpoint().display();
        let answers = Arc::new(answers);
        let requests = Arc::new(Mutex::new(Vec::new()));
        let server_requests = Arc::clone(&requests);
        let server = StandInServer::start(sandbox, move |connection| {
            let endpoint = endpoint.clone();
            let answers = Arc::clone(&answers);
            let requests = Arc::clone(&server_requests);
            async move {
                serve_control_connection(connection, &endpoint, &answers, delay, &requests).await;
            }
        });
        Self { server, requests }
    }

    pub fn requests(&self) -> Vec<serde_json::Value> {
        self.requests.lock().expect("the recorded requests").clone()
    }
}

impl Drop for StandIn {
    fn drop(&mut self) {
        let _ = self.server.shutdown();
    }
}

async fn serve_control_connection(
    connection: Connection,
    endpoint: &str,
    answers: &ControlAnswers,
    delay: Duration,
    requests: &Mutex<Vec<serde_json::Value>>,
) {
    let (read_half, mut writer) = tokio::io::split(connection);
    let mut reader = BufReader::new(read_half);
    loop {
        let mut line = String::new();
        let read = match reader.read_line(&mut line).await {
            Ok(read) => read,
            Err(_error) => return,
        };
        if read == 0 {
            return;
        }
        let Ok(request) = serde_json::from_str::<serde_json::Value>(line.trim()) else {
            return;
        };
        requests
            .lock()
            .expect("the recorded requests")
            .push(request.clone());
        let response = control_response(endpoint, &request, answers, delay).await;
        let mut encoded = response.to_string();
        encoded.push('\n');
        if writer.write_all(encoded.as_bytes()).await.is_err() {
            return;
        }
        if writer.flush().await.is_err() {
            return;
        }
    }
}

async fn control_response(
    endpoint: &str,
    request: &serde_json::Value,
    answers: &ControlAnswers,
    delay: Duration,
) -> serde_json::Value {
    let id = request
        .get("id")
        .cloned()
        .unwrap_or(serde_json::Value::Null);
    let method = request
        .get("method")
        .and_then(serde_json::Value::as_str)
        .unwrap_or_default();
    if matches!(
        method,
        hand_contracts::METHOD_DEVICE_STATUS
            | hand_contracts::METHOD_DEVICE_PROVISION
            | hand_contracts::METHOD_DEVICE_READ
            | hand_contracts::METHOD_DEVICE_RUN
    ) {
        tokio::time::sleep(delay).await;
    }
    match method {
        hand_contracts::METHOD_DAEMON_STATUS => serde_json::json!({
            "jsonrpc": "2.0",
            "id": id,
            "result": {
                "running": true,
                "pid": 4242,
                "started_at": "2026-01-01T00:00:00Z",
                "endpoint": endpoint,
                "protocol": 1,
                "connections": 1
            }
        }),
        hand_contracts::METHOD_DAEMON_STOP => serde_json::json!({
            "jsonrpc": "2.0",
            "id": id,
            "result": {"stopped": true, "pid": 4242}
        }),
        hand_contracts::METHOD_DEVICE_STATUS => scripted(id, &answers.status),
        hand_contracts::METHOD_DEVICE_PROVISION => scripted(id, &answers.provision),
        hand_contracts::METHOD_DEVICE_READ => scripted(id, &answers.read),
        hand_contracts::METHOD_DEVICE_RUN => scripted(id, &answers.run),
        hand_contracts::METHOD_DEVICE_LIST => scripted(id, &answers.list),
        hand_contracts::METHOD_CHANNEL_LIST => scripted(id, &answers.channel_list),
        hand_contracts::METHOD_CHANNEL_LEND => match &answers.lend {
            ControlAnswer::LendFromCwd(facts) => lent_from_cwd(id, request, facts),
            answer => scripted(id, answer),
        },
        hand_contracts::METHOD_CHANNEL_RELEASE => scripted(id, &answers.release),
        other => serde_json::json!({
            "jsonrpc": "2.0",
            "id": id,
            "error": {
                "code": -32601,
                "message": "method not found",
                "data": {"kind": "unknown-method", "message": format!("unknown method: {other}")}
            }
        }),
    }
}

fn lent_from_cwd(
    id: serde_json::Value,
    request: &serde_json::Value,
    facts: &DownloadLend,
) -> serde_json::Value {
    match composed_lend(request, facts) {
        Ok(result) => serde_json::json!({
            "jsonrpc": "2.0",
            "id": id,
            "result": result
        }),
        Err(detail) => serde_json::json!({
            "jsonrpc": "2.0",
            "id": id,
            "error": {
                "code": -32000,
                "message": detail,
                "data": {"kind": "config-invalid", "message": detail}
            }
        }),
    }
}

fn composed_lend(
    request: &serde_json::Value,
    facts: &DownloadLend,
) -> Result<serde_json::Value, String> {
    use hand_contracts::{CallSource, ChannelLeasePort, ChannelLendResult, LendDocument};
    use hand_daemon::plugin::{self, Published, Resolved};
    use hand_daemon::plugin_package::{self, MANIFEST_TYPE};

    let params = &request["params"];
    let cwd = params["cwd"]
        .as_str()
        .ok_or("the fixture `channel.lend` request carries no `cwd`")?;
    let cwd = std::path::Path::new(cwd);
    let document = cwd.join(".hand").join("plugin.json");

    let layout = plugin_package::inspect(&facts.package)
        .map_err(|error| format!("fixture package {error}"))?;
    let section = layout
        .sections
        .iter()
        .find(|section| section.kind == MANIFEST_TYPE)
        .ok_or("the fixture package carries no manifest")?;
    let start = usize::try_from(section.offset).map_err(|error| error.to_string())?;
    let end = start
        .checked_add(usize::try_from(section.length).map_err(|error| error.to_string())?)
        .ok_or("the fixture package manifest span overflows")?;
    let text = std::str::from_utf8(&facts.package[start..end])
        .map_err(|error| format!("fixture package manifest {error}"))?;
    let manifest = plugin::validate_manifest(&document, text)
        .map_err(|error| format!("fixture package {error}"))?;

    let published = Published {
        model: manifest.model.clone(),
    };
    let resolved = plugin::resolve(cwd, &published)
        .map_err(|error| format!("fixture document {}: {error}", document.display()))?;
    let (source, download, image_base, entries) = match resolved {
        Resolved::Local(plugin) => (
            CallSource::Local,
            plugin.download().cloned().ok_or_else(|| {
                format!(
                    "fixture document {} declares no `download` block",
                    document.display()
                )
            })?,
            document
                .parent()
                .map(|directory| directory.display().to_string()),
            plugin.channels().to_vec(),
        ),
        Resolved::Board => (
            CallSource::Board,
            manifest
                .download
                .clone()
                .ok_or("the fixture package manifest declares no `download` block")?,
            None,
            manifest.channels.clone(),
        ),
    };
    let target = match params["target"].as_str() {
        Some(name) => download
            .targets
            .iter()
            .find(|target| target.name == name)
            .cloned()
            .ok_or_else(|| format!("the fixture document declares no target `{name}`"))?,
        None if download.targets.len() == 1 => download.targets[0].clone(),
        None => return Err("the fixture request names no target".to_owned()),
    };
    let channels = match target.channel.as_deref() {
        None => Vec::new(),
        Some(named) => vec![ChannelLeasePort {
            channel: declared_channel(&entries, named)?,
            port: facts.port.clone(),
        }],
    };
    serde_json::to_value(ChannelLendResult {
        lease: facts.lease.clone(),
        hw_id: facts.hw_id.clone(),
        dut: facts.dut.clone(),
        channels,
        document: LendDocument {
            source,
            target: target.name.clone(),
            download,
            image_base,
            channels: entries,
        },
    })
    .map_err(|error| format!("fixture lease answer: {error}"))
}

fn declared_channel(
    entries: &[hand_contracts::ChannelEntryFile],
    name: &str,
) -> Result<hand_contracts::CanonicalChannel, String> {
    use hand_contracts::CanonicalChannel;
    if let Some(channel) = CanonicalChannel::parse(name) {
        return Ok(channel);
    }
    match entries
        .iter()
        .find(|entry| entry.alias.as_deref() == Some(name))
    {
        Some(entry) => CanonicalChannel::parse(&entry.channel).ok_or_else(|| {
            format!(
                "the fixture document's entry for `{name}` names `{}`, which is not a canonical \
                 channel",
                entry.channel
            )
        }),
        None => Err(format!(
            "unknown channel `{name}`: the fixture document declares no such channel"
        )),
    }
}

fn scripted(id: serde_json::Value, answer: &ControlAnswer) -> serde_json::Value {
    match answer {
        ControlAnswer::Result(result) => serde_json::json!({
            "jsonrpc": "2.0",
            "id": id,
            "result": result
        }),
        ControlAnswer::Error(error) => serde_json::json!({
            "jsonrpc": "2.0",
            "id": id,
            "error": error
        }),
        ControlAnswer::UnknownMethod => serde_json::json!({
            "jsonrpc": "2.0",
            "id": id,
            "error": {
                "code": -32601,
                "message": "method not found",
                "data": {"kind": "unknown-method", "message": "method not found"}
            }
        }),
        ControlAnswer::LendFromCwd(_) => serde_json::json!({
            "jsonrpc": "2.0",
            "id": id,
            "error": {
                "code": -32000,
                "message": "the fixture scripts a document lease for a non-lease method",
                "data": {
                    "kind": "internal",
                    "message": "the fixture scripts a document lease for a non-lease method"
                }
            }
        }),
    }
}
