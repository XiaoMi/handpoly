/*
 * Copyright (C) 2026 Xiaomi Corporation
 *
 * SPDX-License-Identifier: Apache-2.0
 */

/*
 * HAL: MicroPython's stdio goes through the cross-core rings (stdio_bridge.c),
 * not through pico stdio. pico stdio is kept only for printf from core 0.
 */
#include <stdio.h>

#include "pico/stdlib.h"
#include "pico/stdio.h"
#include "pico/time.h"
#include "hardware/sync.h" // __wfe

#include "py/runtime.h"
#include "py/mphal.h"
#include "py/nlr.h"
#include "py/stream.h"
#include "mphalport.h"

#include "shared/runtime/interrupt_char.h"

#include "stdio_bridge.h"
#include "usb.h"
#include "core1.h"

/*
 * Input is drained from the ring in the poll hook, not when the REPL asks for a
 * byte: the poll hook runs inside every mp_hal_delay_ms() and natively from the
 * VM hook, so Ctrl-C arrives during time.sleep() or a tight loop instead of
 * waiting for the REPL. The staging buffer keeps mp_hal_stdin_rx_chr()'s fast
 * path off the ring's atomics; what does not fit stays in the ring, which is
 * the backpressure.
 */
#define HAND_RX_BUF_SIZE (128)
static uint8_t hand_rx_buf[HAND_RX_BUF_SIZE];
static uint16_t hand_rx_len, hand_rx_pos; // pending bytes are [pos, len)

// Own the setter instead of shared/runtime/interrupt_char.c: pyexec disables
// interrupts before long exception output, which may not poll again until the
// unprotected readline path. Waiting for a poll to publish would be too late.
int mp_interrupt_char = -1;

static bool hand_rx_filter_interrupt(void) {
    if (mp_interrupt_char < 0 || MP_STATE_THREAD(nlr_top) == NULL) {
        return false;
    }
    /*
     * The pump may have sampled the disabled selector just before execution
     * enabled it (or the host sent command + Ctrl-C in one packet). Such bytes
     * can already be in staging/ring; filter pending bytes, never the command
     * prefix readline already consumed. kbd_intr(-1) keeps binary input intact.
     */
    bool interrupt = false;
    uint16_t end = hand_rx_pos;
    for (uint16_t i = hand_rx_pos; i < hand_rx_len; i++) {
        if (hand_rx_buf[i] == mp_interrupt_char) {
            interrupt = true;
        } else {
            hand_rx_buf[end++] = hand_rx_buf[i];
        }
    }
    hand_rx_len = end;
    return interrupt;
}

void mp_hal_set_interrupt_char(int c) {
    mp_interrupt_char = c;
    hand_stdio_bridge_set_interrupt_char(c);
    if (hand_rx_filter_interrupt()) {
        mp_sched_keyboard_interrupt();
    }
}

void hand_vm_exec_reset_interrupt(void) {
    // pyexec's final mp_handle_pending() can run a callback AFTER its disable.
    // Close that epoch too, and clear any KeyboardInterrupt the callback left
    // behind. Do this at BOTH execution boundaries: an already buffered next
    // command need not pass through an unprotected REPL poll to clear it.
    mp_hal_set_interrupt_char(-1);
    if (MP_STATE_THREAD(mp_pending_exception) == MP_OBJ_FROM_PTR(&MP_STATE_VM(mp_kbd_exception))) {
        MP_STATE_THREAD(mp_pending_exception) = MP_OBJ_NULL;
    }
}

static bool hand_pending_work(void) {
    // A locked scheduler cannot run queued callbacks until its current callback
    // returns; do not spin on sched_len while locked. Exceptions still can
    // raise.
    return MP_STATE_THREAD(mp_pending_exception) != MP_OBJ_NULL ||
           MP_STATE_VM(sched_state) == MP_SCHED_PENDING;
}

static void hand_rx_drain(void) {
    if (hand_rx_pos == hand_rx_len) {
        hand_rx_pos = 0;
        hand_rx_len = 0;
    }
    if (hand_rx_len < HAND_RX_BUF_SIZE) {
        // One chunk per call, sized to what fits: reading more would silently
        // eat input.
        hand_rx_len += (uint16_t)hand_stdio_bridge_read(hand_rx_buf + hand_rx_len,
                                                        HAND_RX_BUF_SIZE - hand_rx_len);
    }
    // The pump tags each event with the setter's epoch. Consume only current
    // events, with an exception handler still present: late events from a long
    // C write must not raise into readline or interrupt the next execution.
    bool buffered_interrupt = hand_rx_filter_interrupt();
    bool extracted_interrupt = hand_stdio_bridge_take_interrupt();
    if ((buffered_interrupt || extracted_interrupt) && MP_STATE_THREAD(nlr_top) != NULL) {
        mp_sched_keyboard_interrupt();
    }
}

// Runs on core 1, from the VM hook and from every waiting path: read the rings
// and let MicroPython run pending work. No USB here -- the pump and the control
// link belong to core 0's io task.
void hand_event_poll_hook(void) {
    hand_rx_drain();
    hand_core1_note_alive();
    // A protected scheduled callback can leave a pending interrupt at its
    // final VM return hook, just before its NLR handler is popped. Never raise
    // pending exceptions in the surrounding unprotected REPL; callbacks remain
    // protected.
    bool protected = MP_STATE_THREAD(nlr_top) != NULL;
    mp_handle_pending(protected ? MP_HANDLE_PENDING_CALLBACKS_AND_EXCEPTIONS
                                : MP_HANDLE_PENDING_CALLBACKS_AND_CLEAR_EXCEPTIONS);
    if (!protected) {
        // mp_handle_pending clears BEFORE callbacks, so also discard anything
        // they left behind; otherwise it could spill into the next execution.
        if (mp_interrupt_char != -1) {
            mp_hal_set_interrupt_char(-1);
        }
        MP_STATE_THREAD(mp_pending_exception) = MP_OBJ_NULL;
    }
}

/*
 * MICROPY_VM_HOOK_LOOP / _RETURN: keeps Ctrl-C reachable while Python spins
 * (the control link is core 0's job and needs nothing from here). The VM calls
 * this far more often than input needs, hence the rate limit -- the timer read
 * is then the whole per-bytecode cost. Stamping the clock before doing the
 * work also suppresses re-entry (mp_handle_pending -> Python callback -> VM
 * hook) for free.
 */
static bool hand_vm_hook_due(void) {
    static uint32_t last_us;
    uint32_t now = time_us_32();
    if ((uint32_t)(now - last_us) < 1000) {
        return false;
    }
    last_us = now;
    return true;
}

void hand_vm_hook(void) {
    if (hand_vm_hook_due()) {
        hand_event_poll_hook();
    }
}

// Return path: rx drain only. mp_handle_pending may raise, and the frame that
// just returned is gone, so the exception would be attributed one frame up; the
// next branch site raises it a moment later anyway.
void hand_vm_hook_return(void) {
    if (hand_vm_hook_due()) {
        hand_rx_drain();
    }
}

// Alarm callback used by mp_hal_delay_ms() below: the IRQ runs on core 0 and
// ends in an explicit __sev(), which is all we need -- its only job is to wake
// this core at the deadline. Returning 0 means "do not reschedule".
static int64_t hand_delay_alarm(alarm_id_t id, void *user_data) {
    (void)id;
    (void)user_data;
    return 0;
}

typedef struct {
    nlr_jump_callback_node_t node;
    alarm_pool_t *pool;
    volatile alarm_id_t alarm_id;
} hand_delay_cleanup_t;

static void hand_delay_cleanup(void *ctx) {
    hand_delay_cleanup_t *cleanup = (hand_delay_cleanup_t *)ctx;
    if (cleanup->alarm_id > 0) {
        alarm_pool_cancel_alarm(cleanup->pool, cleanup->alarm_id);
        cleanup->alarm_id = -1;
    }
}

void mp_hal_delay_ms(mp_uint_t ms) {
    /*
     * Deliberately not best_effort_wfe_or_timeout(): since SDK 2.0 that call
     * makes add_alarm_at() SEV, so the __wfe() right after it returns
     * immediately and a delay loop never sleeps -- it hammers core 0's
     * alarm-pool spinlock instead. One alarm for the whole delay plus a plain
     * __wfe() sleeps properly, and stays responsive because any other SEV (USB
     * input, Ctrl-C) also wakes us. Measurements in docs/dual-core.md.
     */
    absolute_time_t until = make_timeout_time_ms(ms);
    hand_delay_cleanup_t cleanup = {
        .pool = alarm_pool_get_default(),
        .alarm_id = -1,
    };
    // A poll hook can NLR out of this frame (Ctrl-C); keep cancellation on that
    // unwind path too. The context is per-call so nested scheduled sleeps are
    // safe.
    nlr_push_jump_callback(&cleanup.node, hand_delay_cleanup);

    MICROPY_EVENT_POLL_HOOK;
    if (!time_reached(until)) {
        // A full pool has no alarm to wake us: poll at a bounded interval,
        // keeping both Ctrl-C and the deadline reachable even without unrelated
        // SEVs.
        while ((cleanup.alarm_id = alarm_pool_add_alarm_at_force_in_context(
                    cleanup.pool, until, hand_delay_alarm, NULL)) < 0) {
            MICROPY_EVENT_POLL_HOOK;
            if (time_reached(until)) {
                break;
            }
            busy_wait_us_32(1000);
        }

        if (cleanup.alarm_id > 0) {
            while (!time_reached(until)) {
                // A nested callback may consume the input SEV yet leave an
                // interrupt/callback pending at return. Drain and test that
                // work with no callbacks in between, like the stdin wait
                // below.
                hand_rx_drain();
                if (!hand_pending_work()) {
                    __wfe();
                }
                if (!time_reached(until)) {
                    MICROPY_EVENT_POLL_HOOK;
                }
            }
            alarm_pool_cancel_alarm(cleanup.pool, cleanup.alarm_id);
            cleanup.alarm_id = -1;
        }
    }

    nlr_pop_jump_callback(false);
}

void mp_hal_delay_us(mp_uint_t us) { busy_wait_us_32(us); }

/*
 * MICROPY_INTERNAL_WFE target: currently unreferenced because
 * MICROPY_PREVIEW_VERSION_2 is 0, so py/scheduler.c routes mp_event_wait_ms()
 * (which select.poll() reaches) through MICROPY_EVENT_POLL_HOOK instead. A
 * plain __wfe() is the sleeping form: core 0's SEV, or an alarm IRQ, wakes us.
 * mp_event_wait_ms() calls this once and does not retest, so enabling preview
 * v2 would make it ignore the timeout: implement the timeout first. Do not add
 * best_effort_wfe_or_timeout() -- see mp_hal_delay_ms() for why it never
 * sleeps.
 */
void hand_wfe(int64_t ms) {
    (void)ms;
    __wfe();
}

uint64_t mp_hal_time_ns(void) { return time_us_64() * 1000ULL; }

mp_uint_t mp_hal_ticks_ms(void) { return (mp_uint_t)(time_us_64() / 1000); }

mp_uint_t mp_hal_ticks_us(void) { return (mp_uint_t)time_us_64(); }

mp_uint_t mp_hal_ticks_cpu(void) { return (mp_uint_t)time_us_32(); }

uintptr_t mp_hal_stdio_poll(uintptr_t poll_flags) {
    // The ring makes MP_STREAM_POLL_RD answerable, which is what makes
    // select()/poll() on sys.stdin work. Write is always ready: tx_strn() never
    // fails, the bridge bounds the wait and discards instead.
    uintptr_t ret = 0;
    if (poll_flags & MP_STREAM_POLL_RD) {
        // Drain first: the interrupt character is consumed here rather than
        // delivered, so counting raw ring bytes would let select() report ready
        // and then block in mp_hal_stdin_rx_chr() with nothing to return.
        hand_rx_drain();
        if (hand_rx_pos != hand_rx_len || hand_stdio_bridge_rx_ready() != 0) {
            ret |= MP_STREAM_POLL_RD;
        }
    }
    if (poll_flags & MP_STREAM_POLL_WR) {
        ret |= MP_STREAM_POLL_WR;
    }
    return ret;
}

/*
 * Not printf("%.*s") (stops at a NUL, silently truncating binary output) and
 * not fwrite() (newlib's FILE layer buffers and may malloc).
 */
mp_uint_t mp_hal_stdout_tx_strn(const char *str, size_t len) {
    // The bridge owns the drop policy, so a host that stops draining cannot
    // wedge the interpreter.
    hand_stdio_bridge_write(str, (uint32_t)len);
    return (mp_uint_t)len;
}

int mp_hal_stdin_rx_chr(void) {
    for (;;) {
        if (hand_rx_pos != hand_rx_len) {
            return hand_rx_buf[hand_rx_pos++];
        }
        hand_rx_drain();
        if (hand_rx_pos != hand_rx_len) {
            continue;
        }
        /*
         * Poll can fill/consume staging and run a nested waiting callback that
         * consumes the input's SEV. Drain again after it, including out-of-band
         * interrupts, and never sleep with buffered input or pending VM work.
         * No callbacks between this final test and WFE: a later publish leaves
         * an event for WFE, not one a nested callback could already have
         * consumed. No alarm: 1 kHz of add/cancel against core 0's pool is not
         * worth it.
         */
        MICROPY_EVENT_POLL_HOOK;
        hand_rx_drain();
        if (hand_rx_pos == hand_rx_len && hand_stdio_bridge_rx_ready() == 0 &&
            !hand_pending_work()) {
            __wfe();
        }
    }
}
