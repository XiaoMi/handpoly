/*
 * Copyright (C) 2026 Xiaomi Corporation
 *
 * SPDX-License-Identifier: Apache-2.0
 */

/*
 * USB device: control link (CDC 0), reset interface, CMSIS-DAP, DUT serial port
 * (CDC 1), and the board's optional second serial port (CDC 2).
 *
 * No pico/tinyusb types here: tusb.h stays inside usb.c, so callers do not need
 * the TinyUSB include chain. (The qstr rule applies to mphalport.h, which
 * py/mphal.h pulls into that pass; this header is not on that chain.)
 */

#pragma once

#include <stdbool.h>
#include <stddef.h>
#include <stdint.h>

// Single source for the USB descriptor strings and the DAP_Info vendor/product responses.
#define HAND_USB_MANUFACTURER "HANDPoly"
#define HAND_USB_PRODUCT "HANDPoly"

// Counts wrong-core calls into the guarded entry points (hand_ctl_poll) --
// detected rather than merely greppable, since nothing prevents the call.
// Recorded in the core-1 diagnostic sample.
extern volatile uint32_t hand_core0_violations;
void hand_core0_guard(void);

void hand_usb_init(void);

// Control link (CDC 0): carries the host<->MCU protocol, which port/ctl_proto.c
// answers from the runs hand_ctl_read() returns. Served by hand_ctl_poll() from
// core 0's io task, never from the VM.
// The same poll also moves IF3 CMSIS-DAP endpoint traffic between TinyUSB and
// the session mailbox (port/usb_dap.c); the DAP worker runs the protocol.

// Board-unique USB serial string, filled once by hand_usb_init() before
// TinyUSB starts. Core 0 only; used by the USB string descriptor and by the
// DAP_Info serial-number response.
const char *hand_usb_serial_string(void);

// Service the control link: pump TinyUSB, hand every received run to the
// transport's input ring, flush the output serializer once, and service the DAP
// query transport. Returns true if it did any work, which the core-0 task uses
// to decide whether to sleep at all (drain-until-idle, so a busy link never
// waits a tick).
bool hand_ctl_poll(void);

bool hand_ctl_connected(void);

// One bounded round of the DUT serial port (CDC 1): DUT bytes to the host,
// host bytes to the DUT, discarding while the lines are not lent. Called from
// hand_ctl_poll() every pass, independent of the control link's state. Core 0
// only; never waits.
bool hand_uart_bridge_pump(void);

// Copies out what the transport has buffered, in received order. The io task
// drains this until it returns zero, because the end of a read is not the end of a
// frame: only an empty drain tells a gap the transport left from bytes still
// arriving.
size_t hand_ctl_read(void *buf, size_t len);

// Queue one whole output. All-or-nothing: true means the whole output was
// queued and nothing else can be written between its bytes; false means none of
// it was queued and the output-drop counter advanced. A slow host therefore
// delays the output but never splits it. hand_ctl_emit() also accepts an empty
// output as a no-op: true, nothing queued, no counter advanced (see
// port/ctl_link.h), so true is not a promise of bytes on the wire.
//
// port/ctl_proto.c calls this once per answer, which is what keeps a response
// whole: a producer that queued field by field would let another producer split
// the message.
bool hand_ctl_emit(const void *buf, size_t len);

// The drop counters: received bytes the input buffer could not take, and
// outputs the serializer refused. Both only increase while the firmware runs
// and wrap at 32 bits. port/ctl_proto.c reads the input counter as the trigger
// for a gap the transport left; the output counter has no reader yet, so a
// refused answer is counted and otherwise silent.
uint32_t hand_ctl_input_drops(void);
uint32_t hand_ctl_output_drops(void);
