# SPDX-License-Identifier: Apache-2.0
# Copyright (C) 2026 Xiaomi Corporation

# CBOR codec, reused as sources from lib/qcbor.
#
# Fixed upstream revision (gitlink in lib/qcbor, tag v1.6.1):
#   https://github.com/laurencelundblade/QCBOR
#   930708bb86481e88879eb1d87fd4d664f1d69503
#
# Vendored sources are consumed as published: no patch, no local edit. The
# library is declared here rather than through add_subdirectory(lib/qcbor)
# because that would also pull QCBOR's project(), install/export rules, its test
# tree and its own -Os-only-for-shared-libs rule into a cross build.
#
# Only the five sources the firmware needs are compiled; upstream's cmd_line
# tools, examples and test tree are not built. ieee754.c links as an unpulled
# archive member because nothing references IEEE754_* under the subset below:
# the nm check further down proves it.
#
# Accepted CBOR subset (openspec/specs/cbor-codec): definite lengths only,
# integers/byte strings/text strings/arrays/maps/false/true/null, no floats,
# no tags, no breaks, no indefinite-length strings/arrays/maps. The defines are
# PUBLIC so a firmware translation unit that includes a QCBOR header sees the
# same subset the library was built with. QCBOR_DISABLE_EXP_AND_MANTISSA is
# deliberately not passed (QCBOR_DISABLE_TAGS already makes it moot and passing
# it only adds upstream unused-function warnings), and neither is
# QCBOR_DISABLE_NON_INTEGER_LABELS (the wire format is owned by the hand
# repository and may use text labels).
#
# Verify the boundary with:
#   arm-none-eabi-nm -u build/CMakeFiles/hand-qcbor.dir/lib/qcbor/src/*.o
# (must list no pow, __aeabi_[df]* or IEEE754_* reference).

set(HAND_QCBOR_DIR ${HAND_FW_PATH}/lib/qcbor)

set(HAND_QCBOR_SOURCES
    ${HAND_QCBOR_DIR}/src/qcbor_encode.c
    ${HAND_QCBOR_DIR}/src/qcbor_decode.c
    ${HAND_QCBOR_DIR}/src/qcbor_err_to_str.c
    ${HAND_QCBOR_DIR}/src/UsefulBuf.c
    ${HAND_QCBOR_DIR}/src/ieee754.c
)
foreach(src IN LISTS HAND_QCBOR_SOURCES)
    if(NOT EXISTS "${src}")
        message(FATAL_ERROR
            "Missing ${src}; run: git submodule update --init lib/qcbor")
    endif()
endforeach()

add_library(hand-qcbor STATIC ${HAND_QCBOR_SOURCES})

target_include_directories(hand-qcbor
    PUBLIC ${HAND_QCBOR_DIR}/inc
    PRIVATE ${HAND_QCBOR_DIR}/src
)

# Size, not speed: the device image is the constraint and the codec is not on a
# hot path yet.
#
# This explicit -Os must stay after the toolchain's global -O level in the final
# compile command, and it does: pico-sdk passes the global level through the
# language-flag list, while target_compile_options are appended after it. The
# last -O option on a gcc command line wins, so -Os here overrides the global -O3.
# Moving this option earlier (or replacing it with a CMAKE_C_FLAGS entry) would
# silently hand the codec back to the global level, which is exactly what the
# "compiled optimized for size" constraint in the cbor-codec spec forbids.
target_compile_options(hand-qcbor PRIVATE -Os)

target_compile_definitions(hand-qcbor PUBLIC
    USEFULBUF_DISABLE_ALL_FLOAT
    QCBOR_DISABLE_TAGS
    QCBOR_DISABLE_INDEFINITE_LENGTH_STRINGS
    QCBOR_DISABLE_INDEFINITE_LENGTH_ARRAYS
)
