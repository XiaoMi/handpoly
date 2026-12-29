# Design

## Context

See proposal.md — Why and `specs/channel-management/spec.md` for the behavior contract.

The daemon currently has a current-thread Tokio runtime, one task per IPC connection, synchronous request dispatch, and no parameterized or server-initiated streaming methods. `device.list` already enumerates `serialport::available_ports()` and validates the HAND control interface's unique `hw_id`; identity configuration ignores extension fields. No channel, serial worker, ring buffer, or attachment state exists.

Read-only hardware and driver checks establish that CH344Q uses `1a86:55d5` and CDC control interfaces `0`, `2`, `4`, and `6`. Its device-level serial is shared by all four ports and can be the non-unique factory value `0123456789`. In WSL/usbipd, the HAND MCU and CH344 lose their useful hub topology. Therefore neither CH344 serial nor topology can be the first version's attribution key.

## Goals / Non-Goals

**Goals:**

- Keep attribution a small, deterministic snapshot projection that never opens a port on an ambiguous snapshot.
- Keep blocking serial I/O off the Tokio runtime and make capture independent of IPC clients.
- Add streaming without weakening the existing concurrent-client and JSON-RPC behavior.
- Make hardware-independent tests cover attribution, buffers, state transitions, IPC, and CLI framing.

**Non-Goals:**

- No USB topology parser, explicit port-binding configuration, CH344 provisioning, or multi-board channel attribution.
- No board control-link exchange, mux-state inference, download lease, persistent capture, or firmware change.
- No fallback to tty/COM naming, enumeration order, or platform-specific location metadata.

## Decisions

### D1 — Use one pure attribution projection

Add a daemon-internal projection over the same `SerialPortInfo` snapshot shape used by discovery. Its result is one of:

```text
NoBinding
Binding { hw_id, ports[serial:0..3] }
Ambiguous { detail }
```

The projection first applies the existing HAND control-interface and `hw_id` rules, including collapsing repeated reports of one board. More than one distinct online `hw_id` is `Ambiguous`; USB enumeration faults and malformed HAND identities remain `device-discovery-failed`. With no online HAND board and no earlier binding, the result is `NoBinding`, even if an unrelated CH344 is attached.

With one board, collapse identical reports of the same OS port and interface, then retain every distinct USB serial port whose VID/PID is `1a86:55d5`. A new binding requires exactly four entries and exactly one each of interfaces `0`, `2`, `4`, and `6`. Map those entries directly to the four locators. Missing, distinct-port duplicate, missing-interface-metadata, and unexpected-interface cases are `Ambiguous`; two different OS ports claiming one interface are never collapsed.

The matcher never uses `port_name` for ordering or identity: it only collapses identical reports, supplies the subsequent open path, and aids diagnostics. CH344 serial and location are logged only when useful; neither affects attribution.

This deliberately trades multi-board support for a small rule that is safe under USB forwarding. Alternatives rejected: parent-hub correlation (unavailable under usbipd and platform-specific), CH344 serial matching (not unique), explicit per-port configuration (unnecessary for the accepted first-version scope), and singleton interface sorting (assigns the wrong UART after OS reordering).

### D2 — Extend DUT files through a separate channel projection

Keep the existing identity loader and `device.list` result unchanged. Add a channel-configuration projection over the same JSON files so channel fields can be validated without making `Device` grow product-specific fields. Use an optional array with at most one entry per canonical channel:

```json
{
  "alias": "front-lock",
  "hw_id": "05B8FFD649769855",
  "channels": [
    {
      "alias": "burn",
      "channel": "serial:0",
      "baud_rate": 115200,
      "data_bits": 8,
      "parity": "none",
      "stop_bits": 1,
      "flow_control": "none",
      "line_ending": "\n",
      "buffer_bytes": 4194304
    }
  ]
}
```

Only `channel` is required in an entry; `alias` is optional so line settings can change without inventing a name. Defaults are 115200 baud, 8 data bits, no parity, one stop bit, no flow control, LF line ending, and 4 MiB capacity. Support data bits 5–8, parity `none|odd|even`, stop bits `1|2`, and flow control `none|software|hardware`.

`baud_rate` is a nonzero `u32`; a valid value rejected by the driver becomes `offline` at open time. `buffer_bytes` is a positive integer fitting host `usize`, and capacities below 64 KiB are valid. Zero, negative, and overflowing values are `config-invalid`. `line_ending` is the literal UTF-8 byte sequence after JSON string decoding, with no additional escape syntax; every JSON string, including empty, is valid. Raw writes bypass it.

Canonical names and aliases are unique within a DUT. Aliases are nonempty, contain no ASCII whitespace, and cannot wholly match `^serial:[0-9]+$`; names such as `serial:x` and `my-serial:0` are ordinary aliases. Duplicate aliases/channels, unknown canonical names, and invalid values name the offending file. As with identity files, unrelated extension fields remain ignored.

Every reconciliation validates all DUT JSON files, including files for unbound DUTs. Any invalid channel configuration fails `ls`, `read`, `attach`, and `send` as `config-invalid`; successful empty listing therefore requires valid or absent configuration. The manager applies each valid snapshot atomically. An invalid new snapshot does not partially alter live workers: commands report the error while already-running workers retain their last valid settings. A valid line-setting change restarts only the affected port worker and retains its ring.

### D3 — Reconcile one binding and four independent workers

The daemon owns one optional current binding keyed by `hw_id`. A background reconciler enumerates every second; channel commands also request a fresh reconciliation rather than waiting for the next poll. Serialization through the manager prevents concurrent snapshots from applying out of order. USB enumeration and port opening never run inline on the current-thread runtime.

Each canonical channel has one blocking worker thread. The manager sends it a desired endpoint and line settings, or an offline command. The worker alone opens, reads, and writes its `serialport` handle. A short read timeout lets it observe commands; received bytes and I/O failures cross into Tokio through messages. One channel's open/read/write failure changes only that channel, except board or bridge removal, which offlines the whole binding.

A new attribution attempt with an incomplete or conflicting candidate reports `channel-attribution-ambiguous` and opens nothing. After a binding exists, board/bridge disappearance or a partial interface set produces `offline`, closes failed handles, retains rings, and retries until the complete unambiguous set returns. Duplicate or unexpected interfaces and multiple boards close active handles, mark the existing channels `offline`, and retain the binding and rings. All four channel commands report ambiguity instead of their ordinary offline behavior while the conflict persists; when the same complete unique binding returns, capture resumes into the retained rings rather than choosing replacement ports. If a later singleton binding has a different `hw_id`, it starts a new channel lifecycle with fresh rings.

No lent state or lease API is added. A future download change can introduce an internal lease transition without changing attribution or buffer ownership. Alternatives rejected: one async task using blocking serial calls (stalls every client), and one thread for all four ports (allows one faulty port to delay all channels).

### D4 — Keep one chunked ring and cursor-based attachments per channel

Use the documented 64 KiB chunk size and configured byte capacity. Each ring tracks its absolute retained start and end positions, drops whole or partial oldest chunks as necessary, and returns slices in capture order. An idle channel allocates no more than one chunk.

`read` takes a position snapshot and copies the selected tail. `attach` performs tail selection and subscription registration under the same manager lock: the subscriber starts at the exact end of its replay, so bytes arriving concurrently belong either to replay or live delivery, never both or neither.

Each attachment owns a cursor and an outgoing queue with a fixed 4 MiB delivery bound. A stalled client must not block capture or other clients; when its queued bytes would exceed 4 MiB, the daemon closes only that attachment and reports `channel-client-too-slow`. Unbounded queues are rejected because four continuous UARTs could otherwise exhaust daemon memory. Blocking the capture path is rejected because it would punish every client for one slow consumer.

### D5 — Turn the existing connection loop into ordered request/stream handling

Keep newline-delimited JSON-RPC 2.0 and the existing protocol version. Refactor connection handling so one writer path serializes ordinary responses and attachment notifications. Before attach, the loop behaves as today. An accepted `channel.attach` receives an internal success response containing `dut` and canonical `channel`, then the connection enters attachment mode.

In attachment mode, `tokio::select!` reads client lines and receives outgoing captured chunks. Client `channel.input` notifications carry only `{ "data": "<base64>" }`; the connection already determines the destination. Daemon `channel.data` notifications carry:

```json
{
  "jsonrpc": "2.0",
  "method": "channel.data",
  "params": {
    "dut": "front-lock",
    "channel": "serial:0",
    "data": "Ym9vdA=="
  }
}
```

Other requests on an already dedicated attachment connection are `invalid-request`, keeping its state unambiguous. Ordinary connections continue to support multiple requests. All domain failures use the existing `-32000` server error code and structured `error.data`.

The method parameters are:

| Method | Parameters |
|---|---|
| `channel.list` | omitted, or `{ "dut": "front-lock" }` |
| `channel.read` | `{ "dut"?, "channel": "burn", "tail": "4k" }` |
| `channel.attach` | `{ "dut"?, "channel": "burn", "tail": "4k" }` |
| `channel.send` | `{ "dut"?, "channel": "burn", "data": "<base64>", "append_line_ending": true }` |

`tail` uses the CLI spelling. The CLI rejects malformed values before startup; the daemon rejects malformed IPC values as `invalid-request` and clamps a valid oversized tail to retained history. `channel.send` uses `append_line_ending: false` for raw mode. Add base64 using the standard engine; do not put arbitrary UTF-8 or byte arrays on the wire. Adding methods and notifications is backward-compatible, so `PROTOCOL_VERSION` remains `1`.

### D6 — Keep the CLI synchronous and thin

Add a `channel` clap group and shared parameter/value parsers. Extend the blocking client with parameterized calls and a dedicated attachment mode; do not add Tokio to `crates/hand`.

For attach, open the record file before issuing the request. After the success response, split socket ownership between a blocking stdin writer thread and the main response/notification reader. Stdin chunks are base64 `channel.input` notifications. Received `channel.data` is decoded once and sent both to the selected stdout renderer and the optional record writer. Raw stdout and record files receive identical bytes; JSON mode affects stdout only.

The CLI does not enumerate USB, open serial ports, apply line endings itself, or retain capture history. Closing either attachment direction closes the dedicated connection and joins the input thread. Broken stdout pipes detach quietly; malformed daemon payloads and mid-stream failures use structured stderr diagnostics and nonzero exit status.

### D7 — Add explicit domain errors and deterministic result contracts

Add `channel-attribution-ambiguous`, `channel-not-found`, `channel-offline`, and `channel-client-too-slow` to the shared error enum with literal wire-string tests. Reuse `config-invalid`, `device-discovery-failed`, `invalid-request`, and `ipc-unavailable` at their existing layers.

Keep the JSON result shapes narrow and exact:

- list: `{ "channels": [{ "dut", "channel", "alias", "transport", "state" }] }`
- read: `{ "dut", "channel", "data" }`
- send: `{ "dut", "channel", "sent" }`
- attach acknowledgement: `{ "dut", "channel" }`, consumed by the CLI rather than printed

Canonical channel names appear in every result even when the caller used an alias. Table and JSON renderers receive a complete successful result, preventing partial output after an attribution or configuration failure.

### D8 — Test through fakes and reserve hardware for acceptance

Separate host enumeration and serial I/O behind daemon traits. Unit tests construct `SerialPortInfo` values for shuffled interfaces, identical-report collapse, distinct-port duplicate/missing ports, multiple boards, repeated CH344 serials, and replacement `hw_id`s. Ring tests cover exact capacity, wrap order, every tail form, and attach replay/live boundaries. Configuration tests cover defaults, aliases, all line settings, and atomic rejection.

Daemon tests use fake channel backends for open failure, bytes, writes, offline recovery, conflicting-snapshot close/offline/ring-retention and same-board recovery, multiple attachments, slow consumers, and notification closure. IPC tests pin exact method names, notification shapes, base64 round trips, and domain errors. CLI tests use a stand-in endpoint for argument rejection, table/JSON output, raw bytes, JSONL, stdin input, and recording.

Real-board acceptance uses one HAND/CH344 and verifies interface-to-locator identity with distinguishable bytes, continuous capture across clients, two attachments, raw writes, occupied-port retry, board/bridge unplug, and a simulated ambiguous snapshot. Native macOS and Windows acceptance remains required before claiming those platforms; missing interface metadata must fail closed rather than invoke a naming fallback.

## Risks / Trade-offs

- [Single-board binding rejects valid multi-board setups] → This is the accepted scope; fail as `channel-attribution-ambiguous` and defer any explicit multi-board configuration.
- [A transient partial USB enumeration is ambiguous for new bindings] → Never bind it; an established binding instead becomes `offline`, retries every second, and retains buffers until a complete snapshot recovers.
- [Interface metadata differs by driver or platform] → Accept only `{0,2,4,6}` and fail closed; validate native platforms before broadening support.
- [One-second polling delays hotplug recovery] → Commands force fresh reconciliation, while the bounded poll interval avoids platform-specific notification infrastructure.
- [Base64 and JSONL add streaming overhead] → Keep base64 only at IPC/JSON boundaries and raw bytes at the default CLI/file boundaries; this is adequate for the first serial-log workflow.
- [A quiet port can conceal a mux transition] → Do not infer `offline`; mux-aware state waits for an authoritative board control link.
- [Live configuration reload can restart a worker] → Apply valid snapshots atomically, preserve rings, and never partially apply an invalid edit.

## Migration Plan

This is additive to the CLI, IPC, and DUT JSON files. Existing identity-only files receive four default channels when their board is uniquely bound. No capture or binding state is persisted. After upgrading, stop an older running daemon so the new binary can serve the added methods; stopping it intentionally discards old in-memory buffers.

Rollback stops the daemon and removes the new command surface; existing device and daemon commands remain compatible. Configuration channel fields are ignored by the older identity-only discovery implementation, so no configuration migration is needed.
