# Spec Delta

## ADDED Requirements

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
