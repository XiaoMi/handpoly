# Test Verification Spec Delta

## MODIFIED Requirements

### Requirement: Native Windows execution is a required check

A protected merge gate SHALL require successful native Windows workspace verification for the candidate and actual service-side required-check protection. Cross-target compilation or local Cargo success SHALL NOT establish an operational protected gate. Local lifecycle acceptance SHALL NOT require CI activation or a machine-readable activation record.

#### Scenario: An operational required check succeeds

- **WHEN** the candidate passes the native Windows required job and the service enforces that check on the target branch
- **THEN** the protected-gate claim is supported by the actual job and protection, without requiring the removed activation-record protocol

#### Scenario: Only cross-target linting exists

- **WHEN** Windows-target clippy passes on Linux but no native Windows run exists
- **THEN** native Windows verification remains not verified and the required native check is incomplete

#### Scenario: Local checks pass without CI protection

- **WHEN** the required local Cargo checks pass but no service-side required check is established
- **THEN** local lifecycle acceptance can proceed without claiming protected-merge enforcement

### Requirement: Verification executes the workspace gates

Verification SHALL run fmt checking, workspace all-target clippy, workspace tests and no-dependency documentation including private items directly through Cargo. Failed, interrupted or incomplete checks SHALL NOT count as passed. No auxiliary scripting runtime, custom runner or evidence service SHALL be required; a workspace-wide watchdog SHALL NOT be implied.

#### Scenario: A workspace command fails

- **WHEN** a Cargo verification command exits nonzero or does not complete
- **THEN** that check is reported as failed or incomplete rather than successful verification

#### Scenario: The documentation gate runs

- **WHEN** workspace verification is reported as complete
- **THEN** successful documentation generation with private items is included alongside fmt, clippy and tests

#### Scenario: A test helper is adapted to current clippy

- **WHEN** the daemon test disconnect classifier is simplified for current native-host clippy
- **THEN** `ConnectionReset` and `BrokenPipe` still count as disconnects on every host, Windows raw errors 109, 232 and 233 still count as named-pipe disconnects, and unrelated errors are not swallowed; Rust classification regressions and required workspace checks run on native Windows and Linux

#### Scenario: Only the native toolchain and OS facilities are available

- **WHEN** a developer has the native Rust toolchain and documented OS prerequisites but no Python runtime or external evidence directory
- **THEN** the developer can execute the required Cargo checks without a wrapper or manifest

### Requirement: Console capability is independent of the application

Windows console tests SHALL check that a console client can start and render expected output independently of the application under test. Console creation failure, missing output, unexpected status or timeout SHALL fail the Rust test. Application crashes and incorrect interaction SHALL fail rather than be classified as an unsupported environment.

#### Scenario: The probe works and the application crashes

- **WHEN** the independent console check works but the application exits early with an access-violation status
- **THEN** the console behavior test fails rather than skipping the application assertions

#### Scenario: The probe itself crashes

- **WHEN** the independent console check crashes or times out
- **THEN** the Rust test fails, without a limitation allowlist or external evidence parser

### Requirement: Required console coverage cannot be skipped

Native Windows console tests SHALL execute their interaction assertions unconditionally, without an environment-controlled strict mode. Unsupported console creation, crashes, timeouts and unmet behavior assertions SHALL fail the Rust test; silent early returns SHALL NOT count as coverage. No console marker protocol SHALL be required for acceptance.

#### Scenario: A runner cannot exercise the console

- **WHEN** a native Windows test cannot create or run its console client
- **THEN** the test fails with the underlying error rather than skipping

#### Scenario: Cargo runs without a console-mode variable

- **WHEN** a developer runs the Windows console test directly through Cargo without setting any console strictness variable
- **THEN** the same creation and interaction assertions execute, and failures remain ordinary Rust test failures

### Requirement: Deferral approval is externally confirmed

An explicitly permitted deferral SHALL be approved by the requesting human or responsible repository owner and described in ordinary planning text. A deferred check SHALL remain not verified. Approval SHALL NOT replace a mandatory native-host check, and no fixed evidence schema or mandatory independent-review report SHALL be required to express approval.

#### Scenario: An approved non-mandatory check is deferred

- **WHEN** the human approves deferral of a check whose scope permits it
- **THEN** its reason and remaining work are described as not verified, never as passed

### Requirement: Assurance changes require their declared native hosts

Gate and lifecycle assurance SHALL require native Windows/Linux checks; macOS execution SHALL be supplementary. Lifecycle acceptance SHALL be local without CI protection or activation prerequisites. Download SHALL retain native Windows/Linux/macOS checks. Required hosts SHALL NOT be deferred or replaced by target compilation. Host scope SHALL be declared in specs/tasks, not a JSON policy; product macOS support SHALL remain.

#### Scenario: Gate readiness has no macOS record

- **WHEN** the gate's required Windows/Linux checks and service-side protected-check requirements are satisfied but macOS was not run
- **THEN** missing supplementary macOS execution does not block that gate's acceptance and is not claimed as passed

#### Scenario: Gate readiness has no Linux record

- **WHEN** Windows checks pass but the gate's required native Linux checks were not run
- **THEN** the gate's native verification remains incomplete

#### Scenario: macOS is unavailable during lifecycle verification

- **WHEN** native Windows/Linux lifecycle checks pass but no native macOS run is available
- **THEN** local lifecycle acceptance is not blocked; supplementary macOS execution is reported as not verified and product support remains

#### Scenario: Lifecycle local acceptance has no activation record

- **WHEN** the required local Windows/Linux Cargo checks pass without an activation record or CI protection proof
- **THEN** no activation record or manifest is required for local lifecycle acceptance, and no operational protected gate is claimed

#### Scenario: Lifecycle readiness has no Linux record

- **WHEN** native Windows checks pass but required Linux checks were not run
- **THEN** lifecycle verification is incomplete; Windows-target linting or approval to defer Linux does not complete it

#### Scenario: Download readiness has no macOS record

- **WHEN** download checks pass on Windows/Linux but required native macOS checks were not run
- **THEN** download verification remains incomplete regardless of approval to defer macOS

## ADDED Requirements

### Requirement: Verification results describe actual execution

A verification summary SHALL identify the tested checkout, native host, commands and their results in ordinary text or normal command output. Missing checks SHALL remain not verified and compile-only checks SHALL be distinguished from execution. No digest-bound snapshot, log hash, machine-readable run record or external evidence directory SHALL be required.

#### Scenario: A developer reports completed verification

- **WHEN** a developer reports native workspace checks as completed
- **THEN** the report names the tested checkout, host, commands and outcomes without needing a prescribed report schema

#### Scenario: The tested code changes

- **WHEN** implementation inputs change after a reported run
- **THEN** that run is not described as execution of the new inputs; affected required checks are rerun without an automatic digest validator

### Requirement: Completion requires required native checks

Completion review SHALL check the declared native-host checks and ordinary Cargo results. Checked tasks alone SHALL NOT substitute for missing required execution. No archive-readiness script, host-policy JSON, verification manifest or mandatory Gate 2/3 report SHALL be required. Ordinary code review SHALL check assertion preservation and explicit cleanup; no automated log or scope integrity guarantee SHALL be implied.

#### Scenario: A required host was not tested

- **WHEN** implementation tasks are marked complete but a required native-host check has not executed
- **THEN** verification remains incomplete rather than being accepted from checkbox status alone

#### Scenario: Required checks and ordinary review are complete

- **WHEN** the required native Cargo checks pass and ordinary review finds the implementation consistent with its specs
- **THEN** local verification can be accepted without a machine-evidence manifest or special reviewer-report protocol

## REMOVED Requirements

### Requirement: Unsupported console environments require explicit identification

**Reason**: There is no non-required console mode or limitation-based skip path; all native Windows console failures fail their Rust test.

**Migration**: Remove the strictness environment switch, limitation allowlist and skip-policy-only tests. Retain tests for creation, output, status, timeout and interaction failures.

### Requirement: Evidence identifies the implementation and host

**Reason**: Digest-bound records and artifact hashing are not prerequisites for ordinary Cargo verification.

**Migration**: Report the tested checkout, host, commands and outcomes under Verification results describe actual execution; do not create a replacement evidence protocol.

### Requirement: Evidence accounts for executed and skipped console behavior

**Reason**: Console tests are unconditional Rust assertions rather than marker producers checked by an external consumer.

**Migration**: Remove console discovery/marker accounting and protocol-only fixtures; preserve the actual console interaction tests and direct test failures.

### Requirement: Archive readiness requires evidence or approved deferral

**Reason**: Completion is reviewed from required native checks and ordinary results, not a policy JSON and submitted manifest.

**Migration**: Remove the archive-readiness checker, manifest contract and required-host JSON. Use Completion requires required native checks, preserving mandatory host requirements and truthful not-verified reporting.
