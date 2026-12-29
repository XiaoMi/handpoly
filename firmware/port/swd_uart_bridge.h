/*
 * Copyright (C) 2026 Xiaomi Corporation
 *
 * SPDX-License-Identifier: Apache-2.0
 */

#pragma once

#include <stdbool.h>
#include <stddef.h>
#include <stdint.h>

#include "swd_uart_hw.h"

typedef struct {
    uint32_t bit_rate;
    uint8_t stop_bits;
    uint8_t parity;
    uint8_t data_bits;
} hand_uart_coding_t;

typedef struct {
    bool (*host_open)(void);
    uint32_t (*host_tx_space)(void);
    uint32_t (*host_tx_write)(const uint8_t *buf, uint32_t len);
    uint32_t (*host_rx_take)(uint8_t *buf, uint32_t len);
} hand_uart_host_t;

#define HAND_UART_SERVICE_CHUNK (64U)
#define HAND_UART_SERVICE_ROUND_CHUNKS (4U)

const hand_uart_coding_t *hand_uart_coding(void);

bool hand_uart_coding_valid(const hand_uart_coding_t *coding);
bool hand_uart_coding_accept(const hand_uart_coding_t *coding);

void hand_uart_bridge_apply_coding(void);

void hand_uart_bridge_lend(void);
void hand_uart_bridge_settle(void);
void hand_uart_bridge_reclaim(void);

bool hand_uart_bridge_service(const hand_uart_host_t *host);

bool hand_uart_bridge_stream_open(uint8_t index, const hand_uart_hw_port_t *port,
                                  const hand_uart_coding_t *coding);
void hand_uart_bridge_stream_close(uint8_t index, const hand_uart_hw_port_t *port);
bool hand_uart_bridge_stream_apply(uint8_t index, const hand_uart_hw_port_t *port,
                                   const hand_uart_coding_t *coding);
size_t hand_uart_bridge_stream_write(const hand_uart_hw_port_t *port, const uint8_t *bytes,
                                     size_t len);
