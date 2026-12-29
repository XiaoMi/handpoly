//! Native lifecycle regressions; expected cleanup failures stay in subordinate captures.

mod common;
use common::process::{cleanup_reserve, Child, Command, Registry};
use std::io::Write;
use std::process::Stdio;
use std::time::{Duration, Instant};

fn serial() -> std::sync::MutexGuard<'static, ()> {
    static SERIAL: std::sync::Mutex<()> = std::sync::Mutex::new(());
    SERIAL
        .lock()
        .unwrap_or_else(std::sync::PoisonError::into_inner)
}

fn fixture(mode: &str) -> Command {
    let mut command = Command::new(hand_test_support::fixtures::process_fixture().unwrap());
    command.args([mode, "30000"]);
    command
}

/// A stand-in stop request: it records that it was entered and never answers.
fn unanswered_stop(record: &std::path::Path) -> Command {
    let mut command = Command::new(hand_test_support::fixtures::process_fixture().unwrap());
    command.arg("stop-unanswered").arg(record);
    command
}

#[test]
fn stand_in_shutdown_confirms_worker_io_release() {
    let _serial = serial();
    let start = Instant::now();
    let sandbox = common::Sandbox::new("bounded-stand-in");
    let root = sandbox.root().to_owned();
    let mut server = common::StandInServer::start(&sandbox, |_| async {});
    server.shutdown().unwrap();
    server.shutdown().unwrap();
    sandbox.shutdown().unwrap();
    assert!(!root.exists());
    assert!(start.elapsed() < Duration::from_secs(2));
    println!("stand_in_shutdown_confirms_worker_io_release cases=1 listener-tasks-runtime-released=true idempotent=true elapsed={:?}", start.elapsed());
}

#[test]
fn worker_cleanup_timeout_retains_completion_until_checked_retry() {
    let _serial = serial();
    let owners = Registry::default();
    let (release, gate) = std::sync::mpsc::channel();
    let (started, ready) = std::sync::mpsc::channel();
    let (completed, completion) = std::sync::mpsc::channel();
    let finished = std::sync::Arc::new(std::sync::atomic::AtomicBool::new(false));
    let observed = std::sync::Arc::clone(&finished);
    let worker = std::thread::spawn(move || {
        started.send(()).unwrap();
        gate.recv().unwrap();
        observed.store(true, std::sync::atomic::Ordering::Release);
        completed.send(()).unwrap();
    });
    common::threads::ThreadResource::retain(&owners, worker, completion, || {}).into_registry();
    ready.recv_timeout(Duration::from_secs(2)).unwrap();
    let start = Instant::now();
    let error = owners
        .shutdown(start + Duration::from_millis(20))
        .unwrap_err();
    assert_eq!(error.kind(), std::io::ErrorKind::TimedOut);
    assert!(start.elapsed() < Duration::from_millis(500));
    assert!(!finished.load(std::sync::atomic::Ordering::Acquire));
    assert_eq!(
        owners
            .resource_count(Instant::now() + Duration::from_secs(1))
            .unwrap(),
        1
    );
    release.send(()).unwrap();
    owners
        .shutdown(Instant::now() + Duration::from_secs(2))
        .unwrap();
    owners
        .shutdown(Instant::now() + Duration::from_secs(2))
        .unwrap();
    assert!(finished.load(std::sync::atomic::Ordering::Acquire));
    println!("worker_cleanup_timeout_retains_completion_until_checked_retry cases=1 timeout=true retained=true later-completion-confirmed=true idempotent=true elapsed={:?}", start.elapsed());
}

#[test]
fn shutdown_visits_resources_registered_during_listener_stop() {
    let owners = Registry::default();
    let mut registering = Some(owners.clone());
    let completed = std::sync::Arc::new(std::sync::atomic::AtomicBool::new(false));
    let observed = std::sync::Arc::clone(&completed);
    owners.register(move |_| {
        if let Some(owners) = registering.take() {
            let observed = std::sync::Arc::clone(&observed);
            owners.register(move |_| {
                observed.store(true, std::sync::atomic::Ordering::Release);
                Ok(())
            });
        }
        Ok(())
    });
    owners
        .shutdown(Instant::now() + Duration::from_secs(2))
        .unwrap();
    assert!(completed.load(std::sync::atomic::Ordering::Acquire));
    owners
        .shutdown(Instant::now() + Duration::from_secs(2))
        .unwrap();
    assert_eq!(
        owners
            .resource_count(Instant::now() + Duration::from_secs(2))
            .unwrap(),
        2
    );
    println!("shutdown_visits_resources_registered_during_listener_stop cases=1 late-connection-visited=true idempotent=true");
}

#[test]
fn idle_and_completed_child_scopes_have_checked_shutdown() {
    let _serial = serial();
    for completed_child in [false, true] {
        let sandbox = common::Sandbox::new("checked-idle-or-completed");
        let root = sandbox.root().to_owned();
        let mut server = common::StandInServer::start(&sandbox, |_| async {});
        let owners = sandbox.registry();
        if completed_child {
            let output = sandbox.run(&["--help"]);
            assert!(output.status.success());
            assert!(!output.stdout.is_empty());
        }
        assert_eq!(owners.live_roots().unwrap(), 0);
        assert_eq!(
            owners
                .retained_instances(Instant::now() + Duration::from_secs(2))
                .unwrap()
                .len(),
            usize::from(completed_child)
        );
        if !completed_child {
            server
                .shutdown_until(Instant::now() + Duration::from_secs(2))
                .unwrap();
        }
        sandbox.shutdown().unwrap();
        let expired = Instant::now();
        server.shutdown_until(expired).unwrap();
        owners.shutdown(expired).unwrap();
        sandbox.shutdown().unwrap();
        assert!(!root.exists());
        drop(server);
        drop(sandbox);
        assert!(!root.exists(), "Drop must not recreate failure artifacts");
        println!("idle_and_completed_child_scopes_have_checked_shutdown completed-child={completed_child} live-roots=0 listener-io-released=true expired-repeat=checked-success root-removed=true drop-no-failure-artifact=true");
    }
    println!("idle_and_completed_child_scopes_have_checked_shutdown cases=2");
}

#[test]
fn competing_checked_worker_cleanup_retains_owner_until_completion() {
    let _serial = serial();
    let sandbox = common::Sandbox::new("checked-cleanup-competition");
    let root = sandbox.root().to_owned();
    let owners = sandbox.registry();
    let deadline = Instant::now() + Duration::from_secs(2);
    let file = std::fs::File::create(root.join("worker-io")).unwrap();
    let (release, gate) = std::sync::mpsc::channel();
    let (started, ready) = std::sync::mpsc::channel();
    let (completed, completion) = std::sync::mpsc::channel();
    let released = std::sync::Arc::new(std::sync::atomic::AtomicBool::new(false));
    let observed = std::sync::Arc::clone(&released);
    let worker = std::thread::spawn(move || {
        gate.recv_timeout(deadline.saturating_duration_since(Instant::now()))
            .unwrap();
        drop(file);
        observed.store(true, std::sync::atomic::Ordering::Release);
        completed.send(()).unwrap();
    });
    let resource =
        common::threads::ThreadResource::retain(&owners, worker, completion, move || {
            started.send(()).unwrap();
        });
    let helpers = Registry::default();
    let checked_owners = owners.clone();
    let (checked, checked_result) = std::sync::mpsc::channel();
    let (helper_completed, helper_completion) = std::sync::mpsc::channel();
    let helper = std::thread::spawn(move || {
        let result = checked_owners.shutdown(deadline);
        checked.send(result).unwrap();
        helper_completed.send(()).unwrap();
    });
    let helper =
        common::threads::ThreadResource::retain(&helpers, helper, helper_completion, || {});
    // The stop callback runs while the first cleanup owns Core. The worker
    // cannot finish before this test releases its gate, so contention is certain.
    ready
        .recv_timeout(deadline.saturating_duration_since(Instant::now()))
        .unwrap();
    let before = Instant::now();
    let error = resource.shutdown_until(before).unwrap_err();
    assert_eq!(error.kind(), std::io::ErrorKind::TimedOut);
    assert!(before.elapsed() < Duration::from_millis(250));
    assert!(!released.load(std::sync::atomic::Ordering::Acquire));
    assert_eq!(owners.resource_count(deadline).unwrap(), 1);
    release.send(()).unwrap();
    checked_result
        .recv_timeout(deadline.saturating_duration_since(Instant::now()))
        .unwrap()
        .unwrap();
    helper.shutdown_until(deadline).unwrap();
    assert!(released.load(std::sync::atomic::Ordering::Acquire));
    let expired = Instant::now();
    resource.shutdown_until(expired).unwrap();
    owners.shutdown(expired).unwrap();
    sandbox.shutdown().unwrap();
    drop(resource);
    drop(sandbox);
    assert!(!root.exists());
    println!("competing_checked_worker_cleanup_retains_owner_until_completion cases=1 actual-core-contention=true exhausted-contender=TimedOut io-owned-until-release=true first-checked-cleanup=success expired-terminal-repeat=success root-removed=true");
}

#[test]
fn polling_cleanup_reserve_respects_quarter_and_limit() {
    let cases = [
        (Duration::from_secs(40), Duration::from_secs(10)),
        (Duration::from_secs(80), Duration::from_secs(10)),
        (Duration::from_millis(300), Duration::from_millis(75)),
        (Duration::from_millis(1), Duration::from_micros(250)),
        (Duration::ZERO, Duration::ZERO),
    ];
    for (attempt, expected) in cases {
        assert_eq!(cleanup_reserve(attempt), expected);
        println!("polling reserve attempt={attempt:?} reserved={expected:?}");
    }
    println!("polling_cleanup_reserve_respects_quarter_and_limit cases=5");
}

#[test]
fn direct_hang_is_bounded_timeout_not_output() {
    let _serial = serial();
    let start = Instant::now();
    let deadline = start + Duration::from_millis(900);
    let mut command = fixture("sleep");
    command
        .budget(Duration::from_millis(250))
        .deadline(deadline);
    let owners = command.registry();
    let error = command.output().unwrap_err();
    assert_eq!(error.kind(), std::io::ErrorKind::TimedOut);
    let elapsed = start.elapsed();
    assert!(
        elapsed < Duration::from_millis(1400),
        "combined deadline: {elapsed:?}"
    );
    assert_eq!(owners.live_roots().unwrap(), 0);
    owners.shutdown(deadline).unwrap();
    println!("direct_hang_is_bounded_timeout_not_output cases=1 elapsed={elapsed:?}");
}

fn released_record(path: &std::path::Path, deadline: Instant) -> String {
    loop {
        if let Ok(record) = std::fs::read_to_string(path) {
            return record;
        }
        assert!(
            Instant::now() < deadline,
            "the fixture never recorded its bounded release: {}",
            path.display()
        );
        std::thread::sleep(Duration::from_millis(20));
    }
}

#[test]
fn inherited_pipe_after_direct_exit_is_bounded() {
    let _serial = serial();
    let records = common::scratch_root("pipe-release");
    let record = records.join("released");
    let start = Instant::now();
    let deadline = start + Duration::from_millis(1400);
    let mut command =
        Command::new(hand_test_support::fixtures::process_fixture().expect("native fixture"));
    command
        .args(["pipe-starter"])
        .arg(&record)
        .budget(Duration::from_millis(650))
        .deadline(deadline);
    let owners = command.registry();
    let error = command.output().unwrap_err();
    assert_eq!(error.kind(), std::io::ErrorKind::TimedOut);
    assert!(
        error.to_string().contains("FIXTURE_STARTER_EXIT"),
        "direct exit marker must be captured"
    );
    assert_eq!(
        owners.root_exit_codes().unwrap(),
        vec![Some(0)],
        "the direct child really exited zero, not killed"
    );
    let elapsed = start.elapsed();
    assert!(
        elapsed < Duration::from_millis(1800),
        "inherited pipe exceeded enclosing deadline: {elapsed:?}"
    );
    owners.shutdown(deadline).unwrap();
    let released = released_record(&record, Instant::now() + Duration::from_secs(10));
    assert!(
        released.starts_with("FIXTURE_RELEASED "),
        "the inherited writer released itself: {released:?}"
    );
    std::fs::remove_dir_all(&records).unwrap();
    println!("inherited_pipe_after_direct_exit_is_bounded cases=1 direct_exit=0 descendant-held-pipe=true elapsed={elapsed:?} released=true");
}

#[test]
fn both_streams_larger_than_a_pipe_buffer_are_captured_completely() {
    let _serial = serial();
    const CHUNK: usize = 64 * 1024;
    const TOTAL: usize = CHUNK * 4;
    let deadline = Instant::now() + Duration::from_secs(20);
    let mut command = fixture("progress");
    command.deadline(deadline);
    let output = command.output().unwrap();
    assert!(output.status.success(), "the fixture exits zero");
    assert_eq!(
        output.stderr.len(),
        TOTAL,
        "stderr is captured completely, not truncated at a pipe buffer"
    );
    assert!(output.stderr.iter().all(|byte| *byte == b'x'));
    let stdout = String::from_utf8_lossy(&output.stdout);
    assert!(
        output.stdout.len() > TOTAL,
        "stdout holds every byte plus the marker: {}",
        output.stdout.len()
    );
    assert!(
        stdout.contains(&format!("FIXTURE_PROGRESS {TOTAL}")),
        "no stdout byte was lost: {stdout:?}"
    );
    println!("both_streams_larger_than_a_pipe_buffer_are_captured_completely cases=1 total={TOTAL} per-stream=true");
}

#[test]
fn killed_expected_failure_code_cannot_be_completed_output() {
    let _serial = serial();
    let start = Instant::now();
    let deadline = start + Duration::from_millis(1000);
    let mut command = fixture("sleep");
    command
        .budget(Duration::from_millis(250))
        .deadline(deadline);
    let owners = command.registry();
    assert_eq!(
        command.output().unwrap_err().kind(),
        std::io::ErrorKind::TimedOut
    );
    #[cfg(windows)]
    assert_eq!(owners.root_exit_codes().unwrap(), vec![Some(1)]);
    #[cfg(unix)]
    assert_eq!(owners.root_exit_codes().unwrap(), vec![None]);
    owners.shutdown(deadline).unwrap();
    println!("killed_expected_failure_code_cannot_be_completed_output cases=1 timeout-not-ordinary-exit elapsed={:?}", start.elapsed());
}

#[test]
fn polling_attempts_keep_original_remaining_deadline() {
    let _serial = serial();
    let start = Instant::now();
    let deadline = start + Duration::from_millis(800);
    let owners = Registry::default();
    for _ in 0..2 {
        let mut command = fixture("sleep");
        command.owned_by(owners.clone()).deadline(deadline);
        assert_eq!(
            command.output().unwrap_err().kind(),
            std::io::ErrorKind::TimedOut
        );
    }
    let elapsed = start.elapsed();
    assert!(
        elapsed < Duration::from_millis(1250),
        "poll cleanup restarted its budget: {elapsed:?}"
    );
    // This is later explicit teardown, not part of either polling attempt.
    owners
        .shutdown(Instant::now() + Duration::from_secs(2))
        .unwrap();
    println!("polling_attempts_keep_original_remaining_deadline cases=2 elapsed={elapsed:?} original=800ms");
}

#[test]
fn incremental_latch_and_retained_stdin_writer() {
    let _serial = serial();
    let deadline = Instant::now() + Duration::from_secs(3);
    let mut command = fixture("read-byte");
    command.stdin(Stdio::piped()).deadline(deadline);
    let owners = command.registry();
    let mut child = command.spawn().unwrap();
    child.wait_stdout(b"read-byte", deadline).unwrap();
    let mut writer = child.stdin.take().unwrap();
    writer.write_all(&[66]).unwrap();
    drop(writer);
    child.wait_stdout(b"FIXTURE_BYTE 66", deadline).unwrap();
    let output = child.wait_with_output().unwrap();
    assert!(output.status.success());
    assert!(String::from_utf8_lossy(&output.stdout).contains("FIXTURE_BYTE 66"));
    owners.shutdown(deadline).unwrap();
    println!("incremental_latch_and_retained_stdin_writer cases=1 checked cleanup");
}

#[test]
fn subordinate_entry() {
    let Ok(case) = std::env::var("HAND_LIFECYCLE_SUBCASE") else {
        return;
    };
    let sandbox = match case.as_str() {
        "deferred" => common::Sandbox::new("deferred-subordinate"),
        _ => common::Sandbox::at(std::path::PathBuf::from(
            std::env::var_os("HAND_LIFECYCLE_ROOT").unwrap(),
        )),
    };
    let root = sandbox.root().to_owned();
    if case == "deferred" {
        let lock = sandbox.state_dir().unwrap().join("daemon.lock");
        std::fs::create_dir_all(lock.parent().unwrap()).unwrap();
        let mut child = sandbox
            .fixture("lock-keeper")
            .arg(&lock)
            .stdin(Stdio::piped())
            .spawn()
            .unwrap();
        let pid = child.id();
        child
            .wait_stdout(
                b"FIXTURE_LOCK_HELD",
                Instant::now() + Duration::from_secs(3),
            )
            .unwrap();
        let mut writer = child.stdin.take().unwrap();
        assert!(sandbox
            .registry()
            .retained_instances(Instant::now() + Duration::from_secs(2))
            .unwrap()
            .contains(&pid));
        child.inject_cleanup_exhaustion();
        let before = Instant::now();
        let error = child.wait_with_output().unwrap_err();
        assert_eq!(error.kind(), std::io::ErrorKind::TimedOut);
        assert!(before.elapsed() < Duration::from_millis(250));
        assert_eq!(sandbox.registry().live_roots().unwrap(), 1);
        assert!(!common::lifecycle::lock_free(&lock).unwrap());
        assert!(root.exists());
        assert!(root.join(format!("command-failure-{pid}.txt")).exists());
        assert!(sandbox
            .registry()
            .retained_instances(Instant::now() + Duration::from_secs(2))
            .unwrap()
            .contains(&pid));
        println!(
            "deferred attempt=TimedOut retained=1 live=1 artifact=true lock-held=true elapsed={:?}",
            before.elapsed()
        );
        sandbox.shutdown().unwrap();
        assert_eq!(sandbox.registry().live_roots().unwrap(), 0);
        assert!(common::lifecycle::lock_free(&lock).unwrap());
        assert_eq!(
            writer.write_all(b"after shutdown").unwrap_err().kind(),
            std::io::ErrorKind::BrokenPipe
        );
        assert!(!root.exists());
        sandbox.shutdown().unwrap();
        println!("later_checked_shutdown_reaped=true idempotent=true removed=true capture-released=true lock-free=true");
    } else if case == "refused" {
        sandbox.own_slot();
        assert!(
            sandbox.shutdown().is_err(),
            "unknown exact-lock holder cannot be killed"
        );
        assert!(root.exists());
        drop(sandbox);
        assert!(root.join("cleanup-failure.txt").exists());
        println!("unknown_ownership_refused=true artifact_retained=true");
    } else if case == "unchecked" {
        // Business assertions succeed, but the explicit checked teardown cannot
        // release the sandbox: `.unwrap()` makes that failure this Rust test's
        // failure. The checkpoint after the assertions lets the parent tell this
        // apart from an earlier business failure, and there is no unconditional
        // fallback that could stand in for the checked result.
        let output = sandbox.run(&["--help"]);
        assert!(output.status.success(), "the business command succeeds");
        assert!(
            !output.stdout.is_empty(),
            "the business command rendered its output"
        );
        println!("business-path-verified=true");
        sandbox.own_slot();
        sandbox.shutdown().unwrap();
    } else if case == "unwind" {
        panic!("intentional isolated unwind; cleanup must not double-panic");
    } else {
        panic!("unknown subordinate case");
    }
}

fn subordinate(sandbox: &common::Sandbox, case: &str) -> std::process::Output {
    let mut command = Command::new(std::env::current_exe().unwrap());
    command
        .owned_by(sandbox.registry())
        .args(["--exact", "subordinate_entry", "--nocapture"])
        .env("HAND_LIFECYCLE_SUBCASE", case)
        .env("HAND_LIFECYCLE_ROOT", sandbox.root())
        .deadline(Instant::now() + Duration::from_secs(12));
    command.output().unwrap()
}

#[test]
fn polling_cleanup_exhaustion_retains_ownership_until_shutdown() {
    let _serial = serial();
    let sandbox = common::Sandbox::new("deferred");
    sandbox.own_slot();
    let start = Instant::now();
    let output = subordinate(&sandbox, "deferred");
    assert!(
        output.status.success(),
        "subordinate assertions: {:?}",
        String::from_utf8_lossy(&output.stderr)
    );
    let text = String::from_utf8_lossy(&output.stdout);
    assert!(text.contains("deferred attempt=TimedOut retained=1 live=1 artifact=true"));
    assert!(text.contains("later_checked_shutdown_reaped=true idempotent=true removed=true"));
    assert!(text.contains("lock-held=true"));
    assert!(text.contains("capture-released=true lock-free=true"));
    sandbox.shutdown().unwrap();
    assert!(!sandbox.root().exists());
    // Only validated positive proof lines are forwarded, never subordinate stderr.
    for line in text.lines().filter(|line| {
        line.starts_with("deferred attempt=") || line.starts_with("later_checked_shutdown_reaped=")
    }) {
        println!("captured subordinate proof: {line}");
    }
    println!("polling_cleanup_exhaustion_retains_ownership_until_shutdown cases=1 subprocess assertions verified elapsed={:?}", start.elapsed());
}

fn unknown_holder_case(case: &str) {
    let _serial = serial();
    let sandbox = common::Sandbox::new(case);
    sandbox.own_slot();
    let lock = sandbox.state_dir().unwrap().join("daemon.lock");
    std::fs::create_dir_all(lock.parent().unwrap()).unwrap();
    let mut unrelated = sandbox.fixture("sleep").arg("30000").spawn().unwrap();
    unrelated
        .wait_stdout(b"sleep", Instant::now() + Duration::from_secs(3))
        .unwrap();
    let mut holder = sandbox
        .fixture("lock-keeper")
        .arg(&lock)
        .stdin(Stdio::piped())
        .spawn()
        .unwrap();
    holder
        .wait_stdout(
            b"FIXTURE_LOCK_HELD",
            Instant::now() + Duration::from_secs(3),
        )
        .unwrap();
    assert!(!common::lifecycle::lock_free(&lock).unwrap());
    std::fs::write(
        sandbox.log_path(),
        format!("daemon.started pid={}\n", unrelated.id()),
    )
    .unwrap();
    let start = Instant::now();
    let output = subordinate(&sandbox, case);
    let stderr = String::from_utf8_lossy(&output.stderr);
    if case == "refused" {
        assert!(output.status.success());
    } else if case == "unchecked" {
        let stdout = String::from_utf8_lossy(&output.stdout);
        assert!(
            stdout.contains("business-path-verified=true"),
            "the subordinate completed its business assertions before teardown: {stdout}"
        );
        assert!(
            !output.status.success(),
            "the checked teardown must fail the subordinate test"
        );
        assert!(
            stderr.contains("called `Result::unwrap()` on an `Err` value"),
            "the subordinate failed through the checked teardown result: {stderr}"
        );
        // Keep a guard against a fallback that panics for the wrong reason even
        // though the final source has no such fallback.
        assert!(
            !stderr.contains("must fail the checked teardown"),
            "an explicit fallback must not supply the failure: {stderr}"
        );
    } else {
        assert!(
            !output.status.success(),
            "isolated {case} must fail its subordinate test"
        );
    }
    assert!(!stderr.contains("panic in a destructor"));
    assert!(sandbox.root().exists());
    let retained = sandbox.root().join("cleanup-failure.txt");
    let diagnostic = std::fs::read_to_string(&retained)
        .unwrap_or_else(|error| panic!("read retained cleanup diagnostics {retained:?}: {error}"));
    assert!(
        diagnostic.contains("cleanup failed"),
        "the retained diagnostic explains the refused cleanup: {diagnostic}"
    );
    assert!(
        unrelated.try_wait().unwrap().is_none(),
        "same-image stale log PID survived"
    );
    assert!(
        holder.try_wait().unwrap().is_none(),
        "an unowned lock holder survived the refused teardown"
    );
    sandbox.shutdown().unwrap();
    assert_eq!(sandbox.registry().live_roots().unwrap(), 0);
    assert!(!sandbox.root().exists());
    println!("isolated {case} cases=1 diagnostics-retained=true artifacts-retained=true stale-log-unrelated-survived=true unknown-holder-survived=true checked-parent-cleanup=true elapsed={:?}", start.elapsed());
}

#[test]
fn failed_drop_diagnostics_and_stale_pid_are_isolated() {
    unknown_holder_case("refused");
}

#[test]
fn successful_business_path_fails_on_explicit_cleanup() {
    unknown_holder_case("unchecked");
}
#[test]
fn unwind_cleanup_is_bounded_non_panicking_and_isolated() {
    unknown_holder_case("unwind");
}

#[test]
fn released_stand_in_slot_teardown_never_probes_the_next_owner() {
    let _serial = serial();
    let a = common::Sandbox::new("released-stand-in-a");
    let root_a = a.root().to_owned();
    let mut owned = a.fixture("sleep").arg("30000").spawn().unwrap();
    owned
        .wait_stdout(b"sleep", Instant::now() + Duration::from_secs(3))
        .unwrap();
    let stand_in = common::ControlStandIn::start(
        &a,
        common::ControlAnswer::UnknownMethod,
        common::ControlAnswer::UnknownMethod,
    );
    drop(stand_in);

    let b = common::Sandbox::new("released-stand-in-b");
    let daemon = b.foreground();
    let records = common::scratch_root("released-stand-in-records");
    let stop_record = records.join("stop-entered");
    let status_record = records.join("status-entered");

    a.shutdown_with(
        unanswered_stop(&stop_record),
        unanswered_stop(&status_record),
    )
    .expect("a lifecycle without a live slot guard never touches the shared endpoint");
    assert!(!stop_record.exists(), "no stop request was spawned");
    assert!(!status_record.exists(), "no status probe was spawned");
    assert!(
        owned.try_wait().unwrap().is_some(),
        "the sandbox's own direct child was still cleaned and reaped"
    );
    assert!(!root_a.exists(), "the released sandbox's root was removed");
    a.shutdown().expect("repeated teardown is idempotent");
    assert_eq!(
        b.status()["pid"].as_u64(),
        Some(u64::from(daemon.id())),
        "the next slot owner's daemon was not stopped by the released sandbox"
    );
    assert_eq!(
        b.status()["running"],
        serde_json::json!(true),
        "the next slot owner's daemon is still answering"
    );

    b.shutdown().expect("checked test cleanup");
    std::fs::remove_dir_all(&records).unwrap();
    println!("released_stand_in_slot_teardown_never_probes_the_next_owner cases=1 released-sandbox-probed=false own-child-reaped=true next-owner-daemon-untouched=true idempotent=true");
}

#[test]
fn cross_sandbox_cleanup_preserves_unrelated_process_instance() {
    let _serial = serial();
    let first = common::Sandbox::new("first");
    let second = common::Sandbox::new("second");
    let mut owned = first.fixture("sleep").arg("30000").spawn().unwrap();
    let mut unrelated = second.fixture("sleep").arg("30000").spawn().unwrap();
    owned
        .wait_stdout(b"sleep", Instant::now() + Duration::from_secs(3))
        .unwrap();
    unrelated
        .wait_stdout(b"sleep", Instant::now() + Duration::from_secs(3))
        .unwrap();
    assert_ne!(owned.id(), unrelated.id());
    first.shutdown().unwrap();
    assert!(owned.try_wait().unwrap().is_some());
    assert!(unrelated.try_wait().unwrap().is_none());
    second.shutdown().unwrap();
    first.shutdown().unwrap();
    println!("cross_sandbox_cleanup_preserves_unrelated_process_instance cases=1 same-image unrelated survived checked shutdown");
}

#[test]
fn detached_daemon_checked_shutdown_is_idempotent_and_unlocks() {
    let _serial = serial();
    let sandbox = common::Sandbox::new("detached");
    assert_eq!(sandbox.start()["running"], serde_json::Value::Bool(true));
    assert_eq!(
        sandbox.wait_for_running()["running"],
        serde_json::Value::Bool(true)
    );
    let lock = sandbox.state_dir().unwrap().join("daemon.lock");
    assert!(!common::lifecycle::lock_free(&lock).unwrap());
    sandbox.shutdown().unwrap();
    assert!(common::lifecycle::lock_free(&lock).unwrap());
    assert_eq!(sandbox.registry().live_roots().unwrap(), 0);
    assert!(!sandbox.root().exists());
    sandbox.shutdown().unwrap();
    println!("detached_daemon_checked_shutdown_is_idempotent_and_unlocks cases=1 native real daemon reaped lock-free removed");
}

#[test]
fn foreground_guard_checked_shutdown_reaps_direct_child() {
    let _serial = serial();
    let sandbox = common::Sandbox::new("foreground");
    let mut child = sandbox.spawn_foreground();
    assert_eq!(
        sandbox.wait_for_running()["running"],
        serde_json::Value::Bool(true)
    );
    sandbox.shutdown().unwrap();
    assert!(
        child.wait().unwrap().success(),
        "graceful foreground exit remains zero"
    );
    assert_eq!(sandbox.registry().live_roots().unwrap(), 0);
    println!("foreground_guard_checked_shutdown_reaps_direct_child cases=1 native direct foreground exited zero and reaped");
}

/// Teardown whose sandbox daemon never answers its stop request.
#[test]
fn unanswered_stop_reaches_owned_force_stop_inside_the_cleanup_budget() {
    let _serial = serial();
    let sandbox = common::Sandbox::new("unanswered-stop");
    let root = sandbox.root().to_owned();
    let lock = sandbox
        .state_dir()
        .expect("the sandbox state directory")
        .join("daemon.lock");
    let records = common::scratch_root("unanswered-stop-records");
    let mut daemon = sandbox.foreground();
    assert!(
        root.join("diagnostics").exists(),
        "the retained foreground daemon owns the sandbox"
    );

    let elsewhere = common::Sandbox::new("unanswered-stop-unrelated");
    let mut unrelated = elsewhere.fixture("sleep").arg("30000").spawn().unwrap();
    unrelated
        .wait_stdout(b"sleep", Instant::now() + Duration::from_secs(3))
        .unwrap();

    let entered = records.join("stop-entered");
    let repeated = records.join("stop-repeated");
    let stop_budget = Duration::from_secs(2);
    let stop_bound = stop_budget + Duration::from_secs(3);
    let start = Instant::now();
    let mut status = sandbox.command();
    status.args(["daemon", "status", "--json"]);
    sandbox
        .shutdown_with(unanswered_stop(&entered), status)
        .unwrap();
    let elapsed = start.elapsed();

    // 1. The stop request was entered and never answered: the fixture only leaves
    //    its record before blocking forever, so a return well inside the budget
    //    would prove an answer, and the budget itself is what ends the attempt.
    let record = std::fs::read_to_string(&entered).expect("the stop request was entered");
    assert!(
        record.contains("FIXTURE_STOP_ENTERED"),
        "the record names the entered stop request: {record:?}"
    );
    assert!(
        elapsed >= Duration::from_secs(1),
        "an unanswered stop consumes its budget instead of returning: {elapsed:?}"
    );
    // 2. The attempt has its own 2s bound inside the unchanged 10s cleanup budget,
    //    and teardown then force-stops the instance it owns.
    assert!(
        elapsed < stop_bound,
        "the stop attempt ends near its own {stop_budget:?} budget: {elapsed:?}"
    );
    assert!(
        elapsed < common::process::CLEANUP,
        "teardown returns inside the total {:?} cleanup budget: {elapsed:?}",
        common::process::CLEANUP
    );
    let stopped = daemon
        .child()
        .wait()
        .expect("the retained daemon is reaped by checked cleanup");
    assert!(
        !stopped.success(),
        "teardown reaped the owned instance by force-stop: {stopped:?}"
    );
    #[cfg(unix)]
    {
        use std::os::unix::process::ExitStatusExt;
        assert_eq!(
            stopped.signal(),
            Some(9),
            "the owned instance was force-stopped: {stopped:?}"
        );
    }
    assert!(common::lifecycle::lock_free(&lock).unwrap());
    assert!(
        !root.exists(),
        "the checked teardown removed its scratch root"
    );
    let again = Instant::now();
    let mut status = sandbox.command();
    status.args(["daemon", "status", "--json"]);
    sandbox
        .shutdown_with(unanswered_stop(&repeated), status)
        .unwrap();
    assert!(
        again.elapsed() < Duration::from_millis(250),
        "a completed teardown returns at once: {:?}",
        again.elapsed()
    );
    assert!(
        !repeated.exists(),
        "a completed teardown must not restart the stop request"
    );
    // 4. The unrelated instance survived, and no failure artifact was retained.
    assert!(
        unrelated.try_wait().unwrap().is_none(),
        "an unrelated instance of the same image survived the teardown"
    );
    elsewhere.shutdown().unwrap();
    assert!(unrelated.try_wait().unwrap().is_some());
    assert!(!root.exists(), "Drop must not recreate failure artifacts");
    std::fs::remove_dir_all(&records).unwrap();
    println!("unanswered_stop_reaches_owned_force_stop_inside_the_cleanup_budget cases=1 stop-entered=true stop-answered=false owned-force-stop=true elapsed={elapsed:?} stop-budget={stop_budget:?} cleanup-budget={:?} lock-free=true root-removed=true idempotent=true unrelated-survived=true cleanup-failure=false", common::process::CLEANUP);
}

fn detached_stop(root: &std::path::Path) -> Command {
    let mut command = Command::new(env!("CARGO_BIN_EXE_hand"));
    command.args(["daemon", "stop", "--json"]).current_dir(root);
    command
}

fn lock_keeper(sandbox: &common::Sandbox, lock: &std::path::Path) -> Child {
    let mut keeper = sandbox
        .fixture("lock-keeper")
        .arg(lock)
        .stdin(Stdio::piped())
        .spawn()
        .unwrap();
    keeper
        .wait_stdout(
            b"FIXTURE_LOCK_HELD",
            Instant::now() + Duration::from_secs(3),
        )
        .unwrap();
    keeper
}

fn lock_status(sandbox: &common::Sandbox, lock: &std::path::Path) -> Command {
    let mut status = sandbox.fixture("status-lock");
    status.arg(lock);
    status
}

fn sandbox_status(sandbox: &common::Sandbox) -> Command {
    let mut status = sandbox.command();
    status.args(["daemon", "status", "--json"]);
    status
}

#[test]
fn detached_stop_failures_are_checked_retained_and_retryable() {
    let _serial = serial();
    type Check = (
        &'static str,
        fn(&std::path::Path, &std::path::Path) -> Command,
        &'static str,
    );
    let cases: [Check; 3] = [
        (
            "unanswered",
            |_, record| unanswered_stop(record),
            "daemon stop did not complete inside its budget",
        ),
        (
            "unsuccessful",
            |root, _| detached_stop(root),
            "daemon stop failed",
        ),
        (
            "malformed",
            |_, _| {
                let mut command =
                    Command::new(hand_test_support::fixtures::process_fixture().unwrap());
                command.arg("identity");
                command
            },
            "answered no stopped status",
        ),
    ];
    for (name, stop, expected) in cases {
        let sandbox = common::Sandbox::new(&format!("detached-stop-{name}"));
        sandbox.own_slot();
        let root = sandbox.root().to_owned();
        let lock = sandbox
            .state_dir()
            .expect("the sandbox state directory")
            .join("daemon.lock");
        std::fs::create_dir_all(lock.parent().expect("a lock parent")).unwrap();
        let mut keeper = lock_keeper(&sandbox, &lock);
        let mut unrelated = sandbox.fixture("sleep").arg("30000").spawn().unwrap();
        unrelated
            .wait_stdout(b"sleep", Instant::now() + Duration::from_secs(3))
            .unwrap();
        assert!(!common::lifecycle::lock_free(&lock).unwrap());
        let records = common::scratch_root(&format!("detached-stop-{name}"));
        let record = records.join("stop-entered");
        let error = sandbox
            .shutdown_with(stop(&root, &record), lock_status(&sandbox, &lock))
            .unwrap_err();
        let text = error.to_string();
        assert!(
            text.contains(expected),
            "{name}: unexpected failure: {text}"
        );
        assert!(
            root.exists(),
            "{name}: the checked failure retains its root"
        );
        let retained = std::fs::read_to_string(root.join("cleanup-failure.txt")).unwrap();
        assert!(
            retained.contains(expected),
            "{name}: the retained diagnostic explains the failure: {retained}"
        );
        let location = format!(
            "diagnostic location: {}",
            root.join("cleanup-failure.txt").display()
        );
        assert!(
            text.contains(&location),
            "{name}: the checked failure names the retained diagnostic location: {text}"
        );
        assert!(
            retained.contains(&location),
            "{name}: the retained diagnostic names its own location: {retained}"
        );
        assert!(
            text.contains("possible residual:") && retained.contains("possible residual:"),
            "{name}: the failure and its diagnostic state the residual-process limit: {text}"
        );
        assert_eq!(
            sandbox.registry().live_roots().unwrap(),
            0,
            "{name}: the stop command, its IO and the unrelated owned child were released"
        );
        assert!(
            common::lifecycle::lock_free(&lock).unwrap(),
            "{name}: later lock freedom does not excuse the failed stop"
        );
        assert!(
            keeper.try_wait().unwrap().is_some(),
            "{name}: the owned lock holder was released by its capability"
        );
        let _ = std::fs::remove_file(&record);
        sandbox
            .shutdown_with(stop(&root, &record), sandbox_status(&sandbox))
            .expect("a checked retry with a confirmed stopped daemon completes");
        assert!(!root.exists(), "{name}: the retry removed its root");
        assert!(
            !record.exists(),
            "{name}: a confirmed stopped daemon needs no second stop request"
        );
        sandbox
            .shutdown_with(stop(&root, &record), sandbox_status(&sandbox))
            .unwrap();
        std::fs::remove_dir_all(&records).unwrap();
    }
    println!("detached_stop_failures_are_checked_retained_and_retryable cases=3 retained=true released=true later-lock-freedom=true retry-without-stop=true idempotent=true");
}

#[test]
fn shutdown_requires_a_valid_not_running_observation() {
    let _serial = serial();
    type Check = (
        &'static str,
        fn(&common::Sandbox, &std::path::Path) -> Command,
        &'static str,
    );
    let cases: [Check; 3] = [
        (
            "a live daemon with a free lock",
            |sandbox, _| sandbox.fixture("status-running"),
            "still reports running after shutdown",
        ),
        (
            "an unreadable status",
            |sandbox, _| sandbox.fixture("identity"),
            "answered no running state",
        ),
        (
            "a timed-out status",
            |_, records| unanswered_stop(&records.join("status-entered")),
            "daemon status did not complete inside its budget",
        ),
    ];
    for (name, status, expected) in cases {
        let sandbox = common::Sandbox::new("health");
        sandbox.own_slot();
        let root = sandbox.root().to_owned();
        let lock = sandbox
            .state_dir()
            .expect("the state directory")
            .join("daemon.lock");
        assert!(common::lifecycle::lock_free(&lock).unwrap());
        let records = common::scratch_root("health-records");
        let record = records.join("stop-entered");
        let error = sandbox
            .shutdown_with(unanswered_stop(&record), status(&sandbox, &records))
            .unwrap_err();
        assert!(
            error.to_string().contains(expected),
            "{name}: unexpected failure: {error}"
        );
        assert!(root.exists(), "{name}: the failure retains its root");
        assert!(
            !record.exists(),
            "{name}: a free lock and no confirmed daemon never start a stop request"
        );
        assert_eq!(
            sandbox.registry().live_roots().unwrap(),
            0,
            "{name}: the probes were released"
        );
        sandbox
            .shutdown_with(unanswered_stop(&record), sandbox_status(&sandbox))
            .expect("a valid not-running observation completes the retry");
        assert!(!root.exists(), "{name}: the retry removed its root");
        std::fs::remove_dir_all(&records).unwrap();
    }
    println!("shutdown_requires_a_valid_not_running_observation cases=3 running-answer-refused=true unreadable-status-refused=true timed-out-status-refused=true free-lock-is-not-success=true");
}

#[test]
fn absent_artifact_root_still_requires_a_stopped_status() {
    let _serial = serial();
    let sandbox = common::Sandbox::new("absent-root");
    sandbox.own_slot();
    let root = sandbox.root().to_owned();
    let records = common::scratch_root("absent-root-records");
    let record = records.join("stop-entered");
    std::fs::remove_dir_all(&root).unwrap();
    let error = sandbox
        .shutdown_with(unanswered_stop(&record), sandbox.fixture("status-running"))
        .unwrap_err();
    let text = error.to_string();
    assert!(
        text.contains("still reports running after shutdown"),
        "an absent artifact root cannot stand in for a stopped status: {text}"
    );
    assert_eq!(
        error.kind(),
        std::io::ErrorKind::Other,
        "the checked failure keeps the original kind: {text}"
    );
    assert!(
        text.contains(&format!(
            "diagnostic location: {}",
            root.join("cleanup-failure.txt").display()
        )),
        "the checked failure names the diagnostic location: {text}"
    );
    assert!(
        text.contains("possible residual:"),
        "the checked failure states the residual-process limit: {text}"
    );
    assert!(
        text.contains("cleanup diagnostics could not be written"),
        "an unwritable artifact is reported with the original failure: {text}"
    );
    assert!(
        !record.exists(),
        "an absent root and free lock never start a stop request"
    );
    assert_eq!(
        sandbox.registry().live_roots().unwrap(),
        0,
        "the status probes were released"
    );
    assert!(!root.exists());
    std::fs::remove_dir_all(&records).unwrap();
    println!("absent_artifact_root_still_requires_a_stopped_status cases=1 observation-required=true probes-released=true");
}

#[test]
fn reported_failure_survives_marker_removal_until_checked_retry() {
    let _serial = serial();
    let sandbox = common::Sandbox::new("retained-failure");
    sandbox.own_slot();
    let root = sandbox.root().to_owned();
    let records = common::scratch_root("retained-failure-records");
    let record = records.join("stop-entered");
    let error = sandbox
        .shutdown_with(unanswered_stop(&record), sandbox.fixture("status-running"))
        .unwrap_err();
    assert!(
        error
            .to_string()
            .contains("still reports running after shutdown"),
        "the checked failure is reported: {error}"
    );
    let artifact = root.join("cleanup-failure.txt");
    assert!(
        artifact.exists(),
        "the checked failure retains its diagnostic artifact"
    );
    std::fs::remove_file(&artifact).unwrap();
    std::fs::write(root.join("business-evidence.txt"), "kept").unwrap();
    drop(sandbox);
    assert!(
        root.exists(),
        "a reported failed root survives marker removal"
    );
    assert_eq!(
        std::fs::read_to_string(root.join("business-evidence.txt")).unwrap(),
        "kept",
        "the remaining evidence is not erased"
    );
    let retry = common::Sandbox::at(root.clone());
    retry.own_slot();
    retry
        .shutdown()
        .expect("a checked retry removes a root that is now confirmably stopped");
    assert!(!root.exists());
    std::fs::remove_dir_all(&records).unwrap();
    println!("reported_failure_survives_marker_removal_until_checked_retry cases=1 root-retained=true evidence-kept=true retry-removed=true");
}

#[cfg(not(windows))]
fn set_writable(path: &std::path::Path, writable: bool) {
    let mut permissions = std::fs::metadata(path).unwrap().permissions();
    permissions.set_readonly(!writable);
    std::fs::set_permissions(path, permissions).unwrap();
}

/// Refuse, for as long as it lives, the platform's own way of deleting `retained`.
///
/// The checked cleanup removes a scratch root with `remove_dir_all`, and the platform
/// has to refuse that for the case to happen at all. Each refuses differently: Unix
/// cannot unlink from a directory that has lost its write bit, while Windows ignores a
/// directory's read-only attribute - the removal clears it - and refuses to delete a file
/// another handle holds without delete sharing. Both leave the evidence file in place,
/// which is the state this case needs, and both keep the evidence readable meanwhile.
struct Refusal {
    #[cfg(windows)]
    held: std::fs::File,
    #[cfg(not(windows))]
    retained: std::path::PathBuf,
}

impl Refusal {
    fn deny(retained: &std::path::Path) -> Self {
        #[cfg(windows)]
        {
            use std::os::windows::fs::OpenOptionsExt;
            use windows_sys::Win32::Storage::FileSystem::{FILE_SHARE_READ, FILE_SHARE_WRITE};
            let held = std::fs::OpenOptions::new()
                .read(true)
                .share_mode(FILE_SHARE_READ | FILE_SHARE_WRITE)
                .open(retained.join("evidence.txt"))
                .expect("the evidence file is held open without delete sharing");
            Self { held }
        }
        #[cfg(not(windows))]
        {
            set_writable(retained, false);
            Self {
                retained: retained.to_owned(),
            }
        }
    }

    fn release(self) {
        #[cfg(windows)]
        drop(self.held);
        #[cfg(not(windows))]
        set_writable(&self.retained, true);
    }
}

/// The error the platform's own refusal arrives as.
///
/// Unix answers `EACCES` for a directory that has lost its write bit; Windows answers
/// `ERROR_SHARING_VIOLATION` for a file another handle withheld delete sharing from. The
/// case compares the reported kind against this error's kind, so the harness cannot hide
/// the removal failure behind a kind it picked. On Windows that comparison is weak on its
/// own - std classifies the code as `Uncategorized`, alongside everything it does not
/// name - so the code itself is pinned by the artifact's `(os error N)` suffix below.
fn refusal() -> std::io::Error {
    std::io::Error::from_raw_os_error(if cfg!(windows) { 32 } else { 13 })
}

/// The refusal's OS error code as Rust renders it in the message.
///
/// Rust writes this suffix itself, so it is the one part of the platform's sentence that
/// a localized message does not translate; it is also what pins the exact code where the
/// kind alone cannot.
fn refusal_code() -> &'static str {
    if cfg!(windows) {
        "(os error 32)"
    } else {
        "(os error 13)"
    }
}

/// A scratch root that cannot be removed is a checked failure whose retained root a retry can clear.
#[test]
fn failed_scratch_removal_is_a_checked_failure_until_the_retry() {
    let _serial = serial();
    let sandbox = common::Sandbox::new("removal-failed");
    sandbox.own_slot();
    let root = sandbox.root().to_owned();
    let retained = root.join("retained");
    std::fs::create_dir(&retained).unwrap();
    std::fs::write(retained.join("evidence.txt"), "kept").unwrap();
    let denied = Refusal::deny(&retained);
    let error = sandbox.shutdown().unwrap_err();
    assert_eq!(
        error.kind(),
        refusal().kind(),
        "the scratch removal failure keeps the platform's own kind: {error}"
    );
    let text = error.to_string();
    assert!(
        text.contains(&format!(
            "diagnostic location: {}",
            root.join("cleanup-failure.txt").display()
        )),
        "the checked failure names its diagnostic location: {error}"
    );
    assert!(
        text.contains("possible residual:"),
        "the checked failure names the residual limit: {error}"
    );
    let artifact = std::fs::read_to_string(root.join("cleanup-failure.txt"))
        .expect("the checked failure retains its diagnostic artifact");
    assert!(
        artifact.contains(refusal_code()),
        "the artifact keeps the original error: {artifact}"
    );
    drop(sandbox);
    assert!(root.exists(), "the failed root survives Drop");
    assert_eq!(
        std::fs::read_to_string(retained.join("evidence.txt")).unwrap(),
        "kept",
        "the failure erases no remaining evidence"
    );
    denied.release();
    let records = common::scratch_root("removal-failed-records");
    let record = records.join("stop-entered");
    let retry = common::Sandbox::at(root.clone());
    retry.own_slot();
    retry
        .shutdown_with(unanswered_stop(&record), sandbox_status(&retry))
        .expect("a checked retry clears a root the transient failure held back");
    assert!(!root.exists(), "the retry removed its root");
    assert!(
        !record.exists(),
        "the retry started no further stop request"
    );
    std::fs::remove_dir_all(&records).unwrap();
    println!("failed_scratch_removal_is_a_checked_failure_until_the_retry cases=1 kind=PermissionDenied root-retained=true evidence-kept=true retry-removed=true stop-restarted=false");
}

#[test]
fn settling_stays_inside_the_original_cleanup_deadline() {
    let _serial = serial();
    let sandbox = common::Sandbox::new("settle-window");
    sandbox.own_slot();
    let root = sandbox.root().to_owned();
    let records = common::scratch_root("settle-window-records");
    let record = records.join("stop-entered");
    let start = Instant::now();
    let error = sandbox
        .shutdown_with(
            unanswered_stop(&record),
            unanswered_stop(&records.join("status-entered")),
        )
        .unwrap_err();
    let settled = start.elapsed();
    assert!(
        error
            .to_string()
            .contains("daemon status did not complete inside its budget"),
        "the timed-out status is the reported failure: {error}"
    );
    assert!(
        settled >= Duration::from_secs(1),
        "the status attempt consumes its own budget instead of returning: {settled:?}"
    );
    assert!(
        settled < Duration::from_millis(2600),
        "the settling phase stays inside its own two-second window: {settled:?}"
    );
    assert!(!record.exists(), "a free lock never starts a stop request");
    assert_eq!(
        sandbox.registry().live_roots().unwrap(),
        0,
        "the status probes were released"
    );
    assert!(root.exists(), "the failure retains its root");
    sandbox
        .shutdown_with(unanswered_stop(&record), sandbox_status(&sandbox))
        .expect("a valid not-running observation completes the retry");
    assert!(!root.exists(), "the retry removed its root");
    std::fs::remove_dir_all(&records).unwrap();

    let sandbox = common::Sandbox::new("settle-deadline");
    let root = sandbox.root().to_owned();
    let owners = sandbox.registry();
    let (release, gate) = std::sync::mpsc::channel();
    let (started, ready) = std::sync::mpsc::channel();
    let (completed, completion) = std::sync::mpsc::channel();
    let worker = std::thread::spawn(move || {
        started.send(()).unwrap();
        gate.recv().unwrap();
        completed.send(()).unwrap();
    });
    common::threads::ThreadResource::retain(&owners, worker, completion, || {}).into_registry();
    ready.recv_timeout(Duration::from_secs(2)).unwrap();
    let start = Instant::now();
    let error = sandbox.shutdown().unwrap_err();
    let elapsed = start.elapsed();
    assert_eq!(
        error.kind(),
        std::io::ErrorKind::TimedOut,
        "the retained worker deadline is the reported failure: {error}"
    );
    assert!(
        elapsed >= common::process::CLEANUP - Duration::from_millis(200),
        "the retained worker consumes the original cleanup deadline: {elapsed:?}"
    );
    assert!(
        elapsed < common::process::CLEANUP + Duration::from_millis(500),
        "settling never extends the total cleanup deadline: {elapsed:?}"
    );
    assert!(root.exists(), "the failed teardown retains its root");
    release.send(()).unwrap();
    owners
        .shutdown(Instant::now() + Duration::from_secs(2))
        .expect("the released worker is released by its checked capability");
    sandbox
        .shutdown()
        .expect("a checked retry completes after the worker released");
    assert!(!root.exists(), "the retry removed its root");
    println!("settling_stays_inside_the_original_cleanup_deadline cases=2 settle-window={settled:?} settle-bound=2600ms total={elapsed:?} cleanup-budget={:?}", common::process::CLEANUP);
}

fn panic_text(payload: &(dyn std::any::Any + Send)) -> &str {
    payload
        .downcast_ref::<&str>()
        .copied()
        .or_else(|| payload.downcast_ref::<String>().map(String::as_str))
        .expect("a textual panic payload")
}

#[test]
fn business_foreground_fixture_is_the_answering_child_with_retained_diagnostics() {
    let _serial = serial();
    let sandbox = common::Sandbox::new("foreground-fixture");
    let mut daemon = sandbox.foreground();
    let pid = daemon.id();
    assert_eq!(
        daemon.status()["running"],
        serde_json::Value::Bool(true),
        "readiness is the daemon's own running answer"
    );
    assert_eq!(
        daemon.status()["pid"].as_u64(),
        Some(u64::from(pid)),
        "the answering daemon is the retained child"
    );
    assert!(
        daemon.stderr_path().starts_with(sandbox.root()),
        "diagnostics live in the sandbox, not a drained pipe: {}",
        daemon.stderr_path().display()
    );
    let started = daemon.diagnostics();
    assert!(
        started.contains(&format!("daemon.started pid={pid}")),
        "the foreground daemon logs its own start: {started:?}"
    );
    sandbox.stop();
    let status = daemon
        .child()
        .wait()
        .expect("the retained daemon is reaped by checked cleanup");
    assert!(status.success(), "a stopped foreground daemon exits 0");
    let diagnostics = daemon.diagnostics();
    assert!(
        diagnostics.starts_with(&started),
        "file-backed diagnostics survive the daemon's exit: {diagnostics:?}"
    );
    assert!(
        diagnostics.contains(&format!("daemon.stopped pid={pid}")),
        "the diagnostics keep the daemon's own shutdown: {diagnostics:?}"
    );
    sandbox.shutdown().expect("checked test cleanup");
}

#[test]
fn business_foreground_fixture_refuses_a_daemon_it_did_not_create() {
    let _serial = serial();
    let sandbox = common::Sandbox::new("foreground-refused");
    let mut first = sandbox.foreground();
    let first_pid = first.id();
    let retained_path = first.stderr_path().to_path_buf();
    let retained = first.diagnostics();
    assert!(
        retained.contains(&format!("daemon.started pid={first_pid}")),
        "the first daemon's diagnostics are retained before the refusal: {retained:?}"
    );
    let refused = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| sandbox.foreground()));
    let payload = match refused {
        Ok(_) => panic!("a daemon this fixture did not create cannot become readiness"),
        Err(payload) => payload,
    };
    assert!(
        panic_text(&*payload).contains("another daemon answered the foreground readiness poll"),
        "the refusal names the foreign answer: {}",
        panic_text(&*payload)
    );
    assert!(
        first.diagnostics().starts_with(&retained),
        "a refused attempt must not truncate the retained diagnostics: {:?}",
        first.diagnostics()
    );
    assert!(
        std::fs::read_to_string(&retained_path)
            .unwrap()
            .starts_with(&retained),
        "the original diagnostic file survives the second attempted start"
    );
    assert_eq!(
        sandbox.status()["pid"].as_u64(),
        Some(u64::from(first_pid)),
        "the answering daemon is untouched by the refused start"
    );
    sandbox.stop();
    assert!(
        first
            .child()
            .wait()
            .expect("the retained daemon is reaped by checked cleanup")
            .success(),
        "a stopped foreground daemon exits 0"
    );
    sandbox.shutdown().expect("checked test cleanup");
    assert_eq!(
        sandbox.registry().live_roots().unwrap(),
        0,
        "checked cleanup released every directly owned root, including the refused child"
    );
}
