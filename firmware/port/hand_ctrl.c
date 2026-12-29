/*
 * Copyright (C) 2026 Xiaomi Corporation
 *
 * SPDX-License-Identifier: Apache-2.0
 */

#include <string.h>

#include "chan_carrier.h"
#include "hand_board.h"
#include "hand_ctrl.h"

#ifndef HAND_BOARD_RAIL_COUNT
#include "board_config.h"
#endif

#define HAND_CTRL_SLOTS(n) ((n) > 0U ? (n) : 1U)

static bool hand_rail_on[HAND_CTRL_SLOTS(HAND_BOARD_RAIL_COUNT)];
static uint8_t hand_mux_pos[HAND_CTRL_SLOTS(HAND_BOARD_MUX_COUNT)];
static bool hand_mux_touched[HAND_CTRL_SLOTS(HAND_BOARD_MUX_COUNT)];

#ifdef HAND_CTRL_TEST_HOOKS
void hand_ctrl_reset_state(void) {
    for (unsigned i = 0; i < HAND_CTRL_SLOTS(HAND_BOARD_RAIL_COUNT); ++i) {
        hand_rail_on[i] = false;
    }
    for (unsigned i = 0; i < HAND_CTRL_SLOTS(HAND_BOARD_MUX_COUNT); ++i) {
        hand_mux_pos[i] = 0U;
        hand_mux_touched[i] = false;
    }
}
#endif

static bool hand_name_is(const char *table_name, const char *name, size_t len) {
    return name != NULL && strlen(table_name) == len && memcmp(table_name, name, len) == 0;
}

const char *hand_board_id(void) { return hand_board.board_id; }

int hand_rail_count(void) { return (int)hand_board.rail_count; }

int hand_rail_lookup(const char *name, size_t len) {
    if (name != NULL) {
        for (int rail = 0; rail < (int)hand_board.rail_count; ++rail) {
            if (hand_name_is(hand_board.rails[rail].name, name, len)) {
                return rail;
            }
        }
    }
    return HAND_NAME_UNKNOWN;
}

const char *hand_rail_name(int rail) {
    if (rail < 0 || rail >= (int)hand_board.rail_count) {
        return "";
    }
    return hand_board.rails[rail].name;
}

static void hand_rail_drive(int rail, bool on) {
    const hand_rail_desc_t *desc = &hand_board.rails[rail];
    if (desc->set != NULL) {
        desc->set(desc->priv, on);
    } else {
        hand_pin_level(desc->pin, on ? desc->active_high : !desc->active_high);
        hand_pin_drive(desc->pin);
    }
    hand_rail_on[rail] = on;
}

bool hand_rail_set(int rail, bool on) {
    if (rail < 0 || rail >= (int)hand_board.rail_count) {
        return false;
    }
    hand_rail_drive(rail, on);
    return true;
}

bool hand_rail_state(int rail) {
    return (rail >= 0 && rail < (int)hand_board.rail_count) ? hand_rail_on[rail] : false;
}

void hand_rail_all_off(void) {
    for (int rail = 0; rail < (int)hand_board.rail_count; ++rail) {
        hand_rail_drive(rail, false);
    }
}

int hand_mux_lookup_by_name(const char *name, size_t len) {
    if (name != NULL) {
        for (int mux = 0; mux < (int)hand_board.mux_count; ++mux) {
            if (hand_name_is(hand_board.muxes[mux].name, name, len)) {
                return mux;
            }
        }
    }
    return HAND_NAME_UNKNOWN;
}

const char *hand_mux_name(int mux) {
    if (mux < 0 || mux >= (int)hand_board.mux_count) {
        return "";
    }
    return hand_board.muxes[mux].name;
}

int hand_mux_state_count(int mux) {
    if (mux < 0 || mux >= (int)hand_board.mux_count) {
        return 0;
    }
    return (int)hand_board.muxes[mux].state_count;
}

const char *hand_mux_state_option(int mux, int state) {
    if (mux < 0 || mux >= (int)hand_board.mux_count || state < 0 ||
        state >= (int)hand_board.muxes[mux].state_count) {
        return "";
    }
    return hand_board.muxes[mux].states[state].name;
}

int hand_mux_lookup_state(int mux, const char *name, size_t len) {
    if (mux < 0 || mux >= (int)hand_board.mux_count) {
        return HAND_NAME_UNKNOWN;
    }
    if (name != NULL) {
        for (int state = 0; state < (int)hand_board.muxes[mux].state_count; ++state) {
            if (hand_name_is(hand_board.muxes[mux].states[state].name, name, len)) {
                return state;
            }
        }
    }
    return HAND_NAME_UNKNOWN;
}

int hand_mux_count(void) { return (int)hand_board.mux_count; }

static uint8_t hand_mux_position(int mux) {
    return hand_mux_touched[mux] ? hand_mux_pos[mux] : hand_board.muxes[mux].default_state;
}

static bool hand_mux_pins_same_bank(const uint8_t *pins, uint8_t count) {
    for (uint8_t i = 1; i < count; ++i) {
        if (pins[i] / 32U != pins[0] / 32U) {
            return false;
        }
    }
    return true;
}

static bool hand_mux_drive(int mux, uint8_t state) {
    const hand_mux_desc_t *desc = &hand_board.muxes[mux];
    uint8_t levels = desc->states[state].levels;
    if (desc->apply != NULL) {
        desc->apply(desc->priv, desc->pins, desc->pin_count, state, levels);
    } else {
        if (desc->pin_count >= 2U && !hand_mux_pins_same_bank(desc->pins, desc->pin_count)) {
            return false;
        }
        hand_pin_level_group(desc->pins, desc->pin_count, levels);
        hand_pin_drive_group(desc->pins, desc->pin_count);
    }
    hand_mux_pos[mux] = state;
    hand_mux_touched[mux] = true;
    return true;
}

bool hand_mux_select(int mux, int state) {
    if (mux < 0 || mux >= (int)hand_board.mux_count) {
        return false;
    }
    if (state < 0 || state >= (int)hand_board.muxes[mux].state_count) {
        return false;
    }
    return hand_mux_drive(mux, (uint8_t)state);
}

bool hand_mux_select_by_name(int mux, const char *name, size_t len) {
    int state = hand_mux_lookup_state(mux, name, len);
    if (state == HAND_NAME_UNKNOWN) {
        return false;
    }
    return hand_mux_select(mux, state);
}

int hand_mux_state_index(int mux) {
    if (mux < 0 || mux >= (int)hand_board.mux_count) {
        return HAND_NAME_UNKNOWN;
    }
    return hand_mux_position(mux);
}

const char *hand_mux_state_name(int mux) {
    int state = hand_mux_state_index(mux);
    if (state == HAND_NAME_UNKNOWN) {
        return "";
    }
    return hand_mux_state_option(mux, state);
}

hand_pin_id_status_t hand_pin_id_status(long id) {
    if (id < 0 || id >= (long)hand_board.gpio_count) {
        return HAND_PIN_ID_NONEXISTENT;
    }
    for (int rail = 0; rail < (int)hand_board.rail_count; ++rail) {
        if (hand_board.rails[rail].has_pin && hand_board.rails[rail].pin == (uint8_t)id) {
            return HAND_PIN_ID_RESERVED;
        }
    }
    for (int mux = 0; mux < (int)hand_board.mux_count; ++mux) {
        for (uint8_t i = 0; i < hand_board.muxes[mux].pin_count; ++i) {
            if (hand_board.muxes[mux].pins[i] == (uint8_t)id) {
                return HAND_PIN_ID_RESERVED;
            }
        }
    }
    for (uint8_t i = 0; i < hand_board.reserved_pin_count; ++i) {
        if (hand_board.reserved_pins[i] == (uint8_t)id) {
            return HAND_PIN_ID_RESERVED;
        }
    }
    if (hand_chan_carrier_pin_taken((uint8_t)id)) {
        return HAND_PIN_ID_RESERVED;
    }
    return HAND_PIN_ID_ALLOWED;
}
