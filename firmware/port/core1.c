/*
 * Copyright (C) 2026 Xiaomi Corporation
 *
 * SPDX-License-Identifier: Apache-2.0
 */

/*
 * core 1: the core that runs MicroPython (docs/dual-core.md). Three things must
 * be right, and all fail silently: the stack is ours (.bss, never the shared
 * SCRATCH window), the launch goes through multicore_launch_core1_with_stack()
 * (only it runs the per-core initialisers), and MicroPython's C-stack window is
 * set from this stack before any VM code runs (gc_collect() scans it as roots).
 * No MPU guard: PICO_USE_STACK_GUARDS defaults to 0, so an overflow is silent.
 */

#include "pico/stdlib.h"
#include "pico/multicore.h"

#include "py/cstack.h"

#include "core1.h"
#include "dap_worker.h"
#include "stdio_bridge.h"
#include "usb.h"

// Free stack of the core-0 pump task, in bytes (src/main.c).
uint32_t hand_core0_stack_free(void);

/*
 * .bss stack, 8 KiB. The SCRATCH_X+SCRATCH_Y window (__HeapLimit..__StackTop)
 * is shared: core 0's stack is its top 2 KiB, and the SDK's default core-1
 * stack would sit at the bottom of SCRATCH_X. An 8 KiB core-1 stack placed in
 * that window would reach MSP; ours lives in .bss instead, and
 * PICO_CORE1_STACK_SIZE is pinned to 0 so core1_stack[] is not linked.
 * aligned(8): the SP starts at the array's top.
 */
#define HAND_CORE1_STACK_BYTES (8 * 1024)
static uint32_t hand_core1_stack[HAND_CORE1_STACK_BYTES / 4] __attribute__((aligned(8)));

// Written on core 1 (hand_event_poll_hook), read on core 0 (diag): one aligned
// volatile word, one writer and one reader.
static volatile uint32_t core1_heartbeat;

static struct hand_diag hand_core1_diag_sample;

static void (*core1_vm_entry)(void);

static void hand_core1_entry(void) {
    // On core 1, before mp_init(): the window is this core's full stack;
    // mp_cstack_init_with_top() subtracts MICROPY_STACK_CHECK_MARGIN itself.
    mp_cstack_init_with_top(hand_core1_stack + HAND_CORE1_STACK_BYTES / 4, HAND_CORE1_STACK_BYTES);
    core1_vm_entry();
}

void hand_core1_start(void (*vm_entry)(void)) {
    core1_vm_entry = vm_entry;
    multicore_launch_core1_with_stack(hand_core1_entry, hand_core1_stack, sizeof hand_core1_stack);
}

uint32_t hand_core1_heartbeat(void) { return core1_heartbeat; }

void hand_core1_note_alive(void) { core1_heartbeat++; }

const struct hand_diag *hand_core1_diag(void) { return &hand_core1_diag_sample; }

void hand_core1_diag_tick(void) {
    // One sample a second, not one per poll round: each stack-watermark read
    // scans its whole task stack, so the poll path cannot pay for it per round.
    static uint32_t last_us;
    uint32_t now = time_us_32();
    if ((uint32_t)(now - last_us) < 1000000u) {
        return;
    }
    last_us = now;

    // One instant for all seven, not seven instants: the heartbeat moves on
    // core 1 while the stdio counters move on core 0's writes, so values read
    // separately would describe different rounds. The violation count and the
    // two stack headrooms are the early warning nothing else gives: the
    // stack-overflow hook only fires after the damage, and a core-0-only entry
    // point reached from core 1 is otherwise silent.
    hand_core1_diag_sample = (struct hand_diag){
        .heartbeat = core1_heartbeat,
        .rx_total = hand_stdio_bridge_rx_total(),
        .rx_dropped = hand_stdio_bridge_rx_dropped(),
        .dropped = hand_stdio_bridge_dropped(),
        .core0_violations = hand_core0_violations,
        .core0_stack_free = hand_core0_stack_free(),
        .dap_worker_stack_free = hand_dap_worker_stack_free(),
    };
}
