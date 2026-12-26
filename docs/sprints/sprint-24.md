# Sprint 24 | Cut and Paste in formula workbooks

## What changed

Moving a title or a label now works even if a workbook contains formulas. All four starter templates exercise this path. Select a rectangle, choose **Cut** and paste at a destination on the same sheet. The original cells stay in place until the move succeeds.

Formulas follow the cells they reference, including references from other sheets. Moving a formula on its own keeps its original inputs. When the input and formula move together, the reference changes once, even if the new selection overlaps the original. Copy still adjusts relative references according to the distance pasted.

In the School Budget template, moving B3:B6 to E3:E6 changes the planned total from `=SUM(B3:B6)` to `=SUM(E3:E6)`. Planned spending stays at 3,000 and the four remaining amounts still add up to 175. Moving just B4 would split the total's range, so 900Sheets leaves the sheet unchanged.

## Reliability

- The native command moves the original typed values, formulas and blanks. Text such as `0012` or `=A1` stored as text keeps its type. Formatting, comments and other position-based features stay at their addresses.
- The editor checks validation rules against the final values, including positions shared by the old and new selections. The backend checks protection on every affected cell, including formulas on other sheets.
- Editing the source or reordering the sheet can invalidate a pending cut even if the same text appears at the old address. This covers a deleted row replaced by an identical value and a Goal Seek input rewritten with the same digits.
- A delayed clipboard read cannot consume a later Cut or overwrite an edit made while Paste was waiting. A canceled paste leaves a newer cut or unfinished draft available.
- A successful move and all related formula changes form one undo step. After an unsuccessful move the original cells and history remain intact. If only the view fails to load after a successful commit, **Retry loading sheet** reloads it without repeating the move.

## Limits

Source and destination must be on the same sheet in the original workbook session. Complete ranges can move together. Partial range intersections, circular dependencies and protected writes stop the move. A surviving formula with dynamic references such as `INDIRECT` or `OFFSET`, an external workbook reference or unsupported syntax can also block it.

The 200,000-coordinate limit includes the original and new rectangles, counting shared positions once, plus any other rewritten formulas. The existing 32 MiB transaction history limit also applies. The [user guide](../USER_GUIDE.md#move-cells-with-cut-and-paste) and [architecture notes](../ARCHITECTURE.md#cut-and-paste-in-formula-workbooks) describe the behavior.

## Verification

Six Chromium regressions hold the clipboard read open while the user takes another action. They check denied reads, matching clipboard text, a second paste, a committed edit and drafts in both editors. All six reproduced the failures on the original change and passed on three consecutive runs after the fix.

The local `./scripts/verify-local.sh` run passed 649 Rust tests including the LibreOffice round trip, 41 frontend unit tests and 96 Chromium tests. Formatting, Clippy, Svelte, TypeScript, the production build and resource budgets passed. Three optional Rust timings and four browser performance cases were skipped by the standard gate.

The [formula tests](../../crates/sheets-formula/src/moves.rs) cover direct, mixed, absolute and quoted references, strings, complete ranges and unsupported expressions. The [native tests](../../apps/desktop/src-tauri/src/tests/moves.rs) exercise workbook transactions, the School Budget calculation, undo, redo, native serialization and reopening, later input changes, atomic rejection and the exact coordinate limit.

The [browser tests](../../apps/desktop/tests/e2e/spreadsheet-interactions.spec.ts) use a simulated Tauri backend to exercise the editor, keyboard, clipboard, starter templates and recovery after a failed read. The [compatibility matrix](../COMPATIBILITY_MATRIX.md) lists individual regressions. These checks cover local development builds. A packaged Windows installation and older hardware remain unverified.
