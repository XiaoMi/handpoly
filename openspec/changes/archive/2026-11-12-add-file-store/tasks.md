# Tasks

## 1. The flash boundary

- [x] 1.1 Write `port/file_store.h`: the two catalog addresses, the data base and its 14 sectors, the entry layout and its limits, the device interface (`rewrite` — one entry that erases the sector and programs it — and `read`, each returning success, plus a `record` hook the store calls with what it saw), and the store operations. No pico header may appear in it — verify by compiling a throwaway translation unit that includes only this header with `-Wall -Wextra -Werror`.
  **Verify:** `test "$(grep -c 'pico' port/file_store.h)" = 0 && cc -std=c11 -Wall -Wextra -Werror -fsyntax-only -I port -xc - <<<'#include "file_store.h"' && echo HEADER-OK`
- [x] 1.2 Write `port/store_flash.c` / `.h`: the device over `hardware_flash` and `flash_safe_execute`, with the rewrite callback marked `__not_in_flash_func` and touching only the RAM sector buffer, a named bound of 100 ms per phase that keeps an answer inside the exchange budget, and, as a last line of defence behind the store's own region check, the same address check in this layer. Add `hardware_flash` and `pico_flash` to `CMakeLists.txt` — verify the firmware builds, the link still reports the 2 MB flash region, and `.bss` is reported for the record.
  **Verify:** `cmake --build build -j` exits 0, `arm-none-eabi-size build/hand-fw.elf` prints a `.bss` figure, and `grep -n 'hardware_flash\|pico_flash' CMakeLists.txt` names both
  `grep -n 'HAND_STORE_FLASH_LOCKOUT_TIMEOUT_MS (100u)' port/store_flash.h` names the bound, and `bash tools/test_port.sh 2>&1 | grep -E '^PASS store_flash: '` names both phases' bound cases
- [x] 1.3 Call `flash_safe_execute_core_init()` as the first statement of `hand_vm_main()` in `src/main.c`, before any MicroPython initialisation, and leave `port/core1.c` and `port/core1.h` untouched — this is the only core-1-side line in the change, and it registers the core as stoppable without touching the flash controller.
  **Verify:** `sed -n '/^static void hand_vm_main/,+6p' src/main.c` shows the call first; `git diff --stat port/core1.c port/core1.h` is empty; `grep -rn 'flash_range_' port src` names only `port/store_flash.c`; `cmake --build build -j` exits 0

## 2. The store, host-tested

- [x] 2.1 Boot load: adopt the catalog copy with the higher valid sequence, validate every entry structurally (run inside the data range, run count consistent with size, path length and leading `/`), drop a failing entry from the in-memory copy only, and never erase at boot — verify with host cases for two valid copies, one torn copy, both unreadable, and an entry whose run overruns the region.
  **Verify:** `bash tools/test_port.sh 2>&1 | grep -E '^PASS file_store: '` names the four boot cases and the fake block device's recorded reads show none above the catalog sectors; `bash tools/test_port.sh 2>&1 | grep -E '^file_store: [0-9]+ checks PASS'` gives the count
- [x] 2.2 `put`: validate, check capacity, invalidate the path in the new copy only when it holds a published entry, release its run, allocate a contiguous run (preferring the released one), write the staged catalog copy, then rewrite the block's sector; publish with the transfer's final catalog write when the last block arrives — the same write for a fresh single-block file, a second one otherwise — verify each of the file-store spec's put scenarios as a host test over the fake device.
  **Verify:** `bash tools/test_port.sh 2>&1 | grep -E '^PASS file_store: '`, with the put cases named in the report
- [x] 2.3 `get`: refuse an offset past the size and a length out of range, read at most 4096 bytes from the file's run, and report `size` and `next_offset` — verify the block, the short tail, an 8000-byte file read in two blocks, and `path-unknown` for an unpublished path.
  **Verify:** `bash tools/test_port.sh 2>&1 | grep -E '^PASS file_store: '`, with the get cases named in the report
- [x] 2.4 `list`: filter by byte prefix, sort by path bytes ascending, list published entries only, and omit the entry of an in-flight rewrite — verify with 16 entries including a 128-byte path, and with a prefix that matches one path.
  **Verify:** `bash tools/test_port.sh 2>&1 | grep -E '^PASS file_store: '`, with the list cases named in the report
- [x] 2.5 `remove`: free the run and the entry, succeed for an absent path and for a path whose rewrite was abandoned, and change no other path — verify with host cases, including putting the freed run again.
  **Verify:** `bash tools/test_port.sh 2>&1 | grep -E '^PASS file_store: '`, with the remove cases named in the report
- [x] 2.6 Abandonment: on detach, on a new `offset` 0 at the same path, and on a transfer starting at another path, publish nothing and release the run — verify each trigger frees the run (a later put of the same size succeeds) and leaves the path `path-unknown`.
  **Verify:** `bash tools/test_port.sh 2>&1 | grep -E '^PASS file_store: '`, with the three abandonment triggers named in the report
- [x] 2.7 Failure injection: a sector rewrite the device reports as failed leaves the path absent and is answered `store-full` with a message naming the address; nothing is retried, so the device sees exactly one call per block; an address the store computes outside `0x001EF000`–`0x001FEFFF` is refused by the store itself, so the device records no call for it; and a case where the device records the rewrite whose program landed but still reports the block as not completed leaves the path unpublished, because the store does not guess whether the bytes landed; the session continues afterwards — verify by injecting a failure at each step in the fake block device, by an address case that asserts the device saw nothing, by the count of device calls per block, by a single-block put at a published path made while another transfer is in flight, which must still cost exactly three calls because abandoning a transfer writes nothing, and by asserting the catalog copy on flash is the previous one.
  **Verify:** `bash tools/test_port.sh 2>&1 | grep -E '^PASS file_store: '`, with the injected-refusal cases named in the report
- [x] 2.8 Prove the tests bite: delete the pre-invalidate step and confirm a put test fails; collapse the two catalog copies into one and confirm the torn-write test fails; drop the structural entry check and confirm the overrun test fails. Restore each and report the three mutation results.
  **Verify:** each of the three mutations makes `bash tools/test_port.sh` exit non-zero, and after restoring all three `bash tools/test_port.sh` exits 0 — record all four exit codes
- [x] 2.9 Wire the store into `tools/test_port.sh` and add `tools/test_file_store.c` — verify the whole host suite is green and the new file's case count is reported alongside `ctl_link` and `ctl_proto`.
  **Verify:** `bash tools/test_port.sh 2>&1 | grep -E '^(ctl_link|ctl_proto|file_store): [0-9]+ checks PASS'` prints all three summaries and the script exits 0

## 3. The protocol

- [x] 3.1 Dispatch `fs.put`, `fs.get`, `fs.list` and `fs.remove` to the store in `port/ctl_proto.c`, keeping `unsupported-method` for every other name — verify one host case per method that asserts the answer is not `unsupported-method`, and one for an unknown name that still is.
  **Verify:** `bash tools/test_port.sh 2>&1 | grep -E 'ctl_proto: [0-9]+ checks PASS'`, with one case per method named in the report
- [x] 3.2 Extend the params subset: a byte string of at most 4096 bytes for `data`, unsigned integers for `size`, `offset`, `len`, text for `path` and `prefix`, and the optional `prefix` omitted entirely when absent — verify by decoding the `hand` repository's `put.req.bin`, `get.req.bin`, `list.req.bin` and `remove.req.bin` and asserting the decoded values, plus a 4097-byte block answered `invalid-params`, plus a `null` key inside `params` answered `malformed-frame` with `id` 0.
  **Verify:** `bash tools/test_port.sh 2>&1 | grep -E 'ctl_proto: [0-9]+ checks PASS'`, with the four fixture decodes and the `null`-key case named
- [x] 3.3 Answer in the wire format's order and encodings: `next_offset`/`complete` for put, `data`/`size`/`next_offset` for get, `entries` of `path`/`size` for list, an empty map for remove — verify each answer against the matching `*.res.bin` vector byte for byte (`put.res.bin`, `get.res.bin`, `list.res.bin`, `remove.res.bin`, and `path-invalid.res.bin` for the path rule), with the same vectors pinned in `tools/test_ctl_proto.c`.
  **Verify:** `bash tools/test_port.sh 2>&1 | grep -E 'ctl_proto: [0-9]+ checks PASS'`, with the five byte-for-byte vector comparisons named
- [x] 3.4 Error mapping in the specified order — path grammar, then numeric bounds, then store state — answering `path-invalid`, `invalid-params` and `path-unknown`, with `store-full` from the store — verify one host case per kind and one that asserts a refused request changed nothing in the fake device.
  **Verify:** `bash tools/test_port.sh 2>&1 | grep -E 'ctl_proto: [0-9]+ checks PASS'`, with one case per error kind named
- [x] 3.5 Bound the answers: the largest `fs.get` answer (4096 data bytes) and the largest `fs.list` answer (16 entries, 128-byte paths) are each at most 4608 bytes and are queued whole — verify by asserting the encoded length and that the transport refuses nothing.
  **Verify:** `bash tools/test_port.sh 2>&1 | grep -E 'ctl_proto: [0-9]+ checks PASS'`, with the two encoded-length assertions named

## 4. Bench

- [x] 4.1 Measure one `fs.put` block end to end on the board — the safe-zone handshake plus one sector's erase and its sixteen page programs — and record it in `docs/`; the whole answer must stay below 1000 ms, the wire format's exchange budget. If it does not, report `STOPPED` with the numbers, because erase-ahead then becomes a task rather than a fallback note.
  **Verify:** the report quotes the measured block time and shows it below 1000 ms
- [x] 4.2 Put an 8000-byte file over the control link, read it back with `fs.get` and compare the bytes; then put a file that fills all 57,344 bytes — verify both round-trip identically and `fs.list` reports the sizes.
  **Verify:** the probe's round-trip lines show both files byte-identical and `fs.list` reporting both sizes
- [x] 4.3 Fill the store, then put one more file — verify the answer is `store-full`, the existing files still read, and `fs.list` is unchanged.
  **Verify:** the probe shows `store-full`, a readable existing file afterwards, and an unchanged listing
- [x] 4.4 Cut power during a put and boot again — verify the path answers `path-unknown` (or the previous file if the cut landed before the first catalog write), that `fs.list` is consistent, and that the other files are untouched.
  **Verify:** after the cut and the reboot the probe shows `path-unknown` (or the previous file), a consistent listing, and the other files intact
- [x] 4.5 After a put, verify MicroPython still runs (REPL, heartbeat, a pin toggle) and that `hand device status` still answers — this is the lockout's observable cost.
  **Verify:** `hand device status` answers with the board's serial and an advancing uptime, and the REPL and a pin toggle still work

## 5. Diagnostics and documentation

- [x] 5.1 Document the store in `docs/`: the layout, the in-place rule and its consequence for an abandoned rewrite, the fragmentation refusal, the wear expectation for the two catalog copies, and that recovery is re-running the installer; every count the document gives — catalog writes per transfer, erases per copy over ten installs — must match the truth table in `design.md`, one write for a fresh file and two for a rewrite.
  **Verify:** the documented file exists under `docs/`, names the layout, the in-place rule, the fragmentation refusal, the wear expectation and the recovery step, and its arithmetic matches `design.md`'s — `grep -n 'catalog write' docs/file-store.md` shows the qualified form and nothing claiming two for every transfer

## 6. The gate-2 findings

- [x] 6.1 Adopt a catalog copy only when the completeness marker in its last programmed bytes is present, and place that marker after the entries so an interrupted program leaves it absent — verify with a case that programs only the copy's first 256 bytes and asserts the other copy is adopted with every path it names readable, and a case that clears the marker of the newer copy and asserts the older one wins.
  **Verify:** `bash tools/test_port.sh 2>&1 | grep -E '^PASS file_store: '` names both marker cases, and `grep -n 'COMMIT' port/file_store.h` shows the marker's offset and value
- [x] 6.2 Refuse an out-of-order `fs.put` block and a block whose declared size changes mid-transfer, answering `invalid-params` with no device call — verify with one case per refusal, each asserting the fake block device's call count did not move.
  **Verify:** `bash tools/test_port.sh 2>&1 | grep -E '^PASS (file_store|ctl_proto): '` names both refusals and the unchanged call count
- [x] 6.3 Pin the three structural clauses the catalog validation carries — run inside the data range, path length, leading `/` — so each one, deleted alone, makes a case fail — verify by deleting each clause in turn, running the suite, and recording the three exit codes plus the restoring run's zero.
  **Verify:** the report gives four exit codes: three non-zero for the three mutations and zero after restoring
- [x] 6.4 Drive the store's region refusal through the device-facing path, so the "no call for an out-of-region address" assertion can actually fail, and drop any assertion that cannot — verify by the case plus a mutation that removes the store's check and makes it fail.
  **Verify:** `bash tools/test_port.sh 2>&1 | grep -E '^PASS file_store: '` names the case, and the mutation's exit code is non-zero
- [x] 6.5 Refuse a path whose bytes are not valid UTF-8 as `path-invalid`, so no answer echoes bytes as text that are not text — verify with a case carrying a non-UTF-8 byte sequence inside the path and asserting `path-invalid`, and with the `path-invalid.res.bin` vector still reproduced byte for byte.
  **Verify:** `bash tools/test_port.sh 2>&1 | grep -E '^PASS (file_store|ctl_proto): '` names the non-UTF-8 case and the vector case
- [x] 6.6 Record, in a comment and in `docs/`, that `fs.remove` leaves an in-flight transfer at that path alone, so a later publish re-creates the path — verify the comment names the three abandonment triggers the spec does have and the doc says what a removal of a path being rewritten does.
  **Verify:** `grep -n 'abandon' port/file_store.c docs/file-store.md` shows both notes
- [x] 6.7 Decide a new transfer's fit before abandoning the one in flight, so a `store-full` refusal does not silently drop another path's transfer — verify with a case that refuses a transfer and then completes the earlier one, which must still publish.
  **Verify:** `bash tools/test_port.sh 2>&1 | grep -E '^PASS file_store: '` names the case
- [x] 6.8 Keep a refused read's message and address instead of answering the fixed `path: no published file`, so an operator learns where the read failed — verify with a case that makes the device refuse a read and asserts the answer's message names the address.
  **Verify:** `bash tools/test_port.sh 2>&1 | grep -E '^PASS (file_store|ctl_proto): '` names the refused-read message case
- [x] 6.9 Make the region predicate one rule with one implementation, and pin it against a table of expected answers over the boundary sweep — verify the table's boundary rows fail when the predicate's range changes.
  **Verify:** `bash tools/test_port.sh 2>&1 | grep -E '^PASS (file_store|store_flash): '` names the agreement case
- [x] 6.10 Fix `docs/file-store.md`'s reference to the specification, which points at a path that only exists after archiving — verify the document names a path that exists in the tree it ships with.
  **Verify:** `grep -n 'openspec/' docs/file-store.md` names no `openspec/specs/file-store/` path
- [x] 6.11 Answer `store-full` at the wire level for a failing rewrite, not only for a capacity refusal, so the delta's "no `next_offset`, message names the address" is asserted end to end — verify with a `ctl_proto` case whose device fails the rewrite.
  **Verify:** `bash tools/test_port.sh 2>&1 | grep -E '^PASS ctl_proto: '` names the failing-rewrite case
- [x] 6.12 Make the region predicate mean what its header says — the base inclusive, an explicit length rule, and no zero-length operation counted as inside — verify the table's zero-length and end-address rows fail if the predicate goes back to a bare end comparison.
  **Verify:** `bash tools/test_port.sh 2>&1 | grep -E '^PASS store_flash: '` names the table-driven case

## 7. The third-pass findings

- [x] 7.1 Answer `path-invalid` with a `message` that is always well-formed UTF-8: echo the path only when the bytes echoed are themselves valid UTF-8 cut on a character boundary, and otherwise render them as a count or hex — verify with a `ctl_proto` case carrying a non-UTF-8 path and one carrying a 130-byte valid path, each asserting the answer's `message` is valid UTF-8 and the kind is still `path-invalid`, and with the canonical vector still reproduced byte for byte.
  **Verify:** `bash tools/test_port.sh 2>&1 | grep -E '^PASS ctl_proto: '` names both message-wellformedness cases and the vector case
- [x] 7.2 Fix the removal note in the code comment and `docs/`: a removal of a path being rewritten leaves the transfer alone and its **last** block publishes it again, not its next block — verify the comment and the doc say "last block".
  **Verify:** `grep -n 'last block' port/file_store.c docs/file-store.md` shows both, and neither says a next block re-creates the path
- [x] 7.3 Name the specification path in `docs/file-store.md` in a form that stays true after archiving — the delta's path today, the main spec's path once archived — verify both forms are named and the document says which is which.
  **Verify:** `grep -n 'openspec/' docs/file-store.md` names both paths
- [x] 7.4 Add the two coverage cases the second pass found missing: a byte-string key and an integer key, neither defined, inside `params`, answered as if absent; and a refused put at a path that already holds a published file, which must still read back its bytes afterwards — verify the first passes with the key-type rule and the second fails if the fit check is moved after the invalidation.
  **Verify:** `bash tools/test_port.sh 2>&1 | grep -E '^PASS (ctl_proto|file_store): '` names both cases
- [x] 7.5 Note in the marker cases which one actually pins the marker — the marker-clear case, not the 256-byte tear — so a reader does not mistake a case that passes for other reasons for the guarantee's proof — verify the comment names both and says what each proves.
  **Verify:** `grep -n 'marker' tools/test_file_store.c | head` shows the named comment

## 8. The fourth-pass findings

- [x] 8.1 Stop `docs/file-store.md` claiming a measurement nobody has made — the sentence about the rewrites fitting in the remaining 400 ms must say they are expected to, pending task 4.1.
  **Verify:** `grep -n 'measured' docs/file-store.md` prints nothing
- [x] 8.2 Validate a catalog entry's path bytes as UTF-8 when a copy is loaded, so a path that is not text can never be adopted and later encoded into a `fs.list` answer — verify with a case that patches a path byte in the catalog to an invalid sequence and asserts the entry is dropped, plus the existing listing vectors still byte-identical.
  **Verify:** `bash tools/test_port.sh 2>&1 | grep -E '^PASS file_store: '` names the invalid-catalog-path case
- [x] 8.3 Make the torn-program case bite: publish enough files that the tear lands before their entries, so the torn copy alone would lose paths and only the marker's absence saves them — verify the case fails when the marker check is removed and the older copy is not consulted.
  **Verify:** the report shows the suite exiting non-zero with the marker check removed and zero restored
- [x] 8.4 Make the region-predicate case independent of the function it tests — compare the shared predicate against a table of expected answers rather than against a second call of itself.
  **Verify:** `bash tools/test_port.sh 2>&1 | grep -E '^PASS (file_store|store_flash): '` names the table-driven case, and a mutation of the predicate fails it
- [x] 8.5 Correct the comment that says a removal frees the entry a transfer was going to publish into — a transfer reserves no entry, and a removal during an in-flight transfer writes nothing; the last block publishes as before.
  **Verify:** `grep -n 'reserve' port/file_store.c docs/file-store.md` shows no claim that a transfer reserves a slot
- [x] 8.6 Record the two rules the code now enforces but the documents do not state: a path's bytes must be UTF-8 wherever a path is stored or echoed, and a `path-invalid` message is always well-formed text (echoed prefix cut on a character boundary, or a byte count) — add both to `docs/file-store.md` and to `design.md`'s encoder note.
  **Verify:** `grep -n 'UTF-8' docs/file-store.md design.md` names both rules
- [x] 8.7 Keep one UTF-8 predicate: the store and the encoder must call the same rule rather than each carrying a copy — verify `grep -rn 'bool hand_store_utf8_prefix' port/` prints exactly one definition and `grep -rn 'hand_store_utf8_prefix' port/ | wc -l` names its callers.
  **Verify:** `test "$(grep -rn 'bool hand_store_utf8_prefix' port/ | wc -l)" = 1` and `bash tools/test_port.sh` exits 0
- [x] 8.8 Keep the test seam out of the production header: `hand_store_write_sector` exists so a host case can drive the store's one write path, so it must be declared where a test can see it without widening what firmware code is offered.
  **Verify:** `grep -n 'write_sector' port/file_store.h` shows it under a test-only guard or not at all, and `bash tools/test_port.sh` still exits 0

## Workflow follow-up

- Archived in `hand`: `clarify-fs-publish-and-map-keys` is now in
  `openspec/specs/control-link/spec.md`. The publish requirement (`spec.md:582`)
  reads: a file becomes readable only when its last block arrives; until then
  `fs.get` answers `path-unknown`, or serves the bytes the file held before the
  rewrite where the board kept them, because a board may keep the previous file or
  overwrite in place. Scenarios: a partial transfer is invisible, a detaching host
  publishes nothing new, and an abandoned rewrite leaves the path unknown. The
  "previous content unchanged" clause is gone, which is what lets this change's
  in-place rule fulfil that requirement rather than only its scenario.
- The same change closes the `null`/`true`/array/map-as-map-key divergence left by
  `raise-frame-ceiling`: `spec.md:92` now states "A map key SHALL be text, a byte
  string or an integer", and `crates/control-link/src/cbor.rs` refuses the other
  types, which is what this firmware's decoder already did. This change's
  `control-link-protocol` delta records the rule on the firmware side too, because
  the new `fs.*` params maps are where new keys will appear.
- `store-failed` is not happening: `hand` ruled there is no seventh kind, since a
  host's next step for a capacity fault and for a flash fault is the same. A
  refused write keeps `store-full`, its free-text message names the address, and
  the message names the address. The causes are a safe zone that cannot be entered
  and an address outside the region; both are answered, not counted, because this
  firmware has no diagnostic reader to publish a count to.
- Bench record, board DD8FF4B190955835, image `v0.1.0-6-ga0d35d0-dirty`, control link
  on the `if02` interface, probe at /tmp/team/fs-store/bench_fs.py: one `fs.put` block
  44–53 ms, a publishing block 83–87 ms, the three-rewrite worst case 126–133 ms (4.1);
  an 8000-byte file and, after a removal, a 57,344-byte file (14 blocks, 687 ms) both
  round-tripped byte-identical with `fs.list` reporting their sizes (4.2); fourteen
  files filled the region, the fifteenth answered `store-full`, the listing was
  unchanged and the first and last files still read back identical (4.3); three power
  cuts — after a rewrite's first block, mid-transfer, and during a write — each left
  the unfinished path `path-unknown`, the catalog consistent, and every listed file
  reading back its bytes (4.4); after a put the REPL answered, a pin toggled, uptime and
  heartbeat advanced and `hand device status` reported the board (4.5).
- Open finding outside this change's boundary: a request frame whose length including
  both delimiters is an exact multiple of 64 is not answered until another byte
  arrives (63/65/127/129/191/193 answered, 64/128/192 stall; it reproduces with a
  padded `ping`, so it is the CDC read path in `port/usb.c`, not the store). The probe
  avoids those lengths; a host tool would see a timeout. Wants its own change.
- Archive `add-file-store` after the bench group passes.
