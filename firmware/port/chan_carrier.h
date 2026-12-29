/*
 * Copyright (C) 2026 Xiaomi Corporation
 *
 * SPDX-License-Identifier: Apache-2.0
 */

#pragma once

#include <stdbool.h>
#include <stddef.h>
#include <stdint.h>

#include "hand_board.h"

typedef struct {
    const char *channel;
    size_t channel_len;
    const char *reason;
} hand_chan_refusal_t;

void hand_chan_carrier_boot(void);

size_t hand_chan_carrier_count(void);
const hand_channel_desc_t *hand_chan_carrier_entry(size_t index);

uint8_t hand_chan_carrier_buffer(size_t index);

size_t hand_chan_carrier_refusal_count(void);
const hand_chan_refusal_t *hand_chan_carrier_refusal(size_t index);

bool hand_chan_carrier_pin_taken(uint8_t pin);
