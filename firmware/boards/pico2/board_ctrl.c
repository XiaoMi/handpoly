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

static const uint8_t hand_reserved_pins[] = {
    HAND_BOARD_SWCLK_PIN, HAND_BOARD_SWDIO_PIN, 4U, 5U, 23U, 24U, 25U, 29U,
};

static_assert(HAND_BOARD_RAIL_COUNT == 0U, "pico2 declares no rails");
static_assert(HAND_BOARD_MUX_COUNT == 0U, "pico2 declares no muxes");
static_assert(HAND_BOARD_ARRAY_SIZE(hand_reserved_pins) == 8U, "pico2 reserves eight pins");
static_assert(HAND_BOARD_DUT_UART_INDEX == 0U, "pico2's DUT UART uses instance 0");

static_assert(HAND_USB_ITF_UART != HAND_USB_ITF_CDC_CTL &&
                  HAND_USB_ITF_UART != (HAND_USB_ITF_CDC_CTL + 1U) &&
                  HAND_USB_ITF_UART != HAND_USB_ITF_RESET &&
                  HAND_USB_ITF_UART != HAND_USB_ITF_DAP && HAND_USB_ITF_UART != HAND_USB_ITF_SERIAL,
              "swd:0's interface must not collide with another USB function");
_Static_assert(HAND_USB_ITF_SERIAL != HAND_USB_ITF_CDC_CTL &&
                   HAND_USB_ITF_SERIAL != (HAND_USB_ITF_CDC_CTL + 1U) &&
                   HAND_USB_ITF_SERIAL != HAND_USB_ITF_RESET &&
                   HAND_USB_ITF_SERIAL != HAND_USB_ITF_DAP &&
                   HAND_USB_ITF_SERIAL != HAND_USB_ITF_UART,
               "serial:0's interface must not collide with another USB function");
_Static_assert(HAND_BOARD_DUT_UART_INDEX != 1U,
               "serial:0 and swd:0 must use different UART instances");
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
     .endpoint = {.type = HAND_ENDPOINT_USB,
                  .device = HAND_DEVICE_BOARD,
                  .interface = HAND_USB_ITF_SERIAL,
                  .vid = 0U,
                  .pid = 0U,
                  .serial = NULL},
     .peripheral = uart1,
     .uart_index = 1U,
     .tx_pin = 4U,
     .rx_pin = 5U,
     .uart_aux = 0U},
    {.channel = "swd:0",
     .transport = HAND_TRANSPORT_UART,
     .endpoint = {.type = HAND_ENDPOINT_USB,
                  .device = HAND_DEVICE_BOARD,
                  .interface = HAND_USB_ITF_UART,
                  .vid = 0U,
                  .pid = 0U,
                  .serial = NULL},
     .peripheral = HAND_DUT_UART,
     .uart_index = HAND_BOARD_DUT_UART_INDEX,
     .tx_pin = HAND_BOARD_DUT_UART_TX_PIN,
     .rx_pin = HAND_BOARD_DUT_UART_RX_PIN,
     .uart_aux = HAND_BOARD_DUT_UART_USE_AUX},
};
const size_t hand_channel_count = HAND_BOARD_ARRAY_SIZE(hand_channels);

const hand_board_desc_t hand_board = {
    .board_id = HAND_BOARD_ID,
    .gpio_count = HAND_BOARD_GPIO_COUNT,
    .rails = NULL,
    .rail_count = HAND_BOARD_RAIL_COUNT,
    .muxes = NULL,
    .mux_count = HAND_BOARD_MUX_COUNT,
    .reserved_pins = hand_reserved_pins,
    .reserved_pin_count = HAND_BOARD_ARRAY_SIZE(hand_reserved_pins),
};
