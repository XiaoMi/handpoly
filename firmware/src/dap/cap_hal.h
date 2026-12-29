/*
 * Copyright (C) 2026 Xiaomi Corporation
 *
 * SPDX-License-Identifier: Apache-2.0
 */

/*
 * Thin PIO HAL for the passive diagnostic capture (src/dap/cap.pio) on a
 * second PIO block.
 *
 * Kept separate so the capture driver (dap_capture.c) depends on this seam and
 * not on the PIO registers. The RP2350 implementation is cap_hal_rp2350.c and
 * is compiled only in HAND_DAP_DIAGNOSTIC_CAPTURE builds.
 *
 * Device contract:
 *  - The block is wholly owned while claimed: all four SMs stay claimed for
 *    the WHOLE diagnostic session (not just during the claim sequence), so
 *    no other task can add a foreign program to the block or move its GPIO
 *    base while the capture program is installed. The FULL 32-instruction
 *    memory is verified empty BEFORE any gpio-base change
 *    (pio_can_add_program of a 32-instruction probe program proves
 *    more than a contiguous hole), the base is then set to 0 and the cap
 *    program added. Every fallible step reverses the previous ones on
 *    failure (no claim, no base change, no program fragment left). The
 *    original gpio base is restored only AFTER program removal, while all
 *    four SMs are still owned; if that restore fails (foreign code changed
 *    the block despite the claim) the HAL keeps ownership, refuses every
 *    later claim and reports the failure through
 *    hal_cap_pio_base_error() - it never ignores it.
 *  - The SM's RX FIFO is joined (PIO_FIFO_JOIN_RX): 8 words deep, exactly
 *    the capture length. The joined TX FIFO has depth 0, so arming is exec
 *    only.
 *  - The pads are never reconfigured: no pio_gpio_init, no funcsel change,
 *    no pindirs, no pulls, no slew changes, no input-sync bypass. The block
 *    only samples; SWCLK level is read read-only for the arm guard.
 *  - PIO0 and any other block are never touched.
 *  - Hot-path functions (arm/stop/rx/swclk-read/release) run from RAM via
 *    HAND_DAP_RAM_FUNC: the capture driver itself is a RAM-resident hot
 *    path in diagnostic builds, so its device HAL must not fault flash
 *    fetches into the transfer tail timing.
 */

#pragma once

#include <stdbool.h>
#include <stdint.h>

/* Claim the capture block (idempotent). False leaves nothing claimed. */
bool hal_cap_pio_claim(void);

/* True while the block is owned by the capture. */
bool hal_cap_pio_claimed(void);

/* Release: SM off, program removed, SMs unclaimed, gpio base restored. */
void hal_cap_pio_release(void);

/* True when the last release could not restore the original gpio base.
 * The block then stays owned forever (no foreign program may run against a
 * wrong base) and every later hal_cap_pio_claim() fails, so an arm attempt
 * is rejected instead of silently mis-decoding. Diagnostic reporting only;
 * it never changes SWD behaviour. */
bool hal_cap_pio_base_error(void);

/* clk_sys frequency in Hz, as seen by this HAL (test seam; the device reads
 * the real clock, the fake returns a configurable value). */
uint32_t hal_cap_sys_hz(void);

/* Integer SM clock divider (samples per sys clock = 1/div). */
void hal_cap_sm_set_div(uint32_t div_int);

/* Read-only SWCLK pad level (true = high). Used to refuse arming mid-high. */
bool hal_cap_swclk_high(void);

/*
 * Arm one capture. Must run with SWCLK low (checked by the caller via
 * hal_cap_swclk_high). Implementation: disable SM -> restart (clears ISR/OSR
 * shift counters) -> clear FIFOs -> exec set x / set y -> exec jmp
 * count_loop -> enable SM. x/y per mode; the tail mode's second phase uses
 * the program's own `set x, 9`.
 */
void hal_cap_sm_arm(uint8_t x_set, uint8_t y_set);

/* SM off (used after draining; the program parks itself, this is hygiene). */
void hal_cap_sm_stop(void);

/* RX FIFO occupancy, 0..8 (joined RX depth is 8 words). */
uint8_t hal_cap_rx_count(void);

/* Pop one RX word (only valid when hal_cap_rx_count() > 0). */
uint32_t hal_cap_rx_get(void);
