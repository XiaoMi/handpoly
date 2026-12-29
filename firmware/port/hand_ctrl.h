/*
 * Copyright (C) 2026 Xiaomi Corporation
 *
 * SPDX-License-Identifier: Apache-2.0
 */

#pragma once

#include <stdbool.h>
#include <stddef.h>
#include <stdint.h>

enum {
    HAND_NAME_UNKNOWN = -1,
};

void hand_pin_level(uint32_t pin, bool level);
void hand_pin_level_group(const uint8_t *pins, uint8_t count, uint8_t levels_mask);
void hand_pin_drive(uint32_t pin);
void hand_pin_drive_group(const uint8_t *pins, uint8_t count);

int hand_rail_lookup(const char *name, size_t len);
const char *hand_rail_name(int rail);
bool hand_rail_set(int rail, bool on);
bool hand_rail_state(int rail);
void hand_rail_all_off(void);

const char *hand_board_id(void);
int hand_rail_count(void);

int hand_mux_lookup_by_name(const char *name, size_t len);
const char *hand_mux_name(int mux);
int hand_mux_state_count(int mux);
const char *hand_mux_state_option(int mux, int state);
int hand_mux_lookup_state(int mux, const char *name, size_t len);
bool hand_mux_select(int mux, int state);
bool hand_mux_select_by_name(int mux, const char *name, size_t len);
int hand_mux_state_index(int mux);
const char *hand_mux_state_name(int mux);
int hand_mux_count(void);

typedef enum {
    HAND_PIN_ID_ALLOWED,
    HAND_PIN_ID_RESERVED,
    HAND_PIN_ID_NONEXISTENT,
} hand_pin_id_status_t;

hand_pin_id_status_t hand_pin_id_status(long id);

#ifdef HAND_CTRL_TEST_HOOKS
void hand_ctrl_reset_state(void);
#endif
