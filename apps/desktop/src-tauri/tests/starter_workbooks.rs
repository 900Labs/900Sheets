use serde::Deserialize;
use sheets_core::workbook::Workbook;
use sheets_json::{export_native_workbook, import_native_workbook};
use std::process::Command;

#[derive(Deserialize)]
struct Starter {
    id: String,
    changes: Vec<Change>,
}

#[derive(Deserialize)]
struct Change {
    row: u32,
    col: u32,
    value: String,
}

#[test]
#[ignore = "release check uses Node.js to load the desktop template catalog"]
fn every_starter_preserves_edits_and_formulas_on_native_reopen() {
    let output = Command::new("node")
        .current_dir(env!("CARGO_MANIFEST_DIR"))
        .args(["--input-type=module", "--eval", r#"
            import { STARTER_TEMPLATES, templateCellChanges } from '../src/lib/utils/starterTemplates.js'
            console.log(JSON.stringify(STARTER_TEMPLATES.map(({id}) =>
                ({id, changes: templateCellChanges(id)}))))
        "#])
        .output()
        .expect("Node.js is required for this release check");
    assert!(
        output.status.success(),
        "{}",
        String::from_utf8_lossy(&output.stderr)
    );
    let starters: Vec<Starter> = serde_json::from_slice(&output.stdout).unwrap();
    assert_eq!(starters.len(), 4);
    for Starter { id, changes } in starters {
        let mut book = Workbook::new();
        let sheet = book.sheet_mut(0).unwrap();
        for change in &changes {
            sheet.set_cell_value(change.row, change.col, change.value.clone());
        }
        let input = changes
            .iter()
            .find(|c| c.value.parse::<u32>().is_ok())
            .unwrap();
        let edited = (input.value.parse::<u32>().unwrap() + 1).to_string();
        sheet.set_cell_value(input.row, input.col, edited.clone());

        let saved = export_native_workbook(&book).unwrap();
        let reopened = import_native_workbook(&saved).unwrap();
        let sheet = reopened.sheet(0).unwrap();
        assert!(changes.iter().any(|c| c.value.starts_with('=')), "{id}");
        for Change { row, col, value } in &changes {
            let expected = if (*row, *col) == (input.row, input.col) {
                &edited
            } else {
                value
            };
            let cell = sheet.cell(*row, *col);
            assert_eq!(
                cell.map(|c| c.raw.as_str()).unwrap_or(""),
                expected,
                "{id} ({row}, {col})"
            );
            assert_eq!(
                cell.is_some_and(|c| c.is_formula()),
                expected.starts_with('='),
                "{id} ({row}, {col})"
            );
        }
    }
}
