/*
 * Copyright (C) 2026 Xiaomi Corporation
 *
 * SPDX-License-Identifier: Apache-2.0
 */

/*
 * RP2350 PIO/GPIO/time HAL for the bounded SWD backend.
 *
 * The PIO program is the pinned upstream probe.pio from
 * lib/debugprobe/src/probe.pio (MIT, Raspberry Pi) with local clockless
 * park_cmd and fixed READ_TAIL(1,8) additions; the complete notice and
 * upstream path/commit are retained in src/dap/probe.pio. Only the HAL that
 * loads and feeds it lives here.
 * The pads are the target board's SWD pins (board_config.h via probe.h); there is no nRESET and no
 * other PIO program is loaded.
 */

#include <stddef.h>

#include "pico/stdlib.h"
#include "hardware/clocks.h"
#include "hardware/gpio.h"
#include "hardware/pio.h"
#include "hardware/sync.h"

#include "probe.h"
#include "probe_hal.h"

#define HAND_PIO_GPIO_BASE ((HAND_DAP_SWCLK_PIN >= 32U || HAND_DAP_SWDIO_PIN >= 32U) ? 16U : 0U)
static_assert(HAND_DAP_SWCLK_PIN < NUM_BANK0_GPIOS && HAND_DAP_SWDIO_PIN < NUM_BANK0_GPIOS,
              "the board's SWD pins do not exist on this chip");
static_assert(HAND_PIO_GPIO_BASE == 0U || (HAND_DAP_SWCLK_PIN >= 16U && HAND_DAP_SWDIO_PIN >= 16U),
              "RP2350 PIO GPIOBASE supports only pin base 0 for pads 0-31 or 16 for pads 16-47");

// The generated c-sdk block in probe.pio.h expects these names. They are
// deliberately defined here (not in CMake) so the pin assignment is visible
// next to the only translation unit that includes the generated header.
#define PROBE_SM (0U)
#define PROBE_PIN_OFFSET (HAND_DAP_SWCLK_PIN)
#define PROBE_PIN_SWCLK (HAND_DAP_SWCLK_PIN)
#define PROBE_PIN_SWDIO (HAND_DAP_SWDIO_PIN)

#include "probe.pio.h"

#include "dap_ram.h"
#include "dap_session.h"

static PIO probe_pio = pio0;
static uint probe_sm;
static uint probe_offset;
static bool probe_claimed;

static bool HAND_DAP_RAM_FUNC loaded(void) { return probe_claimed; }

bool hal_pio_claim(void) {
    if (probe_claimed) {
        return true;
    }

    // Claim every SM before touching GPIOBASE. SDK pio_set_gpio_base() rejects
    // an instance with a loaded program (used instruction space) but does not
    // inspect other SM claims; all-four claim makes the base change exclusive.
    int claimed[NUM_PIO_STATE_MACHINES];
    unsigned claimed_count = 0U;
    for (unsigned i = 0U; i < NUM_PIO_STATE_MACHINES; ++i) {
        int const sm = pio_claim_unused_sm(probe_pio, false);
        if (sm < 0) {
            for (unsigned j = 0U; j < claimed_count; ++j) {
                pio_sm_unclaim(probe_pio, (uint)claimed[j]);
            }
            return false;
        }
        claimed[claimed_count++] = sm;
    }
    probe_sm = (uint)claimed[0];

    // RP2350 PIO has a 0/16 GPIO base; HAND_PIO_GPIO_BASE is the base the board's
    // SWD pads require. The SDK
    // rejects this call if any instruction space is already used, so it doubles
    // as an exclusive-program check. The all-SM claim above covers claimed-but
    // not-yet-loaded users; no other owner can be affected by the base write.
    int const base_rc = pio_set_gpio_base(probe_pio, HAND_PIO_GPIO_BASE);
    if (base_rc != 0 || !pio_can_add_program(probe_pio, &probe_program)) {
        for (unsigned j = 0U; j < claimed_count; ++j) {
            pio_sm_unclaim(probe_pio, (uint)claimed[j]);
        }
        return false;
    }

    probe_offset = pio_add_program(probe_pio, &probe_program);
    probe_claimed = true;
    for (unsigned j = 1U; j < claimed_count; ++j) {
        pio_sm_unclaim(probe_pio, (uint)claimed[j]);
    }
    return true;
}

bool hal_pio_configure(void) {
    if (!loaded()) {
        return false;
    }

    pio_sm_config config = probe_program_get_default_config(probe_offset);
    sm_config_set_sideset_pins(&config, HAND_DAP_SWCLK_PIN);
    sm_config_set_out_pins(&config, HAND_DAP_SWDIO_PIN, 1U);
    sm_config_set_set_pins(&config, HAND_DAP_SWDIO_PIN, 1U);
    sm_config_set_in_pins(&config, HAND_DAP_SWDIO_PIN);
    sm_config_set_out_shift(&config, true, false, 0U);
    sm_config_set_in_shift(&config, true, false, 0U);

    if (pio_sm_init(probe_pio, probe_sm, probe_offset, &config) != 0) {
        return false;
    }
    pio_sm_set_enabled(probe_pio, probe_sm, false);
    return true;
}

void hal_pio_release(void) {
    if (!probe_claimed) {
        return;
    }
    pio_sm_set_enabled(probe_pio, probe_sm, false);
    pio_remove_program(probe_pio, &probe_program, probe_offset);
    pio_sm_unclaim(probe_pio, probe_sm);
    probe_claimed = false;
}

void hal_pio_stop(void) {
    if (loaded()) {
        pio_sm_set_enabled(probe_pio, probe_sm, false);
    }
}

void hal_pio_clear_fifos(void) {
    if (loaded()) {
        pio_sm_clear_fifos(probe_pio, probe_sm);
    }
}

void HAND_DAP_RAM_FUNC hal_pio_set_enabled(bool enabled) {
    if (loaded()) {
        pio_sm_set_enabled(probe_pio, probe_sm, enabled);
    }
}

bool HAND_DAP_RAM_FUNC hal_pio_tx_full(void) {
    return loaded() ? pio_sm_is_tx_fifo_full(probe_pio, probe_sm) : true;
}

void HAND_DAP_RAM_FUNC hal_pio_tx_put(uint32_t value) {
    if (loaded()) {
        pio_sm_put(probe_pio, probe_sm, value);
    }
}

bool HAND_DAP_RAM_FUNC hal_pio_rx_empty(void) {
    return loaded() ? pio_sm_is_rx_fifo_empty(probe_pio, probe_sm) : true;
}

uint32_t HAND_DAP_RAM_FUNC hal_pio_rx_get(void) {
    return loaded() ? pio_sm_get(probe_pio, probe_sm) : 0U;
}

void HAND_DAP_RAM_FUNC hal_pio_clear_txstall(void) {
    if (loaded()) {
        probe_pio->fdebug = 1U << (PIO_FDEBUG_TXSTALL_LSB + probe_sm);
    }
}

bool HAND_DAP_RAM_FUNC hal_pio_txstall(void) {
    return loaded() && ((probe_pio->fdebug & (1U << (PIO_FDEBUG_TXSTALL_LSB + probe_sm))) != 0U);
}

bool HAND_DAP_RAM_FUNC hal_pio_idle(void) {
    if (!loaded()) {
        return false;
    }
    // TXSTALL is asserted at every pull that needs data, including the
    // intermediate write_cmd data pull. A cleared/reasserted TXSTALL can
    // therefore look exactly like idle while a command is still in progress.
    // Require all three state checks, then read the PC last and re-check the
    // FIFO so an instruction executed between the checks cannot be missed.
    if (!hal_pio_txstall()) {
        return false;
    }
    if (!pio_sm_is_tx_fifo_empty(probe_pio, probe_sm)) {
        return false;
    }
    if (pio_sm_get_pc(probe_pio, probe_sm) != probe_offset + probe_offset_get_next_cmd) {
        return false;
    }
    return pio_sm_is_tx_fifo_empty(probe_pio, probe_sm);
}

void hal_pio_restart(void) {
    if (!loaded()) {
        return;
    }

    pio_sm_set_enabled(probe_pio, probe_sm, false);
    pio_sm_clear_fifos(probe_pio, probe_sm);
    // Clear shift counters, ISR, delay/wait/stall state and any EXEC leftover;
    // clearing FIFOs alone leaves too much of the previous command in the SM.
    pio_sm_restart(probe_pio, probe_sm);
    (void)pio_sm_exec(probe_pio, probe_sm, pio_encode_out(pio_null, 32U));

    // SWJ_Pins may have switched the pads to SIO. Restore the PIO function and
    // put SWCLK/SWDIO into the program's idle direction/level before enabling.
    pio_gpio_init(probe_pio, HAND_DAP_SWCLK_PIN);
    pio_gpio_init(probe_pio, HAND_DAP_SWDIO_PIN);
    gpio_pull_up(HAND_DAP_SWDIO_PIN);
    gpio_disable_pulls(HAND_DAP_SWCLK_PIN);

    pio_sm_set_consecutive_pindirs(probe_pio, probe_sm, HAND_DAP_SWCLK_PIN, 1U, true);
    pio_sm_set_consecutive_pindirs(probe_pio, probe_sm, HAND_DAP_SWDIO_PIN, 1U, false);
    pio_sm_set_pins_with_mask64(probe_pio, probe_sm, 0ULL, 1ULL << HAND_DAP_SWCLK_PIN);

    pio_sm_exec(probe_pio, probe_sm, pio_encode_jmp(probe_offset + probe_offset_get_next_cmd));
    pio_sm_set_enabled(probe_pio, probe_sm, true);
}

void hal_gpio_highz(void) {
    // gpio_deinit returns the pad to SIO input; explicitly remove pulls and
    // drive so an unconnected target sees both lines high-Z.
    gpio_deinit(HAND_DAP_SWCLK_PIN);
    gpio_deinit(HAND_DAP_SWDIO_PIN);
    gpio_set_dir(HAND_DAP_SWCLK_PIN, GPIO_IN);
    gpio_set_dir(HAND_DAP_SWDIO_PIN, GPIO_IN);
    gpio_disable_pulls(HAND_DAP_SWCLK_PIN);
    gpio_disable_pulls(HAND_DAP_SWDIO_PIN);
}

void hal_gpio_connect(void) {
    pio_gpio_init(probe_pio, HAND_DAP_SWCLK_PIN);
    pio_gpio_init(probe_pio, HAND_DAP_SWDIO_PIN);
    gpio_disable_pulls(HAND_DAP_SWCLK_PIN);
    gpio_pull_up(HAND_DAP_SWDIO_PIN);
    // SWCLK pad drive 2 mA. Real-hardware A/B/A (Phase N): with the default
    // 4 mA, 3 MHz DPIDR reads returned silently wrong data within 2-3 reads and
    // 4/5 MHz failed immediately; with 2 mA the same target and firmware
    // returned 32/32 DPIDR and a strict 4 KiB RAM comparison at 3/4/5/10 MHz.
    // SWDIO and the slew rate are unchanged, and the mechanism
    // (edge coupling into SWDIO vs target-side sampling) is NOT established:
    // this is an empirically reliable setting, not a root cause. Keep it in
    // one place: the pad is re-initialised after SWJ_Pins releases it.
    gpio_set_drive_strength(HAND_DAP_SWCLK_PIN, GPIO_DRIVE_STRENGTH_2MA);
}

static bool probe_pin(uint8_t pin) {
    return pin == HAND_DAP_SWCLK_PIN || pin == HAND_DAP_SWDIO_PIN;
}

void hal_gpio_set_out(uint8_t pin, bool out) {
    if (!probe_pin(pin)) {
        return;
    }
    // SWJ_Pins runs with the SM disabled; use the SIO function so a direct
    // write is visible. hal_pio_restart() restores the PIO function.
    gpio_set_function(pin, GPIO_FUNC_SIO);
    gpio_set_dir(pin, out ? GPIO_OUT : GPIO_IN);
}

void hal_gpio_put(uint8_t pin, bool value) {
    if (probe_pin(pin)) {
        gpio_put(pin, value);
    }
}

bool hal_gpio_get(uint8_t pin) { return probe_pin(pin) && gpio_get(pin); }

uint32_t HAND_DAP_RAM_FUNC hal_now_us(void) { return time_us_32(); }

#if defined(HAND_DAP_PROFILE) && (HAND_DAP_PROFILE) && !HAND_DAP_PROFILE_WALL_ONLY
uint32_t HAND_DAP_RAM_FUNC hal_profile_irq_save(void) { return save_and_disable_interrupts(); }

void HAND_DAP_RAM_FUNC hal_profile_irq_restore(uint32_t state) { restore_interrupts(state); }
#endif

uint32_t hal_sys_hz(void) { return clock_get_hz(clk_sys); }

uint32_t HAND_DAP_RAM_FUNC hal_session_epoch(void) { return hand_dap_session_epoch(); }

uint32_t HAND_DAP_RAM_FUNC hal_session_abort_generation(void) {
    return hand_dap_session_abort_generation();
}

void HAND_DAP_RAM_FUNC hal_delay_hint(void) { tight_loop_contents(); }

bool hal_clock_div_representable(uint32_t div256) {
    // PIO divider is 16.8 fixed point, integer part 16 bits. The divider must
    // be at least 1.0 (256) and at most 65535 + 255/256.
    return div256 >= 256U && div256 <= ((65535U << 8U) | 255U);
}

void hal_set_clkdiv(uint16_t div_int, uint8_t div_frac) {
    if (!loaded()) {
        return;
    }
    pio_sm_set_clkdiv_int_frac(probe_pio, probe_sm, div_int, div_frac);
    pio_sm_clkdiv_restart(probe_pio, probe_sm);
}

uint32_t HAND_DAP_RAM_FUNC hal_probe_offset(probe_hal_label_t label) {
    uint32_t offset;
    switch (label) {
    case PROBE_HAL_WRITE:
        offset = probe_offset_write_cmd;
        break;
    case PROBE_HAL_TURNAROUND:
        offset = probe_offset_turnaround_cmd;
        break;
    case PROBE_HAL_READ:
        offset = probe_offset_read_cmd;
        break;
    case PROBE_HAL_GET_NEXT:
        offset = probe_offset_get_next_cmd;
        break;
    case PROBE_HAL_PARK:
        offset = probe_offset_park_cmd;
        break;
    case PROBE_HAL_READ_TAIL:
        offset = probe_offset_read_tail_cmd;
        break;
    default:
        offset = probe_offset_get_next_cmd;
        break;
    }
    return probe_offset + offset;
}

// ---------------------------------------------------------------------------
// Single translation unit for the bounded SWD backend.
//
// probe.c is the command backend; this file is its RP2350 HAL. Kept as two
// TUs, each FIFO poll (hal_pio_tx_full/tx_put/rx_empty/rx_get) is an
// out-of-line call -- the helpers are RAM-resident, so this is call overhead,
// not flash XIP -- and probe.c cannot see this file's static probe_pio /
// probe_sm context. Appending probe.c here lets the compiler inline those
// small helpers into the RAM-resident backend. This is deliberately narrower
// than a whole-application LTO: LTO would also rebuild MicroPython/FreeRTOS
// and change unrelated code and timing. Guards, deadlines, epoch/generation,
// PIO timing, pad configuration and ownership rules are unchanged.
//
// Included source: src/dap/probe.c (project source; see its file header).
// probe.c renames its local static time_reached() to probe_time_reached() so
// it does not collide with pico-sdk hardware/timer.h in this TU; that is a
// local static rename, not a protocol change. This file is RP2350-only and
// includes probe.c itself.
// ---------------------------------------------------------------------------
#if !defined(HAND_DAP_HOST) && defined(__arm__)
#include "probe.c"
#endif
