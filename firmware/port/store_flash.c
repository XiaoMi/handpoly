/*
 * Copyright (C) 2026 Xiaomi Corporation
 *
 * SPDX-License-Identifier: Apache-2.0
 */

/*
 * The flash device behind the file store.
 *
 * `hardware_flash` erases and programs with XIP off, so the call has to run from RAM
 * and no code or data may be read from flash while it runs: the rewrite callback is
 * `__not_in_flash_func`, and the bytes it programs are the store's RAM sector buffer.
 * A sector is erased and programmed inside that one callback, so a sector costs one
 * entry to the safe zone rather than two. `flash_safe_execute` is what stops the other
 * core first; core 1
 * registers itself as stoppable with `flash_safe_execute_core_init()` as the first
 * statement of hand_vm_main() (src/main.c), before any VM code runs, so a write can
 * never find core 1 somewhere it cannot be stopped.
 *
 * Every address is a flash offset, the numbers the flash-layout spec reserves, and
 * that region is the only one this device accepts: the store computes its own
 * addresses, so a refusal here would be a firmware defect rather than a host error.
 *
 * `flash_safe_execute` waits up to HAND_STORE_FLASH_LOCKOUT_TIMEOUT_MS for each of
 * its two phases -- entering the safe zone and leaving it again -- and a phase that
 * times out is reported to the store as a failed rewrite, which the store answers and
 * does not retry. The bound is 100 ms rather than the second the exchange budget
 * allows, because the answer must still be written inside that budget when the safe
 * zone cannot be entered at all: both phases of all three of a request's handshakes
 * have to fit in the second alongside the rewrite work and the answer.
 */

#include <stdbool.h>
#include <stddef.h>
#include <stdint.h>
#include <string.h>

#include "hardware/flash.h"
#include "pico/flash.h"
#include "pico/stdlib.h"

#include "file_store.h"
#include "store_flash.h"

static_assert(PICO_FLASH_SIZE_BYTES == HAND_BOARD_FLASH_SIZE_BYTES,
              "the board header's flash size and board_config.h disagree");
static_assert(HAND_BOARD_FLASH_SIZE_BYTES >= (68u * 1024u) &&
                  (HAND_BOARD_FLASH_SIZE_BYTES % HAND_STORE_SECTOR_SIZE) == 0u,
              "the target board's flash cannot hold the reserved data region");
static_assert((HAND_BOARD_FLASH_SIZE_BYTES - HAND_STORE_CATALOG_A_ADDR) == (68u * 1024u),
              "the store region and the linker's reserved region disagree");

struct flash_job {
    uint32_t addr;      // flash offset
    const uint8_t *src; // RAM only: the store's sector buffer
    size_t len;         // always a whole sector
};

// Runs with XIP off. Nothing reachable from here may live in flash or read it: the
// job is on the caller's stack and its source is the store's .bss buffer. The erase
// and the program are here, in one callback, which is what makes a sector cost one
// safe-zone handshake instead of two.
static void __not_in_flash_func(flash_job_run)(void *param) {
    const struct flash_job *const job = param;
    flash_range_erase(job->addr, FLASH_SECTOR_SIZE);
    flash_range_program(job->addr, job->src, job->len);
}

// The same predicate the store checks with, not a copy of it: two implementations
// would disagree at a boundary sooner or later, and this is the last line of defence
// behind the store's own check, so it must say the same thing.
static bool region_contains(uint32_t addr, size_t len) {
    return hand_store_address_inside(addr, len);
}

// One sector, one entry to the safe zone, one attempt: the erase and the program are
// both inside flash_job_run, so a timeout abandons the sector rather than leaving the
// store to pay a second handshake for it.
static bool store_flash_rewrite(void *ctx, uint32_t addr, const uint8_t *src, size_t len) {
    (void)ctx;
    if (!region_contains(addr, len) || len != HAND_STORE_SECTOR_SIZE) {
        return false;
    }
    struct flash_job job = {.addr = addr, .src = src, .len = len};
    return flash_safe_execute(flash_job_run, &job, HAND_STORE_FLASH_LOCKOUT_TIMEOUT_MS) == PICO_OK;
}

// A read is an ordinary XIP load: with XIP on, the region is memory-mapped at the
// same offset plus XIP_BASE, and hardware_flash flushes the cache when it leaves a
// write, so a read after a write sees the new bytes.
static bool store_flash_read(void *ctx, uint32_t addr, uint8_t *dst, size_t len) {
    (void)ctx;
    if (!region_contains(addr, len)) {
        return false;
    }
    memcpy(dst, (const void *)(uintptr_t)(XIP_BASE + addr), len);
    return true;
}

const struct hand_store_device *hand_store_flash_device(void) {
    // No record hook: on the board the region's addresses are everything the store
    // already decides, and a write that fails is answered rather than observed.
    static const struct hand_store_device device = {
        .rewrite = store_flash_rewrite,
        .read = store_flash_read,
        .record = NULL,
        .ctx = NULL,
    };
    return &device;
}
