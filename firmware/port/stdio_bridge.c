/*
 * Copyright (C) 2026 Xiaomi Corporation
 *
 * SPDX-License-Identifier: Apache-2.0
 */

/*
 * REPL byte plumbing between the REPL control stream (core 0) and
 * MicroPython's stdio HAL (core 1); policy detail and measurements in
 * docs/dual-core.md.
 *
 *   host --stream.write--> stdin ring  --> mp_hal_stdin_rx_chr()
 *   host <--stream.data-- stdout ring <-- mp_hal_stdout_tx_strn()
 *
 * The stream entry points run on core 0; the byte-moving HAL calls
 * (hand_stdio_bridge_read()/write()) run on core 1, while init() and the
 * diagnostic getters are called from core 0.
 */

#include <stdbool.h>
#include <stdint.h>

#include "pico/stdlib.h"
#include "hardware/sync.h" // __sev/__wfe

#include "ipc.h"
#include "stdio_bridge.h"
#include "stream_buf.h"

/*
 * Backpressure policy, one per direction (rationale in docs/dual-core.md):
 *   stdin  -- backpressure first; after HAND_STDIN_BLOCK_MS of a full ring the
 *             pump reads anyway, extracts the interrupt character out of band
 *             (never dropped) and counts the rest it had to drop.
 *   stdout -- a bounded stall, then drop and count. The deadline bounds the
 *             absence of progress, not the call; a drop latches until the host
 *             has caught up, so a wedged host costs one pump round per write
 *             instead of one stall per write.
 */

// How long stdout may make no progress at all before the rest is discarded.
#define HAND_STDIO_STALL_MS (200)

// How long stdin stays purely backpressured before the pump reads anyway.
#define HAND_STDIN_BLOCK_MS (50)

#define HAND_STDIN_RING_SIZE (2048)
#define HAND_STDOUT_RING_SIZE (4096)

// While stalled, output is dropped freely until the ring has drained to this
// much free space again -- i.e. until the host has demonstrably caught up.
#define HAND_STDOUT_RESUME_FREE (HAND_STDOUT_RING_SIZE / 2)

// Power of two: the ring uses size-1 as a mask and the fill level is a plain
// subtraction that must wrap cleanly.
_Static_assert((HAND_STDIN_RING_SIZE & (HAND_STDIN_RING_SIZE - 1)) == 0,
               "stdin ring size must be a power of two");
_Static_assert((HAND_STDOUT_RING_SIZE & (HAND_STDOUT_RING_SIZE - 1)) == 0,
               "stdout ring size must be a power of two");

static uint8_t stdin_buf[HAND_STDIN_RING_SIZE];
static uint8_t stdout_buf[HAND_STDOUT_RING_SIZE];
static hand_ring_t stdin_ring;
static hand_ring_t stdout_ring;

// Plain aligned words, not ordered by the ring: each load/store is a single
// instruction, so a reader sees either the old or the new value, nothing torn.
static volatile uint32_t stdout_dropped;      // core 1 writes, core 0 reads
static volatile uint32_t stdout_drop_latched; // core 1 sets, core 0 clears
static volatile uint32_t stdin_received;      // core 0 pump writes, diag reads
static volatile uint32_t stdin_dropped;       // core 0 pump writes, diag reads

/*
 * Each selector change starts a new epoch, including disable/re-enable. The
 * pump tags events with the epoch it sampled, so a late event cannot escape
 * into readline or interrupt the next execution. Both publications use an
 * odd/even sequence and an atomic payload: every store is RELEASE, and the
 * reader's snapshot loads are ACQUIRE. The writer's own initial read of the
 * sequence, and take_interrupt()'s final reads on the core that owns the
 * selector, are RELAXED -- a core cannot race itself, and the ACQUIRE sequence
 * load already orders the payload. One writer per publication; no cross-core
 * RMW or MicroPython state here. Snapshots never spin on the peer: an
 * incomplete update is retried at the next pump/poll, so a fault
 * mid-publication cannot wedge the other core.
 */
static uint32_t interrupt_epoch; // core 1 writes, core 0 snapshots
static int interrupt_char = -1;
static uint32_t kbd_seq; // core 0 writes, core 1 snapshots
static uint32_t kbd_epoch;
static uint32_t kbd_seen; // core 1 only; events coalesce per poll

static bool hand_interrupt_snapshot(int *c, uint32_t *epoch) {
    *epoch = __atomic_load_n(&interrupt_epoch, __ATOMIC_ACQUIRE);
    if (*epoch & 1u) {
        return false;
    }
    *c = __atomic_load_n(&interrupt_char, __ATOMIC_ACQUIRE);
    return *epoch == __atomic_load_n(&interrupt_epoch, __ATOMIC_ACQUIRE);
}

static void hand_interrupt_publish(uint32_t epoch) {
    uint32_t seq = __atomic_load_n(&kbd_seq, __ATOMIC_RELAXED);
    __atomic_store_n(&kbd_seq, seq + 1u, __ATOMIC_RELEASE);
    __atomic_store_n(&kbd_epoch, epoch, __ATOMIC_RELEASE);
    __atomic_store_n(&kbd_seq, seq + 2u, __ATOMIC_RELEASE);
}

// Published by the stream entry points (core 0) so the VM side never reads
// stream state itself.
static volatile bool repl_open;

static bool initialised;

static void stdout_flush(void) {
    uint8_t discard[64];
    while (hand_ring_read(&stdout_ring, discard, sizeof discard) != 0) {
    }
}

void hand_stdio_bridge_init(void) {
    hand_ring_init(&stdin_ring, stdin_buf, sizeof stdin_buf);
    hand_ring_init(&stdout_ring, stdout_buf, sizeof stdout_buf);
    initialised = true;
}

void hand_stdio_bridge_stream_open(void) {
    if (!initialised) {
        return;
    }
    repl_open = false;
    stdout_flush();
    stdout_drop_latched = 0;
    repl_open = true;
}

void hand_stdio_bridge_stream_close(void) {
    if (!initialised) {
        return;
    }
    repl_open = false;
    stdout_flush();
    stdout_drop_latched = 0;
}

size_t hand_stdio_bridge_stdin_push(const uint8_t *bytes, size_t len) {
    if (!initialised || bytes == NULL || len == 0 || !repl_open) {
        return 0;
    }
    int kbd = -1;
    uint32_t epoch;
    if (!hand_interrupt_snapshot(&kbd, &epoch)) {
        return 0;
    }
    size_t accepted = 0;
    bool interrupted = false;
    while (accepted < len) {
        const uint8_t byte = bytes[accepted];
        if (kbd >= 0 && byte == kbd) {
            hand_interrupt_publish(epoch);
            interrupted = true;
            accepted++;
            continue;
        }
        if (hand_ring_write(&stdin_ring, &byte, 1U) == 0U) {
            break;
        }
        accepted++;
    }
    if (accepted != 0) {
        stdin_received += (uint32_t)accepted;
        __sev();
    }
    if (interrupted) {
        __sev();
    }
    return accepted;
}

bool hand_stdio_bridge_stdout_pump(uint8_t buffer) {
    if (!initialised || !repl_open) {
        return false;
    }
    bool moved = false;
    for (int i = 0; i < 8; i++) {
        const size_t fill = hand_stream_buf_fill(buffer);
        if (fill >= HAND_STREAM_BUF_CAPACITY) {
            break;
        }
        size_t room = HAND_STREAM_BUF_CAPACITY - fill;
        uint8_t chunk[64];
        if (room > sizeof chunk) {
            room = sizeof chunk;
        }
        const uint32_t n = hand_ring_read(&stdout_ring, chunk, (uint32_t)room);
        if (n == 0U) {
            break;
        }
        const size_t pushed = hand_stream_buf_push(buffer, chunk, n);
        if (pushed < n) {
            break;
        }
        moved = true;
    }
    if (moved) {
        __sev();
    }
    return moved;
}

uint32_t hand_stdio_bridge_rx_ready(void) { return hand_ring_used(&stdin_ring); }

uint32_t hand_stdio_bridge_read(void *buf, uint32_t len) {
    return hand_ring_read(&stdin_ring, buf, len);
}

uint32_t hand_stdio_bridge_write(const void *buf, uint32_t len) {
    if (!initialised) {
        return 0;
    }
    if (!repl_open) {
        return len;
    }
    const uint8_t *p = (const uint8_t *)buf;
    uint32_t written = 0;
    // Re-armed on every accepted chunk, so it bounds the absence of progress,
    // not the length of the call: a big write into a slow-but-alive host must
    // go through; only a host that takes nothing at all gets truncated.
    absolute_time_t deadline = make_timeout_time_ms(HAND_STDIO_STALL_MS);

    while (written < len) {
        uint32_t n = hand_ring_write(&stdout_ring, p + written, len - written);
        if (n != 0) {
            written += n;
            deadline = make_timeout_time_ms(HAND_STDIO_STALL_MS);
            continue;
        }

        if (!repl_open) {
            break;
        }

        // Once the link is known to be stalled, never wait again. A pump round
        // may have freed space while the latch was set; retry immediately so a
        // later prompt can pass as soon as the host catches up.
        if (stdout_drop_latched) {
            if (hand_ring_free(&stdout_ring) == 0) {
                break;
            }
            continue;
        }

        /*
         * Ring full. best_effort_wfe_or_timeout() does not sleep here: since
         * SDK 2.0 add_alarm_at() raises SEV, so the following __wfe() returns
         * at once and every round re-arms and cancels an alarm. This is a
         * bounded busy-wait of at most HAND_STDIO_STALL_MS, not a sleep; the
         * loop checks the deadline itself, so it expires even with the host
         * gone. A bare __sev(); __wfe() would be worse: SEV sets our own event
         * register and turns the wait into a broadcast spin.
         */
        best_effort_wfe_or_timeout(deadline);
        if (!repl_open) {
            break;
        }

        if (time_reached(deadline)) {
            stdout_drop_latched = 1;
            break;
        }
    }

    if (written < len) {
        stdout_dropped += len - written;
    }
    return written;
}

uint32_t hand_stdio_bridge_dropped(void) { return stdout_dropped; }

uint32_t hand_stdio_bridge_rx_total(void) { return stdin_received; }

uint32_t hand_stdio_bridge_rx_dropped(void) { return stdin_dropped; }

bool hand_stdio_bridge_take_interrupt(void) {
    uint32_t seq = __atomic_load_n(&kbd_seq, __ATOMIC_ACQUIRE);
    if (seq & 1u) {
        return false;
    }
    uint32_t epoch = __atomic_load_n(&kbd_epoch, __ATOMIC_ACQUIRE);
    if (seq != __atomic_load_n(&kbd_seq, __ATOMIC_ACQUIRE) || seq == kbd_seen) {
        return false;
    }
    kbd_seen = seq;
    // This core owns the selector, so it cannot change during these reads.
    return epoch == __atomic_load_n(&interrupt_epoch, __ATOMIC_RELAXED) &&
           __atomic_load_n(&interrupt_char, __ATOMIC_RELAXED) >= 0;
}

void hand_stdio_bridge_set_interrupt_char(int c) {
    // Reasserting the same byte during execution must not invalidate an already
    // extracted Ctrl-C (e.g. a loop calling micropython.kbd_intr(3) often).
    if (c == __atomic_load_n(&interrupt_char, __ATOMIC_RELAXED)) {
        return;
    }
    uint32_t epoch = __atomic_load_n(&interrupt_epoch, __ATOMIC_RELAXED);
    __atomic_store_n(&interrupt_epoch, epoch + 1u, __ATOMIC_RELEASE);
    __atomic_store_n(&interrupt_char, c, __ATOMIC_RELEASE);
    __atomic_store_n(&interrupt_epoch, epoch + 2u, __ATOMIC_RELEASE);
}
