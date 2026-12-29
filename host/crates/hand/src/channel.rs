use std::path::PathBuf;

use hand_contracts::{
    ChannelData, ChannelList, ChannelReadResult, ChannelSendParams, ChannelSendResult,
    METHOD_CHANNEL_LIST, METHOD_CHANNEL_READ, METHOD_CHANNEL_SEND,
};
use serde_json::Value;

use crate::attach;
use crate::cli::SendPayload;
use crate::error::CliError;
use crate::ipc::{self, CallMode};
use crate::output;

pub(crate) fn ls(device: Option<String>, json: bool) -> Result<(), CliError> {
    let endpoint = ipc::endpoint()?;
    let params = device.map(|device| serde_json::json!({ "dut": device }));
    let value = ipc::call(&endpoint, METHOD_CHANNEL_LIST, params, CallMode::Local)?;
    let list: ChannelList = ipc::decode_answer(value, "channel list")?;
    output::channels(&list, json)
}

pub(crate) fn read(
    device: Option<String>,
    channel: String,
    tail: String,
    json: bool,
) -> Result<(), CliError> {
    let endpoint = ipc::endpoint()?;
    let params = tail_params(device, channel, tail);
    let value = ipc::call(
        &endpoint,
        METHOD_CHANNEL_READ,
        Some(params),
        CallMode::Local,
    )?;
    let result: ChannelReadResult = ipc::decode_answer(value, "channel read")?;
    output::channel_read(&result, json)
}

pub(crate) fn send(
    device: Option<String>,
    channel: String,
    payload: SendPayload,
    json: bool,
) -> Result<(), CliError> {
    let (bytes, append_line_ending) = payload.into_wire();
    let params = serde_json::to_value(ChannelSendParams {
        dut: device,
        channel,
        data: ChannelData::from_bytes(&bytes),
        append_line_ending,
    })
    .map_err(|error| CliError::internal(format!("cannot encode a channel write: {error}")))?;
    let endpoint = ipc::endpoint()?;
    let value = ipc::call(
        &endpoint,
        METHOD_CHANNEL_SEND,
        Some(params),
        CallMode::Local,
    )?;
    let result: ChannelSendResult = ipc::decode_answer(value, "channel send")?;
    output::channel_send(&result, json)
}

pub(crate) fn attach(
    device: Option<String>,
    channel: String,
    tail: String,
    record: Option<PathBuf>,
    json: bool,
) -> Result<(), CliError> {
    let record = match record {
        Some(path) => Some(attach::open_record(&path)?),
        None => None,
    };
    let endpoint = ipc::endpoint()?;
    let params = tail_params(device, channel, tail);
    attach::run(&endpoint, params, record, json)
}

fn tail_params(device: Option<String>, channel: String, tail: String) -> Value {
    let mut params = serde_json::json!({ "channel": channel, "tail": tail });
    if let Some(device) = device {
        params["dut"] = Value::String(device);
    }
    params
}
