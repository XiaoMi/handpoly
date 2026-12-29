/*
 * Copyright (C) 2026 Xiaomi Corporation
 *
 * SPDX-License-Identifier: Apache-2.0
 */

/*
 * Shared packet contract between the CMSIS-DAP protocol object and the USB
 * transport.
 *
 * Two real request slots and two real response slots. A slot is one logical
 * CMSIS-DAP frame, not one USB packet: the default frame is 64 bytes and the
 * optional 512-byte frame is carried as multiple 64-byte USB FS transactions.
 * The two slots are a hard pipeline/credit limit: queued + worker-busy +
 * response-waiting + IN-in-flight never exceeds HAND_DAP_PACKET_COUNT.
 * DAP_Info must report this value, not upstream DAP.c's ring-buffer fiction.
 */

#pragma once

#ifndef HAND_DAP_PACKET_SIZE
#define HAND_DAP_PACKET_SIZE (64U)
#endif

#if (HAND_DAP_PACKET_SIZE != 64U) && (HAND_DAP_PACKET_SIZE != 512U)
#error "HAND_DAP_PACKET_SIZE must be 64 or 512"
#endif

#define HAND_DAP_PACKET_COUNT (2U)
#define HAND_DAP_ID_INVALID (0xFFU)
#define HAND_DAP_ID_TRANSFER_ABORT (0x07U)
