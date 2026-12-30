# 900Sheets v0.5.0 candidate notes

[Version 0.4.0](https://github.com/900Labs/900Sheets/releases/tag/v0.4.0) is the latest published release. These notes describe the upcoming v0.5.0 desktop version. Use the [GitHub Releases page](https://github.com/900Labs/900Sheets/releases) for published downloads.

## What changes for workbook users

- Start from a school budget, small business ledger, community project or household plan. Edit the sample values and save a local workbook. The [first workbook guide](USER_GUIDE.md#start-from-a-template) explains how to return to the templates.
- Jump to any supported address with **Go To**. The editor renders a window of rows and columns, so distant cells do not require a million displayed rows.
- Sort by calculated values, preview duplicate removal and choose whether a sort includes a header. [Filtered selections](USER_GUIDE.md#edit-visible-rows) let you edit visible records together.
- Review a **Replace All** preview before applying it as one undoable change. Set up [Data Validation](USER_GUIDE.md#data-validation) to require an entry, offer a list or find cells that break a rule.
- Keep editing during a native save. If new edits arrive, the workbook stays marked as changed. **Tools > Recovery and Backups** separates unsaved work from the five most recent saved versions kept per document when backup rotation succeeds.

## Before opening an existing workbook

Keep a separate copy of the original. This version reads native workbooks from v0.3.0 and v0.4.0. Use **Save Workbook** for continued editing. Export a separate XLSX copy for exchange and check important formulas, totals and formatting in the receiving application.

XLSX preserves [supported validation, conditional formatting, tables and charts](COMPATIBILITY.md#xlsx-compatibility). Macros, external workbook links, pivot caches, images and some chart details do not round-trip. Custom validation formulas and range-backed lists are preserved without local evaluation. Cut and Paste moves cells within one sheet.

## Distribution status

The [Sprint 30 baseline packages](sprints/sprint-30.md#package-verification) were built for testing from `3b55d238`, before the latest edits. The Mac app has an ad hoc signature and lacks notarization. The unsigned Windows installer passed the hosted install, version and uninstall checks. Linux has source checks only.

Rebuild and verify both packages from the final release commit. Publication requires a verified Developer ID signature and a stapled notarization ticket on macOS. Check the signing status and checksums for the specific installer before use.

A disconnected Windows installation without an existing WebView2 runtime, the physical 4 GiB hardware target and native screen-reader behavior remain unverified. The [compatibility matrix](COMPATIBILITY_MATRIX.md) and [changelog](../CHANGELOG.md#v050) give the full test scope and change history.
