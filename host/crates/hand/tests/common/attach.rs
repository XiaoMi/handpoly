//! The stand-in protocol layer both `channel attach` suites share.
//!
//! Both suites drive the real `hand channel attach` binary against a scripted
//! stand-in on a Unix domain socket; the JSONL framing, the response and
//! notification writers and the input readers here are identical on both sides,
//! so a protocol drift shows as one edit. Each suite keeps its own stand-in
//! loop, its own platform fixtures and its own assertions.

use std::io::{BufRead, BufReader, Write};
use std::os::unix::net::UnixStream;
use std::sync::Mutex;
use std::time::{Duration, Instant};

use hand_contracts::{
    ChannelData, JSONRPC_VERSION, NOTIFICATION_CHANNEL_INPUT, NOTIFICATION_CHANNEL_INPUT_END,
};
use serde_json::{json, Value};

use super::Child;

/// One channel request the stand-in received.
#[derive(Debug, Clone)]
pub struct Call {
    pub method: String,
    pub params: Option<Value>,
}

/// Shared observations made by connection handlers.
#[derive(Default)]
pub struct Log {
    pub calls: Mutex<Vec<Call>>,
    pub inputs: Mutex<Vec<(usize, Vec<u8>)>>,
}

impl Log {
    pub fn calls(&self) -> Vec<Call> {
        self.calls.lock().expect("an unpoisoned call log").clone()
    }

    pub fn inputs(&self) -> Vec<(usize, Vec<u8>)> {
        self.inputs.lock().expect("an unpoisoned input log").clone()
    }

    pub fn input_bytes(&self, connection: usize) -> Vec<u8> {
        self.inputs()
            .into_iter()
            .filter(|(index, _)| *index == connection)
            .flat_map(|(_, bytes)| bytes)
            .collect()
    }
}

pub fn read_value(reader: &mut BufReader<UnixStream>) -> Option<Value> {
    let mut line = String::new();
    match reader.read_line(&mut line) {
        Ok(0) | Err(_) => None,
        Ok(_) => serde_json::from_str(&line).ok(),
    }
}

pub fn write_json(writer: &mut UnixStream, value: &Value) {
    let mut encoded = value.to_string();
    encoded.push('\n');
    let _ = writer.write_all(encoded.as_bytes());
    let _ = writer.flush();
}

pub fn write_ack(writer: &mut UnixStream, id: &Value, dut: &str, channel: &str) {
    write_json(
        writer,
        &json!({
            "jsonrpc": JSONRPC_VERSION,
            "id": id,
            "result": {"dut": dut, "channel": channel}
        }),
    );
}

pub fn write_data(writer: &mut UnixStream, dut: &str, channel: &str, bytes: &[u8]) {
    write_json(
        writer,
        &json!({
            "jsonrpc": JSONRPC_VERSION,
            "method": hand_contracts::NOTIFICATION_CHANNEL_DATA,
            "params": {
                "dut": dut,
                "channel": channel,
                "data": ChannelData::from_bytes(bytes).as_str()
            }
        }),
    );
}

pub fn write_error(writer: &mut UnixStream, payload: Value) {
    write_json(
        writer,
        &json!({
            "jsonrpc": JSONRPC_VERSION,
            "id": null,
            "error": {"code": -32000, "message": "domain failure", "data": payload}
        }),
    );
}

/// One `channel.lease` notice with exactly the members its phase carries.
pub fn write_lease(
    writer: &mut UnixStream,
    dut: &str,
    channel: &str,
    phase: &str,
    holder: Option<&str>,
) {
    let mut params = json!({"dut": dut, "channel": channel, "phase": phase});
    if let Some(holder) = holder {
        params["holder"] = json!(holder);
    }
    write_json(
        writer,
        &json!({
            "jsonrpc": JSONRPC_VERSION,
            "method": hand_contracts::NOTIFICATION_CHANNEL_LEASE,
            "params": params,
        }),
    );
}

/// Read one `channel.input` notification and return its decoded bytes.
///
/// The end-of-input announcement carries no bytes, so it is stepped over: a test that
/// reads past stdin's end must still see the bytes that follow the announcement, and a
/// stream that only announced leaves nothing behind.
pub fn read_input(
    reader: &mut BufReader<UnixStream>,
    log: &Log,
    connection: usize,
) -> Option<Vec<u8>> {
    loop {
        let request = read_value(reader)?;
        match request.get("method").and_then(Value::as_str) {
            Some(NOTIFICATION_CHANNEL_INPUT) => {
                let params: hand_contracts::ChannelInputParams =
                    serde_json::from_value(request.get("params")?.clone()).ok()?;
                let bytes = params.data.decode()?;
                log.inputs
                    .lock()
                    .expect("an unpoisoned input log")
                    .push((connection, bytes.clone()));
                return Some(bytes);
            }
            Some(NOTIFICATION_CHANNEL_INPUT_END) => {}
            _ => return None,
        }
    }
}

/// Read input notifications until `expected` bytes have arrived or the client
/// closes.
pub fn read_input_exactly(
    reader: &mut BufReader<UnixStream>,
    log: &Log,
    connection: usize,
    expected: usize,
) -> Vec<u8> {
    let mut received = Vec::new();
    while received.len() < expected {
        let Some(chunk) = read_input(reader, log, connection) else {
            break;
        };
        received.extend(chunk);
    }
    received
}

/// Wait for the attachment to end, keeping the reason a wait could not finish.
pub fn wait_for_exit(
    child: &mut Child,
    budget: Duration,
) -> std::io::Result<std::process::ExitStatus> {
    child.wait_until(Instant::now() + budget)
}

pub fn parse_jsonl(bytes: &[u8]) -> Vec<Value> {
    String::from_utf8_lossy(bytes)
        .lines()
        .map(|line| serde_json::from_str(line).unwrap_or_else(|error| panic!("bad JSONL: {error}")))
        .collect()
}
