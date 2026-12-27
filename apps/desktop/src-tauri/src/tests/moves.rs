//! Exercise the real workbook transaction, dependency graph and native file format.
use super::*;

fn fixture(setup: impl FnOnce(&mut Workbook)) -> AppState {
    let state = test_state();
    {
        let mut book = state.workbook.lock().unwrap();
        setup(&mut book);
        *state.dep_graphs.lock().unwrap() = dependency_graphs_for_workbook(&book).unwrap();
    }
    state
}

fn source(row: u32, col: u32, value: &str) -> CellChange {
    CellChange {
        row,
        col,
        value: value.into(),
    }
}

fn number(book: &Workbook, sheet: u32, row: u32, col: u32) -> f64 {
    sheet_data(book, sheet)
        .unwrap()
        .into_iter()
        .find(|c| (c.row, c.col) == (row, col))
        .unwrap()
        .numeric_value
        .unwrap()
}

#[test]
fn move_preserves_literal_text_and_blanks_in_a_formula_workbook() {
    let state = fixture(|book| {
        let sheet = book.sheet_mut(0).unwrap();
        sheet.set_cell(0, 0, CellValue::text("=A1"));
        sheet.set_cell(0, 1, CellValue::text("0012"));
        sheet.set_cell_value(1, 2, "=SUM(B1:B2)".into());
        sheet.set_cell_value(2, 0, "=1+2".into());
    });
    let comments = Mutex::new(SheetComments::default());
    let cells = [source(0, 0, "=A1"), source(0, 1, "0012"), source(0, 2, "")];
    begin_transaction(serde_json::json!({}), &state, &comments).unwrap();
    move_cells_in_workbook(&state, 0, "1", &cells, 1, 0).unwrap();
    commit_transaction(serde_json::json!({}), &state, &comments).unwrap();
    let book = state.workbook.lock().unwrap();
    let sheet = book.sheet(0).unwrap();
    assert_eq!(sheet.cell(1, 0), Some(&CellValue::text("=A1")));
    assert_eq!(sheet.cell(1, 1), Some(&CellValue::text("0012")));
    assert_eq!(sheet.cell(1, 2), None);
    assert_eq!(number(&book, 0, 2, 0), 3.0);
}

#[test]
fn overlapping_move_retargets_once_across_sheets_undo_redo_and_native_reopen() {
    let state = fixture(|book| {
        book.rename_sheet(0, "Q1 Data").unwrap();
        let sheet = book.sheet_mut(0).unwrap();
        sheet.set_cell_value(0, 0, "7".into());
        sheet.set_cell_value(0, 1, "=A1+$D$1".into());
        sheet.set_cell_value(0, 2, "old".into());
        sheet.set_cell_value(0, 3, "5".into());
        sheet.set_cell_value(0, 4, "=$A$1+B$1+$D1".into());
        let report = book.add_sheet("Report").unwrap();
        book.sheet_mut(report)
            .unwrap()
            .set_cell_value(0, 0, "='Q1 Data'!$B1*2".into());
    });
    let comments = Mutex::new(SheetComments::default());
    let before = state.workbook.lock().unwrap().clone();
    let cells = [source(0, 0, "7"), source(0, 1, "=A1+$D$1")];
    begin_transaction(serde_json::json!({}), &state, &comments).unwrap();
    move_cells_in_workbook(&state, 0, "1", &cells, 0, 1).unwrap();
    commit_transaction(serde_json::json!({}), &state, &comments).unwrap();
    assert_eq!(state.history.lock().unwrap().undo.len(), 1);
    let verify = |state: &AppState| {
        let book = state.workbook.lock().unwrap();
        let sheet = book.sheet(0).unwrap();
        let report = book.sheet(1).unwrap();
        assert_eq!(sheet.cell(0, 0), None);
        assert_eq!(sheet.cell_value(0, 1).as_deref(), Some("7"));
        assert_eq!(sheet.cell_value(0, 2).as_deref(), Some("=B1+$D$1"));
        assert_eq!(sheet.cell_value(0, 4).as_deref(), Some("=$B$1+C$1+$D1"));
        assert_eq!(report.cell_value(0, 0).as_deref(), Some("='Q1 Data'!$C1*2"));
        assert_eq!(number(&book, 0, 0, 4), 24.0);
        assert_eq!(number(&book, 1, 0, 0), 24.0);
        let graph = state.dep_graphs.lock().unwrap();
        let deps = graph
            .get_dependencies_key(CellKey::new(report.stable_id(), 0, 0))
            .unwrap();
        assert_eq!(
            deps,
            &HashSet::from([CellKey::new(sheet.stable_id(), 0, 2)])
        );
    };
    verify(&state);
    restore_history_transaction(&state, &comments, false).unwrap();
    assert!(workbook_deltas_between(&before, &state.workbook.lock().unwrap()).is_empty());
    restore_history_transaction(&state, &comments, true).unwrap();
    verify(&state);

    let data = export_native_contents(serde_json::json!({}), &state, &comments).unwrap();
    let reopened = test_state();
    let comments = Mutex::new(SheetComments::default());
    import_native_contents(&data, &reopened, &comments).unwrap();
    verify(&reopened);
    begin_transaction(serde_json::json!({}), &reopened, &comments).unwrap();
    batch_set_cells_in_workbook(&reopened, 0, "1", &[source(0, 1, "9")]).unwrap();
    commit_transaction(serde_json::json!({}), &reopened, &comments).unwrap();
    assert_eq!(number(&reopened.workbook.lock().unwrap(), 1, 0, 0), 28.0);
}

#[test]
fn whole_range_moves_without_retargeting_local_references_on_other_sheets() {
    let state = fixture(|book| {
        book.rename_sheet(0, "Data").unwrap();
        let sheet = book.sheet_mut(0).unwrap();
        sheet.set_cell_value(0, 0, "3".into());
        sheet.set_cell_value(1, 0, "4".into());
        let report = book.add_sheet("Report").unwrap();
        let sheet = book.sheet_mut(report).unwrap();
        sheet.set_cell_value(0, 0, "2".into());
        sheet.set_cell_value(0, 1, "=SUM(Data!$A1:A$2)+A1".into());
    });
    let comments = Mutex::new(SheetComments::default());
    let cells = [source(0, 0, "3"), source(1, 0, "4")];
    begin_transaction(serde_json::json!({}), &state, &comments).unwrap();
    move_cells_in_workbook(&state, 0, "1", &cells, 1, 1).unwrap();
    commit_transaction(serde_json::json!({}), &state, &comments).unwrap();
    let book = state.workbook.lock().unwrap();
    assert_eq!(
        book.sheet(1).unwrap().cell_value(0, 1).as_deref(),
        Some("=SUM(Data!$B2:B$3)+A1")
    );
    assert_eq!(number(&book, 1, 0, 1), 9.0);
}

#[test]
fn rejected_move_cannot_publish_partial_writes_or_add_undo_history() {
    for case in [
        "split",
        "cycle",
        "locked",
        "dynamic",
        "gap",
        "duplicate",
        "overflow",
    ] {
        let value = if case == "cycle" { "=B2" } else { "3" };
        let state = fixture(|book| {
            book.rename_sheet(0, "Data").unwrap();
            let sheet = book.sheet_mut(0).unwrap();
            sheet.set_cell_value(1, 0, value.into());
            sheet.set_cell_value(1, 1, "8".into());
            let report = book.add_sheet("Report").unwrap();
            let formula = match case {
                "split" => "=SUM(Data!A1:A3)",
                "dynamic" => "=INDIRECT(\"Data!A2\")",
                _ => "=Data!A2",
            };
            book.sheet_mut(report)
                .unwrap()
                .set_cell_value(0, 0, formula.into());
        });
        if case == "locked" {
            let mut protection = SheetProtection::default();
            protection.protect("");
            state
                .protections
                .lock()
                .unwrap()
                .extend([SheetProtection::default(), protection]);
        }
        let comments = Mutex::new(SheetComments::default());
        let before = state.workbook.lock().unwrap().clone();
        let mut cells = vec![source(1, 0, value)];
        match case {
            "gap" => cells.push(source(1, 2, "")),
            "duplicate" => cells.push(source(1, 0, value)),
            _ => {}
        }
        let row = if case == "overflow" { u32::MAX } else { 1 };
        begin_transaction(serde_json::json!({}), &state, &comments).unwrap();
        assert!(
            move_cells_in_workbook(&state, 0, "1", &cells, row, 1).is_err(),
            "{case}"
        );
        // Even a caller that commits after rejection must not publish a partial edit.
        commit_transaction(serde_json::json!({}), &state, &comments).unwrap();
        assert!(state.history.lock().unwrap().undo.is_empty(), "{case}");
        assert!(
            workbook_deltas_between(&before, &state.workbook.lock().unwrap()).is_empty(),
            "{case}"
        );
    }
}

#[test]
fn school_budget_move_keeps_the_planned_total_and_each_remaining_amount() {
    // The Planned, Actual and Remaining columns from the School Budget template.
    let planned = ["1200", "850", "600", "350"];
    let actual = ["1080", "815", "640", "290"];
    let state = fixture(|book| {
        let sheet = book.sheet_mut(0).unwrap();
        for (i, (plan, cost)) in planned.iter().zip(actual).enumerate() {
            let row = i as u32 + 2;
            let n = row + 1;
            sheet.set_cell_value(row, 1, (*plan).into());
            sheet.set_cell_value(row, 2, cost.into());
            sheet.set_cell_value(row, 3, format!("=B{n}-C{n}"));
        }
        sheet.set_cell_value(6, 1, "=SUM(B3:B6)".into());
        sheet.set_cell_value(6, 3, "=SUM(D3:D6)".into());
    });
    let comments = Mutex::new(SheetComments::default());
    let cells: Vec<_> = planned
        .iter()
        .enumerate()
        .map(|(i, value)| source(i as u32 + 2, 1, value))
        .collect();
    begin_transaction(serde_json::json!({}), &state, &comments).unwrap();
    let error = move_cells_in_workbook(&state, 0, "1", &cells[1..2], 3, 4).unwrap_err();
    assert!(error.contains("split a formula range"));
    abort_transaction(&state).unwrap();
    begin_transaction(serde_json::json!({}), &state, &comments).unwrap();
    move_cells_in_workbook(&state, 0, "1", &cells, 2, 4).unwrap();
    commit_transaction(serde_json::json!({}), &state, &comments).unwrap();
    let book = state.workbook.lock().unwrap();
    let sheet = book.sheet(0).unwrap();
    assert_eq!(sheet.cell_value(6, 1).as_deref(), Some("=SUM(E3:E6)"));
    assert_eq!(number(&book, 0, 6, 1), 3000.0);
    for (i, expected) in [120.0, 35.0, -40.0, 60.0].into_iter().enumerate() {
        assert_eq!(number(&book, 0, i as u32 + 2, 3), expected);
    }
    assert_eq!(number(&book, 0, 6, 3), 175.0);
}

#[test]
fn move_coordinate_limit_counts_the_union_and_additional_rewritten_formulas() {
    let state = fixture(|book| {
        book.sheet_mut(0)
            .unwrap()
            .set_cell_value(0, 1, "=A1".into());
    });
    let comments = Mutex::new(SheetComments::default());
    let height = (MAX_TRANSACTION_CELLS / 2) as u32;
    let cells: Vec<_> = (0..height).map(|row| source(row, 0, "")).collect();
    begin_transaction(serde_json::json!({}), &state, &comments).unwrap();
    // Two disjoint rectangles fill the budget. The extra formula would exceed it.
    let error = move_cells_in_workbook(&state, 0, "1", &cells, height, 0).unwrap_err();
    assert!(error.contains("coordinate"));
    // Sharing one position makes room for that formula, even with an all-blank source.
    move_cells_in_workbook(&state, 0, "1", &cells, height - 1, 0).unwrap();
    commit_transaction(serde_json::json!({}), &state, &comments).unwrap();
    let book = state.workbook.lock().unwrap();
    assert_eq!(
        book.sheet(0).unwrap().cell_value(0, 1),
        Some(format!("=A{height}"))
    );
}

#[test]
fn move_rejects_hidden_source_destination_and_formula_rewrites_atomically() {
    let state = fixture(|book| {
        book.rename_sheet(0, "Data").unwrap();
        let data = book.sheet_mut(0).unwrap();
        data.set_cell_value(0, 0, "7".into());
        data.set_cell_value(2, 0, "old destination".into());
        data.set_cell_value(4, 0, "=A1".into());
        let report = book.add_sheet("Report").unwrap();
        book.sheet_mut(report)
            .unwrap()
            .set_cell_value(4, 0, "=Data!A1".into());
    });
    let comments = Mutex::new(SheetComments::default());
    let before = state.workbook.lock().unwrap().clone();
    let cells = [source(0, 0, "7"), source(1, 0, "")];

    for (sheet_id, hidden_row) in [("1", "1"), ("1", "3"), ("1", "4"), ("2", "4")] {
        let metadata = serde_json::json!({
            "sheet_states": { (sheet_id): { "hiddenRows": { (hidden_row): true } } }
        });
        begin_transaction(metadata.clone(), &state, &comments).unwrap();
        let error = move_cells_in_workbook(&state, 0, "1", &cells, 2, 0).unwrap_err();
        assert!(
            error.contains("hidden") && error.contains("Clear Filter"),
            "{error}"
        );
        if sheet_id == "2" {
            assert!(error.contains("Report"), "{error}");
        }
        // Even a commit after the rejection must leave workbook and history untouched.
        commit_transaction(metadata, &state, &comments).unwrap();
        assert!(workbook_deltas_between(&before, &state.workbook.lock().unwrap()).is_empty());
        assert!(state.history.lock().unwrap().undo.is_empty());
    }
}

#[test]
fn move_of_visible_cells_leaves_unrelated_hidden_formulas_and_filters_intact() {
    let state = fixture(|book| {
        book.rename_sheet(0, "Data").unwrap();
        book.sheet_mut(0).unwrap().set_cell_value(0, 0, "7".into());
        let report = book.add_sheet("Report").unwrap();
        let report = book.sheet_mut(report).unwrap();
        report.set_cell_value(1, 0, "=Data!A1".into());
        report.set_cell_value(2, 0, "=1+2".into());
    });
    let comments = Mutex::new(SheetComments::default());
    let metadata = serde_json::json!({
        "sheet_states": {
            "1": { "hiddenRows": { "1": true, "2": false } },
            "2": { "hiddenRows": { "0": true, "2": true } }
        }
    });
    let before = state.workbook.lock().unwrap().clone();
    begin_transaction(metadata.clone(), &state, &comments).unwrap();
    move_cells_in_workbook(&state, 0, "1", &[source(0, 0, "7")], 2, 0).unwrap();
    commit_transaction(metadata.clone(), &state, &comments).unwrap();
    {
        let book = state.workbook.lock().unwrap();
        assert_eq!(book.sheet(0).unwrap().cell(0, 0), None);
        assert_eq!(
            book.sheet(0).unwrap().cell_value(2, 0).as_deref(),
            Some("7")
        );
        let report = book.sheet(1).unwrap();
        assert_eq!(report.cell_value(1, 0).as_deref(), Some("=Data!A3"));
        assert_eq!(report.cell_value(2, 0).as_deref(), Some("=1+2"));
    }
    let undone = restore_history_transaction(&state, &comments, false).unwrap();
    assert_eq!(undone.metadata, metadata);
    assert!(workbook_deltas_between(&before, &state.workbook.lock().unwrap()).is_empty());
}
