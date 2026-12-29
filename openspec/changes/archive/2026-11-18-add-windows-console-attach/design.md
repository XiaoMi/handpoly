# Design

## Context

See `proposal.md` - Why. The constraints that shape this design:

- **One control flow, already.** `crates/hand/src/attach.rs` has a single `run`, one input thread and one output pump; the platform split is the `RawTerminal` type and the boolean it produces (`escaping = terminal.is_some()`). The escape machine (`escape_step`/`escape_read`) is a pure function whose unit tests already run on any host. `add-windows-support` made the Windows half inert and said so.
- **The Windows transport has no half-close.** `Connection::shutdown(Write)` on a pipe self-closes the client half and wakes the pending reader with end-of-file (D3 of that change), so the client's own `attachment.close()` is what discards daemon bytes still in flight. End of input therefore has to be a *message* if it is to leave delivery intact, and the client must not shut its write side down on Windows.
- **The daemon already has a non-waiting reader.** `channel::Attachment::try_recv` (`crates/daemon/src/channel/manager.rs`) returns queued chunks without awaiting; the `AttachmentStream` trait the server loop uses exposes only `recv`. Finishing what was already issued can therefore be defined without a timer.
- **`serve_attachment_line` accepts exactly one notification today.** Any other method on an attachment connection answers `invalid-request`, so the end-of-input message is a deliberate addition to that path, not a silent pass-through.
- **`unsafe` is a budget.** `unsafe_code = "deny"` with one `#[allow(unsafe_code)]` module (`crates/hand/src/spawn.rs::detached`), documented as the workspace's only `unsafe`. Console mode and a console control-event handler are FFI, so this change spends that budget once more and says so in the same places.
- **The Unix suite drives raw mode through a pty** (`nix`'s `pty` in `crates/hand/tests/channel_attach_raw.rs`). The Windows analogue is a pseudo console (ConPTY), which gives a child a real console handle without touching the test process's own console.

## Goals / Non-Goals

**Goals:**

- Windows reaches the Unix attachment contract by the same code path, not a parallel one: one `RawTerminal` interface, one escape machine, one input loop.
- The console mode is restored on every exit the process has where the console still exists, including the ones the platform raises.
- End of input finishes delivery on a transport with no half-close.
- The `unsafe` addition is one library module plus the console test crate's calls, auditable in one reading each, with the invariants stated at every call.

**Non-Goals:**

- Changing the Unix implementation: `termios`/`cfmakeraw`, the `signal-hook` restore thread and `128 + signal` stay untouched.
- Windows service integration, packaging or CI workflow files.
- Turning console output into a VT-processed stream: this change is about what the user's keystrokes do, not about how captured bytes are drawn.
- Any wire change beyond the single id-less notification: no method, no error kind, no protocol version bump, no payload shape.

## Decisions

### D1. `RawTerminal` is the platform seam, and it decides what a terminal is

The type keeps its shape: `begin() -> Result<Option<Self>, CliError>` and `restore()`. On Unix the body stays byte-for-byte what it is. On Windows:

- `begin` calls `GetConsoleMode` on the process's stdin handle. A failure means stdin is not a console (a pipe, a file, an inherited handle), so it returns `Ok(None)` - the same answer `is_terminal()` gives, and the same rule the spec states for non-terminal stdin.
- Otherwise it stores the mode it found, computes the attachment's mode (D2), installs the control handler (D3), and sets it.
- `restore` writes the stored mode back verbatim and removes the handler; a failure is `internal`, exactly as on Unix.

`escaping = terminal.is_some()` then needs no change, and the escape prefix stops being a Unix-only behaviour without a line of the escape machine moving.

*Alternatives considered:* gating `attach.rs` on `cfg` (two input loops to keep in step, which is the shape this change exists to avoid); using `std::io::IsTerminal` alone (it answers yes or no but does not hand back the mode that must be restored, so the mode would be read twice and the two reads could disagree); giving Windows its own `escaping` flag (a second source of truth for the same question).

### D2. The flags cleared: echo, line input, processed input, quick edit - and VT input is asked for

Cleared:

- `ENABLE_ECHO_INPUT` - the console stops drawing the user's keystrokes over the captured stream. Unix raw mode clears `ECHO`; without this, every typed byte appears twice: once from the console and once from whatever the board echoes back.
- `ENABLE_LINE_INPUT` - a read returns once at least one character is available instead of waiting for Enter. This is the `ICANON`-off plus `VMIN=1,VTIME=0` half of the Unix implementation.
- `ENABLE_PROCESSED_INPUT` - `Ctrl-C` stops becoming a console control event and is delivered as `0x03`, which is what control bytes as data means on Unix once `ISIG` is cleared.
- `ENABLE_QUICK_EDIT_MODE`, together with `ENABLE_EXTENDED_FLAGS` - otherwise a click in the console window enters mark-and-select mode and freezes input until a key the console consumes arrives, silently stalling an attachment. A Unix terminal owns no such state inside the process, so leaving it on would be a Windows-only hang with no error anywhere.

Asked for, with a fallback:

- `ENABLE_VIRTUAL_TERMINAL_INPUT` is set on the first attempt, so keys a terminal sends as escape sequences arrive as those sequences: `Left` becomes `ESC [ D` instead of the two-byte `0x00 0x4B` scancode pair, `Home` becomes `ESC [ H`, and so on. Without it a plugin that drives a board's interactive menu works on Unix and cannot work on Windows, which is a capability gap rather than an encoding nuance. If setting the mode fails, it is set again without that flag before the attachment is refused: some consoles and redirections reject it, and an attachment without VT keys is better than none.

Everything else is left as found - `ENABLE_INSERT_MODE`, `ENABLE_WINDOW_INPUT`, `ENABLE_MOUSE_INPUT` and an already-set `ENABLE_VIRTUAL_TERMINAL_INPUT` - because the mode is restored verbatim, the same rule the Unix side states for the terminal.

*Alternative considered:* enabling VT input unconditionally and refusing the attachment when it is refused. Rejected because it turns an optional capability into a failure mode on hosts where everything else works.

### D3. A console control-event handler restores the mode, then lets the platform end the process

`Ctrl-C` no longer reaches a handler once D2 clears processed input, so the handler exists for the events that cannot be turned into channel data:

- `Ctrl-Break` - the console raises it regardless of input mode; no mode bit turns it into a byte.
- Console close, logoff and shutdown - the console is going away, and the attachment must not leave the *next* console raw.

`SetConsoleCtrlHandler(Some(handler), TRUE)` is called after the mode is read and before it is changed - the same ordering as the Unix signal thread, so an event arriving in between still finds a thread that restores what it found. The handler writes the saved mode back and returns `FALSE`, so the next handler in the chain (the platform default) runs and the process ends the way Windows ends it. Returning `TRUE` would keep a `Ctrl-Break` attachment alive silently, which is worse than the Unix behaviour this stands in for: there a signal exits.

The saved mode lives in a `static AtomicU32` with an unset sentinel, not in the `RawTerminal` value, because the handler runs on a thread the attachment does not own and may not see that value. `GetStdHandle` and `SetConsoleMode` are both permitted in a control handler; the handler allocates nothing and takes no lock. A registration that fails is `internal` and the attachment does not start: the spec promises the platform-raised exit restores the mode, and proceeding handlerless would break that silently while the mode was still untouched. The Unix path keeps its own choice - a restore thread that cannot be spawned leaves the default signal behaviour in place and is not reported - because there the failure is an operating-system refusal the caller cannot act on, and the process still dies by the signal.

*Alternative considered:* no handler, relying on the console usually being destroyed. Rejected: `Ctrl-Break` leaves a live console with echo off and line input off after the attachment exits, so the user's next command in that window sees no echo and no Enter - a trap the handler removes for a few lines of code.

### D4. `crates/hand/src/console.rs` is the second `#[allow(unsafe_code)]` module

The module is `#[cfg(windows)]` and holds the FFI: the stdin mode probe, the mode set, the control handler and its static. The flag arithmetic it needs is not FFI and does not belong behind `cfg`: `crates/hand/src/console_mode.rs` is host-neutral - no `cfg` on its logic, no dependency, plain `u32` constants mirroring the `windows-sys` flags - and holds `raw_mode(original) -> u32` plus its virtual-terminal-input fallback, so the part with logic in it is proven on every host (D7) and `console.rs` only converts to and from `CONSOLE_MODE`. Because its only consumer is Windows-only and the workspace denies warnings, the module carries one host-scoped allowance with its reason - `#![cfg_attr(not(windows), allow(dead_code))]` - and nothing else gated. Each `unsafe` call carries a `SAFETY:` note stating:

- the handle is the process's own standard input handle from `GetStdHandle`, never closed or duplicated by this module;
- the mode value is a plain `u32` copy with no pointer or lifetime;
- the handler is an `extern "system" fn` closing over nothing but the static, registered and removed through the same function pointer, so it can never outlive its registration;
- the static is accessed only with `Ordering::SeqCst`.

Consequences, accepted:

- `Cargo.toml`'s comment on `unsafe_code = "deny"` and the `doc/design.md` platform-facts row both stop saying one module and name three sites: the two Windows-only library modules - `spawn::detached` and `console` - and the `tests/windows_console.rs` integration test, which is its own crate and needs the console, pipe and process-creation calls to drive a pseudo console. Everywhere else stays a build error.
- `hand`'s Windows dependency on `windows-sys` gains the `Win32_System_Console` feature; the test's Windows dev-dependency needs the console, pipes, storage and process-creation features. No crate is added to the tree.

*Alternative considered:* putting the console calls inside `spawn::detached` to keep the allow list at one. Rejected: that module is a process-creation transaction with its own invariants, and merging an unrelated FFI surface into it makes both harder to audit.

### D5. End of input is announced, and the client keeps reading until the daemon closes

- `hand-contracts` gains `NOTIFICATION_CHANNEL_INPUT_END = "channel.inputEnd"`: an id-less notification with no `params`, built with the same `Request` envelope `send_input` already uses (`params: None`).
- `write_input_from` sends it once after the loop ends - end of file, a read error, or the escape exit - on every platform, and then keeps its `shutdown(Write)` on Unix only. On Windows it must not shut the write side down: per D3 of the previous change that is the client's self-close, which would end `pump_output` before the drain the notification exists to allow.
- The input thread never closes the connection. `run` keeps its order - pump to completion, then `attachment.close()` - so the client reads `channel.data` until the daemon closes, which is now the daemon's decision on both platforms.
- Bounded grace: after sending the notification the client waits up to 2 s for the daemon to close, then closes anyway and delivers what it has read. The bound covers the daemon that stays silent; a daemon that answers the announcement with `invalid-request` is refused by the spec's own clause and ends the attachment at once, because it can never honour the announcement and hanging the user's terminal on a protocol mismatch is worse than ending it. A Unix attach never needed the bound because `shutdown(Write)` still ends the connection there.
- Two stand-ins decode every line on the attachment connection as `channel.input` - `crates/hand/src/attach.rs`'s `windows_tests` peer and `tests/windows_attach.rs`'s stand-in - and both fail on the new line until they learn it. They are part of this decision's work, not a later cleanup. The Unix stand-in in `tests/channel_attach.rs` reads with `read_input`, which returns `None` for any other method, so it tolerates the new line where it stops at the expected bytes; it still needs the same treatment wherever a test reads past end of input.
- The bound needs a seam the attachment does not have. `Attachment::writer` clears the read timeout (`crates/hand/src/client.rs`), so `next()` blocks until the daemon closes - right while it is delivering, wrong once stdin has ended. `Attachment` therefore gains `set_read_timeout(Option<Duration>)` forwarding to the connection, the input thread signals the pump over a channel when it *is* announcing - before the write, so a pump that reads a refusal first cannot have to judge an announcement it was never told about - and the pump carries the bound from the start, honours a timeout as the bound expiring only once the announcement has arrived, and returns `Ok` having delivered what it read. The cost of that order is the other one's guarantee: a write blocked for the whole bound lets the pump end first, which is the daemon-not-reading case the spec covers as a connection that ends without the announcement.
- **The Windows read path changes, because a pipe's close is invisible to a readiness wait.** Windows reports a peer disconnect only through a *completed* read: mio schedules one overlapped `ReadFile` in the background and hands its completion - bytes or `ERROR_BROKEN_PIPE` - to the next read (`mio-1.2.5/src/sys/windows/named_pipe.rs`). `Connection::read`'s `readable().await` + `try_read()` never issues one, so that completion is never collected: measured on this host, a stand-in that closed at 12 ms left the client blocked until the 2 s bound. The pipe is therefore split with `tokio::io::split` at construction - `Shared` holds a `tokio::sync::Mutex<ReadHalf>` and a `tokio::sync::Mutex<WriteHalf>`, whose halves do not block each other, so a pending read cannot lock out a write - and the read becomes a real `AsyncReadExt::read` selected against the existing self-shutdown notification, with `ERROR_BROKEN_PIPE`, `ERROR_PIPE_NOT_CONNECTED` and `ERROR_NO_DATA` mapped to `Ok(0)` by the classifier that already maps them. Cancelling a read stays safe because the attachment has one reader: the dropped future leaves mio's in-flight read to hand its completion to the next read. This is what `herdr-core` gets by reading through `interprocess` with tokio (`read_line`/`fill_buf`), and it is why polling `PeekNamedPipe` - the older `herdr`'s approach in `src/ipc.rs` - is not needed: it would cost an `unsafe` call and a poll interval to see what a pending read reports for free. With this, `AttachmentEvent::Closed` becomes reachable on Windows and the bound goes back to being a backstop no ordinary attachment pays.
- Once the announcement has arrived, the daemon's `invalid-request` ends the attachment as success, because a daemon that cannot honour the announcement will never close the way the attachment expects, and the spec gives that case its own clause rather than the bound. Every other late error still fails the command.
- A timeout is the bound only between messages. A read that expires holding part of a line has seen the daemon break mid-frame, so the attachment fails as `ipc-unavailable` instead of exiting `0` with a notification dropped on the floor; the daemon writes one line per `write_all`, so that window needs a stall the attachment cannot otherwise tell apart. The seam bullet above honours a timeout as the bound expiring only where no partial line is held, which is what makes the two requirements agree.

*Alternative considered:* relying on `shutdown(Write)` alone and accepting the loss on Windows (today's behaviour). Rejected: it is precisely the limitation this change removes. *Alternative considered:* a `channel.inputEnd` request with an id. Rejected: there is nothing to acknowledge, and an id would put an error response onto a stream the client is reading as data.

### D5a. The Windows read is a pending read, not a readiness wait

The read-path decision above is its own unit of work because it changes every Windows read, not only the attachment's: `Connection::read`, `probe` after a request and `call_socket` all go through it. The split halves are built once in `Shared`, so no caller changes shape, and `AttachmentEvent::Closed` - unreachable on Windows today - starts arriving. The error mapping is the one already used when a write finds the pipe gone: `ERROR_BROKEN_PIPE`, `ERROR_PIPE_NOT_CONNECTED`, `ERROR_NO_DATA` become `Ok(0)`. The write half moves mechanically from `writable()` + `try_write` to `AsyncWriteExt::write` under the same `tokio::sync::Mutex`, because `split` consumes the pipe and a `WriteHalf` has no `try_write`: serialization, the write budget, the error surface and the classifier all stay as they were, and every Windows suite that speaks the protocol passes unchanged. The evidence is the existing Windows suites (`windows_daemon`, `windows_slow_dispatch`) plus the attachment cases, all of which run on this host; the close case measures 0.08 s against the 2 s bound.

### D6. The daemon drains what it already issued, then closes

- `serve_attachment_line` reports whether the line was `channel.inputEnd` (an enum rather than `()`), and the loop then serves input and drain in strict alternation: one input-first pass, so a line already buffered is refused instead of lost, followed by one drain-only pass that takes exactly one `try_recv` chunk. Neither pass blocks, so a cancelled select cannot drop a chunk. Dropping fairness (`biased`) was tried first and measured to break the refusal - the drain can find an empty queue and close before the buffered line is read - so the alternation is what makes both properties deterministic: a client that keeps writing after the announcement gets one line refused and one queued chunk drained per pair of passes, which empties the queue and closes the connection.
- Draining is `AttachmentStream::try_recv`, added to the trait and implemented by the injected test double: write queued chunks until `Ok(None)`, then break. `Ok(None)` is the definition of nothing further was issued, so the end of an attachment stays deterministic - no sleep, no polling interval, no grace constant on the daemon side. The alternation above is what keeps a writing client from starving that break; with it removed, the starvation test fails in under a second.
- An error from `try_recv` during the drain is written as the structured reason on the existing path, so a channel that went offline is reported rather than swallowed.
- A genuine end of file without the notification keeps today's meaning: the client died, the subscription is removed, and nothing further is delivered. That is the backstop for a crashed client and what the spec's client-that-dies scenario states.
- A line that is neither notification is refused with `invalid-request` by the existing method check, which now names two accepted notifications; a `channel.input` that arrives after the announcement is refused because the loop has recorded that input ended, not because of the method check - that check would otherwise accept it and write to the port.

*Alternative considered:* a daemon-side timer (keep delivering for 100 ms after input ends). Rejected: it makes the end of every attachment depend on a wall clock and on scheduling, and it would deliver bytes captured after stdin ended, which is not what already issued means.

### D7. Verified through a pseudo console, not by inspection

- `raw_mode` is a pure function over `u32` flag bits in the host-neutral `console_mode` module, so its unit tests run on Unix too: the flag arithmetic is proven on every host, and only the FFI around it is Windows-only. A module that is `#[cfg(windows)]` would compile none of its tests on the Unix gate, which is the shape the spec reviewer rejects.
- `crates/hand/tests/windows_console.rs` (Windows only) spawns the built `hand` binary on a `CreatePseudoConsole` console: it types `0x01 0x01 0x03` plus text - the doubled escape prefix, `Ctrl-C`, then letters - and asserts the stand-in pipe received exactly `0x01 0x03` plus that text, then types `Ctrl-A Ctrl-C` and asserts the child exited `0`. Bytes arriving without an Enter is what proves the console was held raw, so that half is covered end to end. This is the Windows counterpart of the `nix` pty the Unix suite uses; it exercises D1-D3 and D5. A control test, `a_pseudo_console_starts_a_client`, runs `cmd.exe` on a console with no stand-in and asserts its rendered output, so a host that cannot start a console client reports that instead of blaming the attachment. The harness needs `STARTUPINFOEXW.cb` set, the `HPCON` passed by value with `size_of::<HPCON>()`, and `STARTF_USESTDHANDLES` with null handles - without the first two the child dies with `STATUS_DLL_INIT_FAILED`, and without the third it inherits the test's own standard handles - so those three are stated in the file rather than rediscovered later.
- A probe test replaces `crates/hand/src/attach.rs`'s `a_windows_attachment_never_escapes` in the same module, so that a redirected stdin is never probed as a console and `0x01`, `0x03` and text still reach a pipe byte-exact; `tests/windows_attach.rs` keeps the stand-in-pipe cases and learns the end-of-input line (D5). Verify with `cargo test -p hand --lib attach` and `cargo test -p hand --test windows_attach end_of_stdin`. The probe test reports itself skipped, with the reason printed, when the suite's own stdin is a console - otherwise it would put that console raw and fail on its own environment rather than on the behaviour; the gate runs in a redirected session, where it does run.
- A third pseudo-console case covers the escape exit's delivery: the stand-in issues one `channel.data` before any key is typed, the case types `Ctrl-A Ctrl-C`, and it asserts the console rendering contains that text, that no byte of the exit sequence reached the channel, and that the child exited `0`. Console output is read back through the console's own rendering, which is where a console client's stdout goes.
- Daemon: `serve_channel.rs` gains a drain test (bytes queued, `channel.inputEnd`, client reads all of them before the close) and an end-of-file-without-notification test (nothing further is delivered).
- The ConPTY harness needs `windows-sys`'s console feature as a Windows-only dev-dependency of `hand`, and Windows 10 1809 or later; the latter is recorded in the verification task rather than claimed by a spec.

### D8. The facts that stay verified by reading code

Recorded so no reviewer mistakes them for coverage:

- `Ctrl-C` is not a console control event while the attachment holds the console raw, because D2 clears `ENABLE_PROCESSED_INPUT`; the ConPTY test proves the byte reaches the channel, not the absence of the event.
- A typed non-ASCII character is encoded in the console's input code page, because the client reads stdin as bytes. This is the contract the Unix side already states - the bytes the terminal layer delivers - and a Unix terminal in a non-UTF-8 locale delivers its locale's encoding for the same reason. Converting through `ReadConsoleW` to UTF-8 would be a different contract on Windows, not a closer one.
- The console mode's *restore* is not asserted by the pseudo-console suite: a console's input mode is readable only from a client of that console, and the test process would have to give up its own console to become one. What the suite asserts is the consequence that matters - typed bytes arrive with no line ending, so the console was held raw - and the restore itself is the bench check's job (`Ctrl-Break`, then confirm echo and line input survive). The same limit applies to the signal path on Unix, where the pty suite proves the bytes and the bench proves the restore.
- A refused control-handler registration cannot be produced from a test on this host, so "registration failure is `internal` before the mode changes" is proved by reading `crates/hand/src/attach.rs`'s handler call and D3's ordering, not by a test. The task that adds it says so beside its Verify lines, so the claim is not mistaken for coverage.

### D9. Docs corrected with the code

`doc/design.md`: the section on attaching to a channel drops the deferred-scope paragraph and states the platform-neutral contract; the platform-facts table gains the console row with its `windows-sys` feature, the `unsafe` row names the three allowance sites, and the three statements this change falsifies are corrected - the terminal-modes row and the signals row, which say Windows holds no console mode and installs no control-event handler, and the attachment paragraph that lists only `channel.data` and `channel.input`. `README.md`'s Windows attach paragraph describes the behaviour instead of the limitation, and the sentence in the Unix paragraph that scopes raw mode to a Unix host becomes platform-neutral. The notification names in `hand-contracts` and in the channel spec agree.

### D10. The Windows floor is stated once, and the byte contract is not widened

- **Floor: Windows 10 1809.** The README gains one sentence beside the install instructions - supported on Windows 10 1809 or later, and on an older console the attachment still works with scancode-pair keys instead of VT sequences. 1809 is the oldest host on which the ConPTY suite can run, so it is the oldest behaviour this project can prove; claiming older would promise a console path nothing exercises, and claiming newer would drop hosts the D2 fallback already keeps working. The build the bench verified is recorded in the verification task rather than becoming the floor, because a single host is evidence, not a range.
- **Encoding is closed, not deferred.** The contract on both platforms is the bytes the terminal layer delivers (D8), and converting through `ReadConsoleW` would give Windows a contract Unix does not have. A board that needs UTF-8 from a non-UTF-8 console is a change to what the host sends, not a fix to this one.

## Risks / Trade-offs

- **`ENABLE_VIRTUAL_TERMINAL_INPUT` is refused on older consoles.** Keys then arrive as scancode pairs while everything else works, and the user has no way to know. → The D2 fallback keeps the attachment working, the tasks record a check on a current Windows 10/11 host, and the noise (a plugin's arrow-key sequences arriving as two bytes) is visible in the captured bytes rather than silent.
- **A control handler runs during shutdown, when the console may already be gone.** A `SetConsoleMode` that fails there is discarded, so a console that is already being destroyed is not promised a restore. → The spec states that exclusion, so the scenario and the code agree; the case that matters for a live console, `Ctrl-Break`, is the one where the handle is valid.
- **A growing `unsafe` allow list weakens the audited-exception story.** → Each allowance is scoped - to a module, or to the one integration test crate that needs a console - every call carries a `SAFETY:` note, the invariants are restated in `doc/design.md`, and `raw_mode` - the part with the logic - is a safe pure function tested on both hosts.
- **The 2 s grace is a wall-clock constant in the client.** It is paid only by a client attached to an older daemon, and only after stdin has already ended. → Named in D5 with the mixed-version case as its only justification.
- **`try_recv` can starve a capture writer between two chunks.** The drain holds the subscription lock once per chunk, not across the loop, and each chunk is one already-issued slice. → Bounded by the existing 4 MiB per-attachment queue, so a drain cannot outlive the queue it drains.
- **The ConPTY test is the only end-to-end proof of the console path.** A harness bug could pass while a real console behaves differently. → The verification task re-runs the escape exit and `Ctrl-C`-as-data by hand on a bench console, in the spirit of the DTR bench check the previous change added.
- **A typed `Ctrl-A` still cannot be delivered as a lone `0x01`.** `Ctrl-A Ctrl-A` sends one, exactly as on Unix, so nothing regresses; a board that needs an odd number of raw `0x01` bytes needs the double prefix.

## Migration Plan

- Ship the CLI and daemon from one build, as today. The protocol version stays at 1; the only wire addition is an id-less notification that an older daemon answers `invalid-request`, which the client treats as the end of the attachment - no waiting on a daemon that cannot answer.
- No persisted state changes. Nothing is written to the console or the filesystem beyond what the attachment already wrote.
- Rollback is reverting the change: no new file format, and a reverted client holds no console mode differently from the current one.
- Verification per host: `cargo fmt --check`, `cargo clippy --workspace --all-targets`, `cargo test --workspace` and `cargo doc --workspace --no-deps --document-private-items` on Windows and on Unix; the Windows run includes `windows_console.rs` and the bench console check.
