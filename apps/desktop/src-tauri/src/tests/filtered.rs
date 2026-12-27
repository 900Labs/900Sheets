//! Sparse visible-row edits through the native transaction and persistence boundary.
use super::*;
use sheets_core::format::CellFormat;

#[test]
fn hidden_targets_reject_entire_value_and_format_batches() {
    let state = test_state();
    let comments = Mutex::new(SheetComments::default());
    let metadata = serde_json::json!({"sheet_states": {"1": {"hiddenRows": {"2": true}}}});
    let before = state.workbook.lock().unwrap().clone();
    begin_transaction(metadata.clone(), &state, &comments).unwrap();
    let changes = [1, 2].map(|row| CellChange {
        row,
        col: 1,
        value: "11".into(),
    });
    let error = batch_set_cells_in_workbook(&state, 0, "1", &changes)
        .err()
        .expect("hidden cells should reject the entire batch");
    assert!(error.contains("hidden"), "{error}");
    let formats = [1, 2].map(|row| FormatChange {
        row,
        col: 1,
        format: CellFormat::new().bold(true),
    });
    let error = batch_set_formats_in_workbook(&state, 0, formats.into()).unwrap_err();
    assert!(error.contains("hidden"), "{error}");
    commit_transaction(metadata, &state, &comments).unwrap();
    assert!(workbook_deltas_between(&before, &state.workbook.lock().unwrap()).is_empty());
    assert!(state.history.lock().unwrap().undo.is_empty());
}

#[test]
fn sparse_filtered_paste_preserves_hidden_row_through_history_and_reopen() {
    let state = test_state();
    let comments = Mutex::new(SheetComments::default());
    let stable_id = {
        let mut book = state.workbook.lock().unwrap();
        let sheet = book.sheet_mut(0).unwrap();
        for (row, value) in [(1, "10"), (2, "200"), (3, "30")] {
            sheet.set_cell_value(row, 1, value.into());
        }
        sheet.set_cell_value(2, 2, "=B3*2".into());
        sheet.set_format(2, 2, CellFormat::new().bold(true));
        sheet.set_cell_value(4, 1, "=SUM(B2:B4)".into());
        let id = sheet.stable_id().to_string();
        *state.dep_graphs.lock().unwrap() = dependency_graphs_for_workbook(&book).unwrap();
        id
    };
    let metadata = serde_json::json!({"sheet_states": {
        stable_id.clone(): {"hiddenRows": {"2": true}, "activeFilterLabel": "Filtered"}
    }});
    let verify = |state: &AppState, first: &str, last: &str, total: f64| {
        let book = state.workbook.lock().unwrap();
        let sheet = book.sheet(0).unwrap();
        assert_eq!(sheet.cell_value(1, 1).as_deref(), Some(first));
        assert_eq!(sheet.cell_value(2, 1).as_deref(), Some("200"));
        assert_eq!(sheet.cell_value(3, 1).as_deref(), Some(last));
        assert_eq!(sheet.cell_value(2, 2).as_deref(), Some("=B3*2"));
        assert_eq!(sheet.get_format(2, 2), Some(&CellFormat::new().bold(true)));
        let cells = sheet_data(&book, 0).unwrap();
        let numeric = |row, col| {
            cells
                .iter()
                .find(|c| (c.row, c.col) == (row, col))
                .unwrap()
                .numeric_value
                .unwrap()
        };
        assert_eq!(numeric(2, 2), 400.0);
        assert_eq!(numeric(4, 1), total);
    };
    begin_transaction(metadata.clone(), &state, &comments).unwrap();
    batch_set_cells_in_workbook(
        &state,
        0,
        &stable_id,
        &[
            CellChange {
                row: 1,
                col: 1,
                value: "11".into(),
            },
            CellChange {
                row: 3,
                col: 1,
                value: "31".into(),
            },
        ],
    )
    .unwrap();
    commit_transaction(metadata.clone(), &state, &comments).unwrap();
    assert_eq!(state.history.lock().unwrap().undo.len(), 1);
    verify(&state, "11", "31", 242.0);
    let undone = restore_history_transaction(&state, &comments, false).unwrap();
    assert_eq!(
        undone.metadata["sheet_states"][&stable_id]["hiddenRows"]["2"],
        true
    );
    verify(&state, "10", "30", 240.0);
    let redone = restore_history_transaction(&state, &comments, true).unwrap();
    assert_eq!(
        redone.metadata["sheet_states"][&stable_id]["activeFilterLabel"],
        "Filtered"
    );
    verify(&state, "11", "31", 242.0);
    let data = export_native_contents(redone.metadata, &state, &comments).unwrap();
    let reopened = test_state();
    let reopened_comments = Mutex::new(SheetComments::default());
    let opened = import_native_contents(&data, &reopened, &reopened_comments).unwrap();
    assert_eq!(
        opened.metadata["sheet_states"][&stable_id]["hiddenRows"],
        serde_json::json!({"2": true})
    );
    assert_eq!(
        opened.metadata["sheet_states"][&stable_id]["activeFilterLabel"],
        "Filtered"
    );
    verify(&reopened, "11", "31", 242.0);
}
