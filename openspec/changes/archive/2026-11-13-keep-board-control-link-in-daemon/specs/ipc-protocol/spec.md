## ADDED Requirements

### Requirement: A device method answers once

The daemon SHALL serve `device.status` and `device.provision` beside `device.list`. A method SHALL complete the whole board command before answering, and a daemon that does not implement either SHALL answer `unknown-method` without opening a port.

#### Scenario: An older daemon refuses without touching the board

- **WHEN** a client calls `device.provision` on a daemon that does not implement it
- **THEN** the answer is `unknown-method` and no port was opened for it

### Requirement: `device.status` answers the CLI's status shape

`device.status` SHALL take optional parameters `{dut?}` and answer the same `{"devices":[...]}` shape as the CLI's status JSON output, sorted by `dut` then `hw_id`, each entry carrying `dut`, `hw_id`, `online`, `configured`, `reachable` and either the live members or an `error`.

#### Scenario: Status answers the CLI's shape

- **WHEN** a client calls `device.status` with no parameters
- **THEN** the result is one object whose `devices` array holds one entry per enumerated board, each with `dut`, `hw_id`, `online`, `configured`, `reachable` and either the live members or an `error`

### Requirement: `device.provision` answers after the read-back

`device.provision` SHALL take `{hw_id, path, data}` with base64 bytes and answer `{hw_id, path, size}` only after the write, the read-back and the comparison of the bytes have completed inside one turn of that board's session; a failure SHALL answer with the structured error payload the CLI forwards.

#### Scenario: Provision answers once the bytes agree

- **WHEN** a client calls `device.provision` and the board stores the bytes it was sent
- **THEN** the answer carries `hw_id`, `path` and `size`, and it is sent only after the read-back matched

### Requirement: A long request delays only its own board

A request that waits on a board SHALL NOT delay a request for another board, a request for the daemon itself, or a client connection unrelated to it.

#### Scenario: Status while another board is provisioning

- **WHEN** a `device.provision` for one board is running and a client asks for `daemon.status`, or a `device.status` whose `--dut` names a different board
- **THEN** that request is answered while the provision continues, and it does not wait for the busy board
