# Sprint 28 | Find and Replace

## Goal

Keep the active cell, formula bar and search results consistent. Make the effect of replacing several cells clear before the user commits an edit.

## Bugs fixed first

Four permanent [browser regressions](../../apps/desktop/tests/e2e/spreadsheet-interactions.spec.ts) failed on the previous version and passed after the fixes.

- Replace All now refreshes the formula bar with the grid. If the edit commits but the sheet read fails, editing pauses. **Retry loading sheet** reads the new state without repeating the replacement.
- Find identifies hidden matches by address and leaves the current selection in place. Closing the dialog, switching sheets or changing the search clears outdated results. A late response cannot restore them.

## Find and Replace controls

The [user guide](../USER_GUIDE.md#find-and-replace) covers keyboard navigation, the scope selector and the required preview. For example, select A2:A4 with row 3 hidden. Suppose A2 contains `Open Open` and A3, A4 and A5 each contain `Open`. Preview a change from `Open` to `Paid`.

| Scope | Cells that change | Hidden changes |
| --- | --- | ---: |
| Visible rows (default here) | A2, A4, A5 | 0 |
| Selection | A2, A4 | 0 |
| Entire sheet | A2, A3, A4, A5 | 1 |

**Replace Next** at A2 produces `Paid Open` and advances to the next matching cell. **Replace All** produces `Paid Paid` at A2. Both count A2 once. One Undo reverses the action.

## Follow-up from review

- Both replacement actions now check the full proposed entry against saved validation rules. Preview reports the affected address if validation fails. Apply rechecks the rules before staging any changes, including when a previously valid preview becomes stale.
- Removing the last text from A1 now clears its value and keeps the format. The [native regression](../../apps/desktop/src-tauri/src/find_replace/tests.rs) checks that `ISBLANK(A1)` returns TRUE and `COUNTA(A1:A1)` returns 0 after replacement, Redo and a native save and reopen. Undo restores the original value and both formula results.

## Verification

The [native tests](../../apps/desktop/src-tauri/src/find_replace/tests.rs) cover Unicode, typed values, no-op counts, visibility, stale targets, invalid formulas, protection, undo and redo. Preview and commit accept the exact same history size and reject a budget one byte smaller, including escaped metadata and comments.

The browser tests use simulated desktop commands and synthetic workbooks. A held request checks keyboard focus, Escape and protection against Delete behind the dialog. A delayed preview cannot enable a replacement after the inputs change. The dialog fit at 800 × 500, 1024 × 768 and 390 × 715.

Three native regression tests reproduced the saved validation and empty cell failures on the initial draft and passed after the fixes. All 15 focused browser cases passed three consecutive runs, including navigation across the 50th match and the existing retry cases for Sort and Remove Duplicates. The [local quality gate](../../scripts/verify-local.sh) passed 701 Rust tests including the LibreOffice round trip, 42 frontend unit tests and 144 Chromium tests. Formatting, Clippy, Svelte, TypeScript, the production build and resource budgets passed.

Before the follow-up fixes, all seven [optional performance checks](../QUALITY_GATE.md#desktop-performance-checks) passed separately on a development Mac. For the shared transaction code, 100 single-cell edits in a synthetic 100,000-cell sheet with formulas took a median 5.72 ms per native transaction. The four browser workloads used simulated desktop responses. These checks measure ordinary edits and backup rotation, and do not establish Find and Replace timings.

## Remaining limits

Find searches the active sheet's stored content, including formula text. It shows 50 results per page and keeps the full set of matches in memory. Filters retain their row visibility until reapplied. See [compatibility](../COMPATIBILITY.md#find-and-replace). Packaged Windows installation and older-hardware performance remain unverified.
