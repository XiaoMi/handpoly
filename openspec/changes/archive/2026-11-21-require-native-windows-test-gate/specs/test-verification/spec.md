# Test Verification Spec Delta

## Purpose

Makes developer and CI verification results distinguish actual native execution from compile-only checks, skipped behavior and missing evidence, so a successful check means the reviewed implementation was exercised.

## ADDED Requirements

### Requirement: Native Windows execution is a required check

The merge gate SHALL require a successful native Windows workspace verification for the candidate implementation. A cross-target compilation, a local hook, a documented job, or a workflow definition without execution and service-side required-check protection SHALL NOT satisfy this gate.

#### Scenario: An operational required check succeeds

- **WHEN** the candidate implementation passes native Windows verification in the configured required job
- **THEN** its run record identifies the candidate, and its activation record links that run to the configured job and service-side protection evidence for the same required check on the target branch

#### Scenario: Only cross-target linting exists

- **WHEN** Windows-target clippy passes on Linux but no native Windows run exists
- **THEN** native Windows verification remains not verified and merge-gate acceptance fails

### Requirement: Verification executes the workspace gates

The verification entrypoint SHALL execute fmt checking, workspace all-target clippy, workspace tests and workspace no-dependency documentation including private items. It SHALL preserve each command's output and exit status, and return nonzero for any failed, timed-out, incomplete or interrupted command.

#### Scenario: A workspace command fails

- **WHEN** a verification command exits nonzero or fails to complete
- **THEN** the entrypoint reports that command's outcome and cannot return a successful verification result

#### Scenario: The documentation gate runs

- **WHEN** verification completes successfully
- **THEN** its record includes successful documentation generation with private items, as well as lint and test results

### Requirement: Console capability is independent of the application

Console behavior tests SHALL use an independent capability probe rather than infer unsupported capability from the application under test. A working probe SHALL require a successfully started console client with correct output. Probe crashes, unexpected nonzero exits, timeouts and unidentified errors SHALL fail verification.

#### Scenario: The probe works and the application crashes

- **WHEN** the independent probe works but the application exits early with an access-violation status
- **THEN** the console behavior test fails rather than reporting an unsupported environment or returning normally

#### Scenario: The probe itself crashes

- **WHEN** the independent probe crashes or times out
- **THEN** the result is a verification failure, not permission to skip the application assertions

### Requirement: Unsupported console environments require explicit identification

A non-required run SHALL skip console behavior only for a specifically identified and independently established environment limitation. A generic high-bit exit status SHALL NOT identify one. Each accepted limitation SHALL have a named reason and supporting evidence; unknown failures SHALL fail closed.

#### Scenario: No limitation is established

- **WHEN** a console client exits with a high-bit status and no independently established limitation applies
- **THEN** the test fails even if console coverage was not explicitly required

### Requirement: Required console coverage cannot be skipped

Required native Windows verification SHALL require console behavior assertions to execute. A recognized unsupported environment, a skipped console behavior case or a console test process that never starts SHALL fail the required check.

#### Scenario: A runner cannot exercise the console

- **WHEN** the required Windows runner encounters a recognized unsupported environment
- **THEN** it fails with the identified reason instead of publishing a successful check

### Requirement: Evidence identifies the implementation and host

A run record SHALL identify its base commit, implementation-input digest, native host and OS build, Rust and Cargo versions, commands, exit statuses and output artifacts. An evidence consumer SHALL reject a record whose implementation inputs differ from the reviewed candidate. Compile-only evidence SHALL remain distinct from execution evidence.

#### Scenario: The worktree changed after the run

- **WHEN** a source, fixture or build-configuration input changes after verification
- **THEN** the prior record does not satisfy verification of the new candidate

### Requirement: Evidence accounts for executed and skipped console behavior

Native Windows run evidence SHALL identify the discovered console behavior cases and the executed or skipped outcome of each. Missing cases or silent successful returns without behavior execution SHALL NOT count as coverage. Passing-test output capture SHALL NOT hide skipped coverage from the evidence consumer.

#### Scenario: A case silently returns

- **WHEN** the test process reports success but supplies no behavior-execution outcome for a required console case
- **THEN** evidence validation fails rather than treating libtest success as coverage

### Requirement: Archive readiness requires evidence or approved deferral

Archive-readiness checking SHALL derive required hosts and deferral permissions from repository policy, not the submitted manifest, and reject required verification lacking matching evidence or a permitted approved deferral. A deferral SHALL NOT override a non-deferrable host, mandatory native Windows check or required-check protection.

#### Scenario: Human-owned verification has no evidence

- **WHEN** a change names a required host check but has neither matching evidence nor an allowed approved deferral
- **THEN** archive readiness fails even if implementation tasks are marked complete

#### Scenario: A manifest omits a required host

- **WHEN** a submitted manifest for the gate change lists only passing Windows evidence while repository policy also requires Linux
- **THEN** archive readiness fails for the missing Linux record even if the submitted Windows record passes

### Requirement: Deferral approval is externally confirmed

A permitted deferral SHALL remain visibly not verified and record its scope, reason, impact, owner, completion condition and explicit approval in the design. Approval SHALL come from the requesting human or responsible repository owner and be confirmed against the actual instruction or proof by independent reviewers.

#### Scenario: An approved non-mandatory check is deferred

- **WHEN** a non-mandatory check has a complete explicitly approved deferral permitted by repository policy
- **THEN** readiness reports that check as not verified with its reason, never as passed

### Requirement: Assurance changes require their declared native hosts

The gate assurance change SHALL require executed native Windows and Linux evidence, with no host-deferral path. macOS verification SHALL NOT be an acceptance prerequisite for the gate change. The lifecycle and download assurance changes SHALL each retain executed native Windows, Linux and macOS evidence, with no host-deferral path. This distinction SHALL NOT remove product macOS support or imply successful macOS verification.

#### Scenario: Gate readiness has no macOS record

- **WHEN** the gate change has passing Windows and Linux records for the reviewed snapshot and valid required activation/protection evidence, with no macOS record
- **THEN** the absence of macOS evidence does not block this gate change's readiness

#### Scenario: Gate readiness has no Linux record

- **WHEN** the gate change has passing Windows evidence but no native Linux record
- **THEN** archive readiness fails for the missing required Linux record

#### Scenario: macOS is unavailable during lifecycle verification

- **WHEN** the lifecycle change has passing Windows and Linux records but no native macOS record
- **THEN** its macOS task remains incomplete and archive readiness fails regardless of a submitted approval to defer it
