# Tasks — add-download-success-evidence

## 1. Contracts

- [x] 1.1 `crates/contracts/src/document.rs`: add `pub struct SuccessEvidence` with `stdout` and
  `stderr` as `Option<String>`, both `#[serde(default, skip_serializing_if = "Option::is_none")]`,
  and give `Target` a `success: Option<SuccessEvidence>` member with the same attributes so a target
  that declares none serializes exactly as before. The type is not `deny_unknown_fields`, so a
  member this build does not implement validates.

  Verify: `cargo test -p hand-contracts`, and a target without `success` still matches the pinned
  literal in `channel_lend_document_shape_is_exact`.

- [x] 1.2 `crates/contracts/src/channel.rs`: extend `channel_lend_document_shape_is_exact` with one
  case whose target declares `success`, proving the member crosses the lease answer and that the
  undeclared members stay omitted.

## 2. The loader

- [x] 2.1 `crates/daemon/src/plugin.rs`: give the private `TargetFile` a `success: Present` member
  (the `Present` newtype keeps absence, an explicit `null` and a wrong type apart), add
  `check_download_success` and call it from `check_download_target` before the `Target` is built.
  Absent is `None`; not an object, an object naming no stream, a non-string member and a blank
  member are each `config-invalid` naming the document and what the author has to fix.

  Verify: `cargo test -p hand-daemon plugin`.

- [x] 2.2 `crates/daemon/src/plugin.rs` tests: absent reports `None`; a valid object reports one
  stream and both; `success` as `null`/string/array/number is refused; `{}` is refused; a blank and
  a non-string member are refused by name; an unimplemented member inside `success` is ignored.

## 3. The command

- [x] 3.1 `crates/hand/src/download.rs`: add `EVIDENCE_TAIL_BYTES` (1 KiB), `carries` (a
  case-sensitive byte substring over the last `EVIDENCE_TAIL_BYTES` of a stream) and
  `missing_evidence` (the `device-provision-failed` wording naming the target, the stream, the text
  and status `0`). `run_child` now takes the `Target` it runs, and on the exit-`0` path it judges
  the declared evidence before returning success; an `Err` there gives the post-hook rule for free
  because `execute` only calls the post-hook after `run_child` returns `Ok`.

- [x] 3.2 `crates/hand/src/download.rs` tests: the verdict is credited inside the tail and a
  verdict pushed out of it is not; the window boundary is a hard cut; a stream shorter than the
  window is searched whole; case is significant and line endings are not required; every declared
  stream carries its own evidence and the streams are not interchangeable; an undeclared stream is
  not consulted; the failure names the target, the stream, the text, the status and the window.

## 4. Integration

- [x] 4.1 `crates/hand/tests/download.rs`: four end-to-end cases through the fake programmer - a
  declared evidence present in the output succeeds and reaches the post-hook; an exit `0` without
  it fails `device-provision-failed`, keeps stdout empty, quotes the programmer and skips the
  post-hook; the same verdict buried under later output fails; a target that declares no evidence
  is not compared.

## 5. Documentation

- [x] 5.1 `crates/hand/src/skill.md`: the download section explains `success`, that it is optional,
  the 1 KiB tail, the literal case-sensitive match, the advice to declare the tool's own verdict
  rather than a generic word and to leave the line ending out, and the case the member cannot
  cover.
- [x] 5.2 `doc/design.md`: the download paragraph names the evidence rule and where it sits in the
  sequence.

## 6. Verification

- [x] 6.1 Run the host gates from the repository root: `cargo fmt --check`,
  `cargo clippy --workspace --all-targets -- -D warnings`, `cargo test --workspace`,
  `cargo doc --workspace --no-deps --document-private-items`. On Linux set `TMPDIR=/tmp`.

  OUTPUT: run on native Windows against commit `9c06401` plus the lease-answer evidence check:
  `cargo fmt --check` exit 0; `cargo clippy --workspace --all-targets -- -D warnings` exit 0;
  `cargo doc --workspace --no-deps --document-private-items` exit 0; `cargo test --workspace
  --no-fail-fast` passed every suite except one pre-existing Windows daemon-cleanup flake in
  `hand --test call` (a different case each run, "cleanup failed: the daemon still reports running
  after shutdown", passing when re-run), including the new `check_evidence` unit test and the new
  `a_lend_whose_evidence_cannot_be_enforced_still_releases` integration case.

- [x] 6.2 Bench verification on the D13x board with the real programmer. Write the evidence into the
  bench document, put the board in upgrade mode, and run the flash twice: once so the programmer
  prints its verdict and the run succeeds, and once with the board left out of upgrade mode so
  `upgcmd` exits `0` without flashing and the run fails. Record the report, the exit status and the
  failure message for both.

  OUTPUT: run on the D13x bench (hw_id `08DBBFF88E249747`, `serial:3` = COM10) with the bench
  document's `"success": {"stdout": "successfully!"}` and the new daemon/CLI. Negative half: with
  the board out of upgrade mode, `hand download
  output/d13x_dcx36_rt-thread_dcx36/images/d13x_dcx36_v1.0.23.img --target burn --json` exited `1`,
  stdout empty, stderr `{"kind":"device-provision-failed","message":"the programmer exited with
  status 0, but its stdout does not carry the download target `burn`'s success evidence
  `successfully!` in its last 1024 bytes; stdout (last 2000 bytes): [ERROR ]: upgcmd()3012:
  No uart device connected: g_uart_conn_state = 0.\r\n\r\n","hint":"the image was not flashed; the
  channel was released"}`, and `serial:3` returned to `capturing`. Positive half: with the board in
  BROM upgrade mode (`aicupg` on `serial:3`, `A` handshake present), the same command exited `0`
  and reported the eleven members with `exit_code: 0`, `stdout` ending
  `Burn C:\Users\lin\source\dcx\dcx_d13x\luban-lite\output/d13x_dcx36_rt-thread_dcx36/images/d13x_dcx36_v1.0.23.img
  successfully!\r\nUsed time: 548.6 sec, Speed: 54615.99 B/s 53.34 KB/s 0.05 MB/s\r\n`, so the
  evidence matched in the tail and the flash completed. A run against the stale daemon left
  running from the pre-change install (`C:\Users\lin\.hand\hand.exe`) still reported success for
  the same `No uart device connected` output: the known limitation recorded in design D5 (a stale
  daemon drops `success` from the lease answer) and the recovery remains `hand daemon stop`.
