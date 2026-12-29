/*
 * Copyright (C) 2026 Xiaomi Corporation
 *
 * SPDX-License-Identifier: Apache-2.0
 */

/*
 * CMSIS-DAP protocol worker: private DAP state, session epoch, and the only
 * call site of the validated query wrapper.
 *
 * This file deliberately has no TinyUSB, pico stdio, hand_ctl_*(), printf, or
 * core-1 dependency. It can be compiled for the host worker/session tests.
 * Requests are copied into the session FIFO by the IO task; this worker runs
 * them strictly serially and copies each result into the matching response
 * entry using the request id assigned at ingress.
 */

#include <stddef.h>
#include <string.h>

#include "dap_packet.h"
#include "dap_query.h"
#include "dap_session.h"
#include "dap_worker.h"

#include "swd_uart_mode.h"

#if defined(HAND_DAP_PROFILE) && (HAND_DAP_PROFILE)
#include "dap_profile.h"
#endif

static bool worker_initialized;
static uint32_t worker_epoch;
static bool pending_valid;
static bool pending_no_response;
static hand_dap_message_t pending;

void hand_dap_worker_init(void) {
    // Worker-only: DAP_Setup() and the upstream abort flag are private state.
    hand_dap_query_init();
    worker_epoch = hand_dap_session_epoch();
    pending_valid = false;
    pending_no_response = false;
    worker_initialized = true;
}

// Bring private query state to the current session epoch. This runs even when
// no request is queued: reset/open kicks the worker so the PIO backend can
// tear down its old session (PORT_OFF) promptly instead of waiting for the next
// command. The completed response, if any, belongs to the discarded epoch.
static bool sync_worker_epoch(void) {
    uint32_t const epoch = hand_dap_session_epoch();

    if (worker_epoch == epoch) {
        return false;
    }
    pending_valid = false;
    pending_no_response = false;
    hand_dap_query_init();
    worker_epoch = epoch;
    return true;
}

static bool worker_commit(uint32_t epoch, uint32_t request_id, const uint8_t *response,
                          uint16_t response_len, bool no_response) {
    if (epoch != hand_dap_session_epoch()) {
        // The session moved on while this result waited. It belongs to the
        // discarded epoch; never submit it to the new host session.
        pending_valid = false;
        pending_no_response = false;
        hand_dap_worker_notify_io();
        return true;
    }

    // Sample at publish-call entry, before the post can become visible to IO.
    // The timestamp therefore includes publication cost; it is not the instant
    // IO can first observe the response. Recording happens only after a
    // successful post, so a failed/retried post cannot reuse an old timestamp.
#if HAND_DAP_PROFILE_IO
    uint32_t const published_us = hand_dap_profile_now_us();
#endif
    bool const posted =
        no_response ? hand_dap_session_post_no_response(epoch, request_id)
                    : hand_dap_session_post_response(epoch, request_id, response, response_len);
    if (posted) {
        pending_valid = false;
        pending_no_response = false;
#if HAND_DAP_PROFILE_IO
        hand_dap_profile_worker_published(epoch, request_id, published_us);
#endif
        hand_dap_worker_notify_io();
        return true;
    }

    // The atomic commit can lose to a reset. Drop that stale result instead of
    // keeping it as pending. Same-epoch failure is only possible if the
    // two-entry response FIFO is unexpectedly full; retain the completed result
    // for one more step rather than dropping a real response. IO kicks after
    // every take, so no polling is needed.
    if (epoch != hand_dap_session_epoch()) {
        pending_valid = false;
        pending_no_response = false;
        hand_dap_worker_notify_io();
        return true;
    }
    pending.epoch = epoch;
    pending.request_id = request_id;
    pending.len = response_len;
    pending_no_response = no_response;
    if (!no_response) {
        memcpy(pending.data, response, response_len);
    }
    pending_valid = true;
    hand_dap_worker_notify_io();
    return false;
}

static bool flush_pending_response(void) {
    return worker_commit(pending.epoch, pending.request_id, pending.data, pending.len,
                         pending_no_response);
}

bool hand_dap_worker_step(void) {
    if (!worker_initialized) {
        return false;
    }

    bool const epoch_changed = sync_worker_epoch();

    // The function switch is served here and nowhere else: the worker is the
    // one executor that knows whether an SWD session is open (design D1/D3).
    // It runs before the request FIFO so a pending select cannot wait behind a
    // long command; the transition is a handful of register writes.
    bool const mode_served = hand_mode_serve(hand_dap_query_connected());

    if (pending_valid) {
        return flush_pending_response() || mode_served;
    }

    hand_dap_message_t request;
    if (!hand_dap_session_take_request(&request)) {
        // Report the epoch transition as work even when idle. The task loop
        // then makes one more pass and sleeps; no request was needed to reset
        // the private query state.
        return epoch_changed || mode_served;
    }

    // A reset can land between the idle sync and take_request. Sync again
    // before executing the request; this also initializes the new epoch's
    // query state if the request itself belongs to the new epoch.
    (void)sync_worker_epoch();
    uint32_t const epoch = worker_epoch;
    if (request.epoch != epoch) {
        hand_dap_worker_notify_io();
        return true;
    }

#if HAND_DAP_PROFILE_IO
    // Correlate the worker interval with the IO slot. The command id filter
    // keeps profile control packets out of the handoff counters.
    hand_dap_profile_worker_started(epoch, request.request_id, request.data[0]);
#endif

    uint8_t response[HAND_DAP_PACKET_SIZE];
    uint16_t response_len = hand_dap_query(request.data, request.len, request.epoch,
                                           request.abort_generation, response, sizeof(response));
    bool const no_response =
        response_len == 0U && request.len > 0U && request.data[0] == HAND_DAP_ID_TRANSFER_ABORT;
    if (response_len == 0U && !no_response) {
        // hand_dap_query always emits at least ID_DAP_Invalid for a non-empty
        // request, except for the deliberate no-response abort. Keep the
        // channel alive if that contract ever breaks.
        response[0] = HAND_DAP_ID_INVALID;
        response_len = 1U;
    }
    if (response_len > sizeof(response)) {
        response[0] = HAND_DAP_ID_INVALID;
        response_len = 1U;
    }

    // Reset during the query: the request belongs to the old epoch. Discard
    // its result; the next step resets DAP state before doing anything else.
    if (hand_dap_session_epoch() != epoch) {
        hand_dap_worker_notify_io();
        return true;
    }

    return worker_commit(epoch, request.request_id, response, response_len, no_response);
}
