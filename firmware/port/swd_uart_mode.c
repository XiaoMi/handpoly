/*
 * Copyright (C) 2026 Xiaomi Corporation
 *
 * SPDX-License-Identifier: Apache-2.0
 */

/*
 * The two DUT debug lines carry either SWD or the DUT serial port. This is the
 * single function word and the only place that changes it (design D1/D3).
 *
 * No MicroPython, no pico-sdk. The hardware is reached only through
 * port/swd_uart_bridge.c, whose UART/pad side is the seam in
 * port/swd_uart_hw.h.
 *
 * Ownership: the DAP worker (core 0) is the only caller of
 * hand_mode_serve(); the script side (core 1) only publishes a request and
 * waits for the matching reply. Both publications are a single word with an
 * odd/even sequence and release/acquire ordering, the pattern
 * port/stdio_bridge.c uses for the interrupt selector. A reply is tied to the
 * request sequence it answers, so a late reply can never satisfy a later
 * request, and a request is never withdrawn: after a timeout it may still be
 * served, and hand_mode_state() reports what happened.
 */

#include <string.h>

#include "swd_uart_mode.h"

#include "swd_uart_bridge.h"

// The function in effect. Written by the worker only, after the hardware
// transition it names has completed; read by state() and the DAP gates.
static volatile int mode_function = HAND_FUNC_SWD;

// Core 1 -> worker request. request_seq is even when the pair is coherent.
static volatile uint32_t request_seq;
static volatile uint32_t request_function;
// Highest request sequence the worker has answered (worker-owned).
static volatile uint32_t served_seq;

// Worker -> core 1 reply: a sequence counter (odd while the answer is being
// written) plus the request it answers.
static volatile uint32_t reply_counter;
static volatile uint32_t reply_request;
static volatile uint32_t reply_status;

int hand_mode_lookup(const char *name, size_t len) {
    if (name == NULL) {
        return HAND_FUNC_NONE;
    }
    if (len == 3U && memcmp(name, "swd", 3U) == 0) {
        return HAND_FUNC_SWD;
    }
    if (len == 4U && memcmp(name, "uart", 4U) == 0) {
        return HAND_FUNC_UART;
    }
    return HAND_FUNC_NONE;
}

int hand_mode_state(void) { return mode_function; }

bool hand_mode_is_uart(void) { return mode_function == HAND_FUNC_UART; }

uint32_t hand_mode_request(int function) {
    // Publish: odd sequence, payload, even sequence. The worker retries a
    // snapshot taken across a publication instead of spinning on it.
    uint32_t const seq = __atomic_load_n(&request_seq, __ATOMIC_RELAXED) + 1U;
    __atomic_store_n(&request_seq, seq, __ATOMIC_RELEASE);
    __atomic_store_n(&request_function, (uint32_t)function, __ATOMIC_RELEASE);
    __atomic_store_n(&request_seq, seq + 1U, __ATOMIC_RELEASE);
    return seq + 1U;
}

static bool request_snapshot(uint32_t *seq, int *function) {
    uint32_t const first = __atomic_load_n(&request_seq, __ATOMIC_ACQUIRE);
    if ((first & 1U) != 0U) {
        return false;
    }
    int const value = (int)__atomic_load_n(&request_function, __ATOMIC_ACQUIRE);
    if (__atomic_load_n(&request_seq, __ATOMIC_ACQUIRE) != first) {
        return false;
    }
    *seq = first;
    *function = value;
    return true;
}

bool hand_mode_request_pending(void) {
    uint32_t seq;
    int function;
    return request_snapshot(&seq, &function) && seq != served_seq;
}

bool hand_mode_reply(uint32_t request_seq_to_match, int *status) {
    uint32_t const first = __atomic_load_n(&reply_counter, __ATOMIC_ACQUIRE);
    if ((first & 1U) != 0U) {
        // A reply is being written; try again later, do not spin here.
        return false;
    }
    uint32_t const answered = __atomic_load_n(&reply_request, __ATOMIC_ACQUIRE);
    int const value = (int)__atomic_load_n(&reply_status, __ATOMIC_ACQUIRE);
    if (__atomic_load_n(&reply_counter, __ATOMIC_ACQUIRE) != first ||
        answered != request_seq_to_match) {
        // Torn, or the answer to another request: a late reply must never
        // satisfy a later wait.
        return false;
    }
    if (status != NULL) {
        *status = value;
    }
    return true;
}

static void publish_reply(uint32_t answered, int status) {
    uint32_t const counter = __atomic_load_n(&reply_counter, __ATOMIC_RELAXED) + 1U;
    __atomic_store_n(&reply_counter, counter, __ATOMIC_RELEASE);
    __atomic_store_n(&reply_request, answered, __ATOMIC_RELEASE);
    __atomic_store_n(&reply_status, (uint32_t)status, __ATOMIC_RELEASE);
    __atomic_store_n(&reply_counter, counter + 1U, __ATOMIC_RELEASE);
}

bool hand_mode_serve(bool swd_connected) {
    uint32_t seq;
    int function;
    if (!request_snapshot(&seq, &function)) {
        // Mid-publication: try again on the next step, do not spin here.
        return false;
    }
    if (seq == served_seq) {
        return false;
    }
    if (function != HAND_FUNC_SWD && function != HAND_FUNC_UART) {
        // Only the module publishes requests and it validates the name first;
        // treat a corrupt value as an answered no-op rather than acting on it.
        served_seq = seq;
        publish_reply(seq, HAND_MODE_REPLY_FAILED);
        return true;
    }

    int status = HAND_MODE_REPLY_OK;
    if (swd_connected) {
        // A host holds the SWD session: refuse every request and change
        // nothing (spec "Selection completes or raises", "SWD connection is
        // open"). This includes a request for the function already in effect:
        // the script must still learn that the session owns the lines.
        status = HAND_MODE_REPLY_BUSY;
    } else if (function == HAND_FUNC_UART) {
        if (mode_function != HAND_FUNC_UART) {
            // Hardware first, then the word naming it: the pads are attached
            // and the port is programmed before state() can report uart. A
            // host coding request can arrive while the io task shares core 0,
            // so the settle step programs the coding now stored before the
            // reply says the function is in effect (defect D-B/D-E).
            hand_uart_bridge_lend();
            mode_function = HAND_FUNC_UART;
            hand_uart_bridge_settle();
        }
    } else if (mode_function != HAND_FUNC_SWD) {
        hand_uart_bridge_reclaim();
        mode_function = HAND_FUNC_SWD;
    }
    // Answer after the function is in effect -- pads, port and its coding --
    // so a granted select returning means the next state() already reports it
    // and no reply is observable before the transition has finished.
    served_seq = seq;
    publish_reply(seq, status);
    return true;
}
