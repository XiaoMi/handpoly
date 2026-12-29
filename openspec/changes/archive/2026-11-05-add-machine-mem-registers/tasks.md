# Tasks

## 1. Enable the register-access objects

- [x] 1.1 In `port/mpconfigport.h`, add `#define MICROPY_PY_MACHINE_MEMX (1)`
      next to `MICROPY_PY_TIME` — bare define, no explanatory comment in code
      (the on/off rationale lives in design.md; human direction). Verify:
      `grep MICROPY_PY_MACHINE_MEMX port/mpconfigport.h`.

## 2. Register the minimal `machine` module

- [x] 2.1 Create `port/modmachine.c`: globals table with `__name__`,
      `mem8`, `mem16`, `mem32` (singletons from `extmod/modmachine.h`), define
      `mp_module_machine`, and `MP_REGISTER_MODULE(MP_QSTR_machine,
      mp_module_machine)`. Include only py-core headers
      (`py/runtime.h`, `extmod/modmachine.h`) — the file is qstr-preprocessed
      without pico include paths. Verify: file compiles as part of step 3.
- [x] 2.2 In `cmake/micropython.cmake`, add `port/modmachine.c` to
      `MICROPY_SOURCE_PORT` and to `MICROPY_SOURCE_QSTR`. Verify:
      `grep modmachine cmake/micropython.cmake` shows both lists.

## 3. Build (acceptance gate for this phase)

- [x] 3.1 Wipe generated headers and rebuild clean:
      `rm -rf build/genhdr && cmake --build build -j`. Verify: build exits 0 —
      the link proves the port module table resolves and no duplicate
      `mp_module_machine` exists.
- [x] 3.2 Inspect the result: `nm build/hand-fw.elf` contains
      `machine_mem_type` and `mp_module_machine` defined (not `U`); the
      `machine_mem.c.o` object is no longer empty
      (`nm build/CMakeFiles/hand-fw.dir/lib/micropython/extmod/machine_mem.c.o`
      lists `machine_mem8_obj`). Verify: both greps succeed.

## Workflow follow-up

- On-hardware REPL scenarios from the spec (import, read/write roundtrip,
  misaligned `ValueError`, absent `machine.Pin`) are deferred until a board is
  attached; run them per `openspec/changes/add-machine-mem-registers/specs/micropython-machine/spec.md` in a follow-up change.
