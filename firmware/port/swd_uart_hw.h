/*
 * Copyright (C) 2026 Xiaomi Corporation
 *
 * SPDX-License-Identifier: Apache-2.0
 */

#pragma once

#include <stdbool.h>
#include <stdint.h>

typedef struct {
    uint8_t index;
    uint8_t tx;
    uint8_t rx;
    bool aux;
} hand_uart_hw_port_t;

uint32_t hand_uart_hw_clock_hz(const hand_uart_hw_port_t *port);

void hand_uart_hw_enable(const hand_uart_hw_port_t *port, uint32_t bit_rate, uint8_t data_bits,
                         uint8_t parity, uint8_t stop_bits);

void hand_uart_hw_apply(const hand_uart_hw_port_t *port, uint32_t bit_rate, uint8_t data_bits,
                        uint8_t parity, uint8_t stop_bits);

void hand_uart_hw_disable(const hand_uart_hw_port_t *port);

void hand_uart_hw_attach(const hand_uart_hw_port_t *port);

void hand_uart_hw_detach(const hand_uart_hw_port_t *port);

bool hand_uart_hw_tx_ready(const hand_uart_hw_port_t *port);

void hand_uart_hw_tx_put(const hand_uart_hw_port_t *port, uint8_t byte);

uint32_t hand_uart_hw_rx_read(const hand_uart_hw_port_t *port, uint8_t *buf, uint32_t len);

bool hand_uart_hw_enabled(const hand_uart_hw_port_t *port);

void hand_uart_hw_stream_rx(const hand_uart_hw_port_t *port, uint8_t index, bool on);
