# Sprint 19 — Workbook import and chart reliability

## Changes

- Chart Builder saves its source range and settings and regenerates previews from that data. Older workbooks with preview-only metadata ask the user to select the original data and recreate the preview.
- Desktop imports check file type and the corresponding parser's byte limit before reading. XLSX imports also bound expanded data, archive entries, part reads, worksheets, and copied text. A rejected import leaves the open workbook intact.
- Exact `VLOOKUP` uses the width of the rectangular table and validates the one-based return column before searching.

## Verification

| Check | Result |
| --- | --- |
| Local quality gate | Passed: 589 Rust tests, including the LibreOffice open-and-resave test, 34 frontend unit tests, and 55 Chromium tests. |
| Native macOS workflow | An isolated unsigned debug build on macOS 27.2 opened the synthetic XLSX through the native picker, created a chart, and saved and reopened the native workbook. Chart Builder restored the preview from the original range after reopening. The saved workbook contained the chart definition. |
| Windows file behavior | The hosted Windows desktop regression suite passed. The clean offline install and physical two-core, 4 GiB checks are pending. [Windows CI](https://github.com/900Labs/900Sheets/actions/runs/47173760448/job/144493892482) |

## Review follow-up

- XLSX exports enforce the corresponding import limits for file and part bytes, total decompression work, archive entries, part reads, worksheets, cell count, and copied text. The application writes the destination only after the export passes those checks.
- Native Save checks the destination against the same Windows drive-letter, alternate stream, and regular-file rules as Open. Save As still accepts a new file on a supported path.
- Rust bounds data extraction and SVG output for both new charts and saved previews. The workbook lock is released before rendering.

The focused XLSX tests cover exact acceptance and one-step-over rejection for all shared limits using a synthetic workbook with styles, validation, conditional formatting, a table, and a chart. The owned-text check can be conservative where XML import normalizes line endings.

The follow-up passed the local quality gate with 596 Rust tests, including the LibreOffice open-and-resave test, 34 frontend unit tests, and 55 Chromium tests.

In an isolated macOS 27.2 debug build, the synthetic XLSX opened through the native picker. The app saved and reopened the native workbook, regenerated its chart preview, exported to XLSX, and reopened the exported file.

## Final review fixes

- XLSX, CSV, TSV, text, and JSON exports check the same Windows paths as their matching imports before writing. Native Save uses the same check.
- Chart previews replace characters that SVG cannot represent, including pasted form feeds. This affects the preview only.

The local gate passed with 597 Rust tests, including the LibreOffice round trip, 34 frontend unit tests, and 55 Chromium tests. Offline Chromium also decoded the SVG produced by Rust for a label with a form feed.

The keyboard navigation check measures each of 50 real keypresses from browser input to the grid selection update. It verifies every resulting row, the final cell's visibility, and the mounted-cell limit within the three-second budget.

See the [user guide](../USER_GUIDE.md#save-open-import-and-export) and the [compatibility limits](../COMPATIBILITY.md#xlsx-compatibility).
