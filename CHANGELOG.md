# Changelog

## v0.5.0

In preparation. See the [candidate notes](docs/RELEASE_NOTES.md) for highlights, upgrade guidance and platform checks.

### Added

- Added row and column virtualization across the full engine bounds of 1,000,000 rows and 16,384 columns.
- Added bounded **Go To** navigation for a cell or range from `A1` through `XFD1000000`.
- Added export preflight for XLSX, CSV, JSON, and PDF, including scale information, large dense-export warnings, and existing safety-limit enforcement.
- Added a **Recovery and Backups** panel that can list, inspect, restore, and delete retained autosave snapshots after startup.
- Added configurable recovery timing while preserving serialized flush and write ordering.
- Added private rotating native backups. After a successful `.900sheets` save, the app attempts to keep up to five backups for that document and reports maintenance failures separately. Inspection, restore, and deletion controls remain separate from recovery.
- Added school budget, small-business accounts, community project, and household planning starter templates using invented data.
- Added a local first-run guide and persisted English, Swedish, and Spanish labels for grid navigation and core accessibility text.
- Added XLSX import and export for the supported validation and conditional-formatting subset, including differential formatting.
- Added sparse and dense workbook benchmark generation and contributor-sized community planning.
- Added a Windows NSIS artifact job and credential-gated signing paths for macOS Developer ID and Windows Authenticode.
- Added workflow checks that verify artifact hashes and signing provenance, refuse to publish an ad hoc macOS build, and require accepted notarization plus stapling before GitHub Release publication.
- **Data > Data Validation...** lets you edit saved rules, require values, choose entries from a dropdown in the selected cell and jump from a validation issue to its cell.
- Find and Replace can search visible rows, the original selection or the entire sheet. Navigate matches in either direction, replace one occurrence or preview the number of cells that would change.
- The status bar shows how many selected rows are visible and how many the filter hides.
- **Remove Duplicates** previews the number of matches and lets you choose comparison columns and exclude a header. **Filter Rows** shows how many data rows match.
- **Data > Sort Range...** lets you choose the column, direction and whether the first selected row contains headers.
- A progress indicator names slower operations such as opening a workbook, updating cells and exporting a file. A failed sheet load offers a retry button.
- The workbook header shows the file name, save state and Open and Save buttons. Formatting follows the selection. Font size, alignment, sheet-tab scrolling and zoom controls are easier to reach on small screens.
- Product acceptance criteria, a primary-source comparison of six spreadsheet alternatives, and a dated audit/verification record.
- The local quality gate and CI enforce frontend size limits. The Windows installer includes the WebView2 runtime installer.
- Verified the synthetic XLSX round trip in Excel for Mac 16.115 on macOS 27.2. [Sprint 18 records the observed results](docs/sprints/sprint-18.md#excel-for-mac-round-trip).
- Added an [Excel-saved budget](docs/XLSX_COMPATIBILITY_CHECK.md#excel-saved-regression-fixture) to check formulas and rules after an edit and a second XLSX export.

### Changed

- Native saves use atomic replacement and report backup-maintenance warnings separately from primary save success.
- The desktop grid uses one keyboard focus target with screen-reader row, column, selection, and active-cell semantics.
- Structural reference rewriting covers the supported complex A1 forms exercised by the XLSX regression suite.
- Compatibility documentation separates workflow capability from verified facts about any particular tagged artifact.
- Package, workspace, desktop bundle, and documentation versions are aligned at 0.5.0.

### Fixed

- Editing the last cell keeps the editor visible at normal and increased zoom. Double-clicking a partly visible cell keeps the target under the pointer.
- Windows checksum files use a single line feed so macOS can verify the installer by name.
- Cut and Paste checks saved rules against the stored cell type. Moving text such as `=1+2` into a list that excludes it now leaves both cells unchanged.
- Selecting a saved rule keeps keyboard focus inside Data Validation. Blank cell tooltips use the selected language in both ordinary and frozen panes.
- Delete and Backspace stop before clearing any cells if a saved rule requires a value. Validating a saved rule uses that rule's range and settings.
- Text length checks agree across typing, pasting, replacement and validation for names such as `Åsa`. List codes such as `001` retain their leading zeros.
- Find and Replace checks saved validation rules before changing cells. Removing a cell's entire value keeps its formatting and makes formulas treat it as blank.
- Replacements refresh the formula bar with the grid. A failed reload blocks editing and offers a retry without applying the change twice.
- Find labels hidden matches without jumping to a different cell and discards results from previous searches and sheets.
- Copy, Delete, Backspace, direct formatting and selection statistics skip filtered-out rows. Paste fills successive visible rows and adjusts copied formula references using their actual row numbers.
- Cut and Sort stop before changing hidden rows. A move also stops if it would rewrite a hidden formula on another sheet.
- An earlier Cut can no longer overwrite a newer Copy when the system clipboard is slow. After a failed Paste or Delete, pressing Escape to cancel an in-cell edit restores the correct value in the formula bar.
- Removing duplicate rows keeps cell types, direct formatting and supported formulas together. Ambiguous changes stop before any rows move.
- **Greater than** and **Less than** use the underlying numbers for currencies, percentages and calculated values. Blank cells no longer count as zero.
- Sort keeps row formulas with their records and compares calculated values. It stops before changing the workbook when it cannot keep the selected records linked correctly.
- Sort uses the same text order as `VLOOKUP` and preserves the save status when rows are already in order.
- Ordinary edits, pastes and clears on large sheets can update just the changed cells and calculated results. Bulk edits stay together for Undo.
- Save waits for queued edits. Switching workbooks waits for an active save, and editing pauses while the selected sheet loads.
- Saving a workbook skips reading unrelated backup files when rotating its five saved versions.
- Later edits can proceed if reporting an earlier edit failure also fails. The original error still blocks the next save attempt that encounters it.
- Small edits to ordinary values reuse formula dependencies and compare only the edited cells for undo history, reducing work on large sheets.
- Pivot tables now calculate Average, Min, Max and Product grand totals from the source values that pass the pivot filter. Recreate older pivot sheets to update their totals.
- Native Save and crash recovery enforce the same 100 MiB limit as native Open before writing a file.
- Aggregate formulas and other operations surface the first underlying error from a referenced range.
- `IFNA` applies its fallback to individual `#N/A` values while preserving the other entries in a range.
- Updated the ZIP dependency and refreshed the Rust and frontend lockfiles to address the dependency audit findings.
- Case-insensitive Find and Replace uses the original UTF-8 character boundaries when case conversion changes a character's byte length.
- Replace All updates every occurrence in the chosen scope as one undoable edit and reports how many cells changed.
- XLSX exports render solid conditional fills correctly in Microsoft Excel. The importer also reads the older 900Sheets encoding.
- Native workbooks save chart source ranges and settings. Chart Builder regenerates the preview when opened.
- Desktop file reads and XLSX imports enforce file and workbook limits before replacing the current workbook.
- `VLOOKUP` and `HLOOKUP` support exact and sorted approximate matches and validate the requested return column or row. An omitted match argument selects approximate matching.
- XLSX exports preserve pasted control characters in cell text and reject content that would produce invalid XML before writing a file.
- Sort rejects selections above 200,000 cells before allocating space or changing the workbook.
- Startup recovery cancellation retains snapshots for later inspection and restore.
- Successful workbook replacement clears stale Undo/Redo availability in the editor.
- Cut and Paste now works within a sheet in formula workbooks. Direct references and complete ranges follow moved cells, including references from other sheets. Undo restores the entire move in one step.
- Cut keeps source values until Paste succeeds and detects changes to the source. Copied formulas still adjust supported relative references.
- Active entry drafts commit before structural edits and sheet deletion.
- Dependency cycle traversal and desktop formula evaluation avoid repeated exponential work. Parser and calculation budgets bound unsafe inputs.
- Text allocation, concatenation, numeric loops and integer arithmetic have explicit resource/overflow checks. `PERMUTATIONA` and its legacy `PERMUTA` alias now calculate permutations with repetition correctly.
- Percentage formulas use spreadsheet postfix semantics. Malformed CSV quotes are rejected and parsed rows stream into the isolated import candidate.
- Formatted blanks remain visible after refresh. Number formats refresh immediately. Numeric formula results drive selection statistics and conditional formatting.
- Updated the locked transitive development dependency `nanoid` within its existing compatible range to resolve the reported advisory.

### Known limitations

- Developer ID signing, notarization, Authenticode signing, hosted artifact publication, and clean-machine installation are release-time results, not properties guaranteed by the source tree.
- Microsoft Excel desktop is not an automated test dependency. Deterministic OOXML tests and the LibreOffice round trip cover the documented XLSX subset.
- Slicers, pivot caches, macros, external links, images, shapes, and embedded objects remain unsupported. The documented Excel table and chart subset is preserved through XLSX round trips. Local table authoring and full chart fidelity remain outside that subset.
- The interface translations cover grid navigation and core accessibility labels, not the complete application.
- Frozen panes are limited to the first 20 rows and first 20 columns even though the virtualized grid reaches row 1,000,000 and column `XFD`.
- Recovery and rotating native backups are local safeguards, not cloud sync or a complete external backup strategy.
- Physical older-computer performance, clean offline Windows installation, Linux distribution packaging, and native screen-reader verification remain unverified. See [product criteria](docs/PRODUCT_CRITERIA.md).
- Custom validation formulas and range-backed lists are preserved but not evaluated locally. Formula cells skip literal validation.
- Cut remains limited to one sheet. Partial ranges, dynamic references and unsupported formula syntax can prevent a move. Position-based features stay in place. See the [clipboard limits](docs/COMPATIBILITY.md).
- The [September audit](docs/audits/2026-09-07-product-readiness.md) records upstream Tauri maintenance advisories for Linux.

## v0.4.0

### Added

- Added cross-sheet cell and range formulas with quoted sheet names, absolute references, workbook-wide dependency tracking, and cross-sheet cycle rejection.
- Added candidate-state workbook transactions and bounded undo and redo for cells, formats, sheets, structure, CSV import, sort, replace, pivot output, comments, locks, protection, and supported feature metadata.
- Added debounced autosaved recovery, final close recovery, newest-first startup prompts, corrupt-snapshot quarantine, and retryable cleanup.
- Added stable sheet identities across native persistence, formula dependencies, feature metadata, undo, and redo.
- Added Linux and Windows CI coverage for the complete desktop recovery and transaction library suite.
- Added a versioned compatibility matrix tied to exact deterministic test IDs.

### Changed

- **Open XLSX** and **Open JSON** are labeled and documented as replacement workflows. **Import CSV** remains an undoable active-sheet import.
- Native `.900sheets` files retain format version 1 and remain readable from v0.3.0.
- Formula range expansion is explicitly limited to 100,000 references.
- Undo history is limited to 100 transactions, 64 MiB total, 32 MiB per transaction, and 200,000 coordinates per transaction.
- Package, workspace, desktop bundle, and documentation versions are aligned at 0.4.0.
- The release workflow ad hoc signs and strictly verifies the completed macOS app before and after archiving.

### Fixed

- Prevented failed transactions and failed undo or redo restores from partially mutating live workbook state or moving history.
- Preserved cross-sheet dependencies when a formula source changes and rebuilt the workbook graph after imports and structural changes.
- Prevented stale feature metadata from attaching to a replacement sheet after delete, undo, redo, save, and reopen.
- Serialized overlapping recovery writes, retained the last good snapshot after a failed write, and rejected unsafe symlink targets.
- Preserved unselected startup recoveries and made explicit discard affect only the selected snapshot.
- Retired a recovery from discovery before cleanup so a deletion failure cannot present stale data as the current snapshot.

### Known limitations

- The visible editor grid is limited to 52 columns and 1,000 rows.
- Microsoft Excel desktop is not run in CI. Deterministic OOXML tests and a generated LibreOffice round trip cover the documented XLSX subset.
- Recovery is not a versioned backup service and filesystem durability still depends on platform and storage behavior.
- The macOS artifact is ad hoc signed and not notarized. Windows and Linux packages are not produced.

## v0.3.0

### Added

- Added the sparse `.900sheets` workbook format for continued editing.
- Added dirty-state indication and unsaved-change confirmation for destructive workbook actions and app close events.
- Added atomic batch commands for cell changes, formatting, and complete sheet snapshots.
- Added persisted native metadata for comments, protection, cell locks, validation rules, conditional rules, named ranges, frozen panes, filters, and chart previews.
- Added release compatibility, user, support, and maintainer documentation.

### Fixed

- Preserved XLSX formulas when cells include cached `<v>` values.
- Resolved workbook sheets through their relationship IDs instead of relationship file order.
- Corrected XLSX font, fill, alignment, wrapping, border, number-format, and formatted-blank-cell round trips.
- Refreshed formula displays after edits, clears, paste, undo, redo, sort, replace, import, and structural changes.
- Made row and column edits preserve formatting and rewrite affected A1 formula references.
- Made sort operate on the selected range and move cell formats with their values.
- Scoped comments by sheet.
- Guarded dense CSV, JSON, and print exports against sparse high-coordinate expansion.
- Batched range formatting to avoid one IPC request per cell.

### Changed

- Cross-sheet references now fail with a clear unsupported-feature message.
- `Ctrl+S` saves the editable `.900sheets` format. XLSX is an explicit export.
- CI and the local gate use `npm ci` for lockfile-reproducible installs.
- Package and desktop bundle versions are now 0.3.0.

### Known limitations

- Cross-sheet formulas are not supported.
- The visible editor grid is limited to 52 columns and 1,000 rows.
- Structural edits and format-only operations are not fully represented in undo history.
- Autosave and crash recovery are not included.
- The macOS artifact is ad hoc signed and not notarized. Windows and Linux packages are not produced by the release workflow.

## v0.2.0

- Hardened formula dependency updates and circular-reference rejection.
- Included populated-cell formats in sheet snapshots.
- Cleared derived state on complete workbook resets and imports.
- Added CSV import row, column, cell, and byte budgets.
- Updated the desktop bundle identifier for the 900Labs release line.
