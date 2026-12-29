mod common;

use std::path::{Path, PathBuf};

use common::{stderr_json, Sandbox};
use hand_daemon::paths::readable;
use serde_json::{json, Value};

type Check = (&'static str, fn(&str));

fn canonical_tree() -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../../openspec/fixtures/plugin-package/tree")
}

fn assert_same_document(reported: &Path, expected: &Path) {
    let resolve = |path: &Path| {
        std::fs::canonicalize(path)
            .unwrap_or_else(|error| panic!("cannot resolve {}: {error}", path.display()))
    };
    assert_eq!(
        resolve(reported),
        resolve(expected),
        "the report names the document that was checked"
    );
}

fn assert_same_script(reported: &str, expected: &Path) {
    let resolve = |path: &Path| {
        std::fs::canonicalize(path)
            .unwrap_or_else(|error| panic!("cannot resolve {}: {error}", path.display()))
    };
    assert_eq!(
        resolve(Path::new(reported)),
        resolve(expected),
        "the report names the script that was checked"
    );
}

fn text_document(stdout: &str) -> PathBuf {
    let line = stdout
        .lines()
        .find(|line| line.starts_with("  document: "))
        .unwrap_or_else(|| panic!("the text must carry a document line: {stdout:?}"));
    PathBuf::from(line.trim_start_matches("  document: "))
}

fn run_check(sandbox: &Sandbox, document: &Path, json_mode: bool) -> std::process::Output {
    let document = document.to_str().expect("a UTF-8 path");
    let mut args = vec!["plugin", "check", document];
    if json_mode {
        args.push("--json");
    }
    sandbox.run(&args)
}

/// A parent component keeps the meaning the filesystem gives it: crossing a
/// symlink must not make the check read a different document than the shell.
///
/// Windows symlinks need a privilege the test process may not hold, and a
/// different spelling of the same case; Unix is where `..` through a link is
/// assertable without one.
#[cfg(unix)]
#[test]
fn a_parent_component_across_a_symlink_is_not_rewritten() {
    let sandbox = Sandbox::new("plugin-check-symlink");
    let nested = sandbox.root().join("a").join("b");
    std::fs::create_dir_all(&nested).expect("a nested directory");
    std::fs::write(sandbox.root().join("a").join("actions.py"), "import time\n").expect("a script");
    std::fs::write(
        sandbox.root().join("a").join("plugin.json"),
        r#"{"model":"lock","script":"actions.py"}"#,
    )
    .expect("a document");
    std::os::unix::fs::symlink(&nested, sandbox.root().join("link")).expect("a symlink");

    let output = run_check(&sandbox, Path::new("link/../plugin.json"), true);
    assert_eq!(
        output.status.code(),
        Some(0),
        "the filesystem resolves `..` through the symlink: {}",
        String::from_utf8_lossy(&output.stderr)
    );
    let value: Value = serde_json::from_slice(&output.stdout).expect("one JSON object");
    assert_eq!(value["model"], json!("lock"));
    assert!(
        value["package"]["total_bytes"].as_u64().unwrap_or(0) > 0,
        "the document the filesystem names is the one that was checked: {value}"
    );
    sandbox.shutdown().expect("checked test cleanup");
}

/// The canonical fixture document reports the package the vector pins.
fn canonical_fixture_reports_its_package(case: &str) {
    let sandbox = Sandbox::new("plugin-check-canonical");
    let document = canonical_tree().join("plugin.json");
    let output = run_check(&sandbox, &document, true);

    assert_eq!(
        output.status.code(),
        Some(0),
        "{case}: plugin check failed: {}",
        String::from_utf8_lossy(&output.stderr)
    );
    let stdout = String::from_utf8_lossy(&output.stdout);
    assert_eq!(
        stdout.trim().lines().count(),
        1,
        "{case}: --json prints exactly one line: {stdout:?}"
    );
    let value: Value = serde_json::from_str(stdout.trim()).expect("one JSON object");

    let reported = PathBuf::from(value["document"].as_str().expect("a document path"));
    assert!(
        reported.is_absolute(),
        "{case}: the report names an absolute path"
    );
    assert!(
        !reported.to_string_lossy().contains(".."),
        "{case}: the report normalizes the document spelling: {reported:?}"
    );
    assert_same_document(&reported, &document);
    assert_eq!(value["model"], json!("lock"), "{case}: {value}");
    assert!(
        value["version"].is_null(),
        "{case}: the fixture carries no version"
    );
    assert_same_script(
        value["script"]["path"].as_str().expect("a script path"),
        &canonical_tree().join("actions.py"),
    );
    assert_eq!(value["script"]["bytes"], json!(87), "{case}: {value}");
    assert_eq!(value["script"]["outside"], json!(false), "{case}: {value}");
    assert_eq!(
        value["channels"],
        json!([{ "channel": "serial:0", "baud_rate": 921600 }]),
        "{case}: the declared entry is reported as declared"
    );

    assert_eq!(
        value["carriers"],
        json!([{
            "channel": "serial:4", "device": "board",
            "peripheral": "uart", "tx": 4, "rx": 5
        }]),
        "{case}: the declared board carrier is reported with its device members"
    );

    assert_eq!(
        value["package"]["total_bytes"],
        json!(395),
        "{case}: {value}"
    );
    assert_eq!(
        value["package"]["sections"],
        json!([
            { "type": 1, "name": "manifest", "offset": 52, "length": 210 },
            { "type": 2, "name": "script", "offset": 264, "length": 87 },
            { "type": 3, "name": "channels", "offset": 352, "length": 43 },
        ]),
        "{case}: the manifest is at offset 52, and the script and channel section follow it"
    );
    sandbox.shutdown().expect("checked test cleanup");
}

/// The default mode prints the same facts as indented text, not JSON.
fn the_default_mode_prints_the_same_facts_as_text(case: &str) {
    let sandbox = Sandbox::new("plugin-check-text");
    let document = canonical_tree().join("plugin.json");
    let output = run_check(&sandbox, &document, false);

    assert_eq!(
        output.status.code(),
        Some(0),
        "{case}: plugin check failed: {}",
        String::from_utf8_lossy(&output.stderr)
    );
    let stdout = String::from_utf8_lossy(&output.stdout);
    assert!(
        serde_json::from_str::<Value>(stdout.trim()).is_err(),
        "{case}: the default mode must not print JSON: {stdout:?}"
    );
    for expected in [
        "  model: lock".to_owned(),
        "  version: -".to_owned(),
        "  script.bytes: 87".to_owned(),
        "  script.outside: false".to_owned(),
        "  channel: channel=serial:0 baud_rate=921600".to_owned(),
        "  carrier: channel=serial:4 device=board peripheral=uart tx=4 rx=5".to_owned(),
        "  package.total_bytes: 395".to_owned(),
        "  package.section: type 1 name manifest offset 52 length 210".to_owned(),
        "  package.section: type 2 name script offset 264 length 87".to_owned(),
        "  package.section: type 3 name channels offset 352 length 43".to_owned(),
    ] {
        assert!(
            stdout.contains(&expected),
            "{case}: the text must carry `{expected}`: {stdout:?}"
        );
    }
    assert_same_document(&text_document(&stdout), &document);
    assert!(
        stdout.lines().all(|line| line.starts_with("  ")),
        "{case}: the default mode is indented text: {stdout:?}"
    );
    assert!(
        output.stderr.is_empty(),
        "{case}: a check warns about nothing: {}",
        String::from_utf8_lossy(&output.stderr)
    );
    sandbox.shutdown().expect("checked test cleanup");
}

/// A script outside the document's directory validates and is reported, not
/// refused, and a relative document is reported as an absolute path.
fn a_shared_script_is_reported_not_refused(case: &str) {
    let sandbox = Sandbox::new("plugin-check-shared-script");
    let plugin = sandbox.root().join("products").join("lock");
    std::fs::create_dir_all(&plugin).expect("a plugin directory");
    std::fs::create_dir_all(sandbox.root().join("shared")).expect("a shared directory");
    std::fs::write(
        sandbox.root().join("shared").join("actions.py"),
        "import time\n",
    )
    .expect("a shared script");
    std::fs::write(
        plugin.join("plugin.json"),
        concat!(
            r#"{"model":"lock","script":"../../shared/actions.py","#,
            r#""channels":[{"channel":"serial:0","baud_rate":921600,"alias":"front"}]}"#
        ),
    )
    .expect("a plugin document");

    let relative = Path::new("products/../products/lock/plugin.json");
    let output = run_check(&sandbox, relative, true);
    assert_eq!(
        output.status.code(),
        Some(0),
        "{case}: a shared script must not be refused: {}",
        String::from_utf8_lossy(&output.stderr)
    );
    let value: Value =
        serde_json::from_slice(&output.stdout).expect("one JSON object from a relative document");

    let reported = PathBuf::from(value["document"].as_str().expect("a document path"));
    assert_same_document(&reported, &plugin.join("plugin.json"));
    assert!(
        !reported.to_string_lossy().contains(".."),
        "{case}: the document path carries no parent component: {reported:?}"
    );
    assert_eq!(
        value["script"]["outside"],
        json!(true),
        "{case}: the shared script is reported as outside"
    );
    assert_same_script(
        value["script"]["path"].as_str().expect("a script path"),
        &sandbox.root().join("shared").join("actions.py"),
    );
    assert_eq!(
        value["channels"],
        json!([{ "channel": "serial:0", "alias": "front", "baud_rate": 921600 }]),
        "{case}: the declared alias and baud rate are reported"
    );

    let text = run_check(&sandbox, relative, false);
    assert_eq!(text.status.code(), Some(0), "{case}: the text mode");
    let text = String::from_utf8_lossy(&text.stdout);
    assert_same_document(&text_document(&text), &plugin.join("plugin.json"));
    assert!(
        text.contains("  channel: channel=serial:0 alias=front baud_rate=921600"),
        "{case}: the text mode reports the alias: {text:?}"
    );
    sandbox.shutdown().expect("checked test cleanup");
}

/// A valid `download` block changes no reported fact: both documents report the
/// same members, only the package's own byte counts differ because the manifest is
/// that document's own bytes, and the block itself appears in neither mode.
fn a_download_block_changes_no_reported_member(case: &str) {
    let sandbox = Sandbox::new("plugin-check-download-block");
    std::fs::write(sandbox.root().join("actions.py"), "import time\n").expect("a script");
    let plain = sandbox.root().join("plain.json");
    let carrying = sandbox.root().join("carrying.json");
    std::fs::write(
        &plain,
        json!({
            "model": "lock",
            "script": "actions.py",
            "channels": [{ "channel": "serial:0", "alias": "probe", "baud_rate": 921_600 }],
        })
        .to_string(),
    )
    .expect("a document without the block");
    std::fs::write(
        &carrying,
        json!({
            "model": "lock",
            "script": "actions.py",
            "channels": [{ "channel": "serial:0", "alias": "probe", "baud_rate": 921_600 }],
            "download": {
                "targets": [{
                    "name": "main",
                    "channel": "probe",
                    "command": ["flash-tool", "--port", "{port}", "{image}"],
                    "image": "fw/app.bin",
                    "pre_download": "prepare",
                    "post_download": "verify",
                }],
            },
        })
        .to_string(),
    )
    .expect("a document with the block");

    let without = run_check(&sandbox, &plain, true);
    let with = run_check(&sandbox, &carrying, true);
    for (name, output) in [("plain", &without), ("carrying", &with)] {
        assert_eq!(
            output.status.code(),
            Some(0),
            "{case}: {name}: a valid block changes no check: {}",
            String::from_utf8_lossy(&output.stderr)
        );
    }
    let without_value: Value = serde_json::from_slice(&without.stdout).expect("one JSON object");
    let with_value: Value = serde_json::from_slice(&with.stdout).expect("one JSON object");
    assert!(
        with_value.get("download").is_none(),
        "{case}: the block is a document setting, not a reported member: {with_value}"
    );

    let comparable = |value: &Value| {
        let mut value = value.clone();
        let object = value.as_object_mut().expect("one object");
        object.remove("document");
        let package = object
            .get_mut("package")
            .and_then(Value::as_object_mut)
            .expect("a package");
        package.remove("total_bytes");
        for section in package
            .get_mut("sections")
            .and_then(Value::as_array_mut)
            .expect("sections")
        {
            let section = section.as_object_mut().expect("a section");
            section.remove("offset");
            section.remove("length");
        }
        value
    };
    assert_eq!(
        comparable(&with_value),
        comparable(&without_value),
        "{case}: the two documents report the same members"
    );

    let without_text = run_check(&sandbox, &plain, false);
    let with_text = run_check(&sandbox, &carrying, false);
    for (name, output) in [("plain", &without_text), ("carrying", &with_text)] {
        assert_eq!(
            output.status.code(),
            Some(0),
            "{case}: {name}: the text mode validates too: {}",
            String::from_utf8_lossy(&output.stderr)
        );
    }
    let without_text = String::from_utf8_lossy(&without_text.stdout).into_owned();
    let with_text = String::from_utf8_lossy(&with_text.stdout).into_owned();
    for block_fact in [
        "flash-tool",
        "fw/app.bin",
        "pre_download",
        "post_download",
        "prepare",
        "verify",
    ] {
        assert!(
            !with_text.contains(block_fact),
            "{case}: the text mode reports no block member `{block_fact}`: {with_text:?}"
        );
    }
    let facts = |text: &str| -> Vec<String> {
        text.lines()
            .filter(|line| !line.starts_with("  document: ") && !line.starts_with("  package."))
            .map(str::to_owned)
            .collect()
    };
    assert_eq!(
        facts(&with_text),
        facts(&without_text),
        "{case}: the text mode reports the same members"
    );
    sandbox.shutdown().expect("checked test cleanup");
}

/// A valid `{tool_dir}` argument needs neither the tool nor the resource
/// installed, in both modes.
fn a_resource_template_needs_no_installed_tool(case: &str) {
    let sandbox = Sandbox::new("plugin-check-resource-template");
    std::fs::write(sandbox.root().join("actions.py"), "import time\n").expect("a script");
    assert!(
        !sandbox.root().join("tools").exists(),
        "{case}: no tool installation is present"
    );
    let document = sandbox.root().join("plugin.json");
    std::fs::write(
        &document,
        json!({
            "model": "lock",
            "script": "actions.py",
            "download": {
                "targets": [{
                    "name": "main",
                    "channel": "serial:0",
                    "command": [
                        "probe-rs",
                        "run",
                        "--chip-description-path",
                        "{tool_dir}/targets/chip.yaml",
                        "{image}",
                    ],
                    "image": "fw/app.bin",
                }],
            },
        })
        .to_string(),
    )
    .expect("a document naming a resource");

    let json_output = run_check(&sandbox, &document, true);
    assert_eq!(
        json_output.status.code(),
        Some(0),
        "{case}: a resource template validates offline: {}",
        String::from_utf8_lossy(&json_output.stderr)
    );
    let value: Value = serde_json::from_slice(&json_output.stdout).expect("one JSON object");
    assert_eq!(value["model"], json!("lock"), "{case}: {value}");
    assert!(
        value.get("download").is_none(),
        "{case}: the block stays a document setting: {value}"
    );
    let text_output = run_check(&sandbox, &document, false);
    assert_eq!(
        text_output.status.code(),
        Some(0),
        "{case}: the text mode validates too"
    );
    assert!(
        !sandbox.root().join("fw").exists(),
        "{case}: the check reads neither the image nor a resource"
    );
    sandbox.shutdown().expect("checked test cleanup");
}

/// A first element naming `{tool_dir}` fails the check in both modes.
fn a_resource_placeholder_cannot_name_the_program(case: &str) {
    let sandbox = Sandbox::new("plugin-check-resource-program");
    std::fs::write(sandbox.root().join("actions.py"), "import time\n").expect("a script");
    let document = sandbox.root().join("plugin.json");
    std::fs::write(
        &document,
        concat!(
            r#"{"model":"lock","script":"actions.py","download":{"targets":["#,
            r#"{"name":"main","channel":"serial:0","command":["{tool_dir}/probe-rs","run"]}]}}"#
        ),
    )
    .expect("a document whose program spells the placeholder");

    for (mode, json_mode) in [("--json", true), ("text", false)] {
        let output = run_check(&sandbox, &document, json_mode);
        assert_eq!(
            output.status.code(),
            Some(1),
            "{case} ({mode}): the placement must fail the check: {}",
            String::from_utf8_lossy(&output.stderr)
        );
        assert!(
            output.stdout.is_empty(),
            "{case} ({mode}): a failure prints nothing on stdout: {:?}",
            String::from_utf8_lossy(&output.stdout)
        );
        let error = stderr_json(&output);
        assert_eq!(
            error["kind"],
            json!("config-invalid"),
            "{case} ({mode}): {error}"
        );
        let message = error["message"].as_str().expect("a message");
        for named in [
            readable(&document),
            "main".to_owned(),
            "{tool_dir}".to_owned(),
        ] {
            assert!(
                message.contains(&named),
                "{case} ({mode}): the failure names `{named}`: {message}"
            );
        }
    }
    sandbox.shutdown().expect("checked test cleanup");
}

/// A repeated member fails as `config-invalid`, names the document and the
/// member, and prints nothing on stdout.
fn a_repeated_member_prints_no_payload(case: &str) {
    let sandbox = Sandbox::new("plugin-check-repeated-member");
    let document = sandbox.root().join("repeated.json");
    std::fs::write(
        &document,
        r#"{"model":"lock","model":"key","script":"actions.py"}"#,
    )
    .expect("a document with a repeated member");
    std::fs::write(sandbox.root().join("actions.py"), "import time\n").expect("a script");

    let output = run_check(&sandbox, &document, true);
    assert_eq!(
        output.status.code(),
        Some(1),
        "{case}: a repeated member fails: {output:?}"
    );
    assert!(
        output.stdout.is_empty(),
        "{case}: a failing document prints nothing on stdout: {:?}",
        String::from_utf8_lossy(&output.stdout)
    );

    let error = stderr_json(&output);
    assert_eq!(error["kind"], json!("config-invalid"), "{case}: {error}");
    let message = error["message"].as_str().expect("a message");
    assert!(
        message.contains(&readable(&document)),
        "{case}: the failure names the document: {message}"
    );
    assert!(
        message.contains("model"),
        "{case}: the failure names the repeated member: {message}"
    );
    sandbox.shutdown().expect("checked test cleanup");
}

/// A document whose two entries claim one alias fails the check in both modes
/// naming the document, the alias and both channels, and writes nothing.
fn a_repeated_alias_prints_no_payload(case: &str) {
    let sandbox = Sandbox::new("plugin-check-repeated-alias");
    std::fs::write(sandbox.root().join("actions.py"), "import time\n").expect("a script");
    let document = sandbox.root().join("repeated-alias.json");
    std::fs::write(
        &document,
        concat!(
            r#"{"model":"lock","script":"actions.py","channels":["#,
            r#"{"channel":"serial:0","alias":"burn"},"#,
            r#"{"channel":"serial:1","alias":"burn"}]}"#
        ),
    )
    .expect("a document with a repeated alias");

    a_refused_document_prints_no_payload(
        case,
        &sandbox,
        &document,
        &["burn", "serial:0", "serial:1", "configured more than once"],
    );
    sandbox.shutdown().expect("checked test cleanup");
}

/// A document whose entry declares an unusable alias — empty,
/// whitespace-bearing or locator-shaped — fails the check in both modes naming
/// the document, the alias and its channel, and writes nothing.
fn an_unusable_alias_prints_no_payload(case: &str) {
    for (shape, channel, alias, clause) in [
        (
            "an empty alias",
            "serial:0",
            "",
            "it must be non-empty and contain no ASCII whitespace",
        ),
        (
            "a whitespace-bearing alias",
            "serial:1",
            "a b",
            "it must be non-empty and contain no ASCII whitespace",
        ),
        (
            "a locator-shaped alias",
            "swd:0",
            "swd:9",
            "are reserved for canonical channels",
        ),
    ] {
        let sandbox = Sandbox::new("plugin-check-unusable-alias");
        std::fs::write(sandbox.root().join("actions.py"), "import time\n").expect("a script");
        let document = sandbox.root().join("unusable-alias.json");
        std::fs::write(
            &document,
            format!(
                r#"{{"model":"lock","script":"actions.py","channels":[{{"channel":"{channel}","alias":"{alias}"}}]}}"#
            ),
        )
        .expect("a document with an unusable alias");

        let mut named = vec![channel, clause];
        if !alias.is_empty() {
            named.push(alias);
        }
        a_refused_document_prints_no_payload(
            &format!("{case}: {shape}"),
            &sandbox,
            &document,
            &named,
        );
        sandbox.shutdown().expect("checked test cleanup");
    }
}

/// A refused document keeps the structured stderr contract in both modes and
/// leaves the sandbox exactly as it was: non-zero exit, `config-invalid`
/// naming the document and every fact the refusal carries, no stdout, and
/// nothing written.
fn a_refused_document_prints_no_payload(
    case: &str,
    sandbox: &Sandbox,
    document: &Path,
    named: &[&str],
) {
    let before = sandbox_tree(sandbox.root());
    for (mode, json_mode) in [("--json", true), ("text", false)] {
        let output = run_check(sandbox, document, json_mode);
        assert_eq!(
            output.status.code(),
            Some(1),
            "{case} ({mode}) must fail: {}",
            String::from_utf8_lossy(&output.stderr)
        );
        assert!(
            output.stdout.is_empty(),
            "{case} ({mode}) prints nothing on stdout: {:?}",
            String::from_utf8_lossy(&output.stdout)
        );
        let error = stderr_json(&output);
        assert_eq!(
            error["kind"],
            json!("config-invalid"),
            "{case} ({mode}): {error}"
        );
        let message = error["message"].as_str().expect("a message");
        assert!(
            message.contains(&readable(document)),
            "{case} ({mode}) names the document: {message}"
        );
        for fact in named {
            assert!(
                message.contains(fact),
                "{case} ({mode}) names `{fact}`: {message}"
            );
        }
        assert_eq!(
            sandbox_tree(sandbox.root()),
            before,
            "{case} ({mode}) writes nothing"
        );
    }
}

fn sandbox_tree(root: &Path) -> Vec<(String, Vec<u8>)> {
    fn walk(root: &Path, dir: &Path, out: &mut Vec<(String, Vec<u8>)>) {
        for entry in std::fs::read_dir(dir).expect("a readable directory") {
            let entry = entry.expect("a readable entry");
            let path = entry.path();
            if path.is_dir() {
                walk(root, &path, out);
            } else {
                let name = path
                    .strip_prefix(root)
                    .expect("a path inside the sandbox")
                    .to_string_lossy()
                    .into_owned();
                out.push((name, std::fs::read(&path).expect("a readable file")));
            }
        }
    }
    let mut tree = Vec::new();
    walk(root, root, &mut tree);
    tree.sort();
    tree
}

/// A `download` block without `targets` fails the check naming the document and
/// the member, in both modes, with nothing on stdout: the block has one shape, and
/// this is where that surfaces before a download runs.
fn a_download_block_without_targets_fails_the_check(case: &str) {
    let sandbox = Sandbox::new("plugin-check-no-targets");
    std::fs::write(sandbox.root().join("actions.py"), "import time\n").expect("a script");
    let document = sandbox.root().join("plugin.json");
    std::fs::write(
        &document,
        concat!(
            r#"{"model":"lock","script":"actions.py","download":"#,
            r#"{"channel":"serial:0","command":["prog"]}}"#
        ),
    )
    .expect("a document without targets");

    for (mode, json_mode) in [("--json", true), ("text", false)] {
        let output = run_check(&sandbox, &document, json_mode);
        assert_eq!(
            output.status.code(),
            Some(1),
            "{case} ({mode}): a block without targets must fail: {}",
            String::from_utf8_lossy(&output.stderr)
        );
        assert!(
            output.stdout.is_empty(),
            "{case} ({mode}): a failure prints nothing on stdout: {:?}",
            String::from_utf8_lossy(&output.stdout)
        );
        let error = stderr_json(&output);
        assert_eq!(
            error["kind"],
            json!("config-invalid"),
            "{case} ({mode}): {error}"
        );
        let message = error["message"].as_str().expect("a message");
        assert!(
            message.contains(&readable(&document)),
            "{case} ({mode}): the failure names the document: {message}"
        );
        assert!(
            message.contains("`targets`"),
            "{case} ({mode}): the failure names the missing member: {message}"
        );
    }
    sandbox.shutdown().expect("checked test cleanup");
}

#[cfg(unix)]
const ABSOLUTE_IMAGE_BLOCK: &str = r#"{"targets":[{"name":"main","channel":"serial:0","command":["prog"],"image":"/tmp/app.bin"}]}"#;

#[cfg(windows)]
const ABSOLUTE_IMAGE_BLOCK: &str = r#"{"targets":[{"name":"main","channel":"serial:0","command":["prog"],"image":"C:\\tmp\\app.bin"}]}"#;

fn a_broken_download_block_fails_both_modes(case: &str, block: &str) {
    let sandbox = Sandbox::new("plugin-check-broken-block");
    std::fs::write(sandbox.root().join("actions.py"), "import time\n").expect("a script");
    let name = case.replace(' ', "-");
    let document = sandbox.root().join(format!("{name}.json"));
    std::fs::write(
        &document,
        format!("{{\"model\":\"lock\",\"script\":\"actions.py\",\"download\":{block}}}"),
    )
    .expect("a document with a broken block");
    for (mode, json_mode) in [("--json", true), ("text", false)] {
        let output = run_check(&sandbox, &document, json_mode);
        assert_eq!(
            output.status.code(),
            Some(1),
            "{case} ({mode}) must fail: {}",
            String::from_utf8_lossy(&output.stderr)
        );
        assert!(
            output.stdout.is_empty(),
            "{case} ({mode}) prints nothing on stdout: {:?}",
            String::from_utf8_lossy(&output.stdout)
        );
        let error = stderr_json(&output);
        assert_eq!(
            error["kind"],
            json!("config-invalid"),
            "{case} ({mode}): {error}"
        );
        let message = error["message"].as_str().expect("a message");
        assert!(
            message.contains(&readable(&document)),
            "{case} ({mode}) names the document: {message}"
        );
        assert!(
            !message.contains("actions.py"),
            "{case} ({mode}) fails on the block rule, not on the script the document \
             names: {message}"
        );
    }
    sandbox.shutdown().expect("checked test cleanup");
}

/// Every successful check prints the same facts, in both modes, and none of them
/// starts a daemon.
#[test]
fn a_successful_check_reports_the_same_facts_in_both_modes() {
    let cases: [Check; 5] = [
        (
            "the canonical fixture",
            canonical_fixture_reports_its_package,
        ),
        (
            "the canonical fixture as text",
            the_default_mode_prints_the_same_facts_as_text,
        ),
        ("a shared script", a_shared_script_is_reported_not_refused),
        (
            "a valid download block",
            a_download_block_changes_no_reported_member,
        ),
        (
            "a resource template",
            a_resource_template_needs_no_installed_tool,
        ),
    ];
    for (case, check) in cases {
        check(case);
    }
}

/// Every refused document keeps the structured stderr contract and prints no
/// payload, whatever the reason the block or the document is refused for.
#[test]
fn every_refused_document_keeps_the_error_contract() {
    let cases: [Check; 5] = [
        ("a repeated member", a_repeated_member_prints_no_payload),
        ("a repeated alias", a_repeated_alias_prints_no_payload),
        ("an unusable alias", an_unusable_alias_prints_no_payload),
        (
            "a block without targets",
            a_download_block_without_targets_fails_the_check,
        ),
        (
            "a resource placeholder in the program",
            a_resource_placeholder_cannot_name_the_program,
        ),
    ];
    for (case, check) in cases {
        check(case);
    }

    let broken_blocks: [(&str, &str); 6] = [
        ("a block that is not an object", r#""prog""#),
        (
            "a block naming an undeclared channel",
            r#"{"targets":[{"name":"main","channel":"probe","command":["prog"]}]}"#,
        ),
        (
            "a target with an empty command",
            r#"{"targets":[{"name":"main","channel":"serial:0","command":[]}]}"#,
        ),
        ("a target with an absolute image path", ABSOLUTE_IMAGE_BLOCK),
        (
            "a target without a command",
            r#"{"targets":[{"name":"app","channel":"serial:0"}]}"#,
        ),
        (
            "a repeated target name",
            concat!(
                r#"{"targets":[{"name":"app","channel":"serial:0","command":["prog"]},"#,
                r#"{"name":"app","channel":"serial:1","command":["prog"]}]}"#
            ),
        ),
    ];
    for (case, block) in broken_blocks {
        a_broken_download_block_fails_both_modes(case, block);
    }
}
