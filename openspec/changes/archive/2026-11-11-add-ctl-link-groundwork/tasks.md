# Tasks

Reference: `proposal.md` for why, `specs/` for what, `design.md` for how.
`lib/qcbor` is already present at tag `v1.6.1`
(`930708bb86481e88879eb1d87fd4d664f1d69503`) and staged by the orchestrator — do
not re-add it, do not modify anything inside it.

## 1. Vendored CBOR codec

- [x] 1.1 Write `cmake/qcbor.cmake`: `add_library(hand-qcbor STATIC)` over
      `lib/qcbor/src/{qcbor_encode,qcbor_decode,qcbor_err_to_str,UsefulBuf,ieee754}.c`,
      `PUBLIC` include `lib/qcbor/inc`, `PRIVATE` include `lib/qcbor/src`,
      `-Os`, and `PUBLIC` defines `USEFULBUF_DISABLE_ALL_FLOAT`,
      `QCBOR_DISABLE_TAGS`, `QCBOR_DISABLE_INDEFINITE_LENGTH_STRINGS`,
      `QCBOR_DISABLE_INDEFINITE_LENGTH_ARRAYS` (design D5: no
      `QCBOR_DISABLE_EXP_AND_MANTISSA`, no `QCBOR_DISABLE_NON_INTEGER_LABELS`).
      Include it from `CMakeLists.txt` and link `hand-qcbor` into `hand-fw`.
      Verify: `rm -rf build && cmake -B build && cmake --build build -j` exits 0;
      `rm -f build/CMakeFiles/hand-qcbor.dir/lib/qcbor/src/qcbor_encode.c.o && cmake --build build -j --verbose 2>&1 | grep -m1 -- "qcbor_encode.c.o -c"`
      shows the compile command carrying `-Os` and the four subset defines (rebuild
      the object instead of touching the vendored file: the vendored tree must stay
      untouched even in mtime);
      `arm-none-eabi-nm -u build/CMakeFiles/hand-qcbor.dir/lib/qcbor/src/*.o`
      lists no `pow`, `__aeabi_[df]` or `IEEE754_*` reference;
      `arm-none-eabi-size build/CMakeFiles/hand-qcbor.dir/lib/qcbor/src/*.o`
      prints the five object sizes. Paste the compile line, the nm output and the
      size table.
- [x] 1.2 Write `tools/test_cbor_subset.c`, compiled in `tools/test_port.sh`
      against the same five QCBOR sources and the same four defines, asserting
      the `cbor-codec` scenarios: a definite-length map of bytes/text/int
      plus `true`/`false`/`null` round-trips; a definite-length array of two
      integers round-trips in order; decoding a floating-point value reports
      an error; decoding a tagged value reports an error; decoding an
      indefinite-length array/map/string reports an error; a payload that is
      only a bare break (`0xff`) is rejected; one complete item followed by a
      trailing byte is rejected. Verify:
      `bash tools/test_port.sh` exits 0 and its output shows the new test
      binary's pass lines; paste the tail of the run.

## 2. Control-link transport

- [x] 2.1 Write `port/ctl_link.h` and `port/ctl_link.c` (design D1–D3): input
      ring `ctl_ring[4097]` with `uint32_t` free-running head/tail (`% 4097`
      indexing, 4096 usable bytes) and a push that accepts a byte run, returns
      how many bytes it took and counts the rest as input drops; output arena
      `tx_arena[4097]` with a 16-entry length table, whole-message `emit`,
      head-message-only flush, and output-drop accounting; a detach entry point
      that clears buffered input and queued output; getters for both drop
      counters. No pico/TinyUSB headers — the unit must compile as plain C11.
      Verify: `cc -std=c11 -O2 -Wall -Wextra -Werror -I port -c port/ctl_link.c -o /tmp/ctl_link.o`
      exits 0.
- [x] 2.2 Rewire `port/usb.c` onto the transport: `hand_ctl_poll()` keeps
      staging each CDC read through its `CFG_TUD_CDC_EP_BUFSIZE` buffer and
      pushes the whole read at the ring (the ring drops and counts what does
      not fit — it never declines to be filled), keeps the bounded read count
      per pass, flushes the output serializer once per pass, and calls the
      transport's detach entry point when `tud_cdc_n_connected(CDC_CTL_IDX)`
      is false. Replace `hand_ctl_write()` with `hand_ctl_emit()` (whole
      message, all-or-nothing) in `port/usb.h`/`port/usb.c`, and expose the two
      drop counters to firmware code there. Keep `hand_ctl_read()` behaviour.
      Verify: `! grep -n "hand_ctl_write" port/usb.c port/usb.h port/core1.c`
      succeeds (the short-write API is gone from the tree),
      `grep -n "hand_ctl_emit\|ctl_link_" port/usb.h port/usb.c` shows the new
      API and the transport calls, and `cmake --build build -j` exits 0.
- [x] 2.3 Route the three diagnostic writes in `port/core1.c`
      (`[core1] ...`, `[dap] wstk=...`, `[dap] stats ...`) through
      `hand_ctl_emit()`, passing the same clamped length each block already
      computes (`snprintf` returns the length it *would* have written, so the
      clamp is what keeps the copy inside the line buffer). The line *text*
      stays byte-identical (design D4). Verify:
      `grep -n "hand_ctl_emit" port/core1.c` shows three calls, and
      `git diff -U0 port/core1.c` shows the call sites changed while the three
      format strings and their field lists are untouched — paste that diff in
      full.
- [x] 2.4 Write `tools/test_ctl_link.c` and compile it in `tools/test_port.sh`
      against the real `port/ctl_link.c` (no fakes). Cover, at minimum: a 4096
      byte run accepted, then the 4097th byte dropped with the input-drop
      counter advancing by one; 5000 pushed → 4096 readable in order with the
      input-drop counter at 904; several outputs emitted with a flush that only
      partially drains, asserting the resulting byte stream equals the emitted
      outputs concatenated in order with none split (drain to quiescence in
      one-byte, 255-byte and one-shot steps); an output larger than the
      remaining arena dropped whole with none of its bytes in the stream and
      the output-drop counter +1; two successive refused outputs advancing the
      counter by two; fully delivered outputs leaving the output-drop counter
      unchanged; outputs emitted while detached advancing the counter once each
      and appearing in no later stream; detach clearing buffered input too.
      Verify: `bash tools/test_port.sh` exits 0 and its output shows every new
      assertion's pass line; paste the tail.

## 3. Firmware version

- [x] 3.1 Write `cmake/version.cmake` (design D6) and call it from
      `CMakeLists.txt` at configure time, passing the result to the firmware
      target as `HAND_FW_VERSION`. Verify: from this repository
      `cmake -B build 2>&1 | grep -i "firmware version"` prints the derived
      string, and it equals `0.1.0+` followed by the value of
      `git describe --tags --always --dirty --abbrev=7` run in this repository
      (that describe prints `<sha>` or `<sha>-dirty` here — this repository has
      no tag — so the expected string is `0.1.0+<sha>` or
      `0.1.0+<sha>-dirty`); paste both.
- [x] 3.2 Write `port/version.h`/`port/version.c` exposing
      `const char *hand_fw_version(void)` returning `HAND_FW_VERSION`, with
      `"0.1.0+unknown"` as the fallback when the define is absent. Verify: a
      throwaway host program compiled with
      `-I port -DHAND_FW_VERSION='"9.9.9-test"'` plus `port/version.c` calls
      `hand_fw_version()` and exits non-zero unless it gets exactly
      `9.9.9-test` (paste the command and its exit code); and
      `cmake --build build -j` exits 0 with `arm-none-eabi-nm` showing
      `hand_fw_version` defined in
      `build/CMakeFiles/hand-fw.dir/port/version.c.o` — check the object, not
      `hand-fw.elf`: the accessor has no caller yet this round and the pico link
      runs `--gc-sections`, so the ELF legitimately does not contain it.
- [x] 3.3 Write `tools/test_version.cmake` and run it from `tools/test_port.sh`:
      create throwaway git repositories under the test's temp dir and run
      `cmake/version.cmake` on each with `cmake -P`, asserting — at tag
      `v0.2.0` (clean) → `v0.2.0`; three commits past `v0.2.0` (clean) →
      `v0.2.0-3-g<sha7>`; the same two cases with a modified tracked file →
      `v0.2.0-dirty` and `v0.2.0-3-g<sha7>-dirty`; a repo whose only tag is the
      non-version name `v1.2.3-rc1` at HEAD → `v1.2.3-rc1`; a repo with no tags
      → `0.1.0+<sha7>`; that repo with a modified tracked file →
      `0.1.0+<sha7>-dirty`; a repo with only an untracked file →
      unmarked; a directory that is not a repository → `0.1.0+unknown`.
      Commit identity inside the throwaway repos must be set locally so the test
      never depends on the user's git config. Verify: `bash tools/test_port.sh`
      exits 0 and its output shows one line per case; paste the tail.

## 4. Integration

- [x] 4.1 Full clean build and host suite together: `rm -rf build && cmake -B build && cmake --build build -j && bash tools/test_port.sh`
      exits 0, and the build's `--print-memory-usage` output plus the QCBOR
      object sizes are recorded in the report (flash/RAM delta for the change).
- [x] 4.2 Confirm the vendored dependency and the boundary: `git -C lib/qcbor
      describe --tags --exact-match` prints `v1.6.1`, `git -C lib/qcbor status
      --porcelain` is empty, and `git status --short` lists only
      `openspec/changes/add-ctl-link-groundwork/`, `.gitmodules`, `lib/qcbor`,
      `CMakeLists.txt`, `cmake/qcbor.cmake`, `cmake/version.cmake`,
      `port/ctl_link.[ch]`, `port/version.[ch]`, `port/usb.[ch]`,
      `port/core1.c`, `tools/test_ctl_link.c`, `tools/test_cbor_subset.c`,
      `tools/test_version.cmake`, `tools/test_port.sh`, and — with the
      orchestrator's tick marks — `tasks.md`. Verify: paste all three command
      outputs.

## 5. Gate-2 nits (code review round 1)

- [x] 5.1 `tools/test_ctl_link.c`: make the "output straddling the end of the
      arena" case actually straddle it — after `filler` 4000 is emitted and
      drained, emit the next output with length 200 (not 96), since the free tail
      is 97 bytes and only a longer output wraps. Update the comment and the
      expectations. Verify: `bash tools/test_port.sh` passes, and the case is
      proven to exercise the wrap by temporarily replacing the two-part
      wrap-around copy in `port/ctl_link.c`'s emit with a single `memcpy`,
      re-running the suite (it must FAIL), then restoring the file and re-running
      it (it must PASS) — paste both runs.
- [x] 5.2 `port/usb.h`: the comment on the two drop-counter accessors must not
      claim the diagnostic line reads them (`port/core1.c` prints the stdio-bridge
      counters, not these). Verify: `grep -n -A4 "drop" port/usb.h` shows the
      corrected comment and names only the future link reporting.
- [x] 5.3 `port/ctl_link.c`/`port/ctl_link.h`: an emit of `len == 0` is a no-op
      that returns true and queues nothing — it must not advance the output-drop
      counter, which the spec reserves for refused outputs. Document it in the
      header. Add the case to `tools/test_ctl_link.c` (counter unchanged, nothing
      queued, a following real output still delivered). Verify:
      `bash tools/test_port.sh` passes and its output shows the zero-length
      case's pass lines; paste the tail.
- [x] 5.4 `cmake/qcbor.cmake`: comment that the explicit `-Os` for `hand-qcbor`
      must stay after the toolchain's global `-O` level because the last `-O` on
      the command line wins, so the size optimisation cannot be silently
      overridden. Verify: rebuild one QCBOR object with
      `rm -f build/CMakeFiles/hand-qcbor.dir/lib/qcbor/src/UsefulBuf.c.o && cmake --build build -j --verbose 2>&1 | grep -m1 -- "UsefulBuf.c.o -c"`
      and paste the line showing `-O…` before `-Os`.
- [x] 5.5 `AGENTS.md`: add `lib/qcbor` to the documented submodule-init command so
      a fresh clone builds. Verify: `grep -n "lib/qcbor" AGENTS.md` shows it in
      that command, and every path in it is a configured submodule:
      `for p in pico-sdk micropython FreeRTOS-Kernel debugprobe qcbor; do git config -f .gitmodules --get "submodule.lib/$p.path" >/dev/null || echo MISSING $p; done`
      prints nothing.

## 6. Comment-review nits (comment review round 1)

Rule for this group: a comment explains WHY (constraint, hazard, invariant); it
must not restate the code, duplicate a spec table that lives elsewhere, or point
at a planning artifact that disappears when this change is archived. Comment
text only — no behaviour change, no new code.

- [x] 6.1 `CMakeLists.txt`: drop the planning pointers — line 24
      `# (cmake/version.cmake, design D6).` becomes `# (cmake/version.cmake).`,
      and line 121 `... or a diagnostic line (design D6).` loses the
      parenthetical. Verify: `grep -n "design D" CMakeLists.txt` prints nothing
      and `git diff -U0 CMakeLists.txt | grep -c "design D6"` is 0.
- [x] 6.2 `cmake/version.cmake:4-6`: the `HAND_VERSION_SOURCE_DIR` note claims
      the firmware build relies on the empty/unset fallback, which it does not
      (`CMakeLists.txt` sets it; `tools/test_version.cmake` passes one). Say who
      sets it and that the fallback serves a bare `cmake -P` run. Verify:
      `grep -n -A4 "HAND_VERSION_SOURCE_DIR" cmake/version.cmake` shows the
      corrected note, and `cmake -P cmake/version.cmake` in this repository still
      prints a version (the fallback path still works).
- [x] 6.3 `cmake/qcbor.cmake:15`: replace `(verified in task 1.1's nm check and
      pinned by tools/test_cbor_subset.c)` with wording that does not name a
      `tasks.md` row — the verification recipe is right below it in the same
      file. Verify: `grep -n "task " cmake/qcbor.cmake` prints nothing and
      `cmake --build build -j` still exits 0.
- [x] 6.4 `port/version.h:11-13`: stop duplicating the derivation table (it lives
      in `cmake/version.cmake` and the spec); keep only what a caller needs — the
      string is what configure baked in, returned verbatim, never NULL, never
      reformatted here. Verify: `grep -n "0.1.0+" port/version.h` prints
      nothing, and the throwaway-compile check from task 3.2 still passes.
- [x] 6.5 `tools/test_port.sh:135-136`: `the three host tests this change adds`
      → wording that does not depend on the change being open (e.g. `The three
      host-only tests below: control-link transport, CBOR subset, version
      derivation.`). Verify: `grep -n "this change" tools/test_port.sh` prints
      nothing and `bash tools/test_port.sh` still exits 0.
- [x] 6.6 `tools/test_ctl_link.c:33-34`: the stream buffer's rationale is wrong
      (the reason the size is enough is that each case drains at most one arena
      fill, not that the serializer can only ever hold that much) and
      `host_flush()` does not bounds-check. Fix the rationale without changing
      the size. Verify: `bash tools/test_port.sh` exits 0 and
      `grep -n -A2 "fake host's receive stream" tools/test_ctl_link.c` shows the
      corrected reason.
- [x] 6.7 `port/usb.h:59-63`: note in the `hand_ctl_emit` contract that an empty
      output is accepted as a no-op (it returns true without advancing the drop
      counter — see `port/ctl_link.h`), so a caller cannot misread the return
      value. Verify: `grep -n -A5 "hand_ctl_emit" port/usb.h` shows the clause,
      and `cmake --build build -j` exits 0.
- [x] 6.8 `tools/test_ctl_link.c:33-38` (comment review round 2): the 6.6 rewrite
      names a premise that is false for `test_partial_output()` (it emits before
      draining to quiescence) and would not establish the conclusion anyway. State
      the property that actually makes the buffer size sufficient: no case puts
      more than one arena fill into a single stream — a fresh `stream_t` or a
      `link_reset()` starts the next fill — and keep the `host_flush()`
      does-not-bounds-check hazard. Verify: `bash tools/test_port.sh` exits 0 and
      `grep -n -A5 "fake host's receive stream" tools/test_ctl_link.c` shows that
      property; cross-check it by listing the per-stream byte totals of every case
      (each ≤ `HAND_CTL_TX_CAPACITY`).

## Workflow follow-up

- The wire format is owned by the `hand` repository. While this change was
  written, `hand`'s `control-link` change was still unarchived; it has since
  landed at `/home/huang/Work/eco/hand/openspec/specs/control-link/spec.md` with
  fixtures under `openspec/fixtures/control-link/`, and its "Payload encoding
  subset" and "Firmware version string" requirements are byte-identical to the
  delta this change was aligned against (re-checked after landing, no drift).
  The follow-up change here reads that spec and those fixtures in place and
  keeps no copy or snapshot.
- Deferred with that dependency: framing on top of this transport, the method
  set, error codes, `ping`, and any use of `hand-qcbor` by firmware code. The
  firmware version string and the drop counters are what those frames will
  report; nothing in this change puts them on the wire.
- The parsed diagnostic line is on borrowed time: the hand delta's `diag`
  requirement says diag data is not a machine interface and no host may parse it
  for state, while `tools/test_waits.py` and `tools/test_parallel_budget.py` do
  parse the `[core1]` line's `drop`/`c0v`/`stk` fields. When the wire change
  lands, move that state reading to `ping` (which is why the counters and the
  version string are exposed to firmware code here) and re-point those two host
  tools.
- Board verification of the control link (attach, slow-reader diagnostics,
  drop counters over a real USB link) is deferred: this change is not flashed,
  and all its acceptance is host- and build-gated.
