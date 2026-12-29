/*
 * Copyright (C) 2026 Xiaomi Corporation
 *
 * SPDX-License-Identifier: Apache-2.0
 */

/*
 * Validated CMSIS-DAP command entry point for the SWD/PIO backend.
 *
 * This is the only protocol entry point. It is called by the DAP worker, not by
 * the USB transport or USB callbacks. It validates the full logical command
 * length and response upper bound before handing allowed commands to upstream
 * DAP_ProcessCommand(); Connect/Disconnect/SWJ_Clock/SWJ_Pins/Delay/ResetTarget/
 * TransferAbort/WriteABORT are handled locally. JTAG, SWO, Queue/Execute,
 * vendor and unsupported sequence forms are rejected. Trailing bulk padding is
 * ignored.
 */

#pragma once

#include <stdbool.h>
#include <stdint.h>

// Initialise upstream DAP state (DAP_Setup) and clear the abort flag. Worker
// task only; never call from a USB init/reset callback, because a bus reset can
// race a query already running in the worker. The worker calls this on every
// observed session-epoch change, including an idle reset with no request, so the
// PIO backend can tear down the old session promptly.
void hand_dap_query_init(void);

// True while a DAP host holds an SWD connection: it sent DAP_Connect for SWD
// without a later DAP_Disconnect. The worker uses this to refuse lending the
// lines (`swd-uart-mode`, design D5). Never touches hardware.
bool hand_dap_query_connected(void);

// Process one request packet in the worker task. request_len is the actual
// number of bytes received on the bulk OUT endpoint (1..HAND_DAP_PACKET_SIZE).
// expected_epoch and abort_generation are the values captured under the
// session lock when the IO task queued this request. If either the epoch or the
// abort token differs while the command is running, probe_check() tears the
// hardware down and the command returns an error response. CMSIS-DAP v2 hosts
// may pad a command to 64 bytes. Each
// command is validated against its complete logical length before any hardware
// is touched; trailing padding is ignored (it need not be zero). This function
// returns the number of response bytes written to response (1..response_cap),
// or 0 for the deliberate TransferAbort no-response case or zero capacity.
uint16_t hand_dap_query(const uint8_t *request, uint16_t request_len, uint32_t expected_epoch,
                        uint32_t abort_generation, uint8_t *response, uint16_t response_cap);
