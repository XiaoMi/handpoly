/*
 * Copyright (C) 2026 Xiaomi Corporation
 *
 * SPDX-License-Identifier: Apache-2.0
 */

#pragma once
/*
 * REPL byte plumbing: two SPSC rings between the REPL stream side (core 0) and
 * MicroPython's stdio HAL (core 1). See stdio_bridge.c for the policy.
 */

#include <stdbool.h>
#include <stddef.h>
#include <stdint.h>

// Must run before any other call here (main() calls it before hand_usb_init()).
void hand_stdio_bridge_init(void);

// Core 0 only, driven by the REPL control stream.
void hand_stdio_bridge_stream_open(void);
void hand_stdio_bridge_stream_close(void);
size_t hand_stdio_bridge_stdin_push(const uint8_t *bytes, size_t len);
bool hand_stdio_bridge_stdout_pump(uint8_t buffer);

// Core 1 side (MicroPython's HAL).
uint32_t hand_stdio_bridge_rx_ready(void);
uint32_t hand_stdio_bridge_read(void *buf, uint32_t len);
uint32_t hand_stdio_bridge_write(const void *buf, uint32_t len);

// Bytes the bridge gave up on: nobody attached while the ring was full, the
// stall latch is set and one service round freed nothing, or the host made no
// progress for HAND_STDIO_STALL_MS.
uint32_t hand_stdio_bridge_dropped(void);

// Bytes taken from the REPL stream so far (diagnostics).
uint32_t hand_stdio_bridge_rx_total(void);

// Bytes discarded because the input ring was full (the stream keeps flowing
// anyway, so that Ctrl-C behind a large paste stays reachable).
uint32_t hand_stdio_bridge_rx_dropped(void);

// Consume the latest extracted interrupt event (core 1 only). Repeated events
// coalesce until polled; events from an older setter epoch or while disabled
// are discarded. An incomplete publication is left pending for the next poll.
// Out-of-band events stay reachable even when the stdin ring is full.
bool hand_stdio_bridge_take_interrupt(void);

// Which byte to extract (MP's mp_interrupt_char, -1 when Python is not
// executing). Core 1 publishes changes immediately, starting a new epoch, so an
// in-flight old pump cannot interrupt a later execution. Reasserting the same
// byte preserves pending events; execution boundaries disable the selector.
void hand_stdio_bridge_set_interrupt_char(int c);
