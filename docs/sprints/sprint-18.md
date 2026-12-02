# Sprint 18 — Release readiness and desktop controls

## Goal

Finish Replace All, verify menu and button behavior, and collect release evidence for desktop Excel, offline Windows installation, and the physical reference machine.

## Workbook editing

- Replace All updates every occurrence in matching cells of the active sheet as one undoable edit. Its status counts changed cells. A no-op keeps the workbook clean.
- Desktop Rust tests exercise repeated case-insensitive Unicode matches, one-step undo, no-op behavior, and sheet protection.

## Menu and button coverage

The Chromium suite exercises these workflows through the editor. It simulates the Tauri command and file-dialog boundary. Rust tests exercise workbook behavior through the backend.

| Menu | Examples exercised |
| --- | --- |
| File | Open, save, replacement confirmation, and recovery cleanup |
| Edit | Find and Replace, undo, and redo |
| View | Zoom and freeze panes |
| Insert | Comments and row or column edits |
| Format | Conditional formatting and toolbar format feedback |
| Data | Sort, selection limits, validation, and named ranges |
| Tools | Locale settings |
| Help | Keyboard shortcuts |

The new tests cover the Unicode Replace All button, changed-cell status, toolbar undo and redo, Edit menu undo and redo, menu switching, outside-click dismissal, and the keyboard help panel.

The local quality gate passed with 581 Rust tests, including the LibreOffice open-and-resave test, 31 frontend unit tests, and 54 Chromium tests.

## Release checks

| Check | Evidence |
| --- | --- |
| Microsoft Excel desktop | Passed for the synthetic community budget fixture on Excel 16.115 and macOS 27.2 using the Sprint 18 900Sheets debug build. See the [round-trip results](#excel-for-mac-round-trip). |
| Offline Windows | A Windows machine is unavailable for this sprint. A current installer and a clean Windows environment without WebView2 are needed to verify a disconnected install and first launch. |
| Physical reference hardware | The available host has 128 GiB RAM. Timing and memory on the two-core, 4 GiB physical target remain pending. |

[Excel procedure](../XLSX_COMPATIBILITY_CHECK.md#manual-microsoft-excel-procedure) · [Distribution issue](https://github.com/900Labs/900Sheets/issues/3) · [Acceptance criteria](../PRODUCT_CRITERIA.md)

### Excel for Mac round trip

On 2026-12-02, Excel initially rendered the negative variance in `Community Budget!D4` with a black fill. The corrected XLSX export uses Excel's differential-fill encoding. Excel displayed the intended light-red fill and dark-red text on the regenerated fixture and on the final export.

| Step | Result |
| --- | --- |
| Open, edit, and save in Excel | The regenerated fixture opened without a repair prompt. The owner changed `C2` to `1175`, entered `Excel manual check` in `A7`, and saved a separate Excel copy. A byte-for-byte copy of that saved file reopened without a repair prompt. |
| Open and export in 900Sheets | **File > Open XLSX** imported the Excel save and showed both sheets, the edited cells, totals, and styles. **File > Export as XLSX** wrote a separate workbook. |
| Reopen the 900Sheets export in Excel | The export opened without a repair prompt. Excel displayed both edits, totals `1970` and `35`, the blue headers, the light-red negative variance, and the `8%` display. The formula bar retained the cross-sheet reference. |
| Verify validation rules | Excel's Data Validation dialog showed the in-cell category list and the decimal Between rule. The exported XLSX records confirmed the list range `A2:A4` and `B2` bounds `0` and `0.25`. Rejection of an invalid entry was not tested. |
