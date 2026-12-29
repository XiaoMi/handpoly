/*
 * Copyright (C) 2026 Xiaomi Corporation
 *
 * SPDX-License-Identifier: Apache-2.0
 */

/*
 * Worker-owned diagnostic capture driver (diag builds only).
 *
 * Compiled only when HAND_DAP_DIAGNOSTIC_CAPTURE is defined (CMake option,
 * default OFF). The driver is diagnostic: no DAP decision ever depends on
 * its state, and a capture failure cannot alter SWD behaviour. All state is
 * worker-local; there is no cross-core publication and no locking. The
 * vendor commands are executed synchronously by the worker through the same
 * dap_query.c validator that runs every other DAP command, upstream
 * DAP.c and per-request budgets untouched.
 *
 * Wire protocol (responses are explicit little-endian, never struct copies;
 * every response fits one 64-byte packet):
 *
 *  0x80 arm:   request  [0x80, mode, filter_request, limit_lo, limit_hi]
 *              response [0x80, status]   status 0 = OK, 1 = rejected
 *              Rejected while a strobe or control run is in flight (one
 *              measurement at a time; they share the filter).
 *              mode 0 = OFF (release hardware, frames retained), 1 = ACK
 *              window, 2 = data-tail window, 3 = mid-data window (skip 28
 *              rises). filter_request matches the DAP
 *              request byte (0x02 DP IDCODE read, 0x0E RDBUFF read); 0 =
 *              any. limit bounds the strobe (1..65535 matching transfers).
 *              Requires turnaround == 1 (the PIO edge counts 9/42 are
 *              turnaround-1 constants; other turnarounds are rejected
 *              instead of silently misaligned).
 *
 *  0x81 read:  request  [0x81, selector]  0 = stats, 1 = last success,
 *              2 = first failure
 *              0x81 selector 3 returns the decode metadata (32 bytes):
 *                [0x81, 3, mode, div_valid, u32 clk_sys_hz,
 *                 u32 window_cycles, u32 samples, u32 holes,
 *                 u32 requested_clock_hz, u32 actual_clock_hz,
 *                 u32 capture_div]
 *              Sample k of word w (w < word_count) sits at
 *              sys-cycle (17*w + k) * capture_div relative to the first
 *              sample; the window therefore executes 136 cycles and the
 *              last sample is at 135, not 136 (7 inter-word holes at
 *              w = 1..7). The host must read this metadata rather than
 *              assume a clk_sys.
 *
 *              frame flags: bit0 valid, bit1 complete, bit2 data32_uncertain
 *              (set whenever raw_ack is not OK: the backend has already
 *              clocked the protocol back-off, so data32 is not payload).
 *
 *              0x81 selector 4 = probe-side PIO0 snapshot (64 bytes, layout
 *              in the selector comment above); selector 5 = arm the one-shot
 *              snapshot for the next data-phase read and replay [0x81, 5].
 *              The snapshot reads only RP2350 registers (PIO0, IO mux, pads)
 *              and is taken while the read is in flight; it is diagnostic
 *              evidence and it perturbs that one transfer's timing.
 *
 *              stats response (32 bytes):
 *                [0x81, 0, flags, mode,
 *                 u32 attempts, u32 armed_transfers, u32 missed_arm,
 *                 u32 armed_failures, u32 control_transfers,
 *                 u32 control_failures, u32 dropped_incomplete]
 *              frame response (61 bytes):
 *                [0x81, sel, flags, mode, request, raw_ack, final_status,
 *                 parity_bit, word_count,
 *                 u32 seq, u32 requested_clock_hz, u32 actual_clock_hz,
 *                 u32 capture_div, u32 data32, 8 * u32 words]
 *              flags: bit0 valid, bit1 complete. raw_ack is the ACK the
 *              target drove before the local parity check replaces it with
 *              DAP_TRANSFER_ERROR (ack_before_parity); data32/parity_bit are
 *              the transfer's own data view for misvalue comparison.
 *              requested_clock_hz is probe_swclk_hz() at capture time;
 *              actual_clock_hz mirrors the probe divider rounding from the
 *              real clk_sys (never faster than requested). capture_div is
 *              the cap SM divider in sys cycles per sample. There is no
 *              fabricated absolute time: the decoder applies the documented
 *              model (16 samples per word, one SM-cycle hole between words,
 *              sample spacing = capture_div sys cycles).
 *
 *  0x82 control (bias measurement): request [0x82, filter_request,
 *              limit_lo, limit_hi], response [0x82, status]. Runs the same
 *              matching/filter WITHOUT arming the capture, for exactly
 *              `limit` matching transfers; failures are counted in
 *              after_transfer, so a failure on the LAST counted transfer is
 *              included (the counter window closes after the transfer, not
 *              when it starts). limit 0 is rejected. Rejected while a strobe
 *              is active.
 */

#pragma once

#include <stdbool.h>
#include <stdint.h>

#define HAND_CAP_WORDS (8U)

#define HAND_CAP_MODE_OFF (0U)
#define HAND_CAP_MODE_ACK (1U)  /* skip 9 rises: a0,a1,a2 (+gap)      */
#define HAND_CAP_MODE_TAIL (2U) /* skip 42 rises: d30,d31,parity      */
/* skip 28 rises = 8 request + 1 turnaround + 3 ack + 16 data: the first
 * in-window rise is the 29th, i.e. the middle of the data phase. The window
 * is four bit periods wide (same budget as ACK), so the host must decode
 * from the reported rise count/timing rather than assume five bits. */
#define HAND_CAP_MODE_MID (3U)

#define HAND_CAP_READ_STATS (0U)
#define HAND_CAP_READ_LAST_SUCCESS (1U)
#define HAND_CAP_READ_FIRST_FAILURE (2U)
#define HAND_CAP_READ_TIMING (3U)
/* 64-byte probe-side PIO0 snapshot taken during the data phase of the next
 * read. Layout: [81,4,flags,0] then 15 little-endian words
 *   0 pio_ctrl (SM_ENABLE)   1 gpiobase        2 dbg_padoe   3 dbg_padout
 *   4 active SM PC           5 pinctrl         6 shiftctrl   7 execctrl
 *   8 clkdiv                 9 gpio16 ctrl    10 gpio16 status
 *  11 gpio17 ctrl           12 gpio17 status  13 pads16     14 pads17
 * flags bit0 = a snapshot has been stored, bit1 = one is still pending.
 * See pio_snap.h for what the snapshot can and cannot prove. */
#define HAND_CAP_READ_PIOSNAP (4U)
/* Payload of selector 4 (15 words) plus the 4-byte header. */
#define HAND_CAP_SNAP_BYTES (60U)
#define HAND_CAP_SNAP_RESP (HAND_CAP_SNAP_BYTES + 4U)
/* Arm the one-shot snapshot for the next data-phase read: replays [81,5]. */
#define HAND_CAP_SNAP_ARM (5U)

#define HAND_CAP_STATUS_OK (0U)
#define HAND_CAP_STATUS_REJECTED (1U)

/* Vendor arm: strobe re-arms before every matching transfer until the first
 * failure or `limit` transfers, retaining the last success frame. clock_hz
 * is recorded verbatim in the frames (probe_swclk_hz() at arm time). */
uint8_t hand_dap_capture_arm(uint8_t mode, uint8_t filter_request, uint16_t limit,
                             uint8_t turnaround, uint32_t clock_hz);

/* Unarmed control run of exactly `limit` matching transfers. */
uint8_t hand_dap_capture_control(uint8_t filter_request, uint16_t limit);

/* Vendor read; returns the response length (0 on bad selector), bounded by
 * response_cap. */
uint16_t hand_dap_capture_read(uint8_t selector, uint8_t *response, uint16_t response_cap);

/* Diagnostic snapshot hook, called from probe_read_bits33() between queueing
 * the READ commands and consuming the RX words. wanted() consumes the one-shot
 * request and returns true at most once per 0x81 selector 5. */
bool hand_dap_capture_snapshot_wanted(void);
void hand_dap_capture_snapshot_store(const void *buf, uint16_t len);

/* Session boundary: clears frames and counters when the epoch changes.
 * Called from the DAP Connect path; abort (below) keeps frames so a failed
 * strobe can still be read out. */
void hand_dap_capture_session(uint32_t epoch);

/* Full worker/query (re)initialization: clears frames, counters, mode and
 * releases the hardware. Called from hand_dap_query_init(), which runs at
 * worker start and on every epoch change (USB reset/open), so no previous
 * session's capture state can leak into a new one. */
void hand_dap_capture_reset(void);

/* Release hardware, keep frames/counters. Probe abort/disconnect path. */
void hand_dap_capture_abort(void);

/* Hot-path hooks, worker context only, called from sw_dp_pio.c. All clock
 * math uses the live clk_sys (hal_cap_sys_hz) and the live probe clock;
 * a clock change after arming is picked up per transfer. */
void hand_dap_capture_on_transfer(uint32_t request);
void hand_dap_capture_after_transfer(uint32_t request, uint8_t raw_ack, uint8_t final_status,
                                     uint32_t data32, uint8_t parity_bit);
