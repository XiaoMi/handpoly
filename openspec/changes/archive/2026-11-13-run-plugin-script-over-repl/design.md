# Design

## Shape

```text
hand plugin run --device HW_ID [--json]
  └─ validate HW_ID; ensure a daemon answers (lazy start); no client deadline
     └─ device.run {hw_id}
        ├─ plugin::local_script(hw_id)   ── host files only ──
        │    Found{document, script, bytes} | Absent
        └─ Control::run  ── one turn of that board's session ──
             ├─ Local  : the bytes resolved above
             └─ Board  : get_file("/product/plugin.pkg") -> inspect -> script section
             ├─ REPL port: USB interface 0, opened on first use, held with the session
             └─ raw REPL: Ctrl-A, script, Ctrl-D, OK<stdout>\x04<stderr>\x04, Ctrl-B
        └─ answer {hw_id, source, document, script, stdout, truncated}
  └─ print the run's facts, or the structured failure
```

## Which script runs

The board's local configuration is the `*.json` file in the identity configuration
directory (`${XDG_CONFIG_HOME:-$HOME/.config}/hand/devices/`)
whose parsed identity declares that `hw_id` - the file `device setup` names
`<hw_id>.json` is simply the usual case, not a special one. Files are read in
sorted path order with the identity loader's parse and identity rules: the first
file that does not parse or reports an invalid alias or `hw_id` fails the run as
`config-invalid` naming it, because the daemon cannot know which board it was meant
for, and two files claiming one `hw_id` are refused the way the loader already
refuses them. The file that declares the board must also pass the channel loader's
rules for its alias and `channels` entries; a sibling's channel entries are not a
run's business, because they change what a port carries, not what runs. The file's `plugin` member, resolved
against that file's directory, names the product document, and the document's
`script`, resolved against the document, names the bytes.

| Situation | Result |
|---|---|
| no file addresses the board | board copy |
| the file has no `plugin` member | board copy |
| the declared document or the declared script does not exist (`NotFound`) | board copy |
| a `*.json` file in the directory is unparseable or reports an invalid alias or `hw_id` | `config-invalid` naming that file |
| the file that declares the board fails the channel loader's alias or `channels` validation | `config-invalid` naming that file |
| two files address the board | `config-invalid` naming both, as the identity loader refuses them |
| `plugin` is not a string | `config-invalid` naming the file |
| the document exists but fails a document rule (repeated member, empty model, absolute `script`, self-containment) | `config-invalid` naming the document |
| the script file exists but cannot be read (permission, a directory) | `config-invalid` naming the script |
| the board copy has no `/product/plugin.pkg` | `config-invalid` naming the path, hinting `hand device provision` |
| the board copy is not a valid package, or has no script section | `config-invalid` naming the path and the rule |

Two readings are refused on purpose. A broken local file is never "no
configuration": silently running an older copy from the board would execute code
the operator did not just edit, and the report would say only "board copy". And a
missing *file* is the only absence that falls back; anything that exists and is
wrong is the author's to fix.

`plugin::local_script(hw_id)` performs the whole host-side decision and returns
either the three facts (document, script, bytes) or `Absent`. It reads the same
files the daemon's loader reads but never degrades like the channel loader does:
that loader tolerates a broken plugin so `channel ls` keeps working, while a run
that would execute the wrong script must not.

## Why the daemon, and how it stays serial

The REPL port is a port like the control port and needs the same ownership: two
openers on one board, one writing `Ctrl-A` while the other reads a package, is the
mess this design exists to avoid. Making the run a turn of the session that
already serializes that board's control work gives the property for free - a run
queued behind a provision waits, a run queued behind a status waits, and nothing
for that board interleaves - without a second queue, a second lock or a second
notion of session lifetime.

`device.run {hw_id}` is the smallest method that carries it: no path member
(the local source is the daemon's knowledge, the board path is fixed), no script
bytes from the client (the client would then be deciding what runs), no mode
switch. An older daemon answers `unknown-method`, which the CLI reports as
`ipc-unavailable` naming the method.

## The REPL port

`project_repl_map` mirrors `project_port_map` for USB interface 0: same vendor and
product, same serial validation, same "first name in sorted order wins" rule for
repeated reports - only the interface number differs, which is why both are one
function over one constant pair rather than two filters that could drift.
Enumeration only; no port is opened by discovery, so an unplugged board is still a
`device list` answer rather than an error.

`Bench` gains `repl_ports` beside `ports`, filled from the same single
enumeration, so a request still reads one snapshot: a board whose control port and
REPL port disagree about existence cannot happen halfway through a run.

The run turn owns the REPL handle the way the session owns the control handle:
opened on the session's first run, kept across runs, dropped when the session is
forgotten or the daemon stops. An exchange that ends without both delimiters before the
budget expired - no raw prompt, a port that disappeared mid-run, a malformed reply
- drops only the REPL handle and keeps the session, because none of those says
anything about `fs.*`. A script that raised keeps the handle, because its exchange
ended at a delimiter and the port is still usable; an expired budget keeps it too,
which is the outcome the budget decides, and the drain is best effort regardless of
whether it reaches the delimiters. Either way the control handle stays exactly
as it was. `hand daemon stop` frees both, so a
person can use `mpremote` afterwards, as today after a stop.

## Raw REPL framing

The board's MicroPython runs `pyexec_raw_repl()` on the same VM as its friendly
REPL: entering raw mode does not reset anything, does not rebuild the firmware's
objects, and the control link on the other core keeps answering.

| Step | Host writes | Host reads until | Bound | Failure |
|---|---|---|---|---|
| enter raw | `\x01` | `raw REPL; CTRL-B to exit\r\n>` (or just `>`) | 1 s | no `>`: `channel-offline`, handle dropped |
| execute | script bytes, `\x04` | `OK`, then stdout until `\x04`, then stderr until `\x04` | 5 s | `Ctrl-C`, drain, `channel-client-too-slow` |
| leave raw | `\x02` | `>>> ` (best effort) | 1 s | none: the reply is already in hand |

The `OK` prefix is the device acknowledging the buffer, not the script's output,
which is why stdout starts after it. The two `\x04` delimiters are what keeps
stdout and stderr apart: a script that prints and then raises produces both, and
merging them would turn "the script printed a traceback-like line" into "the
script raised". An empty stderr is the success signal; a non-empty one is the
failure, reported with its bytes intact.

The script is sent byte for byte as stored, with no re-encoding, no wrapping and no
appended newline. The port is opened 115200 8N1 with no flow control, the settings
USB CDC ignores but a serial handle still requires.

The budget is one fixed 5 s for the script's execution, measured from the write of
the script bytes to the second `\x04`: the window from "the script starts" to "its
reply is complete", which is what the budget is for. It does not cover reaching the
prompt or leaving it. Getting to the raw prompt and leaving it are steps of the exchange, not of
the script: each gets a fixed 1 s bound of its own, and a prompt that never arrives
is a transport failure rather than an expired run, which is why it is
`channel-offline` and drops the handle - there is no script to interrupt yet, and a
REPL that cannot be reached must not be kept.

None of these is a flag and none is a client deadline: the client keeps waiting, and
the daemon's own bounds are the only ones, matching how the other board commands
already behave. On expiry the daemon writes `Ctrl-C`, which raises
`KeyboardInterrupt` in the running script, and then drains the reply with a fixed
1 s grace outside the budget - cleanup, not a second budget - so the next run starts
from a clean stream. Worst case a run answers in about 8 s: 1 s to reach the
prompt, 5 s of script, 1 s of drain and 1 s to leave.

An expired run is reported as the budget failure whatever the drained reply holds,
including the `KeyboardInterrupt` traceback on stderr: the budget decided the
outcome, so the run does not also become a `config-invalid`. The same rule settles
the cap below: output cut by the 1 MiB cap is a truncated *success* only when the
run finished inside its budget; a run that reaches 5 s fails.

No soft reset is ever sent. It would rebuild the VM and re-run the board's boot
sequence - observable as a restart of firmware state, and squarely `hand-fw`'s
business - while this change promises to leave the board as it found it apart from
what the script itself did. The consequence, stated rather than hidden: module
globals a previous run defined persist until something else resets the board.

## The output contract

How bytes become text: the captured bytes are decoded as UTF-8 with invalid
sequences replaced, the lossy reading the JSON member and the text mode both use,
because a JSON string cannot carry arbitrary bytes and no member of the fixed six
is base64. A script that writes binary output therefore reports what that byte
sequence reads as, not the bytes themselves.

stdout is capped at 1 MiB. Reading past the cap continues - the delimiters still
have to arrive for the link to be left usable - but the extra bytes are dropped and
`truncated` becomes true. stderr is capped the same way for the failure message,
which says when it cut the traceback.

`--json` prints one object:

```json
{"hw_id": "...", "source": "local", "document": "/path/plugin.json",
 "script": "/path/actions.py", "stdout": "hello\n", "truncated": false}
```

`source` is `local` or `board`. `document` and `script` name the host files used,
or both name `/product/plugin.pkg` for the board copy: the script is a section of
that file and has no host path, and inventing a pseudo-path such as
`/product/plugin.pkg@152+87` would be a second syntax to define and parse.

Text mode prints the same facts, `name: value` per line, with the script's output
after a `stdout:` line as decoded above, and `truncated: false` or `true` always, so both
modes report the same six facts and a reader never has to infer the absent one. It is the readable default `cli-conventions` asks for, and `--json` is the
stable one.

## Failures

| Case | Kind | Message |
|---|---|---|
| `--device` is not 16 uppercase hex digits | argument parser | as every other command |
| the selector names a board that does not enumerate, configured or not | `channel-not-found` | names the 16-digit `hw_id` spelling it accepts |
| the board enumerates but USB interface 0 does not | `channel-offline` | names the board and the missing interface, before any control exchange |
| the REPL port cannot be opened | `channel-offline` | names the board and the open error |
| no raw-REPL prompt within its 1 s bound, or the exchange ends before both delimiters and the budget did not expire first (port gone, malformed reply) | `channel-offline` | the board-facing detail; the REPL handle is dropped |
| the run outlives its 5 s budget | `channel-client-too-slow` | says the 5 s budget expired and the script was interrupted, whatever the drained reply holds |
| stderr is non-empty (the script raised) and the budget did not expire | `config-invalid` | names the source the bytes came from and carries the traceback, up to the cap, saying when it was cut |
| the local configuration, document or script is invalid | `config-invalid` | names the file and the rule |
| the board package is absent, invalid or has no script section | `config-invalid` | names `/product/plugin.pkg` and the rule, hinting `hand device provision` when nothing is published |
| a daemon older than `device.run` | `ipc-unavailable` | names the method, as the other methods already are |

stdout stays empty on every failure, in both modes, and the exit code follows
`cli-conventions`. No kind is added: `channel-client-too-slow` is reused by
decision for the budget, because the port is still open and the board still
answers - what ran out is the time the run was given. That kind's doc comment
currently describes an attachment falling behind its delivery bound, which does not
cover a run, so the comment is extended to name an expired run budget as well. It
is a comment edit only: the kind list, the identifier and every existing meaning
stay as they are. `config-invalid` is the
kind both the document loader and `plugin check` use for code the build cannot
accept, so a script that raises reads as "this script is wrong", not as a daemon
fault.

`hand daemon stop` while a run is in flight keeps the lifecycle rule the other
board commands have: a run completed before stopping began is answered, one still
running when the grace ends gets no answer.

## Alternatives rejected

- **Opening the REPL from the CLI.** Two owners for one board, and a `hand daemon`
  was started for nothing; the daemon's session is the only place the REPL and the
  control link can be ordered against each other.
- **Merging the REPL's stdout and stderr into one `output` member.** The device
  already separates them with `\x04`; merging throws away the only signal that
  tells a printed line from a raise, and would make "the script failed" a matter of
  parsing the script's own text.
- **A soft reset before or after each run.** It hides persistence but restarts the
  firmware, changes what the run observes, and needs `hand-fw` to promise a boot
  sequence this change does not own.
- **Reading the script from the package first.** The board copy is whatever was
  published last, possibly by someone else's document; local-first is what makes
  "run what I am editing" true.
- **A `--timeout` flag.** One number the daemon enforces keeps the property that a
  client cannot hold a board's queue forever with an arbitrary budget, and there is
  no second value anyone has asked for.
- **Reporting a raised script as success.** A non-zero exit is what a script
  calling convention expects, and a caller that must inspect a member to learn
  whether the script raised gets the same answer from the exit status.
- **A new `script-failed` kind.** The kind list is fixed; a raised script is code
  the build cannot accept, which `config-invalid` already says.
