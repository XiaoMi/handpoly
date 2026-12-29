mod call;
#[path = "../common/mod.rs"]
mod common;
mod device_read;
mod device_status;
mod fixtures;
mod provision;
mod session;
mod warm;

use crate::common::case_local;

use crate::call::{
    device_call_a_digest_hit_resets_nothing,
    device_call_a_lost_reset_drops_the_handle_and_keeps_the_session,
    device_call_a_raised_call_keeps_the_digest,
    device_call_answers_a_local_fault_as_config_invalid,
    device_call_answers_a_raised_script_as_config_invalid,
    device_call_answers_a_settings_conflict_as_config_invalid,
    device_call_answers_an_absent_package_with_the_provisioning_hint,
    device_call_answers_an_invalid_package_as_config_invalid,
    device_call_decodes_its_output_lossily, device_call_delivers_a_changed_script_again,
    device_call_delivers_once_and_stop_frees_the_repl, device_call_executes_the_board_copy,
    device_call_executes_the_local_script_and_answers_its_facts,
    device_call_redelivers_after_a_dropped_handle, device_call_redelivers_after_a_raised_delivery,
    device_call_refuses_a_request_carrying_hw_id,
    device_call_refuses_an_empty_bench_without_a_selector,
    device_call_refuses_non_scalar_args_before_any_turn,
    device_call_refuses_two_boards_without_a_selector,
    device_call_rejects_a_board_that_does_not_enumerate,
    device_call_renders_the_positional_arguments, device_call_reports_a_refused_repl_stream,
    device_call_reports_a_truncated_capture, device_call_reports_a_type_error_and_keeps_the_digest,
    device_call_reports_an_expired_budget_as_channel_client_too_slow,
    device_call_reports_an_unopenable_repl_session, device_call_resets_the_vm_for_its_delivery,
    device_call_resolves_the_requests_own_document, device_call_says_when_the_traceback_was_cut,
    device_call_selects_the_board_by_its_hw_id,
    device_call_takes_the_only_board_without_a_selector,
    device_call_treats_board_and_local_bytes_as_one_script,
    device_call_waits_for_the_boards_queue_and_not_for_another_board,
    device_call_waits_for_the_enumerations_fill,
};

use crate::device_read::{
    a_disconnected_client_abandons_its_queued_work,
    a_failed_abandoned_provision_leaves_no_session_behind,
    a_started_provision_finishes_after_its_client_disconnects,
    device_provision_forgets_a_session_when_the_board_disappears,
    device_read_answers_the_published_file, device_read_rejects_a_board_with_no_control_port,
    device_read_rejects_a_path_the_link_refuses,
    device_read_reports_a_transport_failure_as_channel_offline,
    device_read_reports_an_open_failure_as_channel_offline,
    device_read_reports_another_board_kind_as_channel_offline,
    device_read_reports_nothing_published_as_config_invalid,
    device_read_waits_for_the_boards_queue_and_not_for_another_board,
    device_read_waits_for_the_same_boards_provision,
    device_status_forgets_a_session_when_the_board_disappears,
};

use crate::device_status::{
    device_status_answers_a_bench_failure_with_its_kind,
    device_status_answers_one_live_reading_per_board,
    device_status_does_not_wait_for_another_boards_provision,
    device_status_opens_the_newly_enumerated_port_after_a_replug,
    device_status_rejects_a_selector_that_names_nothing,
    device_status_reports_an_unreachable_board_and_reopens_next_time,
    device_status_reuses_the_session_and_pings_each_time, device_status_selects_one_board_by_hw_id,
};

use crate::provision::{
    device_provision_judges_entries_against_the_live_declarations,
    device_provision_publishes_and_confirms_in_one_turn,
    device_provision_rejects_a_malformed_payload, device_provision_reports_a_failed_read_back,
    device_provision_reports_a_missing_port, device_provision_reports_a_read_back_mismatch,
    device_provision_reports_a_refused_put, device_provision_reports_an_open_failure,
    device_provision_serializes_with_status_for_the_same_board,
};

use crate::session::{
    daemon_stop_closes_every_session, daemon_stop_gives_an_unfinished_request_no_success,
    pipelined_requests_behind_a_provision_are_all_answered,
};

use crate::warm::{
    a_call_behind_a_slow_warm_up_keeps_its_budget, a_closed_source_refuses_the_next_step,
    a_control_only_board_is_warmed_at_its_enumeration,
    a_failed_enumeration_is_acknowledged_with_no_warm_up, a_failed_sweep_changes_no_request_answer,
    a_gated_fill_withholds_the_acknowledgement, a_provisions_answer_does_not_wait_for_its_warm_up,
    a_queued_delivery_does_not_hold_the_acknowledgement,
    a_step_after_the_daemon_stopped_is_refused, a_step_fixture_still_warms_on_request,
    a_sweep_after_a_call_leaves_the_digest_alone,
    a_sweep_forgets_an_absent_board_and_warms_the_returning_one,
    a_sweep_warms_the_board_before_the_first_call, a_warm_delivery_output_is_discarded,
    a_warm_up_resets_the_vm_and_the_call_behind_it_does_not,
    a_warm_up_that_raises_leaves_the_next_call_to_report_it,
    a_warm_up_with_no_board_package_leaves_the_call_to_report_it,
    a_warm_ups_failed_control_read_leaves_the_session_for_the_next_request,
    a_warmed_board_delivers_a_different_local_script,
    device_list_warms_nothing_while_a_status_does, device_provision_warms_the_bytes_it_compared,
    device_read_warms_nothing, only_requested_steps_sweep,
    shutdown_does_not_acknowledge_an_unfinished_scan, shutdown_releases_an_idle_step_driver,
    the_provision_answer_does_not_wait_for_the_warm_up,
};

/// `device.status` answers one live reading per board, and selection by the
/// enumerated `hw_id`.
#[tokio::test]
async fn device_status_answers_and_selects_boards() {
    case_local(
        "one live reading per board",
        device_status_answers_one_live_reading_per_board(),
    )
    .await;
    case_local(
        "selection by hw_id",
        device_status_selects_one_board_by_hw_id(),
    )
    .await;
}

/// A selector that names nothing, and a session reused across two pings.
#[tokio::test]
async fn device_status_refuses_an_unmatched_selector_and_reuses_its_session() {
    case_local(
        "a selector that names nothing",
        device_status_rejects_a_selector_that_names_nothing(),
    )
    .await;
    case_local(
        "the session is reused",
        device_status_reuses_the_session_and_pings_each_time(),
    )
    .await;
}

/// An unreachable board is reported and reopened next time, and a replug opens the
/// newly enumerated port.
#[tokio::test]
async fn device_status_recovers_an_unreachable_or_replugged_board() {
    case_local(
        "an unreachable board",
        device_status_reports_an_unreachable_board_and_reopens_next_time(),
    )
    .await;
    case_local(
        "a replug",
        device_status_opens_the_newly_enumerated_port_after_a_replug(),
    )
    .await;
}

/// A bench failure answers with its own kind, and a status does not wait for another
/// board's provision.
#[tokio::test]
async fn device_status_reports_a_failure_without_waiting_for_another_board() {
    case_local(
        "a bench failure",
        device_status_answers_a_bench_failure_with_its_kind(),
    )
    .await;
    case_local(
        "another board's provision",
        device_status_does_not_wait_for_another_boards_provision(),
    )
    .await;
}

/// Provisioning publishes and confirms in one turn.
#[tokio::test]
async fn device_provision_publishes_and_confirms() {
    case_local(
        "publish and confirm in one turn",
        device_provision_publishes_and_confirms_in_one_turn(),
    )
    .await;
    case_local(
        "the setup-time entry judgment",
        device_provision_judges_entries_against_the_live_declarations(),
    )
    .await;
}

/// The three ways a provision cannot get its bytes onto the board.
#[tokio::test]
async fn device_provision_reports_a_missing_port_open_or_put_failure() {
    case_local("a missing port", device_provision_reports_a_missing_port()).await;
    case_local(
        "an open failure",
        device_provision_reports_an_open_failure(),
    )
    .await;
    case_local("a refused put", device_provision_reports_a_refused_put()).await;
}

/// A read-back that fails is reported as such.
#[tokio::test]
async fn provision_reports_a_failed_read_back() {
    case_local(
        "a failed read back",
        device_provision_reports_a_failed_read_back(),
    )
    .await;
}

/// A read-back that disagrees is reported as a mismatch.
#[tokio::test]
async fn provision_reports_a_read_back_mismatch() {
    case_local(
        "a read-back mismatch",
        device_provision_reports_a_read_back_mismatch(),
    )
    .await;
}

/// A malformed payload is refused, and provisioning serializes with status for the
/// same board.
#[tokio::test]
async fn device_provision_refuses_a_payload_and_serializes_with_status() {
    case_local(
        "a malformed payload",
        device_provision_rejects_a_malformed_payload(),
    )
    .await;
    case_local(
        "serialized with status",
        device_provision_serializes_with_status_for_the_same_board(),
    )
    .await;
}

/// A status, a provision and an abandoned provision all forget the session of a
/// board that disappeared.
#[tokio::test]
async fn a_vanished_board_forgets_its_session() {
    case_local(
        "a status",
        device_status_forgets_a_session_when_the_board_disappears(),
    )
    .await;
    case_local(
        "a provision",
        device_provision_forgets_a_session_when_the_board_disappears(),
    )
    .await;
    case_local(
        "an abandoned provision",
        a_failed_abandoned_provision_leaves_no_session_behind(),
    )
    .await;
}

/// `daemon.stop` gives an unfinished request no success.
#[tokio::test]
async fn stop_gives_an_unfinished_request_no_success() {
    case_local(
        "an unfinished request",
        daemon_stop_gives_an_unfinished_request_no_success(),
    )
    .await;
}

/// A read answers the published file.
#[tokio::test]
async fn read_answers_the_published_file() {
    case_local(
        "the published file",
        device_read_answers_the_published_file(),
    )
    .await;
}

/// The two expected read failures: nothing published, and another board kind.
#[tokio::test]
async fn device_read_reports_what_was_not_published() {
    case_local(
        "nothing published",
        device_read_reports_nothing_published_as_config_invalid(),
    )
    .await;
    case_local(
        "another board kind",
        device_read_reports_another_board_kind_as_channel_offline(),
    )
    .await;
}

/// A transport failure and an open failure are both `channel-offline`.
#[tokio::test]
async fn device_read_reports_transport_failures_as_channel_offline() {
    case_local(
        "a transport failure",
        device_read_reports_a_transport_failure_as_channel_offline(),
    )
    .await;
    case_local(
        "an open failure",
        device_read_reports_an_open_failure_as_channel_offline(),
    )
    .await;
}

/// A board with no control port, and a path the link refuses.
#[tokio::test]
async fn device_read_refuses_a_board_or_path_it_cannot_use() {
    case_local(
        "a board with no control port",
        device_read_rejects_a_board_with_no_control_port(),
    )
    .await;
    case_local(
        "a path the link refuses",
        device_read_rejects_a_path_the_link_refuses(),
    )
    .await;
}

/// A read waits for its own board's provision and queue, not for another board's.
#[tokio::test]
async fn device_read_waits_for_its_own_board_only() {
    case_local(
        "the same board's provision",
        device_read_waits_for_the_same_boards_provision(),
    )
    .await;
    case_local(
        "the board's queue, not another board",
        device_read_waits_for_the_boards_queue_and_not_for_another_board(),
    )
    .await;
}

/// A disconnected client abandons its queued work, while a started provision
/// finishes after its client disconnects.
#[tokio::test]
async fn a_disconnected_client_abandons_only_queued_work() {
    case_local(
        "queued work is abandoned",
        a_disconnected_client_abandons_its_queued_work(),
    )
    .await;
    case_local(
        "a started provision finishes",
        a_started_provision_finishes_after_its_client_disconnects(),
    )
    .await;
}

/// `daemon.stop` closes every session.
#[tokio::test]
async fn stop_closes_every_session() {
    case_local("every session", daemon_stop_closes_every_session()).await;
}

/// Pipelined requests behind a provision are all answered.
#[tokio::test]
async fn pipelined_requests_behind_a_provision_are_answered() {
    case_local(
        "pipelined behind a provision",
        pipelined_requests_behind_a_provision_are_all_answered(),
    )
    .await;
}

/// A call executes the local script and answers its facts.
#[tokio::test]
async fn device_call_executes_the_local_script() {
    case_local(
        "the local script",
        device_call_executes_the_local_script_and_answers_its_facts(),
    )
    .await;
}

/// A call executes the board copy.
#[tokio::test]
async fn call_executes_the_board_copy() {
    case_local("the board copy", device_call_executes_the_board_copy()).await;
}

/// A call's positional scalars are rendered once in the daemon, and an arity
/// mismatch keeps the delivered digest.
#[tokio::test]
async fn device_call_renders_arguments_and_keeps_the_digest_on_a_type_error() {
    case_local(
        "the positional arguments are rendered",
        device_call_renders_the_positional_arguments(),
    )
    .await;
    case_local(
        "a TypeError keeps the delivered digest",
        device_call_reports_a_type_error_and_keeps_the_digest(),
    )
    .await;
}

/// A request carrying a non-scalar `args` element is refused before any turn.
#[tokio::test]
async fn device_call_refuses_non_scalar_args_before_any_turn_served() {
    case_local(
        "a non-scalar arg is refused before any turn",
        device_call_refuses_non_scalar_args_before_any_turn(),
    )
    .await;
}

/// The request's own document decides the script: a mismatching model is refused,
/// and two directories each run their own.
#[tokio::test]
async fn device_call_resolves_by_the_request_cwd() {
    case_local(
        "a mismatching model and two directories",
        device_call_resolves_the_requests_own_document(),
    )
    .await;
}

/// A raised script is `config-invalid`, and a cut traceback is reported as cut.
#[tokio::test]
async fn device_call_reports_a_raise_and_a_cut_traceback() {
    case_local(
        "a raised script",
        device_call_answers_a_raised_script_as_config_invalid(),
    )
    .await;
    case_local(
        "a cut traceback",
        device_call_says_when_the_traceback_was_cut(),
    )
    .await;
}

/// A local fault, an absent package and an invalid package are each answered without
/// running anything on the board.
#[tokio::test]
async fn device_call_answers_a_local_or_package_fault() {
    case_local(
        "a local fault",
        device_call_answers_a_local_fault_as_config_invalid(),
    )
    .await;
    case_local(
        "an absent package",
        device_call_answers_an_absent_package_with_the_provisioning_hint(),
    )
    .await;
    case_local(
        "an invalid package",
        device_call_answers_an_invalid_package_as_config_invalid(),
    )
    .await;
    case_local(
        "a settings conflict",
        device_call_answers_a_settings_conflict_as_config_invalid(),
    )
    .await;
}

/// A refused `repl:0` stream, an unopenable REPL session, and a board that does
/// not enumerate.
#[tokio::test]
async fn device_call_reports_a_board_it_cannot_reach() {
    case_local(
        "a refused repl:0 stream",
        device_call_reports_a_refused_repl_stream(),
    )
    .await;
    case_local(
        "an unopenable REPL session",
        device_call_reports_an_unopenable_repl_session(),
    )
    .await;
    case_local(
        "a board that does not enumerate",
        device_call_rejects_a_board_that_does_not_enumerate(),
    )
    .await;
}

/// Selection: by the board's `hw_id`, or the only board without a selector.
#[tokio::test]
async fn device_call_selects_the_board_it_is_given() {
    case_local("by its hw_id", device_call_selects_the_board_by_its_hw_id()).await;
    case_local(
        "the only board",
        device_call_takes_the_only_board_without_a_selector(),
    )
    .await;
}

/// Selection refuses two boards without a selector, an empty bench, and a request
/// carrying `hw_id`.
#[tokio::test]
async fn device_call_refuses_a_selector_it_cannot_resolve() {
    case_local(
        "two boards without a selector",
        device_call_refuses_two_boards_without_a_selector(),
    )
    .await;
    case_local(
        "an empty bench",
        device_call_refuses_an_empty_bench_without_a_selector(),
    )
    .await;
    case_local(
        "a request carrying hw_id",
        device_call_refuses_a_request_carrying_hw_id(),
    )
    .await;
}

/// A cold request waits for the enumeration's fill rather than reading the package
/// itself: the fill is the only `fs.get`, and the call answers once it lands.
#[tokio::test]
async fn a_cold_call_waits_for_the_enumerations_fill() {
    case_local(
        "a cold request waits for the fill",
        device_call_waits_for_the_enumerations_fill(),
    )
    .await;
}

/// A call that outlives its budget is `channel-client-too-slow`.
#[tokio::test]
async fn device_call_reports_an_expired_budget() {
    case_local(
        "an expired budget",
        device_call_reports_an_expired_budget_as_channel_client_too_slow(),
    )
    .await;
}

/// Output is decoded lossily, and a truncated capture is reported.
#[tokio::test]
async fn device_call_reports_what_it_could_and_could_not_capture() {
    case_local("lossy output", device_call_decodes_its_output_lossily()).await;
    case_local(
        "a truncated capture",
        device_call_reports_a_truncated_capture(),
    )
    .await;
}

/// A call waits for its board's queue and not for another board.
#[tokio::test]
async fn device_call_waits_for_its_board_queue() {
    case_local(
        "the board's queue",
        device_call_waits_for_the_boards_queue_and_not_for_another_board(),
    )
    .await;
}

/// A delivery happens once and `daemon.stop` frees the REPL.
#[tokio::test]
async fn call_delivers_once_and_stop_frees_the_repl() {
    case_local(
        "one delivery and the stop",
        device_call_delivers_once_and_stop_frees_the_repl(),
    )
    .await;
}

/// A changed script is delivered again.
#[tokio::test]
async fn call_delivers_a_changed_script_again() {
    case_local(
        "a changed script",
        device_call_delivers_a_changed_script_again(),
    )
    .await;
}

/// The board copy and the local bytes are one script, a raised delivery is retried,
/// and a raised call keeps its digest.
#[tokio::test]
async fn device_call_treats_the_script_as_one_digest() {
    case_local(
        "board and local bytes are one script",
        device_call_treats_board_and_local_bytes_as_one_script(),
    )
    .await;
    case_local(
        "a raised delivery",
        device_call_redelivers_after_a_raised_delivery(),
    )
    .await;
    case_local(
        "a raised call keeps the digest",
        device_call_a_raised_call_keeps_the_digest(),
    )
    .await;
}

/// The handle and the reset: a dropped handle is redelivered, the delivery resets the
/// VM, a digest hit resets nothing, and a lost reset drops only the handle.
#[tokio::test]
async fn device_call_manages_the_handle_and_the_reset() {
    case_local(
        "a dropped handle",
        device_call_redelivers_after_a_dropped_handle(),
    )
    .await;
    case_local(
        "the delivery resets the VM",
        device_call_resets_the_vm_for_its_delivery(),
    )
    .await;
    case_local(
        "a digest hit resets nothing",
        device_call_a_digest_hit_resets_nothing(),
    )
    .await;
    case_local(
        "a lost reset",
        device_call_a_lost_reset_drops_the_handle_and_keeps_the_session(),
    )
    .await;
}

/// A sweep warms the board before the first call, and a request carrying its own
/// different script is delivered behind that warm-up.
#[tokio::test]
async fn sweep_warms_the_board_before_the_first_call() {
    case_local(
        "a sweep before the first call",
        a_sweep_warms_the_board_before_the_first_call(),
    )
    .await;
    case_local(
        "a warmed board and a different local script",
        a_warmed_board_delivers_a_different_local_script(),
    )
    .await;
    case_local(
        "the warm-up resets and the call does not",
        a_warm_up_resets_the_vm_and_the_call_behind_it_does_not(),
    )
    .await;
}

/// `device.list` warms nothing while a status does, and a provision warms the bytes
/// it compared.
#[tokio::test]
async fn what_a_request_warms() {
    case_local(
        "a list warms nothing, a status does",
        device_list_warms_nothing_while_a_status_does(),
    )
    .await;
    case_local(
        "a provision warms the bytes it compared",
        device_provision_warms_the_bytes_it_compared(),
    )
    .await;
}

/// A sweep forgets an absent board and warms the returning one, and a sweep
/// after the delivery leaves the digest alone.
#[tokio::test]
async fn a_sweep_follows_the_board_and_the_digest() {
    case_local(
        "an absent board and a returning one",
        a_sweep_forgets_an_absent_board_and_warms_the_returning_one(),
    )
    .await;
    case_local(
        "a sweep after the delivery",
        a_sweep_after_a_call_leaves_the_digest_alone(),
    )
    .await;
}

/// A warm-up that cannot deliver leaves the session for the next request to report
/// through: a raise, no board package, and a failed control read.
#[tokio::test]
async fn a_warm_up_that_cannot_deliver_leaves_the_next_request_to_report() {
    case_local(
        "a raising warm-up",
        a_warm_up_that_raises_leaves_the_next_call_to_report_it(),
    )
    .await;
    case_local(
        "no board package",
        a_warm_up_with_no_board_package_leaves_the_call_to_report_it(),
    )
    .await;
    case_local(
        "a failed control read",
        a_warm_ups_failed_control_read_leaves_the_session_for_the_next_request(),
    )
    .await;
}

/// A control-only board is warmed at its enumeration, and a failed sweep changes
/// no request answer.
#[tokio::test]
async fn a_control_only_board_and_a_failed_sweep() {
    case_local(
        "a control-only board",
        a_control_only_board_is_warmed_at_its_enumeration(),
    )
    .await;
    case_local("a failed sweep", a_failed_sweep_changes_no_request_answer()).await;
}

/// A read warms nothing, and a provision's answer does not wait for its warm-up.
#[tokio::test]
async fn a_read_and_a_provision_async_warm_up() {
    case_local("a read", device_read_warms_nothing()).await;
    case_local(
        "a provision's asynchronous warm-up",
        a_provisions_answer_does_not_wait_for_its_warm_up(),
    )
    .await;
}

/// A warm delivery's output is discarded.
#[tokio::test]
async fn warm_delivery_output_is_discarded() {
    case_local(
        "warm delivery output",
        a_warm_delivery_output_is_discarded(),
    )
    .await;
}

/// A call behind a slow warm-up keeps its budget, and the provision answer does not
/// wait for the warm-up.
#[tokio::test]
async fn a_slow_warm_up_spends_no_ones_budget() {
    case_local(
        "a call behind a slow warm-up",
        a_call_behind_a_slow_warm_up_keeps_its_budget(),
    )
    .await;
    case_local(
        "the provision answer",
        the_provision_answer_does_not_wait_for_the_warm_up(),
    )
    .await;
}

/// Sweeps run only when a step requests one, and an acknowledgement describes the scan
/// rather than the board work it queued.
#[tokio::test]
async fn requested_steps_acknowledge_the_scan() {
    case_local("an exact step count", only_requested_steps_sweep()).await;
    case_local("a gated fill", a_gated_fill_withholds_the_acknowledgement()).await;
    case_local(
        "a queued delivery",
        a_queued_delivery_does_not_hold_the_acknowledgement(),
    )
    .await;
    case_local(
        "a failed enumeration",
        a_failed_enumeration_is_acknowledged_with_no_warm_up(),
    )
    .await;
    case_local(
        "request-triggered warming",
        a_step_fixture_still_warms_on_request(),
    )
    .await;
}

/// A step that cannot finish names itself, and the step driver ends with its source or
/// with the daemon.
#[tokio::test]
async fn unfinished_steps_and_the_step_driver() {
    case_local("a closed source", a_closed_source_refuses_the_next_step()).await;
    case_local(
        "a stopped daemon",
        a_step_after_the_daemon_stopped_is_refused(),
    )
    .await;
    case_local("an idle driver", shutdown_releases_an_idle_step_driver()).await;
    case_local(
        "an unfinished scan",
        shutdown_does_not_acknowledge_an_unfinished_scan(),
    )
    .await;
}
