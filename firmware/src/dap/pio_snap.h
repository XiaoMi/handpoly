/*
 * Copyright (C) 2026 Xiaomi Corporation
 *
 * SPDX-License-Identifier: Apache-2.0
 */

/*
 * Diagnostic PIO0 register snapshot (HAND_DAP_DIAGNOSTIC_CAPTURE only).
 *
 * Why this exists: the SWDIO pad can be high during the data phase either
 * because the target drives it or because this probe's PIO0 output enable is
 * still asserted. After a DPIDR read the SWD park leaves the probe driving
 * SWDIO high, so a snapshot taken after the transfer proves nothing. The
 * snapshot is therefore taken while probe_read_bits33() has queued both READ
 * commands and has not consumed the RX words yet: at that instant PIO0 is in
 * the data/parity dispatcher region and SWDIO must be an input.
 *
 * Limits of the evidence:
 *  - Reading 15 registers is a sequence of APB reads, not one atomic sample.
 *    DBG_PADOE/DBG_PADOUT and the IO_BANK status words are read first and
 *    back-to-back; the SM/GPIO configuration words follow, so fields may be
 *    tens of cycles apart (~1 bit period at 5 MHz).
 *  - The snapshot itself costs those cycles inside a wire-timed transfer, so
 *    it perturbs timing. It can show a direction state, it cannot prove a
 *    momentary drive, and it is not root-cause evidence on its own.
 */

#pragma once

#include <stdint.h>

#include "dap_ram.h"

/* 15 words, wire layout documented in dap_capture.h selector 4. */
#define HAL_PIO_SNAP_WORDS (15U)
#define HAL_PIO_SNAP_BYTES (HAL_PIO_SNAP_WORDS * 4U)

typedef struct {
    uint32_t w[HAL_PIO_SNAP_WORDS];
} hal_pio_snap_t;

/* Worker context, probe registers only: never touches the target. */
void HAND_DAP_RAM_FUNC hal_pio_snapshot_run(hal_pio_snap_t *out);
