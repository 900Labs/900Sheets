# Architecture

900Sheets uses a Rust-owned workbook model behind a Tauri v2 command boundary. The Svelte 5 frontend is a projection of that state and coordinates user interactions, transactions, recovery scheduling, and bounded grid rendering.

## Runtime data flow

```text
Svelte UI
  | queued edits and transaction metadata
  v
Tauri command boundary
  | candidate workbook mutation
  v
Rust AppState
  |-- Workbook and stable sheet identities
  |-- Workbook-wide dependency graph
  |-- Protection and cell-lock state
  |-- Sheet-scoped comments and feature metadata
  `-- Bounded undo and redo history
```

File operations pass through bounded Rust importers and exporters. The frontend never treats its visible grid as the authoritative workbook.

## Virtualized grid and navigation

The workbook and desktop grid share the same zero-based bounds: 1,000,000 rows and 16,384 columns. The UI does not create a DOM node for every coordinate. It derives a small row and column window from the scroll position, viewport size, zoom, frozen panes, hidden rows, and fixed overscan. Spacer columns preserve the full scroll geometry while keeping the rendered DOM bounded.

**Go To** parses strict A1 cell or range input and rejects an address outside `A1:XFD1000000`. Selecting a distant address updates logical selection, reveals the appropriate virtual window, and returns focus to the single grid focus target. The grid exposes total row and column counts plus active-cell and selection semantics to assistive technology.

## Workbook and formula graph

`sheets-core` stores sheets sparsely. Each sheet has a stable identity that is independent of its position and display name. Stable identities keep formula dependencies, comments, protection, locks, and frontend feature metadata attached to the correct sheet through rename, delete, undo, redo, and native reopen operations.

`sheets-formula` tokenizes and parses A1 references with optional sheet qualifiers. The workbook provider resolves a sheet name to a stable identity and evaluates local or cross-sheet values. The dependency graph uses `(stable_sheet_id, row, column)` keys, so a source change can find dependents across the workbook.

Graph construction, formula replacement, transaction commit, and workbook replacement reject circular dependencies. The dependency graph parses each formula once per rebuild. Reference expansion is bounded to 100,000 cells per formula in reference collection, dependency construction, and evaluation.

Dependency cycle detection walks iteratively with a visited set, so shared branches are not repeatedly traversed and long graphs do not consume the call stack. Formula parsing also bounds bytes, tokens and expression depth. Desktop reads use a fresh evaluation session with memoized formula values, active-reference detection and depth/work budgets. The cache is local to one read, so it does not retain results across workbook edits.

Sheet projection includes populated cells and independently stored formatted blanks without duplicate coordinates. Each projected numeric result supplies a finite `numeric_value` separately from source text and formatted display text. The UI uses that value for selection statistics and numeric conditional rules, including formulas formatted as currencies or percentages. Opening or switching sheets loads the complete sparse projection.

## Incremental sheet refresh

`batch_set_cells` validates the sheet position against its stable ID, sent as decimal text to preserve all 64 bits. The first tracked batch of plain values in a transaction can return a list of projected cells. Cleared coordinates have an explicit empty type and retain any independent format. A null result requests a full read after commit. This fallback covers formula edits, volatile formulas, unsupported transactions and responses exceeding 4,096 coordinates or 1 MiB of JSON. These limits apply to the refresh optimization only.

An input with no readers needs no recalculation. For edits with readers, the optimization considers at most 16,384 workbook formulas. With simple local arithmetic on numeric, Boolean or empty inputs, the graph can prove that all expressions fit the evaluation limits. Only direct dependents need evaluation. Otherwise the desktop compares the old and new formula sequences in normal sheet order. This preserves errors when shared evaluation limits affect an unrelated formula. Above the formula limit it requests a full read.

The UI applies a result only after commit against a loaded sheet in the same workbook session. Full reads and incremental responses share a queue. Newer pending edits remain visible over older results. A failed refresh invalidates the baseline, so the next update requires a full read. A failed initial load leaves cells read-only until a successful retry. Paste and clear update just the affected entries while pending, with one backend transaction per batch.

Renaming a sheet rewrites qualified formula references throughout the workbook, including references on the renamed sheet itself. An unrelated value edit can return only the changed value. The editor therefore reloads the active sheet and updates the formula bar after the rename commits, before accepting edits or copies. If the read fails, the user can retry it without repeating the rename.

Longer native commands run on Tauri workers. The UI shows an operation label after 200 ms of continuous work and clears it when the last operation finishes. Sheet changes and file exports hold the grid steady while they run. The native Save path allows later edits and keeps them dirty. Workbook replacement waits for the save worker and its cleanup.

## Cut and Paste in formula workbooks

Each Copy, Cut or Paste advances a counter before waiting for pending edits. Paste checks the counter, workbook session, sheet, grid and edit generation after that wait and again after reading the system clipboard. It also checks that the original clipboard object is still current. This prevents a delayed read from consuming a later Cut, even when the clipboard is unavailable or the text matches. A new cell or formula bar draft cancels the pending paste before it can commit the draft or overwrite the value.

The desktop captures the selected rectangle after pending edits finish. It keeps the original workbook session, stable sheet ID and source values until the move commits. A source edit or a change that can reorder the cells invalidates the cut even if identical text still occupies the old address. Before dispatch, the UI validates each destination value and the blanks left behind at vacated addresses. Overlapping positions are validated only against their final values.

Full sheet reads and incremental updates tell the editor which cells contain formulas. Cut uses that information to distinguish a formula from literal text such as `=A1`.

`move_cells` takes the dense source in row order and a destination origin. Rust checks the rectangle, stable sheet identity, current raw values, bounds and protection in the pending transaction. It independently checks the typed source values against destination rules and checks blanks at vacated addresses using the rules saved at transaction start. Only then does it copy typed cells from the original snapshot to a candidate.

The [reference translator](../crates/sheets-formula/src/moves.rs) checks each surviving formula against the original rectangle once. Token spans identify which addresses to change while preserving quotes, strings and spacing. A moved formula keeps its previous targets unless they moved too. Overwritten formulas disappear before the scan. Locks apply to rewritten cells on every sheet. A split range, unsupported reference or circular dependency rejects the candidate.

The move uses one full workbook transaction and one history entry for the changed cells. After commit or abort the desktop reads the active sheet and updates the formula bar. A failed read can be retried independently of the move.

## Sorting records

The two quick sorts and the Sort Range dialog share one editor path. The dialog captures the selection and sheet identity. When the user excludes a header, the request starts one row lower and uses the absolute column index. The native command returns whether rows moved. An unchanged order preserves the save state, recovery schedule, history and pending Cut. A reorder invalidates a pending Cut and reloads the sheet and formula bar. Retrying a failed refresh only reads the sheet.

The [desktop command](../apps/desktop/src-tauri/src/lib.rs) checks protection, range bounds and the coordinate limit before sorting. It rejects volatile inputs by walking the chosen column's dependencies, including references across sheets. It calculates formula keys against the pending workbook in one bounded evaluation session. A second session checks the proposed workbook after rebuilding dependencies. If any formula key changes, the candidate is discarded.

The [core sorter](../crates/sheets-core/src/data_tools.rs) orders typed keys stably and groups consecutive source rows with a common displacement. The [formula translator](../crates/sheets-formula/src/sort.rs) uses token spans to check relative references against that group without expanding each range. A formula in a stationary row can still lose its input, so it is checked too. The sorter prepares the cell and format changes before clearing any rows. Commit records one change for Undo.

Rust callers of `sort_sheet`, `apply_sort` and `apply_sort_range` must now handle `Result`. These helpers lack a calculation provider and reject requests that require formula handling. Use `SortRange::apply_with_formulas` on a candidate with a workbook evaluator and reference translator. An unchanged order returns `Ok(None)`. A reorder returns `Ok(Some(keys))` with the formula results to validate, even if the list is empty because every key was a literal.

## Duplicate removal and row filters

The [desktop editor](../apps/desktop/src/App.svelte) captures the sheet identity and range when a dialog opens. Preview and Apply wait for queued edits. Only the data portion of the selection goes to the [duplicate commands](../apps/desktop/src-tauri/src/duplicates.rs). Key columns are absolute, with an empty list meaning all selected columns.

Preview counts matches in the committed workbook without a history entry. Changing the header or keys invalidates that preview. The write command validates the sheet, range, protection, keys and expected count against the pending workbook. It builds typed keys using normalized text, finite numbers with a common zero, booleans, exact formula source or the corresponding empty or error value.

Each uninterrupted run of retained rows has a common vertical offset. The [reference translator](../crates/sheets-formula/src/sort.rs) checks those runs, including the stationary prefix. The command copies typed cells and direct formats to a candidate, clears the tail and rebuilds dependencies before publishing the candidate to the transaction. A successful write and Sort share the same refresh and retry path.

Filter uses the current sheet projection. Numeric comparisons require a finite `numeric_value` whose source still matches the cell. Text comparisons use the display string, including a formula that displays an empty string. The editor builds the hidden row set and its label locally, then saves them together as sheet metadata. Changing cell values later does not recompute the set.

### Filtered selections

The [editor](../apps/desktop/src/App.svelte) keeps logical selection endpoints. Two binary searches over sorted hidden row indexes count the gaps without walking the rectangle. Both Delete paths, direct formatting, Copy and selection statistics check visibility. Copy stores the logical source row for each line. Paste advances through visible destinations, translates each formula by the actual displacement and validates every target before submitting one batch.

The clipboard records the system write result. Paste waits for it and rechecks the current selection context before reading. If a failed write leaves different text on the system clipboard, the editor cancels that paste. Denied reads still allow local copying. Starting a new Copy or Cut cancels any earlier Cut while retaining its text marker to prevent accidental reuse.

The [native commands](../apps/desktop/src-tauri/src/lib.rs) read `sheet_states` from the transaction's starting metadata using stable sheet IDs. Cell and format batches check all target rows before writing. Sort and moves check the full affected row spans. Moves also check each surviving formula that needs a rewrite on any sheet. Hidden formula results can still recalculate when their inputs change.

## Find and replace

[FindReplace.svelte](../apps/desktop/src/lib/FindReplace.svelte) holds results for one open dialog and stable sheet. The editor captures the original selection before navigation. A request counter discards late reads when the inputs change or the dialog closes. The editor also checks the sheet identity and mutation generation before writing.

The [search engine](../crates/sheets-core/src/data_tools.rs) matches raw cell content and builds a bounded list of typed changes without modifying the sheet. Find and replacement share Unicode matching. The [desktop preview](../apps/desktop/src-tauri/src/find_replace.rs) checks protection, candidate formulas and the serialized undo cost, including both copies of workbook metadata. It returns counts of changed cells and hidden changes.

The planner checks each changed literal against the saved rules for the stable sheet ID. It uses the complete replacement text before numeric conversion, so leading zeros count in list and text-length checks. A typed no-op requires no edit. An empty result removes the cell value and leaves its format intact.

Apply uses visibility and validation rules from the transaction's starting metadata. Replace All rechecks both counts. Replace Next checks the address and original text of one match. Each action commits once. If reading the new grid fails, the editor blocks editing and retries the read independently of the write.

## Data validation

[ValidationPanel](../apps/desktop/src/lib/ValidationPanel.svelte) keeps a separate draft and a copy of the selection at open. Loading a saved rule copies its range and settings. Editing inputs or switching rules invalidates any outstanding validation result. The panel renders at most 25 issues at once. Rule changes use the same metadata transactions as Undo, Redo and native saves.

The [editor](../apps/desktop/src/lib/utils/validation.ts) checks proposed entries before showing optimistic changes. The selected cell alone renders its list dropdown. Native batch edits and Find and Replace read the saved rules for the stable sheet ID from the transaction's starting metadata. They check the entire proposed change before writing. The [validation crate](../crates/sheets-validation/src/lib.rs) supplies the same literal checks for those operations and for checking stored cells. Real formulas are distinct from literal text beginning with an equals sign.

## Candidate transactions

Every user mutation begins a workbook transaction. The backend clones the current workbook, dependency graph, protection state, cell locks, and comments into a pending candidate. Mutating commands operate only on that candidate.

For small `batch_set_cells` requests, the backend validates every coordinate and protection rule before writing any value. When neither the incoming values nor the cells they replace are formulas, it can update the pending copy directly. It records touched coordinates by stable sheet identity. To bound tracking, it switches to the full path if the number of tracked keys plus the next batch length exceeds 4,096. A formula change or a generic mutation also switches the transaction to the full path. The limit affects the optimization only.

At commit the backend takes the following steps.

1. Reuse the validated dependency graph for tracked value edits. Rebuild it for the full path.
2. Compare tracked cells against the live workbook, omitting unchanged values and combining repeated edits. The full path compares the complete workbook, including formats and sheet structure.
3. Serialize and validate backend sheet state.
4. Check the 200,000-coordinate and 32 MiB per-transaction budgets.
5. Swap the complete candidate state into the live application.
6. Append one undo record, clear redo, and evict old history to the 100-entry and 64 MiB aggregate limits.

If any validation or budget check fails, live workbook state and history remain unchanged. Abort drops the candidate. Commands that attempt a mutation without an active transaction are rejected.

Undo and redo clone live state, apply the complete transaction to the clone, rebuild and validate the dependency and backend state, then swap on success. History moves only after the state is valid. This prevents a multi-delta restore from applying partially.

Opening a new native, XLSX, or JSON workbook is a session replacement rather than a normal edit transaction. It rebuilds the graph and clears history. CSV import is a normal transaction against the active sheet.

## Recovery and backup design

The frontend marks queued cell edits dirty when it schedules them. The mutation queue records each original edit error before calling the error handler. If that handler throws or rejects, the queue continues in order. A flush waits for the edits queued when it started and reports the oldest outstanding failure within that boundary. Save and recovery repeat the flush until both the edit generation and transaction queue are stable. A failed overlapping edit stops the save. An awaited paste reports its error directly so the next paste can retry immediately.

`RecoveryAutosave` uses a configurable debounce interval, serializes writes, flushes the mutation queue and transaction tail, then invokes the recovery command with the same native metadata used by Save Workbook. Changing the interval invalidates and reschedules a pending timer without allowing a stale write to pass an in-flight flush.

The backend stores recoveries under the Tauri per-user app data directory:

```text
app data/recovery/<recovery-id>.900sheets.recovery
```

Recovery IDs are validated before path construction. The store rejects a symlink root or target and requires regular files. Writes use a unique create-new temporary path, synchronize file contents, atomically replace the target, and clean up temporary files. Unix synchronizes the parent directory. Windows uses `MoveFileExW` with replace and write-through flags.

Discard is a two-stage operation. The discoverable snapshot is first atomically moved to a `.cleanup-pending` path. Deletion follows. If deletion fails, the stale snapshot cannot masquerade as current recovery data, and Save Workbook can retry cleanup under the retained identity.

Startup discovery returns only current recovery files, newest first. Restoring validates the native payload before replacing the workbook. Invalid data is moved to quarantine. Startup prompts preserve unrelated snapshots. The **Recovery and Backups** panel can also inspect sheet summaries, restore, or delete a selected snapshot after startup.

The close handler prevents normal close, flushes pending edits, writes a final recovery for dirty state, and destroys the window only after success. A failed final write requires an explicit user decision.

Rotating native backups serve a different purpose. After a primary `.900sheets` save succeeds, the backend writes a private backup envelope under the per-user app data directory. The envelope stores the native workbook, a generated backup identity, the saved document's filename, an opaque document grouping key, creation time, and size. It does not persist the source path. The store keeps the newest five backups for each document.

Rotation and requests for one document filter filenames by the document key and its separator before opening any candidate. Each candidate must still pass regular-file checks, envelope and native workbook validation, and an exact document-key comparison. The all-document view continues to inspect backups across the directory.

Backup writes use the same private-directory, regular-file, no-follow, synchronization, and atomic-replacement rules as other durable writes. A backup or rotation failure does not turn an already successful primary save into a failure. The UI reports it as a separate warning. Backup restore validates the complete native candidate before replacing live state. The **Recovery and Backups** panel can inspect, restore, or delete one version explicitly.

Recovery and rotating backups are intentionally separate:

- Recovery follows dirty session state and protects work that may not have been saved.
- A normal save retires the current recovery.
- A rotating backup is created only after a successful native save and represents saved versions of one document.
- Neither store writes over the user's source file during inspection or restore.

## Persistence and file boundaries

- `sheets-json` owns JSON exchange and native format version 1.
- `sheets-xlsx` owns bounded OOXML import and export.
- `sheets-csv` owns delimited data import and export.
- `sheets-print` owns print layout and PDF output.
- Native file writes use a sibling temporary file, file synchronization, and atomic rename.
- Imported content is validated before it can replace the workbook.
- Recovery never writes to the source path or saved workbook path.

XLSX import produces a document containing the workbook plus sheet-aligned feature records. The desktop maps supported data-validation and conditional-formatting records into stable sheet-scoped state. Export consumes the same aligned records, rejects mapping mismatches and unsupported rule types, and emits validation elements, conditional rules, and differential styles. This is a bounded subset, not a general OOXML preservation layer.

Before any export file is selected, the desktop asks the Rust backend for an `ExportPreflight` result. CSV, JSON, and PDF report the dense coordinate area they would process and remain subject to their 5,000,000-cell safety limits. XLSX reports stored cell and format coordinates because it stays sparse. A blocked preflight never starts the exporter.

## Release workflow boundary

The release workflow validates that a tag matches the workspace version, builds macOS and Windows artifacts, and records SHA-256 files and signing provenance. macOS Developer ID signing and notarization require Apple credentials. Without them, the workflow records ad hoc signing and no notarization, uploads an inspection artifact, and refuses GitHub Release publication. Publication requires Developer ID signing, accepted notarization, stapling, and verification. Windows Authenticode signing likewise requires configured credentials; an unsigned installer can proceed only with explicit unsigned provenance.

Those branches describe workflow behavior. A successful signed, notarized, installed, or clean-machine-tested release is claimed only after the specific tag and artifacts have been verified.

## Other crates

- `sheets-chart`: chart data extraction and SVG previews
- `sheets-pivot`: grouping, aggregation, filters, totals, and pivot output
- `sheets-validation`: validation rules and conditional-format matching
- `sheets-i18n`: locale formatting and accessibility helpers
- `sheets-advanced`: protection, locks, goal seek, scenarios, and comments

## Design rules

1. Rust owns authoritative workbook state.
2. Imports and formulas are bounded before expansion.
3. A failed operation must not partially mutate live state.
4. Sheet-scoped state follows stable sheet identity, not tab position.
5. Recovery is separate from normal saves, rotating backups, and source files.
6. No telemetry or account is required.
7. Public compatibility claims must point to deterministic tests.
