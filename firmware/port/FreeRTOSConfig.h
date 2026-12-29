/*
 * Copyright (C) 2026 Xiaomi Corporation
 *
 * SPDX-License-Identifier: Apache-2.0
 */

/*
 * FreeRTOS configuration for hand-fw (docs/dual-core.md).
 *
 * Scope: core 0 only. configNUMBER_OF_CORES is deliberately left at its
 * default of 1, so the kernel never touches core 1 (MicroPython, bare metal).
 * Setting it to 2 would give core 1 a kernel idle task and enable the port's
 * SMP paths. The port requires the three privilege settings below.
 */
#define configENABLE_MPU 0
#define configENABLE_TRUSTZONE 0
#define configRUN_FREERTOS_SECURE_ONLY 1

// No core-0 task uses floating point today (printf here is pico's own
// formatter, not newlib's), but leaving FP context saving on costs one register
// batch on switch and removes a silent-corruption trap for the next tenant.
#define configENABLE_FPU 1

/*
 * "As of right now this is the only value ... that has been tested" (port
 * README). 16 == level 1 of 16 (4 implemented priority bits on RP2350): IRQs
 * whose priority value is >= 16 -- level 1 and less urgent -- may call FromISR
 * APIs. The SDK defaults sit inside that but are not the lowest level:
 * PICO_DEFAULT_IRQ_PRIORITY is 0x80 (level 8) while PICO_LOWEST_IRQ_PRIORITY is
 * 0xff.
 */
#define configMAX_SYSCALL_INTERRUPT_PRIORITY 16

// 1 kHz: the pump's idle fallback cadence. The tick takes no spinlock in this
// build (the port's software-spinlock locks only exist for
// configNUMBER_OF_CORES > 1), so the cost is the ISR itself.
#define configTICK_RATE_HZ (1000)

/*
 * Do NOT define configSYSTICK_CLOCK_HZ: the port reads its presence as "SysTick
 * runs from a different clock than the core" and clears the CLKSOURCE bit,
 * while vPortSetupTimerInterrupt() still derives the reload from
 * clock_get_hz(clk_sys). The resulting tick is far below 1 kHz, which starves
 * the pump; see docs/dual-core.md.
 */
#define configCPU_CLOCK_HZ (150000000)

#define configMAX_PRIORITIES (8)
#define configMINIMAL_STACK_SIZE ((configSTACK_DEPTH_TYPE)256)
#define configTICK_TYPE_WIDTH_IN_BITS TICK_TYPE_WIDTH_32_BITS
#define configSTACK_DEPTH_TYPE uint32_t

// The IO task and the DAP worker share priority +2. Time slicing is required:
// a long DAP query must yield to USB/REPL, and a host flooding USB must not
// starve the worker. (The idle task is below both and is not timesliced.)
#define configUSE_PREEMPTION 1
#define configUSE_TIME_SLICING 1
#define configUSE_TICKLESS_IDLE 0

#if defined(HAND_DAP_PROFILE) && (HAND_DAP_PROFILE) && !HAND_DAP_PROFILE_WALL_ONLY
// Optional, default-OFF profiling only. The hooks are implemented in
// src/main.c; the worker/profile code has no FreeRTOS dependency. These
// macros are absent from normal builds, so the normal scheduler path and
// image remain unchanged.
void hand_dap_profile_task_switch_in(void);
void hand_dap_profile_task_switch_out(void);
#define traceTASK_SWITCHED_IN() hand_dap_profile_task_switch_in()
#define traceTASK_SWITCHED_OUT() hand_dap_profile_task_switch_out()
#endif

#define configUSE_TASK_NOTIFICATIONS 1
#define configUSE_MUTEXES 1
#define configUSE_RECURSIVE_MUTEXES 1
#define configUSE_COUNTING_SEMAPHORES 1
#define configUSE_QUEUE_SETS 0
// Static only: tasks and their stacks live in .bss, so nothing on core 0 can
// malloc and heap_1..5 is not linked at all. (MicroPython's heap on core 1 is
// its own static array.)
#define configSUPPORT_STATIC_ALLOCATION 1
#define configSUPPORT_DYNAMIC_ALLOCATION 0
// pico_sync / pico_time interop: the port installs SDK-side hooks so SDK
// mutexes and semaphores taken from a task behave like RTOS ones (priority
// inheritance), while calls from core 1 (not the RTOS core) fall back to spin
// unlock + __wfe().
#define configSUPPORT_PICO_SYNC_INTEROP 1
#define configSUPPORT_PICO_TIME_INTEROP 1

// vApplicationIdleHook() -> __wfe(): the idle task has no WFI otherwise.
#define configUSE_IDLE_HOOK 1
#define configUSE_TICK_HOOK 0
#define configQUEUE_REGISTRY_SIZE 0
#define configUSE_APPLICATION_TASK_TAG 0
#define configNUM_THREAD_LOCAL_STORAGE_POINTERS 0
// See configTIMER_QUEUE_LENGTH for why the timer task exists.
#define configUSE_TIMERS 1
#define configTIMER_TASK_PRIORITY (configMAX_PRIORITIES - 1)
// The pico_sync interop wakes tasks via xEventGroupSetBitsFromISR ->
// xTimerPendFunctionCallFromISR (hence configUSE_TIMERS and
// configUSE_TRACE_FACILITY), and a full timer queue drops it silently.
#define configTIMER_QUEUE_LENGTH 16
#define configTIMER_TASK_STACK_DEPTH (configMINIMAL_STACK_SIZE)
#define configUSE_CO_ROUTINES 0
#define configUSE_NEWLIB_REENTRANT 0
#define configUSE_PORT_OPTIMISED_TASK_SELECTION 0
#define configUSE_TRACE_FACILITY 1
#define configGENERATE_RUN_TIME_STATS 0
#define configCHECK_FOR_STACK_OVERFLOW 2
#define configUSE_MALLOC_FAILED_HOOK 0

// The DAP worker waits on its notification with portMAX_DELAY, which blocks
// indefinitely only when vTaskSuspend is enabled.
#define INCLUDE_vTaskSuspend 1
#define INCLUDE_vTaskDelay 1
#define INCLUDE_vTaskDelayUntil 1
#define INCLUDE_vTaskDelete 1
#define INCLUDE_xTaskGetCurrentTaskHandle 1
#define INCLUDE_xTaskGetSchedulerState 1
#define INCLUDE_uxTaskPriorityGet 1
#define INCLUDE_xTaskAbortDelay 1
#define INCLUDE_xTimerPendFunctionCall 1
#define INCLUDE_uxTaskGetStackHighWaterMark 1

// A FreeRTOS assert is a fatal firmware bug on core 0: print what we can,
// reboot.
void __attribute__((noreturn)) vAssertCalled(const char *file, int line);
#define configASSERT(x)                                                                            \
    do {                                                                                           \
        if (!(x)) {                                                                                \
            vAssertCalled(__FILE__, __LINE__);                                                     \
        }                                                                                          \
    } while (0)
