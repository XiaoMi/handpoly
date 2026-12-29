/*
 * Copyright (C) 2026 Xiaomi Corporation
 *
 * SPDX-License-Identifier: Apache-2.0
 */

#include <assert.h>
#include <stddef.h>

#include "board_config.h"
#include "hand_board.h"
#include "hand_usb_itf.h"
#include "hardware/uart.h"

#define HAND_BOARD_ARRAY_SIZE(a) (sizeof(a) / sizeof((a)[0]))

static const hand_rail_desc_t hand_rails[] = {
    {.name = "1v8", .pin = 0U, .has_pin = true, .active_high = true},
    {.name = "3v3", .pin = 1U, .has_pin = true, .active_high = true},
    {.name = "5v", .pin = 2U, .has_pin = true, .active_high = true},
    {.name = "12v", .pin = 3U, .has_pin = true, .active_high = true},
    {.name = "dc1", .pin = 4U, .has_pin = true, .active_high = true},
    {.name = "dc2", .pin = 5U, .has_pin = true, .active_high = true},
    {.name = "dc3", .pin = 6U, .has_pin = true, .active_high = true},
};

static const hand_mux_state_t hand_uart_mux_states[] = {
    {.name = "host", .levels = 0x01u},
    {.name = "external", .levels = 0x02u},
};

static const hand_mux_state_t hand_usb_mux_states[] = {
    {.name = "host", .levels = 0x00u},
    {.name = "external", .levels = 0x01u},
};

static const hand_mux_desc_t hand_muxes[] = {
    {.name = "uart1",
     .pin_count = 2U,
     .pins = {8U, 9U},
     .state_count = 2U,
     .default_state = 0U,
     .states = hand_uart_mux_states},
    {.name = "uart2",
     .pin_count = 2U,
     .pins = {10U, 11U},
     .state_count = 2U,
     .default_state = 0U,
     .states = hand_uart_mux_states},
    {.name = "usb",
     .pin_count = 1U,
     .pins = {7U},
     .state_count = 2U,
     .default_state = 0U,
     .states = hand_usb_mux_states},
};

static const uint8_t hand_reserved_pins[] = {
    HAND_BOARD_SWCLK_PIN,
    HAND_BOARD_SWDIO_PIN,
    18U,
    19U,
};

static_assert(HAND_BOARD_ARRAY_SIZE(hand_rails) == HAND_BOARD_RAIL_COUNT,
              "hand_rails[] must match HAND_BOARD_RAIL_COUNT from board_config.h");
static_assert(HAND_BOARD_ARRAY_SIZE(hand_muxes) == HAND_BOARD_MUX_COUNT,
              "hand_muxes[] must match HAND_BOARD_MUX_COUNT from board_config.h");
static_assert(HAND_BOARD_ARRAY_SIZE(hand_reserved_pins) == 4U,
              "hand_rp2354b reserves four debug-header pins");

#define HAND_CARRIER_VID (0x1A86U)
#define HAND_CARRIER_PID (0x55D5U)

static_assert(HAND_CARRIER_VID != 0U && HAND_CARRIER_PID != 0U &&
                  (HAND_CARRIER_VID != HAND_USB_VID || HAND_CARRIER_PID != HAND_USB_PID),
              "the CH344 carrier ids must be non-zero and must not impersonate the board");
static_assert(HAND_USB_ITF_UART != HAND_USB_ITF_CDC_CTL &&
                  HAND_USB_ITF_UART != (HAND_USB_ITF_CDC_CTL + 1U) &&
                  HAND_USB_ITF_UART != HAND_USB_ITF_RESET &&
                  HAND_USB_ITF_UART != HAND_USB_ITF_DAP,
              "swd:0's interface must not collide with another USB function");
static_assert(sizeof(HAND_BOARD_MODEL) > 1U && sizeof(HAND_BOARD_MODEL) == sizeof(HAND_BOARD_ID) &&
                  __builtin_strcmp(HAND_BOARD_MODEL, HAND_BOARD_ID) == 0,
              "HAND_BOARD_MODEL must equal HAND_BOARD_ID");

#if HAND_BOARD_DUT_UART_INDEX == 0U
#define HAND_DUT_UART uart0
#elif HAND_BOARD_DUT_UART_INDEX == 1U
#define HAND_DUT_UART uart1
#else
#error "HAND_BOARD_DUT_UART_INDEX must be 0 or 1"
#endif

const hand_channel_desc_t hand_channels[] = {
    {.channel = "repl:0",
     .transport = HAND_TRANSPORT_UART,
     .endpoint = {.type = HAND_ENDPOINT_CONTROL, .stream = 0U},
     .peripheral = NULL,
     .stream_kind = HAND_STREAM_KIND_REPL},
    {.channel = "serial:0",
     .transport = HAND_TRANSPORT_UART,
     .endpoint = {.type = HAND_ENDPOINT_USB, .device = HAND_DEVICE_ATTACHED, .interface = 0U,
                  .vid = HAND_CARRIER_VID, .pid = HAND_CARRIER_PID, .serial = NULL},
     .peripheral = NULL},
    {.channel = "serial:1",
     .transport = HAND_TRANSPORT_UART,
     .endpoint = {.type = HAND_ENDPOINT_USB, .device = HAND_DEVICE_ATTACHED, .interface = 2U,
                  .vid = HAND_CARRIER_VID, .pid = HAND_CARRIER_PID, .serial = NULL},
     .peripheral = NULL},
    {.channel = "serial:2",
     .transport = HAND_TRANSPORT_UART,
     .endpoint = {.type = HAND_ENDPOINT_USB, .device = HAND_DEVICE_ATTACHED, .interface = 4U,
                  .vid = HAND_CARRIER_VID, .pid = HAND_CARRIER_PID, .serial = NULL},
     .peripheral = NULL},
    {.channel = "serial:3",
     .transport = HAND_TRANSPORT_UART,
     .endpoint = {.type = HAND_ENDPOINT_USB, .device = HAND_DEVICE_ATTACHED, .interface = 6U,
                  .vid = HAND_CARRIER_VID, .pid = HAND_CARRIER_PID, .serial = NULL},
     .peripheral = NULL},
    {.channel = "swd:0",
     .transport = HAND_TRANSPORT_UART,
     .endpoint = {.type = HAND_ENDPOINT_USB, .device = HAND_DEVICE_BOARD,
                  .interface = HAND_USB_ITF_UART, .vid = 0U, .pid = 0U, .serial = NULL},
     .peripheral = HAND_DUT_UART},
};
const size_t hand_channel_count = HAND_BOARD_ARRAY_SIZE(hand_channels);

const hand_board_desc_t hand_board = {
    .board_id = HAND_BOARD_ID,
    .gpio_count = HAND_BOARD_GPIO_COUNT,
    .rails = hand_rails,
    .rail_count = HAND_BOARD_RAIL_COUNT,
    .muxes = hand_muxes,
    .mux_count = HAND_BOARD_MUX_COUNT,
    .reserved_pins = hand_reserved_pins,
    .reserved_pin_count = HAND_BOARD_ARRAY_SIZE(hand_reserved_pins),
};
