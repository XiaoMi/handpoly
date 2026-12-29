# Per-case assertion inventory (task 1.2 / D3)

This file is the inventory the proposal promises: for every merged or removed case, the test or row that now executes its assertions. It is built from the coder reports for this change and is the evidence behind design Appendix B and C. Rounds 2 and 3 changed the shape of the hand tables without changing which cases exist; their deltas are recorded at the end.

## INVENTORY — contracts and control-link (round 1, plus the round-2 survivor fix)

Legend: `old → new` = the old test now lives inside the named merged test. Merges are same-fixture,
same-concern parameter families (D2); every original assertion still executes, each row names its
case in the failure message. No test was deleted except the two recorded removals below, and each
names a surviving test that asserts the same specification scenario.

### crates/contracts/src/channel.rs — 17 → 9

Merged:

- `channel_data_round_trips_binary_bytes` → `channel_data_carries_binary_bytes_and_refuses_malformed_text`
  (binary + empty payload rows: as_str, decode, wire base64 text, serde round trip).
- `channel_data_rejects_malformed_base64` → same test (malformed row keeps `decode() == None`).
- `channel_list_entry_has_exactly_five_keys` → `channel_list_shapes_are_exact`
  (exact JSON for alias-less and aliased entries + `json!` five-key equality).
- `channel_list_result_has_one_top_level_channels_array` → same test (empty-list exact JSON,
  one top-level member, `channels[0].channel`).
- `channel_list_warning_is_optional_and_never_null` → same test (warned exact JSON, no `null`,
  decode with/without the member).
- `channel_state_and_transport_wire_strings_are_literal` → `channel_enum_wire_spellings_are_literal`
  (3 state rows: as_str, serde text, round trip; explicit `"lent"`; transport `"serial"`).
- `canonical_channel_accepts_only_the_four_locators` → same test (`ALL` as_str, `ALL` index,
  per-channel parse/Display/serde round trip).
- `canonical_channel_rejects_malformed_names` → `channel_names_outside_the_four_locators_are_refused`
  (13 malformed spellings: `parse` is `None` and serde is an error).
- `reserved_channel_names_cover_every_serial_digit_form` → same test (5 reserved, 5 ordinary).
- `tail_parses_byte_ki_and_mi_forms` → `tail_spellings_are_parsed_refused_and_carried_as_text`
  (7 accepted spellings, each row named by its text).
- `tail_rejects_malformed_values` → same test (18 malformed spellings: non-empty display text and
  non-empty reason).
- `tail_wire_form_is_text_and_validated` → same test (read params `"4096"`, `"all"`, `"4k"` decode,
  attach `"0"`, attach `"4K"` is an error).

Unchanged (same name, same assertions): `channel_result_shapes_are_exact`,
`channel_notification_params_are_exact`, `channel_lease_shapes_are_exact`,
`channel_lease_results_sort_by_canonical_locator`.

Removed (recorded duplicate):

- `channel_method_and_notification_names_are_literal` → survivor
  `crates/contracts/src/lib.rs::wire_names_are_namespaced_and_stable`, which asserts the same nine
  literals (`channel.list`, `channel.read`, `channel.attach`, `channel.send`, `channel.lend`,
  `channel.release`, `channel.data`, `channel.input`, `channel.inputEnd`) plus
  `PROTOCOL_VERSION == 1`. That file was outside round 1's edit scope and was unchanged then; Gate 2 found the survivor lacked `channel.lend` and `channel.release`, so round 2 added those two assertions there and all nine literals are now covered.

### crates/contracts/src/device.rs — 13 → 7

Merged:

- `device_contract_has_exactly_four_fields` → `device_contract_shapes_are_exact`
  (exact device JSON + sorted four-key set).
- `device_contract_list_has_one_top_level_devices_array` → same test (exact list JSON, decode equal).
- `device_run_params_hold_an_optional_selector` → `optional_selectors_are_omitted_rather_than_null`
  (run params with/without selector, decode round trip, absent selector, `hw_id` spelling refused).
- `device_status_params_have_an_optional_selector` → same test (`{}`, `{"dut":...}`, decode).
- `device_status_reachable_entry_has_exactly_the_live_members` → `device_status_entries_carry_only_the_members_their_reachability_supports`
  (exact JSON including member order, `protocol`, `mp_runtime.heartbeat`).
- `device_status_unreachable_entry_omits_live_members` → same test (exact JSON + no `null`).
- `device_provision_shapes_are_exact` → `device_provision_and_read_shapes_are_exact`
  (params/result JSON, base64 decode `b"HPKG"`, missing `data` refused).
- `device_read_shapes_are_exact` → same test (params/result JSON, decode, round trip).
- `device_status_result_sorts_by_dut_then_hw_id` → `device_result_sorting_is_by_dut_then_hw_id`.
- `device_contract_sorting_is_by_dut_then_hw_id` → same test (both layers against
  `[("a","…01"),("a","…03"),("b","…02")]`).

Unchanged: `device_run_shape_is_exact`, `device_bytes_round_trip_binary_bytes`.

Removed (recorded duplicate):

- `device_contract_method_names_are_literal` → survivor
  `crates/contracts/src/lib.rs::wire_names_are_namespaced_and_stable`, which asserts the same five
  literals (`device.list`, `device.status`, `device.provision`, `device.read`, `device.run`).

### crates/contracts/src/error.rs — 6 → 3

- `every_kind_has_its_literal_wire_string` → `every_kind_wire_string_is_literal` (16 rows:
  as_str, serde literal, round trip, and the row's protocol code; `ALL.len() == 16`;
  `contains(DeviceProvisionFailed)`).
- `error_contract_channel_kinds_are_literal_wire_strings` → same test (the five channel kinds are
  rows; their serde literal and `rpc_code() == None` are asserted per row).
- `error_contract_domain_kinds_are_literal_wire_strings` → same test (the three domain kinds are
  rows with their literal wire strings; all eight domain kinds keep round trip + `None` code).
- `error_contract_domain_code_keeps_protocol_pairings` → `protocol_codes_pair_one_to_one_with_their_kinds`
  (`DOMAIN_ERROR == -32000`, `INTERNAL_ERROR == -32603`, `from_rpc_code` of both is `None`).
- `protocol_kinds_are_pinned_one_to_one_with_their_codes` → same test (literal `-32700/-32600/-32601`,
  kind↔code both ways, 13 no-code kinds, `-1/-32602/-32603/-32000/0` name no kind).

Unchanged: `error_contract_domain_payload_round_trips`.

### crates/contracts/src/rpc.rs — 3 → 2

- `single_success_response_has_exactly_this_shape` + `single_error_response_has_exactly_this_shape`
  → `response_shapes_are_exact` (success JSON string and `json!` equality; error JSON string with
  `code -32601`, `message "method not found"` and the structured `data`).
- `request_with_params_round_trips` unchanged.

### crates/control-link/tests/vectors.rs — 50 → 20

Canonical vectors (13 cases → 4 tests):

- `ping_request_encodes_to_the_canonical_vector`, `fs_put_request_encodes_to_the_canonical_vector`,
  `the_block_vector_carries_4096_data_bytes_inside_the_frame_limit`,
  `fs_get_request_encodes_to_the_canonical_vector`, `fs_list_request_encodes_to_the_canonical_vector`,
  and the request half of `fs_remove_request_and_result_encode_to_the_canonical_vectors`
  → `canonical_request_vectors_encode_from_their_pinned_values`
  (rows ping/put/get/list/remove; kept: frame ≤ `MAX_FRAME_BYTES`, `data.len() == BLOCK_BYTES`,
  `data == pinned_file()[..BLOCK_BYTES]`).
- `pinned_pong_response_encodes_to_the_canonical_vector`, `fs_put_result_encodes_to_the_canonical_vector`,
  `fs_get_result_encodes_to_the_canonical_vector`, `fs_list_result_encodes_to_the_canonical_vector`,
  and the result half of the remove test → `canonical_result_vectors_encode_and_decode_from_their_pinned_values`
  (rows pong/put/get/list/remove; kept: `pong` frame length 113, exact bytes, and the
  `PutResult`/`GetResult`/`ListResult` decodes from each vector's `result` member).
- `canonical_error_vector_decodes_to_the_board_failure`, `canonical_path_invalid_vector_decodes_to_the_board_failure`
  → `canonical_error_vectors_decode_to_the_board_failure` (rows `error.res.bin` decode-only and
  `path-invalid.res.bin` encode+decode: id 1/5, kind, exact message).
- `negative_vector_is_a_malformed_frame` → `the_negative_vector_is_a_malformed_frame` (unchanged).

Reader/link plumbing (9 cases → 4 tests):

- `one_read_with_two_frames_delivers_both_in_order`, `empty_frame_produces_no_message`,
  `oversized_frame_is_refused_and_the_following_one_delivered`,
  `bad_cobs_frame_is_refused_and_the_following_one_delivered`
  → `the_frame_reader_reports_by_case` (payload rows compare exact bytes; fault rows expect
  `Oversized`/`Cobs` then the next payload; frame count asserted per row).
- `silent_peer_times_out_and_the_next_exchange_succeeds`, `late_answer_is_discarded_and_counted`
  → `a_timeout_leaves_the_link_usable_and_a_late_answer_is_counted`
  (kept: `Timeout` on the abandoned request, the next request completes, and
  `Counters { stale: 1 }` for the late answer).
- `error_answer_is_followed_by_a_normal_exchange`,
  `malformed_negative_vector_fails_the_request_and_leaves_the_link_usable`
  → `a_wire_error_or_a_malformed_frame_leaves_the_link_usable`
  (kept: wire kind + `"params: expected a map"`, `MalformedFrame`, next request completes,
  `!channel.written().is_empty()`).
- `half_frame_completed_by_a_second_read_delivers_one_message` unchanged.

Board-backed method families (28 cases → 12 tests), each row owning its own `Board` and `Link`:

- `put_file_and_get_file_round_trip_a_multi_block_file`, `a_blank_file_is_one_zero_length_block`
  → `a_file_round_trips_in_blocks_by_case` (rows: 8000 bytes → offsets `[0, 4096]`, lengths
  `[BLOCK_BYTES, 3904]`; blank → one zero-length block).
- `a_file_path_the_grammar_refuses_is_never_sent`,
  `listing_and_removal_validate_the_path_before_sending`
  → `the_link_validates_a_path_before_sending` (put/get/remove rows are `PathInvalid` and send
  nothing; the slash-terminated listing prefix is still accepted).
- `out_of_order_block_is_refused`, `size_change_mid_transfer_is_refused`,
  `a_block_larger_than_one_block_is_refused`, `a_block_that_passes_the_declared_size_is_refused`
  → `put_block_rules_refuse_by_case` (one `invalid-params` row each; the size-change row stages its
  accepted first block).
- `offset_past_the_end_is_refused`, `a_read_longer_than_one_block_is_refused`,
  `a_zero_length_read_is_refused`, `a_negative_offset_is_refused`
  → `get_block_rules_refuse_by_case` (one `invalid-params` row each).
- `listing_reports_only_the_entries_one_frame_carries`, `listing_filters_by_the_prefix_bytes`,
  `listing_returns_entries_in_the_order_received`
  → `a_listing_reports_what_the_board_carries` (capacity, prefix and reversed-order rows compare
  the exact `(path, size)` list).
- `get_file_refuses_a_reply_that_stops_short_of_size`,
  `get_file_refuses_a_next_offset_that_does_not_follow_the_bytes`,
  `put_file_refuses_complete_before_the_whole_file`
  → `a_reply_that_contradicts_the_board_contract_is_refused` (each `Contract` message names its
  fragment; the lying `complete` row also keeps "publishes nothing").
- `get_file_surfaces_a_missing_file_as_path_unknown`,
  `removing_a_file_deletes_it_and_a_missing_path_succeeds`
  → `an_absent_file_answers_path_unknown` (never-held and removed rows; the removed row keeps
  "board file gone", "second remove succeeds").
- `unknown_method_is_refused`, `diag_is_not_a_request_method`
  → `a_method_outside_the_set_is_refused` (`fs.chmod`, `diag` rows).
- `a_partial_transfer_is_invisible`, `an_incomplete_file_is_not_listed`
  → `an_incomplete_transfer_is_invisible` (rows: 2-of-3 blocks; second file mid-transfer — both
  keep the not-readable and not-listed assertions).
- `a_detaching_host_publishes_nothing_new`,
  `an_in_place_rewrite_leaves_the_path_unknown_after_a_detach`
  → `a_detaching_host_publishes_nothing_new` (rows: keeps the old bytes + listing; writes in place
  → path unknown + empty listing).
- `starting_over_discards_the_incomplete_transfer`, `transfer_keeps_the_session` kept unchanged
  (the latter still asserts rising ids and `max_awaiting == 1`).

### crates/control-link/src/message.rs — 20 → 8

- `request_without_params_omits_the_member`, `the_method_names_are_the_wire_spellings`,
  `fs_put_request_keys_follow_the_spec_order`, `fs_get_request_keys_follow_the_spec_order`,
  `fs_list_without_a_prefix_omits_params`, `fs_list_with_a_prefix_carries_one_member`,
  `fs_remove_request_carries_the_path`
  → `requests_carry_their_methods_and_members_in_spec_order`
  (rows ping/fs.put/fs.get/fs.list×2/fs.remove; per row: literal method name, envelope members,
  params member order, every param value, decode round trip).
- `put_result_keys_follow_the_spec_order`, `get_result_round_trips_with_keys_in_the_spec_order`,
  `list_result_keeps_the_order_it_received`, `remove_result_is_an_empty_map`
  → `results_carry_their_members_in_spec_order`
  (rows fs.put/fs.get/fs.list/fs.remove: member order, empty map identity, entry `path`+`size`,
  entry order, and each typed decode).
- `ping_result_round_trips_and_ignores_unknown_keys`, `result_missing_uptime_is_invalid_params`,
  `result_with_wrongly_typed_member_is_invalid_params`
  → `ping_result_decodes_and_refuses_bad_members` (unknown key at both levels + known members
  round-trip; missing `uptime` and text `protocol` rows match `invalid-params` naming the member).
- `six_error_kinds_decode_distinctly`, `exact_board_message_survives`
  → `the_six_error_kinds_decode_distinctly_with_their_messages` (all six kinds as rows; distinct
  kinds; exact `"params: expected a map"`).
- Unchanged: `request_ignores_unknown_keys`, `response_without_usable_id_is_unaddressable`,
  `a_block_of_data_survives_the_request_round_trip`, `wrongly_typed_result_members_are_invalid_params`.

### crates/control-link/src/cbor.rs — 12 → 5

- `permitted_types_round_trip` unchanged.
- `indefinite_forms_are_refused`, `tag_float_and_break_are_refused`, `repeated_key_is_refused`,
  `truncated_item_is_refused`, `bytes_after_the_first_item_are_refused`,
  `non_map_top_level_is_refused`, `undefined_is_refused`
  → `a_refused_form_reports_its_own_class` (11 rows, each asserting its own `Error` class).
- `map_keys_of_other_types_are_refused`, `label_typed_map_keys_still_decode`
  → `map_keys_must_be_text_a_byte_string_or_an_integer` (4 refused key types → `Decode`; 3 label
  key types decode with their values).
- `pinned_error_payload_decodes`, `pinned_pong_result_encodes_byte_for_byte` unchanged.

### crates/control-link/src/frame.rs — 11 → 4

- `interior_zero_round_trips`, `two_frames_in_one_read_arrive_in_order`, `empty_frame_is_skipped`,
  `frame_split_across_reads_arrives_once`, `frame_at_the_size_limit_is_accepted`
  → `the_reader_delivers_one_payload_per_frame_in_order` (5 delivery rows; the size-limit row also
  keeps `stream.len() == MAX_FRAME_BYTES`).
- `oversized_frame_is_refused_and_the_next_one_is_delivered`,
  `bad_code_byte_is_refused_and_the_next_frame_is_delivered`, `stream_ending_inside_a_frame_is_refused`
  → `a_frame_fault_is_reported_and_the_reader_resynchronises` (3 rows; the two resynchronising rows
  keep the following payload).
- `writer_refuses_an_oversized_payload` → `the_writer_refuses_a_payload_that_would_exceed_the_frame_bound`
  (kept `coded_body(at_limit) == MAX_BODY_BYTES`, accept-at-limit, refuse at +1).
- `a_block_with_the_longest_path_fits_one_frame`,
  `one_byte_of_data_over_a_block_still_fits_one_frame`
  → `a_block_sized_request_fits_one_frame_even_one_byte_over_a_block` (4096 + 128-byte path row,
  4097 row; body within `MAX_BODY_BYTES` and frame within `MAX_FRAME_BYTES`).

### crates/control-link/src/link.rs — 9 → 3

- `default_budget_is_one_second_and_counters_start_at_zero`,
  `ids_start_at_one_and_rise_across_a_session`
  → `a_new_link_starts_with_the_default_budget_and_rising_ids` (budget, zeroed counters, ids `[1,2]`).
- `late_answer_to_an_abandoned_request_is_stale`, `event_shaped_frame_is_ignored_before_the_answer`,
  `id_zero_and_unrelated_id_are_ignored`, `frame_in_two_chunks_is_delivered`
  → `a_split_frame_is_delivered_and_unpairable_frames_are_counted` (4 rows: split delivery,
  stale, ignored, ignored+stale, each with counters and written ids).
- `silent_peer_times_out_and_the_next_request_succeeds`, `error_answer_leaves_the_link_usable`,
  `ping_decodes_the_result_and_refuses_missing_uptime`
  → `each_exchange_outcome_is_reported_and_leaves_the_link_usable` (3 rows: timeout → next answer
  completes; wire error with kind + message → next completes; ping result then missing `uptime` →
  `invalid-params`).

### crates/control-link/src/path.rs — 8 → 2

- `a_well_formed_path_names_one_file`, `a_relative_path_is_refused`, `a_dot_segment_is_refused`,
  `an_empty_segment_is_refused`, `a_trailing_slash_is_refused`, `a_nul_character_is_refused`,
  `bytes_decide_identity` → `the_grammar_accepts_and_refuses_by_rule` (15 rows: every accept and
  every `InvalidPath` rule, plus the byte-identity `assert_ne!`).
- `the_bound_counts_bytes_and_is_inclusive` unchanged (128 inclusive, 129 refused, 63 vs 64
  two-byte characters).

### crates/control-link/src/cobs.rs — 7 → 2

- `interior_zero_round_trips`, `pinned_pong_payload_byte_count`,
  `full_block_matches_the_standard_encoding`, `empty_payload_is_one_empty_block`,
  `fixture_vectors_round_trip`
  → `payloads_encode_to_their_blocks_and_round_trip` (rows: interior zero, empty, full block, and
  the four fixtures; each asserts no `0x00` survives, the payload round-trips, and the exact block
  bytes where known; the pong block stays pinned at 111 bytes and every fixture payload stays
  smaller than its frame). The full-block row's `encoded[0] == 0xFF` and `encoded.len() == 256`
  are implied by its exact block equality `[0xFF, 254×0xAA, 0x01]`, which is strictly stronger.
- `zero_code_byte_is_refused`, `block_longer_than_its_data_is_refused`
  → `a_bad_block_is_refused_by_its_fault`.

### crates/control-link/src/serial.rs — 3 → 1

- `missing_port_error_carries_the_path`,
  `settings_are_the_designed_115200_8n1_without_flow_control`,
  `default_read_timeout_is_the_one_second_budget`
  → `the_port_opens_at_the_designed_settings_and_names_its_refusal`. The five line settings and the
  two budget facts are a typed-predicate table (the constants have five different types, so a
  single value column would have meant string comparison); the open-failure case keeps the path
  and message assertions. This is the one merge in this round that is not a value table, and it is
  recorded here rather than hidden.

Specification scenarios: every scenario these two crates' tests cover still has at least one
covering test. Nothing was reclassified as obsolete, no case lost its only coverage, and no
production change was needed (so no `RESULT: STOPPED` / `SPEC-GAP`).

Round 2 restored the two channel.lend / channel.release literal assertions in contracts/src/lib.rs::wire_names_are_namespaced_and_stable, so the single channel deletion's nine literals are all covered by its survivor.

## INVENTORY — daemon (round 1)

No case was deleted. Every one of the 531 daemon test functions still exists as a case (either as a plain case
function or as a labelled closure) reached from one of the 214 merged tests. `removed -> survivor` is empty.

Merged families (case count per merged test):

- config.rs 69 → 20: 6/4/3/2/2/2/1 (load+validate) · 3/2/4/1/2/5/2 (set) · 6/2 (plugin merge) · 5 (product_dut) ·
  6/7 (install) · 4 (set members).
- manager.rs 68 → 26: 2/3/3/4/5/1/6/3/2/1/1/5/4/2/1/1/3/2/1/4/4/1/1/3/1/4 (bind, one-channel failures, board loss,
  ambiguity, configuration, polling, cold start, send waits, attach/lend, bindings, blocking sources,
  attachments, list/read/send, input, lend close, lend resolve, lend refusals, close acks, lent refusals,
  release, cleanup, logging, config-failure release, leasing through faults, deferred config, deferred board).
- plugin.rs 57 → 18: 3/1/5/1/1/2/2 (document, model, path, member names, json object, imports, shape) ·
  6/4/7/2/6/1/7 (download block, channel/name, command, hooks, targets, order, target names) ·
  2/1/4/2 (local script).
- control.rs 49 → 16: 3 (bench/serve), 3 (provision), 2 (read), 2 (read failures), 3 (queued work gone),
  6 (session lifetime) · 3/1/3/2/2 (call) · 3/3/5 (warm) · 4/4 (select).
- repl.rs 24 → 8, discovery.rs 23 → 8, identity.rs 16 → 6, endpoint.rs 16 → 7, attribution.rs 14 → 5, ring.rs 13 → 5,
  worker.rs 11 → 4, plugin_package.rs 10 → 4, log.rs 9 → 4, paths.rs 4 → 3 (each: one table per concern, every
  original assertion present).
- serve_control.rs 78 → 42: 2/2/2/2 (status) · 1/3/1/1/2 (provision) · 3 (vanished board) · 1 · 1/2/2/2/2 (read) ·
  2 (disconnect) · 1 · 1 · 1/1/2/3/3/2/3/1/1/2/1/1/1/3/4 (call) · 2/2/2/3/2/2/1/2 (warm-ups).
- serve_channel.rs 21 → 10: 2/2/2/1/1/3/3/2/3/2. serve_lease.rs 16 → 8: 1/3/2/3/1/2/2/2.
- serve_device.rs 8 → 4: 3/2/2/1. serve.rs 7 → 4: 2/2/1/2. windows_slow_dispatch.rs 6 → 3: 2/2/2.
  common/mod.rs 4 → 2 (the Windows/Unix pipe-code cases became one host-split table inside the accepting test).
  env_paths.rs 2 → 1.

Two assertion counts changed on purpose, both recorded here:

- `log.rs` 17 → 15: `state_dir_without_a_home_is_an_error_on_unix` and
  `state_dir_without_any_variable_is_an_error_on_windows` were the same assertion on two hosts; it is now one
  host-independent `assert!(resolve_without_environment().is_err())`, plus the message/hint assertions unchanged.
  Coverage per host is unchanged (the assertion runs on both).
- `paths.rs` 7 → 3 statements: the five drive/UNC rendering assertions became five rows of one table (same five
  values, each row asserting `readable(path) == rendered`), plus the ordinary-path and Unix cases unchanged.
  Five original values are still asserted; the count fell because one `assert_eq!` in a loop replaced five.

## INVENTORY — hand, Windows-runnable (round 1)

Every line is `removed/merged case -> the test and row that now asserts it`. "row" means the case name that
prefixes every failure message of that case.

### crates/hand/src/output.rs (11 -> 6)
- `a_write_to_an_already_closed_reader_is_not_an_error` -> `every_output_writer_keeps_its_bytes_and_ignores_a_closed_reader`, row "a closed line reader".
- `attachment_jsonl_is_one_exact_object_per_payload` -> same test, row "one JSONL object per payload" (exact JSONL bytes + raw bytes kept).
- `attachment_data_ignores_a_closed_reader` -> same test, row "a closed attachment reader".
- `raw_bytes_add_no_newline_and_ignore_a_closed_reader` -> same test, row "raw bytes without a newline".
- `status_json_passes_the_report_order_through_and_omits_live_members` -> `status_renders_both_modes_for_full_and_empty_reports`, row "the ordered JSON".
- `status_table_annotates_an_unreachable_board` -> same test, row "the annotated table".
- `status_empty_report_is_one_empty_array_or_one_header_table` -> same test, row "the empty report".
- Kept unchanged: `call_prints_the_eight_facts_in_both_modes`, `plugin_check_reports_every_section_even_unnamed`, `download_reports_the_selected_target_third`, `download_prints_the_image_without_the_verbatim_prefix` (Windows).

### crates/hand/src/attach.rs (10 -> 5)
- `ground_read_emits_every_byte` -> `ground_state_passes_bytes_and_holds_only_the_prefix` (byte row + the `escape_step(Ground, PREFIX) == (Prefix, Held)` assertion).
- `prefix_split_across_reads_resolves_from_the_follower` -> `a_pending_prefix_resolves_from_the_next_byte`, rows "a prefix at the end of a read" (state `Prefix` after the first read) and "the follower resolves the pending prefix".
- `a_read_that_emits_nothing_yields_no_bytes` -> same test, row "a read that is only the prefix".
- `a_pending_prefix_at_end_of_input_sends_nothing` -> same test, row "a pending prefix at the end of input".
- `ctrl_a_ctrl_a_emits_one_literal_prefix` -> `the_prefix_yields_exactly_one_byte_or_ends_the_attachment`, row "Ctrl-A Ctrl-A".
- `prefix_with_another_byte_emits_only_that_byte` -> same test, row "Ctrl-A and another byte".
- `prefix_with_ctrl_c_ends_the_attachment` -> same test, row "Ctrl-A Ctrl-C".
- `bytes_after_the_terminator_are_dropped` -> same test, row "bytes after the terminator".
- Kept: `a_redirected_stdin_is_never_probed_as_a_console`, `piped_input_reaches_the_pipe_byte_exact` (Windows, separate).

### crates/hand/src/spawn.rs (9 -> 4)
- `an_argument_without_whitespace_or_quotes_is_verbatim`, `an_argument_with_a_space_is_quoted`, `quotes_and_trailing_backslashes_are_escaped` -> `the_transaction_builds_its_command_line_from_quoted_arguments`, 9 quote rows (every original input/expected pair kept).
- `the_command_line_is_the_quoted_argv`, `the_environment_block_is_key_value_pairs` -> same test, checks "the command line" and "the environment block".
- `a_fabricated_exit_is_reported_as_an_exit` + `a_busy_attempt_ends_at_its_budget_without_an_answer` -> `the_startup_wait_ends_on_an_exit_or_its_own_budget` (both cases; the busy case keeps its 200 ms / 2 s bounds and "no answer" assertion).
- Kept: `terminate_kills_and_reaps_a_running_child` (owns a child process), `a_real_child_that_exits_is_reported_as_an_exit` (`cfg(unix)`).

### crates/hand/src/console_mode.rs (5 -> 2)
- `raw_mode_clears_echo_line_input_processed_input_and_quick_edit`, `raw_mode_requests_extended_flags_and_virtual_terminal_input`, `raw_mode_leaves_every_other_bit_as_it_found_it`, `raw_mode_keeps_a_virtual_terminal_input_it_found` -> `raw_mode_clears_the_editor_flags_and_keeps_every_other_bit` (4 exact-mode rows + the per-flag clear loop + the `0x0080`/`0x0200` checks).
- `raw_mode_without_virtual_terminal_input_drops_only_that_request` kept.

### crates/hand/src/cli.rs (4 -> 2)
- `the_mismatch_message_names_the_recorded_endpoint`, `the_windows_hint_points_at_daemon_stop` -> `the_hints_name_the_endpoints_and_this_hosts_variable` (the Windows hint case is `#[cfg(windows)]` inside the merged test; it still runs only on Windows).
- `the_state_directory_hint_names_this_hosts_variable` -> same test (per-host `#[cfg]` assertions unchanged).
- Kept: `the_unix_hint_names_the_runtime_directory` (`cfg(unix)`).

### crates/hand/src/status.rs (4 -> 2)
- `a_reachable_answer_keeps_every_live_member`, `an_unreachable_answer_keeps_its_reason`, `an_unreachable_answer_without_a_reason_keeps_a_spelled_out_one` -> `an_answered_entry_becomes_the_readings_the_renderer_prints` (3 rows; live-member equality, reason equality, `NO_REASON` string + non-empty).
- `exit_codes_follow_the_answered_entries` kept.

### crates/hand/src/download.rs (4 -> 2)
- `a_non_zero_exit_names_its_code` + `a_windows_status_never_claims_a_signal` -> `a_status_is_reported_the_way_this_host_reports_it` (code assertion on both hosts, the four raw Windows statuses inside `#[cfg(windows)]`).
- Kept: `a_signal_death_is_named_on_unix` (`cfg(unix)`), `a_programmer_that_exits_non_zero_fails_as_device_provision_failed`.

### crates/hand/src/setup.rs (2 -> 1)
- `a_document_fault_is_config_invalid_before_any_daemon_request`, `an_invalid_alias_is_config_invalid_without_a_daemon` -> `every_fault_is_config_invalid_before_any_daemon_request` (3 rows: missing document, empty alias, alias with a space; kind, value and `--alias` naming kept).

### crates/hand/tests/channel_commands.rs (24 -> 9)
- `channel_ls_json_is_exact_and_locator_ordered`, `channel_ls_forwards_the_dut`, `channel_ls_empty_list_and_table_shape`, `channel_ls_reports_a_broken_file_in_both_modes` -> `channel_ls_renders_the_daemons_answer_in_both_modes` (4 rows; every ordering/header/alias/warning/`calls` assertion kept).
- `channel_read_defaults_to_4k_and_writes_raw_bytes`, `channel_read_json_uses_canonical_name_and_exact_shape`, `channel_read_all_accepts_an_empty_payload`, `channel_read_rejects_malformed_daemon_data_without_partial_output` -> `channel_read_renders_bytes_or_one_object`.
- `channel_send_text_reports_the_actual_byte_count`, `channel_send_raw_is_unmodified_and_reports_the_count`, `channel_send_structured_failure_leaves_stdout_empty` -> `channel_send_forwards_text_raw_or_the_failure`.
- `channel_set_writes_a_new_entry_and_prints_text_by_default`, `channel_set_changes_only_the_named_field_and_keeps_the_key_order`, `channel_set_unset_removes_every_named_member` -> `channel_set_writes_exactly_the_named_field` (per-case config homes).
- `channel_set_argument_errors_exit_two_and_touch_nothing`, `channel_set_unset_and_alias_are_parser_decisions`, `channel_set_failures_leave_the_file_byte_identical`, `channel_set_unset_of_an_undeclared_field_leaves_the_bytes_alone`, `unset_without_an_entry_keeps_the_file_byte_identical` -> `channel_set_writes_nothing_when_it_is_refused_or_a_no_op` (every case list, byte-identical assertion, both-files message, hint and usage-line assertion kept).
- `a_binding_without_channels_takes_the_product_baud_rate_and_a_bench_override_wins` + `channel_ls_reports_a_plugin_degradation_after_install` -> `an_installed_binding_takes_the_product_default_and_degrades_to_a_warning` (degradation asserted first on the freshly installed binding, then the plugin document is rewritten and the override case runs).
- Kept: `channel_set_reports_a_file_changed_during_the_write` (`cfg(unix)`), `channel_ls_text_mode_keeps_the_warning_on_stderr`, `channel_ls_json_carries_the_warning_member` (each still owns two sandboxes with per-scope checked cleanup).

### crates/hand/tests/device_setup.rs (23 -> 9)
- `device_setup_publishes_and_installs`, `device_setup_json_is_one_object_and_an_explicit_alias_wins`, `device_setup_runs_twice_with_identical_bytes`, `the_same_hardware_id_replaces_its_file` -> `a_published_binding_is_written_once_and_then_replaced`.
- `a_download_target_publishes_only_the_manifest_and_script` + `a_run_reports_the_daemon_answer_and_writes_the_configuration` -> `a_published_package_is_the_documents_manifest_and_script`.
- `a_broken_sibling_is_skipped` + `a_leftover_temporary_file_does_not_make_device_list_fail` -> `a_repairable_directory_still_accepts_a_binding`.
- `device_setup_rejects_a_malformed_device_before_reading_anything` + `a_broken_document_fails_as_config_invalid_before_a_daemon` -> `a_rejected_setup_touches_neither_the_document_nor_an_endpoint`.
- `an_invalid_explicit_alias_is_refused_before_anything_is_asked`, `device_setup_keeps_the_directory_when_the_document_is_missing`, `a_missing_document_touches_neither_the_directory_nor_the_board`, `a_conflicting_alias_publishes_nothing`, `a_document_the_loader_refuses_reaches_no_daemon`, `a_download_block_without_targets_publishes_nothing` -> `every_host_side_refusal_publishes_nothing` (one confirming stand-in; "no `device.provision` request" asserted after every case).
- `a_refused_put_leaves_the_binding_as_it_was`, `a_read_back_mismatch_writes_no_file`, `an_enumeration_failure_keeps_device_discovery_failed`, `an_older_daemon_is_reported_with_the_method_name` -> `every_daemon_failure_keeps_its_kind_and_writes_nothing`.
- Kept: `no_port_reports_the_board_and_the_published_path` (owns the real daemon), `a_slow_daemon_is_not_given_a_client_deadline`, `a_local_write_failure_after_a_confirmed_publish_is_config_invalid` (`cfg(unix)`).

### crates/hand/tests/call.rs (15 -> 6)
- `a_local_script_reports_its_function_source_paths_and_output`, `a_board_copy_reports_the_published_path_twice`, `text_mode_prints_the_same_facts`, `a_truncated_call_reports_the_cut_in_both_modes`, `a_reply_that_was_not_utf8_reports_the_replaced_reading` -> `a_call_reports_the_daemons_answer_in_both_modes`.
- `the_call_failures_keep_their_kinds`, `a_call_failure_keeps_its_hint` -> `every_refused_call_keeps_the_daemons_kind_and_hint`.
- `a_raised_script_fails_with_its_traceback`, `a_raised_function_names_the_function`, `a_lowercase_hardware_id_reaches_the_daemon`, `a_keyword_reaches_the_board_and_fails_there` -> `a_daemons_own_rejection_reaches_the_operator_unchanged`.
- Kept: `an_older_daemon_is_ipc_unavailable_naming_the_method`, `a_call_without_a_device_sends_no_selector`, and `an_empty_device_fails_before_any_daemon` + `a_malformed_function_fails_before_any_daemon` -> `a_rejected_invocation_fails_before_any_daemon`.

### crates/hand/tests/cli_shape.rs (10 -> 5)
- `help_documents_the_three_daemon_subcommands` + `device_commands_are_list_setup_and_status` -> `the_daemon_and_device_trees_and_their_flags_match_the_spec` (the removed-`device provision` help assertions travel here too).
- `channel_tree_and_flags_match_the_spec` + `call_replaces_the_removed_plugin_command` (help half) + `skill_prints_the_manual_and_stands_alone` -> `the_channel_call_and_manual_surfaces_match_the_spec`.
- `malformed_channel_values_exit_two_before_an_endpoint`, `malformed_device_invocations_exit_two_before_an_endpoint`, `hand_status_is_rejected_before_any_endpoint_exists`, `the_removed_device_provision_surface_stays_removed`, `call_replaces_the_removed_plugin_command` (parser half) -> `every_rejected_invocation_exits_two_before_an_endpoint`.
- Kept: `version_is_reported`.

### crates/hand/tests/plugin_info.rs (10 -> 3)
- `the_canonical_package_is_reported`, `text_mode_prints_the_same_facts`, `the_package_object_equals_the_checks`, `an_unknown_type_is_reported_without_a_name` -> `plugin_info_reports_the_package_in_both_modes`.
- `a_refused_package_names_the_path_and_the_rule` (3 packages), `a_board_with_no_file_is_config_invalid`, `an_exchange_failure_is_channel_offline`, `an_unknown_board_is_channel_not_found`, `an_older_daemon_is_named` -> `plugin_info_forwards_each_refusal_kind`.
- Kept: `a_bad_device_fails_before_any_daemon` -> `plugin_info_rejects_a_bad_device_before_any_daemon`.

### crates/hand/tests/output_modes.rs (9 -> 3)
- `status_json_carries_all_six_keys_and_nulls_the_five`, `default_status_output_is_indented_text_not_json`, `a_failure_is_json_on_stderr_with_stdout_empty`, `device_setup_output_is_one_object_or_indented_text` -> `status_and_setup_print_one_rendering_per_mode`.
- `device_output_renders_json_and_a_sorted_table`, `device_empty_result_is_success_in_both_modes`, `device_structured_failure_leaves_stdout_empty`, `device_config_failure_keeps_its_own_kind` -> `device_list_renders_every_scripted_answer_in_both_modes` (one stand-in, 7 scripted answers, `device_calls() == 7`).
- Kept: `call_text_mode_prints_all_eight_facts_and_injected` (still loops both `injected` values, one sandbox each).

### crates/hand/tests/plugin_check.rs (8 -> 3)
- `canonical_fixture_reports_its_package`, `the_default_mode_prints_the_same_facts_as_text`, `a_shared_script_is_reported_not_refused`, `a_download_block_changes_no_reported_member` -> `a_successful_check_reports_the_same_facts_in_both_modes`.
- `a_repeated_member_prints_no_payload`, `a_download_block_without_targets_fails_the_check`, `a_broken_download_block_fails_both_modes` (6 blocks x 2 modes) -> `every_refused_document_keeps_the_error_contract`.
- Kept: `a_parent_component_across_a_symlink_is_not_rewritten` (`cfg(unix)`).

### crates/hand/tests/device_status.rs (6 -> 2)
- `device_status_rejects_a_selector_that_declares_no_board`, `device_status_rejects_an_unknown_flag_with_the_argument_parser`, `device_status_reports_a_configured_board_without_a_port` (json + text) + `device_status_starts_a_daemon` -> `device_status_decides_then_reads_and_starts_the_daemon`.
- `device_status_reports_an_older_daemon_as_ipc_unavailable` + `device_status_renders_the_daemons_answer_exactly` -> `device_status_forwards_and_renders_scripted_answers` (two sequential stand-ins; the "method reached the daemon" assertion kept).

### crates/hand/tests/daemon_status_stop.rs (4 -> 1)
- `status_without_a_daemon_reports_not_running_and_creates_nothing`, `stop_without_a_daemon_fails_with_the_not_running_kind`, `status_with_a_daemon_reports_its_state_and_leaves_it_running`, `stop_is_observable_in_the_next_status` -> `status_and_stop_answer_without_starting_and_the_stop_is_observable`.

### crates/hand/tests/foreground.rs (2 -> 1)
- `foreground_serves_until_stopped_and_writes_diagnostics_to_stderr`, `foreground_is_refused_while_a_daemon_answers` -> `foreground_serves_until_stopped_and_is_refused_while_a_daemon_answers` (serve case first, then the detached-daemon refusal on the same sandbox).

### crates/hand/tests/device_list.rs (3 -> 2)
- `device_list_lazy_spawns_a_daemon_and_prints_only_the_list` + `device_list_lazy_reuses_an_already_running_daemon` -> `device_list_lazy_starts_then_reuses_one_daemon`.
- Kept: `device_list_lazy_refuses_a_daemon_answering_elsewhere` (`cfg(unix)`).

### crates/hand/tests/windows_* (23 -> 8)
- `windows_console`: 5 classification tests -> `every_probe_outcome_is_classified` (5 rows); `a_console_attachment_carries_typed_bytes_and_exits_cleanly` + `the_exit_sequence_finishes_a_delivery_the_daemon_already_issued` -> `a_console_attachment_carries_typed_bytes_and_finishes_its_delivery` (two cases, each with its own `Console` and `State` shutdown); `a_pseudo_console_starts_a_client` kept.
- `windows_daemon`: 3 start-handling tests -> `a_start_hands_over_nothing_and_reaps_what_it_started`; 3 recording/mismatch tests -> `a_start_records_itself_and_never_shadows_another_daemon` (each case creates and shuts down its own `State`/`LocalAppData`).
- `windows_attach`: 2 closing-daemon cases -> `a_daemon_that_closes_ends_the_attachment`; refusal + bound + mid-message -> `a_daemon_that_neither_answers_nor_closes_cannot_hold_the_attachment` (each case still runs `attach_against`, which shuts its state down).
- `windows_skill`: 4 manual guards -> `the_manual_is_fixed_covers_the_tree_and_needs_no_locations`.

No test was deleted for lack of a survivor; no assertion was dropped. Two additions in service of the merge rule:
`ChannelStandIn`-style sequential stand-ins (the earlier stand-in is dropped before the next binds the same
endpoint) and a `type Check`/`type Rejection`/`type ProbeCase`/`type ReadCase` alias per file so clippy's
`type_complexity` stays quiet under `-D warnings`.

## INVENTORY — hand, Unix-only (Linux round 1)

Format: original test → merged test (`case` label). No case was dropped; there is no
removed→survivor mapping other than the download row noted below.

## `crates/hand/src/client.rs` (Unix `mod tests`, 13 → 4)

| Original | Merged test / case |
| --- | --- |
| `daemon_error_preservation_keeps_kind_message_and_hint` | `daemon_errors_arrive_as_payloads_or_as_local_failures` / "a structured payload" |
| `daemon_error_preservation_leaves_a_decode_failure_local` | same / "a line this build cannot decode" |
| `daemon_error_preservation_without_data_stays_unstructured` | same / "an error without data" |
| `lease_requests_share_one_connection_and_advance_their_ids` | `a_lease_session_carries_every_request_on_one_connection` / "advancing ids on one connection" |
| `lease_payloads_round_trip_exactly` | same / "payloads and results" |
| `a_lost_answer_finishes_the_session_without_reconnecting` | `an_unattributable_answer_ends_the_session_without_reconnecting` / "a lost answer" |
| `an_answer_for_another_request_finishes_the_session` | same / "an answer for another request" |
| `an_unreadable_answer_finishes_the_session` | same / "an unreadable answer" |
| `an_unstructured_error_answer_finishes_the_session` | same / "an error without its payload" |
| `a_refused_lend_keeps_its_payload_and_is_not_retried` | `lease_ownership_survives_a_refusal_and_ends_with_the_session` / "a refused lend" |
| `dropping_the_session_closes_the_owning_connection` | same / "a dropped session" |
| `lease_connect_to_a_missing_endpoint_is_not_running` | same / "a missing endpoint" |
| `the_one_shot_helper_opens_a_connection_per_call` | same / "the one-shot helper" |

Fixtures stay per case: each row binds its own `StandIn` or `LeaseStandIn`, whose `Drop`
closes the handler thread and removes the socket. The four Windows named-pipe cases are
unchanged and remain host-distinct.

## `crates/hand/src/download.rs` (4 → 2)

| Original | Survivor |
| --- | --- |
| `a_signal_death_is_named_on_unix` | removed as a standalone test; `status_message(.., fabricated(9))` "killed by signal 9" is the Unix-only row of `a_status_is_reported_the_way_this_host_reports_it` |
| `a_status_is_reported_the_way_this_host_reports_it` | kept (exit-code row, "exited with status 1", no signal claim) |
| `a_windows_status_never_claims_a_signal` (folded in the Windows round) | Windows rows of the same table, unchanged here |
| `a_programmer_that_exits_non_zero_fails_as_device_provision_failed` (Windows-only) | unchanged |

## `crates/hand/tests/channel_attach.rs` (13 → 5)

| Original | Merged test / case |
| --- | --- |
| `attach_replays_then_streams_live_raw` | `attach_output_and_record_keep_their_bytes` / "the replay and live bytes" |
| `attach_sends_stdin_without_adding_a_line_ending` | same / "stdin as raw notifications" |
| `attach_record_truncates_and_keeps_received_bytes` | same / "a truncated record" |
| `attach_json_and_record_keep_stdout_and_file_apart` | same / "JSON mode with a record" |
| `end_of_input_ends_after_the_bounded_wait` | `end_of_input_is_closed_refused_or_bounded` / "a daemon that never closes" |
| `end_of_input_waits_for_the_daemon_to_close` | same / "a daemon that closes" |
| `end_of_input_ends_at_a_refusal_without_waiting_for_the_bound` | same / "a daemon that refuses the announcement" |
| `end_of_input_inside_a_message_is_a_failure` | same / "a notification cut off by the bound" |
| `attach_broken_stdout_pipe_detaches_quietly` | `attach_failures_are_quiet_forwarded_or_local` / "a broken stdout pipe" |
| `attach_mid_stream_error_is_structured_and_exits_nonzero` | same / "a daemon error mid-stream" |
| `attach_malformed_daemon_payload_is_a_local_failure` | same / "a non-conforming daemon line" |
| `attach_unusable_record_fails_before_the_request` | kept as its own test (only coverage of the pre-request failure) |
| `attach_clients_detach_independently` | kept as its own test (only two-client coverage) |

Each row creates its own `Sandbox` and `AttachStandIn` and ends with its own
`sandbox.shutdown()`.

## `crates/hand/tests/channel_attach_raw.rs` (12 → 7)

| Original | Merged test / case |
| --- | --- |
| `raw_mode_starts_before_replay` | `raw_mode_frames_and_ends_the_attachment` / "raw mode before replay" |
| `escape_prefix_passes_one_byte_through` | same / "the escape prefix" |
| `control_bytes_are_data_and_do_not_end_the_attachment` | same / "control bytes as data" |
| `exit_sequence_exits_zero_and_restores_the_terminal` | same / "the exit sequence" |
| `daemon_error_restores_the_terminal` | same / "a daemon error" |
| `sigint_during_a_raw_attachment_exits_130_and_restores_the_terminal` | `every_signal_restores_the_terminal` / row "attach-raw-sigint", SIGINT → 130 |
| `sigterm_during_a_raw_attachment_exits_143_and_restores_the_terminal` | same / "attach-raw-sigterm", SIGTERM → 143 |
| `sighup_during_a_raw_attachment_exits_129_and_restores_the_terminal` | same / "attach-raw-sighup", SIGHUP → 129 |
| `sigquit_during_a_raw_attachment_exits_131_and_restores_the_terminal` | same / "attach-raw-sigquit", SIGQUIT → 131 |
| `piped_stdin_is_byte_exact_and_eof_ends_the_attachment` | `a_piped_attachment_is_data_until_a_signal_ends_it` / "byte-exact input and end of file" |
| `sigterm_kills_a_piped_attachment_by_signal` | same / "SIGTERM with no handler" |
| `raw_attach_with_tail_record_and_json_keeps_their_meaning` | kept as its own test (only coverage of raw mode with `--tail`/`--record`/`--json`) |

Each signal row still goes through `assert_signal_restores`, which opens its own `Pty`
sandbox and shuts it down before the next row; every raw-mode row opens its own sandbox
and stand-in.

## `crates/hand/tests/lock_claim.rs` (5 → 2)

| Original | Merged test / case |
| --- | --- |
| `two_foreground_starts_leave_exactly_one_daemon` | `two_starts_racing_for_the_lock_leave_exactly_one_daemon` / "two foreground starts" |
| `two_simultaneous_detached_starts_both_succeed` | same / "two detached starts" |
| `a_daemon_answering_elsewhere_is_refused_instead_of_a_second_one` | `an_answering_daemon_outranks_every_other_endpoint_state` / "a daemon answering elsewhere" |
| `an_absent_empty_or_stale_record_is_not_an_error` | same / "an absent, empty or stale record" |
| `a_refused_directory_outranks_the_not_running_report` | same / "a refused runtime directory" |

Every row creates its own `Sandbox` (`lock-two`, `lock-two-detached`, `lock-elsewhere`,
`lock-states`, `lock-precedence`) and ends with its own checked shutdown.

## `crates/hand/tests/daemon_start.rs` (4 → 2)

| Original | Merged test / case |
| --- | --- |
| `start_from_nothing_reports_a_running_daemon` | `a_start_reports_the_daemon_it_runs` / "a start from nothing" |
| `start_is_idempotent_and_reports_the_same_daemon` | same / "a second start" |
| `a_child_that_exits_before_answering_is_a_timeout` | `a_detached_start_is_bounded_and_private` / "a child that exits before answering" |
| `a_detached_start_creates_private_directories_and_files` | same / "the directories and files it creates" |

Non-root guard kept (`start-timeout`, `lock-precedence` call out the root limitation).

## `crates/hand/tests/skill_manual.rs` (4 → 1)

| Original | Merged test / case |
| --- | --- |
| `every_help_command_group_is_named_in_the_manual` | `the_manual_names_the_commands_and_needs_no_state` / "the command groups" |
| `the_manual_states_the_contracts_and_the_lazy_start_set` | same / "the contracts and the lazy-start set" |
| `the_manual_is_stdout_only_and_fixed_for_a_build` | same / "stdout only and fixed for a build" |
| `the_manual_needs_no_daemon_state_or_hardware` | same / "no daemon state or hardware" |

Each row keeps its own sandbox (`skill-content`, `skill-contracts`, `skill-output`,
`skill-offline`) and its own `sandbox.shutdown()`.

## Later rounds (no case added or removed)

- Round 2 reworked every merged hand integration table so each case creates and checks its own fixture. Case names and the merged test that drives them are unchanged from the round-1 inventory above; only the fixture ownership moved into the case body.
- Round 2 split `cli_shape::every_rejected_invocation_exits_two_before_an_endpoint` into `channel_value_rejections_exit_two_before_an_endpoint` (nine channel-value rows) and `subcommand_and_removed_surface_rejections_exit_two_before_an_endpoint` (send, attach, set, device and removed-surface case bodies). Every original argument vector remains in one of the two.
- Round 3 restored the `actions.py` fixture and the no-endpoint assertion in `hand/tests/plugin_check.rs`; no case changed owner.
- The Linux compile fix in device_setup.rs changed one borrow and no case.
- Round 4 split `channel_attach_raw::every_signal_restores_the_terminal` back into four per-signal tests after a Linux full-workspace run timed one out under load; the helper, each case's own PTY fixture and every assertion are unchanged.
