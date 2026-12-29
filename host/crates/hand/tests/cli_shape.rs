//! The command tree: the subcommands a reader can find, and the version.

// Its sandbox is the endpoint stand-in from tests/common.

mod common;

use common::Sandbox;

/// One row of a case table: the case label and the case body.
///
/// Each body builds its own sandbox and performs its own checked cleanup, so no
/// fixture is shared between cases.
type Check = (&'static str, fn(&str));

/// The subcommand names clap prints under `Commands:` - the section a reader
/// uses. Assertions on the `about` prose are worthless: the prose names the
/// commands itself, so it survives deleting one of them.
fn listed_commands(help: &str) -> Vec<String> {
    let mut names = Vec::new();
    let mut in_commands = false;
    for line in help.lines() {
        if line.trim() == "Commands:" {
            in_commands = true;
            continue;
        }
        if in_commands {
            if line.trim().is_empty() {
                break;
            }
            if let Some(name) = line.split_whitespace().next() {
                names.push(name.to_owned());
            }
        }
    }
    names
}

/// One invocation the parser must refuse, as the argv a reader would type.
type Rejection = &'static [&'static str];

/// Assert that every row is refused as an argument error, in a sandbox of its own
/// so the "creates no endpoint" assertion is about these invocations only.
fn assert_refused(case: &str, rows: &[Rejection]) {
    let sandbox = Sandbox::new("parser-rejections");
    for args in rows {
        let output = sandbox.run(args);
        assert_eq!(
            output.status.code(),
            Some(2),
            "{case}: hand {args:?} must be rejected as an argument error: {}",
            String::from_utf8_lossy(&output.stderr)
        );
        assert!(
            output.stdout.is_empty(),
            "{case}: a parser rejection prints no stdout: {args:?}"
        );
    }
    sandbox.shutdown().expect("checked test cleanup");
}

fn help_states(help: &str, phrase: &str) -> bool {
    let collapse = |text: &str| text.split_whitespace().collect::<Vec<_>>().join(" ");
    collapse(help).contains(&collapse(phrase))
}

/// The `daemon` tree: every subcommand a reader can find, and the flags each one
/// documents.
fn the_daemon_tree(case: &str) {
    let sandbox = Sandbox::new("help-daemon");
    let output = sandbox.run(&["--help"]);
    assert!(output.status.success(), "{case}: hand --help failed");
    let help = String::from_utf8_lossy(&output.stdout);
    let top = listed_commands(&help);
    assert!(
        top.iter().any(|name| name == "daemon"),
        "{case}: hand --help must list the daemon command under Commands: {top:?}"
    );

    let daemon_help = sandbox.run(&["daemon", "--help"]);
    assert!(
        daemon_help.status.success(),
        "{case}: hand daemon --help failed"
    );
    let daemon_help = String::from_utf8_lossy(&daemon_help.stdout);
    let listed = listed_commands(&daemon_help);
    for name in ["start", "status", "stop"] {
        assert!(
            listed.iter().any(|listed| listed == name),
            "{case}: hand daemon --help must list {name} under Commands:, listed {listed:?}: \
             {daemon_help}"
        );
    }

    // Every listed command must also resolve, and `status` must offer `--json`:
    // a name in the table is only real if the command it names exists.
    for name in ["start", "status", "stop"] {
        let sub = sandbox.run(&["daemon", name, "--help"]);
        assert!(
            sub.status.success(),
            "{case}: hand daemon {name} --help must succeed: {}",
            String::from_utf8_lossy(&sub.stderr)
        );
        let sub = String::from_utf8_lossy(&sub.stdout);
        assert!(
            sub.contains("--json"),
            "{case}: hand daemon {name} --help must document --json: {sub}"
        );
    }
    sandbox.shutdown().expect("checked test cleanup");
}

/// The `device` tree: exactly the four surviving subcommands and the flags each
/// one documents - and does not document.
fn the_device_tree(case: &str) {
    let sandbox = Sandbox::new("help-device");
    let help = sandbox.run(&["--help"]);
    assert!(help.status.success(), "{case}: hand --help failed");
    let help = String::from_utf8_lossy(&help.stdout);
    assert!(
        listed_commands(&help).iter().any(|name| name == "device"),
        "{case}: hand --help must list the device command: {help}"
    );

    // `device` offers exactly `list`, `setup`, `dump` and `status`: `list`
    // discovers, `setup` installs a binding and publishes its package, `dump`
    // writes a board's published package back out as its two files, and `status`
    // reads one board's control link directly.
    let device = sandbox.run(&["device", "--help"]);
    assert!(device.status.success(), "{case}: hand device --help failed");
    let device = String::from_utf8_lossy(&device.stdout);
    let listed: Vec<String> = listed_commands(&device)
        .into_iter()
        .filter(|name| name != "help")
        .collect();
    assert_eq!(
        listed,
        ["list", "setup", "dump", "status"],
        "{case}: device must offer exactly the four surviving subcommands: {device}"
    );

    let list = sandbox.run(&["device", "list", "--help"]);
    assert!(
        list.status.success(),
        "{case}: hand device list --help failed"
    );
    let list = String::from_utf8_lossy(&list.stdout);
    assert!(
        list.contains("--json"),
        "{case}: device list must document --json: {list}"
    );
    for flag in ["--dut", "--target", "--config"] {
        assert!(
            !list.contains(flag),
            "{case}: device list must not offer {flag}: {list}"
        );
    }

    // `setup` takes the product plugin document, the hardware ID and the output
    // mode, nothing else: no alias exists to name, and the document defaults to
    // `.hand/plugin.json` in the working directory.
    let setup = sandbox.run(&["device", "setup", "--help"]);
    assert!(
        setup.status.success(),
        "{case}: hand device setup --help failed"
    );
    let setup = String::from_utf8_lossy(&setup.stdout);
    for flag in ["--from <FILE>", "--device <HW_ID>", "--json"] {
        assert!(
            setup.contains(flag),
            "{case}: device setup must document {flag}: {setup}"
        );
    }
    assert!(
        setup.contains("[default: .hand/plugin.json]"),
        "{case}: device setup defaults --from to .hand/plugin.json: {setup}"
    );
    for flag in ["--dut", "--target", "--config", "--push", "--alias <ALIAS>"] {
        assert!(
            !setup.contains(flag),
            "{case}: device setup must not offer {flag}: {setup}"
        );
    }
    // The removed surface stays removed: `device setup` claims neither an offline
    // mode nor a second command to run beside it, and it describes what it does.
    for absent in ["--offline", "provision"] {
        assert!(
            !setup.contains(absent),
            "{case}: device setup must offer no {absent}: {setup}"
        );
    }
    assert!(
        setup.contains("publish"),
        "{case}: device setup describes installing and publishing: {setup}"
    );
    for phrase in [
        "package was written and verified, not that new channels are usable",
        "adding or changing a board carrier takes effect only after the board restarts",
        "naming the channel and the board's reason",
        "correct the carrier or resource conflict, publish the corrected package again and restart the board",
    ] {
        assert!(
            help_states(&setup, phrase),
            "{case}: device setup help must state {phrase:?}: {setup}"
        );
    }

    // `status` reads the control link directly: it selects one board by hw_id
    // with `--device` and prints JSON with `--json`, and takes no document,
    // alias or target flag.
    let status = sandbox.run(&["device", "status", "--help"]);
    assert!(
        status.status.success(),
        "{case}: hand device status --help failed"
    );
    let status = String::from_utf8_lossy(&status.stdout);
    for flag in ["--device <DEVICE>", "--json"] {
        assert!(
            status.contains(flag),
            "{case}: device status must document {flag}: {status}"
        );
    }
    for flag in ["--dut", "--from", "--alias", "--target", "--config"] {
        assert!(
            !status.contains(flag),
            "{case}: device status must not offer {flag}: {status}"
        );
    }
    sandbox.shutdown().expect("checked test cleanup");
}

/// The `channel` tree's four subcommands and their flags: `set` is gone, and
/// every selector is spelled `--device`.
fn the_channel_tree(case: &str) {
    let sandbox = Sandbox::new("help-channel");
    let top = sandbox.run(&["--help"]);
    assert!(top.status.success(), "{case}: hand --help failed");
    let top = String::from_utf8_lossy(&top.stdout);
    assert!(
        listed_commands(&top).iter().any(|name| name == "channel"),
        "{case}: hand --help must list the channel command: {top}"
    );

    let channel = sandbox.run(&["channel", "--help"]);
    assert!(
        channel.status.success(),
        "{case}: hand channel --help failed"
    );
    let channel = String::from_utf8_lossy(&channel.stdout);
    let listed: Vec<String> = listed_commands(&channel)
        .into_iter()
        .filter(|name| name != "help")
        .collect();
    assert_eq!(
        listed,
        ["ls", "read", "attach", "send"],
        "{case}: channel must offer exactly the four specified subcommands: {channel}"
    );

    let help = |name: &str| {
        let output = sandbox.run(&["channel", name, "--help"]);
        assert!(
            output.status.success(),
            "{case}: hand channel {name} --help failed: {}",
            String::from_utf8_lossy(&output.stderr)
        );
        String::from_utf8_lossy(&output.stdout).into_owned()
    };

    let ls = help("ls");
    for flag in ["--device", "--json"] {
        assert!(
            ls.contains(flag),
            "{case}: channel ls must document {flag}: {ls}"
        );
    }
    for flag in ["--dut", "--tail", "--record", "--raw"] {
        assert!(
            !ls.contains(flag),
            "{case}: channel ls must not document {flag}: {ls}"
        );
    }

    let read = help("read");
    for flag in ["--device", "--tail", "--json"] {
        assert!(
            read.contains(flag),
            "{case}: channel read must document {flag}: {read}"
        );
    }
    for flag in ["--dut", "--record", "--raw"] {
        assert!(
            !read.contains(flag),
            "{case}: channel read must not document {flag}: {read}"
        );
    }
    assert!(
        read.contains("[default: 4k]"),
        "{case}: channel read defaults to the last 4 KiB: {read}"
    );
    for phrase in ["best-effort", "data may be lost", "history is bounded"] {
        assert!(
            help_states(&read, phrase),
            "{case}: channel read help must state {phrase:?}: {read}"
        );
    }

    let attach = help("attach");
    for flag in ["--device", "--tail", "--record", "--json"] {
        assert!(
            attach.contains(flag),
            "{case}: channel attach must document {flag}: {attach}"
        );
    }
    for flag in ["--dut", "--raw"] {
        assert!(
            !attach.contains(flag),
            "{case}: channel attach must not document {flag}: {attach}"
        );
    }
    assert!(
        attach.contains("[default: 0]"),
        "{case}: channel attach defaults to replaying no tail: {attach}"
    );
    assert!(
        !attach.contains("--record <FILE> <CHANNEL>"),
        "{case}: --record must be optional: {attach}"
    );
    for phrase in [
        "best-effort",
        "data may be lost",
        "a successful recording does not imply complete data",
    ] {
        assert!(
            help_states(&attach, phrase),
            "{case}: channel attach help must state {phrase:?}: {attach}"
        );
    }

    let send = help("send");
    for flag in ["--device", "--raw", "--json"] {
        assert!(
            send.contains(flag),
            "{case}: channel send must document {flag}: {send}"
        );
    }
    for flag in ["--dut", "--tail", "--record"] {
        assert!(
            !send.contains(flag),
            "{case}: channel send must not document {flag}: {send}"
        );
    }
    assert!(
        send.contains("[TEXT]"),
        "{case}: channel send takes optional text beside --raw: {send}"
    );

    sandbox.shutdown().expect("checked test cleanup");
}

/// `call` replacing the removed `plugin run`: a top-level command whose help
/// describes its own flags, and a `plugin` command with exactly check and info.
fn the_call_and_plugin_surfaces(case: &str) {
    // Spelled in pieces so this file holds no live occurrence of the removed
    // command name, which the language check greps for.
    const REMOVED: &str = concat!("plugin", " run");
    let sandbox = Sandbox::new("help-call-plugin");

    let top = sandbox.run(&["--help"]);
    assert!(top.status.success(), "{case}: hand --help failed");
    let top = String::from_utf8_lossy(&top.stdout);
    assert!(
        listed_commands(&top).iter().any(|name| name == "call"),
        "{case}: hand --help must list the call command: {top}"
    );
    assert!(
        !top.contains(REMOVED),
        "{case}: no help text says the removed command: {top}"
    );

    // `call` is a top-level command and `plugin` no longer has `run`: no help text
    // keeps the removed spelling alive.
    let call = sandbox.run(&["call", "--help"]);
    assert!(call.status.success(), "{case}: hand call --help failed");
    let call = String::from_utf8_lossy(&call.stdout);
    for expected in [
        "--device <DEVICE>",
        "--json",
        "already delivered",
        "[ARGS]...",
    ] {
        assert!(
            call.contains(expected),
            "{case}: hand call --help must describe {expected}: {call}"
        );
    }
    assert!(!call.contains(REMOVED), "{case}: {call}");

    let plugin = sandbox.run(&["plugin", "--help"]);
    assert!(plugin.status.success(), "{case}: hand plugin --help failed");
    let plugin = String::from_utf8_lossy(&plugin.stdout);
    let listed: Vec<String> = listed_commands(&plugin)
        .into_iter()
        .filter(|name| name != "help")
        .collect();
    assert_eq!(
        listed,
        ["check", "info"],
        "{case}: plugin must offer exactly check and info: {plugin}"
    );
    assert!(!plugin.contains(REMOVED), "{case}: {plugin}");
    sandbox.shutdown().expect("checked test cleanup");
}

/// `--skill` prints the manual and stands alone: beside a subcommand it is an
/// argument error, bare `hand` keeps the parser's rejection, and the help points an
/// agent at the manual.
fn the_manual_and_the_bare_invocation(case: &str) {
    let sandbox = Sandbox::new("help-skill");

    // `--skill` prints the manual and stands alone: beside a subcommand it is an
    // argument error, and bare `hand` keeps the parser's rejection.
    let skill = sandbox.run(&["--skill"]);
    assert_eq!(
        skill.status.code(),
        Some(0),
        "{case}: hand --skill must succeed: {}",
        String::from_utf8_lossy(&skill.stderr)
    );
    assert!(
        !skill.stdout.is_empty(),
        "{case}: hand --skill prints one document on stdout"
    );
    assert!(
        skill.stderr.is_empty(),
        "{case}: the manual is stdout-only: {}",
        String::from_utf8_lossy(&skill.stderr)
    );

    let conflict = sandbox.run(&["--skill", "daemon", "status"]);
    assert_eq!(
        conflict.status.code(),
        Some(2),
        "{case}: a subcommand beside --skill is an argument error: {}",
        String::from_utf8_lossy(&conflict.stderr)
    );
    assert!(
        conflict.stdout.is_empty(),
        "{case}: a parser rejection prints no manual"
    );

    // An agent that starts at the help finds the manual's entry point. Windows
    // names the binary `hand.exe`, so clap renders that file name in `--help`
    // while the bare-invocation rejection prints the parser's `hand` name. The
    // comparison below normalizes the host's real executable name to the
    // command name and checks the complete command, never a bare `--skill`.
    let exe_name = std::path::Path::new(env!("CARGO_BIN_EXE_hand"))
        .file_name()
        .expect("the built binary has a file name")
        .to_string_lossy()
        .into_owned();
    let normalize = |text: &str| text.replace(&exe_name, "hand");
    let help_output = sandbox.run(&["--help"]);
    assert!(help_output.status.success(), "{case}: hand --help failed");
    let raw_help = String::from_utf8_lossy(&help_output.stdout).into_owned();
    assert!(
        raw_help.contains(&format!("Usage: {exe_name}")),
        "{case}: the help usage line names this host's real executable {exe_name}: {raw_help}"
    );
    let help = normalize(&raw_help);
    assert!(
        help.contains("hand --skill"),
        "{case}: hand --help must point an agent at the complete hand --skill command: {help}"
    );
    const AGENT_BLOCK: &str = r#"AI agents: Run `hand --skill` once before other `hand` commands.
It is offline and side-effect-free. One read gives this build's full manual
(workflows, `--json`/error contracts, platform rules) instead of `--help` exploration."#;
    let short_help_output = sandbox.run(&["-h"]);
    assert!(short_help_output.status.success(), "{case}: hand -h failed");
    let short_help = normalize(&String::from_utf8_lossy(&short_help_output.stdout));
    for normalized in [&help, &short_help] {
        assert!(
            normalized.contains(&format!(
                "Hardware Automation aNd Debugger\n\n{AGENT_BLOCK}\n\nUsage:"
            )),
            "{case}: hand help must place the agent block under the tagline and above Usage: {normalized}"
        );
        assert!(
            normalized.contains("Print the complete offline agent manual (agents: run this first)"),
            "{case}: hand help must describe --skill as the manual to run first: {normalized}"
        );
        for absent in ["Agent? Run: hand --skill", "HAND PC SDK command line"] {
            assert!(
                !normalized.contains(absent),
                "{case}: hand help must not contain {absent}: {normalized}"
            );
        }
    }

    // Bare `hand` keeps today's rejection: the help text itself goes to stderr
    // with exit `2`, stdout stays empty, and there is no `error:` line.
    let bare = sandbox.run(&[]);
    assert_eq!(
        bare.status.code(),
        Some(2),
        "{case}: bare hand is rejected as it is today: {}",
        String::from_utf8_lossy(&bare.stderr)
    );
    assert!(
        bare.stdout.is_empty(),
        "{case}: a parser rejection prints no stdout"
    );
    let stderr = normalize(&String::from_utf8_lossy(&bare.stderr));
    assert_eq!(
        stderr, help,
        "{case}: bare hand prints this build's help on stderr"
    );
    assert!(
        stderr.contains("Usage: hand"),
        "{case}: the hand usage line: {stderr}"
    );
    assert!(
        stderr.contains("Commands:"),
        "{case}: the command list: {stderr}"
    );
    assert!(
        !stderr.contains("error:"),
        "{case}: today's rejection has no error: line: {stderr}"
    );
    sandbox.shutdown().expect("checked test cleanup");
}

/// The `daemon` and `device` trees: every subcommand a reader can find, and the
/// flags each one documents - and does not document.
#[test]
fn the_daemon_and_device_trees_and_their_flags_match_the_spec() {
    let cases: [Check; 2] = [
        ("the daemon tree", the_daemon_tree),
        ("the device tree", the_device_tree),
    ];
    for (case, check) in cases {
        check(case);
    }
}

/// The `channel` tree's four subcommands and their flags, `call` replacing the
/// removed `plugin run`, and the manual the parser prints beside them.
#[test]
fn the_channel_call_and_manual_surfaces_match_the_spec() {
    let cases: [Check; 3] = [
        ("the channel tree", the_channel_tree),
        ("the call and plugin surfaces", the_call_and_plugin_surfaces),
        (
            "the manual and the bare invocation",
            the_manual_and_the_bare_invocation,
        ),
    ];
    for (case, check) in cases {
        check(case);
    }
}

/// Every value the `--tail` parser refuses - an empty, negative, fractional,
/// unit-suffixed, overflowed or non-numeric byte count - exits `2` before any
/// endpoint exists.
#[test]
fn channel_value_rejections_exit_two_before_an_endpoint() {
    let rows: [Rejection; 9] = [
        &["channel", "read", "serial:0", "--tail", ""],
        &["channel", "read", "serial:0", "--tail", "-1"],
        &["channel", "read", "serial:0", "--tail", "1.5"],
        &["channel", "read", "serial:0", "--tail", "2G"],
        &["channel", "read", "serial:0", "--tail", "4m"],
        &["channel", "read", "serial:0", "--tail", "all2"],
        &["channel", "read", "serial:0", "--tail", "4096x"],
        &[
            "channel",
            "read",
            "serial:0",
            "--tail",
            "18446744073709551616",
        ],
        &[
            "channel",
            "read",
            "serial:0",
            "--tail",
            "18446744073709551615M",
        ],
    ];
    assert_refused("a refused tail", &rows);
}

/// Every malformed leading quote and every unknown flag on `call` is an
/// argument error with exit `2`, decided before any endpoint exists: the scalar
/// ladder and the parser decide them, never the daemon.
#[test]
fn the_call_argument_rejections_exit_two_before_an_endpoint() {
    let rows: [Rejection; 7] = [
        &["call", "step", "\"unterminated"],
        &["call", "step", "\"a\"b"],
        &["call", "step", "\"bad\\escape\""],
        &["call", "step", "--unknown"],
        &["call", "step", "-x"],
        &["call", "step", "1", "--badflag"],
        &["call", "step", "-1e-3"],
    ];
    assert_refused("the call argument rejections", &rows);
}

/// A hex payload, a channel or device flag, a missing argument and a removed
/// subcommand all exit `2` before any endpoint exists.
fn the_send_surface_refuses_every_bad_payload(case: &str) {
    let rows: [Rejection; 8] = [
        &["channel", "send", "serial:0", "--raw", "abc"],
        &["channel", "send", "serial:0", "--raw", "zz"],
        &["channel", "send", "serial:0", "--raw", "0x01"],
        &["channel", "send", "serial:0", "--raw", "01 02"],
        &["channel", "send", "serial:0", "--raw", "+1"],
        &["channel", "send", "serial:0", "--raw", "01g"],
        &["channel", "send", "serial:0"],
        &["channel", "send", "serial:0", "AT", "--raw", "01"],
    ];
    assert_refused(case, &rows);
}

fn the_attach_surface_refuses_a_missing_channel_or_a_bad_tail(case: &str) {
    let rows: [Rejection; 2] = [
        &["channel", "attach", "serial:0", "--tail", "1.5"],
        &["channel", "attach"],
    ];
    assert_refused(case, &rows);
}

fn the_set_surface_stays_removed(case: &str) {
    // `channel set` wrote settings into a host file; identities are gone, so the
    // whole subcommand is gone, and every spelling of it is an argument error
    // before any endpoint exists.
    let rows: [Rejection; 3] = [
        &["channel", "set"],
        &["channel", "set", "serial:0", "--baud", "0"],
        &["channel", "nope"],
    ];
    assert_refused(case, &rows);
}

fn the_dut_selector_is_removed_everywhere(case: &str) {
    // Every selector is spelled `--device` now: `--dut` is not an alias the
    // parser tolerates, on any subcommand that used to take it.
    let rows: [Rejection; 5] = [
        &["device", "status", "--dut", "front-lock"],
        &["channel", "ls", "--dut", "front-lock"],
        &["channel", "read", "serial:0", "--dut", "front-lock"],
        &["channel", "attach", "serial:0", "--dut", "front-lock"],
        &["channel", "send", "serial:0", "AT", "--dut", "front-lock"],
    ];
    assert_refused(case, &rows);
}

fn the_device_surface_refuses_every_removed_flag(case: &str) {
    let rows: [Rejection; 8] = [
        &["device", "list", "--dut", "front-lock"],
        &["device", "list", "--target", "front"],
        &["device", "list", "--config", "front.json"],
        &["device", "list", "--json", "extra"],
        &["device", "setup", "--alias", "kitchen"],
        &["device", "nope"],
        // `dump` refuses the same way when it has no selector or a blank
        // destination, before it touches a socket or a directory.
        &["device", "dump"],
        &["device", "dump", "--to", ""],
    ];
    assert_refused(case, &rows);
}

/// `hand status` is a later capability; today it is an unknown subcommand, and the
/// removed subcommands stay unknown: each exits `2` without touching the endpoint
/// and prints no stdout.
fn the_removed_surfaces_stay_unknown(case: &str) {
    let sandbox = Sandbox::new("parser-removed");

    let output = sandbox.run(&["status"]);
    assert_eq!(
        output.status.code(),
        Some(2),
        "{case}: hand status must be an argument error until it is implemented: {}",
        String::from_utf8_lossy(&output.stderr)
    );
    assert!(
        !output.stderr.is_empty(),
        "{case}: the parser reports the rejection"
    );
    assert!(
        output.stdout.is_empty(),
        "{case}: a parser rejection prints no stdout"
    );

    // The removed subcommands stay unknown, and print no stdout.
    let removed = sandbox.run(&["plugin", "run", "--device", "05B8FFD649769855"]);
    assert_eq!(
        removed.status.code(),
        Some(2),
        "{case}: the removed plugin subcommand must be unknown: {}",
        String::from_utf8_lossy(&removed.stderr)
    );
    assert!(
        removed.stdout.is_empty(),
        "{case}: an unknown subcommand prints no stdout"
    );

    let provision = sandbox.run(&["device", "provision", "--help"]);
    assert_eq!(
        provision.status.code(),
        Some(2),
        "{case}: hand device provision must be an unknown subcommand: {}",
        String::from_utf8_lossy(&provision.stderr)
    );
    assert!(
        provision.stdout.is_empty(),
        "{case}: an unknown subcommand prints no stdout"
    );
    sandbox.shutdown().expect("checked test cleanup");
}

/// Every value the parser refuses on a subcommand's own flags, and every surface
/// the tree no longer has, exits `2` before any endpoint exists.
#[test]
fn subcommand_and_removed_surface_rejections_exit_two_before_an_endpoint() {
    let cases: [Check; 6] = [
        (
            "the send surface",
            the_send_surface_refuses_every_bad_payload,
        ),
        (
            "the attach surface",
            the_attach_surface_refuses_a_missing_channel_or_a_bad_tail,
        ),
        ("the set surface", the_set_surface_stays_removed),
        ("the dut selector", the_dut_selector_is_removed_everywhere),
        (
            "the device surface",
            the_device_surface_refuses_every_removed_flag,
        ),
        ("the removed surfaces", the_removed_surfaces_stay_unknown),
    ];
    for (case, check) in cases {
        check(case);
    }
}

/// The `--version` line is the package version and the commit this binary was built
/// from, spelled as git abbreviates it - so the line names the build exactly, and
/// two builds of one commit print the same line.
#[test]
fn version_is_reported() {
    let sandbox = Sandbox::new("version");
    let output = sandbox.run(&["--version"]);
    assert!(output.status.success(), "hand --version failed");
    let short = std::process::Command::new("git")
        .args(["rev-parse", "--short", "HEAD"])
        .current_dir(env!("CARGO_MANIFEST_DIR"))
        .output()
        .expect("this suite runs from a git checkout");
    assert!(
        short.status.success(),
        "git rev-parse --short HEAD failed: {}",
        String::from_utf8_lossy(&short.stderr)
    );
    let short = String::from_utf8_lossy(&short.stdout).trim().to_owned();
    let version = String::from_utf8_lossy(&output.stdout);
    assert_eq!(
        version,
        format!("hand {} ({short})\n", env!("CARGO_PKG_VERSION")),
        "the version line names this build"
    );
    sandbox.shutdown().expect("checked test cleanup");
}
