/*
 * Copyright (C) 2026 Xiaomi Corporation
 *
 * SPDX-License-Identifier: Apache-2.0
 */

#include <stdio.h>
#include <stdlib.h>
#include <string.h>

#include "board_config.h"
#include "ctl_proto.h"
#include "chan_carrier.h"
#include "ctl_proto_vector_check.h"
#include "stream_buf.h"

#include "file_store.h"
#include "stdio_bridge.h"
#include "swd_uart_bridge.h"
#include "swd_uart_hw.h"
#include "swd_uart_mode.h"
#include "usb.h"

static uint8_t emitted[CHECK_FRAME_MAX];
static size_t emitted_len;

// What the stubbed UART hardware last received and how often it was applied.
static bool hw_enabled;
static hand_uart_coding_t hw_coding;
static unsigned hw_applies;

const uint8_t *check_emitted(void) { return emitted; }

size_t check_emitted_len(void) { return emitted_len; }

void check_emitted_reset(void) { emitted_len = 0; }

bool hand_ctl_emit(const void *buf, size_t len) {
    if (len > sizeof emitted) {
        return false;
    }
    memcpy(emitted, buf, len);
    emitted_len = len;
    return true;
}

uint32_t hand_ctl_input_drops(void) { return 0; }

void hand_ctl_link_round_begin(void) {}

bool hand_ctl_link_stream_admit(size_t len) {
    (void)len;
    return true;
}

bool hand_ctl_link_stream_emit(const void *buf, uint32_t len) { return hand_ctl_emit(buf, len); }

enum hand_store_path_rule hand_store_path_check(const uint8_t *path, size_t len) {
    (void)path;
    (void)len;
    return HAND_STORE_PATH_OK;
}

const char *hand_store_message(void) { return ""; }

size_t hand_store_utf8_prefix(const uint8_t *bytes, size_t len, size_t limit) {
    (void)bytes;
    (void)len;
    (void)limit;
    return 0;
}

enum hand_store_status hand_store_put(const uint8_t *path, size_t path_len, uint32_t size,
                                      uint32_t offset, const uint8_t *data, size_t len,
                                      struct hand_store_put_result *result) {
    (void)path;
    (void)path_len;
    (void)size;
    (void)offset;
    (void)data;
    (void)len;
    (void)result;
    return HAND_STORE_FULL;
}

enum hand_store_status hand_store_get(const uint8_t *path, size_t path_len, uint32_t offset,
                                      uint32_t len, uint8_t *out, size_t cap,
                                      struct hand_store_read_result *result) {
    (void)path;
    (void)path_len;
    (void)offset;
    (void)len;
    (void)out;
    (void)cap;
    (void)result;
    return HAND_STORE_PATH_UNKNOWN;
}

const struct hand_store_listing *hand_store_list(const uint8_t *prefix, size_t prefix_len,
                                                 size_t *count) {
    (void)prefix;
    (void)prefix_len;
    *count = 0;
    return NULL;
}

enum hand_store_status hand_store_remove(const uint8_t *path, size_t path_len) {
    (void)path;
    (void)path_len;
    return HAND_STORE_PATH_UNKNOWN;
}

void hand_stdio_bridge_stream_open(void) {}

void hand_stdio_bridge_stream_close(void) {}

size_t hand_stdio_bridge_stdin_push(const uint8_t *bytes, size_t len) {
    (void)bytes;
    return len;
}

bool hand_stdio_bridge_stdout_pump(uint8_t buffer) {
    (void)buffer;
    return false;
}

bool hand_mode_is_uart(void) { return false; }

uint32_t hand_uart_hw_clock_hz(const hand_uart_hw_port_t *port) {
    (void)port;
    return CHECK_UART_CLOCK_HZ;
}

void hand_uart_hw_enable(const hand_uart_hw_port_t *port, uint32_t bit_rate, uint8_t data_bits,
                         uint8_t parity, uint8_t stop_bits) {
    if (port == NULL) {
        return;
    }
    hw_coding = (hand_uart_coding_t){
        .bit_rate = bit_rate,
        .stop_bits = stop_bits,
        .parity = parity,
        .data_bits = data_bits,
    };
    hw_enabled = true;
}

void hand_uart_hw_apply(const hand_uart_hw_port_t *port, uint32_t bit_rate, uint8_t data_bits,
                        uint8_t parity, uint8_t stop_bits) {
    if (port == NULL || !hw_enabled) {
        return;
    }
    hw_coding = (hand_uart_coding_t){
        .bit_rate = bit_rate,
        .stop_bits = stop_bits,
        .parity = parity,
        .data_bits = data_bits,
    };
    hw_applies++;
}

void hand_uart_hw_disable(const hand_uart_hw_port_t *port) {
    (void)port;
    hw_enabled = false;
}

void hand_uart_hw_attach(const hand_uart_hw_port_t *port) { (void)port; }

void hand_uart_hw_detach(const hand_uart_hw_port_t *port) { (void)port; }

bool hand_uart_hw_tx_ready(const hand_uart_hw_port_t *port) {
    (void)port;
    return hw_enabled;
}

void hand_uart_hw_tx_put(const hand_uart_hw_port_t *port, uint8_t byte) {
    (void)port;
    (void)byte;
}

uint32_t hand_uart_hw_rx_read(const hand_uart_hw_port_t *port, uint8_t *buf, uint32_t len) {
    (void)port;
    (void)buf;
    (void)len;
    return 0U;
}

bool hand_uart_hw_enabled(const hand_uart_hw_port_t *port) {
    (void)port;
    return hw_enabled;
}

void hand_uart_hw_stream_rx(const hand_uart_hw_port_t *port, uint8_t index, bool on) {
    (void)port;
    (void)index;
    (void)on;
}

const hand_uart_coding_t *check_uart_hw_coding(void) { return &hw_coding; }

unsigned check_uart_hw_applies(void) { return hw_applies; }

size_t hand_chan_carrier_count(void) { return 0; }

const hand_channel_desc_t *hand_chan_carrier_entry(size_t index) {
    (void)index;
    return NULL;
}

uint8_t hand_chan_carrier_buffer(size_t index) {
    (void)index;
    return HAND_STREAM_MAX;
}

size_t hand_chan_carrier_refusal_count(void) { return 0; }

const hand_chan_refusal_t *hand_chan_carrier_refusal(size_t index) {
    (void)index;
    return NULL;
}

bool hand_chan_carrier_pin_taken(uint8_t pin) {
    (void)pin;
    return false;
}

size_t check_read_into(const char *dir, const char *name, uint8_t *dst, size_t cap) {
    char path[512];
    snprintf(path, sizeof path, "%s/%s", dir, name);
    FILE *file = fopen(path, "rb");
    if (file == NULL) {
        fprintf(stderr, "cannot read %s\n", path);
        exit(2);
    }
    const size_t len = fread(dst, 1, cap, file);
    if (ferror(file) || len == 0) {
        fprintf(stderr, "short read of %s\n", path);
        exit(2);
    }
    fclose(file);
    return len;
}

static const struct hand_ctl_info check_info = {
    .firmware = "0.1.0+fixture",
    .hw_id = "DD8FF4B190955835",
    .uptime_ms = 4296201863U,
    .heartbeat = 4242,
};

void check_feed(const uint8_t *buf, size_t len) {
    check_emitted_reset();
    (void)hand_ctl_proto_feed(buf, len, &check_info);
}

void check_feed_file(const char *dir, const char *request) {
    static uint8_t file_bytes[CHECK_FRAME_MAX];
    const size_t len = check_read_into(dir, request, file_bytes, sizeof file_bytes);
    check_feed(file_bytes, len);
}

int check_answer_matches(const char *dir, const char *reference) {
    static uint8_t expected[CHECK_FRAME_MAX];
    const size_t len = check_read_into(dir, reference, expected, sizeof expected);
    if (check_emitted_len() != len) {
        fprintf(stderr, "%s: answer length %zu, expected %zu\n", reference, check_emitted_len(),
                len);
        return 0;
    }
    if (memcmp(check_emitted(), expected, len) != 0) {
        fprintf(stderr, "%s: bytes differ\n", reference);
        for (size_t i = 0; i < len; i++) {
            if (check_emitted()[i] != expected[i]) {
                fprintf(stderr, "  first difference at byte %zu: got %02x, expected %02x\n", i,
                        check_emitted()[i], expected[i]);
                break;
            }
        }
        return 0;
    }
    printf("%s: matches\n", reference);
    return 1;
}
