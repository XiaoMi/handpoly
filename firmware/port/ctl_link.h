/*
 * Copyright (C) 2026 Xiaomi Corporation
 *
 * SPDX-License-Identifier: Apache-2.0
 */

#pragma once

#include <stdbool.h>
#include <stdint.h>

#define HAND_CTL_RX_CAPACITY (4608u)

#define HAND_CTL_TX_CAPACITY (4608u)

#define HAND_CTL_TX_MAX_MSG (16u)

#define HAND_CTL_STREAM_ROUND_QUOTA (1024u)

uint32_t hand_ctl_link_push(const uint8_t *buf, uint32_t len);

uint32_t hand_ctl_link_read(void *buf, uint32_t len);

bool hand_ctl_link_emit(const void *buf, uint32_t len);

const uint8_t *hand_ctl_link_tx_peek(uint32_t *len);

void hand_ctl_link_tx_consume(uint32_t len);

void hand_ctl_link_attach(void);

void hand_ctl_link_detach(void);

void hand_ctl_link_round_begin(void);

bool hand_ctl_link_stream_admit(size_t len);

bool hand_ctl_link_stream_emit(const void *buf, uint32_t len);

uint32_t hand_ctl_link_rx_drops(void);
uint32_t hand_ctl_link_tx_drops(void);
