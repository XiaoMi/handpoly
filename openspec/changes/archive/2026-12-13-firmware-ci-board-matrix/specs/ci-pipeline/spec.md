# Spec Delta

## MODIFIED Requirements

### Requirement: The firmware workflow is scoped to firmware inputs

The GitHub Actions firmware workflow SHALL run on pull requests to main and on pushes to main only when the changed files intersect `firmware/**`, which includes the pinned submodule pointers under `firmware/lib/`, or the workflow file itself. When it runs it SHALL execute the firmware board-control contract test suite and discover, configure, and compile every repository-owned board under `firmware/boards/` from a clean checkout, failing if no complete board definition is found, while exposing a stable `firmware` gate job summarizing all board builds.

#### Scenario: A firmware-only change compiles the firmware

- **WHEN** a pull request to main or a push to main changes only files under `firmware/`
- **THEN** the firmware workflow runs the board-control contract tests and configures and compiles every board under `firmware/boards/`, and the host workflow does not run

#### Scenario: A host-only change skips the firmware workflow

- **WHEN** a pull request to main or a push to main changes only files under `host/` or the root Cargo manifests
- **THEN** the firmware workflow does not run

#### Scenario: The firmware workflow revalidates itself

- **WHEN** the firmware workflow file changes
- **THEN** the firmware workflow runs the board-control contract tests and compiles every board under `firmware/boards/`

#### Scenario: Adding a new board directory joins CI automatically

- **WHEN** a new complete board directory `firmware/boards/<board>/` is added to the repository
- **THEN** the firmware workflow discovers `<board>`, runs its contract test, and compiles it in the build matrix without editing `.github/workflows/firmware.yml`
