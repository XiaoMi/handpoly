/*
 * Copyright (C) 2026 Xiaomi Corporation
 *
 * SPDX-License-Identifier: Apache-2.0
 */

/*
 * CMSIS-DAP v2 bulk interface (IF3) constants and core-0 transport entry point.
 *
 * No TinyUSB types here: usb.c only needs the descriptor layout numbers, and
 * the transport implementation lives in usb_dap.c.
 */

#pragma once

#include <stdbool.h>

#include "dap_packet.h"

#define HAND_DAP_ITF (3U)
#define HAND_DAP_EP_OUT (0x05U)
#define HAND_DAP_EP_IN (0x85U)
// USB FS bulk MPS is fixed at 64. The logical CMSIS-DAP frame may be 512 B;
// the DCD splits that one xfer into multiple 64-byte transactions.
#define HAND_DAP_EP_SIZE (64U)
#define HAND_DAP_DESC_LEN (9U + 2U * 7U) // interface + two endpoint descriptors

// Consume one completed OUT ingress record, one worker response, and/or start
// one IN transfer; also reconcile HALT/bus-reset endpoint state. The transport
// owns two real request/response credits and two OUT DMA buffers. Called from
// hand_ctl_poll() in core-0 IO-task context only; never from an ISR or core 1.
// The worker owns all DAP protocol state. Returns true if it moved a packet or
// armed an endpoint.
bool hand_dap_poll(void);
