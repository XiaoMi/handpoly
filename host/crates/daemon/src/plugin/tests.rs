use crate::test_support::case;
use std::path::PathBuf;

use hand_contracts::{CanonicalChannel, ErrorKind};
use serde_json::{json, Value};

use super::{
    resolve, validate_manifest, Plugin, Published, Resolved, SuccessEvidence, EVIDENCE_TAIL_BYTES,
    HAND_PID, HAND_VID,
};

struct Scratch {
    path: PathBuf,
}

impl Scratch {
    fn new(name: &str) -> Self {
        let path =
            std::env::temp_dir().join(format!("hand-plugin-test-{}-{name}", std::process::id()));
        let _ = std::fs::remove_dir_all(&path);
        std::fs::create_dir_all(&path).expect("a scratch directory");
        Self { path }
    }

    fn write(&self, name: &str, contents: &str) -> PathBuf {
        self.write_bytes(name, contents.as_bytes())
    }

    fn write_bytes(&self, name: &str, contents: &[u8]) -> PathBuf {
        let file = self.path.join(name);
        if let Some(parent) = file.parent() {
            std::fs::create_dir_all(parent).expect("a parent directory");
        }
        std::fs::write(&file, contents).expect("a plugin file");
        file
    }

    fn document(&self) -> PathBuf {
        self.path.join("plugin.json")
    }
}

impl Drop for Scratch {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.path);
    }
}

fn valid(name: &str, model: &str) -> (Scratch, PathBuf) {
    let scratch = Scratch::new(name);
    scratch.write("actions.py", "from machine import Pin\n");
    let document = scratch.write(
        "plugin.json",
        &format!(
            concat!(
                r#"{{"version":"0.1.0","model":"{}","script":"actions.py","#,
                r#""channels":[{{"channel":"serial:0","baud_rate":921600}}]}}"#
            ),
            model
        ),
    );
    (scratch, document)
}

/// A document declaring every implemented member loads, and the entries are
/// kept in document order.
fn plugin_document_valid_loads() {
    let (scratch, document) = valid("valid", "lock");
    let plugin = Plugin::load(&document).expect("a valid document loads");
    assert_eq!(plugin.model(), "lock");
    assert_eq!(plugin.version(), Some("0.1.0"));
    assert_eq!(plugin.document(), document);
    assert_eq!(plugin.script(), scratch.path.join("actions.py"));
    assert_eq!(plugin.channels().len(), 1);
    assert_eq!(plugin.channels()[0].channel, "serial:0");
    assert_eq!(plugin.channels()[0].baud_rate, Some(921_600));
}

/// A missing, empty or whitespace-bearing `model` fails by document name.
fn plugin_document_rejects_a_missing_or_malformed_model() {
    for (name, model) in [
        ("absent-model", None),
        ("empty-model", Some("")),
        ("spaced-model", Some("lock v1")),
    ] {
        let scratch = Scratch::new(name);
        scratch.write("actions.py", "import time\n");
        let document = match model {
            Some(model) => scratch.write(
                "plugin.json",
                &format!(r#"{{"model":"{model}","script":"actions.py"}}"#),
            ),
            None => scratch.write("plugin.json", r#"{"script":"actions.py"}"#),
        };
        let error = Plugin::load(&document).expect_err("an invalid model fails");
        assert_eq!(error.kind, ErrorKind::ConfigInvalid, "{error}");
        assert!(
            error.message.contains(&document.display().to_string()),
            "{name}: the failure names the document: {error}"
        );
        assert!(
            error.message.contains("model"),
            "{name}: the failure names the member: {error}"
        );
        if model.is_none() {
            assert!(
                error.message.contains("at line"),
                "{name}: a struct-level failure keeps serde's position: {error}"
            );
        }
    }
}

/// A member this change does not implement does not block the load.
fn plugin_document_ignores_an_unknown_targets_member() {
    let scratch = Scratch::new("unknown-member");
    scratch.write("actions.py", "import time\n");
    let document = scratch.write(
        "plugin.json",
        concat!(
            r#"{"model":"lock","script":"actions.py","targets":["front","back"],"#,
            r#""images":{"front":"lock.img"},"tool":"flash.py"}"#
        ),
    );
    let plugin = Plugin::load(&document).expect("unknown members are ignored");
    assert_eq!(plugin.model(), "lock");
    assert!(plugin.channels().is_empty());
}

/// A member the loader does not know inside a channel entry is ignored like
/// one at the document's own level.
fn plugin_document_ignores_an_unknown_channel_member() {
    let scratch = Scratch::new("unknown-channel-member");
    scratch.write("actions.py", "import time\n");
    let document = scratch.write(
        "plugin.json",
        concat!(
            r#"{"model":"lock","script":"actions.py","channels":["#,
            r#"{"channel":"serial:0","baud_rate":921600,"rts":true}]}"#
        ),
    );
    let plugin = Plugin::load(&document).expect("an unknown channel member is ignored");
    assert_eq!(plugin.channels().len(), 1);
    assert_eq!(plugin.channels()[0].baud_rate, Some(921_600));
}

/// Paths resolve against the document's directory, which is never the
/// working directory a command happened to execute in.
fn plugin_path_resolves_against_the_document() {
    let scratch = Scratch::new("resolution");
    let directory = scratch.path.join("products").join("lock");
    std::fs::create_dir_all(&directory).expect("a plugin directory");
    std::fs::write(directory.join("actions.py"), "import time\n").expect("a script");
    let document = directory.join("plugin.json");
    std::fs::write(&document, r#"{"model":"lock","script":"actions.py"}"#).expect("a document");

    let plugin = Plugin::load(&document).expect("a document elsewhere loads");
    assert_eq!(plugin.script(), directory.join("actions.py"));
    let working_directory = std::env::current_dir().expect("a working directory");
    assert_ne!(
        working_directory, directory,
        "the document's directory must not be the working directory for this to prove anything"
    );
}

/// A script that does not exist fails naming the document and the script.
fn plugin_path_rejects_a_missing_script() {
    let scratch = Scratch::new("missing-script");
    let document = scratch.write("plugin.json", r#"{"model":"lock","script":"actions.py"}"#);
    let error = Plugin::load(&document).expect_err("a missing script fails");
    assert_eq!(error.kind, ErrorKind::ConfigInvalid, "{error}");
    for file in [&document, &scratch.path.join("actions.py")] {
        assert!(
            error.message.contains(&file.display().to_string()),
            "the failure names {}: {error}",
            file.display()
        );
    }
}

/// A directory standing where the script should be is not a script.
fn plugin_path_rejects_a_script_that_is_not_a_regular_file() {
    let scratch = Scratch::new("script-directory");
    std::fs::create_dir(scratch.path.join("actions.py")).expect("a directory named like a script");
    let document = scratch.write("plugin.json", r#"{"model":"lock","script":"actions.py"}"#);
    let error = Plugin::load(&document).expect_err("a directory is not a script");
    assert_eq!(error.kind, ErrorKind::ConfigInvalid, "{error}");
    assert!(
        error.message.contains("regular file"),
        "the failure says what the path is not: {error}"
    );
    for file in [&document, &scratch.path.join("actions.py")] {
        assert!(
            error.message.contains(&file.display().to_string()),
            "the failure names {}: {error}",
            file.display()
        );
    }
}

/// A repeated member name anywhere in the document is refused, naming the
/// file and the name, instead of keeping the last value.
fn plugin_document_rejects_a_repeated_member_name() {
    for (name, contents, repeated) in [
        (
            "repeated-top-level",
            r#"{"model":"lock","model":"key","script":"actions.py"}"#,
            "model",
        ),
        (
            "repeated-channel-member",
            concat!(
                r#"{"model":"lock","script":"actions.py","channels":["#,
                r#"{"channel":"serial:0","baud_rate":9600,"baud_rate":921600}]}"#
            ),
            "baud_rate",
        ),
    ] {
        let scratch = Scratch::new(name);
        scratch.write("actions.py", "import time\n");
        let document = scratch.write("plugin.json", contents);
        let error = Plugin::load(&document).expect_err("a repeated member fails");
        assert_eq!(error.kind, ErrorKind::ConfigInvalid, "{name}: {error}");
        assert!(
            error.message.contains(&document.display().to_string()),
            "{name}: the failure names the document: {error}"
        );
        assert!(
            error.message.contains(repeated),
            "{name}: the failure names {repeated}: {error}"
        );
    }
}

/// The envelope is one JSON object: extra bytes, a BOM, invalid UTF-8 and a
/// non-object document each fail as `config-invalid` naming the file.
fn plugin_document_rejects_bytes_outside_one_json_object() {
    let cases: [(&str, &[u8], &str); 4] = [
        (
            "trailing-value",
            br#"{"model":"lock","script":"actions.py"} {}"#,
            "trailing",
        ),
        (
            "byte-order-mark",
            b"\xEF\xBB\xBF{\"model\":\"lock\",\"script\":\"actions.py\"}",
            "expected value",
        ),
        (
            "not-utf8",
            b"{\"model\":\"lock\",\"script\":\"actions.py\"}\xff",
            "UTF-8",
        ),
        (
            "not-an-object",
            br#"["lock"]"#,
            "the plugin document is one JSON object",
        ),
    ];
    for (name, contents, expected) in cases {
        let scratch = Scratch::new(name);
        scratch.write("actions.py", "import time\n");
        let document = scratch.write_bytes("plugin.json", contents);
        let error = Plugin::load(&document).expect_err("the envelope is refused");
        assert_eq!(error.kind, ErrorKind::ConfigInvalid, "{name}: {error}");
        assert!(
            error.message.contains(&document.display().to_string()),
            "{name}: the failure names the document: {error}"
        );
        assert!(
            error.message.contains(expected),
            "{name}: expected `{expected}`, got `{error}`"
        );
    }
}

/// An import a sibling file satisfies is rejected without running the script,
/// and the failure names the import.
fn plugin_script_rejects_a_sibling_import() {
    let scratch = Scratch::new("sibling-import");
    scratch.write("helpers.py", "def reset():\n    pass\n");
    let document = scratch.write("plugin.json", r#"{"model":"lock","script":"actions.py"}"#);
    scratch.write("actions.py", "import time\nfrom helpers import reset\n");
    let error = Plugin::load(&document).expect_err("a sibling import is not self-contained");
    assert_eq!(error.kind, ErrorKind::ConfigInvalid, "{error}");
    assert!(
        error.message.contains("from helpers import reset"),
        "the failure names the import: {error}"
    );
    assert!(
        error
            .message
            .contains(&scratch.path.join("helpers.py").display().to_string()),
        "the failure names the file that provides it: {error}"
    );

    let scratch = Scratch::new("sibling-package");
    scratch.write("helpers/__init__.py", "");
    scratch.write("plugin.json", r#"{"model":"lock","script":"actions.py"}"#);
    scratch.write("actions.py", "import helpers\n");
    let error = Plugin::load(&scratch.document()).expect_err("a sibling package is rejected");
    assert!(error.message.contains("import helpers"), "{error}");
}

/// Imports the host resolves outside the plugin directory validate.
fn plugin_script_accepts_host_imports() {
    let scratch = Scratch::new("host-imports");
    scratch.write("plugin.json", r#"{"model":"lock","script":"actions.py"}"#);
    scratch.write(
        "actions.py",
        concat!(
            "import time\n",
            "import os, sys\n",
            "from machine import Pin\n",
            "from time import sleep as pause\n",
            "# from helpers import reset is a comment, not an import\n",
            "VALUE = \"from helpers import reset\"\n"
        ),
    );
    Plugin::load(&scratch.document()).expect("host imports are not sibling imports");
}

/// A nested script is judged against its own directory, not the document's.
fn a_nested_script_is_checked_beside_itself() {
    let scratch = Scratch::new("nested-script");
    let bin = scratch.path.join("bin");
    std::fs::create_dir_all(&bin).expect("a script directory");
    std::fs::write(bin.join("helpers.py"), "def reset():\n    pass\n").expect("a sibling module");
    std::fs::write(bin.join("actions.py"), "from helpers import reset\n").expect("a script");
    let document = scratch.write(
        "plugin.json",
        r#"{"model":"lock","script":"bin/actions.py"}"#,
    );

    let error = Plugin::load(&document).expect_err("a nested sibling import is rejected");
    assert_eq!(error.kind, ErrorKind::ConfigInvalid, "{error}");
    assert!(
        error.message.contains("from helpers import reset"),
        "the failure names the import: {error}"
    );
    assert!(
        error
            .message
            .contains(&bin.join("helpers.py").display().to_string()),
        "the failure names the nested sibling: {error}"
    );
}

/// `script` is a path relative to the document, so an absolute one is refused.
fn an_absolute_script_is_refused() {
    let scratch = Scratch::new("absolute-script");
    let script = scratch.write("actions.py", "import time\n");
    let document = scratch.write(
        "plugin.json",
        &format!(r#"{{"model":"lock","script":"{}"}}"#, script.display()),
    );

    let error = Plugin::load(&document).expect_err("an absolute script is refused");
    assert_eq!(error.kind, ErrorKind::ConfigInvalid, "{error}");
    assert!(
        error.message.contains("absolute"),
        "the failure says what is wrong: {error}"
    );
    assert!(
        error.message.contains(&document.display().to_string()),
        "the failure names the document: {error}"
    );
}

/// An empty `version`, an unknown channel, a repeated channel and a `swd:0`
/// flow control the debug header cannot carry all fail by document name.
fn plugin_document_rejects_an_invalid_shape() {
    for (name, document_body, expected) in [
        (
            "empty-version",
            r#"{"version":"","model":"lock","script":"actions.py"}"#,
            "version",
        ),
        (
            "malformed-channel",
            r#"{"model":"lock","script":"actions.py","channels":[{"channel":"serial:00"}]}"#,
            "serial:00",
        ),
        (
            "repeated-channel",
            concat!(
                r#"{"model":"lock","script":"actions.py","channels":["#,
                r#"{"channel":"serial:0"},{"channel":"serial:0"}]}"#
            ),
            "more than once",
        ),
    ] {
        let scratch = Scratch::new(name);
        scratch.write("actions.py", "import time\n");
        let file = scratch.write("plugin.json", document_body);
        let error = Plugin::load(&file).expect_err("an invalid document fails");
        assert_eq!(error.kind, ErrorKind::ConfigInvalid, "{name}: {error}");
        assert!(
            error.message.contains(expected),
            "{name}: the failure names {expected}: {error}"
        );
        assert!(
            error.message.contains(&file.display().to_string()),
            "{name}: the failure names the document: {error}"
        );
    }
}

/// A document that is not there, or not JSON, fails by its own name.
fn plugin_document_rejects_an_unreadable_file() {
    let scratch = Scratch::new("unreadable");
    let missing = scratch.path.join("plugin.json");
    let error = Plugin::load(&missing).expect_err("a missing document fails");
    assert!(
        error.message.contains(&missing.display().to_string()),
        "{error}"
    );

    let broken = scratch.write("broken.json", "{ \"model\": ");
    let error = Plugin::load(&broken).expect_err("a broken document fails");
    assert_eq!(error.kind, ErrorKind::ConfigInvalid, "{error}");
    assert!(
        error.message.contains(&broken.display().to_string()),
        "{error}"
    );
}

fn download_block_document(name: &str, channels: Value, block: Value) -> (Scratch, PathBuf) {
    let scratch = Scratch::new(name);
    scratch.write("actions.py", "import time\n");
    let document = scratch.write(
        "plugin.json",
        &json!({
            "model": "lock",
            "script": "actions.py",
            "channels": channels,
            "download": block,
        })
        .to_string(),
    );
    (scratch, document)
}

fn target_document(name: &str, channels: Value, body: Value) -> (Scratch, PathBuf) {
    let Value::Object(members) = body else {
        panic!("a target body is one JSON object");
    };
    let mut target = serde_json::Map::new();
    target.insert("name".to_owned(), json!("main"));
    target.extend(members);
    download_block_document(
        name,
        channels,
        json!({ "targets": [Value::Object(target)] }),
    )
}

#[cfg(unix)]
const ABSOLUTE_IMAGE: &str = "/tmp/app.bin";

#[cfg(windows)]
const ABSOLUTE_IMAGE: &str = r"C:\tmp\app.bin";

fn download_refusal(name: &str, channels: Value, block: Value) -> String {
    let (_scratch, document) = download_block_document(name, channels, block);
    let error = Plugin::load(&document).expect_err("a broken download block is refused");
    assert_eq!(error.kind, ErrorKind::ConfigInvalid, "{name}: {error}");
    assert!(
        error.message.contains(&document.display().to_string()),
        "{name}: the failure names the document: {error}"
    );
    error.message
}

fn target_refusal(name: &str, channels: Value, body: Value) -> String {
    let (_scratch, document) = target_document(name, channels, body);
    let error = Plugin::load(&document).expect_err("a broken target is refused");
    assert_eq!(error.kind, ErrorKind::ConfigInvalid, "{name}: {error}");
    assert!(
        error.message.contains(&document.display().to_string()),
        "{name}: the failure names the document: {error}"
    );
    error.message
}

/// A document without the block carries no download settings.
fn plugin_download_absent_reports_none() {
    let (_scratch, document) = valid("download-absent", "lock");
    let plugin = Plugin::load(&document).expect("a document without a download block loads");
    assert!(plugin.download().is_none());
}

fn single_target(download: &super::Download) -> &super::Target {
    assert_eq!(download.targets.len(), 1, "one target is declared");
    &download.targets[0]
}

/// A full target reports every member, and the image resolves against the
/// document's directory even though the file does not exist.
fn plugin_download_full_block_reports_every_member() {
    let (scratch, document) = target_document(
        "download-full",
        json!([{ "channel": "serial:0", "alias": "probe", "baud_rate": 115_200 }]),
        json!({
            "channel": "probe",
            "command": ["esptool.py", "--port", "{port}", "write_flash", "0x0", "{image}"],
            "image": "../fw/app.bin",
            "pre_download": "prepare",
            "post_download": "_verify2",
        }),
    );
    let plugin = Plugin::load(&document).expect("a full target loads");
    let target = &plugin
        .download()
        .expect("the document carries a download block")
        .targets[0];
    assert_eq!(target.name, "main");
    assert_eq!(target.channel.as_deref(), Some("probe"));
    assert_eq!(
        target.command,
        vec![
            "esptool.py",
            "--port",
            "{port}",
            "write_flash",
            "0x0",
            "{image}"
        ]
    );
    assert_eq!(target.image, Some(scratch.path.join("../fw/app.bin")));
    assert_eq!(target.pre_download.as_deref(), Some("prepare"));
    assert_eq!(target.post_download.as_deref(), Some("_verify2"));
}

/// A minimum target reports its two required members and nothing else: a
/// target that names no channel uses no HAND UART, so `channel` is absent
/// rather than defaulted.
fn plugin_download_minimum_block_reports_two_members() {
    let (_scratch, document) = target_document(
        "download-minimum",
        json!([]),
        json!({ "command": ["prog"] }),
    );
    let plugin = Plugin::load(&document).expect("a minimum target loads");
    let target = single_target(plugin.download().expect("a download block"));
    assert_eq!(target.name, "main");
    assert_eq!(target.channel, None);
    assert_eq!(target.command, vec!["prog"]);
    assert!(target.image.is_none());
    assert!(target.pre_download.is_none());
    assert!(target.post_download.is_none());
}

/// A `download` member that is not an object fails by document name, and an
/// explicit `null` is a present non-object rather than an absence.
fn plugin_download_rejects_a_member_that_is_not_an_object() {
    for (name, block) in [
        ("download-string", json!("prog")),
        ("download-null", Value::Null),
        ("download-array", json!([{ "channel": "serial:0" }])),
        ("download-number", json!(2)),
    ] {
        let message = download_refusal(name, json!([]), block);
        assert!(
            message.contains("object"),
            "{name}: the failure says what is wrong: {message}"
        );
    }
}

/// A member this version does not implement inside a target validates and has
/// no effect.
fn plugin_download_ignores_an_unknown_member() {
    let (_scratch, document) = target_document(
        "download-unknown",
        json!([]),
        json!({
            "channel": "serial:0",
            "command": ["prog"],
            "transport": "usb",
            "timeout_ms": 5_000,
        }),
    );
    let plugin = Plugin::load(&document).expect("an unknown member inside a target is ignored");
    assert_eq!(
        single_target(plugin.download().expect("a download block"))
            .channel
            .as_deref(),
        Some("serial:0")
    );
}

/// A repeated member inside the block is the document's one-object rule, so it
/// fails naming the document and the name before any block rule runs.
fn plugin_download_rejects_a_repeated_member() {
    let scratch = Scratch::new("download-repeated");
    scratch.write("actions.py", "import time\n");
    let document = scratch.write(
        "plugin.json",
        concat!(
            r#"{"model":"lock","script":"actions.py","download":"#,
            r#"{"channel":"serial:0","channel":"serial:1","command":["prog"]}}"#
        ),
    );
    let error = Plugin::load(&document).expect_err("a repeated member fails");
    assert_eq!(error.kind, ErrorKind::ConfigInvalid, "{error}");
    assert!(
        error.message.contains(&document.display().to_string()),
        "the failure names the document: {error}"
    );
    assert!(
        error.message.contains("channel"),
        "the failure names the repeated member: {error}"
    );
}

/// A canonical channel validates without any `channels` entry; an alias this
/// document declares validates and is the channel the target names.
fn plugin_download_channel_is_canonical_or_a_declared_alias() {
    let (_scratch, document) = target_document(
        "download-canonical",
        json!([]),
        json!({ "channel": "serial:3", "command": ["prog"] }),
    );
    let plugin = Plugin::load(&document).expect("a canonical channel needs no entry");
    assert_eq!(
        single_target(plugin.download().expect("a block"))
            .channel
            .as_deref(),
        Some("serial:3")
    );

    let (_scratch, document) = target_document(
        "download-alias",
        json!([{ "channel": "serial:1", "alias": "probe" }]),
        json!({ "channel": "probe", "command": ["prog"] }),
    );
    let plugin = Plugin::load(&document).expect("a declared alias validates");
    assert_eq!(
        single_target(plugin.download().expect("a block"))
            .channel
            .as_deref(),
        Some("probe")
    );
}

/// A name no entry declares, and one two entries declare, both fail naming it.
fn plugin_download_rejects_an_undeclared_or_repeated_alias() {
    for (name, channels) in [
        (
            "download-undeclared-alias",
            json!([{ "channel": "serial:0", "alias": "front" }]),
        ),
        (
            "download-repeated-alias",
            json!([
                { "channel": "serial:0", "alias": "probe" },
                { "channel": "serial:1", "alias": "probe" },
            ]),
        ),
    ] {
        let message = target_refusal(
            name,
            channels,
            json!({ "channel": "probe", "command": ["prog"] }),
        );
        assert!(
            message.contains("probe"),
            "{name}: the failure names the channel: {message}"
        );
    }
}
/// A download target's `channel` refuses names that can never be aliases:
/// empty, whitespace, or reserved canonical shapes.
#[test]
fn plugin_download_rejects_a_name_that_is_not_a_usable_alias() {
    for (case, channel) in [
        ("download-empty-channel", ""),
        ("download-whitespace-channel", " "),
        ("download-reserved-serial-channel", "serial:00"),
        ("download-reserved-swd-channel", "swd:01"),
        ("download-overflow-serial-channel", "serial:65536"),
    ] {
        let message = target_refusal(
            case,
            json!([]),
            json!({ "channel": channel, "command": ["prog"] }),
        );
        assert!(
            message.contains("not a usable channel alias"),
            "{case}: the failure says the name is unusable: {message}"
        );
        assert!(
            message.contains(&format!("names `{channel}`")),
            "{case}: the failure names the channel: {message}"
        );
    }
}

/// A `channels` entry naming a well-formed locator beyond the default five
/// validates without error.
#[test]
fn plugin_channels_accepts_well_formed_locators_beyond_the_default_five() {
    let scratch = Scratch::new("channels-serial4");
    scratch.write("actions.py", "import time\n");
    let document = scratch.write(
        "plugin.json",
        concat!(
            r#"{"model":"lock","script":"actions.py","channels":["#,
            r#"{"channel":"serial:4","baud_rate":9600},"#,
            r#"{"channel":"serial:10","flow_control":"software"},"#,
            r#"{"channel":"swd:1","flow_control":"none"}]}"#
        ),
    );
    let plugin = Plugin::load(&document).expect("well-formed locators validate");
    assert_eq!(plugin.channels().len(), 3);
    assert_eq!(plugin.channels()[0].channel, "serial:4");
    assert_eq!(plugin.channels()[1].channel, "serial:10");
    assert_eq!(plugin.channels()[2].channel, "swd:1");
}

/// A `channels` entry naming a malformed locator fails as `config-invalid`
/// naming the document.
#[test]
fn plugin_channels_rejects_malformed_locators_naming_the_document() {
    for (name, bad) in [
        ("bad-serial-00", "serial:00"),
        ("bad-swd-01", "swd:01"),
        ("bad-serial-empty", "serial:"),
        ("bad-serial-65536", "serial:65536"),
    ] {
        let scratch = Scratch::new(name);
        scratch.write("actions.py", "import time\n");
        let document = scratch.write(
            "plugin.json",
            &format!(
                r#"{{"model":"lock","script":"actions.py","channels":[{{"channel":"{bad}"}}]}}"#
            ),
        );
        let error = Plugin::load(&document).expect_err("a malformed locator fails");
        assert_eq!(error.kind, ErrorKind::ConfigInvalid, "{name}: {error}");
        assert!(
            error.message.contains(&document.display().to_string()),
            "{name}: the failure names the document: {error}"
        );
        assert!(
            error.message.contains(bad),
            "{name}: the failure names the locator: {error}"
        );
    }
}

/// An alias naming the REPL fails at load with the REPL-specific text, naming
/// the alias and the document.
fn plugin_channels_refuse_an_alias_naming_the_repl() {
    let scratch = Scratch::new("channels-repl-alias");
    scratch.write("actions.py", "import time\n");
    let document = scratch.write(
        "plugin.json",
        concat!(
            r#"{"model":"lock","script":"actions.py","channels":["#,
            r#"{"channel":"serial:0","alias":"repl:0"}]}"#
        ),
    );
    let error = Plugin::load(&document).expect_err("an alias naming the REPL is refused");
    assert_eq!(error.kind, ErrorKind::ConfigInvalid, "{error}");
    assert!(
        error.message.contains(&document.display().to_string()),
        "the failure names the document: {error}"
    );
    assert!(
        error.message.contains("repl:0") && error.message.contains("may not rename it"),
        "the failure carries the REPL text naming the alias: {error}"
    );
}

/// An unusable alias — empty, whitespace-bearing or locator-shaped — fails at
/// load naming the alias, its channel and the document.
fn plugin_channels_refuse_an_unusable_alias() {
    for (name, channel, alias, clause) in [
        (
            "empty",
            "serial:0",
            "",
            "it must be non-empty and contain no ASCII whitespace",
        ),
        (
            "whitespace",
            "serial:1",
            "a b",
            "it must be non-empty and contain no ASCII whitespace",
        ),
        (
            "reserved-serial",
            "serial:2",
            "serial:1",
            "are reserved for canonical channels",
        ),
        (
            "reserved-swd",
            "swd:0",
            "swd:01",
            "are reserved for canonical channels",
        ),
        (
            "reserved-swd-locator",
            "serial:3",
            "swd:1",
            "are reserved for canonical channels",
        ),
    ] {
        let scratch = Scratch::new(&format!("channels-unusable-{name}"));
        scratch.write("actions.py", "import time\n");
        let document = scratch.write(
            "plugin.json",
            &format!(
                r#"{{"model":"lock","script":"actions.py","channels":[{{"channel":"{channel}","alias":"{alias}"}}]}}"#
            ),
        );
        let error = Plugin::load(&document).expect_err("an unusable alias fails");
        assert_eq!(error.kind, ErrorKind::ConfigInvalid, "{name}: {error}");
        assert!(
            error.message.contains(&document.display().to_string()),
            "{name}: the failure names the document: {error}"
        );
        assert!(
            error.message.contains(clause),
            "{name}: the failure carries the usability text: {error}"
        );
        assert!(
            error.message.contains(&format!("on {channel}")),
            "{name}: the failure names the channel: {error}"
        );
        if !alias.is_empty() {
            assert!(
                error.message.contains(&format!("`{alias}`")),
                "{name}: the failure names the alias: {error}"
            );
        }
    }
}

/// Two entries claiming one alias fail at load naming the alias, both
/// channels and the document.
fn plugin_channels_refuse_a_repeated_alias() {
    let scratch = Scratch::new("channels-repeated-alias");
    scratch.write("actions.py", "import time\n");
    let document = scratch.write(
        "plugin.json",
        concat!(
            r#"{"model":"lock","script":"actions.py","channels":["#,
            r#"{"channel":"serial:0","alias":"burn"},"#,
            r#"{"channel":"serial:1","alias":"burn"}]}"#
        ),
    );
    let error = Plugin::load(&document).expect_err("a repeated alias fails");
    assert_eq!(error.kind, ErrorKind::ConfigInvalid, "{error}");
    assert!(
        error.message.contains(&document.display().to_string()),
        "the failure names the document: {error}"
    );
    assert!(
        error.message.contains("configured more than once"),
        "the failure carries the duplicate text: {error}"
    );
    assert!(
        error.message.contains("`burn`"),
        "the failure names the alias: {error}"
    );
    assert!(
        error.message.contains("serial:0") && error.message.contains("serial:1"),
        "the failure names both channels: {error}"
    );
}

/// An ordinary alias on `swd:0` still merges and resolves through
/// `settings_for`.
fn plugin_channels_keep_an_ordinary_alias_on_swd0() {
    let scratch = Scratch::new("channels-swd0-alias");
    let document = scratch.write(
        "plugin.json",
        concat!(
            r#"{"model":"lock","script":"actions.py","channels":["#,
            r#"{"channel":"swd:0","alias":"burn"}]}"#
        ),
    );
    let text = std::fs::read_to_string(&document).expect("the manifest text");
    let manifest = validate_manifest(&document, &text).expect("an ordinary alias validates");
    let dut = crate::channel::config::settings_for(
        ["swd:0"].iter().map(|locator| {
            (
                CanonicalChannel::parse(locator).expect("a declared channel"),
                crate::channel::config::DeclaredChannel {
                    transport: hand_contracts::ChannelTransport::Uart,
                    firmware_driven: true,
                    stream: None,
                },
            )
        }),
        Some(&manifest),
    )
    .expect("a valid merge");
    assert_eq!(
        dut.resolve_alias("burn").map(|channel| channel.to_string()),
        Some("swd:0".to_owned())
    );
}

/// The loader judges every rule about an entry's alias at load: the REPL
/// spelling, usability and uniqueness, each as `config-invalid` naming the
/// document, while an ordinary alias keeps merging.
#[test]
fn plugin_channels_judge_an_entrys_alias_at_load() {
    case(
        "an alias naming the REPL",
        plugin_channels_refuse_an_alias_naming_the_repl,
    );
    case(
        "an unusable alias",
        plugin_channels_refuse_an_unusable_alias,
    );
    case("a repeated alias", plugin_channels_refuse_a_repeated_alias);
    case(
        "an ordinary alias on swd:0 resolves",
        plugin_channels_keep_an_ordinary_alias_on_swd0,
    );
}

/// A download target's `channel` accepts a well-formed locator the board
/// does not have, such as `serial:4`, without needing a `channels` entry.
#[test]
fn plugin_download_target_channel_accepts_serial4() {
    let (_scratch, document) = target_document(
        "download-serial4",
        json!([]),
        json!({ "channel": "serial:4", "command": ["prog", "{port}"] }),
    );
    let plugin = Plugin::load(&document).expect("serial:4 validates on a download target");
    assert_eq!(
        single_target(plugin.download().expect("a download block"))
            .channel
            .as_deref(),
        Some("serial:4")
    );
}

/// A download target's `channel` naming a malformed spelling (including
/// `serial:00`, `swd:01` or `serial:`) fails as `config-invalid` naming the
/// document.
#[test]
fn plugin_download_target_channel_rejects_malformed_spellings() {
    for (case, channel) in [
        ("target-serial-00", "serial:00"),
        ("target-swd-01", "swd:01"),
        ("target-serial-65536", "serial:65536"),
    ] {
        let message = target_refusal(
            case,
            json!([]),
            json!({ "channel": channel, "command": ["prog"] }),
        );
        assert!(
            message.contains("not a usable channel alias"),
            "{case}: the failure says the name is unusable: {message}"
        );
        assert!(
            message.contains(&format!("names `{channel}`")),
            "{case}: the failure names the channel: {message}"
        );
    }

    let message = target_refusal(
        "target-serial-empty",
        json!([]),
        json!({ "channel": "serial:", "command": ["prog"] }),
    );
    assert!(
        message.contains("serial:"),
        "the failure names serial:: {message}"
    );
}

/// A target whose `command` is not an array is refused naming that target, so
/// the author knows which element to fix.
fn plugin_download_rejects_a_command_that_is_not_an_array() {
    let message = target_refusal(
        "download-command-string",
        json!([]),
        json!({ "channel": "serial:0", "command": "prog" }),
    );
    assert!(message.contains("command"), "{message}");
    assert!(
        message.contains("`main`") && message.contains("invalid type: string"),
        "the failure is serde's and names the target: {message}"
    );
}

/// A target missing `command` is refused by that target's own rule, so the
/// message names the member rather than serde's expected type.
fn plugin_download_rejects_a_target_missing_a_command() {
    let message = target_refusal(
        "download-missing-command",
        json!([]),
        json!({ "channel": "serial:0" }),
    );
    assert!(message.contains("command"), "{message}");
    assert!(
        message.contains("declares no `command`"),
        "each target names a command: {message}"
    );
}

/// A target that names no channel is valid and uses no HAND UART, through the
/// loader's own local document, the cached manifest the daemon validates, and
/// the setup package `config::prepare` builds - the fenced path reads one of
/// those, never the caller's file.
fn plugin_download_accepts_a_no_uart_target() {
    let (scratch, document) = target_document(
        "download-no-uart",
        json!([]),
        json!({ "command": ["probe-rs", "run", "{image}"], "image": "app.bin" }),
    );
    let plugin = Plugin::load(&document).expect("a target without a channel loads");
    let target = single_target(plugin.download().expect("a download block"));
    assert_eq!(target.channel, None, "no channel is borrowed");
    assert_eq!(target.image, Some(scratch.path.join("app.bin")));

    let text = std::fs::read_to_string(&document).expect("the document text");
    let manifest = validate_manifest(&document, &text)
        .expect("the cached manifest accepts a target without a channel");
    assert_eq!(
        manifest.download.expect("a download block").targets[0].channel,
        None,
        "the package carries the absence, not an invented channel"
    );

    let prepared = crate::channel::config::prepare(&document)
        .expect("the setup package is built from a no-UART document");
    assert!(!prepared.package().is_empty(), "a setup package was built");
}

/// A present `channel` is a string: `null` and a number are refused by name,
/// because reading them as an absence would turn a request for a port into a
/// silent no-UART target.
fn plugin_download_rejects_a_channel_that_is_not_a_string() {
    for (name, channel) in [
        ("download-null-channel", Value::Null),
        ("download-number-channel", json!(1)),
        ("download-object-channel", json!({ "channel": "serial:0" })),
    ] {
        let message = target_refusal(
            name,
            json!([]),
            json!({ "channel": channel, "command": ["prog"] }),
        );
        assert!(
            message.contains("`channel`") && message.contains("not a string"),
            "{name}: the failure names the member and its type: {message}"
        );
        assert!(
            message.contains("`main`"),
            "{name}: the failure names the target: {message}"
        );
    }
}

/// A target that borrowed no UART has no port and no baud rate to render, so a
/// template naming one fails before it can become a literal argument, and the
/// refusal names the document, the target and the placeholder.
fn plugin_download_rejects_uart_placeholders_without_a_channel() {
    for (name, command) in [
        ("download-no-uart-port", json!(["prog", "{port}"])),
        (
            "download-no-uart-baud",
            json!(["prog", "--baud", "{baud_rate}"]),
        ),
        ("download-no-uart-port-program", json!(["prog{port}"])),
    ] {
        let (_scratch, document) =
            target_document(name, json!([]), json!({ "command": command.clone() }));
        let error = Plugin::load(&document).expect_err("a UART placeholder needs a channel");
        assert_eq!(error.kind, ErrorKind::ConfigInvalid, "{name}: {error}");
        assert!(
            error.message.contains(&document.display().to_string()),
            "{name}: the failure names the document: {error}"
        );
        assert!(
            error.message.contains("download target `main`"),
            "{name}: the failure names the target: {error}"
        );
        assert!(
            error.message.contains("{port}") || error.message.contains("{baud_rate}"),
            "{name}: the failure names the placeholder: {error}"
        );
        assert!(
            error.message.contains("no HAND UART"),
            "{name}: the failure says why: {error}"
        );
    }
}

/// The command must be a non-empty argv array whose first element names a
/// program; an absent command is the same refusal.
fn plugin_download_rejects_an_empty_command() {
    for (name, command) in [
        ("download-empty-command", json!([])),
        ("download-whitespace-program", json!([" ", "\t"])),
        ("download-empty-program", json!(["", "arg"])),
    ] {
        let message = target_refusal(
            name,
            json!([]),
            json!({ "channel": "serial:0", "command": command }),
        );
        assert!(message.contains("command"), "{name}: {message}");
    }
    let message = target_refusal(
        "download-absent-command",
        json!([]),
        json!({ "channel": "serial:0" }),
    );
    assert!(message.contains("command"), "{message}");
}

/// Only `port`, `baud_rate` and `image` are placeholders, and braces pair.
fn plugin_download_rejects_an_unknown_or_unpaired_placeholder() {
    for (name, element, named) in [
        ("download-baud-placeholder", "{baud}", "{baud}"),
        ("download-image-placeholder", "{Image}", "{Image}"),
        ("download-unclosed-placeholder", "{port", "{port"),
        ("download-stray-close", "port}", "port"),
        ("download-doubled-brace", "{{port}}", "never closes"),
    ] {
        let message = target_refusal(
            name,
            json!([]),
            json!({ "channel": "serial:0", "command": [element] }),
        );
        assert!(
            message.contains(named),
            "{name}: the failure names the offending text: {message}"
        );
    }
}

/// `{tool_dir}` is accepted after the program, refused in it, and
/// case-sensitive through the unknown-placeholder path.
fn plugin_download_places_tool_dir_after_the_program() {
    for (name, command) in [
        (
            "download-tool-dir-accepted",
            json!([
                "probe-rs",
                "run",
                "--chip-description-path",
                "{tool_dir}/targets/chip.yaml",
                "{image}"
            ]),
        ),
        (
            "download-tool-dir-mixed",
            json!([
                "prog",
                "{tool_dir}/a.yaml",
                "--port={port}",
                "{baud_rate}{tool_dir}",
                ""
            ]),
        ),
    ] {
        let (_scratch, document) = target_document(
            name,
            json!([]),
            json!({ "channel": "serial:0", "command": command.clone() }),
        );
        let plugin = Plugin::load(&document).expect("an argument placeholder is valid");
        let target = single_target(plugin.download().expect("a download block"));
        assert_eq!(json!(target.command), command, "{name}");
    }

    for (name, program) in [
        ("download-tool-dir-program", "{tool_dir}"),
        ("download-tool-dir-in-program", "prog{tool_dir}"),
        ("download-tool-dir-prefixed-program", "{tool_dir}/probe-rs"),
    ] {
        let message = target_refusal(
            name,
            json!([]),
            json!({ "channel": "serial:0", "command": [program, "arg"] }),
        );
        assert!(
            message.contains("`{tool_dir}`"),
            "{name}: the failure names the placeholder: {message}"
        );
        assert!(
            message.contains("`main`") && message.contains("first element"),
            "{name}: the failure names the target and the placement rule: {message}"
        );
    }

    for (name, argument) in [
        ("download-tool-dir-case", "{Tool_dir}"),
        ("download-tool-dir-camel-case", "{toolDir}"),
    ] {
        let message = target_refusal(
            name,
            json!([]),
            json!({ "channel": "serial:0", "command": ["prog", argument] }),
        );
        assert!(
            message.contains(argument),
            "{name}: the failure names the spelling: {message}"
        );
        assert!(
            message.contains("not one of"),
            "{name}: an unknown name keeps its own refusal: {message}"
        );
    }
}

/// An empty argument after the first is legitimate, so `["prog", ""]` loads.
fn plugin_download_accepts_an_empty_later_argument() {
    let (_scratch, document) = target_document(
        "download-empty-argument",
        json!([]),
        json!({ "channel": "serial:0", "command": ["prog", ""] }),
    );
    let plugin = Plugin::load(&document).expect("an empty later argument is legitimate");
    assert_eq!(
        single_target(plugin.download().expect("a block")).command,
        vec!["prog", ""]
    );
}

/// The image is a non-empty relative path; the loader resolves it and never
/// reads it.
fn plugin_download_rejects_an_empty_or_absolute_image() {
    for (name, image, named) in [
        ("download-absolute-image", ABSOLUTE_IMAGE, ABSOLUTE_IMAGE),
        ("download-empty-image", "", "image"),
        ("download-whitespace-image", "  ", "image"),
    ] {
        let message = target_refusal(
            name,
            json!([]),
            json!({ "channel": "serial:0", "command": ["prog"], "image": image }),
        );
        assert!(
            message.contains(named),
            "{name}: the failure names the image: {message}"
        );
    }
}

/// Hooks are screened by identifier shape.
fn plugin_download_rejects_a_hook_that_is_not_an_identifier() {
    for (name, hook) in [
        ("download-digit-hook", "2prepare"),
        ("download-spaced-hook", "pre download"),
    ] {
        let message = target_refusal(
            name,
            json!([]),
            json!({
                "channel": "serial:0",
                "command": ["prog"],
                "pre_download": hook,
            }),
        );
        assert!(
            message.contains("pre_download"),
            "{name}: the failure names the member: {message}"
        );
    }
    let message = target_refusal(
        "download-empty-hook",
        json!([]),
        json!({ "channel": "serial:0", "command": ["prog"], "post_download": "" }),
    );
    assert!(message.contains("post_download"), "{message}");
}

/// A hook the script does not define still validates: resolving it belongs to
/// the command that runs it, not to the document.
fn plugin_download_accepts_a_hook_the_script_does_not_define() {
    let (_scratch, document) = target_document(
        "download-unknown-hook",
        json!([]),
        json!({
            "channel": "serial:0",
            "command": ["prog"],
            "pre_download": "prepare",
            "post_download": "verify",
        }),
    );
    let plugin = Plugin::load(&document).expect("an unresolved hook is not a document failure");
    let target = single_target(plugin.download().expect("a block"));
    assert_eq!(target.name, "main");
    assert_eq!(target.pre_download.as_deref(), Some("prepare"));
    assert_eq!(target.post_download.as_deref(), Some("verify"));
}

/// A block that declares no `targets` is refused naming the member, whatever
/// else it carries: the shape is required, not one option beside others.
fn plugin_download_rejects_a_block_without_targets() {
    for (name, block) in [
        ("download-no-targets", json!({})),
        ("download-no-targets-unknown", json!({ "transport": "usb" })),
    ] {
        let message = download_refusal(name, json!([]), block);
        assert!(message.contains("`targets`"), "{name}: {message}");
    }
}

/// The member names the deleted shape used are ordinary unknown members now,
/// so a block that declares only them fails for the one reason that remains:
/// it declares no `targets`.
fn plugin_download_rejects_a_block_that_declares_only_the_old_members() {
    let message = download_refusal(
        "download-only-old-members",
        json!([]),
        json!({
            "channel": "serial:0",
            "command": ["prog"],
            "image": "app.bin",
            "pre_download": "prepare",
            "post_download": "verify",
        }),
    );
    assert!(message.contains("declares no `targets`"), "{message}");
}

/// A block-level member this version does not implement is ignored beside
/// `targets`, including every name the deleted shape used.
fn plugin_download_ignores_a_block_level_member_beside_targets() {
    let (_scratch, document) = download_block_document(
        "download-targets-beside-members",
        json!([]),
        json!({
            "targets": [
                { "name": "app", "channel": "serial:2", "command": ["prog"] },
            ],
            "channel": "serial:0",
            "command": ["ignored"],
            "image": "ignored.bin",
            "pre_download": "ignored_pre",
            "post_download": "ignored_post",
            "transport": "usb",
        }),
    );
    let plugin = Plugin::load(&document).expect("block-level members beside targets are ignored");
    let targets = &plugin.download().expect("a download block").targets;
    assert_eq!(targets.len(), 1);
    assert_eq!(targets[0].channel.as_deref(), Some("serial:2"));
    assert_eq!(targets[0].command, vec!["prog"]);
    assert!(
        targets[0].image.is_none()
            && targets[0].pre_download.is_none()
            && targets[0].post_download.is_none(),
        "nothing is inherited from the block's own level"
    );
}

/// An empty `targets`, a string, an object and an explicit `null` are all
/// refused naming the member, not serde's expected type.
fn plugin_download_rejects_a_targets_member_that_is_not_a_non_empty_array() {
    for (name, targets) in [
        ("download-targets-empty", json!([])),
        ("download-targets-string", json!("app")),
        (
            "download-targets-object",
            json!({ "app": { "channel": "serial:0" } }),
        ),
        ("download-targets-null", Value::Null),
    ] {
        let message = download_refusal(name, json!([]), json!({ "targets": targets }));
        assert!(message.contains("`targets`"), "{name}: {message}");
    }
}

/// An element that is not an object is refused by its index, because it has
/// no name to be called by.
fn plugin_download_rejects_a_target_that_is_not_an_object() {
    for (name, element) in [
        ("download-target-string", json!("app")),
        ("download-target-array", json!(["app"])),
        ("download-target-null", Value::Null),
    ] {
        let message = download_refusal(
            name,
            json!([]),
            json!({ "targets": [
                { "name": "boot", "channel": "serial:0", "command": ["prog"] },
                element,
            ] }),
        );
        assert!(
            message.contains("element 1"),
            "{name}: the failure names the index: {message}"
        );
    }
}

/// One target carries exactly what it declares, and the loader reports the
/// targets in declaration order.
fn plugin_download_targets_are_reported_in_declaration_order() {
    let (scratch, document) = download_block_document(
        "download-targets-order",
        json!([{ "channel": "serial:1", "alias": "probe" }]),
        json!({
            "targets": [
                { "name": "boot", "channel": "serial:0", "command": ["boot-prog", "{port}"] },
                {
                    "name": "app",
                    "channel": "probe",
                    "command": ["app-prog", "{image}"],
                    "image": "../fw/app.bin",
                    "pre_download": "prepare",
                    "post_download": "verify",
                },
            ],
        }),
    );
    let plugin = Plugin::load(&document).expect("a two-target block loads");
    let targets = &plugin.download().expect("a download block").targets;
    assert_eq!(targets.len(), 2, "both targets are reported");
    assert_eq!(targets[0].name, "boot");
    assert_eq!(targets[0].channel.as_deref(), Some("serial:0"));
    assert_eq!(targets[0].command, vec!["boot-prog", "{port}"]);
    assert!(
        targets[0].image.is_none()
            && targets[0].pre_download.is_none()
            && targets[0].post_download.is_none(),
        "a target inherits nothing from the block or from its sibling"
    );
    assert_eq!(targets[1].name, "app");
    assert_eq!(targets[1].channel.as_deref(), Some("probe"));
    assert_eq!(targets[1].command, vec!["app-prog", "{image}"]);
    assert_eq!(targets[1].image, Some(scratch.path.join("../fw/app.bin")));
    assert_eq!(targets[1].pre_download.as_deref(), Some("prepare"));
    assert_eq!(targets[1].post_download.as_deref(), Some("verify"));
}

/// A block that declares only `targets` loads, which is the one shape.
fn plugin_download_targets_alone_declare_the_downloads() {
    let (_scratch, document) = download_block_document(
        "download-targets-only",
        json!([]),
        json!({ "targets": [{ "name": "app", "channel": "serial:2", "command": ["prog"] }] }),
    );
    let plugin = Plugin::load(&document).expect("a targets-only block loads");
    let targets = &plugin.download().expect("a download block").targets;
    assert_eq!(targets.len(), 1);
    assert_eq!(targets[0].name, "app");
    assert_eq!(targets[0].channel.as_deref(), Some("serial:2"));
}

/// A name another target repeats is refused before any member rule, so the
/// author sees one name problem instead of a target that also looks broken.
fn plugin_download_targets_refuse_a_repeated_name() {
    let message = download_refusal(
        "download-targets-duplicate",
        json!([]),
        json!({ "targets": [
            { "name": "app", "channel": "serial:0", "command": ["prog"] },
            { "name": "app" },
        ] }),
    );
    assert!(message.contains("`app`"), "{message}");
    assert!(message.contains("repeat"), "{message}");
    assert!(
        !message.contains("channel"),
        "the name is judged before the second target's members: {message}"
    );
}

/// A member of the wrong type inside a named target is refused by that
/// target's name, because the failure was decided inside that element.
fn plugin_download_rejects_a_target_member_of_the_wrong_type_by_name() {
    let message = download_refusal(
        "download-target-command-type",
        json!([]),
        json!({ "targets": [
            { "name": "app", "channel": "serial:0", "command": "prog" },
        ] }),
    );
    assert!(
        message.contains("`app`"),
        "the failure names the target: {message}"
    );
    assert!(
        message.contains("not valid"),
        "the failure says what is wrong: {message}"
    );
}

/// A name that is empty, blank, spaced or not a string is refused naming
/// `name` and the element, because that target has no usable name.
fn plugin_download_rejects_a_malformed_target_name() {
    for (name, spelled) in [
        ("download-target-name-empty", json!("")),
        ("download-target-name-blank", json!(" ")),
        ("download-target-name-spaced", json!("boot loader")),
        ("download-target-name-number", json!(3)),
    ] {
        let message = download_refusal(
            name,
            json!([]),
            json!({ "targets": [
                { "name": spelled, "channel": "serial:0", "command": ["prog"] },
            ] }),
        );
        assert!(
            message.contains("`name`"),
            "{name}: the failure names the member: {message}"
        );
        assert!(
            message.contains("element 0"),
            "{name}: the failure names the element: {message}"
        );
    }
}

/// Names are matched exactly and case-sensitively, so `app` and `APP` are two
/// distinct targets.
fn plugin_download_target_names_are_case_sensitive() {
    let (_scratch, document) = download_block_document(
        "download-target-name-case",
        json!([]),
        json!({ "targets": [
            { "name": "app", "channel": "serial:0", "command": ["prog"] },
            { "name": "APP", "channel": "serial:1", "command": ["prog"] },
        ] }),
    );
    let plugin = Plugin::load(&document).expect("two names differing in case both validate");
    let targets = &plugin.download().expect("a download block").targets;
    assert_eq!(targets[0].name, "app");
    assert_eq!(targets[1].name, "APP");
}

/// A target name and a channel alias are separate namespaces, so a target may
/// be called like the alias its channel entry declares.
fn plugin_download_accepts_a_target_named_like_a_channel_alias() {
    let (_scratch, document) = download_block_document(
        "download-target-name-alias",
        json!([{ "channel": "serial:0", "alias": "probe" }]),
        json!({ "targets": [
            { "name": "probe", "channel": "probe", "command": ["prog"] },
        ] }),
    );
    let plugin = Plugin::load(&document).expect("a target may spell an alias");
    let target = &plugin.download().expect("a download block").targets[0];
    assert_eq!(target.name, "probe");
    assert_eq!(target.channel.as_deref(), Some("probe"));
}

/// A target missing `name`, `channel` or `command` is refused, naming the
/// target by its name when it has one and by its index otherwise.
/// A target's only mandatory members are `name` and `command`: an absent
/// `channel` is the no-UART target, so it is not a missing member.
fn plugin_download_rejects_a_target_missing_a_required_member() {
    for (name, target, member, label) in [
        (
            "download-target-missing-name",
            json!({ "channel": "serial:0", "command": ["prog"] }),
            "`name`",
            "element 0",
        ),
        (
            "download-target-missing-command",
            json!({ "name": "app", "channel": "serial:0" }),
            "`command`",
            "`app`",
        ),
    ] {
        let message = download_refusal(name, json!([]), json!({ "targets": [target] }));
        assert!(
            message.contains(member),
            "{name}: the failure names {member}: {message}"
        );
        assert!(
            message.contains(label),
            "{name}: the failure names the target by {label}: {message}"
        );
    }
}

/// A target's channel follows the block's own rule, and the refusal names the
/// target as well as the alias.
fn plugin_download_targets_follow_the_channel_rule() {
    let message = download_refusal(
        "download-target-undeclared-alias",
        json!([{ "channel": "serial:0", "alias": "front" }]),
        json!({ "targets": [
            { "name": "app", "channel": "probe", "command": ["prog"] },
        ] }),
    );
    assert!(message.contains("`probe`"), "{message}");
    assert!(message.contains("`app`"), "{message}");
}

/// A member this version does not implement inside a target is ignored, just
/// as one at the block's own level.
fn plugin_download_ignores_an_unknown_member_inside_a_target() {
    let (_scratch, document) = download_block_document(
        "download-target-unknown",
        json!([]),
        json!({ "targets": [{
            "name": "app",
            "channel": "serial:0",
            "command": ["prog"],
            "erase": true,
            "transport": "usb",
        }] }),
    );
    let plugin = Plugin::load(&document).expect("an unknown target member is ignored");
    let target = &plugin.download().expect("a download block").targets[0];
    assert_eq!(target.name, "app");
    assert_eq!(target.command, vec!["prog"]);
}

fn working_directory(name: &str, model: &str, script: &str) -> Scratch {
    let scratch = Scratch::new(name);
    scratch.write(".hand/actions.py", script);
    scratch.write(
        ".hand/plugin.json",
        &format!(r#"{{"model":"{model}","script":"actions.py"}}"#),
    );
    scratch
}

/// The four outcomes: no document resolves the board, a matching document is
/// the local answer, a broken one is refused naming it, and a differing
/// `model` is refused naming both models.
fn resolve_covers_the_four_outcomes() {
    let empty = Scratch::new("resolve-empty");
    assert!(
        matches!(
            resolve(
                &empty.path,
                &Published {
                    model: "lock".to_owned()
                }
            )
            .expect("an absence is not a failure"),
            Resolved::Board
        ),
        "no local document uses the board's package"
    );

    let matching = working_directory("resolve-matching", "lock", "print('local')\n");
    let resolved = resolve(
        &matching.path,
        &Published {
            model: "lock".to_owned(),
        },
    )
    .expect("a matching document resolves");
    let Resolved::Local(plugin) = resolved else {
        panic!("a matching document is the local answer: {resolved:?}")
    };
    assert_eq!(plugin.model(), "lock");
    assert_eq!(
        plugin.document(),
        matching.path.join(".hand").join("plugin.json")
    );
    assert_eq!(
        plugin.script(),
        matching.path.join(".hand").join("actions.py")
    );

    let broken = working_directory("resolve-broken", "lock", "print('x')\n");
    std::fs::write(
        broken.path.join(".hand").join("plugin.json"),
        r#"{"model":"lock","script":"actions.py","model":"other"}"#,
    )
    .expect("a broken document");
    let document = broken.path.join(".hand").join("plugin.json");
    let error = resolve(
        &broken.path,
        &Published {
            model: "lock".to_owned(),
        },
    )
    .expect_err("a broken document is refused");
    assert_eq!(error.kind, ErrorKind::ConfigInvalid, "{error}");
    assert!(
        error.message.contains(&document.display().to_string()),
        "the failure names the document: {error}"
    );

    let differing = working_directory("resolve-differing", "rearlock", "print('x')\n");
    let error = resolve(
        &differing.path,
        &Published {
            model: "lock".to_owned(),
        },
    )
    .expect_err("a differing model is refused");
    assert_eq!(error.kind, ErrorKind::ConfigInvalid, "{error}");
    assert!(
        error.message.contains(
            &differing
                .path
                .join(".hand")
                .join("plugin.json")
                .display()
                .to_string()
        ),
        "the failure names the document: {error}"
    );
    assert!(error.message.contains("rearlock"), "{error}");
    assert!(error.message.contains("lock"), "{error}");
}

/// A document for another model is refused even when the board holds a
/// script: the refusal never falls back to the board copy.
fn resolve_refuses_another_model_even_when_the_board_holds_a_script() {
    let differing = working_directory("resolve-no-fallback", "rearlock", "print('x')\n");
    let error = resolve(
        &differing.path,
        &Published {
            model: "lock".to_owned(),
        },
    )
    .expect_err("a differing model is refused, whatever the board holds");
    assert_eq!(error.kind, ErrorKind::ConfigInvalid, "{error}");
    assert!(error.message.contains("rearlock"), "{error}");
}

/// Two working directories resolve to two documents of their own: a request
/// sees only its own directory's document.
fn resolve_is_per_working_directory() {
    let first = working_directory("resolve-cwd-one", "lock", "print('one')\n");
    let second = working_directory("resolve-cwd-two", "lock", "print('two')\n");
    let published = Published {
        model: "lock".to_owned(),
    };
    let Resolved::Local(one) = resolve(&first.path, &published).expect("the first resolves") else {
        panic!("the first directory resolves its own document")
    };
    let Resolved::Local(two) = resolve(&second.path, &published).expect("the second resolves")
    else {
        panic!("the second directory resolves its own document")
    };
    assert_eq!(one.script(), first.path.join(".hand").join("actions.py"));
    assert_eq!(two.script(), second.path.join(".hand").join("actions.py"));
    assert_ne!(one.script(), two.script(), "two directories, two scripts");
}

/// The manifest rules are the loader's own, minus the two that need a host
/// file: a document whose script is not on disk validates here, because an
/// export holds the script's bytes rather than a file and the declaration is
/// reported unresolved rather than resolved against a directory.
#[test]
fn validate_manifest_needs_no_script_on_disk() {
    let scratch = Scratch::new("manifest-without-script");
    let document = scratch.write(
        "plugin.json",
        concat!(
            r#"{"version":"0.1.0","model":"lock","script":"bin/actions.py","#,
            r#""channels":[{"channel":"serial:0","baud_rate":921600}]}"#
        ),
    );
    assert!(
        !scratch.path.join("bin").join("actions.py").exists(),
        "the script must be absent for this to prove anything"
    );
    let text = std::fs::read_to_string(&document).expect("the manifest text");
    let manifest = validate_manifest(&document, &text).expect("a manifest needs no script");
    assert_eq!(manifest.model, "lock");
    assert_eq!(manifest.version.as_deref(), Some("0.1.0"));
    assert_eq!(
        manifest.script, "bin/actions.py",
        "the declaration itself, not a path joined to the document"
    );
    assert_eq!(manifest.channels.len(), 1);
    assert_eq!(manifest.channels[0].channel, "serial:0");
    assert!(manifest.download.is_none());
}

fn carriers_document(name: &str, channels: Value, carriers: Value) -> (Scratch, PathBuf) {
    let scratch = Scratch::new(name);
    scratch.write("actions.py", "import time\n");
    let document = scratch.write(
        "plugin.json",
        &json!({
            "model": "lock",
            "script": "actions.py",
            "channels": channels,
            "carriers": carriers,
        })
        .to_string(),
    );
    (scratch, document)
}

fn carrier_document(name: &str, body: Value) -> (Scratch, PathBuf) {
    let Value::Object(members) = body else {
        panic!("a carrier body is one JSON object");
    };
    let mut entry = serde_json::Map::new();
    entry.insert("channel".to_owned(), json!("serial:1"));
    entry.insert("device".to_owned(), json!("attached"));
    entry.insert("vid".to_owned(), json!(41_802));
    entry.insert("pid".to_owned(), json!(54_321));
    entry.insert("interface".to_owned(), json!(2));
    entry.extend(members);
    carriers_document(
        name,
        json!([{ "channel": "serial:0", "baud_rate": 921_600 }]),
        json!([Value::Object(entry)]),
    )
}

fn board_carrier_document(name: &str, body: Value) -> (Scratch, PathBuf) {
    let Value::Object(members) = body else {
        panic!("a carrier body is one JSON object");
    };
    let mut entry = serde_json::Map::new();
    entry.insert("channel".to_owned(), json!("serial:4"));
    entry.insert("device".to_owned(), json!("board"));
    entry.insert("peripheral".to_owned(), json!("uart"));
    entry.insert("tx".to_owned(), json!(4));
    entry.insert("rx".to_owned(), json!(5));
    entry.extend(members);
    carriers_document(
        name,
        json!([{ "channel": "serial:0", "baud_rate": 921_600 }]),
        json!([Value::Object(entry)]),
    )
}

fn carrier_refusal(name: &str, body: Value) -> String {
    let (_scratch, document) = carrier_document(name, body);
    let error = Plugin::load(&document).expect_err("a broken carrier is refused");
    assert_eq!(error.kind, ErrorKind::ConfigInvalid, "{name}: {error}");
    assert!(
        error.message.contains(&document.display().to_string()),
        "{name}: the failure names the document: {error}"
    );
    error.message
}

fn board_carrier_refusal(name: &str, body: Value) -> String {
    let (_scratch, document) = board_carrier_document(name, body);
    let error = Plugin::load(&document).expect_err("a broken carrier is refused");
    assert_eq!(error.kind, ErrorKind::ConfigInvalid, "{name}: {error}");
    assert!(
        error.message.contains(&document.display().to_string()),
        "{name}: the failure names the document: {error}"
    );
    error.message
}

/// A document that declares an attached device loads, and both public shapes
/// report the carrier: the loaded plugin and the manifest the document's bytes
/// judge, which a published package's manifest section is.
fn plugin_carriers_declare_an_attached_device() {
    let (_scratch, document) = carrier_document("carriers-valid", json!({ "serial": "alpha-01" }));
    let plugin = Plugin::load(&document).expect("a document with carriers loads");
    assert_eq!(plugin.carriers().len(), 1);
    assert_eq!(plugin.carriers()[0].channel, "serial:1");
    let crate::plugin::CarrierDevice::Attached {
        vid,
        pid,
        interface,
        serial,
    } = &plugin.carriers()[0].device
    else {
        panic!("an attached carrier names an attached device");
    };
    assert_eq!(*vid, 41_802);
    assert_eq!(*pid, 54_321);
    assert_eq!(*interface, 2);
    assert_eq!(serial.as_deref(), Some("alpha-01"));
    assert_eq!(plugin.channels()[0].baud_rate, Some(921_600));

    let text = std::fs::read_to_string(&document).expect("the document text");
    let manifest = validate_manifest(&document, &text).expect("a manifest needs no script");
    assert_eq!(manifest.carriers, plugin.carriers());

    let (_scratch, document) =
        carrier_document("carriers-board-vid-only", json!({ "vid": HAND_VID }));
    let plugin = Plugin::load(&document).expect("only the pair is the board's own");
    let crate::plugin::CarrierDevice::Attached { vid, .. } = &plugin.carriers()[0].device else {
        panic!("an attached carrier names an attached device");
    };
    assert_eq!(*vid, HAND_VID);
}

/// A document that declares a board peripheral loads, and both public shapes
/// report the carrier with its peripheral and its pins by role.
fn plugin_carriers_declare_a_board_peripheral() {
    let (_scratch, document) = board_carrier_document("carriers-board-valid", json!({}));
    let plugin = Plugin::load(&document).expect("a document with a board carrier loads");
    assert_eq!(plugin.carriers().len(), 1);
    assert_eq!(plugin.carriers()[0].channel, "serial:4");
    let crate::plugin::CarrierDevice::Board { peripheral, tx, rx } = &plugin.carriers()[0].device
    else {
        panic!("a board carrier names a board peripheral");
    };
    assert_eq!(*peripheral, crate::plugin::CarrierPeripheral::Uart);
    assert_eq!(peripheral.as_str(), "uart");
    assert_eq!(
        peripheral.transport(),
        hand_contracts::ChannelTransport::Uart
    );
    assert_eq!(*tx, 4);
    assert_eq!(*rx, 5);

    let text = std::fs::read_to_string(&document).expect("the document text");
    let manifest = validate_manifest(&document, &text).expect("a manifest needs no script");
    assert_eq!(manifest.carriers, plugin.carriers());
}

/// A document without the member declares no carrier.
fn plugin_carriers_absent_declare_none() {
    let (_scratch, document) = valid("carriers-absent", "lock");
    let plugin = Plugin::load(&document).expect("a document without carriers loads");
    assert!(plugin.carriers().is_empty());
}

/// A member a carrier entry does not define is refused, naming the file, the
/// entry and that member - on either kind, each refusing the other kind's
/// members.
fn plugin_carriers_refuse_an_unknown_member() {
    let message = carrier_refusal("carriers-unknown-member", json!({ "rts": true }));
    assert!(
        message.contains("carrier entry for `serial:1`"),
        "the failure names the entry: {message}"
    );
    assert!(
        message.contains("rts"),
        "the failure names the member: {message}"
    );

    let message = carrier_refusal(
        "carriers-attached-board-member",
        json!({ "peripheral": "uart" }),
    );
    assert!(
        message.contains("carrier entry for `serial:1`"),
        "the failure names the entry: {message}"
    );
    assert!(
        message.contains("unknown field `peripheral`"),
        "the failure names the member: {message}"
    );
    let message = board_carrier_refusal("carriers-board-attached-member", json!({ "vid": 41_802 }));
    assert!(
        message.contains("carrier entry for `serial:4`"),
        "the failure names the entry: {message}"
    );
    assert!(
        message.contains("unknown field `vid`"),
        "the failure names the member: {message}"
    );
}

/// A `kind` member names no member of this version: a document written for the
/// old shape fails naming the entry and `kind`.
fn plugin_carriers_refuse_the_old_kind_member() {
    let message = carrier_refusal("carriers-old-kind", json!({ "kind": "usb" }));
    assert!(
        message.contains("carrier entry for `serial:1`"),
        "the failure names the entry: {message}"
    );
    assert!(
        message.contains("unknown field `kind`"),
        "the failure names the member: {message}"
    );
}

/// A `carriers` member or entry of a shape this version does not define is
/// refused: a member that is not an array, an element that is not an object,
/// a member of the wrong type, a missing member, an interface that does not
/// fit and a missing `device`.
fn plugin_carriers_refuse_a_wrong_type() {
    for (name, carriers, expected) in [
        (
            "carriers-not-an-array",
            json!({ "channel": "serial:1" }),
            "the `carriers` member must be an array of carrier entries",
        ),
        (
            "carriers-null",
            Value::Null,
            "the `carriers` member must be an array of carrier entries",
        ),
        (
            "carrier-element-not-an-object",
            json!(["serial:1"]),
            "is not a JSON object",
        ),
        (
            "carrier-channel-not-a-string",
            json!([{ "channel": 1, "device": "attached", "vid": 1, "pid": 1, "interface": 0 }]),
            "invalid type",
        ),
        (
            "carrier-vid-not-a-number",
            json!([{ "channel": "serial:1", "device": "attached", "vid": "0xa34a", "pid": 54_321, "interface": 2 }]),
            "invalid type",
        ),
        (
            "carrier-missing-a-member",
            json!([{ "pid": 54_321, "device": "attached" }]),
            "missing field",
        ),
        (
            "carrier-interface-too-large",
            json!([{ "channel": "serial:1", "device": "attached", "vid": 41_802, "pid": 54_321, "interface": 256 }]),
            "invalid value",
        ),
        (
            "carrier-missing-a-device",
            json!([{ "channel": "serial:1", "vid": 41_802, "pid": 54_321, "interface": 2 }]),
            "declares no `device`",
        ),
    ] {
        let (_scratch, document) = carriers_document(name, json!([]), carriers);
        let error = Plugin::load(&document).expect_err("a malformed carriers member fails");
        assert_eq!(error.kind, ErrorKind::ConfigInvalid, "{name}: {error}");
        assert!(
            error.message.contains(expected),
            "{name}: the failure says {expected}: {error}"
        );
        assert!(
            error.message.contains(&document.display().to_string()),
            "{name}: the failure names the document: {error}"
        );
    }
}

/// A carrier naming a value that is not a channel locator is refused, naming
/// the file and that value - either kind.
fn plugin_carriers_refuse_a_value_that_is_not_a_locator() {
    let channel = "serial:00";
    let (_scratch, document) =
        carrier_document("carriers-not-a-locator", json!({ "channel": channel }));
    let error = Plugin::load(&document).expect_err("a carrier that is not a locator fails");
    assert_eq!(error.kind, ErrorKind::ConfigInvalid, "{error}");
    assert!(
        error.message.contains(channel),
        "the failure names the value: {error}"
    );
    assert!(
        error.message.contains("not a channel locator"),
        "the failure says what it is not: {error}"
    );
    assert!(
        error.message.contains(&document.display().to_string()),
        "the failure names the document: {error}"
    );

    let (_scratch, document) = board_carrier_document(
        "carriers-board-not-a-locator",
        json!({ "channel": channel }),
    );
    let error = Plugin::load(&document).expect_err("a carrier that is not a locator fails");
    let message = error.message;
    assert_eq!(error.kind, ErrorKind::ConfigInvalid, "{message}");
    assert!(
        message.contains("not a channel locator"),
        "the failure says what it is not: {message}"
    );
    assert!(
        message.contains(&document.display().to_string()),
        "the failure names the document: {message}"
    );
}

/// Two entries for one channel are refused, naming the file and that locator.
fn plugin_carriers_refuse_a_duplicated_channel() {
    let (_scratch, document) = carriers_document(
        "carriers-duplicate",
        json!([]),
        json!([
            { "channel": "serial:1", "device": "attached", "vid": 41_802, "pid": 54_321, "interface": 2 },
            { "channel": "serial:1", "device": "attached", "vid": 41_802, "pid": 54_321, "interface": 3 },
        ]),
    );
    let error = Plugin::load(&document).expect_err("two carriers for one channel fail");
    assert_eq!(error.kind, ErrorKind::ConfigInvalid, "{error}");
    assert!(
        error.message.contains("serial:1"),
        "the failure names the locator: {error}"
    );
    assert!(
        error.message.contains(&document.display().to_string()),
        "the failure names the document: {error}"
    );

    let (_scratch, document) = carriers_document(
        "carriers-board-duplicate-attached",
        json!([]),
        json!([
            { "channel": "serial:0", "device": "attached", "vid": 41_802, "pid": 54_321, "interface": 2 },
            { "channel": "serial:0", "device": "board", "peripheral": "uart", "tx": 4, "rx": 5 },
        ]),
    );
    let error = Plugin::load(&document).expect_err("two carriers for one channel fail");
    assert_eq!(error.kind, ErrorKind::ConfigInvalid, "{error}");
    assert!(
        error.message.contains("serial:0"),
        "the failure names the locator: {error}"
    );
}

/// A `device` value that is neither `attached` nor `board` is refused, naming
/// the file and that value.
fn plugin_carriers_refuse_a_device_that_is_not_a_kind() {
    let (_scratch, document) = carriers_document(
        "carriers-device-probe",
        json!([]),
        json!([{ "channel": "serial:1", "device": "probe", "vid": 41_802, "pid": 54_321, "interface": 2 }]),
    );
    let error = Plugin::load(&document).expect_err("a carrier of an unknown device fails");
    assert_eq!(error.kind, ErrorKind::ConfigInvalid, "{error}");
    assert!(
        error.message.contains("probe"),
        "the failure names the value: {error}"
    );
    assert!(
        error.message.contains(&document.display().to_string()),
        "the failure names the document: {error}"
    );
}

/// A zero vendor or product id is refused, naming the file and that entry.
fn plugin_carriers_refuse_a_zero_identifier() {
    for (name, vid, pid) in [
        ("carriers-zero-vid", 0, 54_321),
        ("carriers-zero-pid", 41_802, 0),
    ] {
        let message = carrier_refusal(name, json!({ "vid": vid, "pid": pid }));
        assert!(
            message.contains("carrier entry for `serial:1`"),
            "the failure names the entry: {message}"
        );
        assert!(
            message.contains("zero USB vendor id"),
            "the failure names the rule: {message}"
        );
    }
}

/// The board's own USB identity is refused, naming the file and that entry.
fn plugin_carriers_refuse_the_board_identity() {
    let message = carrier_refusal(
        "carriers-board-identity",
        json!({ "vid": HAND_VID, "pid": HAND_PID }),
    );
    assert!(
        message.contains("carrier entry for `serial:1`"),
        "the failure names the entry: {message}"
    );
    assert!(
        message.contains(&format!("0x{HAND_VID:04x}:0x{HAND_PID:04x}")),
        "the failure names the identity: {message}"
    );
}

/// A serial that is not printable ASCII is refused, naming the file and that
/// entry, so a carrier's device stays matchable.
fn plugin_carriers_refuse_a_serial_that_is_not_printable_ascii() {
    let message = carrier_refusal(
        "carriers-non-printable-serial",
        json!({ "serial": "a\u{0007}b" }),
    );
    assert!(
        message.contains("carrier entry for `serial:1`"),
        "the failure names the entry: {message}"
    );
    assert!(
        message.contains("not printable ASCII"),
        "the failure names the rule: {message}"
    );
}

/// A `board` entry names one peripheral this version defines, exactly the pins
/// its roles define, and no member another kind defines.
fn plugin_carriers_judge_a_board_entry() {
    let message = board_carrier_refusal(
        "carriers-board-unknown-peripheral",
        json!({ "peripheral": "i2c" }),
    );
    assert!(
        message.contains("carrier entry for `serial:4`"),
        "the failure names the entry: {message}"
    );
    assert!(
        message.contains("peripheral"),
        "the failure names the member: {message}"
    );

    let message = board_carrier_refusal("carriers-board-extra-pin", json!({ "cs": 6 }));
    assert!(
        message.contains("carrier entry for `serial:4`"),
        "the failure names the entry: {message}"
    );
    assert!(
        message.contains("unknown field `cs`"),
        "the failure names the member: {message}"
    );

    let (_scratch, document) = board_carrier_document("carriers-board-missing-pin", json!({}));
    let text = std::fs::read_to_string(&document).expect("the document text");
    let without_rx = text.replace(r#""tx":4,"rx":5"#, r#""tx":4"#);
    assert_ne!(text, without_rx, "the pinned entry carries the rx pin");
    let document = _scratch.path.join("plugin.json");
    std::fs::write(&document, without_rx).expect("the document is rewritten");
    let error = Plugin::load(&document).expect_err("a carrier that omits a pin fails");
    assert_eq!(error.kind, ErrorKind::ConfigInvalid, "{error}");
    assert!(
        error.message.contains("missing field `rx`"),
        "the failure names the missing role: {error}"
    );

    for (name, pin) in [
        ("carriers-board-pin-high", json!({ "tx": 256 })),
        ("carriers-board-pin-negative", json!({ "tx": -1 })),
    ] {
        let message = board_carrier_refusal(name, pin);
        assert!(
            message.contains("carrier entry for `serial:4`"),
            "the failure names the entry: {message}"
        );
        assert!(
            message.contains("`tx`"),
            "the failure names the role: {message}"
        );
    }

    let message = board_carrier_refusal("carriers-board-interface", json!({ "interface": 6 }));
    assert!(
        message.contains("unknown field `interface`"),
        "the failure names the member: {message}"
    );

    let message = board_carrier_refusal("carriers-board-transport", json!({ "transport": "uart" }));
    assert!(
        message.contains("unknown field `transport`"),
        "the failure names the member: {message}"
    );
}

/// A `board` carrier's channel is judged at load, without a board attached: its
/// `channels` entry takes the peripheral's transport-member table and the
/// firmware-driven flow-control rule, and an entry that breaks one is refused
/// naming the document, the channel and the member.
fn plugin_carriers_judge_a_board_channel_entry_at_load() {
    let (_scratch, document) = board_carrier_document("carriers-board-flow", json!({}));
    let text = std::fs::read_to_string(&document).expect("the document text");
    let with_flow = text.replace(
        r#"{"channel":"serial:0","baud_rate":921600}"#,
        r#"{"channel":"serial:4","flow_control":"hardware"}"#,
    );
    assert_ne!(text, with_flow, "the pinned entry is the one replaced");
    let document = _scratch.path.join("plugin.json");
    std::fs::write(&document, with_flow).expect("the document is rewritten");
    let error = Plugin::load(&document).expect_err("a board UART with flow control fails");
    assert_eq!(error.kind, ErrorKind::ConfigInvalid, "{error}");
    assert!(
        error.message.contains("serial:4"),
        "the failure names the channel: {error}"
    );
    assert!(
        error.message.contains("flow_control"),
        "the failure names the member: {error}"
    );
    assert!(
        error.message.contains(&document.display().to_string()),
        "the failure names the document: {error}"
    );

    let (_scratch, document) = board_carrier_document("carriers-board-entry-valid", json!({}));
    let text = std::fs::read_to_string(&document).expect("the document text");
    let with_baud = text.replace(
        r#"{"channel":"serial:0","baud_rate":921600}"#,
        r#"{"channel":"serial:4","baud_rate":115200}"#,
    );
    assert_ne!(text, with_baud, "the pinned entry is the one replaced");
    let document = _scratch.path.join("plugin.json");
    std::fs::write(&document, with_baud).expect("the document is rewritten");
    let plugin = Plugin::load(&document).expect("a UART entry's members are its transport's");
    assert_eq!(plugin.carriers()[0].channel, "serial:4");
    assert_eq!(plugin.channels().len(), 1);
}

/// Unknown members outside `carriers` stay ignored beside a member that is
/// judged strictly, at the document's own level and inside a channel entry.
fn plugin_document_ignores_an_unknown_member_beside_carriers() {
    let scratch = Scratch::new("carriers-beside-unknown-members");
    scratch.write("actions.py", "import time\n");
    let document = scratch.write(
        "plugin.json",
        concat!(
            r#"{"model":"lock","script":"actions.py","targets":["front"],"#,
            r#""channels":[{"channel":"serial:0","baud_rate":921600,"rts":true}],"#,
            r#""carriers":[{"channel":"serial:1","device":"attached","vid":41802,"pid":54321,"interface":2}]}"#
        ),
    );
    let plugin = Plugin::load(&document).expect("unknown members elsewhere are ignored");
    assert_eq!(plugin.carriers().len(), 1);
    assert_eq!(plugin.channels()[0].baud_rate, Some(921_600));
}

/// A carrier is a declaration, not a setting: it contributes no serial
/// setting and no alias, to the channel it names and to one it alone names,
/// and the channel settings keep reading only `channels`.
fn plugin_carriers_declare_no_channel_setting() {
    let (_scratch, document) = carriers_document(
        "carriers-no-setting",
        json!([{ "channel": "serial:0", "alias": "probe", "baud_rate": 921_600 }]),
        json!([
            { "channel": "serial:0", "device": "attached", "vid": 41_802, "pid": 54_321, "interface": 0, "serial": "alpha-01" },
            { "channel": "serial:1", "device": "attached", "vid": 41_802, "pid": 54_321, "interface": 2 },
        ]),
    );
    let text = std::fs::read_to_string(&document).expect("the document text");
    let manifest = validate_manifest(&document, &text).expect("a manifest needs no script");
    let channels = crate::channel::config::settings_for(
        ["serial:0", "serial:1"].iter().map(|locator| {
            (
                CanonicalChannel::parse(locator).expect("a declared channel"),
                crate::channel::config::DeclaredChannel {
                    transport: hand_contracts::ChannelTransport::Uart,
                    firmware_driven: false,
                    stream: None,
                },
            )
        }),
        Some(&manifest),
    )
    .expect("the manifest's channel entries are valid");
    let serial0 = channels
        .settings(CanonicalChannel::parse("serial:0").expect("a declared channel"))
        .expect("serial:0 is declared");
    assert_eq!(
        serial0.alias.as_deref(),
        Some("probe"),
        "the alias is the channel entry's"
    );
    assert_eq!(
        serial0.serial.baud_rate, 921_600,
        "the baud rate is the channel entry's"
    );
    assert_eq!(
        serial0.serial.data_bits,
        crate::channel::config::SerialSettings::default().data_bits,
        "the carrier adds no serial setting"
    );
    let serial1 = channels
        .settings(CanonicalChannel::parse("serial:1").expect("a declared channel"))
        .expect("serial:1 is declared");
    assert_eq!(
        serial1.alias.as_deref(),
        None,
        "the carrier declares no alias"
    );
    assert_eq!(
        serial1.serial,
        crate::channel::config::SerialSettings::default(),
        "the carrier adds no serial setting"
    );
}

/// A valid document loads, and extension members this version does not
/// implement do not block it.
#[test]
fn plugin_document_loads_and_ignores_extension_members() {
    case("a valid document", plugin_document_valid_loads);
    case(
        "an unknown targets member",
        plugin_document_ignores_an_unknown_targets_member,
    );
    case(
        "an unknown channel member",
        plugin_document_ignores_an_unknown_channel_member,
    );
}

/// A missing, empty or whitespace-bearing `model` fails by document name.
#[test]
fn plugin_document_refuses_a_missing_or_malformed_model() {
    case(
        "a missing or malformed model",
        plugin_document_rejects_a_missing_or_malformed_model,
    );
}

/// The script path resolves against the document, and every script fault is
/// refused by name: missing, not a regular file, absolute, or judged from the
/// wrong directory.
#[test]
fn plugin_path_resolves_and_checks_the_script() {
    case(
        "the path resolves against the document",
        plugin_path_resolves_against_the_document,
    );
    case("a missing script", plugin_path_rejects_a_missing_script);
    case(
        "a script that is not a regular file",
        plugin_path_rejects_a_script_that_is_not_a_regular_file,
    );
    case("an absolute script", an_absolute_script_is_refused);
    case(
        "a nested script is checked beside itself",
        a_nested_script_is_checked_beside_itself,
    );
}

/// A member name that appears twice is refused by name rather than last-wins.
#[test]
fn plugin_document_refuses_a_repeated_member_name() {
    case(
        "a repeated member name",
        plugin_document_rejects_a_repeated_member_name,
    );
}

/// Bytes that are not one JSON object are refused as `config-invalid`.
#[test]
fn plugin_document_refuses_bytes_outside_one_json_object() {
    case(
        "bytes outside one object",
        plugin_document_rejects_bytes_outside_one_json_object,
    );
}

/// A script may import what the host resolves and may not import a sibling.
#[test]
fn plugin_script_screens_its_imports() {
    case("a sibling import", plugin_script_rejects_a_sibling_import);
    case("host imports", plugin_script_accepts_host_imports);
}

/// An invalid shape and an unreadable file both fail by document name.
#[test]
fn plugin_document_rejects_an_invalid_shape_or_unreadable_file() {
    case("an invalid shape", plugin_document_rejects_an_invalid_shape);
    case(
        "an unreadable file",
        plugin_document_rejects_an_unreadable_file,
    );
}

/// The download block reports exactly the members it declares, and every member
/// rule that guards the block's own shape.
#[test]
fn plugin_download_reports_the_present_members() {
    case(
        "an absent block reports none",
        plugin_download_absent_reports_none,
    );
    case(
        "a full block reports every member",
        plugin_download_full_block_reports_every_member,
    );
    case(
        "a minimum block reports two members",
        plugin_download_minimum_block_reports_two_members,
    );
    case(
        "an unknown member",
        plugin_download_ignores_an_unknown_member,
    );
    case(
        "a member that is not an object",
        plugin_download_rejects_a_member_that_is_not_an_object,
    );
    case(
        "a repeated member",
        plugin_download_rejects_a_repeated_member,
    );
}

/// A target's channel is a canonical name or a declared alias, and its name
/// follows the alias rule.
#[test]
fn plugin_download_resolves_the_channel_and_name() {
    case(
        "a canonical name or declared alias",
        plugin_download_channel_is_canonical_or_a_declared_alias,
    );
    case(
        "an undeclared or repeated alias",
        plugin_download_rejects_an_undeclared_or_repeated_alias,
    );
    case(
        "a target named like a channel alias",
        plugin_download_accepts_a_target_named_like_a_channel_alias,
    );
    case(
        "a target without a channel",
        plugin_download_accepts_a_no_uart_target,
    );
    case(
        "a channel that is not a string",
        plugin_download_rejects_a_channel_that_is_not_a_string,
    );
    case(
        "port placeholders without a channel",
        plugin_download_rejects_uart_placeholders_without_a_channel,
    );
}

/// Every rule a target's command obeys: array shape, required members, the
/// first argument, placeholders and the image path.
#[test]
fn plugin_download_checks_a_command() {
    case(
        "a command that is not an array",
        plugin_download_rejects_a_command_that_is_not_an_array,
    );
    case(
        "a target missing a command",
        plugin_download_rejects_a_target_missing_a_command,
    );
    case("an empty command", plugin_download_rejects_an_empty_command);
    case(
        "an unknown or unpaired placeholder",
        plugin_download_rejects_an_unknown_or_unpaired_placeholder,
    );
    case(
        "a resource placeholder after the program",
        plugin_download_places_tool_dir_after_the_program,
    );
    case(
        "an empty later argument",
        plugin_download_accepts_an_empty_later_argument,
    );
    case(
        "an empty or absolute image",
        plugin_download_rejects_an_empty_or_absolute_image,
    );
}

/// Hooks are screened by identifier shape, not by what the script defines.
#[test]
fn plugin_download_screens_hooks() {
    case(
        "a hook that is not an identifier",
        plugin_download_rejects_a_hook_that_is_not_an_identifier,
    );
    case(
        "a hook the script does not define",
        plugin_download_accepts_a_hook_the_script_does_not_define,
    );
}

/// `targets` is the one shape: required, non-empty, and the only member the
/// block needs.
#[test]
fn plugin_download_requires_targets() {
    case(
        "a block without targets",
        plugin_download_rejects_a_block_without_targets,
    );
    case(
        "a block declaring only the old members",
        plugin_download_rejects_a_block_that_declares_only_the_old_members,
    );
    case(
        "a block-level member beside targets",
        plugin_download_ignores_a_block_level_member_beside_targets,
    );
    case(
        "targets that are not a non-empty array",
        plugin_download_rejects_a_targets_member_that_is_not_a_non_empty_array,
    );
    case(
        "a target that is not an object",
        plugin_download_rejects_a_target_that_is_not_an_object,
    );
    case(
        "targets alone declare the downloads",
        plugin_download_targets_alone_declare_the_downloads,
    );
}

/// Targets are reported in declaration order.
#[test]
fn plugin_download_reports_targets_in_declaration_order() {
    case(
        "declaration order",
        plugin_download_targets_are_reported_in_declaration_order,
    );
}

/// Target names are unique, case-sensitive, well-shaped and usable as a name
/// for a failure, and each target's own members follow the same rules.
#[test]
fn plugin_download_screens_target_names_and_members() {
    case(
        "a repeated name",
        plugin_download_targets_refuse_a_repeated_name,
    );
    case(
        "a member of the wrong type, by name",
        plugin_download_rejects_a_target_member_of_the_wrong_type_by_name,
    );
    case(
        "a malformed name",
        plugin_download_rejects_a_malformed_target_name,
    );
    case(
        "names are case-sensitive",
        plugin_download_target_names_are_case_sensitive,
    );
    case(
        "a missing required member",
        plugin_download_rejects_a_target_missing_a_required_member,
    );
    case(
        "the channel rule",
        plugin_download_targets_follow_the_channel_rule,
    );
    case(
        "an unknown member inside a target",
        plugin_download_ignores_an_unknown_member_inside_a_target,
    );
}

/// The resolution rule and the fallback: the four outcomes, the refusal that
/// never falls back, and two directories that each resolve their own document.
#[test]
fn resolve_pairs_a_local_document_with_its_board() {
    case("the four outcomes", resolve_covers_the_four_outcomes);
    case(
        "a document for another model is refused",
        resolve_refuses_another_model_even_when_the_board_holds_a_script,
    );
    case(
        "two directories resolve two documents",
        resolve_is_per_working_directory,
    );
}

/// The document's one strict member: carriers load and report, every rule
/// that refuses a broken entry names the file and its subject, and a carrier
/// is no channel entry.
#[test]
fn plugin_carriers_follow_the_document_rules() {
    case(
        "an attached device loads and reports",
        plugin_carriers_declare_an_attached_device,
    );
    case(
        "a board peripheral loads and reports",
        plugin_carriers_declare_a_board_peripheral,
    );
    case(
        "an absent member declares none",
        plugin_carriers_absent_declare_none,
    );
    case(
        "an unknown member inside an entry",
        plugin_carriers_refuse_an_unknown_member,
    );
    case(
        "the old kind member",
        plugin_carriers_refuse_the_old_kind_member,
    );
    case(
        "a member or entry of a wrong type",
        plugin_carriers_refuse_a_wrong_type,
    );
    case(
        "a value that is not a locator",
        plugin_carriers_refuse_a_value_that_is_not_a_locator,
    );
    case(
        "two entries for one channel",
        plugin_carriers_refuse_a_duplicated_channel,
    );
    case(
        "a device that is not a kind",
        plugin_carriers_refuse_a_device_that_is_not_a_kind,
    );
    case(
        "a zero identifier",
        plugin_carriers_refuse_a_zero_identifier,
    );
    case(
        "the board's own identity",
        plugin_carriers_refuse_the_board_identity,
    );
    case(
        "a serial that is not printable ASCII",
        plugin_carriers_refuse_a_serial_that_is_not_printable_ascii,
    );
    case(
        "a board entry is judged",
        plugin_carriers_judge_a_board_entry,
    );
    case(
        "a board carrier's channel entry is judged at load",
        plugin_carriers_judge_a_board_channel_entry_at_load,
    );
    case(
        "unknown members beside carriers stay ignored",
        plugin_document_ignores_an_unknown_member_beside_carriers,
    );
    case(
        "a carrier declares no channel setting",
        plugin_carriers_declare_no_channel_setting,
    );
}

/// A target that declares no `success` is not verified: the exit status stays the
/// only fact that decides its run, exactly as before the member existed.
#[test]
fn plugin_download_target_without_success_is_not_verified() {
    let (_scratch, document) = target_document(
        "target-no-success",
        json!([]),
        json!({ "command": ["prog"] }),
    );
    let plugin = Plugin::load(&document).expect("a target without evidence validates");
    let target = single_target(plugin.download().expect("the block is present"));
    assert_eq!(target.success, None);
}

/// A target that declares evidence reports it, whether it names one stream or both.
#[test]
fn plugin_download_target_reports_its_success_evidence() {
    let (_scratch, document) = target_document(
        "target-success-both-streams",
        json!([]),
        json!({
            "command": ["prog"],
            "success": { "stdout": "successfully!", "stderr": "verified" },
        }),
    );
    let plugin = Plugin::load(&document).expect("declared evidence validates");
    let target = single_target(plugin.download().expect("the block is present"));
    assert_eq!(
        target.success,
        Some(SuccessEvidence {
            stdout: Some("successfully!".to_owned()),
            stderr: Some("verified".to_owned()),
        })
    );

    let (_scratch, document) = target_document(
        "target-success-one-stream",
        json!([]),
        json!({
            "command": ["prog"],
            "success": { "stdout": "successfully!" },
        }),
    );
    let plugin = Plugin::load(&document).expect("one declared stream validates");
    let target = single_target(plugin.download().expect("the block is present"));
    assert_eq!(
        target.success,
        Some(SuccessEvidence {
            stdout: Some("successfully!".to_owned()),
            stderr: None,
        })
    );
}

/// A `success` that is not an object is refused by name, so an explicit `null`
/// cannot read as an absent member and silently disarm the rule.
#[test]
fn plugin_download_rejects_a_success_that_is_not_an_object() {
    for (case, value) in [
        ("null", json!(null)),
        ("string", json!("successfully!")),
        ("array", json!(["successfully!"])),
        ("number", json!(1)),
    ] {
        let message = target_refusal(
            &format!("target-success-not-object-{case}"),
            json!([]),
            json!({ "command": ["prog"], "success": value }),
        );
        assert!(message.contains("success"), "{case}: {message}");
    }
}

/// A `success` object that names no stream demands nothing, and would read as a
/// verification that verifies nothing.
#[test]
fn plugin_download_rejects_a_success_that_names_no_stream() {
    let message = target_refusal(
        "target-success-empty-object",
        json!([]),
        json!({ "command": ["prog"], "success": {} }),
    );
    assert!(message.contains("stdout"), "{message}");
    assert!(message.contains("stderr"), "{message}");
}

/// A blank text matches every output, so it is refused rather than credited.
#[test]
fn plugin_download_rejects_blank_success_evidence() {
    for (member, value) in [("stdout", json!("")), ("stderr", json!("   "))] {
        let mut success = serde_json::Map::new();
        success.insert(member.to_owned(), value);
        let message = target_refusal(
            &format!("target-success-blank-{member}"),
            json!([]),
            json!({ "command": ["prog"], "success": Value::Object(success) }),
        );
        assert!(message.contains(member), "{member}: {message}");
    }
}

/// A member that is not a string is refused by name instead of being coerced.
#[test]
fn plugin_download_rejects_a_success_member_that_is_not_a_string() {
    let message = target_refusal(
        "target-success-member-not-a-string",
        json!([]),
        json!({ "command": ["prog"], "success": { "stdout": 1 } }),
    );
    assert!(message.contains("stdout"), "{message}");
}

/// An unimplemented member inside `success` validates, so a newer document is not
/// a hard failure for this build.
#[test]
fn plugin_download_ignores_an_unknown_member_inside_success() {
    let (_scratch, document) = target_document(
        "target-success-unknown-inner-member",
        json!([]),
        json!({
            "command": ["prog"],
            "success": { "stdout": "ok", "exit_codes": [0] },
        }),
    );
    let plugin = Plugin::load(&document).expect("an unknown inner member validates");
    let target = single_target(plugin.download().expect("the block is present"));
    assert_eq!(
        target.success,
        Some(SuccessEvidence {
            stdout: Some("ok".to_owned()),
            stderr: None,
        })
    );
}

/// A text longer than the tail window it is sought in could never match, so the
/// loader refuses it naming the member instead of accepting a declaration no run
/// can satisfy.
#[test]
fn plugin_download_rejects_success_evidence_longer_than_the_tail() {
    let text = "a".repeat(EVIDENCE_TAIL_BYTES + 1);
    let message = target_refusal(
        "target-success-too-long",
        json!([]),
        json!({ "command": ["prog"], "success": { "stdout": text } }),
    );
    assert!(message.contains("`stdout`"), "{message}");
    assert!(
        message.contains(&EVIDENCE_TAIL_BYTES.to_string()),
        "{message}"
    );

    let (_scratch, document) = target_document(
        "target-success-exact-tail",
        json!([]),
        json!({
            "command": ["prog"],
            "success": { "stdout": "a".repeat(EVIDENCE_TAIL_BYTES) },
        }),
    );
    Plugin::load(&document).expect("a text exactly as long as the tail validates");
}
