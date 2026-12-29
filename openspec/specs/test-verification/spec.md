# test-verification Specification

## Purpose

Makes developer and CI verification results distinguish actual native execution from compile-only checks, skipped behavior and missing evidence, so a successful check means the reviewed implementation was exercised.

## Requirements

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

Verification SHALL run fmt checking, workspace all-target clippy, workspace tests and no-dependency documentation including private items directly through Cargo. Failed, interrupted or incomplete checks SHALL NOT count as passed. No custom runner or evidence service SHALL be required; a workspace-wide watchdog SHALL NOT be implied. Executing workspace tests requires only the Python 3 standard library for fixture generation; fmt, clippy, doc and normal builds require no Python.

#### Scenario: A workspace command fails

- **WHEN** a Cargo verification command exits nonzero or does not complete
- **THEN** that check is reported as failed or incomplete rather than successful verification

#### Scenario: The documentation gate runs

- **WHEN** workspace verification is reported as complete
- **THEN** successful documentation generation with private items is included alongside fmt, clippy and tests

#### Scenario: A test helper is adapted to current clippy

- **WHEN** the daemon test disconnect classifier is simplified for current native-host clippy
- **THEN** `ConnectionReset` and `BrokenPipe` still count as disconnects on every host, Windows raw errors 109, 232 and 233 still count as named-pipe disconnects, and unrelated errors are not swallowed; Rust classification regressions and required workspace checks run on native Windows and Linux

#### Scenario: Required checks run with documented prerequisites

- **WHEN** a developer has the native Rust toolchain, documented OS prerequisites and the Python 3 standard library, with no custom runner or external evidence directory
- **THEN** all required Cargo checks including workspace tests execute without a wrapper or manifest

#### Scenario: Only the native toolchain and OS facilities are available

- **WHEN** a developer has the native Rust toolchain and OS prerequisites but no Python 3 runtime
- **THEN** fmt checking, all-target clippy, documentation and normal builds still succeed, while tests that generate binary fixtures fail clearly rather than skip or pass silently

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

### Requirement: Ordered warm-sweep tests use explicit steps

Daemon integration tests asserting request-before-sweep ordering SHALL have an explicit step-driven warm-sweep mode. No background warm sweep SHALL run without a requested step. Each accepted step SHALL attempt exactly one sweep, in request order, through the same enumeration, cache-fill and warm-enqueue behavior as periodic warming. Test ordering SHALL NOT depend on finishing before a wall-clock tick.

#### Scenario: A read and first call precede every sweep

- **WHEN** a step-driven fixture reads the published package and calls its function before requesting any sweep
- **THEN** the read delivers no script and the call is the first delivery, regardless of how long fixture setup and those requests take within their test budgets

#### Scenario: Two steps follow the first delivery

- **WHEN** the first call has completed and the fixture requests two successive sweep steps
- **THEN** exactly two background sweep attempts run after that call, with no unsolicited sweep between or after them

### Requirement: Sweep acknowledgement describes scan completion

A requested sweep step SHALL be acknowledged only after its enumeration attempt and any resulting cache-fill and warm-enqueue decisions finish. An acknowledgement SHALL NOT claim completion of asynchronously queued board work. Tests asserting queued effects SHALL observe a subsequent completed turn on the same board session. An enumeration failure SHALL retain periodic best-effort behavior rather than being reported as successful enumeration.

#### Scenario: Enumeration has started but the scan has not finished

- **WHEN** a requested step is still enumerating, filling its package cache or deciding which warm-up to enqueue
- **THEN** the fixture has not received that step's completion acknowledgement; an enumeration counter alone does not establish completion

#### Scenario: A scan queued a warm-up

- **WHEN** a step is acknowledged after enqueuing a warm-up, and a subsequent call on the same board session completes
- **THEN** assertions can observe the earlier queued turn's effects before judging that call's injection result and total deliveries

#### Scenario: An enumeration attempt fails

- **WHEN** a requested sweep encounters an enumeration error
- **THEN** the attempt can finish and be acknowledged without a warm-up, but tests do not treat that acknowledgement as proof of a successful bench read or delivery

### Requirement: Injected sweep scheduling preserves warming semantics

Step-driven fixtures SHALL retain request-triggered warming and the configured cold-fill wait budget independently of sweep timing. Production periodic scheduling and existing injected entry-point behavior SHALL remain unchanged. A converted case SHALL retain its product assertions and checked shutdown; enabling steps SHALL NOT disable warming, alter session rules or substitute a fake warm-up for the shared operation.

#### Scenario: Later sweeps preserve a call's digest

- **WHEN** a call delivers the cached script, two acknowledged sweeps follow, and the next call on that session completes
- **THEN** the case still asserts one package read, exactly one script delivery and a second-call result of `injected: false`

#### Scenario: The fixture changes scheduling without disabling warming

- **WHEN** the fixture selects step-driven scheduling with a configured cold-fill wait budget
- **THEN** request-triggered warming remains enabled and cold requests retain that budget; production and existing periodic fixtures retain their original timing and request behavior

### Requirement: Sweep-step waits and lifetime are checked

Fixture waits for step submission, acknowledgement and subsequent observation SHALL use explicit finite budgets. A timeout or closed scheduling channel SHALL fail the attempted step rather than count as completed coverage. Dropping the step source SHALL end its driver without starting unsolicited work. Checked fixture shutdown SHALL release the step driver and pending acknowledgement resources; shutdown SHALL NOT acknowledge an unfinished scan as completed.

#### Scenario: A step cannot complete

- **WHEN** a requested step does not receive an acknowledgement within its fixture budget or the driver closes before completing it
- **THEN** the step fails with a diagnostic identifying the incomplete operation, rather than hanging or succeeding from a counter change

#### Scenario: The fixture stops while the driver waits for a step

- **WHEN** checked daemon shutdown runs with an idle step driver
- **THEN** the driver and scheduling resources are released without requiring an extra tick or hanging shutdown

#### Scenario: The step source closes

- **WHEN** the fixture drops its step source
- **THEN** the driver finishes after any already accepted work and starts no additional background sweep

### Requirement: Deterministic warm-sweep verification is native and aligned

Step-driven warm-sweep fixtures SHALL provide identical scheduling, acknowledgement and failure behavior on Windows and Linux/macOS. Acceptance of this test-assurance change SHALL require focused regressions and the existing workspace Cargo gates on native Windows and Linux. Native macOS execution SHALL be supplementary; missing execution SHALL remain not verified. Target compilation or a successful CI retry SHALL NOT replace required native checks.

#### Scenario: Only Linux was executed

- **WHEN** the step-driven regressions and workspace gates pass on Linux but no native Windows checks have run
- **THEN** verification of the change remains incomplete and Windows is reported as not verified

#### Scenario: Both required hosts were executed

- **WHEN** native Windows and Linux pass the focused regressions and workspace gates, but macOS has not run
- **THEN** local verification can be accepted after ordinary assertion and cleanup review, with supplementary macOS execution reported as not verified and product macOS support unchanged

### Requirement: Host tests generate binary fixtures at test runtime

Normal production `build.rs`, `cargo build`, `cargo clippy` and `cargo doc` SHALL NOT invoke a fixture generator, require Python or produce fixture files. Tests that consume binary fixtures SHALL generate them lazily at test runtime into a temporary directory through cross-platform Rust helpers, once per test process where practical, using Python 3; missing Python 3 SHALL fail the test clearly. No generated binary fixture SHALL be committed or written into the source tree.

#### Scenario: Build, clippy and doc need no Python

- **WHEN** `cargo build --workspace`, `cargo clippy --workspace --all-targets` and `cargo doc --workspace --no-deps --document-private-items` run with no Python interpreter available
- **THEN** they complete successfully without invoking a fixture generator or creating fixture files

#### Scenario: Tests generate lazily and reuse one generation per process

- **WHEN** the first fixture-consuming test in a test process requests a fixture and a second test in the same process requests the same fixture set
- **THEN** the generator runs once into a temporary directory, and both tests read the generated bytes from that directory

#### Scenario: Missing Python fails a fixture-consuming test

- **WHEN** a fixture-consuming test runs without a usable Python 3 interpreter
- **THEN** the test fails naming Python 3 rather than skipping or treating missing bytes as empty

#### Scenario: Fixture source directories stay binary-free during tests

- **WHEN** the host test suites run
- **THEN** their generated fixture bytes live only in temporary directories and the source fixture directories hold no generated `.bin` or `.pkg` files

### Requirement: Fixture generators use only the Python 3 standard library

Both `scripts/generate-control-link-fixtures.py` and
`scripts/generate-plugin-package-fixtures.py` SHALL run using only the Python 3
standard library, importing no third-party package such as `cbor2`. The
control-link generator SHALL encode the permitted CBOR subset itself while
preserving the pinned vector bytes.

#### Scenario: Both generators run in a stdlib-only environment

- **WHEN** each generator is run with Python 3 and no third-party packages installed
- **THEN** it generates and checks its fixtures successfully

#### Scenario: Generated bytes are unchanged

- **WHEN** each generator runs with the pinned values
- **THEN** its output matches the canonical control-link vectors and product package byte for byte
