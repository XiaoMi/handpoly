# integration-test-runtime Specification

## Purpose

Gives the CLI integration-test harness finite execution and cleanup behavior on Windows and Linux/macOS, so hung child processes cannot indefinitely block verification or be mistaken for expected command failures.

## Requirements

### Requirement: Command completion includes output capture

Every shared-harness command SHALL have a finite budget covering wait and stdout/stderr capture. Expiry SHALL begin bounded direct-process cleanup and report timeout. A writer retaining an output pipe SHALL NOT cause an unbounded read or join. Capture expiry SHALL close the harness's readers while preserving captured diagnostics; normal completion SHALL still require complete output capture.

#### Scenario: A command never exits

- **WHEN** a test command remains running beyond its execution budget
- **THEN** the harness begins bounded cleanup of its directly owned process and returns a timeout outcome within the execution and cleanup budgets

#### Scenario: A descendant retains stdout

- **WHEN** the direct child exits but its descendant retains an inherited output pipe
- **THEN** capture expiry reports timeout and closes the harness's readers rather than waiting indefinitely for EOF or adopting the descendant
- **AND** the direct child's ordinary exit status and already captured bytes remain available as diagnostics, not successful command output

#### Scenario: A command fills both output streams

- **WHEN** a directly owned command emits more than a pipe buffer to stdout and stderr before exiting
- **THEN** capture drains both streams within the command budget and preserves their complete bytes on normal completion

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

Cleanup SHALL force-stop only processes directly created by the harness through retained process capabilities and SHALL finitely wait for their exit. Names, logs, reported PIDs and parent relationships SHALL NOT grant force-stop authority. Descendants and detached daemons spawned by a CLI SHALL NOT be adopted. Direct children SHALL be reaped; closing capture readers SHALL NOT count as terminating their writers.

#### Scenario: A second sandbox runs the same executable

- **WHEN** cleanup force-stops a hung directly owned process in one sandbox
- **THEN** another sandbox's process remains running and can still answer requests

#### Scenario: A foreground daemon remains running

- **WHEN** teardown encounters its still-running directly created foreground daemon
- **THEN** it attempts bounded normal shutdown and, if necessary, force-stops that process through the retained capability and confirms its exit and lock release
- **AND** it does not signal a process group or adopt ordinary descendants

#### Scenario: An ordinary descendant starts after the CLI starter exits

- **WHEN** a daemon creates an ordinary descendant after its CLI starter has exited
- **THEN** the harness does not adopt that descendant or claim it was force-stopped
- **AND** the documented descendant-cleanup limit applies equally on every host

#### Scenario: A recorded PID is stale

- **WHEN** a previously recorded PID now denotes an unrelated process instance
- **THEN** cleanup does not use that record to select a termination target
- **AND** unconfirmed sandbox shutdown remains a checked failure

### Requirement: Teardown is bounded and visibly checked

Explicit teardown SHALL succeed only after directly owned processes, capture and registered workers are released and daemon shutdown and lock freedom are confirmed. Failure SHALL retain the sandbox and diagnostics. Every successful owning test path SHALL check teardown. Drop SHALL remain bounded and non-panicking, SHALL NOT erase retained failure evidence and SHALL NOT substitute for checked cleanup.

#### Scenario: Explicit cleanup fails on a successful business path

- **WHEN** the business assertions succeed but explicit teardown cannot release a directly owned process or capture resource
- **THEN** the Rust test fails through its checked teardown result and retains diagnostics, without depending on stderr marker scanning

#### Scenario: Drop reports a cleanup failure

- **WHEN** emergency Drop cleanup fails
- **THEN** it emits a bounded diagnostic without a second panic; ordinary test execution does not automatically interpret that diagnostic as a failed test
- **AND** it does not delete previously retained failure evidence

#### Scenario: Stop does not answer

- **WHEN** a sandbox's detached daemon does not answer its bounded normal stop request
- **THEN** checked teardown fails, retains the sandbox and diagnostics, and does not force-stop the daemon by PID or discovered ownership
- **AND** directly owned stop-command and IO resources still receive bounded cleanup

#### Scenario: A test is already unwinding

- **WHEN** Drop runs during assertion unwinding and cleanup cannot complete
- **THEN** it reports the bounded cleanup failure without a second panic or silently claiming successful cleanup

#### Scenario: A registered worker cannot finish

- **WHEN** a capture, stdin, listener or console-close worker does not report resource release within the cleanup budget
- **THEN** checked cleanup fails and retains its outstanding state for an explicit checked retry rather than claiming release from dropping a thread handle

#### Scenario: Checked cleanup is repeated

- **WHEN** a previously successful teardown is called again
- **THEN** it succeeds without starting another stop command or requiring a fresh budget

### Requirement: Unknown ownership fails closed

When sandbox shutdown or required resource release cannot be confirmed, cleanup SHALL return bounded failure and retain diagnostics rather than kill an arbitrary process or report a clean sandbox. It SHALL NOT reconstruct force-stop ownership from a lock holder, process table or PID record. An unavailable endpoint or free lock alone SHALL NOT establish complete teardown.

#### Scenario: A daemon cannot be identified

- **WHEN** a sandbox has evidence of a running daemon but no directly created process capability for it
- **THEN** cleanup uses only bounded normal shutdown and observation
- **AND** if shutdown fails or remains unconfirmed, cleanup retains the sandbox and fails without selecting a process by name, PID or lock-holder discovery

#### Scenario: The endpoint does not answer but the lock is held

- **WHEN** the daemon endpoint does not answer and the sandbox's lock remains held or cannot be probed
- **THEN** teardown fails and retains diagnostics rather than treating endpoint unavailability as completed cleanup

### Requirement: Harness guarantees are aligned across hosts

Windows and Linux/macOS SHALL provide the same finite command, capture, polling and direct-process cleanup outcomes and the same limits on detached and descendant cleanup. No host SHALL silently add descendant adoption or disable checked IO cleanup. Native-host evidence SHALL distinguish execution from target compilation; required verification hosts remain governed by the verification specification.

#### Scenario: The host has no Linux proc filesystem

- **WHEN** the lifecycle regressions run on macOS as supplementary native checks
- **THEN** they exercise the same direct-process and bounded detached-shutdown behavior without requiring lock-holder or process-table discovery

#### Scenario: A detached stop fails on Windows

- **WHEN** a detached stop fails during native Windows verification
- **THEN** checked cleanup fails and retains the sandbox exactly as on Linux/macOS, without a Windows-only descendant or PID force-stop fallback

### Requirement: Daemon fixture mode preserves behavioral coverage

CLI tests that do not assert cold start or detachment SHALL use a directly created foreground daemon or an existing stand-in. Tests of lazy start, detached logging, startup failure and survival of starter or terminal exit SHALL retain the real startup path. Changing fixture mode SHALL preserve business assertions, synchronization, isolation and checked cleanup; prestarting a daemon SHALL NOT replace cold-start coverage.

#### Scenario: A business command needs a running daemon

- **WHEN** a test requires real daemon behavior but does not assert how it was started
- **THEN** the fixture directly creates a foreground daemon, waits for bounded readiness and retains its process capability through teardown

#### Scenario: A command must start its own daemon

- **WHEN** a test asserts that a cold CLI command starts its required daemon
- **THEN** no daemon is prestarted and the test still verifies the real lazy-start path and its original output and error assertions

#### Scenario: A stale endpoint must be recovered

- **WHEN** a test verifies recovery after a daemon was abruptly terminated without endpoint cleanup
- **THEN** it can create and abruptly terminate a directly owned foreground daemon, confirm the stale endpoint and lock release, and exercise the real recovery start
- **AND** the original stale-endpoint, new-process and endpoint-reuse assertions remain

#### Scenario: A long-lived foreground fixture emits diagnostics

- **WHEN** a directly owned foreground daemon emits diagnostics throughout a business test
- **THEN** diagnostics are drained or redirected without blocking daemon progress and remain available on failure

### Requirement: Out-of-scope process cleanup is explicit

The harness SHALL document that force-stop of unowned descendants and unresponsive detached daemons is deferred, including possible residual processes on developer hosts and CI. It SHALL NOT assume worker disposal or treat closed readers as proof of their writers' exit. shortcut: direct-process force-stop only; expand ownership when a concrete test need justifies separately approved cross-host support.

#### Scenario: A failed detached test leaves a process running

- **WHEN** bounded normal shutdown cannot stop a detached daemon
- **THEN** the failure names the retained diagnostic location and the possible residual process
- **AND** the result does not claim cleanup succeeded or that CI will dispose of the process

#### Scenario: A descendant retains an output writer

- **WHEN** capture times out because an unowned descendant retains a writer
- **THEN** the harness releases its own readers, reports timeout and does not claim the descendant exited

### Requirement: Tests share one daemon slot
CLI integration tests SHALL NOT redirect the daemon's state directory: every test binary SHALL use the real per-user location for the daemon's lock, log and endpoint, and SHALL serialize every test that binds that endpoint or starts a daemon behind one process-wide mutex. Taking the slot MAY stop a daemon already running there, and a test SHALL leave the slot free with the daemon confirmed stopped.

#### Scenario: A test takes the slot from a running daemon

- **WHEN** a developer's daemon is running and a test that starts a daemon begins
- **THEN** the test stops that daemon first, runs against the one it started, and leaves no daemon running

#### Scenario: Two tests need the endpoint

- **WHEN** two tests of one binary each bind the endpoint or start a daemon
- **THEN** one holds the slot until its checked shutdown completes and the other waits, so two listeners never share the endpoint

#### Scenario: Nothing is written outside the user's state directory

- **WHEN** a test binary runs
- **THEN** no lock, log or endpoint is created outside the user's state directory and the test's own scratch root
