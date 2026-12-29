/*
 * Copyright (C) 2026 Xiaomi Corporation
 *
 * SPDX-License-Identifier: Apache-2.0
 */

#include <stdbool.h>
#include <stddef.h>
#include <stdint.h>
#include <stdio.h>
#include <stdlib.h>
#include <string.h>

#include "board_config.h"
#include "ctl_proto_vector_check.h"

#include "hand_board.h"
#include "hand_usb_itf.h"

#define CHECK_CARRIER_VID (0x1A86U)
#define CHECK_CARRIER_PID (0x55D5U)

const hand_channel_desc_t hand_channels[] = {
    {.channel = "serial:0",
     .transport = HAND_TRANSPORT_UART,
     .endpoint = {.type = HAND_ENDPOINT_USB, .device = HAND_DEVICE_ATTACHED, .interface = 0U,
                  .vid = CHECK_CARRIER_VID, .pid = CHECK_CARRIER_PID, .serial = NULL},
     .peripheral = NULL},
    {.channel = "swd:0",
     .transport = HAND_TRANSPORT_UART,
     .endpoint = {.type = HAND_ENDPOINT_USB, .device = HAND_DEVICE_BOARD,
                  .interface = HAND_USB_ITF_UART, .vid = 0U, .pid = 0U, .serial = NULL},
     .peripheral = NULL},
};
const size_t hand_channel_count = sizeof hand_channels / sizeof hand_channels[0];

const hand_board_desc_t hand_board = {
    .board_id = "hand_rp2354b",
};

static uint8_t error_request[CHECK_FRAME_MAX];

static size_t frame_error_request(void) {
    static const uint8_t request[] = {
        0xa3, 0x62, 0x69, 0x64, 0x01,
        0x66, 0x6d, 0x65, 0x74, 0x68, 0x6f, 0x64, 0x64, 0x70, 0x69, 0x6e, 0x67,
        0x66, 0x70, 0x61, 0x72, 0x61, 0x6d, 0x73, 0x61, 0x78,
    };
    uint8_t payload[sizeof request + 1U];
    size_t out = 0;
    size_t code_at = 0;
    uint8_t code = 1;
    payload[out++] = 0;
    for (size_t i = 0; i < sizeof request; i++) {
        const uint8_t byte = request[i];
        if (byte == 0) {
            payload[code_at] = code;
            code_at = out++;
            code = 1;
        } else {
            payload[out++] = byte;
            code++;
            if (code == 0xFFU && i + 1U < sizeof request) {
                payload[code_at] = code;
                code_at = out++;
                code = 1;
            }
        }
    }
    payload[code_at] = code;
    error_request[0] = 0x00;
    memcpy(&error_request[1], payload, out);
    error_request[1 + out] = 0x00;
    return out + 2;
}

int main(int argc, char **argv) {
    if (argc != 2) {
        fprintf(stderr, "usage: hand-vector-check <generated control-link fixtures directory>\n");
        return 2;
    }
    const char *dir = argv[1];
    int ok = 1;

    check_feed_file(dir, "ping.req.bin");
    ok = ok && check_answer_matches(dir, "pong.res.bin");

    check_feed_file(dir, "describe.req.bin");
    ok = ok && check_answer_matches(dir, "describe.res.bin");

    check_feed(error_request, frame_error_request());
    ok = ok && check_answer_matches(dir, "error.res.bin");

    check_feed_file(dir, "invalid-indefinite.bin");
    static uint8_t pong[CHECK_FRAME_MAX];
    const size_t pong_len = check_read_into(dir, "pong.res.bin", pong, sizeof pong);
    if (check_emitted_len() == 0) {
        fprintf(stderr, "invalid-indefinite.bin: no refusal was emitted\n");
        ok = 0;
    } else if (check_emitted_len() == pong_len && memcmp(check_emitted(), pong, pong_len) == 0) {
        fprintf(stderr, "invalid-indefinite.bin: answered as a valid request\n");
        ok = 0;
    } else {
        printf("invalid-indefinite.bin: rejected\n");
    }

    return ok ? 0 : 1;
}
