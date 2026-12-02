# Sprint 17 — Workbook reliability

## Goal

Keep native workbooks reopenable and make calculation, text replacement, and large selections behave predictably. Native Save and formula error propagation were the first two changes.

## Scope delivered

| Area | Change |
| --- | --- |
| Native Save and recovery | The native serializer enforces the inclusive 100 MiB limit used by Open before any file write. A rejected Save leaves the previous file and current unsaved edits available. |
| Formula errors | Operations propagate the first underlying typed error in argument and range order. `SUM(A1:A2)` displays `#DIV/0!` when A2 divides by zero, and `IFERROR` can supply a fallback. |
| Unicode Find and Replace | Case-insensitive matches use boundaries from the original text. Searching and replacement agree on whole-character matches, including characters whose lowercase forms change byte length. |
| Sort | Both the desktop UI and backend reject selections over 200,000 cells. The count includes blank cells, and the backend checks it before copying or allocating sort data. |

## Validation

- `./scripts/verify-local.sh` passed on the development host. Rust formatting and Clippy passed, and 572 Rust tests passed, including the LibreOffice XLSX round trip. Svelte and TypeScript checks, build, and frontend asset budgets passed. All 31 Node tests and 51 Chromium tests passed.
- The first Chromium run exposed a selector that used the Sort toolbar tooltip as a button name. The final regression uses the Data menu and passed with the full gate.
- Native regression coverage checks the inclusive limit using UTF-8 bytes and confirms a populated workbook retains the existing JSON shape. The original oversized synthetic workbook now fails during serialization, and a small workbook containing Unicode text reopens successfully.
- Formula coverage checks typed errors, error order, lazy fallbacks, and array results. A desktop snapshot regression checks the visible error and the numeric fallback.
- Find and Replace coverage includes Turkish dotted I, the Kelvin sign, contextual Greek sigma, and partial lowercase expansions.
- Sort tests cover the exact limit, oversized sparse selections, and regular Sort behavior. Chromium exercises the rejection through the Data menu.

## Decisions

- Save and crash recovery use the same byte limit as Open.
- Find and Replace use complete original characters as match boundaries.
- Sort uses the existing dense selection limit.

## Carry-over

- The desktop **Replace All** action currently replaces the first occurrence per matching cell.
- Performance on the physical reference hardware still needs measurement.

[User guide](../USER_GUIDE.md) · [Compatibility](../COMPATIBILITY.md) · [Changelog](../../CHANGELOG.md)
