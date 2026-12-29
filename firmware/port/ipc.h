/*
 * Copyright (C) 2026 Xiaomi Corporation
 *
 * SPDX-License-Identifier: Apache-2.0
 */

/*
 * Single-producer/single-consumer byte ring between the cores, the only
 * cross-core byte stream (docs/dual-core.md, invariant 3). Other cross-core
 * state (heartbeat, violation counter, connection flag, interrupt epoch) is
 * published separately as single words or sequenced snapshots. One writer owns
 * head, one reader owns tail; publication is a RELEASE store and consumption
 * is an ACQUIRE load before copying. Correctness is the C11 memory model, not a
 * hand-written barrier. Capacity is a power of two, so indexing is a mask and
 * the fill level a wrapping subtraction. Nothing blocks: the caller decides
 * what a full ring means. Not the 4-deep SDK FIFO, whose blocking calls spin
 * and would hang core 0 behind a wedged peer. MicroPython state stays on core
 * 1; MICROPY_PY_THREAD is off.
 */

#pragma once

#include <stdint.h>

typedef struct {
    uint8_t *buf;
    uint32_t size;          // power of two
    uint32_t mask;          // size - 1
    volatile uint32_t head; // producer-owned
    volatile uint32_t tail; // consumer-owned
} hand_ring_t;

void hand_ring_init(hand_ring_t *r, uint8_t *buf, uint32_t size);

static inline uint32_t hand_ring_used(const hand_ring_t *r) {
    return __atomic_load_n(&r->head, __ATOMIC_ACQUIRE) -
           __atomic_load_n(&r->tail, __ATOMIC_RELAXED);
}

static inline uint32_t hand_ring_free(const hand_ring_t *r) {
    // Relaxed tail: consumer-owned, and the producer only uses it to size the
    // next write before publishing.
    return r->size - hand_ring_used(r);
}

// Producer side. Returns the number of bytes accepted (< len when full).
uint32_t hand_ring_write(hand_ring_t *r, const void *src, uint32_t len);

// Consumer side. Returns the number of bytes copied out (< len when emptier).
uint32_t hand_ring_read(hand_ring_t *r, void *dst, uint32_t len);
