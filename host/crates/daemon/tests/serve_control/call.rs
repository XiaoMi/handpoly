use std::sync::Arc;

use hand_contracts::{
    Bytes, CallSource, DeviceRunResult, ErrorKind, DOMAIN_ERROR, INVALID_REQUEST,
    METHOD_DEVICE_PROVISION, METHOD_DEVICE_RUN,
};

use hand_daemon::control::ReadError;

use hand_daemon::paths::readable;

use hand_daemon::repl::{ReplError, ReplReply};

use serde_json::json;

use crate::common::{
    scratch, shut_down, start_daemon_control, start_daemon_control_channels,
    start_daemon_control_warming, Client, ConflictedChannels,
};

use crate::fixtures::{
    call, call_from, call_function_from, control_with_repl, failure, finish, local_cwd, plain_cwd,
    published_package, read_package, wait_until, FakeBench, FakeFactory, FakeRepls, HW_ID,
    OTHER_HW_ID, OTHER_PORT, PACKAGE_PATH, PORT, QUIET, WAIT, WARM,
};

/// A local script answers its own facts: the source, the two host paths and the
/// output, with the package cache the session already holds deciding the
/// pairing.
pub(super) async fn device_call_executes_the_local_script_and_answers_its_facts() {
    let base = scratch("call-local-source");
    let cwd = local_cwd(
        &base,
        "product",
        "lock",
        b"def step():\n    print('local')\n",
    );
    let document = cwd.join(".hand").join("plugin.json");

    let factory = Arc::new(FakeFactory::default());
    let bench = FakeBench::new(&[(HW_ID, PORT)]);
    let repls = Arc::new(FakeRepls::default());
    let repl = repls.board(PORT);
    let board = factory.board(PORT);
    board.with_mut(|state| {
        state.get = Some(Ok(published_package(b"def step():\n    print('board')\n")));
    });
    let (endpoint, task, _log) =
        start_daemon_control(&base, control_with_repl(&factory, &bench, &repls)).await;
    let mut client = Client::connect(&endpoint).await;

    read_package(&mut client, HW_ID, 1).await;

    let response = call_from(&mut client, &cwd, Some(HW_ID), 2).await;
    assert!(response.error.is_none(), "{response:?}");
    let result = response.result.expect("a result");
    let members = result.as_object().expect("an object");
    assert_eq!(
        members.len(),
        8,
        "exactly the eight fixed members: {result}"
    );
    let answer: DeviceRunResult = serde_json::from_value(result).expect("a call result");
    assert_eq!(answer.hw_id, HW_ID);
    assert_eq!(answer.function, "step");
    assert_eq!(answer.source, CallSource::Local);
    assert_eq!(answer.document, document.display().to_string());
    assert_eq!(
        answer.script,
        scratch_dir(&document)
            .join("actions.py")
            .display()
            .to_string()
    );
    assert_eq!(answer.stdout, "hello\n");
    assert!(!answer.truncated);
    assert!(answer.injected, "the first call delivers the script");
    assert_eq!(
        repl.with(|state| state.scripts.clone()),
        [b"def step():\n    print('local')\n".to_vec()],
        "the host's own bytes were delivered"
    );
    assert_eq!(
        board.with(|state| state.events.iter().filter(|event| **event == "get").count()),
        1,
        "the pairing read the cache: the fill was the session's only package read"
    );

    finish(&endpoint, task, &base).await;
}

fn scratch_dir(document: &std::path::Path) -> std::path::PathBuf {
    document.parent().expect("a parent directory").to_path_buf()
}

/// With no local document, the board's published package supplies the script,
/// and both reported paths name it.
pub(super) async fn device_call_executes_the_board_copy() {
    let base = scratch("call-board-source");
    let cwd = plain_cwd(&base, "work");
    let factory = Arc::new(FakeFactory::default());
    let bench = FakeBench::new(&[(HW_ID, PORT)]);
    let repls = Arc::new(FakeRepls::default());
    let repl = repls.board(PORT);
    let board = factory.board(PORT);
    board.with_mut(|state| {
        state.get = Some(Ok(published_package(b"def step():\n    print('board')\n")));
    });
    let (endpoint, task, _log) =
        start_daemon_control(&base, control_with_repl(&factory, &bench, &repls)).await;
    let mut client = Client::connect(&endpoint).await;

    read_package(&mut client, HW_ID, 1).await;

    let response = call_from(&mut client, &cwd, Some(HW_ID), 2).await;
    assert!(response.error.is_none(), "{response:?}");
    let answer: DeviceRunResult =
        serde_json::from_value(response.result.expect("a result")).expect("a call result");
    assert_eq!(answer.function, "step");
    assert_eq!(answer.source, CallSource::Board);
    assert_eq!(answer.document, PACKAGE_PATH);
    assert_eq!(answer.script, PACKAGE_PATH);
    assert_eq!(answer.stdout, "hello\n");
    assert!(answer.injected, "the first call delivers the board copy");
    assert_eq!(
        repl.with(|state| state.scripts.clone()),
        [b"def step():\n    print('board')\n".to_vec()],
        "exactly the script section is sent, never the manifest"
    );
    assert_eq!(
        board.with(|state| state.events.iter().filter(|event| **event == "get").count()),
        1,
        "the fill was the session's only package read"
    );

    finish(&endpoint, task, &base).await;
}

/// A raised script answers the structured `config-invalid` payload carrying the
/// traceback, and no `stdout` member travels with it.
pub(super) async fn device_call_answers_a_raised_script_as_config_invalid() {
    let base = scratch("call-raised");
    let cwd = local_cwd(
        &base,
        "product",
        "lock",
        b"def step():\n    print('local')\n",
    );
    let factory = Arc::new(FakeFactory::default());
    let bench = FakeBench::new(&[(HW_ID, PORT)]);
    let repls = Arc::new(FakeRepls::default());
    repls.board(PORT).answer_delivery_failure(ReplReply {
        stdout: b"before\n".to_vec(),
        truncated: false,
        stderr: b"Traceback (most recent call last):\nValueError: bad\n".to_vec(),
        stderr_truncated: false,
    });
    let board = factory.board(PORT);
    board.with_mut(|state| {
        state.get = Some(Ok(published_package(b"def step():\n    print('board')\n")));
    });
    let (endpoint, task, _log) =
        start_daemon_control(&base, control_with_repl(&factory, &bench, &repls)).await;
    let mut client = Client::connect(&endpoint).await;

    read_package(&mut client, HW_ID, 1).await;

    let response = call_from(&mut client, &cwd, Some(HW_ID), 2).await;
    assert!(
        response.result.is_none(),
        "a raised script answers no stdout member"
    );
    let error = response.error.expect("an error response");
    assert_eq!(error.code, DOMAIN_ERROR);
    assert_eq!(error.message, "invalid identity configuration");
    let payload = error.data.expect("a structured payload");
    assert_eq!(payload.kind, ErrorKind::ConfigInvalid);
    assert!(
        payload.message.contains("ValueError: bad"),
        "the traceback travels with the failure: {payload:?}"
    );
    assert!(
        payload
            .message
            .contains(&cwd.join(".hand").join("actions.py").display().to_string()),
        "the failure names the script the bytes came from, not the exchange: {payload:?}"
    );
    assert!(
        !payload.message.contains("(the traceback is cut"),
        "an uncut traceback says nothing about a cap: {payload:?}"
    );

    finish(&endpoint, task, &base).await;
}

/// The positional scalars a call carries reach the board as one rendered Python
/// expression, in positional order, with raw-REPL control bytes escaped to
/// ASCII, and the answer keeps the bare function name.
pub(super) async fn device_call_renders_the_positional_arguments() {
    let base = scratch("call-args-render");
    let cwd = local_cwd(
        &base,
        "product",
        "lock",
        b"def configure(a, b, c, d, e):\n    print(a)\n",
    );
    let factory = Arc::new(FakeFactory::default());
    let bench = FakeBench::new(&[(HW_ID, PORT)]);
    let repls = Arc::new(FakeRepls::default());
    let repl = repls.board(PORT);
    let board = factory.board(PORT);
    board.with_mut(|state| {
        state.get = Some(Ok(published_package(
            b"def configure(a, b, c, d, e):\n    print(a)\n",
        )));
    });
    let (endpoint, task, _log) =
        start_daemon_control(&base, control_with_repl(&factory, &bench, &repls)).await;
    let mut client = Client::connect(&endpoint).await;

    read_package(&mut client, HW_ID, 1).await;

    let response = call_function_from(
        &mut client,
        "configure",
        &cwd,
        Some(HW_ID),
        &[
            json!(1),
            json!(true),
            json!(-0.5),
            json!(null),
            json!("dfu"),
        ],
        2,
    )
    .await;
    assert!(response.error.is_none(), "{response:?}");
    let answer: DeviceRunResult =
        serde_json::from_value(response.result.expect("a result")).expect("a call result");
    assert_eq!(
        answer.function, "configure",
        "the bare identifier is reported"
    );
    assert_eq!(
        repl.with(|state| state.calls.clone()),
        ["configure(1, True, -0.5, None, 'dfu')".to_owned()],
        "the scalars travel as one rendered Python expression"
    );
    assert_eq!(
        repl.with(|state| state.functions.clone()),
        ["configure".to_owned()]
    );

    let response = call_function_from(
        &mut client,
        "echo",
        &cwd,
        Some(HW_ID),
        &[json!("\u{3}\u{4}'\\")],
        3,
    )
    .await;
    assert!(response.error.is_none(), "{response:?}");
    let calls = repl.with(|state| state.calls.clone());
    assert_eq!(
        calls,
        [
            "configure(1, True, -0.5, None, 'dfu')".to_owned(),
            "echo('\\x03\\x04\\'\\\\')".to_owned(),
        ],
        "every control byte, quote and backslash is an ASCII escape"
    );
    assert!(
        calls.iter().all(|call| !call.chars().any(char::is_control)),
        "no raw raw-REPL framing byte reached the expression: {calls:?}"
    );

    finish(&endpoint, task, &base).await;
}

/// An arity mismatch raises the board's `TypeError` as `config-invalid` naming
/// the function, and the delivered script's digest survives it, so the next call
/// reports no injection and runs against the state the delivery built.
pub(super) async fn device_call_reports_a_type_error_and_keeps_the_digest() {
    let base = scratch("call-args-type-error");
    let cwd = local_cwd(&base, "product", "lock", b"def step(a):\n    print(a)\n");
    let factory = Arc::new(FakeFactory::default());
    let bench = FakeBench::new(&[(HW_ID, PORT)]);
    let repls = Arc::new(FakeRepls::default());
    let repl = repls.board(PORT);
    let board = factory.board(PORT);
    board.with_mut(|state| {
        state.get = Some(Ok(published_package(b"def step(a):\n    print(a)\n")));
    });
    let (endpoint, task, _log) =
        start_daemon_control(&base, control_with_repl(&factory, &bench, &repls)).await;
    let mut client = Client::connect(&endpoint).await;

    read_package(&mut client, HW_ID, 1).await;

    let response = call_from(&mut client, &cwd, Some(HW_ID), 2).await;
    let answer: DeviceRunResult =
        serde_json::from_value(response.result.expect("a result")).expect("a call result");
    assert!(answer.injected, "the first call delivered the script");

    repl.answer(Ok(ReplReply {
        stdout: Vec::new(),
        truncated: false,
        stderr: b"Traceback (most recent call last):\nTypeError: function takes 1 positional \
                  argument but 2 were given\n"
            .to_vec(),
        stderr_truncated: false,
    }));
    let payload = failure(
        call_function_from(
            &mut client,
            "step",
            &cwd,
            Some(HW_ID),
            &[json!(1), json!(2)],
            3,
        )
        .await,
    );
    assert_eq!(payload.kind, ErrorKind::ConfigInvalid);
    assert!(
        payload.message.contains("the function `step`"),
        "the failure names the function, not the script: {payload:?}"
    );
    assert!(
        payload.message.contains("TypeError"),
        "the board's traceback travels with the failure: {payload:?}"
    );

    let response = call_from(&mut client, &cwd, Some(HW_ID), 4).await;
    let answer: DeviceRunResult =
        serde_json::from_value(response.result.expect("a result")).expect("a call result");
    assert!(
        !answer.injected,
        "the digest the delivery recorded survived the raised call"
    );
    assert_eq!(
        repl.with(|state| state.scripts.clone()),
        [b"def step(a):\n    print(a)\n".to_vec()],
        "the script was delivered once, before the call that raised"
    );
    assert_eq!(
        repl.with(|state| state.calls.clone()),
        [
            "step()".to_owned(),
            "step(1, 2)".to_owned(),
            "step()".to_owned()
        ],
        "each call sent its own expression against the kept state"
    );

    finish(&endpoint, task, &base).await;
}

/// A request whose `args` holds a JSON array or object is refused as
/// `invalid-request` before any turn is served, so no board is called.
pub(super) async fn device_call_refuses_non_scalar_args_before_any_turn() {
    let base = scratch("call-args-non-scalar");
    let cwd = local_cwd(
        &base,
        "product",
        "lock",
        b"def step():\n    print('local')\n",
    );
    let factory = Arc::new(FakeFactory::default());
    let bench = FakeBench::new(&[(HW_ID, PORT)]);
    let repls = Arc::new(FakeRepls::default());
    let repl = repls.board(PORT);
    let board = factory.board(PORT);
    board.with_mut(|state| {
        state.get = Some(Ok(published_package(b"def step():\n    print('board')\n")));
    });
    let (endpoint, task, _log) =
        start_daemon_control(&base, control_with_repl(&factory, &bench, &repls)).await;
    let mut client = Client::connect(&endpoint).await;

    for (case, args) in [
        ("an array element", json!([[1]])),
        ("an object element", json!([{"a": 1}])),
    ] {
        let response = call(
            &mut client,
            METHOD_DEVICE_RUN,
            json!({
                "function": "step",
                "args": args,
                "cwd": cwd.display().to_string(),
            }),
            1,
        )
        .await;
        assert!(
            response.result.is_none(),
            "case {case}: a non-scalar arg answers no result: {response:?}"
        );
        let error = response.error.expect("an error response");
        assert_eq!(
            error.code, INVALID_REQUEST,
            "case {case}: the request is refused as invalid-request: {error:?}"
        );
        let payload = error.data.expect("a structured payload");
        assert!(
            payload.message.contains("device.run"),
            "case {case}: the refusal names the method: {payload:?}"
        );
        assert!(
            payload
                .message
                .contains("a call argument must be a JSON scalar"),
            "case {case}: the refusal names the scalar rule: {payload:?}"
        );
    }
    assert!(
        repl.with(|state| state.functions.is_empty())
            && repl.with(|state| state.scripts.is_empty()),
        "no turn was served and no script was delivered: {:?}",
        repl.with(|state| state.calls.clone())
    );

    finish(&endpoint, task, &base).await;
}

/// A cut traceback says where it was cut.
pub(super) async fn device_call_says_when_the_traceback_was_cut() {
    let base = scratch("call-raised-cut");
    let cwd = plain_cwd(&base, "work");
    let factory = Arc::new(FakeFactory::default());
    let bench = FakeBench::new(&[(HW_ID, PORT)]);
    let repls = Arc::new(FakeRepls::default());
    let board = factory.board(PORT);
    board.with_mut(|state| {
        state.get = Some(Ok(published_package(
            b"def step():\n    raise ValueError()\n",
        )))
    });
    repls.board(PORT).answer_delivery_failure(ReplReply {
        stderr: b"Traceback (most recent call last):\n  File".to_vec(),
        stderr_truncated: true,
        ..ReplReply::default()
    });
    let (endpoint, task, _log) =
        start_daemon_control(&base, control_with_repl(&factory, &bench, &repls)).await;
    let mut client = Client::connect(&endpoint).await;

    read_package(&mut client, HW_ID, 1).await;

    let payload = failure(call_from(&mut client, &cwd, Some(HW_ID), 2).await);
    assert_eq!(payload.kind, ErrorKind::ConfigInvalid);
    assert!(
        payload.message.contains("(the traceback is cut at the"),
        "{payload:?}"
    );
    assert!(payload.message.contains("1048576"), "{payload:?}");

    finish(&endpoint, task, &base).await;
}

/// A local document that exists but breaks a rule fails as `config-invalid`
/// naming it, before anything runs on the board.
pub(super) async fn device_call_answers_a_local_fault_as_config_invalid() {
    let base = scratch("call-local-fault");
    let cwd = base.path().join("work");
    let directory = cwd.join(".hand");
    std::fs::create_dir_all(&directory).expect("a document directory");
    std::fs::write(directory.join("plugin.json"), "{ \"model\": ").expect("a document");
    let factory = Arc::new(FakeFactory::default());
    let bench = FakeBench::new(&[(HW_ID, PORT)]);
    let repls = Arc::new(FakeRepls::default());
    let board = factory.board(PORT);
    board.with_mut(|state| {
        state.get = Some(Ok(published_package(b"def step():\n    print('board')\n")));
    });
    let (endpoint, task, _log) =
        start_daemon_control(&base, control_with_repl(&factory, &bench, &repls)).await;
    let mut client = Client::connect(&endpoint).await;

    read_package(&mut client, HW_ID, 1).await;

    let payload = failure(call_from(&mut client, &cwd, Some(HW_ID), 2).await);
    assert_eq!(payload.kind, ErrorKind::ConfigInvalid);
    assert!(
        payload
            .message
            .contains(readable(directory.join("plugin.json")).as_str()),
        "the failure names the local document: {payload:?}"
    );
    assert_eq!(
        board.with(|state| state.events.iter().filter(|event| **event == "get").count()),
        1,
        "the refusal decided nothing on the board: the fill was the only read"
    );
    assert_eq!(repls.board(PORT).with(|state| state.opens), 0);
    assert!(
        repls.board(PORT).with(|state| state.scripts.is_empty()),
        "nothing runs"
    );

    finish(&endpoint, task, &base).await;
}

/// An absent board package is `config-invalid` naming the path and hinting the
/// command that publishes it.
pub(super) async fn device_call_answers_an_absent_package_with_the_provisioning_hint() {
    let base = scratch("call-package-absent");
    let cwd = plain_cwd(&base, "work");
    let factory = Arc::new(FakeFactory::default());
    let bench = FakeBench::new(&[(HW_ID, PORT)]);
    let repls = Arc::new(FakeRepls::default());
    factory.board(PORT).with_mut(|state| {
        state.get = Some(Err(ReadError::board(
            "path-unknown",
            "path-unknown: no such file",
        )));
    });
    let (endpoint, task, _log) =
        start_daemon_control(&base, control_with_repl(&factory, &bench, &repls)).await;
    let mut client = Client::connect(&endpoint).await;

    let payload = failure(call_from(&mut client, &cwd, Some(HW_ID), 1).await);
    assert_eq!(payload.kind, ErrorKind::ConfigInvalid);
    assert!(payload.message.contains(PACKAGE_PATH), "{payload:?}");
    let hint = payload.hint.expect("the absence suggests how to publish");
    assert!(
        hint.contains("hand device setup --from <FILE> --device"),
        "{hint}"
    );
    assert!(hint.contains(HW_ID), "{hint}");
    assert_eq!(repls.board(PORT).with(|state| state.opens), 0);

    finish(&endpoint, task, &base).await;
}

/// A package that breaks a format rule is `config-invalid` naming the path and
/// the rule, and nothing is called.
pub(super) async fn device_call_answers_an_invalid_package_as_config_invalid() {
    let base = scratch("call-package-invalid");
    let cwd = plain_cwd(&base, "work");
    let factory = Arc::new(FakeFactory::default());
    let bench = FakeBench::new(&[(HW_ID, PORT)]);
    let repls = Arc::new(FakeRepls::default());
    factory
        .board(PORT)
        .with_mut(|state| state.get = Some(Ok(b"HPKG broken".to_vec())));
    let (endpoint, task, _log) =
        start_daemon_control(&base, control_with_repl(&factory, &bench, &repls)).await;
    let mut client = Client::connect(&endpoint).await;

    read_package(&mut client, HW_ID, 1).await;

    let payload = failure(call_from(&mut client, &cwd, Some(HW_ID), 2).await);
    assert_eq!(payload.kind, ErrorKind::ConfigInvalid);
    assert!(payload.message.contains(PACKAGE_PATH), "{payload:?}");
    assert!(
        payload.message.contains("package rule"),
        "the failure names what broke: {payload:?}"
    );
    let hint = payload.hint.expect("the breakage suggests republishing");
    assert!(
        hint.contains("hand device setup --from <FILE> --device"),
        "{hint}"
    );
    assert_eq!(
        factory.board(PORT).with(|state| state.gets),
        1,
        "the broken entry is answered from the cache, not re-read"
    );
    assert!(repls.board(PORT).with(|state| state.scripts.is_empty()));

    finish(&endpoint, task, &base).await;
}

/// A board whose newest snapshot refused the published package's channel
/// entries at bind time answers the call as `config-invalid` naming the package
/// path, without delivering anything to the REPL: the call is one of the
/// commands that need the document.
pub(super) async fn device_call_answers_a_settings_conflict_as_config_invalid() {
    let base = scratch("call-settings-conflict");
    let cwd = plain_cwd(&base, "work");
    let factory = Arc::new(FakeFactory::default());
    let bench = FakeBench::new(&[(HW_ID, PORT)]);
    let repls = Arc::new(FakeRepls::default());
    factory.board(PORT).with_mut(|state| {
        state.get = Some(Ok(published_package(b"def step():\n    print('board')\n")));
    });
    let channels = ConflictedChannels::new(hand_daemon::DiscoveryError::config_invalid(format!(
        "channel `swd:0` declares `flow_control` hardware: only `none` is accepted on a channel \
         the firmware drives in {PACKAGE_PATH}"
    )));
    let (endpoint, task, _log) =
        start_daemon_control_channels(&base, channels, control_with_repl(&factory, &bench, &repls))
            .await;
    let mut client = Client::connect(&endpoint).await;

    read_package(&mut client, HW_ID, 1).await;

    let payload = failure(call_from(&mut client, &cwd, Some(HW_ID), 2).await);
    assert_eq!(payload.kind, ErrorKind::ConfigInvalid);
    assert!(payload.message.contains("cannot call"), "{payload:?}");
    assert!(payload.message.contains(PACKAGE_PATH), "{payload:?}");
    assert!(payload.message.contains("flow_control"), "{payload:?}");
    let hint = payload.hint.expect("the conflict suggests republishing");
    assert!(
        hint.contains("hand device setup --from <FILE> --device"),
        "{hint}"
    );
    assert!(
        repls.board(PORT).with(|state| state.scripts.is_empty()),
        "the refused call delivered nothing to the REPL"
    );

    finish(&endpoint, task, &base).await;
}

/// The board's control session refuses `stream.open` for `repl:0`: the call
/// fails as `channel-offline` naming the board and the refusal, and no
/// exchange runs.
pub(super) async fn device_call_reports_a_refused_repl_stream() {
    let base = scratch("call-repl-refused");
    let cwd = plain_cwd(&base, "work");
    let factory = Arc::new(FakeFactory::default());
    let bench = FakeBench::new(&[(HW_ID, PORT)]);
    let repls = Arc::new(FakeRepls::default());
    factory.board(PORT).with_mut(|state| {
        state.get = Some(Ok(published_package(b"def step():\n    print('board')\n")));
        state.stream_open_refusal = Some("the REPL channel is busy".to_owned());
    });
    let (endpoint, task, _log) =
        start_daemon_control(&base, control_with_repl(&factory, &bench, &repls)).await;
    let mut client = Client::connect(&endpoint).await;

    read_package(&mut client, HW_ID, 1).await;

    let payload = failure(call_from(&mut client, &cwd, Some(HW_ID), 2).await);
    assert_eq!(payload.kind, ErrorKind::ChannelOffline);
    assert!(payload.message.contains(HW_ID), "{payload:?}");
    assert!(payload.message.contains("repl:0"), "{payload:?}");
    assert!(payload.message.contains("busy"), "{payload:?}");
    assert_eq!(
        repls.board(PORT).with(|state| state.scripts.clone()),
        Vec::<Vec<u8>>::new(),
        "no exchange runs on a refused stream"
    );

    finish(&endpoint, task, &base).await;
}

/// A REPL session that cannot be opened is `channel-offline` naming the board
/// and the open error.
pub(super) async fn device_call_reports_an_unopenable_repl_session() {
    let base = scratch("call-repl-open");
    let cwd = plain_cwd(&base, "work");
    let factory = Arc::new(FakeFactory::default());
    let bench = FakeBench::new(&[(HW_ID, PORT)]);
    let repls = Arc::new(FakeRepls::default());
    factory.board(PORT).with_mut(|state| {
        state.get = Some(Ok(published_package(b"def step():\n    print('board')\n")));
    });
    repls
        .board(PORT)
        .with_mut(|state| state.open_error = Some("the port is occupied".to_owned()));
    let (endpoint, task, _log) =
        start_daemon_control(&base, control_with_repl(&factory, &bench, &repls)).await;
    let mut client = Client::connect(&endpoint).await;

    read_package(&mut client, HW_ID, 1).await;

    let payload = failure(call_from(&mut client, &cwd, Some(HW_ID), 2).await);
    assert_eq!(payload.kind, ErrorKind::ChannelOffline);
    assert!(payload.message.contains(HW_ID), "{payload:?}");
    assert!(payload.message.contains("occupied"), "{payload:?}");

    finish(&endpoint, task, &base).await;
}

/// A selector naming a board that does not enumerate is `channel-not-found`,
/// whether or not a configuration claims it.
pub(super) async fn device_call_rejects_a_board_that_does_not_enumerate() {
    let base = scratch("call-no-board");
    let cwd = plain_cwd(&base, "work");
    let factory = Arc::new(FakeFactory::default());
    let bench = FakeBench::new(&[]);
    let repls = Arc::new(FakeRepls::default());
    let (endpoint, task, _log) =
        start_daemon_control(&base, control_with_repl(&factory, &bench, &repls)).await;
    let mut client = Client::connect(&endpoint).await;

    let payload = failure(call_from(&mut client, &cwd, Some(HW_ID), 1).await);
    assert_eq!(payload.kind, ErrorKind::ChannelNotFound);
    assert!(payload.message.contains(HW_ID), "{payload:?}");
    let hint = payload.hint.expect("a hint");
    assert!(hint.contains("hw_id"), "{hint}");
    assert_eq!(repls.board(PORT).with(|state| state.opens), 0);

    finish(&endpoint, task, &base).await;
}

/// The board's `hw_id` selects it: the call runs there and the answer carries
/// that board's identity, with the pairing read from the cache the session
/// holds.
pub(super) async fn device_call_selects_the_board_by_its_hw_id() {
    let base = scratch("call-by-hw-id");
    let cwd = local_cwd(
        &base,
        "product",
        "lock",
        b"def step():\n    print('local')\n",
    );
    let factory = Arc::new(FakeFactory::default());
    let bench = FakeBench::new(&[(HW_ID, PORT)]);
    let repls = Arc::new(FakeRepls::default());
    let repl = repls.board(PORT);
    let board = factory.board(PORT);
    board.with_mut(|state| {
        state.get = Some(Ok(published_package(b"def step():\n    print('board')\n")));
    });
    let (endpoint, task, _log) =
        start_daemon_control(&base, control_with_repl(&factory, &bench, &repls)).await;
    let mut client = Client::connect(&endpoint).await;

    read_package(&mut client, HW_ID, 1).await;

    let response = call_from(&mut client, &cwd, Some(HW_ID), 2).await;
    assert!(response.error.is_none(), "{response:?}");
    let answer: DeviceRunResult =
        serde_json::from_value(response.result.expect("a result")).expect("a call result");
    assert_eq!(
        answer.hw_id, HW_ID,
        "the answer names the board the selector chose"
    );
    assert_eq!(answer.stdout, "hello\n");
    assert_eq!(
        repl.with(|state| state.functions.clone()),
        ["step".to_owned()]
    );
    assert_eq!(
        board.with(|state| state.events.iter().filter(|event| **event == "get").count()),
        1,
        "the call resolved from the cache: the fill was the session's only package read"
    );

    finish(&endpoint, task, &base).await;
}

/// A client that names no board calls the bench's only control port, and the
/// answer names the board it resolved.
pub(super) async fn device_call_takes_the_only_board_without_a_selector() {
    let base = scratch("call-only-board");
    let cwd = plain_cwd(&base, "work");
    let factory = Arc::new(FakeFactory::default());
    let bench = FakeBench::new(&[(HW_ID, PORT)]);
    let repls = Arc::new(FakeRepls::default());
    factory.board(PORT).with_mut(|state| {
        state.get = Some(Ok(published_package(b"def step():\n    print('board')\n")));
    });
    let (endpoint, task, _log) =
        start_daemon_control(&base, control_with_repl(&factory, &bench, &repls)).await;
    let mut client = Client::connect(&endpoint).await;

    read_package(&mut client, HW_ID, 1).await;

    let response = call_from(&mut client, &cwd, None, 2).await;
    assert!(response.error.is_none(), "{response:?}");
    let answer: DeviceRunResult =
        serde_json::from_value(response.result.expect("a result")).expect("a call result");
    assert_eq!(answer.hw_id, HW_ID);
    assert_eq!(answer.source, CallSource::Board, "the board copy ran");
    assert!(answer.injected, "the first call delivers the script");

    finish(&endpoint, task, &base).await;
}

/// Two enumerated boards and no selector is `channel-attribution-ambiguous`
/// naming both DUTs and hinting `--device`, and neither board is called.
pub(super) async fn device_call_refuses_two_boards_without_a_selector() {
    let base = scratch("call-two-boards");
    let cwd = plain_cwd(&base, "work");
    let factory = Arc::new(FakeFactory::default());
    let bench = FakeBench::new(&[(HW_ID, PORT), (OTHER_HW_ID, OTHER_PORT)]);
    let repls = Arc::new(FakeRepls::default());
    let (endpoint, task, _log) =
        start_daemon_control(&base, control_with_repl(&factory, &bench, &repls)).await;
    let mut client = Client::connect(&endpoint).await;

    let payload = failure(call_from(&mut client, &cwd, None, 1).await);
    assert_eq!(payload.kind, ErrorKind::ChannelAttributionAmbiguous);
    assert!(payload.message.contains(HW_ID), "{payload:?}");
    assert!(payload.message.contains(OTHER_HW_ID), "{payload:?}");
    let hint = payload.hint.expect("a hint");
    assert!(hint.contains("--device"), "{hint}");
    assert_eq!(
        factory.board(PORT).with(|state| state.opens),
        0,
        "an ambiguous call opens no control port"
    );
    assert_eq!(
        factory.board(OTHER_PORT).with(|state| state.opens),
        0,
        "the second candidate's control port is opened no more than the first's"
    );
    assert_eq!(repls.board(PORT).with(|state| state.opens), 0);
    assert_eq!(
        repls.board(OTHER_PORT).with(|state| state.opens),
        0,
        "neither candidate's REPL is opened, so neither board is called"
    );

    finish(&endpoint, task, &base).await;
}

/// A bench with no control port and no selector is `channel-not-found` naming the
/// step that selects a board.
pub(super) async fn device_call_refuses_an_empty_bench_without_a_selector() {
    let base = scratch("call-empty-bench");
    let cwd = plain_cwd(&base, "work");
    let factory = Arc::new(FakeFactory::default());
    let bench = FakeBench::new(&[]);
    let repls = Arc::new(FakeRepls::default());
    let (endpoint, task, _log) =
        start_daemon_control(&base, control_with_repl(&factory, &bench, &repls)).await;
    let mut client = Client::connect(&endpoint).await;

    let payload = failure(call_from(&mut client, &cwd, None, 1).await);
    assert_eq!(payload.kind, ErrorKind::ChannelNotFound);
    assert!(
        payload
            .message
            .contains("no board enumerates a control port"),
        "{payload:?}"
    );
    let hint = payload.hint.expect("a hint");
    assert!(hint.contains("--device"), "{hint}");
    assert_eq!(repls.board(PORT).with(|state| state.opens), 0);

    finish(&endpoint, task, &base).await;
}

/// The pre-change request - a `hw_id` member instead of `device` - is refused as
/// an invalid request before any turn, so a stale client can never be read as
/// naming no board and call the bench's only one.
pub(super) async fn device_call_refuses_a_request_carrying_hw_id() {
    let base = scratch("call-hw-id-member");
    let cwd = plain_cwd(&base, "work");
    let factory = Arc::new(FakeFactory::default());
    let bench = FakeBench::new(&[(HW_ID, PORT)]);
    let repls = Arc::new(FakeRepls::default());
    let (endpoint, task, _log) =
        start_daemon_control(&base, control_with_repl(&factory, &bench, &repls)).await;
    let mut client = Client::connect(&endpoint).await;

    let response = call(
        &mut client,
        METHOD_DEVICE_RUN,
        json!({"hw_id": HW_ID, "function": "step", "cwd": cwd.display().to_string()}),
        1,
    )
    .await;
    let error = response.error.expect("an error response");
    assert_eq!(error.code, INVALID_REQUEST, "{error:?}");
    let payload = error.data.expect("a structured payload");
    assert_eq!(payload.kind, ErrorKind::InvalidRequest);
    assert!(payload.message.contains("device.run"), "{payload:?}");
    assert_eq!(
        factory.board(PORT).with(|state| state.opens),
        0,
        "a refused request serves no turn"
    );
    assert_eq!(repls.board(PORT).with(|state| state.opens), 0);

    finish(&endpoint, task, &base).await;
}

/// A cold request waits for the periodic sweep's fill instead of reading the
/// package itself: with warming enabled, the sweep's `fs.get` is the session's only
/// package read, and the call answers as soon as that fill lands. The REPL sits on
/// this session, so either the warm-up or the call itself makes the one delivery
/// (turn order decides); what the request must not do is add a read or a session.
pub(super) async fn device_call_waits_for_the_enumerations_fill() {
    let base = scratch("call-cold-fill");
    let cwd = plain_cwd(&base, "work");
    let factory = Arc::new(FakeFactory::default());
    let bench = FakeBench::new(&[(HW_ID, PORT)]);
    let repls = Arc::new(FakeRepls::default());
    let repl = repls.board(PORT);
    let board = factory.board(PORT);
    board.with_mut(|state| {
        state.get = Some(Ok(published_package(b"def step():\n    print('board')\n")));
    });
    board.gate.hold();
    let (endpoint, task, _log) = start_daemon_control_warming(
        &base,
        Arc::new(hand_daemon::SystemDiscovery),
        control_with_repl(&factory, &bench, &repls),
        WARM,
    )
    .await;
    let mut client = Client::connect(&endpoint).await;

    client
        .send_with(
            METHOD_DEVICE_RUN,
            json!({"function": "step", "cwd": cwd.display().to_string()}),
            1,
        )
        .await;
    wait_until("the sweep's fill to reach the board", || {
        board.with(|state| state.events.contains(&"get"))
    })
    .await;
    assert!(
        client.read_optional(QUIET).await.is_none(),
        "the cold call waits behind the fill instead of answering from an empty cache"
    );
    assert_eq!(
        board.with(|state| state.opens),
        1,
        "the call opened no session of its own: the sweep's fill did"
    );
    assert_eq!(
        board.with(|state| { state.events.iter().filter(|event| **event == "get").count() }),
        1,
        "one fill read is in flight, and the waiting call adds none"
    );

    board.gate.release();
    let response = client.read_optional(WAIT).await.expect("the call answers");
    assert!(response.error.is_none(), "{response:?}");
    let answer: DeviceRunResult =
        serde_json::from_value(response.result.expect("a result")).expect("a call result");
    assert_eq!(answer.hw_id, HW_ID);
    assert_eq!(answer.source, CallSource::Board);
    assert_eq!(answer.document, PACKAGE_PATH);
    assert_eq!(answer.script, PACKAGE_PATH);
    assert_eq!(answer.stdout, "hello\n");
    assert_eq!(
        repl.with(|state| state.scripts.clone()),
        [b"def step():\n    print('board')\n".to_vec()],
        "exactly one delivery of the board's script"
    );
    assert_eq!(
        repl.with(|state| state.functions.clone()),
        ["step".to_owned()]
    );
    assert_eq!(
        board.with(|state| state.events.iter().filter(|event| **event == "get").count()),
        1,
        "the fill was the only package read: the call performed no read of its own"
    );
    assert_eq!(board.with(|state| state.opens), 1, "one session");

    finish(&endpoint, task, &base).await;
}

/// An expired budget is `channel-client-too-slow`, not a package fault and not a
/// truncated success.
pub(super) async fn device_call_reports_an_expired_budget_as_channel_client_too_slow() {
    let base = scratch("call-expired");
    let cwd = plain_cwd(&base, "work");
    let factory = Arc::new(FakeFactory::default());
    let bench = FakeBench::new(&[(HW_ID, PORT)]);
    let repls = Arc::new(FakeRepls::default());
    factory.board(PORT).with_mut(|state| {
        state.get = Some(Ok(published_package(
            b"def step():\n    while True:\n        pass\n",
        )))
    });
    repls
        .board(PORT)
        .with_mut(|state| state.answer = Some(Err(ReplError::Expired { delivered: false })));
    let (endpoint, task, _log) =
        start_daemon_control(&base, control_with_repl(&factory, &bench, &repls)).await;
    let mut client = Client::connect(&endpoint).await;

    read_package(&mut client, HW_ID, 1).await;

    let response = call_from(&mut client, &cwd, Some(HW_ID), 2).await;
    assert!(response.result.is_none(), "an expiry reports no stdout");
    let payload = response
        .error
        .expect("an error response")
        .data
        .expect("a structured payload");
    assert_eq!(payload.kind, ErrorKind::ChannelClientTooSlow);
    assert!(
        payload.message.contains("5 s call budget"),
        "the failure names the budget: {payload:?}"
    );
    assert!(
        payload.message.contains("interrupted"),
        "the failure says the exchange was interrupted: {payload:?}"
    );

    finish(&endpoint, task, &base).await;
}

/// stdout is decoded as UTF-8 with invalid sequences replaced, because a JSON
/// string cannot carry arbitrary bytes.
pub(super) async fn device_call_decodes_its_output_lossily() {
    let base = scratch("call-lossy");
    let cwd = plain_cwd(&base, "work");
    let factory = Arc::new(FakeFactory::default());
    let bench = FakeBench::new(&[(HW_ID, PORT)]);
    let repls = Arc::new(FakeRepls::default());
    factory.board(PORT).with_mut(|state| {
        state.get = Some(Ok(published_package(b"def step():\n    print('board')\n")));
    });
    repls.board(PORT).with_mut(|state| {
        state.answer = Some(Ok(ReplReply {
            stdout: vec![0xff, 0xfe, b'A', b'\n'],
            ..ReplReply::default()
        }));
    });
    let (endpoint, task, _log) =
        start_daemon_control(&base, control_with_repl(&factory, &bench, &repls)).await;
    let mut client = Client::connect(&endpoint).await;

    read_package(&mut client, HW_ID, 1).await;

    let response = call_from(&mut client, &cwd, Some(HW_ID), 2).await;
    assert!(response.error.is_none(), "{response:?}");
    let result = response.result.expect("a result");
    let answer: DeviceRunResult = serde_json::from_value(result).expect("a call result");
    assert_eq!(answer.function, "step");
    assert!(answer.injected);
    assert_eq!(
        answer.stdout,
        String::from_utf8_lossy(&[0xff, 0xfe, b'A', b'\n']),
        "the replaced reading travels, not the bytes"
    );
    assert_eq!(answer.stdout, "\u{fffd}\u{fffd}A\n");

    finish(&endpoint, task, &base).await;
}

/// A truncated capture reports `truncated: true` and answers success.
pub(super) async fn device_call_reports_a_truncated_capture() {
    let base = scratch("call-truncated");
    let cwd = plain_cwd(&base, "work");
    let factory = Arc::new(FakeFactory::default());
    let bench = FakeBench::new(&[(HW_ID, PORT)]);
    let repls = Arc::new(FakeRepls::default());
    factory.board(PORT).with_mut(|state| {
        state.get = Some(Ok(published_package(b"def step():\n    print('board')\n")));
    });
    repls.board(PORT).with_mut(|state| {
        state.answer = Some(Ok(ReplReply {
            stdout: b"cut".to_vec(),
            truncated: true,
            ..ReplReply::default()
        }));
    });
    let (endpoint, task, _log) =
        start_daemon_control(&base, control_with_repl(&factory, &bench, &repls)).await;
    let mut client = Client::connect(&endpoint).await;

    read_package(&mut client, HW_ID, 1).await;

    let response = call_from(&mut client, &cwd, Some(HW_ID), 2).await;
    assert!(response.error.is_none(), "{response:?}");
    let answer: DeviceRunResult =
        serde_json::from_value(response.result.expect("a result")).expect("a call result");
    assert_eq!(answer.function, "step");
    assert!(answer.injected);
    assert!(answer.truncated);
    assert_eq!(answer.stdout, "cut");

    finish(&endpoint, task, &base).await;
}

/// The call is one turn of the board's session: it waits for the provision queued
/// ahead of it and does not delay another board.
pub(super) async fn device_call_waits_for_the_boards_queue_and_not_for_another_board() {
    let base = scratch("call-serialized");
    let cwd = plain_cwd(&base, "work");
    let other_cwd = plain_cwd(&base, "other");
    let factory = Arc::new(FakeFactory::default());
    let bench = FakeBench::new(&[(HW_ID, PORT), (OTHER_HW_ID, OTHER_PORT)]);
    let repls = Arc::new(FakeRepls::default());
    let repl = repls.board(PORT);
    let board = factory.board(PORT);
    let script = b"def step():\n    print('board')\n";
    board.with_mut(|state| {
        state.get = Some(Ok(published_package(script)));
    });
    factory.board(OTHER_PORT).with_mut(|state| {
        state.get = Some(Ok(published_package(b"def step():\n    print('other')\n")))
    });
    let (endpoint, task, _log) =
        start_daemon_control(&base, control_with_repl(&factory, &bench, &repls)).await;

    let mut filling = Client::connect(&endpoint).await;
    read_package(&mut filling, OTHER_HW_ID, 1).await;
    read_package(&mut filling, HW_ID, 2).await;
    drop(filling);

    board.gate.hold();

    let mut provisioning = Client::connect(&endpoint).await;
    provisioning
        .send_with(
            METHOD_DEVICE_PROVISION,
            json!({
                "hw_id": HW_ID,
                "path": PACKAGE_PATH,
                "data": Bytes::from_bytes(&published_package(script)).as_str(),
            }),
            2,
        )
        .await;
    wait_until("the write to start", || {
        board.with(|state| state.events.contains(&"put"))
    })
    .await;

    let mut calling = Client::connect(&endpoint).await;
    calling
        .send_with(
            METHOD_DEVICE_RUN,
            json!({"device": HW_ID, "function": "step", "cwd": cwd.display().to_string()}),
            3,
        )
        .await;
    assert!(
        calling.read_optional(QUIET).await.is_none(),
        "the call may not be served inside the provision turn"
    );
    assert!(
        repl.with(|state| state.scripts.is_empty()),
        "no REPL exchange lands between the write and the read-back"
    );

    let mut asking = Client::connect(&endpoint).await;
    let other = tokio::time::timeout(
        WAIT,
        call(
            &mut asking,
            METHOD_DEVICE_RUN,
            json!({"device": OTHER_HW_ID, "function": "step", "cwd": other_cwd.display().to_string()}),
            4,
        ),
    )
    .await
    .expect("the other board must not wait");
    assert!(other.error.is_none(), "{other:?}");
    let other: DeviceRunResult =
        serde_json::from_value(other.result.expect("a result")).expect("a call result");
    assert_eq!(other.function, "step");
    assert!(other.injected);

    board.gate.release();
    let provisioned = provisioning
        .read_optional(WAIT)
        .await
        .expect("the provision answers");
    assert!(provisioned.error.is_none(), "{provisioned:?}");
    let answered = calling.read_optional(WAIT).await.expect("the call answers");
    assert!(answered.error.is_none(), "{answered:?}");
    let answered: DeviceRunResult =
        serde_json::from_value(answered.result.expect("a result")).expect("a call result");
    assert_eq!(answered.function, "step");
    assert!(answered.injected);
    assert_eq!(
        board.with(|state| state.events.iter().filter(|event| **event == "get").count()),
        2,
        "the one fill read stands ahead of the provision, and the queued call resolved \
         from the cache without a package read of its own"
    );
    assert_eq!(repl.with(|state| state.scripts.len()), 1);

    finish(&endpoint, task, &base).await;
}

/// Two calls of one board deliver the script once and reuse the REPL handle, and a
/// dropped session frees it.
pub(super) async fn device_call_delivers_once_and_stop_frees_the_repl() {
    let base = scratch("call-reuse");
    let cwd = plain_cwd(&base, "work");
    let factory = Arc::new(FakeFactory::default());
    let bench = FakeBench::new(&[(HW_ID, PORT)]);
    let repls = Arc::new(FakeRepls::default());
    factory.board(PORT).with_mut(|state| {
        state.get = Some(Ok(published_package(b"def step():\n    print('board')\n")));
    });
    let repl = repls.board(PORT);
    let (endpoint, task, _log) =
        start_daemon_control(&base, control_with_repl(&factory, &bench, &repls)).await;
    let mut client = Client::connect(&endpoint).await;

    read_package(&mut client, HW_ID, 1).await;

    repl.with_mut(|state| {
        state.answer = Some(Ok(ReplReply {
            stdout: b"1\n".to_vec(),
            ..ReplReply::default()
        }));
    });
    let first: DeviceRunResult = serde_json::from_value(
        call_from(&mut client, &cwd, Some(HW_ID), 2)
            .await
            .result
            .expect("a result"),
    )
    .expect("a call result");
    assert!(first.injected, "the first call delivers the script");
    assert_eq!(first.stdout, "1\n");

    repl.with_mut(|state| {
        state.answer = Some(Ok(ReplReply {
            stdout: b"2\n".to_vec(),
            ..ReplReply::default()
        }));
    });
    let second: DeviceRunResult = serde_json::from_value(
        call_from(&mut client, &cwd, Some(HW_ID), 3)
            .await
            .result
            .expect("a result"),
    )
    .expect("a call result");
    assert!(!second.injected, "unchanged bytes are not delivered again");
    assert_eq!(
        second.stdout, "2\n",
        "the state the first call built remains"
    );

    assert_eq!(repl.with(|state| state.opens), 1, "one open for both calls");
    assert_eq!(repl.with(|state| state.scripts.len()), 1);
    assert_eq!(repl.with(|state| state.drops), 0);

    drop(client);
    shut_down(&endpoint).await;
    task.await.expect("the daemon task").expect("a clean stop");
    wait_until("the daemon stop to free the session", || {
        repl.with(|state| state.drops) == 1
    })
    .await;
    let _ = std::fs::remove_dir_all(base.path());
}

/// A changed package travels again: an explicit read refreshes the cache, so
/// the function comes from the new bytes.
pub(super) async fn device_call_delivers_a_changed_script_again() {
    let base = scratch("call-changed");
    let cwd = plain_cwd(&base, "work");
    let factory = Arc::new(FakeFactory::default());
    let bench = FakeBench::new(&[(HW_ID, PORT)]);
    let repls = Arc::new(FakeRepls::default());
    let board = factory.board(PORT);
    board.with_mut(|state| {
        state.get = Some(Ok(published_package(b"def step():\n    print('one')\n")));
    });
    let repl = repls.board(PORT);
    let (endpoint, task, _log) =
        start_daemon_control(&base, control_with_repl(&factory, &bench, &repls)).await;
    let mut client = Client::connect(&endpoint).await;

    read_package(&mut client, HW_ID, 1).await;

    let first: DeviceRunResult = serde_json::from_value(
        call_from(&mut client, &cwd, Some(HW_ID), 2)
            .await
            .result
            .expect("a result"),
    )
    .expect("a call result");
    assert!(first.injected);

    board.with_mut(|state| {
        state.get = Some(Ok(published_package(b"def step():\n    print('two')\n")));
    });
    read_package(&mut client, HW_ID, 3).await;

    let second: DeviceRunResult = serde_json::from_value(
        call_from(&mut client, &cwd, Some(HW_ID), 4)
            .await
            .result
            .expect("a result"),
    )
    .expect("a call result");
    assert!(second.injected, "changed bytes are delivered again");
    assert_eq!(repl.with(|state| state.scripts.len()), 2);
    assert_ne!(
        repl.with(|state| state.scripts[0].clone()),
        repl.with(|state| state.scripts[1].clone()),
        "the second delivery carries the new bytes"
    );

    finish(&endpoint, task, &base).await;
}

/// A local document whose `model` differs from the package's is refused, naming the
/// document and both models; two directories holding the board's model each run
/// their own script against one daemon.
pub(super) async fn device_call_resolves_the_requests_own_document() {
    let base = scratch("call-local-documents");
    let script = b"def step():\n    print('board')\n";
    let factory = Arc::new(FakeFactory::default());
    let bench = FakeBench::new(&[(HW_ID, PORT)]);
    let repls = Arc::new(FakeRepls::default());
    factory.board(PORT).with_mut(|state| {
        state.get = Some(Ok(published_package(script)));
    });
    let repl = repls.board(PORT);
    let (endpoint, task, _log) =
        start_daemon_control(&base, control_with_repl(&factory, &bench, &repls)).await;
    let mut client = Client::connect(&endpoint).await;

    read_package(&mut client, HW_ID, 1).await;

    let mismatched = local_cwd(&base, "other-product", "rearlock-bl618", script);
    let payload = failure(call_from(&mut client, &mismatched, Some(HW_ID), 2).await);
    assert_eq!(payload.kind, ErrorKind::ConfigInvalid);
    assert!(
        payload.message.contains("rearlock-bl618") && payload.message.contains("`lock`"),
        "both models are named: {payload:?}"
    );
    assert!(
        payload.message.contains("plugin.json"),
        "the local document is named: {payload:?}"
    );
    assert!(repl.with(|state| state.scripts.is_empty()), "nothing ran");

    let first_cwd = local_cwd(&base, "first", "lock", b"def step():\n    print('one')\n");
    let second_cwd = local_cwd(&base, "second", "lock", b"def step():\n    print('two')\n");
    let first: DeviceRunResult = serde_json::from_value(
        call_from(&mut client, &first_cwd, Some(HW_ID), 3)
            .await
            .result
            .expect("a result"),
    )
    .expect("a call result");
    assert_eq!(first.source, CallSource::Local);
    assert_eq!(
        first.document,
        first_cwd
            .join(".hand")
            .join("plugin.json")
            .display()
            .to_string()
    );
    assert!(first.injected, "the first directory's bytes were delivered");

    let second: DeviceRunResult = serde_json::from_value(
        call_from(&mut client, &second_cwd, Some(HW_ID), 4)
            .await
            .result
            .expect("a result"),
    )
    .expect("a call result");
    assert_eq!(second.source, CallSource::Local);
    assert_eq!(
        second.document,
        second_cwd
            .join(".hand")
            .join("plugin.json")
            .display()
            .to_string(),
        "each answer names the document its own directory carried"
    );
    assert!(
        second.injected,
        "different bytes are a delivery, even though the model matches"
    );
    assert_eq!(
        repl.with(|state| state.scripts.len()),
        2,
        "two deliveries, one per directory's script"
    );
    assert_ne!(
        repl.with(|state| state.scripts[0].clone()),
        repl.with(|state| state.scripts[1].clone())
    );

    finish(&endpoint, task, &base).await;
}

/// The board copy and the local file are one script: bytes already delivered from
/// the package are not delivered again when the same bytes are named locally.
pub(super) async fn device_call_treats_board_and_local_bytes_as_one_script() {
    let base = scratch("call-board-local-same");
    let shared = b"def step():\n    print('shared')\n";
    let board_cwd = plain_cwd(&base, "board-work");
    let local_cwd = local_cwd(&base, "local-work", "lock", shared);

    let factory = Arc::new(FakeFactory::default());
    let bench = FakeBench::new(&[(HW_ID, PORT)]);
    let repls = Arc::new(FakeRepls::default());
    factory.board(PORT).with_mut(|state| {
        state.get = Some(Ok(published_package(shared)));
    });
    let repl = repls.board(PORT);
    let (endpoint, task, _log) =
        start_daemon_control(&base, control_with_repl(&factory, &bench, &repls)).await;
    let mut client = Client::connect(&endpoint).await;

    read_package(&mut client, HW_ID, 1).await;

    let first: DeviceRunResult = serde_json::from_value(
        call_from(&mut client, &board_cwd, Some(HW_ID), 2)
            .await
            .result
            .expect("a result"),
    )
    .expect("a call result");
    assert_eq!(first.source, CallSource::Board);
    assert!(first.injected, "the board copy is delivered first");

    let second: DeviceRunResult = serde_json::from_value(
        call_from(&mut client, &local_cwd, Some(HW_ID), 3)
            .await
            .result
            .expect("a result"),
    )
    .expect("a call result");
    assert_eq!(
        second.source,
        CallSource::Local,
        "the same bytes now come from the local document"
    );
    assert!(
        !second.injected,
        "the local copy of the delivered bytes is not delivered again"
    );
    assert_eq!(
        repl.with(|state| state.scripts.len()),
        1,
        "exactly one delivery covered both sources"
    );

    finish(&endpoint, task, &base).await;
}

/// A delivery that raises records no digest, so the next call delivers again.
pub(super) async fn device_call_redelivers_after_a_raised_delivery() {
    let base = scratch("call-delivery-raised");
    let cwd = local_cwd(
        &base,
        "product",
        "lock",
        b"def step():\n    print('local')\n",
    );
    let factory = Arc::new(FakeFactory::default());
    let bench = FakeBench::new(&[(HW_ID, PORT)]);
    let repls = Arc::new(FakeRepls::default());
    let repl = repls.board(PORT);
    repl.answer_delivery_failure(ReplReply {
        stderr: b"Traceback (most recent call last):\nValueError: bad\n".to_vec(),
        ..ReplReply::default()
    });
    let board = factory.board(PORT);
    board.with_mut(|state| {
        state.get = Some(Ok(published_package(b"def step():\n    print('board')\n")));
    });
    let (endpoint, task, _log) =
        start_daemon_control(&base, control_with_repl(&factory, &bench, &repls)).await;
    let mut client = Client::connect(&endpoint).await;

    read_package(&mut client, HW_ID, 1).await;

    let payload = failure(call_from(&mut client, &cwd, Some(HW_ID), 2).await);
    assert_eq!(payload.kind, ErrorKind::ConfigInvalid);
    assert!(
        payload.message.contains("the script"),
        "a failed delivery names the script: {payload:?}"
    );

    let second: DeviceRunResult = serde_json::from_value(
        call_from(&mut client, &cwd, Some(HW_ID), 3)
            .await
            .result
            .expect("a result"),
    )
    .expect("a call result");
    assert!(
        second.injected,
        "no digest was recorded for the failed delivery"
    );
    assert_eq!(repl.with(|state| state.scripts.len()), 2);

    finish(&endpoint, task, &base).await;
}

/// A raised call keeps the handle and the digest, so the next call skips the
/// delivery even though the first answer was a failure.
pub(super) async fn device_call_a_raised_call_keeps_the_digest() {
    let base = scratch("call-call-raised");
    let cwd = plain_cwd(&base, "work");
    let factory = Arc::new(FakeFactory::default());
    let bench = FakeBench::new(&[(HW_ID, PORT)]);
    let repls = Arc::new(FakeRepls::default());
    let board = factory.board(PORT);
    board.with_mut(|state| {
        state.get = Some(Ok(published_package(b"def step():\n    print('board')\n")));
    });
    let repl = repls.board(PORT);
    repl.with_mut(|state| {
        state.answer = Some(Ok(ReplReply {
            stderr: b"Traceback (most recent call last):\nValueError: bad\n".to_vec(),
            ..ReplReply::default()
        }));
    });
    let (endpoint, task, _log) =
        start_daemon_control(&base, control_with_repl(&factory, &bench, &repls)).await;
    let mut client = Client::connect(&endpoint).await;

    read_package(&mut client, HW_ID, 1).await;

    let payload = failure(call_from(&mut client, &cwd, Some(HW_ID), 2).await);
    assert_eq!(payload.kind, ErrorKind::ConfigInvalid);
    assert!(
        payload.message.contains("the function `step`"),
        "a raised call names the function: {payload:?}"
    );

    let second: DeviceRunResult = serde_json::from_value(
        call_from(&mut client, &cwd, Some(HW_ID), 3)
            .await
            .result
            .expect("a result"),
    )
    .expect("a call result");
    assert!(!second.injected, "the raised call kept the digest");
    assert_eq!(repl.with(|state| state.scripts.len()), 1);

    finish(&endpoint, task, &base).await;
}

/// A dropped REPL handle loses its digest, so the next call delivers again.
pub(super) async fn device_call_redelivers_after_a_dropped_handle() {
    let base = scratch("call-dropped-handle");
    let cwd = plain_cwd(&base, "work");
    let factory = Arc::new(FakeFactory::default());
    let bench = FakeBench::new(&[(HW_ID, PORT)]);
    let repls = Arc::new(FakeRepls::default());
    factory.board(PORT).with_mut(|state| {
        state.get = Some(Ok(published_package(b"def step():\n    print('board')\n")));
    });
    let repl = repls.board(PORT);
    repl.with_mut(|state| {
        state.answer = Some(Err(ReplError::Offline("the port went away".to_owned())))
    });
    let (endpoint, task, _log) =
        start_daemon_control(&base, control_with_repl(&factory, &bench, &repls)).await;
    let mut client = Client::connect(&endpoint).await;

    read_package(&mut client, HW_ID, 1).await;

    let payload = failure(call_from(&mut client, &cwd, Some(HW_ID), 2).await);
    assert_eq!(payload.kind, ErrorKind::ChannelOffline);

    let second: DeviceRunResult = serde_json::from_value(
        call_from(&mut client, &cwd, Some(HW_ID), 3)
            .await
            .result
            .expect("a result"),
    )
    .expect("a call result");
    assert!(
        second.injected,
        "the fresh handle delivers the script again"
    );
    assert_eq!(repl.with(|state| state.opens), 2);
    assert_eq!(repl.with(|state| state.scripts.len()), 2);

    finish(&endpoint, task, &base).await;
}

/// One delivery resets the board's VM exactly once, and the script travels after
/// that reset.
pub(super) async fn device_call_resets_the_vm_for_its_delivery() {
    let base = scratch("call-reset-once");
    let cwd = plain_cwd(&base, "work");
    let factory = Arc::new(FakeFactory::default());
    let bench = FakeBench::new(&[(HW_ID, PORT)]);
    let repls = Arc::new(FakeRepls::default());
    factory.board(PORT).with_mut(|state| {
        state.get = Some(Ok(published_package(b"def step():\n    print('board')\n")));
    });
    let repl = repls.board(PORT);
    let (endpoint, task, _log) =
        start_daemon_control(&base, control_with_repl(&factory, &bench, &repls)).await;
    let mut client = Client::connect(&endpoint).await;

    read_package(&mut client, HW_ID, 1).await;

    let answer: DeviceRunResult = serde_json::from_value(
        call_from(&mut client, &cwd, Some(HW_ID), 2)
            .await
            .result
            .expect("a result"),
    )
    .expect("a call result");
    assert!(answer.injected, "the first call delivers the script");
    assert_eq!(repl.with(|state| state.scripts.len()), 1);
    assert_eq!(
        repl.with(|state| state.resets),
        1,
        "one delivery resets the VM exactly once"
    );

    finish(&endpoint, task, &base).await;
}

/// A call whose bytes match the held digest resets nothing, so the VM the
/// delivery before it built is still the one the function sees.
pub(super) async fn device_call_a_digest_hit_resets_nothing() {
    let base = scratch("call-digest-no-reset");
    let cwd = plain_cwd(&base, "work");
    let factory = Arc::new(FakeFactory::default());
    let bench = FakeBench::new(&[(HW_ID, PORT)]);
    let repls = Arc::new(FakeRepls::default());
    factory.board(PORT).with_mut(|state| {
        state.get = Some(Ok(published_package(
            b"counter = 0\ndef step():\n    return counter\n",
        )));
    });
    let repl = repls.board(PORT);
    let (endpoint, task, _log) =
        start_daemon_control(&base, control_with_repl(&factory, &bench, &repls)).await;
    let mut client = Client::connect(&endpoint).await;

    read_package(&mut client, HW_ID, 1).await;

    let first: DeviceRunResult = serde_json::from_value(
        call_from(&mut client, &cwd, Some(HW_ID), 2)
            .await
            .result
            .expect("a result"),
    )
    .expect("a call result");
    assert!(first.injected, "the first call delivers the script");
    assert_eq!(repl.with(|state| state.resets), 1);

    let second: DeviceRunResult = serde_json::from_value(
        call_from(&mut client, &cwd, Some(HW_ID), 3)
            .await
            .result
            .expect("a result"),
    )
    .expect("a call result");
    assert!(!second.injected, "unchanged bytes are not delivered again");
    assert_eq!(
        repl.with(|state| state.resets),
        1,
        "a digest hit sends no reset at all"
    );
    assert_eq!(repl.with(|state| state.scripts.len()), 1);

    finish(&endpoint, task, &base).await;
}

/// A soft reset that answers no prompt is a lost exchange: the call fails as
/// `channel-offline`, only the handle and its digest are dropped, and the session
/// answers the next request.
pub(super) async fn device_call_a_lost_reset_drops_the_handle_and_keeps_the_session() {
    let base = scratch("call-lost-reset");
    let cwd = plain_cwd(&base, "work");
    let factory = Arc::new(FakeFactory::default());
    let bench = FakeBench::new(&[(HW_ID, PORT)]);
    let repls = Arc::new(FakeRepls::default());
    let board = factory.board(PORT);
    board.with_mut(|state| {
        state.get = Some(Ok(published_package(b"def step():\n    print('board')\n")));
    });
    let repl = repls.board(PORT);
    repl.fail_next_reset("no raw REPL prompt after the soft reset within 1000 ms");
    let (endpoint, task, _log) =
        start_daemon_control(&base, control_with_repl(&factory, &bench, &repls)).await;
    let mut client = Client::connect(&endpoint).await;

    read_package(&mut client, HW_ID, 1).await;

    let payload = failure(call_from(&mut client, &cwd, Some(HW_ID), 2).await);
    assert_eq!(payload.kind, ErrorKind::ChannelOffline);
    assert!(
        payload.message.contains("soft reset"),
        "the failure names the reset: {payload:?}"
    );
    assert!(
        repl.with(|state| state.scripts.is_empty()),
        "a reset that never answered delivered no script"
    );
    assert!(
        repl.with(|state| state.functions.is_empty()),
        "the call expression was never sent"
    );

    let second: DeviceRunResult = serde_json::from_value(
        call_from(&mut client, &cwd, Some(HW_ID), 3)
            .await
            .result
            .expect("a result"),
    )
    .expect("a call result");
    assert!(
        second.injected,
        "the fresh handle delivers the script again"
    );
    assert_eq!(
        repl.with(|state| state.drops),
        1,
        "the failed turn dropped it"
    );
    assert_eq!(
        repl.with(|state| state.opens),
        2,
        "the next call opened a fresh one"
    );
    assert_eq!(
        repl.with(|state| state.resets),
        2,
        "its delivery reset once"
    );
    assert_eq!(repl.with(|state| state.scripts.len()), 1);
    assert_eq!(
        board.with(|state| state.opens),
        1,
        "the session's control port stayed held"
    );

    finish(&endpoint, task, &base).await;
}
