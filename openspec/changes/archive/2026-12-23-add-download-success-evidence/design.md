# Design — add-download-success-evidence

## D1. One optional member on the target, typed in `contracts`

`success` is a member of a target, not of the block, because it is a property of one programmer
invocation: two targets may drive two different programmers with two different success sentences.
It sits in `host/crates/contracts/src/document.rs` beside `pre_download` and `post_download`,
because that type is what the daemon validates and what the lease answer carries to the CLI — one
type, both ends, the same as every other target member.

```rust
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct SuccessEvidence {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub stdout: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub stderr: Option<String>,
}

pub struct Target {
    // ... existing members ...
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub success: Option<SuccessEvidence>,
}
```

`skip_serializing_if` keeps the wire shape honest: a target without evidence serializes exactly
as it does today, so the pinned literal in `channel_lend_document_shape_is_exact`
(`contracts/src/channel.rs:1505`) changes only for a target that declares the member, and the
"an absent optional member is omitted rather than sent as `null`" rule it asserts still holds.

`SuccessEvidence` is not `deny_unknown_fields`: the document's rule is that a member this version
does not implement validates (design of `define-plugin-download`), and a future `exit_codes`
member should not be a hard failure for an older Hand.

## D2. The rule lives in the loader, so every consumer inherits it

`TargetFile` (private, `daemon/src/plugin.rs:466`) gains `success: Present`, reusing the `Present`
newtype for the same reason its siblings use it: absence, an explicit `null` and a wrong type must
stay three distinct answers. This matters here more than for the other members: a `null` `success`
that read as absent would silently disable the guard the author thought they had enabled, which is
the exact failure mode this change removes. `check_download_target` then judges the value:

- absent → `None`
- present and not an object (including `null`, a string, an array, a number) → `config-invalid`
  naming the document and the target
- an object with neither `stdout` nor `stderr` → `config-invalid` naming the document and the
  target, because a target that declares `success` and demands nothing would read as "verify"
  and verify nothing — the failure mode this change exists to remove
- `stdout`/`stderr` present but not a string, or empty, or all ASCII whitespace → `config-invalid`
  naming the document, the target and the member
- a `stdout`/`stderr` longer than the 1 KiB tail window (`EVIDENCE_TAIL_BYTES`, shared through
  `hand_contracts` so the loader and the command refuse the same text) → `config-invalid` naming
  the document, the target and the member: `carries` searches only the last 1 KiB, so a longer
  text yields no window and could never match, and a declaration no run can satisfy is a document
  bug in the same class as the empty member

The empty/whitespace check reuses the shape `check_download_image` already applies
(`plugin.rs:907`): a member that is "declared" but cannot match anything is a document bug, and
an empty string would match every stream — turning the guard into a no-op while looking enabled.

`hand plugin check` reports no new member. Its object members are pinned by
`contracts`/`plugin_check` tests and the requirement "The check's object members are fixed"; the
evidence is a declaration, and the check's job is to say the package would build.

## D3. Judged after the child, on the capture the report already holds

`run_child` (`hand/src/download.rs:680`) already owns exactly the two facts the rule needs: the
exit status, and both streams' rolling capture. The check goes in that function, on the
`status.success()` path, before the `Ok(ChildOutcome)` return:

```rust
if status.success() {
    if let Some(evidence) = evidence {
        if let Some(missing) = evidence.missing(&stdout_bytes, &stderr_bytes) {
            return Err(evidence_failure(&program, evidence_summary(missing), &stdout_bytes, &stderr_bytes));
        }
    }
    return Ok(ChildOutcome { ... });
}
```

`run_child` therefore gains one parameter (`evidence: Option<&SuccessEvidence>`), which `execute`
passes from `settled.target.success`. Nothing else in the call graph moves: no new I/O, no second
read of a stream, no re-run of the programmer.

Because a non-zero exit already returns through the same `device-provision-failed` construction,
the two rules share one message builder: `status_message` for the exit-status cause, and a
sentence naming the target, the stream and the text sought for the evidence cause. Both append
the kept last `TAIL_BYTES` of each non-empty stream, so the operator always sees the same thing —
what the tool printed — however the run failed.

Returning `Err` from `run_child` is what gives the post-hook rule for free: `execute`
(`download.rs:196`) calls `run_hook` for `post_download` only after `run_child` returns `Ok`, so a
failed evidence check skips it exactly as a non-zero exit does, and the lease is still released
once by `run`'s settle step.

## D4. Matched in the tail of the stream, as bytes, case-sensitively

The match is a byte-substring search over a sliding window —
`tail.windows(needle.len()).any(|window| window == needle)` — against the captured bytes, not the
lossy-decoded string. `[u8]::contains` is not it: `[T]::contains(&self, x: &T)` searches for one
element, so `haystack.contains(&needle)` does not compile for a `&[u8]` needle and a one-byte
spelling would match a single byte anywhere in the stream. There is no subslice search in `std`,
and none is added. Decoding first would let the rule match text that the report shows differently,
and U+FFFD replacement could fabricate a match across a multi-byte boundary that the tool never
printed in that form. Matching bytes keeps "it said this" and "the evidence matched" the same
claim.

The window form also fixes the empty case as a hard constraint: `windows(0)` panics ("window size
must be non-zero"), which is why D2's empty and all-whitespace refusal is load-bearing rather than
merely tidy. A validation miss there would not soften the guard, it would abort the command with a
panic instead of a structured failure.

The refusal is therefore enforced at both boundaries. The loader refuses the document, and the
CLI's `settle` refuses a lease answer whose `success` names neither stream or carries a blank
member, as `unreadable_answer` like the other lease-answer facts it cannot render. The answer
comes from another process, so a daemon of another build can produce a shape this build cannot
enforce: an object naming neither stream would verify nothing while reading as verification, and
a blank text would reach `windows(0)` and panic before `run` releases the lease.

### The haystack is the last 1 KiB, not the whole capture

```rust
const EVIDENCE_TAIL_BYTES: usize = 1024;

fn carries(captured: &[u8], evidence: &str) -> bool {
    let needle = evidence.as_bytes();
    let from = captured.len().saturating_sub(EVIDENCE_TAIL_BYTES);
    captured[from..].windows(needle.len()).any(|window| window == needle)
}
```

The invariant the command needs is "the tool **finished** saying this", not "the tool once said
this". Matching the whole retained capture cannot tell those apart: a programmer that prints its
success sentence and then goes on printing progress or errors would match, and `upgcmd` is exactly
the tool that makes this dangerous, because it exits `0` on failure — so the exit-status
conjunction does not rescue the match.

Anchoring to the tail converts that into a miss, which is the safe direction: the sentence is only
credited while it is still the tool's last word. Measured on this bench, `upgcmd` leaves about 80
bytes after `successfully!` (the `Used time: …` summary), so 1 KiB is a tenfold margin for the
case this member exists for, while sitting far below the 1 MiB capture so the two limits never
interact confusingly.

The window is a compile-time constant (`EVIDENCE_TAIL_BYTES` in `hand_contracts`, so the loader
and the command read one number) rather than a declared member. A per-target `tail_bytes`
would be a second thing an author can get wrong, and the wrong direction of that error is silent:
too small a window turns a working flash into a reported failure, which the author would then
"fix" by deleting the evidence altogether. One documented number, chosen with margin, is the
smaller risk.

### What the anchors do not cover, by decision

A programmer that prints its success sentence and then exits `0` printing nothing further still
matches, because the sentence is inside the tail. Separating that from a real success needs a
board read-back after the flash, which 30 MB of NOR over UART makes impractical, and the shape
requires a tool that prints its verdict early *and* reports failure with a silent exit `0`.
Excluded by decision, recorded in the proposal's scope note rather than left to be rediscovered.

Both declared members must match, each in its own stream: they are never interleaved, and a
sentence printed on the wrong stream is a miss. The match is position-independent within the tail
and the count is irrelevant — one occurrence is as good as three.

Nothing about line endings is normalized. `upgcmd` on this bench terminates its success line with
CR LF (measured: the captured stdout carries `successfully!\r\n`), so evidence declared without a
line ending matches a CRLF emitter and an LF-only emitter alike, while evidence declared as
`"successfully!\r\n"` matches only the former. The manual's guidance therefore says to declare the
sentence's distinctive text and leave the line terminator out.

There is no regex dependency in the workspace and this change adds none (ruling R3). A literal
sentence is what a tool prints; a product author who needs structure declares the distinctive
part of it.

### The capture is a rolling last 1 MiB

Independent of the 1 KiB tail, each stream's capture is itself bounded at 1 MiB
(`CAPTURE_BYTES = repl::CAPTURE_CAP`), truncated from the front as it grows. The tail window is
taken from whatever the capture holds, so a programmer burying its verdict under more than 1 MiB
of output is unaffected — the verdict is still the last thing captured. The failure message shows
the retained tail, so the operator can tell "it never printed it" from "it printed it much
earlier".

## D5. A stale daemon cannot be detected, so it is a recorded limitation

`hand download` never parses a document itself: the `channel.lend` answer carries the validated
`download` block (`ChannelLendResult::document`), and the CLI reads the target out of it. A daemon
built before this change decodes a target without `success` and, because `Target` omits absent
optional members, sends nothing for it. The CLI then holds a target whose `success` is `None`.

That value is indistinguishable from a target that declared no `success` at all: both are `None`,
and nothing in the wire shape marks which document produced it. So no CLI-side refusal is
possible — the "refuse rather than degrade" trick `hand call` uses for unsupported `args` works
only because the request itself is echoable and the daemon's refusal names the missing
capability. Here there is no request to echo and no refusal to observe.

The exposure is small and worth naming precisely rather than fixing:

- every command that needs a daemon spawns it from `current_exe()` (`cli.rs:777`), so a fresh
  start is always this build's daemon;
- there is no sanctioned restart-on-replace route: `hand update` and `hand device update` were
  removed, so replacing the installed binary while an older daemon still answers leaves that
  daemon serving every command until it is stopped.

What is left is a binary replaced under a running daemon — building in place over the installed
path, or copying a new binary over it — with the older daemon still answering. The recovery is
`hand daemon stop`, after which the next command starts this build's daemon.

Adding a protocol-version bump to force the refusal was considered and rejected: `PROTOCOL_VERSION`
is documented as "adding methods is backward compatible" and the test at `contracts/src/lib.rs:95`
pins `1`, so bumping it for an additive document member would break the compatibility rule the
project states; the recovery for the stale-daemon window stays `hand daemon stop`.

## D6. What the operator sees on a false success

Today, `upgcmd` on a board that is not in upgrade mode exits `0` after printing
`No uart device connected: g_uart_conn_state = 0`. With `"success": {"stdout": "successfully!"}`
declared, the run fails:

```
device-provision-failed: the programmer `upgcmd` exited with status 0, but its stdout does not
carry the download target `burn`'s success evidence `successfully!`; stdout (last 2000 bytes):
… No uart device connected: g_uart_conn_state = 0 …
hint: the image was not flashed; the channel was released
```

The status is named as `0` deliberately: the point of the message is that the exit status agreed
and the evidence did not, so an operator who reads "exited with status 0" understands that the
number is not the thing that failed. The target's name is in it because the document may declare
several targets and only one of them was run.

## D7. Where the string comes from, and why that is the product author's call

The D13x bench's working sentence is `successfully!` — the tail of
`Burn C:\…\d13x_demo68-nor_v1.0.19.img successfully!`, observed on the bench. It is chosen rather
than `Burn` or `OK` because it appears in the tool's verdict and not in its progress lines. The
manual says so explicitly, as a rule for authors rather than a fact about one tool: the evidence
should be the sentence a tool prints **only** when the operation it was asked to perform happened.

This is the one place the design deliberately has no mechanical guarantee: a badly chosen string
that also appears in an error message would pass. The mitigation is documentation and the fact
that the failure direction (a working flash reported as failed) is loud, while the reverse is
what the member exists to prevent.

## D8. Tests, and what stays unverified

- `daemon/src/plugin.rs` unit tests: absent → `None`; a valid object with one stream and with both;
  `success` as `null`/string/array → refused naming the target; an object with neither member →
  refused; an empty or whitespace member → refused naming the member; an unknown member inside
  `success` is ignored (D1).
- `hand/src/download.rs` unit tests, on the existing `run_child` fixtures which already script an
  exit status and both streams: exit `0` + evidence present in the tail → `Ok`; exit `0` + evidence
  absent → `device-provision-failed` naming the target and the text and carrying the stream tail;
  exit `0` + evidence present but pushed out of the 1 KiB tail by later output → `Err`, which is
  the case the anchor exists for and the one a whole-capture match would wrongly pass; evidence
  straddling the window boundary → `Err` (the window is a hard cut, not a fuzzy one); evidence
  ending exactly at the end of the stream → `Ok`; a stream shorter than the window → searched
  whole. Plus: exit `0` + evidence in `stderr` when `stdout` was the declared stream → `Err`
  (streams are not interchangeable), and exit non-zero with evidence present → still the
  exit-status failure, so the evidence rule never masks a real failure.
- `hand/tests/download.rs`: one end-to-end case through the fake programmer — a target declaring
  `success` whose programmer exits `0` printing the text succeeds and reports as today; the same
  target with the programmer printing something else fails `device-provision-failed`, exits
  non-zero, keeps stdout empty and runs no post-hook.
- `contracts/src/channel.rs`: the pinned lend-document literal gains one case for a target that
  declares `success`, proving the member crosses the lease answer and that a target without it
  serializes as before.
- Unverified until a board run: that `upgcmd` prints `Burn … successfully!` and
  `No uart device connected: …`. Both were observed by hand on 2026-12-10 on the D13x bench; the
  suite drives a fake programmer, so the real sentence stays a claim about the tool, recorded here
  as such.
