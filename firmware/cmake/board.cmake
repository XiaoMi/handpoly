# SPDX-License-Identifier: Apache-2.0
# Copyright (C) 2026 Xiaomi Corporation

set(PICO_BOARD hand_rp2354b CACHE STRING "Board type (a firmware/boards/<name> directory)")

set(HAND_BOARDS_DIR "${HAND_FW_PATH}/boards")
set(HAND_BOARD_DIR "${HAND_BOARDS_DIR}/${PICO_BOARD}")
if(NOT EXISTS "${HAND_BOARD_DIR}/${PICO_BOARD}.h" OR NOT EXISTS "${HAND_BOARD_DIR}/board_config.h" OR
   NOT EXISTS "${HAND_BOARD_DIR}/board_ctrl.c")
    file(GLOB HAND_BOARD_CANDIDATES LIST_DIRECTORIES true "${HAND_BOARDS_DIR}/*")
    set(HAND_BOARD_NAMES)
    foreach(candidate IN LISTS HAND_BOARD_CANDIDATES)
        if(IS_DIRECTORY "${candidate}")
            get_filename_component(candidate_name "${candidate}" NAME)
            if(EXISTS "${candidate}/${candidate_name}.h" AND EXISTS "${candidate}/board_config.h" AND
               EXISTS "${candidate}/board_ctrl.c")
                list(APPEND HAND_BOARD_NAMES "${candidate_name}")
            endif()
        endif()
    endforeach()
    message(FATAL_ERROR
        "PICO_BOARD '${PICO_BOARD}' is not a complete repository board: "
        "firmware/boards/${PICO_BOARD}/${PICO_BOARD}.h, board_config.h and board_ctrl.c must all "
        "exist. Repository boards: ${HAND_BOARD_NAMES}")
endif()

set(HAND_BOARD_CTRL_SRC "${HAND_BOARD_DIR}/board_ctrl.c")

set(PICO_BOARD_HEADER_DIRS "${HAND_BOARD_DIR}")
unset(ENV{PICO_BOARD})
unset(ENV{PICO_BOARD_HEADER_DIRS})
unset(ENV{PICO_BOARD_CMAKE_DIRS})

if(EXISTS "${HAND_BOARD_DIR}/board.cmake")
    include("${HAND_BOARD_DIR}/board.cmake")
endif()

function(hand_board_assert_resolved)
    if(NOT DEFINED PICO_BOARD_HEADER_FILE OR
       NOT PICO_BOARD_HEADER_FILE STREQUAL "${HAND_BOARD_DIR}/${PICO_BOARD}.h")
        message(FATAL_ERROR
            "the board header resolved to '${PICO_BOARD_HEADER_FILE}' instead of the "
            "repository's boards/${PICO_BOARD}/${PICO_BOARD}.h")
    endif()
    message(STATUS "hand-fw: board ${PICO_BOARD} header ${PICO_BOARD_HEADER_FILE}")
endfunction()
