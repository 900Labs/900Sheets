# User guide

This guide describes 900Sheets v0.5.0.

## Start a workbook

Open 900Sheets and select a cell. Type text, a number, `TRUE`, `FALSE`, or a formula beginning with `=`. Press Enter to commit the value and move down one row.

The workbook header shows the document name and save state. Use the visible **Open** and **Save** controls for native workbooks; other formats remain in the File menu. Unsaved changes and saving progress are shown separately from the filename. The bottom zoom controls change the view without changing your data.

For slower operations, a progress bar names the current task. You can keep typing during a native save. If the header still shows unsaved changes afterward, save again to include the newer edits. New and Open wait for the save to finish.

Editing pauses during sheet switches, sorting, structural changes and file exports. If a sheet fails to load, choose **Retry loading sheet** or select another sheet. If a refresh fails after an edit, reselect the sheet to check the latest values before repeating the edit.

Paste and Delete each group the changes to a selection into one undo step. If a paste fails, check the message in the toolbar and retry after correcting the problem.

Useful shortcuts:

| Action | Shortcut |
| --- | --- |
| New workbook | Ctrl+N or Command+N |
| Open `.900sheets` workbook | Ctrl+O or Command+O |
| Save workbook | Ctrl+S or Command+S |
| Undo | Ctrl+Z or Command+Z |
| Redo | Ctrl+Y or Command+Y |
| Copy, cut, paste | Ctrl+C, Ctrl+X, Ctrl+V |
| Find and replace | Ctrl+F or Command+F |
| Go to a cell or range | Ctrl+G, Command+G, or F5 |
| Edit active cell | F2 |
| Clear selected cells | Delete or Backspace |

## Move cells with Cut and Paste

Select the cells, choose **Cut**, select the top-left destination on the same sheet and choose **Paste**. The original cells stay in place until the move succeeds. The destination contents are replaced, including where the selection contains blanks. One **Undo** restores the original cells and formulas.

If you move A1 to B1, a total such as `=$A$1+C1` becomes `=$B$1+C1`. Formulas on other sheets can follow the move too. If you move the total itself and leave its inputs in place, it still uses the original inputs. Use **Copy** when you want relative references to shift with the formula.

In the School Budget template, moving all of B3:B6 to E3:E6 updates the total to `=SUM(E3:E6)`. Moving only B4 would split the total's range, so Paste stops and keeps the original cells. Select the whole range or use **Copy**. Formatting, comments and validation rules stay at their original addresses.

If you edit the source, change the row or column layout, reorder rows with Sort, remove duplicates, undo or redo before pasting, select the cells and cut again.

If you start another **Copy**, **Cut** or **Paste** while the app is reading the clipboard, the earlier paste stops. A new edit also cancels a pending paste and keeps your typing intact. To retry, finish the edit, select the destination and choose **Paste** again.

Starting another Copy or Cut cancels the previous Cut, even if the new selection cannot be copied. If you copy twice in quick succession, Paste waits for the latest copy to finish. If 900Sheets cannot update the system clipboard and finds different text there, it stops the paste. Copy again to retry, or paste again to use the system text.

If the app says the cells moved but the sheet failed to refresh, choose **Retry loading sheet**. You only need to reload the view.

## Formulas

Enter formulas in a cell or in the formula bar. Examples:

```text
=A1+B1
=SUM(A1:A10)
=Data!A1*2
=SUM('Annual Budget'!$A$1:$A$12)
=IF(C2>0,"Yes","No")
=B2*10%
```

Use a simple sheet name directly before `!`. Put a name containing spaces or punctuation in single quotes. Write an embedded single quote twice, as in `'Sam''s Data'!A1`.

If a referenced sheet does not exist, the formula returns a reference error. Cross-sheet circular references are rejected. A formula can expand at most 100,000 references, so very large ranges return a budget error instead of consuming unbounded memory.

When a range used by an aggregate contains an error, the aggregate shows that error. For example, `SUM(A1:A2)` shows `#DIV/0!` if A2 divides by zero. Use `IFERROR` when the workbook should supply a deliberate fallback.

Percentage is a postfix operator: `=10%` is `0.1` and `=200*10%` is `20`. Use `MOD(number, divisor)` for a remainder. Formulas are also bounded by input size, tokens, expression depth and calculation work; see [Compatibility](COMPATIBILITY.md) for the exact limits.

`VLOOKUP` searches the first column of a rectangular range and returns a value from a column numbered from 1. `HLOOKUP` searches the first row and returns a value from a row numbered from 1. For example, `=VLOOKUP("Venue",A2:C4,2,FALSE)` finds Venue in column A and returns the matching value from column B. `=HLOOKUP("March",B1:E2,2,FALSE)` finds March in row 1 and returns the value below it.

Use `FALSE` for an exact match. Use `TRUE` or omit the last argument to find the largest key at or below your lookup value in ascending data. Use `FALSE` in older `VLOOKUP` formulas that relied on the previous exact-match default.

## Start from a template

The first-run guide offers a blank workbook or one of four starter templates:

- School Budget
- Small Business Accounts
- Community Project
- Household Planning

Every sample uses invented data. A template starts at the selected cell and adjusts its relative formulas to that location. Replace the sample values before relying on its totals.

The app remembers on this computer that you finished the guide. It does not create an account or send data elsewhere. To read the guidance again, choose **File > New from Template** and scroll below the four templates. Selecting a template inserts it in the current sheet, so choose an empty range first.

## Formatting and sheets

Select one cell or drag across a range. Use the toolbar to change font emphasis, size, colors, alignment, wrapping, borders, and number formats. A range format is committed as one transaction.

Use the tabs at the bottom to add, rename, select, or delete sheets. The Insert menu adds or removes rows and columns. Structural changes move stored cells and formats and rewrite supported A1 references. If the sheet has coordinate-bound features that cannot be moved safely, the app rejects the structural edit and keeps those features. Review the reported features before explicitly removing them or editing a simpler sheet.

Sheet and structural changes participate in undo and redo. If an operation is too large for the bounded history, the app rejects it without leaving a partial change.

## Navigate the full grid

The editor covers rows 1 through 1,000,000 and columns A through XFD. It renders only the rows and columns near the viewport, so reaching a distant coordinate does not create a cell element for every position in between.

Use the address field or press Ctrl+G, Command+G, or F5. Enter one cell, such as `B25000`, or one range, such as `A1:F20`, and press Enter. Addresses outside `A1:XFD1000000` are rejected. Arrow keys, Home, Page Up, and Page Down continue from the selected location. Tab and Shift+Tab leave the grid so keyboard users can reach the surrounding controls. Frozen panes are limited to the first 20 rows and first 20 columns.

Operations that must visit every coordinate, such as formatting, copy, cut, paste, sort, charts, pivots, duplicate removal, validation, conditional formatting, and range locking, accept at most 200,000 selected cells. Filter checks a single column for up to 200,000 selected rows. Sparse deletion accepts at most 200,000 populated cells. Break larger work into smaller ranges.

## Save, open, import, and export

### Save Workbook

Choose **File > Save Workbook** for an editable `.900sheets` file. It stores cells, formulas, formats, active sheet, sheet identities, and supported feature metadata. Use this format for continued editing.

Native Save and Open share a 100 MiB file limit. If a Save would exceed the limit, the app leaves the existing file intact and keeps the workbook open with unsaved edits.

On Windows, choose a regular file on a drive-letter path for both Save and Open. For a network share or a file link, work from a regular local copy.

### Open Workbook

Choose **Open Workbook** for a `.900sheets` file. Opening starts a new workbook session and clears the prior undo history. If there are unsaved changes, the app asks before replacing them.

### Open XLSX or JSON

**Open XLSX** and **Open JSON** replace the current workbook. They are not additive imports. The app asks before discarding unsaved changes, clears prior history, opens the selected content, and marks the result as unsaved. Choose **Save Workbook** afterward to create an editable `.900sheets` copy.

XLSX supports multiple sheets, formulas, and direct cell styles, but not every Excel feature. JSON is a data exchange structure and does not carry the complete native feature model.

Open accepts up to 100 MiB for native and XLSX workbooks and 50 MiB for JSON. XLSX also has limits on the expanded workbook. When an import reaches a limit, the current workbook stays open. If the file is a link or on a Windows network share, select a regular local copy.

### Import CSV

**Import CSV** writes CSV, TSV, or text data into the active sheet. It participates in undo and redo as one transaction. CSV cannot represent multiple sheets, formatting, or executable workbook formulas as a native workbook does.
The file limit for CSV, TSV, and text imports is 100 MiB.

### Export

XLSX, CSV, JSON, and PDF exports create exchange files. Export does not change the current native workbook path or clear undo history. Save a native workbook before exporting if you intend to continue editing.

On Windows, choose a regular file on a drive-letter path when exporting XLSX, CSV, TSV, text, or JSON. Use a regular local file if you usually store workbooks on a network share.

Before the file picker opens, 900Sheets runs an export preflight:

- CSV, JSON, and PDF report how many dense cells the export would process.
- Work at or above 1,000,000 dense cells produces a confirmation warning.
- A dense area above the 5,000,000-cell safety limit is blocked before export begins.
- XLSX reports stored cell and format coordinates because it writes sparse workbook data. During export, the app checks that the XLSX can fit within its reopen limits before writing the destination.

If a sparse workbook contains one cell at a very high coordinate, CSV or JSON may still be large because those formats represent the rectangle up to that coordinate. Clear or move the distant cell if preflight blocks the export.

## Undo and redo

Undo and redo cover cell edits, clear and paste, formatting, sheet changes, structural edits, CSV import, sort, duplicate removal, filters, replace, pivot output, comments, protection, locks, and sheet-scoped feature metadata.

If an edit fails, later edits can still go through. If Save reports a failed edit, check the affected cell, re-enter the value if needed, and save again. A later successful edit does not erase the earlier error.

History keeps at most 100 transactions and 64 MiB. One transaction may use at most 32 MiB and touch at most 200,000 coordinates. When aggregate limits are reached, the oldest entries are removed. Opening or creating a workbook starts fresh history.

## Recovery and rotating backups

Recovery protects unsaved work without silently overwriting a workbook you opened.

After a successful edit, the app waits for the configured interval, flushes pending edits, and writes a recovery snapshot in the operating system's app data directory. The default interval is 750 milliseconds. Under **Tools > Recovery and Backups**, choose 0.75 seconds, 2 seconds, 5 seconds, or 15 seconds. The setting is local to the computer. A dirty workbook also gets a final recovery write when you close the desktop app. If that final write fails, the app asks whether to close without preserving the latest edits.

On startup, the app lists available recoveries newest first. For each prompt:

1. Choose **OK** to restore that recovery.
2. Choose **Cancel** to keep that recovery for later and see the next one. Deferred snapshots remain available in **Tools > Recovery and Backups**.
3. After restoring, choose **Save Workbook** to keep it as a normal `.900sheets` file.

The **Recovery and Backups** panel remains available after startup. It shows each snapshot's time and size. Select its record to inspect sheet names without replacing the workbook. **Restore** asks before discarding unsaved changes, loads the snapshot as an unsaved replacement, and leaves retained recoveries in place until an explicit save or delete. **Delete** asks for confirmation and affects only the selected snapshot.

Restoring one recovery leaves every unrelated recovery untouched. A corrupt recovery is quarantined and will not keep reappearing. If cleanup fails after Save or a workbook replacement, the app shows an error and asks you to use Save Workbook to retry under the same recovery identity.

Rotating backups protect previously saved native versions. After a `.900sheets` save succeeds, the app attempts to create a private backup and keeps the newest five versions for that saved document. It checks only that document's backup files during rotation. The **Saved-workbook backups** section shows the workbook name, time, and size. Select its record to inspect sheet names, choose **Restore copy** to open it as an unsaved replacement, or delete it explicitly. Restoring does not delete the backup. If backup creation or rotation fails after the primary save, the app reports a warning without claiming that the already-written workbook failed to save.

Recovery follows dirty session state. Rotating backups are attempted after successful native saves, with any failure reported separately from the completed save. They are separate local safeguards, and neither replaces external backups for important files.

## Sort rows

1. Select the rows and all columns that belong together. Leave any total row outside the selection.
2. Choose **Data > Sort Range...**. Check **My data has headers** to keep the first selected row in place.
3. Pick **Sort by** and **Order**, check the data row count, then choose **Sort**. For selections wider than 256 columns, type the column letters.

Try **School Budget**. Select `A2:D6`, check the header box and sort by **D · Remaining** in ascending order. Transport comes first with −40, followed by Meals with 35, Activities with 60 and Learning materials with 120. The total in D7 stays 175. **Undo** restores the original order in one step.

**Sort Ascending** and **Sort Descending** use the first selected column and include every selected row. Exclude the header yourself when using these shortcuts. The 200,000-cell selection limit includes blanks.

Sort compares calculated values. It ignores case in text, just like `VLOOKUP`. Equal values such as `item` and `ITEM` keep their original order in both directions. If the rows are already in order, Sort leaves the save status and Undo history alone.

Only selected cells and their direct formatting move. A formula such as `=B6-C6` becomes `=B3-C3` when its record moves from row 6 to row 3. Fixed row references, inputs outside the sorted area and references to other sheets keep their addresses.

If a sort would break a link between rows or change a value used to order the records, the app leaves the workbook unchanged. Check the [supported references](COMPATIBILITY.md#sorting) and choose a different range or column. If sorting succeeds but the view fails to load, choose **Retry loading sheet**.

## Remove duplicate rows

1. Select the records, including every column that should move. Leave totals outside the selection. If your selection contains hidden rows, choose **Data > Clear Filter** first.
2. Choose **Data > Remove Duplicates**. Check **My data has headers** to protect the first selected row.
3. Under **Compare**, keep **All selected columns**, pick one column, or choose **Choose columns by letter…** and enter a list such as `A,C`. For selections wider than 256 columns, use letters to pick individual columns.
4. Choose **Preview**. Check the count, then choose **Remove duplicates** or **Cancel**. Changing the header or columns requires a new preview.

The first matching record stays. Comparing just an invoice number will remove later records with that number even if their amounts differ. The app shifts the remaining cells up within the selected columns and clears the unused cells at the bottom. **Undo** restores the whole operation in one step.

Text ignores capitalization and surrounding spaces. Formulas match by their exact expression. A number, text containing those digits and a formula returning that number are distinct. See [matching and reference rules](COMPATIBILITY.md#duplicate-removal-and-filtering) before working with linked records.

## Filter rows

Select your range and choose **Data > Filter...**. Set **First row is headers**, choose the column and condition, enter a value if needed, then select **Apply Filter**. The match count excludes the header. **Clear Filter** shows all rows again.

For **Greater than** and **Less than**, enter a plain number such as `100` or `0.5`. A cell displaying `$1,200.00` matches **Greater than** `100`. A cell displaying `50%` has the value `0.5`. Actual zero matches **Less than** `0.5`, while blanks, errors, booleans and text stay out of both numeric comparisons.

Filtering hides whole rows. A native save remembers which rows were hidden. Apply the filter again after changing the data to update the matches.

### Edit visible rows

Suppose B2, B3 and B4 contain 10, 200 and 30. Hide row 3 with a filter. Click B2 and press **Shift+Down**. The address still reads `B2:B4`, and the status bar shows **2 visible · 1 hidden**, **Count 2** and **Sum 40**. A worksheet formula such as `=SUM(B2:B4)` still includes all three cells and returns 240.

- **Copy** puts 10 and 30 on consecutive lines. **Delete**, **Backspace** and direct formatting such as **Bold** affect B2 and B4 only.
- Paste two lines containing 11 and 31 starting at B2. Choose **Data > Clear Filter** to see 11, 200 and 31. One **Undo** reverses the paste if the filter is still active. If you already cleared the filter, undo that step first.
- To limit a paste to specific rows, select a range that spans the hidden rows before pasting. If there are too few visible rows in that range, the entire paste stops. Starting at a single cell lets the paste continue down the sheet.
- **Cut** and **Sort** need an unbroken range of visible rows. A move also needs a visible destination and may require clearing a filter on another sheet if a formula there would change. New conditional formatting rules and templates also need an unbroken visible range.

## Find and replace

Select a range first if you want to limit the search. Choose **Edit > Find and Replace...** or press **Ctrl+F** (**Command+F** on Mac). Enter the text to find. The search uses the underlying cell contents, including formula text. Turn on **Match case** to distinguish `Open` from `open`.

Choose **Search in** before replacing anything.

| Scope | Which cells it includes |
| --- | --- |
| **Visible rows** | All visible rows on the active sheet. This is the default when rows are hidden. |
| **Selection** | Visible cells in the range you selected before opening the dialog. Navigating to a match keeps the original range. |
| **Entire sheet** | All rows on the active sheet, including hidden ones. This is the default when all rows are visible. |

Use **Find Next** or **Find Previous** to move between matching cells. In the Find field, **Enter** goes forward and **Shift+Enter** goes back. Both wrap around. For more than 50 matches, **Next page** and **Previous page** jump to the first match on another page. A result marked **Hidden** shows the cell address and leaves the grid selection where it was.

- **Replace Next** changes the first occurrence in the current result and advances to the next matching cell. If you choose a hidden result under **Entire sheet**, this changes that hidden cell.
- **Preview** shows how many cells would change and how many of those are hidden. For example, replacing `Open` with `Paid` in a cell containing `Open Open` counts as one changed cell. **Replace All** changes both occurrences to give `Paid Paid`. Changing either field, the scope or **Match case** requires a new preview.

Leave **Replace with** empty to remove matching text. If that removes the entire value, the cell becomes blank and keeps its formatting. For example, clearing A1 this way makes `=ISBLANK(A1)` return TRUE.

If a replacement would break a saved validation rule, the dialog identifies the cell and the whole action stops. For example, if A1 allows only `Open` and `Paid`, replacing `Open` with `Blocked` leaves every cell unchanged. Correct the replacement and preview again.

Close the dialog and choose **Undo** to reverse one replacement action, including a complete **Replace All**. If the replacement succeeds but the sheet fails to reload, choose **Retry loading sheet**. This reloads the updated cells without repeating the replacement.

## Data Validation

To keep a status column consistent, select B2:B20 and choose **Data > Data Validation...**.

1. Name the rule `Status`. Choose **List** under **Rule type** and enter `Open, Paid, Pending` in **Allowed values**.
2. Clear **Allow blank cells** to require a status. Leave **Show dropdown in cell** checked.
3. Choose **Validate B2:B20** to check existing entries without saving the rule. **Save Rule** stores it and shows any issues. Existing entries stay in place until you correct them.
4. Close the dialog and select B2. Click the arrow at the right edge of the cell or press **Alt+Down** to choose a status. You can also type a value. If several rules apply, the dropdown only offers entries that satisfy all of them.

To change an existing rule, choose its row under **Saved rules on this sheet**. Check the range at the top, adjust the settings and choose **Update Rule**. The rule keeps its original range even if you opened the dialog on a different cell. Use **New rule** to return to the original selection. The **×** beside a rule removes it. Undo and Redo cover rule changes and cell edits separately.

**Validate** checks the full rule range, including filtered rows. Select an issue to close the dialog and go to the cell. For a hidden issue, clear the filter first. Use **Previous** and **Next** when there are more than 25 issues.

If B3 requires a value, pressing **Delete** or **Backspace** on B2:B5 leaves the entire selection unchanged when B3 is visible and populated. Filtered-out cells stay untouched. An invalid Paste or replacement also stops before writing any changes.

**Text length** counts `Åsa` and `Zoë` as three each. Some symbols, including many emoji, count as two. Use numeric spreadsheet dates and times for **Date** and **Time** rules. See [validation compatibility](COMPATIBILITY.md#data-validation) for the limits on formula and list sources.

## Data tools and advanced features

- Named ranges are saved bookmarks. Formula name evaluation is not implemented.
- Opening Chart Builder restores a saved preview from its source range and settings. If an older workbook asks you to rebuild its preview, select the source range and choose **Create Chart**. If the preview exceeds a chart limit, choose a smaller source range or shorten its labels. Imported native Excel charts (bar, column, line, area, pie, doughnut) are preserved through XLSX round trips. Chart Builder previews stay in the native workbook workflow.
- **Create Pivot Sheet** writes the results to a new sheet. You can undo this step. **Grand Total** uses the source values that pass the pivot filter. For example, if group A contains 10 and 20 and group B contains 30, the overall **Average** is 20.
- Pivot sheets store a snapshot. To correct an older sheet's Average, Min, Max or Product total, select the original data including its headers, open **Pivot Table**, choose the same fields and filters, and select **Create Pivot Sheet**.
- Validation and conditional formatting use the 900Sheets model, are saved in native metadata, and round-trip through XLSX for the documented subset.
- Comments, protection, and cell locks are scoped to stable sheet identities.
- Sheet protection is an editing deterrent, not encryption.

## Language and accessibility

Choose **Tools > Locale Settings** to select English, Swedish, or Spanish. The preference stays on the local computer. It changes verified grid-navigation and core accessibility labels, not workbook content or the complete application interface.

The virtualized grid uses one keyboard focus target and exposes its row count, column count, active cell, selection state, and cell labels to assistive technology. Dialogs keep keyboard focus inside while open, close with Escape, and return focus when dismissed. Screen readers and platform keyboard behavior still vary, so include the operating system and assistive technology when reporting a problem.

## If a file does not behave as expected

Keep the original file unchanged and check [Compatibility and known limitations](COMPATIBILITY.md). When reporting a problem, attach only a small workbook containing invented data. Never post customer, financial, credential, or other private material.
