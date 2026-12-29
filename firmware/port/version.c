/*
 * Copyright (C) 2026 Xiaomi Corporation
 *
 * SPDX-License-Identifier: Apache-2.0
 */

/*
 * Firmware version accessor. HAND_FW_VERSION is set once, at configure time, by
 * cmake/version.cmake via CMakeLists.txt. The fallback keeps a host build that
 * does not define it (a throwaway host compile) linkable and honest about
 * what it is.
 */

#include "version.h"

#ifndef HAND_FW_VERSION
#define HAND_FW_VERSION "0.1.0+unknown"
#endif

const char *hand_fw_version(void) { return HAND_FW_VERSION; }
