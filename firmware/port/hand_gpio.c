/*
 * Copyright (C) 2026 Xiaomi Corporation
 *
 * SPDX-License-Identifier: Apache-2.0
 */

#include "hardware/gpio.h"
#include "board_config.h"
static_assert(NUM_BANK0_GPIOS == HAND_BOARD_GPIO_COUNT,
              "hand-fw pads are set by the target board: NUM_BANK0_GPIOS must equal "
              "HAND_BOARD_GPIO_COUNT from the board's board_config.h");
#include "hand_ctrl.h"

void hand_pin_level(uint32_t pin, bool level) { gpio_put(pin, level); }

void hand_pin_level_group(const uint8_t *pins, uint8_t count, uint8_t levels_mask) {
    uint64_t mask = 0ULL;
    uint64_t values = 0ULL;
    for (uint8_t i = 0; i < count; ++i) {
        uint64_t bit = 1ULL << pins[i];
        mask |= bit;
        if ((levels_mask & (1u << i)) != 0U) {
            values |= bit;
        }
    }
    gpio_put_masked64(mask, values);
}

void hand_pin_drive(uint32_t pin) {
    gpio_set_function(pin, GPIO_FUNC_SIO);
    gpio_set_dir(pin, GPIO_OUT);
}

void hand_pin_drive_group(const uint8_t *pins, uint8_t count) {
    uint64_t mask = 0ULL;
    if (count == 0U) {
        return;
    }
    for (uint8_t i = 0; i < count; ++i) {
        gpio_set_function(pins[i], GPIO_FUNC_SIO);
        mask |= 1ULL << pins[i];
    }
    gpio_set_dir_out_masked64(mask);
}
