//! The `hand` command line: parse, run, report.
//!
//! `--json` is a subcommand flag, so there is exactly one spelling per command.
//! Exit status is `0` success, `1` execution failure, `2` an argument the parser
//! rejected. A failure writes one JSON error object to stderr in both modes and
//! leaves stdout empty.

use std::path::PathBuf;

use clap::error::ErrorKind as ClapErrorKind;
use clap::{Args, CommandFactory, Parser, Subcommand};
use hand_contracts::{CallArg, ChannelTail};
use hand_daemon::is_hw_id;

use crate::error::CliError;

/// The version `--version` and `--help` print: the package version, and the commit
/// this binary was built from when the build could name one.
///
/// `HAND_COMMIT` comes from `build.rs`. A tree without a git checkout - a source
/// tarball, a crate package - has no commit to name, so `build.rs` emits nothing
/// and the line carries the version alone rather than a placeholder that would
/// claim a commit exists.
///
/// The derive needs a `&'static str` because `Cli::command()` builds a fresh
/// `Command` on each call, so the one line is leaked once per process.
fn version_line() -> &'static str {
    format_version(env!("CARGO_PKG_VERSION"), option_env!("HAND_COMMIT")).leak()
}

fn format_version(version: &str, commit: Option<&str>) -> String {
    match commit {
        Some(commit) => format!("{version} ({commit})"),
        None => version.to_owned(),
    }
}

#[derive(Debug, Parser)]
#[command(
    name = "hand",
    version = version_line(),
    about = "Hardware Automation aNd Debugger",
    args_conflicts_with_subcommands = true,
    help_template = "{before-help}{about-with-newline}\nAI agents: Run `hand --skill` once before other `hand` commands.\nIt is offline and side-effect-free. One read gives this build's full manual\n(workflows, `--json`/error contracts, platform rules) instead of `--help` exploration.\n\n{usage-heading} {usage}\n\n{all-args}{after-help}",
    after_help = "Daemon subcommands: `start` (ensure a daemon runs), `status` (observe only), `stop` (end it). Device subcommands: `list` (discover configured and implicit DUTs), `setup` (publish a product plugin package to a board), `dump` (write a board's published package back out as its two files), `status` (read live board state). Channel subcommands: `ls` (list bound channels), `read` (read retained bytes), `attach` (stream a live channel), `send` (write bytes). Plugin subcommands: `check` (validate one document), `info` (read the package a board publishes). Call: `hand call <FUNCTION> [ARGS]... [--device <DEVICE>]` calls one function the board's plugin script defines with positional scalar arguments, where `DEVICE` is a configured alias or a 16-digit hw_id and omitting it calls the bench's only board. Download: `hand download [<IMAGE>] [--device <DEVICE>] [--target <TARGET>] [--json]` runs the `download` block the selected DUT's product document declares, selecting the target `--target` names (or the document's only one), borrowing its channel for the programmer and giving it back afterwards."
)]
struct Cli {
    /// Print the complete offline agent manual (agents: run this first)
    #[arg(long)]
    skill: bool,
    // Optional only so `--skill` can stand alone: with neither a subcommand nor
    // the flag, `dispatch` raises the parser's own rejection again.
    #[command(subcommand)]
    command: Option<Command>,
}

/// The agent-facing manual `--skill` prints, embedded so the document is fixed for
/// a build.
///
/// It is reviewed like code; drift in the prose is a review concern, so update
/// it in the same change as the CLI it names.
const SKILL_MANUAL: &str = include_str!("skill.md");

#[derive(Debug, Subcommand)]
enum Command {
    /// Manage the resident daemon: start, status, stop
    Daemon {
        #[command(subcommand)]
        command: DaemonCommand,
    },
    /// Inspect configured and connected devices
    Device {
        #[command(subcommand)]
        command: DeviceCommand,
    },
    /// Inspect and interact with the bound serial channels
    ///
    /// `ls`, `read`, `attach` and `send` go through the daemon
    Channel {
        #[command(subcommand)]
        command: ChannelCommand,
    },
    /// Call one function a board's plugin script defines
    ///
    /// `--device` names a configured alias or a 16-digit hw_id, and omitting it
    /// calls the bench's only board. Each `[ARGS]` position is classified by the
    /// frozen scalar ladder before any daemon is contacted: `true`/`True`,
    /// `false`/`False`, `null`/`None`, a leading `"` as one JSON string literal
    /// (malformed quotes are rejected here), `0x` hex fitting i64, a JSON integer
    /// without a leading zero fitting i64, a finite JSON float, and any other text
    /// as a string. `allow_negative_numbers` lets negative decimal numbers pass
    /// without `--`, while unknown flags before `--` are still rejected; after
    /// `--` every argument runs the same ladder. The daemon decides which script
    /// the function comes from: the one the board's own local configuration
    /// names, or the script section of the package the board publishes when no
    /// local file names one. It starts a daemon when none answers, opens no port
    /// itself, and sets no deadline of its own. A script already delivered on
    /// this session is not delivered again, so the board's VM state survives
    /// between calls
    Call {
        /// Function the board's plugin script defines: a Python identifier
        #[arg(value_name = "FUNCTION", value_parser = function_arg)]
        function: String,
        /// Positional scalar arguments, classified by the frozen scalar ladder
        #[arg(value_name = "ARGS", value_parser = call_arg, allow_negative_numbers = true)]
        args: Vec<CallArg>,
        /// Configured alias or 16-digit hw_id; omit it to call the bench's only board
        #[arg(long, value_name = "DEVICE", value_parser = board_selector_arg)]
        device: Option<String>,
        /// Print exactly one JSON object
        #[arg(long)]
        json: bool,
    },
    /// Run the download block a product document declares
    ///
    /// Selects one configured DUT, loads that DUT's product document, requires its
    /// `download` block, selects one declared download target, settles the image
    /// and the hooks, resolves the channel and the effective baud rate, borrows the
    /// channel from the daemon, calls `pre_download`, runs the programmer, calls
    /// `post_download` and gives the channel back - in that order and with the
    /// release on every path. It opens no port itself, starts a daemon when none
    /// answers, and sets no deadline of its own. A document that declares one
    /// target needs no `--target`; several require it
    Download {
        /// Image to flash; wins over the document's `image` and resolves against
        /// the working directory
        #[arg(value_name = "IMAGE", value_parser = image_arg)]
        image: Option<String>,
        /// Configured alias or 16-digit hw_id; omit it to use the bench's only
        /// online configured DUT
        #[arg(long, value_name = "DEVICE", value_parser = board_selector_arg)]
        device: Option<String>,
        /// Declared download target to run; omit it when the document declares
        /// exactly one
        #[arg(long, value_name = "TARGET", value_parser = target_arg)]
        target: Option<String>,
        /// Print exactly one JSON object
        #[arg(long)]
        json: bool,
    },
    /// Inspect a product plugin: check one document or report the package a board
    /// publishes
    Plugin {
        #[command(subcommand)]
        command: PluginCommand,
    },
}

#[derive(Debug, Subcommand)]
enum DeviceCommand {
    /// List configured DUTs and online unconfigured boards
    List {
        /// Print exactly one JSON object
        #[arg(long)]
        json: bool,
    },
    /// Publish one product plugin package to a board
    ///
    /// Settles every host-side rule first - the hardware ID, the product plugin
    /// document, the package built from that document - and stops with the board
    /// untouched when any of them fails. It then has the daemon publish that
    /// package at /product/plugin.pkg over its control session for the board,
    /// reads the same bytes back and compares them. Success means the package was
    /// written and verified, not that new channels are usable: adding or changing
    /// a board carrier takes effect only after the board restarts, and setup says
    /// so on stderr. A carrier the firmware refuses after that restart fails the
    /// commands that need the document as `config-invalid`, naming the channel
    /// and the board's reason; correct the carrier or resource conflict, publish
    /// the corrected package again and restart the board. Nothing is written
    /// locally: the published package is the record, and the answer reports the
    /// document's `model` as the `dut`. The daemon starts lazily when none
    /// answers; this command opens no port and sets no deadline of its own. Stop
    /// the running product before replacing its package
    Setup {
        /// Product plugin document to publish; defaults to .hand/plugin.json in
        /// the working directory
        #[arg(long, value_name = "FILE", default_value = ".hand/plugin.json")]
        from: PathBuf,
        /// Board hardware ID: exactly 16 uppercase hex digits
        #[arg(long, value_name = "HW_ID", value_parser = hardware_id_arg)]
        device: String,
        /// Print exactly one JSON object
        #[arg(long)]
        json: bool,
    },
    /// Read the package one board publishes and write it out as two files
    ///
    /// Reads /product/plugin.pkg through the daemon's control session for that
    /// board, starting a daemon when none answers, and writes the manifest's bytes
    /// to `<DIR>/plugin.json` and the script's bytes to `<DIR>/<script>` without
    /// re-rendering either. Every rule is decided in memory before anything is
    /// written: the package's format, the document's rules, the script as UTF-8
    /// text and the declared `script` as a path inside `<DIR>`. Existing files are
    /// replaced only with `--force`, the script is written first and `plugin.json`
    /// last, and this command opens no port and sets no deadline of its own
    Dump {
        /// Directory to write plugin.json and the script into; created when absent.
        /// Must be non-empty: an empty `--to` would mean the working directory
        #[arg(long, value_name = "DIR", value_parser = directory_arg)]
        to: PathBuf,
        /// Configured alias or 16-digit hw_id; omit it to use the bench's only board
        #[arg(long, value_name = "DEVICE", value_parser = board_selector_arg)]
        device: Option<String>,
        /// Replace files that already exist
        #[arg(long)]
        force: bool,
        /// Print exactly one JSON object
        #[arg(long)]
        json: bool,
    },
    /// Read each online board's live state through the daemon
    ///
    /// Reads every board through the daemon's control session for it, starting a
    /// daemon when none answers, and performs one exchange per board
    Status {
        /// Board hw_id; omit it to read every enumerated board
        #[arg(long, value_name = "DEVICE", value_parser = board_selector_arg)]
        device: Option<String>,
        /// Print exactly one JSON object
        #[arg(long)]
        json: bool,
    },
}

fn hardware_id_arg(value: &str) -> Result<String, String> {
    if is_hw_id(value) {
        Ok(value.to_owned())
    } else {
        Err("a hardware ID is exactly 16 uppercase hexadecimal digits".to_owned())
    }
}

fn board_selector_arg(value: &str) -> Result<String, String> {
    if value.is_empty() {
        Err("a board selector is a 16-digit hw_id".to_owned())
    } else {
        Ok(value.to_owned())
    }
}

fn image_arg(value: &str) -> Result<String, String> {
    if value.is_empty()
        || value
            .chars()
            .all(|character| character.is_ascii_whitespace())
    {
        Err("an image is a file path, so it cannot be empty or blank".to_owned())
    } else {
        Ok(value.to_owned())
    }
}

fn target_arg(value: &str) -> Result<String, String> {
    if value.is_empty() {
        Err("a target is a non-empty name".to_owned())
    } else {
        Ok(value.to_owned())
    }
}

fn directory_arg(value: &str) -> Result<PathBuf, String> {
    if value.is_empty()
        || value
            .chars()
            .all(|character| character.is_ascii_whitespace())
    {
        Err("a dump directory is a path, so it cannot be empty or blank".to_owned())
    } else {
        Ok(PathBuf::from(value))
    }
}

fn function_arg(value: &str) -> Result<String, String> {
    let mut bytes = value.bytes();
    let valid = matches!(bytes.next(), Some(b'A'..=b'Z' | b'a'..=b'z' | b'_'))
        && bytes.all(|byte| matches!(byte, b'A'..=b'Z' | b'a'..=b'z' | b'0'..=b'9' | b'_'));
    if valid {
        Ok(value.to_owned())
    } else {
        Err("a function is a Python identifier: [A-Za-z_][A-Za-z0-9_]*".to_owned())
    }
}

fn call_arg(value: &str) -> Result<CallArg, String> {
    match value {
        "true" | "True" => return Ok(CallArg::Bool(true)),
        "false" | "False" => return Ok(CallArg::Bool(false)),
        "null" | "None" => return Ok(CallArg::Null),
        _ => {}
    }
    if value.starts_with('"') {
        return serde_json::from_str::<String>(value)
            .map(CallArg::Str)
            .map_err(|error| {
                format!("a leading quote starts one JSON string argument, and {error}")
            });
    }
    if let Some(hex) = value.strip_prefix("0x") {
        let fits_i64 = (1..=16).contains(&hex.len())
            && hex.bytes().all(|byte| byte.is_ascii_hexdigit())
            && u64::from_str_radix(hex, 16)
                .map(|parsed| parsed <= i64::MAX as u64)
                .unwrap_or(false);
        if fits_i64 {
            return Ok(CallArg::Int(
                u64::from_str_radix(hex, 16).unwrap_or(0) as i64
            ));
        }
    }
    if is_json_integer(value) {
        if let Ok(parsed) = value.parse::<i64>() {
            return Ok(CallArg::Int(parsed));
        }
    }
    if is_json_float(value) {
        if let Ok(parsed) = serde_json::from_str::<f64>(value) {
            if parsed.is_finite() {
                return Ok(CallArg::Float(parsed));
            }
        }
    }
    Ok(CallArg::Str(value.to_owned()))
}

fn is_json_integer(value: &str) -> bool {
    let unsigned = value.strip_prefix('-').unwrap_or(value);
    let mut digits = unsigned.chars();
    match digits.next() {
        Some('0') => digits.next().is_none(),
        Some(first) if first.is_ascii_digit() => digits.all(|digit| digit.is_ascii_digit()),
        _ => false,
    }
}

fn is_json_float(value: &str) -> bool {
    let unsigned = value.strip_prefix('-').unwrap_or(value);
    let (mantissa, exponent) = match unsigned.split_once(['e', 'E']) {
        Some((mantissa, exponent)) => (mantissa, Some(exponent)),
        None => (unsigned, None),
    };
    let whole = match mantissa.split_once('.') {
        Some((whole, fraction)) => {
            if fraction.is_empty() || !fraction.bytes().all(|byte| byte.is_ascii_digit()) {
                return false;
            }
            whole
        }
        None => mantissa,
    };
    if !is_json_integer(whole) {
        return false;
    }
    let has_fraction = mantissa.contains('.');
    let has_exponent = match exponent {
        Some(exponent) => {
            let digits = exponent
                .strip_prefix('+')
                .or_else(|| exponent.strip_prefix('-'))
                .unwrap_or(exponent);
            !digits.is_empty() && digits.bytes().all(|byte| byte.is_ascii_digit())
        }
        None => false,
    };
    has_fraction || has_exponent
}

fn tail_arg(value: &str) -> Result<String, String> {
    ChannelTail::parse(value)
        .map(|_| value.to_owned())
        .map_err(|error| error.to_string())
}

fn hex_arg(value: &str) -> Result<HexBytes, String> {
    if !value.len().is_multiple_of(2) {
        return Err("hex bytes must have an even number of digits".to_owned());
    }
    let mut bytes = Vec::with_capacity(value.len() / 2);
    for pair in value.as_bytes().chunks(2) {
        let high = (pair[0] as char)
            .to_digit(16)
            .ok_or_else(|| "hex bytes must contain only 0-9, a-f and A-F".to_owned())?;
        let low = (pair[1] as char)
            .to_digit(16)
            .ok_or_else(|| "hex bytes must contain only 0-9, a-f and A-F".to_owned())?;
        bytes.push((high * 16 + low) as u8);
    }
    Ok(HexBytes(bytes))
}

#[derive(Debug, Clone)]
struct HexBytes(Vec<u8>);

impl HexBytes {
    fn into_bytes(self) -> Vec<u8> {
        self.0
    }
}

#[derive(Debug, Clone)]
pub(crate) enum SendPayload {
    Text(String),
    Raw(Vec<u8>),
}

impl SendPayload {
    pub(crate) fn into_wire(self) -> (Vec<u8>, bool) {
        match self {
            Self::Text(text) => (text.into_bytes(), true),
            Self::Raw(bytes) => (bytes, false),
        }
    }
}

#[derive(Debug, Args)]
#[group(required = true, multiple = false)]
struct SendPayloadArgs {
    /// UTF-8 text to write; the configured line ending is appended
    #[arg(value_name = "TEXT")]
    text: Option<String>,
    /// Hexadecimal bytes to write without a line ending
    #[arg(long, value_name = "HEX", value_parser = hex_arg)]
    raw: Option<HexBytes>,
}

impl TryFrom<SendPayloadArgs> for SendPayload {
    type Error = clap::Error;

    fn try_from(args: SendPayloadArgs) -> Result<Self, Self::Error> {
        match (args.text, args.raw) {
            (Some(text), None) => Ok(Self::Text(text)),
            (None, Some(raw)) => Ok(Self::Raw(raw.into_bytes())),
            _ => Err(clap::Error::raw(
                ClapErrorKind::MissingRequiredArgument,
                "channel send requires exactly one of TEXT and --raw",
            )),
        }
    }
}

#[derive(Debug, Subcommand)]
enum ChannelCommand {
    /// List the bound channels in locator order
    Ls {
        /// Board hw_id; omit it for the bench's only board
        #[arg(long, value_name = "DEVICE", value_parser = board_selector_arg)]
        device: Option<String>,
        /// Print exactly one JSON object
        #[arg(long)]
        json: bool,
    },
    /// Read retained bytes without consuming them
    ///
    /// The daemon's capture is best-effort: its retained history is bounded and
    /// data may be lost, so a read says what was retained, never that every byte
    /// was observed
    Read {
        /// Canonical channel name or configured alias
        channel: String,
        /// Board hw_id; omit it for the bench's only board
        #[arg(long, value_name = "DEVICE", value_parser = board_selector_arg)]
        device: Option<String>,
        /// Retained tail to read: all, bytes, or a k/M count; history is bounded
        /// and data may be lost
        #[arg(long, value_name = "TAIL", default_value = "4k", value_parser = tail_arg)]
        tail: String,
        /// Print exactly one JSON object
        #[arg(long)]
        json: bool,
    },
    #[cfg_attr(
        unix,
        doc = "Stream a channel to stdout and stdin to the channel",
        doc = "",
        doc = "A terminal is held raw; `Ctrl-A Ctrl-C` exits and `Ctrl-A Ctrl-A` sends one 0x01",
        doc = "",
        doc = "Capture is best-effort and data may be lost, so the stream is not a complete record of the channel"
    )]
    #[cfg_attr(
        windows,
        doc = "Stream a channel to stdout and stdin to the channel",
        doc = "",
        doc = "A terminal stdin is held raw; `Ctrl-A Ctrl-C` exits, `Ctrl-A Ctrl-A` sends one \
               0x01, control bytes are data, and end of input ends the attachment",
        doc = "",
        doc = "Capture is best-effort and data may be lost, so the stream is not a \
               complete record of the channel"
    )]
    Attach {
        /// Canonical channel name or configured alias
        channel: String,
        /// Board hw_id; omit it for the bench's only board
        #[arg(long, value_name = "DEVICE", value_parser = board_selector_arg)]
        device: Option<String>,
        /// Retained tail to replay before live bytes; history is bounded and data may
        /// be lost
        #[arg(long, value_name = "TAIL", default_value = "0", value_parser = tail_arg)]
        tail: String,
        /// Also record received bytes in this file; capture is best-effort, data may
        /// be lost, and a successful recording does not imply complete data
        #[arg(long, value_name = "FILE")]
        record: Option<PathBuf>,
        /// Frame received bytes as JSONL
        #[arg(long)]
        json: bool,
    },
    /// Write UTF-8 text or raw hexadecimal bytes
    Send {
        /// Canonical channel name or configured alias
        channel: String,
        #[command(flatten)]
        payload: SendPayloadArgs,
        /// Board hw_id; omit it for the bench's only board
        #[arg(long, value_name = "DEVICE", value_parser = board_selector_arg)]
        device: Option<String>,
        /// Print exactly one JSON object
        #[arg(long)]
        json: bool,
    },
}

#[derive(Debug, Subcommand)]
enum PluginCommand {
    /// Validate one plugin document and report the package it would build
    ///
    /// Works offline: it needs neither a board nor a daemon and writes no file
    Check {
        /// Product plugin document to check
        document: PathBuf,
        /// Print exactly one JSON object
        #[arg(long)]
        json: bool,
    },
    /// Read the package one board publishes and report its layout
    ///
    /// Reads /product/plugin.pkg through the daemon's control session for that
    /// board, starting a daemon when none answers. The bytes are validated
    /// structurally on the host: the script is never executed and no document is
    /// derived from the manifest
    Info {
        /// Board hardware ID: exactly 16 uppercase hex digits
        #[arg(long, value_name = "HW_ID", value_parser = hardware_id_arg)]
        device: String,
        /// Print exactly one JSON object
        #[arg(long)]
        json: bool,
    },
}

#[derive(Debug, Subcommand)]
enum DaemonCommand {
    /// Ensure a daemon is running and report its state
    Start {
        /// Run the daemon in this process instead of detaching it
        #[arg(long, conflicts_with = "json")]
        foreground: bool,
        /// Print exactly one JSON object
        #[arg(long)]
        json: bool,
    },
    /// Report whether a daemon is running, without starting one
    Status {
        /// Print exactly one JSON object
        #[arg(long)]
        json: bool,
    },
    /// Stop the running daemon
    Stop {
        /// Print exactly one JSON object
        #[arg(long)]
        json: bool,
    },
}

/// Parse the arguments and run the command; returns the process exit status.
pub fn run() -> i32 {
    let cli = Cli::parse();
    match dispatch(cli) {
        Ok(code) => code,
        Err(error) => {
            error.emit();
            error.exit_code()
        }
    }
}

fn dispatch(cli: Cli) -> Result<i32, CliError> {
    let Cli { skill, command } = cli;
    if skill {
        return print_skill();
    }
    let Some(command) = command else {
        let mut root = Cli::command();
        let mut stderr = std::io::stderr().lock();
        let _ = root.write_help(&mut stderr);
        return Ok(2);
    };
    match command {
        Command::Daemon { command } => match command {
            DaemonCommand::Start { foreground, json } => {
                if foreground {
                    crate::daemon::start_foreground()?;
                } else {
                    crate::daemon::start_detached(json)?;
                }
                Ok(0)
            }
            DaemonCommand::Status { json } => crate::daemon::status(json).map(|()| 0),
            DaemonCommand::Stop { json } => crate::daemon::stop(json).map(|()| 0),
        },
        Command::Device { command } => match command {
            DeviceCommand::List { json } => crate::device_list::run(json).map(|()| 0),
            DeviceCommand::Setup { from, device, json } => {
                crate::setup::run(&from, &device, json).map(|()| 0)
            }
            DeviceCommand::Dump {
                to,
                device,
                force,
                json,
            } => crate::dump::run(&to, device.as_deref(), force, json).map(|()| 0),
            DeviceCommand::Status { device, json } => crate::status::run(device.as_deref(), json),
        },
        Command::Channel { command } => match command {
            ChannelCommand::Ls { device, json } => crate::channel::ls(device, json).map(|()| 0),
            ChannelCommand::Read {
                channel,
                device,
                tail,
                json,
            } => crate::channel::read(device, channel, tail, json).map(|()| 0),
            ChannelCommand::Attach {
                channel,
                device,
                tail,
                record,
                json,
            } => crate::channel::attach(device, channel, tail, record, json).map(|()| 0),
            ChannelCommand::Send {
                channel,
                payload,
                device,
                json,
            } => {
                let payload = SendPayload::try_from(payload).unwrap_or_else(|error| error.exit());
                crate::channel::send(device, channel, payload, json).map(|()| 0)
            }
        },
        Command::Call {
            function,
            args,
            device,
            json,
        } => crate::call::run(&function, &args, device.as_deref(), json).map(|()| 0),
        Command::Download {
            image,
            device,
            target,
            json,
        } => crate::download::run(image.as_deref(), device.as_deref(), target.as_deref(), json)
            .map(|()| 0),
        Command::Plugin { command } => match command {
            PluginCommand::Check { document, json } => {
                crate::plugin_check::run(&document, json).map(|()| 0)
            }
            PluginCommand::Info { device, json } => {
                crate::plugin_info::run(&device, json).map(|()| 0)
            }
        },
    }
}

fn print_skill() -> Result<i32, CliError> {
    let mut stdout = std::io::stdout().lock();
    crate::output::write_stdout_bytes(
        &mut stdout,
        SKILL_MANUAL.as_bytes(),
        "cannot write the manual to stdout",
        crate::output::BrokenPipePolicy::Ignore,
    )?;
    Ok(0)
}

#[cfg(test)]
mod tests {
    use hand_contracts::CallArg;

    use super::{call_arg, format_version};

    /// The scalar ladder is frozen: booleans and null take both spellings, ints
    /// need the JSON grammar or unsigned `0x` hex fitting `i64`, floats need a
    /// fraction or an exponent and must stay finite, a leading quote forces one
    /// JSON string literal (malformed there is an argument error), and every
    /// other token is a string verbatim.
    #[test]
    fn the_call_scalar_ladder_is_frozen() {
        let parses = |value: &str| call_arg(value).expect("a valid argument");
        assert_eq!(parses("true"), CallArg::Bool(true));
        assert_eq!(parses("True"), CallArg::Bool(true));
        assert_eq!(parses("false"), CallArg::Bool(false));
        assert_eq!(parses("False"), CallArg::Bool(false));
        assert_eq!(parses("null"), CallArg::Null);
        assert_eq!(parses("None"), CallArg::Null);
        for string in [
            "TRUE",
            "yes",
            "dfu",
            "mode=dfu",
            "007",
            "05B8FFD649769855",
            "+5",
            "1_000",
            "0X10",
            "0b10",
            "9223372036854775808",
            ".5",
            "1.",
            "1e400",
            "nan",
            "inf",
            "-inf",
            "",
            "0x",
            "0xg",
            "0x8000000000000000",
            "--device",
        ] {
            assert_eq!(
                parses(string),
                CallArg::Str(string.to_owned()),
                "{string:?} stays a string"
            );
        }
        assert_eq!(parses("0"), CallArg::Int(0));
        assert_eq!(parses("-0"), CallArg::Int(0));
        assert_eq!(parses("42"), CallArg::Int(42));
        assert_eq!(parses("-5"), CallArg::Int(-5));
        assert_eq!(
            parses("0x10"),
            CallArg::Int(16),
            "unsigned hex is an integer"
        );
        assert_eq!(
            parses("0x7fffffffffffffff"),
            CallArg::Int(i64::MAX),
            "hex up to i64::MAX is an integer"
        );
        assert_eq!(
            parses("9223372036854775807"),
            CallArg::Int(i64::MAX),
            "the largest JSON integer is an integer"
        );
        assert_eq!(parses("3.3"), CallArg::Float(3.3));
        assert_eq!(parses("-0.25"), CallArg::Float(-0.25));
        assert_eq!(parses("1e3"), CallArg::Float(1000.0));
        assert_eq!(parses("-1e-3"), CallArg::Float(-0.001));
        assert_eq!(parses("1.5E2"), CallArg::Float(150.0));
        assert_eq!(
            parses(r#""100""#),
            CallArg::Str("100".to_owned()),
            "a quoted number is a string"
        );
        assert_eq!(parses(r#""true""#), CallArg::Str("true".to_owned()));
        assert_eq!(parses(r#""007""#), CallArg::Str("007".to_owned()));
        assert_eq!(
            parses(r#""a\tb\"c\\d""#),
            CallArg::Str("a\tb\"c\\d".to_owned()),
            "JSON escapes decode into the string value"
        );
        for malformed in [r#""unterminated"#, r#""bad\escape""#, r#""a"b"#] {
            assert!(
                call_arg(malformed).is_err(),
                "a malformed leading quote is an argument error: {malformed}"
            );
        }
    }

    /// A build with a commit names it in parentheses; a build without one carries
    /// the version alone, with no placeholder that would claim a commit exists.
    #[test]
    fn the_version_line_names_the_commit_only_when_the_build_had_one() {
        assert_eq!(format_version("0.1.0", Some("caf30a5")), "0.1.0 (caf30a5)");
        assert_eq!(format_version("0.1.0", None), "0.1.0");
    }
}
