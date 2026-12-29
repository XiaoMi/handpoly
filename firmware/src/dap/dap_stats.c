/*
 * Copyright (C) 2026 Xiaomi Corporation
 *
 * SPDX-License-Identifier: Apache-2.0
 */

/*
 * Storage for the CMSIS-DAP diagnostics described in dap_stats.h.
 *
 */

#include "dap_stats.h"

// Initialized once at boot. The worker is the only writer; the aligned volatile
// fields let a reader on another core copy them without a lock. The last-value
// fields use a sentinel so "no bad ACK yet" is distinct from a real ACK 0.
hand_dap_stats_t hand_dap_stats = {
    .swd_last_bad_ack = HAND_DAP_STATS_NONE,
    .swd_last_request = HAND_DAP_STATS_NONE,
};
