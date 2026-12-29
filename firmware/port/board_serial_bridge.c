/*
 * Copyright (C) 2026 Xiaomi Corporation
 *
 * SPDX-License-Identifier: Apache-2.0
 */

#include "board_serial_bridge.h"

#include "hand_board.h"
#include "hand_usb_itf.h"
#include "swd_uart_hw.h"

static const hand_uart_coding_t default_coding = {
    .bit_rate = 115200U,
    .stop_bits = 0U,
    .parity = 0U,
    .data_bits = 8U,
};

static hand_uart_hw_port_t serial_port;
static hand_uart_coding_t coding;
static bool serial_present;
static bool port_open;

void hand_board_serial_boot(void) {
    serial_present = false;
    port_open = false;
    coding = default_coding;
    for (size_t i = 0U; i < hand_channel_count; ++i) {
        const hand_channel_desc_t *ch = &hand_channels[i];
        if (ch->endpoint.type == HAND_ENDPOINT_USB && ch->endpoint.device == HAND_DEVICE_BOARD &&
            ch->endpoint.interface == HAND_USB_ITF_SERIAL) {
            serial_port = (hand_uart_hw_port_t){
                .index = ch->uart_index,
                .tx = ch->tx_pin,
                .rx = ch->rx_pin,
                .aux = ch->uart_aux != 0U,
            };
            hand_uart_hw_enable(&serial_port, coding.bit_rate, coding.data_bits, coding.parity,
                                coding.stop_bits);
            hand_uart_hw_attach(&serial_port);
            serial_present = true;
            return;
        }
    }
}

void hand_board_serial_coding(const hand_uart_coding_t *next) {
    if (!serial_present || !hand_uart_coding_valid(next)) {
        return;
    }
    coding = *next;
    hand_uart_hw_apply(&serial_port, coding.bit_rate, coding.data_bits, coding.parity,
                       coding.stop_bits);
}

bool hand_board_serial_pump(const hand_uart_host_t *host) {
    if (host == NULL || !serial_present) {
        return false;
    }
    bool work = false;
    bool const open = host->host_open();

    if (open && !port_open) {
        for (unsigned i = 0U; i < HAND_UART_SERVICE_ROUND_CHUNKS; ++i) {
            uint8_t discard[HAND_UART_SERVICE_CHUNK];
            if (hand_uart_hw_rx_read(&serial_port, discard, sizeof(discard)) == 0U) {
                break;
            }
            work = true;
        }
    }
    port_open = open;

    for (unsigned i = 0U; i < HAND_UART_SERVICE_ROUND_CHUNKS; ++i) {
        uint8_t chunk[HAND_UART_SERVICE_CHUNK];
        uint32_t room = sizeof(chunk);
        if (open) {
            uint32_t const space = host->host_tx_space();
            if (space == 0U) {
                break;
            }
            if (space < room) {
                room = space;
            }
        }
        uint32_t const n = hand_uart_hw_rx_read(&serial_port, chunk, room);
        if (n == 0U) {
            break;
        }
        work = true;
        if (open) {
            (void)host->host_tx_write(chunk, n);
        }
    }

    uint32_t budget = HAND_UART_SERVICE_ROUND_CHUNKS * HAND_UART_SERVICE_CHUNK;
    while (budget-- != 0U && hand_uart_hw_tx_ready(&serial_port)) {
        uint8_t byte;
        if (host->host_rx_take(&byte, 1U) == 0U) {
            break;
        }
        hand_uart_hw_tx_put(&serial_port, byte);
        work = true;
    }
    return work;
}
