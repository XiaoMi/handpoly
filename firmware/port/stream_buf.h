/*
 * Copyright (C) 2026 Xiaomi Corporation
 *
 * SPDX-License-Identifier: Apache-2.0
 */

#pragma once

#include <stdbool.h>
#include <stddef.h>
#include <stdint.h>

#define HAND_STREAM_MAX (8U)

#define HAND_STREAM_BUF_BITS (11U)
#define HAND_STREAM_BUF_CAPACITY (1U << HAND_STREAM_BUF_BITS)

size_t hand_stream_buf_push(uint8_t index, const uint8_t *bytes, size_t len);

size_t hand_stream_buf_fill(uint8_t index);

size_t hand_stream_buf_peek(uint8_t index, uint8_t *out, size_t len);

void hand_stream_buf_consume(uint8_t index, size_t len);

void hand_stream_buf_reset(uint8_t index);
