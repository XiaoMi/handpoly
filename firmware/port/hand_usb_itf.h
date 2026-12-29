/*
 * Copyright (C) 2026 Xiaomi Corporation
 *
 * SPDX-License-Identifier: Apache-2.0
 */

#pragma once

#include "board_config.h"

#ifndef HAND_BOARD_SERIAL0_CDC
#define HAND_BOARD_SERIAL0_CDC (0)
#endif

#define HAND_USB_VID (0x2E8AU)
#define HAND_USB_PID (0x0009U)

#define HAND_USB_ITF_CDC_CTL (0U)
#define HAND_USB_ITF_RESET (2U)
#define HAND_USB_ITF_DAP (3U)
#define HAND_USB_ITF_UART (4U)
#define HAND_USB_ITF_SERIAL (6U)
#if HAND_BOARD_SERIAL0_CDC
#define HAND_USB_ITF_COUNT (8U)
#else
#define HAND_USB_ITF_COUNT (6U)
#endif

_Static_assert(HAND_USB_ITF_SERIAL != HAND_USB_ITF_CDC_CTL &&
                   HAND_USB_ITF_SERIAL != HAND_USB_ITF_CDC_CTL + 1U &&
                   HAND_USB_ITF_SERIAL != HAND_USB_ITF_RESET &&
                   HAND_USB_ITF_SERIAL != HAND_USB_ITF_DAP &&
                   HAND_USB_ITF_SERIAL != HAND_USB_ITF_UART &&
                   HAND_USB_ITF_SERIAL != HAND_USB_ITF_UART + 1U,
               "HAND_USB_ITF_SERIAL collides with another USB function");
#if HAND_BOARD_SERIAL0_CDC
_Static_assert(HAND_USB_ITF_COUNT > HAND_USB_ITF_SERIAL + 1U,
               "HAND_USB_ITF_COUNT must cover both serial:0 interfaces");
#endif
