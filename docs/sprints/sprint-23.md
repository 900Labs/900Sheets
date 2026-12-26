# Sprint 23 | Faster sheet updates

## Goal

Reduce the time between entering a value and seeing the updated calculations on a large sheet. Keep bulk edits recoverable and show which task is running when an operation takes time.

## Delivered

- [x] Incremental updates for eligible single and bulk value edits.
- [x] Faster paste and clear with one-step undo.
- [x] Delayed progress indicators for long operations.
- [x] Repeatable native and browser performance checks plus deterministic regression tests.

## Decisions and fixes

Editing a value can now update just that cell and the results that changed. On the synthetic 100,000-cell formula sheet, editing one input returned two cells in 202 bytes. A full refresh returned 100,000 cells in 10,045,605 bytes.

- **Recalculation.** Ordinary edits skip formulas that have no dependency on the edited inputs when the graph and calculation limits allow it. More complex calculations compare results in full sheet order to preserve errors caused by shared work limits. Formula edits, volatile formulas and oversized results still trigger a full read.
- **Bulk edits.** Paste and clear update the affected entries without copying the entire grid in the UI. Small clears visit just the selection. Large clears scan the stored cells. A successful batch creates one undo step.
- **Progress.** A compact indicator names work that lasts over 200 ms. Overlapping operations share the indicator until the last one finishes. Failures clear progress and leave an error message. File pickers have no progress timer.
- **Overlapping actions.** Review found that replacing a workbook while a save worker was starting could change which workbook it wrote. New and Open now wait for the worker. Save drains queued edits and keeps subsequent changes dirty. Sheet switches pause editing through the initial read, with a retry action on failure. Pivot creation waits for pending inputs.
- **Renaming sheets.** Double-clicking a tab starts a rename even when the sheet takes time to load. Tabs keep their positions so the second click cannot land on Delete when the active sheet changes. After a rename, the editor reloads the sheet so the formula bar and copied cells use the new name. If that read fails, choose **Retry loading sheet** to resume editing.

The [architecture notes](../ARCHITECTURE.md#incremental-sheet-refresh) describe when a small response is safe. The [compatibility matrix](../COMPATIBILITY_MATRIX.md) lists regression tests for these cases.

## Local measurements

The [repeatable workloads](../QUALITY_GATE.md#desktop-performance-checks) compare both refresh paths in the same build on an Apple silicon development Mac with Rust 1.92.0. All data was synthetic. Each formula sheet had ten columns, with the last column adding the first two values in each row.

### Backend

Each run measured 20 transactions per case after three warmups. The table shows the median of three run medians in milliseconds, including the transaction, recalculation and JSON serialization. Transport and rendering are excluded.

| Cells | Formulas | Inputs edited | Full refresh | Incremental | Response bytes, full → incremental |
| ---: | ---: | ---: | ---: | ---: | ---: |
| 10,000 | 1,000 | 1 | 4.56 | 0.56 | 963,603 → 202 |
| 100,000 | 0 | 1 | 47.84 | 4.34 | 9,955,601 → 101 |
| 100,000 | 10,000 | 1 | 63.13 | 6.15 | 10,045,605 → 202 |
| 100,000 | 10,000 | 1,000 | 69.31 | 14.97 | 10,055,025 → 208,567 |

The second run was more variable. For a single input in the 100,000-cell formula sheet, full refresh p95 was 74.92, 445.24 and 65.67 ms across the three runs. Incremental p95 was 7.09, 46.69 and 6.18 ms. The same 1,000-input batch returned 2,000 coordinates in every run.

Sprint 22 measured transactions before refresh. The single-cell timing test now includes the cost of preparing an incremental response. Use the paired measurements above to compare refresh strategies.

### Browser

Playwright sent Enter in the formula bar and observed the dependent cell J1 in Chromium. Each case used one warmup and 100 measured edits. With 100,000 cells, p95 was 102.7 ms for full refresh and 0.6 ms for incremental refresh. At 10,000 cells it was 13.4 ms and 0.7 ms respectively. The incremental cases fetched the full sheet once at load. The comparison cases fetched it 102 times including load and warmup.

The browser used simulated desktop responses. Its timings exclude the real transport, Rust and screen paint. These measurements do not establish end-to-end performance on older hardware or Windows.

## Verification

The local `./scripts/verify-local.sh` run passed 636 Rust tests including the LibreOffice round trip, 41 frontend unit tests and 76 Chromium tests. The three opt-in Rust workloads and four browser timing cases passed separately before the rename fixes. Formatting, Clippy, Svelte, TypeScript and the production frontend build passed. The resource check measured 60,049 bytes of compressed JavaScript, 4,244 bytes of compressed CSS and 225,775 bytes of raw assets, all within the existing limits.

Six browser cases cover copying formulas after a rename, retrying a failed reload and double-clicking tabs with fast and slow reads. The Save tests now hold the simulated write open until the overlapping action occurs, so typing speed cannot determine whether the test exercises the overlap.

The regular suite checks changed-cell counts, calculation results, one-step undo, failed reads, delayed writes and progress cleanup. A delayed commit rejection verified that dependent values stay unchanged and Undo gains no entry. Timing workloads run separately to avoid machine-dependent pass thresholds.

## Remaining work

Transactions still clone the workbook at the start. Opening a sheet and fallback operations still transfer a full sparse snapshot. Large operations show progress without a cancel option. The [physical-device acceptance checks](../PRODUCT_CRITERIA.md#resource-gates) remain open.
