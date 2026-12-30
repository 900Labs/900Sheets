# Roadmap

The roadmap is ordered by user risk and community value. It does not assign dates or promise delivery.

## Upcoming v0.5.0

The latest public release is v0.4.0. Version 0.5.0 has not been published. The candidate on main includes the following changes.

- The v0.4.0 workbook-safety foundation: cross-sheet formulas, stable sheet identities, bounded atomic undo and redo, and serialized crash recovery
- A virtualized editor covering the engine bounds of 1,000,000 rows and 16,384 columns
- Bounded cell and range navigation through **Go To**
- [Sorting by calculated values](USER_GUIDE.md#sort-rows) with column selection, optional headers and formula checks
- [Duplicate removal with a preview](USER_GUIDE.md#remove-duplicate-rows) and [numeric filters](USER_GUIDE.md#filter-rows) for formatted values and formula results
- [Editing filtered selections](USER_GUIDE.md#edit-visible-rows) with visible-row totals, copying, pasting and formatting
- [Find and Replace](USER_GUIDE.md#find-and-replace) with navigation, a single replacement, scope controls and a preview before Replace All
- [Data Validation](USER_GUIDE.md#data-validation) with editable rules, required values, list dropdowns and links to cells that need attention
- Export preflight for XLSX, CSV, JSON, and PDF
- A post-startup **Recovery and Backups** panel and configurable recovery timing
- Private five-version native backup rotation, managed separately from crash recovery
- XLSX import and export for the supported validation and conditional-formatting subset
- Four starter templates with invented data and a local first-run guide
- Persisted English, Swedish, and Spanish grid-navigation and accessibility labels
- Keyboard-focus and screen-reader improvements for the virtualized grid and dialogs
- A release workflow that can produce macOS and Windows artifacts, verify provenance, and publish only after the macOS app is Developer ID signed, notarized, stapled, and reverified

The exact release boundary is documented in [COMPATIBILITY.md](COMPATIBILITY.md), with test evidence in [COMPATIBILITY_MATRIX.md](COMPATIBILITY_MATRIX.md).

## v0.5.0 release readiness

See [Sprint 30](sprints/sprint-30.md) for the candidate build and outstanding checks. The [release guide](RELEASING.md) requires a reviewed merge commit, a matching annotated tag, verified packages and a Developer ID signed, notarized and stapled macOS app before publication.

The synthetic XLSX open, edit, save and reopen check passed in Excel for Mac 16.115 on macOS 27.2. The [Sprint 18 record](sprints/sprint-18.md#excel-for-mac-round-trip) describes the observed results. Later Data Validation cases have not been manually verified in Excel. The [compatibility matrix](COMPATIBILITY_MATRIX.md) identifies automated coverage.

## Product readiness priorities

The [competitor comparison](COMPETITOR_RESEARCH.md) and [acceptance criteria](PRODUCT_CRITERIA.md) define the next work by user impact:

1. Preserve work and calculation correctness: recovery, atomic clipboard actions, supported structural edits and bounded formula evaluation.
2. Make existing tools usable: visible workbook/save state, selection-aware formatting, practical menus and small-screen access without runtime dependencies.
3. Prove the mission: packaged offline installation/use, physical 4 GiB older-computer measurements, and a declared Linux package/CPU baseline.
4. Extend [same-sheet moves](USER_GUIDE.md#move-cells-with-cut-and-paste) to moves between sheets, preserve feature metadata during row and column edits, and add cancellation for long operations.
5. Expand compatibility and accessibility using exact fixtures and observed target applications. Complete localization and native screen-reader checks remain explicit work.

## Next priorities

### Compatibility depth

- Build a repeatable, publishable Microsoft Excel desktop verification procedure using invented data.
- Add Excel tables, native chart objects, and pivot metadata in separate, bounded increments. (Tables and native charts are preserved through XLSX round trips; pivot metadata is the remaining increment.)
- Expand formula and feature fixtures across multiple LibreOffice and Excel versions.
- Define explicit preservation or rejection behavior for images, shapes, embedded objects, and external links.

### Distribution confidence

- Complete clean-machine install, upgrade, launch, and uninstall checks for each published macOS and Windows artifact.
- Add packaged GUI smoke coverage where hosted runners are reliable.
- Define supported Linux distributions and create packages for that set.
- Publish platform signing policy and certificate-rotation procedures.

### Large-workbook workflows

- Add name-box history, named-range navigation, and recently visited locations.
- Profile and tune large copy, paste, sort, filter, formula refresh, and export operations.
- Add cancellation and progress reporting for operations that can take noticeable time.
- Expand benchmark baselines across supported operating systems.

### Accessibility and language

- Complete translation coverage beyond grid navigation and core accessibility labels.
- Add more screen-reader regression coverage and manual verification notes.
- Test high contrast, reduced motion, zoom, and platform-specific keyboard conventions.
- Invite reviewed community translations with a documented acceptance process.

### Community use

- Add more task-based examples and release screenshots.
- Expand the starter-template catalog through reviewed, contributor-sized changes.
- Improve template formatting and accessible instructions without adding real personal or financial data.
- Use the community milestone and issue plan to keep contributions small, testable, and nonduplicative.

## Historical records

The sprint files in `docs/sprints/` describe earlier implementation phases. They are historical notes, not the current release contract.
