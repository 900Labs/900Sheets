# Sprint 30 | Prepare v0.5.0

## Goal

Check the upcoming desktop version against the [release process](../RELEASING.md) and [product criteria](../PRODUCT_CRITERIA.md). Keep package evidence tied to a specific commit.

## Delivered

- [x] Align the [candidate notes](../RELEASE_NOTES.md), README, changelog, roadmap and Excel compatibility guide.
- [x] Exercise editing the last supported cell at 100% and 150% zoom. Confirm one commit and the same value after navigating away and back.
- [x] Make the first-run guidance available from the Templates panel. Explain native Save, XLSX copies and how to find recoveries.
- [x] Add an [opt-in native format check](../QUALITY_GATE.md#starter-workbook-persistence) for all four starter workbooks and a [keyboard and screen reader checklist](../QUALITY_GATE.md#keyboard-and-screen-reader-check).

## Corrections

The grid could render the last cell outside the viewport. When typing began, scrolling could remove the active editor. Go To now accounts for the area available below frozen rows and keeps full-height rendered rows aligned with the compressed scrollbar. Pointer selection also keeps a partly visible cell stationary between clicks. All three targeted tests passed in Chromium and WebKit using simulated desktop commands.

The previous manual XLSX guide described tables and charts as entirely deferred. The revised guide distinguishes the [supported subset](../XLSX_COMPATIBILITY_CHECK.md#excel-tables-and-charts) from the objects that the budget fixture checks.

## Package verification

The [manual build](https://github.com/900Labs/900Sheets/actions/runs/52793593562) used [3b55d238](https://github.com/900Labs/900Sheets/commit/3b55d2384ad2cac693806698e97fc4b5ff2ad465) on main with publication disabled. This baseline predates the Sprint 30 changes. Repeat the build on the reviewed release commit before tagging.

The [successful retry](https://github.com/900Labs/900Sheets/actions/runs/52793593562/attempts/2) completed the Mac build after the first attempt ran out of hosted runner capacity. Both downloaded packages matched their recorded SHA-256 hashes. The publication job was skipped.

| Baseline artifact | Bytes | SHA-256 |
| --- | ---: | --- |
| `900Sheets-v0.5.0-macos.zip` | 3,914,583 | `0eac1288d9d2fab460243d2fd83503c189bacb78849dfa15c5fb55c50709e3c9` |
| `900Sheets-v0.5.0-windows-x64-setup.exe` | 301,819,153 | `2195c2c5bbdce780c7068c38e19e1c42df857fbaaf0af5764226966f17b801f5` |

The extracted Mac application reported version 0.5.0 and passed strict ad hoc signature verification. Publication requires Developer ID signing, accepted notarization, stapling and verification. The unsigned Windows installer passed the hosted silent install, version check and uninstall.

The original Windows checksum file used CRLF. On macOS, `shasum` interpreted the carriage return as part of the filename. The [verification procedure](../RELEASING.md) handles older manifests. The updated workflow writes a single LF and passes the local workflow check. Confirm the new manifest on the next hosted run.

## Verification and remaining work

The development Mac stored all 50,000 sparse and 250,000 dense cells in the [core workload](../../scripts/benchmark-workbooks.sh). This measures core storage separately from rendering and physical reference hardware.

The opt-in native workloads passed for backups, single edits and batch refresh. The four opt-in Chromium workloads ran 100 samples each. For 10,000 rows and ten columns the incremental edit measured 0.6 ms at p95 versus 87.6 ms for a full snapshot in the simulated desktop environment. These timings exclude native transport. See the [performance procedure](../QUALITY_GATE.md#desktop-performance-checks).

The local development build passed formatting, static checks, the production build, asset budgets, Rust tests including LibreOffice, frontend unit tests and Chromium interactions. All four starter workbooks passed the additional native persistence check. The [Excel-saved budget](../XLSX_COMPATIBILITY_CHECK.md#excel-saved-regression-fixture) passed the edit, export and reimport check.

A separate local Mac build with an isolated application identifier passed a manual exercise using a school budget. Save, reopen, edit, cancel a replacement, save again and restore a backup all worked. After closing and relaunching, a deferred recovery remained available in the recovery manager. The original workbook retained the latest saved edit. This exercise preceded the final pointer adjustment.

## Milestone review

- [Onboarding #6](https://github.com/900Labs/900Sheets/issues/6) closed after first-run and native template checks.
- Recheck [navigation #2](https://github.com/900Labs/900Sheets/issues/2), [recovery #4](https://github.com/900Labs/900Sheets/issues/4) and [XLSX #7](https://github.com/900Labs/900Sheets/issues/7) against the integrated commit before closing them.
- [Distribution #3](https://github.com/900Labs/900Sheets/issues/3) still needs clean-machine checks and release signing. [Accessibility #5](https://github.com/900Labs/900Sheets/issues/5) still needs the [native screen reader exercise](../QUALITY_GATE.md#keyboard-and-screen-reader-check). A clean offline Windows installation without WebView2 and performance on physical 4 GiB hardware remain unverified.
