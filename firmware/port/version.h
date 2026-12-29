/*
 * Copyright (C) 2026 Xiaomi Corporation
 *
 * SPDX-License-Identifier: Apache-2.0
 */

/*
 * The firmware version string, as derived when the firmware was configured
 * (cmake/version.cmake). No USB descriptor, DAP response, REPL string or
 * diagnostic line carries it yet: the consumer is the follow-up control-link
 * response that reports which build a host is talking to.
 */

#pragma once

// The version string configure baked in, returned verbatim: never NULL, never
// reformatted here. How it was derived is cmake/version.cmake's business.
const char *hand_fw_version(void);
