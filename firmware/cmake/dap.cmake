# SPDX-License-Identifier: Apache-2.0
# Copyright (C) 2026 Xiaomi Corporation

# CMSIS-DAP protocol layer, reused as sources from lib/debugprobe.
#
# Fixed upstream revision:
#   https://github.com/raspberrypi/debugprobe
#   262f9625d75a2bad8d76cc228ee5e21ca3a64d3a
#
# SWD/PIO integration. Upstream DAP.c (command interpreter) is compiled
# unmodified and linked into hand-fw. Only src/dap/dap_query.c may call
# DAP_ProcessCommand(), from the static DAP worker, and only after validating
# complete logical lengths and response bounds. The local sw_dp_pio.c provides
# the SWD bit protocol through the bounded probe.c backend; upstream SW_DP.c
# (bit-bang) is deliberately NOT compiled. JTAG_DP.c, SWO.c, DAP_vendor.c,
# the debugprobe application layer, and the nested freertos submodule are not
# built. The PIO program is a local, MIT-notice-preserving derivative of the
# pinned upstream probe.pio with clockless park_cmd and fixed READ_TAIL(1,8)
# additions; it is loaded through pico_generate_pio_header(). The SWD pads
# (HAND_DAP_SWCLK_PIN / HAND_DAP_SWDIO_PIN from board_config.h) are handled only
# by probe_hal_rp2350.c. lib/debugprobe remains untouched.
#
# Verify the boundary with (artifacts are board-qualified: hand-fw-<board>.elf):
#   nm build/hand-fw-hand_rp2354b.elf | grep -E 'SWD_Transfer|SWJ_Sequence|SWD_Sequence'
# (the local bounded versions must appear, not SW_DP.c bit-bang), and
#   nm build/hand-fw-hand_rp2354b.elf | grep DAP_ExecuteCommand
# (must be absent/unreferenced: the wrapper never calls ExecuteCommands).

set(HAND_DAP_DIR ${HAND_FW_PATH}/lib/debugprobe)
set(HAND_DAP_COMMIT 262f9625d75a2bad8d76cc228ee5e21ca3a64d3a)
set(HAND_DAP_CMSIS_DIR ${HAND_DAP_DIR}/CMSIS_DAP/CMSIS)

# The gitlink pins the revision, but an already-present submodule can be left
# on another checkout. Fail at configure time instead of compiling a protocol
# layer that was not reviewed.
find_package(Git QUIET)
if(GIT_FOUND AND EXISTS "${HAND_DAP_DIR}/.git")
    execute_process(
        COMMAND ${GIT_EXECUTABLE} -C "${HAND_DAP_DIR}" rev-parse HEAD
        OUTPUT_VARIABLE HAND_DAP_ACTUAL_COMMIT
        OUTPUT_STRIP_TRAILING_WHITESPACE
        ERROR_QUIET
    )
    if(NOT HAND_DAP_ACTUAL_COMMIT STREQUAL HAND_DAP_COMMIT)
        message(FATAL_ERROR
            "lib/debugprobe is at ${HAND_DAP_ACTUAL_COMMIT}; expected ${HAND_DAP_COMMIT}")
    endif()
endif()

set(HAND_DAP_SOURCES
    ${HAND_DAP_CMSIS_DIR}/DAP/Firmware/Source/DAP.c
    ${HAND_FW_PATH}/src/dap/dap_query.c
)
foreach(src IN LISTS HAND_DAP_SOURCES)
    if(NOT EXISTS "${src}")
        message(FATAL_ERROR
            "Missing ${src}; run: git submodule update --init lib/debugprobe")
    endif()
endforeach()

add_library(hand-dap STATIC ${HAND_DAP_SOURCES})

# src/dap first: DAP_config.h is ours, never the upstream template or the
# PIO/GPIO config from debugprobe/include.
target_include_directories(hand-dap PRIVATE
    # The debug-line function word: dap_query.c consults it before any path that
    # would touch the board's SWD pads. Plain C header, no SDK.
    ${HAND_FW_PATH}/port
    ${HAND_BOARD_DIR}
    ${HAND_FW_PATH}/src/dap
    ${HAND_DAP_CMSIS_DIR}/DAP/Firmware/Include
    ${HAND_DAP_CMSIS_DIR}/Core/Include
)
# sw_dp_pio.c (compiled into hand-fw) includes our DAP_config.h, which needs the
# CMSIS compiler/DAP include directories too.
target_include_directories(hand-fw PRIVATE
    ${HAND_DAP_CMSIS_DIR}/DAP/Firmware/Include
    ${HAND_DAP_CMSIS_DIR}/Core/Include
)
target_compile_options(hand-dap PRIVATE
    -Wall
    # Keep unreferenced upstream functions (notably DAP_ExecuteCommand) out of
    # the final image: only the query wrapper's DAP_ProcessCommand call should
    # remain reachable.
    -ffunction-sections
    -fdata-sections
)

# DAP.c's upstream DAP_Info computes DAP_PACKET_COUNT - 2. With the honest
# two-slot count this is zero, not an underflow, so no warning suppression is
# needed. dap_query.c still replaces the value with the real count at runtime.
# Local derivative of the pinned upstream probe.pio. It retains the complete
# upstream MIT notice, path and commit, and adds the clockless park_cmd label
# and fixed READ_TAIL(1,8) routine after the upstream wrap point. The generated
# header is compiled only by probe_hal_rp2350.c, which defines the board's SWD
# pads (HAND_DAP_SWCLK_PIN / HAND_DAP_SWDIO_PIN) and SM0 before including it.
# pico_generate_pio_header() adds the generated include directory and dependency
# to hand-fw. The lib/debugprobe submodule itself is not modified.
set(HAND_DAP_PIO ${HAND_FW_PATH}/src/dap/probe.pio)
if(NOT EXISTS "${HAND_DAP_PIO}")
    message(FATAL_ERROR "Missing ${HAND_DAP_PIO}")
endif()
file(READ "${HAND_DAP_PIO}" HAND_DAP_PIO_TEXT)
if(NOT HAND_DAP_PIO_TEXT MATCHES "The MIT License \\(MIT\\)")
    message(FATAL_ERROR "Unexpected probe.pio license header")
endif()
pico_generate_pio_header(hand-fw ${HAND_DAP_PIO})

# --- passive diagnostic capture (HAND_DAP_DIAGNOSTIC_CAPTURE, default OFF) ---
#
# Compiled only in diagnostic builds: the release image gains no code, no
# vendor entry points, and no wire behaviour changes (dap_query.c keeps
# rejecting 0x80-0x82 without the define).
# The capture block is PIO1 (never touched by the probe, which claims in
# pio0), the pads are sampled read-only, and all state is worker-local.
if(HAND_DAP_DIAGNOSTIC_CAPTURE)
    target_sources(hand-fw PRIVATE
        ${HAND_FW_PATH}/src/dap/dap_capture.c
        ${HAND_FW_PATH}/src/dap/cap_hal_rp2350.c
        ${HAND_FW_PATH}/src/dap/hal_pio_snap.c
    )
    target_compile_definitions(hand-fw PRIVATE HAND_DAP_DIAGNOSTIC_CAPTURE=1)
    # dap_query.c (compiled into hand-dap) carries the guarded vendor branch.
    target_compile_definitions(hand-dap PRIVATE HAND_DAP_DIAGNOSTIC_CAPTURE=1)
    pico_generate_pio_header(hand-fw ${HAND_FW_PATH}/src/dap/cap.pio)
endif()

# --- pinned TinyUSB DCD shim ------------------------------------------------
#
# The RP2350 DCD has no endpoint-close API. port/dap_dcd_rp2350.c includes the
# pinned dcd_rp2040.c in its own translation unit so it can reset the DCD's
# private hw_endpoint state after USB_EP_ABORT_DONE. Remove only that one source
# from tinyusb_device_base and let the target build the shim instead; the SDK
# and TinyUSB submodules are not modified.
set(HAND_PICO_SDK_EXPECTED_COMMIT 079c6f39023649b154152db30f1d781e884879bc)
set(HAND_TINYUSB_EXPECTED_COMMIT 86ad6e56c1700e85f1c5678607a762cfe3aa2f47)

if(NOT DEFINED PICO_TINYUSB_PATH OR NOT PICO_TINYUSB_PATH)
    set(PICO_TINYUSB_PATH "${PICO_SDK_PATH}/lib/tinyusb")
endif()

set(HAND_TINYUSB_ORIGINAL_DCD
    "${PICO_TINYUSB_PATH}/src/portable/raspberrypi/rp2040/dcd_rp2040.c")
set(HAND_TINYUSB_RP2040_USB
    "${PICO_TINYUSB_PATH}/src/portable/raspberrypi/rp2040/rp2040_usb.c")
set(HAND_DCD_SHIM
    "${HAND_FW_PATH}/port/dap_dcd_rp2350.c")

if(NOT TARGET tinyusb_device_base)
    message(FATAL_ERROR
        "tinyusb_device_base is missing; the RP2350 DCD shim cannot be wired")
endif()
foreach(required IN ITEMS
        "${HAND_TINYUSB_ORIGINAL_DCD}"
        "${HAND_TINYUSB_RP2040_USB}"
        "${HAND_DCD_SHIM}"
        "${PICO_TINYUSB_PATH}/LICENSE"
        "${PICO_SDK_PATH}/LICENSE.TXT")
    if(NOT EXISTS "${required}")
        message(FATAL_ERROR
            "Missing ${required}; run: git submodule update --init lib/pico-sdk lib/pico-sdk/lib/tinyusb")
    endif()
endforeach()

file(READ "${PICO_TINYUSB_PATH}/LICENSE" HAND_TINYUSB_LICENSE)
if(NOT HAND_TINYUSB_LICENSE MATCHES "MIT License")
    message(FATAL_ERROR "Unexpected TinyUSB license text at ${PICO_TINYUSB_PATH}/LICENSE")
endif()
file(READ "${PICO_SDK_PATH}/LICENSE.TXT" HAND_PICO_SDK_LICENSE)
if(NOT HAND_PICO_SDK_LICENSE MATCHES "Redistribution and use in source and binary forms")
    message(FATAL_ERROR "Unexpected pico-sdk license text")
endif()
file(READ "${HAND_TINYUSB_ORIGINAL_DCD}" HAND_TINYUSB_DCD_TEXT)
if(NOT HAND_TINYUSB_DCD_TEXT MATCHES "The MIT License \\(MIT\\)")
    message(FATAL_ERROR "Unexpected dcd_rp2040.c license header")
endif()
target_sources(hand-fw PRIVATE "${HAND_DCD_SHIM}")

find_package(Git QUIET)
if(NOT GIT_FOUND)
    message(FATAL_ERROR "git is required to verify pinned pico-sdk/TinyUSB sources")
endif()
execute_process(
    COMMAND ${GIT_EXECUTABLE} -C "${PICO_SDK_PATH}" rev-parse HEAD
    OUTPUT_VARIABLE HAND_PICO_SDK_ACTUAL_COMMIT
    OUTPUT_STRIP_TRAILING_WHITESPACE
    ERROR_QUIET)
execute_process(
    COMMAND ${GIT_EXECUTABLE} -C "${PICO_TINYUSB_PATH}" rev-parse HEAD
    OUTPUT_VARIABLE HAND_TINYUSB_ACTUAL_COMMIT
    OUTPUT_STRIP_TRAILING_WHITESPACE
    ERROR_QUIET)
if(NOT HAND_PICO_SDK_ACTUAL_COMMIT STREQUAL HAND_PICO_SDK_EXPECTED_COMMIT)
    message(FATAL_ERROR
        "pico-sdk is at ${HAND_PICO_SDK_ACTUAL_COMMIT}; expected ${HAND_PICO_SDK_EXPECTED_COMMIT} for the DCD shim")
endif()
if(NOT HAND_TINYUSB_ACTUAL_COMMIT STREQUAL HAND_TINYUSB_EXPECTED_COMMIT)
    message(FATAL_ERROR
        "TinyUSB is at ${HAND_TINYUSB_ACTUAL_COMMIT}; expected ${HAND_TINYUSB_EXPECTED_COMMIT} for the DCD shim")
endif()

get_target_property(HAND_TINYUSB_DEVICE_SOURCES tinyusb_device_base INTERFACE_SOURCES)
if(NOT HAND_TINYUSB_DEVICE_SOURCES)
    message(FATAL_ERROR "tinyusb_device_base has no INTERFACE_SOURCES")
endif()
set(HAND_TINYUSB_DEVICE_SOURCES_WITHOUT_DCD)
set(HAND_FOUND_ORIGINAL_DCD FALSE)
foreach(src IN LISTS HAND_TINYUSB_DEVICE_SOURCES)
    get_filename_component(src_abs "${src}" ABSOLUTE)
    get_filename_component(dcd_abs "${HAND_TINYUSB_ORIGINAL_DCD}" ABSOLUTE)
    if(src_abs STREQUAL dcd_abs)
        set(HAND_FOUND_ORIGINAL_DCD TRUE)
    else()
        list(APPEND HAND_TINYUSB_DEVICE_SOURCES_WITHOUT_DCD "${src}")
    endif()
endforeach()
if(NOT HAND_FOUND_ORIGINAL_DCD)
    message(FATAL_ERROR
        "pinned dcd_rp2040.c is not in tinyusb_device_base INTERFACE_SOURCES")
endif()
set_target_properties(tinyusb_device_base PROPERTIES
    INTERFACE_SOURCES "${HAND_TINYUSB_DEVICE_SOURCES_WITHOUT_DCD}")
message(STATUS
    "hand-fw: replacing pinned TinyUSB dcd_rp2040.c with port/dap_dcd_rp2350.c")
