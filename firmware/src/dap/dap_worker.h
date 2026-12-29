/*
 * Copyright (C) 2026 Xiaomi Corporation
 *
 * SPDX-License-Identifier: Apache-2.0
 */

/*
 * CMSIS-DAP protocol worker.
 *
 * The worker is the only context that may call DAP_Setup()/hand_dap_query().
 * It runs on core 0, in a static FreeRTOS task at the same priority as the IO
 * task, and never calls TinyUSB, hand_ctl_*(), stdio/printf, or core 1.
 *
 * USB callbacks only record endpoint state. The IO task posts a request into
 * the static session mailbox, kicks the worker with a task notification, and
 * later takes the worker's response and submits it to the IN endpoint. The
 * worker signals the IO task through hand_dap_worker_notify_io(), implemented
 * in src/main.c; no USB function is called from the worker.
 */

#pragma once

#include <stdbool.h>
#include <stdint.h>

// One-time worker setup. Calls DAP_Setup() once; must run only in the worker
// task, after the scheduler starts. Never call from USB init/reset callbacks.
void hand_dap_worker_init(void);

// Process at most one mailbox item or epoch transition. Returns true if it
// moved work (processed, discarded a stale request/response, retried an output,
// or reset query state on an idle epoch edge). The worker task loops while this
// returns true and only then sleeps. Safe to call only from the worker task.
bool hand_dap_worker_step(void);

// IO -> worker wakeup. Implemented in src/main.c with a FreeRTOS task
// notification; safe from the IO task, not from an ISR.
void hand_dap_worker_kick(void);

// Worker -> IO wakeup. Implemented in src/main.c; the worker calls only this
// non-USB notification helper.
void hand_dap_worker_notify_io(void);

// Worker task stack headroom in bytes, 0 until the task exists. Core-0 diag
// only (src/main.c).
uint32_t hand_dap_worker_stack_free(void);
