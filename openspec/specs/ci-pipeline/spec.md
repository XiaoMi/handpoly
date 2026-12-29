# ci-pipeline Specification

## Purpose

Scope the GitHub Actions pipelines to the half whose inputs changed, so CI time tracks what changed, while a change set that cannot be computed fails open and runs everything rather than silently skipping verification.

## Requirements

### Requirement: The host workflow is scoped to host inputs

The GitHub Actions host workflow SHALL run on pull requests to main and on pushes to main only when the changed files intersect `host/**`, the repository-root `Cargo.toml` and `Cargo.lock` manifests, or the workflow file itself. When it runs it SHALL execute the full host gate matrix (format check, all-target clippy with warnings denied, workspace tests, private-item documentation) on native Windows and Linux.

#### Scenario: A host-only change runs the gates

- **WHEN** a pull request to main or a push to main changes only files under `host/` or the root Cargo manifests
- **THEN** the host workflow runs its full gate matrix on native Windows and Linux, and the firmware workflow does not run

#### Scenario: A firmware-only change skips the host workflow

- **WHEN** a pull request to main or a push to main changes only files under `firmware/`
- **THEN** the host workflow does not run

#### Scenario: The host workflow revalidates itself

- **WHEN** the host workflow file changes
- **THEN** the host workflow runs its full gate matrix

### Requirement: The firmware workflow is scoped to firmware inputs
The GitHub Actions firmware workflow SHALL run on pull requests to main and on
pushes to main only when the changed files intersect `firmware/**`, which
includes the pinned submodule pointers under `firmware/lib/`, or the workflow
file itself.

#### Scenario: A firmware-only change compiles the firmware

- **WHEN** a pull request to main or a push to main changes only files under `firmware/`
- **THEN** the firmware workflow configures and compiles every board under `firmware/boards/`, and the host workflow does not run

#### Scenario: A host-only change skips the firmware workflow

- **WHEN** a pull request to main or a push to main changes only files under `host/` or the root Cargo manifests
- **THEN** the firmware workflow does not run

#### Scenario: The firmware workflow revalidates itself

- **WHEN** the firmware workflow file changes
- **THEN** the firmware workflow compiles every board under `firmware/boards/`

### Requirement: The firmware workflow verifies every repository board
When it runs, the firmware workflow SHALL discover, configure, and compile
every repository-owned board under `firmware/boards/` from a clean checkout in
a single `firmware` job, failing if no complete board definition is found, and
SHALL report every board's build outcome before failing.

#### Scenario: An incomplete board directory fails discovery

- **WHEN** a directory under `firmware/boards/` lacks `<board>.h`, `board_config.h`, or `board_ctrl.c`, or no board directory exists
- **THEN** the firmware job fails naming the incomplete or missing board directory

#### Scenario: Adding a new board directory joins CI automatically

- **WHEN** a new complete board directory `firmware/boards/<board>/` is added to the repository
- **THEN** the firmware job discovers `<board>` and compiles it without editing `.github/workflows/firmware.yml`

#### Scenario: A board build failure does not hide other boards

- **WHEN** one discovered board fails to configure or compile
- **THEN** the firmware job still builds every remaining board and reports each board's outcome before failing

### Requirement: Changes outside both path sets trigger no workflow

Changed files that intersect neither workflow's path set SHALL trigger neither workflow on pull requests to main or pushes to main. This explicitly includes repository documentation, the license, `openspec/` files and `.gitmodules`.

#### Scenario: An openspec-only change runs no CI

- **WHEN** a push to main changes only files under `openspec/`
- **THEN** neither workflow runs

#### Scenario: A documentation-only change runs no CI

- **WHEN** a pull request to main changes only documentation or the license
- **THEN** neither workflow runs

### Requirement: A change to both halves runs both workflows

A pull request to main or a push to main whose changed files intersect both the host path set and the firmware path set SHALL trigger both workflows.

#### Scenario: Both halves change together

- **WHEN** the changed files include files under `host/` and files under `firmware/`
- **THEN** both workflows run

### Requirement: Unresolvable change sets fail open

When a trigger's changed-file comparison cannot be computed — for example a force push to main removes or rewrites the revision the push event refers to — both workflows SHALL run as if their path sets matched. Skipping a workflow SHALL follow only from a computed comparison, never from a failed or absent one.

#### Scenario: A force push to main

- **WHEN** a force push to main removes or rewrites the previous revision the push event refers to
- **THEN** both workflows run
