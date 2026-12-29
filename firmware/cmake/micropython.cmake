# SPDX-License-Identifier: Apache-2.0
# Copyright (C) 2026 Xiaomi Corporation

# Glue that turns MicroPython into a consumable source library.
#
# Assembles source lists and include dirs only -- no target manipulation
# here, so it can be included before add_executable(). The qstr/moduledefs
# rules (py/mkrules.cmake) are included separately AFTER the target exists
# (see top-level CMakeLists.txt).

set(MICROPY_TARGET hand-fw)

# MICROPY_SOURCE_PY, MICROPY_INC_CORE
include(${MICROPY_DIR}/py/py.cmake)
include(${MICROPY_DIR}/extmod/extmod.cmake)  # MICROPY_SOURCE_EXTMOD

# shared/ + selected lib/ sources (paths mirror ports/rp2/CMakeLists.txt)
set(MICROPY_SOURCE_LIB
    ${MICROPY_DIR}/shared/runtime/gchelper_native.c
    # Both helpers; M33 takes the thumb2 one.
    ${MICROPY_DIR}/shared/runtime/gchelper_thumb1.s
    # interrupt_char.c is NOT linked: our mphalport.c owns both symbols so the
    # setter publishes to core 0 immediately instead of waiting for a VM poll.
    ${MICROPY_DIR}/shared/runtime/pyexec.c
    ${MICROPY_DIR}/shared/runtime/stdout_helpers.c
    ${MICROPY_DIR}/shared/runtime/sys_stdio_mphal.c  # mp_sys_stdout_obj etc.
    ${MICROPY_DIR}/shared/readline/readline.c
    ${MICROPY_DIR}/shared/timeutils/timeutils.c
)

# Our thin port layer. rp2-port driver files can be added here zero-copy:
#   ${MICROPY_DIR}/ports/rp2/modules/machine_pin.c  (needs mpconfig wiring)
set(MICROPY_SOURCE_PORT
    ${HAND_FW_PATH}/port/core1.c
    # The `hand` module: the name/encoding/state layer (pure C) and the
    # pico-sdk pin seam under it.
    ${HAND_FW_PATH}/port/hand_ctrl.c
    ${HAND_BOARD_CTRL_SRC}
    ${HAND_FW_PATH}/port/hand_gpio.c
    ${HAND_FW_PATH}/port/ipc.c
    ${HAND_FW_PATH}/port/mphalport.c
    ${HAND_FW_PATH}/port/machine_pin.c
    ${HAND_FW_PATH}/port/modhand.c
    # Debug-line function switch and the DUT serial port behind it: the mode
    # word/mailbox, the bounded bridge and the UART0/GPIO16-17 seam. Pure C for
    # the first two (host-tested), pico-sdk only in the seam.
    ${HAND_FW_PATH}/port/swd_uart_bridge.c
    ${HAND_FW_PATH}/port/swd_uart_hw_rp2350.c
    ${HAND_FW_PATH}/port/swd_uart_mode.c
    ${HAND_FW_PATH}/port/modmachine.c
    ${HAND_FW_PATH}/port/stdio_bridge.c
    ${HAND_FW_PATH}/port/usb.c
)

# qstr scanning: every file containing MP_QSTR / MP_REGISTER_* must be listed,
# and a removed source leaves its lines behind in build/genhdr/qstr (stale qstrs
# are silent, a stale module or root-pointer line is a link error) -- so
# `rm -rf build/genhdr` after touching this list. These files are preprocessed
# WITHOUT the pico-sdk include chain: keep them free of pico headers (hardware
# access goes through plain C helpers in port/). Pick files individually,
# rp2-port style: NOT the whole MICROPY_SOURCE_LIB (it contains
# gchelper_thumb1.s etc).
set(MICROPY_SOURCE_QSTR
    ${MICROPY_SOURCE_PY}
    ${MICROPY_SOURCE_EXTMOD}
    # MP_REGISTER_ROOT_POINTER(readline_hist)
    ${MICROPY_DIR}/shared/readline/readline.c
    # MP_QSTR / MP_REGISTER_ROOT_POINTER
    ${MICROPY_DIR}/shared/runtime/sys_stdio_mphal.c
    # MP_QSTR / MP_REGISTER_MODULE
    ${HAND_FW_PATH}/port/modmachine.c
    # MP_QSTR / MP_REGISTER_MODULE (the `hand` module)
    ${HAND_FW_PATH}/port/modhand.c
    # MP_QSTR
    ${HAND_FW_PATH}/port/machine_pin.c
)

set(MICROPY_QSTRDEFS_PORT
    ${HAND_FW_PATH}/port/qstrdefsport.h
)
