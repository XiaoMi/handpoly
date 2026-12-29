/*
 * Copyright (C) 2026 Xiaomi Corporation
 *
 * SPDX-License-Identifier: Apache-2.0
 */

#pragma once

#include <stddef.h>
#include <stdint.h>

#include "swd_uart_bridge.h"

#define CHECK_FRAME_MAX (4608U)

const uint8_t *check_emitted(void);
size_t check_emitted_len(void);
void check_emitted_reset(void);

size_t check_read_into(const char *dir, const char *name, uint8_t *dst, size_t cap);

void check_feed(const uint8_t *buf, size_t len);

void check_feed_file(const char *dir, const char *request);

int check_answer_matches(const char *dir, const char *reference);

// The peripheral clock the stubbed UART hardware reports.
#define CHECK_UART_CLOCK_HZ (150000000U)

// The coding and apply count recorded by the stubbed UART hardware.
const hand_uart_coding_t *check_uart_hw_coding(void);
unsigned check_uart_hw_applies(void);
