/*
 * Copyright (C) 2026 Xiaomi Corporation
 *
 * SPDX-License-Identifier: Apache-2.0
 */

#include "hardware/clocks.h"
#include "hardware/uart.h"
#include "hardware/gpio.h"
#include "hardware/irq.h"
#include "hardware/regs/uart.h"
#include "hardware/structs/uart.h"

#include "board_config.h"
#include "stream_buf.h"
#include "swd_uart_hw.h"

static bool enabled[2U];

static uart_inst_t *instance_of(const hand_uart_hw_port_t *port) {
    return port->index == 0U ? uart0 : uart1;
}

static gpio_function_t func_of(const hand_uart_hw_port_t *port) {
    return port->aux ? GPIO_FUNC_UART_AUX : GPIO_FUNC_UART;
}

static bool port_valid(const hand_uart_hw_port_t *port) {
    return port != NULL && port->index <= 1U && port->tx < NUM_BANK0_GPIOS &&
           port->rx < NUM_BANK0_GPIOS;
}

static uart_parity_t parity_from_cdc(uint8_t parity) {
    if (parity == 1U) {
        return UART_PARITY_ODD;
    }
    if (parity == 2U) {
        return UART_PARITY_EVEN;
    }
    return UART_PARITY_NONE;
}

static uint32_t stop_bits_from_cdc(uint8_t stop_bits) { return stop_bits == 2U ? 2U : 1U; }

static void program(const hand_uart_hw_port_t *port, uint32_t bit_rate, uint8_t data_bits,
                    uint8_t parity, uint8_t stop_bits) {
    uart_inst_t *uart = instance_of(port);
    uart_hw_t *hw = uart_get_hw(uart);
    hw->cr = 0U;
    (void)uart_set_baudrate(uart, (uint)bit_rate);
    uint32_t const lcr =
        (((uint32_t)data_bits - 5U) << UART_UARTLCR_H_WLEN_LSB) |
        ((stop_bits_from_cdc(stop_bits) - 1U) << UART_UARTLCR_H_STP2_LSB) |
        ((parity_from_cdc(parity) != UART_PARITY_NONE ? 1U : 0U) << UART_UARTLCR_H_PEN_LSB) |
        ((parity_from_cdc(parity) == UART_PARITY_EVEN ? 1U : 0U) << UART_UARTLCR_H_EPS_LSB) |
        UART_UARTLCR_H_FEN_BITS;
    hw_write_masked(&hw->lcr_h, lcr,
                    UART_UARTLCR_H_WLEN_BITS | UART_UARTLCR_H_STP2_BITS | UART_UARTLCR_H_PEN_BITS |
                        UART_UARTLCR_H_EPS_BITS | UART_UARTLCR_H_FEN_BITS);
    hw->cr = UART_UARTCR_UARTEN_BITS | UART_UARTCR_TXE_BITS | UART_UARTCR_RXE_BITS;
}

uint32_t hand_uart_hw_clock_hz(const hand_uart_hw_port_t *port) {
    return clock_get_hz(UART_CLOCK_NUM(instance_of(port)));
}

void hand_uart_hw_enable(const hand_uart_hw_port_t *port, uint32_t bit_rate, uint8_t data_bits,
                         uint8_t parity, uint8_t stop_bits) {
    if (!port_valid(port)) {
        return;
    }
    uart_inst_t *uart = instance_of(port);
    (void)uart_init(uart, (uint)bit_rate);
#if PICO_UART_ENABLE_CRLF_SUPPORT
    uart_set_translate_crlf(uart, false);
#endif
    program(port, bit_rate, data_bits, parity, stop_bits);
    enabled[port->index] = true;
}

void hand_uart_hw_apply(const hand_uart_hw_port_t *port, uint32_t bit_rate, uint8_t data_bits,
                        uint8_t parity, uint8_t stop_bits) {
    if (!port_valid(port) || !enabled[port->index]) {
        return;
    }
    program(port, bit_rate, data_bits, parity, stop_bits);
}

void hand_uart_hw_disable(const hand_uart_hw_port_t *port) {
    if (!port_valid(port) || !enabled[port->index]) {
        return;
    }
    uart_deinit(instance_of(port));
    enabled[port->index] = false;
}

void hand_uart_hw_attach(const hand_uart_hw_port_t *port) {
    if (!port_valid(port)) {
        return;
    }
    const gpio_function_t func = func_of(port);
    gpio_set_function(port->tx, func);
    gpio_set_function(port->rx, func);
    gpio_disable_pulls(port->tx);
    gpio_pull_up(port->rx);
}

void hand_uart_hw_detach(const hand_uart_hw_port_t *port) {
    if (!port_valid(port)) {
        return;
    }
    gpio_deinit(port->tx);
    gpio_deinit(port->rx);
    gpio_set_dir(port->tx, GPIO_IN);
    gpio_set_dir(port->rx, GPIO_IN);
    gpio_disable_pulls(port->tx);
    gpio_disable_pulls(port->rx);
}

bool hand_uart_hw_tx_ready(const hand_uart_hw_port_t *port) {
    if (!port_valid(port) || !enabled[port->index]) {
        return false;
    }
    return (uart_get_hw(instance_of(port))->fr & UART_UARTFR_TXFF_BITS) == 0U;
}

void hand_uart_hw_tx_put(const hand_uart_hw_port_t *port, uint8_t byte) {
    if (port_valid(port) && enabled[port->index]) {
        uart_get_hw(instance_of(port))->dr = byte;
    }
}

uint32_t hand_uart_hw_rx_read(const hand_uart_hw_port_t *port, uint8_t *buf, uint32_t len) {
    if (!port_valid(port) || !enabled[port->index] || buf == NULL) {
        return 0U;
    }
    const uart_hw_t *hw = uart_get_hw(instance_of(port));
    uint32_t n = 0U;
    while (n < len && (hw->fr & UART_UARTFR_RXFE_BITS) == 0U) {
        buf[n++] = (uint8_t)hw->dr;
    }
    return n;
}

bool hand_uart_hw_enabled(const hand_uart_hw_port_t *port) {
    return port_valid(port) && enabled[port->index];
}

static uint8_t rx_stream = HAND_STREAM_MAX;
static const hand_uart_hw_port_t *rx_port;
static bool handler_installed[2U];

static void rx_irq(void) {
    if (rx_port == NULL || rx_stream >= HAND_STREAM_MAX) {
        return;
    }
    const uart_hw_t *hw = uart_get_hw(instance_of(rx_port));
    while ((hw->fr & UART_UARTFR_RXFE_BITS) == 0U) {
        const uint8_t byte = (uint8_t)hw->dr;
        (void)hand_stream_buf_push(rx_stream, &byte, 1U);
    }
}

void hand_uart_hw_stream_rx(const hand_uart_hw_port_t *port, uint8_t index, bool on) {
    if (!port_valid(port)) {
        return;
    }
    if (!on) {
        if (rx_port == port) {
            uart_set_irq_enables(instance_of(port), false, false);
            irq_set_enabled(UART0_IRQ + port->index, false);
            rx_port = NULL;
            rx_stream = HAND_STREAM_MAX;
        }
        return;
    }
    rx_port = port;
    rx_stream = index;
    if (!handler_installed[port->index]) {
        irq_set_exclusive_handler(UART0_IRQ + port->index, rx_irq);
        handler_installed[port->index] = true;
    }
    irq_set_enabled(UART0_IRQ + port->index, true);
    uart_set_irq_enables(instance_of(port), true, false);
}
