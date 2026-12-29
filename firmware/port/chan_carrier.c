/*
 * Copyright (C) 2026 Xiaomi Corporation
 *
 * SPDX-License-Identifier: Apache-2.0
 */

#include <stdarg.h>
#include <stddef.h>
#include <stdint.h>
#include <stdio.h>
#include <string.h>

#include "qcbor/qcbor_decode.h"
#include "qcbor/qcbor_spiffy_decode.h"

#include "chan_carrier.h"
#include "file_store.h"
#include "hand_board.h"
#include "hand_ctrl.h"
#include "stream_buf.h"

#define HAND_CARRIER_PATH "/product/plugin.pkg"

#define HAND_CARRIER_MANIFEST_TYPE 1U
#define HAND_CARRIER_SCRIPT_TYPE 2U
#define HAND_CARRIER_SECTION_TYPE 3U
#define HAND_CARRIER_ENTRY_SIZE 12U
#define HAND_CARRIER_HEADER_LEN 16U

#define HAND_CARRIER_MAX_ENTRIES 16U
#define HAND_CARRIER_SECTION_MAX HAND_STORE_BLOCK_MAX

#define HAND_CARRIER_MAX HAND_STREAM_MAX

#define HAND_CARRIER_PAD_AUX(pin) (((pin) & 0x2U) != 0U)

#define HAND_CARRIER_NAMED_MAX 128U

static char tail_names[HAND_CARRIER_MAX][24];

static hand_channel_desc_t tail_entries[HAND_CARRIER_MAX];
static size_t tail_count;

static uint8_t tail_buffers[HAND_CARRIER_MAX];

static hand_chan_refusal_t tail_refusals[HAND_CARRIER_NAMED_MAX];
static char refusal_reasons[HAND_CARRIER_MAX][96];
static size_t refusal_reason_used;
static size_t refusal_count;

static const char malformed_reason[] =
    "the channel section is malformed, so its carriers are refused";

static uint64_t carrier_pin_bits;

static bool instance_used[2U];
static uint16_t next_stream;
static uint8_t serve_capacity;

typedef struct {
    const char *channel;
    size_t channel_len;
    const char *peripheral;
    size_t peripheral_len;
    uint8_t tx;
    uint8_t rx;
} staged_carrier_t;

static staged_carrier_t staged[HAND_CARRIER_MAX];
static size_t staged_count;

static struct {
    const char *channel;
    size_t channel_len;
} deferred[HAND_CARRIER_NAMED_MAX];
static size_t deferred_count;

static struct {
    const char *channel;
    size_t channel_len;
} faulted_name;
static bool section_malformed;

static char capacity_reason[64];

static uint8_t section_bytes[HAND_CARRIER_SECTION_MAX];

static const uint8_t package_path[] = HAND_CARRIER_PATH;

static void decode_section(const uint8_t *bytes, size_t len);
static bool decode_carrier(QCBORDecodeContext *ctx, QCBORItem map, staged_carrier_t *carrier);
static void record_refusal_len(const char *channel, size_t channel_len, const char *reason);
static void record_refusal(const staged_carrier_t *carrier, const char *format, ...);
static void apply_staged(void);

void hand_chan_carrier_boot(void) {
    tail_count = 0;
    staged_count = 0;
    refusal_count = 0;
    refusal_reason_used = 0;
    deferred_count = 0;
    faulted_name.channel = NULL;
    faulted_name.channel_len = 0U;
    section_malformed = false;
    carrier_pin_bits = 0;
    memset(instance_used, 0, sizeof instance_used);
    next_stream = 0;

    serve_capacity = HAND_STREAM_MAX;
    for (size_t i = 0; i < hand_channel_count; i++) {
        const hand_channel_desc_t *const ch = &hand_channels[i];
        if (ch->peripheral != NULL && ch->uart_index < 2U) {
            instance_used[ch->uart_index] = true;
        }
        if (ch->endpoint.type == HAND_ENDPOINT_CONTROL) {
            if (serve_capacity != 0U) {
                serve_capacity--;
            }
            if ((uint16_t)(ch->endpoint.stream + 1U) > next_stream) {
                next_stream = (uint16_t)(ch->endpoint.stream + 1U);
            }
        }
    }
    snprintf(capacity_reason, sizeof capacity_reason, "the boot serves no more than %u carriers",
             (unsigned)serve_capacity);

    struct hand_store_read_result header_read = {0};
    if (hand_store_get(package_path, sizeof package_path - 1U, 0U, HAND_CARRIER_HEADER_LEN,
                       section_bytes, sizeof section_bytes, &header_read) != HAND_STORE_OK ||
        header_read.len != HAND_CARRIER_HEADER_LEN) {
        return;
    }
    if (memcmp(section_bytes, "HPKG", 4U) != 0 || section_bytes[4] != 0x01U ||
        section_bytes[5] != 0x00U) {
        return;
    }
    const uint16_t header_len = (uint16_t)(section_bytes[6] | (uint16_t)section_bytes[7] << 8);
    const uint32_t total_len = (uint32_t)section_bytes[8] | (uint32_t)section_bytes[9] << 8 |
                               (uint32_t)section_bytes[10] << 16 |
                               (uint32_t)section_bytes[11] << 24;
    const uint16_t entry_count =
        (uint16_t)(section_bytes[12] | (uint16_t)section_bytes[13] << 8);
    const uint16_t entry_size = (uint16_t)(section_bytes[14] | (uint16_t)section_bytes[15] << 8);
    if (entry_size != HAND_CARRIER_ENTRY_SIZE ||
        header_len != HAND_CARRIER_HEADER_LEN + entry_count * HAND_CARRIER_ENTRY_SIZE ||
        entry_count > HAND_CARRIER_MAX_ENTRIES || total_len != header_read.size) {
        return;
    }

    uint8_t table[HAND_CARRIER_MAX_ENTRIES * HAND_CARRIER_ENTRY_SIZE];
    struct hand_store_read_result table_read = {0};
    if (hand_store_get(package_path, sizeof package_path - 1U, HAND_CARRIER_HEADER_LEN,
                       entry_count * HAND_CARRIER_ENTRY_SIZE, table, sizeof table,
                       &table_read) != HAND_STORE_OK ||
        table_read.len != entry_count * HAND_CARRIER_ENTRY_SIZE) {
        return;
    }

    bool have[3U] = {false, false, false};
    uint32_t section_offset = 0U;
    uint32_t section_length = 0U;
    uint32_t previous_end = header_len;
    uint32_t previous_type = 0U;
    for (uint16_t e = 0; e < entry_count; e++) {
        const uint8_t *const entry = &table[(size_t)e * HAND_CARRIER_ENTRY_SIZE];
        const uint32_t type = (uint32_t)entry[0] | (uint32_t)entry[1] << 8 |
                              (uint32_t)entry[2] << 16 | (uint32_t)entry[3] << 24;
        const uint32_t offset = (uint32_t)entry[4] | (uint32_t)entry[5] << 8 |
                                (uint32_t)entry[6] << 16 | (uint32_t)entry[7] << 24;
        const uint32_t length = (uint32_t)entry[8] | (uint32_t)entry[9] << 8 |
                                (uint32_t)entry[10] << 16 | (uint32_t)entry[11] << 24;
        if (type == 0U || length > total_len || offset < header_len || (offset & 3U) != 0U ||
            length == 0U || offset > total_len - length || offset < previous_end ||
            (previous_type != 0U && type <= previous_type)) {
            return;
        }
        previous_type = type;
        if (type <= HAND_CARRIER_SECTION_TYPE) {
            if (have[type - 1U]) {
                return;
            }
            have[type - 1U] = true;
            previous_end = offset + length;
            if (type == HAND_CARRIER_SECTION_TYPE) {
                section_offset = offset;
                section_length = length;
            }
        }
    }
    if (!have[0U] || !have[1U] || !have[2U] || previous_end != total_len) {
        return;
    }

    const uint32_t read_len =
        section_length > HAND_CARRIER_SECTION_MAX ? HAND_CARRIER_SECTION_MAX : section_length;
    struct hand_store_read_result section_read = {0};
    if (hand_store_get(package_path, sizeof package_path - 1U, section_offset, read_len,
                       section_bytes, sizeof section_bytes, &section_read) != HAND_STORE_OK ||
        section_read.len != read_len) {
        return;
    }

    decode_section(section_bytes, section_read.len);
    if (section_malformed) {
        if (faulted_name.channel != NULL) {
            record_refusal_len(faulted_name.channel, faulted_name.channel_len, malformed_reason);
        }
        for (size_t i = 0; i < deferred_count; i++) {
            record_refusal_len(deferred[i].channel, deferred[i].channel_len, malformed_reason);
        }
        return;
    }
    apply_staged();
    for (size_t i = 0; i < deferred_count; i++) {
        record_refusal_len(deferred[i].channel, deferred[i].channel_len, capacity_reason);
    }
}

static void decode_section(const uint8_t *bytes, size_t len) {
    QCBORDecodeContext ctx;
    QCBORDecode_Init(&ctx, (UsefulBufC){bytes, len}, QCBOR_DECODE_MODE_NORMAL);

    QCBORItem item;
    if (QCBORDecode_GetNext(&ctx, &item) != QCBOR_SUCCESS ||
        item.uDataType != QCBOR_TYPE_ARRAY || item.val.uCount == UINT16_MAX) {
        return;
    }
    const uint16_t elements = item.val.uCount;
    for (uint16_t element = 0; element < elements; element++) {
        if (QCBORDecode_GetNext(&ctx, &item) != QCBOR_SUCCESS ||
            item.uDataType != QCBOR_TYPE_MAP || item.val.uCount == UINT16_MAX) {
            break;
        }
        staged_carrier_t carrier = {0};
        if (!decode_carrier(&ctx, item, &carrier)) {
            if (carrier.channel != NULL) {
                faulted_name.channel = carrier.channel;
                faulted_name.channel_len = carrier.channel_len;
            }
            break;
        }
        if (staged_count < serve_capacity) {
            staged[staged_count++] = carrier;
        } else if (deferred_count < HAND_CARRIER_NAMED_MAX) {
            deferred[deferred_count].channel = carrier.channel;
            deferred[deferred_count].channel_len = carrier.channel_len;
            deferred_count++;
        }
    }
    if (QCBORDecode_Finish(&ctx) != QCBOR_SUCCESS) {
        section_malformed = true;
        for (size_t i = 0; i < staged_count; i++) {
            record_refusal_len(staged[i].channel, staged[i].channel_len, malformed_reason);
        }
        staged_count = 0;
    }
}

static bool decode_carrier(QCBORDecodeContext *ctx, QCBORItem map, staged_carrier_t *carrier) {
    static const char *const keys[4U] = {"channel", "peripheral", "tx", "rx"};
    if (map.val.uCount != 4U) {
        return false;
    }
    for (uint8_t member = 0; member < 4U; member++) {
        QCBORItem entry;
        if (QCBORDecode_GetNext(ctx, &entry) != QCBOR_SUCCESS ||
            entry.uLabelType != QCBOR_TYPE_TEXT_STRING ||
            entry.label.string.len != strlen(keys[member]) ||
            memcmp(entry.label.string.ptr, keys[member], entry.label.string.len) != 0) {
            return false;
        }
        switch (member) {
        case 0U:
            if (entry.uDataType != QCBOR_TYPE_TEXT_STRING || entry.val.string.len == 0U ||
                entry.val.string.len > sizeof tail_names[0] - 1U) {
                return false;
            }
            carrier->channel = (const char *)entry.val.string.ptr;
            carrier->channel_len = entry.val.string.len;
            break;
        case 1U:
            if (entry.uDataType != QCBOR_TYPE_TEXT_STRING || entry.val.string.len == 0U ||
                entry.val.string.len > 23U) {
                return false;
            }
            carrier->peripheral = (const char *)entry.val.string.ptr;
            carrier->peripheral_len = entry.val.string.len;
            break;
        case 2U:
            if ((entry.uDataType != QCBOR_TYPE_INT64 ||
                 entry.val.int64 < 0 || entry.val.int64 > UINT8_MAX) &&
                (entry.uDataType != QCBOR_TYPE_UINT64 || entry.val.uint64 > UINT8_MAX)) {
                return false;
            }
            carrier->tx = entry.uDataType == QCBOR_TYPE_INT64 ? (uint8_t)entry.val.int64
                                                              : (uint8_t)entry.val.uint64;
            break;
        default:
            if ((entry.uDataType != QCBOR_TYPE_INT64 ||
                 entry.val.int64 < 0 || entry.val.int64 > UINT8_MAX) &&
                (entry.uDataType != QCBOR_TYPE_UINT64 || entry.val.uint64 > UINT8_MAX)) {
                return false;
            }
            carrier->rx = entry.uDataType == QCBOR_TYPE_INT64 ? (uint8_t)entry.val.int64
                                                              : (uint8_t)entry.val.uint64;
            break;
        }
    }
    return true;
}

static void record_refusal_len(const char *channel, size_t channel_len, const char *reason) {
    if (refusal_count == HAND_CARRIER_NAMED_MAX) {
        return;
    }
    hand_chan_refusal_t *const refusal = &tail_refusals[refusal_count];
    refusal->channel = channel;
    refusal->channel_len = channel_len;
    refusal->reason = reason;
    refusal_count++;
}

static void record_refusal(const staged_carrier_t *carrier, const char *format, ...) {
    if (refusal_reason_used == HAND_CARRIER_MAX) {
        return;
    }
    char *const reason = refusal_reasons[refusal_reason_used++];
    va_list args;
    va_start(args, format);
    vsnprintf(reason, sizeof refusal_reasons[0], format, args);
    va_end(args);
    record_refusal_len(carrier->channel, carrier->channel_len, reason);
}

static void apply_staged(void) {
    uint8_t buffers_used[HAND_STREAM_MAX] = {0};
    for (size_t i = 0; i < hand_channel_count && i < HAND_STREAM_MAX; i++) {
        if (hand_channels[i].endpoint.type == HAND_ENDPOINT_CONTROL) {
            buffers_used[i] = 1U;
        }
    }

    for (size_t s = 0; s < staged_count; s++) {
        const staged_carrier_t *const carrier = &staged[s];
        char name[24];
        memcpy(name, carrier->channel, carrier->channel_len);
        name[carrier->channel_len] = '\0';

        if (carrier->peripheral_len != 4U ||
            memcmp(carrier->peripheral, "uart", 4U) != 0) {
            record_refusal(carrier, "the peripheral `%.*s` is not one this firmware instantiates",
                           (int)carrier->peripheral_len, carrier->peripheral);
            continue;
        }

        bool pin_fault = false;
        for (uint8_t p = 0; p < 2U && !pin_fault; p++) {
            const uint8_t pin = p == 0U ? carrier->tx : carrier->rx;
            const hand_pin_id_status_t status = hand_pin_id_status((long)pin);
            if (status == HAND_PIN_ID_NONEXISTENT) {
                record_refusal(carrier, "pin %u is not a GPIO on this board", pin);
                pin_fault = true;
            } else if (status == HAND_PIN_ID_RESERVED) {
                record_refusal(carrier, "pin %u is reserved by the board", pin);
                pin_fault = true;
            } else if (p == 1U && carrier->rx == carrier->tx) {
                record_refusal(carrier, "pin %u is taken by the carrier for %s", pin, name);
                pin_fault = true;
            } else if (carrier_pin_bits & (1ULL << pin)) {
                for (size_t t = 0; t < tail_count && !pin_fault; t++) {
                    if (tail_entries[t].tx_pin == pin || tail_entries[t].rx_pin == pin) {
                        record_refusal(carrier, "pin %u is taken by the carrier for %s", pin,
                                       tail_names[t]);
                        pin_fault = true;
                    }
                }
            }
        }
        if (pin_fault) {
            continue;
        }

        uint8_t instance = 2U;
        for (uint8_t candidate = 0; candidate < 2U && instance == 2U; candidate++) {
            if (!instance_used[candidate]) {
                instance = candidate;
            }
        }
        if (instance == 2U) {
            record_refusal(carrier, "no uart instance is free: both are in use");
            continue;
        }

        uint8_t buffer = HAND_STREAM_MAX;
        for (uint8_t candidate = 0; candidate < HAND_STREAM_MAX && buffer == HAND_STREAM_MAX;
             candidate++) {
            if (buffers_used[candidate] == 0U) {
                buffers_used[candidate] = 1U;
                buffer = candidate;
            }
        }
        if (buffer == HAND_STREAM_MAX) {
            record_refusal(carrier, "the boot serves no more than %u carriers",
                           (unsigned)serve_capacity);
            continue;
        }

        memcpy(tail_names[tail_count], name, carrier->channel_len + 1U);
        hand_channel_desc_t *const entry = &tail_entries[tail_count];
        entry->channel = tail_names[tail_count];
        entry->transport = HAND_TRANSPORT_UART;
        entry->endpoint.type = HAND_ENDPOINT_CONTROL;
        entry->endpoint.device = HAND_DEVICE_BOARD;
        entry->endpoint.interface = 0U;
        entry->endpoint.vid = 0U;
        entry->endpoint.pid = 0U;
        entry->endpoint.serial = NULL;
        entry->endpoint.stream = next_stream++;
        entry->peripheral = NULL;
        entry->uart_index = instance;
        entry->tx_pin = carrier->tx;
        entry->rx_pin = carrier->rx;
        entry->uart_aux = HAND_CARRIER_PAD_AUX(carrier->tx) ? 1U : 0U;
        tail_buffers[tail_count] = buffer;
        instance_used[instance] = true;
        carrier_pin_bits |= (1ULL << carrier->tx) | (1ULL << carrier->rx);
        tail_count++;
    }
}

size_t hand_chan_carrier_count(void) {
    return tail_count;
}

const hand_channel_desc_t *hand_chan_carrier_entry(size_t index) {
    return index < tail_count ? &tail_entries[index] : NULL;
}

uint8_t hand_chan_carrier_buffer(size_t index) {
    return index < tail_count ? tail_buffers[index] : HAND_STREAM_MAX;
}

size_t hand_chan_carrier_refusal_count(void) {
    return refusal_count;
}

const hand_chan_refusal_t *hand_chan_carrier_refusal(size_t index) {
    return index < refusal_count ? &tail_refusals[index] : NULL;
}

bool hand_chan_carrier_pin_taken(uint8_t pin) {
    return pin < 64U && (carrier_pin_bits & (1ULL << pin)) != 0U;
}
