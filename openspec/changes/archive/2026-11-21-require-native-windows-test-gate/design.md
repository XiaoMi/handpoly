# Design

## Context

See proposal.md - Why. At baseline `840396f1f462b4e687a1466dfd1465931387b9d1`, no tracked pipeline is discoverable in this repository or the adjacent distribution-only `hand-release` repository. The latest two archived changes used Linux tests and Windows-target clippy; they named native Windows verification only as human-owned plain bullets, not checkboxes or gate-blocking tasks. `hc machine ls` exposes no configured remote host here; this does not prove no runner exists elsewhere.

`windows_console.rs` statically imports ConPTY, whose supported floor is already Windows 10 1809+. Its `refused_client` currently treats every early high-bit status as unsupported. Even its separate cmd control test skips independently. Libtest captures successful `println!` output, hiding these returns.

## Goals / Non-Goals

**Goals:** A portable verification command, independently classified console capability, test-execution evidence and honest archive readiness. Separate local tooling completion from external operational activation.

**Non-Goals:** A guessed CI provider definition, OpenSpec CLI modification, support for pre-1809 Windows, product console changes, license auditing/toolchain-floor repairs, release automation, Windows device-setup board-success/local-write-failure E2E coverage, hardware bench completion, or automatically accepting missing native-host evidence. Those coverage follow-ups are outside these three changes, not deferrals of an in-scope host check. The sibling lifecycle change owns raw-child and sandbox teardown bounds; provider job timeouts remain the final watchdog.

## Decisions

### Acceptance scope ruling

Qi3 Huang approved limiting `require-native-windows-test-gate` acceptance to native Windows and Linux. macOS is not a required host for this change and is not represented as an executed or deferred acceptance task.

This ruling does not change product macOS support or release targets. The generic entrypoint and version-1 evidence schema retain macOS support. The lifecycle and download changes retain their Windows/Linux/macOS acceptance requirements.

The current execution round prioritizes local Windows/Linux verification and does not integrate CI. Local verification is reported separately from service activation: no local result claims an operational protected merge check. Native Windows console execution and snapshot-bound evidence remain mandatory; D4 remains the separate operational follow-up, not a prerequisite for running or reporting this local round.

### Human-confirmed archive with warnings (2026-11-21)

Qi3 Huang confirmed syncing the main spec and administratively archiving this change with incomplete-task warnings, followed by commit, squash and push of the task branch. The local Windows/Linux baseline is verified at commit `a3a2ad16904c59ea1dfbb6f1c541e5f1c72c3025` and digest `ddb6840d03561f2f9f52b748a7a90f5bacb988fa9661f27070ac64863f30cbf6` (133 inputs). Eight tasks have PASS evidence; tasks 3.2 and 4.3 remain incomplete.

This archive is not full operational merge-gate acceptance or an approved protection/host deferral. D4, the policy's `require_protection: true`, and the missing activation/protection proof remain unchanged. The repository readiness guard still returns failure; its result is preserved rather than relabeled PASS. The original run records remain bound to the tested commit, not the new squash SHA. The administrative archive does not itself authorize the sibling implementations.

### D1. One Python 3 entrypoint, not duplicated shell workflows

Add `scripts/verify-workspace.py`, callable by Python 3 on Windows and Linux/macOS. Only the standard library is used. CI administrators provision Python 3 and the native Rust toolchain; documentation uses `python3` on Unix and `python`/`py -3` on Windows. No automatic provisioning or provider API call is performed by the script.

The entrypoint runs argument arrays, never shell strings: `cargo fmt --check`; `cargo clippy --workspace --all-targets -- -D warnings`; `cargo test --workspace --no-fail-fast -- --nocapture`; `cargo doc --workspace --no-deps --document-private-items` with `RUSTDOCFLAGS=-D warnings` and `CARGO_ENCODED_RUSTDOCFLAGS` removed from the doc child's environment. Windows also executes the D3 `console-list` discovery command between clippy and workspace tests. Windows mode requires a native Windows process and sets `HAND_REQUIRE_CONSOLE=1` for the test child, overriding a weaker inherited setting. `--require-windows` on a non-Windows host fails, rather than collecting cross-target evidence.

Each command has a finite watchdog (default 20 minutes) and the run has a total 60-minute budget. Its effective budget is the smaller of the command limit and the remaining total; reserve bounded cleanup/finalization time within that budget. Exhausting the total records remaining commands as `not_run` and fails the run; the four gate commands (plus Windows `console-list`) are attempted in the specified order, not promised independent 20-minute allowances. Discovery uses the same clipped command/remaining-total budget; failed, timed-out or not-run discovery fails the Windows run. Process creation, wait, capture and failure-record writing use the remaining budget; a command never waits for a log-reader join after its watchdog expires. Persist stdout and stderr directly to separate command files rather than piping them into a reader that can hang. On timeout return failure, perform bounded cleanup of the launched command tree, and preserve the record. A runner-level timeout and disposable-worker cleanup are required external safeguards, not proof supplied by this script. Tests cover clipping, total exhaustion including Windows discovery, timeout and interruption; successful Windows runs contain successful discovery and all four successful gates.

Alternative: paired PowerShell/sh scripts duplicate policy; Cargo alias alone cannot produce structured outcome/evidence validation; an xtask adds a workspace/bootstrap dependency. The single script is auditable regardless of the eventual internal provider.

### D2. Shared probe and fail-closed policy

Extract pure test-only policy into `crates/hand/tests/common/console_policy.rs` and exercise it on every host through `console_policy.rs`. Every console behavior case calls the same shared probe; no test depends on another test's order. Cache the result within the Windows test process if safe.

The independent cmd console client must exit zero and render its marker before capability is supported. ConPTY creation failures, process-creation failures, missing output, unexpected status (including access violation), and timeouts are failures unless a specific independently demonstrated environment limitation has been approved. **The initial runtime unsupported allowlist is empty.** No generic NTSTATUS or "old Windows" heuristic is allowed. There is no scope to dynamically import missing ConPTY exports; the existing platform floor remains.

A future supported limitation requires named evidence and a spec/design ruling before the allowlist changes. Pure policy tests assert the actual runtime allowlist has zero reason IDs, and separately inject a synthetic recognized limitation to verify required mode rejects it; those fixtures are not runtime capability evidence. Outside required mode only such an established limitation can skip, with a stable reason record. Removing `refused_client` must not replace it with another early-exit window.

Resolve cmd through the platform's system-directory location rather than assuming Windows is installed at `C:\\Windows`. ConPTY resources must be released on probe failures even before the full Console object is constructed. All tested hand process crashes remain failures regardless of probe outcome.

### D3. Execution markers and a versioned run record

Write `run.json` outside the worktree. The version-1 JSON contract is shared by the producer and checker; JSON object keys must be unique, unknown versions/kinds and missing or wrong-typed required fields fail closed. A referenced artifact is `{path: string, sha256: 64-lowercase-hex string}`; paths resolve relative to the referring JSON. Command logs must remain inside the run directory, without traversal or symlink escape. Other evidence references may address sibling evidence directories. Required run members are:

| Member | Version-1 meaning |
| --- | --- |
| `format_version`, `kind` | Integer `1`, string `workspace-run`. |
| `base_commit` | Full 40-lowercase-hex Git HEAD SHA. |
| `input_digest_start`, `input_digest_end` | 64-lowercase-hex SHA-256 values; both must match current implementation inputs. |
| `host` | Object with nonempty `os` (`windows`, `linux`, `macos`), `machine`, `os_build`, `native_target`, `rustc_version`, `cargo_version`, `python_version`; gather build/toolchain values from the actual host, not an environment assertion. |
| `started_at`, `finished_at` | UTC RFC3339 timestamps; end must not precede start. |
| `budgets` | Positive finite `command_seconds` and `total_seconds`. |
| `settings` | Booleans `require_console`, `rustdoc_warnings_denied`, derived from the recorded child environment below; Windows entrypoint runs require the former, all successful runs require the latter. A summary boolean alone is not evidence. |
| `commands` | Array with exactly one entry for each gate ID `fmt`, `clippy`, `tests`, `doc`, in that order; Windows additionally records `console-list` before `tests`. Each entry has `id`, nonempty string-array `argv`, `env` (verification-controlled environment values, strings or null for removed variables), `outcome` (`success`, `failed`, `timeout`, `interrupted`, `not_run`), integer-or-null `exit_code`, nonnegative finite `elapsed_seconds`, and `stdout`/`stderr` artifact references (null only for `not_run`). `success` requires exit code 0; incomplete outcomes never satisfy a gate. The checker verifies gate argv and environment against D1, not just IDs/settings: doc has `RUSTDOCFLAGS: -D warnings` and `CARGO_ENCODED_RUSTDOCFLAGS: null`; Windows tests have `HAND_REQUIRE_CONSOLE: 1` as a string. Unit children inspect the effective overrides/removals, including weaker inherited settings. Unrelated inherited environment/secrets are not recorded. |
| `console` | Object with string arrays `discovered`, `started`, `completed` and an array `skipped` of `{case: string, reason: string}`. Linux/macOS use empty arrays; Windows arrays are checked against discovery output and test-stderr markers, not trusted as declarations. |
| `result` | `success` or `failure`; success requires complete successful gates, valid host/settings and console accounting. |

Implementation inputs are all current `crates/**` source and fixture files, Cargo/build manifests and lockfile, `.cargo/**`, `.gitattributes` and verification files under `scripts/**`, including untracked in-scope inputs and the required-host policy in D5. Include all `openspec/fixtures/**` canonical wire/product fixture files and generators (including fixture-tree README files, before general documentation exclusions): workspace control-link and plugin-package tests consume these bytes. When present, `crates/test-support/check_scope.py` and `crates/test-support/tools/tests/**` are also source inputs; lifecycle introduces them only after the gate baseline. These input categories classify the current existing files, not prerequisites that future changes must create before the gate can run. Hash sorted repository-relative paths and bytes using unambiguous length-prefixed path/content framing. Exclude only recognized OpenSpec planning artifacts: `.openspec.yaml`, `proposal.md`, `design.md`, `tasks.md` at a change root (including archived roots), and Markdown within that change's `specs/` tree. Every other file under `openspec/changes/**` is an input and must be hashed, including untracked source, auxiliary archived README files and `.gitkeep`; this specific inclusion takes precedence over all general exclusions below, including documentation, report/evidence output, Python caches and ignored build products. Within `openspec/changes/**`, only the explicitly recognized planning artifacts are excluded; a cache/build/report filename never hides a non-planning file. Discover the current input set from existing files; absent future support paths are not a gate-baseline error. If a discovered input vanishes before it can be hashed or is unreadable, fail verification. Additions/deletions between initial/final inventories change the digest and fail the run; the checker likewise rediscovers current inputs, so a changed or removed non-planning file invalidates prior evidence rather than escaping the digest. Producer/checker share this classification and test that an untracked source file there is hashed and changing it invalidates prior evidence, while checkbox edits do not. Outside `openspec/changes/**` and the explicitly included `openspec/fixtures/**` tree, exclude other documentation, report/evidence output, Python caches and ignored build products; never exclude source merely because it is untracked. Record initial/final digests and fail if they differ. Base commit alone never authenticates a dirty-worktree run. The digest hashes executed worktree bytes, not a Git-object or newline-normalized substitute. Pin `.gitattributes`, `Cargo.lock` and `.gitkeep` inputs to LF in `.gitattributes`, in addition to the existing source/fixture rules, so native Windows and Linux checkouts of a frozen snapshot agree. Hosts may use their own native toolchain versions meeting the repository floor, recording the actual versions. Linux verification uses a short temporary base such as `TMPDIR=/tmp` to keep test Unix-socket paths within the platform limit; it does not weaken the socket-limit contract.

Every discovered `windows_console` case emits one started marker on stderr before its probe/assertions, then exactly one terminal marker. The exact version-1 grammar is a standalone UTF-8 line (accept LF or CRLF line endings):

```text
HAND_TEST_CONSOLE_V1\t<case>\tSTARTED
HAND_TEST_CONSOLE_V1\t<case>\tCOMPLETED
HAND_TEST_CONSOLE_V1\t<case>\tSKIPPED\t<reason>
```

Here `\t` denotes a literal tab. Case names match `[A-Za-z_][A-Za-z0-9_:]*` and exactly the native libtest `--list` name; reason IDs match `[a-z0-9][a-z0-9._-]*` and refer to approved limitations in D2. There is no escaping and no runtime reason ID is initially allowlisted. Markers with the prefix but malformed fields, duplicate events, unknown cases or conflicting terminal events fail validation. A completed marker appears only after all behavior assertions. Discover cases with `cargo test -p hand --test windows_console -- --list`, preserving its output as `console-list` evidence. Zero cases, missing completion, failed test process or any required skip fails evidence validation. `--nocapture` preserves markers but is not itself coverage proof. Do not classify product-hook skips or unrelated platform gating as console skips.

`scripts/check-test-evidence.py` validates schema, current digest, actual hashed logs and discovery/marker correspondence. It also rejects any `HAND_TEST_CLEANUP_FAILURE` occurrence in workspace-command logs, even when libtest otherwise reports success. Python/Rust compatibility fixtures assert the exact marker grammar and malformed/duplicate rejection. Synthetic fixtures cover every rejection case and are never submitted as native evidence. This is an integrity/audit check, not cryptographic attestation or proof of service-side protection.

### D4. Operational activation is a tracked external dependency

The human/repository administrator identifies the source service, creates or identifies a native Windows runner and wires the documented command into its job. Record source project, target branch, required status context, job/run URL, runner identity, protected-rule capture and owner confirmation. The job must run for each candidate and cannot allow a failed/absent result to merge. A negative-control failed check on a disposable candidate demonstrates that protection actually blocks acceptance; do not alter the user's branch or submit one without owner authorization.

The activation JSON has `format_version: 1`, `kind: gate-activation`, nonempty `source_project`, `target_branch`, `status_context`, `job_url`, `run_url`, `runner_identity`, and `run_record` (a D3 artifact reference). It also requires positive finite `job_timeout_seconds` and `worker_cleanup_timeout_seconds`, nonempty `worker_disposal` describing disposal on success/failure/timeout/interruption, and hashed proof references `job_configuration`, `protection`, `worker_cleanup`, `owner_confirmation`. `owner` is `{name: nonempty string, role: nonempty string}` naming the approving repository/CI administrator; the `owner_confirmation` artifact must corroborate that identity/role. `negative_control` is `{candidate: nonempty string, failed_run_url: nonempty string, blocked_acceptance: <artifact reference>}`. Its candidate is the source service's disposable candidate identifier, not necessarily the passing run's candidate. The checker validates these shapes, referenced hashes and the passing `run_record`'s HEAD/input-digest correspondence; independent reviewers, not a provider API or self-declared JSON, verify that both run URLs/negative-control proof identify the same job/project/branch/status context and that the declared owner authorized the disposable candidate. Job configuration proves the timeout, cleanup proof covers the disposable worker lifecycle, and protection/negative-control proof identify the same project/branch/status context; the linked native run must identify this candidate's base SHA/digest. These are required members, not optional narrative.

Under `--require-protection` the checker requires all fields, proof artifacts and record correspondence, including timeout/worker disposal evidence. Gate 2/3 reviewers independently verify the service captures and owner confirmation, including safeguards; self-authored JSON is not service enforcement or approval. No access exists in this session, so operational tasks remain unchecked and Gate 3 blocked until actual evidence is delivered. They cannot be deferred while claiming this change completed.

### D5. Repository readiness guard, not a patched archive command

Add archive-readiness mode to the evidence checker. Its authoritative required-host policy is repository input `scripts/required-hosts.json`, implemented by this change, not a host list declared by the external manifest. Policy version 1 has `format_version: 1`, `kind: verification-policy`, and `changes`, mapping exact change names to `{hosts, require_protection}`. `hosts` maps required OS names to `{allow_deferral: boolean, require_console: boolean}`. Unknown changes, malformed policy, missing/extra manifest hosts and policy mismatches fail closed; policy edits need spec/coordinator review, never an evidence-side override. Register these exact initial policies:

| Change | Required hosts | Deferrable hosts | Required console | Required activation |
| --- | --- | --- | --- | --- |
| `require-native-windows-test-gate` | windows, linux | none | windows | yes |
| `bound-integration-test-process-lifecycle` | windows, linux, macos | none | windows | no new activation (the established merge gate still applies) |
| `cover-download-on-windows` | windows, linux, macos | none | windows | no new activation (the established merge gate still applies) |

The external manifest has `format_version: 1`, `kind: change-verification`, exact `change`, `base_commit`, `input_digest`, `hosts` and `activation` (artifact reference, null only when policy does not require one). Each `hosts` entry is either `{status: executed, record: <artifact reference>}` or `{status: deferred, scope, reason, impact, owner, completion_condition, design, approval}`. All listed deferral strings must be nonempty; `design` contains repository-relative `path`, exact `heading` and `sha256` matching the current design section's file; `approval` contains the approving human's `name`, `role` and a hashed `proof` reference. The approver must be the requesting human or responsible repository owner, and independent reviewers must confirm the actual instruction/proof, not merely the manifest assertion. The design must record all deferral fields and approval. Only a registered `allow_deferral: true` host admits this path; its result is visibly `Not verified`, never PASS for an execution task. All three initial policies prohibit deferral of their required hosts. The gate requires Windows and Linux; lifecycle and download require Windows, Linux and macOS. The gate's manifest contains exactly Windows and Linux entries: an omitted required host or an extra host entry fails validation. macOS evidence may be retained separately, but is neither required nor represented as a deferral in this gate's manifest. Mandatory Windows/protection cannot be waived for full operational readiness. Future permitted-policy tests use isolated synthetic repositories, not altered production policy.

Validate manifest identity against the current change, repository HEAD and D3 input digest, then every required host record against its real OS, digest, logs and required-console policy; validate activation under D4 when required. Reject an omitted host even if all submitted records pass. Wire this explicit command into AGENTS/testing instructions as mandatory pre-archive review. The repository guard does not patch/intercept upstream `openspec archive`, does not itself prove merge protection, and rewrites no historical archive.

### D6. Sequencing and acceptance

Plan all three changes now, but implement the complete gate change first, then lifecycle, then download. The gate's command/job watchdogs make its own baseline finite without requiring lifecycle code; a hung baseline fails and blocks acceptance, never silently advances to another change. A failure outside the active change's boundary is escalated to the human for a revised order/scope. No prerequisite implementation is paused with unaccepted edits while a second coder starts.

| Shared input | Serialized ownership |
| --- | --- |
| `crates/hand/tests/windows_console.rs` | Gate owns probe/policy/markers first; lifecycle later migrates only bounded-child/checked-cleanup calls and preserves those assertions/markers; download does not edit it. |
| `crates/hand/tests/common/console_policy.rs`, all-host policy test | Gate owns pure policy; lifecycle/download reuse it without changing capability rules. |
| `crates/hand/tests/common/mod.rs`, other raw-child callers | Lifecycle owns bounded APIs/caller migration after gate acceptance; download consumes them, escalating any needed API change. |
| `crates/test-support/**` | Lifecycle introduces process ownership, fixture modules and scope tooling; download later changes only `build.rs`, `fixtures/download_fake_programmer.rs`, `src/fixtures/download_fake_programmer.rs` and `src/fixtures/mod.rs`. Ownership modules, scope tooling/tests and Cargo metadata are excluded from download. |
| `crates/hand/tests/cli_shape.rs`, `device_setup.rs`, `plugin_check.rs`; `crates/daemon/tests/serve_control.rs` | Gate owns the human-authorized Windows test-only portability fixes: preserve assertions and JSON/path semantics, add no skips, change no production code. A production-behavior fix requires renewed human direction. |
| `doc/testing.md` | Gate creates tooling/console/readiness sections; lifecycle then adds harness/runner prerequisites; download then creates the product-plugin requirement-to-test matrix. |
| Workspace/dev metadata and unsafe-site documentation | Lifecycle owns the new dev crate/approved test-only allowance; download only extends its fixture build. |

Only one coder/change writes code at a time, including its fix/review rounds. 'Implementation in flight' means unaccepted implementation changes relative to the approved baseline, not a queued planning-only directory. Planning directories may coexist at Gate 1, but Gate 3 still requires git status to show only the current change's files: obtain explicit human baseline/commit/archive instructions as needed; do not hide status entries or perform automatic git writes. Finish Gate 2/3 and wait for human disposition before moving to the next implementation.

Every later change modifying hashed inputs reruns native workspace evidence for its new candidate before its own readiness check. Earlier records remain historical proof of earlier snapshots, never proof of the new one. Native-run tasks remain first-class non-deferrable checkboxes. Gate 2 code review and verification share an exact snapshot; Gate 3 cannot pass while another implementation is in flight or required evidence is absent. Human Gate 3 delegation changes who judges, not these criteria.

## Risks / Trade-offs

- Unknown provider/runner access -> retain tracked external activation tasks; do not invent provider files or claim a protected job.
- Markers/logs are untrusted audit data -> validate correspondence and snapshot digests; require owner-reviewed service proof separately.
- Test hangs before lifecycle hardening -> bounded command/job watchdogs fail the gate baseline; an out-of-boundary fix or reordering requires human direction, not concurrent lifecycle implementation.
- Fixed 200 ms console settling remains a timing assumption -> report native failures with complete output; do not convert them into skips or silently extend budgets.
- Upstream archive can bypass a repository rule -> call this a repository readiness guard, not a CLI enforcement feature; reviewers run it explicitly.
- Python 3 is new developer tooling -> document/preflight it on both host families, without adding product dependencies.

## Migration Plan

Implement console policy, tooling/readiness and the actual required job; collect native Windows/Linux evidence and complete this change's independent review before lifecycle starts. After human disposition of that snapshot, lifecycle and then download each collect fresh native records for their own inputs. Only records matching the currently reviewed implementation satisfy its readiness. A code rollback does not preserve evidence for reverted inputs: rerun the gate. No service mutation, archive, commit or push occurs without the required owner/user action.
