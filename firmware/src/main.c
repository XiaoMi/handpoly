/*
 * Copyright (C) 2026 Xiaomi Corporation
 *
 * SPDX-License-Identifier: Apache-2.0
 */

#include <stdio.h>

#include "pico/stdlib.h"

#include "FreeRTOS.h"
#include "task.h"

#include "hardware/sync.h"

#include "hardware/watchdog.h"
#include "pico/flash.h"

#include "py/builtin.h"
#include "py/gc.h"
#include "py/lexer.h"
#include "py/mperrno.h"
#include "py/runtime.h"

#include "shared/readline/readline.h"
#include "shared/runtime/gchelper.h"
#include "shared/runtime/pyexec.h"

#include "board_config.h"
#include "chan_carrier.h"
#include "core1.h"
#include "ctl_link.h"
#include "ctl_proto.h"
#include "dap_packet.h"
#include "dap_worker.h"
#if defined(HAND_DAP_PROFILE) && (HAND_DAP_PROFILE)
#include "dap_profile.h"
#endif
#include "file_store.h"
#include "stdio_bridge.h"
#include "swd_uart_mode.h"
#include "store_flash.h"
#include "usb.h"
#include "version.h"

static char heap[HAND_BOARD_MP_HEAP_SIZE];

static void hand_vm_main(void) {
    flash_safe_execute_core_init();
    gc_init(heap, heap + sizeof(heap));

    for (;;) {
        mp_init();
        readline_init0();
        for (;;) {
            mp_int_t ret = pyexec_mode_kind == PYEXEC_MODE_RAW_REPL ? pyexec_raw_repl()
                                                                    : pyexec_friendly_repl();
            if (ret != 0) {
                break;
            }
        }
        mp_printf(MP_PYTHON_PRINTER, "MPY: soft reboot\n");
        gc_sweep_all();
        mp_deinit();
    }
}

void vApplicationStackOverflowHook(TaskHandle_t task, char *name) {
    (void)task;
    (void)name;
    watchdog_enable(1000, true);
    watchdog_reboot(0, 0, 0);
    for (;;) {
        tight_loop_contents();
    }
}

void __attribute__((noreturn)) vAssertCalled(const char *file, int line) {
    watchdog_enable(1000, true);
    if (__get_current_exception() == 0) {
        printf("\nFATAL: FreeRTOS assert %s:%d\n", file, line);
    }
    watchdog_reboot(0, 0, 0);
    for (;;) {
        tight_loop_contents();
    }
}

#define CORE0_TASK_PRIORITY (tskIDLE_PRIORITY + 2)
#define CORE0_TASK_STACK_WORDS (1024)
#if HAND_DAP_PACKET_SIZE > 64U
#define DAP_WORKER_TASK_STACK_WORDS (2048)
#else
#define DAP_WORKER_TASK_STACK_WORDS (1024)
#endif
static StaticTask_t core0_task_buf;
static StackType_t core0_task_stack[CORE0_TASK_STACK_WORDS];
static TaskHandle_t core0_task_handle;
static StaticTask_t dap_worker_task_buf;
static StackType_t dap_worker_task_stack[DAP_WORKER_TASK_STACK_WORDS];
static TaskHandle_t dap_worker_task_handle;

#if HAND_DAP_PROFILE_TRACE
void hand_dap_profile_task_switch_in(void) {
    if (dap_worker_task_handle != NULL && xTaskGetCurrentTaskHandle() == dap_worker_task_handle) {
        hand_dap_profile_worker_resume();
    }
}

void hand_dap_profile_task_switch_out(void) {
    if (dap_worker_task_handle != NULL && xTaskGetCurrentTaskHandle() == dap_worker_task_handle) {
        hand_dap_profile_worker_pause();
    }
}
#endif
static volatile bool io_task_ready;

void tud_event_hook_cb(uint8_t rhport, uint32_t eventid, bool in_isr) {
    (void)rhport;
    (void)eventid;
    if (!io_task_ready) {
        return;
    }
    if (in_isr) {
        BaseType_t woken = pdFALSE;
        vTaskNotifyGiveFromISR(core0_task_handle, &woken);
        portYIELD_FROM_ISR(woken);
    } else {
        xTaskNotifyGive(core0_task_handle);
    }
}

void hand_dap_worker_kick(void) {
    if (dap_worker_task_handle != NULL && xTaskGetSchedulerState() != taskSCHEDULER_NOT_STARTED) {
        xTaskNotifyGive(dap_worker_task_handle);
    }
}

void hand_dap_worker_notify_io(void) {
    if (io_task_ready && core0_task_handle != NULL) {
        xTaskNotifyGive(core0_task_handle);
    }
}

uint32_t hand_dap_worker_stack_free(void) {
    if (dap_worker_task_handle == NULL) {
        return 0U;
    }
    return uxTaskGetStackHighWaterMark(dap_worker_task_handle) * sizeof(StackType_t);
}

void vApplicationIdleHook(void) { __wfe(); }

static void hand_dap_worker_task(void *arg) {
    (void)arg;
    hand_dap_worker_init();
    for (;;) {
        if (!hand_dap_worker_step()) {
            ulTaskNotifyTake(pdTRUE, portMAX_DELAY);
        } else {
            taskYIELD();
        }
    }
}

#define CTL_READ_CHUNK (256u)
static uint8_t ctl_run[CTL_READ_CHUNK];

static bool ctl_read_one_request(const struct hand_ctl_info *info) {
    const size_t taken = hand_ctl_read(ctl_run, sizeof ctl_run);
    if (taken != 0) {
        hand_ctl_proto_feed(ctl_run, taken, info);
        return true;
    }
    hand_ctl_proto_feed(NULL, 0, info);
    return false;
}

static bool ctl_service(void) {
    const struct hand_ctl_info info = {
        .firmware = hand_fw_version(),
        .hw_id = hand_usb_serial_string(),
        .uptime_ms = time_us_64() / 1000u,
        .heartbeat = hand_core1_heartbeat(),
    };
    bool busy = false;
    hand_ctl_link_round_begin();
    for (;;) {
        const bool answered = ctl_read_one_request(&info);
        const bool streamed = hand_ctl_proto_stream_pump();
        busy |= answered || streamed;
        if (!answered && !streamed) {
            break;
        }
    }
    return busy;
}

static void hand_core0_task(void *arg) {
    (void)arg;
    io_task_ready = true;
    for (;;) {
        bool busy = hand_ctl_poll();
        if (hand_mode_request_pending()) {
            hand_dap_worker_kick();
            busy = true;
        }
        if (!hand_ctl_connected()) {
            hand_store_detach();
        }
        busy |= ctl_service();
        hand_core1_diag_tick();
        if (!busy) {
            ulTaskNotifyTake(pdTRUE, 1);
        } else {
            taskYIELD();
        }
    }
}

uint32_t hand_core0_stack_free(void) {
    if (core0_task_handle == NULL) {
        return 0;
    }
    return uxTaskGetStackHighWaterMark(core0_task_handle) * sizeof(StackType_t);
}

int main(void) {
    hand_stdio_bridge_init();

    hand_usb_init();
    stdio_init_all();

    hand_store_bind(hand_store_flash_device());
    hand_store_boot();

    hand_chan_carrier_boot();

    hand_core1_start(hand_vm_main);

    core0_task_handle = xTaskCreateStatic(hand_core0_task, "io", CORE0_TASK_STACK_WORDS, NULL,
                                          CORE0_TASK_PRIORITY, core0_task_stack, &core0_task_buf);
    if (core0_task_handle == NULL) {
        panic("xTaskCreateStatic(io) failed");
    }
    dap_worker_task_handle =
        xTaskCreateStatic(hand_dap_worker_task, "dap", DAP_WORKER_TASK_STACK_WORDS, NULL,
                          CORE0_TASK_PRIORITY, dap_worker_task_stack, &dap_worker_task_buf);
    if (dap_worker_task_handle == NULL) {
        panic("xTaskCreateStatic(dap) failed");
    }

    vTaskStartScheduler();
    panic("vTaskStartScheduler returned");
}

void gc_collect(void) {
    gc_collect_start();
    gc_helper_collect_regs_and_stack();
    gc_collect_end();
}

mp_lexer_t *mp_lexer_new_from_file(qstr filename) {
    (void)filename;
    mp_raise_OSError(MP_ENOENT);
}

mp_import_stat_t mp_import_stat(const char *path) {
    (void)path;
    return MP_IMPORT_STAT_NO_EXIST;
}

void nlr_jump_fail(void *val) {
    (void)val;
    static const char msg[] = "\nFATAL: nlr_jump_fail, rebooting\n";
    hand_stdio_bridge_write(msg, sizeof msg - 1);
    __sev();
    busy_wait_us_32(200000);
    watchdog_reboot(0, 0, 0);
    for (;;) {
        tight_loop_contents();
    }
}

mp_obj_t mp_builtin_open(size_t n_args, const mp_obj_t *args, mp_map_t *kwargs) {
    (void)n_args;
    (void)args;
    (void)kwargs;
    mp_raise_OSError(MP_ENOENT);
}
MP_DEFINE_CONST_FUN_OBJ_KW(mp_builtin_open_obj, 1, mp_builtin_open);
