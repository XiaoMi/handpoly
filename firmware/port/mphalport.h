/*
 * Copyright (C) 2026 Xiaomi Corporation
 *
 * SPDX-License-Identifier: Apache-2.0
 */

#pragma once

// Included via MICROPY_MPHALPORT_H from py/mphal.h, whose users are on the
// qstr list, so this header goes through the host-side qstr preprocessor: no
// pico headers here, not even from a header this one includes. That breaks the
// qstr step, not the compile, which is much harder to read.

#include <stdint.h>

// Provided by our mphalport.c (not shared/runtime/interrupt_char.c):
// publication to the USB pump must happen in the setter, not at the next VM
// poll.
void mp_hal_set_interrupt_char(int c);

// Defined in mphalport.c (keeps runtime.h types out of this header).
void hand_event_poll_hook(void);
void hand_wfe(int64_t ms);

// Self-terminating: the trailing ';' lives in the macro because py/scheduler.c
// expands it WITHOUT a following semicolon.
#define MICROPY_EVENT_POLL_HOOK                                                                    \
    do {                                                                                           \
        hand_event_poll_hook();                                                                    \
    } while (0);

// MICROPY_PREVIEW_VERSION_2 is 0, so MICROPY_EVENT_POLL_HOOK (above) is the
// hook the scheduler actually calls and this port also uses it directly;
// MICROPY_INTERNAL_WFE below covers the preview-v2 path if that is enabled.
//
// Deliberately NOT defined:
//   MICROPY_EVENT_POLL_HOOK_FAST -- undefined keeps mp_event_handle_nowait()
//     on the modern path, which is what we want.
//   MICROPY_INTERNAL_EVENT_HOOK   -- scheduler.c calls mp_handle_pending()
//     right after it, so pointing it at hand_event_poll_hook() would handle
//     pending exceptions twice (and mp_handle_pending can nlr_raise).
#define MICROPY_INTERNAL_WFE(ms) hand_wfe(ms)
