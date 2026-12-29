/*
 * Copyright (C) 2026 Xiaomi Corporation
 *
 * SPDX-License-Identifier: Apache-2.0
 */

/*
 * CMSIS-DAP configuration for hand-fw: SWD only, PIO backend.
 *
 * Adapted from the CMSIS-DAP DAP_config.h template
 * (Copyright (c) 2013-2021 ARM Limited, Apache-2.0) and the Raspberry Pi
 * debugprobe configuration:
 *   https://github.com/raspberrypi/debugprobe
 *   commit 262f9625d75a2bad8d76cc228ee5e21ca3a64d3a
 *
 * Scope: CMSIS-DAP v2 over USB bulk, SWD only, GPIO16 = SWCLK and
 * GPIO17 = SWDIO. There is no JTAG, SWO, target UART, MSC, HID, nRESET, or
 * nTRST. The PIO backend is src/dap/probe.c; the wrapper is
 * src/dap/dap_query.c. DAP.c is unmodified upstream except for the wrapper's
 * post-processing of Info values and its command validation.
 *
 * The actual SWJ_Pins implementation lives in dap_query.c/probe.c and pauses
 * the PIO before touching a pad. The PIN_* hooks below exist only because
 * upstream DAP.c still compiles its own SWJ_Pins routine; our wrapper never
 * routes a request there. They are deliberately inert instead of pretending to
 * drive nonexistent pins. DAP.c's final SWDIO output-enable after a whole
 * SWD_Sequence is performed once by dap_query.c, not by an inert hook and not
 * inside each DIN segment.
 */

#pragma once

#include <stdint.h>

#include "cmsis_compiler.h"
#include "dap_packet.h"

// Clock of the debug unit. The PIO backend does not use the CMSIS bit-bang
// clock_delay value; it sets the PIO divider directly from the requested Hz.
// RP2350 default is 150 MHz.
#define CPU_CLOCK (150000000U)
#define IO_PORT_WRITE_CYCLES (2U)

// SWD only. No JTAG, SWO, target UART, MSC, or HID.
#define DAP_SWD (1)
#define DAP_JTAG (0)
#define DAP_JTAG_DEV_CNT (1U)
#define DAP_DEFAULT_PORT (1U) // DAP_PORT_SWD
#define DAP_DEFAULT_SWJ_CLOCK (1000000U)

// Two real request/response packet slots. dap_query.c reports this honest
// value because upstream DAP_Info subtracts two from DAP_PACKET_COUNT.
#define DAP_PACKET_SIZE HAND_DAP_PACKET_SIZE
#define DAP_PACKET_COUNT HAND_DAP_PACKET_COUNT

#define SWO_UART (0)
#define SWO_UART_MAX_BAUDRATE (0U)
#define SWO_MANCHESTER (0)
#define SWO_BUFFER_SIZE (0U)
#define SWO_STREAM (0)

// No timestamp source is wired in this step; the capability bit stays clear.
#define TIMESTAMP_CLOCK (0U)

// Identity strings are supplied by port/usb_dap.c from the same USB identity
// (vendor/product and the board-unique serial). DAP.c calls these helpers.
extern uint8_t hand_dap_get_vendor_string(char *str);
extern uint8_t hand_dap_get_product_string(char *str);
extern uint8_t hand_dap_get_serial_string(char *str);

#define TARGET_DEVICE_FIXED (0)
#define TARGET_DEVICE_VENDOR ""
#define TARGET_DEVICE_NAME ""
#define TARGET_BOARD_VENDOR ""
#define TARGET_BOARD_NAME ""

__STATIC_INLINE uint8_t DAP_GetVendorString(char *str) { return hand_dap_get_vendor_string(str); }

__STATIC_INLINE uint8_t DAP_GetProductString(char *str) { return hand_dap_get_product_string(str); }

__STATIC_INLINE uint8_t DAP_GetSerNumString(char *str) { return hand_dap_get_serial_string(str); }

__STATIC_INLINE uint8_t DAP_GetTargetDeviceVendorString(char *str) {
    (void)str;
    return 0U;
}

__STATIC_INLINE uint8_t DAP_GetTargetDeviceNameString(char *str) {
    (void)str;
    return 0U;
}

__STATIC_INLINE uint8_t DAP_GetTargetBoardVendorString(char *str) {
    (void)str;
    return 0U;
}

__STATIC_INLINE uint8_t DAP_GetTargetBoardNameString(char *str) {
    (void)str;
    return 0U;
}

__STATIC_INLINE uint8_t DAP_GetProductFirmwareVersionString(char *str) {
    (void)str;
    return 0U;
}

// --- upstream DAP.c compile hooks -----------------------------------------
// dap_query.c handles Connect/Disconnect/SWJ_Pins/ResetTarget itself, so these
// hooks are unreachable from validated requests. Keep them side-effect free:
// if a future bug routes upstream DAP.c here, it cannot silently drive the
// target or claim PIO outside the worker's connection state.

__STATIC_INLINE void PORT_JTAG_SETUP(void) {}
__STATIC_INLINE void PORT_SWD_SETUP(void) {}
__STATIC_INLINE void PORT_OFF(void) {}

__STATIC_FORCEINLINE uint32_t PIN_SWCLK_TCK_IN(void) { return 0U; }
__STATIC_FORCEINLINE void PIN_SWCLK_TCK_SET(void) {}
__STATIC_FORCEINLINE void PIN_SWCLK_TCK_CLR(void) {}

__STATIC_FORCEINLINE uint32_t PIN_SWDIO_TMS_IN(void) { return 0U; }
__STATIC_FORCEINLINE void PIN_SWDIO_TMS_SET(void) {}
__STATIC_FORCEINLINE void PIN_SWDIO_TMS_CLR(void) {}

__STATIC_FORCEINLINE uint32_t PIN_SWDIO_IN(void) { return 0U; }
__STATIC_FORCEINLINE void PIN_SWDIO_OUT(uint32_t bit) { (void)bit; }
__STATIC_FORCEINLINE void PIN_SWDIO_OUT_ENABLE(void) {}
__STATIC_FORCEINLINE void PIN_SWDIO_OUT_DISABLE(void) {}

__STATIC_FORCEINLINE uint32_t PIN_TDI_IN(void) { return 0U; }
__STATIC_FORCEINLINE void PIN_TDI_OUT(uint32_t bit) { (void)bit; }

__STATIC_FORCEINLINE uint32_t PIN_TDO_IN(void) { return 0U; }

__STATIC_FORCEINLINE uint32_t PIN_nTRST_IN(void) { return 1U; }
__STATIC_FORCEINLINE void PIN_nTRST_OUT(uint32_t bit) { (void)bit; }

// No nRESET wire. A read reports the line high (not asserted); the validated
// SWJ_Pins path rejects attempts to drive it low.
__STATIC_FORCEINLINE uint32_t PIN_nRESET_IN(void) { return 1U; }
__STATIC_FORCEINLINE void PIN_nRESET_OUT(uint32_t bit) { (void)bit; }

__STATIC_INLINE void LED_CONNECTED_OUT(uint32_t bit) { (void)bit; }
__STATIC_INLINE void LED_RUNNING_OUT(uint32_t bit) { (void)bit; }

__STATIC_INLINE uint32_t TIMESTAMP_GET(void) { return 0U; }

__STATIC_INLINE void DAP_SETUP(void) {}

// ResetTarget is intercepted by dap_query.c and returns DAP_ERROR with execute
// flag 0. This hook must never pretend the unconnected reset line was driven.
__STATIC_INLINE uint8_t RESET_TARGET(void) { return 0U; }
