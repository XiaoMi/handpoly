# Design

## Context

See proposal.md - Why. The production download path already uses argv arrays without a shell, closed stdin, concurrent stream drains, 1 MiB captures, 2000-byte error tails and exactly-once lease release. Its platform-specific status formatting is already isolated. The shared stand-in transport is cross-platform.

The integration file contains 46 cases gated by `#![cfg(unix)]`. Only `an_unreadable_image_is_refused` needs Unix mode bits; the remaining barriers are shell fixtures and Unix-shaped example paths. No signal-death, stdin-EOF or large-stream E2E case currently exists. Existing `product-plugin` download requirements, including all scenarios, remain the authority; this is deliberately a `skip_specs: true` coverage change.

## Goals / Non-Goals

**Goals:** One shared suite, a real compiled Rust programmer with exact observable argv, and fresh focused-test builds. Keep production contracts and business assertions unchanged.

**Non-Goals:** Shell substitution, real hardware flashing, a second Windows-only business suite, production fixes discovered opportunistically, Windows ACL/write-failure device setup coverage, an installed helper bin, or publishing test-support as a product.

## Decisions

### D1. Extend the lifecycle change's dev-only support library

Add `fixtures/download_fake_programmer.rs` and tested std-only library logic in `src/fixtures/download_fake_programmer.rs` to `crates/test-support`, package `hand-test-support`; export its mode/path API via the lifecycle-created `src/fixtures/mod.rs`. These three files plus the existing `build.rs` are the only support files this change edits. Its build script uses Cargo's `RUSTC` to compile a thin std-only executable into the current `OUT_DIR`, with explicit edition/output name, native target executable suffix, source-change tracking, unconditional overwrite and warning denial. The support library exposes its compile-time absolute path, not the test process's runtime environment or a guessed `target/debug/examples` path.

The support package is a `hand` dev-dependency introduced by the lifecycle change. Thus `cargo test --workspace` and a cold `cargo test -p hand --test download` both build it before the consuming tests, without nested Cargo. `cargo build -p hand --release` and `cargo install --path crates/hand` do not build that dev-dependency; there is no installable fixture Cargo bin. Native compilation failure stops the test-support build, never selects an older executable. Supplemental non-native target clippy does not link the fixture, and any attempted execution reports unavailable. Native-runnable non-host target execution remains explicitly deferred tooling, with the same boundary as lifecycle.

Alternative: examples need a separate build for focused targets, a normal `hand` bin enters install output, and `hand/build.rs` would couple product builds to fixture compilation. A separate dev-only build script is the smallest approach satisfying all three constraints. Test freshness with a separate `CARGO_TARGET_DIR`, not destructive cleanup of the user's target directory.

### D2. A std-only fixture protocol that does not consume tested argv

Configure behavior only through scoped environment on the spawned CLI, never global test-process mutation or fixture-control options in the tested argv. Every case has its own scratch files. Version-1 controls are:

| Variable | Meaning / default |
| --- | --- |
| `HAND_FAKE_ARGV_RECORD` | Optional output path for the exact argv record below. |
| `HAND_FAKE_RUN_MARKER` | Optional path written with `ran\n` as soon as the programmer starts, replacing `touch ran-ok`. |
| `HAND_FAKE_REPORT` | `none` (default), `port-baud-image`, or `target-port-image`. |
| `HAND_FAKE_EXIT_CODE` | Decimal integer 0-255, default 0; portable numeric exits are not Unix signals. |
| `HAND_FAKE_STDOUT_FILE`, `HAND_FAKE_STDERR_FILE` | Optional input files containing exact bytes to write to each stream, default empty. Files rather than giant environment strings avoid Windows environment-size limits. Writers run concurrently, preserving per-stream bytes without an ordering assertion between streams. |
| `HAND_FAKE_REQUIRE_STDIN_EOF` | `0` (default) or `1`; a nonempty-buffer stdin read must return EOF before successful completion, while any input byte or read error fails the fixture. A blocked read is bounded by the lifecycle harness, not an undefined fixture-side budget. |
| `HAND_FAKE_READY_MARKER`, `HAND_FAKE_RELEASE_MARKER` | Paired latch paths: after configured output is flushed, write `ready\n`, then wait until the test creates the release file. Both or neither must be set; the harness bounds this wait. |
| `HAND_FAKE_SELF_SIGNAL` | Unset by default; Unix-only `abort` calls safe `std::process::abort()`, whose standard-library Unix contract terminates with SIGABRT. There is no external utility/shell, extra unsafe allowance or Windows numeric-as-signal substitute. Both streams are flushed before abort. |

Invalid controls or failed fixture I/O fail the fixture, never select a silent default. Record argv/run marker first, check optional stdin, write report and file bodies, join/check the concurrent writers and flush both streams unconditionally, perform the optional latch, then self-signal or return the configured code. Flush errors fail the fixture; no buffered tail is discarded by signal termination. Report mode `port-baud-image` consumes exactly three tested arguments and emits `port=<arg0> baud=<arg1> image=<arg2>\n`; `target-port-image` consumes exactly three and emits `target=<arg0> port=<arg1> image=<arg2>\n`. The boot/app name is a literal tested argv value, not a fixture option. These replace the existing port/baud/image and boot/app printf reports; literal stream files replace programming/progress/warning/flash-rejected echo bodies. Report text uses the same human-display convention as the existing assertions; exact argv proof is separate and lossless.

The fixture collects `args_os()` excluding argv[0]. Its binary record is ASCII header `HAND_FAKE_ARGV_V1\n`, one platform tag byte (`U` Unix, `W` Windows), a little-endian u32 argument count, then for each argument a little-endian u32 unit count followed by its raw Unix bytes or UTF-16LE code units. Empty elements have zero units; reject truncated/trailing bytes or a wrong host tag. The library reader and fixture writer share the protocol and golden self-tests. All file stream bytes/newlines remain exact; no shell evaluation, newline conversion or whitespace splitting occurs.

Arbitrary quote and trailing-backslash strings are argv values, not illegal Windows filenames. Space/Chinese tests use actual valid image and project paths. A Windows-shaped port such as `COM19` is supplied by the stand-in; no real port is opened.

### D3. Migrate existing cases without narrowing behavior

Remove the file-wide Unix gate. Among the 46 original cases, gate only unreadable mode-bit image setup and its imports/helper use. D4's added Unix self-signal and Windows-only status cases are separately platform-gated; this does not narrow original shared coverage. Preserve selection, target declaration order, precheck-no-contact, canonical channel/baud, hook order, first-failure precedence, no partial success and release assertions. Compare image paths according to each field's existing stored/display contract; do not broadly normalize all paths or trim CRLF to make assertions pass.

The stand-in's captured requests remain the proof of lease release and hook invocation. Fixture argv records prove rendering, not daemon behavior. A pre-hook failure must leave the run marker absent; programmer startup failure uses a genuinely absent executable; nonzero exit and post-hook failure must each release once. The current production code is not edited. A discovered product defect stops and escalates rather than being silently accommodated by the test.

### D4. Additional regression matrix

- Exact argv: distinct elements containing empty text, spaces, Chinese text, literal quote, trailing backslash, shell metacharacters and literal braces in substituted values; verify no second placeholder scan. Actual space/Chinese image path appears as one argument. Exercise explicit boot/app target and default-single-target selection through fixture records and existing request assertions.
- Stdin EOF: pipe stdin to the tested `hand` CLI and retain its writer separately from the wait guard, open and unwritten until the command completes. The programmer must nevertheless read EOF before success because production closes its stdin. Do not let the harness's default null stdin or wait's automatic stdin closure make accidental inheritance pass; an inherited pipe remains live and the case fails as a timeout within the sibling harness's finite execution/cleanup budgets. Drop the retained writer before checked sandbox teardown.
- Concurrent streams: independent fixture writers emit more than 1 MiB per stream with distinct prefixes and tails. JSON success returns exactly the expected last 1 MiB of each; text mode routes progress to CLI stderr without polluting summary stdout. Do not require an order between stdout/stderr chunks.
- Failure tails: distinct output exceeding the caps, nonzero exit, `device-provision-failed` naming status and last 2000 bytes, no post-hook and exactly one release. Add a native Windows status case that never claims Unix signal death.
- Unix signal: add individually gated self-signal programmer coverage using the existing Unix status contract; do not represent a numeric Windows exit as a signal.
- Fixture lifecycle: native creation/spawn and cross-profile/output-directory freshness, plus product build/install exclusion. Keep helper operations well within the sibling harness's finite budget.

JSON silence before completion requires a controlled helper latch: produce recognizable output, report readiness via a scratch marker, and block until the test releases it. Inspect CLI output incrementally using the bounded harness before release. No sleep-only assertion or final-output-only inference counts as streaming/silence proof.

### D5. Sequencing, acceptance and out-of-scope coverage

Implement after lifecycle acceptance, extending its fixture/build modules and download docs. Consume the bounded APIs without changing ownership helpers, console tests or other suites. If an API change is needed, stop and escalate rather than crossing the boundary. Review existing `product-plugin` requirements, not invented coverage requirements. Task 2.3 creates a requirement-to-test matrix in `doc/testing.md`, mapping covered download requirements/scenarios to original/new cases and host status, with omissions explicitly listed. New cases use `programmer_argv_*`, `programmer_streams_*` or `programmer_failures_*`; filtered checks must actually execute the expected cases.

The implementation boundary remains exactly six paths: the four support files named in D1, `crates/hand/tests/download.rs`, and `doc/testing.md`. Do not edit ownership/process fixture modules, `src/lib.rs`, Cargo metadata, other suites or production code. Ordinary code review checks fixture compilation/exports, preserved business assertions and download-only documentation; no scope auditor, line-cited proof dossier or mandatory Gate 2/3 report is required.

The change requires the focused suite and direct native Cargo fmt/clippy/test/doc checks on Windows, Linux and macOS, without deferral. No Python, host-policy JSON, digest/manifest protocol or external evidence directory is required. Describe the tested checkout, host, commands and outcomes normally, and rerun affected checks after implementation changes. Optional Windows-target linting is compile-only and does not replace native execution.

Windows device-setup board-success/local-write-failure is an out-of-scope follow-up, not a deferral of required native download checks or a behavior silently claimed by these tests. Hardware flash/driver correctness is not verified by the programmer stand-in. No production behavior gap is approved here, and a missing native run cannot become completion or an automatic archive.

## Risks / Trade-offs

- Build-script paths/flags and stale output -> explicit per-unit path, tracked sources, overwrite-on-build and cold targeted tests; avoid target-tree globbing and examples.
- Standalone rustc entrypoint is outside clippy -> keep logic in a normal linted/tested module and the executable entrypoint minimal, with rustc warnings denied.
- Windows invalid filename characters -> test quotes/backslashes as arguments and choose valid filesystem paths for path tests.
- Large stream timing/interleaving -> deterministic per-stream content and independent drain assertions; latch streaming tests instead of guessing sleeps.
- Cleanup integration can change test harness behavior -> require sibling lifecycle completion and preserve every original business outcome assertion.
- No native Windows/macOS access -> leave their verification tasks unchecked and keep the change incomplete, not only Linux-green.

## Migration Plan

Extend the fixture package, migrate the shell cases, then add the new regression matrix with their tests/documentation in the same task groups. Run cold focused tests and workspace gates on native hosts. Rollback restores fixture consumers and the file gate together; no device state or production manifest format migration is involved.
