# Dual-core io round

How core 0's io task spends one round: the USB work, the REPL bridge, the DAP
handoff and, since `carry-channels-on-control-link`, the control link's stream
frames. This page states the final decisions; the wire format itself is owned by
`openspec/specs/control-link/spec.md` and the stream behaviour by the
`control-link-protocol` capability.

## The round

The io task is one of two static tasks on core 0 (the other is the DAP worker;
same priority, time slicing on). A round repeats until nothing is left to move,
then sleeps on a task notification bounded by one tick (`src/main.c`):

1. `hand_ctl_poll()` — flushes the control link's queued outputs through the
   CDC interface.
2. `hand_stdio_bridge_stdout_pump()` — moves the VM's output ring into the open
   `repl:0` stream's frames; `hand_stdio_bridge_stdin_push()` moves inbound
   `stream.write` bytes the other way, into the VM's stdin ring.
3. A mode request from the script is handed to the DAP worker.
4. The control link is served (`ctl_service()`), which is where the stream work
   lives — see below.
5. When nothing in the round moved anything, the task sleeps.

## The control link's share: responses and stream frames alternate

One service pass drains the control link's input one 256-byte chunk at a time
and answers it, alternating with stream frames: after each chunk the round
pumps at most one `stream.data` frame per open stream, so a busy request stream
and a busy capture share the round frame by frame and neither waits for the
other to drain. Two bounds keep the sharing fair:

- **Whole frames.** A stream frame is built only when the output arena can take
  one of the largest size whole (`hand_ctl_link_stream_admit`), and it is
  queued whole or not at all — the same whole-output rule the responses
  already follow, so the host never sees one frame's bytes inside another.
- **A byte quota per round.** Streams may queue at most
  `HAND_CTL_STREAM_ROUND_QUOTA` (1024) bytes per round
  (`port/ctl_link.h`), counted from `hand_ctl_link_round_begin()`; a response
  is offered before the frames of the same step, so it keeps priority when both
  are pending and only one fits. A frame that waits stays whole in the
  stream's buffer and goes out in a later round.

A stream's bytes come from a fixed per-stream buffer (`port/stream_buf.c`)
that the uart's receive interrupt fills; one frame carries at most
`HAND_STREAM_FRAME_DATA_MAX` (512) bytes of it. A `stream.write` request
pushes to the transmit FIFO one slot at a time and reports what it took.

## Measured bounds

Filled from the bench run of `carry-channels-on-control-link` (task 4.2 of
that change; numbers on the `pico2`, GPIO4 wired to GPIO5):

- `fs.put` of 40 KB in 4 KB blocks while `uart:0` captures: 41031 bytes in
  0.58 s (about 71 KB/s over the control link's USB CDC; the link's speed is
  the USB's, not the pin UART's), with every capture byte sent during the
  transfer still reaching the ring.
- `ping` round trip during continuous `uart:0` capture: 0.01-0.11 s across
  three samples under a send every 50 ms, far inside the 1 s exchange budget.
