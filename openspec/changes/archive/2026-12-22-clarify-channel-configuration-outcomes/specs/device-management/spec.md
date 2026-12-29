# Spec Delta

## ADDED Requirements

### Requirement: Setup success confirms the package, not live board carriers

A successful `device setup` SHALL mean the package was written and verified, not
that new board-carrier channels are usable. Its output and user documentation
SHALL state that adding or changing a board carrier requires a board restart.
Guidance SHALL use stderr, preserving the existing four-field stdout result and
its success/failure contract.

#### Scenario: A confirmed publish still needs a board restart

- **WHEN** setup successfully writes and verifies a package that adds or changes a board carrier
- **THEN** the command exits `0`, reports the confirmed package, and explains on stderr that the board must restart for the carrier change to take effect, without claiming the channel is already usable

#### Scenario: JSON output retains its shape

- **WHEN** the same successful setup runs with `--json`
- **THEN** stdout is still exactly one object with `dut`, `hw_id`, `path` and integer `size`, and publication/restart guidance appears on stderr rather than as a new result field or extra stdout text

#### Scenario: The user documentation separates publication from usability

- **WHEN** a user follows the documented setup procedure to add or change a board carrier
- **THEN** the procedure explains that setup verifies the package, a board restart is required, and a carrier the firmware refuses after that restart is not a usable channel
