# Tasks

## 1. Frame layer and the error answer it needs

- [x] 1.1 Add `port/ctl_proto.{c,h}` with the frame layer: a 4096-byte frame buffer, assembly across `hand_ctl_proto_feed()` calls, delimiter handling (an empty frame produces nothing), COBS decode in place, and the discarding flag for a frame that would exceed 4096 bytes including its delimiters. The header declares the injected encoder inputs as one struct and the feed entry point.
- [x] 1.2 Encode an error response from a kind and a message and write it as one whole frame through `hand_ctl_emit()`, so `malformed-frame` can be answered before any request decoding exists.
- [x] 1.3 Treat a transport gap as a damaged stretch: decode the retained bytes normally, and when the drain runs dry with `hand_ctl_input_drops()` advanced, answer `malformed-frame` with `id` 0 once — unless a discard is already running for that stretch — drop any partial frame, discard arriving bytes to the next delimiter, and resynchronise there. One damaged stretch gets exactly one answer: an advance counted before or during a discard adds no further one.
- [x] 1.4 Add `tools/test_ctl_proto.c` and one block in `tools/test_port.sh` compiling it with `port/ctl_proto.c` and the five QCBOR sources under the same four defines `cmake/qcbor.cmake` uses, with a fake `hand_ctl_emit()` that records frames. Cover: one frame in one read; a frame split across two feeds; two frames in one read; an empty frame silent; a frame of exactly 4096 bytes accepted and 4097 rejected with one `malformed-frame`; the same oversize frame delivered over three feeds answered exactly once; the frame after an oversize one still answered; a frame that fails COBS unstuffing answered with `malformed-frame`; a transport gap with complete frames retained (they are answered) and only the open frame damaged (answered once), a gap where the retained run ends exactly on a delimiter (one `malformed-frame`, following bytes discarded), a second counter advance while the discard is still running (still exactly one answer), a drop-counter advance inside an oversize discard (exactly one answer for that frame), an advance counted before the oversize discard began in the same burst (still one answer, no gap answer added), with the link recovering afterwards. Fixture path resolved from `HAND_REPO` (default `<repo>/../hand`), and a missing fixtures directory fails the run instead of skipping.
  `Verify:` `bash tools/test_port.sh` prints the new block's cases as PASS and its total line.

## 2. Envelope, dispatch and errors

- [x] 2.1 Decode exactly one CBOR item with QCBOR, reject what the subset rejects (indefinite lengths, tags, floats, trailing bytes), and walk the envelope: `id` as an unsigned integer in 1..2^32-1, `method` as a text string, optional `params`; undefined keys ignored; checks in the order D11 fixes — unstuff, decode, repeated key, usable `id`, then `method` and `params` — with a repeated key rejected in the envelope map and in the `params` map, using an open-addressed table of label slices into the frame buffer so an unknown repeated label is caught too, and no walk into a map held by an undefined member. No usable `id`, a payload that is not a map, and a decoder rejection answer `malformed-frame` with `id` 0; a missing or non-text `method` behind a usable `id` answers `invalid-params` with that `id`.
- [x] 2.2 Add the method table with `ping` as its only row; an unmatched name answers `unsupported-method` with the request's `id`; a `params` that is not a map answers `invalid-params` with the request's `id` and the contract's fixed message; a `params` that is a map, or none, runs the method.
- [x] 2.3 Extend the host test with the envelope cases: unknown method and `diag` (`unsupported-method`, id echoed, message byte for byte); `params` as text (`invalid-params`, message byte for byte); `params` holding only undefined keys (success); an undefined top-level key beside a valid `id` and `method` (success); a map inside an undefined member of `params` holding a repeated key (success, not walked); missing `id`, `id` 0, `id` above 2^32-1, `id` as text, repeated `id`, repeated `method`, an unknown key repeated, and a key repeated inside `params` (all `malformed-frame` with `id` 0, message byte for byte); a payload that is a bare integer; a payload with a tag, a float and a trailing byte (each `malformed-frame`); a usable `id` with `method` as an integer and an unknown key repeated (the repeat wins: `malformed-frame` with `id` 0); a usable `id` with a missing `method` and with `method` as an integer (`invalid-params`, id echoed, message byte for byte); decode of `invalid-indefinite.bin` judged `malformed-frame`.
  `Verify:` `bash tools/test_port.sh` prints those cases as PASS.

## 3. Ping result and canonical bytes

- [x] 3.1 Encode a ping result from the injected struct: `protocol`, `firmware` verbatim, `hw_id` verbatim, `uptime` as a 64-bit count in shortest form, `mp_runtime` as a map carrying `heartbeat`; canonical key order for the envelope and the result; COBS-encode and write one whole frame through `hand_ctl_emit()`.
- [x] 3.2 Byte-exact assertions against `hand`'s fixtures read in place: encoding the pinned ping result equals `pong.res.bin`; the answer to a `ping` whose `params` is text equals `error.res.bin`; decoding `ping.req.bin` yields `id` 1, method `ping`, no `params`, and its answer is emitted. Report the expected and actual digests on mismatch instead of the bytes.
- [x] 3.3 Edge cases in the host test: `uptime` of 2^32+1 encodes as an 8-byte integer; `heartbeat` 0xFFFFFFFF and 0 encode in their shortest forms; two requests fed in one buffer produce two responses in arrival order; a well-formed request after a malformed one is still answered.
  `Verify:` `bash tools/test_port.sh` prints the byte-exact and edge cases as PASS.

## 4. Wire it into the firmware

- [x] 4.1 Add `port/ctl_proto.c` to `hand-fw`'s source list in `CMakeLists.txt`.
- [x] 4.2 In core 0's io task in `src/main.c`, drain `hand_ctl_read()` in a loop, fill the injected struct from `hand_fw_version()`, `hand_usb_serial_string()`, `time_us_64() / 1000` and `hand_core1_heartbeat()`, and call `hand_ctl_proto_feed()`; count a round that consumed bytes as busy so the task does not sleep with input pending.
- [x] 4.3 Correct the comments in `port/usb.h` that this change falsifies: they still say `hand_ctl_read()` has no caller, that the control link is "reserved ... none yet", and that nothing reads the drop counters. State what is true now; a comment may only carry a constraint, a hazard or an invariant.
- [x] 4.4 Confirm the only tracked files this change touches are `port/ctl_proto.c`, `port/ctl_proto.h`, `port/usb.h`, `src/main.c`, `CMakeLists.txt`, `tools/test_ctl_proto.c`, `tools/test_port.sh`.
  `Verify:` `cmake --build build -j` prints 0 warnings; `grep -rn "hand_ctl_proto_feed" --include=*.c .` names only `src/main.c`, `port/ctl_proto.c` and `tools/test_ctl_proto.c`, which is the placement claim (the feed is called from core 0's io task and nowhere else); `arm-none-eabi-nm build/hand-fw.elf | grep -c ctl_proto` is above zero; the `.bss` and `.text` deltas against the pre-change image are quoted; `git status --porcelain` lists only the files above plus `openspec/changes/add-ctl-ping/`.

## 5. Gates

- [x] 5.1 `clang-format --dry-run -Werror` passes on every touched C/H file and `ruff format --check` passes on every touched Python file, exactly as the pre-commit hook runs them.
- [x] 5.2 `bash tools/test_port.sh` reports its full pass count with no FAIL line.
- [x] 5.3 `openspec validate add-ctl-ping --strict` passes and `openspec validate --all` passes.
  `Verify:` each command's output is quoted in the round report.

## 6. Code review round 1

- [x] 6.1 Close the blocker: a label whose type is neither text nor byte string is currently skipped by the duplicate-key walk, so a payload repeating an integer label beside a valid `id`/`method` is answered with a result. Cover every label type QCBOR can return — the slice path for text and byte labels, a value path for integer labels — so a repeat of any label is caught, and keep the probing-peaks-at-a-free-slot argument true for the smaller stored form.
- [x] 6.2 Add cases: a repeated integer label beside a valid request (`malformed-frame`, `id` 0), the same inside `params`, and a repeated byte-string label. Note that `openspec/changes/add-ctl-ping/specs/control-link-protocol/spec.md`'s "any key twice" is what these pin.
- [x] 6.3 Correct the test's claim that its COBS helpers are independent: they share the module's block rule, and what actually pins both directions is the `pong.res.bin` comparison. Say that instead.
- [x] 6.4 Make a fixture of exactly the recording cap loadable: `fixture_load()` rejects `*len == cap`, so a vector at the 4096-byte frame limit would be reported as unreadable.
- [x] 6.5 Make the test's payload reader handle a text label longer than 23 bytes instead of returning `NULL` silently.
  `Verify:` `bash tools/test_port.sh` prints the new cases as PASS and its total line.

## 7. Code review round 2

- [x] 7.1 Close blocker 1: a floating-point value nested below the top level is accepted, because QCBOR's `QCBOR_ERR_ALL_FLOAT_DISABLED` is outside the unrecoverable range and the spiffy map walk only reaches the map's own members. Add a full-payload traversal that inspects every item's type at every level and rejects what the subset forbids (float, and any type outside the permitted set), answering `malformed-frame` with `id` 0. A float used as `id`, `method` or `params` must reach the same answer for a stated reason, not by accident of a sticky decoder error.
- [x] 7.2 Close blocker 2: a text label and a byte-string label with the same bytes are treated as one key. CBOR keys are equal only when major type and value are equal, so the key kind must distinguish text from byte string (and integer), seeded into the hash and compared. A request carrying `"a"` and `h'61'` beside a valid `id`/`method` must be answered with a result.
- [x] 7.3 Reject a fixture larger than the recording cap instead of truncating it, while still loading one of exactly the cap.
- [x] 7.4 Make a round that answers a gap on the drain's end keep the io task awake, so a queued answer is not delayed until the next tick.
- [x] 7.5 Add the cases the two blockers needed: a float at each nesting level (member value, inside a nested map, inside an array, inside `params`), a float as `id`/`method`/`params`, and `"a"` versus `h'61'` as two distinct labels (a result, not a repeat).
  `Verify:` `bash tools/test_port.sh` prints the new cases as PASS, its total line, and `cmake --build build -j` stays at 0 warnings.

## 8. Code review round 3

- [x] 8.1 Pin the feed's return in the suite: a dry feed after the drop counter advanced returns true and emitted one answer, and an idle dry feed returns false. Today only a `/tmp` probe covers the behaviour the io task's busy flag depends on.
- [x] 8.2 Correct the measured figures the review re-measured: `.text` is +11928 B (11.9 KB) and flash 313960 B (14.97 %), in `design.md`'s risk bullet and `proposal.md`'s RAM bullet.
  `Verify:` `bash tools/test_port.sh` prints the two new cases as PASS, and the two artifacts quote the numbers the ELF reports.

## Workflow follow-up

- Archive, commit, push and tag only on the human's explicit instruction; none of them is part of this change's tasks.
