/*
 * Copyright (C) 2026 Xiaomi Corporation
 *
 * SPDX-License-Identifier: Apache-2.0
 */

/*
 * hand-fw port configuration: the option set this port needs, written for this
 * board. Keep minimal and diffable against upstream; board-specific overrides go
 * into compile definitions, not here.
 */

#define MICROPY_MPHALPORT_H "mphalport.h"

#include <stdint.h>
#include <alloca.h> // mp_local_alloc() falls back to alloca (see py/pystack.h)

// Required, not cosmetic: shared/readline/readline.c (compiled here) spells
// MP_STATE_PORT(readline_hist), while v1.29 only generates root pointers into
// mp_state_ctx.vm. Remove the alias and the build fails in readline.c. Same
// define as ports/rp2/mpconfigport.h.
#define MP_STATE_PORT MP_STATE_VM

// off_t for stream methods (mirrors ports/embed mpconfigport_common.h)
typedef long mp_off_t;

#ifndef MICROPY_CONFIG_ROM_LEVEL
#define MICROPY_CONFIG_ROM_LEVEL (MICROPY_CONFIG_ROM_LEVEL_FULL_FEATURES)
#endif

// C stack: slack for whatever the outermost frame still uses below the VM's
// own recursion. The value is slack, not a derivation, and a fresh
// -fstack-usage measurement is still owed (docs/dual-core.md, step 4); treat it
// as a TODO, not a minimum.
#define MICROPY_STACK_CHECK_MARGIN (1024)

#define MICROPY_ENABLE_GC (1)
#define MICROPY_STACK_CHECK (1)
#define MICROPY_ENABLE_SCHEDULER (1)

// Ctrl-C at REPL: our mphalport.c owns the interrupt-char symbols and
// publishes selector changes immediately; core 0 extracts and tags events with
// that epoch.
#define MICROPY_KBD_EXCEPTION (1)

// Final pending callbacks may re-enable interrupts after pyexec's own disable.
// Reset at the real execution boundaries, even with the next command buffered.
// No SDK/runtime types here: this header also goes through qstr preprocessing.
void hand_vm_exec_reset_interrupt(void);
#define MICROPY_BOARD_BEFORE_PYTHON_EXEC(input_kind, exec_flags) hand_vm_exec_reset_interrupt()
#define MICROPY_BOARD_AFTER_PYTHON_EXEC(input_kind, exec_flags, exception, result)                 \
    hand_vm_exec_reset_interrupt()

#define MICROPY_ENABLE_COMPILER (1)
#define MICROPY_HELPER_REPL (1)
#define MICROPY_PY_BUILTINS_HELP (1)
#define MICROPY_PY_BUILTINS_HELP_MODULES (1)
#define MICROPY_PY_BUILTINS_INPUT (1)

#define MICROPY_FLOAT_IMPL (MICROPY_FLOAT_IMPL_FLOAT)
#define MICROPY_LONGINT_IMPL (MICROPY_LONGINT_IMPL_MPZ)

#define MICROPY_PY_ERRNO (1)
#define MICROPY_PY_GC (1)
#define MICROPY_PY_TIME (1)
#define MICROPY_PY_MACHINE_MEMX (1)
#define MICROPY_PY_RANDOM (1)
#define MICROPY_PY_OS (0) // needs VFS/port glue; enable with filesystem
#define MICROPY_PY_SYS (1)
#define MICROPY_PY_SYS_STDFILES (1)
#define MICROPY_PY_SYS_MAXSIZE (1)
// Feeds sys.platform and, via MICROPY_BANNER_MACHINE, the REPL banner and
// sys.implementation._machine.
#define MICROPY_PY_SYS_PLATFORM "hand"
#define MICROPY_HW_BOARD_NAME "HANDPoly"
#define MICROPY_HW_MCU_NAME "RP2350"

// `open` / `io.open` exist regardless (py/modio.c + our mp_builtin_open stub in
// src/main.c raises ENOENT): there is no MICROPY_* option to compile it out
// short of MICROPY_PY_IO=0, which would also drop io and sys.stdout.buffer.

/*
 * Keep stdin (thus Ctrl-C) alive from the VM loop. MICROPY_EVENT_POLL_HOOK
 * alone is not enough: it runs only while Python is blocked, so a tight loop
 * would be uninterruptible. Same trick as ports/esp8266, counter included: the
 * hook lands every 16 branches/returns and hand_vm_hook() rate-limits the rest
 * to 1 kHz.
 *
 * Not covered: a long native call that skips mp_hal_delay_ms, compiling a big
 * script, mp_hal_delay_us busy-waits.
 */
void hand_vm_hook(void);
void hand_vm_hook_return(void);
#define MICROPY_VM_HOOK_COUNT (16)
#define MICROPY_VM_HOOK_INIT static uint vm_hook_divisor = MICROPY_VM_HOOK_COUNT;
#define MICROPY_VM_HOOK_POLL                                                                       \
    if (--vm_hook_divisor == 0) {                                                                  \
        vm_hook_divisor = MICROPY_VM_HOOK_COUNT;                                                   \
        hand_vm_hook();                                                                            \
    }
#define MICROPY_VM_HOOK_LOOP MICROPY_VM_HOOK_POLL
#define MICROPY_VM_HOOK_RETURN                                                                     \
    if (--vm_hook_divisor == 0) {                                                                  \
        vm_hook_divisor = MICROPY_VM_HOOK_COUNT;                                                   \
        hand_vm_hook_return();                                                                     \
    }

/*
 * Inert either way. shared/libc/printf.c *is* linked (MICROPY_SOURCE_EXTMOD),
 * but its whole body sits behind this macro, so at 0 it is an empty object; at
 * 1 it would define printf/snprintf/..., which pico_stdio's
 * --wrap=printf,vprintf,puts,putchar,snprintf,vsnprintf redirects to pico's own
 * formatter anyway. mp_printf never goes through any of that: it uses
 * MicroPython's formatter and then mp_plat_print (our ring).
 */
#define MICROPY_USE_INTERNAL_PRINTF (0)
#define MICROPY_MODULE_BUILTIN_INIT (1)
// Half the default hash width of FULL_FEATURES (2 bytes): less ROM per qstr,
// more collisions. The host-side qstr tooling reads this from the same header,
// so both sides agree -- but genhdr/ is not rebuilt from header changes
// (py/mkrules.cmake): wipe build/genhdr after changing this.
#define MICROPY_QSTR_BYTES_IN_HASH (1)
#define MP_SSIZE_MAX (0x7fffffff) // newlib lacks SSIZE_MAX (rp2-style)
