/*
 * Copyright (C) 2026 Xiaomi Corporation
 *
 * SPDX-License-Identifier: Apache-2.0
 */

/*
 * Diagnostic PIO0 register snapshot implementation.
 *
 * Compiled only with HAND_DAP_DIAGNOSTIC_CAPTURE. Reads probe-side registers
 * only (PIO0 and the RP2350 IO mux/pads); the SWD target is not addressed.
 *
 * Read order matters: the output-enable/latch pair plus the two pin status
 * words are read first and back-to-back, then the SM address and its config
 * words, then the remaining pin configuration. Every field is a live hardware
 * sample; the whole sequence spans a few tens of cycles (see pio_snap.h).
 */

#include "pio_snap.h"

#include "hardware/pio.h"
#include "hardware/structs/io_bank0.h"
#include "hardware/structs/pads_bank0.h"

#include "probe.h" /* HAND_DAP_SWCLK_PIN / HAND_DAP_SWDIO_PIN */

/* PIO0 belongs to the probe (cap uses PIO1); the SM is whichever of the four
 * is enabled, which is how probe_hal_rp2350.c leaves it while clocking. */
#define HAL_PIO_SNAP_PIO (pio0)
#define HAL_PIO_SNAP_SM_COUNT (4U)

void HAND_DAP_RAM_FUNC hal_pio_snapshot_run(hal_pio_snap_t *out) {
    if (out == NULL) {
        return;
    }
    PIO const pio = HAL_PIO_SNAP_PIO;

    /* Direction and pad level first, immediately followed by the pin mux
     * status they must be interpreted against. */
    uint32_t const padoe = pio->dbg_padoe;
    uint32_t const padout = pio->dbg_padout;
    uint32_t const clk_status = io_bank0_hw->io[HAND_DAP_SWCLK_PIN].status;
    uint32_t const dio_status = io_bank0_hw->io[HAND_DAP_SWDIO_PIN].status;
    uint32_t const ctrl = pio->ctrl;

    /* Enabled SM = the one clocking; pick the highest enabled index so a
     * stale lower SM cannot mask it. */
    unsigned sm = 0U;
    for (unsigned i = HAL_PIO_SNAP_SM_COUNT; i-- > 0U;) {
        if ((ctrl & (1U << i)) != 0U) {
            sm = i;
            break;
        }
    }

    out->w[0] = ctrl; /* SM_ENABLE etc. */
    out->w[1] = pio->gpiobase;
    out->w[2] = padoe;            /* DBG_PADOE */
    out->w[3] = padout;           /* DBG_PADOUT */
    out->w[4] = pio->sm[sm].addr; /* PC */
    out->w[5] = pio->sm[sm].pinctrl;
    out->w[6] = pio->sm[sm].shiftctrl;
    out->w[7] = pio->sm[sm].execctrl;
    out->w[8] = pio->sm[sm].clkdiv;
    out->w[9] = io_bank0_hw->io[HAND_DAP_SWCLK_PIN].ctrl; /* FUNCSEL... */
    out->w[10] = clk_status;                              /* IN/OUT/OE-TOPAD */
    out->w[11] = io_bank0_hw->io[HAND_DAP_SWDIO_PIN].ctrl;
    out->w[12] = dio_status;
    out->w[13] = pads_bank0_hw->io[HAND_DAP_SWCLK_PIN]; /* IE/OD/PUE/PDE */
    out->w[14] = pads_bank0_hw->io[HAND_DAP_SWDIO_PIN];
}
