# Sprint 26 | Removing duplicates and filtering numbers

## What changed

[Remove Duplicates](../USER_GUIDE.md#remove-duplicate-rows) now previews how many rows match, lets you exclude a header and supports one or more comparison columns. The first matching record stays. Later records move up within the selected columns, keeping their typed text, supported formulas and direct formatting. A single Undo restores the original records.

The original failure involved three records with a total underneath them. After removing the second Pens row, Books moved up while its formula still read the old, newly empty row.

| Record | Amount | Line total before removal | Line total after removal |
| --- | ---: | --- | --- |
| Pens | 10 | 20 | 20 |
| Pens | 10 | 20 | Removed |
| Books | 30 | `=B4*2` gives 60 | `=B3*2` gives 60 |
| **Total** | | **100** | **80** |

The [native command](../../apps/desktop/src-tauri/src/duplicates.rs) checks supported reference changes before committing. A formula whose relative input would be lost stops the edit. The preview counts matches only. See the [compatibility guide](../COMPATIBILITY.md#duplicate-removal-and-filtering) for exact matching rules and the behavior of references outside the selection.

[Filter Rows](../USER_GUIDE.md#filter-rows) compares the numbers behind the displayed values. A formula showing `$1,200.00` qualifies for **Greater than** `100`. A number displayed as `50%` qualifies for **Less than** `1`. A blank stays out of both comparisons. Invalid thresholds leave the previous filter in place.

## Verification

The [native tests](../../apps/desktop/src-tauri/src/tests/duplicates.rs) cover the Books calculation, typed keys, formatting, reference checks, protection, Undo, Redo, native save and reopen, and recalculation after another edit.

The [browser tests](../../apps/desktop/tests/e2e/spreadsheet-interactions.spec.ts) exercise the desktop controls with simulated Tauri commands. They cover preview and cancellation, rejected edits, view recovery, filter history, wide selections and invalid input.

All 11 new native tests passed. The nine new Chromium cases passed three consecutive runs. Both dialogs fit at 800 × 500 and 1024 × 768. A review found that a failed pending edit could prevent a second filter attempt. The dialog now shows the error and accepts a deliberate retry.

The full local suite passed 684 Rust tests including the LibreOffice round trip, 41 frontend unit tests and 113 Chromium tests. Formatting, Clippy, Svelte, TypeScript, the production build and resource budgets passed. Three optional Rust timings and four browser performance cases were skipped.

## Remaining limits

Cell comments and other position-based features stay at their coordinates. Formulas used as duplicate keys compare by exact source. Filters store a snapshot of hidden rows, so apply again after changing data. Packaged Windows installation and older-hardware performance remain unverified.
