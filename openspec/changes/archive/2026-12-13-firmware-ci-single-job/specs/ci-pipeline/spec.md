# ci-pipeline Delta

## MODIFIED Requirements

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
