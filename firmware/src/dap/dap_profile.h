/*
 * Copyright (C) 2026 Xiaomi Corporation
 *
 * SPDX-License-Identifier: Apache-2.0
 */

/*
 * Optional, default-OFF DAP performance profile.
 *
 * Worker/IO diagnostic only. No target access, no protocol decisions, no USB
 * calls from the worker. Compiled only when HAND_DAP_PROFILE is enabled; the
 * normal release image contains no profile code and keeps rejecting the
 * vendor selectors exactly as before.
 *
 * All timestamps are 32-bit monotonic microsecond samples. The counters cover
 * one explicit window: the host quiesces the session (drains every accepted
 * command and issues no target traffic), clears the window after the warm-ups
 * and reads the selectors before restore.  A late IO completion cannot be
 * folded into a newer window.  All values are wall times, not CPU cycles;
 * query_wall_us includes scheduler/preemption and IRQ time, query_active_us is
 * only the intervals where the DAP worker task was current (including IRQ time
 * query that did not cause a task switch), and query_preempt_us is wall-active as
 * observed by the local switch hook, not an IRQ/CPU split.  If active would
 * exceed wall, the clamp clears FLAGS.valid and sets DEGRADED persistently
 * until the next window reset; the identity is never silently asserted.
 */

#pragma once

#include <stdbool.h>
#include <stdint.h>

#define HAND_DAP_PROFILE_VERSION (1U)

/* Level 0 is query+IO only: the wire/FIFO hooks are compiled out, and the
 * summary transfer/read/write counters and the transfer/wait selectors are
 * explicitly zero.  Levels 1/2 add the coarse/detail wire instrumentation.
 * Level 3 is query wall only: no IO mailbox, no worker trace, no wire hooks. */
#if defined(HAND_DAP_PROFILE) && (HAND_DAP_PROFILE)
#ifndef HAND_DAP_PROFILE_LEVEL
#define HAND_DAP_PROFILE_LEVEL 1
#endif
#endif
#if defined(HAND_DAP_PROFILE) && (HAND_DAP_PROFILE) && (HAND_DAP_PROFILE_LEVEL == 3)
#ifndef HAND_DAP_PROFILE_WALL_ONLY
#define HAND_DAP_PROFILE_WALL_ONLY 1
#endif
#else
#ifndef HAND_DAP_PROFILE_WALL_ONLY
#define HAND_DAP_PROFILE_WALL_ONLY 0
#endif
#endif
#if defined(HAND_DAP_PROFILE) && (HAND_DAP_PROFILE) && (HAND_DAP_PROFILE_LEVEL >= 1) &&            \
    !HAND_DAP_PROFILE_WALL_ONLY
#define HAND_DAP_PROFILE_WIRE 1
#else
#define HAND_DAP_PROFILE_WIRE 0
#endif
#if defined(HAND_DAP_PROFILE) && (HAND_DAP_PROFILE) && !HAND_DAP_PROFILE_WALL_ONLY
#define HAND_DAP_PROFILE_IO 1
#define HAND_DAP_PROFILE_TRACE 1
#else
#define HAND_DAP_PROFILE_IO 0
#define HAND_DAP_PROFILE_TRACE 0
#endif

/* 0x81 selectors, only in HAND_DAP_PROFILE builds.  Selector 13 (health)
 * remains readable when a drop/unmatched report has cleared FLAGS.valid, so
 * the diagnostic failure can be reported rather than hidden. */
#define HAND_DAP_PROFILE_READ_SUMMARY (8U)
#define HAND_DAP_PROFILE_READ_TRANSFER (9U)
#define HAND_DAP_PROFILE_READ_WAIT (10U)
#define HAND_DAP_PROFILE_READ_IO (11U)
#define HAND_DAP_PROFILE_RESET (12U)
#define HAND_DAP_PROFILE_READ_HEALTH (13U)

#define HAND_DAP_PROFILE_RESP_LEN (64U)
#define HAND_DAP_PROFILE_RESET_RESP_LEN (3U)

#define HAND_DAP_PROFILE_FLAG_VALID (1U << 0)
#define HAND_DAP_PROFILE_FLAG_DETAIL (1U << 1)
#define HAND_DAP_PROFILE_FLAG_DEGRADED (1U << 2)
#define HAND_DAP_PROFILE_FLAG_QUERY_ONLY (1U << 3)
#define HAND_DAP_PROFILE_FLAG_WALL_ONLY (1U << 4)

/* transfer_error() reasons; they are diagnostic classification only. */
#define HAND_DAP_PROFILE_ERROR_IO (1U << 0)
#define HAND_DAP_PROFILE_ERROR_PARITY (1U << 1)
#define HAND_DAP_PROFILE_ERROR_INVALID_ACK (1U << 2)
#define HAND_DAP_PROFILE_ERROR_PARK (1U << 3)

/* wait kinds. */
#define HAND_DAP_PROFILE_WAIT_TX_FULL (0U)
#define HAND_DAP_PROFILE_WAIT_RX_EMPTY (1U)
#define HAND_DAP_PROFILE_WAIT_IDLE (2U)

#if defined(HAND_DAP_PROFILE) && (HAND_DAP_PROFILE)
uint32_t hand_dap_profile_now_us(void);

/* Worker/query start and every session epoch edge. */
void hand_dap_profile_init(uint32_t epoch);

/* Host-requested measurement window reset. Returns 0 on success, 1 if the
 * expected epoch is stale or a query is still active. It never touches DAP,
 * PIO, USB or a session credit. */
uint8_t hand_dap_profile_window_reset(uint32_t expected_epoch);

uint32_t hand_dap_profile_window_id(void);

/* Query wall / worker-current intervals. begin/end run inside the DAP worker
 * around DAP_ProcessCommand for 0x05/0x06. At levels 0/1/2 begin/end publish
 * the trace-visible fields inside a very short profile-only IRQ-save section;
 * at level 3 they only sample begin/end with two HAL reads and accumulate
 * query count/wall in worker-local state, with no IRQ save, IO mailbox or
 * worker trace. pause/resume are called only by the local core-0 trace hook. */
void hand_dap_profile_query_begin(void);
void hand_dap_profile_query_end(void);
#if HAND_DAP_PROFILE_TRACE
void hand_dap_profile_worker_pause(void);
void hand_dap_profile_worker_resume(void);
#endif

/* One complete SWD_Transfer. These hooks exist only at level >= 1; level 0
 * compiles the calls out of probe.c/sw_dp_pio.c. */
#if HAND_DAP_PROFILE_WIRE
void hand_dap_profile_transfer_begin(uint32_t request);
void hand_dap_profile_transfer_ack(uint32_t ack);
void hand_dap_profile_transfer_tail_begin(bool fast);
void hand_dap_profile_transfer_error(uint32_t reason);
void hand_dap_profile_transfer_end(uint32_t ack, bool parked);

/* Bounded probe FIFO loops: put/get are cheap event counters; wait is called
 * only for a non-zero loop, with its first-entry and exit timestamps. */
void hand_dap_profile_put(void);
void hand_dap_profile_get(void);
void hand_dap_profile_wait(uint8_t kind, uint32_t iterations, uint32_t start_us, uint32_t end_us);
#endif

/* IO/worker correlation. The worker records a request when it starts a
 * 0x05/0x06 query; IO records completion only after a matching response has
 * reached the IN endpoint. command_id filters out profile control packets.
 * IO queues a bounded completion record; the worker drains and aggregates it.
 * These hooks do not exist in the wall-only level. */
#if HAND_DAP_PROFILE_IO
void hand_dap_profile_worker_started(uint32_t epoch, uint32_t request_id, uint8_t command_id);
void hand_dap_profile_worker_published(uint32_t epoch, uint32_t request_id, uint32_t published_us);
void hand_dap_profile_io_complete(uint32_t epoch, uint32_t window_id, uint32_t request_id,
                                  uint32_t response_seq, uint32_t out_cb_us, uint32_t post_us,
                                  uint32_t io_take_us, uint32_t in_submit_us,
                                  uint32_t in_complete_us);
#endif

/* Vendor read. Returns 0 on an unknown selector or too-small response. The
 * caller must use exactly HAND_DAP_PROFILE_RESP_LEN bytes; reset responses are
 * separately exactly HAND_DAP_PROFILE_RESET_RESP_LEN bytes. */
uint16_t hand_dap_profile_read(uint8_t selector, uint8_t *response, uint16_t response_cap);
#endif
