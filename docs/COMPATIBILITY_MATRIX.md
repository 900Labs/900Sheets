# v0.5.0 compatibility matrix

This matrix ties public compatibility claims to deterministic tests. Existing v0.4.0 rows retain their release evidence. The original rows marked **Pass locally** were observed on 2026-07-11. The [2026-09-07 audit](audits/2026-09-07-product-readiness.md) records current integration results; the new regression IDs are listed below. Hosted workflow results remain release-time evidence and must be recorded for the tag before publication. Test IDs are Rust test names, Node test titles, or Playwright titles and can be selected directly with the commands shown.

## Product-readiness regression coverage

| Area | Exact regression ID | Scope |
| --- | --- | --- |
| Shared/deep dependency graph | `cycle_check_visits_shared_dependency_subgraphs_once`, `cycle_check_handles_deep_chains_without_recursive_stack_growth` | Iterative traversal bounds graph work and call-stack use. |
| Desktop calculation | `repeated_formula_dependencies_are_evaluated_once_per_read`, `deep_formula_chains_and_work_budget_exhaustion_return_errors` | Memoization, freshness and explicit calculation budgets. |
| Calculation determinism and payload copies | `formula_snapshot_limits_are_deterministic_across_insertion_orders`, `formula_value_copy_budget_bounds_cached_arrays_and_text` | Coordinate-ordered snapshots and bounded cumulative string/array copies. |
| Formula parser limits and percentage | `formula_size_and_token_limits_are_enforced_before_parsing`, `deeply_nested_grammar_and_expression_trees_are_rejected`, `percentages_work_as_postfix_values_in_arithmetic` | Safe parsing limits and spreadsheet postfix percent. |
| Function resource boundaries | `oversized_text_functions_reject_before_allocating_output`, `text_function_boundaries_preserve_unicode_and_empty_results`, `numeric_work_limits_reject_huge_inputs`, `date_resource_bounds_cover_all_conversion_entry_points`, `concatenation_rejects_oversized_results_before_output_allocation` | Function-internal loops/output allocation and `&` cannot bypass expression limits. |
| Ordinary calculations and overflow | `factorial_and_fixed_normal_boundaries_remain_supported`, `combinatorial_fast_paths_and_repetition_counts_are_correct`, `integer_function_extremes_return_errors_without_panics` | Common/boundary values, permutation-with-repetition semantics and checked integer arithmetic. |
| Malformed CSV candidate safety | `malformed_quotes_are_rejected_instead_of_silently_changing_data`, `malformed_csv_leaves_pending_workbook_unchanged` | Invalid quoted input is rejected without partial live mutation. |
| Blank cell formats | `sheet_snapshot_preserves_blank_formats_without_duplicate_cells`, `formatting an empty cell remains visible in controls before entering data` | Sparse style-only coordinates reach UI and retain formatting on save/reopen. |
| Evaluated numeric results | `snapshot_numeric_values_use_calculated_numbers_before_display_formatting`, `selection statistics and numeric conditional rules use evaluated values before display formatting` | Raw numeric values are independent of formatted display; formula statistics/rules work. |
| Recovery deferral/failure | `deferring a startup recovery preserves it while restoring another`, `a failed startup recovery remains available after opening a blank workbook` | Deferred or failed snapshots are retained for explicit manager actions. |
| Replacement history controls | `successful workbook replacements clear undo and redo controls` | Successful native Open and New clear stale frontend Undo/Redo availability after backend history resets. |
| Formula clipboard | `copies relative, absolute, and mixed references independently`, `formula copy rebases mixed references even when system clipboard reads succeed` | Supported A1 translation survives the system-clipboard read path. |
| Atomic cut | `cut keeps the source until paste succeeds and the complete move undoes together`, `a cut paste backend failure restores source and destination and allows retry`, `a failed post-commit move refresh can be retried without moving twice` | Rollback before commit and view recovery after commit. |
| Delayed clipboard reads | `delayed paste cannot consume a later cut after denied read`, `delayed paste cannot consume a later cut after equal text`, `a later paste supersedes a delayed paste even when its destination already matches` | An older read cannot consume a newer clipboard action. |
| Edits during Paste | `delayed paste preserves a committed destination edit and a deliberate retry works`, `delayed paste preserves a newer inline editor draft`, `delayed paste preserves a newer formula bar draft` | A pending read preserves later edits and allows a deliberate retry. |
| Cut in formula workbooks | `cut moves the title in the School Budget template without changing formulas`, `move_preserves_literal_text_and_blanks_in_a_formula_workbook`, `overlap validates the final nonblank value in a required source cell` | Starter templates, original cell types, blank overwrites and final validation. |
| Totals and move limits | `school_budget_move_keeps_the_planned_total_and_each_remaining_amount`, `move_coordinate_limit_counts_the_union_and_additional_rewritten_formulas` | Recalculation and the 200,000-coordinate boundary including dependent cells. |
| Formula references after a move | `overlapping_move_retargets_once_across_sheets_undo_redo_and_native_reopen`, `whole_range_moves_without_retargeting_local_references_on_other_sheets`, `qualifier_matching_uses_workbook_names_and_preserves_lexical_text` | Direct references, whole ranges, sheet qualifiers, undo, redo and native reopen. |
| Stale cut | `cut rejects a replacement row even when its value matches the deleted source`, `undo invalidates a cut without turning it into a plain paste`, `cut rejects a Goal Seek input write even if the new value has the same digits`, `a source changed outside the loaded view is rejected at the native move` | A stale cut cannot erase a replacement cell. |
| Backend cut preconditions | `guarded_move_rechecks_source_and_allows_unrelated_formulas_inside_candidate`, `guarded_move_rejects_changed_sheet_locked_destinations_and_invalid_coordinates`, `rejected_move_cannot_publish_partial_writes_or_add_undo_history` | Source, bounds, locks, partial ranges, dynamic references and cycles are checked before committing. |
| Sort and calculation | `school_budget_sort_survives_history_reopen_and_recalculation`, `formula_keys_use_calculated_numbers_in_both_directions_and_keep_ties_stable`, `computed_nonfirst_column_tracks_each_record_and_qualified_absolute_reference` | Row amounts, ties, typed formula results, totals, format, Undo, Redo and native reopen. |
| Sort and lookup | `ascending_formula_text_sort_preserves_approximate_vlookup`, `case_only_formula_ties_keep_the_first_exact_vlookup_match`, `sort_text_preserves_case_only_ties_in_both_directions` | Literal and calculated text use the lookup order, preserving case-only ties in both directions. |
| Unchanged sort | `unchanged_sort_reports_no_edit_and_preserves_undo_and_redo`, `quick sort leaves an already ordered saved workbook unchanged`, `Sort Range leaves an already ordered saved workbook unchanged`, `unchanged sort preserves dirty history and a pending Cut` | Save status, recovery, Undo, Redo and pending Cut survive an unchanged order. |
| Sort references | `partial_sort_preserves_targets_outside_selection_and_on_other_sheets`, `sort_cannot_silently_switch_a_relative_reference_to_another_record`, `sort_keeps_a_relative_range_when_all_its_rows_move_together`, `unsafe_sorts_reject_atomically` | Stationary inputs, ambiguous record links, cycles, errors, volatile dependencies and changed keys. |
| Sort controls | `Sort Range uses the chosen column and order, excludes a header and undoes once`, `Sort Range compact controls handle wide ranges, invalid choices and cancellation`, `quick sort uses the first column and retries a failed refresh without sorting twice` | Column and header choices, wide ranges, cancellation and view recovery. |
| Duplicate removal | `duplicate_record_moves_formula_and_format_through_history_and_native_reopen`, `selected_keys_keep_first_record_and_preserve_typed_text`, `key_types_and_exact_formula_text_remain_distinct` | Record amounts, direct formats, text types, first match, Undo, Redo and native reopen. |
| References during removal | `consecutive_kept_rows_rebase_together_and_external_references_stay_fixed`, `ambiguous_stationary_formula_is_rejected_atomically`, `cyclic_formula_reference_cannot_silently_change_input`, `moving_formula_with_partially_absolute_range_is_rejected` | Runs of kept rows, external coordinates, mixed ranges and rollback. |
| Duplicate controls | `Remove Duplicates previews selected keys and sends the header-excluded range`, `Remove Duplicates compact preview with no matches and cancellation does not mutate`, `Remove Duplicates retries a failed refresh without removing twice` | Preview, validation, cancellation, header exclusion and read-only retry. |
| Numeric filters | `snapshot_numeric_values_use_calculated_numbers_before_display_formatting`, `numeric filters use evaluated numbers and preserve header through undo, redo, save and reopen`, `numeric filters distinguish zero from blank and reject invalid thresholds without changing the filter` | Native numeric projection, formatted values, blanks, typed text, threshold validation and simulated desktop history and persistence. |
| Filter controls | `Filter retries in the same dialog after a pending edit fails`, `Filter supports wide ranges and Remove Duplicates protects hidden rows` | Retry, column letters and hidden rows. |
| Filtered editing | `Filtered selection copies and summarizes only visible cells`, `Filtered selection rebases formulas from and to their actual visible rows`, `Filtered selection pastes external rows into visible cells in one undo step` | Selection totals, system clipboard text, formula translation and visible destinations. |
| Hidden row protection | `hidden_targets_reject_entire_value_and_format_batches`, `move_rejects_hidden_source_destination_and_formula_rewrites_atomically`, `sort_rejects_hidden_rows_without_changes_and_sorts_disjoint_rows` | Native commands reject hidden edits before changing the workbook or history. |
| Filtered history | `sparse_filtered_paste_preserves_hidden_row_through_history_and_reopen`, `Filtered selection Backspace clears only visible cells through undo, redo and reopen` | A sparse edit preserves hidden values, formulas, direct formatting and filter metadata. |
| Find and Replace | `Find and Replace labels a hidden match and does not redirect selection or clear the filter`, `Find and Replace does not reuse results from a different sheet`, `Find and Replace keeps keyboard shortcuts inside the dialog during a slow search` | Hidden matches, sheet changes and keyboard focus during delayed reads. |
| Replacement refresh | `Find and Replace keeps the active formula bar synchronized after Replace All`, `Find and Replace blocks editing after a committed replacement fails to refresh and retries without another mutation` | The active cell and formula bar agree after a replacement or a retry. |
| Replacement scope and history | `scoped_replacement_preview_counts_changes_and_uses_authoritative_hidden_rows`, `replace_next_changes_one_occurrence_and_undoes_and_redoes_once`, `replacement_preview_and_commit_share_the_full_history_budget` | Typed changes, filtered ranges, single-occurrence history and serialized undo limits. |
| Replacement validation | `replacement_checks_saved_rules_at_preview_and_again_before_writing`, `replacement_validates_literal_input_before_number_conversion`, `Find and Replace sends saved validation rules and recovers after a rejected edit` | A rejected replacement identifies the cell and leaves the whole batch unchanged. |
| Required values and history | `validation_regression_required_list_rejects_entire_delete_batch`, `filtered_value_edits_keep_rules_through_undo_redo_and_reopen`, `validation: sparse deletion skips filtered required cells` | Native preflight, filtered targets, empty history on rejection and continued enforcement after reopen. |
| Text and numeric codes | `validation_regression_range_counts_text_length_in_utf16`, `batch_keeps_numeric_spelling_under_literal_rules`, `replacement_keeps_allowed_numeric_spelling_as_text` | Unicode length, leading zeros and typed numbers. |
| Validation controls | `validation: selecting a saved rule validates with its actual settings`, `validation: list choices respect overlapping rules, including a hidden dropdown`, `validation: a delayed read cannot report results for another rule` | Simulated desktop commands verify rule selection, shared constraints and stale results. |
| Rule updates and formula behavior | `permissive_length_rule_keeps_numbers_numeric_for_formulas`, `validation: large imported rules allow metadata updates without a dense scan`, `validation: imported formula limits survive a label change without claiming success` | Permissive length rules keep numeric values numeric. Metadata edits preserve large ranges and imported bounds. |
| XLSX dropdown settings | `international_validation_rules_roundtrip_with_ooxml_dropdown_flags` | Worksheet XML and reimport cover visible and hidden dropdowns, required entries, international text and a text length limit. |
| Blank replacements | `replacing_all_contents_clears_value_and_preserves_format`, `empty_replacement_clears_the_cell_through_undo_redo_and_reopen` | Both modes preserve formatting and the expected ISBLANK and COUNTA results through native reopening. |
| Structural metadata and drafts | `structural edits reject named range metadata before dispatch and preserve it`, `structural commands flush the formula bar draft before changing coordinates`, `structure guard identifies every coordinate-bearing feature without changing it` | Unsupported coordinate metadata remains intact and active drafts commit before structural mutation. |
| Structural edit metadata protection | `structural_edits_reject_sheets_with_comments_or_lock_overrides`, `ordinary_structural_edits_work_when_another_sheet_has_comments_and_locks`, `structural edits show the backend rejection message when comments cannot be preserved` | Row and column edits reject sheets with comments or cell lock overrides before mutation, preserve cells/metadata/history on rejection, and leave other sheets editable. |
| Small-screen controls | `workbook controls remain usable at 800x500`, `workbook controls remain usable at 1024x768`, `workbook controls remain usable at 1280x720` | Browser geometry and primary-control reachability; native accessibility remains separate. |
| Offline UI | `local first-run template editing and save state work with browser networking offline` | Mocked-backend first-run/edit/save without outbound requests after local assets load; not installer proof. |
| Resource guard | `scripts/check-resource-budgets.mjs` | Full frontend output size budgets and explicit Windows offline runtime setting. |

## File and application compatibility

| Area | Result | Test or fixture ID | What it proves |
| --- | --- | --- | --- |
| XLSX basic import and export | Pass | `export::tests::test_export_import_roundtrip`, `import::tests::test_import_minimal_xlsx` | Supported cells and workbook packages can be exported and reopened. |
| XLSX cell text escaping | Pass locally | `cell_control_characters_and_literal_escapes_roundtrip`, `literal_escape_prefix_adjacent_to_encoded_characters_roundtrips`, `inline_runs_decode_independently_and_charge_decoded_bytes`, `invalid_xml_in_formula_is_rejected` | Form feeds, carriage returns, NUL, literal escape markers, and `_xHHHH` prefixes adjacent to encoded characters survive export and import. Rich-text runs decode separately, and XML-invalid formula text blocks export. |
| XLSX formulas with cached values | Pass | `import::tests::test_formula_with_cached_value_preserves_formula` | Formula text is retained when Excel-style cached values are present. |
| XLSX shared formulas | Pass | `import::tests::test_shared_formula_followers_are_expanded` | Shared-formula followers are expanded from their master record. |
| XLSX sheet ordering | Pass | `import::tests::test_sheet_relationship_ids_control_worksheet_mapping` | Workbook relationship IDs, not archive order, select worksheet parts. |
| XLSX styles and formatted blanks | Pass | `export::tests::test_export_import_preserves_complete_styles_and_formatted_blank_cells` | Supported fonts, fills, alignment, wrapping, borders, number formats, and styled empty cells survive an internal round trip. |
| XLSX cross-sheet formula text | Pass | `export::tests::test_cross_sheet_formula_roundtrip_preserves_quoted_absolute_reference` | Quoted sheet names and absolute references survive export and import. |
| XLSX validation subset | Pass locally | `export::tests::validation_fields_and_xml_escaping_roundtrip_exactly`, `import::tests::multiple_sqref_ranges_become_separate_sheet_scoped_rules` | Supported validation fields, XML escaping, and multiple sheet-scoped ranges are represented without silent field loss. |
| XLSX conditional-formatting subset | Pass locally | `export::tests::user_visible_conditional_format_types_roundtrip_without_silent_loss`, `import::tests::differential_format_boolean_false_values_remain_false` | Supported rule types and differential formatting survive an internal document round trip. |
| XLSX feature rejection | Pass locally | `export::tests::export_rejects_feature_mapping_mismatches_invalid_ranges_and_unsupported_rules`, `import::tests::feature_range_lists_are_bounded_before_unbounded_collection` | Invalid mappings and unsupported rules fail explicitly, and feature ranges are bounded before collection. |
| Complex structural reference persistence | Pass locally | `export::tests::structural_edits_preserve_complex_formula_rewrites_through_xlsx` | Supported rewritten absolute, mixed, quoted cross-sheet, and string-literal formula forms survive XLSX export and import. |
| Desktop XLSX feature identity | Pass locally | `tests::xlsx_features_follow_imported_sheet_stable_ids` | Imported worksheet features remain attached to the relationship-selected sheet's stable identity through desktop metadata mapping. |
| LibreOffice external round trip | Pass locally; required in CI | `libreoffice_can_open_and_resave_exported_workbook` | A generated workbook with data, formulas, formatting, validation, conditional formatting, and an identifiable Calc text-escape overlap is re-saved by LibreOffice and imported again. CI fails if LibreOffice is unavailable. |
| Microsoft Excel desktop round trip | Pass on Mac | [Sprint 18 round-trip results](sprints/sprint-18.md#excel-for-mac-round-trip) | The synthetic fixture passed in Excel 16.115 on macOS 27.2 with the Sprint 18 debug build. Excel is not run in CI. |
| Native v0.3 compatibility | Pass | `native::tests::native_import_remaps_legacy_zero_ids_without_colliding_with_explicit_ids` | Legacy native sheets without current stable IDs receive safe, noncolliding identities. |
| Native cross-sheet persistence | Pass | `native::tests::native_roundtrip_preserves_cross_sheet_formula_text_and_stable_ids` | Cross-sheet formula text and stable sheet identity survive native save and reopen. |
| Native feature persistence | Pass | `native::tests::native_roundtrip_preserves_feature_metadata`, `tests::native_metadata_scopes_backend_features_by_stable_sheet_id` | Supported metadata remains scoped to stable sheet identities. |

Run the file-format evidence with:

```bash
cargo test -p sheets-xlsx
cargo test -p sheets-json
```

## Formula and dependency compatibility

| Area | Result | Test ID | What it proves |
| --- | --- | --- | --- |
| Quoted and bounded references | Pass | `ast::tests::test_parse_quoted_and_bounded_refs` | Escaped quotes, `$` markers, last valid row and column, and invalid cross-sheet range endpoints are handled. |
| Cross-sheet tokenization | Pass | `tokenizer::tests::test_tokenize_cross_sheet_references` | Simple, quoted, escaped, absolute, and invalid references tokenize deterministically. |
| Cross-sheet evaluation | Pass | `evaluator::tests::test_eval_qualified_cell_and_range_refs` | Qualified ranges provide values to functions. |
| Rectangular lookups | Pass locally | `rectangular_lookups_honor_mode_and_duplicate_boundaries`, `rectangular_lookups_handle_typed_keys_text_and_blanks`, `rectangular_lookups_reject_invalid_modes_dimensions_and_unsorted_keys` | Both lookup directions handle exact and sorted approximate modes, type distinctions, duplicate keys, and invalid input. |
| Workbook dependent refresh | Pass | `tests::workbook_provider_evaluates_cross_sheet_chain_and_reflects_source_edits` | Workbook-wide graph validation resolves a dependent chain across worksheets, and a source edit is reflected when those formulas are refreshed. |
| Cross-sheet cycle safety | Pass | `dependency::tests::cross_sheet_cycle_is_rejected_and_rolled_back`, `tests::dependency_rebuild_rejects_cross_sheet_cycle` | Cycles are rejected without leaving an invalid graph or workbook. |
| Formula reference budget | Pass | `ast::tests::huge_reference_expansion_returns_explicit_budget_error`, `dependency::tests::huge_range_dependency_is_rejected_without_materialization`, `evaluator::tests::test_huge_range_is_rejected_before_materialization` | Ranges above 100,000 expanded references fail before materialization in reference collection, graph construction, and evaluation. |

Run the formula evidence with:

```bash
cargo test -p sheets-formula
cargo test -p sheets-desktop --lib
```

## Transactions, undo, and recovery

| Area | Result | Test ID | What it proves |
| --- | --- | --- | --- |
| Atomic workbook transaction | Pass | `tests::mutation_without_transaction_is_rejected_and_live_state_is_unchanged`, `tests::failed_multi_delta_restore_does_not_partially_mutate_or_move_history` | Mutations require a transaction and failed restore does not partially change state or history. |
| Small value edits | Pass locally | `tracked_batch_matches_full_validation_and_history_across_sheets`, `tracked_batch_rejects_late_failure_without_partial_writes_or_history`, `oversized_batch_and_formula_clear_fall_back_to_full_transaction` | Tracked edits match full comparison for cross-sheet recalculation and undo. Invalid batches leave no partial edits. Formula changes and large batches use full validation. |
| Incremental recalculation | Pass locally | `refresh_delta_matches_full_snapshot_with_cross_sheet_dependencies_and_clears`, `refresh_delta_preserves_transitions_into_and_out_of_shared_value_budget`, `flat_refresh_checks_shape_and_input_types_in_both_versions` | Changed projections agree with the full sheet across clears, formula chains and shared evaluation limits. |
| Refresh limits | Pass locally | `refresh_delta_bounds_work_with_100000_values_and_10000_formulas`, `refresh_delta_falls_back_for_volatile_formulas_and_oversized_payloads` | A batch of 1,000 inputs returns 2,000 cells with one undo. Volatility and excess response size trigger a full read. |
| Rendered edits | Pass locally | `incremental single edit updates dependent display without fetching the sheet again`, `incremental bulk paste clears cells and undoes as one transaction without a refresh`, `a failed snapshot forces the next patch to reload the entire sheet` | The grid updates from a small response only when it has a valid baseline. |
| Renamed sheet references | Pass locally | `rename_rewrites_qualified_formula_references_and_quotes_new_name`, `renaming refreshes the selected formula and copied references after an unrelated edit`, `a failed read after rename can be retried without losing rewritten formulas` | The formula bar and clipboard use the rewritten references. A failed read can be retried without renaming twice. |
| Tab double-click | Pass locally | `double-click renames Sheet2 during a slow sheet read`, `double-click near the right edge of a tab opens rename without deleting it (0 ms read)` | Rename works on the active tab and when switching sheets. The Delete button stays outside the double-click target. |
| Pending edits | Pass locally | `a rejected commit never publishes its calculated results`, `a later edit remains visible while an earlier delta resolves` | A rejected edit leaves dependent values and undo history intact. A delayed response preserves newer input. |
| Sheet identity and retry | Pass locally | `batch_edit_rejects_stale_sheet_position_before_pending_mutation`, `typing cannot overwrite hidden cells during a switch or after a failed sheet load` | Stale positions fail before writing. Retrying loads the original values and restores editing. |
| Progress display | Pass locally | `slow native save shows progress and clears it after saving`, `slow bulk update shows progress and cleans up after failure`, `slow bulk update shows progress and cleans up after success` | The task label clears on both outcomes. |
| Edit queue recovery | Pass locally | `queue recovers when the error handler throws synchronously`, `queue recovers when the error handler rejects asynchronously`, `flush excludes failures enqueued after its boundary` | Later edits can proceed. A flush reports the earliest outstanding edit failure in its batch even when reporting the error also fails. |
| Cross-feature undo and redo | Pass | `tests::one_transaction_undoes_and_redoes_cell_format_and_metadata_together`, `tests::feature_only_transaction_restores_comments_on_undo_and_redo` | Data, formatting, metadata, and comments restore together. |
| History budgets | Pass | `tests::budget_overflow_keeps_live_state_and_history_unchanged`, `tests::aggregate_history_eviction_obeys_count_and_byte_budgets`, `tests::serialized_history_size_counts_large_cell_format_name_and_sheet_payloads` | Per-transaction rejection is atomic and aggregate eviction honors exact serialized cost. |
| Range lock bounds | Pass locally | `tests::lock_range_rejects_invalid_and_oversized_selections_and_preserves_overrides`, `tests::lock_range_success_persists_through_transaction_and_undo` | Lock and unlock commands enforce ordering, grid bounds, and the 200,000-cell limit before mutation and preserve overrides on rejection. |
| View and print metadata | Pass | `tests::view_and_print_metadata_roundtrip_through_undo_and_redo`, `view and print settings are dirty, undoable, and included in save and recovery metadata` | Gridlines, page size, and orientation mark the workbook dirty, move through undo and redo, and enter native save and recovery metadata. |
| Recovery write and replacement | Pass | `tests::recovery_store_discovers_restores_discards_and_never_touches_source`, `tests::failed_recovery_write_retains_last_good_snapshot`, `tests::overlapping_recovery_writes_are_complete_and_leave_no_temp_files` | Recovery files stay separate, failed writes preserve the prior snapshot, and overlapping writes serialize cleanly. |
| Recovery hardening | Pass | `tests::recovery_store_rejects_symlink_root_and_target`, `tests::corrupt_recovery_is_quarantined_from_discovery`, `tests::failed_cleanup_retires_snapshot_from_discovery_and_is_retryable` | Symlink targets are rejected, corrupt snapshots are quarantined, and failed cleanup cannot reappear as a current recovery. |
| Multiple startup recoveries | Updated coverage | `restoring one recovery preserves every unselected snapshot`, `deferring a startup recovery preserves it while restoring another` | Restore preserves unselected snapshots; Cancel retains a snapshot for later. |
| Cleanup retry identity | Pass | `replacement cleanup failure retains identity and Save retries cleanup`, `save cleanup failure is visible and retryable under the same recovery identity` | Cleanup failures remain visible and retry under the same recovery identity. |
| Configurable recovery timing | Pass locally | `changing the delay reschedules a pending write without duplicating it`, `changing the delay preserves serialization with an in-flight write`, `rejects invalid configurable delays` | A timing change invalidates pending work safely, preserves serialized writes, and rejects invalid settings. |
| Edit during native save | Pass locally | `an edit committed during a slow save remains dirty and recoverable`, `formatting committed during Save stays dirty even while its refresh is blocked` | Changes after the captured version remain dirty. |
| Save while edits settle | Pass locally | `save includes a second edit queued while the first commit is pending`, `a save overlapping a failed paste cannot report success and paste can retry immediately` | Save waits for overlapping edits and reports a failed paste. |
| Replacement during native save | Pass locally | `New waits for a slow save to capture the original workbook` | A replacement waits for the save worker. Reopening the file restores the original workbook. |
| Rotating native backups | Pass locally | `tests::native_backup_store_rotates_per_document_and_keeps_private_files`, `tests::failed_backup_write_and_rotation_never_remove_last_good_backup`, `tests::native_backup_store_rejects_symlink_root_and_target` | Backups are private and document-scoped, retain five versions, preserve the last good version on failure, and reject unsafe filesystem targets. |
| Backup selection | Pass locally | `scoped_backups_skip_unrelated_decoding_and_preserve_invalid_entries` | Rotation skips unrelated backup files and excludes malformed or mismatched entries from the five retained versions. |
| Atomic native save | Pass locally | `tests::atomic_native_write_replaces_existing_file_and_cleans_unique_temporary_files`, `tests::interrupted_native_write_retains_last_good_file`, `tests::atomic_native_write_rejects_symlink_target` | Primary native saves replace atomically, preserve the prior file after an interruption, and reject unsafe targets. |
| Candidate restore validation | Pass locally | `tests::invalid_native_restore_leaves_live_workbook_unchanged` | A malformed backup or native restore candidate cannot partially replace live workbook state. |
| Windows and Linux backend gate | Configured | `.github/workflows/ci.yml`, job `recovery-platform-checks` | The complete desktop library suite is configured to compile and run on `ubuntu-latest` and `windows-latest`. |

Run the local recovery and UI evidence with:

```bash
cargo test -p sheets-desktop --lib
npm run test:unit --prefix apps/desktop
npm run test:e2e --prefix apps/desktop
```

## Grid, export, onboarding, and accessibility

| Area | Result | Test ID | What it proves |
| --- | --- | --- | --- |
| Full-bound Go To | Pass locally | `Go To reaches the maximum grid address with a bounded DOM`, `Go To accepts ranges and rejects addresses outside the workbook bounds` | Navigation reaches `XFD1000000`, accepts bounded ranges, rejects invalid addresses, and keeps the rendered DOM bounded. |
| Virtualized keyboard focus | Pass locally | `grid uses one keyboard focus target across virtualized navigation and zoom` | Keyboard navigation and zoom retain one grid focus target across window changes. |
| Localized grid labels | Pass locally | `locale setting persists verified grid accessibility labels` | English, Swedish, and Spanish settings persist and update the verified grid labels. |
| Dense operation budget | Pass locally | `dense operations fail quickly for selections above the shared safety budget` | Dense frontend operations reject a full-grid selection before enumerating its coordinates. |
| Pivot grand totals | Pass locally | `pivot_totals_use_source_values_for_unequal_groups`, `pivot_totals_respect_filters_sparse_cells_zero_and_negatives`, `pivot_preview_and_committed_sheet_have_correct_grand_totals` | Average, Min, Max and Product use the filtered source values for each field. The preview and generated sheet agree. |
| Pivot numeric overflow | Pass locally | `product_zero_after_overflow_and_non_finite_results`, `pivot_product_overflow_rejects_preview_and_sheet_without_partial_state` | A zero factor makes the product zero even after intermediate overflow. Nonfinite results stop preview and sheet creation without leaving a partial sheet. |
| Pivot validation and output bounds | Pass locally | `pivot_validation_rejects_invalid_selections_before_processing`, `pivot_output_limit_rejects_large_distinct_groups`, `pivot_output_validation_rejects_large_or_out_of_bounds_sheet_writes`, `pivot_sheet_rejects_output_above_limit_without_creating_a_partial_sheet`, `pivot_sheet_rejects_invalid_selection_without_creating_a_partial_sheet`, `pivot_sheet_creation_still_commits_expected_result` | Pivot requests validate range, header, and fields before scanning; output is bounded before allocation or sheet writes; rejected pivots leave no partial sheet. |
| Export preflight | Pass locally | `export_preflight::tests::sparse_high_coordinate_csv_is_blocked_before_materialization`, `export_preflight::tests::xlsx_reports_sparse_extent_without_applying_a_dense_limit`, `export_preflight::tests::json_compares_each_sheet_to_its_per_sheet_backend_limit`, `export_preflight::tests::explicit_pdf_print_area_ignores_unrelated_far_cell` | Dense exporters apply the correct bounds before materialization, while XLSX reports sparse coordinates and PDF respects an explicit print area. |
| Starter-template catalog | Pass locally | `catalog includes the four community starter templates`, `catalog uses only invented, publishable examples`, `template cells are rebased when inserted away from A1` | The four public templates contain invented data and formulas rebase at the insertion point. |
| Local first-run state | Pass locally | `first-run completion is local, explicit, and repeatable`, `first-run helpers stay usable when storage is unavailable`, `first run offers local templates and records completion without an account` | First-run completion stays local, the guide remains usable when preference storage is unavailable, and the UI inserts a template without an account. |

## Distribution workflow

| Area | Result | Test or workflow ID | What it proves |
| --- | --- | --- | --- |
| Release workflow structure | Static validation passed | `scripts/verify-release-workflow.sh`, `.github/workflows/release.yml` | The configured jobs enforce version-matched annotated tags, source gates, artifact checksums, provenance, and publication prerequisites. |
| macOS signing and notarization | Hosted release gate pending | `macos-app`, `publish-release` | Publication is configured to require Developer ID signing, accepted notarization, stapling, and verification. The source tree alone does not prove those hosted steps ran. |
| Windows package smoke | Hosted release gate pending | `windows-installer`, step `Smoke install and uninstall package` | The hosted job is configured to install the NSIS package silently, check its version, and uninstall it before upload. The source tree alone does not prove the hosted run succeeded. |
| Microsoft Excel desktop | Pass on Mac | [XLSX compatibility check](XLSX_COMPATIBILITY_CHECK.md) | Manual observations use an invented fixture and remain scoped to the recorded Excel version and platform. |

## Historical release-prep totals

| Suite | Result |
| --- | --- |
| Rust workspace | 501 passed locally |
| Frontend unit | 21 passed locally |
| Playwright Chromium | 32 tests defined; final release run pending |
| Svelte and TypeScript diagnostics | 0 errors, 0 warnings locally |

Counts are a local release-prep snapshot, not a substitute for running the complete gate or hosted platform jobs. A later patch may add tests without changing compatibility.
