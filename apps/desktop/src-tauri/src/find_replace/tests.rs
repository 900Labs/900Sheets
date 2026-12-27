use super::*;
use crate::{
    abort_transaction, begin_transaction, commit_transaction, commit_transaction_with_budget,
    restore_history_transaction, tests::test_state, CellComment,
};
use sheets_core::format::CellFormat;
use sheets_validation::{DataValidation, ValidationOperator};

fn test_sheet_stable_id(state: &AppState) -> String {
    state
        .workbook
        .lock()
        .unwrap()
        .sheet(0)
        .unwrap()
        .stable_id()
        .to_string()
}

fn test_replace_request<'a>(
    stable_id: &'a str,
    find: &'a str,
    replace: &'a str,
) -> ReplaceRequest<'a> {
    ReplaceRequest {
        sheet_id: 0,
        stable_id,
        find,
        replace,
        match_case: true,
        scope: FindScope::default(),
    }
}

fn test_replace_all(
    state: &AppState,
    find: &str,
    replace: &str,
    match_case: bool,
    count: usize,
) -> Result<usize, String> {
    let stable_id = test_sheet_stable_id(state);
    let mut request = test_replace_request(&stable_id, find, replace);
    request.match_case = match_case;
    replace_in_transaction(
        state,
        &request,
        ReplaceMode::All(ReplaceCounts {
            count,
            hidden_count: 0,
        }),
        MAX_TRANSACTION_CELLS,
        MAX_TRANSACTION_BYTES,
    )
}

#[test]
fn replace_all_is_unicode_safe_and_one_undoable_transaction() {
    let state = test_state();
    let comments = Mutex::new(SheetComments::default());
    {
        let mut workbook = state.workbook.lock().unwrap();
        let sheet = workbook.sheet_mut(0).unwrap();
        sheet.set_cell_value(0, 0, "foo FOO foo".into());
        sheet.set_cell_value(1, 0, "İ i İ".into());
    }
    begin_transaction(serde_json::json!({}), &state, &comments).unwrap();
    assert_eq!(test_replace_all(&state, "foo", "bar", false, 1).unwrap(), 1);
    assert_eq!(test_replace_all(&state, "i", "X", false, 1).unwrap(), 1);
    commit_transaction(serde_json::json!({}), &state, &comments).unwrap();
    {
        let workbook = state.workbook.lock().unwrap();
        assert_eq!(
            workbook.sheet(0).unwrap().cell(0, 0).unwrap().raw,
            "bar bar bar"
        );
        assert_eq!(workbook.sheet(0).unwrap().cell(1, 0).unwrap().raw, "İ X İ");
    }
    assert_eq!(state.history.lock().unwrap().undo.len(), 1);
    restore_history_transaction(&state, &comments, false).unwrap();
    let workbook = state.workbook.lock().unwrap();
    assert_eq!(
        workbook.sheet(0).unwrap().cell(0, 0).unwrap().raw,
        "foo FOO foo"
    );
    assert_eq!(workbook.sheet(0).unwrap().cell(1, 0).unwrap().raw, "İ i İ");
}

#[test]
fn replace_all_noop_and_protection_leave_no_history() {
    let state = test_state();
    let comments = Mutex::new(SheetComments::default());
    state
        .workbook
        .lock()
        .unwrap()
        .sheet_mut(0)
        .unwrap()
        .set_cell_value(0, 0, "foo foo".into());
    begin_transaction(serde_json::json!({}), &state, &comments).unwrap();
    assert_eq!(test_replace_all(&state, "foo", "foo", true, 0).unwrap(), 0);
    commit_transaction(serde_json::json!({}), &state, &comments).unwrap();
    assert!(state.history.lock().unwrap().undo.is_empty());
    let mut protection = SheetProtection::default();
    protection.protect("secret");
    state.protections.lock().unwrap().push(protection);
    let stable_id = test_sheet_stable_id(&state);
    assert!(preview_replacement(
        &state,
        &test_replace_request(&stable_id, "foo", "bar"),
        &[],
        &serde_json::json!({}),
        &comments,
        MAX_TRANSACTION_BYTES,
    )
    .unwrap_err()
    .contains("protected"));
    assert_eq!(
        find_in_workbook(
            &state,
            0,
            &stable_id,
            "foo",
            true,
            FindScope::default(),
            &[]
        )
        .unwrap()
        .len(),
        1
    );
    begin_transaction(serde_json::json!({}), &state, &comments).unwrap();
    assert!(test_replace_all(&state, "foo", "bar", true, 1).is_err());
    abort_transaction(&state).unwrap();
    assert_eq!(
        state
            .workbook
            .lock()
            .unwrap()
            .sheet(0)
            .unwrap()
            .cell(0, 0)
            .unwrap()
            .raw,
        "foo foo"
    );
    assert!(state.history.lock().unwrap().undo.is_empty());
}

#[test]
fn replace_all_budget_errors_preserve_pending_and_live_cells() {
    let state = test_state();
    let comments = Mutex::new(SheetComments::default());
    {
        let mut workbook = state.workbook.lock().unwrap();
        let sheet = workbook.sheet_mut(0).unwrap();
        sheet.set_cell_value(0, 0, "x".into());
        sheet.set_cell_value(1, 0, "xxx".into());
    }
    begin_transaction(serde_json::json!({}), &state, &comments).unwrap();
    let stable_id = test_sheet_stable_id(&state);
    let request = test_replace_request(&stable_id, "x", "éé");
    for (cells, bytes, expected) in [
        (2, 20, "history"),
        (2, 128, "history"),
        (1, 1024, "coordinate"),
    ] {
        let error = replace_in_transaction(
            &state,
            &request,
            ReplaceMode::All(ReplaceCounts {
                count: 2,
                hidden_count: 0,
            }),
            cells,
            bytes,
        )
        .unwrap_err();
        assert!(error.contains(expected), "{error}");
    }
    assert_eq!(test_replace_all(&state, "", "éé", true, 0).unwrap(), 0);
    commit_transaction(serde_json::json!({}), &state, &comments).unwrap();
    assert!(state.history.lock().unwrap().undo.is_empty());
    let workbook = state.workbook.lock().unwrap();
    let sheet = workbook.sheet(0).unwrap();
    assert_eq!(sheet.cell(0, 0).unwrap().raw, "x");
    assert_eq!(sheet.cell(1, 0).unwrap().raw, "xxx");
}

#[test]
fn replace_all_validates_formulas_before_staging_typed_changes() {
    let state = test_state();
    let comments = Mutex::new(SheetComments::default());
    {
        let mut workbook = state.workbook.lock().unwrap();
        let sheet = workbook.sheet_mut(0).unwrap();
        sheet.set_cell(0, 0, CellValue::number(11.0));
        sheet.set_cell(1, 0, CellValue::formula("=1+1"));
    }
    begin_transaction(serde_json::json!({}), &state, &comments).unwrap();
    assert!(test_replace_all(&state, "1", "(", true, 2).is_err());
    assert_eq!(test_replace_all(&state, "1", "2", true, 2).unwrap(), 2);
    commit_transaction(serde_json::json!({}), &state, &comments).unwrap();
    let workbook = state.workbook.lock().unwrap();
    let sheet = workbook.sheet(0).unwrap();
    assert_eq!(sheet.cell(0, 0), Some(&CellValue::number(22.0)));
    assert_eq!(sheet.cell(1, 0), Some(&CellValue::formula("=2+2")));
}

#[test]
fn scoped_replacement_preview_counts_changes_and_uses_authoritative_hidden_rows() {
    let state = test_state();
    let comments = Mutex::new(SheetComments::default());
    let stable_id = test_sheet_stable_id(&state);
    {
        let mut workbook = state.workbook.lock().unwrap();
        let sheet = workbook.sheet_mut(0).unwrap();
        sheet.set_cell(0, 0, CellValue::text("1 header"));
        sheet.set_cell(1, 0, CellValue::text("1 hidden"));
        sheet.set_cell(2, 0, CellValue::number(1.0));
        sheet.set_cell(2, 1, CellValue::text("1 outside columns"));
        sheet.set_cell(999_999, 0, CellValue::text("1 outside rows"));
    }
    let mut request = test_replace_request(&stable_id, "1", "01");
    request.scope.range = Some([0, 0, 2, 0]);
    let results = find_in_workbook(&state, 0, &stable_id, "1", true, request.scope, &[1]).unwrap();
    assert_eq!(
        results.iter().map(|r| (r.row, r.col)).collect::<Vec<_>>(),
        vec![(0, 0), (1, 0), (2, 0)]
    );
    let metadata =
        serde_json::json!({"sheet_states": {stable_id.clone(): {"hiddenRows": {"1": true}}}});
    let preview = preview_replacement(
        &state,
        &request,
        &[1],
        &metadata,
        &comments,
        MAX_TRANSACTION_BYTES,
    )
    .unwrap();
    assert_eq!(
        preview,
        ReplaceCounts {
            count: 2,
            hidden_count: 1
        }
    );
    assert!(state.history.lock().unwrap().pending.is_none());

    // The count agrees but the hidden count from the read-only snapshot is stale.
    begin_transaction(metadata.clone(), &state, &comments).unwrap();
    let stale = preview_replacement(
        &state,
        &request,
        &[],
        &metadata,
        &comments,
        MAX_TRANSACTION_BYTES,
    )
    .unwrap();
    assert!(replace_in_transaction(
        &state,
        &request,
        ReplaceMode::All(stale),
        MAX_TRANSACTION_CELLS,
        MAX_TRANSACTION_BYTES,
    )
    .unwrap_err()
    .contains("preview has changed"));
    {
        let history = state.history.lock().unwrap();
        let pending = history.pending.as_ref().unwrap();
        assert_eq!(
            pending.workbook.sheet(0).unwrap().cell(0, 0).unwrap().raw,
            "1 header"
        );
        assert!(pending.value_edit_keys.as_ref().unwrap().is_empty());
    }

    request.scope.visible_only = true;
    let results = find_in_workbook(&state, 0, &stable_id, "1", true, request.scope, &[1]).unwrap();
    assert_eq!(
        results.iter().map(|r| r.row).collect::<Vec<_>>(),
        vec![0, 2]
    );
    let preview = preview_replacement(
        &state,
        &request,
        &[1],
        &metadata,
        &comments,
        MAX_TRANSACTION_BYTES,
    )
    .unwrap();
    assert_eq!(
        preview,
        ReplaceCounts {
            count: 1,
            hidden_count: 0
        }
    );
    assert_eq!(
        replace_in_transaction(
            &state,
            &request,
            ReplaceMode::All(preview),
            MAX_TRANSACTION_CELLS,
            MAX_TRANSACTION_BYTES,
        )
        .unwrap(),
        1
    );
    commit_transaction(metadata, &state, &comments).unwrap();
    let workbook = state.workbook.lock().unwrap();
    let sheet = workbook.sheet(0).unwrap();
    assert_eq!(sheet.cell(0, 0).unwrap().raw, "01 header");
    assert_eq!(sheet.cell(1, 0).unwrap().raw, "1 hidden");
    assert_eq!(sheet.cell(2, 0), Some(&CellValue::number(1.0)));
    assert_eq!(sheet.cell(2, 1).unwrap().raw, "1 outside columns");
    assert_eq!(sheet.cell(999_999, 0).unwrap().raw, "1 outside rows");
}

#[test]
fn replace_next_changes_one_occurrence_and_undoes_and_redoes_once() {
    let state = test_state();
    let comments = Mutex::new(SheetComments::default());
    let stable_id = test_sheet_stable_id(&state);
    {
        let mut workbook = state.workbook.lock().unwrap();
        let sheet = workbook.sheet_mut(0).unwrap();
        sheet.set_cell(0, 0, CellValue::text("İ i I"));
        sheet.set_cell(1, 0, CellValue::text("İ i I"));
    }
    let mut request = test_replace_request(&stable_id, "i", "X");
    request.match_case = false;
    request.scope.visible_only = true;
    let metadata =
        serde_json::json!({"sheet_states": {stable_id.clone(): {"hiddenRows": {"1": true}}}});
    begin_transaction(metadata.clone(), &state, &comments).unwrap();
    let apply = |request: &ReplaceRequest<'_>, row, expected: &str| {
        replace_in_transaction(
            &state,
            request,
            ReplaceMode::Next(&ReplaceTarget {
                row,
                col: 0,
                expected_text: expected.into(),
            }),
            MAX_TRANSACTION_CELLS,
            MAX_TRANSACTION_BYTES,
        )
    };
    assert!(apply(&request, 0, "stale")
        .unwrap_err()
        .contains("target has changed"));
    assert!(apply(&request, 1, "İ i I")
        .unwrap_err()
        .contains("outside the current search scope"));
    assert!(apply(
        &test_replace_request(&stable_id, "missing", "X"),
        0,
        "İ i I"
    )
    .unwrap_err()
    .contains("no longer matches"));
    assert!(apply(&test_replace_request("stale", "i", "X"), 0, "İ i I")
        .unwrap_err()
        .contains("sheet has changed"));
    assert_eq!(apply(&request, 0, "İ i I").unwrap(), 1);
    commit_transaction(metadata, &state, &comments).unwrap();
    let check_text = |text| {
        let workbook = state.workbook.lock().unwrap();
        let sheet = workbook.sheet(0).unwrap();
        assert_eq!(sheet.cell(0, 0).unwrap().raw, text);
        assert_eq!(sheet.cell(1, 0).unwrap().raw, "İ i I");
    };
    check_text("İ X I");
    assert_eq!(state.history.lock().unwrap().undo.len(), 1);
    restore_history_transaction(&state, &comments, false).unwrap();
    check_text("İ i I");
    restore_history_transaction(&state, &comments, true).unwrap();
    check_text("İ X I");
}

#[test]
fn find_and_replace_rejects_malformed_scopes_and_invalid_formula_previews() {
    let state = test_state();
    let stable_id = test_sheet_stable_id(&state);
    state
        .workbook
        .lock()
        .unwrap()
        .sheet_mut(0)
        .unwrap()
        .set_cell(0, 0, CellValue::formula("=1+1"));
    for range in [[2, 0, 1, 5], [0, 5, 1, 2], [0, 0, 1_000_000, 0]] {
        let scope = FindScope {
            range: Some(range),
            visible_only: false,
        };
        assert!(find_in_workbook(&state, 0, &stable_id, "1", true, scope, &[]).is_err());
    }
    assert!(
        serde_json::from_value::<FindScope>(serde_json::json!({"visible_only": true})).is_err()
    );
    assert!(find_in_workbook(
        &state,
        0,
        &stable_id,
        "1",
        true,
        FindScope::default(),
        &[2, 1]
    )
    .is_err());
    assert!(preview_replacement(
        &state,
        &test_replace_request(&stable_id, "1", "("),
        &[],
        &serde_json::json!({}),
        &Mutex::new(SheetComments::default()),
        MAX_TRANSACTION_BYTES,
    )
    .is_err());
    assert!(state.history.lock().unwrap().pending.is_none());
}

#[test]
fn replacement_checks_saved_rules_at_preview_and_again_before_writing() {
    let state = test_state();
    let comments = Mutex::new(SheetComments::default());
    let stable_id = test_sheet_stable_id(&state);
    {
        let mut book = state.workbook.lock().unwrap();
        let sheet = book.sheet_mut(0).unwrap();
        for row in [0, 1] {
            sheet.set_cell_value(row, 0, "Open".into());
        }
    }
    let mut rule = DataValidation::list("Open,Paid");
    rule.allow_blank = false;
    let metadata = serde_json::json!({"sheet_states": {stable_id.clone(): {"validationRules": [{
        "label": "Status", "range": {"startRow":1,"startCol":0,"endRow":1,"endCol":0},
        "validation": rule
    }]}}});
    let target = ReplaceTarget {
        row: 1,
        col: 0,
        expected_text: "Open".into(),
    };
    let preview = |req: &ReplaceRequest<'_>, meta: &serde_json::Value| {
        preview_replacement(&state, req, &[], meta, &comments, MAX_TRANSACTION_BYTES)
    };
    for (find, replace) in [("Open", "Blocked"), ("O", "Paid"), ("Open", "")] {
        let request = test_replace_request(&stable_id, find, replace);
        // A preview made before the rule was added must not authorize the edit.
        let old = preview(&request, &serde_json::json!({})).unwrap();
        assert_eq!(old.count, 2);
        assert!(preview(&request, &metadata).unwrap_err().contains("A2"));
        assert!(state.history.lock().unwrap().pending.is_none());
        begin_transaction(metadata.clone(), &state, &comments).unwrap();
        for mode in [ReplaceMode::Next(&target), ReplaceMode::All(old)] {
            let error = replace_in_transaction(
                &state,
                &request,
                mode,
                MAX_TRANSACTION_CELLS,
                MAX_TRANSACTION_BYTES,
            )
            .unwrap_err();
            assert!(error.contains("A2"), "{error}");
        }
        // Commit the untouched candidate to catch any partial update to A1.
        commit_transaction(metadata.clone(), &state, &comments).unwrap();
        assert!(state.history.lock().unwrap().undo.is_empty());
        let book = state.workbook.lock().unwrap();
        for row in [0, 1] {
            assert_eq!(
                book.sheet(0).unwrap().cell_value(row, 0).as_deref(),
                Some("Open")
            );
        }
    }
    let valid = test_replace_request(&stable_id, "Open", "paid");
    let checked = preview(&valid, &metadata).unwrap();
    begin_transaction(metadata.clone(), &state, &comments).unwrap();
    assert_eq!(
        replace_in_transaction(
            &state,
            &valid,
            ReplaceMode::All(checked),
            MAX_TRANSACTION_CELLS,
            MAX_TRANSACTION_BYTES
        )
        .unwrap(),
        2
    );
    commit_transaction(metadata, &state, &comments).unwrap();
    assert_eq!(state.history.lock().unwrap().undo.len(), 1);
}

#[test]
fn replacement_validates_literal_input_before_number_conversion() {
    let state = test_state();
    let comments = Mutex::new(SheetComments::default());
    let id = test_sheet_stable_id(&state);
    {
        let mut book = state.workbook.lock().unwrap();
        let sheet = book.sheet_mut(0).unwrap();
        sheet.set_cell_value(0, 0, "2".into());
        sheet.set_cell_value(1, 0, "=1".into());
        sheet.set_cell(2, 0, CellValue::text("=Literal"));
        *state.dep_graphs.lock().unwrap() = dependency_graphs_for_workbook(&book).unwrap();
    }
    let metadata = serde_json::json!({"sheet_states": {id.clone(): {"validationRules": [{
        "range":{"startRow":0,"startCol":0,"endRow":0,"endCol":0},
        "validation": DataValidation::list("1,2")
    }, {
        "range":{"startRow":1,"startCol":0,"endRow":2,"endCol":0},
        "validation": DataValidation::list("Open,Paid")
    }]}}});
    let preview = |find: &str, replace: &str| {
        preview_replacement(
            &state,
            &test_replace_request(&id, find, replace),
            &[],
            &metadata,
            &comments,
            MAX_TRANSACTION_BYTES,
        )
    };
    assert!(preview("2", "001").unwrap_err().contains("A1"));
    assert_eq!(preview("2", "1").unwrap().count, 1);
    assert_eq!(preview("2", "002").unwrap().count, 0);
    assert!(preview("=1", "1").unwrap_err().contains("A2"));
    assert_eq!(preview("=1", "=2").unwrap().count, 1);
    assert_eq!(preview("=1", "Paid").unwrap().count, 1);
    assert!(preview("Literal", "Open").unwrap_err().contains("A3"));
    assert_eq!(preview("=Literal", "Open").unwrap().count, 1);
}

#[test]
fn replacement_validates_the_final_number_and_only_included_cells() {
    let state = test_state();
    let comments = Mutex::new(SheetComments::default());
    let id = test_sheet_stable_id(&state);
    {
        let mut book = state.workbook.lock().unwrap();
        let sheet = book.sheet_mut(0).unwrap();
        sheet.set_cell(0, 0, CellValue::number(12.0));
        sheet.set_cell(1, 0, CellValue::number(12.0));
    }
    let metadata = serde_json::json!({"sheet_states": {id.clone(): {
        "hiddenRows": {"1": true},
        "validationRules": [{
            "range":{"startRow":1,"startCol":0,"endRow":1,"endCol":0},
            "validation":DataValidation::whole_number(ValidationOperator::Between, "1", "15")
        }]
    }}});
    let mut request = test_replace_request(&id, "2", "9");
    let preview = |req: &ReplaceRequest<'_>| {
        preview_replacement(
            &state,
            req,
            &[1],
            &metadata,
            &comments,
            MAX_TRANSACTION_BYTES,
        )
    };
    // The replacement fragment is in range, but the result (19) is not.
    assert!(preview(&request).unwrap_err().contains("A2"));
    request.scope.visible_only = true;
    let checked = preview(&request).unwrap();
    assert_eq!(checked.count, 1);
    begin_transaction(metadata.clone(), &state, &comments).unwrap();
    assert_eq!(
        replace_in_transaction(
            &state,
            &request,
            ReplaceMode::All(checked),
            MAX_TRANSACTION_CELLS,
            MAX_TRANSACTION_BYTES
        )
        .unwrap(),
        1
    );
    commit_transaction(metadata, &state, &comments).unwrap();
    let book = state.workbook.lock().unwrap();
    assert_eq!(
        book.sheet(0).unwrap().cell(0, 0),
        Some(&CellValue::number(19.0))
    );
    assert_eq!(
        book.sheet(0).unwrap().cell(1, 0),
        Some(&CellValue::number(12.0))
    );
}

#[test]
fn empty_replacement_clears_the_cell_through_undo_redo_and_reopen() {
    for replace_all in [false, true] {
        let state = test_state();
        let comments = Mutex::new(SheetComments::default());
        let id = test_sheet_stable_id(&state);
        let format = CellFormat::new().bold(true);
        {
            let mut book = state.workbook.lock().unwrap();
            let sheet = book.sheet_mut(0).unwrap();
            sheet.set_cell_value(0, 0, "Open".into());
            sheet.set_format(0, 0, format.clone());
            sheet.set_cell_value(0, 1, "=ISBLANK(A1)".into());
            sheet.set_cell_value(0, 2, "=COUNTA(A1:A1)".into());
            *state.dep_graphs.lock().unwrap() = dependency_graphs_for_workbook(&book).unwrap();
        }
        let verify = |state: &AppState, empty: bool| {
            let book = state.workbook.lock().unwrap();
            let sheet = book.sheet(0).unwrap();
            assert_eq!(sheet.get_format(0, 0), Some(&format));
            let cells = crate::sheet_data(&book, 0).unwrap();
            let display = |col| {
                cells
                    .iter()
                    .find(|c| (c.row, c.col) == (0, col))
                    .unwrap()
                    .display
                    .as_str()
            };
            assert_eq!(display(1), if empty { "TRUE" } else { "FALSE" });
            assert_eq!(display(2), if empty { "0" } else { "1" });
            assert_eq!(
                sheet.cell_value(0, 0).as_deref(),
                (!empty).then_some("Open")
            );
        };
        let metadata = serde_json::json!({});
        let request = test_replace_request(&id, "Open", "");
        let target = ReplaceTarget {
            row: 0,
            col: 0,
            expected_text: "Open".into(),
        };
        let mode = if replace_all {
            ReplaceMode::All(
                preview_replacement(
                    &state,
                    &request,
                    &[],
                    &metadata,
                    &comments,
                    MAX_TRANSACTION_BYTES,
                )
                .unwrap(),
            )
        } else {
            ReplaceMode::Next(&target)
        };
        begin_transaction(metadata.clone(), &state, &comments).unwrap();
        assert_eq!(
            replace_in_transaction(
                &state,
                &request,
                mode,
                MAX_TRANSACTION_CELLS,
                MAX_TRANSACTION_BYTES
            )
            .unwrap(),
            1
        );
        commit_transaction(metadata, &state, &comments).unwrap();
        verify(&state, true);
        restore_history_transaction(&state, &comments, false).unwrap();
        verify(&state, false);
        let redo = restore_history_transaction(&state, &comments, true).unwrap();
        verify(&state, true);
        let bytes = crate::export_native_contents(redo.metadata, &state, &comments).unwrap();
        let reopened = test_state();
        crate::import_native_contents(&bytes, &reopened, &Mutex::new(SheetComments::default()))
            .unwrap();
        verify(&reopened, true);
    }
}

#[test]
fn replacement_preview_and_commit_share_the_full_history_budget() {
    let state = test_state();
    let comments = Mutex::new(SheetComments::default());
    let stable_id = test_sheet_stable_id(&state);
    let before = CellValue::text("a");
    let after = CellValue::text("é\n");
    let keys = [(0, 0), (19, 3)];
    {
        let mut workbook = state.workbook.lock().unwrap();
        let sheet = workbook.sheet_mut(0).unwrap();
        for (row, col) in keys {
            sheet.set_cell(row, col, before.clone());
        }
    }
    let comment = CellComment {
        row: 0,
        col: 0,
        text: "\u{0}\n".repeat(26),
        author: "author".into(),
        visible: true,
    };
    comments
        .lock()
        .unwrap()
        .comments
        .insert((0, 0, 0), comment.clone());
    let metadata =
        serde_json::json!({"sheet_states": {stable_id.clone(): {"label": r#"""#.repeat(32)}}});
    let backend = serde_json::json!({"sheet_states": {stable_id.clone(): {
        "comments": [comment],
        "cell_locks": [],
    }}});
    let values = keys.map(|(row, col)| {
        serde_json::json!({
            "sheet": stable_id.parse::<u64>().unwrap(),
            "row": row,
            "col": col,
            "before": before,
            "after": after,
        })
    });
    let expected_size = serde_json::to_vec(&serde_json::json!({
        "operations": [{"kind": "cells", "values": values}],
        "metadata_before": metadata,
        "metadata_after": metadata,
        "backend_state_before": backend,
        "backend_state_after": backend,
    }))
    .unwrap()
    .len();

    let request = test_replace_request(&stable_id, "a", &after.raw);
    let preview = |budget| preview_replacement(&state, &request, &[], &metadata, &comments, budget);
    assert!(preview(expected_size - 1)
        .unwrap_err()
        .contains("history budget"));
    assert!(state.history.lock().unwrap().pending.is_none());
    let counts = preview(expected_size).unwrap();
    assert_eq!(
        counts,
        ReplaceCounts {
            count: 2,
            hidden_count: 0
        }
    );
    begin_transaction(metadata.clone(), &state, &comments).unwrap();
    assert_eq!(
        replace_in_transaction(
            &state,
            &request,
            ReplaceMode::All(counts),
            MAX_TRANSACTION_CELLS,
            expected_size,
        )
        .unwrap(),
        2
    );

    assert!(matches!(
        commit_transaction_with_budget(metadata.clone(), &state, &comments, expected_size - 1),
        Err(error) if error.contains("history budget")
    ));
    assert!(state.history.lock().unwrap().undo.is_empty());
    assert_eq!(
        state.workbook.lock().unwrap().sheet(0).unwrap().cell(0, 0),
        Some(&before)
    );

    commit_transaction_with_budget(metadata, &state, &comments, expected_size).unwrap();
    assert_eq!(
        state.history.lock().unwrap().undo[0].serialized_bytes,
        expected_size
    );
}

#[test]
fn replacement_keeps_allowed_numeric_spelling_as_text() {
    let state = test_state();
    let comments = Mutex::new(SheetComments::default());
    let id = test_sheet_stable_id(&state);
    {
        let mut book = state.workbook.lock().unwrap();
        let sheet = book.sheet_mut(0).unwrap();
        sheet.set_cell_value(0, 0, "2".into());
        sheet.set_cell_value(1, 0, "1".into());
        sheet.set_cell_value(2, 0, "2".into());
    }
    let metadata = serde_json::json!({"sheet_states": {id.clone(): {"validationRules": [{
        "range":{"startRow":0,"startCol":0,"endRow":1,"endCol":0},
        "validation": DataValidation::list("1,2,001")
    }, {
        "range":{"startRow":2,"startCol":0,"endRow":2,"endCol":0},
        "validation": {"validation_type":"UnknownLegacyRule"}
    }]}}});
    for (row, old) in [(0, "2"), (1, "1")] {
        let mut request = test_replace_request(&id, old, "001");
        request.scope.range = Some([row, 0, row, 0]);
        let preview = preview_replacement(
            &state,
            &request,
            &[],
            &metadata,
            &comments,
            MAX_TRANSACTION_BYTES,
        )
        .unwrap();
        assert_eq!(preview.count, 1);
        begin_transaction(metadata.clone(), &state, &comments).unwrap();
        assert_eq!(
            replace_in_transaction(
                &state,
                &request,
                ReplaceMode::All(preview),
                MAX_TRANSACTION_CELLS,
                MAX_TRANSACTION_BYTES,
            )
            .unwrap(),
            1
        );
        commit_transaction(metadata.clone(), &state, &comments).unwrap();
        let workbook = state.workbook.lock().unwrap();
        assert_eq!(
            workbook.sheet(0).unwrap().cell(row, 0),
            Some(&CellValue::text("001"))
        );
    }
    let request = test_replace_request(&id, "2", "001");
    let result = preview_replacement(
        &state,
        &request,
        &[],
        &metadata,
        &comments,
        MAX_TRANSACTION_BYTES,
    );
    assert!(result.is_err_and(|e| e.contains("A3") && e.contains("validation")));
}
