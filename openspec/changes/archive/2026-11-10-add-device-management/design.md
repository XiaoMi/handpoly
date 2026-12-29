# Design

## Context

See proposal.md — Why. The daemon currently dispatches only `daemon.status` and `daemon.stop`; there is no configuration loader, serial dependency or hardware access. Its CLI client can send only parameter-free requests and currently flattens daemon error details into text.

Read-only source and hardware probing established:

- `hand-fw` exposes `Xiaomi` / `HAND`, VID `2e8a`, PID `0009`, and a board-unique 16-uppercase-hex USB serial. The connected board reports `05B8FFD649769855` on both `if00` and `if02`.
- HAND interface 0 is the MicroPython REPL; interface 2 is the control CDC. Interface 2 is therefore the single discovery interface. No port is opened for discovery.
- The control RPC is not implemented in firmware, so board status belongs to a later change.
- The CH344 is a separate USB device with a non-unique factory serial and may lose its hub topology under WSL `usbipd`. Device discovery must not use CH344 identity or topology.

## Goals / Non-Goals

**Goals:**

- Keep discovery deterministic and testable without hardware while allowing real hotplug discovery on every request.
- Introduce only the identity slice of configuration that this command can validate.
- Preserve structured daemon errors through the existing thin client.

**Non-Goals:**

- No control-link protocol, REPL probing, serial-port opening or CH344 attribution.
- No full product/plugin configuration parser and no validation of deferred plugin fields.
- No persistent device cache or daemon-owned device state files.

## Decisions

### D1 — Minimal JSON identity files

Read `*.json` files directly under `${XDG_CONFIG_HOME:-$HOME/.config}/hand/devices/`. Each file provides:

```json
{ "alias": "front-lock", "hw_id": "05B8FFD649769855" }
```

`alias` must be non-empty and contain no ASCII whitespace. `hw_id` must be exactly 16 uppercase hexadecimal digits. Both aliases and hardware IDs must be unique across files. A missing directory is empty configuration; an unreadable/malformed file, invalid field, or duplicate is `config-invalid` and names the file(s).

The parser reads only this identity projection and ignores additional fields, allowing later product assets to extend a file without breaking basic discovery. It does not claim to validate those fields. JSON and `serde_json` avoid introducing a second configuration format before the full schema exists. Alternatives rejected: a single array file (one bad entry makes file-level ownership less clear) and a CLI `--config` flag (the requirements define one user configuration directory).

### D2 — Enumerate only HAND control interfaces

Call `serialport::available_ports()` and retain USB ports with VID `2e8a`, PID `0009` and interface number `2`. Read `serial_number` as `hw_id`; validate its shape and deduplicate repeated interface reports. Ignore REPL, CH344 and every unrelated port. An enumeration error or a matching HAND interface without a valid serial is `device-discovery-failed`.

Use `serialport` with the USB interface/location metadata features already selected in `doc/design.md`. Disable default features so Linux uses sysfs rather than libudev, avoiding a system libudev dependency while retaining the required metadata. Location is not consulted here; it is retained for the later channel attribution design. Alternatives rejected: scraping `/dev/serial/by-id` (Linux-only), opening the REPL to ask for identity (side effects and not a control channel), and topology correlation (not reliable under USB forwarding).

### D3 — Reconcile a fresh snapshot per request

Load configurations and enumerate ports for every `device.list`, then reconcile in memory:

```text
configured alias + matching hw_id -> configured, online
configured alias + no match       -> configured, offline
unclaimed enumerated hw_id        -> implicit, online, dut = hw_id
```

Sort by `dut`, then `hw_id`, and return `DeviceList { devices }`. There is no cache, so hotplug and configuration edits appear on the next call without daemon restart. The small synchronous metadata snapshot runs in the daemon; no long-lived hardware work queue is needed yet. This assumes bounded config/sysfs reads on the single-thread runtime; future slow hardware work must move off that runtime.

Separate pure configuration parsing, USB-port projection and reconciliation functions from the production discovery call. Tests inject configurations and discovered hardware IDs into the pure layers rather than requiring USB hardware.

### D4 — Shared contracts and domain errors

Add `Device` and `DeviceList` to `hand-contracts`, with exact serde field names, plus `METHOD_DEVICE_LIST = "device.list"`. Omitted or explicit-null `params` are accepted; any other `params` value is `invalid-request`. Add stable kinds `config-invalid` and `device-discovery-failed`; neither receives a protocol-specific JSON-RPC code.

Use JSON-RPC server error code `-32000` for these domain failures and retain `error.data = {kind, message, hint?}`. Protocol errors keep their existing one-to-one codes, and `-32603` remains reserved for actual internal faults.

Change the CLI client's failed-answer path to retain a structured error payload instead of flattening it into a string. Local transport/decoding failures remain `ipc-unavailable`; valid daemon domain errors reach stderr with their original kind, message and hint. Existing daemon commands retain their behavior.

### D5 — Reuse lazy startup and render once

Extract the existing detached-start probe/spawn/wait sequence into an internal ensure-running operation shared by `daemon start` and `device list`. `device list` then calls `device.list`; it does not print the intermediate daemon status. Endpoint ownership and recorded-endpoint mismatch behavior remain unchanged.

With `--json`, serialize exactly one `DeviceList` line. Without it, render the whole sorted result as one table with `DUT`, `HW_ID`, `ONLINE`, `SOURCE`, using `yes`/`no` and `configured`/`implicit`. Use `tabled`, and write through the existing broken-pipe-safe output path. An empty list prints `No devices found.`. Failures render no partial table or JSON.

### D6 — Test without hardware, accept with hardware

Unit tests cover exact wire/JSON field names, minimal configuration acceptance and failures, interface filtering, duplicate suppression, reconciliation and sorting. Daemon tests use fake discovery to verify `device.list`, fresh snapshots and structured domain errors. CLI tests use a stand-in IPC endpoint for table/JSON/error rendering and verify argument rejection before endpoint creation.

Real-board acceptance uses isolated runtime/state/config directories, starts no foreground hardware operation, and checks that the connected unconfigured board appears once as implicit `05B8FFD649769855` in both output modes. A temporary valid identity file then changes that entry to its configured alias; removing it restores the implicit entry without restarting the daemon.

## Risks / Trade-offs

- [USB metadata support varies by host/platform] → Fail loudly as `device-discovery-failed`; do not fall back to opening REPL/control ports. Keep the serial projection unit-tested and run native-platform acceptance as support lands.
- [Minimal parsing ignores future product fields] → Required identity fields and uniqueness are still validated, but this change explicitly does not claim full FR-PS-7 configuration validation.
- [A board may disappear immediately after enumeration] → Each result is a point-in-time discovery snapshot; later commands re-resolve the hardware ID and report their own failures.
- [Refactoring lazy startup touches daemon behavior] → Run the complete existing daemon lifecycle suite in addition to the new discovery tests.
- [`hw_id` originates in the MCU unique ID] → Treat the firmware-provided USB serial as the authoritative board identity; do not substitute CH344 serials or OS port names.

## Migration Plan

This is additive: existing daemon commands and IPC methods remain compatible, and no configuration is required for implicit discovery. Users who want persistent aliases add identity JSON files. Rollback removes the new command and additive IPC method; no daemon state or configuration migration is needed.
