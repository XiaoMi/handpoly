/*
 * Copyright (C) 2026 Xiaomi Corporation
 *
 * SPDX-License-Identifier: Apache-2.0
 */

/*
 * RAM placement for the SWD transport hot path.
 *
 * The CMSIS-DAP interpreter remains in flash. Only the bounded SW_DP bit/FIFO
 * polling layer is copied to RAM so core 0 does not keep fetching those loops
 * through the shared XIP path while core 1 runs the VM.
 *
 * The pico linker collects *(.time_critical*) into RAM (section_default_data),
 * so this does not put the whole image in RAM.
 */

#pragma once

#if defined(HAND_DAP_HOST) || !defined(__arm__)
#define HAND_DAP_RAM_FUNC
#else
#define HAND_DAP_RAM_FUNC __attribute__((section(".time_critical.dap")))
#endif
