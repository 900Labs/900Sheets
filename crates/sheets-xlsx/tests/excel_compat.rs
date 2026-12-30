use sheets_fixtures::community_budget_compatibility_fixture;
use sheets_xlsx::{export_document, import_document, XlsxDocument};
use std::io::{Cursor, Read};

// Excel for Mac saved the invented budget. See docs/XLSX_COMPATIBILITY_CHECK.md
// for provenance and the metadata removed before adding this fixture.
const EXCEL_BUDGET: &[u8] = include_bytes!("fixtures/community-budget-excel.xlsx");

fn check_budget(document: &XlsxDocument, actual: &str) {
    let expected = community_budget_compatibility_fixture();
    assert_eq!(document.workbook.sheet_count(), 2);
    for index in 0..2 {
        let sheet = document.workbook.sheet(index).unwrap();
        let original = expected.workbook.sheet(index).unwrap();
        assert_eq!(sheet.name(), original.name());
        for ((row, col), cell) in original.iter_cells() {
            let value = if (index, row, col) == (0, 1, 2) {
                actual
            } else {
                &cell.raw
            };
            let restored = sheet.cell(row, col).unwrap();
            assert_eq!(restored.raw, value, "sheet {index} at ({row}, {col})");
            assert_eq!(restored.is_formula(), cell.is_formula());
        }
        let features = &document.sheet_features[index];
        assert_eq!(features.validations.len(), 1);
        let received = &features.validations[0];
        let rule = &expected.validations[index][0];
        assert_eq!(received.range, rule.range);
        let (got, want) = (&received.validation, &rule.validation);
        assert_eq!(got.validation_type, want.validation_type);
        assert_eq!(got.operator, want.operator);
        assert_eq!(got.allow_blank, want.allow_blank);
        assert_eq!(got.show_dropdown, want.show_dropdown);
        assert_eq!(got.source, want.source);
        assert_eq!(got.formula1, want.formula1);
        assert_eq!(got.formula2, want.formula2);
    }

    let rules = &document.sheet_features[0].conditional_formats;
    assert_eq!(rules.len(), 1);
    let rule = &rules[0];
    assert_eq!(rule.range, (1, 3, 3, 3));
    assert_eq!(rule.operator, expected.conditional_formats[0][0].operator);
    assert_eq!(rule.value1.as_deref(), Some("0"));
    assert_eq!(rule.format.bg_color.as_deref(), Some("#FFC7CE"));
    assert_eq!(rule.format.font_color.as_deref(), Some("#9C0006"));
}

#[test]
fn shared_budget_fixture_omits_personal_properties_and_external_links() {
    let mut archive = zip::ZipArchive::new(Cursor::new(EXCEL_BUDGET)).unwrap();
    for index in 0..archive.len() {
        let mut part = archive.by_index(index).unwrap();
        let mut xml = String::new();
        part.read_to_string(&mut xml).unwrap();
        let document = roxmltree::Document::parse(&xml).unwrap();
        for node in document.descendants().filter(|n| n.is_element()) {
            assert!(
                !matches!(
                    node.tag_name().name(),
                    "creator"
                        | "lastModifiedBy"
                        | "Company"
                        | "Manager"
                        | "absPath"
                        | "revisionPtr"
                ),
                "unexpected document metadata in {}",
                part.name().unwrap()
            );
            assert_ne!(node.attribute("TargetMode"), Some("External"));
        }
    }
}

#[test]
fn excel_saved_budget_preserves_rules_and_formulas_after_an_edit() {
    let mut budget = import_document(EXCEL_BUDGET).unwrap();
    check_budget(&budget, "1180");
    budget
        .workbook
        .sheet_mut(0)
        .unwrap()
        .set_cell_value(1, 2, "1175".into());
    let exported = export_document(&budget).unwrap();
    check_budget(&import_document(&exported).unwrap(), "1175");
}
