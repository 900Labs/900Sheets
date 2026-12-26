# Quality gate

Run the complete gate before merging to `main`:

```bash
./scripts/verify-local.sh
```

It runs:

1. `cargo fmt --all -- --check`
2. `cargo clippy --workspace --all-targets --all-features -- -D warnings`
3. `cargo test --workspace`
4. `npm ci --prefix apps/desktop`
5. `npm run check --prefix apps/desktop`
6. `npm run build --prefix apps/desktop`
   - `node scripts/check-resource-budgets.mjs` verifies asset budgets and offline WebView2 installer configuration.
7. `npm run test:unit --prefix apps/desktop`
8. `npm run test:e2e --prefix apps/desktop`

The current verification record is in the [product audit](audits/2026-09-07-product-readiness.md). Test counts change as regressions are added. The gate must remain free of Rust compiler/clippy warnings and Svelte or TypeScript diagnostics. Dependency advisory warnings are tracked separately from compiler warnings; the audit records any inherited advisory debt.

The XLSX compatibility test opens and re-saves a generated workbook with LibreOffice. CI installs LibreOffice and fails if `soffice` is unavailable. Local runs report a skip when LibreOffice is not installed.

The `recovery-platform-checks` CI matrix runs all desktop library tests on Ubuntu and Windows. This keeps the Unix and Windows recovery implementations compiled and executes the cleanup-retirement regression on both platforms.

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
