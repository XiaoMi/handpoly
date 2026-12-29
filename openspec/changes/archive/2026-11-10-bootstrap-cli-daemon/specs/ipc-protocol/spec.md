# Spec Delta

## Purpose

Defines the local transport between the thin CLI and the resident daemon so both sides are built against one contract instead of an ad-hoc byte stream.

## ADDED Requirements

### Requirement: Endpoint location

The IPC endpoint SHALL be, on Unix, a Unix domain socket at `${XDG_RUNTIME_DIR:-/tmp}/hand-<effective UID>/daemon.sock`; the directory holding it SHALL be private to the user and owned by it, and the socket path SHALL fit the platform's `sun_path` limit. When the ownership of that directory cannot be established, the refusal SHALL take precedence over any report that no daemon is running, and SHALL name the path and both user ids.

#### Scenario: Endpoint honours the runtime directory

- **WHEN** a daemon runs with `XDG_RUNTIME_DIR` set
- **THEN** the socket exists under that directory, reachable only by the same user, in a directory only that user can enter

#### Scenario: Endpoint path exceeds the platform limit

- **WHEN** the resolved socket path is longer than the platform's `sun_path` allows
- **THEN** the command fails as `ipc-unavailable` with a message naming the limit and the actual length, instead of failing deep inside a socket call

#### Scenario: Runtime directory belongs to another user

- **WHEN** the runtime directory already exists and is owned by another user, as when an elevated shell keeps the caller's `XDG_RUNTIME_DIR`
- **THEN** the command refuses with `ipc-unavailable` naming the path and both user ids, and no daemon is started there

#### Scenario: Endpoint falls back without a runtime directory

- **WHEN** a daemon runs with `XDG_RUNTIME_DIR` unset
- **THEN** the socket is placed under `/tmp/hand-<effective UID>/`

### Requirement: Newline-delimited JSON-RPC 2.0

Each message SHALL be a single JSON-RPC 2.0 object, UTF-8 encoded, terminated by `\n`; a request carrying an `id` SHALL receive exactly one response carrying the same `id`.

#### Scenario: Two requests on one connection

- **WHEN** a client writes two requests on one connection, each terminated by `\n`
- **THEN** it receives two response lines whose `id` values match the requests

#### Scenario: Unknown method

- **WHEN** a client calls a method the daemon does not implement
- **THEN** the response carries JSON-RPC error code `-32601` and a structured error payload

### Requirement: Method namespacing

Method names SHALL be namespaced by command group as `<group>.<method>`, so a group's methods stay identifiable as the CLI grows.

#### Scenario: Daemon group answers

- **WHEN** a client calls `daemon.status`
- **THEN** the daemon answers from the daemon group, not from another group's method of the same name

### Requirement: Errors carry a structured payload

A failed request SHALL answer with a JSON-RPC error whose `data` carries `kind` and `message`, plus `hint` when the daemon can name a next step; `kind` SHALL be a stable identifier that survives rewording of `message`. A protocol-level failure SHALL pair its kind with its JSON-RPC code one to one: `parse-error` with `-32700`, `invalid-request` with `-32600`, `unknown-method` with `-32601`.

#### Scenario: Failure payload shape

- **WHEN** a request fails on the daemon side
- **THEN** the response's `error.data` contains a non-empty `kind` and `message`, and `kind` does not depend on the human text

### Requirement: Concurrent clients

The daemon SHALL serve several client connections at the same time; one client's connection or lifetime SHALL NOT block another's requests.

#### Scenario: Two clients at once

- **WHEN** two clients hold connections at the same time
- **THEN** both receive their own responses, and closing one leaves the other usable
