//! The Windows home of the manual's guards (design D4, human ruling 2026-11-20).
//!
//! `cli_shape.rs` and the shared `Sandbox` are Unix-only, and `--skill` touches
//! no endpoint, so this file drives the binary with guarded commands and
//! brings its own scratch directories - no named-pipe harness. It pins the same
//! content and offline contract the Unix suite pins, plus the corrected Windows
//! `channel attach` help text task 1.3 writes.

#![cfg(windows)]

use std::path::PathBuf;

mod common;
use common::skill_contract::{
    binding_guards_resist_decoys, states, states_forbidden, BINDING_ABSENCES, BINDING_PHRASES,
    CALL_ARG_PHRASES,
};
use common::Command;

/// The contract keywords the manual must state, in addition to every command
/// group the top-level help lists.
const CONTRACT_PHRASES: &[&str] = &[
    "--json",
    "kind",
    "`0`",
    "`1`",
    "`2`",
    "128 + signal",
    "console control event",
    "escape prefix",
    "end of input",
];

/// One scratch environment per test: a root this test owns and removes on drop.
struct Scratch {
    root: PathBuf,
    config: PathBuf,
    appdata: PathBuf,
    life: common::lifecycle::Lifecycle,
}

impl Scratch {
    /// A fresh root with fresh, empty directories for the locations a `hand`
    /// command reads: the configuration and the platform's roaming application
    /// data. The daemon's own state is this user's real one, which the manual
    /// never touches.
    fn new(name: &str) -> Self {
        let root = common::scratch_root(&format!("windows-skill-{name}"));
        let scratch = Self {
            config: root.join("config"),
            appdata: root.join("appdata"),
            life: {
                let lock = hand_daemon::lock_path().expect("the daemon lock path");
                common::lifecycle::Lifecycle::new(root.clone(), lock)
            },
            root,
        };
        for dir in [&scratch.config, &scratch.appdata] {
            std::fs::create_dir_all(dir).expect("a scratch directory");
        }
        scratch
    }

    /// The `hand` binary wired to this scratch environment.
    fn command(&self) -> Command {
        let mut command = Command::new(env!("CARGO_BIN_EXE_hand"));
        command
            .owned_by(self.life.owners.clone())
            .env("XDG_CONFIG_HOME", &self.config)
            .env("APPDATA", &self.appdata)
            .current_dir(&self.root);
        command
    }

    /// Run one command and return its captured output.
    fn run(&self, args: &[&str]) -> std::process::Output {
        self.command()
            .args(args)
            .output()
            .unwrap_or_else(|error| panic!("cannot run hand {args:?}: {error}"))
    }

    /// Whether every scratch directory this environment created is still empty.
    fn all_empty(&self) -> bool {
        [&self.config, &self.appdata].iter().all(|dir| {
            std::fs::read_dir(dir)
                .expect("a scratch directory")
                .next()
                .is_none()
        })
    }
}

impl Scratch {
    fn shutdown(&self) -> std::io::Result<()> {
        let mut stop = self.command();
        stop.args(["daemon", "stop", "--json"]);
        let mut status = self.command();
        status.args(["daemon", "status", "--json"]);
        self.life.shutdown(stop, status)
    }
}

/// The subcommand names clap prints under `Commands:` - the section a reader
/// uses. The implicit `help` subcommand is the parser's own and the manual does
/// not name it.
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
    names.into_iter().filter(|name| name != "help").collect()
}

/// One row of a check table: the case label and the case body.
///
/// Each body builds its own scratch environment and performs its own checked
/// cleanup, so no fixture is shared between cases.
type Check = (&'static str, fn(&str));

const AGENT_BLOCK: &str = r#"AI agents: Run `hand --skill` once before other `hand` commands.
It is offline and side-effect-free. One read gives this build's full manual
(workflows, `--json`/error contracts, platform rules) instead of `--help` exploration."#;

fn assert_agent_block_above_usage(case: &str, text: &str) {
    assert!(
        text.contains(&format!(
            "Hardware Automation aNd Debugger\n\n{AGENT_BLOCK}\n\nUsage:"
        )),
        "{case}: hand help must place the agent block under the tagline and above Usage: {text}"
    );
}

/// `--skill` prints one fixed document on stdout and stands alone: with no
/// subcommand, with no state or config location, and without touching either.
fn skill_prints_the_manual_and_stands_alone(case: &str) {
    let scratch = Scratch::new("alone");

    let first = scratch.run(&["--skill"]);
    assert_eq!(
        first.status.code(),
        Some(0),
        "{case}: hand --skill must succeed: {}",
        String::from_utf8_lossy(&first.stderr)
    );
    assert!(
        !first.stdout.is_empty(),
        "{case}: hand --skill prints one document on stdout"
    );
    assert!(
        first.stderr.is_empty(),
        "{case}: the manual is stdout-only: {}",
        String::from_utf8_lossy(&first.stderr)
    );

    let rerun = scratch.run(&["--skill"]);
    assert_eq!(rerun.status.code(), Some(0), "{case}: a rerun");
    assert_eq!(
        first.stdout, rerun.stdout,
        "{case}: two runs of one build print byte-identical manuals"
    );

    let conflict = scratch.run(&["--skill", "daemon", "status"]);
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

    let bare = scratch.run(&[]);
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
    let stderr = String::from_utf8_lossy(&bare.stderr);
    let exe_name = std::path::Path::new(env!("CARGO_BIN_EXE_hand"))
        .file_name()
        .expect("the built binary has a file name")
        .to_string_lossy()
        .into_owned();
    let stderr = stderr
        .replace(&exe_name, "hand")
        .replace("Usage: hand.exe", "Usage: hand");
    assert_agent_block_above_usage(case, &stderr);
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
    assert!(
        scratch.all_empty(),
        "{case}: no invocation here creates a daemon or writes a file"
    );
    scratch.shutdown().expect("checked test cleanup");
}

/// `--help` points an agent at `--skill`, and the manual covers the command tree
/// and states every contract keyword.
fn the_help_pointer_and_the_manual_cover_the_command_tree(case: &str) {
    let scratch = Scratch::new("help");

    let help = scratch.run(&["--help"]);
    assert!(help.status.success(), "{case}: hand --help failed");
    let help = String::from_utf8_lossy(&help.stdout).into_owned();
    assert!(
        help.contains("hand --skill"),
        "{case}: hand --help must point an agent at hand --skill: {help}"
    );
    let short_help = scratch.run(&["-h"]);
    assert!(short_help.status.success(), "{case}: hand -h failed");
    let short_help = String::from_utf8_lossy(&short_help.stdout).into_owned();
    for text in [&help, &short_help] {
        assert_agent_block_above_usage(case, text);
        assert!(
            text.contains("Print the complete offline agent manual (agents: run this first)"),
            "{case}: hand help must describe --skill as the manual to run first: {text}"
        );
        for absent in ["Agent? Run: hand --skill", "HAND PC SDK command line"] {
            assert!(
                !text.contains(absent),
                "{case}: hand help must not contain {absent}: {text}"
            );
        }
    }

    let manual = String::from_utf8_lossy(&scratch.run(&["--skill"]).stdout).into_owned();
    let groups = listed_commands(&help);
    assert!(
        groups.iter().any(|name| name == "daemon"),
        "{case}: the help lists the command groups: {help}"
    );
    for group in &groups {
        assert!(
            manual.contains(group.as_str()),
            "{case}: the manual must name the `{group}` command group: {manual}"
        );
    }
    for phrase in CONTRACT_PHRASES {
        assert!(
            manual.contains(phrase),
            "{case}: the manual must state {phrase}: {manual}"
        );
    }
    scratch.shutdown().expect("checked test cleanup");
}

/// The manual needs no config location: it prints the same document with the
/// configuration and roaming-data locations cleared, which is where a resolve or
/// probe would fail if the print path touched either.
fn the_manual_needs_no_state_or_config_location(case: &str) {
    let scratch = Scratch::new("locations");

    let baseline = scratch.run(&["--skill"]);
    assert_eq!(
        baseline.status.code(),
        Some(0),
        "{case}: the manual is printed at all"
    );

    // No config location at all: a resolve of it would fail here, so a clean exit
    // proves the print path touches neither the configuration nor the daemon's own
    // state.
    let unset = scratch
        .command()
        .env_remove("XDG_CONFIG_HOME")
        .env_remove("APPDATA")
        .arg("--skill")
        .output()
        .expect("hand --skill runs");
    assert_eq!(
        unset.status.code(),
        Some(0),
        "{case}: the manual needs no state or config location: {}",
        String::from_utf8_lossy(&unset.stderr)
    );
    assert!(
        unset.stderr.is_empty(),
        "{case}: nothing is reported while printing the manual: {}",
        String::from_utf8_lossy(&unset.stderr)
    );
    assert_eq!(unset.stdout, baseline.stdout, "{case}: no variable at all");
    scratch.shutdown().expect("checked test cleanup");
}

/// The `channel attach` help states what the attachment does with the console on
/// this host.
fn the_attach_help_states_the_channel_management_behavior(case: &str) {
    let scratch = Scratch::new("attach-help");

    let help = scratch.run(&["channel", "attach", "--help"]);
    assert!(
        help.status.success(),
        "{case}: hand channel attach --help failed: {}",
        String::from_utf8_lossy(&help.stderr)
    );
    let help = String::from_utf8_lossy(&help.stdout).into_owned();
    for phrase in [
        "held raw",
        "Ctrl-A Ctrl-C",
        "Ctrl-A Ctrl-A",
        "control bytes are data",
        "end of input",
    ] {
        assert!(
            help.contains(phrase),
            "{case}: the Windows attach help must state {phrase}: {help}"
        );
    }
    scratch.shutdown().expect("checked test cleanup");
}

/// The product-binding contract: the document instead of a host binding,
/// hw_id-only selection, the local/board resolution rule, no-UART downloads,
/// explicit per-target hooks and the nullable report.
fn the_manual_states_the_product_binding_contract(case: &str) {
    let scratch = Scratch::new("binding");
    let manual = String::from_utf8_lossy(&scratch.run(&["--skill"]).stdout).into_owned();

    for phrase in BINDING_PHRASES {
        assert!(
            states(&manual, phrase),
            "{case}: the manual must state {phrase}: {manual}"
        );
    }
    for absent in BINDING_ABSENCES {
        assert!(
            !states_forbidden(&manual, absent),
            "{case}: the manual must not revive {absent}: {manual}"
        );
    }
    binding_guards_resist_decoys();
    scratch.shutdown().expect("checked test cleanup");
}

/// The call-arguments facts the manual must state: the `[ARGS]...` signature,
/// the frozen scalar ladder, the `--` separator and the per-shell quoting table
/// for explicit string literals.
fn the_manual_states_the_call_arguments(case: &str) {
    let scratch = Scratch::new("call-args");
    let manual = String::from_utf8_lossy(&scratch.run(&["--skill"]).stdout).into_owned();
    for phrase in CALL_ARG_PHRASES {
        assert!(
            states(&manual, phrase),
            "{case}: the manual must state {phrase}: {manual}"
        );
    }
    scratch.shutdown().expect("checked test cleanup");
}

/// Every manual guard runs against one scratch environment: the manual is one
/// fixed document, it covers the command tree, it needs no state or config
/// location, and the attach help states the console behavior.
#[test]
fn the_manual_is_fixed_covers_the_tree_and_needs_no_locations() {
    let cases: [Check; 6] = [
        ("the manual alone", skill_prints_the_manual_and_stands_alone),
        (
            "the help pointer and the command tree",
            the_help_pointer_and_the_manual_cover_the_command_tree,
        ),
        (
            "no state or config location",
            the_manual_needs_no_state_or_config_location,
        ),
        (
            "the attach help",
            the_attach_help_states_the_channel_management_behavior,
        ),
        (
            "the call arguments and the shell quoting",
            the_manual_states_the_call_arguments,
        ),
        (
            "the product binding contract",
            the_manual_states_the_product_binding_contract,
        ),
    ];
    for (case, check) in cases {
        check(case);
    }
}
