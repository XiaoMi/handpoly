# SPDX-License-Identifier: Apache-2.0
# Copyright (C) 2026 Xiaomi Corporation

cmake_minimum_required(VERSION 3.13)
set(HAND_FW_PATH ${CMAKE_CURRENT_LIST_DIR})
set(MICROPY_DIR ${HAND_FW_PATH}/lib/micropython)
include(${HAND_FW_PATH}/cmake/board.cmake)
include(${HAND_FW_PATH}/lib/pico-sdk/pico_sdk_init.cmake)
hand_board_assert_resolved()
project(hand-fw C CXX ASM)
set(CMAKE_C_STANDARD 11)
set(CMAKE_CXX_STANDARD 17)
set(HAND_VERSION_SOURCE_DIR ${HAND_FW_PATH})
include(${HAND_FW_PATH}/cmake/version.cmake)
set(HAND_FW_VERSION "${HAND_FW_VERSION}" CACHE STRING
    "Firmware version (derived at configure time from git describe)" FORCE)
pico_sdk_init()
set(FREERTOS_KERNEL_PATH ${HAND_FW_PATH}/lib/FreeRTOS-Kernel)
set(FREERTOS_CONFIG_FILE_DIRECTORY ${HAND_FW_PATH}/port)
add_subdirectory(${FREERTOS_KERNEL_PATH}/portable/ThirdParty/GCC/RP2350_ARM_NTZ
    ${CMAKE_BINARY_DIR}/freertos_kernel)
include(${HAND_FW_PATH}/cmake/micropython.cmake)
add_executable(hand-fw
    src/main.c
    port/usb_dap.c
    port/chan_carrier.c
    port/ctl_link.c
    port/ctl_proto.c
    port/stream_buf.c
    port/board_serial_bridge.c
    port/file_store.c
    port/store_flash.c
    port/version.c
    src/dap/dap_session.c
    src/dap/dap_worker.c
    src/dap/dap_stats.c
    src/dap/probe_hal_rp2350.c
    src/dap/sw_dp_pio.c
    ${MICROPY_SOURCE_PY}
    ${MICROPY_SOURCE_EXTMOD}
    ${MICROPY_SOURCE_LIB}
    ${MICROPY_SOURCE_PORT}
)
pico_set_linker_script(hand-fw ${HAND_FW_PATH}/cmake/hand-fw.ld)
include(${HAND_FW_PATH}/cmake/dap.cmake)
include(${HAND_FW_PATH}/cmake/qcbor.cmake)
include(${HAND_FW_PATH}/cmake/test.cmake)
set(HAND_DAP_PACKET_SIZE "512" CACHE STRING
    "CMSIS-DAP logical packet bytes (64 or 512; USB endpoint MPS stays 64)")
if(NOT "${HAND_DAP_PACKET_SIZE}" MATCHES "^(64|512)$")
    message(FATAL_ERROR "HAND_DAP_PACKET_SIZE must be 64 or 512")
endif()
if(HAND_DAP_PACKET_SIZE STREQUAL "512")
    target_compile_definitions(hand-fw PRIVATE HAND_DAP_PACKET_SIZE=512)
    target_compile_definitions(hand-dap PRIVATE HAND_DAP_PACKET_SIZE=512)
endif()
target_include_directories(hand-fw PRIVATE
    ${MICROPY_INC_CORE}
    ${HAND_BOARD_DIR}
    ${HAND_FW_PATH}/port
    ${HAND_FW_PATH}/src/dap
    ${CMAKE_BINARY_DIR}
)
target_compile_options(hand-fw PRIVATE
    -Wall
    -fno-common
)
target_compile_definitions(hand-fw PRIVATE HAND_FW_VERSION="${HAND_FW_VERSION}")
target_link_libraries(hand-fw
    hand-dap
    hand-qcbor
    pico_stdlib
    tinyusb_device
    pico_usb_reset
    pico_unique_id
    hardware_pio
    hardware_flash
    pico_flash
    hardware_watchdog
    pico_multicore
    FreeRTOS-Kernel-Static
    pico_bootsel_via_double_reset
)
target_compile_definitions(hand-fw PRIVATE PICO_CORE1_STACK_SIZE=0)
pico_enable_stdio_uart(hand-fw 0)
pico_enable_stdio_usb(hand-fw 0)
target_include_directories(hand-fw BEFORE PRIVATE ${HAND_FW_PATH}/port)
option(HAND_DAP_DIAGNOSTIC_CAPTURE "Passive SWD waveform-capture diagnostics (diag builds only)" OFF)
option(HAND_DAP_PROFILE "DAP wall-time profile (diagnostic, not for release)" OFF)
set(HAND_DAP_PROFILE_LEVEL "1" CACHE STRING
    "DAP profile level: 0=query+IO, 1=coarse wire, 2=detail wire, 3=query wall only")
if(HAND_DAP_PROFILE)
    if(HAND_DAP_DIAGNOSTIC_CAPTURE)
        message(FATAL_ERROR "HAND_DAP_PROFILE and HAND_DAP_DIAGNOSTIC_CAPTURE are mutually exclusive")
    endif()
    if(NOT "${HAND_DAP_PROFILE_LEVEL}" MATCHES "^[0123]$")
        message(FATAL_ERROR "HAND_DAP_PROFILE_LEVEL must be 0, 1, 2 or 3")
    endif()
    target_sources(hand-fw PRIVATE ${HAND_FW_PATH}/src/dap/dap_profile.c)
    target_compile_definitions(hand-fw PRIVATE HAND_DAP_PROFILE=1)
    target_compile_definitions(hand-dap PRIVATE HAND_DAP_PROFILE=1)
    target_compile_definitions(hand-fw PRIVATE
        HAND_DAP_PROFILE_LEVEL=${HAND_DAP_PROFILE_LEVEL})
    target_compile_definitions(hand-dap PRIVATE
        HAND_DAP_PROFILE_LEVEL=${HAND_DAP_PROFILE_LEVEL})
    if(HAND_DAP_PROFILE_LEVEL STREQUAL "3")
        target_compile_definitions(hand-fw PRIVATE HAND_DAP_PROFILE_WALL_ONLY=1)
        target_compile_definitions(hand-dap PRIVATE HAND_DAP_PROFILE_WALL_ONLY=1)
    endif()
    if(TARGET FreeRTOS-Kernel-Core)
        target_compile_definitions(FreeRTOS-Kernel-Core INTERFACE HAND_DAP_PROFILE=1)
        if(HAND_DAP_PROFILE_LEVEL STREQUAL "3")
            target_compile_definitions(FreeRTOS-Kernel-Core INTERFACE
                HAND_DAP_PROFILE_WALL_ONLY=1)
        endif()
    endif()
    if(TARGET FreeRTOS-Kernel)
        target_compile_definitions(FreeRTOS-Kernel INTERFACE HAND_DAP_PROFILE=1)
        if(HAND_DAP_PROFILE_LEVEL STREQUAL "3")
            target_compile_definitions(FreeRTOS-Kernel INTERFACE
                HAND_DAP_PROFILE_WALL_ONLY=1)
        endif()
    endif()
    if(HAND_DAP_PROFILE_LEVEL STREQUAL "2")
        target_compile_definitions(hand-fw PRIVATE HAND_DAP_PROFILE_DETAIL=1)
    endif()
endif()
target_compile_definitions(hand-fw PRIVATE
    PICO_ENABLE_USB_RESET_VIA_VENDOR_INTERFACE=1
    PICO_USB_RESET_SUPPORT_MS_OS_20_DESCRIPTOR=0
    PICO_USB_RESET_INCLUDE_DEFAULT_APP_DRIVER_CB=0
    PICO_USB_RESET_MS_OS_20_DESCRIPTOR_ITF=2
)
set_target_properties(hand-fw PROPERTIES OUTPUT_NAME "hand-fw-${PICO_BOARD}")
pico_set_program_name(hand-fw "hand-fw-${PICO_BOARD}")
pico_set_program_version(hand-fw "${HAND_FW_VERSION}")
pico_set_program_description(hand-fw "HANDPoly firmware for ${PICO_BOARD}")
pico_add_extra_outputs(hand-fw)
target_link_options(hand-fw PRIVATE
    -Wl,--print-memory-usage
)
include(${MICROPY_DIR}/py/mkrules.cmake)
