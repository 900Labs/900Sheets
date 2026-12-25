# Sprint 22 | Faster backups and large-workbook edits

## Goal

Reduce the work done on Save and on each ordinary edit. Keep the editor usable when an edit fails and the error handler also fails.

## Delivered

- [x] Skip unrelated backup files when rotating versions or listing the backups of one document.
- [x] Continue processing edits in order after an error handler throws or rejects. Preserve the original edit error for the next applicable flush.
- [x] Track ordinary value changes so undo history can compare just the cells touched by the transaction.
- [x] Add repeatable [desktop performance checks](../QUALITY_GATE.md#desktop-performance-checks) for backup rotation and single-cell edits.

## Issues fixed and decisions

**Backup rotation.** Saving a small workbook used to decode every saved backup, including other documents. The filename prefix now narrows the candidates before any workbook is read. Each selected file still has to pass file, envelope, workbook and document identity checks. Rotation keeps five valid versions per document. The all-document backup view still checks all records.

**Edit recovery.** An error in the notification callback left the edit queue permanently rejected. The queue now records the original edit failure first and contains any secondary failure. A flush waits for the edits already queued and reports one outstanding failure at a time. This keeps later edits usable and stops Save from treating a failed flush as a success.

**Large workbooks.** For ordinary value changes, the desktop validates the entire batch before updating its pending workbook. It reuses the formula graph and compares the touched cells with the original workbook. Repeated changes to one cell create at most one undo entry for that cell. Formula edits, mixed operations and batches exceeding the tracking budget use full validation. The full comparison now copies only changed cells and formats, and graph construction parses each formula once.

## Verification

The three new queue tests failed against the previous implementation and passed with the fix. Desktop tests cover backup selection, failed rotation, protected edits, circular references, cross-sheet calculations, mixed editing, undo and redo, and transaction limits.

The local `./scripts/verify-local.sh` run passed 629 Rust tests including the LibreOffice round trip, 37 frontend unit tests and 56 Chromium tests. Formatting, Clippy, Svelte, TypeScript, the frontend build and resource budgets passed. The two opt-in timing tests ran separately.

## Local measurements

The table gives the range of the two run medians in milliseconds. Each edit run measured 100 transactions after three warmups. Each backup run measured seven writes after five versions of the small workbook were already present.

| Backend workload | Before (2b9ff5df) | Sprint 22 |
| --- | ---: | ---: |
| Small backup, no other workbooks | 20.39–21.27 | 23.38–24.52 |
| Small backup, five unrelated 100,000-cell backups | 445.53–471.71 | 22.48–22.88 |
| Edit one input in 10,000 cells with 1,000 formulas | 8.97–9.00 | 0.54–0.58 |
| Edit one input in 100,000 numeric cells | 62.06–64.01 | 4.73–4.97 |
| Edit one input in 100,000 cells with 10,000 formulas | 122.88–124.56 | 5.74–5.97 |

With five unrelated backups, rotation took about as long as it did with none. The control case with no unrelated files took a few milliseconds longer than before. For the larger formula workbook, the 95th percentile fell from 143.74–144.07 ms to 6.98–7.59 ms.

These are synthetic release-build measurements on an Apple silicon development Mac with Rust 1.92.0. Both versions ran the same workloads through their respective desktop batch and backup interfaces. We ran Sprint 22, the baseline twice, then Sprint 22 again with builds stopped. Background system load varied. The backup measurement excludes the primary save. Edit timings exclude the UI and sheet refresh.

## Carry-over

The editor still clones the live workbook at transaction start and requests a complete sheet refresh after an edit. Measure that refresh separately before changing how the UI receives updated values. Performance on older hardware remains unverified.
