# Sprint 29 | Data Validation

## Goal

Make the same saved rule behave consistently when someone types, pastes, clears, replaces or checks cell values. Make it easy to enter an allowed value and find a mistake.

## Delivered

- [x] Check every populated, visible target before Delete or Backspace changes any cell. A rejected batch leaves the workbook and Undo history intact.
- [x] Share literal validation across native edits, Find and Replace and range checks. Use UTF-16 length to match the editor.
- [x] Load a saved rule's settings and original range when the user selects it. **Update Rule** edits the existing entry and preserves its other settings.
- [x] Add an **Allow blank cells** checkbox, readable comparisons, in-cell dropdowns for literal lists and issue navigation. The [user guide](../USER_GUIDE.md#data-validation) walks through a status column.

## Regressions and decisions

Three failures were reproduced before the fixes. A required A2 could be cleared by deleting A1:A2. A length limit of three accepted `Åsa` while typing but the range check counted four bytes. Selecting a saved list and choosing **Validate** sent the default whole-number settings. Permanent tests now cover all three paths.

Review also identified differences between the selected list entry and its stored value. A list code such as `001` keeps its spelling. If a length limit permits both `1.0` and `1`, the value stays numeric and `ISNUMBER` returns TRUE. When several rules apply, the dropdown only offers choices accepted by all of them.

Changing the name of a rule covering A2:A500000 updates metadata without scanning the range. Creating rules and checking values still have a 200,000-cell limit. Checking a range includes hidden rows and shows 25 issues per page. A late reply cannot replace the results for a different rule.

Final review found that Cut could move literal text such as `=1+2` over a validated status. Both the editor and native transaction now check the stored cell type, the final destination values and any blanks left by the move. Selecting a saved rule keeps keyboard focus inside the dialog. Blank cell tooltips follow the interface language in ordinary and frozen panes.

## Verification

After the review fixes, the [local quality gate](../../scripts/verify-local.sh) passed 715 Rust tests, 42 frontend unit tests and 163 Chromium tests. Formatting, Clippy, Svelte, TypeScript, the production build and resource budgets passed. Four new native cases and three new Chromium cases cover the review findings.

The [native tests](../../apps/desktop/src-tauri/src/tests/validation.rs) cover rejection without partial edits, filtered changes, Undo, Redo, save and reopen. Browser tests use simulated desktop commands. The validation dialog fit horizontally at 1024 × 768, 800 × 500 and 390 × 715. Short screens use vertical scrolling.

The XLSX regression inspects worksheet XML and reimports required entries, international list values, both dropdown settings and a text length limit. The separate LibreOffice round trip passed. See the [test matrix](../COMPATIBILITY_MATRIX.md) for individual cases.

Before the review fixes, all seven [optional performance checks](../QUALITY_GATE.md#desktop-performance-checks) passed separately on a development Mac. For 100 single-cell edits in a synthetic 100,000-cell sheet with formulas, the median native transaction took 5.74 ms and the 95th percentile took 5.97 ms. These timings cover ordinary edits and exclude rendering and full-range validation scans.

## Remaining limits

Custom formulas and range-backed or named lists are preserved for XLSX without local expression evaluation. Formula cells skip literal validation. The new cases have not been manually verified in Excel, a packaged Windows installation or on older hardware. See [compatibility](../COMPATIBILITY.md#data-validation).
