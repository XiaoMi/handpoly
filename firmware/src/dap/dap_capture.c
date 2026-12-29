/*
 * Copyright (C) 2026 Xiaomi Corporation
 *
 * SPDX-License-Identifier: Apache-2.0
 */

/*
 * Worker-owned diagnostic capture driver (diag builds only).
 *
 * See dap_capture.h for the wire protocol and invariants. This file is
 * compiled only when HAND_DAP_DIAGNOSTIC_CAPTURE is defined: default
 * (release) builds contain no capture code at all, and vendor commands
 * 0x80/0x81/0x82 stay rejected by the dap_query.c default branch exactly as
 * before.
 *
 * State is worker-local single-context: the hooks run from sw_dp_pio.c's
 * SWD_Transfer (same task as the vendor queries), so no locking, no
 * seqlock, no cross-core reads. Hot-path functions are HAND_DAP_RAM_FUNC;
 * nothing here may block, touch USB, or disable interrupts.
 *
 * Clock model: all window/divider math uses the real clk_sys from the HAL,
 * never a compiled-in frequency. The window is 136 sys cycles long (128
 * samples + 8 word-boundary holes) and the required coverage differs per
 * mode, so the divider is computed per mode instead of sharing one span:
 *
 *  - ACK window: the window starts at most one bit period after the
 *    capture program is armed, and the three ACK bits span two more, so
 *    4.0 bit periods cover it.
 *  - MID window: same 4.0 bit periods as ACK. The window starts right after
 *    the 28th rise (8 request + 1 turnaround + 3 ack + 16 data), so its
 *    first possible captured rise is the 29th. Four bit periods cover four
 *    rises deterministically; whether the 33rd rise (the fifth bit) falls
 *    inside depends on the arm phase, and the frame reports the real rise
 *    count and timing instead of claiming a fixed bit range.
 *  - TAIL window: data30/data31/parity are issued as separate PIO commands,
 *    and the dispatcher/push gap between the read32 command and the parity
 *    command adds roughly 2.75 bit periods on top of the same 4.0. That
 *    gap was measured on the generated program at 5 MHz in the cycle-exact
 *    simulation (82 sys cycles there); it is a property of that specific
 *    command pair, not a general constant. 5.5 bit periods cover it.
 *
 * The "actual" SWCLK in the frames mirrors probe.c's documented divider
 * rounding (never faster than requested) and is computed from the same real
 * clk_sys.
 */

#include <string.h>

#include "probe.h"
#include "cap_hal.h"
#include "dap_capture.h"
#include "dap_le.h"
#include "dap_ram.h"

/* Upstream DAP.h values, kept local so this file needs no CMSIS headers. */
#define HAND_CAP_TRANSFER_OK (1U)
#define HAND_CAP_TRANSFER_ERROR (8U)

/* Bounded drain: the capture window is shorter than the remaining transfer
 * tail, so the SM has normally parked long before SWD_Transfer returns.
 * This fixed try count is the absolute bound; no timer, no cycle counter. */
#define HAND_CAP_DRAIN_TRIES (64U)

/* Window length in sys cycles: 128 samples + 8 one-cycle holes. */
#define HAND_CAP_WINDOW_SYS (136U)
#define HAND_CAP_SAMPLES (128U)
#define HAND_CAP_HOLES (8U)

/* Coverage bound in bit periods, per mode.
 *
 * ACK window: the start offset is one bit period and the three ACK bits span
 * two more, so 4.0 bit periods cover the window (5 MHz -> div 1, 1 MHz ->
 * div 5). These are exactly the two dividers validated by the cycle-exact
 * simulation against the real generated programs.
 *
 * TAIL window: data30/data31/parity come from separate PIO commands, and
 * the dispatcher/push gap between the read32 command and the parity command
 * is much longer than one bit period; 5.5 bit periods cover it (5 MHz ->
 * div 2, 1 MHz -> div 7). The simulation re-validates that the N=42 skip
 * still lands on data30 at both dividers. */
#define HAND_CAP_ACK_SPAN_NUM (4ULL)
#define HAND_CAP_ACK_SPAN_DEN (1ULL)
/* MID uses the ACK budget: 4.0 bit periods (5 MHz -> div 1, 1 MHz -> div 5). */
#define HAND_CAP_MID_SPAN_NUM HAND_CAP_ACK_SPAN_NUM
#define HAND_CAP_MID_SPAN_DEN HAND_CAP_ACK_SPAN_DEN
#define HAND_CAP_TAIL_SPAN_NUM (11ULL)
#define HAND_CAP_TAIL_SPAN_DEN (2ULL)

/* Rises the capture counts before the window opens, per mode. ACK: 8 request
 * + 1 turnaround. MID: + 3 ACK + 16 data. TAIL: + 3 ACK + 30 data. */
#define HAND_CAP_ACK_SKIP (9U)
#define HAND_CAP_MID_SKIP (28U)
#define HAND_CAP_TAIL_SKIP (42U)

typedef struct {
    uint8_t valid;    /* frame holds a capture (armed and drained) */
    uint8_t complete; /* all 8 words pushed by the program */
    uint8_t mode;
    uint8_t request; /* DAP request byte (filter domain) */
    uint8_t raw_ack; /* ACK the target drove, before the local parity
                      * check replaces it with DAP_TRANSFER_ERROR */
    uint8_t final_status;
    uint8_t parity_bit;
    uint8_t word_count;
    uint32_t seq;
    uint32_t requested_clock_hz; /* probe_swclk_hz() when captured */
    uint32_t actual_clock_hz;    /* clock implied by the probe divider */
    uint32_t capture_div;        /* cap SM divider: sys cycles per sample */
    uint32_t data32;             /* transfer's own data view; see
                                  * data32_uncertain in the response flags */
    uint32_t words[HAND_CAP_WORDS];
} cap_frame_t;

static struct {
    uint8_t mode; /* 0 off, 1 ack, 2 tail, 3 mid */
    uint8_t strobe_active;
    uint8_t armed;
    uint8_t filter_request; /* 0 = any */
    uint16_t limit_left;
    uint32_t requested_clock_hz;
    uint32_t actual_clock_hz;
    uint32_t capture_div;
    /* unarmed control run (bias measurement) */
    uint8_t control_run;
    uint8_t control_active; /* a matching transfer is in flight */
    uint16_t control_remaining;
    uint32_t control_transfers;
    uint32_t control_failures;
    /* strobe counters: attempts = matching transfers seen; armed_transfers
     * = attempts that actually armed; missed_arm = refused by the idle/
     * SWCLK-low guard. attempts == armed_transfers + missed_arm. */
    uint32_t attempts;
    uint32_t armed_transfers;
    uint32_t missed_arm;
    uint32_t armed_failures;
    uint32_t dropped_incomplete;
    uint32_t seq;
    uint32_t last_epoch;
    int have_epoch;
    cap_frame_t last_success;
    cap_frame_t first_failure;
    /* Diagnostic PIO0 snapshot (0x81 selector 4/5); probe-side only. */
    uint8_t snap_wanted;
    uint8_t snap_valid;
    uint16_t snap_len;
    uint8_t snap_buf[HAND_CAP_SNAP_BYTES];
} cap;

static void cap_clear_snapshot(void) {
    cap.snap_wanted = 0U;
    cap.snap_valid = 0U;
    cap.snap_len = 0U;
    memset(cap.snap_buf, 0, sizeof(cap.snap_buf));
}

static void cap_clear_frames(void) {
    memset(&cap.last_success, 0, sizeof(cap.last_success));
    memset(&cap.first_failure, 0, sizeof(cap.first_failure));
}

/* Mirror probe.c's documented rounding: div256 = ceil(sys*256/(4*hz)) so
 * the generated SWCLK is never faster than requested; the achievable clock
 * is sys / (4 * div256 / 256). */
static uint32_t cap_actual_hz(uint32_t requested_hz) {
    uint64_t const sys256 = (uint64_t)hal_cap_sys_hz() * 256ULL;
    uint64_t const den = 4ULL * requested_hz;
    if (requested_hz == 0U || sys256 == 0U) {
        return 0U;
    }
    uint64_t const div256 = (sys256 + den - 1ULL) / den;
    if (div256 == 0ULL) {
        return 0U;
    }
    return (uint32_t)(sys256 / (4ULL * div256));
}

static void cap_refresh_clock(uint8_t mode, uint32_t requested_hz) {
    cap.requested_clock_hz = requested_hz;
    cap.actual_clock_hz = cap_actual_hz(requested_hz);
    uint64_t const sys = hal_cap_sys_hz();
    /* Size the window in bit periods of the clock the probe can actually
     * generate, not the requested one: the divider only ever rounds the
     * SWCLK down, so a window sized from `requested` would be marginally
     * shorter than the ACK/TAIL coverage bound in real bit periods. */
    uint32_t const hz = cap.actual_clock_hz != 0U ? cap.actual_clock_hz : requested_hz;
    uint32_t div = 1U;
    if (hz != 0U && sys != 0U) {
        uint64_t span_num;
        uint64_t span_den;
        if (mode == HAND_CAP_MODE_TAIL) {
            span_num = HAND_CAP_TAIL_SPAN_NUM;
            span_den = HAND_CAP_TAIL_SPAN_DEN;
        } else if (mode == HAND_CAP_MODE_MID) {
            span_num = HAND_CAP_MID_SPAN_NUM;
            span_den = HAND_CAP_MID_SPAN_DEN;
        } else {
            span_num = HAND_CAP_ACK_SPAN_NUM;
            span_den = HAND_CAP_ACK_SPAN_DEN;
        }
        uint64_t const num = span_num * sys;
        uint64_t const den = span_den * (uint64_t)HAND_CAP_WINDOW_SYS * hz;
        div = (uint32_t)((num + den - 1ULL) / den);
        if (div < 1U) {
            div = 1U;
        }
        if (div > 255U) {
            div = 255U;
        }
    }
    cap.capture_div = div;
    hal_cap_sm_set_div(cap.capture_div);
}

uint8_t hand_dap_capture_arm(uint8_t mode, uint8_t filter_request, uint16_t limit,
                             uint8_t turnaround, uint32_t clock_hz) {
    if (mode == HAND_CAP_MODE_OFF) {
        /* Stop the strobe and release the hardware; frames and any active
         * control run (a software-only measurement) stay untouched. */
        cap.mode = 0U;
        cap.strobe_active = 0U;
        cap.armed = 0U;
        hal_cap_pio_release();
        return HAND_CAP_STATUS_OK;
    }
    if ((mode != HAND_CAP_MODE_ACK && mode != HAND_CAP_MODE_MID && mode != HAND_CAP_MODE_TAIL) ||
        limit == 0U || turnaround != 1U) {
        return HAND_CAP_STATUS_REJECTED;
    }
    if (cap.strobe_active != 0U || cap.control_run != 0U) {
        /* One measurement at a time: a re-arm while a strobe or control run
         * is in flight would clobber the shared filter and pending frame. */
        return HAND_CAP_STATUS_REJECTED;
    }
    if (!hal_cap_pio_claimed() && !hal_cap_pio_claim()) {
        return HAND_CAP_STATUS_REJECTED;
    }
    cap.mode = mode;
    cap.filter_request = filter_request;
    cap.limit_left = limit;
    cap.strobe_active = 1U;
    cap.armed = 0U;
    cap.attempts = 0U;
    cap.armed_transfers = 0U;
    cap.missed_arm = 0U;
    cap.armed_failures = 0U;
    cap.dropped_incomplete = 0U;
    cap_refresh_clock(mode, clock_hz);
    cap_clear_frames();
    return HAND_CAP_STATUS_OK;
}

uint8_t hand_dap_capture_control(uint8_t filter_request, uint16_t limit) {
    if (limit == 0U || cap.strobe_active != 0U || cap.control_run != 0U) {
        /* One unarmed control run at a time; a second 0x82 mid-run would
         * reset the counters and lose the in-flight window. */
        return HAND_CAP_STATUS_REJECTED;
    }
    cap.control_run = 1U;
    cap.control_active = 0U;
    cap.control_remaining = limit;
    cap.control_transfers = 0U;
    cap.control_failures = 0U;
    cap.filter_request = filter_request;
    return HAND_CAP_STATUS_OK;
}

void hand_dap_capture_session(uint32_t epoch) {
    if (cap.have_epoch && cap.last_epoch == epoch) {
        return;
    }
    cap.last_epoch = epoch;
    cap.have_epoch = 1;
    cap.strobe_active = 0U;
    cap.armed = 0U;
    cap.control_run = 0U;
    cap.control_active = 0U;
    cap.mode = 0U;
    cap.attempts = 0U;
    cap.armed_transfers = 0U;
    cap.missed_arm = 0U;
    cap.armed_failures = 0U;
    cap.control_transfers = 0U;
    cap.control_failures = 0U;
    cap.dropped_incomplete = 0U;
    cap_clear_frames();
    hal_cap_pio_release();
}

void hand_dap_capture_reset(void) {
    /* Worker/query (re)initialization: drop every trace of the previous
     * session, including frames. Unlike abort() this is a fresh start. */
    cap.have_epoch = 0;
    cap.last_epoch = 0;
    cap.mode = 0U;
    cap.strobe_active = 0U;
    cap.armed = 0U;
    cap.control_run = 0U;
    cap.control_active = 0U;
    cap.control_remaining = 0U;
    cap.attempts = 0U;
    cap.armed_transfers = 0U;
    cap.missed_arm = 0U;
    cap.armed_failures = 0U;
    cap.control_transfers = 0U;
    cap.control_failures = 0U;
    cap.dropped_incomplete = 0U;
    cap.seq = 0U;
    cap_clear_frames();
    cap_clear_snapshot();
    hal_cap_pio_release();
}

void HAND_DAP_RAM_FUNC hand_dap_capture_abort(void) {
    /* Hardware released; frames and counters stay readable (0x81 must work
     * after a failed strobe). Called from probe_release_hardware(), which
     * is a RAM-resident hot path, hence the RAM guard here too. */
    cap.strobe_active = 0U;
    cap.armed = 0U;
    cap.control_run = 0U;
    cap.control_active = 0U;
    hal_cap_pio_release();
}

void HAND_DAP_RAM_FUNC hand_dap_capture_on_transfer(uint32_t request) {
    if (cap.strobe_active == 0U) {
        if (cap.control_run != 0U && cap.control_remaining != 0U) {
            if (cap.filter_request != 0U && (request & 0xFFU) != cap.filter_request) {
                return; /* only matching transfers count, nothing else */
            }
            cap.control_active = 1U;
            cap.control_transfers++;
        }
        return;
    }
    if (cap.filter_request != 0U && (request & 0xFFU) != cap.filter_request) {
        return;
    }
    if (cap.armed != 0U) {
        /* Previous arm was never drained (transfer-level I/O error skipped
         * the finish hook): drop it, never reuse stale words. */
        cap.armed = 0U;
        cap.dropped_incomplete++;
    }
    cap.attempts++;
    /* Follow a clock change made after the arm command: refresh metadata
     * and the capture divider from the live probe clock (same mode, so the
     * ACK/TAIL coverage bound is unchanged). */
    uint32_t const live = probe_swclk_hz();
    if (live != cap.requested_clock_hz) {
        cap_refresh_clock(cap.mode, live);
    }
    /* Arm only against a genuinely idle PIO0 (dispatcher pull, TX empty,
     * TXSTALL) AND a low SWCLK pad: a low pad alone does not prove the
     * previous transfer's tail bits finished. probe_wait_idle() is bounded
     * and epoch-checked. */
    if (probe_wait_idle() && !hal_cap_swclk_high()) {
        /* x is one less than the skip count: the current rise is counted by
         * falling through `jmp x--`, each further iteration counts one more
         * (PIO decrements always and branches on the initial value). */
        if (cap.mode == HAND_CAP_MODE_ACK) {
            hal_cap_sm_arm(HAND_CAP_ACK_SKIP - 1U, 0U);
        } else if (cap.mode == HAND_CAP_MODE_MID) {
            hal_cap_sm_arm(HAND_CAP_MID_SKIP - 1U, 0U);
        } else {
            hal_cap_sm_arm(31U, 1U); /* TAIL: 32 + 10 = 42 rises */
        }
        cap.armed = 1U;
        cap.armed_transfers++;
    } else {
        /* Arm guard failed (PIO0 not genuinely idle, or SWCLK read high at
         * the boundary): nothing was armed, so nothing can be misattributed
         * — but this transfer is not captured. Count the miss and keep the
         * strobe running so a later transfer can still be captured; the
         * limit slot is consumed below either way, so a run of misses still
         * terminates the strobe instead of idling with the block claimed. */
        cap.missed_arm++;
    }
    /* Attempt-bounded: every matching transfer consumes one limit slot,
     * armed or missed, so the strobe always terminates within `limit`
     * matching transfers and cannot idle with the block claimed forever. */
    if (cap.limit_left != 0U) {
        cap.limit_left--;
    }
    if (cap.limit_left == 0U && cap.armed == 0U) {
        /* Limit exhausted on a missed arm: nothing pending to drain. */
        cap.strobe_active = 0U;
        hal_cap_pio_release();
    }
}

void HAND_DAP_RAM_FUNC hand_dap_capture_after_transfer(uint32_t request, uint8_t raw_ack,
                                                       uint8_t final_status, uint32_t data32,
                                                       uint8_t parity_bit) {
    (void)request;
    if (cap.control_active != 0U) {
        /* Counting window closes AFTER the transfer: a failure on the last
         * counted transfer is included. */
        cap.control_active = 0U;
        if (final_status != HAND_CAP_TRANSFER_OK) {
            cap.control_failures++;
        }
        if (cap.control_remaining != 0U) {
            cap.control_remaining--;
        }
        if (cap.control_remaining == 0U) {
            cap.control_run = 0U;
        }
        return;
    }
    if (cap.armed == 0U) {
        return;
    }
    cap.armed = 0U;

    cap_frame_t frame;
    memset(&frame, 0, sizeof(frame));
    frame.mode = cap.mode;
    frame.request = (uint8_t)request;
    frame.raw_ack = raw_ack;
    frame.final_status = final_status;
    frame.parity_bit = parity_bit;
    frame.data32 = data32;
    frame.requested_clock_hz = cap.requested_clock_hz;
    frame.actual_clock_hz = cap.actual_clock_hz;
    frame.capture_div = cap.capture_div;

    /* Bounded completion wait, then drain at most what is there. */
    for (uint32_t i = 0U; i < HAND_CAP_DRAIN_TRIES; ++i) {
        if (hal_cap_rx_count() >= HAND_CAP_WORDS) {
            break;
        }
    }
    uint8_t n = hal_cap_rx_count();
    if (n > HAND_CAP_WORDS) {
        n = HAND_CAP_WORDS;
    }
    frame.word_count = n;
    for (uint8_t i = 0U; i < n; ++i) {
        frame.words[i] = hal_cap_rx_get();
    }
    hal_cap_sm_stop();
    frame.complete = (n == HAND_CAP_WORDS);
    frame.valid = 1U;

    if (final_status == HAND_CAP_TRANSFER_OK) {
        if (frame.complete) {
            frame.seq = ++cap.seq;
            cap.last_success = frame;
        } else {
            cap.dropped_incomplete++;
        }
    } else {
        frame.seq = ++cap.seq;
        cap.first_failure = frame; /* incomplete frames kept, never faked */
        cap.armed_failures++;
    }

    if (cap.armed_failures != 0U || cap.limit_left == 0U) {
        /* Strobe complete (first failure or limit reached): release the
         * block. Frames stay readable. */
        cap.strobe_active = 0U;
        hal_cap_pio_release();
    }
}

/* Frame response: 61 bytes, every field explicit little-endian. */
#define HAND_CAP_FRAME_RESP (61U)
/* Stats response: 32 bytes. */
#define HAND_CAP_STATS_RESP (32U)
/* Timing metadata response: 32 bytes. */
#define HAND_CAP_TIMING_RESP (32U)
_Static_assert(HAND_CAP_SNAP_RESP == 64U, "selector 4 response is 64 bytes");

bool hand_dap_capture_snapshot_wanted(void) {
    if (cap.snap_wanted == 0U) {
        return false;
    }
    cap.snap_wanted = 0U;
    return true;
}

void hand_dap_capture_snapshot_store(const void *buf, uint16_t len) {
    if (buf == NULL || len == 0U) {
        return;
    }
    if (len > HAND_CAP_SNAP_BYTES) {
        len = HAND_CAP_SNAP_BYTES;
    }
    memcpy(cap.snap_buf, buf, len);
    cap.snap_len = len;
    cap.snap_valid = 1U;
}

static uint16_t cap_read_frame(uint8_t selector, cap_frame_t const *f, uint8_t *response,
                               uint16_t response_cap) {
    if (response_cap < HAND_CAP_FRAME_RESP) {
        return 0U;
    }
    uint8_t flags = 0U;
    if (f->valid != 0U) {
        flags |= 1U;
    }
    if (f->complete != 0U) {
        flags |= 2U;
    }
    /* bit2: data32 is NOT the transfer's payload. On any non-OK ACK the
     * backend has already clocked the protocol back-off (turnaround + 33
     * dummy read bits), so whatever value happens to be in the local
     * variable is not target data and must not be reported as such. An
     * invalid (never filled) frame carries no data at all, so it does not
     * claim uncertainty either. */
    if (f->valid != 0U && f->raw_ack != HAND_CAP_TRANSFER_OK) {
        flags |= 4U;
    }
    response[0] = 0x81U;
    response[1] = selector;
    response[2] = flags;
    response[3] = f->mode;
    response[4] = f->request;
    response[5] = f->raw_ack;
    response[6] = f->final_status;
    response[7] = f->parity_bit;
    response[8] = f->word_count;
    put_u32le(&response[9], f->seq);
    put_u32le(&response[13], f->requested_clock_hz);
    put_u32le(&response[17], f->actual_clock_hz);
    put_u32le(&response[21], f->capture_div);
    put_u32le(&response[25], f->data32);
    for (uint32_t i = 0U; i < HAND_CAP_WORDS; ++i) {
        put_u32le(&response[29U + 4U * i], f->words[i]);
    }
    return HAND_CAP_FRAME_RESP;
}

uint16_t hand_dap_capture_read(uint8_t selector, uint8_t *response, uint16_t response_cap) {
    switch (selector) {
    case HAND_CAP_READ_STATS:
        if (response_cap < HAND_CAP_STATS_RESP) {
            return 0U;
        }
        response[0] = 0x81U;
        response[1] = HAND_CAP_READ_STATS;
        response[2] = (cap.strobe_active != 0U ? 1U : 0U) | (cap.control_run != 0U ? 2U : 0U);
        response[3] = cap.mode;
        put_u32le(&response[4], cap.attempts);
        put_u32le(&response[8], cap.armed_transfers);
        put_u32le(&response[12], cap.missed_arm);
        put_u32le(&response[16], cap.armed_failures);
        put_u32le(&response[20], cap.control_transfers);
        put_u32le(&response[24], cap.control_failures);
        put_u32le(&response[28], cap.dropped_incomplete);
        return HAND_CAP_STATS_RESP;
    case HAND_CAP_READ_TIMING:
        if (response_cap < HAND_CAP_TIMING_RESP) {
            return 0U;
        }
        /* Decode metadata: without this the host would have to assume a
         * clk_sys value (e.g. 150 MHz) to turn capture_div into sample
         * times. The 61-byte frame is full, so the timing constants get
         * their own selector instead of a guessed field. */
        response[0] = 0x81U;
        response[1] = HAND_CAP_READ_TIMING;
        response[2] = cap.mode;
        response[3] = cap.capture_div > 0U ? 1U : 0U;
        put_u32le(&response[4], hal_cap_sys_hz());
        put_u32le(&response[8], HAND_CAP_WINDOW_SYS);
        put_u32le(&response[12], HAND_CAP_SAMPLES);
        put_u32le(&response[16], HAND_CAP_HOLES);
        put_u32le(&response[20], cap.requested_clock_hz);
        put_u32le(&response[24], cap.actual_clock_hz);
        put_u32le(&response[28], cap.capture_div);
        return HAND_CAP_TIMING_RESP;
    case HAND_CAP_READ_LAST_SUCCESS:
        return cap_read_frame(HAND_CAP_READ_LAST_SUCCESS, &cap.last_success, response,
                              response_cap);
    case HAND_CAP_READ_FIRST_FAILURE:
        return cap_read_frame(HAND_CAP_READ_FIRST_FAILURE, &cap.first_failure, response,
                              response_cap);
    case HAND_CAP_READ_PIOSNAP:
        if (response_cap < HAND_CAP_SNAP_RESP) {
            return 0U;
        }
        response[0] = 0x81U;
        response[1] = HAND_CAP_READ_PIOSNAP;
        response[2] =
            (uint8_t)((cap.snap_valid != 0U ? 1U : 0U) | (cap.snap_wanted != 0U ? 2U : 0U));
        response[3] = 0U;
        memcpy(&response[4], cap.snap_buf, HAND_CAP_SNAP_BYTES);
        return HAND_CAP_SNAP_RESP;
    case HAND_CAP_SNAP_ARM:
        /* One-shot: the snapshot is taken by the next data-phase read.
         * Re-arming simply keeps the request pending; it never changes
         * the capture mode, the counters or the wire timing. */
        if (response_cap < 2U) {
            return 0U;
        }
        cap.snap_wanted = 1U;
        response[0] = 0x81U;
        response[1] = HAND_CAP_SNAP_ARM;
        return 2U;
    default:
        return 0U;
    }
}
