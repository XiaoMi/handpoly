//! Native end-to-end coverage for download executable lookup.
//!
//! Each case runs a copied CLI beside copied native fixture tools, with the
//! existing daemon stand-in and ownership-aware sandbox. The caller's PATH,
//! the working directory is supplied per child rather than changed globally.

mod common;

use std::ffi::OsStr;
use std::fs;
use std::path::{Path, PathBuf};
use std::process::Output;

use common::{
    capture_package, stderr_json, ControlAnswer, ControlStandIn, DownloadAnswers, DownloadLend,
    Sandbox,
};
use hand_contracts::{
    METHOD_CHANNEL_LEND, METHOD_CHANNEL_RELEASE, METHOD_DAEMON_STATUS, METHOD_DEVICE_RUN,
};
use hand_daemon::paths::readable;
use serde_json::{json, Value};

const DUT: &str = "fixture-board";
const HW_ID: &str = "1234567890ABCDEF";
const CHANNEL: &str = "serial:3";
const PORT: &str = "fixture-port";
const LEASE: &str = "download-tools-lease";
const TARGET: &str = "factory";

/// The spelling a report or a captured record carries for a path: the child
/// process's working-directory spelling, without the verbatim prefix a Windows
/// scratch root holds. Compare like with like on every host.
fn reported(path: &Path) -> String {
    let rendered = path.display().to_string();
    #[cfg(windows)]
    {
        if let Some(rest) = rendered.strip_prefix(r"\\?\UNC\") {
            return format!(r"\\{rest}");
        }
        rendered
            .strip_prefix(r"\\?\")
            .unwrap_or(&rendered)
            .to_owned()
    }
    #[cfg(not(windows))]
    rendered
}

struct Harness {
    sandbox: Sandbox,
    config: PathBuf,
    work: PathBuf,
}

impl Harness {
    fn new(name: &str) -> Self {
        let sandbox = Sandbox::new(name);
        let config = sandbox.root().join("config");
        let work = sandbox.root().join("work");
        for directory in [
            config.clone(),
            work.clone(),
            sandbox.root().join("appdata"),
            sandbox.root().join("local-app-data"),
        ] {
            fs::create_dir_all(directory).expect("create isolated test directory");
        }
        Self {
            sandbox,
            config,
            work,
        }
    }

    fn root(&self) -> &Path {
        self.sandbox.root()
    }

    fn install(&self, name: &str) -> PathBuf {
        self.install_at(&self.root().join("installs").join(name))
    }

    fn install_at(&self, directory: &Path) -> PathBuf {
        fs::create_dir_all(directory).expect("create copied Hand installation");
        let executable = directory.join(if cfg!(windows) { "hand.exe" } else { "hand" });
        fs::copy(env!("CARGO_BIN_EXE_hand"), &executable)
            .expect("copy the compiled CLI into the isolated installation");
        executable
    }

    fn fixture_at(&self, path: &Path) -> PathBuf {
        fs::create_dir_all(path.parent().expect("fixture path has a parent"))
            .expect("create fixture destination directory");
        fs::copy(
            hand_test_support::fixtures::process_fixture().expect("native current-source fixture"),
            path,
        )
        .expect("copy the current native fixture into the sandbox");
        path.to_owned()
    }

    fn bundled_tool(&self, hand: &Path, package: &str, command_name: &str) -> PathBuf {
        let tools = hand
            .parent()
            .expect("copied Hand executable has an installation directory")
            .join("tools")
            .join(package);
        self.fixture_at(&tools.join(native_filename(command_name)))
    }

    fn path_tool(&self, directory: &Path, command_name: &str) -> PathBuf {
        self.fixture_at(&directory.join(native_filename(command_name)))
    }

    fn command(
        &self,
        hand: &Path,
        working_directory: &Path,
        path: Option<&OsStr>,
    ) -> common::Command {
        let mut command = common::Command::new(hand);
        command.owned_by(self.sandbox.registry());
        command
            .env("XDG_CONFIG_HOME", &self.config)
            .current_dir(working_directory);
        if let Some(path) = path {
            command.env("PATH", path);
        } else {
            command.env_remove("PATH");
        }
        command
    }

    fn download(
        &self,
        hand: &Path,
        working_directory: &Path,
        path: Option<&OsStr>,
        args: &[&str],
    ) -> Output {
        self.place_document(working_directory);
        self.command(hand, working_directory, path)
            .args(["download"])
            .args(args)
            .output()
            .expect("copied Hand download command completes inside the owned budget")
    }

    /// Copy the staged product document into `working_directory/.hand`.
    ///
    /// A download resolves `.hand/plugin.json` under the working directory it was
    /// given, so the copy is made per child, from the document last written by
    /// [`Harness::write_plugin`]: a test that rewrites the document between two
    /// downloads moves the same document under the same directory instead of
    /// mutating a global cwd or environment.
    fn place_document(&self, working_directory: &Path) {
        let staged = self.root().join("project").join("product");
        let hand = working_directory.join(".hand");
        fs::create_dir_all(&hand).expect("create the working directory's document directory");
        for name in ["plugin.json", "actions.py", "firmware.elf"] {
            fs::copy(staged.join(name), hand.join(name))
                .expect("copy the staged product document beside the request");
        }
    }

    /// The staged document's path, the only place this harness writes it.
    fn staged_document(&self) -> PathBuf {
        self.root()
            .join("project")
            .join("product")
            .join("plugin.json")
    }

    fn write_plugin(&self, command: Vec<String>, hooks: bool) -> (PathBuf, PathBuf) {
        self.stage_document(product_document(
            command,
            hooks,
            vec![json!({"channel": CHANNEL})],
            Some(CHANNEL),
        ))
    }

    /// Stage a document that replaces the fixture's document, refreshing the
    /// sandbox's captured-package slot from it.
    ///
    /// [`ControlStandIn::start_with_download`] clones that slot once at startup, so re-staging
    /// after a stand-in started cannot change that stand-in's board facts: they
    /// remain the package captured before it began.
    fn write_document(&self, document: Value) -> (PathBuf, PathBuf) {
        self.stage_document(document)
    }

    /// Stage and capture a default product package before a stand-in starts.
    ///
    /// Tests that rewrite their document after starting the stand-in call this
    /// first: the board's published facts must be captured before the stand-in
    /// exists, and their rewrites only move the request-local document.
    fn capture_default_package(&self) {
        self.stage_document(product_document(
            fixture_command("probe-rs", &[]),
            false,
            vec![json!({"channel": CHANNEL})],
            Some(CHANNEL),
        ));
    }

    fn stage_document(&self, document: Value) -> (PathBuf, PathBuf) {
        let project = self.root().join("project").join("product");
        fs::create_dir_all(&project).expect("create product directory");
        let image = project.join("firmware.elf");
        fs::write(&image, b"fixture image").expect("write fixture image");
        let script = project.join("actions.py");
        fs::write(
            &script,
            "def step():\n    return 0\n\ndef prepare():\n    return 0\n\ndef finish():\n    return 0\n\ndef pre_download():\n    return 0\n\ndef post_download():\n    return 0\n",
        )
        .expect("write product script");
        let path = self.staged_document();
        fs::write(
            &path,
            serde_json::to_vec(&document).expect("serialize product document"),
        )
        .expect("write product document");
        let package = capture_package(&path).expect("the fixture document packages");
        self.sandbox.capture_package(package);
        (path, image)
    }

    /// Rewrite only the staged document's channel entries, after its package was
    /// captured.
    fn rewrite_channels(&self, channels: Value) {
        let path = self.staged_document();
        let text = fs::read_to_string(&path).expect("read the staged product document");
        let mut document: Value = serde_json::from_str(&text).expect("the staged document is JSON");
        document["channels"] = channels;
        fs::write(
            &path,
            serde_json::to_vec(&document).expect("serialize the local document"),
        )
        .expect("rewrite the local document");
    }

    /// Change the staged document's `model` after its package was captured.
    ///
    /// The captured package deliberately stays as it was: this presents the one
    /// case a fixture must not derive from its own request-local document.
    fn rewrite_model(&self, model: &str) {
        let path = self.staged_document();
        let text = fs::read_to_string(&path).expect("read the staged product document");
        let mut document: Value = serde_json::from_str(&text).expect("the staged document is JSON");
        document["model"] = json!(model);
        fs::write(
            &path,
            serde_json::to_vec(&document).expect("serialize the local document"),
        )
        .expect("rewrite the local document");
    }

    /// Replace the request-local document without rebuilding the captured package.
    ///
    /// Used when the board's package is valid but the document the request reads
    /// must be refused by the loader: re-staging would capture the invalid
    /// document and fail before the stand-in could answer.
    fn write_local_document(&self, document: Value) {
        let path = self.staged_document();
        fs::write(
            &path,
            serde_json::to_vec(&document).expect("serialize local product document"),
        )
        .expect("write the request-local product document");
    }

    /// Run `download` against the board's published package only.
    ///
    /// The request-local `.hand/plugin.json` is removed after the usual copy, so
    /// the daemon resolves `Resolved::Board` while the image and script beside it
    /// stay available to a programmer that names one explicitly.
    fn download_board_only(
        &self,
        hand: &Path,
        working_directory: &Path,
        path: Option<&OsStr>,
        args: &[&str],
    ) -> Output {
        self.place_document(working_directory);
        fs::remove_file(working_directory.join(".hand").join("plugin.json"))
            .expect("remove the request-local document for a board source");
        self.command(hand, working_directory, path)
            .args(["download"])
            .args(args)
            .output()
            .expect("copied Hand download command completes inside the owned budget")
    }

    fn checked_shutdown(&self) {
        let root = self.root().to_owned();
        self.sandbox
            .shutdown()
            .expect("checked sandbox and stand-in shutdown");
        assert!(
            !root.exists(),
            "checked shutdown removed owned scratch root"
        );
    }
}

fn normalized_path(path: &Path) -> String {
    let path = path.display().to_string();
    #[cfg(windows)]
    {
        if let Some(unc) = path.strip_prefix(r"\\?\UNC\") {
            return format!(r"\\{unc}");
        }
        path.strip_prefix(r"\\?\").unwrap_or(&path).to_owned()
    }
    #[cfg(not(windows))]
    path
}

fn native_filename(command: &str) -> String {
    if cfg!(windows) && Path::new(command).extension().is_none() {
        format!("{command}.exe")
    } else {
        command.to_owned()
    }
}

fn fixture_command(program: &str, args: &[&str]) -> Vec<String> {
    let mut command = vec![program.to_owned(), "download-tool".to_owned()];
    command.extend(args.iter().map(|arg| (*arg).to_owned()));
    command
}

/// The product document a fixture stages: one `factory` target, whose optional
/// `channel` names the channel it borrows and whose entries are given as-is.
fn product_document(
    command: Vec<String>,
    hooks: bool,
    channels: Vec<Value>,
    channel: Option<&str>,
) -> Value {
    let mut target = json!({
        "name": TARGET,
        "command": command,
        // Relative to the document, the only spelling the loader accepts; each
        // request's `.hand` copy carries the same file.
        "image": "firmware.elf",
    });
    if let Some(channel) = channel {
        target["channel"] = json!(channel);
    }
    if hooks {
        target["pre_download"] = json!("prepare");
        target["post_download"] = json!("finish");
    }
    json!({
        "model": "fixture-board",
        "script": "actions.py",
        "channels": channels,
        "download": {"targets": [target]},
    })
}

/// Distinct contents per source, so a losing candidate's resource cannot pass.
const BUNDLED_RESOURCE: &str = "chip: bundled\n";
const PATH_RESOURCE: &str = "chip: path\n";
const EXPLICIT_RESOURCE: &str = "chip: explicit\n";
const OTHER_RESOURCE: &str = "chip: other\n";

fn resource_command(program: &str) -> Vec<String> {
    vec![
        program.to_owned(),
        "download-resource".to_owned(),
        resource_template(),
    ]
}

/// A Windows directory may carry a verbatim prefix that rejects `/`.
fn resource_template() -> String {
    if cfg!(windows) {
        r"{tool_dir}\targets\chip.yaml".to_owned()
    } else {
        "{tool_dir}/targets/chip.yaml".to_owned()
    }
}

fn write_resource(tool: &Path, contents: &str) {
    let path = tool
        .parent()
        .expect("a tool has a directory")
        .join("targets")
        .join("chip.yaml");
    fs::create_dir_all(path.parent().expect("a resource directory"))
        .expect("create the resource directory");
    fs::write(path, contents).expect("write the resource");
}

fn path_value(paths: &[&Path]) -> std::ffi::OsString {
    std::env::join_paths(paths).expect("join native PATH entries")
}

fn answers(release: ControlAnswer) -> DownloadAnswers {
    DownloadAnswers {
        list: ControlAnswer::UnknownMethod,
        // A download selects its board through `channel.lend`, so no list is asked
        // and no list answer is scripted.
        channel_list: ControlAnswer::UnknownMethod,
        lend: ControlAnswer::LendFromCwd(DownloadLend {
            lease: LEASE.to_owned(),
            hw_id: HW_ID.to_owned(),
            dut: DUT.to_owned(),
            port: PORT.to_owned(),
            // Filled from the fixture's captured package when the stand-in starts.
            package: Vec::new(),
        }),
        release,
        run: ControlAnswer::Result(json!({
            "hw_id": HW_ID,
            "function": "hook",
            "source": "local",
            "document": "/fixture/plugin.json",
            "script": "/fixture/actions.py",
            "stdout": "",
            "truncated": false,
            "injected": false,
        })),
    }
}

fn successful_answers() -> DownloadAnswers {
    answers(ControlAnswer::Result(json!({
        "lease": LEASE,
        "channels": [CHANNEL],
    })))
}

fn error(output: &Output, kind: &str) -> Value {
    assert_eq!(
        output.status.code(),
        Some(1),
        "stderr: {}",
        String::from_utf8_lossy(&output.stderr)
    );
    assert!(
        output.stdout.is_empty(),
        "failure stdout is empty: {:?}",
        output.stdout
    );
    let value = stderr_json(output);
    assert_eq!(value["kind"], json!(kind), "{value}");
    value
}

fn report(output: &Output) -> Value {
    assert!(
        output.status.success(),
        "stderr: {}",
        String::from_utf8_lossy(&output.stderr)
    );
    assert!(
        output.stderr.is_empty(),
        "JSON mode captures child streams: {:?}",
        output.stderr
    );
    assert_eq!(
        String::from_utf8_lossy(&output.stdout).lines().count(),
        1,
        "one report object: {:?}",
        output.stdout
    );
    serde_json::from_slice(&output.stdout).expect("one JSON report object")
}

fn tool_record_from_report(report: &Value) -> Value {
    let stdout = report["stdout"].as_str().expect("captured child stdout");
    let line = stdout
        .strip_suffix('\n')
        .expect("fixture record has exactly its newline");
    assert!(
        !line.contains('\n'),
        "one fixture observation line: {line:?}"
    );
    serde_json::from_str(line).expect("fixture observation is JSON")
}

fn tool_record_from_stream(output: &Output) -> Value {
    let stderr = String::from_utf8_lossy(&output.stderr);
    let line = stderr
        .lines()
        .find(|line| line.starts_with("{\"fixture\":\"download-tool\"}"))
        .or_else(|| {
            stderr
                .lines()
                .find(|line| line.starts_with("{\"fixture\":\"download-tool\","))
        })
        .unwrap_or_else(|| panic!("text mode streams tool stdout to stderr: {stderr:?}"));
    serde_json::from_str(line).expect("streamed fixture observation is JSON")
}

fn check_record(
    record: &Value,
    executable: &Path,
    args: &[&str],
    path: Option<&OsStr>,
    cwd: &Path,
) {
    assert_eq!(record["fixture"], json!("download-tool"));
    assert_eq!(
        record["executable"],
        json!(normalized_path(
            &fs::canonicalize(executable).expect("canonical fixture path")
        ))
    );
    let mut expected_args = vec!["download-tool"];
    expected_args.extend_from_slice(args);
    assert_eq!(
        record["argv"],
        json!(expected_args),
        "argv stays element-wise"
    );
    assert_eq!(
        record["path"],
        path.map(|value| value.to_string_lossy().into_owned())
            .map_or(Value::Null, |value| json!(value)),
        "the fixture inherits the caller's PATH unchanged"
    );
    assert_eq!(
        record["working_directory"],
        json!(normalized_path(
            &fs::canonicalize(cwd).expect("canonical test working directory")
        )),
        "the fixture inherits the caller's working directory"
    );
}

fn sequence(stand_in: &ControlStandIn) -> Vec<String> {
    stand_in
        .requests()
        .iter()
        .filter_map(|request| request["method"].as_str())
        .filter(|method| *method != METHOD_DAEMON_STATUS)
        .map(str::to_owned)
        .collect()
}

fn release_count(stand_in: &ControlStandIn) -> usize {
    sequence(stand_in)
        .iter()
        .filter(|method| method.as_str() == METHOD_CHANNEL_RELEASE)
        .count()
}

fn hook_functions(stand_in: &ControlStandIn) -> Vec<String> {
    stand_in
        .requests()
        .iter()
        .filter(|request| request["method"] == json!(METHOD_DEVICE_RUN))
        .filter_map(|request| request["params"]["function"].as_str().map(str::to_owned))
        .collect()
}

fn call_labels(stand_in: &ControlStandIn) -> Vec<String> {
    stand_in
        .requests()
        .iter()
        .filter_map(|request| request["method"].as_str().map(|method| (method, request)))
        .filter(|(method, _)| *method != METHOD_DAEMON_STATUS)
        .map(|(method, request)| match method {
            METHOD_DEVICE_RUN => format!(
                "device.run({})",
                request["params"]["function"]
                    .as_str()
                    .expect("a run names its function")
            ),
            other => other.to_owned(),
        })
        .collect()
}

fn assert_release_once(stand_in: &ControlStandIn) {
    assert_eq!(
        release_count(stand_in),
        1,
        "one exactly-once lease release: {:?}",
        sequence(stand_in)
    );
}

fn assert_success_report_members(value: &Value) {
    let members: Vec<&str> = value
        .as_object()
        .expect("download report object")
        .keys()
        .map(String::as_str)
        .collect();
    assert_eq!(
        members,
        [
            "dut",
            "hw_id",
            "target",
            "channel",
            "port",
            "image",
            "pre_download",
            "post_download",
            "exit_code",
            "stdout",
            "stderr",
        ],
        "the existing eleven-member report remains ordered and unchanged"
    );
}

#[test]
fn a_unique_renamed_bundle_runs_with_unset_path_and_preserves_argv_and_report() {
    let harness = Harness::new("download-tools-bundle");
    let hand = harness.install("paired");
    let bundled = harness.bundled_tool(&hand, "renamed-opaque-archive", "probe-rs");
    let cwd = harness.root().join("other-working-directory");
    fs::create_dir_all(&cwd).expect("create different working directory");
    let templates = [
        "",
        "spaced argument",
        "naïve",
        "x;y &|()",
        "--fixture-exit=0",
        "{tool_dir}/targets/chip.yaml",
    ];
    let plugin_command = fixture_command("probe-rs", &templates);
    let (_, staged_image) = harness.write_plugin(plugin_command, true);
    assert!(
        staged_image.is_file(),
        "the fixture image exists beside the staged document"
    );
    let image = cwd.join(".hand").join("firmware.elf");
    let stand_in = ControlStandIn::start_with_download(&harness.sandbox, successful_answers());

    let output = harness.download(&hand, &cwd, None, &["--json"]);
    let value = report(&output);
    assert_success_report_members(&value);
    assert_eq!(value["dut"], json!(DUT));
    assert_eq!(value["hw_id"], json!(HW_ID));
    assert_eq!(value["target"], json!(TARGET));
    assert_eq!(value["channel"], json!(CHANNEL));
    assert_eq!(value["port"], json!(PORT));
    assert_eq!(value["image"], json!(reported(&image)));
    assert_eq!(value["pre_download"], json!("prepare"));
    assert_eq!(value["post_download"], json!("finish"));
    assert_eq!(value["exit_code"], json!(0));
    assert_eq!(value["stderr"], json!("fixture stderr\n"));
    let record = tool_record_from_report(&value);
    let selected = fs::canonicalize(&bundled).expect("canonical bundled tool");
    let resource = format!(
        "{}/targets/chip.yaml",
        selected
            .parent()
            .expect("the selected tool has a directory")
            .display()
    );
    let mut args: Vec<&str> = templates[..5].to_vec();
    args.push(&resource);
    check_record(&record, &bundled, &args, None, &cwd);
    assert_eq!(record["requested_exit"], json!(0));
    assert_eq!(
        sequence(&stand_in),
        [
            METHOD_CHANNEL_LEND,
            METHOD_DEVICE_RUN,
            METHOD_DEVICE_RUN,
            METHOD_CHANNEL_RELEASE,
        ],
        "hooks remain inside one lease around the child"
    );
    assert_eq!(hook_functions(&stand_in), ["prepare", "finish"]);
    assert_release_once(&stand_in);
    harness.checked_shutdown();
}

#[test]
fn the_running_installation_beats_path_home_other_installation_and_cwd() {
    let harness = Harness::new("download-tools-install-priority");
    let home = harness.root().join("home-first");
    let first_hand = harness.install_at(&home.join(".hand"));
    let second_hand = harness.install("second-installation");
    let first_tool = harness.bundled_tool(&first_hand, "first-package", "probe-rs");
    let second_tool = harness.bundled_tool(&second_hand, "renamed-second-package", "probe-rs");
    let path_directory = harness.root().join("path-version");
    let path_tool = harness.path_tool(&path_directory, "probe-rs");
    let cwd = harness.root().join("unrelated-cwd");
    fs::create_dir_all(&cwd).expect("create unrelated working directory");
    harness.fixture_at(&cwd.join(native_filename("probe-rs")));
    let paths = path_value(&[&path_directory]);
    harness.write_plugin(fixture_command("probe-rs", &[]), false);
    let stand_in = ControlStandIn::start_with_download(&harness.sandbox, successful_answers());

    let output = harness.download(&second_hand, &cwd, Some(paths.as_os_str()), &["--json"]);
    let value = report(&output);
    let record = tool_record_from_report(&value);
    check_record(&record, &second_tool, &[], Some(paths.as_os_str()), &cwd);
    assert_ne!(
        record["executable"],
        json!(first_tool.display().to_string())
    );
    assert_ne!(record["executable"], json!(path_tool.display().to_string()));
    assert_release_once(&stand_in);
    harness.checked_shutdown();
}

#[test]
fn path_fallback_uses_the_first_configured_directory_when_bundle_is_absent() {
    let harness = Harness::new("download-tools-path-order");
    let hand = harness.install("without-tools");
    let first_directory = harness.root().join("path-first");
    let second_directory = harness.root().join("path-second");
    let first = harness.path_tool(&first_directory, "probe-rs");
    harness.path_tool(&second_directory, "probe-rs");
    let cwd = harness.work.clone();
    let paths = path_value(&[&first_directory, &second_directory]);
    harness.write_plugin(fixture_command("probe-rs", &["first-choice"]), false);
    let stand_in = ControlStandIn::start_with_download(&harness.sandbox, successful_answers());

    let output = harness.download(&hand, &cwd, Some(paths.as_os_str()), &["--json"]);
    let value = report(&output);
    let record = tool_record_from_report(&value);
    check_record(
        &record,
        &first,
        &["first-choice"],
        Some(paths.as_os_str()),
        &cwd,
    );
    assert_release_once(&stand_in);
    harness.checked_shutdown();
}

#[test]
fn native_extensionless_and_already_suffixed_bare_names_select_exact_files() {
    let harness = Harness::new("download-tools-native-suffix");
    let hand = harness.install("paired");
    let package = hand.parent().unwrap().join("tools").join("opaque-label");
    let extensionless = harness.fixture_at(&package.join(native_filename("probe-rs")));
    let suffixed = harness.fixture_at(&package.join(native_filename("probe-rs.exe")));
    let trap = package.join(native_filename("probe-rs.exe.exe"));
    harness.fixture_at(&trap);
    let cwd = harness.work.clone();
    harness.capture_default_package();
    let stand_in = ControlStandIn::start_with_download(&harness.sandbox, successful_answers());

    harness.write_plugin(fixture_command("probe-rs", &[]), false);
    let extensionless_output = harness.download(&hand, &cwd, None, &["--json"]);
    let extensionless_record = tool_record_from_report(&report(&extensionless_output));
    check_record(&extensionless_record, &extensionless, &[], None, &cwd);

    harness.write_plugin(fixture_command("probe-rs.exe", &[]), false);
    let suffixed_output = harness.download(&hand, &cwd, None, &["--json"]);
    let suffixed_record = tool_record_from_report(&report(&suffixed_output));
    check_record(&suffixed_record, &suffixed, &[], None, &cwd);
    assert_ne!(
        suffixed_record["executable"],
        json!(trap.display().to_string())
    );
    assert_eq!(release_count(&stand_in), 2);
    harness.checked_shutdown();
}

#[test]
fn explicit_absolute_and_relative_paths_bypass_bundle_and_path_lookup() {
    let harness = Harness::new("download-tools-explicit-paths");
    let hand = harness.install("paired");
    let bundled = harness.bundled_tool(&hand, "opaque", "probe-rs");
    let path_directory = harness.root().join("path");
    let path_tool = harness.path_tool(&path_directory, "probe-rs");
    let paths = path_value(&[&path_directory]);
    let cwd = harness.root().join("explicit-cwd");
    let custom = cwd.join("custom");
    fs::create_dir_all(&custom).expect("create explicit relative directory");
    let absolute = harness.fixture_at(
        &harness
            .root()
            .join("explicit-absolute")
            .join(native_filename("probe-rs")),
    );
    let relative = harness.fixture_at(&custom.join(native_filename("probe-rs")));
    let relative_spelling = if cfg!(windows) {
        format!(r".\custom\{}", native_filename("probe-rs"))
    } else {
        "./custom/probe-rs".to_owned()
    };
    harness.capture_default_package();
    let stand_in = ControlStandIn::start_with_download(&harness.sandbox, successful_answers());

    let mut absolute_command = vec![
        absolute.display().to_string(),
        "download-tool".into(),
        "abs".into(),
    ];
    harness.write_plugin(std::mem::take(&mut absolute_command), false);
    let absolute_output = harness.download(&hand, &cwd, Some(paths.as_os_str()), &["--json"]);
    let absolute_value = report(&absolute_output);
    let absolute_record = tool_record_from_report(&absolute_value);
    check_record(
        &absolute_record,
        &absolute,
        &["abs"],
        Some(paths.as_os_str()),
        &cwd,
    );

    harness.write_plugin(fixture_command(&relative_spelling, &["rel"]), false);
    let relative_output = harness.download(&hand, &cwd, Some(paths.as_os_str()), &["--json"]);
    let relative_value = report(&relative_output);
    let relative_record = tool_record_from_report(&relative_value);
    check_record(
        &relative_record,
        &relative,
        &["rel"],
        Some(paths.as_os_str()),
        &cwd,
    );
    assert_ne!(
        absolute_record["executable"],
        json!(bundled.display().to_string())
    );
    assert_ne!(
        relative_record["executable"],
        json!(path_tool.display().to_string())
    );
    assert_eq!(release_count(&stand_in), 2);
    harness.checked_shutdown();
}

#[test]
fn a_missing_explicit_path_does_not_fall_back_to_bundle_or_path() {
    let harness = Harness::new("download-tools-missing-explicit");
    let hand = harness.install("paired");
    let bundled = harness.bundled_tool(&hand, "opaque", "probe-rs");
    let path_directory = harness.root().join("path");
    let path_tool = harness.path_tool(&path_directory, "probe-rs");
    let paths = path_value(&[&path_directory]);
    let cwd = harness.work.clone();
    let explicit = if cfg!(windows) {
        format!(r".\not-present\{}", native_filename("probe-rs"))
    } else {
        "./not-present/probe-rs".to_owned()
    };
    harness.write_plugin(fixture_command(&explicit, &[]), true);
    let stand_in = ControlStandIn::start_with_download(&harness.sandbox, successful_answers());

    let output = harness.download(&hand, &cwd, Some(paths.as_os_str()), &["--json"]);
    let failure = error(&output, "config-invalid");
    let message = failure["message"].as_str().unwrap_or_default();
    assert!(message.contains("cannot start"), "{message}");
    assert!(
        message.contains(&explicit),
        "literal explicit path is retained: {message}"
    );
    assert!(
        !message.contains(&bundled.display().to_string()),
        "no bundle retry: {message}"
    );
    assert!(
        !message.contains(&path_tool.display().to_string()),
        "no PATH retry: {message}"
    );
    assert_eq!(hook_functions(&stand_in), ["prepare"]);
    assert_release_once(&stand_in);
    harness.checked_shutdown();
}

#[test]
fn nested_and_non_file_bundle_entries_are_skipped_for_path_fallback() {
    let harness = Harness::new("download-tools-nested");
    let hand = harness.install("paired");
    let package = hand.parent().unwrap().join("tools").join("opaque");
    fs::create_dir_all(package.join("targets")).expect("create nested resource directory");
    harness.fixture_at(&package.join("targets").join(native_filename("probe-rs")));
    fs::create_dir_all(package.join(native_filename("probe-rs")))
        .expect("a directory is not a bundled executable");
    let path_directory = harness.root().join("path");
    let path_tool = harness.path_tool(&path_directory, "probe-rs");
    let paths = path_value(&[&path_directory]);
    let cwd = harness.work.clone();
    harness.write_plugin(fixture_command("probe-rs", &[]), false);
    let stand_in = ControlStandIn::start_with_download(&harness.sandbox, successful_answers());

    let output = harness.download(&hand, &cwd, Some(paths.as_os_str()), &["--json"]);
    let record = tool_record_from_report(&report(&output));
    check_record(&record, &path_tool, &[], Some(paths.as_os_str()), &cwd);
    assert_release_once(&stand_in);
    harness.checked_shutdown();
}

#[test]
fn cwd_and_hand_directory_are_not_implicit_but_relative_path_is_opt_in() {
    let harness = Harness::new("download-tools-local-search");
    let hand = harness.install("no-tools");
    let cwd = harness.work.clone();
    let local_name = native_filename("probe-rs");
    let cwd_tool = harness.fixture_at(&cwd.join(&local_name));
    let hand_directory_tool = harness.fixture_at(&hand.parent().unwrap().join(&local_name));
    let relative_path_directory = PathBuf::from("explicit-relative-tools");
    let explicit_directory = cwd.join(&relative_path_directory);
    let explicit_tool = harness.path_tool(&explicit_directory, "probe-rs");
    harness.write_plugin(fixture_command("probe-rs", &[]), true);
    let stand_in = ControlStandIn::start_with_download(&harness.sandbox, successful_answers());

    let missing = harness.download(&hand, &cwd, None, &["--json"]);
    let failure = error(&missing, "config-invalid");
    assert!(failure["message"]
        .as_str()
        .unwrap()
        .contains("neither the paired tools directory"));
    assert_eq!(hook_functions(&stand_in), ["prepare"]);
    assert_release_once(&stand_in);

    let explicit_path = path_value(&[&relative_path_directory]);
    let success = harness.download(&hand, &cwd, Some(explicit_path.as_os_str()), &["--json"]);
    let record = tool_record_from_report(&report(&success));
    check_record(
        &record,
        &explicit_tool,
        &[],
        Some(explicit_path.as_os_str()),
        &cwd,
    );
    assert_ne!(record["executable"], json!(cwd_tool.display().to_string()));
    assert_ne!(
        record["executable"],
        json!(hand_directory_tool.display().to_string())
    );
    assert_eq!(release_count(&stand_in), 2);
    harness.checked_shutdown();
}

#[test]
fn duplicate_bundles_fail_in_sorted_order_without_path_or_child_fallback() {
    let harness = Harness::new("download-tools-duplicates");
    let hand = harness.install("paired");
    let first = harness.bundled_tool(&hand, "z-package", "probe-rs");
    let second = harness.bundled_tool(&hand, "a-package", "probe-rs");
    let path_directory = harness.root().join("path");
    let path_tool = harness.path_tool(&path_directory, "probe-rs");
    let paths = path_value(&[&path_directory]);
    let cwd = harness.work.clone();
    harness.write_plugin(fixture_command("probe-rs", &[]), false);
    let stand_in = ControlStandIn::start_with_download(&harness.sandbox, successful_answers());

    let output = harness.download(&hand, &cwd, Some(paths.as_os_str()), &["--json"]);
    let failure = error(&output, "config-invalid");
    let message = failure["message"].as_str().unwrap_or_default();
    assert!(message.contains("ambiguous"), "{message}");
    let a = message
        .find(&second.display().to_string())
        .expect("a-package candidate");
    let z = message
        .find(&first.display().to_string())
        .expect("z-package candidate");
    assert!(a < z, "candidate paths are sorted: {message}");
    assert!(failure["hint"]
        .as_str()
        .unwrap_or_default()
        .contains("remove the duplicate"));
    assert!(!message.contains(&path_tool.display().to_string()));
    assert!(hook_functions(&stand_in).is_empty());
    assert_release_once(&stand_in);
    harness.checked_shutdown();
}

#[test]
fn discovery_failure_after_prehook_fails_closed_and_releases_once() {
    let harness = Harness::new("download-tools-discovery-failure");
    let hand = harness.install("paired");
    let tools = hand.parent().unwrap().join("tools");
    fs::write(&tools, b"not a directory").expect("occupy paired tools location");
    let path_directory = harness.root().join("path");
    let path_tool = harness.path_tool(&path_directory, "probe-rs");
    let paths = path_value(&[&path_directory]);
    let cwd = harness.work.clone();
    harness.write_plugin(fixture_command("probe-rs", &[]), true);
    let stand_in = ControlStandIn::start_with_download(&harness.sandbox, successful_answers());

    let output = harness.download(&hand, &cwd, Some(paths.as_os_str()), &["--json"]);
    let failure = error(&output, "config-invalid");
    let message = failure["message"].as_str().unwrap_or_default();
    assert!(message.contains(&tools.display().to_string()), "{message}");
    assert!(message.contains("not a directory"), "{message}");
    assert_eq!(
        hook_functions(&stand_in),
        ["prepare"],
        "pre-hook precedes resolution; post-hook is skipped"
    );
    assert_eq!(
        sequence(&stand_in),
        [
            METHOD_CHANNEL_LEND,
            METHOD_DEVICE_RUN,
            METHOD_CHANNEL_RELEASE
        ]
    );
    assert!(
        !message.contains(&path_tool.display().to_string()),
        "discovery does not fall back to PATH"
    );
    assert_release_once(&stand_in);
    harness.checked_shutdown();
}

#[test]
fn malformed_selected_bundle_is_not_replaced_by_a_working_path_tool() {
    let harness = Harness::new("download-tools-malformed-bundle");
    let hand = harness.install("paired");
    let malformed = hand
        .parent()
        .unwrap()
        .join("tools")
        .join("renamed-package")
        .join(native_filename("probe-rs"));
    fs::create_dir_all(malformed.parent().unwrap()).expect("create malformed bundle package");
    fs::write(&malformed, b"#!/nonexistent/interpreter\n")
        .expect("write bundled file with a missing interpreter");
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt as _;
        fs::set_permissions(&malformed, fs::Permissions::from_mode(0o755))
            .expect("make malformed native file eligible for process creation");
    }
    let path_directory = harness.root().join("path");
    let path_tool = harness.path_tool(&path_directory, "probe-rs");
    let paths = path_value(&[&path_directory]);
    let cwd = harness.work.clone();
    harness.write_plugin(
        fixture_command("probe-rs", &["{tool_dir}/targets/chip.yaml"]),
        true,
    );
    let stand_in = ControlStandIn::start_with_download(&harness.sandbox, successful_answers());

    let output = harness.download(&hand, &cwd, Some(paths.as_os_str()), &["--json"]);
    let failure = error(&output, "config-invalid");
    let message = failure["message"].as_str().unwrap_or_default();
    assert!(message.contains("cannot start"), "{message}");
    assert!(
        message.contains("requested programmer"),
        "the request is named: {message}"
    );
    assert!(
        message.contains(&malformed.display().to_string()),
        "selected path and OS reason: {message}"
    );
    assert!(
        !message.contains(&path_tool.display().to_string()),
        "startup failure has no PATH retry"
    );
    assert!(failure["hint"].as_str().unwrap_or_default().contains(
        "repair the paired Hand tools installation or provide an explicit executable path"
    ));
    assert_eq!(hook_functions(&stand_in), ["prepare"]);
    assert_release_once(&stand_in);
    harness.checked_shutdown();
}

#[test]
fn selected_nonzero_bundle_is_not_retried_and_skips_posthook() {
    let harness = Harness::new("download-tools-nonzero-no-retry");
    let hand = harness.install("paired");
    let bundled = harness.bundled_tool(&hand, "opaque", "probe-rs");
    let path_directory = harness.root().join("path");
    let path_tool = harness.path_tool(&path_directory, "probe-rs");
    let paths = path_value(&[&path_directory]);
    let cwd = harness.work.clone();
    harness.write_plugin(fixture_command("probe-rs", &["--fixture-exit=7"]), true);
    let stand_in = ControlStandIn::start_with_download(&harness.sandbox, successful_answers());

    let output = harness.download(&hand, &cwd, Some(paths.as_os_str()), &["--json"]);
    let failure = error(&output, "device-provision-failed");
    let message = failure["message"].as_str().unwrap_or_default();
    assert!(
        message.contains("status 7"),
        "selected child status is retained: {message}"
    );
    let bundled_path_record = serde_json::to_string(&reported(&bundled)).unwrap();
    let path_path_record = serde_json::to_string(&reported(&path_tool)).unwrap();
    assert!(
        message.contains(&bundled_path_record),
        "tail identifies the selected bundled process: {message}"
    );
    assert!(
        !message.contains(&path_path_record),
        "the PATH candidate was not run"
    );
    assert!(
        message.contains("fixture stderr"),
        "the bounded stderr tail remains: {message}"
    );
    assert_eq!(
        hook_functions(&stand_in),
        ["prepare"],
        "post-hook is skipped after child failure"
    );
    assert_release_once(&stand_in);
    harness.checked_shutdown();
}

#[test]
fn a_missing_tool_wins_over_release_failure_and_has_recovery_diagnostics() {
    let harness = Harness::new("download-tools-missing-release-error");
    let hand = harness.install("without-tools");
    let cwd = harness.work.clone();
    harness.write_plugin(fixture_command("probe-rs", &[]), true);
    let stand_in = ControlStandIn::start_with_download(
        &harness.sandbox,
        answers(ControlAnswer::Error(json!({
            "code": -32000,
            "message": "release domain failure",
            "data": {"kind": "internal", "message": "release was refused"},
        }))),
    );

    let output = harness.download(&hand, &cwd, None, &["--json"]);
    let failure = error(&output, "config-invalid");
    let message = failure["message"].as_str().unwrap_or_default();
    assert!(
        message.contains("probe-rs"),
        "requested command is named: {message}"
    );
    assert!(
        message.contains("paired tools directory"),
        "search location is described: {message}"
    );
    assert!(
        message.contains("PATH"),
        "PATH search is described: {message}"
    );
    assert!(failure["hint"]
        .as_str()
        .unwrap_or_default()
        .contains("explicit executable path"));
    assert!(
        !message.contains("release was refused"),
        "first resolution error wins: {message}"
    );
    assert_eq!(hook_functions(&stand_in), ["prepare"]);
    assert_release_once(&stand_in);
    harness.checked_shutdown();
}

#[test]
fn json_capture_and_text_streaming_preserve_the_existing_output_contract() {
    let harness = Harness::new("download-tools-output-modes");
    let hand = harness.install("paired");
    let bundled = harness.bundled_tool(&hand, "opaque", "probe-rs");
    let cwd = harness.work.clone();
    let path_directory = harness.root().join("path");
    harness.path_tool(&path_directory, "probe-rs");
    let paths = path_value(&[&path_directory]);
    harness.write_plugin(fixture_command("probe-rs", &["captured"]), false);
    let stand_in = ControlStandIn::start_with_download(&harness.sandbox, successful_answers());

    let json_output = harness.download(&hand, &cwd, Some(paths.as_os_str()), &["--json"]);
    let json_report = report(&json_output);
    assert_success_report_members(&json_report);
    let json_record = tool_record_from_report(&json_report);
    check_record(
        &json_record,
        &bundled,
        &["captured"],
        Some(paths.as_os_str()),
        &cwd,
    );
    assert_eq!(json_report["stderr"], json!("fixture stderr\n"));
    assert!(String::from_utf8_lossy(&json_output.stderr).is_empty());

    let text_output = harness.download(&hand, &cwd, Some(paths.as_os_str()), &[]);
    assert!(
        text_output.status.success(),
        "{}",
        String::from_utf8_lossy(&text_output.stderr)
    );
    let text = String::from_utf8_lossy(&text_output.stdout).into_owned();
    assert!(
        text.contains("  target: factory\n"),
        "text report still names target: {text}"
    );
    assert!(
        text.contains("  exit_code: 0\n"),
        "text report retains exit code: {text}"
    );
    let text_record = tool_record_from_stream(&text_output);
    check_record(
        &text_record,
        &bundled,
        &["captured"],
        Some(paths.as_os_str()),
        &cwd,
    );
    let stderr = String::from_utf8_lossy(&text_output.stderr);
    assert!(
        stderr.contains("fixture stderr\n"),
        "child stderr is streamed: {stderr:?}"
    );
    assert_eq!(release_count(&stand_in), 2);
    harness.checked_shutdown();
}

#[test]
fn plugin_check_does_not_need_an_installed_programmer_or_daemon() {
    let harness = Harness::new("download-tools-plugin-check");
    let hand = harness.install("without-tools");
    let (document, _) = harness.write_plugin(fixture_command("probe-rs", &[]), false);
    assert!(
        !hand.parent().unwrap().join("tools").exists(),
        "the paired installation contains no tools directory"
    );

    let output = harness
        .command(&hand, &harness.work, None)
        .args(["plugin", "check"])
        .arg(document.as_os_str())
        .arg("--json")
        .output()
        .expect("offline plugin check completes");
    assert!(
        output.status.success(),
        "{}",
        String::from_utf8_lossy(&output.stderr)
    );
    assert!(output.stderr.is_empty());
    assert_eq!(String::from_utf8_lossy(&output.stdout).lines().count(), 1);
    let value: Value = serde_json::from_slice(&output.stdout).expect("plugin check JSON");
    assert_eq!(value["model"], json!("fixture-board"));
    harness.checked_shutdown();
}

/// One row of the resource-success table: the case label and the case body.
type ResourceRow = (&'static str, fn(&str));

fn a_bundled_candidate_serves_its_own_resource(case: &str) {
    let harness = Harness::new("download-resource-bundled");
    let hand = harness.install("paired");
    let bundled = harness.bundled_tool(&hand, "opaque-package", "probe-rs");
    write_resource(&bundled, BUNDLED_RESOURCE);
    let path_directory = harness.root().join("path");
    let path_tool = harness.path_tool(&path_directory, "probe-rs");
    write_resource(&path_tool, OTHER_RESOURCE);
    let paths = path_value(&[&path_directory]);
    let cwd = harness.work.clone();
    harness.write_plugin(resource_command("probe-rs"), true);
    let stand_in = ControlStandIn::start_with_download(&harness.sandbox, successful_answers());

    let output = harness.download(&hand, &cwd, Some(paths.as_os_str()), &["--json"]);
    let value = report(&output);
    assert_success_report_members(&value);
    assert_eq!(
        value["stdout"],
        json!(BUNDLED_RESOURCE),
        "{case}: the bundled candidate's own resource is read, not the PATH one"
    );
    assert_eq!(
        value["stderr"],
        json!(""),
        "{case}: the tool writes no stderr"
    );
    assert_eq!(value["exit_code"], json!(0), "{case}");
    assert_eq!(
        hook_functions(&stand_in),
        ["prepare", "finish"],
        "{case}: both hooks keep their order around the child"
    );
    assert_release_once(&stand_in);
    harness.checked_shutdown();
}

fn the_first_path_match_serves_its_own_resource(case: &str) {
    let harness = Harness::new("download-resource-path");
    let hand = harness.install("without-tools");
    let first_directory = harness.root().join("path-first");
    let first = harness.path_tool(&first_directory, "probe-rs");
    write_resource(&first, PATH_RESOURCE);
    let second_directory = harness.root().join("path-second");
    let second = harness.path_tool(&second_directory, "probe-rs");
    write_resource(&second, OTHER_RESOURCE);
    let paths = path_value(&[&first_directory, &second_directory]);
    let cwd = harness.work.clone();
    harness.write_plugin(resource_command("probe-rs"), true);
    let stand_in = ControlStandIn::start_with_download(&harness.sandbox, successful_answers());

    let output = harness.download(&hand, &cwd, Some(paths.as_os_str()), &["--json"]);
    let value = report(&output);
    assert_success_report_members(&value);
    assert_eq!(
        value["stdout"],
        json!(PATH_RESOURCE),
        "{case}: the first PATH match supplies both the executable and its resource"
    );
    assert_eq!(value["exit_code"], json!(0), "{case}");
    assert_eq!(hook_functions(&stand_in), ["prepare", "finish"], "{case}");
    assert_release_once(&stand_in);
    harness.checked_shutdown();
}

fn an_explicit_relative_candidate_keeps_its_execution_base(case: &str) {
    let harness = Harness::new("download-resource-explicit");
    let hand = harness.install("paired");
    let bundled = harness.bundled_tool(&hand, "opaque", "probe-rs");
    write_resource(&bundled, OTHER_RESOURCE);
    let cwd = harness.root().join("explicit-cwd");
    let custom = cwd.join("custom");
    fs::create_dir_all(&custom).expect("create the explicit directory");
    let relative = harness.fixture_at(&custom.join(native_filename("probe-rs")));
    write_resource(&relative, EXPLICIT_RESOURCE);
    let spelling = if cfg!(windows) {
        format!(r".\custom\{}", native_filename("probe-rs"))
    } else {
        "./custom/probe-rs".to_owned()
    };
    harness.write_plugin(resource_command(&spelling), true);
    let stand_in = ControlStandIn::start_with_download(&harness.sandbox, successful_answers());

    let output = harness.download(&hand, &cwd, None, &["--json"]);
    let value = report(&output);
    assert_success_report_members(&value);
    assert_eq!(
        value["stdout"],
        json!(EXPLICIT_RESOURCE),
        "{case}: `./custom` is the directory, not an absolute or document-relative one"
    );
    assert_eq!(value["exit_code"], json!(0), "{case}");
    assert_eq!(hook_functions(&stand_in), ["prepare", "finish"], "{case}");
    assert_release_once(&stand_in);
    harness.checked_shutdown();
}

#[test]
fn each_resolver_source_serves_the_resource_beside_its_selected_candidate() {
    let rows: [ResourceRow; 3] = [
        (
            "a bundled candidate",
            a_bundled_candidate_serves_its_own_resource,
        ),
        (
            "the first PATH match",
            the_first_path_match_serves_its_own_resource,
        ),
        (
            "an explicit relative path",
            an_explicit_relative_candidate_keeps_its_execution_base,
        ),
    ];
    for (case, row) in rows {
        row(case);
    }
}

#[test]
fn a_missing_resource_is_the_tools_failure_and_outranks_a_failed_release() {
    let harness = Harness::new("download-resource-missing");
    let hand = harness.install("paired");
    harness.bundled_tool(&hand, "opaque", "probe-rs");
    let cwd = harness.work.clone();
    harness.write_plugin(resource_command("probe-rs"), true);
    let stand_in = ControlStandIn::start_with_download(
        &harness.sandbox,
        answers(ControlAnswer::Error(json!({
            "code": -32000,
            "message": "release domain failure",
            "data": {"kind": "internal", "message": "release was refused"},
        }))),
    );

    let output = harness.download(&hand, &cwd, None, &["--json"]);
    let failure = error(&output, "device-provision-failed");
    let message = failure["message"].as_str().unwrap_or_default();
    assert!(
        message.contains("cannot read download resource"),
        "the tool reported its own missing resource: {message}"
    );
    assert!(message.contains("chip.yaml"), "{message}");
    assert!(
        message.contains("exited with status 1"),
        "the existing status wording is retained: {message}"
    );
    assert!(
        !message.contains("release was refused"),
        "the tool failure wins over the release failure: {message}"
    );
    assert_eq!(
        hook_functions(&stand_in),
        ["prepare"],
        "no post-hook runs after a failed child"
    );
    assert_release_once(&stand_in);
    harness.checked_shutdown();
}

#[test]
fn a_demanded_directory_without_a_parent_fails_inside_the_lease() {
    let harness = Harness::new("download-resource-no-parent");
    let hand = harness.install("without-tools");
    let cwd = harness.work.clone();
    harness.write_plugin(
        vec![
            ".".to_owned(),
            "download-resource".to_owned(),
            "{tool_dir}/targets/chip.yaml".to_owned(),
        ],
        true,
    );
    let stand_in = ControlStandIn::start_with_download(
        &harness.sandbox,
        answers(ControlAnswer::Error(json!({
            "code": -32000,
            "message": "release domain failure",
            "data": {"kind": "internal", "message": "release was refused"},
        }))),
    );

    let output = harness.download(&hand, &cwd, None, &["--json"]);
    let failure = error(&output, "config-invalid");
    let message = failure["message"].as_str().unwrap_or_default();
    assert!(
        message.contains("`{tool_dir}`"),
        "the failure names the placeholder: {message}"
    );
    assert!(
        message.contains("programmer `.`") && message.contains("no parent directory"),
        "the failure names the selected candidate and the cause: {message}"
    );
    assert!(
        failure["hint"]
            .as_str()
            .unwrap_or_default()
            .contains("explicit executable path"),
        "the recovery hint is offered: {failure}"
    );
    assert!(
        !message.contains("release was refused"),
        "the directory failure wins over the release failure: {message}"
    );
    assert_eq!(
        hook_functions(&stand_in),
        ["prepare"],
        "the directory failure skips the post-hook"
    );
    assert_release_once(&stand_in);
    harness.checked_shutdown();
}

#[test]
fn a_failed_prehook_outranks_broken_tool_discovery() {
    let harness = Harness::new("download-tools-prehook-failure");
    let hand = harness.install("paired");
    let tools = hand.parent().unwrap().join("tools");
    fs::write(&tools, b"not a directory").expect("occupy paired tools location");
    let cwd = harness.work.clone();
    harness.write_plugin(
        fixture_command("probe-rs", &["{tool_dir}/targets/chip.yaml"]),
        true,
    );
    let mut scripted = successful_answers();
    scripted.run = ControlAnswer::Error(json!({
        "code": -32000,
        "message": "hook failed",
        "data": {"kind": "internal", "message": "the hook raised"},
    }));
    let stand_in = ControlStandIn::start_with_download(&harness.sandbox, scripted);

    let output = harness.download(&hand, &cwd, None, &["--json"]);
    let failure = error(&output, "internal");
    let message = failure["message"].as_str().unwrap_or_default();
    assert!(
        message.contains("the hook raised"),
        "the hook failure is the one reported: {message}"
    );
    assert!(
        !message.contains("not a directory"),
        "discovery and the child are not reached: {message}"
    );
    assert_eq!(
        sequence(&stand_in),
        [
            METHOD_CHANNEL_LEND,
            METHOD_DEVICE_RUN,
            METHOD_CHANNEL_RELEASE
        ],
        "the failed pre-hook skips the post-hook and releases once"
    );
    assert_release_once(&stand_in);
    harness.checked_shutdown();
}

#[test]
fn a_canonical_target_channel_without_an_entry_downloads_at_the_default_rate() {
    let harness = Harness::new("download-tools-canonical-no-entry");
    let hand = harness.install("paired");
    harness.bundled_tool(&hand, "opaque", "probe-rs");
    let cwd = harness.work.clone();
    // `serial:3` is a canonical locator, so this target borrows a UART while the
    // document declares no channel entry at all and no fake entry is added.
    harness.write_document(product_document(
        fixture_command("probe-rs", &["--speed={baud_rate}"]),
        false,
        Vec::new(),
        Some("serial:3"),
    ));
    let stand_in = ControlStandIn::start_with_download(&harness.sandbox, successful_answers());

    let output = harness.download(&hand, &cwd, None, &["--json"]);
    let value = report(&output);
    assert_eq!(value["channel"], json!("serial:3"));
    assert_eq!(value["port"], json!(PORT));
    assert_eq!(value["exit_code"], json!(0));
    let record = tool_record_from_report(&value);
    assert_eq!(
        record["argv"],
        json!(["download-tool", "--speed=115200"]),
        "a canonical locator with no entry renders the default rate"
    );
    // The target declares no hooks, so the child runs without any daemon call.
    assert_eq!(
        sequence(&stand_in),
        [METHOD_CHANNEL_LEND, METHOD_CHANNEL_RELEASE]
    );
    assert_release_once(&stand_in);
    harness.checked_shutdown();
}

#[test]
fn the_targets_alias_selects_its_own_channel_and_rate_not_the_first_entry() {
    let harness = Harness::new("download-tools-target-alias");
    let hand = harness.install("paired");
    harness.bundled_tool(&hand, "opaque", "probe-rs");
    let cwd = harness.work.clone();
    // The first entry is `serial:0`; the target names an alias that only the
    // `serial:3` entry declares.
    harness.write_document(product_document(
        fixture_command("probe-rs", &["--speed={baud_rate}"]),
        false,
        vec![
            json!({"channel": "serial:0"}),
            json!({"channel": "serial:3", "alias": "alt", "baud_rate": 921_600}),
        ],
        Some("alt"),
    ));
    let stand_in = ControlStandIn::start_with_download(&harness.sandbox, successful_answers());

    let output = harness.download(&hand, &cwd, None, &["--json"]);
    let value = report(&output);
    assert_eq!(value["channel"], json!("serial:3"));
    assert_eq!(value["port"], json!(PORT));
    let record = tool_record_from_report(&value);
    assert_eq!(
        record["argv"],
        json!(["download-tool", "--speed=921600"]),
        "the alias entry's rate is used, not the first entry's default"
    );
    assert_eq!(
        sequence(&stand_in),
        [METHOD_CHANNEL_LEND, METHOD_CHANNEL_RELEASE]
    );
    assert_release_once(&stand_in);
    harness.checked_shutdown();
}

#[test]
fn a_local_model_that_does_not_match_the_captured_package_is_refused_before_a_token() {
    let harness = Harness::new("download-tools-model-mismatch");
    let hand = harness.install("paired");
    harness.bundled_tool(&hand, "opaque", "probe-rs");
    let cwd = harness.work.clone();
    // The package's published model is captured from `fixture-board` here; the
    // document the request reads is changed afterwards and is never packaging
    // input again.
    harness.write_plugin(fixture_command("probe-rs", &[]), true);
    harness.rewrite_model("another-model");
    let stand_in = ControlStandIn::start_with_download(&harness.sandbox, successful_answers());

    let output = harness.download(&hand, &cwd, None, &["--json"]);
    let failure = error(&output, "config-invalid");
    let message = failure["message"].as_str().unwrap_or_default();
    let document = cwd.join(".hand").join("plugin.json");
    assert!(
        message.contains(&readable(&document)),
        "the refusal names the absolute local document: {message}"
    );
    assert!(
        message.contains("another-model") && message.contains("fixture-board"),
        "the refusal names both models: {message}"
    );
    assert_eq!(
        sequence(&stand_in),
        [METHOD_CHANNEL_LEND],
        "no token was granted, so nothing was run or released"
    );
    assert_eq!(release_count(&stand_in), 0, "no release follows a refusal");
    harness.checked_shutdown();
}

#[test]
fn a_local_alias_is_resolved_from_the_local_document_not_the_captured_package() {
    let harness = Harness::new("download-tools-local-alias-source");
    let hand = harness.install("paired");
    harness.bundled_tool(&hand, "opaque", "probe-rs");
    let cwd = harness.work.clone();
    // The captured package says `alt -> serial:0`; the document this request reads
    // says `alt -> serial:3` at 921600 and must decide alone, target name and
    // model unchanged and the package never rebuilt or recaptured.
    harness.write_document(product_document(
        fixture_command("probe-rs", &["--speed={baud_rate}", "--port={port}"]),
        false,
        vec![json!({"channel": "serial:0", "alias": "alt"})],
        Some("alt"),
    ));
    harness.rewrite_channels(json!([
        {"channel": "serial:0"},
        {"channel": "serial:3", "alias": "alt", "baud_rate": 921_600},
    ]));
    let stand_in = ControlStandIn::start_with_download(&harness.sandbox, successful_answers());

    let output = harness.download(&hand, &cwd, None, &["--device", HW_ID, "--json"]);
    let value = report(&output);
    assert_eq!(value["exit_code"], json!(0));
    assert_eq!(
        value["channel"],
        json!("serial:3"),
        "the local document's alias entry decides, not the captured package's"
    );
    assert_eq!(value["port"], json!(PORT));
    let record = tool_record_from_report(&value);
    assert_eq!(
        record["argv"],
        json!(["download-tool", "--speed=921600", format!("--port={PORT}")]),
        "the local entry's rate and the lent port are rendered"
    );
    let lend = stand_in
        .requests()
        .into_iter()
        .find(|request| request["method"] == json!(METHOD_CHANNEL_LEND))
        .expect("the borrow crosses the wire");
    let params = &lend["params"];
    assert_eq!(params["dut"], json!(HW_ID), "--device names the lent board");
    let carried = std::path::Path::new(
        params["cwd"]
            .as_str()
            .expect("the lend request carries the directory the command ran from"),
    );
    assert!(
        carried.is_absolute(),
        "a forwarded cwd is absolute: {carried:?}"
    );
    assert_eq!(
        std::fs::canonicalize(carried).expect("the carried directory exists"),
        std::fs::canonicalize(&cwd).expect("the child directory exists"),
        "the lend borrows from the directory the child runs in"
    );
    assert!(
        params.get("channels").is_none(),
        "an unconstrained lend omits the selector instead of sending null or []: {params:?}"
    );
    assert_eq!(
        sequence(&stand_in),
        [METHOD_CHANNEL_LEND, METHOD_CHANNEL_RELEASE],
        "no target hook is declared, so nothing else is requested"
    );
    assert_release_once(&stand_in);
    harness.checked_shutdown();
}

#[test]
fn a_no_uart_target_runs_power_hooks_around_an_swd_programmer_and_reports_nulls() {
    let harness = Harness::new("download-tools-no-uart-hooks");
    let hand = harness.install("paired");
    harness.bundled_tool(&hand, "opaque", "probe-rs");
    let cwd = harness.work.clone();
    harness.write_document(json!({
        "model": "fixture-board",
        "script": "actions.py",
        "channels": [],
        "download": {"targets": [{
            "name": TARGET,
            "command": fixture_command("probe-rs", &["--swd"]),
            "image": "firmware.elf",
            "pre_download": "power_on",
            "post_download": "power_off",
        }]},
    }));
    let stand_in = ControlStandIn::start_with_download(&harness.sandbox, successful_answers());

    let json_output = harness.download(&hand, &cwd, None, &["--json"]);
    let value = report(&json_output);
    assert_success_report_members(&value);
    assert_eq!(value["channel"], Value::Null);
    assert_eq!(value["port"], Value::Null);
    assert_eq!(value["exit_code"], json!(0));
    assert_eq!(value["pre_download"], json!("power_on"));
    assert_eq!(value["post_download"], json!("power_off"));
    let record = tool_record_from_report(&value);
    assert_eq!(record["argv"], json!(["download-tool", "--swd"]));
    assert_eq!(
        call_labels(&stand_in),
        [
            METHOD_CHANNEL_LEND.to_owned(),
            "device.run(power_on)".to_owned(),
            "device.run(power_off)".to_owned(),
            METHOD_CHANNEL_RELEASE.to_owned(),
        ],
        "the hooks run on the leased board and the programmer borrows no UART"
    );
    for request in stand_in
        .requests()
        .iter()
        .filter(|request| request["method"] == json!(METHOD_DEVICE_RUN))
    {
        assert_eq!(request["params"]["device"], json!(HW_ID));
    }

    let text_output = harness.download(&hand, &cwd, None, &[]);
    assert!(
        text_output.status.success(),
        "{}",
        String::from_utf8_lossy(&text_output.stderr)
    );
    let text = String::from_utf8_lossy(&text_output.stdout);
    assert!(
        text.contains("  channel: -\n"),
        "no UART renders a dash: {text}"
    );
    assert!(
        text.contains("  port: -\n"),
        "no port renders a dash: {text}"
    );
    assert!(text.contains("  exit_code: 0\n"), "{text}");
    assert_eq!(
        hook_functions(&stand_in),
        ["power_on", "power_off", "power_on", "power_off"]
    );
    assert_eq!(release_count(&stand_in), 2);
    harness.checked_shutdown();
}

#[test]
fn uart_placeholders_on_a_no_uart_document_are_refused_at_the_lend_before_any_grant() {
    let harness = Harness::new("download-tools-no-uart-placeholder");
    let hand = harness.install("paired");
    harness.bundled_tool(&hand, "opaque", "probe-rs");
    let cwd = harness.work.clone();
    harness.capture_default_package();
    let stand_in = ControlStandIn::start_with_download(&harness.sandbox, successful_answers());

    for placeholder in ["{port}", "{baud_rate}"] {
        harness.write_local_document(product_document(
            fixture_command("probe-rs", &[placeholder]),
            true,
            Vec::new(),
            None,
        ));
        let output = harness.download(&hand, &cwd, None, &["--json"]);
        let failure = error(&output, "config-invalid");
        let message = failure["message"].as_str().unwrap_or_default();
        let document = cwd.join(".hand").join("plugin.json");
        assert!(
            message.contains(&readable(&document)),
            "the refusal names the local document: {message}"
        );
        assert!(
            message.contains(TARGET),
            "the refusal names the target: {message}"
        );
        assert!(
            message.contains(placeholder),
            "the refusal names the refused placeholder: {message}"
        );
        assert!(
            hook_functions(&stand_in).is_empty(),
            "no hook runs before the refusal"
        );
    }
    assert_eq!(
        sequence(&stand_in),
        [METHOD_CHANNEL_LEND, METHOD_CHANNEL_LEND],
        "each request is refused while the document is loaded, before a lease is granted"
    );
    assert_eq!(release_count(&stand_in), 0, "no lease exists to release");
    harness.checked_shutdown();
}

#[test]
fn a_board_only_lend_with_a_missing_host_image_releases_once_before_hooks() {
    let harness = Harness::new("download-tools-board-image-missing");
    let hand = harness.install("paired");
    harness.bundled_tool(&hand, "opaque", "probe-rs");
    let cwd = harness.work.clone();
    harness.write_document(product_document(
        fixture_command("probe-rs", &["--swd"]),
        true,
        Vec::new(),
        None,
    ));
    let stand_in = ControlStandIn::start_with_download(&harness.sandbox, successful_answers());

    let output = harness.download_board_only(&hand, &cwd, None, &["--json", "absent-firmware.elf"]);
    let failure = error(&output, "config-invalid");
    let message = failure["message"].as_str().unwrap_or_default();
    assert!(
        message.contains("absent-firmware.elf"),
        "the image error is preserved: {message}"
    );
    assert!(
        hook_functions(&stand_in).is_empty(),
        "the image is settled before either hook"
    );
    assert_eq!(
        call_labels(&stand_in),
        [METHOD_CHANNEL_LEND, METHOD_CHANNEL_RELEASE],
        "the board-only lease is released after the image refusal"
    );
    assert_release_once(&stand_in);
    harness.checked_shutdown();
}

#[test]
fn a_board_document_needs_an_explicit_image_and_then_programs_with_it() {
    let harness = Harness::new("download-tools-board-image");
    let hand = harness.install("paired");
    harness.bundled_tool(&hand, "opaque", "probe-rs");
    let cwd = harness.work.clone();
    harness.write_document(product_document(
        fixture_command("probe-rs", &["--image={image}"]),
        true,
        Vec::new(),
        None,
    ));
    let stand_in = ControlStandIn::start_with_download(&harness.sandbox, successful_answers());

    let missing = harness.download_board_only(&hand, &cwd, None, &["--json"]);
    let failure = error(&missing, "config-invalid");
    let message = failure["message"].as_str().unwrap_or_default();
    assert!(
        message.contains("/product/plugin.pkg") && message.contains(TARGET),
        "the board package and target are named: {message}"
    );
    assert!(
        hook_functions(&stand_in).is_empty(),
        "no hook runs when the board's image cannot be resolved"
    );
    assert_eq!(
        call_labels(&stand_in),
        [METHOD_CHANNEL_LEND, METHOD_CHANNEL_RELEASE]
    );
    assert_release_once(&stand_in);

    let explicit =
        harness.download_board_only(&hand, &cwd, None, &["--json", ".hand/firmware.elf"]);
    let value = report(&explicit);
    let image = cwd.join(".hand").join("firmware.elf");
    assert_eq!(
        fs::canonicalize(value["image"].as_str().expect("reported image"))
            .expect("reported image exists"),
        fs::canonicalize(&image).expect("explicit image exists")
    );
    assert_eq!(value["exit_code"], json!(0));
    let record = tool_record_from_report(&value);
    let argv = record["argv"].as_array().expect("fixture argv");
    assert_eq!(argv[0], json!("download-tool"));
    let rendered = argv[1]
        .as_str()
        .expect("image argument")
        .strip_prefix("--image=")
        .expect("--image=");
    assert_eq!(
        fs::canonicalize(rendered).expect("rendered image exists"),
        fs::canonicalize(&image).expect("explicit image exists")
    );
    assert_eq!(
        call_labels(&stand_in),
        [
            METHOD_CHANNEL_LEND.to_owned(),
            METHOD_CHANNEL_RELEASE.to_owned(),
            METHOD_CHANNEL_LEND.to_owned(),
            "device.run(prepare)".to_owned(),
            "device.run(finish)".to_owned(),
            METHOD_CHANNEL_RELEASE.to_owned(),
        ]
    );
    assert_eq!(release_count(&stand_in), 2);
    harness.checked_shutdown();
}

#[test]
fn omitted_hooks_skip_even_when_the_script_defines_conventional_functions() {
    let harness = Harness::new("download-tools-explicit-hooks");
    let hand = harness.install("paired");
    harness.bundled_tool(&hand, "opaque", "probe-rs");
    let cwd = harness.work.clone();
    harness.write_document(product_document(
        fixture_command("probe-rs", &["--swd"]),
        false,
        Vec::new(),
        None,
    ));
    let stand_in = ControlStandIn::start_with_download(&harness.sandbox, successful_answers());

    for (label, output) in [
        ("local", harness.download(&hand, &cwd, None, &["--json"])),
        (
            "board",
            harness.download_board_only(&hand, &cwd, None, &["--json", ".hand/firmware.elf"]),
        ),
    ] {
        let value = report(&output);
        assert_eq!(value["pre_download"], Value::Null, "{label}");
        assert_eq!(value["post_download"], Value::Null, "{label}");
    }
    assert!(
        hook_functions(&stand_in).is_empty(),
        "an omitted hook never falls back to a script convention"
    );
    assert_eq!(
        sequence(&stand_in),
        [
            METHOD_CHANNEL_LEND,
            METHOD_CHANNEL_RELEASE,
            METHOD_CHANNEL_LEND,
            METHOD_CHANNEL_RELEASE,
        ]
    );
    assert_eq!(release_count(&stand_in), 2);
    harness.checked_shutdown();
}

#[test]
fn a_multi_target_document_runs_only_the_selected_targets_declared_hooks() {
    let harness = Harness::new("download-tools-multi-target-hooks");
    let hand = harness.install("paired");
    harness.bundled_tool(&hand, "opaque", "probe-rs");
    let cwd = harness.work.clone();
    let target = |name: &str, hook: &str| {
        json!({
            "name": name,
            "command": fixture_command("probe-rs", &["--swd"]),
            "image": "firmware.elf",
            "pre_download": hook,
        })
    };
    harness.write_document(json!({
        "model": "fixture-board",
        "script": "actions.py",
        "channels": [],
        "download": {"targets": [
            target("alpha", "alpha_on"),
            target("beta", "beta_on"),
            target("gamma", "shared_on"),
            target("delta", "shared_on"),
        ]},
    }));
    let stand_in = ControlStandIn::start_with_download(&harness.sandbox, successful_answers());

    let alpha = harness.download(&hand, &cwd, None, &["--json", "--target", "alpha"]);
    assert_eq!(report(&alpha)["pre_download"], json!("alpha_on"));
    let beta = harness.download(&hand, &cwd, None, &["--json", "--target", "beta"]);
    assert_eq!(report(&beta)["pre_download"], json!("beta_on"));
    let gamma = harness.download(&hand, &cwd, None, &["--json", "--target", "gamma"]);
    assert_eq!(report(&gamma)["pre_download"], json!("shared_on"));
    let delta = harness.download(&hand, &cwd, None, &["--json", "--target", "delta"]);
    assert_eq!(report(&delta)["pre_download"], json!("shared_on"));
    assert_eq!(
        hook_functions(&stand_in),
        ["alpha_on", "beta_on", "shared_on", "shared_on"],
        "only the selected target's declared name runs, including a shared one"
    );
    assert_eq!(release_count(&stand_in), 4);
    harness.checked_shutdown();
}
