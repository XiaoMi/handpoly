/*
 * Copyright (C) 2026 Xiaomi Corporation
 *
 * SPDX-License-Identifier: Apache-2.0
 */

/*
 * Narrow RP2350 DCD adapter for revoking one CMSIS-DAP bulk endpoint.
 *
 * The pinned TinyUSB RP2040/RP2350 DCD has no endpoint-close operation and
 * its clear-stall path only resets the PID and clears STALL. This adapter is
 * compiled in the same translation unit as the pinned dcd_rp2040.c, so it can
 * reset the DCD's private endpoint state instead of guessing from registers.
 *
 * Only core-0 thread context calls hand_dap_dcd_cancel(). It masks USBCTRL_IRQ
 * for the bounded abort wait, never waits without a deadline and never writes
 * the DPRAM buffer control unless ABORT_DONE says that it is safe. A timeout
 * suppresses deferred DCD work for that endpoint and leaves ABORT asserted;
 * the transport then blocks only the DAP channel until a later CLEAR or bus
 * reset.
 */

#pragma once

#include <stdbool.h>
#include <stdint.h>

#define HAND_DAP_DCD_ABORT_TIMEOUT_US (100U)

typedef enum {
    HAND_DAP_DCD_CANCELLED = 0,
    HAND_DAP_DCD_DEFERRED,
    HAND_DAP_DCD_ABORT_TIMEOUT,
} hand_dap_dcd_result_t;

// Cancel the active/armed transfer on ep_addr and prepare the endpoint for a
// fresh transfer. On success this clears hw_endpoint active/pending/remaining/
// xferred/user_buf, clears both DPRAM buffer-control halves and the endpoint's
// BUF_STATUS bit, and restores CLEAR_FEATURE's DATA0 PID. It does not disable
// the endpoint or free its DCD buffer allocation.
//
// On ABORT_TIMEOUT the endpoint remains active and ABORT stays asserted; DCD
// deferred-start and stale completion handling for that endpoint are
// suppressed, and buffer control is not touched. The caller must not re-arm.
hand_dap_dcd_result_t hand_dap_dcd_cancel(uint8_t ep_addr);

// Hardware reset after dcd_open()/configuration. The DCD has already reset the
// endpoint, so this only clears stale abort/status/private state and restores
// the DATA0 PID before the first arm.
void hand_dap_dcd_reset_ep(uint8_t ep_addr);

// Initialization/reinitialization path: software-only cleanup of the adapter's
// suppression mask. This must not perform register I/O. Bus reset must NOT call
// it: the DCD reset clears hw_endpoints but not BUF_STATUS, so a timed-out
// endpoint must remain suppressed until hand_dap_dcd_reset_ep() runs after the
// endpoint is reopened.
void hand_dap_dcd_reset_state(void);
