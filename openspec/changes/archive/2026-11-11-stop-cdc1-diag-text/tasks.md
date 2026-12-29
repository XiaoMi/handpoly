# Tasks

## 1. Firmware: sample instead of print

- [x] 1.1 In `port/core1.h`, define the record a future framed `diag` will read
      from — `struct hand_diag` with the seven 32-bit fields the tick already
      printed and nothing else: the heartbeat, the three stdio-bridge counters,
      the core-0 violation count, the core-0 stack headroom and the DAP worker
      stack headroom. Declare
      `const struct hand_diag *hand_core1_diag(void)`, and rewrite
      `hand_core1_diag_tick()`'s doc comment so it describes sampling and the
      getter, not printing. Do not copy the twelve `hand_dap_stats` fields into
      the record: that object is already permanent and single-writer, so a copy
      could only go stale (design D1). Verify:
      `grep -n "struct hand_diag\|hand_core1_diag" port/core1.h` shows the
      struct and both declarations, and
      `grep -c "volatile" port/core1.h` is unchanged from the file you received.
- [x] 1.2 In `port/core1.c`, make `hand_core1_diag_tick()` fill that record from
      one instant after the existing one-second gate: add
      `static struct hand_diag hand_core1_diag_sample;` and
      `hand_core1_diag()` returning its address — the address must escape,
      because a write-only static can be eliminated as dead stores at `-O3`
      (design D3). Delete all three `snprintf` blocks, all three
      `hand_ctl_emit()` calls, the three line buffers, and the includes that
      only they needed (`<stdio.h>`, `dap_stats.h`). The tick no longer reads
      `hand_dap_stats` at all: that object stays permanent and single-writer in
      `src/dap/dap_stats.h` (design D1), so nothing copies or re-reads the
      twelve counters for a consumer that no longer exists. Delete the comments
      that existed to serve the printed line format and the tools that parsed it
      (design D6) — keep only the reasons that still hold, reworded as reasons.
      Verify: `grep -c "snprintf\|hand_ctl_emit\|hand_dap_stats" port/core1.c`
      prints `0`,
      `grep -n "hand_core1_diag\|hand_core0_stack_free\|hand_dap_worker_stack_free" port/core1.c`
      shows the record object, its getter and both stack-watermark calls, and
      `cmake --build build -j` exits 0 with no `warning:` line (paste the tail
      and the FLASH/RAM summary).
- [x] 1.3 Prove the record survived the optimiser rather than trusting the
      source: the record must be a real object in the image and the tick must
      actually store into it. The getter is a separate matter — nothing calls it
      yet, so `--gc-sections` collects its eight bytes at link time and it
      returns as soon as a consumer references it, which is why the check looks
      for it in the object file and not in the image. Verify:
      `arm-none-eabi-nm -S --size-sort build/hand-fw.elf | grep hand_core1_diag_sample`
      shows the record in `.bss` with a non-zero size,
      `arm-none-eabi-nm build/CMakeFiles/hand-fw.dir/port/core1.c.o | grep "T hand_core1_diag$"`
      shows the getter as compiled, `arm-none-eabi-objdump -d
      --disassemble=hand_core1_diag_tick build/hand-fw.elf` shows a store into
      that record's address (not only the `time_us_32` compare), and
      `arm-none-eabi-nm build/hand-fw.elf | grep -c "hand_ctl_emit"` prints `0`
      — the serializer entry point has no producer left and the linker drops it;
      if the count is not 0, report which symbol remains and why.

## 2. Board tools: delete what read the lines

- [x] 2.1 In `tools/test_waits.py`, delete `diagnostic()`, the control-port
      descriptor and its open/close, the `--control` argument, and every
      assertion or print that depended on those numbers (`drop` delta, `c0v`,
      `stk`). Keep the flood itself and its VM-time budget assertion: they never
      read the lines, and they are the guard against a latched REPL write
      (design D5). Update the module docstring and the flood comment so they
      claim only what the tool still measures — in particular the sentence at
      today's `tools/test_waits.py:93` ("the drop counter below verifies it
      did"), which would describe a counter that is no longer there. Verify:
      `python3 tools/test_waits.py --help` exits 0 and its output has no
      `--control`; `grep -n "def diagnostic\|--control\|core1\] hb\|c0v\|wstk\|drop"
      tools/test_waits.py` prints nothing; `ruff format --check
      tools/test_waits.py` and `ruff check tools/test_waits.py` both exit 0.
- [x] 2.2 In `tools/test_parallel_budget.py`, the same deletion: `_open_ctl()`,
      `_diagnostic()`, `--control`, `dropped`, `delivered`, the `c0v`/`stk`
      assertions and the docstring sentence about the bridge drop delta (today's
      `tools/test_parallel_budget.py:14`). Keep the CPU-loop control, the pyOCD
      stress run and the flood VM-time budget — none of them read the lines.
      Verify: `python3 tools/test_parallel_budget.py --help` exits 0 with no
      `--control`; `grep -n "_open_ctl\|_diagnostic\|--control\|core1\] hb\|c0v\|stk\|drop" tools/test_parallel_budget.py`
      prints nothing; `ruff format --check tools/test_parallel_budget.py` exits
      0, and `ruff check tools/test_parallel_budget.py` reports no finding
      beyond the two codes the file already carries at HEAD, `SIM115` and
      `RUF015` (their line numbers move as the deletions shorten the file) —
      paste its output either way.
- [x] 2.3 Re-run the suites that must not move. Verify:
      `bash tools/test_port.sh` exits 0 and prints `351/351 PASS`; `openspec
      validate --all` prints 0 failed and lists this change alongside the five
      specs (6 items while the change is in flight); `cmake --build build -j`
      exits 0 with no warnings.

## 3. Boundaries

- [x] 3.1 Rewrite the four comments elsewhere in the tree that describe the
      removed dump as "the diag line" and would otherwise become false
      statements: `port/usb.h:22` ("Printed by the diag line"),
      `src/main.c:110` ("The diag reports both high-water marks"),
      `src/main.c:246` ("keeps the diag line ticking") and `src/main.c:259-260`
      ("Printed by the diag line: …"). Both numbers do stay in the sampled
      record, so each can be made true by naming the record instead of the
      deleted line. Same for the two comments in `src/dap/dap_stats.[ch]` that
      claim a core-0 diagnostic reader of the counters: after this change
      nothing in core 0 reads that object, so the claim goes and the reason the
      fields are aligned `volatile` stays. Comment text only — no code line and
      no other file. Verify:
      `grep -rn "diag line\|diag reports\|core-0 diag\|diagnostic task can read"
      port/usb.h src/main.c src/dap/dap_stats.c src/dap/dap_stats.h` prints
      nothing, `git status --short` gains only these four files, and
      `git diff port/usb.h src/main.c src/dap/dap_stats.c src/dap/dap_stats.h` is
      pasted in full so that every changed line can be seen to be a comment.

- [x] 3.2 Confirm the change stayed inside its boundary and left no comment in
      the two port files pointing at the removed consumers. Verify:
      `git status --short` lists only `port/core1.c`, `port/core1.h`,
      `port/usb.h`, `src/main.c`, `src/dap/dap_stats.c`, `src/dap/dap_stats.h`,
      `tools/test_waits.py`, `tools/test_parallel_budget.py` and this change's
      `openspec/` directory;
      `grep -rn "test_waits\|test_parallel_budget\|\[core1\]\|\[dap\]" port/core1.c port/core1.h`
      prints nothing; `git diff --stat port/usb.c port/ctl_link.c port/ctl_link.h
      tools/test_ctl_link.c` prints nothing.

## 4. Code review round 1 nits

- [x] 4.1 `tools/test_parallel_budget.py` docstring: it still says `test_waits.py`
      "is not modified" and "This test keeps that test untouched", and this change
      does modify it. Say what is true — this tool does not modify that one — and
      keep the reason the two tools exist separately. Verify:
      `grep -n "not modified\|keeps that test untouched" tools/test_parallel_budget.py`
      prints nothing, `python3 tools/test_parallel_budget.py --help` exits 0, and
      `ruff format --check tools/test_parallel_budget.py` exits 0.
- [x] 4.2 `port/usb.h`, the `hand_ctl_emit()` contract: it still says the call
      "delays diagnostics but never splits a line", and no diagnostic goes through
      it any more. State what the serializer now guarantees and why the entry point
      is still here without a caller. Verify: `grep -n "diagnostics" port/usb.h`
      prints nothing, `clang-format --dry-run -Werror port/usb.h` exits 0, and
      `cmake --build build -j` exits 0.
- [x] 4.3 `src/dap/dap_stats.[ch]`: the rewritten comments say the aligned
      `volatile` form is "the form a lock-free read from another core needs", which
      states a language property instead of the reason. Name the constraint that
      keeps the fields as they are — a reader on another core must be able to copy
      them without a lock while the worker is the only writer. Verify:
      `grep -n "lock-free read from another core needs" src/dap/dap_stats.c src/dap/dap_stats.h`
      prints nothing, the two files still declare every field `volatile` and the
      worker writers unchanged (`git diff src/dap/dap_stats.h` shows no change to
      any `volatile uint32_t` line), and `cmake --build build -j` exits 0.
- [x] 4.4 `port/core1.h`, the getter's comment: it says the escaping address is
      what keeps the record "in the image", but `--gc-sections` does drop the
      getter itself; what the escaping address buys is that the compiler cannot
      treat the tick's stores as dead. Add the read-side constraint too: the sample
      is written as four stores, so it must be read from the io task, not from
      another core. Verify: `sed -n '35,50p' port/core1.h` is pasted in full, and
      `clang-format --dry-run -Werror port/core1.h` exits 0.
- [x] 4.5 The six C/H files this change touches must satisfy the repository's own
      pre-commit formatting gate, which checks whole files: `port/core1.c`,
      `port/core1.h`, `port/usb.h`, `src/main.c`, `src/dap/dap_stats.c`,
      `src/dap/dap_stats.h`. `src/main.c` and `src/dap/dap_stats.h` carry
      violations that predate this change; formatting them is expected and must be
      reported as its own diff, code semantics unchanged. Verify:
      `clang-format --dry-run -Werror port/core1.c port/core1.h port/usb.h src/main.c src/dap/dap_stats.c src/dap/dap_stats.h`
      exits 0, `cmake --build build -j` exits 0 with no `warning:` line,
      `bash tools/test_port.sh` prints `351/351 PASS`, and
      `git diff --stat src/main.c src/dap/dap_stats.h` is pasted so the churn is on
      the record.

## 5. Code review round 2 nits

- [x] 5.1 `src/dap/dap_stats.h`: "while the worker writes next to it" states the
      hazard one notch too weak — the reader and the worker can touch the same
      word (`swd_parity++` while a reader copies `swd_parity`), which is what
      `volatile` is for, not interference between neighbouring fields. Say the
      field itself. Verify: `sed -n '6,11p' src/dap/dap_stats.h` is pasted, and
      `clang-format --dry-run -Werror src/dap/dap_stats.h` exits 0.
- [x] 5.2 `port/usb.h`, the paragraph explaining why the entry point is still
      declared: "It stays" reads as if the symbol were in the image, while
      `--gc-sections` collects it (the fact `port/core1.h` states one file away).
      Say that the declaration stays and the symbol is collected until a caller
      exists. Verify: `sed -n '55,72p' port/usb.h` is pasted, and
      `clang-format --dry-run -Werror port/usb.h` and
      `arm-none-eabi-nm build/hand-fw.elf | grep -c hand_ctl_emit` (still `0`)
      are shown.
