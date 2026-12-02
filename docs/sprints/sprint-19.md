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
| Windows file behavior | Windows-specific file checks await a native Windows run. The offline installer and physical two-core, 4 GiB checks are pending. |

See the [user guide](../USER_GUIDE.md#save-open-import-and-export) and the [compatibility limits](../COMPATIBILITY.md#xlsx-compatibility).
