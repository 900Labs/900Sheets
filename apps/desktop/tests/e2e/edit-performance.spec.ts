import { expect, test, type Page } from '@playwright/test'

// Synthetic IPC isolates frontend work; it does not measure Rust, disk or real IPC.
const samples = Math.max(1, Math.min(1000, Math.floor(Number(process.env.SHEETS_EDIT_BENCH_SAMPLES) || 15)))
type Mode = 'incremental' | 'snapshot'

async function installMock(page: Page, rows: number, mode: Mode) {
  await page.addInitScript(({ rows, mode }) => {
    localStorage.setItem('900sheets.first-run.v1', 'complete')
    localStorage.setItem('900sheets.autosave-delay', '60000')
    const values = new Map<string, string>()
    for (let row = 0; row < rows; row++) for (let col = 0; col < 10; col++)
      values.set(`${row}:${col}`, col === 9 ? `=A${row + 1}+B${row + 1}` : String(col < 2 ? row + col + 1 : col))
    const cell = (row: number, col: number) => {
      const value = values.get(`${row}:${col}`) ?? ''
      const numeric = col === 9 && value.startsWith('=')
        ? Number(values.get(`${row}:0`) ?? 0) + Number(values.get(`${row}:1`) ?? 0)
        : value && Number.isFinite(Number(value)) ? Number(value) : null
      return { row, col, value, display: numeric === null ? value : String(numeric), numeric_value: numeric,
        cell_type: !value ? 'empty' : value.startsWith('=') ? 'formula' : numeric === null ? 'text' : 'number', format: null }
    }
    const calls: Record<string, number> = {}
    ;(window as any).__BENCH_CALLS__ = calls
    const callbacks = new Map<number, (data: unknown) => unknown>()
    let nextCallback = 1
    ;(window as any).__TAURI_INTERNALS__ = {
      metadata: { currentWindow: { label: 'main' }, currentWebview: { label: 'main' } }, callbacks,
      transformCallback: (callback?: (data: unknown) => unknown, once = false) => {
        const id = nextCallback++
        callbacks.set(id, (data) => { if (once) callbacks.delete(id); return callback?.(data) })
        return id
      },
      unregisterCallback: (id: number) => callbacks.delete(id),
      runCallback: (id: number, data: unknown) => callbacks.get(id)?.(data),
      invoke: async (cmd: string, args: Record<string, any> = {}) => {
        calls[cmd] = (calls[cmd] ?? 0) + 1
        switch (cmd) {
          case 'plugin:event|listen': return 1
          case 'plugin:event|unlisten': return null
          case 'list_recovery_snapshots': return []
          case 'new_workbook': return [{ id: 0, stable_id: '1', name: 'Sheet1' }]
          case 'discard_recovery_snapshot': case 'set_active_sheet': case 'write_recovery_snapshot': return null
          case 'get_cell_comment': return null
          case 'list_comments': case 'find_conditional_format_matches': return []
          case 'begin_workbook_transaction': return { can_undo: false, can_redo: false }
          case 'commit_workbook_transaction': return { can_undo: true, can_redo: false }
          case 'get_sheet_data': return Array.from(values.keys(), (key) => {
            const [row, col] = key.split(':').map(Number); return cell(row, col)
          })
          case 'batch_set_cells': {
            const changed = new Set<string>()
            for (const change of args.changes as Array<{ row: number; col: number; value: string }>) {
              const key = `${change.row}:${change.col}`
              if (change.value) values.set(key, change.value); else values.delete(key)
              changed.add(key)
              if (change.col < 2) changed.add(`${change.row}:9`)
            }
            if (mode === 'snapshot') return null
            return Array.from(changed, (key) => { const [row, col] = key.split(':').map(Number); return cell(row, col) })
          }
          default: throw new Error(`Unexpected benchmark IPC: ${cmd}`)
        }
      },
    }
  }, { rows, mode })
}

function percentile(values: number[], fraction: number) {
  const sorted = [...values].sort((a, b) => a - b)
  return Number(sorted[Math.ceil(sorted.length * fraction) - 1].toFixed(2))
}

// Start at the real Enter event and stop when the dependent J1 renders.
async function armMeasurement(page: Page, expected: string) {
  await page.evaluate((expected) => {
    const state = window as any
    state.__BENCH_RESULT__ = new Promise<number>((resolve, reject) => {
      let start = 0
      const timer = setTimeout(() => { observer.disconnect(); reject(new Error(`J1 did not become ${expected}`)) }, 30000)
      const observer = new MutationObserver(() => {
        const target = document.querySelector('button.cell[aria-label^="J1,"]')
        if (start && target?.textContent?.trim() === expected) {
          clearTimeout(timer); observer.disconnect(); resolve(performance.now() - start)
        }
      })
      observer.observe(document.body, { childList: true, subtree: true, characterData: true })
      document.addEventListener('keydown', (event) => { if (event.key === 'Enter') start = event.timeStamp }, { once: true, capture: true })
    })
  }, expected)
}

test.describe('opt-in rendered edit benchmark', () => {
  test.skip(process.env.SHEETS_EDIT_BENCH !== '1', 'Set SHEETS_EDIT_BENCH=1 to run the performance workload')
  for (const rows of [1000, 10000]) for (const mode of ['incremental', 'snapshot'] as const) {
    test(`${rows} x 10, ${mode}`, async ({ page }) => {
      test.setTimeout(300_000)
      await page.setViewportSize({ width: 1800, height: 900 })
      await installMock(page, rows, mode)
      await page.goto('/')
      const dependent = page.locator('button.cell[aria-label^="J1,"]')
      await expect(dependent).toHaveText('3')
      const formula = page.getByRole('textbox', { name: 'Formula bar', exact: true })
      const timings: number[] = []
      for (let i = 0; i <= samples; i++) {
        const value = 100 + i
        await formula.fill(String(value))
        await armMeasurement(page, String(value + 2))
        await formula.press('Enter')
        const elapsed = await page.evaluate(() => (window as any).__BENCH_RESULT__ as Promise<number>)
        await expect(dependent).toHaveText(String(value + 2))
        if (i) timings.push(elapsed) // warm up once
      }
      const calls = await page.evaluate(() => (window as any).__BENCH_CALLS__ as Record<string, number>)
      expect(calls.batch_set_cells).toBe(samples + 1)
      expect(calls.get_sheet_data).toBe(mode === 'incremental' ? 1 : samples + 2)
      console.log(JSON.stringify({ rows, columns: 10, mode, samples: timings.length,
        unit: 'ms', p50: percentile(timings, 0.5), p95: percentile(timings, 0.95), calls }))
    })
  }
})
