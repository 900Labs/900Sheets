//! Regression coverage for sorting through the desktop transaction boundary.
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

fn number(book: &Workbook, sheet: u32, row: u32, col: u32) -> f64 {
    sheet_data(book, sheet)
        .unwrap()
        .into_iter()
        .find(|c| (c.row, c.col) == (row, col))
        .unwrap()
        .numeric_value
        .unwrap()
}

fn sort(
    state: &AppState,
    comments: &Mutex<SheetComments>,
    range: SortRange,
    ascending: bool,
) -> bool {
    begin_transaction(serde_json::json!({}), state, comments).unwrap();
    let changed = sort_data_inner(0, range, ascending, state).unwrap();
    commit_transaction(serde_json::json!({}), state, comments).unwrap();
    changed
}

fn range(start_row: u32, end_row: u32, end_col: u32, sort_col: u32) -> SortRange {
    SortRange {
        start_row,
        end_row,
        start_col: 0,
        end_col,
        sort_col,
    }
}

#[test]
fn school_budget_sort_survives_history_reopen_and_recalculation() {
    let state = fixture(|book| {
        book.rename_sheet(0, "Budget").unwrap();
        let sheet = book.sheet_mut(0).unwrap();
        for (i, (category, planned, actual)) in [
            ("Learning materials", "1200", "1080"),
            ("Meals", "850", "815"),
            ("Transport", "600", "640"),
            ("Activities", "350", "290"),
        ]
        .into_iter()
        .enumerate()
        {
            let row = i as u32 + 2;
            sheet.set_cell_value(row, 0, category.into());
            sheet.set_cell_value(row, 1, planned.into());
            sheet.set_cell_value(row, 2, actual.into());
            sheet.set_cell_value(row, 3, format!("=B{}-C{}", row + 1, row + 1));
        }
        sheet.set_format(5, 0, CellFormat::new().bold(true));
        sheet.set_cell_value(6, 3, "=SUM(D3:D6)".into());
        sheet.set_cell_value(2, 4, "outside".into());
        let report = book.add_sheet("Report").unwrap();
        book.sheet_mut(report)
            .unwrap()
            .set_cell_value(0, 0, "=Budget!D7".into());
    });
    let comments = Mutex::new(SheetComments::default());
    let before = state.workbook.lock().unwrap().clone();
    sort(&state, &comments, range(2, 5, 3, 0), true);
    assert_eq!(state.history.lock().unwrap().undo.len(), 1);
    let verify = |state: &AppState| {
        let book = state.workbook.lock().unwrap();
        let sheet = book.sheet(0).unwrap();
        for (i, (category, expected)) in [
            ("Activities", 60.0),
            ("Learning materials", 120.0),
            ("Meals", 35.0),
            ("Transport", -40.0),
        ]
        .into_iter()
        .enumerate()
        {
            let row = i as u32 + 2;
            assert_eq!(sheet.cell_value(row, 0).as_deref(), Some(category));
            assert_eq!(
                sheet.cell_value(row, 3),
                Some(format!("=B{}-C{}", row + 1, row + 1))
            );
            assert_eq!(number(&book, 0, row, 3), expected);
        }
        assert_eq!(sheet.get_format(2, 0), Some(&CellFormat::new().bold(true)));
        assert_eq!(sheet.cell_value(2, 4).as_deref(), Some("outside"));
        assert_eq!(sheet.cell_value(6, 3).as_deref(), Some("=SUM(D3:D6)"));
        assert_eq!(
            book.sheet(1).unwrap().cell_value(0, 0).as_deref(),
            Some("=Budget!D7")
        );
        assert_eq!(number(&book, 0, 6, 3), 175.0);
        assert_eq!(number(&book, 1, 0, 0), 175.0);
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
            value: "360".into(),
        }],
    )
    .unwrap();
    commit_transaction(serde_json::json!({}), &reopened, &reopened_comments).unwrap();
    assert_eq!(number(&reopened.workbook.lock().unwrap(), 1, 0, 0), 185.0);
}

#[test]
fn ascending_formula_text_sort_preserves_approximate_vlookup() {
    let state = fixture(|book| {
        let sheet = book.sheet_mut(0).unwrap();
        sheet.set_cell_value(0, 0, r#"=LOWER("APPLE")"#.into());
        sheet.set_cell_value(1, 0, r#"=UPPER("zebra")"#.into());
        sheet.set_cell_value(0, 1, "10".into());
        sheet.set_cell_value(1, 1, "20".into());
        sheet.set_cell_value(0, 3, r#"=VLOOKUP("apple",A1:B2,2,TRUE)"#.into());
    });
    let comments = Mutex::new(SheetComments::default());
    let selection = range(0, 1, 1, 0);
    assert_eq!(number(&state.workbook.lock().unwrap(), 0, 0, 3), 10.0);
    assert!(!sort(&state, &comments, selection, true));
    assert_eq!(number(&state.workbook.lock().unwrap(), 0, 0, 3), 10.0);

    // Exercise a real reorder too, so skipping all text sorts cannot pass.
    assert!(sort(&state, &comments, selection, false));
    assert_eq!(number(&state.workbook.lock().unwrap(), 0, 0, 1), 20.0);
    assert!(sort(&state, &comments, selection, true));
    assert_eq!(number(&state.workbook.lock().unwrap(), 0, 0, 3), 10.0);
}

#[test]
fn case_only_formula_ties_keep_the_first_exact_vlookup_match() {
    let state = fixture(|book| {
        let sheet = book.sheet_mut(0).unwrap();
        sheet.set_cell_value(0, 0, r#"=LOWER("ITEM")"#.into());
        sheet.set_cell_value(1, 0, r#"=UPPER("item")"#.into());
        sheet.set_cell_value(0, 1, "10".into());
        sheet.set_cell_value(1, 1, "20".into());
        sheet.set_cell_value(0, 3, r#"=VLOOKUP("item",A1:B2,2,FALSE)"#.into());
    });
    let comments = Mutex::new(SheetComments::default());
    for ascending in [true, false] {
        assert!(!sort(&state, &comments, range(0, 1, 1, 0), ascending));
        assert_eq!(number(&state.workbook.lock().unwrap(), 0, 0, 3), 10.0);
    }
    assert!(state.history.lock().unwrap().undo.is_empty());
}

#[test]
fn unchanged_sort_reports_no_edit_and_preserves_undo_and_redo() {
    let state = fixture(|book| {
        let sheet = book.sheet_mut(0).unwrap();
        sheet.set_cell_value(0, 0, "1".into());
        sheet.set_cell_value(1, 0, "2".into());
    });
    let comments = Mutex::new(SheetComments::default());
    let selection = range(0, 1, 0, 0);
    assert!(!sort(&state, &comments, selection, true));
    assert!(state.history.lock().unwrap().undo.is_empty());
    assert!(sort(&state, &comments, selection, false));
    assert!(!sort(&state, &comments, selection, false));
    assert_eq!(state.history.lock().unwrap().undo.len(), 1);
    restore_history_transaction(&state, &comments, false).unwrap();
    assert!(!sort(&state, &comments, selection, true));
    restore_history_transaction(&state, &comments, true).unwrap();
    assert_eq!(number(&state.workbook.lock().unwrap(), 0, 0, 0), 2.0);
}

#[test]
fn formula_keys_use_calculated_numbers_in_both_directions_and_keep_ties_stable() {
    for ascending in [true, false] {
        let state = fixture(|book| {
            let sheet = book.sheet_mut(0).unwrap();
            for (row, (key, label)) in [
                ("=10+2", "twelve"),
                ("=3+1", "four formula"),
                ("4", "four literal"),
            ]
            .into_iter()
            .enumerate()
            {
                sheet.set_cell_value(row as u32, 0, key.into());
                sheet.set_cell_value(row as u32, 1, label.into());
            }
        });
        let comments = Mutex::new(SheetComments::default());
        sort(&state, &comments, range(0, 2, 1, 0), ascending);
        let book = state.workbook.lock().unwrap();
        let expected = if ascending {
            ["four formula", "four literal", "twelve"]
        } else {
            ["twelve", "four formula", "four literal"]
        };
        let labels: Vec<_> = (0..3)
            .map(|row| book.sheet(0).unwrap().cell_value(row, 1).unwrap())
            .collect();
        let four = labels
            .iter()
            .position(|label| label == "four formula")
            .unwrap();
        let twelve = labels.iter().position(|label| label == "twelve").unwrap();
        assert_eq!(
            four < twelve,
            ascending,
            "formula result 4 must sort against formula result 12"
        );
        for (row, label) in expected.into_iter().enumerate() {
            assert_eq!(
                book.sheet(0).unwrap().cell_value(row as u32, 1).as_deref(),
                Some(label)
            );
        }
    }
}

#[test]
fn unsafe_sorts_reject_atomically() {
    for case in [
        "bounds",
        "unstable",
        "case change",
        "volatile",
        "transitive volatile",
        "error",
        "cycle",
    ] {
        let state = fixture(|book| {
            let sheet = book.sheet_mut(0).unwrap();
            let cells: &[(u32, u32, &str)] = match case {
                "bounds" => &[(0, 0, "z"), (1, 0, "a"), (1, 1, "=A1")],
                "unstable" => &[
                    (0, 0, "=B$1*2"),
                    (0, 1, "10"),
                    (1, 0, "=B$1"),
                    (1, 1, "-10"),
                ],
                // Sort treats Z and z as a tie, but recalculation must preserve the exact value.
                "case change" => &[(0, 0, "=B$1"), (0, 1, "Z"), (1, 0, "A"), (1, 1, "z")],
                "volatile" => &[(0, 0, "=RAND()"), (1, 0, "1")],
                "transitive volatile" => &[(0, 0, "=B1"), (0, 1, "=RAND()"), (1, 0, "1")],
                "error" => &[(0, 0, "=1/0"), (1, 0, "1")],
                "cycle" => &[(0, 0, "2"), (0, 1, "=B$2"), (1, 0, "1")],
                _ => unreachable!(),
            };
            for &(row, col, value) in cells {
                sheet.set_cell_value(row, col, value.into());
            }
        });
        let comments = Mutex::new(SheetComments::default());
        let before = state.workbook.lock().unwrap().clone();
        begin_transaction(serde_json::json!({}), &state, &comments).unwrap();
        assert!(
            sort_data_inner(0, range(0, 1, 1, 0), true, &state).is_err(),
            "{case}"
        );
        // A caller committing after rejection must not publish partial work.
        commit_transaction(serde_json::json!({}), &state, &comments).unwrap();
        let history = state.history.lock().unwrap();
        assert!(history.undo.is_empty(), "{case}");
        assert!(history.redo.is_empty(), "{case}");
        assert!(
            workbook_deltas_between(&before, &state.workbook.lock().unwrap()).is_empty(),
            "{case}"
        );
    }
}

#[test]
fn partial_sort_preserves_targets_outside_selection_and_on_other_sheets() {
    for sort_col in [0, 2] {
        let state = fixture(|book| {
            let sheet = book.sheet_mut(0).unwrap();
            for (row, (label, amount)) in [("z", "20"), ("a", "10")].into_iter().enumerate() {
                let row = row as u32;
                sheet.set_cell_value(row, 0, label.into());
                sheet.set_cell_value(row, 2, format!("=D{}+Rates!A{}", row + 1, row + 1));
                sheet.set_cell_value(row, 3, amount.into());
            }
            let rates = book.add_sheet("Rates").unwrap();
            let rates = book.sheet_mut(rates).unwrap();
            rates.set_cell_value(0, 0, "2".into());
            rates.set_cell_value(1, 0, "1".into());
        });
        let comments = Mutex::new(SheetComments::default());
        sort(&state, &comments, range(0, 1, 2, sort_col), true);
        let book = state.workbook.lock().unwrap();
        let sheet = book.sheet(0).unwrap();
        for (row, label, formula, expected) in [
            (0, "a", "=D2+Rates!A2", 11.0),
            (1, "z", "=D1+Rates!A1", 22.0),
        ] {
            assert_eq!(
                sheet.cell_value(row, 0).as_deref(),
                Some(label),
                "sort column {sort_col}"
            );
            assert_eq!(
                sheet.cell_value(row, 2).as_deref(),
                Some(formula),
                "sort column {sort_col}"
            );
            assert_eq!(number(&book, 0, row, 2), expected);
        }
        assert_eq!(sheet.cell_value(0, 3).as_deref(), Some("20"));
        assert_eq!(sheet.cell_value(1, 3).as_deref(), Some("10"));
    }
}

#[test]
fn unrelated_volatile_formula_does_not_block_sort() {
    let state = fixture(|book| {
        let sheet = book.sheet_mut(0).unwrap();
        sheet.set_cell_value(0, 0, "2".into());
        sheet.set_cell_value(1, 0, "1".into());
        sheet.set_cell_value(0, 3, "=RAND()".into());
    });
    let comments = Mutex::new(SheetComments::default());
    sort(&state, &comments, range(0, 1, 0, 0), true);
    let book = state.workbook.lock().unwrap();
    assert_eq!(
        book.sheet(0).unwrap().cell_value(0, 0).as_deref(),
        Some("1")
    );
    assert_eq!(
        book.sheet(0).unwrap().cell_value(0, 3).as_deref(),
        Some("=RAND()")
    );
}

#[test]
fn computed_nonfirst_column_tracks_each_record_and_qualified_absolute_reference() {
    let state = fixture(|book| {
        let sheet = book.sheet_mut(0).unwrap();
        for (row, (label, amount)) in [("high", "10"), ("low", "2")].into_iter().enumerate() {
            sheet.set_cell_value(row as u32, 0, label.into());
            sheet.set_cell_value(row as u32, 1, amount.into());
            sheet.set_cell_value(row as u32, 2, format!("=B{}+Rates!$A$1", row + 1));
        }
        let rates = book.add_sheet("Rates").unwrap();
        book.sheet_mut(rates)
            .unwrap()
            .set_cell_value(0, 0, "1".into());
    });
    let comments = Mutex::new(SheetComments::default());
    sort(&state, &comments, range(0, 1, 2, 2), true);
    let book = state.workbook.lock().unwrap();
    let sheet = book.sheet(0).unwrap();
    for (row, (label, expected)) in [("low", 3.0), ("high", 11.0)].into_iter().enumerate() {
        let row = row as u32;
        assert_eq!(sheet.cell_value(row, 0).as_deref(), Some(label));
        assert_eq!(
            sheet.cell_value(row, 2),
            Some(format!("=B{}+Rates!$A$1", row + 1))
        );
        assert_eq!(number(&book, 0, row, 2), expected);
    }
}

#[test]
fn sort_cannot_silently_switch_a_relative_reference_to_another_record() {
    // Sorting swaps b and a. The input of a moving or stationary formula
    // must not be replaced by the amount from a different record.
    for (row, formula) in [(1, "=B3"), (3, "=B2"), (1, "=SUM(B2:B3)")] {
        let state = fixture(|book| {
            let sheet = book.sheet_mut(0).unwrap();
            for (row, label, amount) in [(1, "b", "10"), (2, "a", "20"), (3, "c", "30")] {
                sheet.set_cell_value(row, 0, label.into());
                sheet.set_cell_value(row, 1, amount.into());
            }
            sheet.set_cell_value(row, 2, formula.into());
        });
        let comments = Mutex::new(SheetComments::default());
        let before = state.workbook.lock().unwrap().clone();
        begin_transaction(serde_json::json!({}), &state, &comments).unwrap();
        let err = sort_data_inner(0, range(1, 3, 2, 0), true, &state).unwrap_err();
        assert!(err.contains("move together"), "{formula}: {err}");
        commit_transaction(serde_json::json!({}), &state, &comments).unwrap();
        assert!(workbook_deltas_between(&before, &state.workbook.lock().unwrap()).is_empty());
        assert!(state.history.lock().unwrap().undo.is_empty());
    }
}

#[test]
fn sort_keeps_a_relative_range_when_all_its_rows_move_together() {
    let state = fixture(|book| {
        let sheet = book.sheet_mut(0).unwrap();
        for (row, label, amount) in [(0, "b", "10"), (1, "c", "20"), (2, "a", "90")] {
            sheet.set_cell_value(row, 0, label.into());
            sheet.set_cell_value(row, 1, amount.into());
        }
        sheet.set_cell_value(0, 2, "=SUM(B1:B2)".into());
    });
    let comments = Mutex::new(SheetComments::default());
    sort(&state, &comments, range(0, 2, 2, 0), true);
    let book = state.workbook.lock().unwrap();
    assert_eq!(
        book.sheet(0).unwrap().cell_value(1, 2).as_deref(),
        Some("=SUM(B2:B3)")
    );
    assert_eq!(number(&book, 0, 1, 2), 30.0);
}

#[test]
fn sort_rejects_hidden_rows_without_changes_and_sorts_disjoint_rows() {
    let state = fixture(|book| {
        let sheet = book.sheet_mut(0).unwrap();
        sheet.set_cell_value(0, 0, "3".into());
        sheet.set_cell_value(1, 0, "2".into());
        sheet.set_cell_value(2, 0, "hidden".into());
        book.add_sheet("Report").unwrap();
    });
    let comments = Mutex::new(SheetComments::default());
    let before = state.workbook.lock().unwrap().clone();
    let metadata = serde_json::json!({
        "sheet_states": {
            "1": { "hiddenRows": { "1": false, "2": true } },
            "2": { "hiddenRows": { "0": true } }
        }
    });
    begin_transaction(metadata.clone(), &state, &comments).unwrap();
    let error = sort_data_inner(0, range(0, 2, 0, 0), true, &state).unwrap_err();
    assert!(
        error.contains("hidden") && error.contains("Clear Filter"),
        "{error}"
    );
    commit_transaction(metadata.clone(), &state, &comments).unwrap();
    assert!(workbook_deltas_between(&before, &state.workbook.lock().unwrap()).is_empty());
    assert!(state.history.lock().unwrap().undo.is_empty());

    begin_transaction(metadata.clone(), &state, &comments).unwrap();
    assert!(sort_data_inner(0, range(0, 1, 0, 0), true, &state).unwrap());
    commit_transaction(metadata.clone(), &state, &comments).unwrap();
    {
        let book = state.workbook.lock().unwrap();
        let sheet = book.sheet(0).unwrap();
        assert_eq!(sheet.cell_value(0, 0).as_deref(), Some("2"));
        assert_eq!(sheet.cell_value(1, 0).as_deref(), Some("3"));
        assert_eq!(sheet.cell_value(2, 0).as_deref(), Some("hidden"));
    }
    let undone = restore_history_transaction(&state, &comments, false).unwrap();
    assert_eq!(undone.metadata, metadata);
    assert!(workbook_deltas_between(&before, &state.workbook.lock().unwrap()).is_empty());
}
