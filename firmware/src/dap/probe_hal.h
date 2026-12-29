/*
 * Copyright (C) 2026 Xiaomi Corporation
 *
 * SPDX-License-Identifier: Apache-2.0
 */

/*
 * Thin PIO/GPIO/time HAL used by src/dap/probe.c.
 *
 * Kept separate so the bounded probe logic can be compiled and tested on a
 * host with a fake HAL. The RP2350 implementation is probe_hal_rp2350.c.
 */

#pragma once

#include <stdbool.h>
#include <stdint.h>

typedef enum {
    PROBE_HAL_WRITE = 0,
    PROBE_HAL_TURNAROUND,
    PROBE_HAL_READ,
    PROBE_HAL_GET_NEXT,
    PROBE_HAL_PARK,
    PROBE_HAL_READ_TAIL,
} probe_hal_label_t;

uint32_t hal_now_us(void);
uint32_t hal_sys_hz(void);

#if defined(HAND_DAP_PROFILE) && (HAND_DAP_PROFILE) && !HAND_DAP_PROFILE_WALL_ONLY
/* Profile-only, very short critical section for publishing/clearing the
 * query fields observed by the local task-switch hook. It is not used around
 * a whole query, SWD transfer or FIFO loop. */
uint32_t hal_profile_irq_save(void);
void hal_profile_irq_restore(uint32_t state);
#endif
uint32_t hal_session_epoch(void);
uint32_t hal_session_abort_generation(void);
void hal_delay_hint(void);

// Clock/divider HAL. The divider is 16.8 fixed point.
void hal_set_clkdiv(uint16_t div_int, uint8_t div_frac);
bool hal_clock_div_representable(uint32_t div256);

// PIO lifecycle. The implementation claims one free SM and the local
// probe.pio program (upstream plus clockless park_cmd and fixed
// READ_TAIL(1,8)); false means nothing was claimed.
bool hal_pio_claim(void);
bool hal_pio_configure(void);
void hal_pio_release(void);
void hal_pio_restart(void);
void hal_pio_stop(void);
void hal_pio_clear_fifos(void);
void hal_pio_set_enabled(bool enabled);
bool hal_pio_tx_full(void);
void hal_pio_tx_put(uint32_t value);
bool hal_pio_rx_empty(void);
uint32_t hal_pio_rx_get(void);
void hal_pio_clear_txstall(void);
bool hal_pio_txstall(void);
// True only when the PIO has genuinely returned to the dispatcher: TXSTALL is
// asserted, the TX FIFO is empty, the current PC is the get_next_cmd pull, and
// a final TX-FIFO read is still empty. TXSTALL alone is not enough: it is set
// for every pull, including an intermediate write-data pull.
bool hal_pio_idle(void);
uint32_t hal_probe_offset(probe_hal_label_t label);

// Pin HAL. highz means SIO input with no pulls. connect configures the PIO
// function and SWDIO pull-up. The write/read helpers use the GPIO numbers from
// probe.h and operate in direct SIO mode for SWJ_Pins.
void hal_gpio_highz(void);
void hal_gpio_connect(void);
void hal_gpio_set_out(uint8_t pin, bool out);
void hal_gpio_put(uint8_t pin, bool value);
bool hal_gpio_get(uint8_t pin);
