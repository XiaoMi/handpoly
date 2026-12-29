/*
 * Copyright (C) 2026 Xiaomi Corporation
 *
 * SPDX-License-Identifier: Apache-2.0
 */

/*
 * TinyUSB configuration. Replaces the pico-sdk's own copy (port/ comes first
 * in the include path) because we need more than the SDK's single CDC instance;
 * CFG_TUSB_MCU,
 * CFG_TUSB_OS and CFG_TUSB_DEBUG come from the tinyusb_device link flags.
 */

#pragma once

#include "board_config.h"

#ifndef HAND_BOARD_SERIAL0_CDC
#define HAND_BOARD_SERIAL0_CDC (0)
#endif

#define CFG_TUSB_RHPORT0_MODE (OPT_MODE_DEVICE)

// 0 = control link, 1 = DUT serial port, 2 = optional board serial port
// (port/usb_desc.h and port/usb.c). FIFOs are per instance.
#if HAND_BOARD_SERIAL0_CDC
#define CFG_TUD_CDC (3)
#else
#define CFG_TUD_CDC (2)
#endif
#define CFG_TUD_CDC_RX_BUFSIZE (256)
#define CFG_TUD_CDC_TX_BUFSIZE (256)
// One endpoint transfer holds exactly one full-speed packet. TinyUSB hands an
// OUT transfer to the receive FIFO only when the transfer completes, and a bulk
// OUT transfer completes on its own length or on a short packet: a transfer that
// spans several packets therefore strands a full-packet tail. A run of whole
// 64-byte packets that stops before the transfer length sits in the endpoint
// buffer, invisible to tud_cdc_n_available(), until one more byte arrives --
// that was the stall. The add-file-store bench found it: 64-, 128- and 192-byte
// frames went unanswered while that bench's sweep saw 63, 65, 127, 129, 191 and
// 193 answered, recorded there as an open finding in the archived change
// 2026-11-12-add-file-store. This change's own bench covers 64, 128, 192 and 63,
// 65, 127. The rule behind it generalises: every frame length whose remainder
// modulo 256 is 64, 128 or 192 stalls the same way. One packet per transfer
// completes on every packet, so a frame is answered on its last byte whatever
// its length.
//
// The FIFOs stay at 256: that is the buffer the io task drains, not a
// per-transfer budget -- one wakeup reads up to 32 x CFG_TUD_CDC_EP_BUFSIZE, so
// it can drain the whole FIFO either way, and shrinking the FIFO would cost
// buffering rather than latency. The transfer must still not exceed
// CFG_TUD_CDC_RX_BUFSIZE, because cdc_device.c re-arms the OUT endpoint only when
// the FIFO has room for a whole transfer (port/usb.c asserts it).
//
// One packet per transfer costs a completion callback per 64 bytes, in both
// directions. Measured on the bench (board DD8FF4B190955835, five rounds, median
// of the round-trip answer times, each carrying 4096 data bytes): a maximally
// sized fs.put -- one 4096-byte block in a 4200-byte request frame -- answered in
// 127.2 ms before and 131.1 ms after (the store's flash erase dominates that
// path), and a 4096-byte fs.get answered in 7.4 ms before and 10.1 ms after. The
// cost lands on the device-to-host path, where this transfer size is the only
// lever. On the host-to-device path the separate lever is the input ring's
// capacity: the io task's read buffer is CFG_TUD_CDC_EP_BUFSIZE itself
// (port/usb.c), so it moves with this define rather than beside it.
#define CFG_TUD_CDC_EP_BUFSIZE (64)

// tud_task() only ever runs in core-0 thread context (this pump, plus pico
// stdio's char I/O), so nothing drains the queue while the pump is busy -- a
// full queue drops silently (the tinyusb default is tight).
#define CFG_TUD_TASK_QUEUE_SZ (32)

// The reset interface and CMSIS-DAP IF3 are application class drivers returned
// by usbd_app_driver_get_cb() (port/usb_dap.c), not tinyusb's vendor driver --
// keep CFG_TUD_VENDOR off so the built-in byte-stream driver cannot claim them.
#define CFG_TUD_VENDOR (0)
