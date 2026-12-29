/*
 * Copyright (C) 2026 Xiaomi Corporation
 *
 * SPDX-License-Identifier: Apache-2.0
 */

/*
 * Bounded PIO SWD backend.
 *
 * Derived from Raspberry Pi debugprobe:
 *   source path: lib/debugprobe/src/probe.c
 *   commit:      262f9625d75a2bad8d76cc228ee5e21ca3a64d3a
 *   license:     MIT (see the copyright/license block below)
 *
 * This local copy is intentionally not a submodule patch. It keeps the local
 * probe.pio program (upstream plus clockless park_cmd and fixed
 * READ_TAIL(1,8)) and command encoding, but replaces the unbounded
 * pio_sm_put_blocking()/pio_sm_get_blocking()/probe_wait_idle() paths with
 * deadline- and session-epoch-checked operations. It also claims a free PIO SM
 * instead of hard-coding one, drives GPIO16/17 only, leaves both pins high-Z
 * unless connected, computes the clock divider directly from Hz, and splits
 * operations larger than 32 bits so the PIO's 32-bit OSR/ISR cannot lose or
 * repeat bits.
 *
 * Original upstream license:
 *
 * The MIT License (MIT)
 *
 * Copyright (c) 2021 Raspberry Pi (Trading) Ltd.
 *
 * Permission is hereby granted, free of charge, to any person obtaining a copy
 * of this software and associated documentation files (the "Software"), to deal
 * in the Software without restriction, including without limitation the rights
 * to use, copy, modify, merge, publish, distribute, sublicense, and/or sell
 * copies of the Software, and to permit persons to whom the Software is
 * furnished to do so, subject to the following conditions:
 *
 * The above copyright notice and this permission notice shall be included in
 * all copies or substantial portions of the Software.
 *
 * THE SOFTWARE IS PROVIDED "AS IS", WITHOUT WARRANTY OF ANY KIND, EXPRESS OR
 * IMPLIED, INCLUDING BUT NOT LIMITED TO THE WARRANTIES OF MERCHANTABILITY,
 * FITNESS FOR A PARTICULAR PURPOSE AND NONINFRINGEMENT. IN NO EVENT SHALL THE
 * AUTHORS OR COPYRIGHT HOLDERS BE LIABLE FOR ANY CLAIM, DAMAGES OR OTHER
 * LIABILITY, WHETHER IN AN ACTION OF CONTRACT, TORT OR OTHERWISE, ARISING FROM,
 * OUT OF OR IN CONNECTION WITH THE SOFTWARE OR THE USE OR OTHER DEALINGS IN
 * THE SOFTWARE.
 */

#include <stddef.h>

#include "dap_ram.h"
#include "dap_stats.h"
#include "probe.h"

#include "swd_uart_mode.h"

#if defined(HAND_DAP_PROFILE) && (HAND_DAP_PROFILE)
#include "dap_profile.h"
#endif

#ifdef HAND_DAP_DIAGNOSTIC_CAPTURE
#include "dap_capture.h"
#include "pio_snap.h"
#endif
#include "probe_hal.h"

// The PIO program encodes the command address in bits 13:9. Label offsets are
// supplied by the HAL because the program may be loaded at any offset.
static uint32_t HAND_DAP_RAM_FUNC probe_command(uint32_t bit_count, bool out_enable,
                                                probe_hal_label_t label) {
    uint32_t const count = (bit_count - 1U) & 0xFFU;
    uint32_t const addr = hal_probe_offset(label);
    return count | ((uint32_t)out_enable << 8U) | (addr << 9U);
}

static uint32_t HAND_DAP_RAM_FUNC probe_skip_command(bool out_enable) {
    // A zero-bit skip is encoded with count == 0xFF. The PIO uses it to set
    // SWDIO's direction and jump back to the command dispatcher without
    // clocking the target.
    uint32_t const addr = hal_probe_offset(PROBE_HAL_GET_NEXT);
    return 0xFFU | ((uint32_t)out_enable << 8U) | (addr << 9U);
}

static uint32_t HAND_DAP_RAM_FUNC probe_park_command(void) {
    // Queue the clockless park_cmd. out_enable=false makes get_next_cmd switch
    // SWDIO to input first; park_cmd then presets the output latch high before
    // enabling the driver. The count field is unused by park_cmd.
    uint32_t const addr = hal_probe_offset(PROBE_HAL_PARK);
    return 0xFFU | (addr << 9U);
}

static uint32_t HAND_DAP_RAM_FUNC probe_read_tail_command(void) {
    // read_tail_cmd consumes no data word and uses out_enable=false so the
    // dispatcher selects SWDIO input for the turnaround. Its count field is
    // unused (the fast path has fixed turnaround=1/idle=8); the program uses
    // an immediate Y=8, so no extra command-encoding bits are consumed.
    uint32_t const addr = hal_probe_offset(PROBE_HAL_READ_TAIL);
    return addr << 9U;
}

static bool HAND_DAP_RAM_FUNC probe_time_reached(uint32_t now, uint32_t deadline) {
    return (int32_t)(now - deadline) >= 0;
}

static bool probe_connected_state;
static bool probe_aborted_state;
static uint32_t probe_epoch;
static uint32_t probe_abort_generation;
static uint32_t probe_deadline_us;
static uint32_t probe_clock_hz = HAND_DAP_DEFAULT_SWCLK_HZ;
// SWJ_Pins pauses the SM so the host can observe/drive a steady line level.
// The next PIO command restarts the dispatcher from its idle state.
static bool probe_pio_paused;

static void HAND_DAP_RAM_FUNC probe_release_hardware(void) {
    // Core-0 DAP worker only. The first call intentionally deinitializes
    // GPIO16/17 to high-Z even before a connection, so a warm boot cannot leave
    // another owner's pin function driving the target.
#ifdef HAND_DAP_DIAGNOSTIC_CAPTURE
    // Single choke point for every abort path (deadline/epoch/generation,
    // disconnect, connect-fail): the diagnostic capture must release its
    // PIO1 claim whenever the probe releases its own hardware. Frames stay
    // readable (hand_dap_capture_abort keeps them by design).
    hand_dap_capture_abort();
#endif
    if (hand_mode_is_uart()) {
        // The pads belong to the DUT serial port: a worker start, an epoch
        // change or an abort must not deinitialize them (spec "No DAP path
        // touches the lines while lent"). No PIO claim can exist either, because
        // the function only changes while no SWD connection is open.
        probe_connected_state = false;
        probe_pio_paused = false;
        return;
    }
    hal_pio_stop();
    hal_pio_clear_fifos();
    hal_pio_release();
    hal_gpio_highz();
    probe_connected_state = false;
    probe_pio_paused = false;
}

void HAND_DAP_RAM_FUNC probe_abort(void) {
    probe_aborted_state = true;
    probe_release_hardware();
}

// Returns true while the command may continue. On epoch/deadline failure the
// hardware is released immediately, so an interrupted SWD operation cannot
// leave the SM clocking the target after the worker has moved on.
static bool HAND_DAP_RAM_FUNC probe_check(void) {
    if (probe_aborted_state) {
        return false;
    }
    // Keep the original short-circuit order. Counters are diagnostic only and
    // do not participate in the decision.
    if (hal_session_epoch() != probe_epoch) {
        hand_dap_stats_probe_epoch();
        probe_abort();
        return false;
    }
    if (hal_session_abort_generation() != probe_abort_generation) {
        hand_dap_stats_probe_abort_generation();
        probe_abort();
        return false;
    }
    if (probe_time_reached(hal_now_us(), probe_deadline_us)) {
        hand_dap_stats_probe_deadline();
        probe_abort();
        return false;
    }
    return true;
}

void probe_init(void) {
    probe_release_hardware();
    probe_aborted_state = false;
    probe_epoch = 0U;
    probe_abort_generation = 0U;
    probe_deadline_us = 0U;
    probe_clock_hz = HAND_DAP_DEFAULT_SWCLK_HZ;
    probe_pio_paused = false;
}

void HAND_DAP_RAM_FUNC probe_begin_command(uint32_t expected_epoch, uint32_t abort_generation,
                                           uint32_t wire_bits) {
    // dap_query validates the command-specific wire bound before calling here.
    // Clamp only as a defensive final guard; normal callers pass a value at or
    // below HAND_DAP_COMMAND_MAX_BITS.
    uint32_t bits = wire_bits > HAND_DAP_COMMAND_MAX_BITS ? HAND_DAP_COMMAND_MAX_BITS : wire_bits;
    uint32_t const clock_hz = probe_clock_hz == 0U ? HAND_DAP_SWCLK_MIN_HZ : probe_clock_hz;
    uint64_t const wire_us = ((uint64_t)bits * 1000000U + clock_hz - 1U) / clock_hz;
    uint64_t const budget_us = (uint64_t)HAND_DAP_COMMAND_BUDGET_US + wire_us;
    uint64_t const capped_us =
        budget_us > HAND_DAP_COMMAND_MAX_WALL_US ? HAND_DAP_COMMAND_MAX_WALL_US : budget_us;
    uint32_t const budget = capped_us > UINT32_MAX ? UINT32_MAX : (uint32_t)capped_us;
    probe_epoch = expected_epoch;
    probe_abort_generation = abort_generation;
    probe_deadline_us = hal_now_us() + budget;
}

bool probe_aborted(void) { return probe_aborted_state; }

bool probe_connected(void) { return probe_connected_state; }

bool probe_set_swclk_hz(uint32_t hz) {
    uint32_t const sys_hz = hal_sys_hz();

    if (hz < HAND_DAP_SWCLK_MIN_HZ || hz > HAND_DAP_SWCLK_MAX_HZ || sys_hz == 0U) {
        return false;
    }

    // probe.pio uses four SM cycles per SWCLK period. Compute a 16.8 fixed
    // divider rounded up, so the actual SWCLK is never faster than requested.
    // 4*hz fits in 32 bits for the accepted 10 MHz maximum; the numerator uses
    // 64 bits because 150 MHz * 256 does not.
    uint64_t const denominator = (uint64_t)4U * hz;
    uint64_t const numerator = (uint64_t)sys_hz * 256U;
    uint64_t const div256_64 = (numerator + denominator - 1U) / denominator;

    if (div256_64 == 0U || div256_64 > UINT32_MAX) {
        return false;
    }
    uint32_t const div256 = (uint32_t)div256_64;
    if (!hal_clock_div_representable(div256)) {
        return false;
    }
    if (probe_connected_state && !probe_check()) {
        return false;
    }

    if (probe_connected_state) {
        hal_set_clkdiv((uint16_t)(div256 >> 8U), (uint8_t)(div256 & 0xFFU));
    }
    probe_clock_hz = hz;
    return true;
}

uint32_t probe_swclk_hz(void) { return probe_clock_hz; }

bool probe_connect(uint32_t expected_epoch, uint32_t abort_generation) {
    if (hand_mode_is_uart()) {
        // The DAP host is answered disabled by the query layer; never touch
        // the lines that the serial port now owns.
        return false;
    }
    if (probe_aborted_state) {
        // A timed-out/aborted session needs an explicit reconnect. Only this
        // path clears the aborted latch.
        probe_aborted_state = false;
    }
    // Even an already-connected backend must validate the epoch/abort snapshot
    // carried by this Connect request. Returning true blindly would let an old
    // abort generation (or a reset before worker begin) be swallowed.
    probe_begin_command(expected_epoch, abort_generation, 0U);
    if (!probe_check()) {
        return false;
    }
    if (probe_connected_state) {
        return true;
    }

    if (!hal_pio_claim()) {
        hal_gpio_highz();
        return false;
    }
    if (!probe_check()) {
        probe_release_hardware();
        return false;
    }
    if (!hal_pio_configure()) {
        hal_pio_release();
        hal_gpio_highz();
        return false;
    }
    if (!probe_check()) {
        probe_release_hardware();
        return false;
    }

    hal_gpio_connect();
    // Mark connected before programming the divider: probe_set_swclk_hz()
    // only touches the live SM while connected.
    probe_connected_state = true;
    if (!probe_set_swclk_hz(probe_clock_hz)) {
        probe_release_hardware();
        return false;
    }
    hal_pio_restart();

    // Make the initial line state explicit: SWCLK low, SWDIO input. Wait for
    // that queued PIO command before reporting Connect success.
    if (!probe_set_mode(false) || !probe_wait_idle()) {
        probe_release_hardware();
        return false;
    }
    return true;
}

void probe_disconnect(void) { probe_release_hardware(); }

// A paused SWJ_Pins state leaves the pads in SIO mode. Restart the PIO
// dispatcher before the next bit command so SWCLK/SWDIO return to the program's
// idle direction/level. The values written by SWJ_Pins are intentionally held
// until this point, not overwritten when the SWJ_Pins response is built.
//
// Not paused: this function performs no hardware access, so callers may use it
// in place of an entry probe_check(); the first FIFO put's final fresh check is
// still the gate before any clocked PIO operation.
//
// Paused: check the session immediately before restarting the SM.  A stale
// epoch/generation or expired deadline must not drive an old session after
// SWJ_Pins paused the dispatcher.  Disconnected state never restarts the SM;
// the callers' connected checks still reject the primitive.
static bool HAND_DAP_RAM_FUNC probe_resume_pio(void) {
    if (probe_pio_paused && probe_connected_state) {
        if (!probe_check()) {
            return false;
        }
        probe_pio_paused = false;
        hal_pio_restart();
    }
    return true;
}

static bool HAND_DAP_RAM_FUNC probe_put_word(uint32_t value) {
#if HAND_DAP_PROFILE_WIRE
    uint32_t wait_start = 0U;
    uint32_t wait_iters = 0U;
#endif
    // No function-entry check: when the FIFO has room the check below is the
    // immediate predecessor of hal_pio_tx_put() with no hardware operation in
    // between, so an entry check would test the same state twice. While the
    // FIFO is full every loop iteration performs its own full fresh check;
    // hal_pio_tx_full() is a read-only FIFO sample and cannot clock the target.
    // A failed check never reaches hal_pio_tx_put(), so a stale epoch,
    // generation change or expired deadline is still visible before the write.
    while (hal_pio_tx_full()) {
#if HAND_DAP_PROFILE_WIRE
        if (wait_iters == 0U) {
            wait_start = hal_now_us();
        }
        wait_iters++;
#endif
        if (!probe_check()) {
#if HAND_DAP_PROFILE_WIRE
            if (wait_iters != 0U) {
                hand_dap_profile_wait(HAND_DAP_PROFILE_WAIT_TX_FULL, wait_iters, wait_start,
                                      hal_now_us());
            }
#endif
            return false;
        }
        hal_delay_hint();
    }
#if HAND_DAP_PROFILE_WIRE
    if (wait_iters != 0U) {
        hand_dap_profile_wait(HAND_DAP_PROFILE_WAIT_TX_FULL, wait_iters, wait_start, hal_now_us());
    }
#endif
    if (!probe_check()) {
        return false;
    }
    hal_pio_tx_put(value);
#if HAND_DAP_PROFILE_WIRE
    hand_dap_profile_put();
#endif
    return true;
}

static bool HAND_DAP_RAM_FUNC probe_get_word(uint32_t *value) {
    if (value == NULL) {
        return false;
    }
#if HAND_DAP_PROFILE_WIRE
    uint32_t wait_start = 0U;
    uint32_t wait_iters = 0U;
#endif
    // The RX-empty sample is a read-only FIFO status load: it does not pop a
    // word, drive SWDIO/SWCLK, or consume the epoch.  Sampling it before the
    // loop avoids a duplicate check on the non-empty fast path.  A full fresh
    // probe_check() still runs on every empty-loop iteration and immediately
    // before the single actual RX pop, so an epoch/generation/deadline change
    // before the first get is caught and tears the hardware down.  The single
    // worker is the only consumer of this FIFO; no other context can empty it
    // between the check and the pop.
    while (hal_pio_rx_empty()) {
#if HAND_DAP_PROFILE_WIRE
        if (wait_iters == 0U) {
            wait_start = hal_now_us();
        }
        wait_iters++;
#endif
        if (!probe_check()) {
#if HAND_DAP_PROFILE_WIRE
            if (wait_iters != 0U) {
                hand_dap_profile_wait(HAND_DAP_PROFILE_WAIT_RX_EMPTY, wait_iters, wait_start,
                                      hal_now_us());
            }
#endif
            return false;
        }
        hal_delay_hint();
    }
#if HAND_DAP_PROFILE_WIRE
    if (wait_iters != 0U) {
        hand_dap_profile_wait(HAND_DAP_PROFILE_WAIT_RX_EMPTY, wait_iters, wait_start, hal_now_us());
    }
#endif
    if (!probe_check()) {
        return false;
    }
    *value = hal_pio_rx_get();
#if HAND_DAP_PROFILE_WIRE
    hand_dap_profile_get();
#endif
    return true;
}

bool HAND_DAP_RAM_FUNC probe_write_bits(uint32_t bit_count, uint32_t data) {
    if (!probe_connected_state || bit_count == 0U || bit_count > 32U) {
        return false;
    }
    // No entry probe_check(): when not paused, probe_resume_pio() has no
    // hardware access and the first probe_put_word() check is the immediate
    // predecessor of the FIFO put.  A paused SM is checked before restart.
    if (!probe_resume_pio()) {
        return false;
    }
    return probe_put_word(probe_command(bit_count, true, PROBE_HAL_WRITE)) && probe_put_word(data);
}

bool HAND_DAP_RAM_FUNC probe_read_bits(uint32_t bit_count, uint32_t *data) {
    if (!probe_connected_state || data == NULL || bit_count == 0U || bit_count > 32U) {
        return false;
    }
    // See probe_write_bits(): the first FIFO put performs the fresh check.
    if (!probe_resume_pio()) {
        return false;
    }
    if (!probe_put_word(probe_command(bit_count, false, PROBE_HAL_READ))) {
        return false;
    }
    uint32_t raw;
    if (!probe_get_word(&raw)) {
        return false;
    }
    // probe.pio shifts input right, so a short read lands in the high bits of
    // the ISR (upstream does the same correction). Always return right-aligned
    // data so ACK/parity extraction is independent of the bit count.
    *data = bit_count < 32U ? raw >> (32U - bit_count) : raw;
    return true;
}

bool HAND_DAP_RAM_FUNC probe_read_bits33(uint32_t *data, uint32_t *parity) {
    if (!probe_connected_state || data == NULL || parity == NULL) {
        return false;
    }
    // Both command words are FIFO puts; each has its own final fresh check.
    if (!probe_resume_pio()) {
        return false;
    }

    // Queue both READ commands before taking any RX word. The PIO executes them
    // back-to-back from its TX FIFO, so the data[31:0] -> parity bit transition
    // has no software gap. Each command is <=32 bits; the hardware right-shifts
    // the one-bit read, hence the final >>31 instead of a 32-bit shift.
    if (!probe_put_word(probe_command(32U, false, PROBE_HAL_READ)) ||
        !probe_put_word(probe_command(1U, false, PROBE_HAL_READ))) {
        return false;
    }
#ifdef HAND_DAP_DIAGNOSTIC_CAPTURE
    /* Both READ commands are queued and no RX word has been consumed: PIO0
     * is running the data/parity dispatcher and SWDIO must be an input. The
     * snapshot is taken here because the SWD park after the transfer leaves
     * the probe driving SWDIO high, which would hide a stuck output enable.
     * It costs APB reads inside a timed transfer, so it is opt-in per read
     * (0x81 selector 5) and is diagnostic evidence only (see pio_snap.h). */
    if (hand_dap_capture_snapshot_wanted()) {
        hal_pio_snap_t snap;
        hal_pio_snapshot_run(&snap);
        hand_dap_capture_snapshot_store(&snap, (uint16_t)sizeof snap);
    }
#endif
    uint32_t raw_data;
    uint32_t raw_parity;
    if (!probe_get_word(&raw_data) || !probe_get_word(&raw_parity)) {
        return false;
    }
    *data = raw_data;
    *parity = raw_parity >> 31U;
    return true;
}

bool HAND_DAP_RAM_FUNC probe_read_tail(uint32_t turnaround, uint32_t idle) {
    if (!probe_connected_state || turnaround != 1U || idle != 8U) {
        // Unsupported configurations take the caller's baseline
        // TURNAROUND/WRITE/PARK sequence. Do not put a partial command.
        return false;
    }
    // No entry probe_check(): the first FIFO put's final fresh check is the
    // immediate predecessor of the put. If SWJ_Pins paused the SM, resume
    // checks the epoch/deadline before restarting it.
    if (!probe_resume_pio()) {
        return false;
    }
    if (!probe_put_word(probe_read_tail_command())) {
        return false;
    }
    // The command itself contains the clockless park. Its final idle wait must
    // also be followed by a fresh check so an epoch/deadline change after the
    // PIO becomes idle cannot be reported as a successful parked transfer.
    if (!probe_wait_idle() || !probe_check()) {
        return false;
    }
    return true;
}

bool HAND_DAP_RAM_FUNC probe_hiz_clocks(uint32_t bit_count) {
    if (!probe_connected_state) {
        return false;
    }
    while (bit_count != 0U) {
        uint32_t const chunk = bit_count > 32U ? 32U : bit_count;
        // Each chunk has two FIFO puts; the first put rechecks freshness.  The
        // loop-level check would duplicate that immediately adjacent check.
        if (!probe_resume_pio()) {
            return false;
        }
        if (!probe_put_word(probe_command(chunk, false, PROBE_HAL_TURNAROUND)) ||
            !probe_put_word(0U)) {
            return false;
        }
        bit_count -= chunk;
    }
    return true;
}

bool HAND_DAP_RAM_FUNC probe_write_zeros(uint32_t bit_count) {
    if (!probe_connected_state) {
        return false;
    }
    while (bit_count != 0U) {
        uint32_t const chunk = bit_count > 32U ? 32U : bit_count;
        if (!probe_write_bits(chunk, 0U)) {
            return false;
        }
        bit_count -= chunk;
    }
    return true;
}

bool HAND_DAP_RAM_FUNC probe_wait_idle(void) {
    if (!probe_connected_state) {
        return false;
    }
    if (!probe_check()) {
        return false;
    }
    if (!probe_resume_pio()) {
        return false;
    }
    // Clear the sticky TXSTALL and wait for all three idle conditions in the
    // HAL. TXSTALL is also raised by intermediate write-data pulls, so neither
    // it nor the FIFO level alone can authorize disabling/parking the SM.
    hal_pio_clear_txstall();
#if HAND_DAP_PROFILE_WIRE
    uint32_t wait_start = 0U;
    uint32_t wait_iters = 0U;
#endif
    while (!hal_pio_idle()) {
#if HAND_DAP_PROFILE_WIRE
        if (wait_iters == 0U) {
            wait_start = hal_now_us();
        }
        wait_iters++;
#endif
        if (!probe_check()) {
#if HAND_DAP_PROFILE_WIRE
            if (wait_iters != 0U) {
                hand_dap_profile_wait(HAND_DAP_PROFILE_WAIT_IDLE, wait_iters, wait_start,
                                      hal_now_us());
            }
#endif
            return false;
        }
        hal_delay_hint();
    }
#if HAND_DAP_PROFILE_WIRE
    if (wait_iters != 0U) {
        hand_dap_profile_wait(HAND_DAP_PROFILE_WAIT_IDLE, wait_iters, wait_start, hal_now_us());
    }
#endif
    return true;
}

bool HAND_DAP_RAM_FUNC probe_park_swdio(void) {
    if (!probe_connected_state || probe_aborted_state) {
        return false;
    }
    if (!probe_check()) {
        return false;
    }

    // No pre-wait: the PIO executes the TX FIFO in order.  The only producer
    // is this worker, and every clocked write command is immediately followed
    // by its data word (probe_write_bits()/probe_hiz_clocks()); if either put
    // fails, the transfer returns an error and swd_finish() never reaches this
    // function.  Therefore park cannot be pulled as a write-data word.  It is
    // dispatched only after the preceding command wraps to get_next_cmd and
    // has no data word of its own.  The final probe_wait_idle() covers all
    // earlier commands plus park.
    //
    // SWJ_Pins leaves the SM disabled and its FIFOs cleared.  Resume before
    // queueing: probe_wait_idle() would restart and clear a park queued while
    // paused.  A paused SM is checked before restart; not paused is no-op.
    if (!probe_resume_pio()) {
        return false;
    }

    // The park command is a normal FIFO command: get_next_cmd switches SWDIO to
    // input, then park_cmd sets the high latch before enabling the output.
    // Neither SET nor JMP has a side-set, so no SWCLK edge is generated.
    if (!probe_put_word(probe_park_command())) {
        return false;
    }
    // Final synchronization only.  Until the dispatcher pulls park the TX
    // FIFO is non-empty; after the pull the PC is not at get_next_cmd; after
    // park returns, the dispatcher pull stalls and re-asserts TXSTALL.  A
    // cleared TXSTALL therefore cannot authorize a false idle, and the final
    // probe_check() catches epoch/generation/deadline changes during the wait.
    if (!probe_wait_idle() || !probe_check()) {
        return false;
    }
    return true;
}

bool probe_set_mode(bool output_enable) {
    if (!probe_connected_state) {
        return false;
    }
    if (!probe_check()) {
        return false;
    }
    if (!probe_resume_pio()) {
        return false;
    }
    if (!probe_put_word(probe_skip_command(output_enable))) {
        return false;
    }
    return probe_wait_idle();
}

static uint8_t probe_read_pins(void) {
    uint8_t value = 0U;
    if (hal_gpio_get(HAND_DAP_SWCLK_PIN)) {
        value |= HAND_DAP_PIN_SWCLK;
    }
    if (hal_gpio_get(HAND_DAP_SWDIO_PIN)) {
        value |= HAND_DAP_PIN_SWDIO;
    }
    // There is no nRESET wire. Report it high (not asserted) so a host probe
    // capability query sees a deasserted reset, but never drive it.
    value |= HAND_DAP_PIN_NRESET;
    return value;
}

uint8_t probe_pins_read(void) {
    // Read-only: pad inputs only, no function select, no output enable, no
    // level change. Used by the query layer when SWJ_Pins arrives while the
    // lines are lent, where the response still has to report something real.
    return probe_read_pins();
}

bool probe_swj_pins(uint8_t value, uint8_t select, uint32_t wait_us, uint8_t *result) {
    if (result == NULL || probe_aborted_state) {
        return false;
    }
    if (hand_mode_is_uart()) {
        // Lend: report the pins as they are, drive nothing, keep no paused SM.
        // (The query layer answers SWJ_Pins here without calling this at all;
        // this is the backend's own guard.)
        *result = probe_read_pins();
        return true;
    }

    uint32_t const supported = HAND_DAP_PIN_SWCLK | HAND_DAP_PIN_SWDIO | HAND_DAP_PIN_NRESET;
    if ((select & (uint8_t)~supported) != 0U) {
        return false;
    }
    if ((select & HAND_DAP_PIN_NRESET) != 0U && (value & HAND_DAP_PIN_NRESET) == 0U) {
        // The wire does not exist; do not silently report a reset that never
        // happened.
        return false;
    }
    if (!probe_connected_state && (select & (HAND_DAP_PIN_SWCLK | HAND_DAP_PIN_SWDIO)) != 0U) {
        return false;
    }
    if (!probe_check()) {
        return false;
    }

    if (probe_connected_state && !probe_pio_paused) {
        if (!probe_wait_idle()) {
            return false;
        }
        hal_pio_set_enabled(false);
        hal_pio_clear_fifos();
        probe_pio_paused = true;
        if (!probe_check()) {
            return false;
        }
    }

    if ((select & HAND_DAP_PIN_SWCLK) != 0U) {
        hal_gpio_set_out(HAND_DAP_SWCLK_PIN, true);
        hal_gpio_put(HAND_DAP_SWCLK_PIN, (value & HAND_DAP_PIN_SWCLK) != 0U);
    }
    if ((select & HAND_DAP_PIN_SWDIO) != 0U) {
        hal_gpio_set_out(HAND_DAP_SWDIO_PIN, true);
        hal_gpio_put(HAND_DAP_SWDIO_PIN, (value & HAND_DAP_PIN_SWDIO) != 0U);
    }

    uint32_t const start = hal_now_us();
    if (probe_time_reached(start, probe_deadline_us)) {
        hand_dap_stats_probe_deadline();
        probe_abort();
        return false;
    }
    uint32_t wait_remaining = wait_us;
    uint32_t const budget_left = probe_deadline_us - start;
    if (wait_remaining > budget_left) {
        wait_remaining = budget_left;
    }
    for (;;) {
        uint8_t const current = probe_read_pins();
        if ((current & select) == (value & select)) {
            break;
        }
        if (wait_remaining == 0U) {
            break;
        }
        uint32_t const elapsed = hal_now_us() - start;
        if (elapsed >= wait_remaining) {
            break;
        }
        if (hal_session_epoch() != probe_epoch) {
            hand_dap_stats_probe_epoch();
            probe_abort();
            return false;
        }
        if (hal_session_abort_generation() != probe_abort_generation) {
            hand_dap_stats_probe_abort_generation();
            probe_abort();
            return false;
        }
        if (probe_time_reached(hal_now_us(), probe_deadline_us)) {
            // SWJ_Pins wait is allowed to return the current value at the
            // command deadline, but the hardware must not keep running.
            break;
        }
        hal_delay_hint();
    }

    *result = probe_read_pins();
    if (!probe_connected_state) {
        hal_gpio_highz();
    }
    // While connected the SM stays disabled and the selected pads stay in SIO
    // mode at the requested levels. The next bit command calls
    // probe_resume_pio(), which restores the PIO function and idle state.
    return true;
}

bool probe_delay_us(uint32_t us) {
    if (us == 0U) {
        return true;
    }
    if (us > HAND_DAP_COMMAND_BUDGET_US) {
        return false;
    }
    uint32_t const start = hal_now_us();
    while ((uint32_t)(hal_now_us() - start) < us) {
        if (!probe_check()) {
            return false;
        }
        hal_delay_hint();
    }
    return true;
}
