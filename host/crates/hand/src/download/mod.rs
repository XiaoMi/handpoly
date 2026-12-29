use std::ffi::{OsStr, OsString};
use std::fs;
use std::io::{Read, Write};
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};

use hand_contracts::{
    ChannelEntryFile, ChannelLeasePort, ChannelLendParams, ChannelLendResult, ErrorKind,
    LendDocument, SuccessEvidence, Target, EVIDENCE_TAIL_BYTES, METHOD_CHANNEL_LEND,
    METHOD_CHANNEL_RELEASE, METHOD_DEVICE_RUN,
};
use hand_daemon::{paths::readable, DEFAULT_BAUD_RATE};

use crate::client::{LeaseFailure, LeaseSession};
use crate::error::CliError;
use crate::output;
use crate::setup::PACKAGE_PATH;
use crate::sys::status_message;
use crate::tools;

const CAPTURE_BYTES: usize = hand_daemon::repl::CAPTURE_CAP;

const TAIL_BYTES: usize = 2000;

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct DownloadResult {
    pub dut: String,
    pub hw_id: String,
    pub target: String,
    pub channel: Option<String>,
    pub port: Option<String>,
    pub image: PathBuf,
    pub pre_download: Option<String>,
    pub post_download: Option<String>,
    pub exit_code: i32,
    pub stdout: String,
    pub stderr: String,
}

struct ChildOutcome {
    exit_code: i32,
    stdout: String,
    stderr: String,
}

const HOLDER: &str = "download";

pub fn run(
    image: Option<&str>,
    device: Option<&str>,
    target: Option<&str>,
    json: bool,
) -> Result<(), CliError> {
    let cwd = crate::ipc::working_directory("download")?;
    let spelled = image.map(|text| resolve_against(&cwd, text));
    let endpoint = crate::ipc::endpoint()?;
    let mut session = LeaseSession::connect(&endpoint)
        .map_err(|failure| lease_fault(failure, METHOD_CHANNEL_LEND))?;
    let lease = session
        .lend(&ChannelLendParams {
            dut: device.map(str::to_owned),
            channels: None,
            holder: HOLDER.to_owned(),
            cwd: cwd.display().to_string(),
            target: target.map(str::to_owned),
        })
        .map_err(|failure| lease_fault(failure, METHOD_CHANNEL_LEND))?;
    let run = execute(&mut session, &lease, spelled, &cwd, json);
    let released = session
        .release(&lease.lease)
        .map_err(|failure| lease_fault(failure, METHOD_CHANNEL_RELEASE));
    let (settled, child) = match (run, released) {
        (Err(error), _) => return Err(error),
        (Ok(_), Err(error)) => return Err(error),
        (Ok(ok), Ok(_)) => ok,
    };
    output::download(
        &DownloadResult {
            dut: lease.dut.clone(),
            hw_id: lease.hw_id.clone(),
            target: settled.target.name.clone(),
            channel: settled.channel,
            port: settled.port,
            image: settled.image,
            pre_download: settled.target.pre_download,
            post_download: settled.target.post_download,
            exit_code: child.exit_code,
            stdout: child.stdout,
            stderr: child.stderr,
        },
        json,
    )
}

#[derive(Debug)]
struct Settled {
    target: Target,
    image: PathBuf,
    channel: Option<String>,
    port: Option<String>,
    baud_rate: Option<u32>,
}

fn execute(
    session: &mut LeaseSession,
    lease: &ChannelLendResult,
    spelled: Option<PathBuf>,
    cwd: &Path,
    json: bool,
) -> Result<(Settled, ChildOutcome), CliError> {
    let settled = settle(lease, spelled, cwd)?;
    if let Some(name) = settled.target.pre_download.as_deref() {
        run_hook(session, &lease.hw_id, name, cwd)?;
    }
    let values = RenderValues::new(settled.port.as_deref(), settled.baud_rate, &settled.image);
    let child = run_child(&settled.target, &values, !json)?;
    if let Some(name) = settled.target.post_download.as_deref() {
        run_hook(session, &lease.hw_id, name, cwd)?;
    }
    Ok((settled, child))
}

fn settle(
    lease: &ChannelLendResult,
    spelled: Option<PathBuf>,
    cwd: &Path,
) -> Result<Settled, CliError> {
    let document = &lease.document;
    let target = document
        .download
        .targets
        .iter()
        .find(|target| target.name == document.target)
        .cloned()
        .ok_or_else(|| {
            unreadable_answer(format!(
                "the `{}` answer selected the target `{}`, which its own document does not declare",
                "channel.lend", document.target
            ))
        })?;
    let (channel, port) = borrowed(&target, document, &lease.channels)?;
    check_evidence(&target)?;
    let baud_rate = baud_rate(document, &target, channel.as_deref());
    let image = settle_image(spelled, &target, document, cwd)?;
    Ok(Settled {
        target,
        image,
        channel,
        port,
        baud_rate,
    })
}

fn borrowed(
    target: &Target,
    document: &LendDocument,
    channels: &[ChannelLeasePort],
) -> Result<(Option<String>, Option<String>), CliError> {
    match (target.channel.as_deref(), channels) {
        (None, []) => Ok((None, None)),
        (Some(named), [lent]) => {
            let channel = lent.channel.to_string();
            if named != channel && named_entry(document, named, &channel).is_none() {
                return Err(unreadable_answer(format!(
                    "the `channel.lend` answer lent the channel `{channel}` to the target `{}`, \
                     which names `{named}` and whose document declares no entry for it",
                    target.name
                )));
            }
            if lent.port.is_empty() {
                return Err(CliError::new(
                    ErrorKind::ConfigInvalid,
                    format!(
                        "the `channel.lend` answer lent the channel `{channel}`, which has no port \
                         to hand over, so the target `{}` cannot program through it",
                        target.name
                    ),
                ));
            }
            Ok((Some(channel), Some(lent.port.clone())))
        }
        (uart, lent) => Err(unreadable_answer(format!(
            "the `channel.lend` answer lent {} channels for the target `{}`, which {} a UART",
            lent.len(),
            target.name,
            if uart.is_some() {
                "declares"
            } else {
                "declares no"
            }
        ))),
    }
}

/// The `success` evidence one leased target declares, refused when this build
/// cannot enforce it.
///
/// The loader owns the rule, and a document it validates always carries evidence
/// this check accepts. It is repeated here because the lease is an answer from
/// another process: an evidence object that names neither stream would verify
/// nothing while reading as verification, and a blank text would reach the
/// matcher's zero-width window and abort the command with a panic before its
/// lease is released. Both are `unreadable_answer`, the refusal the other
/// lease-answer facts use.
fn check_evidence(target: &Target) -> Result<(), CliError> {
    let Some(evidence) = target.success.as_ref() else {
        return Ok(());
    };
    if evidence.stdout.is_none() && evidence.stderr.is_none() {
        return Err(unreadable_answer(format!(
            "the `channel.lend` answer declares `success` for the target `{}` but names neither \
             `stdout` nor `stderr`, so this build cannot tell what the run must print",
            target.name
        )));
    }
    for (member, declared) in [
        ("stdout", evidence.stdout.as_deref()),
        ("stderr", evidence.stderr.as_deref()),
    ] {
        let Some(text) = declared else {
            continue;
        };
        if text.is_empty()
            || text
                .chars()
                .all(|character| character.is_ascii_whitespace())
        {
            return Err(unreadable_answer(format!(
                "the `channel.lend` answer carries a blank `success` member `{member}` for the \
                 target `{}`, which this build cannot enforce",
                target.name
            )));
        }
        if text.len() > EVIDENCE_TAIL_BYTES {
            return Err(unreadable_answer(format!(
                "the `channel.lend` answer carries a `success` member `{member}` for the target \
                 `{}` that is {} bytes, longer than the {EVIDENCE_TAIL_BYTES}-byte tail this \
                 build searches, so the run could never match it",
                target.name,
                text.len()
            )));
        }
    }
    Ok(())
}

fn named_entry<'a>(
    document: &'a LendDocument,
    named: &str,
    channel: &str,
) -> Option<&'a ChannelEntryFile> {
    document.channels.iter().find(|entry| {
        entry.channel == channel
            && (entry.channel == named || entry.alias.as_deref() == Some(named))
    })
}

fn baud_rate(document: &LendDocument, target: &Target, channel: Option<&str>) -> Option<u32> {
    let channel = channel?;
    let named = target.channel.as_deref()?;
    Some(
        named_entry(document, named, channel)
            .and_then(|entry| entry.baud_rate)
            .unwrap_or(DEFAULT_BAUD_RATE),
    )
}

fn settle_image(
    spelled: Option<PathBuf>,
    target: &Target,
    document: &LendDocument,
    cwd: &Path,
) -> Result<PathBuf, CliError> {
    let path = match spelled {
        Some(spelled) => spelled,
        None => {
            let Some(base) = document.image_base.as_deref() else {
                return Err(CliError::new(
                    ErrorKind::ConfigInvalid,
                    format!(
                        "the download target `{}` comes from the board's published package \
                         {PACKAGE_PATH}, whose image this host cannot resolve: pass the image to \
                         flash as <IMAGE>",
                        target.name
                    ),
                )
                .with_hint(
                    "a board's package declares its image relative to the product's own \
                     directory; <IMAGE> names the copy this host can read",
                ));
            };
            let base = Path::new(base);
            let declared = target.image.as_ref().ok_or_else(|| {
                CliError::new(
                    ErrorKind::ConfigInvalid,
                    format!(
                        "the download target `{}` declares no `image` in {}, and no <IMAGE> was \
                         given",
                        target.name,
                        readable(base.join("plugin.json"))
                    ),
                )
                .with_hint("pass the image to flash as the command's <IMAGE> argument")
            })?;
            if declared.is_absolute() {
                declared.clone()
            } else {
                base.join(declared)
            }
        }
    };
    let path = if path.is_absolute() {
        path
    } else {
        cwd.join(path)
    };
    let metadata = fs::metadata(&path).map_err(|error| unusable_image(&path, &error))?;
    if !metadata.is_file() {
        return Err(CliError::new(
            ErrorKind::ConfigInvalid,
            format!(
                "the download image {} is not a regular file",
                readable(path.as_path())
            ),
        ));
    }
    fs::File::open(&path).map_err(|error| unusable_image(&path, &error))?;
    Ok(path)
}

fn unusable_image(path: &Path, error: &std::io::Error) -> CliError {
    CliError::new(
        ErrorKind::ConfigInvalid,
        format!("cannot use the download image {}: {error}", readable(path)),
    )
}

fn resolve_against(cwd: &Path, spelled: &str) -> PathBuf {
    let path = PathBuf::from(spelled);
    if path.is_absolute() {
        path
    } else {
        cwd.join(path)
    }
}

fn unreadable_answer(detail: String) -> CliError {
    CliError::new(ErrorKind::IpcUnavailable, detail).with_hint(crate::ipc::DAEMON_RESTART_HINT)
}

fn lease_fault(failure: LeaseFailure, method: &str) -> CliError {
    match failure {
        LeaseFailure::Daemon(payload) if payload.kind == ErrorKind::UnknownMethod => CliError::new(
            ErrorKind::IpcUnavailable,
            format!("the daemon does not implement `{method}`"),
        )
        .with_hint(crate::ipc::DAEMON_RESTART_HINT),
        LeaseFailure::Daemon(payload) => CliError::daemon(payload),
        LeaseFailure::NotRunning => CliError::new(
            ErrorKind::IpcUnavailable,
            "the daemon stopped before answering the lease request",
        )
        .with_hint(crate::ipc::LAZY_START_HINT),
        LeaseFailure::Unavailable(failure) => {
            let error = CliError::new(ErrorKind::IpcUnavailable, failure.detail);
            match failure.hint {
                Some(hint) => error.with_hint(hint),
                None => error.with_hint(
                    "a lease belongs to the connection that asked for it, so this one was not \
                     retried",
                ),
            }
        }
        LeaseFailure::Finished => CliError::new(
            ErrorKind::IpcUnavailable,
            "the lease connection had already ended, so this request was not sent",
        )
        .with_hint("retry the command"),
    }
}

fn run_hook(
    session: &mut LeaseSession,
    hw_id: &str,
    name: &str,
    cwd: &Path,
) -> Result<(), CliError> {
    session
        .run(hw_id, name, &cwd.display().to_string())
        .map(|_answer| ())
        .map_err(|failure| lease_fault(failure, METHOD_DEVICE_RUN))
}

struct RenderValues {
    port: Option<String>,
    baud_rate: Option<String>,
    image: String,
}

impl RenderValues {
    fn new(port: Option<&str>, baud_rate: Option<u32>, image: &Path) -> Self {
        Self {
            port: port.map(str::to_owned),
            baud_rate: baud_rate.map(|rate| rate.to_string()),
            image: image.display().to_string(),
        }
    }

    fn text(&self, name: &str) -> Option<&str> {
        match name {
            "port" => self.port.as_deref(),
            "baud_rate" => self.baud_rate.as_deref(),
            "image" => Some(&self.image),
            _ => None,
        }
    }
}

const TOOL_DIR: &str = "tool_dir";

const PLACEHOLDERS: [&str; 4] = ["port", "baud_rate", "image", TOOL_DIR];

enum Brace<'a> {
    Placeholder(&'a str),
    Verbatim,
}

fn brace_at(template: &str, open: usize) -> (Brace<'_>, usize) {
    let after = &template[open + 1..];
    let Some(close) = after.find('}') else {
        return (Brace::Verbatim, template.len());
    };
    let name = &after[..close];
    let end = open + close + 2;
    if name.contains('{') || !PLACEHOLDERS.contains(&name) {
        return (Brace::Verbatim, end);
    }
    (Brace::Placeholder(name), end)
}

fn render_program(template: &str, values: &RenderValues) -> String {
    let mut rendered = String::with_capacity(template.len());
    let mut rest = template;
    while let Some(open) = rest.find('{') {
        rendered.push_str(&rest[..open]);
        let (brace, end) = brace_at(rest, open);
        match brace {
            Brace::Placeholder(name) => match values.text(name) {
                Some(text) => rendered.push_str(text),
                None => rendered.push_str(&rest[open..end]),
            },
            Brace::Verbatim => rendered.push_str(&rest[open..end]),
        }
        rest = &rest[end..];
    }
    rendered.push_str(rest);
    rendered
}

fn render_argument(template: &str, values: &RenderValues, tool_dir: Option<&OsStr>) -> OsString {
    let mut rendered = OsString::with_capacity(template.len());
    let mut rest = template;
    while let Some(open) = rest.find('{') {
        rendered.push(&rest[..open]);
        let (brace, end) = brace_at(rest, open);
        match brace {
            Brace::Placeholder(TOOL_DIR) => match tool_dir {
                Some(directory) => rendered.push(directory),
                None => rendered.push(&rest[open..end]),
            },
            Brace::Placeholder(name) => match values.text(name) {
                Some(text) => rendered.push(text),
                None => rendered.push(&rest[open..end]),
            },
            Brace::Verbatim => rendered.push(&rest[open..end]),
        }
        rest = &rest[end..];
    }
    rendered.push(rest);
    rendered
}

fn demands_tool_dir(arguments: &[String]) -> bool {
    arguments.iter().any(|argument| {
        let mut rest = argument.as_str();
        while let Some(open) = rest.find('{') {
            let (brace, end) = brace_at(rest, open);
            if matches!(brace, Brace::Placeholder(TOOL_DIR)) {
                return true;
            }
            rest = &rest[end..];
        }
        false
    })
}

fn tool_directory(
    program: &str,
    executable: &tools::ResolvedExecutable,
) -> Result<OsString, CliError> {
    executable
        .tool_directory()
        .map(OsStr::to_os_string)
        .ok_or_else(|| {
            CliError::new(
                ErrorKind::ConfigInvalid,
                format!(
                    "cannot derive `{{tool_dir}}` for the requested programmer `{program}`: the \
                     selected candidate {} has no parent directory",
                    executable.path.display()
                ),
            )
            .with_hint(
                "select an executable inside its own directory, or provide another explicit \
                 executable path",
            )
        })
}

fn run_child(
    target: &Target,
    values: &RenderValues,
    stream: bool,
) -> Result<ChildOutcome, CliError> {
    let (command, evidence) = (&target.command, target.success.as_ref());
    let Some((program_template, arguments)) = command.split_first() else {
        return Err(CliError::new(
            ErrorKind::ConfigInvalid,
            "the download command is empty, so there is no programmer to run",
        ));
    };
    let program = render_program(program_template, values);
    let executable = tools::resolve(&program)?;
    let tool_dir = if demands_tool_dir(arguments) {
        Some(tool_directory(&program, &executable)?)
    } else {
        None
    };
    let arguments: Vec<OsString> = arguments
        .iter()
        .map(|argument| render_argument(argument, values, tool_dir.as_deref()))
        .collect();
    let mut child = Command::new(&executable.path)
        .args(&arguments)
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .map_err(|error| {
            CliError::new(
                ErrorKind::ConfigInvalid,
                format!(
                    "cannot start requested programmer `{program}` at {}: {error}",
                    executable.path.display()
                ),
            )
            .with_hint(executable.startup_hint())
        })?;
    let stdout = child
        .stdout
        .take()
        .expect("a piped child has a stdout reader");
    let stderr = child
        .stderr
        .take()
        .expect("a piped child has a stderr reader");
    let stdout_drain = drain(stdout, stream);
    let stderr_drain = drain(stderr, stream);
    let status = child.wait().map_err(|error| {
        CliError::internal(format!(
            "cannot wait for the programmer `{program}`: {error}"
        ))
    })?;
    let stdout = join(stdout_drain);
    let stderr = join(stderr_drain);
    if status.success() {
        let missed = evidence
            .and_then(|evidence| missing_evidence(&target.name, evidence, &stdout, &stderr));
        if let Some(mut message) = missed {
            for (name, kept) in [("stdout", &stdout), ("stderr", &stderr)] {
                if kept.is_empty() {
                    continue;
                }
                message.push_str(&format!(
                    "; {name} (last {TAIL_BYTES} bytes): {}",
                    tail(kept)
                ));
            }
            return Err(CliError::new(ErrorKind::DeviceProvisionFailed, message)
                .with_hint("the image was not flashed; the channel was released"));
        }
        return Ok(ChildOutcome {
            exit_code: 0,
            stdout: decode(&stdout),
            stderr: decode(&stderr),
        });
    }
    let mut message = status_message(&program, &status);
    for (name, kept) in [("stdout", &stdout), ("stderr", &stderr)] {
        if kept.is_empty() {
            continue;
        }
        message.push_str(&format!(
            "; {name} (last {TAIL_BYTES} bytes): {}",
            tail(kept)
        ));
    }
    Err(CliError::new(ErrorKind::DeviceProvisionFailed, message)
        .with_hint("the image was not flashed; the channel was released"))
}

fn drain(mut pipe: impl Read + Send + 'static, stream: bool) -> std::thread::JoinHandle<Vec<u8>> {
    std::thread::spawn(move || {
        let mut kept: Vec<u8> = Vec::new();
        let mut chunk = vec![0u8; 8192];
        loop {
            match pipe.read(&mut chunk) {
                Ok(0) => return kept,
                Ok(read) => {
                    if stream {
                        let mut diagnostics = std::io::stderr().lock();
                        let _ = diagnostics.write_all(&chunk[..read]);
                        let _ = diagnostics.flush();
                    }
                    kept.extend_from_slice(&chunk[..read]);
                    if kept.len() > CAPTURE_BYTES {
                        let excess = kept.len() - CAPTURE_BYTES;
                        kept.drain(..excess);
                    }
                }
                Err(error) if error.kind() == std::io::ErrorKind::Interrupted => {}
                Err(_) => return kept,
            }
        }
    })
}

fn join(handle: std::thread::JoinHandle<Vec<u8>>) -> Vec<u8> {
    handle.join().unwrap_or_default()
}

fn decode(kept: &[u8]) -> String {
    String::from_utf8_lossy(kept).into_owned()
}

fn tail(kept: &[u8]) -> String {
    let start = kept.len().saturating_sub(TAIL_BYTES);
    decode(&kept[start..])
}

/// The failure wording for a run whose exit status agreed but whose output did not.
///
/// `None` when every declared stream carries its evidence, which is what a successful
/// run answers. The message names the target, the stream and the text sought, and says
/// the exit status was `0` on purpose: an operator reading it must see that the number
/// agreed and that the output is what disagreed.
fn missing_evidence(
    target: &str,
    evidence: &SuccessEvidence,
    stdout: &[u8],
    stderr: &[u8],
) -> Option<String> {
    for (member, declared, captured) in [
        ("stdout", evidence.stdout.as_deref(), stdout),
        ("stderr", evidence.stderr.as_deref(), stderr),
    ] {
        let Some(text) = declared else {
            continue;
        };
        if carries(captured, text) {
            continue;
        }
        return Some(format!(
            "the programmer exited with status 0, but its {member} does not carry the download \
             target `{target}`'s success evidence `{text}` in its last {EVIDENCE_TAIL_BYTES} bytes"
        ));
    }
    None
}

/// Whether the last [`EVIDENCE_TAIL_BYTES`] of `captured` contain `evidence` verbatim.
///
/// A byte search, not a decoded one: lossy decoding could replace bytes and let the
/// rule match text the programmer never printed in that form. Case is significant and
/// nothing is normalized, so evidence declared without a line ending matches a CRLF
/// and an LF emitter alike.
fn carries(captured: &[u8], evidence: &str) -> bool {
    let needle = evidence.as_bytes();
    let from = captured.len().saturating_sub(EVIDENCE_TAIL_BYTES);
    captured[from..]
        .windows(needle.len())
        .any(|window| window == needle)
}

#[cfg(test)]
mod tests;
