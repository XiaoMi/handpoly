/*
 * This file is part of the MicroPython project, http://micropython.org/
 *
 * The MIT License (MIT)
 *
 * Copyright (c) 2016-2021 Damien P. George
 *
 * Permission is hereby granted, free of charge, to any person obtaining a copy
 * of this software and associated documentation files (the "Software"), to deal
 * in the Software without restriction, including without limitation the rights
 * to use, copy, modify, merge, publish, distribute, sublicense, and/or sell
 * copies of the Software, and to permit persons to whom the Software is
 * furnished to do so, subject to the following conditions:
 *
 * The above copyright notice and this permission notice shall be included in
 * all copies or substantial portions of the Software.
 *
 * THE SOFTWARE IS PROVIDED "AS IS", WITHOUT WARRANTY OF ANY KIND, EXPRESS OR
 * IMPLIED, INCLUDING BUT NOT LIMITED TO THE WARRANTIES OF MERCHANTABILITY,
 * FITNESS FOR A PARTICULAR PURPOSE AND NONINFRINGEMENT. IN NO EVENT SHALL THE
 * AUTHORS OR COPYRIGHT HOLDERS BE LIABLE FOR ANY CLAIM, DAMAGES OR OTHER
 * LIABILITY, WHETHER IN AN ACTION OF CONTRACT, TORT OR OTHERWISE, ARISING FROM,
 * OUT OF OR IN CONNECTION WITH THE SOFTWARE OR THE USE OR OTHER DEALINGS IN
 * THE SOFTWARE.
 */

#include "py/runtime.h"

#include "hand_ctrl.h"

#ifndef NO_QSTR
#include "hardware/gpio.h"
#endif

extern const mp_obj_type_t machine_pin_type;

#define MACHINE_PIN_MODE_IN (0)
#define MACHINE_PIN_MODE_OUT (1)
#define MACHINE_PIN_PULL_NONE (0)
#define MACHINE_PIN_PULL_UP (1)
#define MACHINE_PIN_PULL_DOWN (2)

typedef struct _machine_pin_obj_t {
    mp_obj_base_t base;
    uint8_t id;
    bool is_output;
    uint8_t pull;
} machine_pin_obj_t;

enum { ARG_mode, ARG_pull, ARG_value };

static void machine_pin_apply(machine_pin_obj_t *self, mp_arg_val_t *args) {
    if (args[ARG_mode].u_obj != mp_const_none) {
        mp_int_t mode = mp_obj_get_int(args[ARG_mode].u_obj);
        self->is_output = (mode == MACHINE_PIN_MODE_OUT);
        if (self->is_output && args[ARG_value].u_obj != mp_const_none) {
            gpio_put(self->id, mp_obj_is_true(args[ARG_value].u_obj));
        }
        gpio_set_function(self->id, GPIO_FUNC_SIO);
        gpio_set_dir(self->id, self->is_output);
    } else if (args[ARG_value].u_obj != mp_const_none) {
        gpio_put(self->id, mp_obj_is_true(args[ARG_value].u_obj));
    }

    if (args[ARG_pull].u_obj != mp_const_none) {
        mp_int_t pull = mp_obj_get_int(args[ARG_pull].u_obj);
        self->pull = pull;
        gpio_set_pulls(self->id, pull & MACHINE_PIN_PULL_UP, pull & MACHINE_PIN_PULL_DOWN);
    }
}

static void machine_pin_configure(machine_pin_obj_t *self, size_t n_args, const mp_obj_t *pos_args,
                                  mp_map_t *kw_args) {
    static const mp_arg_t allowed_args[] = {
        {MP_QSTR_mode, MP_ARG_OBJ, {.u_rom_obj = MP_ROM_NONE}},
        {MP_QSTR_pull, MP_ARG_OBJ, {.u_rom_obj = MP_ROM_NONE}},
        {MP_QSTR_value, MP_ARG_OBJ, {.u_rom_obj = MP_ROM_NONE}},
    };
    mp_arg_val_t args[MP_ARRAY_SIZE(allowed_args)];
    mp_arg_parse_all(n_args, pos_args, kw_args, MP_ARRAY_SIZE(allowed_args), allowed_args, args);
    machine_pin_apply(self, args);
}

static void machine_pin_print(const mp_print_t *print, mp_obj_t self_in, mp_print_kind_t kind) {
    machine_pin_obj_t *self = MP_OBJ_TO_PTR(self_in);
    mp_printf(print, "Pin(%u, mode=%q", self->id, self->is_output ? MP_QSTR_OUT : MP_QSTR_IN);
    if (self->pull & MACHINE_PIN_PULL_UP) {
        mp_printf(print, ", pull=%q", MP_QSTR_PULL_UP);
    } else if (self->pull & MACHINE_PIN_PULL_DOWN) {
        mp_printf(print, ", pull=%q", MP_QSTR_PULL_DOWN);
    }
    mp_printf(print, ")");
}

static mp_obj_t machine_pin_make_new(const mp_obj_type_t *type, size_t n_args, size_t n_kw,
                                     const mp_obj_t *args) {
    mp_int_t id = 0;
    if (n_args >= 1) {
        id = mp_obj_get_int(args[0]);
        hand_pin_id_status_t status = hand_pin_id_status(id);
        if (status == HAND_PIN_ID_RESERVED) {
            mp_raise_msg_varg(&mp_type_ValueError,
                              MP_ERROR_TEXT("Pin(%d) is reserved by the board"), (int)id);
        }
        if (status == HAND_PIN_ID_NONEXISTENT) {
            mp_raise_msg_varg(&mp_type_ValueError,
                              MP_ERROR_TEXT("Pin(%d) is not a GPIO on this board"), (int)id);
        }
    }
    mp_arg_check_num(n_args, n_kw, 1, 4, true);

    machine_pin_obj_t *self = m_new_obj(machine_pin_obj_t);
    self->base.type = &machine_pin_type;
    self->id = (uint8_t)id;
    self->is_output = false;
    self->pull = MACHINE_PIN_PULL_NONE;

    gpio_init(self->id);

    static const mp_arg_t allowed_args[] = {
        {MP_QSTR_mode, MP_ARG_OBJ, {.u_rom_obj = MP_ROM_INT(MACHINE_PIN_MODE_IN)}},
        {MP_QSTR_pull, MP_ARG_OBJ, {.u_rom_obj = MP_ROM_INT(MACHINE_PIN_PULL_NONE)}},
        {MP_QSTR_value, MP_ARG_OBJ, {.u_rom_obj = MP_ROM_INT(0)}},
    };
    mp_arg_val_t parsed_args[MP_ARRAY_SIZE(allowed_args)];
    mp_map_t kw_args;
    mp_map_init_fixed_table(&kw_args, n_kw, args + n_args);
    mp_arg_parse_all(n_args - 1, args + 1, &kw_args, MP_ARRAY_SIZE(allowed_args), allowed_args,
                     parsed_args);
    machine_pin_apply(self, parsed_args);
    return MP_OBJ_FROM_PTR(self);
}

static mp_obj_t machine_pin_init(size_t n_args, const mp_obj_t *args, mp_map_t *kw_args) {
    machine_pin_obj_t *self = MP_OBJ_TO_PTR(args[0]);
    machine_pin_configure(self, n_args - 1, args + 1, kw_args);
    return mp_const_none;
}
static MP_DEFINE_CONST_FUN_OBJ_KW(machine_pin_init_obj, 1, machine_pin_init);

static mp_obj_t machine_pin_value(size_t n_args, const mp_obj_t *args) {
    machine_pin_obj_t *self = MP_OBJ_TO_PTR(args[0]);
    if (n_args == 1) {
        return MP_OBJ_NEW_SMALL_INT(gpio_get(self->id));
    }
    gpio_put(self->id, mp_obj_is_true(args[1]));
    return mp_const_none;
}
static MP_DEFINE_CONST_FUN_OBJ_VAR_BETWEEN(machine_pin_value_obj, 1, 2, machine_pin_value);

static mp_obj_t machine_pin_on(mp_obj_t self_in) {
    machine_pin_obj_t *self = MP_OBJ_TO_PTR(self_in);
    gpio_put(self->id, 1);
    return mp_const_none;
}
static MP_DEFINE_CONST_FUN_OBJ_1(machine_pin_on_obj, machine_pin_on);

static mp_obj_t machine_pin_off(mp_obj_t self_in) {
    machine_pin_obj_t *self = MP_OBJ_TO_PTR(self_in);
    gpio_put(self->id, 0);
    return mp_const_none;
}
static MP_DEFINE_CONST_FUN_OBJ_1(machine_pin_off_obj, machine_pin_off);

static mp_obj_t machine_pin_toggle(mp_obj_t self_in) {
    machine_pin_obj_t *self = MP_OBJ_TO_PTR(self_in);
    gpio_put(self->id, !gpio_get_out_level(self->id));
    return mp_const_none;
}
static MP_DEFINE_CONST_FUN_OBJ_1(machine_pin_toggle_obj, machine_pin_toggle);

static const mp_rom_map_elem_t machine_pin_locals_dict_table[] = {
    {MP_ROM_QSTR(MP_QSTR_init), MP_ROM_PTR(&machine_pin_init_obj)},
    {MP_ROM_QSTR(MP_QSTR_value), MP_ROM_PTR(&machine_pin_value_obj)},
    {MP_ROM_QSTR(MP_QSTR_on), MP_ROM_PTR(&machine_pin_on_obj)},
    {MP_ROM_QSTR(MP_QSTR_off), MP_ROM_PTR(&machine_pin_off_obj)},
    {MP_ROM_QSTR(MP_QSTR_toggle), MP_ROM_PTR(&machine_pin_toggle_obj)},

    {MP_ROM_QSTR(MP_QSTR_IN), MP_ROM_INT(MACHINE_PIN_MODE_IN)},
    {MP_ROM_QSTR(MP_QSTR_OUT), MP_ROM_INT(MACHINE_PIN_MODE_OUT)},
    {MP_ROM_QSTR(MP_QSTR_PULL_NONE), MP_ROM_INT(MACHINE_PIN_PULL_NONE)},
    {MP_ROM_QSTR(MP_QSTR_PULL_UP), MP_ROM_INT(MACHINE_PIN_PULL_UP)},
    {MP_ROM_QSTR(MP_QSTR_PULL_DOWN), MP_ROM_INT(MACHINE_PIN_PULL_DOWN)},
};
static MP_DEFINE_CONST_DICT(machine_pin_locals_dict, machine_pin_locals_dict_table);

MP_DEFINE_CONST_OBJ_TYPE(machine_pin_type, MP_QSTR_Pin, MP_TYPE_FLAG_NONE, make_new,
                         machine_pin_make_new, print, machine_pin_print, locals_dict,
                         &machine_pin_locals_dict);
