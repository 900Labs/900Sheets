# Sprint 25 | Sorting rows with formulas

## Goal

Keep calculated amounts with their records when sorting a table and order rows by the values users see before display formatting.

## Delivered

- [x] Sort rows by a chosen column in either direction and preserve the original order of ties.
- [x] Update supported relative row references and move direct formats with the selected cells.
- [x] Add **Data > Sort Range...** with a column picker, a header checkbox, an order selector and the number of data rows. Keep the two quick sorts.
- [x] Cover calculation, rollback, undo, redo, reopening and view recovery with permanent [native](../../apps/desktop/src-tauri/src/tests/sort.rs) and [browser](../../apps/desktop/tests/e2e/spreadsheet-interactions.spec.ts) tests.

## Fixes and decisions

Sorting School Budget by category used to put Activities in row 3 with the formula `=B6-C6`. All four amounts were wrong even though the total stayed 175. The moved formula is now `=B3-C3`. A column containing `=10+2` and `=3+1` now sorts numerically as 4 then 12 in ascending order.

| School Budget sorted by category | Remaining |
| --- | ---: |
| Activities | 60 |
| Learning materials | 120 |
| Meals | 35 |
| Transport | −40 |
| **Total** | **175** |

A relative reference to another selected row is safe to translate when both rows move together. Review found that applying the same offset to unrelated records could silently switch the formula's input. The [sorter](../../crates/sheets-core/src/data_tools.rs) now checks which rows stay together, including dependencies of stationary formulas. The [translator](../../crates/sheets-formula/src/sort.rs) leaves references to unselected cells and other sheets intact.

If recalculation changes a value used for ordering, the entire sort stops. A failed read after a successful sort offers **Retry loading sheet** and leaves the completed sort in history. See the [user guide](../USER_GUIDE.md#sort-rows) and [compatibility limits](../COMPATIBILITY.md#sorting).

Review caught two more cases. Sorting text by case could put `ZEBRA` before `apple` and make an approximate `VLOOKUP` fail. Sort now shares the lookup comparison and preserves the first match among case-only ties. Sorting rows already in order used to prompt for unsaved changes. Both the dialog and quick sorts now preserve the existing save status, recovery schedule and history when no rows move.

## Verification

The standard local gate passed 673 Rust tests including the LibreOffice round trip, 41 frontend unit tests and 104 Chromium tests. Formatting, Clippy, Svelte, TypeScript, the production build and resource budgets passed. Three optional Rust timings and four browser performance cases were skipped.

All eight Sort cases passed three consecutive Chromium runs with a simulated desktop backend. Visual checks covered the dialog at 1024 × 768 and 800 × 500. A local Rust check using the starter catalog confirmed all four amounts and the 175 total when ordered by either Category or Remaining.

## Remaining limits

Sort uses one column. Multi-column sorting and moving position-based features such as comments are outside this sprint. Packaged Windows installation and older-hardware performance remain unverified.
