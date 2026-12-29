/*
 * Copyright (C) 2026 Xiaomi Corporation
 *
 * SPDX-License-Identifier: Apache-2.0
 */

/*
 * The flash device the file store writes through: `hardware_flash` inside
 * `flash_safe_execute`, over the region the flash-layout spec reserves.
 *
 * Separate from port/file_store.h because that header must stay free of the SDK:
 * the device is what a board supplies. This header therefore names no SDK type
 * either.
 */

#pragma once

#include "file_store.h"

/*
 * The wait `flash_safe_execute` is given for each of its two phases: entering the
 * safe zone, and leaving it again. It bounds a stall of core 1's VM, so it is not the
 * exchange budget itself: the wire format's answer must still be written inside one
 * second when the safe zone cannot be entered at all.
 *
 * 100 ms per phase makes a handshake -- both phases -- cost 200 ms, and a request
 * makes at most three handshakes: one data sector's, plus the catalog writes that
 * invalidate a path before its bytes change and publish it once the last block
 * arrived. At most 600 ms of a request's second can therefore be spent waiting for
 * other cores, and the measured erase and page programs fit in the remaining 400 ms.
 */
#define HAND_STORE_FLASH_LOCKOUT_TIMEOUT_MS (100u)

// The device, ready to bind: hand_store_bind(hand_store_flash_device()) before
// hand_store_boot() and before any transfer can arrive.
const struct hand_store_device *hand_store_flash_device(void);
