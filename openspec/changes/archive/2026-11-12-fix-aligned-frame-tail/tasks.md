# Tasks

## 1. The configuration

- [x] 1.1 Set `CFG_TUD_CDC_EP_BUFSIZE` in `port/tusb_config.h` to the full-speed packet size, 64, keep both FIFOs at 256, and replace the comment that argues for 256 with what the packet-per-transfer shape is for and why a larger transfer strands a full-packet tail.
  **Verify:** `grep -n 'CFG_TUD_CDC_EP_BUFSIZE\|CFG_TUD_CDC_RX_BUFSIZE\|CFG_TUD_CDC_TX_BUFSIZE' port/tusb_config.h` shows 64, 256, 256, and the comment names the stranded tail
- [x] 1.2 Add `tools/test_usb_config.c`, which includes `port/tusb_config.h` (it holds only defines) and asserts the transfer size equals the full-speed packet, is not larger than either FIFO, and that the ring's capacity is a whole number of packets — wire it into `tools/test_port.sh` as its own compiled unit.
  **Verify:** `bash tools/test_port.sh 2>&1 | grep -E '^usb_config: [0-9]+ checks PASS'`, and setting the transfer size back to 256 makes the suite exit non-zero
- [x] 1.3 Prove the pin bites: change the value back to 256 in a scratch copy, run the suite, restore, and report both exit codes.
  **Verify:** the report gives a non-zero exit for the mutation and zero after restoring

## 2. The board

- [x] 2.1 Flash the image and send frames of exactly 64, 128 and 192 bytes, each with no further byte written, and assert each is answered.
  **Verify:** `/tmp/team/usb-tail/bench_tail.py` prints one answer per length and no timeout
- [x] 2.2 Send frames of exactly 63, 65 and 127 bytes the same way, and assert each is answered, so the rule is shown to be the packet and not the tail length.
  **Verify:** `/tmp/team/usb-tail/bench_tail.py` prints one answer per length and no timeout
- [x] 2.3 Send a 4608-byte frame with no further byte and assert the answer is complete and not truncated, because that length is a whole number of packets.
  **Verify:** `/tmp/team/usb-tail/bench_tail.py` reports the answer's length and the expected error kind for an unimplemented method
- [x] 2.4 Measure both directions: a maximally sized `fs.put` (inbound) and an `fs.get` of 4096 bytes (outbound), once on the pre-change image and once on the new one, and add all four figures to the `port/tusb_config.h` comment task 1.1 rewrites — the replacement comment has to carry them, since the old one cited `docs/dual-core.md`, a file this repository does not have.
  **Verify:** the report quotes four figures (two directions, before and after), and `grep -n 'dual-core' port/tusb_config.h` prints nothing
- [x] 2.5 After the change, verify the REPL still answers on its interface and `hand device status` still reports the board, since the define is shared by both CDC instances.
  **Verify:** the REPL prints an answer and `hand device status` prints the board's serial, firmware and uptime

## Workflow follow-up

- Archive `fix-aligned-frame-tail` after the bench group passes.
- The stall was found by the `add-file-store` bench on board DD8FF4B190955835; that
  change's `tasks.md` recorded it as an open finding outside its boundary, and its
  probe (`/tmp/team/fs-store/bench_fs.py`) avoids the aligned lengths.
- The instrument the bench tasks name is `/tmp/team/usb-tail/bench_tail.py`: it writes one
  frame of a chosen length, writes nothing after it, and reports the answer or the timeout
  against the wire format's one-second budget. It is throwaway tooling, outside the
  repository.
