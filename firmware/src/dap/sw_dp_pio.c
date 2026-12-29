/*
 * Copyright (C) 2026 Xiaomi Corporation
 *
 * SPDX-License-Identifier: Apache-2.0
 */

/*
 * SWD protocol bit sequences over the bounded PIO backend.
 *
 * Derived from Raspberry Pi debugprobe:
 *   source path: lib/debugprobe/src/sw_dp_pio.c
 *   commit:      262f9625d75a2bad8d76cc228ee5e21ca3a64d3a
 *   license:     Apache-2.0 (original notice reproduced below)
 *
 * Local changes:
 *   - all bit access goes through the deadline/epoch-checked probe.c backend;
 *   - dummy reads and protocol-error back-off are split into <=32-bit pieces
 *     instead of asking the PIO for 33..37 bits;
 *   - idle cycles longer than 32 bits are emitted as multiple explicit zero
 *     writes, so the PIO's 32-bit OSR cannot reuse stale data;
 *   - an invalid ACK is reported as DAP_TRANSFER_ERROR after the required
 *     data-phase back-off instead of leaking the raw ACK value;
 *   - every completed transfer ends with SWDIO parked output-high, matching
 *     CMSIS SW_DP's final OUT_ENABLE/OUT(1), by queuing the local clockless
 *     PIO park_cmd after the transfer's commands and waiting for the PIO to
 *     become idle again; the (1,8) read fast path instead queues READ_TAIL,
 *     which includes that park; no extra SWCLK;
 *   - no stdio/logging and no upstream FreeRTOS dependency.
 *
 * Original upstream notice:
 *
 * Copyright (c) 2013-2022 ARM Limited. All rights reserved.
 * Copyright (c) 2022 Raspberry Pi Ltd
 *
 * SPDX-License-Identifier: Apache-2.0
 *
 * Licensed under the Apache License, Version 2.0 (the License); you may
 * not use this file except in compliance with the License.
 * You may obtain a copy of the License at
 *
 * www.apache.org/licenses/LICENSE-2.0
 *
 * Unless required by applicable law or agreed to in writing, software
 * distributed under the License is distributed on an "AS IS" BASIS, WITHOUT
 * WARRANTIES OR CONDITIONS OF ANY KIND, either express or implied.
 * See the License for the specific language governing permissions and
 * limitations under the License.
 */

#include "dap_ram.h"
#include "dap_stats.h"
#include "DAP_config.h"
#include "DAP.h"
#include "probe.h"

#if defined(HAND_DAP_PROFILE) && (HAND_DAP_PROFILE)
#include "dap_profile.h"
#endif

#ifdef HAND_DAP_DIAGNOSTIC_CAPTURE
#include "dap_capture.h"
/* Per-transfer context for the diagnostic capture hooks. Worker context
 * only (SWD_Transfer never runs elsewhere), so plain statics are safe.
 * raw_ack preserves the ACK the target actually drove even when the local
 * parity check replaces it with DAP_TRANSFER_ERROR (ack_before_parity). */
static uint8_t cap_raw_ack;
static uint8_t cap_parity_bit;
#endif

#if ((DAP_SWD != 0) || (DAP_JTAG != 0))
void HAND_DAP_RAM_FUNC SWJ_Sequence(uint32_t count, const uint8_t *data) {
    while (count != 0U && data != NULL) {
        uint32_t const bits = count > 8U ? 8U : count;
        if (!probe_write_bits(bits, *data++)) {
            return;
        }
        count -= bits;
    }
}
#endif

#if (DAP_SWD != 0)
void HAND_DAP_RAM_FUNC SWD_Sequence(uint32_t info, const uint8_t *swdo, uint8_t *swdi) {
    uint32_t n = info & SWD_SEQUENCE_CLK;
    if (n == 0U) {
        n = 64U;
    }

    if ((info & SWD_SEQUENCE_DIN) != 0U) {
        if (swdi == NULL) {
            return;
        }
        while (n != 0U) {
            uint32_t const bits = n > 8U ? 8U : n;
            uint32_t value;
            if (!probe_read_bits(bits, &value)) {
                return;
            }
            *swdi++ = (uint8_t)value;
            n -= bits;
        }
        // The caller restores SWDIO output once after the whole DAP
        // SWD_Sequence command; enabling here would drive between two DIN
        // segments and would not match upstream's final PIN_* action.
    } else {
        if (swdo == NULL) {
            return;
        }
        while (n != 0U) {
            uint32_t const bits = n > 8U ? 8U : n;
            if (!probe_write_bits(bits, *swdo++)) {
                return;
            }
            n -= bits;
        }
    }
}
#endif

#if (DAP_SWD != 0)
static uint8_t HAND_DAP_RAM_FUNC swd_transfer_error(uint32_t request, uint32_t *data,
                                                    uint32_t value) {
    (void)request;
    (void)value;
#if HAND_DAP_PROFILE_WIRE
    hand_dap_profile_transfer_error(HAND_DAP_PROFILE_ERROR_IO);
#endif
#ifdef HAND_DAP_DIAGNOSTIC_CAPTURE
    // I/O-level failure (deadline/epoch/abort): report the transfer to the
    // capture with a sentinel raw ACK so a strobe never wedges armed. This
    // is the single hook for every path that terminates before swd_finish;
    // swd_finish hooks separately, and a park failure inside swd_finish
    // must not route back here (double count).
    hand_dap_capture_after_transfer(request, cap_raw_ack, DAP_TRANSFER_ERROR, value,
                                    cap_parity_bit);
#endif
#if HAND_DAP_PROFILE_WIRE
    hand_dap_profile_transfer_end(DAP_TRANSFER_ERROR, false);
#endif
    if (data != NULL) {
        *data = 0U;
    }
    return DAP_TRANSFER_ERROR;
}

static uint8_t HAND_DAP_RAM_FUNC swd_finish_result(uint8_t ack, uint32_t request, uint32_t *data,
                                                   uint32_t value, bool parked) {
#ifdef HAND_DAP_DIAGNOSTIC_CAPTURE
    // The hook sees the real final status: a failed park is recorded as
    // ERROR, never as a fake success. value is the transfer's own local data
    // view (e.g. the RDBUFF readback of a check-write whose caller passed
    // data == NULL).
    hand_dap_capture_after_transfer(request, cap_raw_ack, parked ? ack : DAP_TRANSFER_ERROR, value,
                                    cap_parity_bit);
#endif
#if HAND_DAP_PROFILE_WIRE
    if (!parked) {
        // Distinguish a park failure from an I/O/ACK/parity error path that
        // never attempted a park. transfer_error() is aggregated at end().
        hand_dap_profile_transfer_error(HAND_DAP_PROFILE_ERROR_PARK);
    }
    hand_dap_profile_transfer_end(ack, parked);
#endif
    if (!parked) {
        hand_dap_stats_swd_park_failed(request);
        if (data != NULL) {
            *data = 0U;
        }
        return DAP_TRANSFER_ERROR;
    }
    return ack;
}

static uint8_t HAND_DAP_RAM_FUNC swd_finish(uint8_t ack, uint32_t request, uint32_t *data,
                                            uint32_t value) {
    // CMSIS SW_DP leaves SWDIO output-high after every completed transfer
    // (including WAIT/FAULT and protocol errors). The backend performs this
    // without an extra SWCLK cycle. Park FIRST: the diagnostic capture hook
    // below runs only against the finished bus state, so draining the
    // capture cannot shift the parity -> turnaround -> park timing the
    // baseline transfer uses.
    bool const parked = probe_park_swdio();
    return swd_finish_result(ack, request, data, value, parked);
}

// SWD Transfer I/O
//   request: A[3:2] RnW APnDP
//   data:    DATA[31:0]
//   return:  ACK[2:0]
uint8_t HAND_DAP_RAM_FUNC SWD_Transfer(uint32_t request, uint32_t *data) {
    uint8_t prq = 0U;
    uint32_t value = 0U;
    uint32_t parity;
    uint32_t n;

    // The request packet is eight bits. Build it exactly as upstream: start,
    // A[3:2], parity over RnW/APnDP/A[3:2], stop=0, park=1.
    prq |= (1U << 0);
    parity = 0U;
    for (n = 1U; n < 5U; ++n) {
        uint32_t const bit = (request >> (n - 1U)) & 1U;
        prq |= (uint8_t)(bit << n);
        parity += bit;
    }
    prq |= (uint8_t)((parity & 1U) << 5U);
    prq |= (uint8_t)(1U << 7U);
#ifdef HAND_DAP_DIAGNOSTIC_CAPTURE
    cap_raw_ack = 0xFFU;
    cap_parity_bit = 0U;
    hand_dap_capture_on_transfer(request);
#endif
#if HAND_DAP_PROFILE_WIRE
    hand_dap_profile_transfer_begin(request);
#endif
    if (!probe_write_bits(8U, prq)) {
        return swd_transfer_error(request, data, value);
    }

    // Turnaround + three ACK bits. Read them in one <=32-bit command; the PIO
    // right-aligns the result, so shift off the turnaround bits.
    uint32_t ack_raw;
    uint32_t const ack_bits = (uint32_t)DAP_Data.swd_conf.turnaround + 3U;
    if (!probe_read_bits(ack_bits, &ack_raw)) {
        return swd_transfer_error(request, data, value);
    }
    uint8_t ack = (uint8_t)(ack_raw >> DAP_Data.swd_conf.turnaround);
#ifdef HAND_DAP_DIAGNOSTIC_CAPTURE
    cap_raw_ack = ack;
#endif
#if HAND_DAP_PROFILE_WIRE
    hand_dap_profile_transfer_ack(ack);
#endif

    if (ack == DAP_TRANSFER_OK) {
        if ((request & DAP_TRANSFER_RnW) != 0U) {
            uint32_t parity_bit;
            if (!probe_read_bits33(&value, &parity_bit)) {
                return swd_transfer_error(request, data, value);
            }
            parity = (uint32_t)__builtin_popcount(value);
#ifdef HAND_DAP_DIAGNOSTIC_CAPTURE
            cap_parity_bit = (uint8_t)parity_bit;
#endif
            if (((parity ^ parity_bit) & 1U) != 0U) {
                // A correct data phase happened, but the parity is wrong.
                hand_dap_stats_swd_parity(request, value, parity_bit);
#if HAND_DAP_PROFILE_WIRE
                hand_dap_profile_transfer_error(HAND_DAP_PROFILE_ERROR_PARITY);
#endif
                ack = DAP_TRANSFER_ERROR;
            }
            if (data != NULL) {
                *data = value;
            }
            // Fast path: the benchmark/host configuration is turnaround=1,
            // idle_cycles=8. One READ_TAIL command replaces the separate
            // input-turnaround command/data, output-zero idle command/data and
            // clockless park command, while emitting the same 1+8 target
            // clocks. The PIO command itself parks, so do not call the normal
            // parking swd_finish() afterwards. Other configurations keep the
            // baseline sequence below unchanged.
            if (DAP_Data.swd_conf.turnaround == 1U && DAP_Data.transfer.idle_cycles == 8U) {
#if HAND_DAP_PROFILE_WIRE
                hand_dap_profile_transfer_tail_begin(true);
#endif
                if (!probe_read_tail(DAP_Data.swd_conf.turnaround, DAP_Data.transfer.idle_cycles)) {
                    // READ_TAIL includes the park; if it fails, the transfer's
                    // park step failed and the diagnostic hook is still called
                    // exactly once by swd_transfer_error().
                    hand_dap_stats_swd_park_failed(request);
#if HAND_DAP_PROFILE_WIRE
                    hand_dap_profile_transfer_error(HAND_DAP_PROFILE_ERROR_PARK);
#endif
                    return swd_transfer_error(request, data, value);
                }
                return swd_finish_result(ack, request, data, value, true);
            }
            // Read direction: return SWDIO to input for the turnaround.
#if HAND_DAP_PROFILE_WIRE
            hand_dap_profile_transfer_tail_begin(false);
#endif
            if (!probe_hiz_clocks(DAP_Data.swd_conf.turnaround)) {
                return swd_transfer_error(request, data, value);
            }
        } else {
            if (!probe_hiz_clocks(DAP_Data.swd_conf.turnaround)) {
                return swd_transfer_error(request, data, value);
            }
            value = data != NULL ? *data : 0U;
            parity = (uint32_t)__builtin_popcount(value);
            if (!probe_write_bits(32U, value) || !probe_write_bits(1U, parity & 1U)) {
                return swd_transfer_error(request, data, value);
            }
#if HAND_DAP_PROFILE_WIRE
            hand_dap_profile_transfer_tail_begin(false);
#endif
        }

        // Idle cycles are output zeros. probe_write_zeros splits >32 into
        // explicit zero commands; never let the 32-bit OSR provide stale bits.
        if (DAP_Data.transfer.idle_cycles != 0U &&
            !probe_write_zeros(DAP_Data.transfer.idle_cycles)) {
            return swd_transfer_error(request, data, value);
        }
        return swd_finish(ack, request, data, value);
    }

    if (ack == DAP_TRANSFER_WAIT || ack == DAP_TRANSFER_FAULT) {
        if (DAP_Data.swd_conf.data_phase != 0U) {
            if ((request & DAP_TRANSFER_RnW) != 0U) {
                // Dummy RDATA[31:0] + parity: use the paired command so the
                // PIO clocks data and parity back-to-back.
                uint32_t dummy_parity;
                if (!probe_read_bits33(&value, &dummy_parity)) {
                    return swd_transfer_error(request, data, value);
                }
            }
        }
#if HAND_DAP_PROFILE_WIRE
        hand_dap_profile_transfer_tail_begin(false);
#endif
        if (!probe_hiz_clocks(DAP_Data.swd_conf.turnaround)) {
            return swd_transfer_error(request, data, value);
        }
        if (DAP_Data.swd_conf.data_phase != 0U && (request & DAP_TRANSFER_RnW) == 0U) {
            // Dummy WDATA[31:0] + parity.
            if (!probe_write_bits(32U, 0U) || !probe_write_bits(1U, 0U)) {
                return swd_transfer_error(request, data, value);
            }
        }
        return swd_finish(ack, request, data, value);
    }

    // Invalid/protocol-error ACK: back off the data phase. The exact number is
    // turnaround + 33 bits; split it rather than using an over-32-bit read.
    hand_dap_stats_swd_invalid_ack(ack, request);
#if HAND_DAP_PROFILE_WIRE
    hand_dap_profile_transfer_error(HAND_DAP_PROFILE_ERROR_INVALID_ACK);
#endif
    n = (uint32_t)DAP_Data.swd_conf.turnaround + 32U + 1U;
    while (n != 0U) {
        uint32_t const bits = n > 32U ? 32U : n;
        if (!probe_read_bits(bits, &value)) {
            return swd_transfer_error(request, data, value);
        }
        n -= bits;
    }
#if HAND_DAP_PROFILE_WIRE
    hand_dap_profile_transfer_tail_begin(false);
#endif
    return swd_finish(DAP_TRANSFER_ERROR, request, data, value);
}
#endif
