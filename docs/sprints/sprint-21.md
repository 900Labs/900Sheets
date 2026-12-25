# Sprint 21 | Pivot grand totals

## Goal

Make pivot grand totals agree with a calculation over the original values that pass the pivot filter.

## Delivered

- [x] Correct Average, Min, Max and Product across groups of different sizes.
- [x] Compute each value field independently, including when source columns have different numbers of blanks.
- [x] Verify the desktop preview and the values written to a generated sheet.
- [x] Stop creation before adding a sheet if a group or total produces a nonfinite result.

## Issues fixed

The previous calculation added the results of each group. For Average it also divided that sum by the source count when there was one value field. With 10 and 20 in group A and 30 in group B, the preview and generated sheet now give the following results.

| Aggregation | Previous total | Correct total |
| --- | ---: | ---: |
| Average | 15 | 20 |
| Min | 40 | 10 |
| Max | 50 | 30 |
| Product | 230 | 6,000 |
| Sum | 60 | 60 |
| Count | 3 | 3 |

An intermediate product can overflow before a zero factor arrives. A zero factor now gives zero in that calculation. The desktop reports an error if a final result is still outside the finite numeric range.

## Decisions

The pivot engine updates each group, row total and overall total in one pass over the filtered values. It keeps a running value and count for each calculation. This preserves the existing sheet layout and avoids storing the full list of numbers for every group. Empty groups display zero without adding a source value to the totals.

## Verification

The new desktop regression test reproduced the incorrect average on the previous engine. It passed with the fix. An independent check compared 8,750 results across 50 filtered fixtures with two source columns, blanks, text, negative numbers and zeros. All matched direct calculations.

The full local `./scripts/verify-local.sh` run passed with 625 Rust tests including the LibreOffice round trip, 34 frontend unit tests and 56 Chromium tests. Formatting, Clippy, frontend checks, the production build and resource budgets also passed.

A local debug build processed the full 200,000-cell input limit with 99,999 data rows and 250 groups. Across seven runs per version, median pivot creation took 187 ms before the fix and 176 ms after it. These timings cover the engine on this development machine only.

## Carry-over

Existing generated sheets are snapshots. [Recreate the pivot from its source range](../USER_GUIDE.md#data-tools-and-advanced-features) to update an older total.
