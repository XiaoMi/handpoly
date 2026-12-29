/*
 * Copyright (C) 2026 Xiaomi Corporation
 *
 * SPDX-License-Identifier: Apache-2.0
 */

#include "stream_buf.h"

#include <string.h>

struct hand_stream_buf {
    volatile size_t head;
    volatile size_t tail;
    uint8_t bytes[HAND_STREAM_BUF_CAPACITY];
};

static struct hand_stream_buf bufs[HAND_STREAM_MAX];

static size_t fill_of(const struct hand_stream_buf *buf) {
    return buf->head - buf->tail;
}

size_t hand_stream_buf_push(uint8_t index, const uint8_t *bytes, size_t len) {
    if (index >= HAND_STREAM_MAX || bytes == NULL || len == 0) {
        return 0;
    }
    struct hand_stream_buf *buf = &bufs[index];
    const size_t tail = buf->tail;
    size_t head = buf->head;
    const size_t room = HAND_STREAM_BUF_CAPACITY - (head - tail);
    if (len > room) {
        len = room;
    }
    if (len == 0) {
        return 0;
    }
    const size_t at = head & (HAND_STREAM_BUF_CAPACITY - 1U);
    size_t first = HAND_STREAM_BUF_CAPACITY - at;
    if (first > len) {
        first = len;
    }
    memcpy(&buf->bytes[at], bytes, first);
    if (len > first) {
        memcpy(buf->bytes, bytes + first, len - first);
    }
    head += len;
    buf->head = head;
    return len;
}

size_t hand_stream_buf_fill(uint8_t index) {
    if (index >= HAND_STREAM_MAX) {
        return 0;
    }
    return fill_of(&bufs[index]);
}

size_t hand_stream_buf_peek(uint8_t index, uint8_t *out, size_t len) {
    if (index >= HAND_STREAM_MAX || out == NULL) {
        return 0;
    }
    struct hand_stream_buf *buf = &bufs[index];
    const size_t held = fill_of(buf);
    if (len > held) {
        len = held;
    }
    if (len == 0) {
        return 0;
    }
    const size_t at = buf->tail & (HAND_STREAM_BUF_CAPACITY - 1U);
    size_t first = HAND_STREAM_BUF_CAPACITY - at;
    if (first > len) {
        first = len;
    }
    memcpy(out, &buf->bytes[at], first);
    if (len > first) {
        memcpy(out + first, buf->bytes, len - first);
    }
    return len;
}

void hand_stream_buf_consume(uint8_t index, size_t len) {
    if (index >= HAND_STREAM_MAX || len == 0) {
        return;
    }
    struct hand_stream_buf *buf = &bufs[index];
    const size_t held = fill_of(buf);
    if (len > held) {
        len = held;
    }
    buf->tail = buf->tail + len;
}

void hand_stream_buf_reset(uint8_t index) {
    if (index >= HAND_STREAM_MAX) {
        return;
    }
    struct hand_stream_buf *buf = &bufs[index];
    buf->head = 0;
    buf->tail = 0;
}
