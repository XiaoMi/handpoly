use super::{
    baud_rate, borrowed, carries, check_evidence, demands_tool_dir, lease_fault, missing_evidence,
    render_argument, render_program, run_child, settle, status_message, unreadable_answer,
    RenderValues, EVIDENCE_TAIL_BYTES,
};
use crate::client::LeaseFailure;
use crate::ipc::DAEMON_RESTART_HINT;
use crate::test_support::{SERIAL0, SERIAL2, SERIAL3};
use hand_contracts::{
    CallSource, CanonicalChannel, ChannelEntryFile, ChannelLeasePort, ChannelLendResult, Download,
    ErrorKind, ErrorPayload, LendDocument, SuccessEvidence, Target, METHOD_CHANNEL_LEND,
    METHOD_CHANNEL_RELEASE, METHOD_DEVICE_RUN,
};
use hand_daemon::DEFAULT_BAUD_RATE;
use std::ffi::{OsStr, OsString};
use std::path::Path;
use std::process::ExitStatus;

fn values() -> RenderValues {
    RenderValues::new(Some("fixture-port"), Some(115_200), Path::new("fw/app.bin"))
}

/// A target that runs `argv` and declares no success evidence.
fn target_running(argv: &[String]) -> Target {
    Target {
        name: "fixture".to_owned(),
        channel: None,
        command: argv.to_vec(),
        image: None,
        pre_download: None,
        post_download: None,
        success: None,
    }
}

fn rendered(template: &str, tool_dir: Option<&str>) -> String {
    render_argument(template, &values(), tool_dir.map(OsStr::new))
        .into_string()
        .expect("a UTF-8 argument for this table")
}

#[cfg(unix)]
fn fabricated(raw: i32) -> ExitStatus {
    use std::os::unix::process::ExitStatusExt as _;

    ExitStatus::from_raw(raw)
}

#[cfg(windows)]
fn fabricated(raw: u32) -> ExitStatus {
    use std::os::windows::process::ExitStatusExt as _;

    ExitStatus::from_raw(raw)
}

/// A selected explicit path that cannot start reports the request, selection and cause.
#[test]
fn a_startup_failure_names_the_requested_and_selected_program() {
    use hand_contracts::ErrorKind;

    let selected = std::env::temp_dir().join(format!(
        "hand-missing-program-{}{}",
        std::process::id(),
        if cfg!(windows) { ".exe" } else { "" }
    ));
    let requested = selected.to_string_lossy().into_owned();
    let argv = vec![requested.clone(), "unchanged-argument".to_owned()];
    let error = match run_child(&target_running(&argv), &values(), false) {
        Ok(_) => panic!("missing explicit executable unexpectedly started"),
        Err(error) => error,
    };
    assert_eq!(error.payload().kind, ErrorKind::ConfigInvalid);
    assert!(error.payload().message.contains(&requested));
    assert!(error
        .payload()
        .message
        .contains(&selected.display().to_string()));
    let cause_prefix = format!(
        "cannot start requested programmer `{requested}` at {}: ",
        selected.display()
    );
    let cause = error
        .payload()
        .message
        .strip_prefix(&cause_prefix)
        .expect("startup diagnostic should name request and selected path");
    assert!(
        !cause.is_empty(),
        "startup diagnostic must include the OS cause"
    );
    assert!(error
        .payload()
        .hint
        .as_deref()
        .unwrap()
        .contains("explicit executable path"));
}

/// One table of host statuses: what each host reports for an exit code, a
/// signal death is named only where the host has signals, and a Windows status
/// never claims one whatever value it carries.
#[test]
fn a_status_is_reported_the_way_this_host_reports_it() {
    #[cfg(unix)]
    let status = fabricated(0x0100);
    #[cfg(windows)]
    let status = fabricated(1);
    let message = status_message("flash.sh", &status);
    assert!(
        message.contains("exited with status 1"),
        "the exit code row must name the code: {message}"
    );
    assert!(
        !message.contains("signal"),
        "the exit code row never claims a signal: {message}"
    );

    #[cfg(unix)]
    {
        let message = status_message("flash.sh", &fabricated(9));
        assert!(
            message.contains("killed by signal 9"),
            "the Unix signal row must name the signal: {message}"
        );
    }

    #[cfg(windows)]
    for raw in [0_u32, 1, 3, 0xC000_013A] {
        let message = status_message("flash.exe", &fabricated(raw));
        assert!(
            !message.contains("signal"),
            "the Windows status row {raw:#x} never claims a signal: {message}"
        );
    }
}

/// A programmer that exits `1` is a provisioning failure naming the code.
#[cfg(windows)]
#[test]
fn a_programmer_that_exits_non_zero_fails_as_device_provision_failed() {
    use hand_contracts::ErrorKind;

    let argv = vec!["cmd".to_owned(), "/C".to_owned(), "exit 1".to_owned()];
    let error = match super::run_child(&target_running(&argv), &values(), false) {
        Ok(outcome) => panic!(
            "a non-zero exit is a failure, got exit {}",
            outcome.exit_code
        ),
        Err(error) => error,
    };
    assert_eq!(
        error.payload().kind,
        ErrorKind::DeviceProvisionFailed,
        "{}",
        error.payload().message
    );
    assert!(
        error.payload().message.contains("exit") && error.payload().message.contains('1'),
        "the message must name the code: {}",
        error.payload().message
    );
    assert!(
        !error.payload().message.contains("signal"),
        "{}",
        error.payload().message
    );
}

/// Literal text, separators, repeats and option text stay as written.
#[test]
fn an_argument_template_renders_its_placeholders_without_interpreting_the_text() {
    for (template, tool_dir, expected) in [
        ("plain", None, "plain"),
        ("", None, ""),
        (
            "{port}:{baud_rate}:{image}",
            None,
            "fixture-port:115200:fw/app.bin",
        ),
        (
            "--config={tool_dir}/a.yaml;backup={tool_dir}/b.yaml",
            Some("tools/probe"),
            "--config=tools/probe/a.yaml;backup=tools/probe/b.yaml",
        ),
        (
            "{tool_dir}/../shared/chip.yaml",
            Some("tools/probe"),
            "tools/probe/../shared/chip.yaml",
        ),
        (
            "--flag={port}{tool_dir}{image}",
            Some("dir"),
            "--flag=fixture-portdirfw/app.bin",
        ),
        ("{baud}", None, "{baud}"),
        ("{{port}}", None, "{{port}}"),
        ("{port", None, "{port"),
    ] {
        assert_eq!(
            rendered(template, tool_dir),
            expected,
            "template {template:?}"
        );
    }
}

/// Inserted values are never scanned again.
#[test]
fn an_inserted_value_is_never_rescanned_as_a_template() {
    let values = RenderValues::new(
        Some("{tool_dir}"),
        Some(115_200),
        Path::new("{image}/{tool_dir}"),
    );
    assert_eq!(
        render_argument("{image}", &values, Some(OsStr::new(r"C:\Hand\tools\probe"))),
        OsString::from("{image}/{tool_dir}")
    );
    assert_eq!(
        render_argument(
            "{tool_dir}-{tool_dir}",
            &values,
            Some(OsStr::new("{image}"))
        ),
        OsString::from("{image}-{image}")
    );
    assert_eq!(
        render_argument("{port}/x", &values, None),
        OsString::from("{tool_dir}/x")
    );
}

/// The first element uses the three existing values only.
#[test]
fn the_program_template_uses_the_existing_values_only() {
    let values = values();
    for (template, expected) in [
        ("prog", "prog"),
        ("prog-{port}", "prog-fixture-port"),
        ("{image}.bin", "fw/app.bin.bin"),
        ("{baud_rate}", "115200"),
        ("{tool_dir}/prog", "{tool_dir}/prog"),
    ] {
        assert_eq!(
            render_program(template, &values),
            expected,
            "template {template:?}"
        );
    }
}

/// Only an original argument template creates the directory demand.
#[test]
fn only_an_original_argument_template_demands_the_tool_directory() {
    assert!(demands_tool_dir(&[
        String::from("{tool_dir}/x"),
        String::from("{image}"),
    ]));
    assert!(!demands_tool_dir(&[
        String::from("{image}"),
        String::from("{port}"),
        String::from("{baud_rate}"),
    ]));
    assert!(!demands_tool_dir(&[]));
}

/// Native directory units survive injection beside template text.
#[test]
fn a_native_tool_directory_keeps_its_units_beside_template_text() {
    #[cfg(unix)]
    let directory = {
        use std::os::unix::ffi::OsStrExt as _;
        OsStr::from_bytes(b"tools/\xffprobe")
    };
    #[cfg(windows)]
    let wide: Vec<u16> = "tools\\"
        .encode_utf16()
        .chain(std::iter::once(0xD800))
        .chain("probe".encode_utf16())
        .collect();
    #[cfg(windows)]
    let directory = {
        use std::os::windows::ffi::OsStringExt as _;
        OsString::from_wide(&wide)
    };
    #[cfg(windows)]
    let directory = directory.as_os_str();
    assert!(
        directory.to_str().is_none(),
        "the directory must not be Unicode text for this to prove anything"
    );

    let rendered = render_argument(
        "--config={tool_dir}/targets/chip.yaml",
        &values(),
        Some(directory),
    );
    let mut expected = OsString::from("--config=");
    expected.push(directory);
    expected.push("/targets/chip.yaml");
    assert_eq!(rendered, expected);
}

/// Separators stay literal: no join, no normalization, no drive repair.
#[test]
fn a_tool_directory_and_the_template_suffix_keep_their_own_separators() {
    #[cfg(unix)]
    for (directory, template, expected) in [
        (
            "/opt/hand/tools/probe",
            "{tool_dir}/targets/x.yaml",
            "/opt/hand/tools/probe/targets/x.yaml",
        ),
        (
            "tools/probe",
            "{tool_dir}/targets/x.yaml",
            "tools/probe/targets/x.yaml",
        ),
    ] {
        assert_eq!(rendered(template, Some(directory)), expected);
    }

    #[cfg(windows)]
    for (directory, template, expected) in [
        (
            r"C:\Hand\tools\probe",
            "{tool_dir}/targets/x.yaml",
            r"C:\Hand\tools\probe/targets/x.yaml",
        ),
        (
            r"\\?\C:\Hand\tools\probe",
            "{tool_dir}/targets/x.yaml",
            r"\\?\C:\Hand\tools\probe/targets/x.yaml",
        ),
        ("C:", "{tool_dir}/targets/x.yaml", "C:/targets/x.yaml"),
    ] {
        assert_eq!(rendered(template, Some(directory)), expected);
    }
}

/// No demand means no directory check.
#[test]
fn a_command_without_the_placeholder_keeps_its_startup_failure() {
    let command = vec![String::from("."), String::from("{image}")];
    let error = match run_child(&target_running(&command), &values(), false) {
        Ok(_) => panic!("`.` unexpectedly started"),
        Err(error) => error,
    };
    let message = error.payload().message.clone();
    assert!(message.contains("cannot start"), "{message}");
    assert!(!message.contains("tool_dir"), "{message}");
}

fn target_on(channel: Option<&str>) -> Target {
    Target {
        name: "fixture".to_owned(),
        channel: channel.map(str::to_owned),
        command: vec!["programmer".to_owned()],
        image: Some("firmware.elf".into()),
        pre_download: None,
        post_download: None,
        success: None,
    }
}

fn document_for(target: Target, channels: Vec<ChannelEntryFile>) -> LendDocument {
    LendDocument {
        source: CallSource::Local,
        target: target.name.clone(),
        download: Download {
            targets: vec![target],
        },
        image_base: Some("/fixture".to_owned()),
        channels,
    }
}

fn entry(
    channel: CanonicalChannel,
    alias: Option<&str>,
    baud_rate: Option<u32>,
) -> ChannelEntryFile {
    ChannelEntryFile {
        channel: channel.to_string(),
        alias: alias.map(str::to_owned),
        baud_rate,
        data_bits: None,
        parity: None,
        stop_bits: None,
        flow_control: None,
        line_ending: None,
        buffer_bytes: None,
    }
}

fn lent(channel: CanonicalChannel, port: &str) -> ChannelLeasePort {
    ChannelLeasePort {
        channel,
        port: port.to_owned(),
    }
}

fn refusal(result: Result<impl std::fmt::Debug, crate::error::CliError>) -> crate::error::CliError {
    match result {
        Ok(ok) => panic!("unexpected success: {ok:?}"),
        Err(error) => error,
    }
}

/// A canonical locator is the channel with or without a settings entry, and a
/// document that declares none leaves the built-in rate in force.
#[test]
fn a_canonical_channel_without_an_entry_succeeds_with_the_default_rate() {
    let target = target_on(Some("serial:3"));
    let document = document_for(target.clone(), Vec::new());
    let channels = [lent(SERIAL3, "COM7")];
    let (channel, port) = borrowed(&target, &document, &channels)
        .expect("a canonical locator needs no settings entry");
    assert_eq!(channel.as_deref(), Some("serial:3"));
    assert_eq!(port.as_deref(), Some("COM7"));
    assert_eq!(DEFAULT_BAUD_RATE, 115_200);
    assert_eq!(
        baud_rate(&document, &target, channel.as_deref()),
        Some(115_200)
    );
}

/// An alias is only an alias through its entry: that entry decides the lent
/// channel and the rate, and an entry without a rate keeps the default.
#[test]
fn an_alias_uses_its_entry_and_an_entry_without_a_rate_keeps_the_default() {
    let target = target_on(Some("program"));
    let document = document_for(
        target.clone(),
        vec![
            entry(SERIAL2, Some("program"), Some(460_800)),
            entry(SERIAL0, None, None),
        ],
    );
    let channels = [lent(SERIAL2, "COM4")];
    let (channel, port) = borrowed(&target, &document, &channels)
        .expect("the alias names the lent channel through its entry");
    assert_eq!(channel.as_deref(), Some("serial:2"));
    assert_eq!(port.as_deref(), Some("COM4"));
    assert_eq!(
        baud_rate(&document, &target, channel.as_deref()),
        Some(460_800)
    );

    let declared = target_on(Some("serial:0"));
    let channels = [lent(SERIAL0, "COM1")];
    let (channel, _) = borrowed(&declared, &document, &channels)
        .expect("the canonical locator resolves through its own entry");
    assert_eq!(
        baud_rate(&document, &declared, channel.as_deref()),
        Some(115_200)
    );
}

/// A lease of one channel is not a lease of the one the target named, whether
/// the target named a canonical locator or an alias.
#[test]
fn a_wrong_locator_or_a_mismapped_alias_is_unreadable() {
    let target = target_on(Some("serial:3"));
    let document = document_for(
        target.clone(),
        vec![entry(SERIAL3, Some("console"), Some(115_200))],
    );
    let wrong = refusal(borrowed(&target, &document, &[lent(SERIAL0, "COM1")]));
    assert_eq!(wrong.payload().kind, ErrorKind::IpcUnavailable);
    assert_eq!(
        wrong.payload().message,
        "the `channel.lend` answer lent the channel `serial:0` to the target `fixture`, which names `serial:3` and whose document declares no entry for it"
    );

    let alias = target_on(Some("program"));
    let mismapped = document_for(alias.clone(), vec![entry(SERIAL0, Some("program"), None)]);
    let error = refusal(borrowed(&alias, &mismapped, &[lent(SERIAL3, "COM7")]));
    assert_eq!(error.payload().kind, ErrorKind::IpcUnavailable);
    assert_eq!(
        error.payload().message,
        "the `channel.lend` answer lent the channel `serial:3` to the target `fixture`, which names `program` and whose document declares no entry for it"
    );
}

/// A channel lent without a port - a control-endpoint channel the daemon lent
/// as a locator, or a broken answer - cannot be programmed through, and an
/// answer that omits the member is rejected before any of this runs.
#[test]
fn a_channel_lent_without_a_port_is_refused_as_config_invalid() {
    let target = target_on(Some("serial:3"));
    let document = document_for(target.clone(), Vec::new());
    let error = refusal(borrowed(&target, &document, &[lent(SERIAL3, "")]));
    assert_eq!(error.payload().kind, ErrorKind::ConfigInvalid);
    assert_eq!(
        error.payload().message,
        "the `channel.lend` answer lent the channel `serial:3`, which has no port to hand over, so the target `fixture` cannot program through it"
    );
    assert!(serde_json::from_str::<ChannelLeasePort>(r#"{"channel":"serial:3"}"#).is_err());
}

/// A no-UART target keeps an empty, absent pair and no rate, and a lent port
/// for it is an answer this build cannot render.
#[test]
fn no_uart_facts_stay_empty_and_a_lent_port_is_unreadable() {
    let target = target_on(None);
    let document = document_for(target.clone(), vec![entry(SERIAL3, None, None)]);
    let (channel, port) =
        borrowed(&target, &document, &[]).expect("a no-UART target borrows nothing");
    assert_eq!(channel, None);
    assert_eq!(port, None);
    assert_eq!(baud_rate(&document, &target, None), None);
    let values = RenderValues::new(None, None, Path::new("fw/app.bin"));
    assert_eq!(values.text("port"), None);
    assert_eq!(values.text("baud_rate"), None);

    let error = refusal(borrowed(&target, &document, &[lent(SERIAL0, "COM1")]));
    assert_eq!(error.payload().kind, ErrorKind::IpcUnavailable);
}

/// The answer selects its own target; a document that lacks it is refused
/// rather than searched for a replacement.
#[test]
fn an_absent_selected_target_is_refused_rather_than_reselected() {
    let mut document = document_for(target_on(Some("serial:3")), Vec::new());
    document.target = "other".to_owned();
    let lease = ChannelLendResult {
        lease: "fixture-lease".to_owned(),
        hw_id: "fixture-hw".to_owned(),
        dut: "fixture".to_owned(),
        channels: vec![lent(SERIAL3, "COM7")],
        document,
    };
    let error = refusal(settle(&lease, None, Path::new("/fixture")));
    assert_eq!(error.payload().kind, ErrorKind::IpcUnavailable);
    assert!(error.payload().message.contains("other"));
}

/// An unimplemented request names the method this download actually asked for.
#[test]
fn a_transport_refusal_names_the_method_that_failed() {
    for method in [
        METHOD_CHANNEL_LEND,
        METHOD_DEVICE_RUN,
        METHOD_CHANNEL_RELEASE,
    ] {
        let payload = ErrorPayload::new(ErrorKind::UnknownMethod, "unknown method");
        let error = lease_fault(LeaseFailure::Daemon(payload), method);
        assert_eq!(error.payload().kind, ErrorKind::IpcUnavailable);
        assert_eq!(error.payload().hint.as_deref(), Some(DAEMON_RESTART_HINT));
        assert!(
            error.payload().message.contains(method),
            "{}",
            error.payload().message
        );
    }
}

/// An answer this build cannot render carries the canonical restart hint,
/// spelled once beside the IPC contract.
#[test]
fn an_unreadable_answer_carries_the_canonical_restart_hint() {
    let error = unreadable_answer("fixture detail".to_owned());
    assert_eq!(error.payload().kind, ErrorKind::IpcUnavailable);
    assert_eq!(error.payload().hint.as_deref(), Some(DAEMON_RESTART_HINT));
}

/// The evidence is credited only while it is still the tool's last word: a
/// verdict pushed out of the tail by later output does not count, and the
/// window is a hard cut rather than a fuzzy one.
#[test]
fn evidence_is_sought_in_the_tail_of_the_stream() {
    let verdict = "Burn app.bin successfully!";
    let captured = b"Progress: %100.00\r\nBurn app.bin successfully!\r\n".to_vec();
    assert!(carries(&captured, verdict));
    assert!(carries(&captured, "successfully!"));

    let mut inside = verdict.as_bytes().to_vec();
    inside.resize(EVIDENCE_TAIL_BYTES, b'.');
    assert!(carries(&inside, verdict));

    inside.push(b'.');
    assert!(!carries(&inside, verdict), "{verdict} left the tail");
}

/// A stream shorter than the window is searched whole, and an absent stream is
/// no evidence at all.
#[test]
fn a_short_stream_is_searched_whole() {
    assert!(carries(b"ok!", "ok!"));
    assert!(carries(b"x ok! y", "ok!"));
    assert!(!carries(b"", "ok!"));
    assert!(!carries(b"o", "ok!"));
}

/// Case is significant and nothing is normalized, which is why a document never
/// has to declare a line ending.
#[test]
fn evidence_is_case_sensitive_and_line_endings_are_not_required() {
    assert!(!carries(b"OK!", "ok!"), "case is significant");
    assert!(carries(b"done\r\n", "done"), "a CRLF emitter matches");
    assert!(carries(b"done\n", "done"), "an LF emitter matches");
    assert!(
        !carries(b"done\n", "done\r\n"),
        "a declared line ending is matched literally"
    );
}

/// Every declared stream carries its own evidence, and the two streams are
/// never interchangeable.
#[test]
fn every_declared_stream_carries_its_own_evidence() {
    let both = SuccessEvidence {
        stdout: Some("burned".to_owned()),
        stderr: Some("verified".to_owned()),
    };
    assert_eq!(
        missing_evidence("burn", &both, b"burned", b"verified"),
        None
    );
    assert!(
        missing_evidence("burn", &both, b"burned", b"").is_some(),
        "the declared stderr evidence is owed"
    );
    assert!(
        missing_evidence("burn", &both, b"verified", b"burned").is_some(),
        "the same sentence on the other stream is a miss"
    );
}

/// An undeclared stream is not consulted, so a target may name only one.
#[test]
fn an_undeclared_stream_is_not_consulted() {
    let stdout_only = SuccessEvidence {
        stdout: Some("burned".to_owned()),
        stderr: None,
    };
    assert_eq!(
        missing_evidence("burn", &stdout_only, b"burned", b"anything"),
        None
    );
    let stderr_only = SuccessEvidence {
        stdout: None,
        stderr: Some("burned".to_owned()),
    };
    assert_eq!(missing_evidence("burn", &stderr_only, b"", b"burned"), None);
}

/// A mismatch names the target, the stream and the text sought, and says the
/// exit status agreed because that is the surprising part.
#[test]
fn a_missing_evidence_names_what_was_sought() {
    let evidence = SuccessEvidence {
        stdout: Some("successfully!".to_owned()),
        stderr: None,
    };
    let message = missing_evidence("burn", &evidence, b"No uart device connected", b"")
        .expect("the evidence is absent");
    assert!(message.contains("`burn`"), "{message}");
    assert!(message.contains("stdout"), "{message}");
    assert!(message.contains("successfully!"), "{message}");
    assert!(message.contains("status 0"), "{message}");
    assert!(
        message.contains(&EVIDENCE_TAIL_BYTES.to_string()),
        "the window is named: {message}"
    );
}

/// A lease answer's declared evidence is enforced only when this build can
/// enforce it: absent, one stream and both pass, while a blank member and an
/// object naming neither stream are refused as an unreadable answer naming the
/// target, so neither can reach the matcher or pass as unverified.
#[test]
fn lease_evidence_this_build_cannot_enforce_is_unreadable() {
    let mut target = target_on(Some("serial:3"));
    assert!(
        check_evidence(&target).is_ok(),
        "no declared evidence is not verified"
    );
    target.success = Some(SuccessEvidence {
        stdout: Some("ok".to_owned()),
        stderr: None,
    });
    assert!(check_evidence(&target).is_ok());
    target.success = Some(SuccessEvidence {
        stdout: None,
        stderr: Some("ok".to_owned()),
    });
    assert!(check_evidence(&target).is_ok());
    target.success = Some(SuccessEvidence {
        stdout: Some("ok".to_owned()),
        stderr: Some("done".to_owned()),
    });
    assert!(check_evidence(&target).is_ok());

    for (member, evidence) in [
        (
            "stdout",
            SuccessEvidence {
                stdout: Some(String::new()),
                stderr: None,
            },
        ),
        (
            "stderr",
            SuccessEvidence {
                stdout: None,
                stderr: Some("   ".to_owned()),
            },
        ),
    ] {
        target.success = Some(evidence);
        let error = refusal(check_evidence(&target));
        assert_eq!(error.payload().kind, ErrorKind::IpcUnavailable);
        let message = &error.payload().message;
        assert!(message.contains("`fixture`"), "{message}");
        assert!(message.contains(member), "{message}");
    }

    target.success = Some(SuccessEvidence {
        stdout: None,
        stderr: None,
    });
    let error = refusal(check_evidence(&target));
    assert_eq!(error.payload().kind, ErrorKind::IpcUnavailable);
    assert!(error.payload().message.contains("`fixture`"), "{error:?}");
    assert!(
        error.payload().message.contains("names neither"),
        "{error:?}"
    );

    target.success = Some(SuccessEvidence {
        stdout: Some("a".repeat(EVIDENCE_TAIL_BYTES + 1)),
        stderr: None,
    });
    let error = refusal(check_evidence(&target));
    assert_eq!(error.payload().kind, ErrorKind::IpcUnavailable);
    let message = &error.payload().message;
    assert!(message.contains("`fixture`"), "{message}");
    assert!(message.contains("stdout"), "{message}");
    assert!(
        message.contains(&EVIDENCE_TAIL_BYTES.to_string()),
        "{message}"
    );
}
