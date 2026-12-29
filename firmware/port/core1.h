/*
 * Copyright (C) 2026 Xiaomi Corporation
 *
 * SPDX-License-Identifier: Apache-2.0
 */

#pragma once

/*
 * core 1: the core that runs MicroPython. Core 0 owns USB and the control link
 * and never calls into the VM; core 1 owns the VM, GC and scheduler and never
 * touches TinyUSB, pico stdio or a FreeRTOS API.
 */

#include <stdint.h>

// Launches core 1, which sets up MicroPython's C-stack window from its own
// stack and then calls vm_entry() (which must not return). Call from core 0,
// once.
void hand_core1_start(void (*vm_entry)(void));

/*
 * Bumped once per poll-hook entry, i.e. once per wake, not per unit of work:
 * at an idle prompt core 0's per-round activity alone keeps it moving, with the
 * pump moving nothing (rates in docs/dual-core.md). A frozen counter does mean
 * core 1 is stuck, but a *legal* stall in hand_stdio_bridge_write()
 * (HAND_STDIO_STALL_MS) looks identical, so a watchdog built on it needs a
 * threshold well above that.
 */
uint32_t hand_core1_heartbeat(void);
void hand_core1_note_alive(void);

// The counters a framed diag will report, held in firmware memory because the
// control link carries no unframed text. Only what nothing else retains: the
// twelve hand_dap_stats counters are absent, since that object is already
// permanent and single-writer, so a copy here could only go stale or disagree
// with it.
struct hand_diag {
    uint32_t heartbeat;
    uint32_t rx_total;
    uint32_t rx_dropped;
    uint32_t dropped;
    uint32_t core0_violations;
    uint32_t core0_stack_free;
    uint32_t dap_worker_stack_free;
};

// The most recent sample. The escaping address is what stops the compiler
// treating the tick's stores as dead at -O3; the linker may still collect this
// getter while nothing references it. The sample is written as four stores, so
// it must be read from the io task, not from another core.
const struct hand_diag *hand_core1_diag(void);

// Core 0 only: refreshes what hand_core1_diag() returns, at most once a second.
void hand_core1_diag_tick(void);
