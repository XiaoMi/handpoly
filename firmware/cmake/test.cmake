# SPDX-License-Identifier: Apache-2.0
# Copyright (C) 2026 Xiaomi Corporation

# Control-link vector checks behind the explicit hand-test target: the normal
# build touches none of this; hand-test generates the vectors into the build
# directory and compiles and runs both checkers against them.

find_program(HAND_HOST_CC NAMES cc gcc clang)
find_program(HAND_PYTHON3 NAMES python3 python)
find_program(HAND_PY_LAUNCHER NAMES py)

set(HAND_VECTOR_FIXTURES ${CMAKE_BINARY_DIR}/control-link-fixtures)
set(HAND_CONTROL_LINK_GENERATOR
    ${HAND_FW_PATH}/../scripts/generate-control-link-fixtures.py)
set(HAND_GENERATED_VECTORS
    ${HAND_VECTOR_FIXTURES}/ping.req.bin
    ${HAND_VECTOR_FIXTURES}/pong.res.bin
    ${HAND_VECTOR_FIXTURES}/describe.req.bin
    ${HAND_VECTOR_FIXTURES}/describe.res.bin
    ${HAND_VECTOR_FIXTURES}/stream-open.req.bin
    ${HAND_VECTOR_FIXTURES}/stream-open.res.bin
    ${HAND_VECTOR_FIXTURES}/stream-configure.req.bin
    ${HAND_VECTOR_FIXTURES}/stream-configure.res.bin
    ${HAND_VECTOR_FIXTURES}/stream-data.bin
    ${HAND_VECTOR_FIXTURES}/error.res.bin
    ${HAND_VECTOR_FIXTURES}/put.req.bin
    ${HAND_VECTOR_FIXTURES}/put.res.bin
    ${HAND_VECTOR_FIXTURES}/get.req.bin
    ${HAND_VECTOR_FIXTURES}/get.res.bin
    ${HAND_VECTOR_FIXTURES}/list.req.bin
    ${HAND_VECTOR_FIXTURES}/list.res.bin
    ${HAND_VECTOR_FIXTURES}/remove.req.bin
    ${HAND_VECTOR_FIXTURES}/remove.res.bin
    ${HAND_VECTOR_FIXTURES}/path-invalid.res.bin
    ${HAND_VECTOR_FIXTURES}/invalid-indefinite.bin
)

set(HAND_VECTOR_SOURCES
    ${HAND_QCBOR_SOURCES}
    ${HAND_FW_PATH}/port/ctl_proto.c
    ${HAND_FW_PATH}/port/stream_buf.c
    ${HAND_FW_PATH}/port/swd_uart_bridge.c
    ${HAND_FW_PATH}/port/ctl_proto_vector_stubs.c
)
set(HAND_VECTOR_DEFINES
    -DUSEFULBUF_DISABLE_ALL_FLOAT
    -DQCBOR_DISABLE_TAGS
    -DQCBOR_DISABLE_INDEFINITE_LENGTH_STRINGS
    -DQCBOR_DISABLE_INDEFINITE_LENGTH_ARRAYS
)
set(HAND_VECTOR_INCLUDES
    -I${HAND_QCBOR_DIR}/inc
    -I${HAND_FW_PATH}/port
    -I${HAND_BOARD_DIR}
)
set(HAND_VECTOR_DEPENDS
    ${HAND_QCBOR_SOURCES}
    ${HAND_FW_PATH}/port/ctl_proto.c
    ${HAND_FW_PATH}/port/ctl_proto.h
    ${HAND_FW_PATH}/port/chan_carrier.h
    ${HAND_FW_PATH}/port/stream_buf.c
    ${HAND_FW_PATH}/port/stream_buf.h
    ${HAND_FW_PATH}/port/swd_uart_bridge.c
    ${HAND_FW_PATH}/port/swd_uart_bridge.h
    ${HAND_FW_PATH}/port/ctl_proto_vector_stubs.c
    ${HAND_FW_PATH}/port/ctl_proto_vector_check.h
    ${HAND_FW_PATH}/port/ctl_link.h
    ${HAND_FW_PATH}/port/hand_board.h
    ${HAND_FW_PATH}/port/hand_usb_itf.h
    ${HAND_FW_PATH}/port/file_store.h
    ${HAND_FW_PATH}/port/swd_uart_hw.h
    ${HAND_FW_PATH}/port/swd_uart_mode.h
    ${HAND_FW_PATH}/port/usb.h
    ${HAND_BOARD_DIR}/board_config.h
)

if(HAND_PYTHON3)
    set(HAND_GENERATE_COMMANDS
        COMMAND ${HAND_PYTHON3} ${HAND_CONTROL_LINK_GENERATOR}
            --write ${HAND_VECTOR_FIXTURES})
elseif(HAND_PY_LAUNCHER)
    set(HAND_GENERATE_COMMANDS
        COMMAND ${HAND_PY_LAUNCHER} -3 ${HAND_CONTROL_LINK_GENERATOR}
            --write ${HAND_VECTOR_FIXTURES})
else()
    set(HAND_GENERATE_COMMANDS
        COMMAND ${CMAKE_COMMAND} -E echo
            "hand-test needs Python 3 (python3, python or py -3): none found"
        COMMAND ${CMAKE_COMMAND} -E false)
endif()

add_custom_command(
    OUTPUT ${HAND_GENERATED_VECTORS}
    ${HAND_GENERATE_COMMANDS}
    DEPENDS ${HAND_CONTROL_LINK_GENERATOR}
    COMMENT "Generating the control-link vector fixtures into ${HAND_VECTOR_FIXTURES}"
    VERBATIM
)

function(hand_vector_check name source binary)
    if(HAND_HOST_CC)
        set(check_commands
            COMMAND ${HAND_HOST_CC} -std=c11 -Wall ${HAND_VECTOR_DEFINES}
                ${HAND_VECTOR_INCLUDES} ${HAND_VECTOR_SOURCES} ${source}
                -o ${binary}
            COMMAND ${binary} ${HAND_VECTOR_FIXTURES})
    else()
        set(check_commands
            COMMAND ${CMAKE_COMMAND} -E echo
                "hand-test needs a host C compiler (cc, gcc or clang): none found"
            COMMAND ${CMAKE_COMMAND} -E false)
    endif()
    add_custom_command(
        OUTPUT ${binary}
        ${check_commands}
        DEPENDS ${HAND_GENERATED_VECTORS} ${HAND_CONTROL_LINK_GENERATOR}
            ${HAND_VECTOR_DEPENDS} ${source}
        VERBATIM
    )
    add_custom_target(${name} DEPENDS ${binary})
endfunction()

hand_vector_check(hand-vector-check-run
    ${HAND_FW_PATH}/port/ctl_proto_vector_check.c
    ${CMAKE_BINARY_DIR}/hand-vector-check)
hand_vector_check(hand-stream-vector-check-run
    ${HAND_FW_PATH}/port/ctl_proto_stream_vector_check.c
    ${CMAKE_BINARY_DIR}/hand-stream-vector-check)

add_custom_target(hand-test
    DEPENDS hand-vector-check-run hand-stream-vector-check-run)
