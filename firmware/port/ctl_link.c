/*
 * Copyright (C) 2026 Xiaomi Corporation
 *
 * SPDX-License-Identifier: Apache-2.0
 */

#include <string.h>

#include "ctl_link.h"

#define RX_SLOTS (HAND_CTL_RX_CAPACITY + 1u)
#define TX_SLOTS (HAND_CTL_TX_CAPACITY + 1u)

static uint8_t ctl_ring[RX_SLOTS];
static uint32_t rx_head;
static uint32_t rx_tail;
static uint32_t rx_drops;

static uint8_t tx_arena[TX_SLOTS];
static uint32_t tx_get;
static uint32_t tx_put;
static uint32_t tx_head;
static uint32_t tx_tail;
static uint32_t tx_len[HAND_CTL_TX_MAX_MSG];
static uint32_t tx_head_left;
static uint32_t tx_drops;

static bool attached;

static uint32_t round_stream_bytes;

uint32_t hand_ctl_link_push(const uint8_t *buf, uint32_t len) {
    const uint32_t space = HAND_CTL_RX_CAPACITY - (rx_head - rx_tail);
    if (len > space) {
        rx_drops += len - space;
        len = space;
    }
    if (len == 0) {
        return 0;
    }

    const uint32_t off = rx_head % RX_SLOTS;
    uint32_t first = RX_SLOTS - off;
    if (first > len) {
        first = len;
    }
    memcpy(&ctl_ring[off], buf, first);
    if (len > first) {
        memcpy(ctl_ring, buf + first, len - first);
    }
    rx_head += len;
    return len;
}

uint32_t hand_ctl_link_read(void *buf, uint32_t len) {
    const uint32_t fill = rx_head - rx_tail;
    if (len > fill) {
        len = fill;
    }
    if (len == 0) {
        return 0;
    }

    const uint32_t off = rx_tail % RX_SLOTS;
    uint32_t first = RX_SLOTS - off;
    if (first > len) {
        first = len;
    }
    uint8_t *out = buf;
    memcpy(out, &ctl_ring[off], first);
    if (len > first) {
        memcpy(out + first, ctl_ring, len - first);
    }
    rx_tail += len;
    return len;
}

bool hand_ctl_link_emit(const void *buf, uint32_t len) {
    if (len == 0) {
        return true;
    }

    const uint32_t fill = tx_put - tx_get;
    const uint32_t queued = tx_tail - tx_head;

    if (!attached || len > HAND_CTL_TX_CAPACITY - fill || queued >= HAND_CTL_TX_MAX_MSG) {
        tx_drops++;
        return false;
    }

    const uint32_t off = tx_put % TX_SLOTS;
    uint32_t first = TX_SLOTS - off;
    if (first > len) {
        first = len;
    }
    const uint8_t *src = buf;
    memcpy(&tx_arena[off], src, first);
    if (len > first) {
        memcpy(tx_arena, src + first, len - first);
    }

    tx_len[tx_tail % HAND_CTL_TX_MAX_MSG] = len;
    if (queued == 0) {
        tx_head_left = len;
    }
    tx_put += len;
    tx_tail++;
    return true;
}

const uint8_t *hand_ctl_link_tx_peek(uint32_t *len) {
    if (tx_head == tx_tail || tx_head_left == 0) {
        return 0;
    }

    const uint32_t off = tx_get % TX_SLOTS;
    uint32_t run = TX_SLOTS - off;
    if (run > tx_head_left) {
        run = tx_head_left;
    }
    *len = run;
    return &tx_arena[off];
}

void hand_ctl_link_tx_consume(uint32_t len) {
    if (len > tx_head_left) {
        len = tx_head_left;
    }
    if (len == 0) {
        return;
    }

    tx_get += len;
    tx_head_left -= len;
    if (tx_head_left == 0) {
        tx_head++;
        if (tx_head != tx_tail) {
            tx_head_left = tx_len[tx_head % HAND_CTL_TX_MAX_MSG];
        }
    }
}

void hand_ctl_link_attach(void) { attached = true; }

void hand_ctl_link_round_begin(void) { round_stream_bytes = 0U; }

bool hand_ctl_link_stream_admit(size_t len) {
    if (!attached || len == 0U || round_stream_bytes + len > HAND_CTL_STREAM_ROUND_QUOTA) {
        return false;
    }
    const uint32_t fill = tx_put - tx_get;
    const uint32_t queued = tx_tail - tx_head;
    return len <= HAND_CTL_TX_CAPACITY - fill && queued < HAND_CTL_TX_MAX_MSG;
}

bool hand_ctl_link_stream_emit(const void *buf, uint32_t len) {
    if (!hand_ctl_link_stream_admit(len)) {
        return false;
    }
    if (!hand_ctl_link_emit(buf, len)) {
        return false;
    }
    round_stream_bytes += len;
    return true;
}

void hand_ctl_link_detach(void) {
    attached = false;
    rx_head = 0;
    rx_tail = 0;
    tx_head = 0;
    tx_tail = 0;
    tx_get = 0;
    tx_put = 0;
    tx_head_left = 0;
}

uint32_t hand_ctl_link_rx_drops(void) { return rx_drops; }

uint32_t hand_ctl_link_tx_drops(void) { return tx_drops; }
