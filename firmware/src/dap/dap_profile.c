/*
 * Copyright (C) 2026 Xiaomi Corporation
 *
 * SPDX-License-Identifier: Apache-2.0
 */

/*
 * Optional DAP performance profile. See dap_profile.h for the boundaries and
 * the wire selectors.
 *
 * This file is compiled only for HAND_DAP_PROFILE builds. It has no target,
 * USB, FreeRTOS, stdio or protocol dependency. The only external function it
 * uses is the neutral probe HAL microsecond counter.
 */

#include <string.h>

#include "dap_le.h"
#include "dap_profile.h"
#include "dap_ram.h"
#include "probe_hal.h"

#if defined(HAND_DAP_PROFILE) && (HAND_DAP_PROFILE)

#define PROFILE_PENDING 2U

#define PROFILE_ACK_OK (1U)
#define PROFILE_ACK_WAIT (2U)
#define PROFILE_ACK_FAULT (4U)
#define PROFILE_ACK_ERROR (8U)

#define PROFILE_REQUEST_READ (1U << 1)

typedef struct {
    uint32_t events;
    uint32_t iterations;
    uint32_t sum_us;
    uint32_t max_us;
} profile_wait_t;

typedef struct {
    uint8_t used;
    uint32_t epoch;
    uint32_t window_id;
    uint32_t request_id;
    uint32_t start_us;
    uint32_t published_us;
} profile_pending_t;

/* IO -> worker completion records. IO only writes this ring; the worker owns
 * every aggregate in profile.w. This keeps a window reset (or a new session
 * epoch) from memcpy/memset racing an IO completion update. The ring has four
 * records but one slot is reserved, so **three** completions are usable; this
 * is above the two real DAP slots. A full ring is reported as a dropped
 * diagnostic record (see selector 13) and never changes protocol or credit
 * behaviour. */
typedef struct {
    uint32_t epoch;
    uint32_t window_id;
    uint32_t request_id;
    uint32_t response_seq;
    uint32_t out_cb_us;
    uint32_t post_us;
    uint32_t io_take_us;
    uint32_t in_submit_us;
    uint32_t in_complete_us;
} profile_io_msg_t;

#define PROFILE_IO_MSGS 4U
#define PROFILE_IO_MASK (PROFILE_IO_MSGS - 1U)

/* A measured window is at most two seconds.  Each recorded handoff interval is
 * checked as a modulo-32 microsecond delta below this bound, so a backward or
 * non-monotonic sample cannot hide in a telescoping sum.  The total OUT -> IN
 * service span is allowed to exceed one interval because it includes both the
 * query and the IO handoff; the explicit total bound is documented here. */
#define PROFILE_STAMP_LIMIT_US 2000000U
#define PROFILE_IO_TOTAL_LIMIT_US 4000000U

typedef struct {
    profile_io_msg_t msg[PROFILE_IO_MSGS];
    uint32_t head;
    uint32_t tail;
    uint32_t dropped;
} profile_io_mailbox_t;

typedef struct {
    uint32_t query_count;
    uint32_t query_wall_us;
    uint32_t query_active_us;
    uint32_t query_active_current;
    uint32_t query_preempt_us;
    uint32_t query_switch_out;
    uint32_t query_window;
    uint32_t query_epoch;
    uint32_t query_start_us;
    uint32_t active_start_us;
    uint8_t query_active;
    uint8_t worker_active;

    uint32_t transfer_count;
    uint32_t read_ok;
    uint32_t write_ok;
    uint32_t wait;
    uint32_t fault;
    uint32_t invalid;
    uint32_t parity;
    uint32_t io_error;
    uint32_t park_error;
    uint32_t transfer_stale;
    uint32_t req_ack_sum;
    uint32_t data_read_sum;
    uint32_t data_write_sum;
    uint32_t fault_other_sum;
    uint32_t tail_sum;
    uint32_t total_sum;
    uint32_t total_max;
    uint32_t fast_tail_count;
    uint32_t tail_count;
    uint8_t transfer_active;
    uint8_t transfer_have_ack;
    uint8_t transfer_have_tail;
    uint8_t transfer_tail_fast;
    uint32_t transfer_request;
    uint32_t transfer_ack;
    uint32_t transfer_t0_us;
    uint32_t transfer_ack_us;
    uint32_t transfer_tail_us;
    uint32_t transfer_reason;

    profile_wait_t tx_wait;
    profile_wait_t rx_wait;
    profile_wait_t idle_wait;
    uint32_t put_count;
    uint32_t get_count;

    profile_pending_t pending[PROFILE_PENDING];
    uint32_t io_completed;
    uint32_t io_unmatched;
    uint32_t io_stale;
    uint32_t io_partial;
    uint32_t io_out_to_post;
    uint32_t io_post_to_start;
    uint32_t io_start_to_publish;
    uint32_t io_publish_to_take;
    uint32_t io_take_to_in_submit;
    uint32_t io_in_submit_to_complete;
    uint32_t io_out_to_in_complete;
    uint32_t io_last_request_id;
    uint32_t io_last_response_seq;
} profile_window_t;

static struct {
    uint32_t window_id;
    uint32_t epoch;
    uint32_t reset_count;
    uint32_t flags;
    /* Total producer drops at the instant this window was cleared. The
     * mailbox total itself is never reset by a window reset. */
    uint32_t window_start_dropped;
    profile_window_t w;
} profile;

#if HAND_DAP_PROFILE_WALL_ONLY
/* Level 3 has no IO mailbox or worker trace; the summary/health serializer
 * still uses these zero stubs so all unobserved IO fields are explicit. */
static void profile_drain_io(void) {}
static uint32_t profile_mailbox_dropped(void) { return 0U; }
static uint32_t profile_drop_diff(void) { return 0U; }
#else
static profile_io_mailbox_t io_mailbox;
#endif

static void profile_clear_window(void) { memset(&profile.w, 0, sizeof(profile.w)); }

static void profile_set_base_flags(void) {
    profile.flags = HAND_DAP_PROFILE_FLAG_VALID;
#if HAND_DAP_PROFILE_WALL_ONLY
    profile.flags |= HAND_DAP_PROFILE_FLAG_WALL_ONLY;
#elif (HAND_DAP_PROFILE_LEVEL == 0)
    profile.flags |= HAND_DAP_PROFILE_FLAG_QUERY_ONLY;
#elif HAND_DAP_PROFILE_DETAIL
    profile.flags |= HAND_DAP_PROFILE_FLAG_DETAIL;
#endif
}

/* Sticky until the next window reset/init: a quiet clamp or a malformed IO
 * timestamp must not produce a valid-looking window. Wall-only has no IO or
 * active/preempt clamp, so these helpers are not compiled there. */
#if !HAND_DAP_PROFILE_WALL_ONLY
static void profile_mark_degraded(void) {
    profile.flags &= ~HAND_DAP_PROFILE_FLAG_VALID;
    profile.flags |= HAND_DAP_PROFILE_FLAG_DEGRADED;
}

static bool profile_stamp_delta_ok(uint32_t earlier, uint32_t later) {
    /* Unsigned modulo-32 difference: a genuine wrap is small; a backwards or
     * over-limit sample is huge. */
    return (uint32_t)(later - earlier) < PROFILE_STAMP_LIMIT_US;
}

static bool profile_io_stamps_ok(const profile_io_msg_t *msg, uint32_t start_us,
                                 uint32_t published_us) {
    if (msg->out_cb_us == 0U || msg->post_us == 0U || start_us == 0U || published_us == 0U ||
        msg->io_take_us == 0U || msg->in_submit_us == 0U || msg->in_complete_us == 0U) {
        return false;
    }
    if (!profile_stamp_delta_ok(msg->out_cb_us, msg->post_us) ||
        !profile_stamp_delta_ok(msg->post_us, start_us) ||
        !profile_stamp_delta_ok(start_us, published_us) ||
        !profile_stamp_delta_ok(published_us, msg->io_take_us) ||
        !profile_stamp_delta_ok(msg->io_take_us, msg->in_submit_us) ||
        !profile_stamp_delta_ok(msg->in_submit_us, msg->in_complete_us)) {
        return false;
    }
    return (uint32_t)(msg->in_complete_us - msg->out_cb_us) < PROFILE_IO_TOTAL_LIMIT_US;
}
#endif

static uint32_t profile_window_load(void) {
    return __atomic_load_n(&profile.window_id, __ATOMIC_ACQUIRE);
}

#if !HAND_DAP_PROFILE_WALL_ONLY
static void profile_drain_io(void);

static uint32_t profile_mailbox_dropped(void) {
    return __atomic_load_n(&io_mailbox.dropped, __ATOMIC_ACQUIRE);
}

static uint32_t profile_drop_diff(void) {
    return profile_mailbox_dropped() - profile.window_start_dropped;
}
#endif

uint32_t HAND_DAP_RAM_FUNC hand_dap_profile_now_us(void) { return hal_now_us(); }

void hand_dap_profile_init(uint32_t epoch) {
#if HAND_DAP_PROFILE_WALL_ONLY
    profile.window_id = 1U;
    profile.epoch = epoch;
    profile.reset_count = 0U;
    profile_set_base_flags();
    profile_clear_window();
    profile.window_start_dropped = 0U;
#else
    profile_drain_io();
    uint32_t const irq = hal_profile_irq_save();
    __atomic_store_n(&profile.window_id, 1U, __ATOMIC_RELEASE);
    profile.epoch = epoch;
    profile.reset_count = 0U;
    profile_set_base_flags();
    profile_clear_window();
    profile.window_start_dropped = profile_mailbox_dropped();
    hal_profile_irq_restore(irq);
#endif
}

uint8_t hand_dap_profile_window_reset(uint32_t expected_epoch) {
#if HAND_DAP_PROFILE_WALL_ONLY
    if (expected_epoch != profile.epoch || profile.w.query_active || profile.w.transfer_active) {
        return 1U;
    }
    uint32_t next_window = profile.window_id + 1U;
    if (next_window == 0U) {
        next_window = 1U;
    }
    profile.window_id = next_window;
    profile.reset_count++;
    profile.epoch = expected_epoch;
    profile_set_base_flags();
    profile_clear_window();
    profile.window_start_dropped = 0U;
    return 0U;
#else
    profile_drain_io();
    uint32_t const irq = hal_profile_irq_save();
    if (expected_epoch != profile.epoch || profile.w.query_active || profile.w.transfer_active) {
        hal_profile_irq_restore(irq);
        return 1U;
    }
    uint32_t next_window = __atomic_load_n(&profile.window_id, __ATOMIC_RELAXED) + 1U;
    if (next_window == 0U) {
        next_window = 1U;
    }
    __atomic_store_n(&profile.window_id, next_window, __ATOMIC_RELEASE);
    profile.reset_count++;
    profile.epoch = expected_epoch;
    profile_set_base_flags();
    profile_clear_window();
    profile.window_start_dropped = profile_mailbox_dropped();
    hal_profile_irq_restore(irq);
    return 0U;
#endif
}

uint32_t hand_dap_profile_window_id(void) { return profile_window_load(); }

void HAND_DAP_RAM_FUNC hand_dap_profile_query_begin(void) {
#if HAND_DAP_PROFILE_WALL_ONLY
    if (profile.w.query_active) {
        return;
    }
    profile.w.query_active = 1U;
    profile.w.query_start_us = hand_dap_profile_now_us();
#else
    profile_drain_io();
    uint32_t const irq = hal_profile_irq_save();
    uint32_t const now = hand_dap_profile_now_us();
    if (profile.w.query_active) {
        /* A new query cannot overlap the worker's serial DAP call. Keep the
         * old interval intact and let the next end classify it. */
        hal_profile_irq_restore(irq);
        return;
    }
    profile.w.query_active = 1U;
    profile.w.worker_active = 1U;
    profile.w.query_window = profile_window_load();
    profile.w.query_epoch = profile.epoch;
    profile.w.query_start_us = now;
    profile.w.active_start_us = now;
    profile.w.query_active_current = 0U;
    hal_profile_irq_restore(irq);
#endif
}

void HAND_DAP_RAM_FUNC hand_dap_profile_query_end(void) {
#if HAND_DAP_PROFILE_WALL_ONLY
    if (!profile.w.query_active) {
        return;
    }
    uint32_t const now = hand_dap_profile_now_us();
    profile.w.query_wall_us += now - profile.w.query_start_us;
    profile.w.query_count++;
    profile.w.query_active = 0U;
#else
    uint32_t const irq = hal_profile_irq_save();
    if (!profile.w.query_active) {
        hal_profile_irq_restore(irq);
        return;
    }
    uint32_t const now = hand_dap_profile_now_us();
    if (profile.w.query_window != profile_window_load() || profile.w.query_epoch != profile.epoch) {
        profile.w.query_active = 0U;
        profile.w.worker_active = 0U;
        profile.w.query_active_current = 0U;
        hal_profile_irq_restore(irq);
        return;
    }
    uint32_t active = profile.w.query_active_current;
    if (profile.w.worker_active != 0U) {
        active += now - profile.w.active_start_us;
    }
    uint32_t const wall = now - profile.w.query_start_us;
    if (active > wall) {
        /* The trace hook cannot run while begin/end are inside the short
         * profile critical section. Clamp so the interval arithmetic cannot
         * underflow, but make the anomaly sticky/invalid rather than silently
         * asserting active+preempt==wall. A real clamp is deliberately not a
         * valid measurement. */
        profile_mark_degraded();
        active = wall;
    }
    profile.w.query_active_us += active;
    profile.w.query_preempt_us += wall - active;
    profile.w.query_wall_us += wall;
    profile.w.query_count++;
    profile.w.query_active = 0U;
    profile.w.worker_active = 0U;
    profile.w.query_active_current = 0U;
    hal_profile_irq_restore(irq);
#endif
}

#if HAND_DAP_PROFILE_TRACE

void HAND_DAP_RAM_FUNC hand_dap_profile_worker_pause(void) {
    if (profile.w.query_active == 0U || profile.w.worker_active == 0U) {
        return;
    }
    uint32_t const now = hand_dap_profile_now_us();
    profile.w.query_active_current += now - profile.w.active_start_us;
    profile.w.worker_active = 0U;
    profile.w.query_switch_out++;
}

void HAND_DAP_RAM_FUNC hand_dap_profile_worker_resume(void) {
    if (profile.w.query_active == 0U || profile.w.worker_active != 0U) {
        return;
    }
    profile.w.active_start_us = hand_dap_profile_now_us();
    profile.w.worker_active = 1U;
}
#endif

#if HAND_DAP_PROFILE_WIRE
void HAND_DAP_RAM_FUNC hand_dap_profile_transfer_begin(uint32_t request) {
    if (profile.w.transfer_active != 0U) {
        profile.w.transfer_stale++;
    }
    profile.w.transfer_active = 1U;
    profile.w.transfer_request = request;
    profile.w.transfer_ack = 0U;
    profile.w.transfer_reason = 0U;
    profile.w.transfer_have_ack = 0U;
    profile.w.transfer_have_tail = 0U;
    profile.w.transfer_tail_fast = 0U;
    profile.w.transfer_t0_us = hand_dap_profile_now_us();
}

void HAND_DAP_RAM_FUNC hand_dap_profile_transfer_ack(uint32_t ack) {
    if (profile.w.transfer_active == 0U || profile.w.transfer_have_ack != 0U) {
        return;
    }
    profile.w.transfer_ack = ack;
    profile.w.transfer_have_ack = 1U;
#if HAND_DAP_PROFILE_DETAIL
    profile.w.transfer_ack_us = hand_dap_profile_now_us();
#endif
}

void HAND_DAP_RAM_FUNC hand_dap_profile_transfer_tail_begin(bool fast) {
    if (profile.w.transfer_active == 0U || profile.w.transfer_have_tail != 0U) {
        return;
    }
    profile.w.transfer_tail_fast = fast ? 1U : 0U;
    profile.w.transfer_have_tail = 1U;
#if HAND_DAP_PROFILE_DETAIL
    profile.w.transfer_tail_us = hand_dap_profile_now_us();
#endif
}

void HAND_DAP_RAM_FUNC hand_dap_profile_transfer_error(uint32_t reason) {
    if (profile.w.transfer_active != 0U) {
        profile.w.transfer_reason |= reason;
    }
}

void HAND_DAP_RAM_FUNC hand_dap_profile_transfer_end(uint32_t ack, bool parked) {
    if (profile.w.transfer_active == 0U) {
        return;
    }
    uint32_t const now = hand_dap_profile_now_us();
    uint32_t const total = now - profile.w.transfer_t0_us;
    bool const read = (profile.w.transfer_request & PROFILE_REQUEST_READ) != 0U;

    profile.w.transfer_count++;
    profile.w.total_sum += total;
    if (total > profile.w.total_max) {
        profile.w.total_max = total;
    }
#if HAND_DAP_PROFILE_DETAIL
    if (profile.w.transfer_have_ack != 0U) {
        profile.w.req_ack_sum += profile.w.transfer_ack_us - profile.w.transfer_t0_us;
        uint32_t const phase = profile.w.transfer_have_tail != 0U
                                   ? profile.w.transfer_tail_us - profile.w.transfer_ack_us
                                   : now - profile.w.transfer_ack_us;
        if (profile.w.transfer_ack == PROFILE_ACK_OK && read) {
            profile.w.data_read_sum += phase;
        } else if (profile.w.transfer_ack == PROFILE_ACK_OK) {
            profile.w.data_write_sum += phase;
        } else {
            profile.w.fault_other_sum += phase;
        }
        if (profile.w.transfer_have_tail != 0U) {
            profile.w.tail_sum += now - profile.w.transfer_tail_us;
            profile.w.tail_count++;
            if (profile.w.transfer_tail_fast != 0U) {
                profile.w.fast_tail_count++;
            }
        }
    } else {
        profile.w.req_ack_sum += total;
    }
#else
    (void)now;
#endif

    if (parked) {
        if (ack == PROFILE_ACK_OK && read) {
            profile.w.read_ok++;
        } else if (ack == PROFILE_ACK_OK) {
            profile.w.write_ok++;
        } else if (ack == PROFILE_ACK_WAIT) {
            profile.w.wait++;
        } else if (ack == PROFILE_ACK_FAULT) {
            profile.w.fault++;
        }
    }

    if ((profile.w.transfer_reason & HAND_DAP_PROFILE_ERROR_PARITY) != 0U) {
        profile.w.parity++;
    }
    if ((profile.w.transfer_reason & HAND_DAP_PROFILE_ERROR_INVALID_ACK) != 0U) {
        profile.w.invalid++;
    }
    if ((profile.w.transfer_reason & HAND_DAP_PROFILE_ERROR_IO) != 0U) {
        profile.w.io_error++;
    }
    if ((profile.w.transfer_reason & HAND_DAP_PROFILE_ERROR_PARK) != 0U) {
        profile.w.park_error++;
    }

    profile.w.transfer_active = 0U;
    profile.w.transfer_reason = 0U;
}

void HAND_DAP_RAM_FUNC hand_dap_profile_put(void) { profile.w.put_count++; }

void HAND_DAP_RAM_FUNC hand_dap_profile_get(void) { profile.w.get_count++; }

static void HAND_DAP_RAM_FUNC profile_wait_add(profile_wait_t *wait, uint32_t iterations,
                                               uint32_t start_us, uint32_t end_us) {
    if (wait == NULL || iterations == 0U) {
        return;
    }
    uint32_t const elapsed = end_us - start_us;
    wait->events++;
    wait->iterations += iterations;
    wait->sum_us += elapsed;
    if (elapsed > wait->max_us) {
        wait->max_us = elapsed;
    }
}

void HAND_DAP_RAM_FUNC hand_dap_profile_wait(uint8_t kind, uint32_t iterations, uint32_t start_us,
                                             uint32_t end_us) {
    switch (kind) {
    case HAND_DAP_PROFILE_WAIT_TX_FULL:
        profile_wait_add(&profile.w.tx_wait, iterations, start_us, end_us);
        break;
    case HAND_DAP_PROFILE_WAIT_RX_EMPTY:
        profile_wait_add(&profile.w.rx_wait, iterations, start_us, end_us);
        break;
    case HAND_DAP_PROFILE_WAIT_IDLE:
        profile_wait_add(&profile.w.idle_wait, iterations, start_us, end_us);
        break;
    default:
        break;
    }
}
#endif

#if !HAND_DAP_PROFILE_WALL_ONLY
static profile_pending_t *profile_pending_find(uint32_t epoch, uint32_t window_id,
                                               uint32_t request_id) {
    for (uint32_t i = 0U; i < PROFILE_PENDING; ++i) {
        profile_pending_t *pending = &profile.w.pending[i];
        if (pending->used != 0U && pending->epoch == epoch && pending->window_id == window_id &&
            pending->request_id == request_id) {
            return pending;
        }
    }
    return NULL;
}

static void profile_pending_clear(uint32_t epoch, uint32_t window_id, uint32_t request_id) {
    profile_pending_t *pending = profile_pending_find(epoch, window_id, request_id);
    if (pending != NULL) {
        memset(pending, 0, sizeof(*pending));
    }
}

void HAND_DAP_RAM_FUNC hand_dap_profile_worker_started(uint32_t epoch, uint32_t request_id,
                                                       uint8_t command_id) {
    if (command_id != 0x05U && command_id != 0x06U) {
        return;
    }
    /* A completion for an earlier request may still be queued here.  Drain it
     * first: with two pending entries, allocating before the drain can leave
     * no free entry and spuriously count the new request as unmatched. */
    profile_drain_io();
    uint32_t const window_id = profile_window_load();
    profile_pending_t *pending = profile_pending_find(epoch, window_id, request_id);
    if (pending == NULL) {
        for (uint32_t i = 0U; i < PROFILE_PENDING; ++i) {
            if (profile.w.pending[i].used == 0U) {
                pending = &profile.w.pending[i];
                break;
            }
        }
    }
    if (pending == NULL) {
        profile.w.io_unmatched++;
        return;
    }
    pending->used = 1U;
    pending->epoch = epoch;
    pending->window_id = window_id;
    pending->request_id = request_id;
    pending->start_us = hand_dap_profile_now_us();
}

void HAND_DAP_RAM_FUNC hand_dap_profile_worker_published(uint32_t epoch, uint32_t request_id,
                                                         uint32_t published_us) {
    profile_pending_t *pending = profile_pending_find(epoch, profile_window_load(), request_id);
    if (pending == NULL) {
        return;
    }
    if (pending->published_us == 0U) {
        /* Sampled by worker_commit at publish-call entry, before the post
         * became visible to IO. */
        pending->published_us = published_us;
    }
}

static void profile_io_apply(const profile_io_msg_t *msg) {
    if (msg->epoch != profile.epoch || msg->window_id != profile_window_load()) {
        profile.w.io_stale++;
        profile_pending_clear(msg->epoch, msg->window_id, msg->request_id);
        return;
    }
    profile_pending_t *pending = profile_pending_find(msg->epoch, msg->window_id, msg->request_id);
    if (pending == NULL || msg->response_seq == 0U ||
        !profile_io_stamps_ok(msg, pending->start_us, pending->published_us)) {
        /* Per-stage bounded modulo-32 checks prevent start<post or
         * take<publish from being hidden by a telescoping out_to_complete
         * sum. A malformed handoff is a partial/degraded observation, not a
         * valid completion. */
        profile.w.io_partial++;
        profile_mark_degraded();
        profile_pending_clear(msg->epoch, msg->window_id, msg->request_id);
        return;
    }

    profile.w.io_completed++;
    profile.w.io_out_to_post += msg->post_us - msg->out_cb_us;
    profile.w.io_post_to_start += pending->start_us - msg->post_us;
    profile.w.io_start_to_publish += pending->published_us - pending->start_us;
    profile.w.io_publish_to_take += msg->io_take_us - pending->published_us;
    profile.w.io_take_to_in_submit += msg->in_submit_us - msg->io_take_us;
    profile.w.io_in_submit_to_complete += msg->in_complete_us - msg->in_submit_us;
    profile.w.io_out_to_in_complete += msg->in_complete_us - msg->out_cb_us;
    profile.w.io_last_request_id = msg->request_id;
    profile.w.io_last_response_seq = msg->response_seq;
    profile_pending_clear(msg->epoch, msg->window_id, msg->request_id);
}

static void profile_drain_io(void) {
    for (;;) {
        uint32_t const tail = __atomic_load_n(&io_mailbox.tail, __ATOMIC_ACQUIRE);
        if (tail == __atomic_load_n(&io_mailbox.head, __ATOMIC_ACQUIRE)) {
            break;
        }
        profile_io_apply(&io_mailbox.msg[tail]);
        __atomic_store_n(&io_mailbox.tail, (tail + 1U) & PROFILE_IO_MASK, __ATOMIC_RELEASE);
    }
}

void HAND_DAP_RAM_FUNC hand_dap_profile_io_complete(uint32_t epoch, uint32_t window_id,
                                                    uint32_t request_id, uint32_t response_seq,
                                                    uint32_t out_cb_us, uint32_t post_us,
                                                    uint32_t io_take_us, uint32_t in_submit_us,
                                                    uint32_t in_complete_us) {
    uint32_t const head = __atomic_load_n(&io_mailbox.head, __ATOMIC_RELAXED);
    uint32_t const next = (head + 1U) & PROFILE_IO_MASK;
    uint32_t const tail = __atomic_load_n(&io_mailbox.tail, __ATOMIC_ACQUIRE);
    if (next == tail) {
        (void)__atomic_fetch_add(&io_mailbox.dropped, 1U, __ATOMIC_RELAXED);
        return;
    }
    profile_io_msg_t *msg = &io_mailbox.msg[head];
    msg->epoch = epoch;
    msg->window_id = window_id;
    msg->request_id = request_id;
    msg->response_seq = response_seq;
    msg->out_cb_us = out_cb_us;
    msg->post_us = post_us;
    msg->io_take_us = io_take_us;
    msg->in_submit_us = in_submit_us;
    msg->in_complete_us = in_complete_us;
    __atomic_store_n(&io_mailbox.head, next, __ATOMIC_RELEASE);
}
#endif

static uint8_t profile_status_flags(void) {
    uint8_t flags = (uint8_t)profile.flags;
    if (profile_drop_diff() != 0U || profile.w.io_unmatched != 0U || profile.w.io_stale != 0U ||
        profile.w.io_partial != 0U) {
        flags &= (uint8_t)~HAND_DAP_PROFILE_FLAG_VALID;
        flags |= (uint8_t)HAND_DAP_PROFILE_FLAG_DEGRADED;
    }
    return flags;
}

uint16_t hand_dap_profile_read(uint8_t selector, uint8_t *response, uint16_t response_cap) {
    if (response == NULL || response_cap < HAND_DAP_PROFILE_RESP_LEN) {
        return 0U;
    }
    profile_drain_io();
    memset(response, 0, HAND_DAP_PROFILE_RESP_LEN);
    response[0] = 0x81U;
    response[1] = selector;
    response[2] = profile_status_flags();
    response[3] = HAND_DAP_PROFILE_VERSION;

    switch (selector) {
    case HAND_DAP_PROFILE_READ_SUMMARY:
        put_u32le(&response[4], profile_window_load());
        put_u32le(&response[8], profile.epoch);
        put_u32le(&response[12], profile.w.query_count);
        put_u32le(&response[16], profile.w.query_wall_us);
        put_u32le(&response[20], profile.w.query_active_us);
        put_u32le(&response[24], profile.w.query_preempt_us);
        put_u32le(&response[28], profile.w.query_switch_out);
        put_u32le(&response[32], profile.w.transfer_count);
        put_u32le(&response[36], profile.w.read_ok);
        put_u32le(&response[40], profile.w.write_ok);
        put_u32le(&response[44], profile.w.wait);
        put_u32le(&response[48], profile.w.fault);
        put_u32le(&response[52], profile.w.invalid);
        put_u32le(&response[56], profile.w.parity);
        put_u32le(&response[60], profile.w.io_error);
        return HAND_DAP_PROFILE_RESP_LEN;

    case HAND_DAP_PROFILE_READ_TRANSFER:
        put_u32le(&response[4], profile.w.req_ack_sum);
        put_u32le(&response[8], profile.w.data_read_sum);
        put_u32le(&response[12], profile.w.data_write_sum);
        put_u32le(&response[16], profile.w.fault_other_sum);
        put_u32le(&response[20], profile.w.tail_sum);
        put_u32le(&response[24], profile.w.total_sum);
        put_u32le(&response[28], profile.w.total_max);
        put_u32le(&response[32], profile.w.fast_tail_count);
        put_u32le(&response[36], profile.w.tail_count);
        put_u32le(&response[40], profile.w.park_error);
        put_u32le(&response[44], profile.w.transfer_stale);
        return HAND_DAP_PROFILE_RESP_LEN;

    case HAND_DAP_PROFILE_READ_WAIT:
        put_u32le(&response[4], profile.w.put_count);
        put_u32le(&response[8], profile.w.get_count);
        put_u32le(&response[12], profile.w.tx_wait.events);
        put_u32le(&response[16], profile.w.tx_wait.iterations);
        put_u32le(&response[20], profile.w.tx_wait.sum_us);
        put_u32le(&response[24], profile.w.tx_wait.max_us);
        put_u32le(&response[28], profile.w.rx_wait.events);
        put_u32le(&response[32], profile.w.rx_wait.iterations);
        put_u32le(&response[36], profile.w.rx_wait.sum_us);
        put_u32le(&response[40], profile.w.rx_wait.max_us);
        put_u32le(&response[44], profile.w.idle_wait.events);
        put_u32le(&response[48], profile.w.idle_wait.iterations);
        put_u32le(&response[52], profile.w.idle_wait.sum_us);
        put_u32le(&response[56], profile.w.idle_wait.max_us);
        return HAND_DAP_PROFILE_RESP_LEN;

    case HAND_DAP_PROFILE_READ_IO:
        put_u32le(&response[4], profile_window_load());
        put_u32le(&response[8], profile.epoch);
        put_u32le(&response[12], profile.w.io_completed);
        put_u32le(&response[16], profile.w.io_unmatched);
        put_u32le(&response[20], profile.w.io_stale);
        put_u32le(&response[24], profile.w.io_partial);
        put_u32le(&response[28], profile.w.io_out_to_post);
        put_u32le(&response[32], profile.w.io_post_to_start);
        put_u32le(&response[36], profile.w.io_start_to_publish);
        put_u32le(&response[40], profile.w.io_publish_to_take);
        put_u32le(&response[44], profile.w.io_take_to_in_submit);
        put_u32le(&response[48], profile.w.io_in_submit_to_complete);
        put_u32le(&response[52], profile.w.io_out_to_in_complete);
        put_u32le(&response[56], profile.w.io_last_request_id);
        put_u32le(&response[60], profile_drop_diff());
        return HAND_DAP_PROFILE_RESP_LEN;

    case HAND_DAP_PROFILE_READ_HEALTH:
        put_u32le(&response[4], profile_mailbox_dropped());
        put_u32le(&response[8], profile.window_start_dropped);
        put_u32le(&response[12], profile_drop_diff());
        put_u32le(&response[16], profile.w.io_unmatched);
        put_u32le(&response[20], profile.w.io_stale);
        put_u32le(&response[24], profile.w.io_partial);
        put_u32le(&response[28], profile.w.io_completed);
        put_u32le(&response[32], profile.w.query_count);
        put_u32le(&response[36], profile.w.transfer_count);
        put_u32le(&response[40], profile_window_load());
        put_u32le(&response[44], profile.epoch);
        put_u32le(&response[48], profile.w.io_last_request_id);
        put_u32le(&response[52], profile.w.io_last_response_seq);
        return HAND_DAP_PROFILE_RESP_LEN;

    default:
        return 0U;
    }
}

#endif // HAND_DAP_PROFILE
