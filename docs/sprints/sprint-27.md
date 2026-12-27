# Sprint 27 | Editing filtered rows

## Goal

Protect filtered-out records during everyday edits. Make the selection totals and the clipboard agree with the rows the user can see.

## What changed

With row 3 hidden, selecting B2 through B4 used to include all three amounts in Copy and Delete. Pasting two lines at B2 overwrote B3 and left B4 unchanged. The [filtered editing guide](../USER_GUIDE.md#edit-visible-rows) uses this example.

| Cell | Status | Original amount | After pasting 11 and 31 | After Undo |
| --- | --- | ---: | ---: | ---: |
| B2 | Open | 10 | 11 | 10 |
| B3 | Paid, hidden | 200 | 200 | 200 |
| B4 | Open | 30 | 31 | 30 |
| **Visible sum** | | **40** | **42** | **40** |

- [x] Copy, Delete, Backspace, direct formatting and selection statistics skip hidden rows. The status bar shows the visible and hidden row counts.
- [x] Paste checks the entire destination, skips hidden rows and translates copied formulas using each source and destination row. A filtered multirow selection limits how far down the paste can go.
- [x] Cut, Sort, template insertion and new conditional formatting rules stop when their rectangles include hidden rows. A move also stops if a hidden formula would need rewriting on any sheet.
- [x] If a filter hides the active cell, the editor uses the first visible row in the selection. With no visible rows, the formula bar stays empty and editing pauses until the user selects a visible cell or changes the filter.

## Review and verification

The [native tests](../../apps/desktop/src-tauri/src/tests/filtered.rs) check rejected batches, Undo, Redo, native save and reopening. The worksheet total across B2:B4 still includes B3 and changes from 240 to 242. The [move tests](../../apps/desktop/src-tauri/src/tests/moves.rs) cover hidden references on the current sheet and another sheet. The [sort tests](../../apps/desktop/src-tauri/src/tests/sort.rs) check rejection and a successful sort outside the hidden rows.

Six [browser regressions](../../apps/desktop/tests/e2e/spreadsheet-interactions.spec.ts) failed on the previous version. Review added checks for a canceled Cut, a failed clipboard write, reapplying a filter and switching sheets when the first row is hidden.

Three more tests reproduced two issues on the initial PR commit. If Paste or Delete fails while the user is editing the same cell, the draft stays intact. Pressing Escape then restores the cell's actual value in the formula bar. Copy and Cut now write to the system clipboard in order, so a delayed Cut cannot replace a newer Copy. The test also checks that a later paste from another app still works.

All 19 filtered selection cases, six delayed paste cases and the failed paste during Save passed three consecutive runs with simulated desktop commands and clipboard access.

The [local quality gate](../../scripts/verify-local.sh) passed 689 Rust tests including the LibreOffice round trip, 42 frontend unit tests and 132 Chromium tests. Formatting, Clippy, Svelte, TypeScript, the production build and resource budgets passed. The visible row counts, zoom controls and Sort warning fit at 800 × 500 and 1024 × 768.

All seven [optional performance checks](../QUALITY_GATE.md#desktop-performance-checks) passed separately on a development Mac. They used synthetic data, including sheets with 100,000 cells. The four browser workloads used a simulated desktop backend.

## Remaining limits

Filters preserve row visibility until reapplied. Worksheet formulas and whole-sheet commands retain their existing scope. The 200,000-cell limit for Copy and direct formatting counts the full rectangle. See [compatibility](../COMPATIBILITY.md#duplicate-removal-and-filtering) for details. Packaged Windows installation and older-hardware performance remain unverified.
