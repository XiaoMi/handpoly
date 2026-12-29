/*
 * Copyright (C) 2026 Xiaomi Corporation
 *
 * SPDX-License-Identifier: Apache-2.0
 */

/*
 * USB configuration descriptor: the single place that lays out the composite
 * device (spec `device-identity`).
 *
 * Kept in a header so the descriptor bytes are laid out in one place. It needs
 * the TinyUSB descriptor macros and nothing else from the stack; port/usb.c
 * includes it for the device build.
 *
 * Layout, in descriptor order:
 *   IF0/IF1  control link CDC                 endpoints 0x83, 0x04, 0x84
 *   IF2      vendor reset interface (no endpoints)
 *   IF3      CMSIS-DAP vendor interface       endpoints 0x05, 0x85
 *   IF4/IF5  DUT serial CDC "UART"            endpoints 0x86, 0x06, 0x87
 *   IF6/IF7  board serial CDC "serial:0"      endpoints 0x88, 0x07, 0x89 (optional)
 */

#pragma once

#include "tusb.h"
#include "device/usbd.h"
#include "pico/usb_reset_interface.h"

#include "hand_usb_itf.h"
#include "usb_dap.h"

_Static_assert(HAND_USB_ITF_DAP == HAND_DAP_ITF,
               "HAND_USB_ITF_DAP must equal HAND_DAP_ITF (port/usb_dap.h)");

// Order of the TUD_CDC_DESCRIPTOR entries: the TinyUSB instance index.
#define HAND_USB_CDC_CTL (0U)
#define HAND_USB_CDC_UART (1U)
#define HAND_USB_CDC_SERIAL (2U)
#if HAND_BOARD_SERIAL0_CDC
#define HAND_USB_CDC_COUNT (3U)
#else
#define HAND_USB_CDC_COUNT (2U)
#endif

#define HAND_USB_EP_CTL_NOTIF (0x83U)
#define HAND_USB_EP_CTL_OUT (0x04U)
#define HAND_USB_EP_CTL_IN (0x84U)
#define HAND_USB_EP_UART_NOTIF (0x86U)
#define HAND_USB_EP_UART_OUT (0x06U)
#define HAND_USB_EP_UART_IN (0x87U)
#define HAND_USB_EP_SERIAL_NOTIF (0x88U)
#define HAND_USB_EP_SERIAL_OUT (0x07U)
#define HAND_USB_EP_SERIAL_IN (0x89U)
#define HAND_USB_EP_NOTIF_SIZE (8U)
#define HAND_USB_EP_BULK_SIZE (64U)

// String descriptor indices (desc_str[] in port/usb.c) and the interface names
// they carry.
#define HAND_USB_STR_ZERO (0U)
#define HAND_USB_STR_MANUF (1U)
#define HAND_USB_STR_PRODUCT (2U)
#define HAND_USB_STR_SERIAL (3U)
#define HAND_USB_STR_CDC_CTL (4U)
#define HAND_USB_STR_RESET (5U)
#define HAND_USB_STR_DAP (6U)
#define HAND_USB_STR_UART (7U)
#define HAND_USB_STR_SERIAL0 (8U)

#define HAND_USB_NAME_CTL "control"
#define HAND_USB_NAME_RESET "Reset"
#define HAND_USB_NAME_DAP "CMSIS-DAP"
#define HAND_USB_NAME_UART "UART"
#define HAND_USB_NAME_SERIAL0 "serial:0"

#define HAND_USB_RESET_DESC_LEN (9U)
#define HAND_USB_DAP_FUNC_DESC_LEN (9U + 2U * 7U)

#define HAND_USB_CONFIG_DESC_LEN                                                                   \
    (TUD_CONFIG_DESC_LEN + HAND_USB_CDC_COUNT * TUD_CDC_DESC_LEN + HAND_USB_RESET_DESC_LEN +       \
     HAND_USB_DAP_FUNC_DESC_LEN)

static const uint8_t hand_usb_config_desc[] = {
    TUD_CONFIG_DESCRIPTOR(1, HAND_USB_ITF_COUNT, HAND_USB_STR_ZERO, HAND_USB_CONFIG_DESC_LEN, 0,
                          250),
    TUD_CDC_DESCRIPTOR(HAND_USB_ITF_CDC_CTL, HAND_USB_STR_CDC_CTL, HAND_USB_EP_CTL_NOTIF,
                       HAND_USB_EP_NOTIF_SIZE, HAND_USB_EP_CTL_OUT, HAND_USB_EP_CTL_IN,
                       HAND_USB_EP_BULK_SIZE),
    // The SDK's reset descriptor row, spelled out here so this header does not
    // pull in pico/usb_reset_tusb.h's class-driver table (which a host test
    // would have to link). Same nine bytes as TUD_RPI_RESET_DESCRIPTOR.
    HAND_USB_RESET_DESC_LEN,
    TUSB_DESC_INTERFACE,
    HAND_USB_ITF_RESET,
    0,
    0,
    TUSB_CLASS_VENDOR_SPECIFIC,
    RESET_INTERFACE_SUBCLASS,
    RESET_INTERFACE_PROTOCOL,
    HAND_USB_STR_RESET,
    // CMSIS-DAP v2: vendor-specific interface, bulk OUT then bulk IN.
    9,
    TUSB_DESC_INTERFACE,
    HAND_USB_ITF_DAP,
    0,
    2,
    TUSB_CLASS_VENDOR_SPECIFIC,
    0,
    0,
    HAND_USB_STR_DAP,
    7,
    TUSB_DESC_ENDPOINT,
    HAND_DAP_EP_OUT,
    TUSB_XFER_BULK,
    U16_TO_U8S_LE(HAND_DAP_EP_SIZE),
    0,
    7,
    TUSB_DESC_ENDPOINT,
    HAND_DAP_EP_IN,
    TUSB_XFER_BULK,
    U16_TO_U8S_LE(HAND_DAP_EP_SIZE),
    0,
    // DUT serial CDC, appended after CMSIS-DAP.
    TUD_CDC_DESCRIPTOR(HAND_USB_ITF_UART, HAND_USB_STR_UART, HAND_USB_EP_UART_NOTIF,
                       HAND_USB_EP_NOTIF_SIZE, HAND_USB_EP_UART_OUT, HAND_USB_EP_UART_IN,
                       HAND_USB_EP_BULK_SIZE),
#if HAND_BOARD_SERIAL0_CDC
    TUD_CDC_DESCRIPTOR(HAND_USB_ITF_SERIAL, HAND_USB_STR_SERIAL0, HAND_USB_EP_SERIAL_NOTIF,
                       HAND_USB_EP_NOTIF_SIZE, HAND_USB_EP_SERIAL_OUT, HAND_USB_EP_SERIAL_IN,
                       HAND_USB_EP_BULK_SIZE),
#endif
};

#if HAND_BOARD_SERIAL0_CDC
_Static_assert(HAND_USB_ITF_SERIAL != HAND_USB_ITF_CDC_CTL &&
                   HAND_USB_ITF_SERIAL != HAND_USB_ITF_CDC_CTL + 1U &&
                   HAND_USB_ITF_SERIAL != HAND_USB_ITF_RESET &&
                   HAND_USB_ITF_SERIAL != HAND_USB_ITF_DAP &&
                   HAND_USB_ITF_SERIAL != HAND_USB_ITF_UART &&
                   HAND_USB_ITF_SERIAL != HAND_USB_ITF_UART + 1U &&
                   HAND_USB_ITF_SERIAL + 1U < HAND_USB_ITF_COUNT,
               "serial:0 CDC interfaces must not collide with another USB function");
#endif

_Static_assert(sizeof(hand_usb_config_desc) == HAND_USB_CONFIG_DESC_LEN,
               "config descriptor length mismatch");
_Static_assert(HAND_USB_CDC_COUNT <= CFG_TUD_CDC,
               "TinyUSB must be configured for every CDC instance this descriptor describes");
