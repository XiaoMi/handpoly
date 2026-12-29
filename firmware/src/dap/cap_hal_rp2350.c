/*
 * Copyright (C) 2026 Xiaomi Corporation
 *
 * SPDX-License-Identifier: Apache-2.0
 */

/*
 * RP2350 device HAL for the passive diagnostic capture (src/dap/cap.pio).
 *
 * Compiled only in HAND_DAP_DIAGNOSTIC_CAPTURE builds. Uses PIO1, which the
 * release firmware never touches (probe_hal_rp2350.c claims in pio0 only).
 *
 * Ownership (reviewed invariants):
 *  - claim: all four SMs of pio1 -> verify the FULL 32-instruction memory
 *    is empty with pio_can_add_program() on a 32-instruction program
 *    description (a plain can_add of the 31-instruction cap program would
 *    only prove a contiguous hole) BEFORE any gpio-base change -> save the
 *    original base -> pio_set_gpio_base(pio1, HAND_PIO_GPIO_BASE) -> add the program ->
 *    configure (RX-joined FIFO, read-only pin mapping) -> pio_sm_init,
 *    whose return code IS checked (the SDK returns PICO_OK or a negative
 *    error, not void).
 *    Any fallible step reverses everything the claim already did: SM
 *    disabled, program removed, base back to its original value, and no
 *    SM left claimed.
 *  - ownership: all four SMs stay claimed for the WHOLE session, not just
 *    until init succeeds. A foreign task must not be able to add a program
 *    to the block (which would also be able to move the gpio base) while
 *    the capture program is installed.
 *  - release: SM off, program removed, gpio base restored AFTER removal,
 *    then all four SMs unclaimed - in that order, and the pio_set_gpio_base
 *    return code IS checked. If the restore fails, the four SMs stay claimed
 *    (no foreign program may ever run against a wrong base), the HAL
 *    reports it through hal_cap_pio_base_error() and every later claim is
 *    refused, so an arm attempt is rejected instead of silently decoding a
 *    wrong pin mapping.
 *  - The pads are never configured: no pio_gpio_init, no funcsel change, no
 *    pindirs, no pulls, no drive-strength or slew changes, and
 *    input_sync_bypass stays 0. SWCLK level is read via gpio_get() only.
 *  - PIO0 and every other block are untouched. Nothing here runs on core 1
 *    or takes/disables interrupts. Hot-path functions run from RAM.
 */

#include "pico/stdlib.h"
#include "hardware/clocks.h"
#include "hardware/gpio.h"
#include "hardware/pio.h"
#include "hardware/pio_instructions.h"

#include "board_config.h"

#include "cap.pio.h"
#include "cap_hal.h"
#include "dap_ram.h"

#define CAP_PIN_SWCLK (HAND_BOARD_SWCLK_PIN)
#define CAP_PIO pio1
#define CAP_SM 0U

#define HAND_PIO_GPIO_BASE ((HAND_BOARD_SWCLK_PIN >= 32U || HAND_BOARD_SWDIO_PIN >= 32U) ? 16U : 0U)
static_assert(HAND_BOARD_SWCLK_PIN < NUM_BANK0_GPIOS && HAND_BOARD_SWDIO_PIN < NUM_BANK0_GPIOS,
              "the board's SWD pins do not exist on this chip");
static_assert(HAND_BOARD_SWDIO_PIN == HAND_BOARD_SWCLK_PIN + 1U,
              "cap.pio reads both SWD lines with one `in pins, 2` from in_base = SWCLK");
static_assert(HAND_PIO_GPIO_BASE == 0U ||
                  (HAND_BOARD_SWCLK_PIN >= 16U && HAND_BOARD_SWDIO_PIN >= 16U),
              "RP2350 PIO GPIOBASE supports only pin base 0 for pads 0-31 or 16 for pads 16-47");

/* Emptiness probe: a program description of full instruction-memory length.
 * can_add_program() only inspects length/origin, so the instruction array is
 * never executed or even read; it exists only to size the request. */
static const uint16_t cap_emptiness_insn[32] = {0};
static const pio_program_t cap_emptiness_program = {
    .instructions = cap_emptiness_insn,
    .length = 32,
    .origin = -1,
};

static struct {
    bool claimed;
    bool sm_claimed[4];
    bool base_error; /* sticky: release could not restore the base */
    int saved_gpio_base;
    int program_offset;
} capdev;

bool hal_cap_pio_claim(void) {
    if (capdev.base_error) {
        /* The previous release left the block's gpio base wrong: never
         * claim it again, the caller must surface the rejection. */
        return false;
    }
    if (capdev.claimed) {
        return true;
    }
    /* All four SMs must be free; anything foreign aborts the claim with
     * nothing left behind. */
    int claimed[4] = {-1, -1, -1, -1};
    for (unsigned i = 0U; i < 4U; ++i) {
        claimed[i] = pio_claim_unused_sm(CAP_PIO, false);
        if (claimed[i] < 0) {
            for (unsigned j = 0U; j < i; ++j) {
                pio_sm_unclaim(CAP_PIO, claimed[j]);
            }
            return false;
        }
    }
    /* Whole-block emptiness BEFORE any base change. */
    if (!pio_can_add_program(CAP_PIO, &cap_emptiness_program)) {
        for (unsigned i = 0U; i < 4U; ++i) {
            pio_sm_unclaim(CAP_PIO, claimed[i]);
        }
        return false;
    }
    int const saved_base = pio_get_gpio_base(CAP_PIO);
    if (pio_set_gpio_base(CAP_PIO, HAND_PIO_GPIO_BASE) != 0) {
        for (unsigned i = 0U; i < 4U; ++i) {
            pio_sm_unclaim(CAP_PIO, claimed[i]);
        }
        return false;
    }
    int const offset = pio_add_program(CAP_PIO, &cap_program);
    if (offset < 0) {
        (void)pio_set_gpio_base(CAP_PIO, saved_base);
        for (unsigned i = 0U; i < 4U; ++i) {
            pio_sm_unclaim(CAP_PIO, claimed[i]);
        }
        return false;
    }

    pio_sm_config c = cap_program_get_default_config((uint)offset);
    /* in_base = SWCLK (bit 0 of `in pins,2`); jmp_pin = SWCLK. SWDIO is bit
     * 1 through the pin group. Purely an input mapping: nothing drives. */
    sm_config_set_in_pins(&c, CAP_PIN_SWCLK);
    sm_config_set_jmp_pin(&c, CAP_PIN_SWCLK);
    /* Shift right, autopush at 32: 16 two-pin samples per pushed word. */
    sm_config_set_in_shift(&c, true, true, 32);
    /* Join the FIFOs in RX direction: 8 words of capture depth. With the
     * join, the TX side has depth 0, so arming must be exec-only. */
    sm_config_set_fifo_join(&c, PIO_FIFO_JOIN_RX);
    /* pio_sm_init returns PICO_OK (0) or a negative error. On failure undo
     * every step this claim performed, in reverse order. */
    if (pio_sm_init(CAP_PIO, CAP_SM, (uint)offset + cap_offset_count_loop, &c) != 0) {
        pio_sm_set_enabled(CAP_PIO, CAP_SM, false);
        pio_remove_program(CAP_PIO, &cap_program, (uint)offset);
        (void)pio_set_gpio_base(CAP_PIO, saved_base);
        for (unsigned i = 0U; i < 4U; ++i) {
            pio_sm_unclaim(CAP_PIO, claimed[i]);
        }
        return false;
    }
    pio_sm_set_enabled(CAP_PIO, CAP_SM, false);

    /* Keep the whole block claimed until release: another task must not be
     * able to install a foreign program (and thus move the gpio base) while
     * our program is in instruction memory. */
    for (unsigned i = 0U; i < 4U; ++i) {
        capdev.sm_claimed[claimed[i]] = true;
    }
    capdev.saved_gpio_base = saved_base;
    capdev.program_offset = offset;
    capdev.claimed = true;
    return true;
}

bool hal_cap_pio_claimed(void) { return capdev.claimed; }

void HAND_DAP_RAM_FUNC hal_cap_pio_release(void) {
    if (!capdev.claimed) {
        return;
    }
    pio_sm_set_enabled(CAP_PIO, CAP_SM, false);
    pio_remove_program(CAP_PIO, &cap_program, capdev.program_offset);
    /* Base is restored only after the program is removed, while all four
     * SMs are still owned. pio_set_gpio_base returns an error when the block
     * is busy/foreign; that must never be ignored: keep the claim (nothing
     * foreign may run against the wrong base), make the error sticky and let
     * every later claim/arm be rejected. */
    if (pio_set_gpio_base(CAP_PIO, (uint)capdev.saved_gpio_base) != 0) {
        capdev.base_error = true;
        capdev.claimed = false;
        return; /* the four SMs stay ours on purpose */
    }
    for (unsigned i = 0U; i < 4U; ++i) {
        if (capdev.sm_claimed[i]) {
            pio_sm_unclaim(CAP_PIO, i);
            capdev.sm_claimed[i] = false;
        }
    }
    capdev.claimed = false;
}

bool hal_cap_pio_base_error(void) { return capdev.base_error; }

uint32_t hal_cap_sys_hz(void) { return clock_get_hz(clk_sys); }

void hal_cap_sm_set_div(uint32_t div_int) {
    if (!capdev.claimed || div_int == 0U) {
        return;
    }
    pio_sm_set_clkdiv_int_frac(CAP_PIO, CAP_SM, (uint16_t)div_int, 0U);
}

bool HAND_DAP_RAM_FUNC hal_cap_swclk_high(void) {
    /* Read-only pad sample through the SIO input path; no reconfiguration. */
    return gpio_get(CAP_PIN_SWCLK) != 0U;
}

void HAND_DAP_RAM_FUNC hal_cap_sm_arm(uint8_t x_set, uint8_t y_set) {
    if (!capdev.claimed) {
        return;
    }
    pio_sm_set_enabled(CAP_PIO, CAP_SM, false);
    pio_sm_restart(CAP_PIO, CAP_SM); /* clears ISR/OSR shift counters */
    pio_sm_clear_fifos(CAP_PIO, CAP_SM);
    /* Exec while disabled (the pio_sm_init mechanism): no TX FIFO use, and
     * none is possible with the joined RX FIFO. */
    pio_sm_exec(CAP_PIO, CAP_SM, pio_encode_set(pio_x, x_set));
    pio_sm_exec(CAP_PIO, CAP_SM, pio_encode_set(pio_y, y_set));
    pio_sm_exec(CAP_PIO, CAP_SM,
                pio_encode_jmp((uint)capdev.program_offset + cap_offset_count_loop));
    pio_sm_set_enabled(CAP_PIO, CAP_SM, true);
}

void HAND_DAP_RAM_FUNC hal_cap_sm_stop(void) {
    if (!capdev.claimed) {
        return;
    }
    pio_sm_set_enabled(CAP_PIO, CAP_SM, false);
}

uint8_t HAND_DAP_RAM_FUNC hal_cap_rx_count(void) {
    if (!capdev.claimed) {
        return 0U;
    }
    uint const n = pio_sm_get_rx_fifo_level(CAP_PIO, CAP_SM);
    return (n > 8U) ? 8U : (uint8_t)n;
}

uint32_t HAND_DAP_RAM_FUNC hal_cap_rx_get(void) { return pio_sm_get(CAP_PIO, CAP_SM); }
