/*
 * Copyright (C) 2026 Xiaomi Corporation
 *
 * SPDX-License-Identifier: Apache-2.0
 */

/*
 * The file store: the catalog, contiguous runs, capacity, refusal and abandonment.
 * docs/file-store.md describes the layout and the rules; the file-store spec is the
 * authority for them, and this file is only their implementation.
 *
 * Two rules shape the whole of it. The catalog is the entire inventory, so a
 * transfer's metadata writes are exactly two -- the invalidation and the publish --
 * and every block in between is one erase and one program of the sector it already
 * sits on. And the flash is behind a device interface, so nothing here knows how a
 * sector is erased.
 *
 * Single-threaded by construction (core 0's io task), so the catalog, the transfer
 * and the RAM sector buffer are file-scope statics: the io task's stack is 4 KB,
 * and nothing here allocates.
 */

#include <stdbool.h>
#include <stddef.h>
#include <stdint.h>
#include <string.h>

#include "file_store.h"

// The free text of the last refusal. Long enough for an operation, an address and
// a clause; a fixed buffer because nothing here allocates, and refused writes are
// rare enough that formatting cost does not matter.
#define MESSAGE_MAX (64u)

struct entry {
    uint8_t state; // HAND_STORE_ENTRY_FREE or HAND_STORE_ENTRY_PUBLISHED
    uint8_t run_start;
    uint8_t run_count;
    uint32_t size;
    uint8_t path_len;
    uint8_t path[HAND_STORE_PATH_MAX];
};

struct catalog {
    uint32_t sequence; // the higher of two copies is the newer one
    int8_t copy;       // 0 = A, 1 = B, -1 = no copy on flash is recognizable
    struct entry entry[HAND_STORE_MAX_ENTRIES];
};

// What the flash holds, and the copy being built for the next catalog write. One
// transfer runs at a time, so one working copy is enough.
static struct catalog current;
static struct catalog staged;

static struct hand_store_device device;
static bool device_bound;

// The RAM program source: the callback that runs with XIP off may read RAM only,
// so the block is copied here before the call (port/store_flash.c). 4-byte aligned
// because the flash API writes whole words.
static _Alignas(4) uint8_t sector[HAND_STORE_SECTOR_SIZE];

// The transfer in flight, if any. It holds the run it was given, because the
// catalog does not: after the invalidation the path's entry is free, and only the
// publish puts the run back into a catalog entry.
static struct {
    bool active;
    uint8_t run_start;
    uint8_t run_count;
    uint32_t size;
    uint32_t next_offset;
    uint8_t path_len;
    uint8_t path[HAND_STORE_PATH_MAX];
} transfer;

static char message[MESSAGE_MAX];
static struct hand_store_listing listing[HAND_STORE_MAX_ENTRIES];

/* Messages and statuses. FULL always carries a message: either a capacity clause
 * or the address a refused operation named. */

static void message_set(const char *text) {
    size_t len = strlen(text);
    if (len >= sizeof message) {
        len = sizeof message - 1u;
    }
    memcpy(message, text, len);
    message[len] = '\0';
}

// "flash: <op> refused at 0x<8 hex digits>", written without stdio: this path runs on
// the io task and the text is what an operator reads, not a log line. There are two
// operations to name -- a sector rewrite, which is its erase and its program, and a
// read.
static void message_flash_refusal(const char *op, uint32_t addr) {
    static const char digits[] = "0123456789ABCDEF";
    size_t at = 0;
    for (const char *p = "flash: "; *p != '\0'; p++) {
        message[at++] = *p;
    }
    for (const char *p = op; *p != '\0'; p++) {
        message[at++] = *p;
    }
    for (const char *p = " refused at 0x"; *p != '\0'; p++) {
        message[at++] = *p;
    }
    for (int shift = 28; shift >= 0; shift -= 4) {
        message[at++] = digits[(addr >> shift) & 0x0Fu];
    }
    message[at] = '\0';
}

// A transfer the store cannot take. The kind is store-full for a capacity fault
// and for a failed flash operation alike: a host's next step is the same, and a
// write that cannot be completed is answered rather than given a state of its own
// (docs/file-store.md).
static enum hand_store_status answer_full(void) { return HAND_STORE_FULL; }

static enum hand_store_status fail_full(const char *text) {
    message_set(text);
    return answer_full();
}

static enum hand_store_status fail_invalid(const char *text) {
    message_set(text);
    return HAND_STORE_INVALID;
}

/* The device, one wrapper per operation, so every call the store makes is
 * observable by the record hook and no path reaches the flash without one. The
 * region check comes first: an address outside it is refused here, so not even the
 * record hook hears about it, and port/store_flash.c repeats the check as the last
 * line of defence (docs/file-store.md). */

bool hand_store_address_inside(uint32_t addr, size_t len) {
    // The base is inclusive and the end is not, and a length of zero is not a
    // write or a read: nothing the store issues is empty, so an empty span means the
    // address did not come from an operation.
    if (len == 0u) {
        return false;
    }
    if (addr < HAND_STORE_CATALOG_A_ADDR || addr >= HAND_STORE_END_ADDR) {
        return false;
    }
    return len <= (size_t)(HAND_STORE_END_ADDR - addr);
}

#ifdef HAND_STORE_TEST_SEAM
bool hand_store_write_sector(uint32_t addr) {
#else
static bool hand_store_write_sector(uint32_t addr) {
#endif
    if (!device_bound || device.rewrite == NULL ||
        !hand_store_address_inside(addr, HAND_STORE_SECTOR_SIZE)) {
        message_flash_refusal("rewrite", addr);
        return false;
    }
    if (device.record != NULL) {
        device.record(device.ctx, HAND_STORE_OP_REWRITE, addr, HAND_STORE_SECTOR_SIZE);
    }
    if (device.rewrite(device.ctx, addr, sector, HAND_STORE_SECTOR_SIZE)) {
        return true;
    }
    // The device would not take it: the message still names the operation and the
    // address, so an operator sees the same text whichever way the write failed.
    message_flash_refusal("rewrite", addr);
    return false;
}

static bool device_read(uint32_t addr, uint8_t *dst, size_t len) {
    if (!device_bound || device.read == NULL || !hand_store_address_inside(addr, len)) {
        return false;
    }
    if (device.record != NULL) {
        device.record(device.ctx, HAND_STORE_OP_READ, addr, len);
    }
    return device.read(device.ctx, addr, dst, len);
}

// One sector, one attempt, one handshake: `sector` already holds what the sector
// should contain, and the device erases and programs it inside a single entry to its
// safe zone. A retry would cost a second handshake for a sector that is almost
// certainly not going to take the write, and the answer must fit the wire format's
// exchange budget. hand_store_write_sector() sets the refusal message itself.
static bool sector_rewrite(uint32_t addr) { return hand_store_write_sector(addr); }

/* The catalog image: 8 header bytes then sixteen fixed-size entries, which is what
 * makes a copy writable from RAM and readable without a scan. */

static uint32_t load_u32(const uint8_t *src) {
    return (uint32_t)src[0] | ((uint32_t)src[1] << 8) | ((uint32_t)src[2] << 16) |
           ((uint32_t)src[3] << 24);
}

static void store_u32(uint8_t *dst, uint32_t value) {
    dst[0] = (uint8_t)value;
    dst[1] = (uint8_t)(value >> 8);
    dst[2] = (uint8_t)(value >> 16);
    dst[3] = (uint8_t)(value >> 24);
}

static unsigned run_count_for(uint32_t size) {
    return (unsigned)((size + HAND_STORE_SECTOR_SIZE - 1u) / HAND_STORE_SECTOR_SIZE);
}

static bool run_within_region(unsigned start, unsigned count) {
    return start <= HAND_STORE_DATA_SECTORS && count <= HAND_STORE_DATA_SECTORS - start;
}

// What makes an entry a file rather than a torn program or a stale byte: a run
// inside the data region, a run count that matches the size, and a path that could
// name one file. A copy this store wrote always passes; a copy that fails is not
// repaired, its entry is dropped from the in-memory copy only.
static bool entry_structurally_valid(const struct entry *e) {
    if (e->path_len == 0u || (unsigned)e->path_len > HAND_STORE_PATH_MAX) {
        return false;
    }
    if (e->path[0] != '/') {
        return false;
    }
    // A stored path is text, like a path on the wire: an entry holding bytes that are
    // not UTF-8 would be listed later as a CBOR text string that is not text, so it is
    // not adopted at all.
    if (hand_store_utf8_prefix(e->path, e->path_len, e->path_len) != e->path_len) {
        return false;
    }
    if ((unsigned)e->run_count != run_count_for(e->size)) {
        return false;
    }
    return run_within_region(e->run_start, e->run_count);
}

static uint32_t catalog_addr(int8_t copy) {
    return copy == 0 ? HAND_STORE_CATALOG_A_ADDR : HAND_STORE_CATALOG_B_ADDR;
}

static void catalog_clear(struct catalog *c) {
    memset(c, 0, sizeof *c);
    c->copy = -1;
}

// Reads one copy and adopts only what is recognizable in it. Returns false when the
// sector does not hold this store's catalog at all.
static bool catalog_load(int8_t copy, struct catalog *out) {
    if (!device_read(catalog_addr(copy), sector, HAND_STORE_SECTOR_SIZE)) {
        return false;
    }
    if (sector[0] != HAND_STORE_CATALOG_MAGIC_0 || sector[1] != HAND_STORE_CATALOG_MAGIC_1 ||
        sector[2] != HAND_STORE_CATALOG_VERSION) {
        return false;
    }
    // The completeness marker: without it the program stopped before its last bytes,
    // and the entries it did write may be only part of the inventory. The older copy
    // is whole, so it keeps serving every path it names.
    if (sector[HAND_STORE_CATALOG_COMMIT_OFFSET + 0u] != HAND_STORE_CATALOG_COMMIT_0 ||
        sector[HAND_STORE_CATALOG_COMMIT_OFFSET + 1u] != HAND_STORE_CATALOG_COMMIT_1 ||
        sector[HAND_STORE_CATALOG_COMMIT_OFFSET + 2u] != HAND_STORE_CATALOG_COMMIT_2 ||
        sector[HAND_STORE_CATALOG_COMMIT_OFFSET + 3u] != HAND_STORE_CATALOG_COMMIT_3) {
        return false;
    }
    catalog_clear(out);
    out->copy = copy;
    out->sequence = load_u32(&sector[3]);
    for (size_t i = 0; i < HAND_STORE_MAX_ENTRIES; i++) {
        const uint8_t *const raw =
            &sector[HAND_STORE_CATALOG_HEADER_BYTES + i * HAND_STORE_ENTRY_BYTES];
        struct entry *const e = &out->entry[i];
        e->state = raw[HAND_STORE_ENTRY_STATE_OFFSET];
        if (e->state != HAND_STORE_ENTRY_PUBLISHED) {
            // Free, or a state this store never writes: either way no file.
            e->state = HAND_STORE_ENTRY_FREE;
            continue;
        }
        e->run_start = raw[HAND_STORE_ENTRY_RUN_START_OFFSET];
        e->run_count = raw[HAND_STORE_ENTRY_RUN_COUNT_OFFSET];
        e->size = load_u32(&raw[HAND_STORE_ENTRY_SIZE_OFFSET]);
        e->path_len = raw[HAND_STORE_ENTRY_PATH_LEN_OFFSET];
        // The copy is clamped, so a length this store never wrote cannot overrun the
        // buffer; whether such an entry may be adopted is entry_structurally_valid()'s
        // decision, which is where the length rule is pinned.
        const size_t copy =
            (unsigned)e->path_len > HAND_STORE_PATH_MAX ? HAND_STORE_PATH_MAX : e->path_len;
        if (copy != 0) {
            memcpy(e->path, &raw[HAND_STORE_ENTRY_PATH_OFFSET], copy);
        }
        if (!entry_structurally_valid(e)) {
            e->state = HAND_STORE_ENTRY_FREE;
        }
    }
    return true;
}

static void catalog_encode(const struct catalog *c) {
    memset(sector, 0, sizeof sector);
    sector[0] = HAND_STORE_CATALOG_MAGIC_0;
    sector[1] = HAND_STORE_CATALOG_MAGIC_1;
    sector[2] = HAND_STORE_CATALOG_VERSION;
    store_u32(&sector[3], c->sequence);
    for (size_t i = 0; i < HAND_STORE_MAX_ENTRIES; i++) {
        const struct entry *const e = &c->entry[i];
        if (e->state != HAND_STORE_ENTRY_PUBLISHED) {
            continue; // a free entry is a zero state byte and nothing else
        }
        uint8_t *const raw = &sector[HAND_STORE_CATALOG_HEADER_BYTES + i * HAND_STORE_ENTRY_BYTES];
        raw[HAND_STORE_ENTRY_STATE_OFFSET] = HAND_STORE_ENTRY_PUBLISHED;
        raw[HAND_STORE_ENTRY_RUN_START_OFFSET] = e->run_start;
        raw[HAND_STORE_ENTRY_RUN_COUNT_OFFSET] = e->run_count;
        store_u32(&raw[HAND_STORE_ENTRY_SIZE_OFFSET], e->size);
        raw[HAND_STORE_ENTRY_PATH_LEN_OFFSET] = e->path_len;
        memcpy(&raw[HAND_STORE_ENTRY_PATH_OFFSET], e->path, e->path_len);
    }
    // Last, and inside the sector image: a program that stops part-way through the
    // entries leaves these bytes unwritten, so the copy is recognizably incomplete.
    sector[HAND_STORE_CATALOG_COMMIT_OFFSET + 0u] = HAND_STORE_CATALOG_COMMIT_0;
    sector[HAND_STORE_CATALOG_COMMIT_OFFSET + 1u] = HAND_STORE_CATALOG_COMMIT_1;
    sector[HAND_STORE_CATALOG_COMMIT_OFFSET + 2u] = HAND_STORE_CATALOG_COMMIT_2;
    sector[HAND_STORE_CATALOG_COMMIT_OFFSET + 3u] = HAND_STORE_CATALOG_COMMIT_3;
}

// Writes `next` to the copy that is not current, one sequence higher, and leaves it
// to the caller to adopt. A write that is refused leaves the current copy whole and
// in force, which is what makes a torn catalog write survivable.
static bool catalog_commit(struct catalog *next) {
    next->sequence = current.sequence + 1u;
    next->copy = current.copy == 0 ? 1 : 0;
    const uint32_t addr = catalog_addr(next->copy);
    catalog_encode(next);
    return sector_rewrite(addr);
}

/* Runs: a file occupies ceil(size / 4096) consecutive data sectors, and freed
 * space is never compacted, so an allocation is a search for one contiguous free
 * stretch and a failure to find one is answered rather than repaired. */

static bool sector_taken(const struct catalog *c, unsigned sector_index) {
    for (size_t i = 0; i < HAND_STORE_MAX_ENTRIES; i++) {
        const struct entry *const e = &c->entry[i];
        if (e->state != HAND_STORE_ENTRY_PUBLISHED || e->run_count == 0u) {
            continue;
        }
        if (sector_index >= (unsigned)e->run_start &&
            sector_index < (unsigned)e->run_start + (unsigned)e->run_count) {
            return true;
        }
    }
    return false;
}

static bool run_free(const struct catalog *c, unsigned start, unsigned count) {
    for (unsigned s = start; s < start + count; s++) {
        if (sector_taken(c, s)) {
            return false;
        }
    }
    return true;
}

// The released run first when it is long enough, because that is what lets a
// rewrite keep its place and a shrinking file stay put; otherwise the lowest
// contiguous stretch, because a deterministic choice is what the tests pin.
static bool run_find(const struct catalog *c, unsigned need, int8_t prefer_start,
                     uint8_t prefer_count, uint8_t *start) {
    if (need == 0u) {
        *start = 0;
        return true;
    }
    if (prefer_start >= 0 && (unsigned)prefer_count >= need &&
        run_free(c, (unsigned)prefer_start, need)) {
        *start = (uint8_t)prefer_start;
        return true;
    }
    for (unsigned first = 0; first + need <= HAND_STORE_DATA_SECTORS; first++) {
        if (run_free(c, first, need)) {
            *start = (uint8_t)first;
            return true;
        }
    }
    return false;
}

/* The catalog's entries. */

static int entry_find(const struct catalog *c, const uint8_t *path, size_t path_len) {
    for (int i = 0; i < (int)HAND_STORE_MAX_ENTRIES; i++) {
        const struct entry *const e = &c->entry[i];
        if (e->state != HAND_STORE_ENTRY_PUBLISHED || (size_t)e->path_len != path_len) {
            continue;
        }
        if (memcmp(e->path, path, path_len) == 0) {
            return i;
        }
    }
    return -1;
}

static int entry_free(const struct catalog *c) {
    for (int i = 0; i < (int)HAND_STORE_MAX_ENTRIES; i++) {
        if (c->entry[i].state == HAND_STORE_ENTRY_FREE) {
            return i;
        }
    }
    return -1;
}

/* The transfer in flight. */

// The run was never published, so forgetting the transfer releases it: the catalog
// already holds no entry that names those sectors.
static void transfer_forget(void) { transfer.active = false; }

static void transfer_abandon(void) { transfer.active = false; }

// Copies the block into the RAM buffer and writes the sector it maps to. Zeroing
// past the block's length keeps a rewritten sector from serving a longer file's
// tail, and the copy is what lets the flash callback read RAM only.
static bool block_write(uint8_t run_start, uint32_t offset, const uint8_t *data, size_t len) {
    const uint32_t addr =
        HAND_STORE_DATA_ADDR +
        ((uint32_t)run_start + offset / HAND_STORE_SECTOR_SIZE) * HAND_STORE_SECTOR_SIZE;
    memset(sector, 0, sizeof sector);
    if (len != 0) {
        memcpy(sector, data, len);
    }
    return sector_rewrite(addr);
}

// The last block has been programmed: the entry that publishes it is the second
// catalog write of the transfer, and until it lands the path has no file.
static enum hand_store_status transfer_publish(struct hand_store_put_result *result) {
    staged = current;
    const int slot = entry_free(&staged);
    if (slot < 0) {
        transfer_forget();
        return fail_full("store: no catalog entry free");
    }
    struct entry *const e = &staged.entry[slot];
    *e = (struct entry){
        .state = HAND_STORE_ENTRY_PUBLISHED,
        .run_start = transfer.run_start,
        .run_count = transfer.run_count,
        .size = transfer.size,
        .path_len = transfer.path_len,
    };
    memcpy(e->path, transfer.path, transfer.path_len);
    if (!catalog_commit(&staged)) {
        transfer_forget(); // nothing published, and the run stays free
        return answer_full();
    }
    current = staged;
    result->next_offset = transfer.size;
    result->complete = true;
    transfer_forget();
    return HAND_STORE_OK;
}

// offset 0: a new transfer. Capacity is decided before anything is destroyed, so a
// refused put leaves the previously published file readable -- and before the
// transfer in flight is abandoned, so a refusal does not drop another path's
// transfer either.
static enum hand_store_status transfer_start(const uint8_t *path, size_t path_len, uint32_t size,
                                             size_t len, const uint8_t *data,
                                             struct hand_store_put_result *result) {
    if (len > size) {
        return fail_invalid("offset: block passes the declared size");
    }
    if (size > HAND_STORE_CAPACITY) {
        return fail_full("store: a file holds at most 57344 bytes");
    }

    // The fit, with the path's own entry and run counted as free: that is what lets
    // a rewrite change size in place instead of needing a second copy.
    staged = current;
    const int own = entry_find(&current, path, path_len);
    int8_t prefer_start = -1;
    uint8_t prefer_count = 0;
    if (own >= 0) {
        prefer_start = (int8_t)current.entry[own].run_start;
        prefer_count = current.entry[own].run_count;
        staged.entry[own] = (struct entry){.state = HAND_STORE_ENTRY_FREE};
    }
    if (entry_free(&staged) < 0) {
        return fail_full("store: no catalog entry free");
    }
    const unsigned need = run_count_for(size);
    uint8_t run_start = 0;
    if (!run_find(&staged, need, prefer_start, prefer_count, &run_start)) {
        return fail_full("store: no contiguous run free");
    }
    // Invalidate before the first erase. Keeping the old entry published until the
    // end would let a power cut serve erased sectors as the file's content.
    if (own >= 0) {
        if (!catalog_commit(&staged)) {
            return answer_full();
        }
        current = staged;
    }

    // Accepted: only now does whatever was in flight -- at this path or another --
    // get abandoned. Its last block can no longer arrive, so it publishes nothing.
    transfer_abandon();
    transfer.active = true;
    transfer.run_start = run_start;
    transfer.run_count = (uint8_t)need;
    transfer.size = size;
    transfer.next_offset = 0;
    transfer.path_len = (uint8_t)path_len;
    memcpy(transfer.path, path, path_len);

    if (len != 0 && !block_write(transfer.run_start, 0, data, len)) {
        transfer_forget();
        return answer_full();
    }
    transfer.next_offset = (uint32_t)len;
    if (transfer.next_offset == transfer.size) {
        return transfer_publish(result);
    }
    result->next_offset = transfer.next_offset;
    result->complete = false;
    return HAND_STORE_OK;
}

// offset > 0: a later block of the transfer in flight, written to the sector its
// offset maps to. No allocation, no metadata write.
static enum hand_store_status transfer_block(const uint8_t *path, size_t path_len, uint32_t size,
                                             uint32_t offset, const uint8_t *data, size_t len,
                                             struct hand_store_put_result *result) {
    if (!transfer.active || (size_t)transfer.path_len != path_len ||
        memcmp(transfer.path, path, path_len) != 0) {
        return fail_invalid("offset: no transfer at this path");
    }
    if (size != transfer.size) {
        return fail_invalid("size: changed within one transfer");
    }
    if (offset != transfer.next_offset) {
        return fail_invalid("offset: not the transfer's next offset");
    }
    if (offset > transfer.size || len > transfer.size - offset) {
        return fail_invalid("offset: block passes the declared size");
    }
    if (len == 0) {
        // A block that carries nothing would leave the offset where it is and a
        // host repeating it waiting forever.
        return fail_invalid("data: an empty block before the file's end");
    }
    if (!block_write(transfer.run_start, offset, data, len)) {
        transfer_forget();
        return answer_full();
    }
    transfer.next_offset = offset + (uint32_t)len;
    if (transfer.next_offset == transfer.size) {
        return transfer_publish(result);
    }
    result->next_offset = transfer.next_offset;
    result->complete = false;
    return HAND_STORE_OK;
}

/* The published interface. */

void hand_store_bind(const struct hand_store_device *dev) {
    if (dev == NULL) {
        memset(&device, 0, sizeof device);
        device_bound = false;
        return;
    }
    device = *dev;
    device_bound = true;
}

void hand_store_boot(void) {
    catalog_clear(&current);
    catalog_clear(&staged);
    transfer_forget();
    message[0] = '\0';

    const bool first = catalog_load(0, &staged);
    const bool second = catalog_load(1, &current);
    if (first && second) {
        // A write goes to the copy that is not current and advances the sequence, so
        // the copies differ and the newer one wins; the signed difference answers
        // correctly across the wrap at 2^32.
        if ((int32_t)(staged.sequence - current.sequence) > 0) {
            current = staged;
        }
    } else if (first) {
        current = staged;
    } else if (!second) {
        // Neither sector holds a recognizable catalog: no files, and the next write
        // starts one in copy A. Nothing is erased or repaired at boot.
        catalog_clear(&current);
    }
}

enum hand_store_status hand_store_put(const uint8_t *path, size_t path_len, uint32_t size,
                                      uint32_t offset, const uint8_t *data, size_t len,
                                      struct hand_store_put_result *result) {
    if (hand_store_path_check(path, path_len) != HAND_STORE_PATH_OK) {
        return fail_invalid("path: not a path");
    }
    if (len > HAND_STORE_BLOCK_MAX) {
        return fail_invalid("data: longer than one block");
    }
    if (offset == 0) {
        return transfer_start(path, path_len, size, len, data, result);
    }
    return transfer_block(path, path_len, size, offset, data, len, result);
}

enum hand_store_status hand_store_get(const uint8_t *path, size_t path_len, uint32_t offset,
                                      uint32_t len, uint8_t *out, size_t cap,
                                      struct hand_store_read_result *result) {
    if (hand_store_path_check(path, path_len) != HAND_STORE_PATH_OK) {
        return fail_invalid("path: not a path");
    }
    if (len == 0 || len > HAND_STORE_BLOCK_MAX) {
        return fail_invalid("len: 1 to 4096");
    }
    const int i = entry_find(&current, path, path_len);
    if (i < 0) {
        // No published entry: absent, or a rewrite that has not published yet. Bytes
        // sitting in a data sector do not make a file readable.
        return HAND_STORE_PATH_UNKNOWN;
    }
    const struct entry *const e = &current.entry[i];
    if (offset > e->size) {
        return fail_invalid("offset: past the file's size");
    }
    const uint32_t avail = e->size - offset;
    const size_t want = len < avail ? (size_t)len : (size_t)avail;
    if (want > cap) {
        return fail_invalid("len: beyond the caller's buffer");
    }
    if (want != 0) {
        // A file's run is contiguous, so one read serves a block on either side of a
        // sector boundary. The store never reads a file byte to judge it; this read
        // is the answer itself.
        const uint32_t addr =
            HAND_STORE_DATA_ADDR + ((uint32_t)e->run_start * HAND_STORE_SECTOR_SIZE + offset);
        if (!device_read(addr, out, want)) {
            // The bytes cannot be served, so there is no file to answer with -- but the
            // message keeps the address the device refused, which is what an operator
            // needs to tell a bad region from a bad catalog entry.
            message_flash_refusal("read", addr);
            return HAND_STORE_READ_FAILED;
        }
    }
    result->len = want;
    result->size = e->size;
    result->next_offset = offset + (uint32_t)want;
    return HAND_STORE_OK;
}

// Bytes ascending, and the shorter first when one path is the other's prefix.
static int listing_compare(const struct hand_store_listing *a, const struct hand_store_listing *b) {
    const size_t common = a->path_len < b->path_len ? a->path_len : b->path_len;
    const int cmp = memcmp(a->path, b->path, common);
    if (cmp != 0) {
        return cmp;
    }
    return (a->path_len > b->path_len) - (a->path_len < b->path_len);
}

const struct hand_store_listing *hand_store_list(const uint8_t *prefix, size_t prefix_len,
                                                 size_t *count) {
    size_t n = 0;
    for (size_t i = 0; i < HAND_STORE_MAX_ENTRIES; i++) {
        const struct entry *const e = &current.entry[i];
        if (e->state != HAND_STORE_ENTRY_PUBLISHED) {
            continue; // free, or the entry an in-flight rewrite has not published into
        }
        if (prefix != NULL && prefix_len != 0) {
            if (e->path_len < prefix_len || memcmp(e->path, prefix, prefix_len) != 0) {
                continue;
            }
        }
        listing[n] = (struct hand_store_listing){
            .path = e->path,
            .path_len = e->path_len,
            .size = e->size,
        };
        n++;
    }
    // Sixteen entries at most: insertion sort is the shortest thing that is right.
    for (size_t i = 1; i < n; i++) {
        const struct hand_store_listing key = listing[i];
        size_t at = i;
        while (at > 0 && listing_compare(&listing[at - 1], &key) > 0) {
            listing[at] = listing[at - 1];
            at--;
        }
        listing[at] = key;
    }
    *count = n;
    return listing;
}

enum hand_store_status hand_store_remove(const uint8_t *path, size_t path_len) {
    if (hand_store_path_check(path, path_len) != HAND_STORE_PATH_OK) {
        return fail_invalid("path: not a path");
    }
    // A removal is not one of the three things that abandon a transfer -- a detach, a
    // transfer starting at another path, a new transfer at the same path -- so a
    // transfer in flight at this path is left alone. There is nothing to free for it: a
    // transfer holds no entry until its last block publishes one, and by then the path
    // it is rewriting has no published entry, so this lookup finds none and the removal
    // writes nothing. Its last block publishes as before, re-creating the path.
    const int i = entry_find(&current, path, path_len);
    if (i < 0) {
        // Nothing published: either the path never held a file or its rewrite was
        // abandoned. Both succeed, so a caller tidying up needs no preliminary read.
        return HAND_STORE_OK;
    }
    staged = current;
    staged.entry[i] = (struct entry){.state = HAND_STORE_ENTRY_FREE};
    if (!catalog_commit(&staged)) {
        return answer_full(); // the entry stays published: nothing was freed
    }
    current = staged;
    return HAND_STORE_OK;
}

void hand_store_detach(void) { transfer_abandon(); }

const char *hand_store_message(void) { return message; }

// The longest well-formed UTF-8 prefix inside `limit`, cut on a character boundary:
// no truncated sequence, no lone continuation byte, no overlong form, no surrogate,
// nothing above U+10FFFF, and nothing after a NUL. A path's bytes are text wherever
// they are stored or echoed, so this one function decides that question for the path
// rule, for the catalog loader and for the answer encoder.
size_t hand_store_utf8_prefix(const uint8_t *bytes, size_t len, size_t limit) {
    size_t at = 0;
    while (at < len) {
        const uint8_t lead = bytes[at];
        size_t extra;
        if (lead == 0x00u) {
            break; // text ends at a NUL, whatever follows it
        } else if (lead < 0x80u) {
            extra = 0;
        } else if ((lead & 0xE0u) == 0xC0u) {
            extra = 1;
        } else if ((lead & 0xF0u) == 0xE0u) {
            extra = 2;
        } else if ((lead & 0xF8u) == 0xF0u) {
            extra = 3;
        } else {
            break; // a continuation byte where a lead belongs, or 0xF8..0xFF
        }
        if (at + extra + 1u > len || at + extra + 1u > limit) {
            break; // truncated, or this character would pass the limit
        }
        uint32_t code = (uint32_t)(lead & (0x7Fu >> extra));
        bool ok = true;
        for (size_t i = 1; i <= extra; i++) {
            if ((bytes[at + i] & 0xC0u) != 0x80u) {
                ok = false;
                break;
            }
            code = (code << 6) | (uint32_t)(bytes[at + i] & 0x3Fu);
        }
        static const uint32_t shortest[4] = {0x0u, 0x80u, 0x800u, 0x10000u};
        if (!ok || code < shortest[extra] || code > 0x10FFFFu ||
            (code >= 0xD800u && code <= 0xDFFFu)) {
            break;
        }
        at += extra + 1u;
    }
    return at;
}

enum hand_store_path_rule hand_store_path_check(const uint8_t *path, size_t len) {
    if (len > HAND_STORE_PATH_MAX) {
        return HAND_STORE_PATH_TOO_LONG;
    }
    if (path == NULL || len == 0u || path[0] != '/') {
        return HAND_STORE_PATH_NOT_ABSOLUTE;
    }
    if (memchr(path, '\0', len) != NULL) {
        return HAND_STORE_PATH_HOLDS_NUL;
    }
    if (hand_store_utf8_prefix(path, len, len) != len) {
        return HAND_STORE_PATH_NOT_UTF8;
    }
    if (path[len - 1u] == '/') {
        return HAND_STORE_PATH_TRAILING_SLASH;
    }
    size_t at = 1;
    for (;;) {
        size_t end = at;
        while (end < len && path[end] != '/') {
            end++;
        }
        const size_t segment = end - at;
        if (segment == 0u) {
            return HAND_STORE_PATH_EMPTY_SEGMENT;
        }
        if (segment == 1u && path[at] == '.') {
            return HAND_STORE_PATH_DOT_SEGMENT;
        }
        if (segment == 2u && path[at] == '.' && path[at + 1u] == '.') {
            return HAND_STORE_PATH_DOTDOT_SEGMENT;
        }
        if (end == len) {
            return HAND_STORE_PATH_OK;
        }
        at = end + 1u;
    }
}
