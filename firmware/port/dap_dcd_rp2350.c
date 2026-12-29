/*
 * Copyright (C) 2026 Xiaomi Corporation
 *
 * SPDX-License-Identifier: Apache-2.0
 */

/*
 * RP2350 CMSIS-DAP endpoint adapter.
 *
 * The pinned pico-sdk TinyUSB DCD has no endpoint-close operation. Its
 * dcd_edpt_clear_stall() only resets the PID and clears STALL; it leaves an
 * active transfer and an armed DPRAM buffer alone. This file deliberately
 * includes the pinned dcd_rp2040.c in this translation unit, so the adapter
 * can reset the DCD's private hw_endpoint fields directly. The SDK's original
 * dcd_rp2040.c is removed from tinyusb_device_base by cmake/dap.cmake and this
 * file is compiled instead. The included source is not modified.
 *
 * The target is RP2350 only. No RP2040 B0/B1/B2 revision gate is applied:
 * RP2350 uses the same TinyUSB DCD with USB_EP_ABORT/ABORT_DONE available.
 */

#include "tusb_option.h"
#include "pico.h"

#if !defined(PICO_RP2350) || !PICO_RP2350
#error "port/dap_dcd_rp2350.c is RP2350-only"
#endif

#include "hardware/irq.h"
#include "hardware/structs/usb.h"
#include "device/usbd.h"

#include "dap_dcd.h"
#include "usb_dap.h"

// Rewrite the DCD's call to hw_endpoint_xfer_continue so a late BUF_STATUS for
// an endpoint whose ABORT timed out is discarded before it can touch the
// inactive/old transfer. The original implementation remains in rp2040_usb.c.
#define hw_endpoint_xfer_continue hand_dap_dcd_xfer_continue
#include "portable/raspberrypi/rp2040/dcd_rp2040.c"
#undef hw_endpoint_xfer_continue

extern bool hw_endpoint_xfer_continue(struct hw_endpoint *ep);

// Endpoint bits that must be ignored until a later abort succeeds or the DCD
// is reset. Set only after an abort timeout; this keeps a late BUF_STATUS from
// entering hw_endpoint_xfer_continue() and panicking on a half-reset endpoint.
static volatile uint32_t dap_dcd_suppressed;

TU_ATTR_ALWAYS_INLINE static inline uint32_t dap_dcd_mask(uint8_t ep_addr) {
    uint8_t const ep_num = (uint8_t)(ep_addr & 0x0FU);
    uint8_t const in = (ep_addr & 0x80U) ? 0U : 1U;
    return 1UL << ((ep_num << 1U) | in);
}

// Do not derive DAP identity from ep->ep_addr here. reset_non_control_endpoints()
// memsets hw_endpoints, so a late status for a DAP endpoint arrives with
// ep_addr == 0. Pointer identity survives that reset and is unique to the two
// DAP bulk endpoints.
TU_ATTR_ALWAYS_INLINE static inline uint32_t dap_dcd_mask_for_ep(struct hw_endpoint const *ep) {
    if (ep == hw_endpoint_get_by_addr(HAND_DAP_EP_OUT)) {
        return dap_dcd_mask(HAND_DAP_EP_OUT);
    }
    if (ep == hw_endpoint_get_by_addr(HAND_DAP_EP_IN)) {
        return dap_dcd_mask(HAND_DAP_EP_IN);
    }
    return 0U;
}

bool __tusb_irq_path_func(hand_dap_dcd_xfer_continue)(struct hw_endpoint *ep) {
    uint32_t const mask = dap_dcd_mask_for_ep(ep);

    if (mask != 0U && ((dap_dcd_suppressed & mask) != 0U || !ep->active)) {
        // hw_handle_buff_status() already cleared BUF_STATUS. Drop a completion
        // for a timed-out endpoint, or for an endpoint that the DCD reset made
        // inactive before it was reopened. The next successful abort/reopen
        // resets the private transfer state. Other endpoints are untouched.
        return false;
    }
    return hw_endpoint_xfer_continue(ep);
}

static bool dap_dcd_irq_was_enabled;

static void dap_dcd_irq_lock(void) {
    dap_dcd_irq_was_enabled = irq_is_enabled(USBCTRL_IRQ);
    if (dap_dcd_irq_was_enabled) {
        irq_set_enabled(USBCTRL_IRQ, false);
    }
}

static void dap_dcd_irq_unlock(void) {
    if (dap_dcd_irq_was_enabled) {
        irq_set_enabled(USBCTRL_IRQ, true);
    }
}

hand_dap_dcd_result_t hand_dap_dcd_cancel(uint8_t ep_addr) {
    struct hw_endpoint *ep = hw_endpoint_get_by_addr(ep_addr);
    uint32_t const mask = dap_dcd_mask(ep_addr);

    dap_dcd_irq_lock();

    // The bus-reset IRQ clears hw_endpoints. Validate its pointers only after
    // masking that IRQ; a pre-lock check could race reset and leave NULL here.
    // The pinned DCD never sets configured, so these pointers are the open check.
    if (ep->endpoint_control == NULL || ep->buffer_control == NULL) {
        dap_dcd_irq_unlock();
        return HAND_DAP_DCD_ABORT_TIMEOUT;
    }

    // A completion already queued by TinyUSB must be drained before this
    // endpoint is re-armed. The caller retries after tud_task().
    if (tud_task_event_ready()) {
        dap_dcd_irq_unlock();
        return HAND_DAP_DCD_DEFERRED;
    }

    usb_hw_set->abort = mask;

    uint32_t const start = time_us_32();
    while ((usb_hw->abort_done & mask) != mask) {
        if ((uint32_t)(time_us_32() - start) >= HAND_DAP_DCD_ABORT_TIMEOUT_US) {
            // Do not touch the buffer: ABORT_DONE was not observed. Suppress
            // the DCD's deferred Bulk-IN start and any late BUF_STATUS first,
            // then leave ABORT asserted and the endpoint active.
            dap_dcd_suppressed |= mask;
            ep->pending = 0;
            dap_dcd_irq_unlock();
            return HAND_DAP_DCD_ABORT_TIMEOUT;
        }
    }

    // ABORT_DONE observed: the controller is idle. Reset the DCD's private
    // transfer state, then revoke both buffer halves and the stale status bit.
    // next_pid is forced back to DATA0 to preserve CLEAR_FEATURE semantics.
    dap_dcd_suppressed &= ~mask;
    hw_endpoint_reset_transfer(ep);
    ep->pending = 0;
    ep->next_pid = 0;
    *ep->buffer_control = 0;
    usb_hw_clear->buf_status = mask;
    usb_hw_clear->abort_done = mask;
    usb_hw_clear->abort = mask;

    dap_dcd_irq_unlock();
    return HAND_DAP_DCD_CANCELLED;
}

void hand_dap_dcd_reset_ep(uint8_t ep_addr) {
    struct hw_endpoint *ep = hw_endpoint_get_by_addr(ep_addr);
    uint32_t const mask = dap_dcd_mask(ep_addr);

    dap_dcd_irq_lock();
    // Reset may have cleared the endpoint immediately before the lock. Never
    // dereference buffer_control based on a check made with USB IRQ enabled.
    if (ep->endpoint_control == NULL || ep->buffer_control == NULL) {
        dap_dcd_irq_unlock();
        return;
    }

    dap_dcd_suppressed &= ~mask;
    usb_hw_clear->abort_done = mask;
    usb_hw_clear->abort = mask;
    hw_endpoint_reset_transfer(ep);
    ep->pending = 0;
    ep->next_pid = 0;
    *ep->buffer_control = 0;
    usb_hw_clear->buf_status = mask;
    dap_dcd_irq_unlock();
}

void hand_dap_dcd_reset_state(void) {
    // Called from the TinyUSB reset/unplug callback. This is software-only: the
    // DCD has already cleared the endpoint table, so no register I/O belongs
    // here. A 32-bit mask store is atomic on the cores this port supports.
    dap_dcd_suppressed = 0U;
}
