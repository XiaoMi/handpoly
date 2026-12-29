/*
 * Copyright (C) 2026 Xiaomi Corporation
 *
 * SPDX-License-Identifier: Apache-2.0
 */

// `hand` module: the board functions a product plugin names, instead of
// handling board pin numbers itself. Names, states, encodings and the state
// record live in port/hand_ctrl.c; this file is only the MicroPython surface
// the micropython-hand spec describes.
//
// Every object here is a static singleton of a small type: the resource
// handles and the C switched-state records stay static, with no GC root
// pointers and no C state in the Python heap, and only the short strings and
// tuples returned by name/state queries are allocated on the GC heap, so a
// soft reset cannot change a rail, a mux or the reset line.

#include <stdio.h>
#include <string.h>

#include "py/mphal.h"
#include "py/mperrno.h"
#include "py/objstr.h"
#include "py/runtime.h"

#include "board_config.h"
#include "hand_ctrl.h"
#include "swd_uart_mode.h"

/* ---- shared argument handling ----------------------------------------- */

static int hand_name_arg(mp_obj_t arg, int (*lookup)(const char *, size_t)) {
    if (!mp_obj_is_str(arg)) {
        return HAND_NAME_UNKNOWN;
    }
    size_t len;
    const char *name = mp_obj_str_get_data(arg, &len);
    return lookup(name, len);
}

typedef const char *(*hand_name_fn_t)(int ctx, int index);

static const char *hand_rail_name_at(int ctx, int index) {
    (void)ctx;
    return hand_rail_name(index);
}

static const char *hand_mux_name_at(int ctx, int index) {
    (void)ctx;
    return hand_mux_name(index);
}

static const char *hand_mux_state_name_at(int ctx, int index) {
    return hand_mux_state_option(ctx, index);
}

static mp_obj_t hand_names_tuple(int ctx, int count, hand_name_fn_t name_of) {
    mp_obj_tuple_t *tuple = MP_OBJ_TO_PTR(mp_obj_new_tuple((size_t)count, NULL));
    for (int i = 0; i < count; ++i) {
        const char *name = name_of(ctx, i);
        tuple->items[i] = mp_obj_new_str(name, strlen(name));
    }
    return MP_OBJ_FROM_PTR(tuple);
}

static void hand_raise_unknown_name(int ctx, int count, hand_name_fn_t name_of,
                                    const char *resource) {
    char msg[192];
    if (count == 0) {
        snprintf(msg, sizeof(msg), "no %s on this board", resource);
    } else {
        size_t pos = (size_t)snprintf(msg, sizeof(msg), "expected one of ");
        int written = 0;
        bool truncated = false;
        for (int i = 0; i < count; ++i) {
            const char *name = name_of(ctx, i);
            const size_t sep = written == 0 ? 0U : 2U;
            if (pos + strlen(name) + sep > sizeof(msg) - sizeof(", ...")) {
                truncated = true;
                break;
            }
            if (sep != 0U) {
                msg[pos] = ',';
                msg[pos + 1U] = ' ';
            }
            memcpy(msg + pos + sep, name, strlen(name));
            pos += sep + strlen(name);
            ++written;
        }
        msg[pos] = '\0';
        if (truncated) {
            strcat(msg, written == 0 ? "..." : ", ...");
        }
    }
    mp_raise_msg_varg(&mp_type_ValueError, MP_ERROR_TEXT("%s"), msg);
}

/* ---- power rail switch ------------------------------------------------- */

typedef struct _hand_rail_obj_t {
    mp_obj_base_t base;
    uint8_t rail;
} hand_rail_obj_t;

static void hand_rail_print(const mp_print_t *print, mp_obj_t self_in, mp_print_kind_t kind) {
    hand_rail_obj_t *self = MP_OBJ_TO_PTR(self_in);
    mp_printf(print, "rail('%s')", hand_rail_name(self->rail));
}

static mp_obj_t hand_rail_on_fn(mp_obj_t self_in) {
    hand_rail_obj_t *self = MP_OBJ_TO_PTR(self_in);
    hand_rail_set(self->rail, true);
    return mp_const_none;
}
static MP_DEFINE_CONST_FUN_OBJ_1(hand_rail_on_obj, hand_rail_on_fn);

static mp_obj_t hand_rail_off_fn(mp_obj_t self_in) {
    hand_rail_obj_t *self = MP_OBJ_TO_PTR(self_in);
    hand_rail_set(self->rail, false);
    return mp_const_none;
}
static MP_DEFINE_CONST_FUN_OBJ_1(hand_rail_off_obj, hand_rail_off_fn);

static mp_obj_t hand_rail_state_fn(mp_obj_t self_in) {
    hand_rail_obj_t *self = MP_OBJ_TO_PTR(self_in);
    return mp_obj_new_bool(hand_rail_state(self->rail));
}
static MP_DEFINE_CONST_FUN_OBJ_1(hand_rail_state_obj, hand_rail_state_fn);

static const mp_rom_map_elem_t hand_rail_locals_table[] = {
    {MP_ROM_QSTR(MP_QSTR_on), MP_ROM_PTR(&hand_rail_on_obj)},
    {MP_ROM_QSTR(MP_QSTR_off), MP_ROM_PTR(&hand_rail_off_obj)},
    {MP_ROM_QSTR(MP_QSTR_state), MP_ROM_PTR(&hand_rail_state_obj)},
};
static MP_DEFINE_CONST_DICT(hand_rail_locals, hand_rail_locals_table);

static MP_DEFINE_CONST_OBJ_TYPE(hand_rail_type, MP_QSTR_rail, MP_TYPE_FLAG_NONE, print,
                                hand_rail_print, locals_dict, &hand_rail_locals);

// One switch object per rail, created on first use and never on the heap.
static hand_rail_obj_t *hand_rail_obj(int rail) {
    static hand_rail_obj_t objs[(HAND_BOARD_RAIL_COUNT > 0U ? HAND_BOARD_RAIL_COUNT : 1U)];
    if (objs[rail].base.type == NULL) {
        objs[rail].base.type = &hand_rail_type;
        objs[rail].rail = (uint8_t)rail;
    }
    return &objs[rail];
}

/* ---- power ------------------------------------------------------------- */

static mp_obj_t hand_power_rail_fn(mp_obj_t self_in, mp_obj_t name_arg) {
    (void)self_in;
    int rail = hand_name_arg(name_arg, hand_rail_lookup);
    if (rail == HAND_NAME_UNKNOWN) {
        hand_raise_unknown_name(0, hand_rail_count(), hand_rail_name_at, "rails");
    }
    return MP_OBJ_FROM_PTR(hand_rail_obj(rail));
}
static MP_DEFINE_CONST_FUN_OBJ_2(hand_power_rail_obj, hand_power_rail_fn);

static mp_obj_t hand_power_names_fn(mp_obj_t self_in) {
    (void)self_in;
    return hand_names_tuple(0, hand_rail_count(), hand_rail_name_at);
}
static MP_DEFINE_CONST_FUN_OBJ_1(hand_power_names_obj, hand_power_names_fn);

static mp_obj_t hand_power_all_off_fn(mp_obj_t self_in) {
    (void)self_in;
    hand_rail_all_off();
    return mp_const_none;
}
static MP_DEFINE_CONST_FUN_OBJ_1(hand_power_all_off_obj, hand_power_all_off_fn);

static void hand_power_print(const mp_print_t *print, mp_obj_t self_in, mp_print_kind_t kind) {
    (void)self_in;
    mp_printf(print, "power");
}

static const mp_rom_map_elem_t hand_power_locals_table[] = {
    {MP_ROM_QSTR(MP_QSTR_rail), MP_ROM_PTR(&hand_power_rail_obj)},
    {MP_ROM_QSTR(MP_QSTR_names), MP_ROM_PTR(&hand_power_names_obj)},
    {MP_ROM_QSTR(MP_QSTR_all_off), MP_ROM_PTR(&hand_power_all_off_obj)},
};
static MP_DEFINE_CONST_DICT(hand_power_locals, hand_power_locals_table);

static MP_DEFINE_CONST_OBJ_TYPE(hand_power_type, MP_QSTR_power, MP_TYPE_FLAG_NONE, print,
                                hand_power_print, locals_dict, &hand_power_locals);

static mp_obj_base_t hand_power_singleton = {&hand_power_type};

/* ---- debug (debug line function) --------------------------------------- */

/*
 * hand.debug.select(): the request is served by the DAP worker on core 0, so
 * this waits for the matching reply. It returns only once the function is in
 * effect -- the port is attached and programmed, and the word naming it is
 * committed -- so OK means the next state() already reports it. EBUSY comes
 * back when an SWD host holds the connection, even for a selection that names
 * the function already in effect. If core 0 has not served the request within
 * HAND_MODE_WAIT_MS the call raises ETIMEDOUT and the request stays published
 * (design D2): it may still be served, and state() is then the answer. The
 * wait polls the VM, so Ctrl-C stays reachable; an interrupt unwinds out of
 * mp_hal_delay_ms() and cannot cancel the served request.
 */
static void hand_debug_select_wait(uint32_t request_seq) {
    mp_uint_t const deadline = mp_hal_ticks_ms() + HAND_MODE_WAIT_MS;
    for (;;) {
        // The bound is checked first: a reply the worker publishes only after
        // the second has passed is a late grant, and the spec says the call has
        // already raised ETIMEDOUT by then. The request is not withdrawn, so
        // state() is the answer to what happened.
        if ((mp_int_t)(mp_hal_ticks_ms() - deadline) >= 0) {
            mp_raise_OSError(MP_ETIMEDOUT);
        }
        int status;
        if (hand_mode_reply(request_seq, &status)) {
            if (status == HAND_MODE_REPLY_OK) {
                return;
            }
            if (status == HAND_MODE_REPLY_BUSY) {
                mp_raise_OSError(MP_EBUSY);
            }
            // Only reachable if a corrupt request value was published.
            mp_raise_msg(&mp_type_ValueError, MP_ERROR_TEXT("debug line select failed"));
        }
        mp_hal_delay_ms(1);
    }
}

static mp_obj_t hand_debug_select_fn(mp_obj_t self_in, mp_obj_t state_arg) {
    (void)self_in;
    // A non-str argument is "unknown", like every other name argument here.
    int const function = hand_name_arg(state_arg, hand_mode_lookup);
    if (function == HAND_FUNC_NONE) {
        mp_raise_msg(&mp_type_ValueError, MP_ERROR_TEXT("expected 'swd' or 'uart'"));
    }
    // Every request goes to the executor, including one for the function
    // already in effect: the session state decides BUSY, and an unanswered
    // request must time out (spec "Selection completes or raises"). The
    // executor answers OK without touching the hardware when it is already in
    // effect.
    hand_debug_select_wait(hand_mode_request(function));
    return mp_const_none;
}
static MP_DEFINE_CONST_FUN_OBJ_2(hand_debug_select_obj, hand_debug_select_fn);

static mp_obj_t hand_debug_state_fn(mp_obj_t self_in) {
    (void)self_in;
    // Read-only: the function word is written by the executor only.
    return MP_OBJ_NEW_QSTR(hand_mode_state() == HAND_FUNC_UART ? MP_QSTR_uart : MP_QSTR_swd);
}
static MP_DEFINE_CONST_FUN_OBJ_1(hand_debug_state_obj, hand_debug_state_fn);

static void hand_debug_print(const mp_print_t *print, mp_obj_t self_in, mp_print_kind_t kind) {
    (void)self_in;
    mp_printf(print, "debug");
}

static const mp_rom_map_elem_t hand_debug_locals_table[] = {
    // The DUT debug lines' function (spec micropython-hand "Debug line
    // function select").
    {MP_ROM_QSTR(MP_QSTR_select), MP_ROM_PTR(&hand_debug_select_obj)},
    {MP_ROM_QSTR(MP_QSTR_state), MP_ROM_PTR(&hand_debug_state_obj)},
};
static MP_DEFINE_CONST_DICT(hand_debug_locals, hand_debug_locals_table);

static MP_DEFINE_CONST_OBJ_TYPE(hand_debug_type, MP_QSTR_debug, MP_TYPE_FLAG_NONE, print,
                                hand_debug_print, locals_dict, &hand_debug_locals);

static mp_obj_base_t hand_debug_singleton = {&hand_debug_type};

/* ---- mux --------------------------------------------------------------- */

typedef struct _hand_mux_obj_t {
    mp_obj_base_t base;
    uint8_t mux;
} hand_mux_obj_t;

static void hand_mux_print(const mp_print_t *print, mp_obj_t self_in, mp_print_kind_t kind) {
    hand_mux_obj_t *self = MP_OBJ_TO_PTR(self_in);
    mp_printf(print, "mux('%s')", hand_mux_name(self->mux));
}

static mp_obj_t hand_mux_select_fn(mp_obj_t self_in, mp_obj_t state_arg) {
    hand_mux_obj_t *self = MP_OBJ_TO_PTR(self_in);
    int state = HAND_NAME_UNKNOWN;
    if (mp_obj_is_str(state_arg)) {
        size_t len;
        const char *name = mp_obj_str_get_data(state_arg, &len);
        state = hand_mux_lookup_state(self->mux, name, len);
    }
    if (state == HAND_NAME_UNKNOWN) {
        hand_raise_unknown_name(self->mux, hand_mux_state_count(self->mux), hand_mux_state_name_at,
                                "mux states");
    }
    (void)hand_mux_select(self->mux, state);
    return mp_const_none;
}
static MP_DEFINE_CONST_FUN_OBJ_2(hand_mux_select_obj, hand_mux_select_fn);

static mp_obj_t hand_mux_state_fn(mp_obj_t self_in) {
    hand_mux_obj_t *self = MP_OBJ_TO_PTR(self_in);
    const char *state = hand_mux_state_name(self->mux);
    return mp_obj_new_str(state, strlen(state));
}
static MP_DEFINE_CONST_FUN_OBJ_1(hand_mux_state_obj, hand_mux_state_fn);

static mp_obj_t hand_mux_states_fn(mp_obj_t self_in) {
    hand_mux_obj_t *self = MP_OBJ_TO_PTR(self_in);
    return hand_names_tuple(self->mux, hand_mux_state_count(self->mux), hand_mux_state_name_at);
}
static MP_DEFINE_CONST_FUN_OBJ_1(hand_mux_states_obj, hand_mux_states_fn);

static const mp_rom_map_elem_t hand_mux_locals_table[] = {
    {MP_ROM_QSTR(MP_QSTR_select), MP_ROM_PTR(&hand_mux_select_obj)},
    {MP_ROM_QSTR(MP_QSTR_state), MP_ROM_PTR(&hand_mux_state_obj)},
    {MP_ROM_QSTR(MP_QSTR_states), MP_ROM_PTR(&hand_mux_states_obj)},
};
static MP_DEFINE_CONST_DICT(hand_mux_locals, hand_mux_locals_table);

static MP_DEFINE_CONST_OBJ_TYPE(hand_mux_type, MP_QSTR_mux, MP_TYPE_FLAG_NONE, print,
                                hand_mux_print, locals_dict, &hand_mux_locals);

// One handle per mux, created on first use and never on the heap.
static hand_mux_obj_t *hand_mux_handle(int mux) {
    static hand_mux_obj_t objs[(HAND_BOARD_MUX_COUNT > 0U ? HAND_BOARD_MUX_COUNT : 1U)];
    if (objs[mux].base.type == NULL) {
        objs[mux].base.type = &hand_mux_type;
        objs[mux].mux = (uint8_t)mux;
    }
    return &objs[mux];
}

static mp_obj_t hand_mux_ns_call(mp_obj_t self_in, size_t n_args, size_t n_kw,
                                 const mp_obj_t *args) {
    (void)self_in;
    mp_arg_check_num(n_args, n_kw, 1, 1, false);
    int mux = hand_name_arg(args[0], hand_mux_lookup_by_name);
    if (mux == HAND_NAME_UNKNOWN) {
        hand_raise_unknown_name(0, hand_mux_count(), hand_mux_name_at, "muxes");
    }
    return MP_OBJ_FROM_PTR(hand_mux_handle(mux));
}

static mp_obj_t hand_mux_ns_names_fn(mp_obj_t self_in) {
    (void)self_in;
    return hand_names_tuple(0, hand_mux_count(), hand_mux_name_at);
}
static MP_DEFINE_CONST_FUN_OBJ_1(hand_mux_ns_names_obj, hand_mux_ns_names_fn);

static const mp_rom_map_elem_t hand_mux_ns_locals_table[] = {
    {MP_ROM_QSTR(MP_QSTR_names), MP_ROM_PTR(&hand_mux_ns_names_obj)},
};
static MP_DEFINE_CONST_DICT(hand_mux_ns_locals, hand_mux_ns_locals_table);

static MP_DEFINE_CONST_OBJ_TYPE(hand_mux_ns_type, MP_QSTR_mux, MP_TYPE_FLAG_NONE, call,
                                hand_mux_ns_call, locals_dict, &hand_mux_ns_locals);

static mp_obj_base_t hand_mux_ns_singleton = {&hand_mux_ns_type};

/* ---- module ----------------------------------------------------------- */

static const MP_DEFINE_STR_OBJ(hand_board_str_obj, HAND_BOARD_ID);

static const mp_rom_map_elem_t hand_module_globals_table[] = {
    {MP_ROM_QSTR(MP_QSTR___name__), MP_ROM_QSTR(MP_QSTR_hand)},
    {MP_ROM_QSTR(MP_QSTR_board), MP_ROM_PTR(&hand_board_str_obj)},
    {MP_ROM_QSTR(MP_QSTR_power), MP_ROM_PTR(&hand_power_singleton)},
    {MP_ROM_QSTR(MP_QSTR_mux), MP_ROM_PTR(&hand_mux_ns_singleton)},
    {MP_ROM_QSTR(MP_QSTR_debug), MP_ROM_PTR(&hand_debug_singleton)},
};
static MP_DEFINE_CONST_DICT(hand_module_globals, hand_module_globals_table);

const mp_obj_module_t mp_module_hand = {
    .base = {&mp_type_module},
    .globals = (mp_obj_dict_t *)&hand_module_globals,
};

MP_REGISTER_MODULE(MP_QSTR_hand, mp_module_hand);
