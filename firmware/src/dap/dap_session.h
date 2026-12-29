/*
 * Copyright (C) 2026 Xiaomi Corporation
 *
 * SPDX-License-Identifier: Apache-2.0
 */

/*
 * Static two-request/two-response session mailboxes for the CMSIS-DAP worker.
 *
 * The USB transport (IO task) and the DAP worker are both core-0 tasks. They
 * exchange real request/response FIFOs of HAND_DAP_PACKET_COUNT entries, not a
 * hidden extra slot. Every request gets a session-scoped request id and an
 * abort-generation snapshot under the same short critical section that queues
 * it. The response carries that request id so the transport can prove that a
 * result belongs to an accepted request instead of mixing two pipelines.
 *
 * TransferAbort is deliberately out of band: IO records an atomic generation
 * bump, with no normal credit and no response entry. The worker snapshots the
 * generation carried by each queued request, so an abort accepted before the
 * worker begins the command is not lost, while an abort accepted before the
 * request ingress cannot poison a later command.
 *
 * A reset/open starts a new epoch and drops everything still queued for the old
 * epoch. Epochs and abort generations are compared for equality, never ordered.
 */

#pragma once

#include <stdbool.h>
#include <stdint.h>

#include "dap_packet.h"

typedef struct {
    uint32_t epoch;
    uint32_t request_id;
    uint32_t abort_generation;
    uint16_t len;
    uint8_t data[HAND_DAP_PACKET_SIZE];
} hand_dap_message_t;

// Initialize both queues and set the first epoch. Call once before the USB
// class driver or worker can use it. Software only; safe before the scheduler.
void hand_dap_session_init(void);

// Start a new session epoch, dropping both request and response FIFOs plus the
// old abort token. Returns the new epoch. Called by the USB reset/open path,
// never by the worker. This only changes mailbox state; it never calls
// DAP_Setup or probe_abort.
uint32_t hand_dap_session_new_epoch(void);

// Aligned acquire read: no IRQ-disabling lock is needed for this scalar. The
// writers still update the epoch/generation under the composite session lock.
uint32_t hand_dap_session_epoch(void);

// IO -> worker. Returns false if both real request slots are occupied. On
// success the bytes are copied, a request id is assigned, and the current abort
// generation is stored with the request. request_id is written only on success.
bool hand_dap_session_post_request(const uint8_t *request, uint16_t len, uint32_t *request_id);

// Worker -> IO. Commit is accepted only for the current epoch and while fewer
// than two response slots are occupied. The request id must be non-zero.
bool hand_dap_session_post_response(uint32_t epoch, uint32_t request_id, const uint8_t *response,
                                    uint16_t len);

// Worker -> IO for a command with no response packet. The entry still uses one
// response FIFO slot so IO can release the matching normal credit; IO must not
// arm IN for it.
bool hand_dap_session_post_no_response(uint32_t epoch, uint32_t request_id);

// IO-side TransferAbort token. This increments the session-scoped generation
// under the same lock used by request ingress. It does not consume a request or
// response slot and does not touch DAP_Data, PIO, or probe state.
uint32_t hand_dap_session_request_abort(void);
// Aligned acquire read; see hand_dap_session_epoch().
uint32_t hand_dap_session_abort_generation(void);

// Copy and release one queued message. Non-blocking, FIFO order.
bool hand_dap_session_take_request(hand_dap_message_t *message);
bool hand_dap_session_take_response(hand_dap_message_t *message);
