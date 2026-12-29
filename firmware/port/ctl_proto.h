/*
 * Copyright (C) 2026 Xiaomi Corporation
 *
 * SPDX-License-Identifier: Apache-2.0
 */

#pragma once

#include <stdbool.h>
#include <stddef.h>
#include <stdint.h>

struct hand_ctl_info {
    const char *firmware;
    const char *hw_id;
    uint64_t uptime_ms;
    uint32_t heartbeat;
};

bool hand_ctl_proto_feed(const uint8_t *buf, size_t len, const struct hand_ctl_info *info);

bool hand_ctl_proto_stream_pump(void);

void hand_ctl_proto_streams_reset(void);

bool hand_ctl_proto_stream_frame(bool record, uint16_t stream, const uint8_t *data, size_t len);
