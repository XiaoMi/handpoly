/* SPDX-License-Identifier: Apache-2.0 */
/* Copyright (C) 2026 Xiaomi Corporation */

INCLUDE "memmap_default.incl"

/* Stored data owns the 64 KB that starts at this ceiling, so the first store
   write that reuses a sector there would erase whatever the image had placed
   in it. Linking is the last point at which the overlap can be refused, and
   store_flash.c's static_assert pins this 68 * 1024 offset to the store
   region the board config derives, so the two cannot drift apart. */
ASSERT(__flash_binary_end <= ORIGIN(FLASH) + LENGTH(FLASH) - (68 * 1024),
       "image reaches into the reserved flash data region")
