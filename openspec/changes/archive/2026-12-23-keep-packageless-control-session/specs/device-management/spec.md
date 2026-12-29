# Spec Delta

## MODIFIED Requirements

### Requirement: A lost board is dropped, not repaired

A session whose port disappears, whose request's open or exchange fails without a board answer, or
whose fresh enumeration answers a different port for the same `hw_id` SHALL be closed and forgotten.
That request SHALL fail with its existing kind; the next request for that board SHALL enumerate again
and open a new session. No exchange SHALL be retried or replayed inside a failed request. A warm-up
is not a request: its own control failure SHALL leave the session for the next request to judge.

#### Scenario: An unplug ends the session

- **WHEN** a board is unplugged while its session is held and a request for it is issued
- **THEN** the request reports the board as unreachable or fails as `device-provision-failed`, and the session is gone

#### Scenario: A replug is a new session

- **WHEN** a board comes back on a different port for the same `hw_id` and a request for it is issued
- **THEN** the daemon opens the newly enumerated port instead of reusing the old handle

#### Scenario: A failed write is not replayed

- **WHEN** an `fs.put` fails midway through a provision
- **THEN** the request fails, no block is re-sent, and re-running the command is the recovery

#### Scenario: A warm-up's control failure waits for a request

- **WHEN** a warm-up's control exchange fails and no request follows
- **THEN** nothing is reported, and the session is closed by the first request that observes the same failure

#### Scenario: An exchange without a board answer ends the session

- **WHEN** a request's open fails or its exchange ends without an answer from the board
- **THEN** the session is closed and forgotten, the request fails with its existing kind, and the next request for that board enumerates again and opens a new session

#### Scenario: A board-answered read error keeps the session

- **WHEN** a read's exchange is answered by the board with an error, such as `path-unknown`, `unsupported-method` or `malformed-frame`
- **THEN** the request fails with that answer's kind, the session stays open and held, and the next request for that board is served on it without a new open

### Requirement: The package is read once per session

The daemon SHALL read a board's `/product/plugin.pkg` once per control session, at the first
enumeration reporting its control port, and keep the bytes and their validation result in memory for
that session. A successful read or a `path-unknown` answer judges the session: cache fill and sweeps
SHALL issue no further package `fs.get` on it. Other board-answered errors do not judge it, so fill
MAY read again on a later sweep. Cache fill SHALL need nothing beyond the control port and no
warm-up.

#### Scenario: The first enumeration reads the package

- **WHEN** a board enumerates for the first time in a daemon session
- **THEN** one `fs.get` of `/product/plugin.pkg` is performed on its control session and no
  document-dependent request performs its own read; explicit `device.read` remains an exception

#### Scenario: A control-only board is cached

- **WHEN** a board enumerates its control port
- **THEN** its package is still read and cached once, list derives `dut` and `configured` from
  it, and the cache fill runs independently of any script warm-up

#### Scenario: A replugged board is read again

- **WHEN** a board stops enumerating and later enumerates again in the same daemon session
- **THEN** the package is read once more at the new session's first enumeration

#### Scenario: A board that publishes no package is read once

- **WHEN** a board answers a session's package read with `path-unknown`
- **THEN** that session performs no further package read for cache fill or a sweep, no cached package exists for that board, and the session stays open

#### Scenario: Another board error does not judge the session

- **WHEN** a session's package read is answered by the board with an error other than `path-unknown`
- **THEN** the session stays open and unjudged, a later sweep MAY perform another package `fs.get` on it, and a later successful or `path-unknown` answer judges it

#### Scenario: A board that publishes no package stays unconfigured

- **WHEN** `hand device list`, `hand call` and `hand download` follow a session's `path-unknown` answer
- **THEN** the entry carries `configured` `false`, the two requests fail as `config-invalid` hinting `hand device setup`, and none of the three performs a package read

#### Scenario: A publish on a judged session refreshes the cache

- **WHEN** a `device.provision` publishes a package whose read-back agreed on a session that already answered `path-unknown`
- **THEN** the cache holds the compared bytes, the session performs no further package read for cache fill or a sweep, and no `fs.get` beyond the publish's own read-back is issued

#### Scenario: A new session reads the package again

- **WHEN** a board whose session answered `path-unknown` loses that session and a new control session is opened for it
- **THEN** the new session performs its own package read at its first enumeration

#### Scenario: An explicit read still reads a judged board

- **WHEN** `hand plugin info` or `hand device dump` runs on a board whose session already answered `path-unknown`
- **THEN** the package path is read over that control session on the request, the board's `path-unknown` answer is reported as it is, and the session stays open
