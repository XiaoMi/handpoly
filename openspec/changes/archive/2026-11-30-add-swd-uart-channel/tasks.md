# Tasks

## 1. Canonical channel and attribution

- [x] 1.1 `swd:0` is a canonical channel that sorts after `serial:3`: its
      locator parses and prints, an alias resolves to it, and an alias spelled
      `swd:<digits>` is refused. Verify: `cargo test -p hand-contracts -p hand-daemon`
      (contract and configuration tests cover parsing, ordering, alias
      resolution and the reserved spelling) and `cargo test --workspace`.
- [x] 1.2 Every structure sized to the four channels follows the canonical
      set's length, so nothing keeps a silent size of four. Verify: `cargo test
      --workspace` (the workspace builds with those arrays sized from the set,
      and a test exercises the last slot).
- [x] 1.3 `swd:0` is attributed to the bound board's own interface 6 — same
      vendor, product and serial as its control interface. A board without it
      still binds the four CH344 channels with `swd:0` `offline`, and two ports
      of the bound board claiming interface 6 are `channel-attribution-ambiguous`.
      Verify: `cargo test -p hand-daemon channel::` (attribution and manager
      tests with snapshots for each case, including that another device's
      interface 6 is never taken).
- [x] 1.4 `swd:0` follows the ordinary offline detection: it retries while the
      interface is absent without repeated open attempts or new log lines, and
      recovers when the interface appears. Verify: `cargo test -p hand-daemon
      channel::manager` (manager tests, and a reconciliation run with the
      interface absent adds no log line).
- [x] 1.5 Discovery projects the DUT serial port beside the REPL and control
      ports, with no entry for a board that lacks it and no change to the
      `device list` shape. Verify: `cargo test -p hand-daemon discovery` and
      `cargo test -p hand --test device_list` (discovery tests with a board
      that reports interfaces 0, 2 and 6 and one that reports only 0 and 2).

## 2. Commands, settings and leases

- [x] 2.1 `channel ls`, `read`, `attach`, `send` and the six channel IPC
      methods serve `swd:0` like any channel; `channel ls` shows five rows in
      locator order with transport `serial`. Verify: `cargo test -p hand-daemon
      --test serve_channel && cargo test -p hand --test channel_commands` (CLI
      and IPC tests, with the JSON rows running `serial:0` to `serial:3` and
      then `swd:0`).
- [x] 2.2 `swd:0` takes the same settings and defaults as other channels from
      a product document (cached package manifest or local `.hand/plugin.json`),
      except that any flow control other than `none` is `config-invalid`.
      Verify: `cargo test -p hand-daemon plugin && cargo test -p hand-daemon
      channel::config && cargo test -p hand --test plugin_check` (configuration
      and plugin validation tests).
- [x] 2.3 `swd:0` can be lent alone or with other channels, and a `download`
      target may name it or its alias; the tool receives the board's own port.
      Verify: `cargo test -p hand-daemon --test serve_lease && cargo test -p
      hand --test download` (lease tests and download-suite cases with a target
      on `swd:0`, coordinated with `cover-download-on-windows` where the suite
      overlaps).
- [x] 2.4 `swd:0` reports `capturing` whenever its port is open, nothing infers
      or reports the board's line function, the decoded states remain
      `capturing`, `offline` and `lent`, and the protocol version stays `1`.
      Verify: `cargo test -p hand-contracts && cargo test -p hand-daemon
      channel::manager` (manager and contract tests assert the state set and
      the protocol version are unchanged).

## 3. Documentation

- [x] 3.1 Document `swd:0` where channels are documented: in the README's
      channel sections what the locator is, that it needs the newer firmware,
      the flow-control exception, and the limits (the host cannot see the line
      function; an excessive bit rate is clamped by the board without a
      notice); in the skill manual only if it names the locators. Verify:
      `cargo test -p hand --test skill_manual --test cli_shape` (every
      documented command runs as written).

## 4. Verification on each required host

- [x] 4.1 On Linux: `cargo fmt --check`, `cargo clippy --workspace
      --all-targets -- -D warnings`, `cargo test --workspace` and `cargo doc
      --workspace --no-deps --document-private-items`. Verify: `cargo fmt
      --check && cargo clippy --workspace --all-targets -- -D warnings &&
      TMPDIR=/tmp cargo test --workspace && cargo doc --workspace --no-deps
      --document-private-items` (all exit 0; record the host).
- [ ] 4.2 On Windows: the same four checks. Verify: all exit 0; record the
      host.
- [ ] 4.3 On the bench, with firmware that carries the port: `hand channel ls`
      lists `swd:0` as `capturing`; publishing a product document with `swd:0`
      at 9600 7E1 (`hand device setup`) followed by a 9600 7E1 session over a
      jumpered debug header echoes correctly; a lease lends the port to an
      external tool; on a board without the port `swd:0` shows `offline` and
      the CH344 channels still work. Verify: recorded outputs; any check not
      run is reported as not verified.

## Workflow follow-up

- Run `openspec validate add-swd-uart-channel --strict` and resolve any
  findings.
- The bench run in 4.3 needs firmware that carries `add-swd-uart-bridge`;
  sequence the two accordingly.
- Commit, merge and archive remain separate decisions after review.
