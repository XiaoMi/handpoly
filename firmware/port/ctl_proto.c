/*
 * Copyright (C) 2026 Xiaomi Corporation
 *
 * SPDX-License-Identifier: Apache-2.0
 */

#include <stdbool.h>
#include <stddef.h>
#include <stdint.h>
#include <string.h>

#include "qcbor/qcbor_decode.h"
#include "qcbor/qcbor_spiffy_decode.h"
#include "qcbor/qcbor_encode.h"

#include "ctl_proto.h"
#include "chan_carrier.h"
#include "ctl_link.h"
#include "file_store.h"
#include "hand_board.h"
#include "stream_buf.h"
#include "stdio_bridge.h"
#include "swd_uart_bridge.h"
#include "usb.h"

#define FRAME_LIMIT (4608u)
#define FRAME_ENCLOSED_MAX (FRAME_LIMIT - 2u)

#define COBS_PAD (1u + FRAME_LIMIT / 254u)

#define COBS_INVALID ((size_t)-1)

#define KEY_SLOTS (2304u)

enum key_kind {
    KEY_FREE = 0,
    KEY_TEXT,
    KEY_BSTR,
    KEY_INT64,
    KEY_UINT64,
};

#define KEY_SLICE_OFFSET_BITS (32u)
#define KEY_SLICE_LENGTH_MASK ((1ULL << KEY_SLICE_OFFSET_BITS) - 1u)

static const char kind_malformed[] = "malformed-frame";
static const char kind_unsupported[] = "unsupported-method";
static const char kind_invalid_params[] = "invalid-params";
static const char kind_path_invalid[] = "path-invalid";
static const char kind_path_unknown[] = "path-unknown";
static const char kind_store_full[] = "store-full";
static const char msg_frame[] = "frame: malformed";
static const char msg_method[] = "method: unsupported";
static const char msg_method_type[] = "method: expected a text string";
static const char msg_params_type[] = "params: expected a map";
static const char msg_path_type[] = "path: expected a text string";
static const char msg_prefix_type[] = "prefix: expected a text string";
static const char msg_size_type[] = "size: expected an unsigned integer";
static const char msg_offset_type[] = "offset: expected an unsigned integer";
static const char msg_len_type[] = "len: expected an unsigned integer";
static const char msg_len_range[] = "len: 1 to 4096";
static const char msg_data_type[] = "data: expected a byte string";
static const char msg_data_range[] = "data: longer than one block";
static const char msg_block_range[] = "offset: block passes the declared size";
static const char msg_no_file[] = "path: no published file";
static const char msg_number_range[] = "number: out of this firmware's range";
static const char msg_stream_type[] = "stream: expected an unsigned integer";
static const char msg_stream_unknown[] = "stream: not a declared stream";
static const char msg_stream_open[] = "stream: already open";
static const char msg_stream_closed[] = "stream: not open";
static const char msg_baud_type[] = "baud_rate: expected an unsigned integer";
static const char msg_baud_range[] = "baud_rate: the peripheral cannot produce it";
static const char msg_data_bits_type[] = "data_bits: expected an unsigned integer";
static const char msg_data_bits_range[] = "data_bits: 5 to 8";
static const char msg_parity_type[] = "parity: expected one of none, odd, even";
static const char msg_parity_range[] = "parity: none, odd or even";
static const char msg_stop_type[] = "stop_bits: expected an unsigned integer";
static const char msg_stop_range[] = "stop_bits: 1 or 2";
static const char msg_data_bytes[] = "data: expected a byte string";

static uint8_t frame_bytes[FRAME_LIMIT];
static size_t frame_len;
static bool discarding;
static bool discard_owes_answer;
static uint32_t drops_seen;
static bool stretch_advanced;

static uint8_t out_bytes[FRAME_LIMIT];
static QCBOREncodeContext enc_ctx;
static QCBORDecodeContext dec_ctx;
static bool wrote_frame;

static uint64_t key_data[KEY_SLOTS];
static uint8_t key_kinds[KEY_SLOTS];
static QCBORItem no_labels[1];

struct hand_stream_state {
    bool open;
    hand_stream_kind_t kind;
    hand_uart_coding_t coding;
    uint8_t buffer;
    hand_uart_hw_port_t port;
};

static struct hand_stream_state stream_state[HAND_STREAM_MAX];

static struct hand_stream_state *stream_find(uint64_t stream) {
    if (stream > UINT16_MAX) {
        return NULL;
    }
    for (size_t i = 0; i < hand_channel_count && i < HAND_STREAM_MAX; i++) {
        const hand_channel_desc_t *const ch = &hand_channels[i];
        if (ch->endpoint.type == HAND_ENDPOINT_CONTROL && ch->endpoint.stream == (uint16_t)stream) {
            struct hand_stream_state *const state = &stream_state[i];
            state->buffer = (uint8_t)i;
            state->kind = ch->stream_kind;
            state->port = (hand_uart_hw_port_t){.index = ch->uart_index,
                                                .tx = ch->tx_pin,
                                                .rx = ch->rx_pin,
                                                .aux = ch->uart_aux != 0U};
            return state;
        }
    }
    for (size_t i = 0; i < hand_chan_carrier_count(); i++) {
        const hand_channel_desc_t *const ch = hand_chan_carrier_entry(i);
        if (ch->endpoint.stream == (uint16_t)stream) {
            const uint8_t buffer = hand_chan_carrier_buffer(i);
            if (buffer >= HAND_STREAM_MAX) {
                return NULL;
            }
            struct hand_stream_state *const state = &stream_state[buffer];
            state->buffer = buffer;
            state->kind = HAND_STREAM_KIND_UART;
            state->port = (hand_uart_hw_port_t){.index = ch->uart_index,
                                                .tx = ch->tx_pin,
                                                .rx = ch->rx_pin,
                                                .aux = ch->uart_aux != 0U};
            return state;
        }
    }
    return NULL;
}

static size_t cobs_decode(uint8_t *buf, size_t len) {
    size_t in = 0;
    size_t out = 0;
    while (in < len) {
        const uint8_t code = buf[in++];
        if (code == 0x00) {
            return COBS_INVALID;
        }
        const size_t run = (size_t)code - 1u;
        if (run > len - in) {
            return COBS_INVALID;
        }
        memmove(&buf[out], &buf[in], run);
        out += run;
        in += run;
        if (run != 254u && in < len) {
            buf[out++] = 0x00;
        }
    }
    return out;
}

static size_t cobs_encode(const uint8_t *src, size_t len, uint8_t *dst, size_t cap) {
    if (cap == 0) {
        return COBS_INVALID;
    }
    size_t code_at = 0;
    size_t out = 1;
    uint8_t code = 1;
    for (size_t i = 0; i < len; i++) {
        if (out == cap) {
            return COBS_INVALID;
        }
        if (src[i] == 0x00) {
            dst[code_at] = code;
            code_at = out++;
            code = 1;
            continue;
        }
        dst[out++] = src[i];
        code++;
        if (code == 0xFFu && i + 1u < len) {
            dst[code_at] = code;
            if (out == cap) {
                return COBS_INVALID;
            }
            code_at = out++;
            code = 1;
        }
    }
    dst[code_at] = code;
    return out;
}

static uint32_t key_hash(const uint8_t *bytes, size_t len, uint8_t kind) {
    uint32_t hash = 2166136261u ^ (uint32_t)kind;
    for (size_t i = 0; i < len; i++) {
        hash ^= bytes[i];
        hash *= 16777619u;
    }
    return hash;
}

static uint8_t key_of(const QCBORItem *item, uint64_t *data, uint32_t *hash) {
    if (item->uLabelType == QCBOR_TYPE_TEXT_STRING || item->uLabelType == QCBOR_TYPE_BYTE_STRING) {
        const uint8_t *const label = item->label.string.ptr;
        const size_t len = item->label.string.len;
        const uint8_t kind = item->uLabelType == QCBOR_TYPE_TEXT_STRING ? KEY_TEXT : KEY_BSTR;
        *data = ((uint64_t)(size_t)(label - frame_bytes) << KEY_SLICE_OFFSET_BITS) |
                ((uint64_t)len & KEY_SLICE_LENGTH_MASK);
        *hash = key_hash(label, len, kind);
        return kind;
    }
    if (item->uLabelType == QCBOR_TYPE_INT64) {
        *data = (uint64_t)item->label.int64;
        *hash = key_hash((const uint8_t *)data, sizeof *data, KEY_INT64);
        return KEY_INT64;
    }
    if (item->uLabelType == QCBOR_TYPE_UINT64) {
        *data = item->label.uint64;
        *hash = key_hash((const uint8_t *)data, sizeof *data, KEY_UINT64);
        return KEY_UINT64;
    }
    return KEY_FREE;
}

static bool key_matches(const QCBORItem *item, uint8_t kind, uint64_t data, size_t slot) {
    if (key_kinds[slot] != kind) {
        return false;
    }
    if (kind != KEY_TEXT && kind != KEY_BSTR) {
        return key_data[slot] == data;
    }
    const size_t offset = (size_t)(key_data[slot] >> KEY_SLICE_OFFSET_BITS);
    const size_t len = (size_t)(key_data[slot] & KEY_SLICE_LENGTH_MASK);
    return len == item->label.string.len &&
           memcmp(frame_bytes + offset, item->label.string.ptr, len) == 0;
}

static QCBORError key_insert(const QCBORItem *item) {
    uint64_t data = 0;
    uint32_t hash = 0;
    const uint8_t kind = key_of(item, &data, &hash);
    if (kind == KEY_FREE) {
        return QCBOR_ERR_UNEXPECTED_TYPE;
    }
    size_t slot = hash % KEY_SLOTS;
    for (;;) {
        if (key_kinds[slot] == KEY_FREE) {
            key_kinds[slot] = kind;
            key_data[slot] = data;
            return QCBOR_SUCCESS;
        }
        if (key_matches(item, kind, data, slot)) {
            return QCBOR_ERR_DUPLICATE_LABEL;
        }
        slot = (slot + 1u) % KEY_SLOTS;
    }
}

static QCBORError key_walk(void *unused, const QCBORItem *item) {
    (void)unused;
    return key_insert(item);
}

static QCBORError keys_check(QCBORDecodeContext *dec) {
    memset(key_kinds, 0, sizeof key_kinds);
    QCBORDecode_GetItemsInMapWithCallback(dec, no_labels, NULL, key_walk);
    return QCBORDecode_GetError(dec);
}

static void out_begin(void) {
    QCBOREncode_Init(&enc_ctx,
                     (UsefulBuf){(uint8_t *)out_bytes + COBS_PAD, sizeof out_bytes - COBS_PAD});
}

static size_t out_frame_build(void) {
    UsefulBufC item = NULLUsefulBufC;
    if (QCBOREncode_Finish(&enc_ctx, &item) != QCBOR_SUCCESS) {
        return 0;
    }
    const size_t len = cobs_encode(item.ptr, item.len, out_bytes + 1, sizeof out_bytes - 2);
    if (len == COBS_INVALID) {
        return 0;
    }
    out_bytes[0] = 0x00;
    out_bytes[1 + len] = 0x00;
    return len + 2;
}

static void out_commit(void) {
    const size_t len = out_frame_build();
    if (len == 0) {
        return;
    }
    (void)hand_ctl_emit(out_bytes, len);
    wrote_frame = true;
}

static void emit_error_len(uint32_t id, const char *kind, const char *message, size_t len) {
    out_begin();
    QCBOREncode_OpenMap(&enc_ctx);
    QCBOREncode_AddUInt64ToMapSZ(&enc_ctx, "id", id);
    QCBOREncode_OpenMapInMapSZ(&enc_ctx, "error");
    QCBOREncode_AddTextToMapSZ(&enc_ctx, "kind", UsefulBuf_FromSZ(kind));
    QCBOREncode_AddTextToMapSZ(&enc_ctx, "message", (UsefulBufC){message, len});
    QCBOREncode_CloseMap(&enc_ctx);
    QCBOREncode_CloseMap(&enc_ctx);
    out_commit();
}

static void emit_error(uint32_t id, const char *kind, const char *message) {
    emit_error_len(id, kind, message, strlen(message));
}

static void emit_malformed(void) { emit_error(0, kind_malformed, msg_frame); }

struct method {
    const char *name;
    void (*handle)(uint32_t id, const struct hand_ctl_info *info, size_t payload_len);
};

static void ping(uint32_t id, const struct hand_ctl_info *info, size_t payload_len) {
    (void)payload_len;
    out_begin();
    QCBOREncode_OpenMap(&enc_ctx);
    QCBOREncode_AddUInt64ToMapSZ(&enc_ctx, "id", id);
    QCBOREncode_OpenMapInMapSZ(&enc_ctx, "result");
    QCBOREncode_AddUInt64ToMapSZ(&enc_ctx, "protocol", 1);
    QCBOREncode_AddTextToMapSZ(&enc_ctx, "firmware", UsefulBuf_FromSZ(info->firmware));
    QCBOREncode_AddTextToMapSZ(&enc_ctx, "hw_id", UsefulBuf_FromSZ(info->hw_id));
    QCBOREncode_AddUInt64ToMapSZ(&enc_ctx, "uptime", info->uptime_ms);
    QCBOREncode_OpenMapInMapSZ(&enc_ctx, "mp_runtime");
    QCBOREncode_AddUInt64ToMapSZ(&enc_ctx, "heartbeat", info->heartbeat);
    QCBOREncode_CloseMap(&enc_ctx);
    QCBOREncode_CloseMap(&enc_ctx);
    QCBOREncode_CloseMap(&enc_ctx);
    out_commit();
}

static QCBORDecodeContext arg_ctx;

static bool args_begin(size_t payload_len) {
    QCBORDecode_Init(&arg_ctx, (UsefulBufC){frame_bytes, payload_len}, QCBOR_DECODE_MODE_NORMAL);
    QCBORDecode_EnterMap(&arg_ctx, NULL);
    if (QCBORDecode_GetError(&arg_ctx) != QCBOR_SUCCESS) {
        return false;
    }
    QCBORDecode_EnterMapFromMapSZ(&arg_ctx, "params");
    return QCBORDecode_GetError(&arg_ctx) == QCBOR_SUCCESS;
}

static bool arg_item(const char *label, QCBORItem *item) {
    QCBORDecode_GetItemInMapSZ(&arg_ctx, label, QCBOR_TYPE_ANY, item);
    const QCBORError err = QCBORDecode_GetError(&arg_ctx);
    if (err == QCBOR_ERR_LABEL_NOT_FOUND) {
        QCBORDecode_Rewind(&arg_ctx);
        return false;
    }
    return err == QCBOR_SUCCESS;
}

static bool arg_text(const char *label, UsefulBufC *out) {
    QCBORItem item;
    if (!arg_item(label, &item) || item.uDataType != QCBOR_TYPE_TEXT_STRING) {
        return false;
    }
    *out = item.val.string;
    return true;
}

static bool arg_bytes(const char *label, UsefulBufC *out) {
    QCBORItem item;
    if (!arg_item(label, &item) || item.uDataType != QCBOR_TYPE_BYTE_STRING) {
        return false;
    }
    *out = item.val.string;
    return true;
}

static bool arg_uint(const char *label, uint64_t *out) {
    QCBORItem item;
    if (!arg_item(label, &item)) {
        return false;
    }
    if (item.uDataType == QCBOR_TYPE_UINT64) {
        *out = item.val.uint64;
        return true;
    }
    if (item.uDataType == QCBOR_TYPE_INT64 && item.val.int64 >= 0) {
        *out = (uint64_t)item.val.int64;
        return true;
    }
    return false;
}

static const char *path_rule_text(enum hand_store_path_rule rule) {
    switch (rule) {
    case HAND_STORE_PATH_NOT_ABSOLUTE:
        return "does not begin with /";
    case HAND_STORE_PATH_HOLDS_NUL:
        return "holds a NUL byte";
    case HAND_STORE_PATH_TRAILING_SLASH:
        return "has a trailing /";
    case HAND_STORE_PATH_EMPTY_SEGMENT:
        return "has an empty segment";
    case HAND_STORE_PATH_DOT_SEGMENT:
        return "has a . segment";
    case HAND_STORE_PATH_DOTDOT_SEGMENT:
        return "has a .. segment";
    case HAND_STORE_PATH_TOO_LONG:
        return "is longer than 128 bytes";
    case HAND_STORE_PATH_NOT_UTF8:
        return "is not valid UTF-8";
    case HAND_STORE_PATH_OK:
        break;
    }
    return "is not a path";
}

#define PATH_MESSAGE_MAX (6u + HAND_STORE_PATH_MAX + 3u + 16u + 32u)
static char path_message[PATH_MESSAGE_MAX];

static void emit_path_invalid(uint32_t id, UsefulBufC path, enum hand_store_path_rule rule) {
    size_t at = 0;
    for (const char *p = "path: "; *p != '\0'; p++) {
        path_message[at++] = *p;
    }
    const uint8_t *const bytes = path.ptr;
    const size_t echo = hand_store_utf8_prefix(bytes, path.len, HAND_STORE_PATH_MAX);
    if (echo != 0) {
        for (size_t i = 0; i < echo; i++) {
            path_message[at++] = (char)bytes[i];
        }
        if (echo != path.len) {
            path_message[at++] = (char)0xE2u;
            path_message[at++] = (char)0x80u;
            path_message[at++] = (char)0xA6u;
        }
    } else {
        path_message[at++] = '(';
        char digits[12];
        size_t n = 0;
        size_t value = path.len;
        do {
            digits[n++] = (char)('0' + value % 10u);
            value /= 10u;
        } while (value != 0u);
        while (n != 0) {
            path_message[at++] = digits[--n];
        }
        path_message[at++] = ' ';
        for (const char *p = "bytes)"; *p != '\0'; p++) {
            path_message[at++] = *p;
        }
    }
    path_message[at++] = ' ';
    for (const char *p = path_rule_text(rule); *p != '\0'; p++) {
        path_message[at++] = *p;
    }
    emit_error_len(id, kind_path_invalid, path_message, at);
}

static bool path_ok(uint32_t id, UsefulBufC path) {
    const enum hand_store_path_rule rule = hand_store_path_check(path.ptr, path.len);
    if (rule == HAND_STORE_PATH_OK) {
        return true;
    }
    emit_path_invalid(id, path, rule);
    return false;
}

static void emit_put_result(uint32_t id, const struct hand_store_put_result *result) {
    out_begin();
    QCBOREncode_OpenMap(&enc_ctx);
    QCBOREncode_AddUInt64ToMapSZ(&enc_ctx, "id", id);
    QCBOREncode_OpenMapInMapSZ(&enc_ctx, "result");
    QCBOREncode_AddUInt64ToMapSZ(&enc_ctx, "next_offset", result->next_offset);
    QCBOREncode_AddBoolToMapSZ(&enc_ctx, "complete", result->complete);
    QCBOREncode_CloseMap(&enc_ctx);
    QCBOREncode_CloseMap(&enc_ctx);
    out_commit();
}

static uint8_t read_block[HAND_STORE_BLOCK_MAX];

static void emit_get_result(uint32_t id, const struct hand_store_read_result *result) {
    out_begin();
    QCBOREncode_OpenMap(&enc_ctx);
    QCBOREncode_AddUInt64ToMapSZ(&enc_ctx, "id", id);
    QCBOREncode_OpenMapInMapSZ(&enc_ctx, "result");
    QCBOREncode_AddBytesToMapSZ(&enc_ctx, "data", (UsefulBufC){read_block, result->len});
    QCBOREncode_AddUInt64ToMapSZ(&enc_ctx, "size", result->size);
    QCBOREncode_AddUInt64ToMapSZ(&enc_ctx, "next_offset", result->next_offset);
    QCBOREncode_CloseMap(&enc_ctx);
    QCBOREncode_CloseMap(&enc_ctx);
    out_commit();
}

static void emit_store_refusal(uint32_t id, enum hand_store_status status) {
    switch (status) {
    case HAND_STORE_PATH_UNKNOWN:
        emit_error(id, kind_path_unknown, msg_no_file);
        return;
    case HAND_STORE_READ_FAILED:
        emit_error(id, kind_path_unknown, hand_store_message());
        return;
    case HAND_STORE_FULL:
        emit_error(id, kind_store_full, hand_store_message());
        return;
    case HAND_STORE_INVALID:
    case HAND_STORE_OK:
        break;
    }
    emit_error(id, kind_invalid_params, hand_store_message());
}

static void fs_put(uint32_t id, const struct hand_ctl_info *info, size_t payload_len) {
    (void)info;
    UsefulBufC path;
    UsefulBufC data;
    uint64_t size;
    uint64_t offset;
    if (!args_begin(payload_len)) {
        emit_error(id, kind_invalid_params, msg_params_type);
        return;
    }
    if (!arg_text("path", &path)) {
        emit_error(id, kind_invalid_params, msg_path_type);
        return;
    }
    if (!arg_uint("size", &size)) {
        emit_error(id, kind_invalid_params, msg_size_type);
        return;
    }
    if (!arg_uint("offset", &offset)) {
        emit_error(id, kind_invalid_params, msg_offset_type);
        return;
    }
    if (!arg_bytes("data", &data)) {
        emit_error(id, kind_invalid_params, msg_data_type);
        return;
    }
    if (!path_ok(id, path)) {
        return;
    }
    if (data.len > HAND_STORE_BLOCK_MAX) {
        emit_error(id, kind_invalid_params, msg_data_range);
        return;
    }
    if (size > UINT32_MAX || offset > UINT32_MAX) {
        emit_error(id, kind_invalid_params, msg_number_range);
        return;
    }
    if (offset > size || data.len > size - offset) {
        emit_error(id, kind_invalid_params, msg_block_range);
        return;
    }
    struct hand_store_put_result result = {0};
    const enum hand_store_status status = hand_store_put(
        path.ptr, path.len, (uint32_t)size, (uint32_t)offset, data.ptr, data.len, &result);
    if (status != HAND_STORE_OK) {
        emit_store_refusal(id, status);
        return;
    }
    emit_put_result(id, &result);
}

static void fs_get(uint32_t id, const struct hand_ctl_info *info, size_t payload_len) {
    (void)info;
    UsefulBufC path;
    uint64_t offset;
    uint64_t len;
    if (!args_begin(payload_len)) {
        emit_error(id, kind_invalid_params, msg_params_type);
        return;
    }
    if (!arg_text("path", &path)) {
        emit_error(id, kind_invalid_params, msg_path_type);
        return;
    }
    if (!arg_uint("offset", &offset)) {
        emit_error(id, kind_invalid_params, msg_offset_type);
        return;
    }
    if (!arg_uint("len", &len)) {
        emit_error(id, kind_invalid_params, msg_len_type);
        return;
    }
    if (!path_ok(id, path)) {
        return;
    }
    if (len == 0 || len > HAND_STORE_BLOCK_MAX) {
        emit_error(id, kind_invalid_params, msg_len_range);
        return;
    }
    if (offset > UINT32_MAX) {
        emit_error(id, kind_invalid_params, msg_number_range);
        return;
    }
    struct hand_store_read_result result = {0};
    const enum hand_store_status status =
        hand_store_get(path.ptr, path.len, (uint32_t)offset, (uint32_t)len, read_block,
                       sizeof read_block, &result);
    if (status != HAND_STORE_OK) {
        emit_store_refusal(id, status);
        return;
    }
    emit_get_result(id, &result);
}

static void fs_list(uint32_t id, const struct hand_ctl_info *info, size_t payload_len) {
    (void)info;
    UsefulBufC prefix = {NULL, 0};
    if (args_begin(payload_len)) {
        QCBORItem item;
        if (arg_item("prefix", &item)) {
            if (item.uDataType != QCBOR_TYPE_TEXT_STRING) {
                emit_error(id, kind_invalid_params, msg_prefix_type);
                return;
            }
            prefix = item.val.string;
        }
    }
    size_t count = 0;
    const struct hand_store_listing *const entries =
        hand_store_list(prefix.ptr, prefix.len, &count);
    out_begin();
    QCBOREncode_OpenMap(&enc_ctx);
    QCBOREncode_AddUInt64ToMapSZ(&enc_ctx, "id", id);
    QCBOREncode_OpenMapInMapSZ(&enc_ctx, "result");
    QCBOREncode_OpenArrayInMapSZ(&enc_ctx, "entries");
    for (size_t i = 0; i < count; i++) {
        QCBOREncode_OpenMap(&enc_ctx);
        QCBOREncode_AddTextToMapSZ(&enc_ctx, "path",
                                   (UsefulBufC){entries[i].path, entries[i].path_len});
        QCBOREncode_AddUInt64ToMapSZ(&enc_ctx, "size", entries[i].size);
        QCBOREncode_CloseMap(&enc_ctx);
    }
    QCBOREncode_CloseArray(&enc_ctx);
    QCBOREncode_CloseMap(&enc_ctx);
    QCBOREncode_CloseMap(&enc_ctx);
    out_commit();
}

static void fs_remove(uint32_t id, const struct hand_ctl_info *info, size_t payload_len) {
    (void)info;
    UsefulBufC path;
    if (!args_begin(payload_len)) {
        emit_error(id, kind_invalid_params, msg_params_type);
        return;
    }
    if (!arg_text("path", &path)) {
        emit_error(id, kind_invalid_params, msg_path_type);
        return;
    }
    if (!path_ok(id, path)) {
        return;
    }
    const enum hand_store_status status = hand_store_remove(path.ptr, path.len);
    if (status != HAND_STORE_OK) {
        emit_store_refusal(id, status);
        return;
    }
    out_begin();
    QCBOREncode_OpenMap(&enc_ctx);
    QCBOREncode_AddUInt64ToMapSZ(&enc_ctx, "id", id);
    QCBOREncode_OpenMapInMapSZ(&enc_ctx, "result");
    QCBOREncode_CloseMap(&enc_ctx);
    QCBOREncode_CloseMap(&enc_ctx);
    out_commit();
}

static const char *transport_text(hand_transport_t transport) {
    switch (transport) {
    case HAND_TRANSPORT_UART:
        return "uart";
    }
    return "";
}

static const char *endpoint_type_text(hand_endpoint_type_t type) {
    switch (type) {
    case HAND_ENDPOINT_USB:
        return "usb";
    case HAND_ENDPOINT_CONTROL:
        return "control";
    }
    return "";
}

static const char *endpoint_device_text(hand_endpoint_device_t device) {
    switch (device) {
    case HAND_DEVICE_BOARD:
        return "board";
    case HAND_DEVICE_ATTACHED:
        return "attached";
    }
    return "";
}

static void describe_channel(const hand_channel_desc_t *ch) {
    QCBOREncode_OpenMap(&enc_ctx);
    QCBOREncode_AddTextToMapSZ(&enc_ctx, "channel", UsefulBuf_FromSZ(ch->channel));
    QCBOREncode_AddTextToMapSZ(&enc_ctx, "transport",
                               UsefulBuf_FromSZ(transport_text(ch->transport)));
    QCBOREncode_OpenMapInMapSZ(&enc_ctx, "endpoint");
    if (ch->endpoint.type == HAND_ENDPOINT_CONTROL) {
        QCBOREncode_AddTextToMapSZ(&enc_ctx, "type",
                                   UsefulBuf_FromSZ(endpoint_type_text(ch->endpoint.type)));
        QCBOREncode_AddUInt64ToMapSZ(&enc_ctx, "stream", ch->endpoint.stream);
    } else {
        QCBOREncode_AddTextToMapSZ(&enc_ctx, "type",
                                   UsefulBuf_FromSZ(endpoint_type_text(ch->endpoint.type)));
        QCBOREncode_AddTextToMapSZ(&enc_ctx, "device",
                                   UsefulBuf_FromSZ(endpoint_device_text(ch->endpoint.device)));
        QCBOREncode_AddUInt64ToMapSZ(&enc_ctx, "interface", ch->endpoint.interface);
        if (ch->endpoint.device == HAND_DEVICE_ATTACHED) {
            QCBOREncode_AddUInt64ToMapSZ(&enc_ctx, "vid", ch->endpoint.vid);
            QCBOREncode_AddUInt64ToMapSZ(&enc_ctx, "pid", ch->endpoint.pid);
            if (ch->endpoint.serial != NULL) {
                QCBOREncode_AddTextToMapSZ(&enc_ctx, "serial",
                                           UsefulBuf_FromSZ(ch->endpoint.serial));
            }
        }
    }
    QCBOREncode_CloseMap(&enc_ctx);
    QCBOREncode_CloseMap(&enc_ctx);
}

// One channel of a board.describe view, from a backing table that is never
// reordered: built-ins first (source 0), then the carriers in boot order.
typedef struct {
    const hand_channel_desc_t *channel;
    size_t word_len;
    uint64_t number;
    size_t source;
} describe_entry_t;

static bool describe_entry_at(size_t source, size_t index, describe_entry_t *entry) {
    if (source == 0U) {
        if (index >= hand_channel_count) {
            return false;
        }
        entry->channel = &hand_channels[index];
    } else {
        if (index >= hand_chan_carrier_count()) {
            return false;
        }
        entry->channel = hand_chan_carrier_entry(index);
    }
    const char *const locator = entry->channel->channel;
    const char *const colon = strchr(locator, ':');
    entry->word_len = colon != NULL ? (size_t)(colon - locator) : strlen(locator);
    entry->number = 0;
    for (const char *digit = colon != NULL ? colon + 1 : NULL; digit != NULL && *digit != '\0';
         digit++) {
        if (*digit >= '0' && *digit <= '9' && entry->number <= (UINT64_MAX - 9U) / 10U) {
            entry->number = entry->number * 10U + (uint64_t)(*digit - '0');
        }
    }
    entry->source = source;
    return true;
}

// A carrier sorts after a built-in channel only on a tie, which well-formed
// locators cannot reach.
static bool describe_before(const describe_entry_t *a, const describe_entry_t *b) {
    const size_t shorter = a->word_len < b->word_len ? a->word_len : b->word_len;
    const int word = memcmp(a->channel->channel, b->channel->channel, shorter);
    if (word != 0) {
        return word < 0;
    }
    if (a->word_len != b->word_len) {
        return a->word_len < b->word_len;
    }
    if (a->number != b->number) {
        return a->number < b->number;
    }
    return a->source < b->source;
}

// The next channel of the merged view after `prev`, or the smallest when prev
// is NULL: the first strictly smallest remaining candidate. A selection scan
// over the two sources, so no channel is bounded away by a fixed view.
static bool describe_next(const describe_entry_t *prev, describe_entry_t *next) {
    bool found = false;
    for (size_t source = 0U; source < 2U; source++) {
        for (size_t index = 0U;; index++) {
            describe_entry_t candidate;
            if (!describe_entry_at(source, index, &candidate)) {
                break;
            }
            if (prev != NULL && !describe_before(prev, &candidate)) {
                continue;
            }
            if (!found || describe_before(&candidate, next)) {
                *next = candidate;
                found = true;
            }
        }
    }
    return found;
}

static void board_describe(uint32_t id, const struct hand_ctl_info *info, size_t payload_len) {
    (void)info;
    (void)payload_len;
    out_begin();
    QCBOREncode_OpenMap(&enc_ctx);
    QCBOREncode_AddUInt64ToMapSZ(&enc_ctx, "id", id);
    QCBOREncode_OpenMapInMapSZ(&enc_ctx, "result");
    QCBOREncode_AddTextToMapSZ(&enc_ctx, "board", UsefulBuf_FromSZ(hand_board.board_id));
    QCBOREncode_OpenArrayInMapSZ(&enc_ctx, "channels");
    describe_entry_t prev;
    bool have_prev = false;
    for (;;) {
        describe_entry_t next;
        if (!describe_next(have_prev ? &prev : NULL, &next)) {
            break;
        }
        describe_channel(next.channel);
        prev = next;
        have_prev = true;
    }
    QCBOREncode_CloseArray(&enc_ctx);
    QCBOREncode_OpenArrayInMapSZ(&enc_ctx, "refused");
    for (size_t i = 0; i < hand_chan_carrier_refusal_count(); i++) {
        const hand_chan_refusal_t *const refusal = hand_chan_carrier_refusal(i);
        QCBOREncode_OpenMap(&enc_ctx);
        QCBOREncode_AddTextToMapSZ(
            &enc_ctx, "channel",
            (UsefulBufC){.ptr = refusal->channel, .len = refusal->channel_len});
        QCBOREncode_AddTextToMapSZ(&enc_ctx, "reason", UsefulBuf_FromSZ(refusal->reason));
        QCBOREncode_CloseMap(&enc_ctx);
    }
    QCBOREncode_CloseArray(&enc_ctx);
    QCBOREncode_CloseMap(&enc_ctx);
    QCBOREncode_CloseMap(&enc_ctx);
    out_commit();
}

static const hand_uart_coding_t stream_default_coding = {
    .bit_rate = 115200U,
    .stop_bits = 0U,
    .parity = 0U,
    .data_bits = 8U,
};

static bool stream_arg(uint32_t id, size_t payload_len, struct hand_stream_state **state,
                       uint64_t *stream) {
    if (!args_begin(payload_len)) {
        emit_error(id, kind_invalid_params, msg_params_type);
        return false;
    }
    if (!arg_uint("stream", stream)) {
        emit_error(id, kind_invalid_params, msg_stream_type);
        return false;
    }
    *state = stream_find(*stream);
    if (*state == NULL) {
        emit_error(id, kind_invalid_params, msg_stream_unknown);
        return false;
    }
    return true;
}

static void stream_open(uint32_t id, const struct hand_ctl_info *info, size_t payload_len) {
    (void)info;
    struct hand_stream_state *state;
    uint64_t stream;
    if (!stream_arg(id, payload_len, &state, &stream)) {
        return;
    }
    if (state->open) {
        emit_error(id, kind_invalid_params, msg_stream_open);
        return;
    }
    state->coding = stream_default_coding;
    if (state->kind == HAND_STREAM_KIND_REPL) {
        hand_stream_buf_reset(state->buffer);
        hand_stdio_bridge_stream_open();
    } else if (!hand_uart_bridge_stream_open(state->buffer, &state->port, &state->coding)) {
        emit_error(id, kind_invalid_params, msg_stream_open);
        return;
    }
    state->open = true;
    out_begin();
    QCBOREncode_OpenMap(&enc_ctx);
    QCBOREncode_AddUInt64ToMapSZ(&enc_ctx, "id", id);
    QCBOREncode_OpenMapInMapSZ(&enc_ctx, "result");
    QCBOREncode_AddTextToMapSZ(&enc_ctx, "transport", UsefulBuf_FromSZ("uart"));
    QCBOREncode_AddTextToMapSZ(&enc_ctx, "frames", UsefulBuf_FromSZ("bytes"));
    QCBOREncode_CloseMap(&enc_ctx);
    QCBOREncode_CloseMap(&enc_ctx);
    out_commit();
}

static void stream_shut(struct hand_stream_state *state) {
    if (!state->open) {
        return;
    }
    if (state->kind == HAND_STREAM_KIND_REPL) {
        hand_stdio_bridge_stream_close();
    } else {
        hand_uart_bridge_stream_close(state->buffer, &state->port);
    }
    hand_stream_buf_reset(state->buffer);
    state->open = false;
    state->coding = stream_default_coding;
}

static void stream_close(uint32_t id, const struct hand_ctl_info *info, size_t payload_len) {
    (void)info;
    struct hand_stream_state *state;
    uint64_t stream;
    if (!stream_arg(id, payload_len, &state, &stream)) {
        return;
    }
    if (!state->open) {
        emit_error(id, kind_invalid_params, msg_stream_closed);
        return;
    }
    stream_shut(state);
    out_begin();
    QCBOREncode_OpenMap(&enc_ctx);
    QCBOREncode_AddUInt64ToMapSZ(&enc_ctx, "id", id);
    QCBOREncode_OpenMapInMapSZ(&enc_ctx, "result");
    QCBOREncode_CloseMap(&enc_ctx);
    QCBOREncode_CloseMap(&enc_ctx);
    out_commit();
}

struct stream_config_members {
    UsefulBufC offender;
    bool offender_unnamed;
};

static QCBORError stream_config_walk(void *ctx, const QCBORItem *item) {
    struct stream_config_members *out = ctx;
    if (out->offender.ptr != NULL || out->offender_unnamed) {
        return QCBOR_SUCCESS;
    }
    if (item->uLabelType == QCBOR_TYPE_TEXT_STRING && item->label.string.len > 0U) {
        out->offender = item->label.string;
    } else {
        out->offender_unnamed = true;
    }
    return QCBOR_SUCCESS;
}

static const char msg_member_unnamed[] =
    "params: a member with a label this transport does not define";

static void emit_unknown_member(uint32_t id, const struct stream_config_members *extra) {
    static const char rule[] = ": the transport does not define this member";
    char message[32 + sizeof rule - 1U];
    if (extra->offender_unnamed || extra->offender.len > 32U) {
        emit_error(id, kind_invalid_params, msg_member_unnamed);
        return;
    }
    size_t len = extra->offender.len;
    memcpy(message, extra->offender.ptr, len);
    memcpy(message + len, rule, sizeof rule - 1U);
    emit_error_len(id, kind_invalid_params, message, len + sizeof rule - 1U);
}

static bool member_uint(const QCBORItem *item, uint64_t *out) {
    if (item->uDataType == QCBOR_TYPE_UINT64) {
        *out = item->val.uint64;
        return true;
    }
    if (item->uDataType == QCBOR_TYPE_INT64 && item->val.int64 >= 0) {
        *out = (uint64_t)item->val.int64;
        return true;
    }
    return false;
}

static void stream_configure(uint32_t id, const struct hand_ctl_info *info, size_t payload_len) {
    (void)info;
    if (!args_begin(payload_len)) {
        emit_error(id, kind_invalid_params, msg_params_type);
        return;
    }
    QCBORItem members[6];
    memset(members, 0, sizeof members);
    members[0] = (QCBORItem){.uLabelType = QCBOR_TYPE_TEXT_STRING,
                             .label.string = UsefulBuf_FromSZ("stream"),
                             .uDataType = QCBOR_TYPE_ANY};
    members[1] = (QCBORItem){.uLabelType = QCBOR_TYPE_TEXT_STRING,
                             .label.string = UsefulBuf_FromSZ("baud_rate"),
                             .uDataType = QCBOR_TYPE_ANY};
    members[2] = (QCBORItem){.uLabelType = QCBOR_TYPE_TEXT_STRING,
                             .label.string = UsefulBuf_FromSZ("data_bits"),
                             .uDataType = QCBOR_TYPE_ANY};
    members[3] = (QCBORItem){.uLabelType = QCBOR_TYPE_TEXT_STRING,
                             .label.string = UsefulBuf_FromSZ("parity"),
                             .uDataType = QCBOR_TYPE_ANY};
    members[4] = (QCBORItem){.uLabelType = QCBOR_TYPE_TEXT_STRING,
                             .label.string = UsefulBuf_FromSZ("stop_bits"),
                             .uDataType = QCBOR_TYPE_ANY};
    members[5].uLabelType = QCBOR_TYPE_NONE;
    struct stream_config_members extra = {0};
    QCBORDecode_GetItemsInMapWithCallback(&arg_ctx, members, &extra, stream_config_walk);
    if (extra.offender.ptr != NULL || extra.offender_unnamed) {
        emit_unknown_member(id, &extra);
        return;
    }
    uint64_t stream;
    if (!member_uint(&members[0], &stream)) {
        emit_error(id, kind_invalid_params, msg_stream_type);
        return;
    }
    struct hand_stream_state *state = stream_find(stream);
    if (state == NULL) {
        emit_error(id, kind_invalid_params, msg_stream_unknown);
        return;
    }
    if (!state->open) {
        emit_error(id, kind_invalid_params, msg_stream_closed);
        return;
    }
    uint64_t baud_rate;
    uint64_t data_bits;
    uint64_t stop_bits;
    if (!member_uint(&members[1], &baud_rate)) {
        emit_error(id, kind_invalid_params, msg_baud_type);
        return;
    }
    if (!member_uint(&members[2], &data_bits)) {
        emit_error(id, kind_invalid_params, msg_data_bits_type);
        return;
    }
    if (!member_uint(&members[4], &stop_bits)) {
        emit_error(id, kind_invalid_params, msg_stop_type);
        return;
    }
    if (members[3].uDataType != QCBOR_TYPE_TEXT_STRING) {
        emit_error(id, kind_invalid_params, msg_parity_type);
        return;
    }
    const UsefulBufC parity_name = members[3].val.string;
    uint8_t parity;
    if ((parity_name.len == 4U && memcmp(parity_name.ptr, "none", 4U) == 0)) {
        parity = 0U;
    } else if ((parity_name.len == 3U && memcmp(parity_name.ptr, "odd", 3U) == 0)) {
        parity = 1U;
    } else if ((parity_name.len == 4U && memcmp(parity_name.ptr, "even", 4U) == 0)) {
        parity = 2U;
    } else {
        emit_error(id, kind_invalid_params, msg_parity_range);
        return;
    }
    if (baud_rate == 0U || baud_rate > UINT32_MAX) {
        emit_error(id, kind_invalid_params, msg_baud_range);
        return;
    }
    if (data_bits < 5U || data_bits > 8U) {
        emit_error(id, kind_invalid_params, msg_data_bits_range);
        return;
    }
    if (stop_bits != 1U && stop_bits != 2U) {
        emit_error(id, kind_invalid_params, msg_stop_range);
        return;
    }
    const hand_uart_coding_t coding = {
        .bit_rate = (uint32_t)baud_rate,
        .stop_bits = stop_bits == 2U ? 2U : 0U,
        .parity = (uint8_t)parity,
        .data_bits = (uint8_t)data_bits,
    };
    const bool applied = state->kind == HAND_STREAM_KIND_REPL ||
                         hand_uart_bridge_stream_apply(state->buffer, &state->port, &coding);
    if (!applied) {
        emit_error(id, kind_invalid_params, msg_baud_range);
        return;
    }
    if (state->kind != HAND_STREAM_KIND_REPL) {
        state->coding = coding;
    }
    out_begin();
    QCBOREncode_OpenMap(&enc_ctx);
    QCBOREncode_AddUInt64ToMapSZ(&enc_ctx, "id", id);
    QCBOREncode_OpenMapInMapSZ(&enc_ctx, "result");
    QCBOREncode_CloseMap(&enc_ctx);
    QCBOREncode_CloseMap(&enc_ctx);
    out_commit();
}

static void stream_write(uint32_t id, const struct hand_ctl_info *info, size_t payload_len) {
    (void)info;
    struct hand_stream_state *state;
    uint64_t stream;
    if (!stream_arg(id, payload_len, &state, &stream)) {
        return;
    }
    if (!state->open) {
        emit_error(id, kind_invalid_params, msg_stream_closed);
        return;
    }
    UsefulBufC data;
    if (!arg_bytes("data", &data)) {
        emit_error(id, kind_invalid_params, msg_data_bytes);
        return;
    }
    const size_t taken = state->kind == HAND_STREAM_KIND_REPL
                             ? hand_stdio_bridge_stdin_push(data.ptr, data.len)
                             : hand_uart_bridge_stream_write(&state->port, data.ptr, data.len);
    out_begin();
    QCBOREncode_OpenMap(&enc_ctx);
    QCBOREncode_AddUInt64ToMapSZ(&enc_ctx, "id", id);
    QCBOREncode_OpenMapInMapSZ(&enc_ctx, "result");
    QCBOREncode_AddUInt64ToMapSZ(&enc_ctx, "accepted", taken);
    QCBOREncode_CloseMap(&enc_ctx);
    QCBOREncode_CloseMap(&enc_ctx);
    out_commit();
}

static bool emit_stream_frame(const char *method_name, uint16_t stream, const uint8_t *data,
                              size_t len) {
    out_begin();
    QCBOREncode_OpenMap(&enc_ctx);
    QCBOREncode_AddTextToMapSZ(&enc_ctx, "method", UsefulBuf_FromSZ(method_name));
    QCBOREncode_AddUInt64ToMapSZ(&enc_ctx, "stream", stream);
    QCBOREncode_AddBytesToMapSZ(&enc_ctx, "data", (UsefulBufC){data, len});
    QCBOREncode_CloseMap(&enc_ctx);
    const size_t framed = out_frame_build();
    if (framed == 0) {
        return false;
    }
    return hand_ctl_link_stream_emit(out_bytes, framed);
}

bool hand_ctl_proto_stream_frame(bool record, uint16_t stream, const uint8_t *data, size_t len) {
    return emit_stream_frame(record ? "stream.record" : "stream.data", stream, data, len);
}

void hand_ctl_proto_streams_reset(void) {
    for (size_t i = 0; i < hand_channel_count && i < HAND_STREAM_MAX; i++) {
        const hand_channel_desc_t *const ch = &hand_channels[i];
        if (ch->endpoint.type == HAND_ENDPOINT_CONTROL) {
            stream_shut(&stream_state[i]);
        }
    }
    for (size_t i = 0; i < hand_chan_carrier_count(); i++) {
        const uint8_t buffer = hand_chan_carrier_buffer(i);
        if (buffer < HAND_STREAM_MAX) {
            stream_shut(&stream_state[buffer]);
        }
    }
}

#define HAND_STREAM_FRAME_DATA_MAX (512u)
#define HAND_STREAM_FRAME_MAX (HAND_STREAM_FRAME_DATA_MAX + 64u)

static bool pump_stream(uint16_t stream, uint8_t buffer) {
    const struct hand_stream_state *const state = &stream_state[buffer];
    if (!state->open) {
        return false;
    }
    const bool moved =
        state->kind == HAND_STREAM_KIND_REPL && hand_stdio_bridge_stdout_pump(buffer);
    if (hand_stream_buf_fill(buffer) == 0U) {
        return moved;
    }
    if (!hand_ctl_link_stream_admit(HAND_STREAM_FRAME_MAX)) {
        return moved;
    }
    uint8_t chunk[HAND_STREAM_FRAME_DATA_MAX];
    const size_t len = hand_stream_buf_peek(buffer, chunk, sizeof chunk);
    if (len == 0U) {
        return moved;
    }
    if (!hand_ctl_proto_stream_frame(false, stream, chunk, len)) {
        return moved;
    }
    hand_stream_buf_consume(buffer, len);
    return true;
}

bool hand_ctl_proto_stream_pump(void) {
    bool any = false;
    for (size_t i = 0; i < hand_channel_count && i < HAND_STREAM_MAX; i++) {
        const hand_channel_desc_t *const ch = &hand_channels[i];
        if (ch->endpoint.type == HAND_ENDPOINT_CONTROL &&
            pump_stream(ch->endpoint.stream, (uint8_t)i)) {
            any = true;
        }
    }
    for (size_t i = 0; i < hand_chan_carrier_count(); i++) {
        const hand_channel_desc_t *const ch = hand_chan_carrier_entry(i);
        const uint8_t buffer = hand_chan_carrier_buffer(i);
        if (ch->endpoint.type == HAND_ENDPOINT_CONTROL && buffer < HAND_STREAM_MAX &&
            pump_stream(ch->endpoint.stream, buffer)) {
            any = true;
        }
    }
    return any;
}

static const struct method methods[] = {
    {"ping", ping},
    {"board.describe", board_describe},
    {"fs.put", fs_put},
    {"fs.get", fs_get},
    {"fs.list", fs_list},
    {"fs.remove", fs_remove},
    {"stream.open", stream_open},
    {"stream.close", stream_close},
    {"stream.configure", stream_configure},
    {"stream.write", stream_write},
};

static const struct method *method_find(UsefulBufC name) {
    for (size_t i = 0; i < sizeof methods / sizeof methods[0]; i++) {
        const size_t len = strlen(methods[i].name);
        if (len == name.len && memcmp(methods[i].name, name.ptr, len) == 0) {
            return &methods[i];
        }
    }
    return NULL;
}

static QCBORError map_get(QCBORDecodeContext *dec, const char *label, QCBORItem *item) {
    QCBORDecode_GetItemInMapSZ(dec, label, QCBOR_TYPE_ANY, item);
    const QCBORError err = QCBORDecode_GetError(dec);
    if (err == QCBOR_ERR_LABEL_NOT_FOUND) {
        QCBORDecode_Rewind(dec);
    }
    return err;
}

static bool usable_id(const QCBORItem *item, uint32_t *id) {
    uint64_t value;
    if (item->uDataType == QCBOR_TYPE_INT64) {
        if (item->val.int64 < 1) {
            return false;
        }
        value = (uint64_t)item->val.int64;
    } else if (item->uDataType == QCBOR_TYPE_UINT64) {
        value = item->val.uint64;
    } else {
        return false;
    }
    if (value < 1u || value > UINT32_MAX) {
        return false;
    }
    *id = (uint32_t)value;
    return true;
}

static bool item_is_permitted(const QCBORItem *item) {
    switch (item->uDataType) {
    case QCBOR_TYPE_INT64:
    case QCBOR_TYPE_UINT64:
    case QCBOR_TYPE_BYTE_STRING:
    case QCBOR_TYPE_TEXT_STRING:
    case QCBOR_TYPE_ARRAY:
    case QCBOR_TYPE_MAP:
    case QCBOR_TYPE_TRUE:
    case QCBOR_TYPE_FALSE:
    case QCBOR_TYPE_NULL:
        return true;
    default:
        return false;
    }
}

static bool subset_ok(const uint8_t *payload, size_t len) {
    QCBORDecode_Init(&dec_ctx, (UsefulBufC){payload, len}, QCBOR_DECODE_MODE_NORMAL);
    for (;;) {
        QCBORItem item;
        const QCBORError err = QCBORDecode_GetNext(&dec_ctx, &item);
        if (err == QCBOR_ERR_NO_MORE_ITEMS) {
            return true;
        }
        if (err != QCBOR_SUCCESS || !item_is_permitted(&item)) {
            return false;
        }
    }
}

static void handle_payload(size_t len, const struct hand_ctl_info *info) {
    if (!subset_ok(frame_bytes, len)) {
        emit_malformed();
        return;
    }

    QCBORDecode_Init(&dec_ctx, (UsefulBufC){frame_bytes, len}, QCBOR_DECODE_MODE_NORMAL);
    QCBORDecode_EnterMap(&dec_ctx, NULL);
    if (QCBORDecode_GetError(&dec_ctx) != QCBOR_SUCCESS) {
        emit_malformed();
        return;
    }
    if (keys_check(&dec_ctx) != QCBOR_SUCCESS) {
        emit_malformed();
        return;
    }

    QCBORItem id_item;
    QCBORItem method_item;
    QCBORItem params_item;
    const QCBORError id_err = map_get(&dec_ctx, "id", &id_item);
    const QCBORError method_err = map_get(&dec_ctx, "method", &method_item);
    const QCBORError params_err = map_get(&dec_ctx, "params", &params_item);

    if (params_err == QCBOR_SUCCESS && params_item.uDataType == QCBOR_TYPE_MAP) {
        QCBORDecode_EnterMapFromMapSZ(&dec_ctx, "params");
        if (QCBORDecode_GetError(&dec_ctx) != QCBOR_SUCCESS ||
            keys_check(&dec_ctx) != QCBOR_SUCCESS) {
            emit_malformed();
            return;
        }
        QCBORDecode_ExitMap(&dec_ctx);
    }

    QCBORDecode_ExitMap(&dec_ctx);
    QCBORError err = QCBORDecode_GetError(&dec_ctx);
    if (err == QCBOR_SUCCESS) {
        err = QCBORDecode_Finish(&dec_ctx);
    }
    if (err != QCBOR_SUCCESS) {
        emit_malformed();
        return;
    }

    uint32_t id = 0;
    if (id_err != QCBOR_SUCCESS || !usable_id(&id_item, &id)) {
        emit_malformed();
        return;
    }
    if (method_err != QCBOR_SUCCESS || method_item.uDataType != QCBOR_TYPE_TEXT_STRING) {
        emit_error(id, kind_invalid_params, msg_method_type);
        return;
    }
    const struct method *const handler = method_find(method_item.val.string);
    if (handler == NULL) {
        emit_error(id, kind_unsupported, msg_method);
        return;
    }
    if (params_err == QCBOR_SUCCESS && params_item.uDataType != QCBOR_TYPE_MAP) {
        emit_error(id, kind_invalid_params, msg_params_type);
        return;
    }
    handler->handle(id, info, len);
}

static void handle_frame(const struct hand_ctl_info *info) {
    const size_t enclosed = frame_len;
    frame_len = 0;
    const size_t len = cobs_decode(frame_bytes, enclosed);
    if (len == COBS_INVALID) {
        emit_malformed();
        return;
    }
    handle_payload(len, info);
}

static void consume(uint8_t byte, const struct hand_ctl_info *info) {
    if (byte == 0x00) {
        if (discarding) {
            discarding = false;
            if (discard_owes_answer) {
                discard_owes_answer = false;
                stretch_advanced = false;
                emit_malformed();
            }
            return;
        }
        if (frame_len != 0) {
            handle_frame(info);
        }
        return;
    }
    if (discarding) {
        return;
    }
    if (frame_len == FRAME_ENCLOSED_MAX) {
        frame_len = 0;
        discarding = true;
        discard_owes_answer = true;
        return;
    }
    frame_bytes[frame_len++] = byte;
}

static void note_drops(void) {
    const uint32_t drops = hand_ctl_input_drops();
    if (drops != drops_seen) {
        drops_seen = drops;
        stretch_advanced = true;
    }
}

bool hand_ctl_proto_feed(const uint8_t *buf, size_t len, const struct hand_ctl_info *info) {
    wrote_frame = false;
    note_drops();
    for (size_t i = 0; i < len; i++) {
        consume(buf[i], info);
    }
    if (len != 0) {
        return true;
    }
    if (stretch_advanced) {
        stretch_advanced = false;
        if (!discarding) {
            emit_malformed();
            frame_len = 0;
            discarding = true;
            discard_owes_answer = false;
        }
    }
    return wrote_frame;
}
