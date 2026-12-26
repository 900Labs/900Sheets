//! Regression coverage for duplicate removal through the native transaction boundary.
use super::*;
use sheets_core::format::CellFormat;

fn fixture(setup: impl FnOnce(&mut Workbook)) -> AppState {
    let state = test_state();
    {
        let mut book = state.workbook.lock().unwrap();
        setup(&mut book);
        *state.dep_graphs.lock().unwrap() = dependency_graphs_for_workbook(&book).unwrap();
    }
    state
}

fn range(start_row: u32, end_row: u32, end_col: u32, key_columns: Vec<u32>) -> DuplicateRange {
    DuplicateRange {
        start_row,
        end_row,
        start_col: 0,
        end_col,
        key_columns,
    }
}

fn number(book: &Workbook, row: u32, col: u32) -> f64 {
    sheet_data(book, 0)
        .unwrap()
        .into_iter()
        .find(|c| (c.row, c.col) == (row, col))
        .unwrap()
        .numeric_value
        .unwrap()
}

fn remove(
    state: &AppState,
    comments: &Mutex<SheetComments>,
    selection: DuplicateRange,
    expected: u32,
) -> Result<u32, String> {
    begin_transaction(serde_json::json!({}), state, comments).unwrap();
    let result = remove_duplicates_inner(0, "1", selection, expected, state);
    commit_transaction(serde_json::json!({}), state, comments).unwrap();
    result
}

#[test]
fn duplicate_record_moves_formula_and_format_through_history_and_native_reopen() {
    let state = fixture(|book| {
        let sheet = book.sheet_mut(0).unwrap();
        for (row, label, amount, total) in [
            (1, "Pens", "10", "20"),
            (2, "Pens", "10", "20"),
            (3, "Books", "30", "=B4*2"),
        ] {
            sheet.set_cell_value(row, 0, label.into());
            sheet.set_cell_value(row, 1, amount.into());
            sheet.set_cell_value(row, 2, total.into());
        }
        sheet.set_format(3, 0, CellFormat::new().bold(true));
        sheet.set_cell_value(4, 2, "=SUM(C2:C4)".into());
        sheet.set_cell_value(1, 3, "outside".into());
        sheet.set_cell_value(0, 0, "header".into());
    });
    let comments = Mutex::new(SheetComments::default());
    let before = state.workbook.lock().unwrap().clone();
    assert_eq!(
        remove(&state, &comments, range(1, 3, 2, vec![]), 1).unwrap(),
        1
    );
    assert_eq!(state.history.lock().unwrap().undo.len(), 1);
    let verify = |state: &AppState| {
        let book = state.workbook.lock().unwrap();
        let sheet = book.sheet(0).unwrap();
        assert_eq!(sheet.cell_value(1, 0).as_deref(), Some("Pens"));
        assert_eq!(sheet.cell_value(2, 0).as_deref(), Some("Books"));
        assert_eq!(sheet.cell_value(2, 2).as_deref(), Some("=B3*2"));
        assert_eq!(number(&book, 2, 2), 60.0);
        assert_eq!(number(&book, 4, 2), 80.0);
        assert_eq!(sheet.get_format(2, 0), Some(&CellFormat::new().bold(true)));
        for col in 0..=2 {
            assert_eq!(sheet.cell(3, col), None);
        }
        assert_eq!(sheet.get_format(3, 0), None);
        assert_eq!(sheet.cell_value(1, 3).as_deref(), Some("outside"));
        assert_eq!(sheet.cell_value(0, 0).as_deref(), Some("header"));
    };
    verify(&state);
    restore_history_transaction(&state, &comments, false).unwrap();
    assert!(workbook_deltas_between(&before, &state.workbook.lock().unwrap()).is_empty());
    restore_history_transaction(&state, &comments, true).unwrap();
    verify(&state);
    let data = export_native_contents(serde_json::json!({}), &state, &comments).unwrap();
    let reopened = test_state();
    let reopened_comments = Mutex::new(SheetComments::default());
    import_native_contents(&data, &reopened, &reopened_comments).unwrap();
    verify(&reopened);
    begin_transaction(serde_json::json!({}), &reopened, &reopened_comments).unwrap();
    batch_set_cells_in_workbook(
        &reopened,
        0,
        "1",
        &[CellChange {
            row: 2,
            col: 1,
            value: "40".into(),
        }],
    )
    .unwrap();
    commit_transaction(serde_json::json!({}), &reopened, &reopened_comments).unwrap();
    assert_eq!(number(&reopened.workbook.lock().unwrap(), 4, 2), 100.0);
}

#[test]
fn consecutive_kept_rows_rebase_together_and_external_references_stay_fixed() {
    let state = fixture(|book| {
        let sheet = book.sheet_mut(0).unwrap();
        for (row, label, amount) in [(0, "a", "1"), (1, "a", "1"), (2, "b", "2"), (3, "c", "3")] {
            sheet.set_cell_value(row, 0, label.into());
            sheet.set_cell_value(row, 1, amount.into());
        }
        sheet.set_cell_value(3, 2, "=SUM(B3:B4)+B$1+D4+Rates!B4".into());
        sheet.set_cell_value(3, 3, "10".into());
        sheet.set_cell_value(0, 3, "=B4".into());
        let rates = book.add_sheet("Rates").unwrap();
        book.sheet_mut(rates)
            .unwrap()
            .set_cell_value(3, 1, "20".into());
    });
    let comments = Mutex::new(SheetComments::default());
    assert_eq!(
        remove(&state, &comments, range(0, 3, 2, vec![0]), 1).unwrap(),
        1
    );
    let book = state.workbook.lock().unwrap();
    let sheet = book.sheet(0).unwrap();
    assert_eq!(
        sheet.cell_value(2, 2).as_deref(),
        Some("=SUM(B2:B3)+B$1+D4+Rates!B4")
    );
    assert_eq!(number(&book, 2, 2), 36.0);
    assert_eq!(sheet.cell_value(0, 3).as_deref(), Some("=B4"));
    assert_eq!(sheet.cell(3, 1), None);
}

#[test]
fn selected_keys_keep_first_record_and_preserve_typed_text() {
    let state = fixture(|book| {
        let sheet = book.sheet_mut(0).unwrap();
        for (row, key, label) in [
            (0, "Pens", "first"),
            (1, "  pens  ", "second"),
            (2, "Books", "third"),
        ] {
            sheet.set_cell(row, 0, CellValue::text(key));
            sheet.set_cell_value(row, 1, label.into());
        }
        sheet.set_cell(2, 2, CellValue::text("0012"));
        sheet.set_cell(2, 3, CellValue::text("=A1"));
    });
    let comments = Mutex::new(SheetComments::default());
    assert_eq!(
        preview_duplicates_inner(0, "1", range(0, 2, 3, vec![]), &state).unwrap(),
        0
    );
    assert_eq!(
        remove(&state, &comments, range(0, 2, 3, vec![0]), 1).unwrap(),
        1
    );
    let book = state.workbook.lock().unwrap();
    let sheet = book.sheet(0).unwrap();
    assert_eq!(sheet.cell_value(0, 1).as_deref(), Some("first"));
    assert_eq!(sheet.cell(1, 2), Some(&CellValue::text("0012")));
    assert_eq!(sheet.cell(1, 3), Some(&CellValue::text("=A1")));
}

#[test]
fn preview_noop_and_rejections_preserve_workbook_and_history() {
    let state = fixture(|book| {
        let sheet = book.sheet_mut(0).unwrap();
        sheet.set_cell_value(0, 0, "same".into());
        sheet.set_cell_value(1, 0, "same".into());
        sheet.set_cell_value(2, 0, "other".into());
    });
    let comments = Mutex::new(SheetComments::default());
    let before = state.workbook.lock().unwrap().clone();
    assert_eq!(
        preview_duplicates_inner(0, "1", range(0, 2, 0, vec![]), &state).unwrap(),
        1
    );
    assert!(remove(&state, &comments, range(0, 2, 0, vec![]), 0).is_err());
    assert!(remove(&state, &comments, range(2, 0, 0, vec![]), 1).is_err());
    assert!(remove(&state, &comments, range(0, 2, 0, vec![1]), 1).is_err());
    assert!(remove(&state, &comments, range(0, 2, 0, vec![0, 0]), 1).is_err());
    assert!(remove(
        &state,
        &comments,
        range(0, MAX_TRANSACTION_CELLS as u32, 0, vec![]),
        0
    )
    .is_err());
    begin_transaction(serde_json::json!({}), &state, &comments).unwrap();
    assert!(remove_duplicates_inner(0, "stale", range(0, 2, 0, vec![]), 1, &state).is_err());
    commit_transaction(serde_json::json!({}), &state, &comments).unwrap();
    assert_eq!(
        remove(&state, &comments, range(0, 0, 0, vec![]), 0).unwrap(),
        0
    );
    assert!(workbook_deltas_between(&before, &state.workbook.lock().unwrap()).is_empty());
    let history = state.history.lock().unwrap();
    assert!(history.undo.is_empty());
    assert!(history.redo.is_empty());
}

#[test]
fn ambiguous_stationary_formula_is_rejected_atomically() {
    let state = fixture(|book| {
        let sheet = book.sheet_mut(0).unwrap();
        for (row, label, amount) in [(0, "a", "10"), (1, "a", "10"), (2, "b", "20")] {
            sheet.set_cell_value(row, 0, label.into());
            sheet.set_cell_value(row, 1, amount.into());
        }
        sheet.set_cell_value(0, 2, "=B2".into());
    });
    let comments = Mutex::new(SheetComments::default());
    let before = state.workbook.lock().unwrap().clone();
    assert!(remove(&state, &comments, range(0, 2, 2, vec![0]), 1).is_err());
    assert!(workbook_deltas_between(&before, &state.workbook.lock().unwrap()).is_empty());
    assert!(state.history.lock().unwrap().undo.is_empty());
}

#[test]
fn protection_blocks_preview_and_remove_without_history() {
    let state = fixture(|book| {
        let sheet = book.sheet_mut(0).unwrap();
        sheet.set_cell_value(0, 0, "same".into());
        sheet.set_cell_value(1, 0, "same".into());
    });
    let mut protection = SheetProtection::default();
    protection.protect("secret");
    state.protections.lock().unwrap().push(protection);
    let comments = Mutex::new(SheetComments::default());
    let before = state.workbook.lock().unwrap().clone();
    assert!(preview_duplicates_inner(0, "1", range(0, 1, 0, vec![]), &state).is_err());
    assert!(remove(&state, &comments, range(0, 1, 0, vec![]), 1).is_err());
    assert!(workbook_deltas_between(&before, &state.workbook.lock().unwrap()).is_empty());
    assert!(state.history.lock().unwrap().undo.is_empty());
}

#[test]
fn key_types_and_exact_formula_text_remain_distinct() {
    let state = fixture(|book| {
        let sheet = book.sheet_mut(0).unwrap();
        sheet.set_cell_value(0, 0, "1".into());
        sheet.set_cell(1, 0, CellValue::text("1"));
        sheet.set_cell_value(2, 0, "=1".into());
        sheet.set_cell_value(3, 0, "=1+0".into());
        sheet.set_cell_value(4, 0, "=1".into());
    });
    let comments = Mutex::new(SheetComments::default());
    assert_eq!(
        preview_duplicates_inner(0, "1", range(0, 4, 0, vec![]), &state).unwrap(),
        1
    );
    assert_eq!(
        remove(&state, &comments, range(0, 4, 0, vec![]), 1).unwrap(),
        1
    );
    let book = state.workbook.lock().unwrap();
    let sheet = book.sheet(0).unwrap();
    assert_eq!(sheet.cell(1, 0), Some(&CellValue::text("1")));
    assert_eq!(sheet.cell_value(2, 0).as_deref(), Some("=1"));
    assert_eq!(sheet.cell_value(3, 0).as_deref(), Some("=1+0"));
    assert_eq!(sheet.cell(4, 0), None);
}

#[test]
fn blank_cell_direct_format_moves_and_tail_format_is_cleared() {
    let state = fixture(|book| {
        let sheet = book.sheet_mut(0).unwrap();
        for (row, label) in [(0, "same"), (1, "same"), (2, "other")] {
            sheet.set_cell_value(row, 0, label.into());
        }
        sheet.set_format(2, 1, CellFormat::new().bold(true));
    });
    let comments = Mutex::new(SheetComments::default());
    assert_eq!(
        remove(&state, &comments, range(0, 2, 1, vec![0]), 1).unwrap(),
        1
    );
    let book = state.workbook.lock().unwrap();
    let sheet = book.sheet(0).unwrap();
    assert_eq!(sheet.cell(1, 1), None);
    assert_eq!(sheet.get_format(1, 1), Some(&CellFormat::new().bold(true)));
    assert_eq!(sheet.get_format(2, 1), None);
}

#[test]
fn cyclic_formula_reference_cannot_silently_change_input() {
    let state = fixture(|book| {
        let sheet = book.sheet_mut(0).unwrap();
        for (row, label) in [(0, "same"), (1, "same"), (2, "other")] {
            sheet.set_cell_value(row, 0, label.into());
        }
        // The fixed reference is valid until B3 moves into B2.
        sheet.set_cell_value(1, 1, "10".into());
        sheet.set_cell_value(2, 1, "=B$2".into());
    });
    let comments = Mutex::new(SheetComments::default());
    let before = state.workbook.lock().unwrap().clone();
    let error = remove(&state, &comments, range(0, 2, 1, vec![0]), 1).unwrap_err();
    assert!(error.contains("Circular reference"), "{error}");
    assert!(workbook_deltas_between(&before, &state.workbook.lock().unwrap()).is_empty());
    assert!(state.history.lock().unwrap().undo.is_empty());
}

#[test]
fn moving_formula_with_partially_absolute_range_is_rejected() {
    let state = fixture(|book| {
        let sheet = book.sheet_mut(0).unwrap();
        for (row, label, amount) in [(1, "same", "10"), (2, "same", "10"), (3, "other", "30")] {
            sheet.set_cell_value(row, 0, label.into());
            sheet.set_cell_value(row, 1, amount.into());
        }
        sheet.set_cell_value(3, 2, "=SUM(B$2:B4)".into());
    });
    let comments = Mutex::new(SheetComments::default());
    let before = state.workbook.lock().unwrap().clone();
    assert!(remove(&state, &comments, range(1, 3, 2, vec![0]), 1).is_err());
    assert!(workbook_deltas_between(&before, &state.workbook.lock().unwrap()).is_empty());
    assert!(state.history.lock().unwrap().undo.is_empty());
}

#[test]
fn trailing_blank_rows_are_ignored_and_leave_no_history() {
    let state = fixture(|book| {
        book.sheet_mut(0)
            .unwrap()
            .set_cell_value(0, 0, "record".into());
    });
    let comments = Mutex::new(SheetComments::default());
    assert_eq!(
        preview_duplicates_inner(0, "1", range(0, 10, 0, vec![]), &state).unwrap(),
        0
    );
    assert_eq!(
        remove(&state, &comments, range(0, 10, 0, vec![]), 0).unwrap(),
        0
    );
    assert!(state.history.lock().unwrap().undo.is_empty());
}
