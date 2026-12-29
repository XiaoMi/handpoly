/*
 * Copyright (C) 2026 Xiaomi Corporation
 *
 * SPDX-License-Identifier: Apache-2.0
 */

#pragma once

#include "swd_uart_bridge.h"

void hand_board_serial_boot(void);
bool hand_board_serial_pump(const hand_uart_host_t *host);
void hand_board_serial_coding(const hand_uart_coding_t *coding);
