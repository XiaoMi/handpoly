/*
 * Copyright (C) 2026 Xiaomi Corporation
 *
 * SPDX-License-Identifier: Apache-2.0
 */

#include <stdbool.h>
#include <stddef.h>
#include <stdint.h>
#include <stdio.h>
#include <string.h>

#include "qcbor/qcbor_encode.h"

#include "ctl_link.h"
#include "ctl_proto.h"
#include "ctl_proto_vector_check.h"
#include "hand_board.h"
#include "stream_buf.h"
#include "swd_uart_bridge.h"

const hand_channel_desc_t hand_channels[] = {
    {.channel = "uart:0",
     .transport = HAND_TRANSPORT_UART,
     .endpoint = {.type = HAND_ENDPOINT_CONTROL,
                  .device = HAND_DEVICE_BOARD,
                  .interface = 0U,
                  .vid = 0U,
                  .pid = 0U,
                  .serial = NULL,
                  .stream = 0U},
     .peripheral = NULL,
     .uart_index = 1U,
     .tx_pin = 4U,
     .rx_pin = 5U,
     .uart_aux = 0U},
};
const size_t hand_channel_count = sizeof hand_channels / sizeof hand_channels[0];

const hand_board_desc_t hand_board = {
    .board_id = "pico2",
};

static size_t frame_cobs(UsefulBufC item, uint8_t *framed, size_t cap) {
    size_t out = 2;
    size_t code_at = 1;
    uint8_t code = 1;
    for (size_t i = 0; i < item.len; i++) {
        const uint8_t byte = ((const uint8_t *)item.ptr)[i];
        if (byte == 0) {
            framed[code_at] = code;
            code_at = out++;
            code = 1;
        } else {
            if (out == cap - 1U) {
                return 0;
            }
            framed[out++] = byte;
            code++;
            if (code == 0xFFU && i + 1U < item.len) {
                framed[code_at] = code;
                code_at = out++;
                code = 1;
            }
        }
    }
    framed[code_at] = code;
    framed[0] = 0x00;
    framed[out] = 0x00;
    return out + 1;
}

static size_t frame_request(uint8_t *framed, size_t cap, uint32_t id, const char *method,
                            uint64_t stream, const uint8_t *data, size_t len) {
    uint8_t cbor[128];
    QCBOREncodeContext enc;
    QCBOREncode_Init(&enc, (UsefulBuf){cbor, sizeof cbor});
    QCBOREncode_OpenMap(&enc);
    QCBOREncode_AddUInt64ToMapSZ(&enc, "id", id);
    QCBOREncode_AddTextToMapSZ(&enc, "method", UsefulBuf_FromSZ(method));
    QCBOREncode_OpenMapInMapSZ(&enc, "params");
    QCBOREncode_AddUInt64ToMapSZ(&enc, "stream", stream);
    QCBOREncode_AddBytesToMapSZ(&enc, "data", (UsefulBufC){data, len});
    QCBOREncode_CloseMap(&enc);
    QCBOREncode_CloseMap(&enc);
    UsefulBufC item;
    if (QCBOREncode_Finish(&enc, &item) != QCBOR_SUCCESS) {
        return 0;
    }
    return frame_cobs(item, framed, cap);
}

// The members a stream.configure request carries; every case states all of them.
typedef struct {
    uint64_t baud_rate;
    uint64_t data_bits;
    const char *parity;
    uint64_t stop_bits;
} check_coding_t;

static size_t frame_configure(uint8_t *framed, size_t cap, uint32_t id,
                              const check_coding_t *coding, const char *extra_name,
                              uint64_t extra_value) {
    uint8_t cbor[160];
    QCBOREncodeContext enc;
    QCBOREncode_Init(&enc, (UsefulBuf){cbor, sizeof cbor});
    QCBOREncode_OpenMap(&enc);
    QCBOREncode_AddUInt64ToMapSZ(&enc, "id", id);
    QCBOREncode_AddTextToMapSZ(&enc, "method", UsefulBuf_FromSZ("stream.configure"));
    QCBOREncode_OpenMapInMapSZ(&enc, "params");
    QCBOREncode_AddUInt64ToMapSZ(&enc, "stream", 0U);
    QCBOREncode_AddUInt64ToMapSZ(&enc, "baud_rate", coding->baud_rate);
    QCBOREncode_AddUInt64ToMapSZ(&enc, "data_bits", coding->data_bits);
    QCBOREncode_AddTextToMapSZ(&enc, "parity", UsefulBuf_FromSZ(coding->parity));
    QCBOREncode_AddUInt64ToMapSZ(&enc, "stop_bits", coding->stop_bits);
    if (extra_name != NULL) {
        QCBOREncode_AddUInt64ToMapSZ(&enc, extra_name, extra_value);
    }
    QCBOREncode_CloseMap(&enc);
    QCBOREncode_CloseMap(&enc);
    UsefulBufC item;
    if (QCBOREncode_Finish(&enc, &item) != QCBOR_SUCCESS) {
        return 0;
    }
    return frame_cobs(item, framed, cap);
}

static bool pump_frame(uint8_t index, const uint8_t *bytes, size_t len) {
    if (hand_stream_buf_push(index, bytes, len) != len) {
        return false;
    }
    hand_ctl_link_round_begin();
    return hand_ctl_proto_stream_pump();
}

static bool emitted_contains(const char *text) {
    const size_t len = strlen(text);
    const uint8_t *const seen = check_emitted();
    const size_t have = check_emitted_len();
    if (have < len) {
        return false;
    }
    for (size_t i = 0; i + len <= have; i++) {
        if (memcmp(&seen[i], text, len) == 0) {
            return true;
        }
    }
    return false;
}

int main(int argc, char **argv) {
    if (argc != 2) {
        fprintf(stderr,
                "usage: hand-stream-vector-check <generated control-link fixtures directory>\n");
        return 2;
    }
    const char *dir = argv[1];
    int ok = 1;

    check_feed_file(dir, "stream-open.req.bin");
    ok = ok && check_answer_matches(dir, "stream-open.res.bin");

    check_emitted_reset();
    check_feed_file(dir, "stream-configure.req.bin");
    ok = ok && check_answer_matches(dir, "stream-configure.res.bin");

    // A configuration the peripheral's clock allows, applied by the real
    // bridge and programmed into the stubbed UART hardware.
    static const check_coding_t valid = {
        .baud_rate = 38400U,
        .data_bits = 7U,
        .parity = "odd",
        .stop_bits = 2U,
    };
    static const hand_uart_coding_t expected_valid = {
        .bit_rate = 38400U,
        .stop_bits = 2U,
        .parity = 1U,
        .data_bits = 7U,
    };
    {
        uint8_t framed[192];
        const size_t len = frame_configure(framed, sizeof framed, 5U, &valid, NULL, 0U);
        check_emitted_reset();
        check_feed(framed, len);
        const hand_uart_coding_t *const hw = check_uart_hw_coding();
        if (check_emitted_len() == 0 || emitted_contains("error")) {
            fprintf(stderr, "valid configure: refused\n");
            ok = 0;
        } else if (check_uart_hw_applies() == 0U ||
                   memcmp(hw, &expected_valid, sizeof expected_valid) != 0) {
            fprintf(stderr, "valid configure: the hardware holds %u baud, %u%c%u (%u applies)\n",
                    (unsigned)hw->bit_rate, (unsigned)hw->data_bits,
                    hw->parity == 0U ? 'N' : (hw->parity == 1U ? 'O' : 'E'),
                    hw->stop_bits == 2U ? 2U : 1U, check_uart_hw_applies());
            ok = 0;
        } else {
            printf("valid configure: applied %u\n", (unsigned)valid.baud_rate);
        }
    }

    // A bit rate above what the peripheral's clock produces, sent with every
    // other member changed: refused, and nothing reaches the hardware.
    {
        const unsigned applies_before = check_uart_hw_applies();
        const hand_uart_coding_t prior = *check_uart_hw_coding();
        const check_coding_t beyond_clock = {
            .baud_rate = (uint64_t)CHECK_UART_CLOCK_HZ / 16U + 1U,
            .data_bits = 8U,
            .parity = "even",
            .stop_bits = 1U,
        };
        uint8_t framed[192];
        const size_t len = frame_configure(framed, sizeof framed, 6U, &beyond_clock, NULL, 0U);
        check_emitted_reset();
        check_feed(framed, len);
        if (check_emitted_len() == 0 || !emitted_contains("invalid-params") ||
            !emitted_contains("baud_rate")) {
            fprintf(stderr,
                    "baud_rate beyond the peripheral clock: no refusal naming the member\n");
            ok = 0;
        } else if (check_uart_hw_applies() != applies_before) {
            fprintf(stderr, "baud_rate beyond the peripheral clock: the hardware was applied to\n");
            ok = 0;
        } else if (memcmp(check_uart_hw_coding(), &prior, sizeof prior) != 0) {
            fprintf(stderr, "baud_rate beyond the peripheral clock: the prior coding is gone\n");
            ok = 0;
        } else {
            printf("baud_rate beyond the peripheral clock: refused, no apply, prior coding kept\n");
        }

        static const check_coding_t valid_default = {
            .baud_rate = 115200U,
            .data_bits = 8U,
            .parity = "none",
            .stop_bits = 1U,
        };
        const size_t clock_hz_len =
            frame_configure(framed, sizeof framed, 7U, &valid_default, "clock_hz", 12000000U);
        check_emitted_reset();
        check_feed(framed, clock_hz_len);
        if (check_emitted_len() == 0 || !emitted_contains("invalid-params") ||
            !emitted_contains("clock_hz")) {
            fprintf(stderr, "configure with clock_hz: no refusal naming the member\n");
            ok = 0;
        } else if (check_uart_hw_applies() != applies_before ||
                   memcmp(check_uart_hw_coding(), &prior, sizeof prior) != 0) {
            fprintf(stderr, "configure with clock_hz: the hardware coding changed\n");
            ok = 0;
        } else {
            printf("configure with clock_hz: refused naming the member\n");
        }
    }

    check_feed_file(dir, "stream-open.req.bin");
    {
        static uint8_t open_res[CHECK_FRAME_MAX];
        const size_t len = check_read_into(dir, "stream-open.res.bin", open_res, sizeof open_res);
        if (check_emitted_len() == 0) {
            fprintf(stderr, "a second stream.open: no refusal was emitted\n");
            ok = 0;
        } else if (check_emitted_len() == len && memcmp(check_emitted(), open_res, len) == 0) {
            fprintf(stderr, "a second stream.open: answered as a valid open\n");
            ok = 0;
        } else {
            printf("a second stream.open: refused\n");
        }
    }

    {
        uint8_t framed[128];
        const size_t len = frame_request(framed, sizeof framed, 3U, "stream.write", 7U, NULL, 0U);
        check_feed(framed, len);
        if (check_emitted_len() == 0 || !emitted_contains("stream")) {
            fprintf(stderr, "stream.write stream 7: no refusal naming the member\n");
            ok = 0;
        } else {
            printf("stream.write stream 7: refused\n");
        }
    }

    {
        uint8_t framed[128];
        static const uint8_t bytes[] = {0x01, 0x02};
        const size_t len =
            frame_request(framed, sizeof framed, 4U, "stream.write", 0U, bytes, sizeof bytes);
        check_feed(framed, len);
        if (check_emitted_len() == 0 || !emitted_contains("accepted")) {
            fprintf(stderr, "stream.write stream 0: no answer carrying accepted\n");
            ok = 0;
        } else {
            printf("stream.write stream 0: answered\n");
        }
    }

    check_emitted_reset();
    if (!pump_frame(0, (const uint8_t *)"abc", 3U)) {
        fprintf(stderr, "stream-data: the pump queued no frame\n");
        ok = 0;
    } else {
        ok = ok && check_answer_matches(dir, "stream-data.bin");
    }

    check_emitted_reset();
    hand_ctl_link_round_begin();
    if (!hand_ctl_proto_stream_frame(true, 0U, (const uint8_t *)"abc", 3U)) {
        fprintf(stderr, "stream.record: the frame did not queue\n");
        ok = 0;
    } else if (!emitted_contains("stream.record") || !emitted_contains("data")) {
        fprintf(stderr, "stream.record: not the frame shape under its own name\n");
        ok = 0;
    } else {
        printf("stream.record: encoded\n");
    }

    hand_ctl_proto_streams_reset();
    check_emitted_reset();
    check_feed_file(dir, "stream-open.req.bin");
    ok = ok && check_answer_matches(dir, "stream-open.res.bin");
    if (hand_stream_buf_fill(0U) != 0U) {
        fprintf(stderr, "streams_reset: the stream buffer kept bytes\n");
        ok = 0;
    } else {
        printf("streams_reset: the stream opens again\n");
    }

    return ok ? 0 : 1;
}
