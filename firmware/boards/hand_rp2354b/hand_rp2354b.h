#/* SPDX-License-Identifier: Apache-2.0 */
#/* Copyright (C) 2026 Xiaomi Corporation */
#/* CMake include() and the C compiler both read this file: a bare '#' line is not a
#    C directive and a block comment is not a CMake comment, so the notice is a null
#    directive carrying a block comment. */

pico_board_cmake_set(PICO_PLATFORM, rp2350)
#define PICO_RP2350A 0
#define PICO_BOOT_STAGE2_CHOOSE_W25Q080 1
#ifndef PICO_FLASH_SPI_CLKDIV
#define PICO_FLASH_SPI_CLKDIV 2
#endif
    pico_board_cmake_set(PICO_FLASH_SIZE_BYTES, (2 * 1024 * 1024))
#ifndef PICO_FLASH_SIZE_BYTES
#define PICO_FLASH_SIZE_BYTES (2 * 1024 * 1024)
#endif
        pico_board_cmake_set_default(PICO_RP2350_A2_SUPPORTED, 1)
#ifndef PICO_RP2350_A2_SUPPORTED
#define PICO_RP2350_A2_SUPPORTED 1
#endif
