# Quality gate

Run the complete gate before merging to `main`:

```bash
./scripts/verify-local.sh
```

The script runs the following checks in order.

1. `cargo fmt --all -- --check`
2. `npm ci --prefix apps/desktop --silent`
3. `npm run check --prefix apps/desktop`
4. `npm run build --prefix apps/desktop`
5. `node scripts/check-resource-budgets.mjs` verifies asset budgets and offline WebView2 installer configuration.
6. `cargo clippy --workspace --all-targets --all-features -- -D warnings`
7. `cargo test --workspace`
8. `npm run test:unit --prefix apps/desktop`
9. `npm run test:e2e --prefix apps/desktop`

See [Sprint 30](sprints/sprint-30.md) for v0.5.0 candidate results and the [September audit](audits/2026-09-07-product-readiness.md) for the earlier baseline. The gate must remain free of Rust compiler and Clippy warnings and Svelte or TypeScript diagnostics. Check dependency advisories separately.

The XLSX compatibility test opens and re-saves a generated workbook with LibreOffice. CI installs LibreOffice and fails if `soffice` is unavailable. Local runs report a skip when LibreOffice is not installed.

The `recovery-platform-checks` CI matrix runs all desktop library tests on Ubuntu and Windows. This keeps the Unix and Windows recovery implementations compiled and executes the cleanup-retirement regression on both platforms.

## Starter workbook persistence

Run this release check from the repository root with Node.js available.

```bash
cargo test --locked -p sheets-desktop --test starter_workbooks -- --ignored
```

The [test](../apps/desktop/src-tauri/tests/starter_workbooks.rs) loads the actual desktop catalog with Node.js. For each of the four templates it inserts the cells into a new workbook, changes a numeric input, serializes the native document, reads it back and compares every cell and its formula type. It exercises the native file format in memory. The packaged app and system file dialogs need their own checks.

## Keyboard and screen reader check

Record the commit, package, OS, webview, screen reader and version, language and zoom. Use invented data in a new workbook. For each step record the expected and spoken result, the location of keyboard focus and any action that required a pointer. Mark steps you did not run as **Not checked**.

1. Start the packaged app with the screen reader running. Use Tab, Shift+Tab and Enter to start a blank workbook. Confirm visible focus and that the grid announces A1, its value and selection.
2. Type `12`, press Enter, return to A1 and press F2. Check that editing is announced. Change the value, undo and verify that the reader reports `12` again.
3. Use [Go To](USER_GUIDE.md) to reach `XFD1000000`, then navigate back with the arrow keys. Check the row and column announcements after scrolling. Enter an out-of-range address and verify that the error is announced and focus stays usable.
4. Save, create a new workbook and reopen the saved file using the [keyboard shortcuts](USER_GUIDE.md#start-a-workbook). Verify A1. Cancel a second file selection and check that focus returns to the app.
5. Edit a disposable workbook and close it without saving. Relaunch and defer the recovery. Use **Tools > Recovery and Backups** to inspect and restore that snapshot. Check that the restored workbook is unsaved and the original file is unchanged.
6. In **Tools > Locale Settings**, select Swedish or Spanish. Restart and check the grid labels. Repeat with zoom increased, high contrast and reduced motion enabled. Record any clipping, focus loss or unexpected fallback to English in the [translated controls](USER_GUIDE.md#language-and-accessibility).

## Desktop performance checks

Run the three opt-in workloads in an optimized build with one test thread. They use synthetic workbooks and a temporary backup directory. The regular test suite skips these timing runs.

```bash
cargo test --release --locked -p sheets-desktop --lib tests::workloads:: -- --ignored --nocapture --test-threads=1
```

- **Backup rotation** times seven writes to a small workbook with five existing versions. It repeats after adding backups from five unrelated 100,000-cell documents. Compare the median times. The primary file write is outside the measurement.
- **Single-cell edits** times 100 backend transactions after three warmups. Each transaction changes one input in a ten-column sheet. The test reports p50 and p95 for 1,000 rows with formulas and 10,000 rows with and without formulas. These times cover begin, batch edit including incremental result preparation, and commit. They exclude response serialization, transport and rendering.
- **Edit and refresh** compares a forced full sheet read with the incremental response in the same build. Both measurements include the transaction and JSON serialization. Each case uses three warmups and 20 measurements, including a 1,000-input batch with 1,000 formula dependents. Compare p50, p95 and response bytes. The test asserts the returned cell counts.

To time the rendered grid separately, start in the repository root with desktop dependencies and Playwright Chromium installed.

```bash
cd apps/desktop
SHEETS_EDIT_BENCH=1 SHEETS_EDIT_BENCH_SAMPLES=100 ./node_modules/.bin/playwright test tests/e2e/edit-performance.spec.ts --project=chromium --workers=1
```

Chromium measures from Enter in the formula bar until the dependent cell J1 changes in the DOM. It uses synthetic desktop responses for both modes. Keep these results separate from native timings. The regular suite checks refresh counts, cell values, progress cleanup, retry and undo without wall-clock performance thresholds.

Repeat on the same machine with other builds idle. Keep a separate `CARGO_TARGET_DIR` per checkout. Record the machine and both runs alongside the change. Use deterministic correctness tests in CI and the [product criteria](PRODUCT_CRITERIA.md) for user-facing performance targets.

## Public-release preflight

Before tagging, also run:

```bash
./scripts/verify-public-release.sh
npm audit --prefix apps/desktop --audit-level=high
cargo audit
```

On macOS, also build and verify the release bundle with `npm run tauri:build --prefix apps/desktop -- --bundles app`, then follow the signing and archive checks in [RELEASING.md](RELEASING.md). On Windows, build the NSIS package with `npm run tauri:build --prefix apps/desktop -- --bundles nsis` and perform the documented install/uninstall smoke. On Linux, `cargo build --release -p sheets-desktop` is a valid non-bundle compile check. It does not produce a supported package.

Confirm that:

- Versions match across Cargo, npm, Tauri, the changelog, and release notes.
- The privacy gate finds no local paths or obvious committed secrets.
- The native workbook can be saved and reopened.
- Representative XLSX import and export fixtures behave as documented.
- The built app reports the intended release version.
- Known distribution limits, including signing and platform coverage, are stated in the release notes.
- The release workflow validation passes with `./scripts/verify-release-workflow.sh`.
- The tagged workflow verifies the macOS archive and Windows installer before the publication job starts.
- The published checksums match both release packages.
- The macOS and Windows provenance files describe the signing state actually verified by the workflow.
- A partial signing-secret configuration, tag/version mismatch, lightweight tag, non-main release commit, package smoke failure, macOS notarization failure, ad hoc macOS artifact, or existing GitHub Release stops publication.

Any failed check or unresolved release-blocking review finding stops the release.
