# XLSX compatibility check

This procedure tests the supported XLSX subset with invented data. It does not use customer workbooks, personal information, or private business records.

## What the generated fixture contains

The `community_budget_compatibility_fixture` creates a small community-event budget with:

- Two worksheets whose order is resolved through OOXML relationship IDs
- Text, numbers, direct cell formatting, number formats, local formulas, and a quoted cross-sheet formula
- List and decimal validation rules
- A cell-value conditional-format rule with font and fill colors

900Sheets generates the input workbook. A separate [Excel-saved copy](#excel-saved-regression-fixture) is available for automated checks.

Generate a fresh copy outside the repository:

```bash
cargo run -p sheets-xlsx --example generate_compat -- /tmp/900sheets-community-budget.xlsx
```

Run the deterministic crate checks first:

```bash
cargo test -p sheets-xlsx
```

When LibreOffice is installed, the external test opens and re-saves the same generated data, then verifies cells, formulas, direct formatting, validation, and the supported conditional-format rule.

## Excel-saved regression fixture

On 2026-12-30, Excel for Mac 16.118.1 on macOS 27.3 opened a fresh copy of the invented budget generated from [3b55d238](https://github.com/900Labs/900Sheets/commit/3b55d2384ad2cac693806698e97fc4b5ff2ad465). Save As produced an Excel workbook without any cell edits. This is separate from the edited Sprint 18 workbook.

The [sanitized Excel copy](../crates/sheets-xlsx/tests/fixtures/community-budget-excel.xlsx) retains the cell data, formulas and rules. Preparation removed author and timestamp properties, the original directory, workbook window state, revision information and transient worksheet identifiers. The ZIP entry metadata was normalized. Only the sanitized copy belongs in the repository.

Run the [regression tests](../crates/sheets-xlsx/tests/excel_compat.rs) without Excel installed.

```bash
cargo test --locked -p sheets-xlsx --test excel_compat
```

The tests check the saved package for personal properties and external links, then import it in 900Sheets. They compare both sheets with the original budget, change `Community Budget!C2` from `1180` to `1175` and check the reimported export. The checks cover values, formula text and types, both validation rules and the conditional format. The manual procedure below also checks how Excel displays and edits the workbook.

## Manual Microsoft Excel procedure

Use a fresh generated fixture for each check. Never overwrite the source fixture.

1. Record the date, operating system, and exact Excel version.
2. Generate `/tmp/900sheets-community-budget.xlsx` with the command above.
3. Open the file in Microsoft Excel. Record any repair, compatibility, or security warning before continuing.
4. Confirm that `Community Budget` appears before `Assumptions`.
5. Confirm that the blue header style, percentage number format, totals, difference formulas, and projected-contingency cross-sheet formula are present.
6. Confirm that cells `A2:A4` on `Community Budget` offer the category list and that `B2` on `Assumptions` accepts values from 0 through 0.25.
7. Confirm that a negative value in `D2:D4` receives the configured red conditional format.
8. Change `Community Budget!C2` from `1180` to `1175` and add `Excel manual check` to `A7`.
9. Save As `/tmp/900sheets-community-budget-excel-resaved.xlsx` in XLSX format.
10. Close Excel, reopen the saved file in Excel, and repeat steps 4 through 7.
11. Open the Excel-resaved file in 900Sheets. Confirm the changed value, marker text, formulas, supported direct styles, validation rules, and supported conditional format.
12. Export the workbook from 900Sheets to a third filename, reopen it in Excel, and repeat steps 4 through 7.

Record each result as Pass, Fail, or Not checked. A warning, repaired-record message, missing rule, or changed formula is a failure and should include the exact message and affected cell or range. Do not broaden a passing result beyond the tested Excel version and platform.

The synthetic fixture completed the round trip in Microsoft Excel for Mac 16.115 on macOS 27.2. [Sprint 18 records the observed results](sprints/sprint-18.md#excel-for-mac-round-trip).

## Supported feature records

The typed `XlsxDocument` API carries supported worksheet metadata alongside the workbook. `import_document` and `export_document` currently map:

- Whole-number, decimal, list, date, time, text-length, and custom validation records
- Validation formulas, prompts, error messages, dropdown behavior, blank behavior, operators, and error styles
- Cell-value, formula, text contains, text does not contain, text begins with, text ends with, blanks, nonblanks, and duplicate-value conditional-format rules
- Differential font, fill, border, and number-format properties used by those rules
- Multiple `sqref` ranges as separate sheet-scoped rules

The original `import_workbook` and `export_workbook` helpers remain cell-and-direct-style APIs. The desktop commands use the document API and map each feature vector to the stable identity of the relationship-selected sheet. The `xlsx_features_follow_imported_sheet_stable_ids` desktop regression covers that boundary.

Malformed XML is still bounded by the XLSX entry-size limit. Combined imported validation and conditional-format ranges are limited to 100,000 records per workbook, and a single `sqref` list is stopped at that same limit before it can grow without bound.

## Excel tables and charts

The generated budget fixture does not exercise Excel tables or charts. The [XLSX compatibility reference](COMPATIBILITY.md#xlsx-compatibility) lists the supported table metadata, chart families, series references and anchors. Separate [export and reimport tests](../crates/sheets-xlsx/src/export.rs) cover them, including `excel_tables_roundtrip_through_xlsx` and `every_round_trip_chart_family_round_trips_its_type_and_anchor`.

## Deferred XLSX objects

The following remain deferred and must not be described as preserved:

- Pivot caches, scatter charts, additional chart families in a combination chart and detailed chart styling
- Macros and VBA projects
- Images, shapes, and embedded objects
- External workbook links
- Table slicers
- Conditional formats outside the supported set, including color scales, data bars, icon sets, top or bottom rules, average rules, errors, no-errors rules, and unique-value rules
- Theme, indexed, and automatic colors that do not contain a direct RGB value

Keep the original workbook when testing files that contain unsupported records. XLSX export is not a lossless pass-through for those objects.

The typed exporter rejects unsupported 900Sheets conditional-format types and invalid range mappings instead of silently omitting them.
