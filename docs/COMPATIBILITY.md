# Compatibility and known limitations

This page describes v0.5.0. It records current behavior and limits. It does not promise full fidelity with every feature in another spreadsheet application.

## File workflows

| Format | Workflow | Read | Write | Notes |
| --- | --- | --- | --- | --- |
| `.900sheets` | Open and Save Workbook | Yes | Yes | Preferred format for continued editing. Stores cells, formulas, formats, active sheet, stable sheet identities, and supported feature metadata. |
| `.xlsx` | Open XLSX and Export XLSX | Yes | Yes | Open replaces the current workbook. Save as `.900sheets` before continued editing. Supported values, formulas, sheets, direct cell styles, validation, and conditional formatting round-trip. |
| `.csv`, `.tsv`, `.txt` | Import CSV and Export CSV | Yes | Yes | Import writes into the active sheet as one undoable transaction. Export writes one sheet of delimited values. |
| `.json` | Open JSON and Export JSON | Yes | Yes | Open replaces the current workbook. JSON is an exchange structure, not the native format. |
| `.pdf` | Export PDF | No | Yes | Fixed output from the active sheet and current print settings. |

**Open XLSX** and **Open JSON** are replacement operations. They require confirmation when the current workbook has unsaved changes, clear the prior undo history, and leave the imported workbook dirty so it can be saved as `.900sheets`. **Import CSV** changes only the active sheet and participates in undo and redo.

Desktop imports accept regular files up to 100 MiB for native workbooks, XLSX, CSV, TSV, and text, or 50 MiB for JSON. A file link or an explicit Windows network or device path is rejected. An import that reaches its limit leaves the open workbook intact.

On Windows, native Save and XLSX, CSV, TSV, text, and JSON exports apply the matching import path rules before writing. Choose a regular file on a drive-letter path for files you intend to reopen.

## Formula compatibility

Cross-sheet cell and range references are supported. Use:

```text
=Data!A1
=SUM(Data!A1:A10)
=SUM('Annual Budget'!$A$1:$A$12)
='Sam''s Data'!B2
```

Sheet names containing spaces or punctuation must be enclosed in single quotes. A single quote inside a sheet name is written twice. Absolute row and column markers are preserved. A range cannot begin on one sheet and end on another.

Formula parsing, dependency tracking, and evaluation allow at most 100,000 expanded cell references per formula. A larger range, such as a whole-sheet-scale range, returns an explicit reference-budget error before the engine materializes it. This limit protects memory and applies across local and cross-sheet references.

The product-readiness fixes add parser budgets of 32,768 input bytes, 1,024 tokens and 128 expression/nesting levels. Desktop calculation uses a bounded evaluation session with cached formula results and limits of 128 nested evaluation levels, 1,000,000 work steps and 32 MiB cumulative string/array payload copies. Snapshot evaluation uses coordinate order, so budget outcomes do not depend on hash-map insertion order. A fresh session observes subsequent edits. These limits can reject deeply nested or dependency-heavy workbooks even when each range is small; they are safeguards, not Excel parity claims. Postfix percentage syntax such as `=200*10%` is supported; use `MOD` for remainder calculations.

Cross-sheet dependencies use stable sheet identities. After a source edit, the desktop refreshes formula displays whose dependency chain includes that cell. Workbook imports and transaction commits rebuild and validate the complete workbook graph, including cross-sheet cycle detection. A missing sheet produces a reference error.

Aggregates and other formula operations propagate the first underlying error in argument and range order. `IFERROR` can supply a fallback. `IFNA` replaces typed `#N/A` errors and preserves other entries in a range.

`VLOOKUP` searches the first column of a rectangular range and `HLOOKUP` searches the first row. Both return a value at a one-based column or row index. `FALSE` or `0` selects the first exact match. `TRUE`, `1`, or an omitted match argument selects the greatest eligible key at or below the target, with ties going to the last match. Approximate matching skips blanks and reports `#VALUE!` if comparable keys descend. Numbers, text, and logical values are compared within their own types. Text comparisons are literal and use locale-independent Unicode lowercase ordering.

Derived function text and `&` concatenation are limited to 1,048,576 UTF-8 bytes, with expanding operations checked before output allocation. Combinatorial iteration and DDB periods are limited to 10,000 work iterations, FACT inputs to 170, FACTDOUBLE to 300 and FIXED decimal places to 1,000. Normalized dates are limited to years 1900–9999 and serial values `0 <= n < 2,958,465` in the existing Gregorian model; Excel's fictitious 1900 leap day is not emulated. Invalid, non-finite and overflowing integer inputs return errors. `PERMUTATIONA(n,k)` returns `n^k` for the supported nonnegative truncated inputs; the historical `PERMUTA` name is retained as an alias.

Named ranges remain interface bookmarks and are not formula identifiers. Imported functions outside the supported set may return a formula error. Structural row and column edits rewrite supported direct A1 references, including absolute markers; check complex imported formulas after a structural change.

## Native workbook compatibility

The native file format remains format version 1. v0.5.0 reads `.900sheets` files written by v0.3.0 and v0.4.0. Files without current stable sheet identities are assigned noncolliding identities on import. v0.5 preserves stable identities, cross-sheet formula text, sparse cells, formats, active sheet, and supported feature metadata on save and reopen.

Native files are limited to 100 MiB and 10,000,000 combined cells and formats. The byte limit applies to reading, saving, and writing crash-recovery snapshots. A save above the limit reports an error before replacing the target file or making a rotating backup. Unsupported native format versions are rejected rather than guessed.

## Undo and transaction limits

User mutations run against a candidate workbook and commit only after dependency and backend-state validation succeeds. Undo and redo cover:

- Cell edits, clear, paste, and range formatting
- Sheet addition, deletion, and rename
- Row and column structural edits
- Sort and find-and-replace mutations
- CSV import and pivot output
- Comments, protection, cell locks, and sheet-scoped feature metadata

Opening a native workbook, XLSX, or JSON starts a new workbook session and clears history. Export operations do not change history.

Copying within 900Sheets rebases supported direct A1 formula references, including absolute/mixed references and quoted sheet names, while retaining string literals. Unsupported external, structured, or whole-row/whole-column reference forms are rejected when translation is required.

**Cut and Paste** moves typed cell contents within one sheet. Direct references in the workbook follow the moved cells, including references in the moved formulas themselves. Relative, mixed and absolute references keep their `$` markers. A range follows when the entire referenced rectangle moves. Formulas retain references to stationary cells. Formats, validation rules, comments, named ranges, chart sources and other position-based features stay at their existing coordinates.

A surviving formula that uses `INDIRECT`, `OFFSET`, an external workbook reference or syntax the formula parser cannot resolve can block a move anywhere in the workbook. Moving only part of a referenced range also stops the move. Copying is an alternative when the original cells should stay in place. See the [worked example](USER_GUIDE.md#move-cells-with-cut-and-paste).

Moves require the original sheet and workbook session, an unchanged source, a destination that fits and permission to edit every affected cell, including rewritten formulas on other sheets. The 200,000-coordinate move limit counts the union of the source and destination, including blanks, plus rewritten formulas outside that area. Rejection leaves the original cells and history intact.

Row/column structural edits are rejected before mutation when the target sheet has comments or cell lock overrides, or when active-sheet validation, conditional formatting, named ranges, imported tables/charts, chart previews, frozen panes or filters cannot be safely shifted. Those features are retained, and a rejected edit leaves cells, metadata, and undo history unchanged. Supported simple-sheet structural edits commit active entry drafts before moving coordinates. Metadata-aware structural editing remains follow-up work.

History is bounded to 100 transactions and 64 MiB in aggregate. A single transaction is limited to 32 MiB of serialized history and 200,000 changed coordinates. Older transactions are evicted when aggregate limits are reached. A transaction that exceeds a per-operation limit, creates a dependency cycle, or fails backend-state validation is rejected without partially changing the live workbook or moving undo history.

## Sorting

[Sort Range](USER_GUIDE.md#sort-rows) uses one column. Ascending order puts empty cells first, followed by numbers, booleans and text. Descending order reverses these groups. Equal values retain their original order in either direction. A numeric formula result sorts with numbers, even when a number format changes its appearance. Text such as `0012` stays text.

Literal and calculated text use the same locale-independent Unicode lowercase ordering as `VLOOKUP` and `HLOOKUP`. Case-only differences keep their original spelling and order. The check after recalculation still requires the exact original value, including case.

The selected data rows move with their formulas and direct formats. An excluded header, other columns and other sheets stay in place. Comments, validation, conditional formatting, locks and filter settings remain at their existing coordinates. Formulas outside the sort keep their addresses and recalculate.

Inside sorted formulas, relative row references follow cells in the same record or consecutive records moving together. Fixed rows such as `B$3` retain their row number. References to an input wholly outside the selected data or on another sheet retain their original target. Sort stops if a relative reference would switch to a different record, a range with relative rows straddles the selection, or the formula cannot be translated safely. This includes dynamic and external references in formulas that need to be checked.

Sort requires a single, stable value for each row in the chosen column. Errors, arrays, dependencies on volatile functions such as `RAND()` and values that change during recalculation block the operation. Cycles, protection, calculation limits and transaction limits also apply. A rejected sort leaves the original rows and undo history intact.

## Duplicate removal and filtering

[Remove Duplicates](USER_GUIDE.md#remove-duplicate-rows) compares the selected keys and keeps the first row in each group. It ignores case and surrounding whitespace in text, compares numeric cells by value and compares formulas by exact source. A blank key can match another blank key. Completely empty, unformatted space after the last record does not increase the count. The preview counts matches. The write step also checks whether the retained formulas can move safely.

Only the selected cells and their direct formats move. The command clears the unused tail of the rectangle. Relative references inside a retained formula follow selected rows that move together. Fixed rows, other sheets and inputs outside the rectangle stay at their addresses. A formula outside the selection such as `=B4` still reads B4 even if that cell was cleared. Comments, locks, named ranges, validation and conditional formatting remain at their original coordinates.

The operation stops for protected sheets, selections containing filtered-out rows, ambiguous relative links, unsafe mixed fixed and relative ranges, translation errors and dependency cycles. A rejected operation leaves the records and history unchanged.

[Filter Rows](USER_GUIDE.md#filter-rows) checks one selected column and hides nonmatching rows across the sheet. **Greater than** and **Less than** use the finite numeric result before display formatting. The threshold may include a sign, decimal point or exponent. Invalid thresholds leave the last applied filter intact. Other conditions compare displayed text. Native workbooks retain the resulting row visibility and label. Reapply after editing to refresh the results.

[Filtered selections](USER_GUIDE.md#edit-visible-rows) retain their original addresses. Copy, Delete, Backspace, direct formatting and status bar statistics skip hidden rows. Copy and direct formatting still apply the 200,000-cell limit to the full selected rectangle. Filtering leaves worksheet formula ranges unchanged.

Paste maps successive lines to visible rows. A multirow selection containing hidden rows bounds the paste vertically. A single visible starting cell allows expansion to later visible rows. An empty set of visible destinations, insufficient rows, failed validation or a grid overflow stops the entire operation. For copies within 900Sheets, relative references use the distance between each actual source row and its destination.

Cut and Sort require an uninterrupted visible range. Cut checks both rectangles at paste time and stops if any reference rewrite would affect a hidden formula, including on another sheet. Templates and new conditional formatting rules also require a visible rectangle. Existing rules keep their original ranges.

## Find and replace

[Find and Replace](USER_GUIDE.md#find-and-replace) searches stored cell content, including formula source text. Number formatting and calculated results do not supply additional matches. Case-insensitive searches support Unicode. Each cell appears once, in row order and then column order.

With hidden rows, the default search covers visible rows. Selection also skips hidden rows and retains the range captured when the dialog opened. Entire sheet includes hidden rows. Filters keep their current visibility until reapplied.

Replace Next changes the first occurrence in one cell. Replace All requires a preview, counts cells whose stored values would change and applies all occurrences in one undo step. Protection, formula validation and [undo limits](#undo-and-transaction-limits) apply to the entire change. A rejected operation leaves the workbook unchanged.

Preview and both replacement actions check changed literal entries against the active sheet's saved rules, including required values, explicit lists, numeric comparisons and text length. As with direct editing, custom formulas and lists backed by a range are not evaluated. Formula edits go through formula checks. Removing a formula's leading `=` leaves literal text. Removing all content clears the value and preserves cell formatting.

## Data validation

[Data Validation](USER_GUIDE.md#data-validation) saves rules per sheet. Direct edits, Paste, Delete, Backspace and Find and Replace check changed literal entries. A rejected change leaves the batch and history intact. Clearing skips filtered rows and already empty cells. Checking a range includes filtered rows and shows 25 issues per page.

- Literal lists use comma-separated entries. Matching trims surrounding whitespace and ignores case using Unicode lowercase. A visible dropdown offers the first enabled literal list's entries that pass all matching rules. It omits entries starting with `=` to avoid inserting a formula.
- Text length uses UTF-16 code units, including spaces in nonblank values. Whitespace alone counts as blank. A numeric-looking list code such as `001` stays text when conversion would change its spelling. Under a text length rule alone, numbers stay numeric unless conversion would violate the rule.
- New rules and validation scans are limited to 200,000 cells. Updating an existing rule over a larger range keeps its original coordinates and skips the scan.
- Formula cells follow the formula engine's checks. Literal validation skips their calculated results. Range-backed lists, named list sources and custom formulas are preserved for XLSX. Their expressions are not evaluated locally. Imported formula-based comparison limits can be retained when renaming a rule. Enter numeric limits for local comparisons.
- The editor creates Stop rules. It preserves imported prompt and error settings, but does not implement Excel's interactive Warning or Information overrides. Rule names are local workbook metadata.

## Recovery and rotating backups

Recovery snapshots use the native workbook representation and are stored in the operating system's per-user app data directory, separate from source and saved workbook files.

- Recovery autosave defaults to 750 milliseconds after the latest successful edit. **Tools > Recovery and Backups** offers 0.75, 2, 5, and 15 second intervals without allowing an old timer to write stale state. Queued mutations still flush before every write.
- Writes use a unique temporary file, file synchronization, and atomic replacement. Unix builds also synchronize the recovery directory. Windows uses `MoveFileExW` with replace and write-through flags.
- A close request flushes pending work and writes a final snapshot if the workbook is dirty. If that fails, the app asks whether to close without the latest recovery.
- Startup lists recoveries newest first. Restoring one leaves unselected snapshots untouched; Cancel defers a snapshot and retains it. The **Recovery and Backups** panel remains available after startup and can inspect sheet summaries, restore, or explicitly delete one retained snapshot.
- Corrupt snapshots are quarantined and removed from discovery.
- Cleanup first retires a snapshot from discovery. If deletion fails, Save Workbook presents a retryable error under the same recovery identity.
- A successful native save removes the active recovery.

Each successful native save also attempts to create a private rotating backup. The backup store:

- Groups backups by an opaque key derived from the absolute save path but does not persist that path.
- Retains the newest five backups for each saved document.
- Lets the user inspect workbook and sheet summary information, restore a selected version, or delete it.
- Reports backup-write or rotation failures separately after the primary workbook save has succeeded.
- Validates a restore candidate before replacing the live workbook.

Recovery protects dirty session state after a crash or interrupted close. Rotating backups preserve a small set of previously saved native versions. Neither feature is cloud sync, and neither replaces normal external backups.

The filesystem guarantees are covered on Unix and Windows code paths, but power-loss behavior still depends on the operating system, filesystem, and storage device honoring synchronization requests.

## XLSX compatibility

XLSX import limits each XML part to 25 MiB. The whole workbook is limited to 128 MiB of decompression work, 16,384 archive entries, 32,768 part lookups, 1,024 worksheets, and 64 MiB of imported cell and feature text. Repeated reads count toward the workbook limits.

XLSX export applies the corresponding reopen limits before returning a file. If the export exceeds a limit, 900Sheets leaves the destination and current workbook intact.

XLSX uses SpreadsheetML escapes to preserve cell text containing form feeds, carriage returns, NUL and other control characters, and literal escape-looking text, including literal `_xHHHH` prefixes immediately followed by encoded characters. If other workbook content contains a character that cannot be written in XML, export reports the error before changing the destination.

Earlier 900Sheets XLSX exports could store text such as `_x000C_` as a bare escape. Import interprets bare escapes according to SpreadsheetML. To preserve the literal text in this case, export again from the original native workbook.

When LibreOffice Calc re-saves a workbook, it can join a literal prefix to an escape for a following control character. 900Sheets recovers the identifiable overlap in Calc-authored plain shared strings. Some overlaps can represent two different original values after re-save. Keep the original `.900sheets` file when exact preservation of unusual control characters matters.

The deterministic XLSX tests cover cached formula values, shared formulas, relationship-based worksheet ordering, multiple sheets, cross-sheet formula text, built-in and custom number formats, fonts, fills, alignment, wrapping, borders, formatted blank cells, shared strings, package relationships, supported validation records, supported conditional-formatting rules, and differential formatting. A generated workbook is also opened and re-saved by LibreOffice in CI.

The supported XLSX validation subset includes whole number, decimal, list, date, time, text length, and custom rules; the standard comparison operators; formula fields; allow-blank and dropdown behavior; error styles and messages; prompt text; and multiple worksheet ranges. Literal list values are enforced in 900Sheets. Range-backed and defined-name list sources are preserved for XLSX round trips, but 900Sheets does not resolve those sources for local validation yet and therefore does not report false literal-list errors for them. Custom formula validation rules are also preserved, but their formulas are not evaluated locally yet.

The supported conditional-formatting subset includes cell-value, formula, text contains, text does not contain, text begins with, text ends with, blanks, nonblanks, and duplicate-value rules. Supported direct differential font, fill, number-format, and border fields round-trip. Unsupported rule types are rejected on export rather than silently omitted from a 900Sheets-authored document.

The supported Excel table subset includes table name and display name, the worksheet range, header and totals row visibility, column names and identifiers, per-column totals-row functions (sum, average, count, count numbers, max, min, standard deviation, variance, and custom) and totals-row labels, the auto-filter range, and table style information (style name and the first-column, last-column, row-stripe, and column-stripe flags). Tables are preserved through XLSX round trips by reading each worksheet's table relationship parts. Tables authored outside workbook bounds or with inconsistent column counts are skipped on import and rejected on export. 900Sheets preserves table metadata for interoperability; it does not yet evaluate structured references (`TableName[Column]`) in formulas, render table styles in the grid, or expose table authoring in the desktop editor.

The supported Excel chart subset preserves bar, column, line, area, pie, and doughnut chart objects through XLSX round trips. Each chart's title, legend position, on-sheet anchor (two-cell, one-cell, or absolute), and per-series worksheet references (series title, category axis, and values) are read from the drawing and chart parts and re-emitted on export. Scatter charts, combo charts beyond the first family, and chart formatting (colors, markers, data labels) are outside the preserved subset and are skipped on import. The desktop chart panel continues to build SVG previews from sheet data; those previews are not exported as native chart objects.

The following Excel features are not preserved:

- Macros and VBA
- External workbook links
- Table slicers
- Pivot caches
- Scatter charts and chart formatting beyond the preserved subset
- Images, shapes, and embedded objects
- Conditional-formatting features outside the documented subset, including color scales, data bars, icon sets, top or bottom rules, time periods, and above-average rules
- Validation extensions and records outside the documented subset
- Workbook themes beyond directly supported cell colors and fonts

There is no automated Microsoft Excel desktop runner in v0.5.0. Deterministic OOXML tests validate Excel-format structures, and LibreOffice supplies the external application round trip. The repeatable manual procedure in [XLSX_COMPATIBILITY_CHECK.md](XLSX_COMPATIBILITY_CHECK.md) uses an invented workbook and keeps observed Excel or LibreOffice behavior separate from automated evidence. Keep a backup of an original XLSX when evaluating a new workflow.

## Editor and export limits

The workbook engine and virtualized desktop grid accept 1,000,000 rows and 16,384 columns, from `A1` through `XFD1000000`. Only a bounded viewport window is rendered at once. **Go To** accepts one cell or one normalized range inside those bounds. Frozen panes are limited to the first 20 rows and first 20 columns.

Operations that must enumerate every coordinate in a selection are limited to 200,000 cells. This applies to range formatting, copy or cut, paste, sort, chart and pivot input, duplicate removal, validation, conditional formatting, and range locks. Filter scans a single column for up to 200,000 selected rows. The Rust lock and unlock commands enforce the same grid bounds, ordering, and 200,000-cell limit as the UI. Sort checks the selection area, including blanks, before the backend allocates sort rows and cells. Sparse deletion is limited to 200,000 populated cells.

CSV, JSON, and print output reject dense areas above 5,000,000 cells. Before export, preflight reports the estimated dense work and warns when it reaches 1,000,000 cells. This prevents a sparse high-coordinate cell from causing an unexpectedly large export. XLSX stays sparse, so its preflight reports stored cell and format coordinates instead of applying the dense-grid limit.

Validation, conditional formatting, named ranges, frozen panes, filters, and chart previews use the 900Sheets feature model. They are saved in native metadata but are not a complete Excel-compatible object model. Sheet protection is an editing deterrent, not encryption.

Chart creation and saved-preview regeneration are limited to 10,000 rows, 32 series, and 20,000 row-and-series combinations. They also cap scanned numeric cell text at 4 MiB, copied labels and settings at 1 MiB, and the rendered SVG at 4 MiB.

Chart previews replace characters that SVG cannot represent. The original workbook cells and chart settings retain their text.

Pivot creation validates the selected range, header row, and field columns before scanning data. A pivot configuration is limited to 64 fields and 1,000,000 value lookups. Active filters have a separate limit of 1,000,000 units of work, counting filter entries, row lookups, and UTF-8 bytes in the filter values and selected filter column. Pivot results above 200,000 sheet cells, including headers and totals, are rejected before allocation or pivot-sheet creation.

Each pivot value field has one overall total. Group results and totals use the same aggregation on the finite numeric values that pass the pivot filter. Each source value carries equal weight in an average. Empty groups display zero and contribute no values to the total. If a calculation returns a nonfinite result, pivot creation reports an error before adding a sheet. Generated sheets contain static values.

## Interface language and accessibility

The locale setting persists English, Swedish, or Spanish labels for grid navigation and core accessibility text. It does not translate workbook content or the complete application interface. The grid exposes row and column counts, indexed headers and cells, active-cell ownership, selection state, and localized cell labels. Dialogs trap keyboard focus and restore focus when closed. These behaviors improve access but do not constitute certification against every assistive-technology combination.

## Platform and release workflow

The v0.5.0 release workflow is configured to produce a macOS app archive and Windows NSIS installer, calculate and verify SHA-256 files, and record signing provenance.

- With Apple release credentials, the macOS job can Developer ID sign, submit for notarization, staple the result, and record that provenance. Without them, it records ad hoc signing and no notarization, uploads the artifact for inspection, and refuses GitHub Release publication.
- Automated publication requires the macOS provenance to report Developer ID signing and stapled notarization.
- With configured Windows signing credentials, the Windows job can Authenticode sign and verify the installer. Without them, it records an unsigned installer, which may be published only with that explicit provenance. The job is also configured to perform a silent temporary install, check the installed application version, and uninstall it before upload.
- Windows packaging explicitly selects the WebView2 offline installer payload. This increases installer size and removes the runtime-download prerequisite during installation; a clean disconnected Windows installation remains to be verified. Configuration alone is not an observed install result.
- Linux source and backend gates remain available, but no Linux package is configured for v0.5.0.

Workflow capability is not a verification result for a particular release. Release notes must state which credential path ran, which artifacts were published, and whether any clean-machine installation was performed. Source-tree documentation does not claim Microsoft Excel desktop verification, a successful Windows installation, Developer ID notarization, or hosted CI completion before that evidence exists.

The exact automated evidence is recorded in [COMPATIBILITY_MATRIX.md](COMPATIBILITY_MATRIX.md).
