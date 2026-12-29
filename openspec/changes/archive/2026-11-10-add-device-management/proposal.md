# Proposal

## Why

The CLI can manage its daemon but cannot yet answer which DUTs are available to address. Device discovery is the first hardware capability because later status, calls, channels, plugins and flashing all need the same stable board identity and configured/implicit DUT reconciliation.

## What Changes

- Add `hand device list [--json]` to report configured DUTs and online unconfigured boards through one stable device shape: `dut`, `hw_id`, `online` and `configured`.
- Treat `hw_id` as each board's unique hardware identity: the 16-uppercase-hex-digit USB serial supplied by `hand-fw`. An unconfigured online board appears as an implicit DUT whose `dut` equals its `hw_id`; a configured board keeps its configured alias and is not duplicated as implicit.
- Introduce minimal PC-side identity configuration containing only an alias and `hw_id`. Configured DUTs remain visible while offline; missing configuration means no configured DUTs, not an error.
- Add the namespaced, parameter-free `device.list` IPC method. The daemon loads configuration and enumerates USB interfaces on each request; the CLI remains a thin client and starts the daemon lazily when needed.
- Keep empty discovery successful, sort results deterministically, and report configuration or enumeration failures as structured errors without partial output.
- Defer `model`, `plugin`, `targets` and other plugin-dependent fields until the plugin system defines their semantics. This is the plugin-independent discovery subset of FR-DM-1, not that requirement in full.
- Defer `hand status` / `status.get`: read-only probing confirmed that `hand-fw` reserves the control link but has no RPC or rail/mux state implementation. The future USB mux field will be named `usb_mux`.
- Do not add configuration mutation, raw GPIO/power actions, device attach, or plugin/channel/download commands.

## Capabilities

### New Capabilities

- `device-management`: Discovers configured and implicit DUTs and owns stable board hardware identity independent of product plugins.

### Modified Capabilities

None. The existing CLI and IPC conventions already cover the required output framing, errors and method namespacing.

## Impact

- `crates/hand`: a new clap command, lazy-daemon reuse, structured remote-error propagation, and table/JSON rendering.
- `crates/contracts`: device result types, the `device.list` method name and stable discovery error kinds.
- `crates/daemon`: minimal identity-configuration loading, HAND control-interface enumeration and configured/implicit reconciliation; it does not open the control link.
- Configuration: optional JSON files under the user's HAND configuration directory provide only `alias` and `hw_id`, leaving room for later product assets.
- Dependencies: `serialport` enters `hand-daemon` for USB metadata enumeration and `tabled` enters `hand` for the default table, following `doc/design.md`.
- Validation combines deterministic fake-discovery tests with a read-only acceptance run against the connected board. No firmware change is included.
