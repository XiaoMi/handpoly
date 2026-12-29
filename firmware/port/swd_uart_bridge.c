/*
 * Copyright (C) 2026 Xiaomi Corporation
 *
 * SPDX-License-Identifier: Apache-2.0
 */

#include "swd_uart_bridge.h"

#include "board_config.h"
#include "stream_buf.h"
#include "swd_uart_hw.h"
#include "swd_uart_mode.h"

static const hand_uart_hw_port_t dut_port = {
    .index = HAND_BOARD_DUT_UART_INDEX,
    .tx = HAND_BOARD_DUT_UART_TX_PIN,
    .rx = HAND_BOARD_DUT_UART_RX_PIN,
    .aux = HAND_BOARD_DUT_UART_USE_AUX != 0U,
};

// The PL011 divides its clock by 16 times the baud divisor, so the divisor
// must be at least one: above clock/16 no divisor is left.
static uint32_t uart_max_bit_rate(const hand_uart_hw_port_t *port) {
    return hand_uart_hw_clock_hz(port) / 16U;
}

static hand_uart_coding_t coding = {
    .bit_rate = 115200U,
    .stop_bits = 0U,
    .parity = 0U,
    .data_bits = 8U,
};

static volatile uint32_t coding_version;
static volatile uint32_t lent_version;
static volatile bool lent;
static bool port_open;

const hand_uart_coding_t *hand_uart_coding(void) { return &coding; }

bool hand_uart_coding_valid(const hand_uart_coding_t *coding) {
    if (coding == NULL) {
        return false;
    }
    if (coding->bit_rate == 0U) {
        return false;
    }
    if (coding->data_bits < 5U || coding->data_bits > 8U) {
        return false;
    }
    if (coding->stop_bits != 0U && coding->stop_bits != 2U) {
        return false;
    }
    if (coding->parity > 2U) {
        return false;
    }
    return true;
}

bool hand_uart_coding_accept(const hand_uart_coding_t *accepted) {
    if (!hand_uart_coding_valid(accepted)) {
        return false;
    }
    coding = *accepted;
    __atomic_add_fetch(&coding_version, 1U, __ATOMIC_RELEASE);
    return true;
}

static void program_stored(void) {
    for (;;) {
        uint32_t const version = __atomic_load_n(&coding_version, __ATOMIC_ACQUIRE);
        uint32_t const bit_rate = coding.bit_rate;
        uint8_t const data_bits = coding.data_bits;
        uint8_t const parity = coding.parity;
        uint8_t const stop_bits = coding.stop_bits;
        hand_uart_hw_apply(&dut_port, bit_rate, data_bits, parity, stop_bits);
        if (__atomic_load_n(&coding_version, __ATOMIC_ACQUIRE) == version) {
            lent_version = version;
            return;
        }
    }
}

void hand_uart_bridge_apply_coding(void) {
    if (!lent || !hand_mode_is_uart()) {
        return;
    }
    program_stored();
}

void hand_uart_bridge_lend(void) {
    uint32_t const version = __atomic_load_n(&coding_version, __ATOMIC_ACQUIRE);
    hand_uart_hw_enable(&dut_port, coding.bit_rate, coding.data_bits, coding.parity,
                        coding.stop_bits);
    hand_uart_hw_attach(&dut_port);
    lent_version = version;
    lent = true;
    port_open = false;
}

void hand_uart_bridge_settle(void) {
    if (__atomic_load_n(&coding_version, __ATOMIC_ACQUIRE) != lent_version) {
        program_stored();
    }
}

void hand_uart_bridge_reclaim(void) {
    lent = false;
    port_open = false;
    hand_uart_hw_detach(&dut_port);
    hand_uart_hw_disable(&dut_port);
}

bool hand_uart_bridge_service(const hand_uart_host_t *host) {
    if (host == NULL) {
        return false;
    }
    bool work = false;

    if (!hand_mode_is_uart()) {
        port_open = false;
        for (unsigned i = 0U; i < HAND_UART_SERVICE_ROUND_CHUNKS; ++i) {
            uint8_t discard[HAND_UART_SERVICE_CHUNK];
            uint32_t n = host->host_rx_take(discard, sizeof(discard));
            if (n == 0U) {
                break;
            }
            work = true;
        }
        return work;
    }

    bool const open = host->host_open();

    if (open && !port_open) {
        for (unsigned i = 0U; i < HAND_UART_SERVICE_ROUND_CHUNKS; ++i) {
            uint8_t discard[HAND_UART_SERVICE_CHUNK];
            uint32_t const n = hand_uart_hw_rx_read(&dut_port, discard, sizeof(discard));
            if (n == 0U) {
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
        uint32_t const n = hand_uart_hw_rx_read(&dut_port, chunk, room);
        if (n == 0U) {
            break;
        }
        work = true;
        if (open) {
            (void)host->host_tx_write(chunk, n);
        }
    }

    uint32_t budget = HAND_UART_SERVICE_ROUND_CHUNKS * HAND_UART_SERVICE_CHUNK;
    while (budget-- != 0U && hand_uart_hw_tx_ready(&dut_port)) {
        uint8_t byte;
        if (host->host_rx_take(&byte, 1U) == 0U) {
            break;
        }
        hand_uart_hw_tx_put(&dut_port, byte);
        work = true;
    }
    return work;
}

static hand_uart_coding_t stream_coding[HAND_STREAM_MAX];
static volatile uint32_t stream_coding_version[HAND_STREAM_MAX];
static bool stream_running[HAND_STREAM_MAX];

static void stream_program(uint8_t index, const hand_uart_hw_port_t *port) {
    for (;;) {
        uint32_t const version = __atomic_load_n(&stream_coding_version[index], __ATOMIC_ACQUIRE);
        hand_uart_coding_t const now = stream_coding[index];
        hand_uart_hw_apply(port, now.bit_rate, now.data_bits, now.parity, now.stop_bits);
        if (__atomic_load_n(&stream_coding_version[index], __ATOMIC_ACQUIRE) == version) {
            return;
        }
    }
}

bool hand_uart_bridge_stream_open(uint8_t index, const hand_uart_hw_port_t *port,
                                  const hand_uart_coding_t *coding) {
    if (index >= HAND_STREAM_MAX || port == NULL || coding == NULL || stream_running[index]) {
        return false;
    }
    hand_uart_hw_enable(port, coding->bit_rate, coding->data_bits, coding->parity,
                        coding->stop_bits);
    hand_uart_hw_attach(port);
    stream_coding[index] = *coding;
    stream_coding_version[index]++;
    stream_running[index] = true;
    hand_uart_hw_stream_rx(port, index, true);
    return true;
}

void hand_uart_bridge_stream_close(uint8_t index, const hand_uart_hw_port_t *port) {
    if (index >= HAND_STREAM_MAX || port == NULL || !stream_running[index]) {
        return;
    }
    hand_uart_hw_stream_rx(port, index, false);
    hand_uart_hw_detach(port);
    hand_uart_hw_disable(port);
    stream_running[index] = false;
}

bool hand_uart_bridge_stream_apply(uint8_t index, const hand_uart_hw_port_t *port,
                                   const hand_uart_coding_t *coding) {
    if (index >= HAND_STREAM_MAX || port == NULL || coding == NULL) {
        return false;
    }
    const uint32_t max_bit_rate = uart_max_bit_rate(port);
    if (max_bit_rate == 0U || coding->bit_rate > max_bit_rate) {
        return false;
    }
    stream_coding[index] = *coding;
    __atomic_add_fetch(&stream_coding_version[index], 1U, __ATOMIC_RELEASE);
    if (stream_running[index]) {
        stream_program(index, port);
    }
    return true;
}

size_t hand_uart_bridge_stream_write(const hand_uart_hw_port_t *port, const uint8_t *bytes,
                                     size_t len) {
    if (port == NULL || bytes == NULL) {
        return 0U;
    }
    size_t taken = 0U;
    while (taken < len && hand_uart_hw_tx_ready(port)) {
        hand_uart_hw_tx_put(port, bytes[taken++]);
    }
    return taken;
}
