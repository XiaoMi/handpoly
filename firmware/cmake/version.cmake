# SPDX-License-Identifier: Apache-2.0
# Copyright (C) 2026 Xiaomi Corporation

# Firmware version, derived from the repository state at configure time.
#
# Input:
#   HAND_VERSION_SOURCE_DIR  the tree to describe. CMakeLists.txt sets it to this
#                            repository before the include(); the empty/unset
#                            fallback to this file's parent directory exists only
#                            for a bare `cmake -P cmake/version.cmake`.
# Output:
#   HAND_FW_VERSION          the version string, always set.
#
# One `git describe` picks the version, and whether the work tree is dirty is
# decided in exactly one place (`--dirty`, which ignores untracked files) so a
# tagged and an untagged build can never disagree about what "dirty" means:
#
#   a fw-v* tag is reachable  the describe text itself: fw-v0.2.0 at the tag,
#                             fw-v0.2.0-3-gabc1234 three commits past it, and any
#                             other name after the prefix as-is (no
#                             version-shaped tag glob beyond the namespace: the
#                             control-link capability says the describe text is
#                             the version, so there is no "unparseable" case to
#                             handle). A tag outside the namespace, such as the
#                             platform's own v0.2.0, never names a firmware build;
#   no fw-v* tag reachable    0.1.0+<sha> from `git describe --always`, plus
#                             -dirty when a tracked file is modified;
#   git cannot describe       0.1.0+unknown (no repository metadata at all),
#                             which is also what port/version.c falls back to
#                             when the define is absent.
#
# Nothing here reformats the tagged form: fw-v0.2.0-3-gabc1234 is not semver
# build metadata, it is the form the control-link capability names.

set(_hand_version_dir "${HAND_VERSION_SOURCE_DIR}")
if("${_hand_version_dir}" STREQUAL "")
    get_filename_component(_hand_version_dir "${CMAKE_CURRENT_LIST_DIR}/.." ABSOLUTE)
endif()

find_program(_hand_version_git NAMES git)
set(_hand_version_tagged_rc 1)
set(_hand_version_always_rc 1)
set(_hand_version_tagged "")
set(_hand_version_always "")

if(_hand_version_git)
    execute_process(
        COMMAND "${_hand_version_git}" -C "${_hand_version_dir}"
            describe --tags --match "fw-v*" --dirty --abbrev=7
        OUTPUT_VARIABLE _hand_version_tagged
        OUTPUT_STRIP_TRAILING_WHITESPACE
        ERROR_QUIET
        RESULT_VARIABLE _hand_version_tagged_rc
    )
endif()

if(_hand_version_tagged_rc EQUAL 0 AND NOT "${_hand_version_tagged}" STREQUAL "")
    set(_hand_version "${_hand_version_tagged}")
else()
    if(_hand_version_git)
        execute_process(
            COMMAND "${_hand_version_git}" -C "${_hand_version_dir}"
                describe --always --dirty --abbrev=7 --match "fw-v*"
            OUTPUT_VARIABLE _hand_version_always
            OUTPUT_STRIP_TRAILING_WHITESPACE
            ERROR_QUIET
            RESULT_VARIABLE _hand_version_always_rc
        )
    endif()
    if(_hand_version_always_rc EQUAL 0 AND NOT "${_hand_version_always}" STREQUAL "")
        set(_hand_version "0.1.0+${_hand_version_always}")
    else()
        set(_hand_version "0.1.0+unknown")
    endif()
endif()

set(HAND_FW_VERSION "${_hand_version}")
# One line, so a configure log and a `cmake -P` run both show what was derived.
message(STATUS "hand-fw: firmware version ${HAND_FW_VERSION}")
