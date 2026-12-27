use super::*;
use crate::{
    abort_transaction, begin_transaction, commit_transaction, commit_transaction_with_budget,
    restore_history_transaction, tests::test_state, CellComment,
};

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
