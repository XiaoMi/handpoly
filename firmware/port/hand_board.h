/*
 * Copyright (C) 2026 Xiaomi Corporation
 *
 * SPDX-License-Identifier: Apache-2.0
 */

#pragma once

#include <stdbool.h>
#include <stdint.h>

#define HAND_MUX_MAX_PINS 4U

typedef void (*hand_rail_set_fn)(const void *priv, bool on);
typedef void (*hand_mux_apply_fn)(const void *priv, const uint8_t *pins, uint8_t pin_count,
                                  uint8_t state_index, uint8_t levels);

typedef struct {
    const char *name;
    uint8_t pin;
    bool has_pin;
    bool active_high;
    hand_rail_set_fn set;
    const void *priv;
} hand_rail_desc_t;

typedef struct {
    const char *name;
    uint8_t levels;
} hand_mux_state_t;

typedef struct {
    const char *name;
    uint8_t pin_count;
    uint8_t pins[HAND_MUX_MAX_PINS];
    uint8_t state_count;
    uint8_t default_state;
    const hand_mux_state_t *states;
    hand_mux_apply_fn apply;
    const void *priv;
} hand_mux_desc_t;

typedef struct {
    const char *board_id;
    uint8_t gpio_count;
    const hand_rail_desc_t *rails;
    uint8_t rail_count;
    const hand_mux_desc_t *muxes;
    uint8_t mux_count;
    const uint8_t *reserved_pins;
    uint8_t reserved_pin_count;
} hand_board_desc_t;

typedef enum {
    HAND_TRANSPORT_UART = 0,
} hand_transport_t;

typedef enum {
    HAND_ENDPOINT_USB = 0,
    HAND_ENDPOINT_CONTROL = 1,
} hand_endpoint_type_t;

typedef enum {
    HAND_DEVICE_BOARD = 0,
    HAND_DEVICE_ATTACHED = 1,
} hand_endpoint_device_t;

typedef struct {
    hand_endpoint_type_t type;
    hand_endpoint_device_t device;
    uint8_t interface;
    uint16_t vid;
    uint16_t pid;
    const char *serial;
    uint16_t stream;
} hand_endpoint_desc_t;

typedef enum {
    HAND_STREAM_KIND_UART = 0,
    HAND_STREAM_KIND_REPL = 1,
} hand_stream_kind_t;

typedef struct {
    const char *channel;
    hand_transport_t transport;
    hand_endpoint_desc_t endpoint;
    const void *peripheral;
    hand_stream_kind_t stream_kind;
    uint8_t uart_index;
    uint8_t tx_pin;
    uint8_t rx_pin;
    uint8_t uart_aux;
} hand_channel_desc_t;

extern const hand_channel_desc_t hand_channels[];
extern const size_t hand_channel_count;

extern const hand_board_desc_t hand_board;
