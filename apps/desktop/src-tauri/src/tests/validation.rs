use super::*;

fn status_metadata() -> serde_json::Value {
    serde_json::json!({"sheet_states": {"1": {"validationRules": [{
        "label": "Status",
        "range": {"startRow": 1, "startCol": 0, "endRow": 1, "endCol": 0},
        "validation": DataValidation {
            allow_blank: false,
            ..DataValidation::list("Open,Paid")
        }
    }]}}})
}

#[test]
fn validation_regression_required_list_rejects_entire_delete_batch() {
    let state = test_state();
    let comments = Mutex::new(SheetComments::default());
    let metadata = status_metadata();
    {
        let mut book = state.workbook.lock().unwrap();
        let sheet = book.sheet_mut(0).unwrap();
        sheet.set_cell_value(0, 0, "Open".into());
        sheet.set_cell_value(1, 0, "Open".into());
    }
    let before = state.workbook.lock().unwrap().clone();
    begin_transaction(metadata.clone(), &state, &comments).unwrap();
    let changes = [0, 1].map(|row| CellChange {
        row,
        col: 0,
        value: String::new(),
    });
    let outcome = batch_set_cells_in_workbook(&state, 0, "1", &changes).map(|_| ());
    commit_transaction(metadata, &state, &comments).unwrap();
    let book = state.workbook.lock().unwrap();
    let remaining: Vec<_> = (0..2)
        .map(|row| book.sheet(0).unwrap().cell_value(row, 0))
        .collect();
    assert!(
        outcome.as_ref().is_err_and(|error| error.contains("A2")),
        "Expected A2 to reject the batch, got {outcome:?}. Values after commit: {remaining:?}"
    );
    assert!(workbook_deltas_between(&before, &book).is_empty());
    assert!(state.history.lock().unwrap().undo.is_empty());
}

#[test]
fn filtered_value_edits_keep_rules_through_undo_redo_and_reopen() {
    let state = test_state();
    let comments = Mutex::new(SheetComments::default());
    let mut metadata = status_metadata();
    // Extend the required rule through A4, with an existing invalid value
    // hidden in A3. The sparse edit should only validate its actual targets.
    metadata["sheet_states"]["1"]["validationRules"][0]["range"]["endRow"] = 3.into();
    metadata["sheet_states"]["1"]["hiddenRows"] = serde_json::json!({"2": true});
    {
        let mut book = state.workbook.lock().unwrap();
        let sheet = book.sheet_mut(0).unwrap();
        sheet.set_cell_value(1, 0, "Open".into());
        sheet.set_cell_value(2, 0, "Old".into());
        sheet.set_cell_value(3, 0, "Open".into());
    }
    let changes = |value| {
        [(1, value), (3, "=A2")].map(|(row, value)| CellChange {
            row,
            col: 0,
            value: value.into(),
        })
    };
    begin_transaction(metadata.clone(), &state, &comments).unwrap();
    let rejected = batch_set_cells_in_workbook(&state, 0, "1", &changes("Blocked"));
    assert!(rejected.is_err_and(|e| e.contains("A2") && e.contains("Open, Paid")));
    batch_set_cells_in_workbook(&state, 0, "1", &changes("  pAiD  ")).unwrap();
    commit_transaction(metadata.clone(), &state, &comments).unwrap();

    let check = |state: &AppState, second: &str, fourth: &str| {
        let book = state.workbook.lock().unwrap();
        let sheet = book.sheet(0).unwrap();
        assert_eq!(sheet.cell_value(1, 0).as_deref(), Some(second));
        assert_eq!(sheet.cell_value(2, 0).as_deref(), Some("Old"));
        assert_eq!(sheet.cell_value(3, 0).as_deref(), Some(fourth));
    };
    check(&state, "  pAiD  ", "=A2");
    let check_metadata = |actual: &serde_json::Value| {
        for key in ["validationRules", "hiddenRows"] {
            assert_eq!(
                actual["sheet_states"]["1"][key],
                metadata["sheet_states"]["1"][key]
            );
        }
    };
    let undo = restore_history_transaction(&state, &comments, false).unwrap();
    check_metadata(&undo.metadata);
    assert!(!undo.can_undo);
    check(&state, "Open", "Open");
    let redo = restore_history_transaction(&state, &comments, true).unwrap();
    check_metadata(&redo.metadata);
    check(&state, "  pAiD  ", "=A2");

    let data = export_native_contents(redo.metadata, &state, &comments).unwrap();
    let reopened = test_state();
    let comments = Mutex::new(SheetComments::default());
    let opened = import_native_contents(&data, &reopened, &comments).unwrap();
    check_metadata(&opened.metadata);
    check(&reopened, "  pAiD  ", "=A2");
    begin_transaction(opened.metadata, &reopened, &comments).unwrap();
    let rejected = batch_set_cells_in_workbook(&reopened, 0, "1", &changes("\u{00a0}"));
    assert!(rejected.is_err_and(|e| e.contains("A2") && e.contains("required")));
}

#[test]
fn batch_keeps_numeric_spelling_under_literal_rules() {
    let state = test_state();
    let comments = Mutex::new(SheetComments::default());
    let mut metadata = status_metadata();
    metadata["sheet_states"]["1"]["validationRules"][0]["validation"]["source"] = "001,2".into();
    metadata["sheet_states"]["1"]["validationRules"]
        .as_array_mut()
        .unwrap()
        .push(serde_json::json!({
            "range": {"startRow": 2, "startCol": 0, "endRow": 2, "endCol": 0},
            "validation": DataValidation::text_length(
                sheets_validation::ValidationOperator::Equal, "3", ""
            )
        }));

    begin_transaction(metadata.clone(), &state, &comments).unwrap();
    let changes = ["009", "001", "001"]
        .into_iter()
        .enumerate()
        .map(|(row, value)| CellChange {
            row: row as u32,
            col: 0,
            value: value.into(),
        })
        .collect::<Vec<_>>();
    batch_set_cells_in_workbook(&state, 0, "1", &changes).unwrap();
    commit_transaction(metadata.clone(), &state, &comments).unwrap();
    let check = |state: &AppState| {
        let workbook = state.workbook.lock().unwrap();
        let sheet = workbook.sheet(0).unwrap();
        assert_eq!(sheet.cell(0, 0), Some(&CellValue::number(9.0)));
        assert_eq!(sheet.cell(1, 0), Some(&CellValue::text("001")));
        assert_eq!(sheet.cell(2, 0), Some(&CellValue::text("001")));
    };
    check(&state);
    restore_history_transaction(&state, &comments, false).unwrap();
    let redo = restore_history_transaction(&state, &comments, true).unwrap();
    check(&state);
    let data = export_native_contents(redo.metadata, &state, &comments).unwrap();
    let reopened = test_state();
    import_native_contents(&data, &reopened, &comments).unwrap();
    check(&reopened);

    begin_transaction(metadata.clone(), &state, &comments).unwrap();
    batch_set_cells_in_workbook(
        &state,
        0,
        "1",
        &[CellChange {
            row: 1,
            col: 0,
            value: "2".into(),
        }],
    )
    .unwrap();
    commit_transaction(metadata, &state, &comments).unwrap();
    assert_eq!(
        state.workbook.lock().unwrap().sheet(0).unwrap().cell(1, 0),
        Some(&CellValue::number(2.0))
    );
}

#[test]
fn malformed_saved_rule_blocks_only_its_known_range() {
    let state = test_state();
    let comments = Mutex::new(SheetComments::default());
    let mut metadata = status_metadata();
    metadata["sheet_states"]["1"]["validationRules"]
        .as_array_mut()
        .unwrap()
        .push(serde_json::json!({
            "range": {"startRow": 2, "startCol": 0, "endRow": 2, "endCol": 0},
            "validation": {"validation_type": "UnknownLegacyRule"}
        }));
    begin_transaction(metadata.clone(), &state, &comments).unwrap();
    let edit = |row, value: &str| {
        batch_set_cells_in_workbook(
            &state,
            0,
            "1",
            &[CellChange {
                row,
                col: 0,
                value: value.into(),
            }],
        )
    };
    edit(0, "any").unwrap();
    for input in ["", "legacy", "=1"] {
        assert!(edit(2, input).is_err_and(|e| e.contains("A3") && e.contains("validation")));
    }
    assert!(edit(1, "invalid").is_err_and(|e| e.contains("A2") && e.contains("Open, Paid")));
    edit(1, "Open").unwrap();
    commit_transaction(metadata, &state, &comments).unwrap();
    let workbook = state.workbook.lock().unwrap();
    let sheet = workbook.sheet(0).unwrap();
    assert_eq!(sheet.cell_value(0, 0).as_deref(), Some("any"));
    assert_eq!(sheet.cell_value(1, 0).as_deref(), Some("Open"));
    assert!(sheet.cell(2, 0).is_none());
}

#[test]
fn permissive_length_rule_keeps_numbers_numeric_for_formulas() {
    let state = test_state();
    let comments = Mutex::new(SheetComments::default());
    let mut metadata = status_metadata();
    metadata["sheet_states"]["1"]["validationRules"][0]["validation"] =
        serde_json::json!(DataValidation::text_length(
            sheets_validation::ValidationOperator::LessThanOrEqual,
            "4",
            ""
        ));
    let changes = ["1.0", "=ISNUMBER(A2)"].map(|value| CellChange {
        row: 1,
        col: u32::from(value.starts_with('=')),
        value: value.into(),
    });
    begin_transaction(metadata.clone(), &state, &comments).unwrap();
    batch_set_cells_in_workbook(&state, 0, "1", &changes).unwrap();
    commit_transaction(metadata, &state, &comments).unwrap();
    let book = state.workbook.lock().unwrap();
    assert_eq!(
        book.sheet(0).unwrap().cell(1, 0),
        Some(&CellValue::number(1.0))
    );
    let data = sheet_data(&book, 0).unwrap();
    let result = data
        .iter()
        .find(|cell| (cell.row, cell.col) == (1, 1))
        .unwrap();
    assert_eq!(result.display, "TRUE");
}

#[test]
fn cut_rejects_formula_like_literal_and_keeps_transaction_atomic() {
    let state = test_state();
    let comments = Mutex::new(SheetComments::default());
    let metadata = status_metadata();
    {
        let mut book = state.workbook.lock().unwrap();
        let sheet = book.sheet_mut(0).unwrap();
        sheet.set_cell(0, 0, CellValue::text("=1+2"));
        sheet.set_cell_value(0, 1, "source".into());
        sheet.set_cell_value(1, 0, "Paid".into());
        sheet.set_cell_value(1, 1, "destination".into());
    }
    let before = state.workbook.lock().unwrap().clone();
    let source = [(0, "=1+2"), (1, "source")].map(|(col, value)| CellChange {
        row: 0,
        col,
        value: value.into(),
    });

    begin_transaction(metadata.clone(), &state, &comments).unwrap();
    let result = move_cells_in_workbook(&state, 0, "1", &source, 1, 0);
    commit_transaction(metadata, &state, &comments).unwrap();

    assert!(
        result.is_err_and(|error| error.contains("A2") && error.contains("Open, Paid")),
        "Cut must reject the stored literal at A2"
    );
    let book = state.workbook.lock().unwrap();
    assert!(workbook_deltas_between(&before, &book).is_empty());
    let history = state.history.lock().unwrap();
    assert!(history.undo.is_empty());
    assert!(history.redo.is_empty());
}

#[test]
fn cut_rejects_required_blanks_at_final_destinations_and_vacated_sources() {
    for (source_row, destination_row, source_value) in [(0, 1, ""), (1, 0, "Open")] {
        let state = test_state();
        let comments = Mutex::new(SheetComments::default());
        let metadata = status_metadata();
        {
            let mut book = state.workbook.lock().unwrap();
            book.sheet_mut(0)
                .unwrap()
                .set_cell_value(1, 0, "Open".into());
        }
        let before = state.workbook.lock().unwrap().clone();
        let source = [CellChange {
            row: source_row,
            col: 0,
            value: source_value.into(),
        }];

        begin_transaction(metadata.clone(), &state, &comments).unwrap();
        let result = move_cells_in_workbook(&state, 0, "1", &source, destination_row, 0);
        commit_transaction(metadata, &state, &comments).unwrap();
        assert!(result.is_err_and(|error| error.contains("A2") && error.contains("required")));
        let book = state.workbook.lock().unwrap();
        assert!(workbook_deltas_between(&before, &book).is_empty());
        assert!(state.history.lock().unwrap().undo.is_empty());
    }
}

#[test]
fn cut_accepts_real_formula_and_validates_the_final_overlap() {
    let state = test_state();
    let comments = Mutex::new(SheetComments::default());
    let metadata = status_metadata();
    {
        let mut book = state.workbook.lock().unwrap();
        let sheet = book.sheet_mut(0).unwrap();
        sheet.set_cell(0, 0, CellValue::formula("=1+2"));
        sheet.set_cell_value(1, 0, "Paid".into());
    }
    let source = [
        CellChange {
            row: 0,
            col: 0,
            value: "=1+2".into(),
        },
        CellChange {
            row: 1,
            col: 0,
            value: "Paid".into(),
        },
    ];

    begin_transaction(metadata.clone(), &state, &comments).unwrap();
    move_cells_in_workbook(&state, 0, "1", &source, 1, 0).unwrap();
    commit_transaction(metadata, &state, &comments).unwrap();
    {
        let book = state.workbook.lock().unwrap();
        let sheet = book.sheet(0).unwrap();
        assert!(sheet.cell(0, 0).is_none());
        assert_eq!(sheet.cell(1, 0), Some(&CellValue::formula("=1+2")));
        assert_eq!(sheet.cell(2, 0), Some(&CellValue::text("Paid")));
    }

    assert_eq!(state.history.lock().unwrap().undo.len(), 1);
    restore_history_transaction(&state, &comments, false).unwrap();
    let book = state.workbook.lock().unwrap();
    let sheet = book.sheet(0).unwrap();
    assert_eq!(sheet.cell(0, 0), Some(&CellValue::formula("=1+2")));
    assert_eq!(sheet.cell(1, 0), Some(&CellValue::text("Paid")));
    assert!(sheet.cell(2, 0).is_none());
}

#[test]
fn cut_blocks_malformed_rules_but_keeps_same_location_a_no_op() {
    let state = test_state();
    let comments = Mutex::new(SheetComments::default());
    let mut metadata = status_metadata();
    let rule = &mut metadata["sheet_states"]["1"]["validationRules"][0];
    rule["validation"]["validation_type"] = "UnknownLegacyRule".into();
    {
        let mut book = state.workbook.lock().unwrap();
        book.sheet_mut(0)
            .unwrap()
            .set_cell(0, 0, CellValue::formula("=1+2"));
    }
    let source = [CellChange {
        row: 0,
        col: 0,
        value: "=1+2".into(),
    }];
    begin_transaction(metadata.clone(), &state, &comments).unwrap();
    let result = move_cells_in_workbook(&state, 0, "1", &source, 1, 0);
    assert!(result.is_err_and(|error| error.contains("A2") && error.contains("unreadable")));
    abort_transaction(&state).unwrap();

    metadata["sheet_states"]["1"]["validationRules"][0]["range"] = serde_json::Value::Null;
    begin_transaction(metadata.clone(), &state, &comments).unwrap();
    let result = move_cells_in_workbook(&state, 0, "1", &source, 2, 0);
    assert!(result.is_err_and(|error| error.contains("unreadable range")));
    move_cells_in_workbook(&state, 0, "1", &source, 0, 0).unwrap();
    commit_transaction(metadata, &state, &comments).unwrap();
    let book = state.workbook.lock().unwrap();
    assert_eq!(
        book.sheet(0).unwrap().cell(0, 0),
        Some(&CellValue::formula("=1+2"))
    );
    assert!(state.history.lock().unwrap().undo.is_empty());
}
