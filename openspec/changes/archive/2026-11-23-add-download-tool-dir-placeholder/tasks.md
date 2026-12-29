# Tasks

Implementation, independent review and final closeout verification are complete under the macOS-only host-check waiver recorded below. Task 3.4 remains unchecked and native macOS remains Not verified. Follow `design.md` and the unchanged `product-plugin` delta; source boundaries are those in `proposal.md`. Test only the added behavior with small tables and a few native process cases, preserving and running existing regression coverage rather than duplicating it. The human authorized spec sync, archive, commit, push of `tool-placeholder` and an MR targeting `main`; merging the MR is not authorized.

## 1. Position-aware validation and offline checks

- [x] 1.1 Make placeholder validation in `crates/daemon/src/plugin.rs` position-aware and add one small table for later-element acceptance, first-element rejection, repeats/mixed values and wrong case; retain document/target/placeholder diagnostics and existing brace/empty-command tests without duplicating them; **Verify:** `cargo test -p hand-daemon --lib`.
- [x] 1.2 Extend the existing `crates/hand/tests/plugin_check.rs` table with valid `{tool_dir}` arguments on a host without the tool/resource and invalid first-element placement; reuse report/no-daemon assertions and checked cleanup; **Verify:** `cargo test -p hand --test plugin_check`.
- [x] 1.3 Update loader rustdoc and the schema description in `doc/design.md` for argument-only placement and document-relative schema paths versus embedded argv; **Verify:** `cargo test -p hand-daemon --lib`; `cargo test -p hand --test plugin_check`; `cargo doc --workspace --no-deps --document-private-items`.

## 2. Single-selection rendering and minimal resource coverage

- [x] 2.1 Refactor the `download.rs` child-start boundary to render the executable after the pre-hook, resolve once and render later arguments as `OsString` from the same selected result; adapt existing child unit-test callers and add a small rendering table for literal text, repeats/mixed values, inserted braces, original executable values and native path units; use direct native comparisons rather than a recording protocol or special filesystem setup. **Verify:** `cargo test -p hand --lib`.
- [x] 2.2 Derive the native parent only when original argument templates demand `{tool_dir}`, with a private `tools.rs` accessor if needed; use a small synthetic-path table for absolute/relative/`..`, empty/no parent and Windows drive/verbatim cases, including literal mixed-separator rendering; check old commands without the placeholder retain startup behavior, without creating links, changing environment or adding lookup instrumentation. **Verify:** `cargo test -p hand --lib`.
- [x] 2.3 Add only the minimal `download-resource <path>` fixture mode in `crates/test-support/src/fixtures/process_fixture.rs`: use `args_os()`, read the exact argument, output contents, or return a resource-specific error; exercise it through a three-row bundled/PATH/explicit-relative resource-success table in `download_tools.rs`, with a different PATH resource in the bundled row; assert actual contents, existing report/hook/release assertions and checked cleanup. No new argv format/parser, markers, environment controls, record files or fixture-control suite. **Verify:** `cargo test -p hand --test download_tools`.
- [x] 2.4 Add only the new failure cases to `download_tools.rs`: missing resource plus release failure, demanded invalid parent, and failed pre-hook plus broken tools discovery; assert correct first error, empty stdout, no post-hook and exactly one release. Extend the existing ordinary argv success case with `{tool_dir}` to check process argument delivery; retain existing startup/no-retry/output assertions without a new resolver or output matrix. **Verify:** `cargo test -p hand --test download_tools`.
- [x] 2.5 Update execution-order rustdoc, `doc/design.md`, the download section of `crates/hand/src/skill.md` and the brief test description in `doc/testing.md` alongside this work; verify docs state literal substitution, native encoding, no rescan/precheck, tool-owned resource/path syntax and older-host rejection, and that resource-success examples match actual read assertions. Do not add a compatibility survey or a mandatory coverage-report artifact. **Verify:** `cargo doc --workspace --no-deps --document-private-items`.

## 3. Integration review and required native acceptance

The focused checks for the affected code are:

```text
cargo test -p hand-daemon --lib
cargo test -p hand --lib
cargo test -p hand --test plugin_check --test download_tools
```

Run the existing suites and all four direct workspace checks; do not replace them with newly duplicated cases:

```text
cargo fmt --check
cargo clippy --workspace --all-targets -- -D warnings
cargo test --workspace
cargo doc --workspace --no-deps --document-private-items
```

- [x] 3.1 Review the final diff and private child callers against the proposal/spec/design: verify one selected result feeds rendering/spawn, source boundaries and business assertions are preserved, every owning run checks cleanup, and no loader lookup dependency, unrelated image/lookup/IPC/package change or test framework was introduced; report ordinary findings and stop for approval if scope must expand. **Verify:** `git diff --check`; `git diff -- crates/daemon/src/plugin.rs crates/hand/src/download.rs crates/hand/src/tools.rs crates/hand/tests/download_tools.rs crates/hand/tests/plugin_check.rs crates/test-support/src/fixtures/process_fixture.rs doc/design.md doc/testing.md crates/hand/src/skill.md`, followed by the stated caller/spec/business-assertion review.
- [x] 3.2 Run the focused and four workspace commands above on native Windows; record the tested checkout, host and outcomes, leaving failed or missing checks unverified. **Verify:** `cargo test -p hand-daemon --lib`; `cargo test -p hand --lib`; `cargo test -p hand --test plugin_check --test download_tools`; `cargo fmt --check`; `cargo clippy --workspace --all-targets -- -D warnings`; `cargo test --workspace`; `cargo doc --workspace --no-deps --document-private-items` (native Windows).
- [x] 3.3 Run the same commands on native Linux with `TMPDIR=/tmp` for tests per repository guidance; record the tested checkout, host and outcomes, leaving failed or missing checks unverified. **Verify:** `TMPDIR=/tmp cargo test -p hand-daemon --lib`; `TMPDIR=/tmp cargo test -p hand --lib`; `TMPDIR=/tmp cargo test -p hand --test plugin_check --test download_tools`; `cargo fmt --check`; `cargo clippy --workspace --all-targets -- -D warnings`; `TMPDIR=/tmp cargo test --workspace`; `cargo doc --workspace --no-deps --document-private-items` (native Linux).
- [ ] 3.4 Run the same commands on native macOS with repository cleanup prerequisites satisfied; record the tested checkout, host and outcomes, without substituting cross-target compilation for native execution. **Verify:** `cargo test -p hand-daemon --lib`; `cargo test -p hand --lib`; `cargo test -p hand --test plugin_check --test download_tools`; `cargo fmt --check`; `cargo clippy --workspace --all-targets -- -D warnings`; `cargo test --workspace`; `cargo doc --workspace --no-deps --document-private-items` (native macOS).
- [x] 3.5 Run `openspec validate add-download-tool-dir-placeholder --strict`, review docs against final inputs and rerun affected checks after changes; verify native Windows/Linux checks have passed and apply only the recorded human macOS host-check waiver before closing this change, with no macOS-execution, CI-protection or hardware-success inference from local Cargo. **Verify:** `openspec validate add-download-tool-dir-placeholder --strict`; `cargo doc --workspace --no-deps --document-private-items`, plus the stated final-input/host review and any affected Cargo reruns.

## Workflow follow-up

- The earlier implementation authorization did not permit publication. On 2026-11-23, Qi3 Huang (`huangqi3@xiaomi.com`) explicitly authorized final verification, spec sync, archive, a conventional commit, push to `origin tool-placeholder`, and creation of an MR targeting `main`. This does not authorize merging the MR or changing `cover-download-on-windows`.
- Human-approved macOS waiver — authorizer: Qi3 Huang (`huangqi3@xiaomi.com`); date: 2026-11-23; reason: the current environment has no native macOS host. Scope is limited to this change's macOS host checks (task 3.4); 3.4 stays unchecked and native macOS remains **Not verified**, never PASS. Windows/Linux execution, product macOS support, all other checks and verification limits remain unchanged. Reference: [`archive/2026-11-21-require-native-windows-test-gate`](../2026-11-21-require-native-windows-test-gate/tasks.md), "Archive disposition (human-confirmed, 2026-11-21)" / human-approved incomplete-task warnings. That precedent supports honest administrative archive with warnings; it is not macOS execution evidence or a general host/protection waiver.
- Task 3.5 passed on 2026-11-23. Archive with the one human-approved incomplete task (3.4); complete planning artifacts alone are not verification evidence. Archived with `git mv` to `openspec/changes/archive/2026-11-23-add-download-tool-dir-placeholder`. The planning directory was previously untracked, so it was staged before the move; no earlier committed planning history is claimed.

## Final verification (2026-11-23)

- Tested Windows checkout: `D:\Work\Trees\hand\tool-placeholder` (also `C:\Users\HQ\.herdr\worktrees\hand\tool-placeholder`), base HEAD `6164e8267080061b94274d0b3c6893016fd7322c` plus the final implementation. Native Windows NT 10.0.26300.0, `x86_64-pc-windows-msvc`, Rust/Cargo 1.100.0. No production/test changes followed the independent round-2 review.
- Tested Linux checkout: `legend`, `/tmp/team/hand-tool-dir-t7x`, `x86_64-unknown-linux-gnu`, Rust/Cargo 1.100.0. This is the same base archive plus final nine implementation/documentation overlays independently matched in round 2, not a checkout with `.git` or full history. Runs used `TMPDIR=/tmp` and `CARGO_TARGET_DIR=/home/huang/.cache/team-work/hand-tool-dir-t7x-target`, without changing test/profile/source inputs. Final spec sync and waiver records do not alter compiled inputs.

| Direct command | Native Windows exit | Native Linux exit |
| --- | --- | --- |
| `cargo fmt --check` | 0 — PASS | 0 — PASS |
| `cargo clippy --workspace --all-targets -- -D warnings` | 0 — PASS | 0 — PASS |
| `cargo test --workspace` | 0 — PASS | 0 — PASS |
| `cargo doc --workspace --no-deps --document-private-items` | 0 — PASS | 0 — PASS |

- All workspace test suites passed with no failures. Relevant suite counts: Windows — daemon lib 134, hand lib 52, download_tools 19, plugin_check 2; Linux — daemon lib 133, hand lib 48, download_tools 19, plugin_check 3. Existing platform gates account for the different counts. The earlier focused/native checks for 3.2/3.3 remain passed.
- Reviewed `doc/design.md`, `doc/testing.md` and `crates/hand/src/skill.md` against final inputs: argument-only placement, document-relative schema paths versus argv, one executable selection after the pre-hook, native directory encoding, literal/non-recursive substitution, tool-owned resource availability/path syntax and older-host rejection agree with the implementation. No additional runtime, test or product-doc edits were needed. Download assurance's general three-host requirement and product macOS support remain unchanged; this waiver is change-specific.
- `openspec validate add-download-tool-dir-placeholder --strict`: exit 0, PASS after final implementation and again after spec sync. Product-plugin sync was reviewed: all nine delta requirements match main (3 modified, 6 added), existing scenarios and main Purpose/title preserved, no delta operation headers in main. `openspec validate --specs`: exit 0, 10/10 passed. `openspec validate --all` before archive: exit 0, 12/12 passed; the two existing long-description warnings in product-plugin remain advisory. After the `git mv` archive and archive-relative reference adjustment, `openspec validate --all` passed again: exit 0, 11/11 passed (the archived change is no longer in the active-item count), with the same two advisory warnings. The other active change, `cover-download-on-windows`, was not edited and remains active at 0/10.
- `git diff --check`: exit 0, PASS. Full ordinary command output is retained locally in `C:\tmp\team\tool-dir-t7x-closeout-windows-2026-11-23.txt`, `tool-dir-t7x-closeout-linux-2026-11-23.txt` and `tool-dir-t7x-closeout-openspec-2026-11-23.txt`; independent round-2 reports and the original final Linux report remain in that directory.
- Verification limits: native macOS **Not verified** under the human macOS-only host-check waiver; two link scenarios have structural coverage, not native link execution; the Linux snapshot has no git history; CI-service required-check protection, hardware flashing and publication remain unverified. Green local checks do not prove these, do not waive other required checks and do not authorize merging the MR.
