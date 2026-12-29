//! The download fake programmer: a std-only stand-in configured through the spawned
//! CLI's scoped environment, never through the tested argv.
//!
//! Controls follow version 1 of the protocol: every variable is optional, an empty
//! or invalid value fails the fixture instead of selecting a default, and the run
//! order is the argv record, the run marker, the optional stdin-EOF check, the
//! concurrently written stream bodies, the optional ready/release latch and finally
//! the configured numeric exit code or the Unix-only self-signal.

use std::env;
use std::ffi::{OsStr, OsString};
use std::fs;
use std::io::{self, Read, Write};
use std::path::Path;
use std::process;
use std::thread;
use std::time::Duration;

pub const ARGV_RECORD_MAGIC: &[u8] = b"HAND_FAKE_ARGV_V1\n";

#[cfg(unix)]
pub const HOST_TAG: u8 = b'U';
#[cfg(windows)]
pub const HOST_TAG: u8 = b'W';

enum ReportMode {
    PortBaudImage,
    TargetPortImage,
}

/// Run the fake programmer with this process's scoped environment controls.
///
/// # Errors
/// Fails on any invalid control, refused stdin input or fixture I/O error; it never
/// substitutes a default for an unset or unusable control.
pub fn run() -> io::Result<()> {
    let args: Vec<OsString> = env::args_os().skip(1).collect();
    let record_path = control("HAND_FAKE_ARGV_RECORD")?;
    let run_marker = control("HAND_FAKE_RUN_MARKER")?;
    let report = match report_mode("HAND_FAKE_REPORT")? {
        None => None,
        Some(mode) => Some(report_line(mode, &args)?),
    };
    let exit_code = exit_code("HAND_FAKE_EXIT_CODE")?;
    let stdout_body = body("HAND_FAKE_STDOUT_FILE")?;
    let stderr_body = body("HAND_FAKE_STDERR_FILE")?;
    let require_eof = flag("HAND_FAKE_REQUIRE_STDIN_EOF")?;
    let ready_marker = control("HAND_FAKE_READY_MARKER")?;
    let release_marker = control("HAND_FAKE_RELEASE_MARKER")?;
    let self_signal = control("HAND_FAKE_SELF_SIGNAL")?;

    if let Some(path) = record_path {
        fs::write(path, encode_argv_record(&args)?)?;
    }
    if let Some(path) = run_marker {
        fs::write(path, b"ran\n")?;
    }
    if require_eof {
        require_stdin_eof()?;
    }
    let mut stdout_payload = report.map(String::into_bytes).unwrap_or_default();
    stdout_payload.extend_from_slice(&stdout_body);
    let stdout_writer = stream_writer(stdout_payload, false);
    let stderr_writer = stream_writer(stderr_body, true);
    stdout_writer.join().expect("join the stdout writer")?;
    stderr_writer.join().expect("join the stderr writer")?;
    match (ready_marker, release_marker) {
        (None, None) => {}
        (Some(ready), Some(release)) => {
            fs::write(ready, b"ready\n")?;
            while !Path::new(&release).exists() {
                thread::sleep(Duration::from_millis(5));
            }
        }
        _ => {
            return Err(io::Error::other(
                "HAND_FAKE_READY_MARKER and HAND_FAKE_RELEASE_MARKER must be set together",
            ))
        }
    }
    if let Some(value) = self_signal {
        #[cfg(unix)]
        if value == "abort" {
            process::abort();
        }
        return Err(io::Error::other(format!(
            "HAND_FAKE_SELF_SIGNAL is not supported: {value}"
        )));
    }
    process::exit(i32::from(exit_code));
}

fn control(name: &str) -> io::Result<Option<String>> {
    match env::var(name) {
        Ok(value) if value.is_empty() => Err(io::Error::other(format!("{name} is empty"))),
        Ok(value) => Ok(Some(value)),
        Err(env::VarError::NotPresent) => Ok(None),
        Err(error) => Err(io::Error::other(format!("{name}: {error}"))),
    }
}

fn flag(name: &str) -> io::Result<bool> {
    match control(name)?.as_deref() {
        None => Ok(false),
        Some("1") => Ok(true),
        Some("0") => Ok(false),
        Some(value) => Err(io::Error::other(format!("{name} is not 0 or 1: {value}"))),
    }
}

fn exit_code(name: &str) -> io::Result<u8> {
    match control(name)? {
        None => Ok(0),
        Some(value) => value
            .parse()
            .map_err(|_| io::Error::other(format!("{name} is not 0-255: {value}"))),
    }
}

fn report_mode(name: &str) -> io::Result<Option<ReportMode>> {
    match control(name)? {
        None => Ok(None),
        Some(value) => match value.as_str() {
            "port-baud-image" => Ok(Some(ReportMode::PortBaudImage)),
            "target-port-image" => Ok(Some(ReportMode::TargetPortImage)),
            _ => Err(io::Error::other(format!(
                "{name} is not a report mode: {value}"
            ))),
        },
    }
}

fn report_line(mode: ReportMode, args: &[OsString]) -> io::Result<String> {
    let labels = match mode {
        ReportMode::PortBaudImage => ["port", "baud", "image"],
        ReportMode::TargetPortImage => ["target", "port", "image"],
    };
    let [first, second, third, ..] = args else {
        return Err(io::Error::other(
            "the report mode consumes three tested arguments",
        ));
    };
    Ok(format!(
        "{}={} {}={} {}={}\n",
        labels[0],
        first.to_string_lossy(),
        labels[1],
        second.to_string_lossy(),
        labels[2],
        third.to_string_lossy()
    ))
}

fn body(name: &str) -> io::Result<Vec<u8>> {
    match control(name)? {
        None => Ok(Vec::new()),
        Some(path) => fs::read(path),
    }
}

fn require_stdin_eof() -> io::Result<()> {
    let mut buffer = [0u8; 4096];
    match io::stdin().lock().read(&mut buffer) {
        Ok(0) => Ok(()),
        Ok(read) => Err(io::Error::other(format!(
            "expected stdin EOF, read {read} input byte(s)"
        ))),
        Err(error) => Err(io::Error::other(format!("stdin read failed: {error}"))),
    }
}

fn stream_writer(payload: Vec<u8>, to_stderr: bool) -> thread::JoinHandle<io::Result<()>> {
    thread::spawn(move || {
        if to_stderr {
            let mut stream = io::stderr().lock();
            stream.write_all(&payload)?;
            stream.flush()
        } else {
            let mut stream = io::stdout().lock();
            stream.write_all(&payload)?;
            stream.flush()
        }
    })
}

/// Encode the version-1 argv record: the ASCII header, this host's tag byte, a
/// little-endian argument count and per argument a little-endian u32 unit count
/// followed by its raw Unix bytes or UTF-16LE code units.
///
/// # Errors
/// Fails when an argument or the whole record exceeds a `u32` unit count.
pub fn encode_argv_record(args: &[OsString]) -> io::Result<Vec<u8>> {
    let mut record = Vec::from(ARGV_RECORD_MAGIC);
    record.push(HOST_TAG);
    record.extend_from_slice(&record_len(args.len())?.to_le_bytes());
    for arg in args {
        let units = arg_units(arg.as_os_str());
        record.extend_from_slice(&record_len(units.len())?.to_le_bytes());
        encode_units(&mut record, &units);
    }
    Ok(record)
}

fn record_len(len: usize) -> io::Result<u32> {
    u32::try_from(len).map_err(|_| io::Error::other("argv record length exceeds u32"))
}

#[cfg(unix)]
fn arg_units(arg: &OsStr) -> Vec<u8> {
    use std::os::unix::ffi::OsStrExt as _;

    arg.as_bytes().to_vec()
}

#[cfg(windows)]
fn arg_units(arg: &OsStr) -> Vec<u16> {
    use std::os::windows::ffi::OsStrExt as _;

    arg.encode_wide().collect()
}

#[cfg(unix)]
fn encode_units(record: &mut Vec<u8>, units: &[u8]) {
    record.extend_from_slice(units);
}

#[cfg(windows)]
fn encode_units(record: &mut Vec<u8>, units: &[u16]) {
    for unit in units {
        record.extend_from_slice(&unit.to_le_bytes());
    }
}
