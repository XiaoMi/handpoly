/*
 * Copyright (C) 2026 Xiaomi Corporation
 *
 * SPDX-License-Identifier: Apache-2.0
 */

/*
 * Explicit little-endian wire helpers shared by the DAP response builders.
 *
 * DAP responses are assembled byte by byte, never as struct copies (the wire
 * contract is documented in dap_capture.h / dap_query.h). This header is the
 * single definition of the little-endian u32 store; it replaces the identical
 * file-local copies that dap_capture.c, dap_profile.c and dap_query.c used to
 * carry.
 */

#pragma once

#include <stdint.h>

static inline void put_u32le(uint8_t *dst, uint32_t value) {
    dst[0] = (uint8_t)value;
    dst[1] = (uint8_t)(value >> 8U);
    dst[2] = (uint8_t)(value >> 16U);
    dst[3] = (uint8_t)(value >> 24U);
}
