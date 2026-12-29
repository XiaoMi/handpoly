# Proposal

## Why

The latest platform refactors have no auditable native Windows execution evidence, and the console suite currently turns early child crashes into successful tests. A compile-only target check or a hidden runtime skip cannot protect Windows users from regressions.

## What Changes

- Add one provider-neutral workspace verification entrypoint and versioned evidence validation, with native Windows console coverage mandatory in the required check.
- Replace high-bit child-status skips with a shared independent console capability probe; unknown failures, crashes and timeouts fail closed.
- Require an actual native Windows run for the reviewed snapshot and auditable service-side required-check protection; scripts and documentation alone do not complete the change.
- Add a repository archive-readiness check with an authoritative required-host policy, separate from submitted evidence. This gate change requires executed native Windows and Linux checks; macOS verification is outside this change's acceptance scope. The lifecycle and download changes retain their required Windows, Linux and macOS checks. No required host in these initial policies admits deferral; only future explicitly permitted non-mandatory checks admit approved deferrals. Missing evidence blocks readiness; no OpenSpec CLI patch or automatic archive is included.
- Record the existing CI/release claims as unverified until the operational evidence exists; do not invent a GitHub/GitLab workflow for an unidentified provider.

## Capabilities

### New Capabilities

- `test-verification`: Developer-facing verification outcomes, mandatory console execution, snapshot-bound host evidence, and archive-readiness decisions.

### Modified Capabilities

None. Existing product contracts, Windows floor, IPC and release targets remain unchanged.

## Impact

Test-only console policy and `crates/hand/tests/windows_console.rs`; provider-neutral Python 3 verification/evidence tooling under `scripts/`; `doc/testing.md`, `README.md`, `doc/design.md`, and the repository's `AGENTS.md` verification instructions. Python 3 is a developer/runner prerequisite, not a product dependency. External CI administrators supply the native runner, job integration and protection evidence; their absence is a completion blocker, not an implicit deferral.

Excluding macOS from this gate change's acceptance scope does not remove product support or release targets for macOS, remove generic macOS verification/evidence tooling, or claim that macOS verification has passed.

The sibling lifecycle change owns per-command/cleanup deadlines; the sibling download change owns programmer coverage. Windows device-setup board-success/local-write-failure E2E and hardware bench validation are out-of-scope coverage follow-ups, not waivers of required host verification. No commit, push, archive, release-pipeline overhaul or production console change is included.
