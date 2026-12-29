/*
 * Copyright (C) 2026 Xiaomi Corporation
 *
 * SPDX-License-Identifier: Apache-2.0
 */

/*
 * Validated CMSIS-DAP command entry point and SWD backend glue.
 *
 * Upstream DAP.c is kept unmodified. This file is the only caller of
 * DAP_ProcessCommand(), and only after validating the complete logical request
 * length and the maximum possible response length. It handles the commands
 * whose semantics need direct control (Connect/Disconnect/SWJ_Clock/SWJ_Pins/
 * Delay/ResetTarget/TransferAbort/WriteABORT) locally; all other allowed
 * commands go to the real upstream interpreter.
 *
 * Bulk requests may be padded to 64 bytes. DAP.c has no length parameter, so
 * every request is copied into a zero-filled 256-byte scratch buffer after its
 * logical length has been checked against request_len. The extra space covers
 * upstream's unprocessed-entry cleanup after an early Transfer error. Zero
 * filling prevents an accidental upstream read from seeing USB padding; it does
 * not hide a truncated command because validation happens before the copy.
 *
 * Worker context only. No USB/TinyUSB, stdio, FreeRTOS, or core-1 calls.
 */

#include <stddef.h>
#include <string.h>

#include "DAP_config.h"
#include "DAP.h"

#include "dap_le.h"
#include "dap_packet.h"
#include "dap_query.h"
#include "swd_uart_mode.h"
#if defined(HAND_DAP_PROFILE) && (HAND_DAP_PROFILE)
#include "dap_profile.h"
#include "probe_hal.h" // hal_session_epoch() (profile reset only)
#endif
#ifdef HAND_DAP_DIAGNOSTIC_CAPTURE
#include "dap_capture.h"
#include "probe_hal.h" // hal_now_us() (diag timing only)
#endif
#include "probe.h"

_Static_assert(DAP_PACKET_SIZE == HAND_DAP_PACKET_SIZE,
               "DAP_config.h and the USB transport disagree on packet size");
_Static_assert(DAP_PACKET_COUNT == HAND_DAP_PACKET_COUNT,
               "DAP_config.h and the USB transport disagree on packet count");
_Static_assert(DAP_PACKET_COUNT == 2U,
               "the transport exposes exactly two real request/response slots");
_Static_assert(DAP_SWD == 1, "the PIO backend implements SWD");
_Static_assert(DAP_JTAG == 0, "JTAG is out of scope");
_Static_assert((SWO_UART == 0) && (SWO_MANCHESTER == 0), "SWO is out of scope");

// SWD only. Never advertise upstream's hard-coded Atomic bit.
#define HAND_DAP_INFO_CAPABILITIES (1U << 0)

// Actual one-pass wire-time bounds, not a retry worst case. Retry and MATCH
// retry are legal configuration and are bounded by the backend's 2 s absolute
// wall deadline instead. A single 64-byte SWD_Sequence response limits the
// useful DIN form to roughly 7x64 clocks; the sequence cap below is a defensive
// absolute bound for the request parser, not an assertion that 3968 clocks are
// representable in one CMSIS-DAP v2 response packet.
#define HAND_DAP_SEQUENCE_MAX_BITS (4096U)
#define HAND_DAP_TRANSFER_MAX_BITS (131072U)
#define HAND_DAP_SWD_BITS_PER_TRANSFER(turnaround, idle)                                           \
    (44U + 2U * (uint32_t)(turnaround) + (uint32_t)(idle))

static bool swd_transfer_bits_ok(uint32_t count, bool match, uint32_t *wire_bits) {
    (void)match; // MATCH_VALUE/MASK use the same one-pass transfer shape.
    if (count == 0U) {
        *wire_bits = 0U;
        return true;
    }
    // One ordinary transfer is at most 8 request + turnaround + 3 ACK +
    // 32 data + 1 parity + turnaround + idle = 44 + 2*turnaround + idle bits.
    // DAP_SWD_Transfer can add up to two posted/check transfers around the
    // requested entries, but no retry multiplier is included here.
    uint64_t const cycles = (uint64_t)count + 2U;
    uint64_t const per_transfer =
        HAND_DAP_SWD_BITS_PER_TRANSFER(DAP_Data.swd_conf.turnaround, DAP_Data.transfer.idle_cycles);
    uint64_t const bits = cycles * per_transfer;
    if (bits > HAND_DAP_TRANSFER_MAX_BITS) {
        return false;
    }
    *wire_bits = (uint32_t)bits;
    return true;
}

// Upstream DAP.c has no request-length parameter. On an early Transfer error it
// may walk one entry past the logical request while cancelling unprocessed
// entries. Give it a zero-filled scratch area large enough for that cleanup,
// while still validating the real host length before the copy.
#define HAND_DAP_SCRATCH_SIZE (HAND_DAP_PACKET_SIZE * 4U)

static uint16_t invalid_response(uint8_t *response, uint16_t response_cap) {
    if (response_cap < 1U) {
        return 0U;
    }
    response[0] = HAND_DAP_ID_INVALID;
    return 1U;
}

static uint16_t error_response(uint8_t id, uint8_t *response, uint16_t response_cap) {
    if (response_cap < 2U) {
        return invalid_response(response, response_cap);
    }
    response[0] = id;
    response[1] = DAP_ERROR;
    return 2U;
}

static bool parse_transfer(const uint8_t *request, uint16_t request_len, uint16_t *logical_len,
                           uint32_t *response_max, uint32_t *wire_bits) {
    if (request_len < 3U) {
        return false;
    }
    uint32_t const count = request[2];
    size_t pos = 3U;
    uint32_t data_bytes = 0U;
    bool has_match_value = false;
    // op bits 0..5 are APnDP/RnW/A2/A3/MATCH_VALUE/MATCH_MASK. Bit 6 is
    // reserved and bit 7 is TIMESTAMP, which this target does not implement.
    uint8_t const allowed = DAP_TRANSFER_APnDP | DAP_TRANSFER_RnW | DAP_TRANSFER_A2 |
                            DAP_TRANSFER_A3 | DAP_TRANSFER_MATCH_VALUE | DAP_TRANSFER_MATCH_MASK;

    for (uint32_t i = 0U; i < count; ++i) {
        if (pos >= request_len) {
            return false;
        }
        uint8_t const op = request[pos++];
        if ((op & (uint8_t)~allowed) != 0U) {
            return false;
        }
        bool const read = (op & DAP_TRANSFER_RnW) != 0U;
        bool const match_value = (op & DAP_TRANSFER_MATCH_VALUE) != 0U;
        bool const match_mask = (op & DAP_TRANSFER_MATCH_MASK) != 0U;
        has_match_value = has_match_value || match_value;

        // MATCH_VALUE is read-only; MATCH_MASK is write-only; they cannot be
        // combined. Rejecting these before execution keeps the request length
        // and response upper bound exact.
        if ((match_value && match_mask) || (match_value && !read) || (match_mask && read)) {
            return false;
        }

        if (read) {
            // A normal read returns four bytes of data. A value-match read only
            // returns the command/count/status prefix.
            if (match_value) {
                data_bytes += 0U;
            } else {
                data_bytes += 4U;
            }
        }

        // Writes always consume four data bytes. A value-match read consumes
        // the comparison value; normal reads consume no request data.
        if (!read || match_value) {
            if (pos + 4U > request_len) {
                return false;
            }
            pos += 4U;
        }
    }
    *logical_len = (uint16_t)pos;
    // ID + response_count[1:0] + response_value + normal-read data only.
    *response_max = 3U + data_bytes;
    return swd_transfer_bits_ok(count, has_match_value, wire_bits);
}

static bool parse_transfer_block(const uint8_t *request, uint16_t request_len,
                                 uint16_t *logical_len, uint32_t *response_max,
                                 uint32_t *wire_bits) {
    if (request_len < 5U) {
        return false;
    }
    uint32_t const count = (uint32_t)request[2] | ((uint32_t)request[3] << 8U);
    uint8_t const op = request[4];
    // TransferBlock has no match/timestamp form: only APnDP/RnW/A2/A3 are
    // defined. Reject MATCH_VALUE/MATCH_MASK/reserved/TIMESTAMP bits.
    if ((op & (uint8_t)~(DAP_TRANSFER_APnDP | DAP_TRANSFER_RnW | DAP_TRANSFER_A2 |
                         DAP_TRANSFER_A3)) != 0U) {
        return false;
    }
    uint32_t const data_bytes = (op & DAP_TRANSFER_RnW) != 0U ? 0U : 4U * count;
    uint32_t const response_bytes = (op & DAP_TRANSFER_RnW) != 0U ? 4U * count : 0U;

    if (5U + data_bytes > request_len) {
        return false;
    }
    *logical_len = (uint16_t)(5U + data_bytes);
    // ID + response_count[1:0] + response_value + optional data.
    *response_max = 4U + response_bytes;
    return swd_transfer_bits_ok(count, false, wire_bits);
}

static bool parse_swd_sequence(const uint8_t *request, uint16_t request_len, uint16_t *logical_len,
                               uint32_t *response_max, uint32_t *wire_bits) {
    if (request_len < 2U) {
        return false;
    }
    uint32_t const sequence_count = request[1];
    size_t pos = 2U;
    uint32_t response_bytes = 2U; // command ID + DAP_OK prefix
    uint32_t bits_total = 0U;

    for (uint32_t i = 0U; i < sequence_count; ++i) {
        if (pos >= request_len) {
            return false;
        }
        uint8_t const info = request[pos++];
        if ((info & 0x40U) != 0U) {
            // Only SWD_SEQUENCE_CLK[5:0] and SWD_SEQUENCE_DIN exist.
            return false;
        }
        uint32_t bit_count = info & SWD_SEQUENCE_CLK;
        if (bit_count == 0U) {
            bit_count = 64U;
        }
        uint32_t const bytes = (bit_count + 7U) / 8U;
        bits_total += bit_count + 2U; // per-subcommand allowance
        if (bits_total > HAND_DAP_SEQUENCE_MAX_BITS) {
            return false;
        }
        if ((info & SWD_SEQUENCE_DIN) != 0U) {
            response_bytes += bytes;
        } else {
            pos += bytes;
        }
        if (pos > request_len) {
            return false;
        }
    }

    *logical_len = (uint16_t)pos;
    *response_max = response_bytes;
    *wire_bits = bits_total;
    return true;
}

#ifdef HAND_DAP_DIAGNOSTIC_CAPTURE
// --- passive per-query wall timing (diag builds only, worker-local) --------
// Two hal_now_us() samples around DAP_ProcessCommand, counted only for
// DAP_Transfer (0x05) and DAP_TransferBlock (0x06).  This is the query wall
// time as seen inside the worker: it includes FreeRTOS preemption and PIO
// waits, so it is NOT a pure CPU figure, and it cannot be added to the host's
// whole-read wall time (the two overlap).  Every other command (Info, vendor,
// Connect, SWJ_*) is excluded, so those commands never enter the counters.
// Setup/restore transfers are themselves 0x05/0x06 and *are* counted while
// they run; what keeps the measured window clean is the host reset (0x81
// selector 7) after the warm-ups and immediately before the measured loop.
// The host reads the counters (selector 6) before restoring.  No locks and no
// seqlock: everything here runs in the DAP worker.  Epoch resets clear the
// counters via hand_dap_query_init().
typedef struct {
    uint32_t count;
    uint64_t sum_us;
    uint32_t min_us;
    uint32_t max_us;
} hand_timing_class_t;

typedef struct {
    hand_timing_class_t total;    // 0x05 + 0x06
    hand_timing_class_t transfer; // 0x05 only (min/max not stored: the
                                  // 64-byte budget goes to the block class)
    hand_timing_class_t block;    // 0x06 only
    uint32_t block_words;         // sum of TransferBlock response counts
} hand_timing_t;

static hand_timing_t hand_timing;

static void hand_timing_reset(void) { memset(&hand_timing, 0, sizeof(hand_timing)); }

static void hand_timing_add(hand_timing_class_t *cls, uint32_t us) {
    cls->count++;
    cls->sum_us += us;
    if (cls->count == 1U) {
        cls->min_us = us;
        cls->max_us = us;
    } else {
        if (us < cls->min_us) {
            cls->min_us = us;
        }
        if (us > cls->max_us) {
            cls->max_us = us;
        }
    }
}

/* Timing selector payload: [0x81, 6, flags] + total(count u32, sum u64,
 * min u32, max u32) + transfer(count u32, sum u64) + block(count u32,
 * sum u64, min u32, max u32, words u32) = 59 bytes, within one packet. */
#define HAND_TIMING_READ_SELECTOR (6U)
#define HAND_TIMING_RESET_SELECTOR (7U)
#define HAND_TIMING_RESPONSE_LEN (59U)

static void put_u64le(uint8_t *dst, uint64_t value) {
    put_u32le(dst, (uint32_t)value);
    put_u32le(dst + 4U, (uint32_t)(value >> 32U));
}

static uint16_t hand_timing_read(uint8_t *response, uint16_t cap) {
    if (cap < HAND_TIMING_RESPONSE_LEN) {
        return 0U;
    }
    response[0] = 0x81U;
    response[1] = HAND_TIMING_READ_SELECTOR;
    response[2] = 1U; // flags: timing counters present
    put_u32le(&response[3], hand_timing.total.count);
    put_u64le(&response[7], hand_timing.total.sum_us);
    put_u32le(&response[15], hand_timing.total.min_us);
    put_u32le(&response[19], hand_timing.total.max_us);
    put_u32le(&response[23], hand_timing.transfer.count);
    put_u64le(&response[27], hand_timing.transfer.sum_us);
    put_u32le(&response[35], hand_timing.block.count);
    put_u64le(&response[39], hand_timing.block.sum_us);
    put_u32le(&response[47], hand_timing.block.min_us);
    put_u32le(&response[51], hand_timing.block.max_us);
    put_u32le(&response[55], hand_timing.block_words);
    return HAND_TIMING_RESPONSE_LEN;
}
#endif // HAND_DAP_DIAGNOSTIC_CAPTURE

static uint16_t process_upstream(const uint8_t *scratch, uint16_t response_cap,
                                 uint16_t response_max, uint8_t *response) {
    uint8_t tmp[HAND_DAP_PACKET_SIZE];
#ifdef HAND_DAP_DIAGNOSTIC_CAPTURE
    bool const timed = scratch[0] == ID_DAP_Transfer || scratch[0] == ID_DAP_TransferBlock;
    uint32_t const t_start = timed ? hal_now_us() : 0U;
#endif
#if defined(HAND_DAP_PROFILE) && (HAND_DAP_PROFILE)
    bool const profile_query = scratch[0] == ID_DAP_Transfer || scratch[0] == ID_DAP_TransferBlock;
    if (profile_query) {
        hand_dap_profile_query_begin();
    }
#endif
    uint32_t result = DAP_ProcessCommand(scratch, tmp);
    uint32_t const request_used = result >> 16U;
    uint16_t const response_len = (uint16_t)result;
#if defined(HAND_DAP_PROFILE) && (HAND_DAP_PROFILE)
    if (profile_query) {
        hand_dap_profile_query_end();
    }
#endif

    // Transfer/TransferBlock may stop early on WAIT/FAULT/abort. Upstream then
    // consumes the remaining (now zero-filled) scratch entries while cleaning
    // up, so request_used can be either shorter or longer than the logical
    // request. It must stay inside the zero-filled scratch, and the response
    // must fit both the packet and the caller's capacity.
    if (request_used > HAND_DAP_SCRATCH_SIZE || response_len == 0U || response_len > sizeof(tmp) ||
        response_len > response_cap || response_len > response_max) {
        return invalid_response(response, response_cap);
    }
#ifdef HAND_DAP_DIAGNOSTIC_CAPTURE
    if (timed) {
        uint32_t const dt = hal_now_us() - t_start;
        hand_timing_add(&hand_timing.total, dt);
        if (scratch[0] == ID_DAP_TransferBlock) {
            hand_timing_add(&hand_timing.block, dt);
            if (response_len >= 4U) {
                hand_timing.block_words += (uint32_t)tmp[1] | ((uint32_t)tmp[2] << 8U);
            }
        } else {
            hand_timing_add(&hand_timing.transfer, dt);
        }
    }
#endif
    memcpy(response, tmp, response_len);
    return response_len;
}

bool hand_dap_query_connected(void) {
    // The connection the worker believes is open: DAP_Connect(SWD) accepted and
    // no DAP_Disconnect since. probe_connected() may already be false after an
    // abort, but the host still holds the session, so the lines are not free.
    return DAP_Data.debug_port == DAP_PORT_SWD;
}

void hand_dap_query_init(void) {
    // Reset the PIO/GPIO state first: a new session must not keep an old SWD
    // transfer running. DAP_Setup() then resets DAP_Data/retry defaults.
#ifdef HAND_DAP_DIAGNOSTIC_CAPTURE
    // Worker start and every epoch change (USB reset/open, idle sync) come
    // through here: drop the previous session's capture frames, counters
    // and hardware claim so nothing stale is reported for the new epoch.
    hand_dap_capture_reset();
    hand_timing_reset();
#endif
    probe_init();
#if defined(HAND_DAP_PROFILE) && (HAND_DAP_PROFILE)
    // The profile window is worker-local and is initialized from the current
    // session epoch; the host clears it again after the warm-ups.
    hand_dap_profile_init(hal_session_epoch());
#endif
    DAP_Setup();
    DAP_TransferAbort = 0U;
}

uint16_t hand_dap_query(const uint8_t *request, uint16_t request_len, uint32_t expected_epoch,
                        uint32_t abort_generation, uint8_t *response, uint16_t response_cap) {
    uint8_t scratch[HAND_DAP_SCRATCH_SIZE];
    uint16_t logical_len = 0U;
    uint32_t response_max = 1U;
    uint32_t wire_bits = 0U;

    if (response == NULL || response_cap < 1U) {
        return 0U;
    }
    if (request == NULL || request_len < 1U || request_len > HAND_DAP_PACKET_SIZE) {
        return invalid_response(response, response_cap);
    }
    uint16_t const cap = response_cap > HAND_DAP_PACKET_SIZE ? HAND_DAP_PACKET_SIZE : response_cap;
    memset(scratch, 0, sizeof(scratch));
    memcpy(scratch, request, request_len);

    switch (scratch[0]) {
    case ID_DAP_Info:
        if (request_len < 2U) {
            return invalid_response(response, response_cap);
        }
        logical_len = 2U;
        response_max = HAND_DAP_PACKET_SIZE;
        break;

    case ID_DAP_HostStatus:
        if (request_len < 3U) {
            return invalid_response(response, response_cap);
        }
        logical_len = 3U;
        response_max = 2U;
        break;

    case ID_DAP_Connect: {
        if (request_len < 2U || cap < 2U) {
            return invalid_response(response, response_cap);
        }
        uint8_t port = scratch[1];
        if (port == DAP_PORT_AUTODETECT) {
            port = DAP_DEFAULT_PORT;
        }
        if (hand_mode_is_uart()) {
            // The serial port owns the two lines: answer disabled and touch
            // nothing, for SWD and autodetect alike (spec "DAP connection
            // refused while lent"). DAP_Info/HostStatus arrive elsewhere
            // and stay answered.
            DAP_Data.debug_port = DAP_PORT_DISABLED;
            DAP_TransferAbort = 0U;
            response[0] = ID_DAP_Connect;
            response[1] = DAP_PORT_DISABLED;
            return 2U;
        }
        if (port != DAP_PORT_SWD) {
            probe_disconnect();
            DAP_Data.debug_port = DAP_PORT_DISABLED;
            DAP_TransferAbort = 0U;
            response[0] = ID_DAP_Connect;
            response[1] = DAP_PORT_DISABLED;
            return 2U;
        }
        if (!probe_connect(expected_epoch, abort_generation)) {
            DAP_Data.debug_port = DAP_PORT_DISABLED;
            response[0] = ID_DAP_Connect;
            response[1] = DAP_PORT_DISABLED;
            return 2U;
        }
#ifdef HAND_DAP_DIAGNOSTIC_CAPTURE
        // New session epoch clears stale frames/counters; the capture is
        // diagnostic state only and never gates the connection itself.
        hand_dap_capture_session(expected_epoch);
#endif
        DAP_Data.debug_port = DAP_PORT_SWD;
        DAP_TransferAbort = 0U;
        response[0] = ID_DAP_Connect;
        response[1] = DAP_PORT_SWD;
        return 2U;
    }

    case ID_DAP_Disconnect:
        if (cap < 2U) {
            return invalid_response(response, response_cap);
        }
#ifdef HAND_DAP_DIAGNOSTIC_CAPTURE
        // Session ends: release capture hardware, frames stay readable.
        hand_dap_capture_abort();
#endif
        if (!hand_mode_is_uart()) {
            // While lent there is nothing of ours to release; the lines
            // keep the serial function (spec "Disconnect while lent").
            probe_disconnect();
        }
        DAP_Data.debug_port = DAP_PORT_DISABLED;
        DAP_TransferAbort = 0U;
        response[0] = ID_DAP_Disconnect;
        response[1] = DAP_OK;
        return 2U;

    case ID_DAP_TransferConfigure:
        if (request_len < 6U) {
            return invalid_response(response, response_cap);
        }
        logical_len = 6U;
        response_max = 2U;
        break;

    case ID_DAP_Transfer:
        if (!parse_transfer(scratch, request_len, &logical_len, &response_max, &wire_bits)) {
            return invalid_response(response, response_cap);
        }
        break;

    case ID_DAP_TransferBlock:
        if (!parse_transfer_block(scratch, request_len, &logical_len, &response_max, &wire_bits)) {
            return invalid_response(response, response_cap);
        }
        break;

    case ID_DAP_TransferAbort:
        if (request_len < 1U) {
            return invalid_response(response, response_cap);
        }
        // Out-of-band cancellation has no response. The worker transports
        // this as a zero-length response; a host must not wait for IN.
        DAP_TransferAbort = 1U;
        return 0U;

    case ID_DAP_WriteABORT: {
        // Upstream DAP_SWD_WriteAbort ignores the SWD ACK and always
        // returns DAP_OK. Do the transfer here and report success only for
        // a real ACK=OK, so WAIT/FAULT/protocol errors/deadlines cannot
        // masquerade as a completed abort write. No retry is attempted.
        if (request_len < 6U || cap < 2U) {
            return invalid_response(response, response_cap);
        }
        if (!swd_transfer_bits_ok(1U, false, &wire_bits)) {
            return error_response(ID_DAP_WriteABORT, response, response_cap);
        }
        if (DAP_Data.debug_port != DAP_PORT_SWD || !probe_connected() || probe_aborted()) {
            return error_response(ID_DAP_WriteABORT, response, response_cap);
        }
        probe_begin_command(expected_epoch, abort_generation, wire_bits);
        uint32_t data = (uint32_t)scratch[2] | ((uint32_t)scratch[3] << 8U) |
                        ((uint32_t)scratch[4] << 16U) | ((uint32_t)scratch[5] << 24U);
        uint8_t const ack = SWD_Transfer(DP_ABORT, &data);
        bool const idle = probe_wait_idle();
        response[0] = ID_DAP_WriteABORT;
        response[1] = (ack == DAP_TRANSFER_OK && idle && !probe_aborted()) ? DAP_OK : DAP_ERROR;
        return 2U;
    }

    case ID_DAP_Delay: {
        if (request_len < 3U || cap < 2U) {
            return invalid_response(response, response_cap);
        }
        // CMSIS-DAP Delay is in microseconds (DAP.c scales by
        // CPU_CLOCK/1000000). The protocol cap here is the command budget.
        uint32_t const delay_us = (uint32_t)scratch[1] | ((uint32_t)scratch[2] << 8U);
        if (delay_us > HAND_DAP_COMMAND_BUDGET_US) {
            return error_response(ID_DAP_Delay, response, response_cap);
        }
        probe_begin_command(expected_epoch, abort_generation, 0U);
        if (!probe_delay_us(delay_us)) {
            return error_response(ID_DAP_Delay, response, response_cap);
        }
        response[0] = ID_DAP_Delay;
        response[1] = DAP_OK;
        return 2U;
    }

    case ID_DAP_ResetTarget:
        if (cap < 3U) {
            return invalid_response(response, response_cap);
        }
        // No reset wire exists. Never return OK/execute=1 for a reset that
        // was not performed.
        response[0] = ID_DAP_ResetTarget;
        response[1] = DAP_ERROR;
        response[2] = 0U;
        return 3U;

    case ID_DAP_SWJ_Pins: {
        if (request_len < 7U || cap < 2U) {
            return invalid_response(response, response_cap);
        }
        uint32_t const wait_us = (uint32_t)scratch[3] | ((uint32_t)scratch[4] << 8U) |
                                 ((uint32_t)scratch[5] << 16U) | ((uint32_t)scratch[6] << 24U);
        if (hand_mode_is_uart()) {
            // No SM, no pad: report the lines as they are and drive nothing
            // (spec "SWJ_Pins without a connection").
            response[0] = ID_DAP_SWJ_Pins;
            response[1] = probe_pins_read();
            return 2U;
        }
        probe_begin_command(expected_epoch, abort_generation, 0U);
        uint8_t value;
        if (!probe_swj_pins(scratch[1], scratch[2], wait_us, &value)) {
            return error_response(ID_DAP_SWJ_Pins, response, response_cap);
        }
        response[0] = ID_DAP_SWJ_Pins;
        response[1] = value;
        return 2U;
    }

    case ID_DAP_SWJ_Clock: {
        if (request_len < 5U || cap < 2U) {
            return invalid_response(response, response_cap);
        }
        if (probe_aborted()) {
            return error_response(ID_DAP_SWJ_Clock, response, response_cap);
        }
        uint32_t const hz = (uint32_t)scratch[1] | ((uint32_t)scratch[2] << 8U) |
                            ((uint32_t)scratch[3] << 16U) | ((uint32_t)scratch[4] << 24U);
        if (probe_connected()) {
            // The divider is live: finish any queued SWD command before it
            // changes the clock. probe_wait_idle() is bounded and epoch
            // checked; it also restarts a PIO left paused by SWJ_Pins.
            probe_begin_command(expected_epoch, abort_generation, 0U);
            if (!probe_wait_idle()) {
                return error_response(ID_DAP_SWJ_Clock, response, response_cap);
            }
        }
        if (!probe_set_swclk_hz(hz)) {
            return error_response(ID_DAP_SWJ_Clock, response, response_cap);
        }
        response[0] = ID_DAP_SWJ_Clock;
        response[1] = DAP_OK;
        return 2U;
    }

    case ID_DAP_SWJ_Sequence: {
        if (request_len < 2U) {
            return invalid_response(response, response_cap);
        }
        uint32_t count = scratch[1];
        if (count == 0U) {
            count = 256U;
        }
        logical_len = (uint16_t)(2U + (count + 7U) / 8U);
        if (logical_len > request_len) {
            return invalid_response(response, response_cap);
        }
        response_max = 2U;
        wire_bits = count + 1U;
        if (wire_bits > HAND_DAP_SEQUENCE_MAX_BITS) {
            return invalid_response(response, response_cap);
        }
        if (!probe_connected() || probe_aborted()) {
            return error_response(ID_DAP_SWJ_Sequence, response, response_cap);
        }
        break;
    }

    case ID_DAP_SWD_Configure:
        if (request_len < 2U) {
            return invalid_response(response, response_cap);
        }
#ifdef HAND_DAP_DIAGNOSTIC_CAPTURE
        // The capture's PIO edge counts (9 / 42 rises) are
        // turnaround-1 constants. A turnaround change must not leave a
        // pending strobe armed with them: drop the capture (frames stay
        // readable) so the host re-arms with the new configuration.
        // This branch does not touch release-build behaviour.
        hand_dap_capture_abort();
#endif
        logical_len = 2U;
        response_max = 2U;
        break;

    case ID_DAP_SWD_Sequence:
        if (!parse_swd_sequence(scratch, request_len, &logical_len, &response_max, &wire_bits)) {
            return invalid_response(response, response_cap);
        }
        if (response_max > cap || response_max > HAND_DAP_PACKET_SIZE) {
            return invalid_response(response, response_cap);
        }
        if (!probe_connected() || probe_aborted()) {
            return error_response(ID_DAP_SWD_Sequence, response, response_cap);
        }
        break;

    default:
#if defined(HAND_DAP_PROFILE) && (HAND_DAP_PROFILE)
        // Profile selectors are local counters only. They never call
        // probe_begin_command(), touch the PIO/target, or take a DAP
        // decision. IO excludes these 0x81 packets from its handoff
        // counters because the request id is not 0x05/0x06.
        if (scratch[0] == 0x81U) {
            if (request_len < 2U) {
                return invalid_response(response, response_cap);
            }
            uint8_t const selector = scratch[1];
            if (selector == HAND_DAP_PROFILE_RESET) {
                if (cap < HAND_DAP_PROFILE_RESET_RESP_LEN) {
                    return invalid_response(response, response_cap);
                }
                uint8_t const status = hand_dap_profile_window_reset(expected_epoch);
                response[0] = 0x81U;
                response[1] = selector;
                response[2] = status;
                return HAND_DAP_PROFILE_RESET_RESP_LEN;
            }
            if (selector >= HAND_DAP_PROFILE_READ_SUMMARY &&
                selector <= HAND_DAP_PROFILE_READ_HEALTH) {
                uint16_t const n = hand_dap_profile_read(selector, response, cap);
                if (n == 0U) {
                    return invalid_response(response, response_cap);
                }
                return n;
            }
        }
#endif
#ifdef HAND_DAP_DIAGNOSTIC_CAPTURE
        // Diagnostic vendor commands (diag builds only; release builds
        // keep rejecting them below exactly as before). Bounded, local,
        // worker-synchronous work: no probe command budget is started,
        // upstream error handling and counters are untouched.
        if (scratch[0] == 0x80U) {
            if (request_len < 5U || cap < 2U) {
                return invalid_response(response, response_cap);
            }
            uint8_t const cap_mode = scratch[1];
            uint8_t const cap_filter = scratch[2];
            uint16_t const cap_limit = (uint16_t)(scratch[3] | ((uint16_t)scratch[4] << 8));
            uint8_t cap_status;
            if (cap_mode == 0U) {
                cap_status = hand_dap_capture_arm(0U, 0U, 0U, 0U, 0U);
            } else if (!probe_connected() || probe_aborted()) {
                cap_status = HAND_CAP_STATUS_REJECTED;
            } else {
                cap_status =
                    hand_dap_capture_arm(cap_mode, cap_filter, cap_limit,
                                         (uint8_t)DAP_Data.swd_conf.turnaround, probe_swclk_hz());
            }
            response[0] = 0x80U;
            response[1] = cap_status;
            return 2U;
        }
        if (scratch[0] == 0x81U) {
            if (request_len < 2U) {
                return invalid_response(response, response_cap);
            }
            // Timing counters (diag builds only): selector 6 reads the
            // 59-byte little-endian block above, selector 7 zeroes it.
            // Bounded, local, no probe command budget, no wire traffic.
            if (scratch[1] == HAND_TIMING_READ_SELECTOR) {
                uint16_t const n = hand_timing_read(response, cap);
                if (n == 0U) {
                    return invalid_response(response, response_cap);
                }
                return n;
            }
            if (scratch[1] == HAND_TIMING_RESET_SELECTOR) {
                if (cap < 3U) {
                    return invalid_response(response, response_cap);
                }
                hand_timing_reset();
                response[0] = 0x81U;
                response[1] = HAND_TIMING_RESET_SELECTOR;
                response[2] = 0U; // reset done
                return 3U;
            }
            // Bounds depend on the selector: stats 32, timing 32,
            // frames 61, PIO snapshot 64, snapshot arm 2.
            uint16_t cap_need;
            if (scratch[1] == HAND_CAP_READ_LAST_SUCCESS ||
                scratch[1] == HAND_CAP_READ_FIRST_FAILURE) {
                cap_need = 61U;
            } else if (scratch[1] == HAND_CAP_READ_PIOSNAP) {
                cap_need = 64U;
            } else if (scratch[1] == HAND_CAP_SNAP_ARM) {
                cap_need = 2U;
            } else {
                cap_need = 32U;
            }
            if (cap < cap_need) {
                return invalid_response(response, response_cap);
            }
            uint16_t const n = hand_dap_capture_read(scratch[1], response, cap);
            if (n == 0U) {
                return invalid_response(response, response_cap);
            }
            return n;
        }
        if (scratch[0] == 0x82U) {
            if (request_len < 4U || cap < 2U) {
                return invalid_response(response, response_cap);
            }
            uint16_t const cap_limit = (uint16_t)(scratch[2] | ((uint16_t)scratch[3] << 8));
            uint8_t cap_status;
            if (cap_limit == 0U || !probe_connected() || probe_aborted()) {
                cap_status = HAND_CAP_STATUS_REJECTED;
            } else {
                cap_status = hand_dap_capture_control(scratch[1], cap_limit);
            }
            response[0] = 0x82U;
            response[1] = cap_status;
            return 2U;
        }
#endif
        // JTAG, SWO, QueueCommands/ExecuteCommands, vendor commands, and
        // everything else are rejected before upstream.
        return invalid_response(response, response_cap);
    }

    if (response_max > cap || response_max > HAND_DAP_PACKET_SIZE) {
        return invalid_response(response, response_cap);
    }

    // Transfer/Block and sequences need the PIO. Let upstream produce its
    // normal disabled response when there is no connection; only start a
    // command budget when hardware can actually be touched.
    bool const touches_pio = scratch[0] == ID_DAP_Transfer || scratch[0] == ID_DAP_TransferBlock ||
                             scratch[0] == ID_DAP_SWJ_Sequence || scratch[0] == ID_DAP_SWD_Sequence;
    if (touches_pio && probe_connected() && !probe_aborted()) {
        probe_begin_command(expected_epoch, abort_generation, wire_bits);
    }

    // Keep upstream's post-error cleanup (which can walk past the logical
    // request while cancelling unprocessed Transfer entries) inside controlled,
    // zero-filled bytes. Validation above still used the real host length, so
    // this does not turn a truncated command into a valid one.
    if (logical_len < sizeof(scratch)) {
        memset(scratch + logical_len, 0, sizeof(scratch) - logical_len);
    }

    uint16_t const response_len = process_upstream(scratch, cap, (uint16_t)response_max, response);
    bool const upstream_invalid = response_len == 0U || response[0] == HAND_DAP_ID_INVALID;

    // The upstream protocol functions queue PIO commands and return before the
    // final bits have necessarily left the FIFO. Do not answer a command, or
    // change a live clock, while the target is still being clocked. SWJ_Pins is
    // the deliberate exception: it pauses the SM and returns a held pin level.
    if (touches_pio && probe_connected() && !probe_aborted()) {
        if (scratch[0] == ID_DAP_SWD_Sequence) {
            // Upstream enables SWDIO output after the final sequence. Its
            // PIN_SWDIO_OUT_ENABLE hook is inert, so do the equivalent once,
            // after the whole command, not inside each DIN segment.
            (void)probe_set_mode(true);
        }
        (void)probe_wait_idle();
    }

    if (upstream_invalid) {
        return response_len == 0U ? invalid_response(response, response_cap) : response_len;
    }

    if (scratch[0] == ID_DAP_Info) {
        if (scratch[1] == DAP_ID_CAPABILITIES && response_len >= 3U) {
            response[1] = 1U;
            response[2] = HAND_DAP_INFO_CAPABILITIES;
            return 3U;
        }
        if (scratch[1] == DAP_ID_PACKET_COUNT && response_len >= 3U) {
            response[1] = 1U;
            response[2] = HAND_DAP_PACKET_COUNT;
            return 3U;
        }
    }

    // An internal PIO timeout/epoch abort must not masquerade as a successful
    // upstream response. The connection is already high-Z at this point.
    if (probe_aborted()) {
        if (scratch[0] == ID_DAP_Transfer && response_len >= 3U) {
            // Transfer response is [ID, count, status].
            response[2] = DAP_TRANSFER_ERROR;
        } else if (scratch[0] == ID_DAP_TransferBlock && response_len >= 4U) {
            // TransferBlock response is [ID, count[7:0], count[15:8], status].
            response[3] = DAP_TRANSFER_ERROR;
        } else if ((scratch[0] == ID_DAP_SWJ_Sequence || scratch[0] == ID_DAP_SWD_Sequence) &&
                   response_len >= 2U) {
            response[1] = DAP_ERROR;
        }
    }
    return response_len;
}
