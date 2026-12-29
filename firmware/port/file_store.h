/*
 * Copyright (C) 2026 Xiaomi Corporation
 *
 * SPDX-License-Identifier: Apache-2.0
 */

/*
 * The file store: the files a host transfers over the control link, held in the
 * 64 KB flash region reserved for data (docs/file-store.md, and the flash-layout
 * spec for the reservation itself).
 *
 * Pure C11 with no SDK, TinyUSB or VM header: the flash is a device behind this
 * interface, so the store's rules -- runs, the catalog, capacity, refusal -- do
 * not depend on how a sector is erased or programmed. port/store_flash.c
 * implements the same device over hardware_flash.
 *
 * One caller, core 0's io task (port/ctl_proto.c): the state lives in file-scope
 * statics in file_store.c and nothing here allocates.
 *
 * Addresses are flash offsets, the numbers the flash-layout spec reserves and the
 * numbers hardware_flash takes, never XIP addresses: the store must be unable to
 * name an address the device would have to translate.
 */

#pragma once

#include <stdbool.h>
#include <stddef.h>
#include <stdint.h>

#include "board_config.h"

// One flash sector. A block is one sector's worth, so a transfer's block at
// `offset` is the run's sector `offset / 4096` and no block ever needs a
// read-modify-write.
#define HAND_STORE_SECTOR_SIZE (4096u)
#define HAND_STORE_BLOCK_MAX (HAND_STORE_SECTOR_SIZE)

// The data region the flash-layout spec reserves: HAND_STORE_CATALOG_SECTORS +
// HAND_STORE_DATA_SECTORS sectors of the target board's flash, ending just below
// the top HAND_STORE_ERRATUM_BYTES erratum sector. The two catalog copies come
// first; each holds the whole inventory, so a torn write to one leaves the other
// whole, and neither holds file bytes.
#define HAND_STORE_ERRATUM_BYTES (4096u)
#define HAND_STORE_CATALOG_SECTORS (2u)
#define HAND_STORE_DATA_SECTORS (14u)
#define HAND_STORE_END_ADDR (HAND_BOARD_FLASH_SIZE_BYTES - HAND_STORE_ERRATUM_BYTES)
#define HAND_STORE_CATALOG_A_ADDR                                                                  \
    (HAND_STORE_END_ADDR -                                                                         \
     ((HAND_STORE_CATALOG_SECTORS + HAND_STORE_DATA_SECTORS) * HAND_STORE_SECTOR_SIZE))
#define HAND_STORE_CATALOG_B_ADDR (HAND_STORE_CATALOG_A_ADDR + HAND_STORE_SECTOR_SIZE)
#define HAND_STORE_DATA_ADDR                                                                       \
    (HAND_STORE_CATALOG_A_ADDR + (HAND_STORE_CATALOG_SECTORS * HAND_STORE_SECTOR_SIZE))
#define HAND_STORE_CAPACITY (HAND_STORE_DATA_SECTORS * HAND_STORE_SECTOR_SIZE)

// A path is at most 128 bytes, so a listing of every entry fits one frame; there
// are at most sixteen files, so the catalog is one sector with room to spare.
#define HAND_STORE_PATH_MAX (128u)
#define HAND_STORE_MAX_ENTRIES (16u)

// The catalog sector's layout: an 8-byte header, then one fixed-size entry per
// file. A fixed size is what lets a copy be written from one RAM image and read
// back without a scan: the entry's run, size and path are all in known places.
#define HAND_STORE_CATALOG_MAGIC_0 (0x48u) // 'H'
#define HAND_STORE_CATALOG_MAGIC_1 (0x53u) // 'S'
#define HAND_STORE_CATALOG_VERSION (1u)
#define HAND_STORE_CATALOG_HEADER_BYTES (8u)
#define HAND_STORE_ENTRY_STATE_OFFSET (0u)
#define HAND_STORE_ENTRY_RUN_START_OFFSET (1u)
#define HAND_STORE_ENTRY_RUN_COUNT_OFFSET (2u)
#define HAND_STORE_ENTRY_SIZE_OFFSET (3u) // four bytes, little endian
#define HAND_STORE_ENTRY_PATH_LEN_OFFSET (7u)
#define HAND_STORE_ENTRY_PATH_OFFSET (8u)
#define HAND_STORE_ENTRY_BYTES (HAND_STORE_ENTRY_PATH_OFFSET + HAND_STORE_PATH_MAX)
#define HAND_STORE_CATALOG_BYTES                                                                   \
    (HAND_STORE_CATALOG_HEADER_BYTES + HAND_STORE_MAX_ENTRIES * HAND_STORE_ENTRY_BYTES)

// The completeness marker: the four bytes at the end of a catalog sector, written
// after the entries, so a program that stopped part-way through the sector leaves
// it absent and that copy is never adopted. It has to live inside the 4096-byte
// image: the sector is what the device programs, and a fifth byte past its end
// would never be written at all.
#define HAND_STORE_CATALOG_COMMIT_OFFSET (HAND_STORE_SECTOR_SIZE - 4u)
#define HAND_STORE_CATALOG_COMMIT_0 (0x43u) // 'C'
#define HAND_STORE_CATALOG_COMMIT_1 (0x4Fu) // 'O'
#define HAND_STORE_CATALOG_COMMIT_2 (0x4Du) // 'M'
#define HAND_STORE_CATALOG_COMMIT_3 (0x4Du) // 'M'

// An entry is one of two things on flash. A copy that holds neither was not
// written by this store, and its other fields mean nothing.
#define HAND_STORE_ENTRY_FREE (0u)
#define HAND_STORE_ENTRY_PUBLISHED (1u)

/*
 * The block device the store writes through. Each call returns whether the flash
 * accepted it -- `rewrite` is the only write there is, so a refusal is reported as a
 * refused rewrite of an address, never as a separate failed erase or program -- and
 * the store makes one attempt and never retries, so an implementation reports what
 * it saw and adds no retry of its own.
 *
 * A sector is written by one `rewrite`: the erase and the program happen inside one
 * entry to the device's safe zone, which is what makes a sector cost one handshake
 * rather than two. A request therefore costs at most three of them: one data
 * sector's, plus the catalog writes that invalidate a path before its bytes change
 * and publish it once the last block has arrived. `src` is the store's RAM sector
 * buffer, always HAND_STORE_SECTOR_SIZE bytes; a rewrite may read nothing else while
 * the safe zone is held.
 *
 * `record` is the observation hook: the store calls it before every rewrite and read
 * with what it is about to issue, so a host test can assert the addresses a case
 * touched -- that boot reads no data sector, that a put reads no file byte, that
 * nothing is issued outside the region, and how many calls one request cost.
 */
enum hand_store_op {
    HAND_STORE_OP_REWRITE = 1, // one sector: erased and programmed in one safe-zone entry
    HAND_STORE_OP_READ,
};

struct hand_store_device {
    bool (*rewrite)(void *ctx, uint32_t addr, const uint8_t *src, size_t len);
    bool (*read)(void *ctx, uint32_t addr, uint8_t *dst, size_t len);
    void (*record)(void *ctx, enum hand_store_op op, uint32_t addr, size_t len);
    void *ctx;
};

// What an operation answered. INVALID is a parameter the store refused before
// touching anything (a path that is not a path, a block past the declared size, a
// read past the file); FULL is a transfer the store cannot take, by capacity or by
// a refused erase or program; PATH_UNKNOWN is a read of a path with no published
// file; READ_FAILED is a published path whose bytes the device would not hand over,
// which the caller answers like an unreadable path but with the store's own message,
// because the address it failed at is what an operator needs.
// hand_store_message() carries the free text of the last FULL, INVALID or READ_FAILED.
enum hand_store_status {
    HAND_STORE_OK = 0,
    HAND_STORE_INVALID,
    HAND_STORE_FULL,
    HAND_STORE_PATH_UNKNOWN,
    HAND_STORE_READ_FAILED,
};

// Why a path is not a path, in the order the checks run. The control link's
// grammar owns the rules; this enumeration is how the store reports which one a
// caller broke, so the answer can name it without the store writing protocol text.
enum hand_store_path_rule {
    HAND_STORE_PATH_OK = 0,
    HAND_STORE_PATH_TOO_LONG,
    HAND_STORE_PATH_NOT_ABSOLUTE,
    HAND_STORE_PATH_HOLDS_NUL,
    HAND_STORE_PATH_TRAILING_SLASH,
    HAND_STORE_PATH_EMPTY_SEGMENT,
    HAND_STORE_PATH_DOT_SEGMENT,
    HAND_STORE_PATH_DOTDOT_SEGMENT,
    HAND_STORE_PATH_NOT_UTF8,
};

struct hand_store_put_result {
    uint32_t next_offset; // where the store expects the next block
    bool complete;        // the last block arrived and the file is published
};

struct hand_store_read_result {
    size_t len;           // the bytes written to the caller's buffer
    uint32_t size;        // the file's whole size
    uint32_t next_offset; // offset + len: where a following read starts
};

// One published file, as fs.list reports it. The path points into the store's
// catalog, so it stays valid until the next call into the store.
struct hand_store_listing {
    const uint8_t *path;
    size_t path_len;
    uint32_t size;
};

// Whether the `len` bytes from `addr` all lie inside the region the flash-layout spec
// reserves, `HAND_STORE_CATALOG_A_ADDR` up to but not including `HAND_STORE_END_ADDR`:
// `addr >= HAND_STORE_CATALOG_A_ADDR`, `addr < HAND_STORE_END_ADDR`, and
// `len <= HAND_STORE_END_ADDR - addr`. The base is inclusive and the end is not, and a
// zero-length operation is not inside: every write and read the store issues is at
// least one byte, so a length of zero means the address was not computed from a real
// operation. port/store_flash.c calls this same function, so the two layers cannot
// disagree about a boundary.
bool hand_store_address_inside(uint32_t addr, size_t len);

// The store's one write path: `sector` already holds the whole 4096-byte image the
// caller built, and this writes it to `addr` through the device's `rewrite`. An
// address outside the region is refused here -- before the record hook and before the
// device -- and answered with the store's refusal message. Every catalog write and
// every data block goes through it.
//
// A host test drives it with an address a transfer would only compute if its
// arithmetic were wrong, which is why it is declared only for that build: firmware
// code needs no more than the store operations, so the seam stays out of its view.
#ifdef HAND_STORE_TEST_SEAM
bool hand_store_write_sector(uint32_t addr);
#endif

// The device the store writes through. Bind before hand_store_boot(); a store
// with no device reads nothing and reports no files.
void hand_store_bind(const struct hand_store_device *device);

// Adopts the catalog copy with the higher valid sequence number. Both copies are
// read, no data sector is read, and nothing is erased or repaired: recovery is
// re-running the installer, not a boot-time repair that could lose a file it
// misjudged.
void hand_store_boot(void);

// One block of a transfer. offset 0 starts a transfer: any transfer in flight is
// abandoned, the path is made unreadable before any sector of the new content is
// erased, and the run is allocated once. The last block publishes the file, so a
// caller that receives `complete` holds a readable file on the board.
enum hand_store_status hand_store_put(const uint8_t *path, size_t path_len, uint32_t size,
                                      uint32_t offset, const uint8_t *data, size_t len,
                                      struct hand_store_put_result *result);

// Reads at most one block of a published file at `offset`, shorter only at the
// file's end, and reports the file's size and where a following read starts.
enum hand_store_status hand_store_get(const uint8_t *path, size_t path_len, uint32_t offset,
                                      uint32_t len, uint8_t *out, size_t cap,
                                      struct hand_store_read_result *result);

// The published entries whose path begins with `prefix`'s bytes, sorted by path
// bytes ascending, as one answer has to carry them. Returns the store's own array
// and sets *count; a NULL prefix with a zero length lists every entry.
const struct hand_store_listing *hand_store_list(const uint8_t *prefix, size_t prefix_len,
                                                 size_t *count);

// Frees the path's run and its catalog entry. Succeeds whether or not the path
// holds a published file, because a caller tidying up needs no preliminary read.
enum hand_store_status hand_store_remove(const uint8_t *path, size_t path_len);

// The transport's detach hook: the host is gone, so no block can arrive at its
// offset and the transfer must publish nothing and release its run.
void hand_store_detach(void);

// The free text of the last FULL or INVALID answer, NUL-terminated. A refused
// write names the operation and the address, which is what an operator reads.
const char *hand_store_message(void);

// Whether a path may name a file. The control link answers PATH_* as
// path-invalid; the store applies the same rules to what it is handed.
enum hand_store_path_rule hand_store_path_check(const uint8_t *path, size_t len);

// The longest prefix of `bytes` that is well-formed UTF-8, ends on a character
// boundary and does not pass `limit`; zero when the first byte starts no valid
// character. One predicate, because a path's bytes are text wherever they are stored
// or echoed: the path rule refuses them with PATH_NOT_UTF8, the catalog loader drops
// an entry whose stored path is not text, and the answer encoder cuts what it echoes
// on a character boundary instead of copying bytes that would make a CBOR text string
// invalid.
size_t hand_store_utf8_prefix(const uint8_t *bytes, size_t len, size_t limit);
