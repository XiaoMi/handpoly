use std::io::Write;

use hand_contracts::{
    CanonicalChannel, ChannelDataParams, ChannelLeaseParams, ChannelLeasePhase, ChannelList,
    ChannelReadResult, ChannelSendResult, DaemonStatus, DeviceList, DeviceRunResult, ErrorKind,
    StopResult,
};
use hand_daemon::now_rfc3339;
use hand_daemon::paths::readable;
use hand_daemon::plugin_package::{Layout, Section};
use serde::Serialize;
use tabled::builder::Builder;

use crate::download::DownloadResult;
use crate::dump::DumpResult;
use crate::error::CliError;
use crate::plugin_check::PluginCheck;
use crate::plugin_info::PluginInfo;
use crate::setup::SetupResult;
use crate::status::{StatusEntry, StatusReading, StatusReport};

pub fn status(status: &DaemonStatus, json: bool) -> Result<(), CliError> {
    status_to(&mut std::io::stdout().lock(), status, json)
}

fn status_to(writer: &mut impl Write, status: &DaemonStatus, json: bool) -> Result<(), CliError> {
    if json {
        return emit_json_to(writer, status);
    }
    emit_to(writer, &format!("  running: {}", status.running))?;
    emit_to(writer, &format!("  pid: {}", optional(status.pid)))?;
    emit_to(
        writer,
        &format!("  started_at: {}", optional(status.started_at.as_deref())),
    )?;
    emit_to(
        writer,
        &format!("  endpoint: {}", optional(status.endpoint.as_deref())),
    )?;
    emit_to(
        writer,
        &format!("  protocol: {}", optional(status.protocol)),
    )?;
    emit_to(
        writer,
        &format!("  connections: {}", optional(status.connections)),
    )
}

pub fn stop(result: &StopResult, json: bool) -> Result<(), CliError> {
    stop_to(&mut std::io::stdout().lock(), result, json)
}

fn stop_to(writer: &mut impl Write, result: &StopResult, json: bool) -> Result<(), CliError> {
    if json {
        return emit_json_to(writer, result);
    }
    emit_to(writer, &format!("  stopped: {}", result.stopped))?;
    emit_to(writer, &format!("  pid: {}", optional(result.pid)))
}

pub fn devices(list: &DeviceList, json: bool) -> Result<(), CliError> {
    devices_to(&mut std::io::stdout().lock(), list, json)
}

fn devices_to(writer: &mut impl Write, list: &DeviceList, json: bool) -> Result<(), CliError> {
    let sorted = list.clone().sorted();
    if json {
        return emit_json_to(writer, &sorted);
    }
    if sorted.is_empty() {
        return emit_to(writer, "No devices found.");
    }
    let mut builder = Builder::default();
    builder.push_record(["DUT", "HW_ID", "ONLINE", "SOURCE"]);
    for device in &sorted.devices {
        builder.push_record([
            device.dut.clone(),
            device.hw_id.clone(),
            if device.online { "yes" } else { "no" }.to_owned(),
            if device.configured {
                "configured"
            } else {
                "implicit"
            }
            .to_owned(),
        ]);
    }
    let table = builder.build().to_string();
    for line in table.lines() {
        emit_to(writer, line)?;
    }
    Ok(())
}

pub fn status_report(report: &StatusReport, json: bool) -> Result<(), CliError> {
    let mut stdout = std::io::stdout().lock();
    let mut stderr = std::io::stderr().lock();
    status_report_to(&mut stdout, &mut stderr, report, json)
}

fn status_report_to(
    stdout: &mut impl Write,
    stderr: &mut impl Write,
    report: &StatusReport,
    json: bool,
) -> Result<(), CliError> {
    let entries = &report.devices;

    if json {
        let view = StatusReportJson {
            devices: entries.iter().map(StatusEntryJson::from).collect(),
        };
        emit_json_to(stdout, &view)?;
    } else {
        let mut builder = Builder::default();
        builder.push_record(["DUT", "HW_ID", "FIRMWARE", "UPTIME", "HEARTBEAT"]);
        for entry in entries {
            let (firmware, uptime, heartbeat) = match &entry.reading {
                StatusReading::Reachable {
                    firmware,
                    uptime,
                    heartbeat,
                    ..
                } => (firmware.clone(), uptime.to_string(), heartbeat.to_string()),
                StatusReading::Unreachable { .. } => {
                    ("unreachable".to_owned(), "-".to_owned(), "-".to_owned())
                }
            };
            builder.push_record([
                entry.dut.clone(),
                entry.hw_id.clone(),
                firmware,
                uptime,
                heartbeat,
            ]);
        }
        let table = builder.build().to_string();
        for line in table.lines() {
            emit_to(stdout, line)?;
        }
    }

    for entry in entries {
        if let StatusReading::Unreachable { error } = &entry.reading {
            emit_to(stderr, &format!("unreachable {}: {error}", entry.dut))?;
        }
    }
    Ok(())
}

#[derive(Serialize)]
struct StatusReportJson<'a> {
    devices: Vec<StatusEntryJson<'a>>,
}

#[derive(Serialize)]
struct StatusEntryJson<'a> {
    dut: &'a str,
    hw_id: &'a str,
    online: bool,
    configured: bool,
    reachable: bool,
    #[serde(flatten)]
    reading: StatusReadingJson<'a>,
}

impl<'a> From<&'a StatusEntry> for StatusEntryJson<'a> {
    fn from(entry: &'a StatusEntry) -> Self {
        Self {
            dut: &entry.dut,
            hw_id: &entry.hw_id,
            online: entry.online,
            configured: entry.configured,
            reachable: entry.reading.is_reachable(),
            reading: StatusReadingJson::from(&entry.reading),
        }
    }
}

#[derive(Serialize)]
#[serde(untagged)]
enum StatusReadingJson<'a> {
    Reachable {
        protocol: u32,
        firmware: &'a str,
        uptime: u64,
        mp_runtime: StatusRuntimeJson,
    },
    Unreachable {
        error: &'a str,
    },
}

impl<'a> From<&'a StatusReading> for StatusReadingJson<'a> {
    fn from(reading: &'a StatusReading) -> Self {
        match reading {
            StatusReading::Reachable {
                protocol,
                firmware,
                uptime,
                heartbeat,
            } => Self::Reachable {
                protocol: *protocol,
                firmware,
                uptime: *uptime,
                mp_runtime: StatusRuntimeJson {
                    heartbeat: *heartbeat,
                },
            },
            StatusReading::Unreachable { error } => Self::Unreachable { error },
        }
    }
}

#[derive(Serialize)]
struct StatusRuntimeJson {
    heartbeat: u32,
}

pub fn channels(list: &ChannelList, json: bool) -> Result<(), CliError> {
    channels_to(&mut std::io::stdout().lock(), list, json)
}

fn channels_to(writer: &mut impl Write, list: &ChannelList, json: bool) -> Result<(), CliError> {
    let mut rows = list.channels.clone();
    rows.sort_by_key(|entry| entry.channel);
    if json {
        return emit_json_to(writer, &ChannelList { channels: rows });
    }
    if rows.is_empty() {
        return emit_to(writer, "No channels found.");
    }
    let mut builder = Builder::default();
    builder.push_record([
        "DUT",
        "CHANNEL",
        "ALIAS",
        "PORT",
        "TRANSPORT",
        "STATE",
        "TX",
        "RX",
    ]);
    for entry in &rows {
        builder.push_record([
            entry.dut.clone(),
            entry.channel.to_string(),
            entry.alias.clone().unwrap_or_else(|| "-".to_owned()),
            optional(entry.port.as_deref()),
            entry.transport.as_str().to_owned(),
            entry.state.as_str().to_owned(),
            rate_cell(entry.tx_bytes_per_sec),
            rate_cell(entry.rx_bytes_per_sec),
        ]);
    }
    let table = builder.build().to_string();
    for line in table.lines() {
        emit_to(writer, line)?;
    }
    Ok(())
}

fn rate_cell(rate: Option<u64>) -> String {
    match rate {
        None => "N/A".to_owned(),
        Some(bytes) if bytes < 1024 => format!("{bytes} B/s"),
        Some(bytes) if bytes < 1024 * 1024 => format!("{:.1} KiB/s", bytes as f64 / 1024.0),
        Some(bytes) => format!("{:.1} MiB/s", bytes as f64 / (1024.0 * 1024.0)),
    }
}

const DEVICE_SETUP_PACKAGE_LINE: &str =
    "the package was written and verified; this confirms the package, not that new channels are usable";
const DEVICE_SETUP_RESTART_LINE: &str =
    "restart the board for an added or changed board carrier to take effect";

pub fn device_setup(result: &SetupResult, json: bool) -> Result<(), CliError> {
    let mut stdout = std::io::stdout().lock();
    let mut stderr = std::io::stderr().lock();
    device_setup_to(&mut stdout, &mut stderr, result, json)
}

pub fn device_setup_to(
    writer: &mut impl Write,
    guidance: &mut impl Write,
    result: &SetupResult,
    json: bool,
) -> Result<(), CliError> {
    if json {
        emit_json_to(
            writer,
            &DeviceSetupJson {
                dut: &result.dut,
                hw_id: &result.hw_id,
                path: &result.path,
                size: result.size,
            },
        )?;
    } else {
        emit_to(writer, &format!("  dut: {}", result.dut))?;
        emit_to(writer, &format!("  hw_id: {}", result.hw_id))?;
        emit_to(writer, &format!("  path: {}", result.path))?;
        emit_to(writer, &format!("  size: {}", result.size))?;
    }
    emit_line_to(guidance, DEVICE_SETUP_PACKAGE_LINE, "stderr")?;
    emit_line_to(guidance, DEVICE_SETUP_RESTART_LINE, "stderr")
}

#[derive(Serialize)]
struct DeviceSetupJson<'a> {
    dut: &'a str,
    hw_id: &'a str,
    path: &'a str,
    size: usize,
}

pub fn device_dump(result: &DumpResult, json: bool) -> Result<(), CliError> {
    device_dump_to(&mut std::io::stdout().lock(), result, json)
}

pub fn device_dump_to(
    writer: &mut impl Write,
    result: &DumpResult,
    json: bool,
) -> Result<(), CliError> {
    if json {
        return emit_json_to(
            writer,
            &DeviceDumpJson {
                hw_id: &result.hw_id,
                path: &result.path,
                directory: result.directory.display().to_string(),
                document: result.document.display().to_string(),
                script: result.script.display().to_string(),
                size: result.size,
            },
        );
    }
    emit_to(writer, &format!("  hw_id: {}", result.hw_id))?;
    emit_to(writer, &format!("  path: {}", result.path))?;
    emit_to(
        writer,
        &format!("  directory: {}", result.directory.display()),
    )?;
    emit_to(
        writer,
        &format!("  document: {}", result.document.display()),
    )?;
    emit_to(writer, &format!("  script: {}", result.script.display()))?;
    emit_to(writer, &format!("  size: {}", result.size))
}

#[derive(Serialize)]
struct DeviceDumpJson<'a> {
    hw_id: &'a str,
    path: &'a str,
    directory: String,
    document: String,
    script: String,
    size: u64,
}

pub fn download(result: &DownloadResult, json: bool) -> Result<(), CliError> {
    download_to(&mut std::io::stdout().lock(), result, json)
}

pub fn download_to(
    writer: &mut impl Write,
    result: &DownloadResult,
    json: bool,
) -> Result<(), CliError> {
    if json {
        return emit_json_to(
            writer,
            &DownloadJson {
                dut: &result.dut,
                hw_id: &result.hw_id,
                target: &result.target,
                channel: result.channel.as_deref(),
                port: result.port.as_deref(),
                image: result.image.display().to_string(),
                pre_download: result.pre_download.as_deref(),
                post_download: result.post_download.as_deref(),
                exit_code: result.exit_code,
                stdout: &result.stdout,
                stderr: &result.stderr,
            },
        );
    }
    emit_to(writer, &format!("  dut: {}", result.dut))?;
    emit_to(writer, &format!("  hw_id: {}", result.hw_id))?;
    emit_to(writer, &format!("  target: {}", result.target))?;
    emit_to(
        writer,
        &format!("  channel: {}", optional(result.channel.as_deref())),
    )?;
    emit_to(
        writer,
        &format!("  port: {}", optional(result.port.as_deref())),
    )?;
    emit_to(writer, &format!("  image: {}", readable(&result.image)))?;
    emit_to(
        writer,
        &format!(
            "  pre_download: {}",
            optional(result.pre_download.as_deref())
        ),
    )?;
    emit_to(
        writer,
        &format!(
            "  post_download: {}",
            optional(result.post_download.as_deref())
        ),
    )?;
    emit_to(writer, &format!("  exit_code: {}", result.exit_code))
}

#[derive(Serialize)]
struct DownloadJson<'a> {
    dut: &'a str,
    hw_id: &'a str,
    target: &'a str,
    channel: Option<&'a str>,
    port: Option<&'a str>,
    image: String,
    pre_download: Option<&'a str>,
    post_download: Option<&'a str>,
    exit_code: i32,
    stdout: &'a str,
    stderr: &'a str,
}

pub fn plugin_check(result: &PluginCheck, json: bool) -> Result<(), CliError> {
    plugin_check_to(&mut std::io::stdout().lock(), result, json)
}

fn plugin_check_to(
    writer: &mut impl Write,
    result: &PluginCheck,
    json: bool,
) -> Result<(), CliError> {
    if json {
        return emit_json_to(
            writer,
            &PluginCheckJson {
                document: result.document.display().to_string(),
                model: &result.model,
                version: result.version.as_deref(),
                script: PluginCheckScriptJson {
                    path: result.script.display().to_string(),
                    bytes: result.script_bytes,
                    outside: result.script_outside,
                },
                channels: &result.channels,
                carriers: &result.carriers,
                package: LayoutJson::from(&result.package),
            },
        );
    }

    emit_to(
        writer,
        &format!("  document: {}", result.document.display()),
    )?;
    emit_to(writer, &format!("  model: {}", result.model))?;
    emit_to(
        writer,
        &format!("  version: {}", optional(result.version.as_deref())),
    )?;
    emit_to(
        writer,
        &format!("  script.path: {}", result.script.display()),
    )?;
    emit_to(writer, &format!("  script.bytes: {}", result.script_bytes))?;
    emit_to(
        writer,
        &format!("  script.outside: {}", result.script_outside),
    )?;
    if result.channels.is_empty() {
        emit_to(writer, "  channels: none")?;
    } else {
        for channel in &result.channels {
            emit_to(writer, &format!("  channel: {}", channel_line(channel)))?;
        }
    }
    if result.carriers.is_empty() {
        emit_to(writer, "  carriers: none")?;
    } else {
        for carrier in &result.carriers {
            emit_to(writer, &format!("  carrier: {}", channel_line(carrier)))?;
        }
    }
    emit_layout_to(writer, &result.package)
}

#[derive(Serialize)]
struct PluginCheckJson<'a> {
    document: String,
    model: &'a str,
    version: Option<&'a str>,
    script: PluginCheckScriptJson,
    channels: &'a [serde_json::Value],
    carriers: &'a [serde_json::Value],
    package: LayoutJson<'a>,
}

#[derive(Serialize)]
struct PluginCheckScriptJson {
    path: String,
    bytes: u32,
    outside: bool,
}

pub fn plugin_info(result: &PluginInfo, json: bool) -> Result<(), CliError> {
    plugin_info_to(&mut std::io::stdout().lock(), result, json)
}

fn plugin_info_to(
    writer: &mut impl Write,
    result: &PluginInfo,
    json: bool,
) -> Result<(), CliError> {
    if json {
        return emit_json_to(
            writer,
            &PluginInfoJson {
                hw_id: &result.hw_id,
                path: &result.path,
                package: LayoutJson::from(&result.package),
            },
        );
    }

    emit_to(writer, &format!("  hw_id: {}", result.hw_id))?;
    emit_to(writer, &format!("  path: {}", result.path))?;
    emit_layout_to(writer, &result.package)
}

#[derive(Serialize)]
struct PluginInfoJson<'a> {
    hw_id: &'a str,
    path: &'a str,
    package: LayoutJson<'a>,
}

#[derive(Serialize)]
struct LayoutJson<'a> {
    total_bytes: u32,
    sections: Vec<SectionJson<'a>>,
}

impl<'a> From<&'a Layout> for LayoutJson<'a> {
    fn from(layout: &'a Layout) -> Self {
        Self {
            total_bytes: layout.total_bytes,
            sections: layout.sections.iter().map(SectionJson::from).collect(),
        }
    }
}

#[derive(Serialize)]
struct SectionJson<'a> {
    #[serde(rename = "type")]
    kind: u32,
    #[serde(skip_serializing_if = "Option::is_none")]
    name: Option<&'a str>,
    offset: u32,
    length: u32,
}

impl<'a> From<&'a Section> for SectionJson<'a> {
    fn from(section: &'a Section) -> Self {
        Self {
            kind: section.kind,
            name: section.name(),
            offset: section.offset,
            length: section.length,
        }
    }
}

fn emit_layout_to(writer: &mut impl Write, package: &Layout) -> Result<(), CliError> {
    emit_to(
        writer,
        &format!("  package.total_bytes: {}", package.total_bytes),
    )?;
    for section in &package.sections {
        emit_to(writer, &section_line(section))?;
    }
    Ok(())
}

pub fn call(result: &DeviceRunResult, json: bool) -> Result<(), CliError> {
    call_to(&mut std::io::stdout().lock(), result, json)
}

fn call_to(writer: &mut impl Write, result: &DeviceRunResult, json: bool) -> Result<(), CliError> {
    if json {
        return emit_json_to(writer, result);
    }
    emit_to(writer, &format!("  hw_id: {}", result.hw_id))?;
    emit_to(writer, &format!("  function: {}", result.function))?;
    emit_to(writer, &format!("  source: {}", result.source.as_str()))?;
    emit_to(writer, &format!("  document: {}", result.document))?;
    emit_to(writer, &format!("  script: {}", result.script))?;
    emit_to(writer, &format!("  truncated: {}", result.truncated))?;
    emit_to(writer, &format!("  injected: {}", result.injected))?;
    emit_to(writer, "  stdout:")?;
    emit_bytes_to(writer, result.stdout.as_bytes())
}

fn section_line(section: &Section) -> String {
    match section.name() {
        Some(name) => format!(
            "  package.section: type {} name {} offset {} length {}",
            section.kind, name, section.offset, section.length
        ),
        None => format!(
            "  package.section: type {} offset {} length {}",
            section.kind, section.offset, section.length
        ),
    }
}

fn channel_line(channel: &serde_json::Value) -> String {
    let mut fields = Vec::new();
    if let Some(object) = channel.as_object() {
        for (key, value) in object {
            let rendered = match value {
                serde_json::Value::String(text) => text.clone(),
                other => other.to_string(),
            };
            fields.push(format!("{key}={rendered}"));
        }
    }
    fields.join(" ")
}

pub fn channel_read(result: &ChannelReadResult, json: bool) -> Result<(), CliError> {
    channel_read_to(&mut std::io::stdout().lock(), result, json)
}

fn channel_read_to(
    writer: &mut impl Write,
    result: &ChannelReadResult,
    json: bool,
) -> Result<(), CliError> {
    let bytes = result.data.decode().ok_or_else(|| {
        CliError::new(
            ErrorKind::IpcUnavailable,
            "the daemon answered channel data that is not valid base64",
        )
    })?;
    if json {
        return emit_json_to(writer, result);
    }
    emit_bytes_to(writer, &bytes)
}

pub fn channel_send(result: &ChannelSendResult, json: bool) -> Result<(), CliError> {
    channel_send_to(&mut std::io::stdout().lock(), result, json)
}

fn channel_send_to(
    writer: &mut impl Write,
    result: &ChannelSendResult,
    json: bool,
) -> Result<(), CliError> {
    if json {
        return emit_json_to(writer, result);
    }
    emit_to(writer, &format!("  dut: {}", result.dut))?;
    emit_to(writer, &format!("  channel: {}", result.channel))?;
    emit_to(writer, &format!("  sent: {}", result.sent))
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum StreamOutcome {
    Written,
    Closed,
}

pub(crate) enum BrokenPipePolicy {
    Ignore,
    Detach,
}

pub fn attachment_data(
    params: &ChannelDataParams,
    bytes: &[u8],
    json: bool,
) -> Result<StreamOutcome, CliError> {
    let mut stdout = std::io::stdout().lock();
    attachment_data_to(&mut stdout, params, bytes, json)
}

fn attachment_data_to(
    writer: &mut impl Write,
    params: &ChannelDataParams,
    bytes: &[u8],
    json: bool,
) -> Result<StreamOutcome, CliError> {
    let buffer;
    let payload: &[u8] = if json {
        let mut encoded = serde_json::to_string(params).map_err(encode_error)?;
        encoded.push('\n');
        buffer = encoded;
        buffer.as_bytes()
    } else {
        bytes
    };
    write_stdout_bytes(
        writer,
        payload,
        "cannot write to stdout",
        BrokenPipePolicy::Detach,
    )
}

pub fn attachment_lease(params: &ChannelLeaseParams) -> Result<(), CliError> {
    attachment_progress(&lease_line(params))
}

fn lease_line(params: &ChannelLeaseParams) -> String {
    let channel = params.channel;
    match &params.phase {
        ChannelLeasePhase::Lent { holder } => format!(
            "{channel} lent to {}; waiting for the lease to end (Ctrl-A Ctrl-C detaches)",
            escape_controls(holder)
        ),
        ChannelLeasePhase::Released => {
            format!("{channel} lease ended; waiting for capture to resume automatically")
        }
        ChannelLeasePhase::Resumed => format!("{channel} capture resumed"),
    }
}

pub fn attachment_input_refused(channel: CanonicalChannel) -> Result<(), CliError> {
    attachment_progress(&format!(
        "{channel} input was not sent while the channel is unavailable; discarded input will not be replayed"
    ))
}

fn attachment_progress(line: &str) -> Result<(), CliError> {
    attachment_progress_to(&mut std::io::stderr().lock(), &now_rfc3339(), line)
}

fn attachment_progress_to(
    writer: &mut impl Write,
    timestamp: &str,
    line: &str,
) -> Result<(), CliError> {
    writeln!(writer, "{timestamp} {line}")
        .and_then(|()| writer.flush())
        .map_err(|error| CliError::internal(format!("cannot write to stderr: {error}")))
}

fn escape_controls(text: &str) -> String {
    let mut escaped = String::with_capacity(text.len());
    for character in text.chars() {
        if character.is_control() {
            escaped.extend(character.escape_debug());
        } else {
            escaped.push(character);
        }
    }
    escaped
}

fn emit_json_to(writer: &mut impl Write, value: &impl Serialize) -> Result<(), CliError> {
    let encoded = serde_json::to_string(value).map_err(encode_error)?;
    emit_to(writer, &encoded)
}

fn emit_to(writer: &mut impl Write, line: &str) -> Result<(), CliError> {
    emit_line_to(writer, line, "stdout")
}

fn emit_line_to(writer: &mut impl Write, line: &str, stream: &str) -> Result<(), CliError> {
    match writeln!(writer, "{line}") {
        Ok(()) => Ok(()),
        Err(error) if error.kind() == std::io::ErrorKind::BrokenPipe => Ok(()),
        Err(error) => Err(CliError::internal(format!(
            "cannot write to {stream}: {error}"
        ))),
    }
}

fn emit_bytes_to(writer: &mut impl Write, bytes: &[u8]) -> Result<(), CliError> {
    write_stdout_bytes(
        writer,
        bytes,
        "cannot write to stdout",
        BrokenPipePolicy::Ignore,
    )
    .map(|_| ())
}

pub(crate) fn write_stdout_bytes(
    writer: &mut impl Write,
    bytes: &[u8],
    error_context: &str,
    broken_pipe: BrokenPipePolicy,
) -> Result<StreamOutcome, CliError> {
    match writer.write_all(bytes).and_then(|()| writer.flush()) {
        Ok(()) => Ok(StreamOutcome::Written),
        Err(error) if error.kind() == std::io::ErrorKind::BrokenPipe => match broken_pipe {
            BrokenPipePolicy::Ignore => Ok(StreamOutcome::Written),
            BrokenPipePolicy::Detach => Ok(StreamOutcome::Closed),
        },
        Err(error) => Err(CliError::internal(format!("{error_context}: {error}"))),
    }
}

fn optional<T: std::fmt::Display>(value: Option<T>) -> String {
    value.map_or_else(|| "-".to_owned(), |value| value.to_string())
}

pub(crate) fn encode_error(error: serde_json::Error) -> CliError {
    CliError::internal(format!("cannot render the output: {error}"))
}

#[cfg(test)]
mod tests;
