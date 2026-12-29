//! `device setup` on Windows: against a stand-in daemon that confirms the publish,
//! the package is published and the command reports the four result members.
//!
//! No board is attached, so the publish itself is a stand-in's answer. What this
//! test proves is the host-side half: the default `.hand/plugin.json` document is
//! read from the working directory, and setup writes no binding file or directory
//! under `%APPDATA%\hand\devices\`.

#![cfg(windows)]

use std::fs;
use std::path::{Path, PathBuf};
use std::process::Stdio;

mod common;

use common::Command;
use common::HW_ID;
use std::time::Duration;

use hand_contracts::{JSONRPC_VERSION, METHOD_DAEMON_STATUS, METHOD_DEVICE_PROVISION};
use hand_daemon::Endpoint;
use serde_json::{json, Value};
use tokio::io::{AsyncBufReadExt, AsyncWriteExt, BufReader, ReadHalf, WriteHalf};
use tokio::net::windows::named_pipe::{NamedPipeServer, PipeMode, ServerOptions};

/// The path the stand-in publishes to, and the size it says it read back.
const PACKAGE_PATH: &str = "/product/plugin.pkg";
const CONFIRMED_SIZE: u64 = 239;

/// How long the whole exchange may take before the test calls it a hang.
const DEADLINE: Duration = Duration::from_secs(30);

/// The binary under test, built by cargo for this integration test.
fn hand() -> Command {
    Command::new(env!("CARGO_BIN_EXE_hand"))
}

/// A scratch environment with an `%APPDATA%` that must stay free of a legacy
/// host-side binding; the daemon's own state is this user's real one.
struct Scratch {
    root: PathBuf,
    life: common::lifecycle::Lifecycle,
}

impl Scratch {
    fn new(name: &str) -> Self {
        let root = common::scratch_root(&format!("windows-device-{name}"));
        let lock = hand_daemon::lock_path().expect("the daemon lock path");
        let life = common::lifecycle::Lifecycle::new(root.clone(), lock);
        let mut stop = hand();
        stop.args(["daemon", "stop", "--json"]);
        let (guard, fresh) = life.take_slot();
        if fresh {
            common::lifecycle::takeover_stop(&mut stop);
        }
        life.hold_slot(guard);
        Self { root, life }
    }

    fn app_data(&self) -> PathBuf {
        self.root.join("appdata")
    }

    /// The legacy binding directory, which setup must not create.
    fn devices(&self) -> PathBuf {
        self.app_data().join("hand").join("devices")
    }

    /// The product's own default `plugin.json` under `.hand`, with the script it
    /// names beside it.
    fn plugin_document(&self) {
        let directory = self.root.join(".hand");
        fs::create_dir_all(&directory).expect("a product directory");
        fs::write(directory.join("actions.py"), "import time\n").expect("a plugin script");
        fs::write(
            directory.join("plugin.json"),
            serde_json::to_string(&json!({
                "model": "lock",
                "script": "actions.py",
                "channels": [{"channel": "serial:0", "baud_rate": 921600}],
            }))
            .expect("a document"),
        )
        .expect("a plugin document");
    }

    /// Point `command` at this environment's `%APPDATA%` and nothing else.
    fn apply(&self, command: &mut Command) {
        command
            .owned_by(self.life.owners.clone())
            .env("APPDATA", self.app_data());
    }
}

impl Scratch {
    fn shutdown(&self) -> std::io::Result<()> {
        let mut stop = hand();
        self.apply(&mut stop);
        stop.args(["daemon", "stop", "--json"]);
        let mut status = hand();
        self.apply(&mut status);
        status.args(["daemon", "status", "--json"]);
        self.life.shutdown(stop, status)
    }
}

/// A publish the stand-in confirms reports the four result members and leaves no
/// host-side binding behind.
#[test]
fn setup_publishes_the_package_without_a_host_binding() {
    let scratch = Scratch::new("binding");
    let endpoint = Endpoint::resolve().expect("the endpoint of the daemon slot");
    let pipe = endpoint.socket_path().to_string_lossy().into_owned();
    scratch.plugin_document();

    let runtime = tokio::runtime::Builder::new_current_thread()
        .enable_all()
        .build()
        .expect("a runtime for the stand-in");

    let mut command = hand();
    command.deadline(std::time::Instant::now() + DEADLINE);
    command
        .args(["device", "setup", "--device", HW_ID, "--json"])
        .current_dir(&scratch.root)
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped());
    scratch.apply(&mut command);
    let mut child = command.spawn().expect("the hand binary runs");

    let deadline = tokio::time::Instant::from_std(child.execution_deadline());
    let served =
        runtime.block_on(async { tokio::time::timeout_at(deadline, serve(&pipe, 2)).await });
    let methods = match served {
        Ok(Ok(methods)) => methods,
        Ok(Err(error)) => {
            let _ = child.kill();
            panic!("the stand-in failed: {error}");
        }
        Err(_elapsed) => {
            let _ = child.kill();
            panic!("the command never reached the stand-in within {DEADLINE:?}");
        }
    };
    let output = child.wait_with_output().expect("the command is waited for");
    let stderr = String::from_utf8_lossy(&output.stderr).into_owned();
    common::end_stand_in(runtime);

    assert_eq!(
        output.status.code(),
        Some(0),
        "setup must succeed: {stderr}"
    );
    assert_eq!(
        methods,
        [METHOD_DAEMON_STATUS, METHOD_DEVICE_PROVISION],
        "the publish happens after the lazy-start probe"
    );

    let reported: Value = serde_json::from_slice(&output.stdout).unwrap_or_else(|error| {
        panic!(
            "one JSON object on stdout ({error}): {}",
            String::from_utf8_lossy(&output.stdout)
        )
    });
    assert_eq!(reported["dut"], json!("lock"), "{reported}");
    assert_eq!(reported["hw_id"], json!(HW_ID), "{reported}");
    assert_eq!(reported["path"], json!(PACKAGE_PATH), "{reported}");
    assert_eq!(reported["size"], json!(CONFIRMED_SIZE), "{reported}");
    assert_eq!(
        reported.as_object().map(|object| object.len()),
        Some(4),
        "setup reports exactly the four result members: {reported}"
    );
    assert_eq!(
        reported.get("file"),
        None,
        "setup reports no host-side binding file: {reported}"
    );

    assert!(
        !scratch.devices().exists(),
        "setup creates no `%APPDATA%\\hand\\devices` directory"
    );
    let file = scratch.devices().join(format!("{HW_ID}.json"));
    assert!(
        !file.exists(),
        "setup writes no binding at {}: {reported}",
        file.display()
    );
    scratch.shutdown().expect("checked test cleanup");
}

/// Serve `connections` connections, answering the lazy-start probe and the publish.
async fn serve(pipe: &str, connections: usize) -> std::io::Result<Vec<String>> {
    let mut methods = Vec::new();
    for index in 0..connections {
        let instance = if index == 0 {
            ServerOptions::new()
                .pipe_mode(PipeMode::Byte)
                .first_pipe_instance(true)
                .create(Path::new(pipe))?
        } else {
            ServerOptions::new()
                .pipe_mode(PipeMode::Byte)
                .create(pipe)?
        };
        instance.connect().await?;
        let (read_half, mut write_half) = tokio::io::split(instance);
        let mut reader = BufReader::new(read_half);
        let request = read_request(&mut reader).await?;
        let method = request["method"]
            .as_str()
            .unwrap_or_else(|| panic!("a request without a method: {request}"))
            .to_owned();
        let result = match method.as_str() {
            METHOD_DAEMON_STATUS => json!({
                "running": true,
                "pid": 4242,
                "started_at": "2026-01-01T00:00:00Z",
                "endpoint": pipe,
                "protocol": 1,
                "connections": 1
            }),
            METHOD_DEVICE_PROVISION => json!({
                "hw_id": HW_ID,
                "path": PACKAGE_PATH,
                "size": CONFIRMED_SIZE
            }),
            other => panic!("the command asked for `{other}`, which this stand-in does not serve"),
        };
        write_json(
            &mut write_half,
            &json!({"jsonrpc": JSONRPC_VERSION, "id": request["id"], "result": result}),
        )
        .await?;
        methods.push(method);
    }
    Ok(methods)
}

/// Read one JSON-RPC line, failing when the connection ends first.
async fn read_request(lines: &mut BufReader<ReadHalf<NamedPipeServer>>) -> std::io::Result<Value> {
    let mut line = String::new();
    let read = lines.read_line(&mut line).await?;
    if read == 0 {
        return Err(std::io::Error::new(
            std::io::ErrorKind::UnexpectedEof,
            "the connection ended before a request arrived",
        ));
    }
    serde_json::from_str(line.trim())
        .map_err(|error| std::io::Error::new(std::io::ErrorKind::InvalidData, error))
}

/// Write one JSON-RPC line and flush it, so the peer sees it without waiting.
async fn write_json(writer: &mut WriteHalf<NamedPipeServer>, value: &Value) -> std::io::Result<()> {
    let mut encoded = value.to_string();
    encoded.push('\n');
    writer.write_all(encoded.as_bytes()).await?;
    writer.flush().await
}
