/*
 * Copyright (C) 2026 Xiaomi Corporation
 *
 * SPDX-License-Identifier: Apache-2.0
 */

/*
 * Read-only CMSIS-DAP transport/protocol diagnostics.
 *
 * The DAP worker is the only writer. Every field stays an aligned 32-bit
 * volatile counter/value so a reader on another core can copy one without a lock
 * while the worker writes that same word. Objects are never reset after boot;
 * they are small, permanent, and must not be used for protocol decisions.
 */

#pragma once

#include <stdint.h>

// Sentinel for "no bad ACK/request recorded yet", so a zero-initialized field
// cannot be mistaken for a real target ACK 0 or request 0.
#define HAND_DAP_STATS_NONE (0xFFFFFFFFU)

typedef struct __attribute__((aligned(4))) {
    // probe.c: the three conditions in probe_check() that tear down the PIO.
    volatile uint32_t probe_deadline;
    volatile uint32_t probe_epoch;
    volatile uint32_t probe_abort_generation;

    // sw_dp_pio.c: completed SWD transfers that ended in a bad data/ACK state.
    volatile uint32_t swd_parity;
    volatile uint32_t swd_invalid_ack;
    volatile uint32_t swd_park_failed;

    // First data-parity error after boot, kept for diagnosing a one-off
    // read-phase fault. valid is written last; zero means no such error yet.
    volatile uint32_t swd_first_parity_valid;
    volatile uint32_t swd_first_parity_request;
    volatile uint32_t swd_first_parity_value;
    volatile uint32_t swd_first_parity_bit;

    // Last invalid ACK (0..7) and last request associated with a bad SWD event.
    volatile uint32_t swd_last_bad_ack;
    volatile uint32_t swd_last_request;
} hand_dap_stats_t;

extern hand_dap_stats_t hand_dap_stats;

// Worker-only writers. These are inline so the RAM-resident SWD paths do not
// need to call into flash merely to bump a diagnostic counter.
static inline void hand_dap_stats_probe_deadline(void) { hand_dap_stats.probe_deadline++; }

static inline void hand_dap_stats_probe_epoch(void) { hand_dap_stats.probe_epoch++; }

static inline void hand_dap_stats_probe_abort_generation(void) {
    hand_dap_stats.probe_abort_generation++;
}

static inline void hand_dap_stats_swd_parity(uint32_t request, uint32_t value,
                                             uint32_t parity_bit) {
    hand_dap_stats.swd_parity++;
    if (hand_dap_stats.swd_first_parity_valid == 0U) {
        hand_dap_stats.swd_first_parity_request = request;
        hand_dap_stats.swd_first_parity_value = value;
        hand_dap_stats.swd_first_parity_bit = parity_bit & 1U;
        // Publish completeness only after all three payload fields are stored.
        hand_dap_stats.swd_first_parity_valid = 1U;
    }
    hand_dap_stats.swd_last_request = request;
}

static inline void hand_dap_stats_swd_invalid_ack(uint32_t ack, uint32_t request) {
    hand_dap_stats.swd_invalid_ack++;
    hand_dap_stats.swd_last_bad_ack = ack;
    hand_dap_stats.swd_last_request = request;
}

static inline void hand_dap_stats_swd_park_failed(uint32_t request) {
    hand_dap_stats.swd_park_failed++;
    hand_dap_stats.swd_last_request = request;
}
