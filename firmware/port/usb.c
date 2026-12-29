/*
 * Copyright (C) 2026 Xiaomi Corporation
 *
 * SPDX-License-Identifier: Apache-2.0
 */

#include <string.h>

#include "pico/stdlib.h"
#include "pico/unique_id.h"
#include "pico/usb_reset.h"
#include "tusb.h"

#include "board_serial_bridge.h"
#include "ctl_link.h"
#include "ctl_proto.h"
#include "hand_usb_itf.h"
#include "swd_uart_bridge.h"
#include "usb.h"
#include "usb_dap.h"
#include "usb_desc.h"

_Static_assert(CFG_TUD_CDC_EP_BUFSIZE <= CFG_TUD_CDC_RX_BUFSIZE,
               "CFG_TUD_CDC_EP_BUFSIZE must not exceed CFG_TUD_CDC_RX_BUFSIZE or the OUT endpoint "
               "is never re-armed");
_Static_assert(CFG_TUD_CDC == HAND_USB_CDC_COUNT,
               "port/tusb_config.h did not win the include path");

_Static_assert(CFG_TUD_VENDOR == 0,
               "DAP and reset are application drivers; the built-in vendor driver must stay off");
_Static_assert(HAND_DAP_EP_SIZE == HAND_USB_EP_BULK_SIZE,
               "DAP and CDC bulk endpoints must use the same MPS");
_Static_assert(CFG_TUD_CDC_EP_BUFSIZE == HAND_USB_EP_BULK_SIZE,
               "CFG_TUD_CDC_EP_BUFSIZE must equal the bulk endpoint's MPS or one transfer is not "
               "one packet");

volatile uint32_t hand_core0_violations;

void hand_core0_guard(void) {
    if (get_core_num() != 0) {
        hand_core0_violations++;
    }
}

static inline void hand_require_core0(void) { hand_core0_guard(); }

#define CDC_CTL_IDX HAND_USB_CDC_CTL
#define CDC_UART_IDX HAND_USB_CDC_UART

#define USBD_VID (0x2E8A)
#define USBD_PID (0x0009)

_Static_assert(USBD_VID == HAND_USB_VID && USBD_PID == HAND_USB_PID,
               "USBD_VID/USBD_PID must match HAND_USB_VID/HAND_USB_PID (port/hand_usb_itf.h)");

_Static_assert(
    PICO_USB_RESET_MS_OS_20_DESCRIPTOR_ITF == HAND_USB_ITF_RESET,
    "PICO_USB_RESET_MS_OS_20_DESCRIPTOR_ITF must equal HAND_USB_ITF_RESET (port/usb_desc.h)");

static const tusb_desc_device_t desc_device = {
    .bLength = sizeof(tusb_desc_device_t),
    .bDescriptorType = TUSB_DESC_DEVICE,
    .bcdUSB = 0x0210,
    .bDeviceClass = TUSB_CLASS_MISC,
    .bDeviceSubClass = MISC_SUBCLASS_COMMON,
    .bDeviceProtocol = MISC_PROTOCOL_IAD,
    .bMaxPacketSize0 = CFG_TUD_ENDPOINT0_SIZE,
    .idVendor = USBD_VID,
    .idProduct = USBD_PID,
    .bcdDevice = 0x0100,
    .iManufacturer = HAND_USB_STR_MANUF,
    .iProduct = HAND_USB_STR_PRODUCT,
    .iSerialNumber = HAND_USB_STR_SERIAL,
    .bNumConfigurations = 1,
};

_Static_assert(HAND_USB_DAP_FUNC_DESC_LEN == HAND_DAP_DESC_LEN, "DAP descriptor length mismatch");

#define HAND_BOS_TOTAL_LEN (TUD_BOS_DESC_LEN + TUD_BOS_MICROSOFT_OS_DESC_LEN)
#define HAND_DAP_MS_OS_20_DESC_LEN (0x08 + 0x14 + 0x84)
#define HAND_MS_OS_20_DESC_LEN (0x0A + RPI_RESET_MS_OS_20_DESC_LEN + HAND_DAP_MS_OS_20_DESC_LEN)

#define HAND_MS_OS_20_COMPATIBLE_ID                                                                \
    U16_TO_U8S_LE(0x0014), U16_TO_U8S_LE(MS_OS_20_FEATURE_COMPATBLE_ID), 'W', 'I', 'N', 'U', 'S',  \
        'B', 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00

#define HAND_DAP_MS_OS_20_REG_PROPERTY_NAME                                                        \
    'D', 0x00, 'e', 0x00, 'v', 0x00, 'i', 0x00, 'c', 0x00, 'e', 0x00, 'I', 0x00, 'n', 0x00, 't',   \
        0x00, 'e', 0x00, 'r', 0x00, 'f', 0x00, 'a', 0x00, 'c', 0x00, 'e', 0x00, 'G', 0x00, 'U',    \
        0x00, 'I', 0x00, 'D', 0x00, 's', 0x00, 0x00, 0x00

#define HAND_DAP_MS_OS_20_REG_PROPERTY                                                             \
    U16_TO_U8S_LE(0x0084), U16_TO_U8S_LE(MS_OS_20_FEATURE_REG_PROPERTY), U16_TO_U8S_LE(0x0007),    \
        U16_TO_U8S_LE(0x002A), HAND_DAP_MS_OS_20_REG_PROPERTY_NAME, U16_TO_U8S_LE(0x0050)

#define HAND_DAP_MS_OS_20_GUID                                                                     \
    '{', 0, 'C', 0, 'D', 0, 'B', 0, '3', 0, 'B', 0, '5', 0, 'A', 0, 'D', 0, '-', 0, '2', 0, '9',   \
        0, '3', 0, 'B', 0, '-', 0, '4', 0, '6', 0, '6', 0, '3', 0, '-', 0, 'A', 0, 'A', 0, '3', 0, \
        '6', 0, '-', 0, '1', 0, 'A', 0, 'A', 0, 'E', 0, '4', 0, '6', 0, '4', 0, '6', 0, '3', 0,    \
        '7', 0, '7', 0, '6', 0, '}', 0, 0, 0, 0, 0

#define HAND_DAP_MS_OS_20_DESCRIPTOR(itf_num)                                                      \
    U16_TO_U8S_LE(0x0008), U16_TO_U8S_LE(MS_OS_20_SUBSET_HEADER_FUNCTION), itf_num, 0,             \
        U16_TO_U8S_LE(HAND_DAP_MS_OS_20_DESC_LEN), HAND_MS_OS_20_COMPATIBLE_ID,                    \
        HAND_DAP_MS_OS_20_REG_PROPERTY, HAND_DAP_MS_OS_20_GUID

static const uint8_t desc_ms_os_20[] = {
    U16_TO_U8S_LE(0x000A),
    U16_TO_U8S_LE(MS_OS_20_SET_HEADER_DESCRIPTOR),
    U32_TO_U8S_LE(0x06030000),
    U16_TO_U8S_LE(HAND_MS_OS_20_DESC_LEN),
    RPI_RESET_MS_OS_20_DESCRIPTOR(HAND_USB_ITF_RESET),
    HAND_DAP_MS_OS_20_DESCRIPTOR(HAND_USB_ITF_DAP),
};

static const uint8_t desc_bos[] = {
    TUD_BOS_DESCRIPTOR(HAND_BOS_TOTAL_LEN, 1),
    TUD_BOS_MS_OS_20_DESCRIPTOR(HAND_MS_OS_20_DESC_LEN, 1),
};

_Static_assert(HAND_USB_ITF_RESET == 2U, "reset is interface 2");
_Static_assert(HAND_USB_ITF_DAP == 3U, "CMSIS-DAP is interface 3");
_Static_assert(RPI_RESET_MS_OS_20_DESC_LEN == 0x9C, "reset MS OS function subset length mismatch");
_Static_assert(HAND_DAP_MS_OS_20_DESC_LEN == 0xA0, "DAP MS OS function subset length mismatch");
_Static_assert(HAND_MS_OS_20_DESC_LEN == 326, "MS OS 2.0 descriptor set length mismatch");
_Static_assert(sizeof(desc_bos) == HAND_BOS_TOTAL_LEN, "BOS descriptor length mismatch");
_Static_assert(sizeof(desc_ms_os_20) == HAND_MS_OS_20_DESC_LEN,
               "MS OS 2.0 descriptor set length mismatch");
_Static_assert(PICO_USB_RESET_SUPPORT_MS_OS_20_DESCRIPTOR == 0,
               "SDK BOS/vendor callbacks must be disabled; port/usb.c owns them");

const uint8_t *tud_descriptor_bos_cb(void) { return desc_bos; }

bool tud_vendor_control_xfer_cb(uint8_t rhport, uint8_t stage,
                                tusb_control_request_t const *request) {
    if (stage != CONTROL_STAGE_SETUP) {
        return true;
    }
    if (request->bmRequestType_bit.type != TUSB_REQ_TYPE_VENDOR ||
        request->bmRequestType_bit.direction != TUSB_DIR_IN ||
        request->bmRequestType_bit.recipient != TUSB_REQ_RCPT_DEVICE || request->bRequest != 1U ||
        request->wValue != 0U || request->wIndex != 7U) {
        return false;
    }
    return tud_control_xfer(rhport, request, (void *)(uintptr_t)desc_ms_os_20,
                            sizeof(desc_ms_os_20));
}

#define DESC_STR_MAX (32)
static char serial_str[PICO_UNIQUE_BOARD_ID_SIZE_BYTES * 2 + 1];

const char *hand_usb_serial_string(void) {
    hand_require_core0();
    if (serial_str[0] == '\0') {
        pico_get_unique_board_id_string(serial_str, sizeof(serial_str));
    }
    return serial_str;
}

static const char *const desc_str[] = {
    [HAND_USB_STR_MANUF] = HAND_USB_MANUFACTURER, [HAND_USB_STR_PRODUCT] = HAND_USB_PRODUCT,
    [HAND_USB_STR_SERIAL] = serial_str,           [HAND_USB_STR_CDC_CTL] = HAND_USB_NAME_CTL,
    [HAND_USB_STR_RESET] = HAND_USB_NAME_RESET,   [HAND_USB_STR_DAP] = HAND_USB_NAME_DAP,
    [HAND_USB_STR_UART] = HAND_USB_NAME_UART,     [HAND_USB_STR_SERIAL0] = HAND_USB_NAME_SERIAL0,
};

void hand_usb_init(void) {
    (void)hand_usb_serial_string();
    hand_board_serial_boot();
    tusb_init();
}

static bool uart_cdc_open(void) {
    hand_require_core0();
    return tud_cdc_n_connected(CDC_UART_IDX);
}

static uint32_t uart_cdc_tx_space(void) {
    hand_require_core0();
    return tud_cdc_n_write_available(CDC_UART_IDX);
}

static uint32_t uart_cdc_tx_write(const uint8_t *buf, uint32_t len) {
    hand_require_core0();
    uint32_t const n = tud_cdc_n_write(CDC_UART_IDX, buf, len);
    if (n != 0U) {
        tud_cdc_n_write_flush(CDC_UART_IDX);
    }
    return n;
}

static uint32_t uart_cdc_rx_take(uint8_t *buf, uint32_t len) {
    hand_require_core0();
    return tud_cdc_n_read(CDC_UART_IDX, buf, len);
}

static const hand_uart_host_t uart_host = {
    .host_open = uart_cdc_open,
    .host_tx_space = uart_cdc_tx_space,
    .host_tx_write = uart_cdc_tx_write,
    .host_rx_take = uart_cdc_rx_take,
};

bool hand_uart_bridge_pump(void) {
    hand_require_core0();
    return hand_uart_bridge_service(&uart_host);
}

static bool serial_cdc_open(void) {
    hand_require_core0();
    return tud_cdc_n_connected(HAND_USB_CDC_SERIAL);
}

static uint32_t serial_cdc_tx_space(void) {
    hand_require_core0();
    return tud_cdc_n_write_available(HAND_USB_CDC_SERIAL);
}

static uint32_t serial_cdc_tx_write(const uint8_t *buf, uint32_t len) {
    hand_require_core0();
    uint32_t const n = tud_cdc_n_write(HAND_USB_CDC_SERIAL, buf, len);
    if (n != 0U) {
        tud_cdc_n_write_flush(HAND_USB_CDC_SERIAL);
    }
    return n;
}

static uint32_t serial_cdc_rx_take(uint8_t *buf, uint32_t len) {
    hand_require_core0();
    return tud_cdc_n_read(HAND_USB_CDC_SERIAL, buf, len);
}

static const hand_uart_host_t serial_host = {
    .host_open = serial_cdc_open,
    .host_tx_space = serial_cdc_tx_space,
    .host_tx_write = serial_cdc_tx_write,
    .host_rx_take = serial_cdc_rx_take,
};

void tud_cdc_line_coding_cb(uint8_t itf, cdc_line_coding_t const *line_coding) {
    hand_require_core0();
    if (line_coding == NULL) {
        return;
    }
    hand_uart_coding_t const coding = {
        .bit_rate = line_coding->bit_rate,
        .stop_bits = line_coding->stop_bits,
        .parity = line_coding->parity,
        .data_bits = line_coding->data_bits,
    };
    if (itf == HAND_USB_CDC_SERIAL) {
        hand_board_serial_coding(&coding);
        return;
    }
    if (itf != CDC_UART_IDX) {
        return;
    }
    if (hand_uart_coding_accept(&coding)) {
        hand_uart_bridge_apply_coding();
    }
}

static bool hand_ctl_flush(void) {
    bool wrote = false;
    for (;;) {
        uint32_t len = 0;
        const uint8_t *run = hand_ctl_link_tx_peek(&len);
        if (run == NULL || len == 0) {
            break;
        }
        uint32_t n = tud_cdc_n_write(CDC_CTL_IDX, run, len);
        if (n == 0) {
            break;
        }
        hand_ctl_link_tx_consume(n);
        wrote = true;
    }
    if (wrote) {
        tud_cdc_n_write_flush(CDC_CTL_IDX);
    }
    return wrote;
}

bool hand_ctl_poll(void) {
    hand_require_core0();
    bool work = false;
    if (tud_task_event_ready()) {
        tud_task();
        work = true;
    }

    work |= hand_dap_poll();

    work |= hand_uart_bridge_pump();
    work |= hand_board_serial_pump(&serial_host);

    if (!tud_cdc_n_connected(CDC_CTL_IDX)) {
        hand_ctl_link_detach();
        hand_ctl_proto_streams_reset();
        return work;
    }
    hand_ctl_link_attach();

    for (int round = 0; round < 32 && tud_cdc_n_available(CDC_CTL_IDX); round++) {
        uint8_t buf[CFG_TUD_CDC_EP_BUFSIZE];
        uint32_t n = tud_cdc_n_read(CDC_CTL_IDX, buf, sizeof(buf));
        if (n == 0) {
            break;
        }
        work = true;
        hand_ctl_link_push(buf, n);
    }

    work |= hand_ctl_flush();
    return work;
}

bool hand_ctl_connected(void) { return tud_cdc_n_connected(CDC_CTL_IDX); }

size_t hand_ctl_read(void *buf, size_t len) {
    if (len > HAND_CTL_RX_CAPACITY) {
        len = HAND_CTL_RX_CAPACITY;
    }
    return hand_ctl_link_read(buf, (uint32_t)len);
}

bool hand_ctl_emit(const void *buf, size_t len) {
    return hand_ctl_link_emit(buf, len > (size_t)HAND_CTL_TX_CAPACITY ? UINT32_MAX : (uint32_t)len);
}

uint32_t hand_ctl_input_drops(void) { return hand_ctl_link_rx_drops(); }

uint32_t hand_ctl_output_drops(void) { return hand_ctl_link_tx_drops(); }

const uint8_t *tud_descriptor_device_cb(void) { return (const uint8_t *)&desc_device; }

const uint8_t *tud_descriptor_configuration_cb(uint8_t index) {
    (void)index;
    return hand_usb_config_desc;
}

const uint16_t *tud_descriptor_string_cb(uint8_t index, uint16_t langid) {
    (void)langid;
    static uint16_t desc_str_utf16[DESC_STR_MAX];

    if (index == 0) {
        desc_str_utf16[1] = 0x0409;
        desc_str_utf16[0] = (TUSB_DESC_STRING << 8) | 4;
        return desc_str_utf16;
    }
    if (index >= sizeof(desc_str) / sizeof(desc_str[0])) {
        return NULL;
    }
    if (index == HAND_USB_STR_SERIAL && serial_str[0] == '\0') {
        (void)hand_usb_serial_string();
    }
    const char *str = desc_str[index];
    uint8_t len = 0;
    for (; len < DESC_STR_MAX - 1 && str[len] != '\0'; ++len) {
        desc_str_utf16[1 + len] = (uint16_t)str[len];
    }
    desc_str_utf16[0] = (uint16_t)((TUSB_DESC_STRING << 8) | (2 * len + 2));
    return desc_str_utf16;
}
