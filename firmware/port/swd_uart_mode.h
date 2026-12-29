/*
 * Copyright (C) 2026 Xiaomi Corporation
 *
 * SPDX-License-Identifier: Apache-2.0
 */

/*
 * Which function the DUT debug lines carry, and the cross-core request that
 * changes it (spec `swd-uart-mode`, design D1-D3).
 *
 * The DAP worker on core 0 is the only executor: it alone knows whether an SWD
 * connection is open, and it already serializes everything that touches the
 * probe. The script on core 1 publishes a request and waits for the reply
 * carrying the same sequence number.
 *
 * No MicroPython and no pico headers.
 */

#pragma once

#include <stdbool.h>
#include <stddef.h>
#include <stdint.h>

// Script-side bound on one selection. Above the longest interval the io task
// is not scheduled (a file-store write, about 130 ms); a timed-out request is
// not withdrawn (design D2).
#define HAND_MODE_WAIT_MS (1000U)

enum {
    HAND_FUNC_SWD = 0,
    HAND_FUNC_UART = 1,
    // No function with this value; hand_mode_lookup() reports it for a name
    // the module does not provide.
    HAND_FUNC_NONE = -1,
};

enum {
    // hand_mode_reply() status: the request was served and the function is in
    // effect (possibly unchanged).
    HAND_MODE_REPLY_OK = 0,
    // An SWD connection was open; nothing changed.
    HAND_MODE_REPLY_BUSY = 1,
    // Defensive only: an invalid published function value was discarded.
    HAND_MODE_REPLY_FAILED = 2,
};

// Maps "swd" and "uart"; anything else (including a NULL name) is
// HAND_FUNC_NONE. No state is touched.
int hand_mode_lookup(const char *name, size_t len);

// The function in effect. Read-only, no side effects: safe to call from the
// script core while a DAP host holds a session.
int hand_mode_state(void);
bool hand_mode_is_uart(void);

// Core 1: publish a request and return its sequence number (non-zero). The
// request is not withdrawn if the caller stops waiting.
uint32_t hand_mode_request(int function);

// Core 1: true when the reply to `request_seq` has been published; *status is
// HAND_MODE_REPLY_OK, _BUSY (or _FAILED). A reply that answers another
// request is not this one's answer.
bool hand_mode_reply(uint32_t request_seq, int *status);

// Core 0 (io task): is there a request the worker has not served yet? Used
// only to kick the worker; the decision is made in hand_mode_serve().
bool hand_mode_request_pending(void);

// Core 0 (DAP worker, the sole executor): serve the newest pending request.
// `swd_connected` is whether a DAP host currently holds an SWD session; any
// request then answers EBUSY and changes nothing, including one for the
// function already in effect. A request for the function in effect otherwise
// answers OK without touching the hardware. Returns true if it served a
// request (so the task loop makes another pass), false when there was nothing
// (or the publication was mid-flight).
bool hand_mode_serve(bool swd_connected);
