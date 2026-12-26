//! Synthetic desktop timings. Run in release mode with one test thread.
use super::*;
use std::time::Instant;

fn populate(sheet: &mut Sheet, rows: u32, formulas: bool) {
    for row in 0..rows {
        for col in 0..10 {
            let value = if formulas && col == 9 {
                format!("=A{}+B{}", row + 1, row + 1)
            } else {
                (row * 10 + col + 1).to_string()
            };
            sheet.set_cell_value(row, col, value);
        }
    }
}

fn populated_state(rows: u32, formulas: bool) -> AppState {
    let state = test_state();
    {
        let mut book = state.workbook.lock().unwrap();
        populate(book.sheet_mut(0).unwrap(), rows, formulas);
        *state.dep_graphs.lock().unwrap() = dependency_graphs_for_workbook(&book).unwrap();
    }
    state
}

#[test]
#[ignore = "manual timing of desktop transactions"]
fn single_cell_edits() {
    for (rows, formulas) in [(1_000, true), (10_000, false), (10_000, true)] {
        let state = populated_state(rows, formulas);
        let comments = Mutex::new(SheetComments::default());
        let mut elapsed = Vec::new();
        for i in 0..103 {
            let change = CellChange {
                row: i * 73 % rows,
                col: 0,
                value: (100_001 + i).to_string(),
            };
            let start = Instant::now();
            begin_transaction(serde_json::json!({}), &state, &comments).unwrap();
            batch_set_cells_in_workbook(&state, 0, "1", &[change]).unwrap();
            commit_transaction(serde_json::json!({}), &state, &comments).unwrap();
            if i >= 3 {
                elapsed.push(start.elapsed());
            }
        }
        elapsed.sort_unstable();
        println!(
            "{rows} rows x 10 columns, formulas={formulas}, 100 edits, p50 {:.2?}, p95 {:.2?}",
            elapsed[49], elapsed[94]
        );
    }
}

#[test]
#[ignore = "manual timing of edits through serialized refresh, including bulk writes"]
fn edit_and_refresh() {
    for (rows, formulas, batch) in [
        (1_000, true, 1),
        (10_000, false, 1),
        (10_000, true, 1),
        (10_000, true, 1_000),
    ] {
        for incremental in [false, true] {
            let state = populated_state(rows, formulas);
            let comments = Mutex::new(SheetComments::default());
            let mut elapsed = Vec::new();
            let mut bytes = 0;
            for i in 0..23 {
                let changes: Vec<_> = (0..batch)
                    .map(|row| CellChange {
                        row,
                        col: 0,
                        value: (100_001 + row + i).to_string(),
                    })
                    .collect();
                let start = Instant::now();
                begin_transaction(serde_json::json!({}), &state, &comments).unwrap();
                let delta = if incremental {
                    batch_set_cells_in_workbook(&state, 0, "1", &changes).unwrap()
                } else {
                    // Same transaction without the optional patch calculation.
                    let mut history = state.history.lock().unwrap();
                    apply_cell_changes(history.pending.as_mut().unwrap(), 0, &changes).unwrap();
                    None
                };
                commit_transaction(serde_json::json!({}), &state, &comments).unwrap();
                let data = delta
                    .unwrap_or_else(|| sheet_data(&state.workbook.lock().unwrap(), 0).unwrap());
                bytes = serde_json::to_vec(&data).unwrap().len();
                let duration = start.elapsed();
                let expected = if incremental {
                    batch * if formulas { 2 } else { 1 }
                } else {
                    rows * 10
                };
                assert_eq!(data.len(), expected as usize);
                if i >= 3 {
                    elapsed.push(duration);
                }
            }
            elapsed.sort_unstable();
            println!(
                "{rows}x10 formulas={formulas} batch={batch} incremental={incremental} bytes={bytes} p50 {:.2?} p95 {:.2?}",
                (elapsed[9] + elapsed[10]) / 2, elapsed[18]
            );
        }
    }
}

#[test]
#[ignore = "manual timing of backup rotation with large unrelated documents"]
fn backup_rotation() {
    let root = std::env::temp_dir().join(format!(
        "900sheets-backup-workload-{}-{}",
        std::process::id(),
        PRIVATE_TEMP_SEQUENCE.fetch_add(1, Ordering::Relaxed)
    ));
    std::fs::create_dir(&root).unwrap();
    let store = NativeBackupStore::new(root.join("backups"));
    let source = root.join("tiny.900sheets");
    let small = native_test_data("10");
    let mut book = Workbook::new();
    populate(book.sheet_mut(0).unwrap(), 10_000, false);
    let large = sheets_json::export_native_workbook_with_metadata(
        &book,
        serde_json::json!({"sheet_states": {}}),
    )
    .unwrap();
    for _ in 0..MAX_NATIVE_BACKUPS_PER_DOCUMENT {
        store.write_for_path(&source, &small).unwrap();
    }
    for unrelated in [0, 5] {
        for i in 0..unrelated {
            let path = root.join(format!("other{i}.900sheets"));
            store.write_for_path(&path, &large).unwrap();
        }
        let mut elapsed = Vec::new();
        for _ in 0..7 {
            let start = Instant::now();
            let result = store.write_for_path(&source, &small).unwrap();
            elapsed.push(start.elapsed());
            assert!(result.rotation_warning.is_none());
        }
        elapsed.sort_unstable();
        assert_eq!(
            store.list(None).unwrap().len(),
            MAX_NATIVE_BACKUPS_PER_DOCUMENT + unrelated
        );
        println!(
            "{unrelated} unrelated 100,000-cell backups, 7 small backup writes, p50 {:.2?}",
            elapsed[3]
        );
    }
    std::fs::remove_dir_all(root).unwrap();
}
