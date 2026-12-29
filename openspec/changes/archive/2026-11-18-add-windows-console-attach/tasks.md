# Tasks

Every task carries a runnable `Verify:` line. A task is done only with its command's exit code and
proof lines in the report.

Host scope: the implementation runs on a Windows host whose only toolchain is
`x86_64-pc-windows-msvc`. Run the unlabelled and `(Windows)` lines only. Never cross-compile, never
install a non-Windows rustup target, and report every `(Unix)` line as not run here - it belongs to the
human-owned Unix run at the end, and its absence never blocks a task or a gate on this host.

## 1. Contract: the end-of-input notification

- [x] 1.1 Add `NOTIFICATION_CHANNEL_INPUT_END = "channel.inputEnd"` to `crates/contracts/src/channel.rs` beside the two existing notification names, with a rustdoc line stating it is id-less and carries no parameters; re-export it from `crates/contracts/src/lib.rs` beside the other two, and extend the literal-name tests in both files so the exact string is asserted.
  Verify: `cargo test -p hand-contracts`
- [x] 1.2 Confirm no payload type is added - the notification is built from the existing `Request` envelope with `params: None` - and say so in the constant's rustdoc so a later reader does not add an empty object.
  Verify: `cargo clippy -p hand-contracts --all-targets`

## 2. Windows console seam

- [x] 2.1 Add `crates/hand/src/console.rs` (`#[cfg(windows)]`, `#[allow(unsafe_code)]`) holding the FFI only: the stdin mode probe, the mode set, the control-event handler and its `AtomicU32`, converting to and from `CONSOLE_MODE`; every `unsafe` call carries a `SAFETY:` note stating the handle ownership, the plain-`u32` mode copy, the single registration pointer and the ordering.
  Verify: `cargo clippy -p hand --all-targets`
- [x] 2.2 Add `crates/hand/src/console_mode.rs`, host-neutral with no `cfg` on its logic and no dependency: `raw_mode(original: u32) -> u32` plus its virtual-terminal-input fallback, over plain `u32` constants mirroring the `windows-sys` flags, so the arithmetic is provable on every host. Declare it unconditionally - `mod console_mode;` in `crates/hand/src/lib.rs`, beside the Windows-only `mod console` - so the module is compiled and tested on every host. Its only consumer is the Windows-only `console` module, so carry a host-scoped allowance with a comment naming why - `#![cfg_attr(not(windows), allow(dead_code))]` at the top of the new module - because the workspace denies warnings and a Unix build would otherwise fail on it. Unit-test it inside the module, named `raw_mode_*`: echo, line input, processed input and quick edit are cleared, extended flags is set, virtual terminal input is requested and dropped only by the fallback, and every other bit of the input mode - including one the caller had set - survives untouched.
  Verify: `cargo test -p hand --lib console_mode`
  Verify: `cargo clippy -p hand --all-targets`
- [x] 2.3 Replace the inert Windows `RawTerminal` in `crates/hand/src/attach.rs` with the real one: `begin()` returns `Ok(None)` when `GetConsoleMode` fails, otherwise stores the found mode, installs the handler and sets the computed one, retrying without virtual terminal input when the first set is refused; `restore()` writes the mode back verbatim, removes the handler and reports `internal` on failure.
  Verify: `cargo test -p hand --lib attach`
- [x] 2.4 Add the `Win32_System_Console` feature to `windows-sys` for `hand`'s Windows target, and update the comment beside `unsafe_code = "deny"` in the workspace `Cargo.toml` to name the three sites that carry an allowance - `spawn::detached`, `console`, and the `tests/windows_console.rs` integration test, which is its own crate - instead of one.
  Verify: `cargo build --workspace`
  Verify: `Select-String -Path Cargo.toml -Pattern 'windows_console'`
- [x] 2.5 Make the two module doc comments name the three allowance sites rather than one or two: `crates/hand/src/console.rs` and `crates/hand/src/spawn.rs` each said the allowance was the workspace's only one, or one of two; both now name the detached spawn, the console module and the `tests/windows_console.rs` crate, and why each one needs it.
  Verify: `cargo clippy -p hand --all-targets`
  Verify: `Select-String -Path crates/hand/src/console.rs,crates/hand/src/spawn.rs -Pattern "three"`
- [x] 2.6 Fail the attachment as `internal` when the console control handler cannot be registered, instead of discarding the failure: the spec promises a platform-raised exit restores the mode, so a host that refuses `SetConsoleCtrlHandler` must not proceed as if it had one. Install the handler before the mode changes, so the failure leaves the console untouched; keep the Unix path as it is, where the equivalent thread failure is not reported and the design says why.
  Verify: `cargo test -p hand --lib attach`
  Verify (Windows): `cargo test -p hand --test windows_console`
  The refused registration itself is proved by reading `crates/hand/src/attach.rs`'s handler call and D3's ordering: no test on this host can make `SetConsoleCtrlHandler` refuse, so these two lines exercise the code around it, not that branch.

## 3. Client: announce end of input

- [x] 3.1 Send one `channel.inputEnd` notification from `write_input_from` in `crates/hand/src/attach.rs` after the input loop ends (end of file, a read error, the escape exit) on both platforms; keep `shutdown(Write)` on Unix only, because on a pipe it is the client's self-close and would cut the drain short. Teach every stand-in that decodes the attachment connection as `channel.input` only to expect the new line - `crates/hand/src/attach.rs`'s `windows_tests` peer, `tests/windows_attach.rs`'s `serve` in `end_of_stdin_detaches_cleanly`, and `tests/channel_attach.rs`'s `read_input` wherever a test reads past end of input - or they fail on it.
  Verify: `cargo test -p hand --lib attach`
  Verify (Windows): `cargo test -p hand --test windows_attach end_of_stdin`
  Verify (Unix): `cargo test -p hand --test channel_attach`
- [x] 3.2 Keep reading `channel.data` until the daemon closes, and end the attachment having delivered what it read when it cannot: at once for a daemon that answers the announcement with `invalid-request`, and after a 2 s bounded wait for one that stays silent; name the constant and both reasons in a comment beside it. Give the bound the seam it needs in `crates/hand/src/client.rs`: `Attachment::set_read_timeout(Option<Duration>)` forwarding to the connection, because `writer()` clears the timeout and `next()` then blocks forever. The input thread signals the pump over a channel when it is announcing - before the write - the pump carries the bound from the start and honours a timeout only once the announcement has arrived, and a read timeout ends the attachment with what it delivered. Prove both, plus the close case, on both hosts: `end_of_input_waits_for_the_daemon_to_close`, `end_of_input_ends_at_a_refusal_without_waiting_for_the_bound` and `end_of_input_ends_after_the_bounded_wait` in `tests/windows_attach.rs`, and their counterparts in `tests/channel_attach.rs` over the existing Unix-socket stand-in. Once 3.4 lands, the first test must assert the attachment ends when the daemon closes - well inside the bound - and not at it.
  Verify: `cargo test -p hand --lib attach`
  Verify (Windows): `cargo test -p hand --test windows_attach end_of_input_`
  Verify (Unix): `cargo test -p hand --test channel_attach end_of_input_`
- [x] 3.5 Prove that a bound expiring inside a message is a failure, on both hosts: with a stand-in that writes part of a line and then stalls, assert `end_of_input_inside_a_message_is_a_failure` - the attachment fails as `ipc-unavailable` after the bound and does not exit `0`. The three cases 3.2 names never leave half a line outstanding, so without this the requirement is asserted by nothing. Put the Windows case in `tests/windows_attach.rs` and its counterpart under the same name in `tests/channel_attach.rs` over the existing Unix-socket stand-in.
  Verify (Windows): `cargo test -p hand --test windows_attach end_of_input_`
  Verify (Unix): `cargo test -p hand --test channel_attach end_of_input_`
- [x] 3.4 Make a Windows pipe read a real pending read, so a peer close is observable: `Shared` holds the pipe split with `tokio::io::split` (a `tokio::sync::Mutex<ReadHalf>` and a `tokio::sync::Mutex<WriteHalf>`, which do not block each other), `Connection::read` awaits `AsyncReadExt::read` selected against the existing self-shutdown notification inside the current budget, and `ERROR_BROKEN_PIPE`, `ERROR_PIPE_NOT_CONNECTED` and `ERROR_NO_DATA` map to `Ok(0)`. Keep the write path's semantics - serialization, budget, closed-pipe classification - unchanged; `split` consumes the pipe, so the write half moves from `try_write` to `AsyncWriteExt::write` under the same mutex, as design D5a rules. Add no `unsafe`, and keep the 2 s bound as a backstop. Verify that an attachment whose daemon closes ends promptly instead of at the bound (`end_of_input_waits_for_the_daemon_to_close`), and that the existing Windows suites still pass.
  Verify (Windows): `cargo test -p hand --test windows_attach`
  Verify (Windows): `cargo test -p hand --test windows_daemon`
  Verify (Windows): `cargo test -p hand-daemon --test windows_slow_dispatch`
- [x] 3.3 Replace `crates/hand/src/attach.rs`'s `a_windows_attachment_never_escapes` (in `mod windows_tests`, not `tests/windows_attach.rs`) with `a_redirected_stdin_is_never_probed_as_a_console`: a redirected stdin is never probed as a console, `begin()` returns `None`, `escaping` stays false, and `0x01`, `0x03` and text still reach the pipe byte-exact. Report the test as skipped, with the reason printed, when the suite's own stdin is a console, so running the gate from a console cannot put that console raw and fail on its own environment.
  Verify: `cargo test -p hand --lib windows_tests -- --show-output`

## 4. Daemon: drain what was already issued

- [x] 4.1 Add `try_recv` to the `AttachmentStream` trait and implement it for the injected test double; the production `Attachment` already has it, so no manager change is expected.
  Verify: `cargo clippy -p hand-daemon --all-targets`
- [x] 4.2 Make `serve_attachment_line` report that the line was `channel.inputEnd`, accept exactly two notifications, and keep refusing any other method, or any line carrying an id, with `invalid-request` naming both accepted notifications. Prove it on the Windows pipe harness that `crates/daemon/tests/windows_slow_dispatch.rs` already drives (extend that file); the Unix `serve_channel.rs` copy is verified on the human-owned Unix run.
  Verify (Windows): `cargo test -p hand-daemon --test windows_slow_dispatch input_end`
- [x] 4.3 On `channel.inputEnd`, drain `try_recv` until `Ok(None)` while the input branch stays armed, writing each chunk as `channel.data`, then close; a genuine end of file keeps today's meaning and delivers nothing further. Cover the drain in `input_end_drains_queued_bytes_before_the_close` and the end-of-file case in `connection_end_without_input_end_delivers_nothing`, on the same Windows harness.
  Verify (Windows): `cargo test -p hand-daemon --test windows_slow_dispatch input_end`
- [x] 4.4 Refuse a `channel.input` that arrives after `channel.inputEnd` as `invalid-request`, writing nothing to the port, in a test named `channel_input_after_input_end_is_refused`, on the same Windows harness.
  Verify (Windows): `cargo test -p hand-daemon --test windows_slow_dispatch input_end`
- [x] 4.5 Let the drain finish even when the client keeps writing after the announcement: the drain branch selected `biased` with the input read first, so a client that streamed `channel.input` after `channel.inputEnd` kept the loop answering `invalid-request` and never reached the `try_recv` → `Ok(None)` that closed the connection. The loop now serves input and drain in strict alternation - one input-first pass, so a line already buffered is refused rather than lost, then one drain-only pass - because dropping `biased` alone was measured to break the refusal; 4.6 proves the starvation is gone.
  Verify (Windows): `cargo test -p hand-daemon --test windows_slow_dispatch input_end`
- [x] 4.6 Prove 4.5: add a case that announces, keeps writing `channel.input` lines, and asserts the connection still closes and the drain's bytes are delivered.
  Verify (Windows): `cargo test -p hand-daemon --test windows_slow_dispatch input_end`

## 5. Console integration coverage

- [x] 5.1 Add `crates/hand/tests/windows_console.rs` (Windows only) with a `CreatePseudoConsole` harness: spawn the built `hand` binary attached to the pseudo console, type `0x01 0x01 0x03` plus text into its input pipe against a stand-in pipe endpoint, assert the stand-in received exactly `0x01 0x03` plus that text, then type `Ctrl-A Ctrl-C` and assert the child exited `0`; restoring the console mode is the bench console check's job, not this harness's, because a console's mode is readable only from a client of that console. Add `windows-sys` as a Windows-only dev-dependency of `hand` for the console API.
  Verify: `cargo test -p hand --test windows_console`
- [x] 5.2 Make the pseudo-console harness prove that the escape exit finishes the delivery: have the stand-in issue `channel.data` before `Ctrl-A Ctrl-C` is typed, and assert the child wrote those bytes and exited `0` - the "Escape exit finishes the delivery" scenario end to end. The current case asserts the typed bytes and the status only, and the piped-stdin cases carry no escape sequence.
  Verify (Windows): `cargo test -p hand --test windows_console`

## 6. Documentation

- [x] 6.1 Rewrite `doc/design.md`'s attaching-a-channel section (drop the deferred-scope paragraph, state the platform-neutral contract and the console facts the code relies on, and add `channel.inputEnd` to the notification list it spells out), add the console row with its `windows-sys` feature to the platform-facts table, change the `unsafe` row from one module to the three sites (the two library modules and the console integration test), and correct the two rows this change falsifies: the terminal-modes row ("Windows holds no console mode") and the signals row ("Windows installs no console control-event handler").
  Verify: `cargo doc --workspace --no-deps --document-private-items`
- [x] 6.2 Replace `README.md`'s Windows attach paragraph - currently a limitation - with the delivered behaviour, make the Unix paragraph's raw-mode sentence platform-neutral instead of scoped to a Unix host, and state the supported floor once beside the install instructions: Windows 10 1809 or later, with the older-console fallback (scancode-pair keys, working attachment) in the same sentence.
  Verify: `Select-String -Path README.md -Pattern '1809'`
- [x] 6.3 State the newest rule in the two summary documents a reader uses to predict behaviour: `doc/design.md`'s attaching-a-channel paragraph and `README.md`'s end-of-input paragraph both say the attachment ends on a refusal or on the 2 s wait, and neither says that a wait expiring with part of a notification already read fails as `ipc-unavailable` because the daemon broke off mid-message.
  Verify: `Select-String -Path doc/design.md -Pattern 'mid-message'`
  Verify: `Select-String -Path README.md -Pattern 'halfway through a message'`

## 7. Integration

- [x] 7.1 Run the full gate on this host and report each command's tail: `cargo fmt --check`, `cargo clippy --workspace --all-targets`, `cargo test --workspace`, `cargo doc --workspace --no-deps --document-private-items`. Name every test the run skipped - by `cfg` gating or by itself at run time - with its reason.
  Verify: `cargo test --workspace`

## Human-owned verification

- Unix host: `cargo fmt --check`, `cargo clippy --workspace --all-targets`, `cargo test --workspace`,
  `cargo doc --workspace --no-deps --document-private-items` on Linux or macOS, after the change is
  committed and reachable there. Not runnable from this Windows host.
- Bench console: attach, type without pressing Enter, type `Ctrl-C` and confirm `0x03` reaches the
  board, exit with `Ctrl-A Ctrl-C`, press `Ctrl-Break` and confirm the console keeps its echo and line
  input afterwards; record the Windows build number and whether VT input was accepted, beside the
  previous change's DTR bench check.
