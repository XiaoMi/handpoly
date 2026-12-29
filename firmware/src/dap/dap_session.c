/*
 * Copyright (C) 2026 Xiaomi Corporation
 *
 * SPDX-License-Identifier: Apache-2.0
 */

/*
 * Static CMSIS-DAP request/response session mailboxes.
 *
 * One producer and one consumer per FIFO:
 *   IO task    -> request FIFO  -> worker task
 *   worker task -> response FIFO -> IO task
 *
 * On RP2350 both tasks run on core 0. The critical section protects the whole
 * queue mutation, including the 64-byte copy, request-id assignment and abort
 * generation snapshot. It is deliberately not a FreeRTOS queue: this module
 * must be callable from the USB class init/reset callbacks before the scheduler
 * starts and must not allocate or block.
 *
 * HAND_DAP_PACKET_COUNT is two, not an upstream ring-size fiction. This module
 * provides two actual entries in each direction; the transport is responsible
 * for keeping the total number of accepted normal commands across request,
 * busy, response and IN ownership at or below two.
 */

#include <string.h>

#include "dap_ram.h"
#include "dap_session.h"

#if defined(HAND_DAP_SESSION_HOST)
// A host build drives the two sides sequentially; the real lock is only needed
// for task preemption on the MCU.
static uint32_t session_lock(void) { return 0U; }

static void session_unlock(uint32_t token) { (void)token; }
#else
#include "hardware/sync.h"

static uint32_t session_lock(void) {
    uint32_t const token = save_and_disable_interrupts();
    __atomic_signal_fence(__ATOMIC_SEQ_CST);
    return token;
}

static void session_unlock(uint32_t token) {
    __atomic_signal_fence(__ATOMIC_SEQ_CST);
    restore_interrupts(token);
}
#endif

typedef struct {
    hand_dap_message_t messages[HAND_DAP_PACKET_COUNT];
    uint8_t head;
    uint8_t count;
} session_queue_t;

static session_queue_t request_queue;
static session_queue_t response_queue;
static uint32_t session_epoch = 1U;
static uint32_t next_request_id;
static uint32_t session_abort_generation;

_Static_assert(HAND_DAP_PACKET_COUNT >= 2U, "the transport exposes two real pipeline slots");
_Static_assert(HAND_DAP_PACKET_SIZE <= UINT16_MAX, "packet size must fit the message length field");

static void session_clear_queue(session_queue_t *queue) { memset(queue, 0, sizeof(*queue)); }

static bool session_queue_push(session_queue_t *queue, const hand_dap_message_t *message) {
    if (queue->count >= HAND_DAP_PACKET_COUNT) {
        return false;
    }
    uint8_t const index = (uint8_t)((queue->head + queue->count) % HAND_DAP_PACKET_COUNT);
    queue->messages[index] = *message;
    queue->count++;
    return true;
}

static bool session_queue_pop(session_queue_t *queue, hand_dap_message_t *message) {
    if (message == NULL || queue->count == 0U) {
        return false;
    }
    *message = queue->messages[queue->head];
    memset(&queue->messages[queue->head], 0, sizeof(queue->messages[queue->head]));
    queue->head = (uint8_t)((queue->head + 1U) % HAND_DAP_PACKET_COUNT);
    queue->count--;
    return true;
}

static uint32_t session_next_request_id(void) {
    next_request_id++;
    if (next_request_id == 0U) {
        next_request_id = 1U;
    }
    return next_request_id;
}

void hand_dap_session_init(void) {
    uint32_t const token = session_lock();
    session_clear_queue(&request_queue);
    session_clear_queue(&response_queue);
    session_epoch = 1U;
    next_request_id = 0U;
    session_abort_generation = 0U;
    session_unlock(token);
}

uint32_t hand_dap_session_new_epoch(void) {
    uint32_t token = session_lock();
    session_epoch++;
    session_clear_queue(&request_queue);
    session_clear_queue(&response_queue);
    next_request_id = 0U;
    session_abort_generation = 0U;
    uint32_t const epoch = session_epoch;
    session_unlock(token);
    return epoch;
}

uint32_t HAND_DAP_RAM_FUNC hand_dap_session_epoch(void) {
    // Single-core publication: writers still update under the composite
    // session lock, while readers need only one aligned acquire load. Taking
    // the IRQ-disabling lock here made every probe_check() pay twice for a
    // value that cannot tear.
    return __atomic_load_n(&session_epoch, __ATOMIC_ACQUIRE);
}

bool hand_dap_session_post_request(const uint8_t *request, uint16_t len, uint32_t *request_id) {
    if (request == NULL || request_id == NULL || len == 0U || len > HAND_DAP_PACKET_SIZE) {
        return false;
    }

    uint32_t const token = session_lock();
    if (request_queue.count >= HAND_DAP_PACKET_COUNT) {
        session_unlock(token);
        return false;
    }
    hand_dap_message_t message;
    memset(&message, 0, sizeof(message));
    message.epoch = session_epoch;
    message.request_id = session_next_request_id();
    message.abort_generation = session_abort_generation;
    message.len = len;
    memcpy(message.data, request, len);
    if (!session_queue_push(&request_queue, &message)) {
        session_unlock(token);
        return false;
    }
    *request_id = message.request_id;
    session_unlock(token);
    return true;
}

bool hand_dap_session_post_response(uint32_t epoch, uint32_t request_id, const uint8_t *response,
                                    uint16_t len) {
    if (response == NULL || request_id == 0U || len == 0U || len > HAND_DAP_PACKET_SIZE) {
        return false;
    }

    uint32_t const token = session_lock();
    // The epoch check and slot reservation must happen together. Epochs are
    // compared for equality, never ordered.
    if (epoch != session_epoch || response_queue.count >= HAND_DAP_PACKET_COUNT) {
        session_unlock(token);
        return false;
    }
    hand_dap_message_t message;
    memset(&message, 0, sizeof(message));
    message.epoch = epoch;
    message.request_id = request_id;
    message.len = len;
    memcpy(message.data, response, len);
    if (!session_queue_push(&response_queue, &message)) {
        session_unlock(token);
        return false;
    }
    session_unlock(token);
    return true;
}

bool hand_dap_session_post_no_response(uint32_t epoch, uint32_t request_id) {
    if (request_id == 0U) {
        return false;
    }
    uint32_t const token = session_lock();
    if (epoch != session_epoch || response_queue.count >= HAND_DAP_PACKET_COUNT) {
        session_unlock(token);
        return false;
    }
    hand_dap_message_t message;
    memset(&message, 0, sizeof(message));
    message.epoch = epoch;
    message.request_id = request_id;
    message.len = 0U;
    if (!session_queue_push(&response_queue, &message)) {
        session_unlock(token);
        return false;
    }
    session_unlock(token);
    return true;
}

uint32_t hand_dap_session_request_abort(void) {
    uint32_t const token = session_lock();
    session_abort_generation++;
    uint32_t const generation = session_abort_generation;
    session_unlock(token);
    return generation;
}

uint32_t HAND_DAP_RAM_FUNC hand_dap_session_abort_generation(void) {
    // See hand_dap_session_epoch(): aligned acquire read, writer lock retained
    // for the generation bump and its surrounding mailbox state.
    return __atomic_load_n(&session_abort_generation, __ATOMIC_ACQUIRE);
}

bool hand_dap_session_take_request(hand_dap_message_t *message) {
    if (message == NULL) {
        return false;
    }
    uint32_t const token = session_lock();
    bool const ok = session_queue_pop(&request_queue, message);
    session_unlock(token);
    return ok;
}

bool hand_dap_session_take_response(hand_dap_message_t *message) {
    if (message == NULL) {
        return false;
    }
    uint32_t const token = session_lock();
    bool const ok = session_queue_pop(&response_queue, message);
    session_unlock(token);
    return ok;
}
