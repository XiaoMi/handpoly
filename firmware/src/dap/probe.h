/*
 * Copyright (C) 2026 Xiaomi Corporation
 *
 * SPDX-License-Identifier: Apache-2.0
 */

/*
 * Bounded PIO SWD backend interface for the hand-fw CMSIS-DAP worker.
 *
 * Worker context only. Nothing here calls TinyUSB, FreeRTOS, stdio or the
 * MicroPython core. The implementation is derived from Raspberry Pi debugprobe
 * (lib/debugprobe/src/probe.c) but every FIFO wait and command has a deadline,
 * and the PIO and GPIO resources are claimed/released explicitly.
 */

#pragma once

#include <stdbool.h>
#include <stdint.h>

#include "board_config.h"

#define HAND_DAP_SWCLK_PIN (HAND_BOARD_SWCLK_PIN)
#define HAND_DAP_SWDIO_PIN (HAND_BOARD_SWDIO_PIN)

#define HAND_DAP_SWCLK_MIN_HZ (1000U)
#define HAND_DAP_SWCLK_MAX_HZ (10000000U)
#define HAND_DAP_DEFAULT_SWCLK_HZ (1000000U)

// Command overhead/settle margin and absolute wall-clock cap. The deadline is
// min(50 ms + validated wire time, 2 s). A legal 64-byte SWD_Sequence is limited
// by its response to roughly 448 target clocks (7 DIN segments), so a normal
// sequence stays well under the cap. High retry/match settings are legal and
// are not part of the ingress wire budget; the 2 s wall deadline bounds a WAIT
// storm without rejecting the configuration.
#define HAND_DAP_COMMAND_BUDGET_US (50000U)
#define HAND_DAP_COMMAND_MAX_WALL_US (2000000U)
#define HAND_DAP_COMMAND_MAX_BITS (131072U)

#define HAND_DAP_PIN_SWCLK (1U << 0)
#define HAND_DAP_PIN_SWDIO (1U << 1)
#define HAND_DAP_PIN_NRESET (1U << 7)

// Restore high-Z, release any claimed PIO state, and reset the clock setting.
// Called from the DAP worker on every session epoch, including idle resets.
void probe_init(void);

// Claim PIO/GPIO and load the local probe.pio (upstream plus park_cmd and
// the fixed READ_TAIL(1,8) routine).
// Returns false without touching the pins if the SM or program cannot be
// claimed. Safe to call when already connected (returns true).
bool probe_connect(uint32_t expected_epoch, uint32_t abort_generation);

// Stop the SM, clear FIFOs, release the PIO program/SM and leave SWCLK/SWDIO
// high-Z. Safe to call when already disconnected.
void probe_disconnect(void);

bool probe_connected(void);

// Exact-Hz divider request. 0, below HAND_DAP_SWCLK_MIN_HZ, above
// HAND_DAP_SWCLK_MAX_HZ, or a divider that PIO cannot represent is rejected.
// The divider is rounded so the generated clock is never faster than requested.
bool probe_set_swclk_hz(uint32_t hz);
uint32_t probe_swclk_hz(void);

// Start a command deadline. Must be called before any PIO operation with the
// request epoch and abort generation captured when the request was accepted.
// The backend aborts if either changes while it is waiting. wire_bits is the
// actual validated target-clock bound for this command (not a retry worst case).
void probe_begin_command(uint32_t expected_epoch, uint32_t abort_generation, uint32_t wire_bits);

// True after a deadline/epoch/abort condition. The connection has been torn
// down and pins are high-Z; the host must Disconnect/Connect to recover.
bool probe_aborted(void);

// Abort immediately: stop the SM, release PIO, high-Z, and latch the error.
void probe_abort(void);

// Low-level bit operations. bit_count must be 1..32; callers split larger
// transfers so the PIO 32-bit OSR/ISR cannot silently lose bits. The bounded
// polling/bit layer and its HAL wrappers are placed in .time_critical.dap RAM;
// the upstream DAP interpreter remains in flash.
bool probe_write_bits(uint32_t bit_count, uint32_t data);
bool probe_read_bits(uint32_t bit_count, uint32_t *data);
// Fixed 32 data bits + 1 parity bit. Both READ commands are queued before the
// first RX word is taken, so the PIO clocks the data and parity phases without
// a software gap between them. Returns the right-aligned 32-bit data and the
// single parity bit (0/1); never issues a >32-bit command or shifts by 32.
bool probe_read_bits33(uint32_t *data, uint32_t *parity);
// Fast READ tail fast path: only turnaround==1 and idle==8 are supported.
// Queues exactly one checked READ_TAIL command after the data/parity READs. The
// PIO clocks one input turnaround bit, switches SWDIO to output-low, clocks
// eight idle bits, then performs the clockless input-first high park and waits
// for the dispatcher. The wire edge count is unchanged (1 turnaround + 8 idle
// clocks); no separate TURNAROUND/WRITE/PARK FIFO entries are queued. The
// caller must not call probe_park_swdio() after success. Unsupported settings
// return false without touching the FIFO so the SWD layer can use the
// baseline per-command sequence.
bool probe_read_tail(uint32_t turnaround, uint32_t idle);
bool probe_hiz_clocks(uint32_t bit_count);
bool probe_write_zeros(uint32_t bit_count);
bool probe_set_mode(bool output_enable);
bool probe_wait_idle(void);

// Finish an SWD transfer with SWDIO parked high. Queues the clockless PIO
// park_cmd at the current FIFO tail (after all commands/data of the transfer;
// no pre-idle wait), then waits for the dispatcher and park completion. The
// normal path never disables or restarts the SM. If a prior SWJ_Pins left it
// paused, probe_resume_pio() restarts it before the park is queued; no other
// restart is used. This matches CMSIS SW_DP's final OUT_ENABLE/OUT(1) without
// clocking the target.
bool probe_park_swdio(void);

// SWJ_Pins: only SWCLK/SWDIO are driven or read. nRESET is always reported
// high (not asserted) but is never driven. A selected nRESET low request is
// rejected. wait_us is bounded by the command deadline; on timeout the current
// pin value is returned rather than spinning forever. While connected the SM
// stays paused after the response, so the selected levels are held; the next
// bit/sequence command restarts the PIO dispatcher from its idle state.
bool probe_swj_pins(uint8_t value, uint8_t select, uint32_t wait_us, uint8_t *result);

// Read SWCLK/SWDIO levels and report nRESET high, without touching any pad
// function, output enable or level. Safe in either line function.
uint8_t probe_pins_read(void);

// Bounded Delay command support. CMSIS-DAP Delay is in microseconds. Returns
// false if the request exceeds the command budget or the epoch/deadline aborts
// it. The caller still owns the 50 ms protocol limit.
bool probe_delay_us(uint32_t us);
