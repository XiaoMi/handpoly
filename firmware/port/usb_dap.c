/*
 * Copyright (C) 2026 Xiaomi Corporation
 *
 * SPDX-License-Identifier: Apache-2.0
 */

/*
 * CMSIS-DAP v2 USB transport (IF3, bulk OUT 0x05 / IN 0x85, MPS 64).
 *
 * Core 0 / IO-task only. TinyUSB callbacks only record endpoint state. The IO
 * task owns the two real ingress credits, copies completed OUT packets into the
 * two-entry session request FIFO, kicks the DAP worker, and later binds each
 * response to its request id on one of the two IN buffers. No query work runs
 * here, and no USB call is made from the worker.
 *
 * The hard credit limit is HAND_DAP_PACKET_COUNT == 2 across:
 *   request FIFO + worker-busy + response FIFO + slot waiting for/inside IN.
 * A slot is allocated when a normal OUT completes and released only when its
 * response IN completes (or its zero-length response releases it). OUT is
 * re-armed while fewer than two slots are allocated, so one long command does
 * not prevent the IO task from receiving a second packet. A third normal packet
 * NAKs. Each slot has its own response/IN buffer; the two USB OUT DMA buffers
 * are separate from both the session FIFO and the IN buffers.
 *
 * TransferAbort (id 0x07) is recognised by the IO task after a completed OUT
 * packet. It consumes no normal credit and creates no response/IN slot. IO only
 * bumps the session-scoped atomic abort generation and kicks the worker; it
 * never touches DAP_Data, PIO, or probe_abort(). If both normal credits are
 * already occupied, the host sees NAK for the abort too; that is explicit
 * backpressure and the host's command deadline is the final bound.
 *
 * Bus reset/unplug starts a new session epoch, clears both slots, kicks the
 * worker, and drops queued worker output without calling back into USB. The DCD
 * adapter's endpoint suppression is kept until the endpoint is reopened, so a
 * late BUF_STATUS for a timed-out endpoint cannot reach the inactive DCD
 * transfer. Standard endpoint HALT is reconciled in dapd_control_xfer_cb:
 * SET_FEATURE leaves the slot flags alone so already-queued completions can
 * finish, CLEAR_FEATURE queues the local RP2350 DCD adapter, and hand_dap_poll()
 * re-arms only after the adapter has reset DCD private state, buffer control and
 * BUF_STATUS. Completed requests/responses survive HALT; an aborted,
 * not-yet-completed transfer is discarded.
 */

#include <stddef.h>
#include <string.h>

#include "tusb.h"
#include "device/usbd_pvt.h"
#include "pico/usb_reset.h"

#include "dap_dcd.h"
#include "dap_packet.h"
#include "dap_session.h"
#include "dap_worker.h"
#include "usb.h"
#include "usb_dap.h"

#if defined(HAND_DAP_PROFILE) && (HAND_DAP_PROFILE)
#include "dap_profile.h"
#endif

_Static_assert(HAND_DAP_ITF == 3U, "DAP interface number is fixed by the descriptor layout");
_Static_assert(HAND_DAP_EP_OUT == 0x05U, "DAP OUT endpoint number is fixed");
_Static_assert(HAND_DAP_EP_IN == 0x85U, "DAP IN endpoint number is fixed");
_Static_assert(HAND_DAP_EP_SIZE == 64U, "USB FS DAP endpoint MPS is fixed at 64");
_Static_assert(HAND_DAP_PACKET_SIZE >= HAND_DAP_EP_SIZE,
               "logical packet cannot be smaller than the endpoint MPS");
_Static_assert((HAND_DAP_PACKET_SIZE % HAND_DAP_EP_SIZE) == 0U,
               "logical packet must be a whole number of endpoint packets");
_Static_assert(HAND_DAP_PACKET_COUNT == 2U, "the transport is a two-slot pipeline");
_Static_assert(PICO_USB_RESET_INCLUDE_DEFAULT_APP_DRIVER_CB == 0,
               "port/usb_dap.c owns usbd_app_driver_get_cb()");

#define DAP_SLOT_COUNT HAND_DAP_PACKET_COUNT
#define DAP_SLOT_NONE (0xFFU)
#define DAP_DMA_BUFFER_COUNT (2U)

typedef struct {
    bool used;
    bool response_ready;
    uint32_t request_id;
    uint32_t response_seq;
    uint16_t response_len;
    uint8_t response[HAND_DAP_PACKET_SIZE];
#if HAND_DAP_PACKET_SIZE > HAND_DAP_EP_SIZE
    // The response data has completed, but a terminating ZLP is still needed
    // because the host reads a full 512-byte logical packet. The normal credit
    // stays allocated until the ZLP completes successfully.
    bool zlp_pending;
#endif
#if HAND_DAP_PROFILE_IO
    uint8_t profile_eligible;
    uint32_t profile_window;
    uint32_t profile_epoch;
    uint32_t profile_out_cb_us;
    uint32_t profile_post_us;
    uint32_t profile_io_take_us;
    uint32_t profile_in_submit_us;
#endif
} dap_slot_t;

typedef struct {
    uint8_t rhport;
    uint8_t itf;
    uint8_t ep_out;
    uint8_t ep_in;
    bool configured;
    // One TinyUSB OUT transfer at a time, but two independent DMA buffers so a
    // completed packet cannot alias the buffer being handed to the session.
    bool out_armed;
    uint8_t out_armed_dma;
    uint8_t out_next_dma;
    bool out_ready;
    uint8_t out_ready_dma;
    uint16_t out_ready_len;
    // Exactly one IN transfer at a time; the selected slot's response buffer
    // remains owned until the transfer completes or HALT cancels it.
    bool in_busy;
    uint8_t in_slot;
#if HAND_DAP_PACKET_SIZE > HAND_DAP_EP_SIZE
    // True only while the current IN transfer is the terminating ZLP. Data and
    // ZLP are separate DCD transfers because a ZLP must follow a completed
    // multiple-of-MPS data transfer, not be appended to a full 512-byte one.
    bool in_zlp;
#endif
    // CLEAR_FEATURE always queues the DCD adapter, even if these flags say
    // idle: the DCD may still own an armed/deferred transfer that the old
    // clear-stall path left behind. The callback never performs the revoke.
    bool out_cancel_pending;
    bool in_cancel_pending;
    // An abort timed out. No DAP endpoint is re-armed until a later CLEAR or a
    // bus reset; the USB device itself stays enumerated and CDC stays usable.
    bool blocked;
    uint32_t epoch;
    uint32_t next_response_seq;
#if HAND_DAP_PROFILE_IO
    uint32_t profile_out_ready_us;
#endif
    uint8_t out_dma[DAP_DMA_BUFFER_COUNT][HAND_DAP_PACKET_SIZE];
    dap_slot_t slots[DAP_SLOT_COUNT];
} hand_dap_state_t;

static hand_dap_state_t dap;

static void dap_clear_state(void) {
    memset(&dap, 0, sizeof(dap));
    dap.in_slot = DAP_SLOT_NONE;
}

static unsigned dap_slots_used(void) {
    unsigned used = 0U;
    for (unsigned i = 0U; i < DAP_SLOT_COUNT; i++) {
        if (dap.slots[i].used) {
            used++;
        }
    }
    return used;
}

static int dap_find_free_slot(void) {
    for (unsigned i = 0U; i < DAP_SLOT_COUNT; i++) {
        if (!dap.slots[i].used) {
            return (int)i;
        }
    }
    return -1;
}

static int dap_find_request_slot(uint32_t request_id) {
    for (unsigned i = 0U; i < DAP_SLOT_COUNT; i++) {
        if (dap.slots[i].used && dap.slots[i].request_id == request_id) {
            return (int)i;
        }
    }
    return -1;
}

static int dap_find_next_response(void) {
    int best = -1;
    for (unsigned i = 0U; i < DAP_SLOT_COUNT; i++) {
        dap_slot_t const *slot = &dap.slots[i];
        if (!slot->used || !slot->response_ready || (dap.in_busy && dap.in_slot == i)) {
            continue;
        }
        if (best < 0 || (int32_t)(slot->response_seq - dap.slots[best].response_seq) < 0) {
            best = (int)i;
        }
    }
    return best;
}

static void dap_release_slot(unsigned index) {
    if (index < DAP_SLOT_COUNT) {
        memset(&dap.slots[index], 0, sizeof(dap.slots[index]));
    }
}

static bool dap_can_submit(uint8_t ep_addr) {
    // TinyUSB marks a stalled endpoint busy. Never submit while either bit is
    // set: SET_FEATURE HALT leaves the endpoint in that state until the host
    // sends CLEAR_FEATURE HALT.
    return !usbd_edpt_stalled(dap.rhport, ep_addr) && !usbd_edpt_busy(dap.rhport, ep_addr);
}

static bool dap_arm_out(void) {
    if (!dap.configured || dap.out_armed || dap.out_ready || dap_slots_used() >= DAP_SLOT_COUNT ||
        dap.out_cancel_pending || dap.in_cancel_pending || dap.blocked) {
        return false;
    }
    if (!dap_can_submit(dap.ep_out)) {
        return false;
    }
    uint8_t const index = dap.out_next_dma;
    if (!usbd_edpt_xfer(dap.rhport, dap.ep_out, dap.out_dma[index], sizeof(dap.out_dma[index]))) {
        return false;
    }
    dap.out_armed = true;
    dap.out_armed_dma = index;
    dap.out_next_dma = (uint8_t)((index + 1U) % DAP_DMA_BUFFER_COUNT);
    return true;
}

static bool dap_start_in(void) {
    if (!dap.configured || dap.in_busy || dap.out_cancel_pending || dap.in_cancel_pending ||
        dap.blocked) {
        return false;
    }
    int const index = dap_find_next_response();
    if (index < 0) {
        return false;
    }
    dap_slot_t *slot = &dap.slots[index];
    if (slot->response_len == 0U || slot->response_len > sizeof(slot->response)) {
        // A zero/no-response entry is released before it can reach this path.
        dap_release_slot((unsigned)index);
        return true;
    }
#if HAND_DAP_PACKET_SIZE > HAND_DAP_EP_SIZE
    if (slot->zlp_pending) {
        if (!dap_can_submit(dap.ep_in)) {
            return false;
        }
        if (!usbd_edpt_xfer(dap.rhport, dap.ep_in, NULL, 0U)) {
            return false;
        }
        dap.in_busy = true;
        dap.in_slot = (uint8_t)index;
        dap.in_zlp = true;
        return true;
    }
#endif
    if (!dap_can_submit(dap.ep_in)) {
        return false;
    }
#if HAND_DAP_PROFILE_IO
    // Entry to the IN submission API, before its protocol/driver work. This
    // keeps the timestamp <= any completion/IO take even on a fast IRQ path;
    // it is host-side API entry, not an IN wire-completion instant.
    uint32_t const profile_in_submit_us =
        slot->profile_eligible != 0U ? hand_dap_profile_now_us() : 0U;
#endif
    if (!usbd_edpt_xfer(dap.rhport, dap.ep_in, slot->response, slot->response_len)) {
        return false;
    }
#if HAND_DAP_PROFILE_IO
    if (slot->profile_eligible != 0U) {
        slot->profile_in_submit_us = profile_in_submit_us;
    }
#endif
    dap.in_busy = true;
    dap.in_slot = (uint8_t)index;
#if HAND_DAP_PACKET_SIZE > HAND_DAP_EP_SIZE
    dap.in_zlp = false;
#endif
    return true;
}

// Cancel any endpoint whose CLEAR_FEATURE has already been accepted by
// TinyUSB. A cancellation is deferred while TinyUSB has queued events, so the
// outer IO loop can drain a completion belonging to the old transfer before the
// endpoint is re-armed. A stalled endpoint is skipped: a later SET_FEATURE may
// have re-halted it before this poll ran.
static bool dap_cancel_endpoints(bool *work) {
    if (dap.out_cancel_pending && !usbd_edpt_stalled(dap.rhport, dap.ep_out)) {
        hand_dap_dcd_result_t const result = hand_dap_dcd_cancel(dap.ep_out);
        if (result == HAND_DAP_DCD_DEFERRED) {
            return false;
        }
        if (result == HAND_DAP_DCD_ABORT_TIMEOUT) {
            dap.blocked = true;
            return false;
        }
        dap.out_cancel_pending = false;
        *work = true;
    }

    if (dap.in_cancel_pending && !usbd_edpt_stalled(dap.rhport, dap.ep_in)) {
        hand_dap_dcd_result_t const result = hand_dap_dcd_cancel(dap.ep_in);
        if (result == HAND_DAP_DCD_DEFERRED) {
            return false;
        }
        if (result == HAND_DAP_DCD_ABORT_TIMEOUT) {
            dap.blocked = true;
            return false;
        }
        dap.in_cancel_pending = false;
        *work = true;
    }
    return true;
}

// A completed OUT packet is still only an ingress record in the IO task. The
// abort recognition belongs here, not in the USB callback: IO, and only IO,
// may bump the session abort token.
static bool dap_consume_out_ready(bool *work) {
    if (!dap.out_ready) {
        return true;
    }
    uint8_t const index = dap.out_ready_dma;
    uint16_t const len = dap.out_ready_len;
    uint8_t const *request = dap.out_dma[index];

    if (len == 0U || len > HAND_DAP_PACKET_SIZE) {
        dap.out_ready = false;
        *work = true;
        return true;
    }
#if HAND_DAP_PROFILE_IO
    bool const profile_request = request[0] == 0x05U || request[0] == 0x06U;
#endif
    if (request[0] == HAND_DAP_ID_TRANSFER_ABORT) {
        // Legal bulk padding after the one-byte command is deliberately
        // ignored. No normal credit, response slot or IN packet is created.
        (void)hand_dap_session_request_abort();
        dap.out_ready = false;
        hand_dap_worker_kick();
        *work = true;
        return true;
    }

    int const slot_index = dap_find_free_slot();
    if (slot_index < 0) {
        // OUT must not have been armed with both credits occupied. Keep the
        // completed packet instead of silently dropping it; no further OUT is
        // armed while out_ready is set.
        return false;
    }

    uint32_t request_id = 0U;
#if HAND_DAP_PROFILE_IO
    // Sample before publication: the worker can run immediately after the
    // post succeeds, so a timestamp taken afterwards could be later than
    // worker_started(). The post success below is the only record gate.
    uint32_t const profile_post_us = profile_request ? hand_dap_profile_now_us() : 0U;
#endif
    if (!hand_dap_session_post_request(request, len, &request_id)) {
        // Same-epoch request FIFO fullness is impossible with two slots and
        // two FIFO entries; keep the packet for a later poll rather than mix or
        // drop it.
        return false;
    }

    dap_slot_t *slot = &dap.slots[slot_index];
    slot->used = true;
    slot->request_id = request_id;
#if HAND_DAP_PROFILE_IO
    // Only real 0x05/0x06 transfers enter the handoff statistics. Profile
    // control packets (0x81) and other commands still use their normal slot
    // and credit, but are deliberately outside the measured window.
    slot->profile_eligible = profile_request ? 1U : 0U;
    if (slot->profile_eligible != 0U) {
        slot->profile_window = hand_dap_profile_window_id();
        slot->profile_epoch = dap.epoch;
        slot->profile_out_cb_us = dap.profile_out_ready_us;
        slot->profile_post_us = profile_post_us;
    }
#endif
    dap.out_ready = false;
    hand_dap_worker_kick();
    *work = true;
    return true;
}

static bool dap_take_worker_response(bool *work) {
    hand_dap_message_t message;
    if (!hand_dap_session_take_response(&message)) {
        return true;
    }
    *work = true;
    hand_dap_worker_kick();

    if (message.epoch != dap.epoch) {
        return true;
    }
    int const index = dap_find_request_slot(message.request_id);
    if (index < 0) {
        // Unknown/duplicate response: never submit a result that cannot be
        // tied to an accepted normal request.
        return true;
    }
    dap_slot_t *slot = &dap.slots[index];
    if (slot->response_ready || (dap.in_busy && dap.in_slot == index)) {
        return true;
    }
#if HAND_DAP_PROFILE_IO
    if (slot->profile_eligible != 0U) {
        slot->profile_io_take_us = hand_dap_profile_now_us();
    }
#endif
    if (message.len == 0U) {
        // Explicit no-response completion releases the normal credit without
        // arming IN. The worker uses this only for the protocol's deliberate
        // no-response form; IO intercepts ordinary TransferAbort earlier.
        dap_release_slot((unsigned)index);
        return true;
    }
    if (message.len > sizeof(slot->response)) {
        slot->response[0] = HAND_DAP_ID_INVALID;
        slot->response_len = 1U;
    } else {
        memcpy(slot->response, message.data, message.len);
        slot->response_len = message.len;
    }
    slot->response_seq = ++dap.next_response_seq;
    if (slot->response_seq == 0U) {
        slot->response_seq = ++dap.next_response_seq;
    }
    slot->response_ready = true;
    return true;
}

bool hand_dap_poll(void) {
    bool work = false;

    hand_core0_guard();
    if (!dap.configured || dap.blocked) {
        return false;
    }

    if (!dap_cancel_endpoints(&work)) {
        return work;
    }

    if (!dap_consume_out_ready(&work)) {
        return work;
    }

    (void)dap_take_worker_response(&work);

    if (dap_start_in()) {
        work = true;
    }
    if (dap_arm_out()) {
        work = true;
    }
    return work;
}

// --- identity strings for DAP_Info -----------------------------------------
// Same USB identity as the descriptors: vendor/product strings and the board
// unique serial. The serial is snapshotted from usb.c during class init; the
// worker only reads this cache and never calls into the USB module.

static uint8_t copy_identity_string(char *str, const char *value) {
    size_t len;

    if (str == NULL) {
        return 0U;
    }
    len = strlen(value);
    if (len > 60U) {
        len = 60U;
    }
    memcpy(str, value, len);
    str[len] = '\0';
    return (uint8_t)(len + 1U);
}

// DAP_Info serial is queried by the worker. Snapshot the USB identity once in
// the class init callback (IO context) so the worker never reaches into USB or
// lazily initializes the board ID while handling a protocol command.
static char dap_serial[64];

static void hand_dap_identity_init(void) {
    (void)copy_identity_string(dap_serial, hand_usb_serial_string());
}

uint8_t hand_dap_get_vendor_string(char *str) {
    return copy_identity_string(str, HAND_USB_MANUFACTURER);
}

uint8_t hand_dap_get_product_string(char *str) {
    return copy_identity_string(str, HAND_USB_PRODUCT);
}

uint8_t hand_dap_get_serial_string(char *str) { return copy_identity_string(str, dap_serial); }

// --- class driver -----------------------------------------------------------

static void dapd_init(void) {
    dap_clear_state();
    hand_dap_dcd_reset_state();
    hand_dap_session_init();
    hand_dap_identity_init();
    dap.epoch = hand_dap_session_epoch();
    // DAP_Setup()/DAP state belong to the worker. It is initialized only by
    // hand_dap_worker_init() after the scheduler starts, never here.
}

static void dapd_reset(uint8_t rhport) {
    (void)rhport;
    // TinyUSB has already closed the endpoints. Start a new session epoch so
    // any in-flight worker result or queued response is discarded, but never
    // call DAP_Setup() here: the worker may still be running an old query.
    // No USB calls are made from reset/unplug context.
    // Deliberately keep the DCD adapter's per-endpoint suppression: the DCD
    // reset clears hw_endpoints but not BUF_STATUS, and a late status for a
    // timed-out endpoint must stay droppable until dapd_open() calls
    // hand_dap_dcd_reset_ep() for the reopened endpoints.
    dap_clear_state();
    dap.epoch = hand_dap_session_new_epoch();
    // Wake the worker so it observes the epoch even when no request is queued.
    // Its next step resets private query state (the PIO backend's
    // PORT_OFF) and drops any stale pending response.
    hand_dap_worker_kick();
}

static uint16_t dapd_open(uint8_t rhport, tusb_desc_interface_t const *itf_desc, uint16_t max_len) {
    tusb_desc_endpoint_t const *ep_out;
    tusb_desc_endpoint_t const *ep_in;
    uint16_t drv_len;

    TU_VERIFY(itf_desc != NULL, 0);
    TU_VERIFY(itf_desc->bInterfaceNumber == HAND_DAP_ITF, 0);
    TU_VERIFY(itf_desc->bInterfaceClass == TUSB_CLASS_VENDOR_SPECIFIC, 0);
    TU_VERIFY(itf_desc->bInterfaceSubClass == 0U, 0);
    TU_VERIFY(itf_desc->bInterfaceProtocol == 0U, 0);
    TU_VERIFY(itf_desc->bNumEndpoints == 2U, 0);

    drv_len = (uint16_t)(sizeof(tusb_desc_interface_t) + 2U * sizeof(tusb_desc_endpoint_t));
    TU_VERIFY(max_len >= drv_len, 0);

    ep_out =
        (tusb_desc_endpoint_t const *)((uint8_t const *)itf_desc + sizeof(tusb_desc_interface_t));
    ep_in = (tusb_desc_endpoint_t const *)((uint8_t const *)ep_out + sizeof(tusb_desc_endpoint_t));

    TU_VERIFY(ep_out->bLength == sizeof(tusb_desc_endpoint_t) &&
                  ep_out->bDescriptorType == TUSB_DESC_ENDPOINT,
              0);
    TU_VERIFY(ep_in->bLength == sizeof(tusb_desc_endpoint_t) &&
                  ep_in->bDescriptorType == TUSB_DESC_ENDPOINT,
              0);
    TU_VERIFY(ep_out->bEndpointAddress == HAND_DAP_EP_OUT, 0);
    TU_VERIFY(ep_in->bEndpointAddress == HAND_DAP_EP_IN, 0);
    TU_VERIFY(ep_out->bmAttributes.xfer == TUSB_XFER_BULK, 0);
    TU_VERIFY(ep_in->bmAttributes.xfer == TUSB_XFER_BULK, 0);
    TU_VERIFY(ep_out->bInterval == 0U && ep_in->bInterval == 0U, 0);
    TU_VERIFY(tu_edpt_packet_size(ep_out) == HAND_DAP_EP_SIZE, 0);
    TU_VERIFY(tu_edpt_packet_size(ep_in) == HAND_DAP_EP_SIZE, 0);

    TU_VERIFY(usbd_edpt_open(rhport, ep_out), 0);
    if (!usbd_edpt_open(rhport, ep_in)) {
        usbd_edpt_close(rhport, HAND_DAP_EP_OUT);
        return 0U;
    }

    dap_clear_state();
    dap.rhport = rhport;
    dap.itf = itf_desc->bInterfaceNumber;
    dap.ep_out = ep_out->bEndpointAddress;
    dap.ep_in = ep_in->bEndpointAddress;
    dap.configured = true;
    // Open is an epoch boundary even if the host skipped a bus reset. Any
    // response queued by the worker for the previous configuration is dead.
    // Wake the worker so it resets private query state and stale pending output
    // without waiting for the first command.
    dap.epoch = hand_dap_session_new_epoch();
    hand_dap_worker_kick();

    // The DCD has already reset both endpoints. Clear any abort left by an
    // earlier timeout before the first arm. Do not arm here: the class open
    // callback runs inside tud_task(), and arming here could let an old
    // completion event that is still in the event queue land on a fresh OUT
    // transfer. hand_dap_poll() arms after the queue has drained.
    hand_dap_dcd_reset_ep(dap.ep_out);
    hand_dap_dcd_reset_ep(dap.ep_in);
    return drv_len;
}

// TinyUSB processes standard endpoint SET_FEATURE/CLEAR_FEATURE HALT itself
// (usbd.c: endpoint recipient branch): it calls usbd_edpt_stall() or
// usbd_edpt_clear_stall() *before* forwarding the SETUP stage to the class
// driver, then owns the status stage and clears the complete callback. We must
// not call those functions again or complete the control transfer here; only
// reconcile the two-slot pipeline with the endpoint reset that just happened.
//
// SET_FEATURE leaves the slot flags untouched; TinyUSB marks the endpoint
// stalled/busy, and a completion already queued still updates its slot.
// CLEAR_FEATURE resets the data toggle and clears TinyUSB's busy bit even when
// the endpoint was not halted, so it always queues a DCD adapter cancel; this
// also catches transfers hidden behind stale software flags.
static void dap_halt_ep(uint8_t ep_addr) {
    // TinyUSB/DCD have already applied STALL. Keep the software slots
    // untouched: an OUT completion queued before this SETUP must still become
    // ingress, and an IN completion must still be allowed to finish.
    (void)ep_addr;
}

static void dap_clear_ep_halt(uint8_t ep_addr) {
    if (ep_addr == dap.ep_out) {
        // CLEAR_FEATURE resets the OUT PID. Cancel even if the slot looks idle:
        // the DCD can still own a deferred/active buffer that software flags
        // cannot see. A completed out_ready record and all normal-credit slots
        // are preserved.
        dap.out_cancel_pending = true;
        dap.out_armed = false;
    } else if (ep_addr == dap.ep_in) {
        // CLEAR_FEATURE resets the IN PID and TinyUSB's busy bit. Retry only
        // the response that was already produced; never manufacture a new
        // request or release its normal credit here. A data transfer that was
        // waiting for its terminating ZLP is replayed from the start after the
        // endpoint reset, never as a bare ZLP.
        dap.in_cancel_pending = true;
        dap.in_busy = false;
        dap.in_slot = DAP_SLOT_NONE;
#if HAND_DAP_PACKET_SIZE > HAND_DAP_EP_SIZE
        dap.in_zlp = false;
        for (unsigned i = 0U; i < DAP_SLOT_COUNT; i++) {
            dap.slots[i].zlp_pending = false;
        }
#endif
    }

    // A CLEAR after an abort timeout is also the retry point. If the hardware
    // still will not acknowledge, hand_dap_poll() re-blocks without touching
    // the rest of the USB device.
    dap.blocked = false;
}

static bool dapd_control_xfer_cb(uint8_t rhport, uint8_t stage,
                                 tusb_control_request_t const *request) {
    (void)rhport;

    // For standard endpoint requests TinyUSB clears the class complete
    // callback after SETUP and sends the status stage itself. If a DATA/ACK
    // stage is ever delivered, accept it without touching the slot again.
    if (stage != CONTROL_STAGE_SETUP) {
        return true;
    }
    if (request == NULL) {
        return false;
    }

    // Validate every routing field before touching endpoint state. TinyUSB has
    // already applied the HALT action for a well-formed standard endpoint
    // request; malformed requests must not additionally change our slot.
    if (request->bmRequestType_bit.type != TUSB_REQ_TYPE_STANDARD ||
        request->bmRequestType_bit.direction != TUSB_DIR_OUT ||
        request->bmRequestType_bit.recipient != TUSB_REQ_RCPT_ENDPOINT ||
        (request->bRequest != TUSB_REQ_SET_FEATURE &&
         request->bRequest != TUSB_REQ_CLEAR_FEATURE) ||
        request->wValue != TUSB_REQ_FEATURE_EDPT_HALT || request->wLength != 0U) {
        return false;
    }
    if (!dap.configured || (request->wIndex != dap.ep_out && request->wIndex != dap.ep_in)) {
        return false;
    }

    if (request->bRequest == TUSB_REQ_SET_FEATURE) {
        dap_halt_ep((uint8_t)request->wIndex);
    } else {
        dap_clear_ep_halt((uint8_t)request->wIndex);
    }
    // hand_dap_poll() runs after tud_task() and will re-arm whichever endpoint
    // CLEAR_FEATURE freed; doing it there keeps USB submission out of this
    // callback and preserves the two-slot request/response ordering.
    return true;
}

#if HAND_DAP_PACKET_SIZE > HAND_DAP_EP_SIZE
// A host that reads the full logical packet needs a short packet (or ZLP) to
// finish its IN transfer when the response length is an exact multiple of the
// USB MPS. An exact 512-byte response is already a complete host read and must
// not get an extra ZLP.
static bool dap_in_needs_zlp(uint16_t len) {
    return len > 0U && len < HAND_DAP_PACKET_SIZE && (len % HAND_DAP_EP_SIZE) == 0U;
}
#endif

static bool dapd_xfer_cb(uint8_t rhport, uint8_t ep_addr, xfer_result_t result,
                         uint32_t xferred_bytes) {
    (void)rhport;

    if (ep_addr == dap.ep_out) {
#if HAND_DAP_PROFILE_IO
        // IO/TinyUSB callback-service entry. This is not a wire-completion
        // timestamp; the event may already have waited in the USB queue.
        uint32_t const profile_out_service_us = hand_dap_profile_now_us();
#endif
        // A completion for a transfer we no longer own (SET/CLEAR already
        // cleared out_armed) is stale: never turn it into a request, even if
        // its event was queued before the abort completed.
        if (!dap.out_armed) {
            return true;
        }
        dap.out_armed = false;
        if (dap.out_ready) {
            // Only one OUT transfer can be outstanding, so this should not
            // happen; keep the earlier completed packet and let the stale
            // completion disappear.
            return true;
        }
        if (result == XFER_RESULT_SUCCESS && xferred_bytes > 0U &&
            xferred_bytes <= sizeof(dap.out_dma[dap.out_armed_dma])) {
            dap.out_ready = true;
            dap.out_ready_dma = dap.out_armed_dma;
            dap.out_ready_len = (uint16_t)xferred_bytes;
#if HAND_DAP_PROFILE_IO
            dap.profile_out_ready_us = profile_out_service_us;
#endif
        }
        // No re-arm here: hand_dap_poll() consumes this ingress record first.
        return true;
    }

    if (ep_addr == dap.ep_in) {
#if HAND_DAP_PROFILE_IO
        // Completion callback service entry; includes USB event queueing and
        // service, not an exact wire-completion instant.
        uint32_t const profile_in_complete_us = hand_dap_profile_now_us();
#endif
        // Same stale-event rule as OUT. SET/CLEAR sets in_busy false before
        // the old completion can arrive; do not let it clear a preserved
        // response or release a new buffer.
        if (!dap.in_busy) {
            return true;
        }
        dap.in_busy = false;
        uint8_t const index = dap.in_slot;
        dap.in_slot = DAP_SLOT_NONE;
#if HAND_DAP_PACKET_SIZE > HAND_DAP_EP_SIZE
        bool const was_zlp = dap.in_zlp;
        dap.in_zlp = false;
#endif
        if (index < DAP_SLOT_COUNT) {
            if (result == XFER_RESULT_SUCCESS) {
                // The response has left the host-facing buffer. This is the
                // only successful release of a normal credit. For a
                // multiple-of-MPS response shorter than 512, hold the slot
                // until the terminating ZLP has also completed.
#if HAND_DAP_PACKET_SIZE > HAND_DAP_EP_SIZE
                dap_slot_t *slot = &dap.slots[index];
                if (!was_zlp && dap_in_needs_zlp(slot->response_len)) {
                    slot->zlp_pending = true;
                    return true;
                }
#endif
#if HAND_DAP_PROFILE_IO
                dap_slot_t const *profile_slot = &dap.slots[index];
                if (profile_slot->profile_eligible != 0U) {
                    hand_dap_profile_io_complete(
                        profile_slot->profile_epoch, profile_slot->profile_window,
                        profile_slot->request_id, profile_slot->response_seq,
                        profile_slot->profile_out_cb_us, profile_slot->profile_post_us,
                        profile_slot->profile_io_take_us, profile_slot->profile_in_submit_us,
                        profile_in_complete_us);
                }
#endif
                dap_release_slot(index);
            }
            // On a transient failure keep response_ready set; the next poll
            // resubmits the same slot. A late completion after CLEAR is
            // rejected above because in_busy was already cleared.
        }
        return true;
    }
    return false;
}

// --- reset class driver with an explicit request check ----------------------
// The SDK callback (pico-sdk pico_usb_reset/usb_reset.c, BSD-3-Clause) only
// checks wIndex. Keep reset on the class/interface path and validate the full
// request shape here so a malformed vendor/class request cannot reach the
// bootrom path. picotool uses bmRequestType=0x21 (class, OUT, interface),
// wIndex=reset interface, wLength=0.

static bool resetd_control_xfer_cb(uint8_t rhport, uint8_t stage,
                                   tusb_control_request_t const *request) {
    if (stage != CONTROL_STAGE_SETUP) {
        return true;
    }
    if (request->bmRequestType_bit.type != TUSB_REQ_TYPE_CLASS ||
        request->bmRequestType_bit.direction != TUSB_DIR_OUT ||
        request->bmRequestType_bit.recipient != TUSB_REQ_RCPT_INTERFACE ||
        request->wIndex != PICO_USB_RESET_MS_OS_20_DESCRIPTOR_ITF || request->wLength != 0U ||
        (request->bRequest != RESET_REQUEST_BOOTSEL && request->bRequest != RESET_REQUEST_FLASH)) {
        return false;
    }
    return usb_reset_interface_control_xfer_cb(rhport, stage, request);
}

#if CFG_TUSB_DEBUG >= 2
#define HAND_DRIVER_NAME(_name) .name = _name,
#else
#define HAND_DRIVER_NAME(_name)
#endif

static usbd_class_driver_t const hand_app_drivers[] = {
    {
        HAND_DRIVER_NAME("DAP").init = dapd_init,
        .reset = dapd_reset,
        .open = dapd_open,
        .control_xfer_cb = dapd_control_xfer_cb,
        .xfer_cb = dapd_xfer_cb,
        .sof = NULL,
    },
    {
        HAND_DRIVER_NAME("RESET").init = usb_reset_interface_init,
        .reset = usb_reset_interface_reset,
        .open = usb_reset_interface_open,
        .control_xfer_cb = resetd_control_xfer_cb,
        .xfer_cb = usb_reset_interface_xfer_cb,
        .sof = NULL,
    },
};

usbd_class_driver_t const *usbd_app_driver_get_cb(uint8_t *driver_count) {
    *driver_count = (uint8_t)(sizeof(hand_app_drivers) / sizeof(hand_app_drivers[0]));
    return hand_app_drivers;
}
