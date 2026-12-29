# Proposal

## Why

`add-windows-support` deliberately left one hole in `channel attach` on Windows: no console input mode is held, no console control-event handler is installed, there is no escape sequence, and a named pipe's missing half-close loses whatever the daemon had queued when stdin ends. AGENTS.md now requires every feature to be implemented on Windows and on Linux/macOS with fully aligned capabilities, so a platform that behaves differently is a defect rather than an accepted limitation. The Unix side already delivers all of it - raw terminal, `Ctrl-A` prefix, restore on every exit path - so the work is to reach the same contract on Windows, not to choose a new one.

The gap is not cosmetic: without line input disabled, a Windows user must press Enter before anything reaches the board; with processed input on, `Ctrl-C` terminates the attach instead of reaching the channel, so a target that expects `0x03` cannot be driven the way it can from Unix; and end of input silently truncates the last bytes the daemon was delivering.

## What Changes

- **A Windows console is held raw for the whole attachment.** `GetConsoleMode`/`SetConsoleMode` clear echo, line input and processed input on stdin's console handle from the attach acknowledgement through replay, so a key, a control byte or a partial line reaches the channel as typed, and the mode found on entry is restored on every exit path where the console still exists - ordinary close, escape exit, a local or daemon failure, a panic, and a console control event.
- **The escape prefix is the same machine on both platforms.** When stdin is a console, `Ctrl-A Ctrl-C` ends the attachment with status 0, `Ctrl-A Ctrl-A` sends one `0x01`, and any other follower sends itself. The pure escape machine already exists and stays the only implementation; only the `escaping` decision changes from "Unix terminal" to "terminal".
- **`Ctrl-C`, `Ctrl-Z`, `Ctrl-D` and `Ctrl-\` are channel data on Windows.** With processed input cleared, a console interrupt is no longer raised for `Ctrl-C`, so it reaches the channel as `0x03` exactly as it does on a Unix raw terminal.
- **Every other console control event restores the mode instead of leaving a raw console behind.** `Ctrl-Break`, logoff and shutdown cannot be turned into channel data, so a handler installed for the attachment's lifetime restores the mode it found, wherever the console still exists, and then lets the platform's own handling proceed; the process status stays the platform's, and no `128 + signal` claim is made on Windows.
- **End of input finishes the delivery instead of truncating it.** The client sends one id-less `channel.inputEnd` notification before it closes, and the daemon stops taking input, writes what it already holds for that attachment, and closes the connection itself. Both platforms use that one path, so a pipe's missing half-close stops being observable; end of file on a Unix socket stays as the backstop for a client that dies without notifying, and a daemon that never closes ends the attachment after a bounded wait rather than hanging it.
- **A bound that expires inside a message is a failure, not a clean end.** A wait that expires with part of a notification already read has seen the daemon break mid-frame, so the attachment fails as `ipc-unavailable`, while a wait that expires between messages ends it cleanly with what it read. Without the split, a daemon that dies mid-frame would look like a tidy end with one notification dropped.
- **Redirected stdin keeps today's byte-exact path on both platforms.** Pipes, files and inherited handles are never read or changed as a console, `0x01` is ordinary data, and end of input still ends the attachment - the rule the CLI already applies to non-terminal stdin on Unix.
- **The workspace's `unsafe` allow list covers three sites.** Console mode and the control-event handler are FFI, and a pseudo-console test needs the same APIs from a crate of its own, so `unsafe_code` stays denied everywhere except the two Windows library modules - the detached spawn from `add-windows-support` and the new console module - and the `tests/windows_console.rs` integration test, each with a `SAFETY:` note per call.
- **Specs follow the behaviour.** `channel-management`'s "A Windows console is not held raw" requirement is withdrawn and replaced by raw-console requirements stated once for every platform, and its "Attachment notifications" requirement gains the end-of-input notification beside `channel.data` and `channel.input`.
- **Out of scope (deliberate):** no change to capture, the ring, leases, `channel.send`/`channel.write`, JSON shapes, error kinds, the protocol version or board-side protocol; macOS keeps the Unix path untouched, and Windows service/CI work is still absent for the same reason as before.

## Capabilities

### New Capabilities

None. Raw console behaviour is the existing attachment capability delivered on a second platform, so it belongs to `channel-management` rather than to a new capability.

### Modified Capabilities

- `channel-management`: the Windows console exemption is replaced by one raw-console contract for terminal stdin on both platforms - the mode held and restored, control bytes as data, and end of input finishing the delivery through a new client `channel.inputEnd` notification.

## Impact

- `crates/hand`: `attach.rs` (`RawTerminal` gains a real Windows implementation, so `escaping` is no longer always false; the input loop announces end of input and no longer shuts its write side down on Windows), new `console_mode.rs` (host-neutral flag arithmetic, unit-tested on every host) and new `console.rs` (Windows-only FFI: mode read/restore, control-event handler - the second of this change's two allowances), `client.rs` (a Windows pipe read becomes a real pending read, so a peer close is observable), `Cargo.toml` (`windows-sys` gains the console feature for the library and the dev-dependency, and the workspace comment that named one `unsafe` module now names three).
- `crates/contracts`: `channel.rs` gains `NOTIFICATION_CHANNEL_INPUT_END` beside the two existing notification names and `lib.rs` re-exports it as the root re-exports the other two; no payload, method or error kind is added. The notification names stay specified in `channel-management`, which is where the other two live, so no `ipc-protocol` delta is owed.
- `crates/daemon`: `server.rs` (the attachment loop treats `channel.inputEnd` as "stop taking input, finish delivery, close", while end-of-file keeps its meaning), `Cargo.toml` unchanged.
- Tests: `crates/hand/src/attach.rs`'s `windows_tests` replaces the inert-console assertion with its opposite, `crates/hand/tests/windows_attach.rs` and its stand-in peer learn the new notification, and a new `crates/hand/tests/windows_console.rs` drives a real console through a pseudo console; the Unix raw-attach suite stays as it is and proves the shared escape machine, and unit tests cover the mode computation as a pure function.
- `doc/design.md`: the "Attaching to a channel" section loses the deferred-scope note and states the platform-neutral contract, the platform-facts table records the console dependency and the three `unsafe` allowance sites, and the Windows paragraph of `§2` no longer describes an attachment without an escape prefix.
- `README.md`: the Windows attach paragraph described the limitation; it now describes the behaviour, and the install instructions state the supported floor - Windows 10 1809 or later, with the older-console fallback in the same sentence.
- Not affected: the JSON-RPC framing, method names, error kinds, `hand-contracts` payloads, the control-link frame format, board firmware, and every Unix terminal path - the Unix implementation keeps its termios call and its signal restore thread.
