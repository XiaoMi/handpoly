# Integration Test Runtime Spec Delta

## Purpose

Gives the CLI integration-test harness finite execution and cleanup behavior on Windows and Linux/macOS, so hung child processes cannot indefinitely block verification or be mistaken for expected command failures.

## ADDED Requirements

### Requirement: Command completion includes output capture

Every command executed by the shared CLI test harness SHALL have an explicit finite execution budget covering process wait and stdout/stderr capture. Expiry SHALL begin finite cleanup and report timeout. A child exiting while another process retains an output pipe SHALL NOT permit an unbounded wait or reader join.

#### Scenario: A command never exits

- **WHEN** a test command remains running beyond its execution budget
- **THEN** the harness begins bounded cleanup and returns a timeout outcome within the execution and cleanup budgets

#### Scenario: A descendant retains stdout

- **WHEN** the direct child exits but its descendant retains an inherited output pipe
- **THEN** capture expiry reports timeout rather than waiting indefinitely for EOF

### Requirement: Timeout is not an exit status

The harness SHALL distinguish successful completion, execution failure and timeout. A forced child's OS exit status SHALL NOT replace a timeout outcome, and a test expecting an ordinary nonzero command exit SHALL NOT pass because its command timed out.

#### Scenario: A killed command returns a familiar code

- **WHEN** timeout cleanup kills a command whose resulting OS exit code matches the test's expected failure code
- **THEN** the harness still reports timeout and the ordinary exit-code assertion cannot succeed

### Requirement: Polling preserves its enclosing deadline

A harness polling loop SHALL bound each subprocess attempt by the remaining loop budget. Starting another status or stop command SHALL NOT restart or extend the loop deadline. Every raw-child harness caller SHALL use finite wait and capture behavior.

#### Scenario: A status attempt hangs

- **WHEN** a status subprocess stops responding during a bounded polling loop
- **THEN** its attempt ends within the remaining loop budget and cannot turn the loop into an unbounded wait

### Requirement: Cleanup targets only owned process instances

Cleanup SHALL force-stop only process instances established as belonging to its sandbox. A process name, stale PID or uncorroborated diagnostic record SHALL NOT establish ownership. Known-owned detached daemons SHALL remain cleanup targets even after their starter exits, and direct children SHALL be reaped.

#### Scenario: A second sandbox runs the same executable

- **WHEN** cleanup force-stops a hung process owned by one sandbox
- **THEN** another sandbox's process remains running and can still answer requests

#### Scenario: A foreground daemon remains running

- **WHEN** teardown encounters its still-running directly owned foreground daemon and ordinary descendants
- **THEN** it force-stops those owned instances, reaps direct children and verifies lock release without targeting the harness's own process group

#### Scenario: An ordinary descendant starts after the CLI starter exits

- **WHEN** a verified daemon creates an ordinary descendant after its CLI starter has exited
- **THEN** ownership is established from that descendant's verified parent instance rather than rejected solely because the original starter already exited

#### Scenario: A recorded PID is stale

- **WHEN** a previously recorded PID now denotes an unrelated process instance
- **THEN** cleanup refuses to kill that instance and reports inability to establish ownership

### Requirement: Teardown is bounded and visibly checked

Explicit teardown SHALL succeed only after owned processes and capture resources are released; otherwise it SHALL fail and retain diagnostics. Every successful child/daemon-owning test path SHALL check teardown, making cleanup failure a Rust test failure without an external log checker. Drop SHALL remain finite and non-panicking; its failure diagnostic SHALL NOT substitute for a checked result.

#### Scenario: Explicit cleanup fails on a successful business path

- **WHEN** the business assertions succeed but explicit teardown cannot release an owned process or capture resource
- **THEN** the Rust test fails through its checked teardown result and retains diagnostics, without depending on stderr marker scanning

#### Scenario: Drop reports a cleanup failure

- **WHEN** emergency Drop cleanup fails
- **THEN** it emits a bounded diagnostic without a second panic; ordinary test execution does not automatically interpret that diagnostic as a failed test

#### Scenario: Stop does not answer

- **WHEN** a sandbox daemon does not answer its normal stop request
- **THEN** teardown reaches the owned-process force-stop fallback without an unbounded stop wait

#### Scenario: A test is already unwinding

- **WHEN** Drop runs during assertion unwinding and cleanup cannot complete
- **THEN** it reports the bounded cleanup failure without a second panic or silently claiming successful cleanup

### Requirement: Unknown ownership fails closed

When cleanup cannot establish process ownership or completion, it SHALL return a bounded failure rather than kill an arbitrary process or report successful teardown. The test result SHALL preserve that failure and its diagnostic location; uncertainty SHALL NOT be translated into a clean sandbox.

#### Scenario: A daemon cannot be identified

- **WHEN** a sandbox has evidence of a running daemon but no verified owned process instance
- **THEN** cleanup fails within its budget, retains its diagnostics and does not kill a process selected only by executable name or guessed PID

### Requirement: Harness guarantees are aligned across hosts

Windows and Linux/macOS SHALL provide the same finite command, capture, polling and cleanup outcomes. A facility unavailable on a host SHALL NOT silently disable process tracking or force-stop behavior. Native host regression evidence SHALL distinguish executed checks from cross-target compilation.

#### Scenario: The host has no Linux proc filesystem

- **WHEN** the lifecycle regressions run on macOS as supplementary native checks
- **THEN** they still exercise owned-process cleanup and cannot pass by treating absent proc entries as proof that no process is running
