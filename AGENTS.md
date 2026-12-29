# Instructions for AI agents

HAND is one repository: Rust host tools in `host/`, board firmware in `firmware/`,
and one OpenSpec tree in `openspec/` that owns the control link's wire format and
its fixtures.

## Layout

- `host/crates/` — the Rust workspace; `Cargo.toml`, `Cargo.lock` and `target/`
  stay at the root.
- `firmware/` — the board firmware; `firmware/lib/` holds the pinned submodules.
- `openspec/` — specs, changes and fixtures, shared by both halves.
- `doc/` — documentation.

## Rules

- Specs are the source of truth: change code to match them, never the reverse, and
  never rewrite a spec to excuse an implementation accident.
- Keep the approved scope explicit. Defer incomplete capabilities rather than
  presenting a partial implementation as complete.
- Never cut for brevity: input validation at trust boundaries, error handling,
  data-loss prevention, security, hardware calibration, required timing and
  synchronization.
- Every feature ships on Windows and Linux/macOS with aligned capabilities. A gap
  that cannot close now is an explicit deferral in the spec, never silent or
  buried in a `cfg` block.

## Working style

Whole problem, least new code. Read the affected code and every caller, test and
fixture first; fix the root cause where it lives. Reuse what exists before adding
a dependency, option or error kind. Finish what the change breaks; no unrelated
cleanup. A documentation-only cleanup must not smuggle in runtime changes.

Non-trivial logic and bug fixes leave one focused test in the suite that owns the
behaviour; the firmware half has no host suite right now, so state the build or
board run that verified a change instead of claiming coverage. A deliberate
shortcut goes where it will be read: an owning spec or design artifact for host
code, a `shortcut: <limit>, <when to upgrade>` comment in firmware code.

## Verification

Run the checks for the half you touched, from the repository root:

- Host: `cargo fmt --check`, `cargo clippy --workspace --all-targets -- -D warnings`,
  `cargo test --workspace`, `cargo doc --workspace --no-deps --document-private-items`.
  On Linux set `TMPDIR=/tmp` for tests.
- Firmware: `cmake -S firmware -B build && cmake --build build -j`, after
  `git submodule update --init` for `firmware/lib/*` and pico-sdk's `lib/tinyusb`.

CI runs the workspace gates on native Linux and native Windows and compiles the
firmware. A change that runs on the board also
needs the board. Report the checkout, host, commands and outcomes; missing checks
stay unverified, and target compilation is not native execution. Local success
does not prove CI required-check protection and does not authorize commit, push,
merge or archive.

## Rust (`host/`)

No non-rustdoc comments: behavior belongs in the specs, rationale in design
artifacts. Rustdoc only where a signature cannot state the contract, plus
scenarios on tests.

## Firmware (`firmware/`)

Flash the UF2 with `picotool` (>= 2.3.0) and a board, or by BOOTSEL drag-and-drop.
C, headers and CMake use the root `.clang-format`; Python uses `ruff format`.
