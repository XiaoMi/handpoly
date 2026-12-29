/*
 * Copyright (C) 2026 Xiaomi Corporation
 *
 * SPDX-License-Identifier: Apache-2.0
 */

#include <string.h>

#include "ipc.h"

void hand_ring_init(hand_ring_t *r, uint8_t *buf, uint32_t size) {
    r->buf = buf;
    r->size = size;
    r->mask = size - 1;
    r->head = 0;
    r->tail = 0;
}

uint32_t hand_ring_write(hand_ring_t *r, const void *src, uint32_t len) {
    uint32_t head = r->head;
    uint32_t tail = __atomic_load_n(&r->tail, __ATOMIC_ACQUIRE);
    uint32_t space = r->size - (head - tail);

    if (len > space) {
        len = space;
    }
    if (len == 0) {
        return 0;
    }

    uint32_t first = r->size - (head & r->mask);
    if (first > len) {
        first = len;
    }
    memcpy(&r->buf[head & r->mask], src, first);
    if (len > first) {
        memcpy(r->buf, (const uint8_t *)src + first, len - first);
    }

    // The RELEASE store orders the payload copies above against the consumer's
    // ACQUIRE load of head.
    __atomic_store_n(&r->head, head + len, __ATOMIC_RELEASE);
    return len;
}

uint32_t hand_ring_read(hand_ring_t *r, void *dst, uint32_t len) {
    uint32_t tail = r->tail;
    uint32_t head = __atomic_load_n(&r->head, __ATOMIC_ACQUIRE);
    uint32_t used = head - tail;

    if (len > used) {
        len = used;
    }
    if (len == 0) {
        return 0;
    }

    uint32_t first = r->size - (tail & r->mask);
    if (first > len) {
        first = len;
    }
    memcpy(dst, &r->buf[tail & r->mask], first);
    if (len > first) {
        memcpy((uint8_t *)dst + first, r->buf, len - first);
    }

    __atomic_store_n(&r->tail, tail + len, __ATOMIC_RELEASE);
    return len;
}
