<!-- Reviewed like code. Drift in the prose is a review concern, so update this
     document in the same change as the CLI it names. -->

# hand: the agent manual

`hand` is the command line of the HAND PC SDK. It is a thin client of one
resident daemon, and the daemon is what owns the serial ports, the USB control
links and one retained capture ring per channel. A command asks the daemon for
one thing, prints the answer, and exits; it never opens a serial port or a board
control link in its own process.

Three nouns are worth keeping apart:

- a **DUT** is one board, selected only by its enumerated 16-digit uppercase
  `hw_id` (`05B8FFD649769855`), or by omitting the selector for the bench's only
  board. A product document's `model` is what the manual reports, never a
  selector;
- a **channel** is one logical channel of a DUT, named by its canonical locator
  (`<word>:<N>`): a locator names a channel of the board rather than a USB
  device model, and its word names the channel and decides nothing else - no
  setting rule or behaviour follows from the word; each board declares the
  channels it carries over the control link, the daemon binds only the channels
  the board declares, and the host keeps no per-board file of its own; the
  product document may declare an alias for a channel. A channel's `transport`
  says what protocol its bytes speak, and alongside its name, state and
  throughput rate the host also reports the channel's `port`, its
  OS serial port name, or `null` when it has none. A `port` name is mapping
  information, not a
  promise that an external tool may open that port while the daemon captures the
  channel;
- the **daemon** is the process that holds both and reaches them over a
  per-user Unix socket (a named pipe on Windows). It outlives the command that
  started it.

## Contracts

### stdout carries the payload, nothing else

Warnings, progress and diagnostics go to stderr, so the stdout of every command
can be piped or parsed without filtering. The default output is human-readable
text, a table for a list, or the raw bytes of a channel read or attachment.

### `--json` prints exactly one object

`--json` is a flag of the command that reports, never a global flag:
`hand device list --json`, not `hand --json device list`. With it, stdout parses
as exactly one JSON object and nothing else, with field names that stay stable
as messages are reworded. Lists keep their single-object shape
(`{"devices":[...]}`, `{"channels":[...]}`). Binary payloads are base64 in
`data`, and `hand channel attach --json` is the one streaming exception: one
JSON object per received payload, one per line.

### Exit statuses

- `0`: success, including a query that answers with a negative fact such as "no
  daemon is running" or "no devices found". Reporting an absence is not a
  failure.
- `1`: execution failure after the arguments parsed. stdout stays empty and
  stderr carries one structured error object.
- `2`: the parser rejected the invocation before any work started: an unknown
  subcommand or flag, a malformed value, `--skill` beside a subcommand, or no
  subcommand at all. stderr carries the parser's own diagnostics.
- `hand device status` is the live-reading exception inside `1`: when the board
  its `--device` selector named gave no answer, or it found no board to read, it
  exits non-zero while its report stays on stdout.
- `hand channel attach` reports what ended the attachment, described under
  "Attaching to a channel": `0` after `Ctrl-A Ctrl-C` or end of input,
  `128 + signal number` on Unix signals, and the platform's own exit status on a
  Windows console control event.

### Errors are one object on stderr

A command that fails after its arguments parse writes one JSON object to stderr,
in both output modes, and leaves stdout empty:

```json
{"kind":"daemon-not-running","message":"no daemon is running at /run/user/1000/hand-1000/daemon.sock","hint":"start one with `hand daemon start`"}
```

`kind` is the stable member to branch on, `message` says what happened, and
`hint` appears when a next step is known. A reading that did not happen is not
an invocation failure: the report stays on stdout, one stderr line names each
unreadable board, and no structured error object is written.

### The daemon starts lazily

These commands start a daemon when none answers, opening no port themselves:
`device list`, `device setup`, `device dump`, `device status`, `call`, `download`,
`plugin info`, `channel ls`, `channel read`, `channel attach` and `channel send`.
`plugin check` validates one document and never needs a daemon; every command
above may start one. `daemon status` and `daemon stop` observe
an existing daemon but never start one; `daemon start` ensures one runs.

## Daemon: start, status, stop

`hand daemon start [--json]` ensures a daemon runs and reports its state; add
`--foreground` to keep it in this process instead of detaching it.

```bash
hand daemon start --json
hand daemon status --json
hand daemon stop --json
```

`status` is a pure observation: it reports `running: false` and exits `0` when
none answers. `stop` reports a `daemon-not-running` failure when none answers,
because it was asked to end one.

## Device: list, setup, dump, status

`hand device list [--json]` discovers configured and unconfigured boards and is
the first command to run on a new bench. One that has published a product
document is reported under that document's `model` in the `dut` member, but a
model never selects a board: `--device` selects a board only by its enumerated
16-digit `hw_id`, or, when omitted, the bench's only board.

```bash
hand device list --json
```

`hand device setup [--from <FILE>] --device <HW_ID> [--json]` validates the
hardware ID, the product document and the package it builds, publishes that
package to `/product/plugin.pkg` on the named board, then reads the package back
and compares the bytes. A successful setup confirms only that the package was
written and verified, not that new channels are usable: setup prints that on
stderr, and adding or changing a board carrier requires a board restart before
the channel exists. `--from` defaults to `.hand/plugin.json` under the
directory the command runs from. It writes no local binding file: the document
itself is the product document, and the published package is the only per-board
state. Stop the running product before replacing its package.

```bash
hand device setup --device 05B8FFD649769855
hand device setup --from .hand/plugin.json --device 05B8FFD649769855 --json
```

A product document declares in its `carriers` member the devices that carry a
channel the board's own description does not declare. Each entry names one
channel locator and one of two device kinds. An `attached` entry is the USB
device that was wired to the board when it was packaged: it carries `channel`,
`device` `attached`, a non-zero `vid` and `pid` and an `interface` number, and
may carry the device's `serial`. For a channel the board already declares, an
entry may add only that serial; it can never re-point, replace or remove a
channel the board declares, and an entry that contradicts the board fails the
channel commands that need the binding as `config-invalid` naming the
document. A `board` entry is a peripheral the board's firmware instantiates on
the pads the entry names: it carries `channel`, `device` `board`, the
`peripheral` type (`uart`) and the two pad numbers `tx` and `rx`. The firmware
applies a `board` entry when the board boots, so a publish takes effect at the
board's next boot and adding or changing one requires a board restart, and the
board refuses an entry
whose pads are reserved or nonexistent or whose peripheral it cannot drive;
the commands that need the document report that refusal as `config-invalid`
naming the document, the channel and the board's reason, with the next action:
correct the carrier or the resource conflict, publish the corrected package
again and restart the board. A publish that succeeded is therefore not
evidence that the carrier is usable. A channel a `board` entry adds is carried by
the board alone and has no port the daemon can hand to an external tool.
`hand device setup` publishes that document to the board: an `attached` entry
whose read-back agrees takes effect on the next binding attempt without a
restart, a replug or a new session, and removing the member restores the
board's own channels.

`hand device dump --to <DIR> [--device <DEVICE>] [--force] [--json]` is the
reverse of `device setup --from`: it reads `/product/plugin.pkg` through the
daemon and writes the package's manifest bytes to `<DIR>/plugin.json` and its
script bytes to `<DIR>/<script>`, creating `<DIR>` and the script's
subdirectories. `--device` names one enumerated 16-digit `hw_id`; omit it to
read the bench's only board. Every rule is decided before the first write -
the package's format, the document's rules, the script section as UTF-8 text and
the declared `script` as a path inside `<DIR>` - so a refused package creates no
directory, writes nothing and prints nothing on stdout. Existing files are
replaced only with `--force`, and without it the command fails naming the file.
The two files are the package's own bytes, never re-rendered, so the package
`hand plugin check` builds from `<DIR>/plugin.json` equals the board's file byte
for byte. A script that leaves `<DIR>` - the shared script a document may
declare - cannot be exported and is refused; declaring one stays legal.

```bash
hand device dump --to out --device 05B8FFD649769855 --json
```

`hand device status [--device <HW_ID>] [--json]` reads each online board's live
state through the daemon. Omit `--device` to read every board; name one
enumerated `hw_id` to read that board alone. A board that does not answer is
reported with its reason, and the command exits non-zero because the reading it
was asked for did not happen.

```bash
hand device status --json
hand device status --device 05B8FFD649769855
```

### Which product document applies

A board publishes one product package, so the document selected at request time
is the board's: its `model`, target, channels and hooks come from that package.
The checkout is the exception: when the directory the command runs from holds
`.hand/plugin.json`, that local document is selected only if its `model` pairs
with the published one, and the answer reports `source: local`. Only a local
document that is absent leaves the published package in use, and the answer
reports `source: board`; a local `.hand/plugin.json` that is present but whose
`model` differs is refused, naming both models, before any channel is lent, and
never falls back to the published document. A board that publishes nothing has
no document to select. The directory is always the one the command runs from,
independent of any shell history; old per-user files under the identity
directory (for example `%APPDATA%\hand\devices\`) are no longer read.

## Channel: ls, read, send, attach

`hand channel ls [--device <HW_ID>] [--json]` lists the bound channels in
locator order, with each channel's declared alias, `port` member, declared
`transport` and state (`capturing`, `offline` or `lent`), and its `TX` and `RX`
throughput columns in `B/s`, `KiB/s` or `MiB/s` (`N/A` for a row without a rate).
The table headers run `DUT`, `CHANNEL`, `ALIAS`, `PORT`, `TRANSPORT`, `STATE`, `TX` and `RX`;
the `PORT` column between `ALIAS` and `TRANSPORT` holds the channel's OS serial port name
verbatim as the OS spells it (such as `COM5`, `/dev/ttyUSB0` or `/dev/ttyACM1`) or `-` in the
table for a channel with no dedicated OS serial port, and `--json` reports that `port` as a
string or `null` in JSON for a channel with no dedicated OS serial port. A `port` name is
mapping information, not a promise that an external tool may open that port while the daemon
captures; `state` alone expresses availability. The transport is the one the board's
description declares for the channel, printed as `uart`.

```bash
hand channel ls --json
```

Channel settings - baud rate, line ending, parity and the channel alias - are
edited in the product document and published with `hand device setup`; there is
no host-side channel settings command. The daemon resolves a channel by its
canonical locator or by the alias the selected document declares.

`hand channel read <CHANNEL> [--tail <TAIL>] [--device <HW_ID>] [--json]`
non-destructively reads retained bytes; reading twice returns the same bytes and
consumes nothing. `--tail` takes `all`, a byte count, or a `k`/`M` count and
defaults to `4k`; `--tail 0` reads nothing. Default output is the raw bytes with
no added newline; `--json` is one object with `dut`, `channel` and base64 `data`.
It stays readable while the channel is offline. Capture is best-effort: the
retained history is bounded and data may be lost, so a read says what was
retained, never that every byte was observed.

```bash
hand channel read serial:0 --tail 4k
hand channel read serial:0 --tail 1k --json
```

`hand channel send <CHANNEL> [<TEXT>] [--raw <HEX>] [--device <HW_ID>] [--json]`
writes either UTF-8 text, with the channel's configured line ending appended
(LF by default), or raw hexadecimal bytes with nothing appended. Exactly one of
the two forms is allowed.

```bash
hand channel send serial:0 "AT"
hand channel send serial:0 --raw 01030d0a
```

`hand channel attach <CHANNEL> [--tail <TAIL>] [--record <FILE>] [--json]`
pipes the channel's received bytes to stdout and stdin to the channel; see
"Attaching to a channel" below.

## Call: run one function a board's plugin script defines

`hand call <FUNCTION> [ARGS]... [--device <DEVICE>] [--json]` calls one function
of the Python plugin script the daemon selected for that board, with positional
scalar arguments. `--device` names one enumerated 16-digit `hw_id`; omitting it
calls the bench's only board. The script is delivered once per daemon session,
so the board's VM state survives between calls.

```bash
hand call read_temperature --device 05B8FFD649769855
hand call set_relay 1 true --device 05B8FFD649769855
hand call blink --json
```

Each `[ARGS]` position is classified by a frozen ladder before any daemon is
contacted, in exactly this order:

1. `true` or `True` is boolean `true`; `false` or `False` is boolean `false`;
   `null` or `None` is `null`. `TRUE` and `yes` are strings.
2. A leading `"` is one JSON string literal: `"100"` is the string `100`, and a
   malformed quote (`"unterminated`, `"a"b`) is rejected with exit status `2`
   before any daemon is started or contacted.
3. `0x` followed by 1 to 16 hex digits that fit a signed 64-bit integer is an
   integer: `0x10` is 16. `007`, `05B8FFD649769855` and `0X10` are strings.
4. A JSON integer without a leading zero that fits a signed 64-bit integer is an
   integer: `42`, `-5`. `+5`, `1_000`, `0b10` and a larger integer are strings.
5. A finite JSON float with a fractional or exponent part is a float: `3.3`,
   `-0.25`, `1e3`. `.5`, `1.`, `1e400`, `nan` and `inf` are strings.
6. Everything else is a string verbatim: `dfu`, `mode=dfu`, `AT+CSQ`.

Negative decimal numbers (`-5`, `-0.25`) need no `--`; unknown flags (`--foo`,
`-x`) are still rejected with exit status `2`. `--` stops flag parsing, so
flag-like arguments pass as data and run the same ladder: `hand call send_flag
-- --device -v -1e-3` sends the strings `--device` and `-v` and the float
`-0.001`. Keyword arguments (`key=value`) are deferred; a bareword containing
`=` is a string, so it needs no quoting.

The daemon renders the arguments into Python literals, so raw text is never
inserted into the call: `hand call set_relay 1 true` runs `set_relay(1, True)`
on the board, and quotes, backslashes and control bytes in string arguments
travel as Python escapes.

To pass a string that would otherwise classify as a boolean, null or number,
quote it as one JSON string literal. Quoting differs per shell; each row sends
the string `1.2` to `set_gain`:

| Shell | Spelling |
| --- | --- |
| bash, zsh | `hand call set_gain '"1.2"'` |
| PowerShell 7.3+ | `hand call set_gain '"1.2"'` |
| Windows PowerShell 5.1 | `hand call set_gain "\"1.2\""` |
| cmd.exe | `hand call set_gain "\"1.2\""` |

A half-mangled quote that still starts with `"` fails fast with exit status `2`,
so no shell accident reaches the board silently.

## Download: run a product document's download block

`hand download [<IMAGE>] [--device <HW_ID>] [--target <TARGET>] [--json]` runs
the `download` block of the selected DUT's product document. `--device` names
one enumerated 16-digit `hw_id`; omit it to use the bench's only board. A
document that declares one target needs no `--target`; one that declares several
requires it. The daemon lends the board and, only when the target declares one,
its channel for the run. The host validates the image after the lend but
settles it before any hook or the programmer runs; a failure there still gives
the lease back exactly once.

```bash
hand download firmware.bin --device 05B8FFD649769855
hand download --target factory --json
```

A target's `channel` is optional. A target without one needs no Hand UART - an
SWD-only programmer is the common example: Hand opens no CH344 port, declares no
serial port and no baud rate, adds no fabricated `serial:` entry to the channel
list and sends no target UART traffic. That says nothing about the programmer's
transport; it only means Hand lends no channel to it. A no-UART download keeps
the owning board's lease for the whole run, through the `declared power hooks`
and the programmer, and releases it once at the end. A document that renders
`{port}` or `{baud_rate}` for a target without a channel is refused as
`config-invalid` before any hook or the programmer, because there is no value
to put there.

A board source requires an explicit host `<IMAGE>`: the published package's
directory is never treated as a host image directory, and omitting the image
fails before any hook or the programmer. `<IMAGE>` wins over the document's
`image`.

The report carries eleven members in a fixed order (`dut`, `hw_id`, `target`,
`channel`, `port`, `image`, `pre_download`, `post_download`, `exit_code`,
`stdout`, `stderr`). For a no-UART target JSON reports `channel` and `port` as
`null`; text prints `-`; Hand invents no port, baud rate or channel there.

Download hooks are explicit per target: only the selected target's
`pre_download` and `post_download` names run, in that order around the
programmer. An omitted hook always skips, even when the script defines a
conventional function, and different targets share a hook only by naming the
same function explicitly. Both hooks run on the board the lease named, not on
a selector, so a no-UART board can power up before SWD without borrowing a UART.

Every failure after the lend releases the lease exactly once; when the release
also fails, the primary failure's kind is still what the command reports.

A target MAY declare `success`, the output its programmer must show for the run
to count as a success. It is optional: a target that omits it keeps the exit
status as the only fact that decides the run, exactly as before this member
existed, and nothing is compared.

```json
{"name": "burn", "channel": "serial:3",
 "command": ["upgcmd", "-u", "{port}", "-b", "1000000", "-p", "image", "{image}"],
 "success": {"stdout": "successfully!"}}
```

`success` carries `stdout`, `stderr` or both, each a non-empty string the named
stream must contain. A programmer that exits `0` without the text is
`device-provision-failed`, the same kind a non-zero exit reports, and the
post-hook does not run. This exists because some programmers exit `0` when they
did nothing at all: `upgcmd` exits `0` after printing `No uart device connected`
when its board never entered upgrade mode, so the exit status alone reports a
flash that never happened.

The text is sought in the **last 1 KiB** of the stream, not anywhere in the
output. A verdict followed by more output has left the tail and is not credited,
because the rule is "the tool finished saying this", not "the tool once said
this". Matching is a literal, case-sensitive substring of the captured bytes:
declare the tool's own success sentence, never a generic word like `OK` that an
error message could also contain, and leave the line ending out so a CRLF and an
LF emitter both match. There are no patterns and no case folding.

One case stays uncovered by design: a tool that prints its verdict early and
then exits `0` printing nothing further still counts as a success, because the
sentence is inside the tail. Only reading the board back after the flash could
separate those, which 30 MB of NOR over UART makes impractical.

A command argument may name `{tool_dir}`, the native directory of the programmer
Hand selected, so a document can point at a resource installed beside that tool:

```json
"command": ["probe-rs", "run", "--chip-description-path",
            "{tool_dir}/targets/chip.yaml", "{image}"]
```

The value is the parent of the exact executable Hand starts, taken from the same
bundled, PATH or explicit selection, with no second lookup and no extra
canonicalization. It is inserted with its native bytes (UTF-16 code units on
Windows), so a directory whose name is not valid Unicode still reaches the tool
exactly as the filesystem spells it; lossy decoding is only for Hand's own
diagnostics, and the other placeholders and the report encoding are unchanged.
Substitution is literal: Hand joins no path, rewrites no
separator, expands no environment variable and scans no inserted value again, so
the template's own separators and any `..` reach the tool as written.
`{tool_dir}` is allowed only in the second and later elements, because the first
names the executable its directory comes from; a document that puts it there
fails `config-invalid`. Whether a resource exists, and which path spelling the
tool accepts, is the tool's and the installation's responsibility: Hand checks
for neither. An older Hand refuses a document that uses `{tool_dir}`, so adopt it
only with a supporting version.

## Plugin: check, info

`hand plugin check <DOCUMENT> [--json]` validates one product plugin document
offline, needs neither a board nor a daemon, writes no file, and reports the
package it would build. The product document is `.hand/plugin.json` in the
directory a command runs from.

```bash
hand plugin check plugin.json
```

`hand plugin info --device <HW_ID> [--json]` reads the package one board
publishes at `/product/plugin.pkg` and reports its layout. The bytes are
validated structurally on the host: the script is never executed.

```bash
hand plugin info --device 05B8FFD649769855 --json
```

## Attaching to a channel

`hand channel attach <CHANNEL>` connects stdin to writes and received bytes to
stdout. It replays `--tail` (default `0`) before live bytes, allows several
attachments on one channel at once, and detaching never stops the daemon's
capture. `--record <FILE>` creates or truncates the file and records the same
received replay and live bytes, never stdin; `--json` frames each received
payload as one JSONL object with `dut`, `channel` and base64 `data` while stdin
stays raw bytes. Capture is best-effort and data may be lost, and a successful
`--record` file does not imply complete data: neither stdout nor the record
file is a complete record of the channel.

On both hosts, a terminal stdin is held raw for the whole attachment, so a key,
a control byte or a partial line reaches the channel as typed, and the mode
found on entry is restored on every exit path. `Ctrl-A` is the escape prefix:
`Ctrl-A Ctrl-C` ends the attachment and `Ctrl-A Ctrl-A` sends one literal
`0x01`. Without the prefix, `Ctrl-C`, `Ctrl-D`, `Ctrl-Z` and `Ctrl-\` are
ordinary data. A stdin that is not a terminal is never made raw and keeps
byte-exact pipe semantics. End of input ends the attachment on both hosts: the
bytes the daemon already issued are delivered first, and the process exits `0`.

On Unix, `SIGINT`, `SIGTERM`, `SIGHUP` and `SIGQUIT` end the attachment with
status `128 + signal number`, after the terminal is restored. On Windows the
console is held raw the same way, and when a console control event (Ctrl-Break,
logoff or shutdown) that cannot become channel data ends the attachment, the
console mode is restored and the process keeps the platform's own exit status.

A lease on the channel does not close an existing attachment: it stays
connected and waits. While the channel is not capturing - reserved, lent, or
waiting for recovery - delivery and input pause. Each phase of `channel.lease`
is one timestamped stderr line, in order: `serial:0 lent to download; waiting
for the lease to end (Ctrl-A Ctrl-C detaches)`, `serial:0 lease ended; waiting
for capture to resume automatically`, then `serial:0 capture resumed`.
Recovery on the same board continues the attachment on the original connection: no
second attach request, no repeated tail, and no truncated or reopened `--record`
file. Those lines, like the once-per-pause warning for input typed while paused
("input was not sent ... discarded input will not be replayed"), never enter
stdout or the record file, and refused input is never sent later. `Ctrl-A
Ctrl-C` and end of input still end a paused attachment at once, and a genuine
failure - malformed daemon data, a slow-client close or an ended binding - is
still one structured error with a non-zero exit rather than another pause. A
channel that is lent or reserved still refuses a new attachment immediately
rather than waiting.

```bash
hand channel attach serial:0
hand channel attach serial:0 --tail 2k --record capture.bin
```

## Typical agent workflows

Discover, bind and inspect a board:

```bash
hand device list --json
hand device setup --device 05B8FFD649769855
hand device status --device 05B8FFD649769855 --json
```

Run the product's own work, then read its logs:

```bash
hand call self_test --device 05B8FFD649769855 --json
hand download firmware.bin --device 05B8FFD649769855
hand channel read serial:0 --tail 8k --json
hand channel attach serial:0 --record capture.bin
```

Check a document before installing it, and inspect what a board publishes:

```bash
hand plugin check plugin.json --json
hand plugin info --device 05B8FFD649769855 --json
```

## Pointers

- `hand <command> --help` is the exact argument reference for that command; this
  manual states the contracts and examples around it.
- `hand --version` names the build this manual belongs to.
- `hand --skill` prints this manual again; it is fully offline - no daemon is
  started or probed, and no state directory, board or hardware is touched.
