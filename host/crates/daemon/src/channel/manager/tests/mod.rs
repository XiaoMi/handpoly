use crate::test_support::case_local;
use attachments::{
    attachment_dut_is_projected_from_the_current_binding,
    attachment_input_does_not_reconcile_and_preserves_failure_semantics,
    attachment_replay_joins_live_capture_without_a_gap_or_duplicate,
    attachment_replays_offline_and_resumes_when_capture_returns,
    attachments_share_capture_and_detach_independently,
    quiet_attachment_cycles_do_not_accumulate_weak_references,
    slow_attachment_closes_at_the_fixed_queue_bound,
};
use binding::{
    a_flow_control_the_firmware_uart_cannot_carry_binds_defaults_and_fails_the_document_commands,
    a_published_overlay_binds_on_the_next_attempt_and_removal_restores_the_baseline,
    an_overlay_that_contradicts_the_board_fails_as_config_invalid,
    changed_port_recomputes_declared_channels_without_merging,
    control_description_source_bounds_wait_on_real_control_backend,
    control_description_source_keeps_the_wire_kind_before_text,
    declared_external_device_disappears_and_recovers_without_affecting_self,
    description_binds_and_lists_serial_4_beyond_five_channels,
    description_never_answers_fails_as_ambiguous_naming_unknown,
    description_other_failure_fails_as_ambiguous_naming_connection,
    description_unsupported_method_fails_as_ambiguous_naming_upgrade,
    description_waits_within_bound_and_succeeds,
    manager_a_broken_package_at_start_binds_the_defaults,
    manager_a_broken_package_binds_the_defaults_again,
    manager_an_absent_package_binds_the_defaults_again,
    manager_applies_configured_aliases_and_settings, manager_binds_five_channels_into_capturing,
    manager_binds_the_dut_serial_interface,
    manager_board_loss_offlines_all_and_resumes_into_the_same_rings,
    manager_captures_without_any_client, manager_conflicting_board_offlines_and_reports_ambiguity,
    manager_declares_the_bound_channels_for_setup,
    manager_duplicate_interface_offlines_and_reports_ambiguity,
    manager_enumeration_fault_is_a_discovery_failure,
    manager_list_names_the_board_by_model_or_hw_id,
    manager_open_failure_offlines_one_channel_and_retries,
    manager_other_board_missing_device_fails_as_ambiguous_and_keeps_a_releasable,
    manager_partial_bridge_offlines_without_ambiguity, manager_polls_in_the_background,
    manager_read_failure_offlines_one_channel_and_keeps_history,
    manager_replacement_board_starts_fresh_rings, manager_runs_blocking_sources_off_the_runtime,
    manager_setting_change_restarts_only_that_worker,
    manager_two_declared_devices_absent_at_once_offlines_all_their_channels,
    manager_validation_failure_after_binding_offlines_every_unleased_channel,
    manager_without_a_binding_reports_empty_or_ambiguous,
    manager_write_failure_offlines_one_channel_and_recovers,
    manifest_with_undeclared_channel_keeps_model_and_declared_entries,
    swd_only_board_keeps_capturing_across_stray_bridge_changes,
    two_hand_boards_short_circuit_with_zero_describe_requests,
};
use cleanup::{
    connection_cleanup_during_acquisition_rolls_the_group_back,
    connection_cleanup_releases_only_that_owners_leases,
    queued_owner_closures_are_released_without_recovering, shutdown_cleanup_never_reopens_a_port,
};
use commands::{
    list_and_read_resolve_dut_and_channel_aliases, manager_serves_the_channel_service_contract,
    send_applies_configured_line_endings, send_reports_not_found_and_offline_without_io,
};
use download::{
    a_board_without_a_bridge_lends_a_no_uart_download,
    a_competing_board_download_never_double_grants_while_a_close_is_pending,
    a_direct_lent_channel_precedes_an_offline_refusal,
    a_local_document_decides_the_lease_aliases_and_baud,
    a_no_uart_download_owns_the_board_without_lending_a_channel,
    a_refused_carrier_fails_the_download, automatic_lend_borrows_the_target_channel,
    automatic_lend_validates_before_closing_and_waits_for_a_cold_fill,
    board_only_leases_are_cleaned_up_without_reopening_a_uart,
    two_control_only_boards_lend_independently_and_refuse_ambiguity,
};
use lend::{
    a_refused_carrier_fails_the_lease, an_unanswered_close_keeps_the_group_reserved_and_closed,
    board_vanishing_during_the_package_wait,
    lend_accepts_a_bound_offline_channel_without_opening_it,
    lend_closes_every_target_and_commits_the_whole_group,
    lend_conflicts_reject_the_whole_group_including_a_same_owner_retry,
    lend_rejects_invalid_groups_without_side_effects, lend_resolves_aliases_and_canonical_names,
    lend_waits_for_every_close_ack_while_other_clients_progress,
    lent_channels_refuse_send_attach_and_input_without_port_io,
    listing_is_unaffected_by_a_refused_carrier,
    reading_another_channel_is_unaffected_by_a_refused_carrier,
};
use open_settle::{
    a_failed_open_is_not_masked_by_the_wait,
    a_lend_naming_a_lent_channel_does_not_wait_for_another_channels_open,
    a_read_does_not_wait_for_an_open_in_flight,
    a_send_naming_a_lent_channel_pays_the_wait_before_its_check,
    a_send_naming_an_unknown_channel_pays_the_wait_before_its_check,
    a_send_waits_for_the_cold_start_opens_and_then_writes,
    a_steady_state_reconciliation_adds_no_wait,
    an_attach_to_a_lent_channel_does_not_wait_for_another_channels_open,
    an_open_that_never_answers_returns_offline_within_the_bound,
    cold_start_waits_for_the_first_opens_and_lists_capturing,
    release_recovery_does_not_wait_for_opens,
};
use port::{
    a_lent_row_keeps_the_leased_port_across_enumeration_changes,
    a_missing_interface_offline_row_reports_no_port, an_offline_row_with_an_assigned_port_keeps_it,
    control_stream_rows_report_no_port_while_capturing_and_offline,
    usb_carried_rows_report_attributed_port_names_verbatim,
};
use release::{
    a_lease_cycle_keeps_bytes_and_notices_in_channel_order,
    a_replacement_board_ends_the_waiting_attachment,
    an_attachment_accepted_after_release_gets_no_retrospective_notice,
    lease_lifecycle_is_logged_with_an_escaped_holder, notice_only_delivery_is_bounded,
    recovery_announces_resumed_only_when_capture_returns, refusals_are_queued_once_per_pause,
    release_ends_the_lease_and_resumes_into_the_same_ring,
    release_rejects_foreign_and_unknown_tokens_without_side_effects,
    release_starts_recovery_without_waiting_for_opened,
    release_through_a_configuration_failure_still_ends_the_lease,
    repeated_release_replays_its_result_without_ending_a_newer_lease,
    shutdown_cleanup_announces_no_recovery,
};
use replacement::{
    a_different_board_cannot_replace_a_leased_lifecycle,
    a_different_board_during_acquisition_is_deferred,
    configuration_changes_are_deferred_until_release,
    lent_channels_stay_lent_and_releasable_during_a_conflict,
    lent_channels_stay_lent_through_a_board_vanish_and_return,
    mid_acquisition_remap_keeps_the_reported_ports,
    release_and_cleanup_bypass_an_enumeration_failure,
    replacement_after_a_failed_acquisition_starts_fresh,
};
use stream::{
    a_control_channel_binds_and_captures_its_frames,
    a_control_uart_refuses_flow_control_the_firmware_cannot_carry,
    a_dropped_session_offlines_only_the_control_channels, a_lease_cannot_take_a_control_channel,
    a_refused_open_offlines_only_that_channel,
    a_repl_channel_binds_at_the_defaults_without_a_configure,
    a_send_during_an_exchange_is_lent_naming_the_exchange,
    an_exchange_refuses_input_once_and_never_leases, send_reports_the_boards_accepted_count,
};

mod attachments;

mod binding;

mod cleanup;

mod commands;

mod download;

mod harness;

mod lend;

mod open_settle;

mod port;

mod release;

mod replacement;

mod stream;

mod throughput;

/// Binding opens every channel and capture is daemon-owned: bytes land in the
/// ring with no client attached. The board's own serial interface binds as
/// the last slot under the same rules.
#[tokio::test]
async fn manager_binds_five_channels_and_captures() {
    case_local(
        "one complete board binds five channels",
        manager_binds_five_channels_into_capturing(),
    )
    .await;
    case_local(
        "capture without any client",
        manager_captures_without_any_client(),
    )
    .await;
    case_local(
        "the board's own serial interface",
        manager_binds_the_dut_serial_interface(),
    )
    .await;
}

/// A per-channel failure takes only its own channel offline and recovers.
#[tokio::test]
async fn manager_reports_one_channel_failures() {
    case_local(
        "an open failure",
        manager_open_failure_offlines_one_channel_and_retries(),
    )
    .await;
    case_local(
        "a read failure keeps the history",
        manager_read_failure_offlines_one_channel_and_keeps_history(),
    )
    .await;
    case_local(
        "a write failure recovers",
        manager_write_failure_offlines_one_channel_and_recovers(),
    )
    .await;
}

/// A board that disappears, a partial bridge and replacement hardware are
/// lifecycle states, not ambiguity.
#[tokio::test]
async fn manager_survives_a_board_loss_and_replacement() {
    case_local(
        "a board loss keeps the binding and resumes the same rings",
        manager_board_loss_offlines_all_and_resumes_into_the_same_rings(),
    )
    .await;
    case_local(
        "a partial bridge is an offline interval",
        manager_partial_bridge_offlines_without_ambiguity(),
    )
    .await;
    case_local(
        "replacement hardware starts fresh rings",
        manager_replacement_board_starts_fresh_rings(),
    )
    .await;
}

/// Ambiguity and discovery faults: what cannot be bound, and what a command
/// reports until it clears.
#[tokio::test]
async fn manager_reports_an_ambiguous_board() {
    case_local(
        "a conflicting board",
        manager_conflicting_board_offlines_and_reports_ambiguity(),
    )
    .await;
    case_local(
        "a duplicated interface",
        manager_duplicate_interface_offlines_and_reports_ambiguity(),
    )
    .await;
    case_local(
        "no binding reports empty or ambiguous",
        manager_without_a_binding_reports_empty_or_ambiguous(),
    )
    .await;
    case_local(
        "an enumeration fault is a discovery failure",
        manager_enumeration_fault_is_a_discovery_failure(),
    )
    .await;
}

/// A package that turns broken or absent re-binds the defaults, and a list
/// names the board by its model or `hw_id`; a setting change restarts only
/// its worker.
#[tokio::test]
async fn manager_keeps_the_last_settings_through_a_configuration_failure() {
    case_local(
        "a broken package binds the defaults again",
        manager_a_broken_package_binds_the_defaults_again(),
    )
    .await;
    case_local(
        "an absent package binds the defaults again",
        manager_an_absent_package_binds_the_defaults_again(),
    )
    .await;
    case_local(
        "a broken package at start binds the defaults",
        manager_a_broken_package_at_start_binds_the_defaults(),
    )
    .await;
    case_local(
        "a list names the board by model or hw_id",
        manager_list_names_the_board_by_model_or_hw_id(),
    )
    .await;
    case_local(
        "a setting change restarts only its worker",
        manager_setting_change_restarts_only_that_worker(),
    )
    .await;
}

/// The background reconciler polls on its own.
#[tokio::test]
async fn manager_polls_the_background_on_its_own() {
    case_local("background polling", manager_polls_in_the_background()).await;
}

/// What waits for a cold start and what does not: one bound per command, and a
/// steady state that pays no latency.
#[tokio::test]
async fn manager_waits_for_the_cold_start_opens() {
    case_local(
        "a cold start waits for the first opens",
        cold_start_waits_for_the_first_opens_and_lists_capturing(),
    )
    .await;
    case_local(
        "an open that never answers costs one bound",
        an_open_that_never_answers_returns_offline_within_the_bound(),
    )
    .await;
    case_local(
        "a failed open is not masked by the wait",
        a_failed_open_is_not_masked_by_the_wait(),
    )
    .await;
    case_local(
        "a steady state adds no wait",
        a_steady_state_reconciliation_adds_no_wait(),
    )
    .await;
    case_local(
        "a release answers its lease, not the recovery opens",
        release_recovery_does_not_wait_for_opens(),
    )
    .await;
    case_local(
        "a read does not wait for an open in flight",
        a_read_does_not_wait_for_an_open_in_flight(),
    )
    .await;
}

/// `send` pays the cold-start wait before its own checks, so a lent or unknown
/// target is still refused after the wait.
#[tokio::test]
async fn manager_send_waits_before_its_own_checks() {
    case_local(
        "a send waits and then writes",
        a_send_waits_for_the_cold_start_opens_and_then_writes(),
    )
    .await;
    case_local(
        "a send naming a lent channel pays the wait first",
        a_send_naming_a_lent_channel_pays_the_wait_before_its_check(),
    )
    .await;
    case_local(
        "a send naming an unknown channel pays the wait first",
        a_send_naming_an_unknown_channel_pays_the_wait_before_its_check(),
    )
    .await;
}

/// Attach and lend do not wait for another channel's open in flight.
#[tokio::test]
async fn manager_attach_and_lend_do_not_wait_for_another_open() {
    case_local(
        "an attach to a lent channel",
        an_attach_to_a_lent_channel_does_not_wait_for_another_channels_open(),
    )
    .await;
    case_local(
        "a lend naming a lent channel",
        a_lend_naming_a_lent_channel_does_not_wait_for_another_channels_open(),
    )
    .await;
}

/// Configured aliases and line settings apply to the bound board.
#[tokio::test]
async fn manager_applies_the_configured_bindings() {
    case_local(
        "configured aliases and settings",
        manager_applies_configured_aliases_and_settings(),
    )
    .await;
}

/// A blocking configuration loader does not block the Tokio runtime.
#[tokio::test]
async fn manager_keeps_a_blocked_source_off_the_runtime() {
    case_local(
        "a blocked loader stays off the runtime",
        manager_runs_blocking_sources_off_the_runtime(),
    )
    .await;
}

/// Attachments: replay meets live capture without a gap or duplicate, cursors
/// are independent, the queue bound is fixed, and a quiet channel accumulates
/// nothing.
#[tokio::test]
async fn attachments_replay_and_detach_independently() {
    case_local(
        "replay joins live capture exactly",
        attachment_replay_joins_live_capture_without_a_gap_or_duplicate(),
    )
    .await;
    case_local(
        "attachments detach independently",
        attachments_share_capture_and_detach_independently(),
    )
    .await;
    case_local(
        "an offline channel replays and resumes",
        attachment_replays_offline_and_resumes_when_capture_returns(),
    )
    .await;
    case_local(
        "a slow attachment closes at the queue bound",
        slow_attachment_closes_at_the_fixed_queue_bound(),
    )
    .await;
    case_local(
        "quiet cycles do not accumulate",
        quiet_attachment_cycles_do_not_accumulate_weak_references(),
    )
    .await;
}

/// `list`, `read`, `send` and the service contract resolve the same snapshot.
#[tokio::test]
async fn manager_resolves_aliases_for_list_read_and_send() {
    case_local(
        "list and read resolve the aliases",
        list_and_read_resolve_dut_and_channel_aliases(),
    )
    .await;
    case_local(
        "send applies the configured line endings",
        send_applies_configured_line_endings(),
    )
    .await;
    case_local(
        "send reports not-found and offline without io",
        send_reports_not_found_and_offline_without_io(),
    )
    .await;
    case_local(
        "the channel service contract",
        manager_serves_the_channel_service_contract(),
    )
    .await;
}

/// Attachment input writes the current binding without a full reconcile, and a
/// live rename follows the binding rather than the identity.
#[tokio::test]
async fn attachment_input_writes_without_reconciling() {
    case_local(
        "input does not reconcile",
        attachment_input_does_not_reconcile_and_preserves_failure_semantics(),
    )
    .await;
    case_local(
        "the DUT is projected from the current binding",
        attachment_dut_is_projected_from_the_current_binding(),
    )
    .await;
}

/// Automatic download mode borrows exactly the selected target's channel, the
/// board is owned when the target needs no UART, and both validate before closing.
#[tokio::test]
async fn automatic_downloads_lend_the_target_channel_or_the_board() {
    case_local(
        "the target's declared channel",
        automatic_lend_borrows_the_target_channel(),
    )
    .await;
    case_local(
        "a no-UART target owns the board",
        a_no_uart_download_owns_the_board_without_lending_a_channel(),
    )
    .await;
    case_local(
        "validation precedes every close",
        automatic_lend_validates_before_closing_and_waits_for_a_cold_fill(),
    )
    .await;
    case_local(
        "a refused carrier fails the download",
        a_refused_carrier_fails_the_download(),
    )
    .await;
}

/// A local document decides a lease's aliases, baud rate and image base without
/// changing the ordinary commands' cached aliases.
#[tokio::test]
async fn a_local_document_only_decides_the_lease() {
    case_local(
        "the local document's alias and baud",
        a_local_document_decides_the_lease_aliases_and_baud(),
    )
    .await;
}

/// A lent channel outranks an offline one, and a board without a bridge is still
/// selected by its enumerated `hw_id` alone.
#[tokio::test]
async fn automatic_download_conflicts_precede_offline_refusals() {
    case_local(
        "a lent channel is not an offline one",
        a_direct_lent_channel_precedes_an_offline_refusal(),
    )
    .await;
}

/// A control-port board with no CH344 bridge lends a no-UART automatic download,
/// selection is the enumerated `hw_id` alone, and two boards lend independently.
#[tokio::test]
async fn board_selection_needs_no_bridge_and_never_a_model() {
    case_local(
        "a board without a bridge lends a no-UART download",
        a_board_without_a_bridge_lends_a_no_uart_download(),
    )
    .await;
    case_local(
        "two control-only boards lend independently",
        two_control_only_boards_lend_independently_and_refuse_ambiguity(),
    )
    .await;
}

/// Board-only leases are released and cleaned up without reopening a UART, and a
/// competing board download never double-grants while a UART close is pending.
#[tokio::test]
async fn board_only_leases_clean_up_without_a_uart_recovery() {
    case_local(
        "board-only cleanup reopens nothing",
        board_only_leases_are_cleaned_up_without_reopening_a_uart(),
    )
    .await;
    case_local(
        "a competing board download during a pending close",
        a_competing_board_download_never_double_grants_while_a_close_is_pending(),
    )
    .await;
}

/// A lend closes every target and commits the whole group, or nothing.
#[tokio::test]
async fn lend_closes_every_target_and_commits_the_group() {
    case_local(
        "every target closes and the group commits",
        lend_closes_every_target_and_commits_the_whole_group(),
    )
    .await;
}

/// Aliases and canonical names resolve from the same snapshot.
#[tokio::test]
async fn lend_resolves_both_name_forms() {
    case_local(
        "aliases and canonical names",
        lend_resolves_aliases_and_canonical_names(),
    )
    .await;
}

/// A request that cannot be served leaves the daemon untouched, while a bound
/// but offline channel is eligible and lending opens nothing.
#[tokio::test]
async fn lend_refuses_what_it_cannot_serve() {
    case_local(
        "a refused carrier fails the lease",
        a_refused_carrier_fails_the_lease(),
    )
    .await;
    case_local(
        "listing is unaffected by a refused carrier",
        listing_is_unaffected_by_a_refused_carrier(),
    )
    .await;
    case_local(
        "reading another channel is unaffected by a refused carrier",
        reading_another_channel_is_unaffected_by_a_refused_carrier(),
    )
    .await;
    case_local(
        "an invalid group leaves no trace",
        lend_rejects_invalid_groups_without_side_effects(),
    )
    .await;
    case_local(
        "a conflict rejects the whole group",
        lend_conflicts_reject_the_whole_group_including_a_same_owner_retry(),
    )
    .await;
    case_local(
        "a bound offline channel is eligible",
        lend_accepts_a_bound_offline_channel_without_opening_it(),
    )
    .await;
}

/// A lend commits only when every close has answered.
#[tokio::test]
async fn lend_waits_for_every_close_ack() {
    case_local(
        "every close ack is awaited",
        lend_waits_for_every_close_ack_while_other_clients_progress(),
    )
    .await;
    case_local(
        "an unanswered close keeps the group reserved",
        an_unanswered_close_keeps_the_group_reserved_and_closed(),
    )
    .await;
}

/// A lend refuses a board that stops enumerating while waiting for its package.
#[tokio::test]
async fn lend_refuses_a_board_that_vanishes_while_waiting_for_its_package() {
    case_local(
        "a board that vanishes during the package wait",
        board_vanishing_during_the_package_wait(),
    )
    .await;
}

/// A lent channel refuses send, attach and input without touching the port.
#[tokio::test]
async fn lent_channels_refuse_commands() {
    case_local(
        "lent channels refuse commands",
        lent_channels_refuse_send_attach_and_input_without_port_io(),
    )
    .await;
}

/// Lifecycle notices follow the channel's own order, never anticipate a
/// recovery, and stay bounded even when they carry no bytes.
#[tokio::test]
async fn lease_notices_are_ordered_and_bounded() {
    case_local(
        "a full lease cycle",
        a_lease_cycle_keeps_bytes_and_notices_in_channel_order(),
    )
    .await;
    case_local(
        "a failed recovery retried",
        recovery_announces_resumed_only_when_capture_returns(),
    )
    .await;
    case_local(
        "a late attachment",
        an_attachment_accepted_after_release_gets_no_retrospective_notice(),
    )
    .await;
    case_local(
        "a replacement board",
        a_replacement_board_ends_the_waiting_attachment(),
    )
    .await;
    case_local("notice-only overflow", notice_only_delivery_is_bounded()).await;
    case_local(
        "one refusal per pause",
        refusals_are_queued_once_per_pause(),
    )
    .await;
}

/// Release ends the lease and resumes into the same ring, starts recovery
/// without waiting, replays its own result, and refuses foreign or unknown
/// tokens.
#[tokio::test]
async fn release_ends_the_lease_and_resumes_capture() {
    case_local(
        "release resumes into the same ring",
        release_ends_the_lease_and_resumes_into_the_same_ring(),
    )
    .await;
    case_local(
        "recovery does not wait for opened",
        release_starts_recovery_without_waiting_for_opened(),
    )
    .await;
    case_local(
        "a repeated release replays its result",
        repeated_release_replays_its_result_without_ending_a_newer_lease(),
    )
    .await;
    case_local(
        "shutdown cleanup is not recovery",
        shutdown_cleanup_announces_no_recovery(),
    )
    .await;
    case_local(
        "foreign and unknown tokens are refused",
        release_rejects_foreign_and_unknown_tokens_without_side_effects(),
    )
    .await;
}

/// Connection cleanup releases exactly its own owner's leases, rolls an
/// acquisition back, and never reopens a port.
#[tokio::test]
async fn connection_cleanup_releases_its_owners_leases() {
    case_local(
        "only that owner's leases",
        connection_cleanup_releases_only_that_owners_leases(),
    )
    .await;
    case_local(
        "an acquisition is rolled back",
        connection_cleanup_during_acquisition_rolls_the_group_back(),
    )
    .await;
    case_local(
        "queued owner closures are released without recovering",
        queued_owner_closures_are_released_without_recovering(),
    )
    .await;
    case_local(
        "shutdown cleanup never reopens a port",
        shutdown_cleanup_never_reopens_a_port(),
    )
    .await;
}

/// The lease lifecycle is logged with an escaped holder.
#[tokio::test]
async fn lease_lifecycle_is_logged() {
    case_local(
        "the log names the holder and the ending",
        lease_lifecycle_is_logged_with_an_escaped_holder(),
    )
    .await;
}

/// A configuration failure never traps a lease and never reopens its port.
#[tokio::test]
async fn release_still_ends_the_lease_through_a_configuration_failure() {
    case_local(
        "release still ends the lease",
        release_through_a_configuration_failure_still_ends_the_lease(),
    )
    .await;
}

/// A leased lifecycle stays leased through a board vanish, a conflict or an
/// enumeration failure, and is still releasable.
#[tokio::test]
async fn lent_channels_stay_lent_through_a_vanish_or_conflict() {
    case_local(
        "a board vanish and return",
        lent_channels_stay_lent_through_a_board_vanish_and_return(),
    )
    .await;
    case_local(
        "a conflict",
        lent_channels_stay_lent_and_releasable_during_a_conflict(),
    )
    .await;
    case_local(
        "an enumeration failure",
        release_and_cleanup_bypass_an_enumeration_failure(),
    )
    .await;
}

/// Configuration changes are deferred until release.
#[tokio::test]
async fn configuration_changes_wait_for_the_release() {
    case_local(
        "deferred until release",
        configuration_changes_are_deferred_until_release(),
    )
    .await;
}

/// A different board is deferred while a lease is held, and a failed
/// acquisition starts the new lifecycle fresh.
#[tokio::test]
async fn a_different_board_is_deferred_until_release() {
    case_local(
        "a different board cannot replace a leased lifecycle",
        a_different_board_cannot_replace_a_leased_lifecycle(),
    )
    .await;
    case_local(
        "a different board during acquisition is deferred",
        a_different_board_during_acquisition_is_deferred(),
    )
    .await;
    case_local(
        "a mid-acquisition remap keeps the reported ports",
        mid_acquisition_remap_keeps_the_reported_ports(),
    )
    .await;
    case_local(
        "a replacement after a failed acquisition starts fresh",
        replacement_after_a_failed_acquisition_starts_fresh(),
    )
    .await;
}

/// Description wait bounds, error refusals, multi-board short-circuit, and
/// per-attempt recomputation.
#[tokio::test]
async fn description_binding_rules() {
    case_local(
        "command waits within bound and succeeds once description arrives",
        description_waits_within_bound_and_succeeds(),
    )
    .await;
    case_local(
        "real Control DescriptionSource waits within its bound and times out a stalling backend",
        control_description_source_bounds_wait_on_real_control_backend(),
    )
    .await;
    case_local(
        "real Control DescriptionSource keeps the wire error kind before text",
        control_description_source_keeps_the_wire_kind_before_text(),
    )
    .await;
    case_local(
        "a board that never answers fails as ambiguous naming the connection",
        description_never_answers_fails_as_ambiguous_naming_unknown(),
    )
    .await;
    case_local(
        "unsupported-method fails as ambiguous naming the firmware upgrade",
        description_unsupported_method_fails_as_ambiguous_naming_upgrade(),
    )
    .await;
    case_local(
        "another failure or non-description answer fails as ambiguous naming the connection",
        description_other_failure_fails_as_ambiguous_naming_connection(),
    )
    .await;
    case_local(
        "two HAND boards short-circuit with zero describe requests",
        two_hand_boards_short_circuit_with_zero_describe_requests(),
    )
    .await;
    case_local(
        "changed port recomputes declared channels without merging",
        changed_port_recomputes_declared_channels_without_merging(),
    )
    .await;
    case_local(
        "post-binding validation failure offlines every unleased channel",
        manager_validation_failure_after_binding_offlines_every_unleased_channel(),
    )
    .await;
    case_local(
        "another board with a missing declared device reports ambiguity and keeps board A releasable",
        manager_other_board_missing_device_fails_as_ambiguous_and_keeps_a_releasable(),
    )
    .await;
    case_local(
        "two absent declared devices at once offline all their channels without ambiguity",
        manager_two_declared_devices_absent_at_once_offlines_all_their_channels(),
    )
    .await;
    case_local(
        "a manifest with an undeclared channel keeps model and declared channel entries",
        manifest_with_undeclared_channel_keeps_model_and_declared_entries(),
    )
    .await;
    case_local(
        "a board declaring serial:4 binds and lists serial:4",
        description_binds_and_lists_serial_4_beyond_five_channels(),
    )
    .await;
    case_local(
        "declared external device disappears and recovers without affecting swd:0",
        declared_external_device_disappears_and_recovers_without_affecting_self(),
    )
    .await;
    case_local(
        "swd-only board keeps capturing across stray bridge changes",
        swd_only_board_keeps_capturing_across_stray_bridge_changes(),
    )
    .await;
}

/// The control-endpoint channel: binding, capture, send and the session's end.
#[tokio::test]
async fn control_endpoints_carry_their_channel_on_the_session() {
    case_local(
        "a control channel binds, captures and reads its frames",
        a_control_channel_binds_and_captures_its_frames(),
    )
    .await;
    case_local(
        "send reports the board's accepted count",
        send_reports_the_boards_accepted_count(),
    )
    .await;
    case_local(
        "a dropped session offlines only the control channels",
        a_dropped_session_offlines_only_the_control_channels(),
    )
    .await;
    case_local(
        "a refused open offlines only that channel",
        a_refused_open_offlines_only_that_channel(),
    )
    .await;
    case_local(
        "a repl channel binds at the defaults without a configure",
        a_repl_channel_binds_at_the_defaults_without_a_configure(),
    )
    .await;
    case_local(
        "a send during an exchange is lent naming the exchange",
        a_send_during_an_exchange_is_lent_naming_the_exchange(),
    )
    .await;
    case_local(
        "an exchange refuses input once and never leases",
        an_exchange_refuses_input_once_and_never_leases(),
    )
    .await;
    case_local(
        "a lease cannot take a control channel",
        a_lease_cannot_take_a_control_channel(),
    )
    .await;
    case_local(
        "a control uart refuses flow control the firmware cannot carry",
        a_control_uart_refuses_flow_control_the_firmware_cannot_carry(),
    )
    .await;
}

/// Each listed row's `port` is the OS serial port name its slot holds: verbatim
/// attributed names, `None` for control-stream rows and missing interfaces,
/// and stable for a lent row across enumeration changes.
#[tokio::test]
async fn channel_list_reports_the_os_port_of_each_row() {
    case_local(
        "USB-carried rows report attributed names verbatim",
        usb_carried_rows_report_attributed_port_names_verbatim(),
    )
    .await;
    case_local(
        "control-stream rows report no port in any state",
        control_stream_rows_report_no_port_while_capturing_and_offline(),
    )
    .await;
    case_local(
        "a lent row keeps its leased port",
        a_lent_row_keeps_the_leased_port_across_enumeration_changes(),
    )
    .await;
    case_local(
        "an offline row with an assigned port keeps it",
        an_offline_row_with_an_assigned_port_keeps_it(),
    )
    .await;
    case_local(
        "an offline row with a missing interface has no port",
        a_missing_interface_offline_row_reports_no_port(),
    )
    .await;
}

/// The published `carriers` member overlays the board's baseline for every
/// binding attempt: a publish re-binds on the next attempt, removal restores
/// the baseline, and an entry that contradicts the board fails as
/// `config-invalid` naming the document.
#[tokio::test]
async fn manager_applies_the_published_overlay() {
    case_local(
        "a published overlay re-binds and removal restores the baseline",
        a_published_overlay_binds_on_the_next_attempt_and_removal_restores_the_baseline(),
    )
    .await;
    case_local(
        "an overlay that contradicts the board fails as config-invalid",
        an_overlay_that_contradicts_the_board_fails_as_config_invalid(),
    )
    .await;
    case_local(
        "a flow control the firmware uart cannot carry binds defaults and fails the document commands",
        a_flow_control_the_firmware_uart_cannot_carry_binds_defaults_and_fails_the_document_commands(),
    )
    .await;
    case_local(
        "the bound board declares its channels for the setup judgment",
        manager_declares_the_bound_channels_for_setup(),
    )
    .await;
}
