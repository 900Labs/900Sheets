import { expect, type Page, test } from '@playwright/test'

interface MockOptions {
  initialNativeMetadata?: Record<string, unknown>
  recoveries?: Array<{ id: string; modified_millis: number }>
  discardFailures?: number
  discardFailuresAfter?: number
  populatedCellCount?: number
  gateNativeSave?: boolean
  nativeOpenDelayMs?: number
  dialogOpenResult?: string | null
  sheetDataById?: Record<string, Record<string, string>>
  sheetDataDelayMsById?: Record<string, number>
  setActiveSheetDelayMs?: number
  recoveryWriteDelayMs?: number
  recoveryRestoreFails?: boolean
  showFirstRun?: boolean
  cellEvaluations?: Record<string, { numeric_value: number | null; display: string; cell_type?: string }>
  initialCells?: Record<string, string>
  incrementalBatch?: boolean
  batchDelayMs?: number
  batchFailures?: number
  gateFirstBatch?: boolean
  gateEveryBatch?: boolean
  moveRewrites?: Array<{ row: number; col: number; value: string }>
  moveError?: string
}

async function installTauriMock(page: Page, options: MockOptions = {}) {
  await page.addInitScript((options: MockOptions) => {
    if (!options.showFirstRun) localStorage.setItem('900sheets.first-run.v1', 'complete')
    type CellRecord = { value: string; display: string }
    type TauriWindow = Window & {
      __TAURI_INTERNALS__?: {
        metadata?: {
          currentWindow: { label: string }
          currentWebview: { label: string }
        }
        invoke?: (cmd: string, args?: Record<string, unknown>) => Promise<unknown>
        transformCallback?: (callback?: (data: unknown) => unknown, once?: boolean) => number
        unregisterCallback?: (id: number) => void
        runCallback?: (id: number, data: unknown) => unknown
        callbacks?: Map<number, (data: unknown) => unknown>
      }
    }

    const cells = new Map<string, CellRecord>()
    const sheetCells = new Map<string, Map<string, CellRecord>>()
    for (const [sheetId, values] of Object.entries(options.sheetDataById ?? {})) {
      sheetCells.set(sheetId, new Map(Object.entries(values).map(([key, value]) => [key, { value, display: value }])))
    }
    const formats = new Map<string, Record<string, unknown>>()
    const comments = new Map<string, { row: number; col: number; text: string; author: string }>()
    const callbacks = new Map<number, (data: unknown) => unknown>()
    const initialSheets = [
      { id: 0, stable_id: '1', name: 'Sheet1' },
      { id: 1, stable_id: '2', name: 'Sheet2' },
    ]
    for (let index = 0; index < (options.populatedCellCount ?? 0); index++) {
      cells.set(`${Math.floor(index / 100)}:${index % 100}`, { value: String(index), display: String(index) })
    }
    for (const [key, value] of Object.entries(options.initialCells ?? {})) {
      cells.set(key, { value, display: value })
    }
    const moveCalls: Array<Record<string, unknown>> = []
    ;(window as Window & { __MOVE_CALLS__?: typeof moveCalls }).__MOVE_CALLS__ = moveCalls
    const calls: Record<string, number> = {}
    ;(window as Window & { __COMMAND_COUNTS__?: typeof calls }).__COMMAND_COUNTS__ = calls
    const sheets = structuredClone(initialSheets)
    comments.set('0:0:1', { row: 0, col: 1, text: 'existing B1 comment', author: 'tester' })
    let callbackId = 1
    type MockSnapshot = {
      cells: Array<[string, CellRecord]>
      formats: Array<[string, Record<string, unknown>]>
      comments: Array<[string, { row: number; col: number; text: string; author: string }]>
      sheets: Array<{ id: number; stable_id: string; name: string }>
      metadata: Record<string, unknown>
    }
    let pending: MockSnapshot | null = null
    let savedNative: MockSnapshot | null = null
    let discardFailures = options.discardFailures ?? 0
    let batchFailures = options.batchFailures ?? 0
    let firstBatch = true
    const recoveryEvents = {
      discardAttempts: [] as string[],
      restored: [] as string[],
      writes: [] as Array<Record<string, unknown>>,
      nativeSaves: [] as Array<Record<string, unknown>>,
      destroyed: 0,
      charts: [] as Array<Record<string, unknown>>,
    }
    ;(window as Window & { __RECOVERY_TEST__?: typeof recoveryEvents }).__RECOVERY_TEST__ = recoveryEvents
    let closeCallbackId: number | null = null
    ;(window as Window & { __TRIGGER_CLOSE__?: () => void }).__TRIGGER_CLOSE__ = () => {
      if (closeCallbackId !== null) callbacks.get(closeCallbackId)?.({ id: 1, event: 'tauri://close-requested', payload: null })
    }
    const undoStack: Array<{ before: MockSnapshot; after: MockSnapshot }> = []
    const redoStack: Array<{ before: MockSnapshot; after: MockSnapshot }> = []
    const cloneJson = <T>(value: T): T => JSON.parse(JSON.stringify(value)) as T
    const snapshot = (metadata: Record<string, unknown> = {}): MockSnapshot => ({
      cells: cloneJson(Array.from(cells.entries())),
      formats: cloneJson(Array.from(formats.entries())),
      comments: cloneJson(Array.from(comments.entries())),
      sheets: cloneJson(sheets),
      metadata: cloneJson(metadata),
    })
    const restore = (value: MockSnapshot) => {
      cells.clear()
      for (const [key, cell] of value.cells) cells.set(key, cloneJson(cell))
      formats.clear()
      for (const [key, format] of value.formats) formats.set(key, cloneJson(format))
      comments.clear()
      for (const [key, comment] of value.comments) comments.set(key, cloneJson(comment))
      sheets.splice(0, sheets.length, ...cloneJson(value.sheets))
    }

    if (options.initialNativeMetadata) savedNative = snapshot(options.initialNativeMetadata)

    const keyFor = (row: unknown, col: unknown) => `${Number(row)}:${Number(col)}`
    const commentKeyFor = (sheetId: unknown, row: unknown, col: unknown) => `${Number(sheetId)}:${Number(row)}:${Number(col)}`

    const tauriWindow = window as TauriWindow
    tauriWindow.__TAURI_INTERNALS__ = {
      ...(tauriWindow.__TAURI_INTERNALS__ ?? {}),
      metadata: {
        currentWindow: { label: 'main' },
        currentWebview: { label: 'main' },
      },
      callbacks,
      transformCallback: (callback?: (data: unknown) => unknown, once = false) => {
        const id = callbackId++
        callbacks.set(id, (data: unknown) => {
          if (once) callbacks.delete(id)
          return callback?.(data)
        })
        return id
      },
      unregisterCallback: (id: number) => {
        callbacks.delete(id)
      },
      runCallback: (id: number, data: unknown) => callbacks.get(id)?.(data),
      invoke: async (cmd: string, args: Record<string, unknown> = {}) => {
        calls[cmd] = (calls[cmd] ?? 0) + 1
        switch (cmd) {
          case 'plugin:dialog|open':
            return options.dialogOpenResult === undefined ? '/tmp/mock-workbook.900sheets' : options.dialogOpenResult
          case 'plugin:dialog|save':
            return '/tmp/mock-workbook.900sheets'
          case 'plugin:event|listen':
            if (args.event === 'tauri://close-requested') closeCallbackId = Number(args.handler)
            return 1
          case 'plugin:event|unlisten':
            return null
          case 'list_recovery_snapshots':
            return cloneJson(options.recoveries ?? [])
          case 'list_native_backups':
            return []
          case 'get_export_preflight':
            return {
              format: String(args.format ?? '').toUpperCase(),
              estimated_dense_cells: 0,
              populated_cells: cells.size,
              max_row: null,
              max_col: null,
              limit: null,
              blocked: false,
              message: 'Export is within the configured safety limit.',
            }
          case 'write_recovery_snapshot':
            if ((options.recoveryWriteDelayMs ?? 0) > 0) {
              await new Promise((resolve) => setTimeout(resolve, options.recoveryWriteDelayMs))
            }
            recoveryEvents.writes.push(cloneJson((args.metadata as Record<string, unknown>) ?? {}))
            return null
          case 'plugin:window|destroy':
            recoveryEvents.destroyed += 1
            return null
          case 'discard_recovery_snapshot':
            recoveryEvents.discardAttempts.push(String(args.recoveryId))
            if (
              recoveryEvents.discardAttempts.length > (options.discardFailuresAfter ?? 0)
              && discardFailures > 0
            ) {
              discardFailures -= 1
              throw new Error('injected recovery cleanup failure')
            }
            return null
          case 'restore_recovery_snapshot':
            recoveryEvents.restored.push(String(args.recoveryId))
            if (options.recoveryRestoreFails) throw new Error('injected recovery restore failure')
            return {
              sheets: cloneJson(sheets),
              metadata: { sheet_states: {} },
            }
          case 'begin_workbook_transaction':
            pending = snapshot((args.metadata as Record<string, unknown>) ?? {})
            return { can_undo: undoStack.length > 0, can_redo: redoStack.length > 0 }
          case 'commit_workbook_transaction': {
            if (!pending) throw new Error('No transaction is active')
            const after = snapshot((args.metadata as Record<string, unknown>) ?? {})
            if (JSON.stringify(pending) !== JSON.stringify(after)) {
              undoStack.push({ before: pending, after })
              redoStack.length = 0
            }
            pending = null
            return { can_undo: undoStack.length > 0, can_redo: redoStack.length > 0 }
          }
          case 'abort_workbook_transaction':
            if (pending) restore(pending)
            pending = null
            return { can_undo: undoStack.length > 0, can_redo: redoStack.length > 0 }
          case 'undo_workbook_transaction': {
            const transaction = undoStack.pop()
            if (!transaction) throw new Error('Nothing to undo')
            restore(transaction.before)
            redoStack.push(transaction)
            return {
              sheets: cloneJson(sheets),
              metadata: cloneJson(transaction.before.metadata),
              can_undo: undoStack.length > 0,
              can_redo: true,
            }
          }
          case 'redo_workbook_transaction': {
            const transaction = redoStack.pop()
            if (!transaction) throw new Error('Nothing to redo')
            restore(transaction.after)
            undoStack.push(transaction)
            return {
              sheets: cloneJson(sheets),
              metadata: cloneJson(transaction.after.metadata),
              can_undo: true,
              can_redo: redoStack.length > 0,
            }
          }
          case 'new_workbook':
            cells.clear()
            for (let index = 0; index < (options.populatedCellCount ?? 0); index++) {
              cells.set(`${Math.floor(index / 100)}:${index % 100}`, { value: String(index), display: String(index) })
            }
            for (const [key, value] of Object.entries(options.initialCells ?? {})) {
              cells.set(key, { value, display: value })
            }
            formats.clear()
            sheets.splice(0, sheets.length, ...cloneJson(initialSheets))
            undoStack.length = 0
            redoStack.length = 0
            return sheets
          case 'set_active_sheet':
            if ((options.setActiveSheetDelayMs ?? 0) > 0) {
              await new Promise((resolve) => setTimeout(resolve, options.setActiveSheetDelayMs))
            }
            return null
          case 'rename_sheet': {
            const sheet = sheets[Number(args.sheetId)]
            const name = String(args.name)
            // Model the backend rewrite for the simple unquoted references used in these tests.
            for (const source of [cells, ...sheetCells.values()]) {
              for (const cell of source.values()) {
                if (cell.value.startsWith('=')) {
                  cell.value = cell.value.replaceAll(`${sheet.name}!`, `${name}!`)
                  cell.display = cell.value
                }
              }
            }
            sheet.name = name
            return cloneJson(sheets)
          }
          case 'add_generated_sheet': {
            const nextId = sheets.length
            const usedNames = new Set(sheets.map((sheet) => sheet.name.toLowerCase()))
            let suffix = sheets.length + 1
            while (usedNames.has(`sheet${suffix}`)) suffix++
            sheets.push({ id: nextId, stable_id: String(nextId + 1), name: `Sheet${suffix}` })
            return sheets
          }
          case 'delete_sheet': {
            const index = Number(args.sheetId)
            if (sheets.length <= 1 || index < 0 || index >= sheets.length) {
              throw new Error('Cannot delete sheet')
            }
            sheets.splice(index, 1)
            sheets.forEach((sheet, sheetIndex) => { sheet.id = sheetIndex })
            return cloneJson(sheets)
          }
          case 'export_native_file':
            {
              const captured = snapshot((args.metadata as Record<string, unknown>) ?? {})
              if (options.gateNativeSave) {
                await new Promise<void>((resolve) => {
                  ;(window as Window & { __FINISH_SAVE__?: () => void }).__FINISH_SAVE__ = resolve
                })
              }
              savedNative = captured
              recoveryEvents.nativeSaves.push(cloneJson(savedNative.metadata))
              return { backup: { id: 'backup-1' } }
            }
          case 'import_native_file':
            if (!savedNative) throw new Error('No saved native workbook')
            if ((options.nativeOpenDelayMs ?? 0) > 0) {
              await new Promise((resolve) => setTimeout(resolve, options.nativeOpenDelayMs))
            }
            restore(savedNative)
            undoStack.length = 0
            redoStack.length = 0
            return {
              sheets: cloneJson(sheets),
              metadata: cloneJson(savedNative.metadata),
            }
          case 'validate_range_cmd':
            return []
          case 'get_pivot_columns':
            return [{ col: 0, name: 'Month' }, { col: 1, name: 'Sales' }]
          case 'create_chart':
            recoveryEvents.charts.push(cloneJson(args))
            return { svg: '<svg xmlns="http://www.w3.org/2000/svg"><text>Chart preview</text></svg>' }
          case 'get_sheet_data': {
            const sheetId = String(args.sheetId ?? 0)
            const delay = options.sheetDataDelayMsById?.[sheetId] ?? 0
            if (delay > 0) await new Promise((resolve) => setTimeout(resolve, delay))
            const source = new Map(sheetCells.get(sheetId) ?? cells)
            for (const key of formats.keys()) {
              if (!source.has(key)) source.set(key, { value: '', display: '' })
            }
            return Array.from(source.entries()).map(([key, cell]) => {
              const [row, col] = key.split(':').map(Number)
              return {
                row,
                col,
                value: cell.value,
                display: cell.value === '=A1*2' ? String(Number(source.get('0:0')?.value ?? 0) * 2) : cell.display,
                cell_type: cell.value.startsWith('=') ? 'formula' : 'text',
                format: formats.get(key) ?? null,
                ...(options.cellEvaluations?.[key] ?? {}),
              }
            })
          }
          case 'set_cell': {
            const value = String(args.value ?? '')
            const source = sheetCells.get(String(args.sheetId ?? 0)) ?? cells
            source.set(keyFor(args.row, args.col), { value, display: value })
            return null
          }
          case 'move_cells': {
            moveCalls.push(cloneJson(args))
            if (args.sourceStableSheetId !== sheets[Number(args.sheetId)]?.stable_id) {
              throw new Error('The cut source sheet has changed')
            }
            const sheet = sheetCells.get(String(args.sheetId ?? 0)) ?? cells
            const source = args.source as Array<{ row: number; col: number; value: string }>
            if (source.some((cell) => (sheet.get(keyFor(cell.row, cell.col))?.value ?? '') !== cell.value)) {
              throw new Error('The cut source changed; source cells have been kept')
            }
            if (options.moveError) throw new Error(options.moveError)
            const { row: minRow, col: minCol } = source[0]
            for (const cell of source) sheet.delete(keyFor(cell.row, cell.col))
            for (const cell of source) {
              const key = keyFor(Number(args.destinationRow) + cell.row - minRow, Number(args.destinationCol) + cell.col - minCol)
              if (cell.value) sheet.set(key, { value: cell.value, display: cell.value })
              else sheet.delete(key)
            }
            // These are explicit native results for individual tests, not a formula engine.
            for (const rewrite of options.moveRewrites ?? []) {
              sheet.set(keyFor(rewrite.row, rewrite.col), { value: rewrite.value, display: rewrite.value })
            }
            return null
          }
          case 'batch_set_cells': {
            if (args.sheetStableId !== sheets[Number(args.sheetId)]?.stable_id) {
              throw new Error('The edit destination sheet has changed.')
            }
            if (options.gateEveryBatch || (firstBatch && options.gateFirstBatch)) {
              firstBatch = false
              await new Promise<void>((resolve) => {
                ;(window as Window & { __RELEASE_BATCH__?: () => void }).__RELEASE_BATCH__ = () => {
                  delete (window as Window & { __RELEASE_BATCH__?: () => void }).__RELEASE_BATCH__
                  resolve()
                }
              })
            }
            if ((options.batchDelayMs ?? 0) > 0) {
              await new Promise((resolve) => setTimeout(resolve, options.batchDelayMs))
            }
            if (batchFailures > 0) {
              batchFailures--
              throw new Error('injected batch failure')
            }
            const sheet = sheetCells.get(String(args.sheetId ?? 0)) ?? cells
            const changes = (args.changes as Array<{ row: number; col: number; value: string }>) ?? []
            for (const change of changes) {
              const key = keyFor(change.row, change.col)
              if (change.value) sheet.set(key, { value: change.value, display: change.value })
              else sheet.delete(key)
            }
            if (cmd === 'batch_set_cells' && options.incrementalBatch) {
              const keys = new Set(changes.map((change) => keyFor(change.row, change.col)))
              if (keys.has('0:0') && sheet.get('0:1')?.value === '=A1*2') keys.add('0:1')
              return Array.from(keys, (key) => {
                const [row, col] = key.split(':').map(Number)
                const value = sheet.get(key)?.value ?? ''
                return {
                  row, col, value,
                  display: value === '=A1*2' ? String(Number(sheet.get('0:0')?.value ?? 0) * 2) : value,
                  numeric_value: value === '=A1*2' ? Number(sheet.get('0:0')?.value ?? 0) * 2 : (value && Number.isFinite(Number(value)) ? Number(value) : null),
                  cell_type: !value ? 'empty' : value.startsWith('=') ? 'formula' : Number.isFinite(Number(value)) ? 'number' : 'text',
                  format: formats.get(key) ?? null,
                }
              })
            }
            return null
          }
          case 'clear_cell':
            cells.delete(keyFor(args.row, args.col))
            formats.delete(keyFor(args.row, args.col))
            return null
          case 'get_cell_format':
            return formats.get(keyFor(args.row, args.col)) ?? null
          case 'set_cell_format':
            formats.set(keyFor(args.row, args.col), (args.format as Record<string, unknown>) ?? {})
            return null
          case 'batch_set_formats': {
            const changes = (args.changes as Array<{ row: number; col: number; format: Record<string, unknown> }>) ?? []
            for (const change of changes) {
              formats.set(keyFor(change.row, change.col), change.format)
            }
            return null
          }
          case 'get_cell_comment':
            return comments.get(commentKeyFor(args.sheetId, args.row, args.col)) ?? null
          case 'find_conditional_format_matches':
            return []
          case 'list_comments':
            return Array.from(comments.entries())
              .filter(([key]) => key.startsWith(`${Number(args.sheetId)}:`))
              .map(([, comment]) => comment)
          case 'add_cell_comment':
            comments.set(commentKeyFor(args.sheetId, args.row, args.col), {
              row: Number(args.row),
              col: Number(args.col),
              text: String(args.text ?? ''),
              author: String(args.author ?? ''),
            })
            return null
          case 'remove_cell_comment':
            return comments.delete(commentKeyFor(args.sheetId, args.row, args.col))
          case 'edit_sheet_structure': {
            const sheetId = Number(args.sheetId ?? 0)
            const hasComments = Array.from(comments.keys()).some((key) => key.startsWith(`${sheetId}:`))
            if (hasComments) {
              throw new Error('This sheet has comments that row and column edits cannot preserve yet. Remove them first, or work in a separate sheet.')
            }
            return null
          }
          default:
            throw new Error(`Unrecognized Tauri command in test mock: ${cmd}`)
        }
      },
    }
  }, options)
}

async function openWorkbook(page: Page) {
  await installTauriMock(page)
  await page.goto('/')
  await expect(page.locator('button.cell[aria-label^="A1,"]')).toBeVisible()
}

function cell(page: Page, label: string) {
  return page.locator(`button.cell[aria-label^="${label},"]`)
}

async function enterCellText(page: Page, label: string, value: string) {
  const target = cell(page, label)
  await target.click()
  await target.press(value[0])

  const editor = page.locator('input.cell-input')
  await expect(editor).toHaveValue(value[0])

  for (const char of value.slice(1)) {
    await editor.press(char)
  }

  await expect(editor).toHaveValue(value)
  await editor.press('Enter')
  await expect(target).toHaveText(value)
}

test('typing into a selected cell preserves the first character', async ({ page }) => {
  await openWorkbook(page)

  const a1 = cell(page, 'A1')
  await expect(a1).toHaveAccessibleName('A1, blank, selected')
  await a1.click()
  await a1.press('1')

  const editor = page.locator('input.cell-input')
  await expect(editor).toHaveValue('1')
  await expect(editor).toHaveJSProperty('selectionStart', 1)
  await expect(editor).toHaveJSProperty('selectionEnd', 1)

  await editor.press('2')
  await expect(editor).toHaveValue('12')

  await editor.press('Enter')
  await expect(a1).toHaveText('12')
  await expect(a1).toHaveAccessibleName('A1, 12, not selected')
})

test('first run offers local templates and records completion without an account', async ({ page }) => {
  await installTauriMock(page, { showFirstRun: true })
  await page.goto('/')

  await expect(page.getByRole('heading', { name: 'Make a useful workbook' })).toBeVisible()
  await expect(page.getByRole('dialog')).toContainText('XLSX')
  await expect(page.getByRole('dialog')).toContainText('Recovery and Backups')
  await page.getByRole('button', { name: /Household Planning/ }).click()
  await expect(page.getByRole('heading', { name: 'Make a useful workbook' })).toHaveCount(0)
  await expect(cell(page, 'A1')).toHaveText('Household Plan')
  await expect.poll(() => page.evaluate(() => localStorage.getItem('900sheets.first-run.v1'))).toBe('complete')
  await page.locator('.menu-bar button').filter({ hasText: /^File$/ }).click()
  await page.getByRole('button', { name: 'New from Template...' }).click()
  await expect(page.getByRole('dialog')).toContainText('Recovery and Backups')
  await page.getByRole('dialog').getByRole('button', { name: 'Close' }).click()
  await expect(cell(page, 'A1')).toHaveText('Household Plan')
})

test('an edit committed during a slow save remains dirty and recoverable', async ({ page }) => {
  await installTauriMock(page, { gateNativeSave: true })
  await page.goto('/')
  await expect(cell(page, 'A1')).toBeVisible()
  await enterCellText(page, 'A1', 'before save')

  await page.keyboard.press('Control+S')
  await expect.poll(() => page.evaluate(() => typeof (window as any).__FINISH_SAVE__)).toBe('function')
  await enterCellText(page, 'B1', 'newer edit')
  await expect.poll(() => page.evaluate(() => (window as any).__COMMAND_COUNTS__.commit_workbook_transaction)).toBe(2)
  await page.evaluate(() => (window as any).__FINISH_SAVE__())

  await expect(page.locator('.toolbar-status')).toContainText('newer edits pending')
  await expect(page.locator('.app-title')).toContainText('•')
  await expect.poll(() => page.evaluate(() => {
    const writes = (window as Window & { __RECOVERY_TEST__?: { writes: unknown[] } })
      .__RECOVERY_TEST__?.writes ?? []
    return writes.length
  }), { timeout: 3_000 }).toBeGreaterThan(0)
  await expect(cell(page, 'B1')).toHaveText('newer edit')
})

test('New waits for a slow save to capture the original workbook', async ({ page }) => {
  await openWorkbook(page)
  await enterCellText(page, 'A1', 'old workbook')
  const baseline = await page.evaluate(() => {
    const state = window as any
    const runtime = state.__TAURI_INTERNALS__
    const invoke = runtime.invoke
    runtime.invoke = async (command: string, args: unknown) => {
      if (command === 'export_native_file') {
        await new Promise<void>((resolve) => { state.__FINISH_SAVE__ = resolve })
      }
      return invoke(command, args)
    }
    return { creations: state.__COMMAND_COUNTS__.new_workbook, cleanups: state.__RECOVERY_TEST__.discardAttempts.length }
  })

  await page.keyboard.press('Control+S')
  await expect.poll(() => page.evaluate(() => typeof (window as any).__FINISH_SAVE__)).toBe('function')
  await page.locator('.menu-bar button').filter({ hasText: /^File$/ }).click()
  await page.getByRole('button', { name: 'New Workbook' }).click()
  await expect(page.getByRole('status', { name: 'Workbook replacement in progress' })).toBeVisible()
  expect(await page.evaluate(() => (window as any).__COMMAND_COUNTS__.new_workbook)).toBe(baseline.creations)
  await page.evaluate(() => (window as any).__FINISH_SAVE__())

  await expect(cell(page, 'A1')).toHaveText('')
  await expect(page.locator('.workbook-name')).toHaveText('Untitled workbook')
  await expect(page.locator('.app-title')).not.toContainText('•')
  await expect.poll(() => page.evaluate(() => (window as any).__RECOVERY_TEST__.discardAttempts.length)).toBe(baseline.cleanups + 2)
  await page.locator('.menu-bar button').filter({ hasText: /^File$/ }).click()
  await page.getByRole('button', { name: 'Open 900Sheets Workbook...' }).click()
  await expect(cell(page, 'A1')).toHaveText('old workbook')
})

test('formatting committed during Save stays dirty even while its refresh is blocked', async ({ page }) => {
  await openWorkbook(page)
  await page.evaluate(() => {
    const state = window as any
    const runtime = state.__TAURI_INTERNALS__
    const invoke = runtime.invoke
    runtime.invoke = async (command: string, args: unknown) => {
      const result = await invoke(command, args)
      if (command === 'export_native_file') await new Promise<void>((resolve) => { state.__FINISH_SAVE__ = resolve })
      if (command === 'get_sheet_data') await new Promise<void>((resolve) => { state.__FINISH_REFRESH__ = resolve })
      return result
    }
  })
  await page.keyboard.press('Control+S')
  await expect.poll(() => page.evaluate(() => typeof (window as any).__FINISH_SAVE__)).toBe('function')
  await page.getByRole('button', { name: 'Bold', exact: true }).click()
  await expect.poll(() => page.evaluate(() => typeof (window as any).__FINISH_REFRESH__)).toBe('function')
  await page.evaluate(() => (window as any).__FINISH_SAVE__())
  await expect(page.locator('.toolbar-status')).toContainText('newer edits pending')
  await expect(page.locator('.app-title')).toContainText('•')
  await page.evaluate(() => (window as any).__FINISH_REFRESH__())
})

test('new sheet uses the backend generated name path', async ({ page }) => {
  await openWorkbook(page)

  await page.locator('button.sheet-tab-add').click()

  await expect(page.getByRole('button', { name: 'Sheet3', exact: true })).toBeVisible()
  await expect(page.getByRole('button', { name: 'Sheet3', exact: true })).toHaveClass(/active/)
})

test('delete and backspace clear the selected cell visibly', async ({ page }) => {
  await openWorkbook(page)

  const a1 = cell(page, 'A1')
  await enterCellText(page, 'A1', 'abc')

  await a1.click()
  await a1.press('Delete')
  await expect(a1).toHaveText('')

  await enterCellText(page, 'A1', 'xyz')

  await a1.click()
  await a1.press('Backspace')
  await expect(a1).toHaveText('')
})

test('formula bar typing and enter do not leak into inline cell editing', async ({ page }) => {
  await openWorkbook(page)

  const formulaInput = page.getByRole('textbox', { name: 'Formula bar' })
  await formulaInput.click()
  await formulaInput.press('h')
  await formulaInput.press('i')

  await expect(formulaInput).toHaveValue('hi')
  await expect(page.locator('input.cell-input')).toHaveCount(0)

  await formulaInput.press('Enter')
  await expect(cell(page, 'A1')).toHaveText('hi')
  await expect(page.locator('input.cell-input')).toHaveCount(0)
})

test('formula bar drafts commit before navigation and native save', async ({ page }) => {
  await openWorkbook(page)

  const formulaInput = page.getByRole('textbox', { name: 'Formula bar' })
  await formulaInput.fill('draft for A1')
  await cell(page, 'B1').click()
  await expect(cell(page, 'A1')).toHaveText('draft for A1')

  await formulaInput.fill('saved from B1')
  await page.keyboard.press('Control+S')
  await expect(cell(page, 'B1')).toHaveText('saved from B1')
  await expect(page.locator('.toolbar-status')).toContainText('Saved mock-workbook.900sheets')
})

test('sheet switching never writes a stale formula bar value into the destination', async ({ page }) => {
  await installTauriMock(page, {
    sheetDataById: {
      0: { '0:0': 'one' },
      1: { '0:0': 'two' },
    },
  })
  await page.goto('/')
  await expect(cell(page, 'A1')).toHaveText('one')

  await page.getByRole('button', { name: 'Sheet2', exact: true }).click()
  await expect(cell(page, 'A1')).toHaveText('two')
  await page.keyboard.press('ArrowRight')
  await expect(cell(page, 'B1')).toHaveAttribute('aria-selected', 'true')
  await page.getByRole('button', { name: 'Sheet1', exact: true }).click()
  await expect(cell(page, 'A1')).toHaveText('one')
  await page.getByRole('button', { name: 'Sheet2', exact: true }).click()
  await expect(cell(page, 'A1')).toHaveText('two')
})

test('typing cannot overwrite hidden cells during a switch or after a failed sheet load', async ({ page }) => {
  await installTauriMock(page, { sheetDataById: { 0: { '0:0': 'one' }, 1: { '0:0': 'two' } } })
  await page.goto('/')
  await expect(cell(page, 'A1')).toHaveText('one')
  await page.evaluate(() => {
    const state = window as any
    const runtime = state.__TAURI_INTERNALS__
    const invoke = runtime.invoke
    let firstRead = true
    runtime.invoke = async (command: string, args: unknown) => {
      if (command === 'get_sheet_data' && firstRead) {
        firstRead = false
        await new Promise<void>((resolve) => { state.__FAIL_READ__ = resolve })
        throw new Error('injected load failure')
      }
      return invoke(command, args)
    }
  })
  await page.getByRole('button', { name: 'Sheet2', exact: true }).click()
  await expect.poll(() => page.evaluate(() => typeof (window as any).__FAIL_READ__)).toBe('function')
  await page.keyboard.press('x')
  await page.keyboard.press('Enter')
  await page.evaluate(() => (window as any).__FAIL_READ__())
  await expect(page.getByRole('alert')).toContainText('injected load failure')
  await page.keyboard.press('y')
  await page.keyboard.press('Enter')
  await page.getByRole('button', { name: 'Retry loading sheet' }).click()
  await expect(cell(page, 'A1')).toHaveText('two')
  expect(await page.evaluate(() => (window as any).__COMMAND_COUNTS__.batch_set_cells ?? 0)).toBe(0)
  await enterCellText(page, 'A1', 'three')
  await expect(cell(page, 'A1')).toHaveText('three')
})

test('canceling Open after a delayed sheet switch keeps tab and cells paired', async ({ page }) => {
  await installTauriMock(page, {
    dialogOpenResult: null,
    sheetDataById: {
      0: { '0:0': 'one' },
      1: { '0:0': 'two' },
    },
    sheetDataDelayMsById: { 1: 350 },
  })
  await page.goto('/')
  await expect(cell(page, 'A1')).toHaveText('one')

  await page.getByRole('button', { name: 'Sheet2', exact: true }).click()
  await page.locator('.menu-bar button').filter({ hasText: /^File$/ }).click()
  await page.getByRole('button', { name: 'Open 900Sheets Workbook...' }).click()

  await expect(page.getByRole('button', { name: 'Sheet2', exact: true })).toHaveClass(/active/)
  await expect(cell(page, 'A1')).toHaveText('two')
  await expect(page.getByRole('status', { name: 'Workbook replacement in progress' })).toHaveCount(0)
})

test('slow replacement blocks edits until the restored workbook is coherent', async ({ page }) => {
  await installTauriMock(page, { nativeOpenDelayMs: 700 })
  await page.goto('/')
  await enterCellText(page, 'A1', 'saved baseline')
  await page.keyboard.press('Control+S')
  await expect(page.locator('.toolbar-status')).toContainText('Saved mock-workbook.900sheets')
  await enterCellText(page, 'A1', 'discard this')

  await page.locator('.menu-bar button').filter({ hasText: /^File$/ }).click()
  const confirmation = page.waitForEvent('dialog')
  const opening = page.getByRole('button', { name: 'Open 900Sheets Workbook...' }).click()
  const dialog = await confirmation
  await dialog.accept()
  await opening
  await expect(page.getByRole('status', { name: 'Workbook replacement in progress' })).toBeVisible()
  await page.keyboard.press('x')

  await expect(page.getByRole('status', { name: 'Workbook replacement in progress' })).toHaveCount(0)
  await expect(cell(page, 'A1')).toHaveText('saved baseline')
  await expect(page.locator('input.cell-input')).toHaveCount(0)
})

test('invalid inline edits block navigation and native save', async ({ page }) => {
  await openWorkbook(page)
  await page.locator('.menu-bar button').filter({ hasText: /^Data$/ }).click()
  await page.getByRole('button', { name: 'Data Validation...' }).click()
  await page.getByLabel('Rule type').selectOption('List')
  await page.getByLabel('Allowed values').fill('Allowed')
  await page.getByRole('button', { name: 'Save Rule' }).click()
  await page.getByRole('button', { name: 'Close' }).click()

  await cell(page, 'A1').dblclick()
  await page.locator('input.cell-input').fill('Blocked')
  await page.locator('input.cell-input').press('Enter')
  await expect(page.locator('input.cell-input')).toHaveValue('Blocked')
  await expect(page.locator('.toolbar-status')).toContainText('Validation failed')

  await cell(page, 'B1').click()
  await expect(page.locator('input.cell-input')).toHaveValue('Blocked')
  await page.keyboard.press('Control+S')
  await expect.poll(() => page.evaluate(() =>
    (window as Window & { __RECOVERY_TEST__?: { nativeSaves: unknown[] } }).__RECOVERY_TEST__?.nativeSaves.length ?? 0
  )).toBe(0)
})

test('close barrier blocks late edits while the final recovery snapshot is written', async ({ page }) => {
  await installTauriMock(page, { recoveryWriteDelayMs: 600 })
  await page.goto('/')
  await enterCellText(page, 'A1', 'preserve me')

  await page.evaluate(() => (window as Window & { __TRIGGER_CLOSE__?: () => void }).__TRIGGER_CLOSE__?.())
  await expect(page.getByRole('status', { name: 'Workbook close in progress' })).toBeVisible()
  await page.keyboard.press('x')
  await expect(page.locator('input.cell-input')).toHaveCount(0)
  await expect.poll(() => page.evaluate(() =>
    (window as Window & { __RECOVERY_TEST__?: { destroyed: number } }).__RECOVERY_TEST__?.destroyed ?? 0
  )).toBe(1)
})

test('double-click edits the partially visible bottom row without moving the target', async ({ page }) => {
  await openWorkbook(page)
  const grid = page.getByRole('grid', { name: 'Spreadsheet grid' })
  const target = cell(page, 'A11')
  const { x, y } = await target.evaluate((button) => {
    const viewport = button.closest<HTMLElement>('[role="grid"]')!
    const rect = button.getBoundingClientRect()
    const scrollbar = viewport.offsetHeight - viewport.clientHeight
    // Clip the cell in half. Locator clicks would auto-scroll the target into view.
    viewport.style.maxHeight = `${rect.top - viewport.getBoundingClientRect().top + rect.height / 2 + scrollbar}px`
    return { x: rect.left + rect.width / 2, y: rect.top + rect.height / 4 }
  })
  await expect(target).toBeInViewport()
  await expect(target).not.toBeInViewport({ ratio: 0.9 })
  await page.mouse.dblclick(x, y, { delay: 60 })
  const editor = page.getByRole('textbox', { name: 'Cell A11', exact: true })
  await expect(editor).toBeFocused()
  await expect(grid).toHaveAttribute('aria-activedescendant', 'grid-cell-10-0')
  await editor.fill('bottom edge')
  await editor.press('Enter')
  await expect(target).toHaveText('bottom edge')
})

for (const zoom of [100, 150]) {
  test(`Go To edits and revisits the maximum grid address at ${zoom}% zoom`, async ({ page }) => {
    await openWorkbook(page)
    const grid = page.getByRole('grid', { name: 'Spreadsheet grid' })
    const addressInput = page.getByRole('textbox', { name: 'Go to cell or range' })
    const lastCell = cell(page, 'XFD1000000')
    async function goTo(address: string) {
      await page.keyboard.press('Control+G')
      await expect(addressInput).toBeFocused()
      await addressInput.fill(address)
      await addressInput.press('Enter')
      await expect(grid).toBeFocused()
      await expect(cell(page, address)).toBeInViewport({ ratio: 0.99 })
    }

    await expect(grid).toHaveAttribute('aria-rowcount', '1000000')
    await expect(grid).toHaveAttribute('aria-colcount', '16384')
    for (let percent = 100; percent < zoom; percent += 10) {
      await page.getByRole('button', { name: 'Zoom in', exact: true }).click()
    }
    await expect(page.locator('.status-bar')).toContainText(`${zoom}%`)
    await grid.focus()

    await goTo('XFD1000000')
    await expect(grid).toHaveAttribute('aria-activedescendant', 'grid-cell-999999-16383')
    await expect(lastCell).toHaveAttribute('aria-rowindex', '1000000')
    await expect(lastCell).toHaveAttribute('aria-colindex', '16384')
    expect(await page.locator('button.cell').count()).toBeLessThan(2500)

    await page.keyboard.press('F2')
    const editor = page.getByRole('textbox', { name: 'Cell XFD1000000' })
    await expect(editor).toBeFocused()
    await page.keyboard.type('edge value')
    await expect(editor).toHaveValue('edge value')
    await page.keyboard.press('Enter')
    await expect(lastCell).toHaveText('edge value')
    await expect.poll(() => page.evaluate(() => (window as any).__COMMAND_COUNTS__.batch_set_cells)).toBe(1)

    await goTo('A1')
    await expect(lastCell).toHaveCount(0)
    await goTo('XFD1000000')
    await expect(lastCell).toHaveText('edge value')
  })
}

test('Go To accepts ranges and rejects addresses outside the workbook bounds', async ({ page }) => {
  await openWorkbook(page)
  const goTo = page.getByRole('textbox', { name: 'Go to cell or range' })

  for (const invalid of ['XFE1', 'A1000001', 'A0']) {
    await goTo.fill(invalid)
    await goTo.press('Enter')
    await expect(page.locator('.toolbar-status')).toContainText('Go To failed')
    await expect(goTo).toBeFocused()
  }

  await goTo.fill('D20:B10')
  await goTo.press('Enter')
  await expect(page.locator('.status-bar')).toContainText('B10:D20')
  await expect(page.getByRole('grid')).toHaveAttribute('aria-activedescendant', 'grid-cell-9-1')
})

test('grid uses one keyboard focus target across virtualized navigation and zoom', async ({ page }) => {
  await openWorkbook(page)
  const grid = page.getByRole('grid')
  await grid.focus()

  await page.keyboard.press('ArrowRight')
  await page.keyboard.press('ArrowDown')
  await expect(grid).toBeFocused()
  await expect(grid).toHaveAttribute('aria-activedescendant', 'grid-cell-1-1')
  await expect(page.locator('button.cell[tabindex="0"]')).toHaveCount(0)

  await page.locator('.menu-bar button').filter({ hasText: /^View$/ }).click()
  await page.locator('.app-menu').getByRole('button', { name: 'Zoom In', exact: true }).click()
  await page.locator('.menu-bar button').filter({ hasText: /^View$/ }).click()
  await page.locator('.app-menu').getByRole('button', { name: 'Zoom In', exact: true }).click()
  await grid.focus()
  await page.keyboard.press('PageDown')
  await expect(grid).toBeFocused()
  await expect(page.locator('.cell.active')).toBeVisible()

  await page.keyboard.press('Shift+Tab')
  await expect(page.getByRole('textbox', { name: 'Formula bar' })).toBeFocused()

  await grid.focus()
  await page.keyboard.press('Tab')
  await expect(grid).not.toBeFocused()
})

test('single-cell keyboard navigation stays responsive with 50,000 populated cells', async ({ page }) => {
  await installTauriMock(page, { populatedCellCount: 50_000 })
  await page.goto('/')
  const grid = page.getByRole('grid')
  await expect(cell(page, 'A1')).toHaveText('0')
  await grid.focus()
  await expect(grid).toHaveAttribute('aria-activedescendant', 'grid-cell-0-0')

  // Measure each real keyboard event through the Svelte DOM update in Chromium.
  const timing = await grid.evaluateHandle((element) => {
    let pressCount = 0
    let started: number | undefined
    const moves: Array<{ selection: string | null; duration: number }> = []
    const onKeydown = (event: Event) => {
      if (!(event instanceof KeyboardEvent) || !event.isTrusted || event.key !== 'ArrowDown') return
      pressCount++
      started = event.timeStamp
    }
    const observer = new MutationObserver(() => {
      if (started === undefined) return
      moves.push({
        selection: element.getAttribute('aria-activedescendant'),
        duration: performance.now() - started,
      })
      started = undefined
    })
    element.addEventListener('keydown', onKeydown, { capture: true })
    observer.observe(element, { attributeFilter: ['aria-activedescendant'] })
    return {
      finish() {
        observer.disconnect()
        element.removeEventListener('keydown', onKeydown, { capture: true })
        return { pressCount, moves }
      },
    }
  })

  for (let step = 0; step < 50; step++) await page.keyboard.press('ArrowDown')
  await expect(grid).toHaveAttribute('aria-activedescendant', 'grid-cell-50-0')
  const { pressCount, moves } = await timing.evaluate((measurement) => measurement.finish())
  await timing.dispose()
  expect(pressCount).toBe(50)
  expect(moves.map(({ selection }) => selection)).toEqual(
    Array.from({ length: 50 }, (_, step) => `grid-cell-${step + 1}-0`),
  )
  expect(moves.reduce((total, { duration }) => total + duration, 0)).toBeLessThan(3_000)
  await expect(page.locator('#grid-cell-50-0')).toBeVisible()
  expect(await page.locator('button.cell').count()).toBeLessThan(2500)
})

test('locale setting persists verified grid accessibility labels', async ({ page }) => {
  await openWorkbook(page)

  await page.locator('.menu-bar button').filter({ hasText: /^Tools$/ }).click()
  await page.getByRole('button', { name: 'Locale Settings...' }).click()
  const dialog = page.getByRole('dialog', { name: 'Locale Settings' })
  await expect(dialog).toBeVisible()
  await page.getByLabel('Interface language').selectOption('sv')
  await expect(page.getByRole('grid', { name: 'Kalkylblad' })).toBeVisible()
  await expect(cell(page, 'A1')).toHaveAccessibleName('A1, tom, markerad')
  await page.keyboard.press('Escape')
  await expect(dialog).toHaveCount(0)

  await page.reload()
  await expect(page.getByRole('grid', { name: 'Kalkylblad' })).toBeVisible()
})

test('locale: blank cell titles are localized in ordinary and frozen panes', async ({ page }) => {
  await openWorkbook(page)
  await page.locator('.menu-bar button').filter({ hasText: /^Tools$/ }).click()
  await page.getByRole('button', { name: 'Locale Settings...' }).click()
  await page.getByLabel('Interface language').selectOption('sv')
  await page.keyboard.press('Escape')
  await expect(cell(page, 'A1')).toHaveAttribute('title', 'A1: tom')
  const goTo = page.getByRole('textbox', { name: 'Gå till cell eller område' })
  await goTo.fill('B2')
  await goTo.press('Enter')
  await page.locator('.menu-bar button').filter({ hasText: /^View$/ }).click()
  await page.getByRole('button', { name: 'Freeze Panes at Selection' }).click()
  await expect(cell(page, 'A1')).toHaveClass(/frozen/)
  await expect(cell(page, 'A1')).toHaveAttribute('title', 'A1: tom')
  await expect(cell(page, 'B2')).toHaveAttribute('title', 'B2: tom')
})

test('dense operations fail quickly for selections above the shared safety budget', async ({ page }) => {
  await openWorkbook(page)
  const goTo = page.getByRole('textbox', { name: 'Go to cell or range' })
  await goTo.fill('A1:XFD1000000')
  await goTo.press('Enter')

  await page.keyboard.press('Control+C')
  await expect(page.locator('.toolbar-status')).toContainText('Copy selection unavailable')
  await expect(page.locator('.toolbar-status')).toContainText('200,000 cells')

  await page.keyboard.press('Control+B')
  await expect(page.locator('.toolbar-status')).toContainText('Format selection unavailable')

  await page.locator('.menu-bar button').filter({ hasText: /^Data$/ }).click()
  await page.getByRole('button', { name: 'Sort Ascending', exact: true }).click()
  await expect(page.locator('.toolbar-status')).toContainText('Sort unavailable')
  await expect(page.locator('.toolbar-status')).toContainText('200,000 cells')

  await page.locator('.menu-bar button').filter({ hasText: /^Data$/ }).click()
  await page.getByRole('button', { name: 'Data Validation...' }).click()
  await page.getByRole('button', { name: /^Validate A1:XFD1000000$/ }).click()
  await expect(page.locator('.toolbar-status')).toContainText('Validate range unavailable')
})

test('freeze panes leaves a scrollable area in the current viewport', async ({ page }) => {
  await openWorkbook(page)
  const goTo = page.getByRole('textbox', { name: 'Go to cell or range' })

  await goTo.fill('C3')
  await goTo.press('Enter')
  await page.locator('.menu-bar button').filter({ hasText: /^View$/ }).click()
  await page.getByRole('button', { name: 'Freeze Panes at Selection' }).click()
  await expect(page.locator('.status-bar')).toContainText('Frozen 2R/2C')
  expect(await page.locator('button.cell').count()).toBeLessThan(2500)

  await goTo.fill('U21')
  await goTo.press('Enter')
  await page.locator('.menu-bar button').filter({ hasText: /^View$/ }).click()
  await page.getByRole('button', { name: 'Freeze Panes at Selection' }).click()
  await expect(page.locator('.toolbar-status')).toContainText('Freeze panes failed')
  await expect(page.locator('.status-bar')).toContainText('Frozen 2R/2C')
})

test('fx menu inserts functions with the cursor ready for arguments', async ({ page }) => {
  await openWorkbook(page)

  await cell(page, 'A1').click()
  await page.locator('button[title="Insert function"]').click()

  const formulaMenu = page.locator('.formula-menu')
  await expect(formulaMenu).toBeVisible()
  await formulaMenu.getByRole('button', { name: 'SUM', exact: true }).click()

  const editor = page.locator('input.cell-input')
  await expect(editor).toHaveValue('=SUM()')
  await expect(editor).toHaveJSProperty('selectionStart', 5)
  await expect(editor).toHaveJSProperty('selectionEnd', 5)

  await editor.press('A')
  await expect(editor).toHaveValue('=SUM(A)')
})

test('copy paste undo and redo update visible cells', async ({ page }) => {
  await openWorkbook(page)

  await enterCellText(page, 'A1', 'copy-me')

  const a1 = cell(page, 'A1')
  const b1 = cell(page, 'B1')

  await a1.click()
  await page.keyboard.press('Control+C')

  await b1.click()
  await page.keyboard.press('Control+V')
  await expect(b1).toHaveText('copy-me')

  await page.keyboard.press('Control+Z')
  await expect(b1).toHaveText('')

  await page.keyboard.press('Control+Y')
  await expect(b1).toHaveText('copy-me')
})

test('incremental single edit updates dependent display without fetching the sheet again', async ({ page }) => {
  await installTauriMock(page, {
    populatedCellCount: 500,
    initialCells: { '0:0': '3', '0:1': '=A1*2' },
    incrementalBatch: true,
  })
  await page.goto('/')
  await expect(cell(page, 'B1')).toHaveText('6')
  const before = await page.evaluate(() => (window as any).__COMMAND_COUNTS__.get_sheet_data)
  await enterCellText(page, 'A1', '7')
  await expect(cell(page, 'B1')).toHaveText('14')
  await expect.poll(() => page.evaluate(() => (window as any).__COMMAND_COUNTS__.commit_workbook_transaction)).toBe(1)
  expect(await page.evaluate(() => (window as any).__COMMAND_COUNTS__.get_sheet_data)).toBe(before)
})

test('a rejected commit never publishes its calculated results', async ({ page }) => {
  await installTauriMock(page, { incrementalBatch: true, initialCells: { '0:0': '3', '0:1': '=A1*2' } })
  await page.goto('/')
  await expect(cell(page, 'B1')).toHaveText('6')
  await page.evaluate(() => {
    const state = window as any
    const runtime = state.__TAURI_INTERNALS__
    const invoke = runtime.invoke
    runtime.invoke = async (command: string, args: unknown) => {
      if (command === 'commit_workbook_transaction') {
        await new Promise<void>((resolve) => { state.__REJECT_COMMIT__ = resolve })
        throw new Error('injected commit failure')
      }
      return invoke(command, args)
    }
  })
  await enterCellText(page, 'A1', '7')
  await expect.poll(() => page.evaluate(() => typeof (window as any).__REJECT_COMMIT__)).toBe('function')
  await expect(cell(page, 'B1')).toHaveText('6')
  await page.evaluate(() => (window as any).__REJECT_COMMIT__())
  await expect(page.locator('.toolbar-status')).toContainText('injected commit failure')
  await expect(cell(page, 'A1')).toHaveText('3')
  await expect(cell(page, 'B1')).toHaveText('6')
  await expect(page.getByTitle('Undo (Ctrl+Z)', { exact: true })).toBeDisabled()
  expect(await page.evaluate(() => (window as any).__COMMAND_COUNTS__.abort_workbook_transaction)).toBe(1)
})

test('incremental bulk paste clears cells and undoes as one transaction without a refresh', async ({ page }) => {
  await installTauriMock(page, {
    initialCells: { '0:0': 'old A', '0:1': 'old B', '1:0': 'old C', '1:1': 'old D' },
    incrementalBatch: true,
  })
  await page.goto('/')
  await expect(cell(page, 'B2')).toHaveText('old D')
  await page.evaluate(() => Object.defineProperty(navigator, 'clipboard', {
    configurable: true, value: { readText: async () => 'new A\t\nnew C\tnew D' },
  }))
  const before = await page.evaluate(() => (window as any).__COMMAND_COUNTS__.get_sheet_data)
  await cell(page, 'A1').click()
  await page.keyboard.press('Control+V')
  await expect(page.locator('.toolbar-status')).toContainText('Pasted 4 cells')
  await expect(cell(page, 'A1')).toHaveText('new A')
  await expect(cell(page, 'B1')).toHaveText('')
  await expect(cell(page, 'A2')).toHaveText('new C')
  await expect(cell(page, 'B2')).toHaveText('new D')
  const counts = await page.evaluate(() => (window as any).__COMMAND_COUNTS__)
  expect(counts.get_sheet_data).toBe(before)
  expect(counts.batch_set_cells).toBe(1)
  expect(counts.commit_workbook_transaction).toBe(1)
  await page.keyboard.press('Control+Z')
  await expect(cell(page, 'A1')).toHaveText('old A')
  await expect(cell(page, 'B1')).toHaveText('old B')
  await expect(cell(page, 'A2')).toHaveText('old C')
  await expect(cell(page, 'B2')).toHaveText('old D')
  await expect(page.getByTitle('Undo (Ctrl+Z)', { exact: true })).toBeDisabled()
})

for (const fails of [false, true]) {
  test(`slow bulk update shows progress and cleans up after ${fails ? 'failure' : 'success'}`, async ({ page }) => {
    await installTauriMock(page, {
      initialCells: { '0:0': 'before' }, incrementalBatch: true,
      batchDelayMs: 1500, batchFailures: fails ? 1 : 0,
    })
    await page.goto('/')
    await expect(cell(page, 'A1')).toHaveText('before')
    await page.evaluate(() => Object.defineProperty(navigator, 'clipboard', {
      configurable: true, value: { readText: async () => 'after\tsecond' },
    }))
    await cell(page, 'A1').click()
    await page.keyboard.press('Control+V')
    const progress = page.getByRole('progressbar', { name: 'Updating cells' })
    await expect(progress).toBeVisible()
    await expect(progress).toHaveCount(0)
    if (fails) {
      await expect(page.locator('.toolbar-status')).toContainText('Unable to paste cells')
      await expect(cell(page, 'A1')).toHaveText('before')
      await expect(cell(page, 'B1')).toHaveText('')
    } else {
      await expect(page.locator('.toolbar-status')).toContainText('Pasted 2 cells')
      await expect(cell(page, 'A1')).toHaveText('after')
      await expect(cell(page, 'B1')).toHaveText('second')
    }
  })
}

test('slow native save shows progress and clears it after saving', async ({ page }) => {
  await installTauriMock(page, { gateNativeSave: true })
  await page.goto('/')
  await expect(cell(page, 'A1')).toBeVisible()
  await enterCellText(page, 'A1', '7')
  await page.getByRole('button', { name: 'Save', exact: true }).click()
  const progress = page.getByRole('progressbar', { name: 'Saving workbook' })
  await expect(progress).toBeVisible()
  await expect(page.getByTitle('Undo (Ctrl+Z)', { exact: true })).toBeDisabled()
  await cell(page, 'A1').click()
  await page.keyboard.press('Control+Z')
  await page.evaluate(() => (window as any).__FINISH_SAVE__())
  await expect(progress).toHaveCount(0)
  await expect(page.locator('.toolbar-status')).toContainText('Saved')
  expect(await page.evaluate(() => (window as any).__COMMAND_COUNTS__.undo_workbook_transaction ?? 0)).toBe(0)
  await page.keyboard.press('Control+Z')
  await expect(cell(page, 'A1')).toHaveText('')
})

test('save includes a second edit queued while the first commit is pending', async ({ page }) => {
  await installTauriMock(page, { gateEveryBatch: true, incrementalBatch: true })
  await page.goto('/')
  await page.getByRole('button', { name: 'Save', exact: true }).click()
  await expect(page.locator('.toolbar-status')).toContainText('Saved')
  await enterCellText(page, 'A1', '1')
  await expect.poll(() => page.evaluate(() => (window as any).__COMMAND_COUNTS__.batch_set_cells)).toBe(1)
  await page.keyboard.press('Control+S')
  await expect(page.locator('.save-state')).toHaveText('Saving…')
  await enterCellText(page, 'B1', '2')
  await page.evaluate(() => (window as any).__RELEASE_BATCH__())
  await expect.poll(() => page.evaluate(() => (window as any).__COMMAND_COUNTS__.batch_set_cells)).toBe(2)
  expect(await page.evaluate(() => (window as any).__COMMAND_COUNTS__.export_native_file)).toBe(1)
  await page.evaluate(() => (window as any).__RELEASE_BATCH__())
  await expect(page.locator('.save-state')).toHaveText('Saved to this computer')
  await page.getByRole('button', { name: 'Open', exact: true }).click()
  await expect(page.locator('.toolbar-status')).toContainText('Opened')
  await expect(cell(page, 'B1')).toHaveText('2')
})

test('a pending sheet deletion cannot redirect typing into the surviving sheet', async ({ page }) => {
  await openWorkbook(page)
  await page.evaluate(() => {
    const runtime = (window as any).__TAURI_INTERNALS__
    const invoke = runtime.invoke
    runtime.invoke = async (command: string, args: unknown) => {
      if (command === 'commit_workbook_transaction') {
        await new Promise<void>((resolve) => { (window as any).__FINISH_DELETE__ = resolve })
      }
      return invoke(command, args)
    }
  })
  await page.locator('button.sheet-tab-delete[title="Delete sheet"]').click()
  await expect.poll(() => page.evaluate(() => typeof (window as any).__FINISH_DELETE__)).toBe('function')
  await page.keyboard.press('x')
  await page.keyboard.press('Enter')
  await page.evaluate(() => (window as any).__FINISH_DELETE__())
  await expect(page.getByRole('button', { name: 'Sheet2', exact: true })).toHaveClass(/active/)
  await expect(cell(page, 'A1')).toHaveText('')
  expect(await page.evaluate(() => (window as any).__COMMAND_COUNTS__.batch_set_cells ?? 0)).toBe(0)
})

test('a save overlapping a failed paste cannot report success and paste can retry immediately', async ({ page }) => {
  await installTauriMock(page, { gateFirstBatch: true, batchFailures: 1, incrementalBatch: true })
  await page.goto('/')
  await page.evaluate(() => Object.defineProperty(navigator, 'clipboard', {
    configurable: true, value: { readText: async () => 'first\tsecond' },
  }))
  await cell(page, 'A1').click()
  await page.keyboard.press('Control+V')
  await expect.poll(() => page.evaluate(() => typeof (window as any).__RELEASE_BATCH__)).toBe('function')
  const formula = page.getByRole('textbox', { name: 'Formula bar', exact: true })
  await expect(formula).toHaveValue('first')
  await page.keyboard.press('Control+S')
  await expect(page.locator('.save-state')).toHaveText('Saving…')
  await page.evaluate(() => (window as any).__RELEASE_BATCH__())
  await expect(page.locator('.toolbar-status')).toContainText('Failed to save workbook')
  expect(await page.evaluate(() => (window as any).__COMMAND_COUNTS__.export_native_file ?? 0)).toBe(0)
  await expect(cell(page, 'B1')).toHaveText('')
  await expect(formula).toHaveValue('')
  await page.keyboard.press('Control+V')
  await expect(page.locator('.toolbar-status')).toContainText('Pasted 2 cells')
  await expect(cell(page, 'B1')).toHaveText('second')
  await expect(formula).toHaveValue('first')
})

test('a failed snapshot forces the next patch to reload the entire sheet', async ({ page }) => {
  await installTauriMock(page, { incrementalBatch: true, initialCells: { '0:1': '=A1*2' } })
  await page.goto('/')
  await expect(cell(page, 'B1')).toHaveText('0')
  await page.evaluate(() => {
    const runtime = (window as any).__TAURI_INTERNALS__
    const invoke = runtime.invoke
    let firstBatch = true
    let firstRead = true
    runtime.invoke = async (command: string, args: unknown) => {
      if (command === 'get_sheet_data' && firstRead) {
        firstRead = false
        throw new Error('injected read failure')
      }
      const result = await invoke(command, args)
      if (command === 'batch_set_cells' && firstBatch) {
        firstBatch = false
        return null
      }
      return result
    }
  })
  await enterCellText(page, 'A1', '7')
  await expect(page.locator('.toolbar-status')).toContainText('injected read failure')
  await enterCellText(page, 'C1', '5')
  await expect(cell(page, 'B1')).toHaveText('14')
  await expect(page.locator('.toolbar-status')).not.toContainText('injected read failure')
  expect(await page.evaluate(() => (window as any).__COMMAND_COUNTS__.get_sheet_data)).toBe(2)
})

test('save waits for a rejected pending edit and succeeds after retry', async ({ page }) => {
  await installTauriMock(page, { gateFirstBatch: true, batchFailures: 1, incrementalBatch: true })
  await page.goto('/')
  await expect(cell(page, 'A1')).toBeVisible()
  await cell(page, 'A1').click()
  await cell(page, 'A1').press('7')
  await page.locator('input.cell-input').press('Enter')
  await expect.poll(() => page.evaluate(() => typeof (window as any).__RELEASE_BATCH__)).toBe('function')
  await page.keyboard.press('Control+S')
  await expect.poll(() => page.evaluate(() => (window as any).__COMMAND_COUNTS__.export_native_file ?? 0)).toBe(0)
  await page.evaluate(() => (window as any).__RELEASE_BATCH__())
  await expect(page.locator('.toolbar-status')).toContainText('Failed to save workbook')
  expect(await page.evaluate(() => (window as any).__COMMAND_COUNTS__.export_native_file ?? 0)).toBe(0)
  await expect(cell(page, 'A1')).toHaveText('')
  await enterCellText(page, 'A1', '7')
  await page.keyboard.press('Control+S')
  await expect(page.locator('.toolbar-status')).toContainText('Saved')
  expect(await page.evaluate(() => (window as any).__COMMAND_COUNTS__.export_native_file)).toBe(1)
})

test('a later edit remains visible while an earlier delta resolves', async ({ page }) => {
  await installTauriMock(page, { gateEveryBatch: true, incrementalBatch: true })
  await page.goto('/')
  await expect(cell(page, 'A1')).toBeVisible()
  await enterCellText(page, 'A1', '1')
  await expect.poll(() => page.evaluate(() => (window as any).__COMMAND_COUNTS__.batch_set_cells)).toBe(1)
  await enterCellText(page, 'A1', '2')
  await page.evaluate(() => (window as any).__RELEASE_BATCH__())
  await expect.poll(() => page.evaluate(() => (window as any).__COMMAND_COUNTS__.batch_set_cells)).toBe(2)
  await expect(cell(page, 'A1')).toHaveText('2')
  await page.evaluate(() => (window as any).__RELEASE_BATCH__())
  await expect.poll(() => page.evaluate(() => (window as any).__COMMAND_COUNTS__.commit_workbook_transaction)).toBe(2)
  await expect(cell(page, 'A1')).toHaveText('2')
})

test('compact toolbar menus stay inside the viewport', async ({ page }) => {
  await page.setViewportSize({ width: 900, height: 700 })
  await openWorkbook(page)

  const dataMenu = page.locator('button[title="Data tools"]')
  await expect(dataMenu).toBeVisible()
  await dataMenu.click()

  const popover = page.locator('.toolbar-popover')
  await expect(popover).toBeVisible()
  await expect(popover).toContainText('Remove Duplicates')

  const box = await popover.boundingBox()
  const viewport = page.viewportSize()
  expect(box).not.toBeNull()
  expect(viewport).not.toBeNull()
  expect(box!.x).toBeGreaterThanOrEqual(0)
  expect(box!.y).toBeGreaterThanOrEqual(0)
  expect(box!.x + box!.width).toBeLessThanOrEqual(viewport!.width)
  expect(box!.y + box!.height).toBeLessThanOrEqual(viewport!.height)
})

test('named range metadata stays isolated by stable sheet identity', async ({ page }) => {
  await openWorkbook(page)

  await page.locator('.menu-bar button').filter({ hasText: /^Data$/ }).click()
  await page.getByRole('button', { name: 'Named Ranges...' }).click()
  const nameInput = page.getByLabel('Name', { exact: true })
  await nameInput.fill('Revenue')
  await page.getByRole('button', { name: 'Add Named Range' }).click()
  await expect(page.getByText('Revenue', { exact: true })).toBeVisible()
  await page.getByRole('button', { name: 'Close' }).click()

  await page.getByRole('button', { name: 'Sheet2', exact: true }).click()
  await page.locator('.menu-bar button').filter({ hasText: /^Data$/ }).click()
  await page.getByRole('button', { name: 'Named Ranges...' }).click()
  await expect(page.getByText('Revenue', { exact: true })).toHaveCount(0)
  await page.getByRole('button', { name: 'Close' }).click()

  await page.getByRole('button', { name: 'Sheet1', exact: true }).click()
  await page.locator('.menu-bar button').filter({ hasText: /^Data$/ }).click()
  await page.getByRole('button', { name: 'Named Ranges...' }).click()
  await expect(page.getByText('Revenue', { exact: true })).toBeVisible()
})

test('view and print settings are dirty, undoable, and included in save and recovery metadata', async ({ page }) => {
  await openWorkbook(page)
  const app = page.locator('.app')
  const title = page.locator('.app-title')
  const openPrintPanel = async () => {
    await page.keyboard.press('Control+P')
    await expect(page.getByLabel('Page size')).toBeVisible()
  }

  await page.locator('.menu-bar button').filter({ hasText: /^View$/ }).click()
  await page.getByRole('button', { name: 'Toggle Gridlines' }).click()
  await expect(app).toHaveClass(/no-gridlines/)
  await expect(title).toContainText('•')

  await openPrintPanel()
  await page.getByLabel('Page size').selectOption('A4')
  await page.getByLabel('Orientation').selectOption('Landscape')
  await expect(page.getByLabel('Page size')).toHaveValue('A4')
  await expect(page.getByLabel('Orientation')).toHaveValue('Landscape')
  await page.getByRole('button', { name: 'Close' }).click()

  await page.keyboard.press('Control+Z')
  await openPrintPanel()
  await expect(page.getByLabel('Page size')).toHaveValue('A4')
  await expect(page.getByLabel('Orientation')).toHaveValue('Portrait')
  await page.getByRole('button', { name: 'Close' }).click()

  await page.keyboard.press('Control+Z')
  await openPrintPanel()
  await expect(page.getByLabel('Page size')).toHaveValue('Letter')
  await expect(page.getByLabel('Orientation')).toHaveValue('Portrait')
  await page.getByRole('button', { name: 'Close' }).click()

  await page.keyboard.press('Control+Z')
  await expect(app).not.toHaveClass(/no-gridlines/)

  await page.keyboard.press('Control+Y')
  await page.keyboard.press('Control+Y')
  await page.keyboard.press('Control+Y')
  await expect(app).toHaveClass(/no-gridlines/)
  await openPrintPanel()
  await expect(page.getByLabel('Page size')).toHaveValue('A4')
  await expect(page.getByLabel('Orientation')).toHaveValue('Landscape')
  await page.getByRole('button', { name: 'Close' }).click()

  await expect.poll(() => page.evaluate(() => {
    const writes = (window as Window & { __RECOVERY_TEST__?: { writes: Array<Record<string, unknown>> } })
      .__RECOVERY_TEST__?.writes ?? []
    const metadata = writes.at(-1) ?? {}
    const settings = (metadata.sheet_states as Record<string, Record<string, unknown>>)?.['1']
    return settings
      ? [settings.showGridlines, settings.printPageSize, settings.printOrientation]
      : null
  })).toEqual([false, 'A4', 'Landscape'])

  const recoverySettings = await page.evaluate(() => {
    const writes = (window as Window & { __RECOVERY_TEST__?: { writes: Array<Record<string, unknown>> } })
      .__RECOVERY_TEST__?.writes ?? []
    const metadata = writes.at(-1) ?? {}
    return (metadata.sheet_states as Record<string, Record<string, unknown>>)?.['1']
  })
  expect(recoverySettings).toMatchObject({
    showGridlines: false,
    printPageSize: 'A4',
    printOrientation: 'Landscape',
  })

  await page.locator('.menu-bar button').filter({ hasText: /^File$/ }).click()
  await page.getByRole('button', { name: 'Save Workbook' }).click()
  await expect(title).not.toContainText('•')
  const savedSettings = await page.evaluate(() => {
    const saves = (window as Window & { __RECOVERY_TEST__?: { nativeSaves: Array<Record<string, unknown>> } })
      .__RECOVERY_TEST__?.nativeSaves ?? []
    const metadata = saves.at(-1) ?? {}
    return (metadata.sheet_states as Record<string, Record<string, unknown>>)?.['1']
  })
  expect(savedSettings).toMatchObject({
    showGridlines: false,
    printPageSize: 'A4',
    printOrientation: 'Landscape',
  })
})

test('Open XLSX is replacement wording and requires discard confirmation', async ({ page }) => {
  await openWorkbook(page)
  await enterCellText(page, 'A1', 'unsaved')

  await page.locator('.menu-bar button').filter({ hasText: /^File$/ }).click()
  const openXlsx = page.getByRole('button', { name: 'Open XLSX...' })
  await expect(openXlsx).toBeVisible()
  const confirmation = page.waitForEvent('dialog')
  const click = openXlsx.click()
  const dialog = await confirmation
  expect(dialog.message()).toContain('unsaved changes')
  expect(dialog.message()).toContain('Discard')
  await dialog.dismiss()
  await click

  await expect(cell(page, 'A1')).toHaveText('unsaved')
})

test('restoring one recovery preserves every unselected snapshot', async ({ page }) => {
  await installTauriMock(page, {
    recoveries: [
      { id: 'newest', modified_millis: 2_000 },
      { id: 'older', modified_millis: 1_000 },
    ],
  })
  page.on('dialog', async (dialog) => dialog.accept())
  await page.goto('/')
  await expect(page.locator('.toolbar-status')).toContainText('Restored autosaved recovery')

  const events = await page.evaluate(() =>
    (window as Window & { __RECOVERY_TEST__?: { discardAttempts: string[]; restored: string[] } })
      .__RECOVERY_TEST__
  )
  expect(events?.restored).toEqual(['newest'])
  expect(events?.discardAttempts).toEqual([])
})

test('deferring a startup recovery preserves it while restoring another', async ({ page }) => {
  await installTauriMock(page, {
    recoveries: [
      { id: 'keep-for-later', modified_millis: 2_000 },
      { id: 'restore-me', modified_millis: 1_000 },
    ],
  })
  let confirmation = 0
  page.on('dialog', async (dialog) => {
    if (dialog.type() === 'alert') return dialog.accept()
    confirmation += 1
    if (confirmation === 1) return dialog.dismiss()
    return dialog.accept()
  })
  await page.goto('/')
  await expect(page.locator('.toolbar-status')).toContainText('Restored autosaved recovery')

  const events = await page.evaluate(() =>
    (window as Window & { __RECOVERY_TEST__?: { discardAttempts: string[]; restored: string[] } })
      .__RECOVERY_TEST__
  )
  expect(events?.discardAttempts).toEqual([])
  expect(events?.restored).toEqual(['restore-me'])
})

test('replacement cleanup failure retains identity and Save retries cleanup', async ({ page }) => {
  await installTauriMock(page, { discardFailures: 1, discardFailuresAfter: 1 })
  await page.goto('/')
  await expect(cell(page, 'A1')).toBeVisible()
  await enterCellText(page, 'A1', 'replace-me')

  page.once('dialog', async (dialog) => dialog.accept())
  await page.locator('.menu-bar button').filter({ hasText: /^File$/ }).click()
  await page.getByRole('button', { name: 'New Workbook' }).click()
  await expect(page.locator('.toolbar-status')).toContainText('Replacement succeeded, but recovery cleanup failed')
  await expect(page.locator('.toolbar-status')).toContainText('Save Workbook to retry')

  await page.locator('.menu-bar button').filter({ hasText: /^File$/ }).click()
  await page.getByRole('button', { name: 'Save Workbook' }).click()
  await expect(page.locator('.toolbar-status')).toContainText('Saved mock-workbook.900sheets')
  const attempts = await page.evaluate(() =>
    (window as Window & { __RECOVERY_TEST__?: { discardAttempts: string[] } })
      .__RECOVERY_TEST__?.discardAttempts ?? []
  )
  expect(attempts).toHaveLength(4)
  expect(attempts[1]).toBe(attempts[2])
  expect(attempts[3]).not.toBe(attempts[2])
})

test('save cleanup failure is visible and retryable under the same recovery identity', async ({ page }) => {
  await installTauriMock(page, { discardFailures: 1, discardFailuresAfter: 1 })
  await page.goto('/')
  await expect(cell(page, 'A1')).toBeVisible()
  await enterCellText(page, 'A1', 'save-me')

  await page.locator('.menu-bar button').filter({ hasText: /^File$/ }).click()
  await page.getByRole('button', { name: 'Save Workbook' }).click()
  await expect(page.locator('.toolbar-status')).toContainText('Workbook saved, but recovery cleanup failed')
  await expect(page.locator('.toolbar-status')).toContainText('Save Workbook to retry')

  await page.locator('.menu-bar button').filter({ hasText: /^File$/ }).click()
  await page.getByRole('button', { name: 'Save Workbook' }).click()
  await expect(page.locator('.toolbar-status')).toContainText('Saved mock-workbook.900sheets')
  const attempts = await page.evaluate(() =>
    (window as Window & { __RECOVERY_TEST__?: { discardAttempts: string[] } })
      .__RECOVERY_TEST__?.discardAttempts ?? []
  )
  expect(attempts).toHaveLength(4)
  expect(attempts[1]).toBe(attempts[2])
  expect(attempts[3]).not.toBe(attempts[2])
})

test('delete active sheet undo redo save and reopen does not resurrect stale metadata', async ({ page }) => {
  await openWorkbook(page)
  await page.locator('button.sheet-tab-add').click()
  await expect(page.getByRole('button', { name: 'Sheet3', exact: true })).toHaveClass(/active/)

  await page.locator('.menu-bar button').filter({ hasText: /^Data$/ }).click()
  await page.getByRole('button', { name: 'Named Ranges...' }).click()
  await page.getByLabel('Name', { exact: true }).fill('TransientRange')
  await page.getByRole('button', { name: 'Add Named Range' }).click()
  await expect(page.getByText('TransientRange', { exact: true })).toBeVisible()
  await page.getByRole('button', { name: 'Close' }).click()

  await page.locator('button.sheet-tab-delete[title="Delete sheet"]').click()
  await expect(page.getByRole('button', { name: 'Sheet3', exact: true })).toHaveCount(0)

  await page.keyboard.press('Control+Z')
  await expect(page.getByRole('button', { name: 'Sheet3', exact: true })).toBeVisible()
  await page.getByRole('button', { name: 'Sheet3', exact: true }).click()
  await page.locator('.menu-bar button').filter({ hasText: /^Data$/ }).click()
  await page.getByRole('button', { name: 'Named Ranges...' }).click()
  await expect(page.getByText('TransientRange', { exact: true })).toBeVisible()
  await page.getByRole('button', { name: 'Close' }).click()

  await page.keyboard.press('Control+Y')
  await expect(page.getByRole('button', { name: 'Sheet3', exact: true })).toHaveCount(0)

  await page.locator('.menu-bar button').filter({ hasText: /^File$/ }).click()
  await page.getByRole('button', { name: 'Save Workbook' }).click()
  await expect(page.locator('.toolbar-status')).toContainText('Saved mock-workbook.900sheets')
  await page.locator('.menu-bar button').filter({ hasText: /^File$/ }).click()
  await page.getByRole('button', { name: 'New Workbook' }).click()
  await page.locator('.menu-bar button').filter({ hasText: /^File$/ }).click()
  await page.getByRole('button', { name: 'Open 900Sheets Workbook...' }).click()

  await expect(page.getByRole('button', { name: 'Sheet3', exact: true })).toHaveCount(0)
  await page.locator('.menu-bar button').filter({ hasText: /^Data$/ }).click()
  await page.getByRole('button', { name: 'Named Ranges...' }).click()
  await expect(page.getByText('TransientRange', { exact: true })).toHaveCount(0)
})

test('comment drafts cannot follow cell or sheet selection changes', async ({ page }) => {
  await openWorkbook(page)

  await page.locator('.menu-bar button').filter({ hasText: /^Insert$/ }).click()
  await page.getByRole('button', { name: 'Comment...' }).click()
  const commentInput = page.locator('textarea.panel-input')
  await expect(commentInput).toBeVisible()
  await commentInput.fill('draft for A1')

  await page.locator('.result-row').filter({ hasText: 'B1' }).click()
  await expect(commentInput).toHaveCount(0)

  await page.locator('.menu-bar button').filter({ hasText: /^Insert$/ }).click()
  await page.getByRole('button', { name: 'Comment...' }).click()
  await expect(page.locator('textarea.panel-input')).toHaveValue('existing B1 comment')
  await page.locator('textarea.panel-input').fill('draft for Sheet1 B1')

  const sheet2 = page.getByRole('button', { name: 'Sheet2', exact: true })
  await sheet2.evaluate((button: HTMLButtonElement) => button.click())
  await expect(page.locator('textarea.panel-input')).toHaveCount(0)
  await expect(sheet2).toHaveClass(/active/)

  await page.locator('.menu-bar button').filter({ hasText: /^Insert$/ }).click()
  await page.getByRole('button', { name: 'Comment...' }).click()
  await expect(page.locator('textarea.panel-input')).toHaveValue('')
})

for (const viewport of [{ width: 800, height: 500 }, { width: 1024, height: 768 }, { width: 1280, height: 720 }]) {
  test(`workbook controls remain usable at ${viewport.width}x${viewport.height}`, async ({ page }, testInfo) => {
    await page.setViewportSize(viewport)
    await openWorkbook(page)
    for (const locator of [page.locator('.workbook-header'), page.locator('.sheet-tabs'), page.locator('.status-bar'), page.getByRole('button', { name: 'Open', exact: true }), page.getByRole('button', { name: 'Save', exact: true })]) {
      const box = await locator.boundingBox()
      expect(box).not.toBeNull()
      expect(box!.x).toBeGreaterThanOrEqual(0)
      expect(box!.y).toBeGreaterThanOrEqual(0)
      expect(box!.x + box!.width).toBeLessThanOrEqual(viewport.width)
      expect(box!.y + box!.height).toBeLessThanOrEqual(viewport.height)
    }
    expect(await page.locator('.grid-container').evaluate((grid) => grid.clientHeight)).toBeGreaterThan(viewport.height - 240)
    if (viewport.width >= 1024) {
      expect(await page.locator('.format-toolbar').evaluate((toolbar) => toolbar.scrollWidth <= toolbar.clientWidth)).toBe(true)
    }
    await page.getByRole('button', { name: 'Zoom in', exact: true }).click()
    await expect(page.locator('.zoom-value')).toHaveText('110%')
    await page.getByTitle('Reset zoom to 100%').click()
    await expect(page.locator('.zoom-value')).toHaveText('100%')
    await page.locator('button[title="Data tools"]').click()
    await page.locator('.toolbar-menu-item').filter({ hasText: /^Find$/ }).click()
    const panel = await page.getByRole('dialog').boundingBox()
    expect(panel!.x + panel!.width).toBeLessThanOrEqual(viewport.width)
    expect(panel!.y + panel!.height).toBeLessThanOrEqual(viewport.height)
    await page.getByRole('button', { name: 'Close', exact: true }).click()
    await page.screenshot({ path: testInfo.outputPath(`900sheets-ui-${viewport.width}.png`) })
  })
}

test('format controls follow selection and undo instead of retaining the last chosen value', async ({ page }) => {
  await openWorkbook(page)
  await enterCellText(page, 'A1', '123.45')
  await cell(page, 'A1').click()
  const numberFormat = page.getByRole('combobox', { name: 'Number format', exact: true })
  await numberFormat.selectOption('#,##0.00')
  await page.getByRole('button', { name: 'Bold', exact: true }).click()
  await expect(page.getByRole('button', { name: 'Bold', exact: true })).toHaveAttribute('aria-pressed', 'true')
  await page.getByRole('spinbutton', { name: 'Font size', exact: true }).fill('18')
  await page.getByRole('spinbutton', { name: 'Font size', exact: true }).press('Tab')
  await expect(cell(page, 'A1')).toHaveCSS('font-size', '18px')
  await cell(page, 'B1').click()
  await expect(numberFormat).toHaveValue('')
  await expect(page.getByRole('button', { name: 'Bold', exact: true })).toHaveAttribute('aria-pressed', 'false')
  await expect(page.getByRole('spinbutton', { name: 'Font size', exact: true })).toHaveValue('13')
  await cell(page, 'A1').click()
  await expect(numberFormat).toHaveValue('#,##0.00')
  await expect(page.getByRole('spinbutton', { name: 'Font size', exact: true })).toHaveValue('18')
  await page.keyboard.press('Control+Z')
  await expect(page.getByRole('spinbutton', { name: 'Font size', exact: true })).toHaveValue('13')
  await expect(page.getByRole('button', { name: 'Bold', exact: true })).toHaveAttribute('aria-pressed', 'true')
})

test('local first-run template editing and save state work with browser networking offline', async ({ page, context }) => {
  await installTauriMock(page, { showFirstRun: true })
  const externalRequests: string[] = []
  page.on('request', (request) => {
    if (!request.url().startsWith('http://127.0.0.1:1422/') && !request.url().startsWith('data:')) externalRequests.push(request.url())
  })
  await page.goto('/')
  await expect(page.getByRole('dialog')).toBeVisible()
  await context.setOffline(true)
  await page.locator('.template-card').first().click()
  await expect(page.locator('.save-state')).toHaveText('Unsaved changes')
  await page.getByRole('button', { name: 'Save', exact: true }).click()
  await expect(page.locator('.workbook-name')).toHaveText('mock-workbook.900sheets')
  await expect(page.locator('.save-state')).toHaveText('Saved to this computer')
  const formula = page.getByRole('textbox', { name: 'Formula bar', exact: true })
  await formula.fill('An offline draft')
  await expect(page.locator('.save-state')).toHaveText('Unsaved changes')
  await page.getByRole('button', { name: 'Save', exact: true }).click()
  await expect(page.locator('.save-state')).toHaveText('Saved to this computer')
  await expect(cell(page, 'A1')).toHaveText('An offline draft')
  expect(externalRequests).toEqual([])
})

async function useClipboardReadback(page: Page, crlf = false) {
  await page.evaluate((crlf) => {
    let text = ''
    Object.defineProperty(navigator, 'clipboard', { configurable: true, value: {
      writeText: async (value: string) => { text = value },
      readText: async () => crlf ? text.replace(/\n/g, '\r\n') : text,
    } })
  }, crlf)
}

test('renaming refreshes the selected formula and copied references after an unrelated edit', async ({ page }) => {
  await installTauriMock(page, {
    incrementalBatch: true,
    initialCells: { '0:0': '=Sheet1!B1', '0:1': '1', '1:1': '2' },
  })
  await page.goto('/')
  const formula = page.getByRole('textbox', { name: 'Formula bar', exact: true })
  await expect(formula).toHaveValue('=Sheet1!B1')
  await useClipboardReadback(page)
  await page.getByRole('button', { name: 'Sheet1', exact: true }).dblclick({ delay: 80 })
  const rename = page.locator('.sheet-rename-input')
  await expect(rename).toBeVisible()
  await rename.fill('Renamed')
  await rename.press('Enter')
  await expect(page.getByRole('button', { name: 'Renamed', exact: true })).toBeVisible()
  await expect(formula).toHaveValue('=Renamed!B1')

  const reads = await page.evaluate(() => (window as any).__COMMAND_COUNTS__.get_sheet_data)
  await enterCellText(page, 'D1', '5')
  await cell(page, 'A1').click()
  await expect(formula).toHaveValue('=Renamed!B1')
  await page.keyboard.press('Control+C')
  await expect(page.locator('.toolbar-status')).toContainText('Copied A1')
  expect(await page.evaluate(() => navigator.clipboard.readText())).toBe('=Renamed!B1')
  expect(await page.evaluate(() => (window as any).__COMMAND_COUNTS__.get_sheet_data)).toBe(reads)
  await cell(page, 'A2').click()
  await page.keyboard.press('Control+V')
  await expect(page.locator('.toolbar-status')).toContainText('Pasted 1 cell')
  await expect(cell(page, 'A2')).toHaveText('=Renamed!B2')
})

test('a failed read after rename can be retried without losing rewritten formulas', async ({ page }) => {
  await installTauriMock(page, { initialCells: { '0:0': '=Sheet1!B1', '0:1': '1' } })
  await page.goto('/')
  const formula = page.getByRole('textbox', { name: 'Formula bar', exact: true })
  await expect(formula).toHaveValue('=Sheet1!B1')
  await page.evaluate(() => {
    const runtime = (window as any).__TAURI_INTERNALS__
    const invoke = runtime.invoke
    let failNextRead = false
    runtime.invoke = async (command: string, args: unknown) => {
      if (command === 'get_sheet_data' && failNextRead) {
        failNextRead = false
        throw new Error('injected rename refresh failure')
      }
      const result = await invoke(command, args)
      if (command === 'rename_sheet') failNextRead = true
      return result
    }
  })
  await page.getByRole('button', { name: 'Sheet1', exact: true }).dblclick({ delay: 80 })
  const rename = page.locator('.sheet-rename-input')
  await expect(rename).toBeVisible()
  await rename.fill('Renamed')
  await rename.press('Enter')
  await expect(page.getByRole('button', { name: 'Renamed', exact: true })).toBeVisible()
  await expect(page.getByRole('alert')).toContainText('injected rename refresh failure')
  await page.keyboard.press('x')
  await page.keyboard.press('Enter')
  await page.getByRole('button', { name: 'Retry loading sheet' }).click()
  await expect(formula).toHaveValue('=Renamed!B1')
  const counts = await page.evaluate(() => (window as any).__COMMAND_COUNTS__)
  expect(counts.rename_sheet).toBe(1)
  expect(counts.batch_set_cells ?? 0).toBe(0)
})

for (const [sheet, other] of [['Sheet1', 'Sheet2'], ['Sheet2', 'Sheet1']]) {
  test(`double-click renames ${sheet} during a slow sheet read`, async ({ page }) => {
    await installTauriMock(page, { sheetDataDelayMsById: { 0: 400, 1: 400 } })
    await page.goto('/')
    await expect(page.locator('.toolbar-status')).toContainText('New workbook')
    await page.getByRole('button', { name: sheet, exact: true }).dblclick({ delay: 80 })
    const rename = page.getByRole('textbox', { name: 'Rename sheet' })
    await expect(rename).toBeFocused()
    await rename.fill('Renamed')
    await rename.press('Enter')
    await expect(page.getByRole('button', { name: 'Renamed', exact: true })).toHaveAttribute('aria-pressed', 'true')
    await expect(page.getByRole('button', { name: other, exact: true })).toBeVisible()
    await expect(page.getByRole('button', { name: sheet, exact: true })).toHaveCount(0)
    expect(await page.evaluate(() => (window as any).__COMMAND_COUNTS__.rename_sheet)).toBe(1)
  })
}

for (const delay of [0, 400]) {
  test(`double-click near the right edge of a tab opens rename without deleting it (${delay} ms read)`, async ({ page }) => {
    await installTauriMock(page, { sheetDataDelayMsById: { 1: delay } })
    await page.goto('/')
    await expect(page.locator('.toolbar-status')).toContainText('New workbook')
    const tab = page.getByRole('button', { name: 'Sheet2', exact: true })
    const box = await tab.boundingBox()
    if (!box) throw new Error('Second tab is missing')
    await page.mouse.dblclick(box.x + box.width - 7, box.y + box.height / 2, { delay: 80 })
    const rename = page.getByRole('textbox', { name: 'Rename sheet' })
    await expect(rename).toBeFocused()
    await expect(rename).toHaveValue('Sheet2')
    await rename.press('Escape')
    await expect(tab).toHaveAttribute('aria-pressed', 'true')
    const counts = await page.evaluate(() => (window as any).__COMMAND_COUNTS__)
    expect(counts.delete_sheet ?? 0).toBe(0)
    expect(counts.rename_sheet ?? 0).toBe(0)
  })
}

test('formula copy rebases mixed references even when system clipboard reads succeed', async ({ page }) => {
  await openWorkbook(page)
  await useClipboardReadback(page)
  await cell(page, 'B2').click()
  const formula = page.getByRole('textbox', { name: 'Formula bar', exact: true })
  await formula.fill('=A1+$B2+C$3+$D$4+LOG10(A1)+"A1"')
  await formula.press('Enter')
  await cell(page, 'B2').click()
  await page.keyboard.press('Control+C')
  await expect(page.locator('.toolbar-status')).toContainText('Copied B2')
  await cell(page, 'C3').click()
  await page.keyboard.press('Control+V')
  await expect(cell(page, 'C3')).toHaveText('=B2+$B3+D$3+$D$4+LOG10(B2)+"A1"')
  await expect(cell(page, 'B2')).toHaveText('=A1+$B2+C$3+$D$4+LOG10(A1)+"A1"')
})

// Hold the first read until the test releases it. Later pastes read normally.
async function startDelayedPaste(page: Page, action: 'copy' | 'cut', denied = false) {
  const other = denied ? 'different' : '7'
  await installTauriMock(page, {
    initialCells: { '0:0': '7', '0:1': 'destination', '0:2': other, '0:3': '=C1' },
  })
  await page.goto('/')
  await expect(cell(page, 'A1')).toHaveText('7')
  await page.evaluate((denied) => {
    let text = ''
    let first = true
    Object.defineProperty(navigator, 'clipboard', { configurable: true, value: {
      writeText: async (value: string) => { text = value },
      readText: () => {
        if (!first) return Promise.resolve(text)
        first = false
        const captured = text
        return new Promise<string>((resolve, reject) => {
          ;(window as any).__RELEASE_CLIPBOARD_READ__ = () => denied ? reject(new Error('Read denied')) : resolve(captured)
        })
      },
    } })
  }, denied)
  await cell(page, 'A1').click()
  await page.keyboard.press(action === 'cut' ? 'Control+X' : 'Control+C')
  await expect(page.locator('.toolbar-status')).toContainText(action === 'cut' ? 'Cut ready' : 'Copied A1')
  await cell(page, 'B1').click()
  await page.keyboard.press('Control+V')
  await expect.poll(() => page.evaluate(() => typeof (window as any).__RELEASE_CLIPBOARD_READ__)).toBe('function')
}

async function releasePasteWithoutWrites(page: Page) {
  const counts = await page.evaluate(() => {
    const state = window as any
    const before = state.__COMMAND_COUNTS__.begin_workbook_transaction ?? 0
    state.__RELEASE_CLIPBOARD_READ__()
    // By the next frame the read continuation and synchronous mock transactions have settled.
    return new Promise<{ before: number; after: number }>((resolve) => requestAnimationFrame(() => resolve({
      before, after: state.__COMMAND_COUNTS__.begin_workbook_transaction ?? 0,
    })))
  })
  expect(await page.evaluate(() => (window as any).__MOVE_CALLS__)).toEqual([])
  expect(counts.after).toBe(counts.before)
  await expect(cell(page, 'A1')).toHaveText('7')
}

for (const mode of ['denied read', 'equal text'] as const) {
  test(`delayed paste cannot consume a later cut after ${mode}`, async ({ page }) => {
    const value = mode === 'equal text' ? '7' : 'different'
    await startDelayedPaste(page, 'copy', mode === 'denied read')
    await cell(page, 'C1').click()
    await page.keyboard.press('Control+X')
    await expect(page.locator('.toolbar-status')).toContainText('Cut ready')
    await releasePasteWithoutWrites(page)
    await expect(cell(page, 'B1')).toHaveText('destination')
    await expect(cell(page, 'C1')).toHaveText(value)

    await cell(page, 'B1').click()
    await page.keyboard.press('Control+V')
    await expect(page.locator('.toolbar-status')).toContainText('Moved 1 cell')
    await expect(cell(page, 'B1')).toHaveText(value)
    await expect(cell(page, 'C1')).toHaveText('')
    expect(await page.evaluate(() => (window as any).__MOVE_CALLS__.map((move: any) => move.source)))
      .toEqual([[{ row: 0, col: 2, value }]])
  })
}

test('delayed paste preserves a committed destination edit and a deliberate retry works', async ({ page }) => {
  await startDelayedPaste(page, 'cut')
  await page.keyboard.press('9')
  await page.locator('input.cell-input').press('Enter')
  await expect(cell(page, 'B1')).toHaveText('9')
  await expect.poll(() => page.evaluate(() => (window as any).__COMMAND_COUNTS__.commit_workbook_transaction)).toBe(1)
  await releasePasteWithoutWrites(page)
  await expect(cell(page, 'B1')).toHaveText('9')
  await expect(page.locator('.toolbar-status')).toContainText('Paste canceled after a newer edit')
  await cell(page, 'B1').click()
  await page.keyboard.press('Control+V')
  await expect(page.locator('.toolbar-status')).toContainText('Moved 1 cell')
  await expect(cell(page, 'A1')).toHaveText('')
  await expect(cell(page, 'B1')).toHaveText('7')
})

for (const editor of ['inline editor', 'formula bar'] as const) {
  test(`delayed paste preserves a newer ${editor} draft`, async ({ page }) => {
    await startDelayedPaste(page, 'cut')
    const draft = editor === 'inline editor'
      ? page.locator('input.cell-input')
      : page.getByRole('textbox', { name: 'Formula bar', exact: true })
    if (editor === 'inline editor') await page.keyboard.press('9')
    else await draft.fill('9')
    await expect(draft).toHaveValue('9')
    await releasePasteWithoutWrites(page)
    await expect(draft).toHaveValue('9')
    await draft.press('Enter')
    await expect(cell(page, 'B1')).toHaveText('9')
  })
}

test('a later paste supersedes a delayed paste even when its destination already matches', async ({ page }) => {
  await startDelayedPaste(page, 'copy')
  await cell(page, 'C1').click()
  await page.keyboard.press('Control+V')
  await expect(page.locator('.toolbar-status')).toContainText('Pasted 1 cell')
  await releasePasteWithoutWrites(page)
  await expect(cell(page, 'B1')).toHaveText('destination')
  await expect(cell(page, 'C1')).toHaveText('7')
})

test('cut keeps the source until paste succeeds and the complete move undoes together', async ({ page }) => {
  await openWorkbook(page)
  await useClipboardReadback(page)
  await enterCellText(page, 'A1', 'move-me')
  await cell(page, 'A1').click()
  await page.keyboard.press('Control+X')
  await expect(page.locator('.toolbar-status')).toContainText('Cut ready')
  await expect(cell(page, 'A1')).toHaveText('move-me')
  await cell(page, 'B1').click()
  await page.keyboard.press('Control+V')
  await expect(cell(page, 'B1')).toHaveText('move-me')
  await expect(cell(page, 'A1')).toHaveText('')
  await page.keyboard.press('Control+Z')
  await expect(cell(page, 'A1')).toHaveText('move-me')
  await expect(cell(page, 'B1')).toHaveText('')
})

test('a cut paste backend failure restores source and destination and allows retry', async ({ page }) => {
  await openWorkbook(page)
  await useClipboardReadback(page)
  await enterCellText(page, 'A1', 'keep-me')
  await enterCellText(page, 'B1', 'existing')
  await cell(page, 'A1').click()
  await page.keyboard.press('Control+X')
  await expect(page.locator('.toolbar-status')).toContainText('Cut ready')
  await page.evaluate(() => {
    const runtime = (window as any).__TAURI_INTERNALS__
    const original = runtime.invoke
    let failNextBatch = true
    runtime.invoke = async (command: string, args: Record<string, unknown>) => {
      const result = await original(command, args)
      if (command === 'move_cells' && failNextBatch) {
        failNextBatch = false
        throw new Error('injected paste failure after applying cells')
      }
      return result
    }
  })
  await cell(page, 'B1').click()
  await page.keyboard.press('Control+V')
  await expect(page.locator('.toolbar-status')).toContainText(/no cells changed/i)
  await expect(cell(page, 'A1')).toHaveText('keep-me')
  await expect(cell(page, 'B1')).toHaveText('existing')
  await page.keyboard.press('Control+V')
  await expect(cell(page, 'B1')).toHaveText('keep-me')
  await expect(cell(page, 'A1')).toHaveText('')
})

test('overlapping cut ranges preserve all destination values in order', async ({ page }) => {
  await openWorkbook(page)
  await useClipboardReadback(page)
  await enterCellText(page, 'A1', 'first')
  await enterCellText(page, 'A2', 'second')
  const goTo = page.getByRole('textbox', { name: 'Go to cell or range' })
  await goTo.fill('A1:A2')
  await goTo.press('Enter')
  await page.keyboard.press('Control+X')
  await expect(page.locator('.toolbar-status')).toContainText('Cut ready')
  await cell(page, 'A2').click()
  await page.keyboard.press('Control+V')
  await expect(cell(page, 'A1')).toHaveText('')
  await expect(cell(page, 'A2')).toHaveText('first')
  await expect(cell(page, 'A3')).toHaveText('second')
})

test('a move waits for commit before refreshing and sends blanks in row-major order', async ({ page }) => {
  await installTauriMock(page, { initialCells: { '0:0': 'first', '2:0': 'third' } })
  await page.goto('/')
  await expect(cell(page, 'A1')).toHaveText('first')
  await useClipboardReadback(page, true)
  const goTo = page.getByRole('textbox', { name: 'Go to cell or range' })
  await goTo.fill('A1:A3')
  await goTo.press('Enter')
  await page.keyboard.press('Control+X')
  await expect(page.locator('.toolbar-status')).toContainText('Cut ready')
  await page.evaluate(() => {
    const runtime = (window as any).__TAURI_INTERNALS__
    const original = runtime.invoke
    runtime.invoke = async (command: string, args: Record<string, unknown>) => {
      if (command === 'commit_workbook_transaction') {
        await new Promise<void>((resolve) => { (window as any).__RELEASE_MOVE_COMMIT__ = resolve })
      }
      return original(command, args)
    }
  })
  await cell(page, 'A2').click()
  await page.keyboard.press('Control+V')
  await expect.poll(() => page.evaluate(() => typeof (window as any).__RELEASE_MOVE_COMMIT__)).toBe('function')
  await expect(cell(page, 'A1')).toHaveText('first')
  await expect(cell(page, 'A2')).toHaveText('')
  await page.evaluate(() => (window as any).__RELEASE_MOVE_COMMIT__())
  await expect(page.locator('.toolbar-status')).toContainText('Moved 3 cells')
  await expect(cell(page, 'A1')).toHaveText('')
  await expect(cell(page, 'A2')).toHaveText('first')
  await expect(cell(page, 'A3')).toHaveText('')
  await expect(cell(page, 'A4')).toHaveText('third')
  expect(await page.evaluate(() => (window as any).__MOVE_CALLS__)).toEqual([{
    sheetId: 0, sourceStableSheetId: '1',
    source: [
      { row: 0, col: 0, value: 'first' },
      { row: 1, col: 0, value: '' },
      { row: 2, col: 0, value: 'third' },
    ], destinationRow: 1, destinationCol: 0,
  }])
})

test('moving a label updates dependent formulas and survives undo, redo, and reopening', async ({ page }) => {
  await installTauriMock(page, {
    initialCells: { '0:0': 'Budget', '0:2': '=A1', '0:3': '=D2' },
    moveRewrites: [{ row: 0, col: 2, value: '=B1' }],
  })
  await page.goto('/')
  await expect(cell(page, 'A1')).toHaveText('Budget')
  await useClipboardReadback(page)
  await cell(page, 'A1').click()
  await page.keyboard.press('Control+X')
  await cell(page, 'B1').click()
  await page.keyboard.press('Control+V')
  await expect(page.locator('.toolbar-status')).toContainText('Moved 1 cell')
  await expect(cell(page, 'B1')).toHaveText('Budget')
  await expect(cell(page, 'C1')).toHaveText('=B1')
  await expect(cell(page, 'D1')).toHaveText('=D2')
  expect(await page.evaluate(() => (window as any).__MOVE_CALLS__)).toEqual([{
    sheetId: 0, sourceStableSheetId: '1',
    source: [{ row: 0, col: 0, value: 'Budget' }], destinationRow: 0, destinationCol: 1,
  }])
  await page.keyboard.press('Control+Z')
  await expect(cell(page, 'A1')).toHaveText('Budget')
  await expect(cell(page, 'C1')).toHaveText('=A1')
  await page.keyboard.press('Control+Y')
  await expect(cell(page, 'C1')).toHaveText('=B1')
  await page.keyboard.press('Control+S')
  await expect(page.locator('.toolbar-status')).toContainText('Saved')
  await page.getByRole('button', { name: 'Open', exact: true }).click()
  await expect(page.locator('.toolbar-status')).toContainText('Opened')
  await expect(cell(page, 'B1')).toHaveText('Budget')
  await expect(cell(page, 'C1')).toHaveText('=B1')
})

for (const [index, title, formulaCell, formula] of [
  [0, 'School Budget', 'D3', '=B3-C3'],
  [1, 'Small Business Accounts', 'F3', '=D3-E3'],
  [2, 'Community Project Plan', 'G3', '=E3-F3'],
  [3, 'Household Plan', 'D3', '=B3-C3'],
] as const) {
  test(`cut moves the title in the ${title} template without changing formulas`, async ({ page }) => {
    await installTauriMock(page, { showFirstRun: true })
    await page.goto('/')
    await page.locator('.template-card').nth(index).click()
    await expect(cell(page, 'A1')).toHaveText(title)
    await expect(cell(page, formulaCell)).toHaveText(formula)
    await useClipboardReadback(page)
    await cell(page, 'A1').click()
    await page.keyboard.press('Control+X')
    await expect(page.locator('.toolbar-status')).toContainText('Cut ready')
    await cell(page, 'B1').click()
    await page.keyboard.press('Control+V')
    await expect(page.locator('.toolbar-status')).toContainText('Moved 1 cell')
    await expect(cell(page, 'A1')).toHaveText('')
    await expect(cell(page, 'B1')).toHaveText(title)
    await expect(cell(page, formulaCell)).toHaveText(formula)
  })
}

test('moving a formula keeps its external target and refreshes the selected formula bar', async ({ page }) => {
  await installTauriMock(page, { initialCells: { '0:0': '=C1', '0:2': 'target', '2:2': '=C1' } })
  await page.goto('/')
  await expect(cell(page, 'A1')).toHaveText('=C1')
  await useClipboardReadback(page)
  await cell(page, 'A1').click()
  await page.keyboard.press('Control+X')
  await cell(page, 'B1').click()
  await page.keyboard.press('Control+V')
  await expect(page.locator('.toolbar-status')).toContainText('Moved 1 cell')
  await expect(cell(page, 'B1')).toHaveText('=C1')
  await expect(page.getByRole('textbox', { name: 'Formula bar', exact: true })).toHaveValue('=C1')
  await expect(cell(page, 'C3')).toHaveText('=C1')
})

test('cross-sheet cut is rejected without sending a move', async ({ page }) => {
  await openWorkbook(page)
  await useClipboardReadback(page)
  await enterCellText(page, 'A1', 'source')
  await cell(page, 'A1').click()
  await page.keyboard.press('Control+X')
  await expect(page.locator('.toolbar-status')).toContainText('Cut ready')
  await page.getByRole('button', { name: 'Sheet2', exact: true }).click()
  await cell(page, 'B1').click()
  await page.keyboard.press('Control+V')
  await expect(page.locator('.toolbar-status')).toContainText('only within the original sheet')
  expect(await page.evaluate(() => (window as any).__MOVE_CALLS__)).toEqual([])
  await page.getByRole('button', { name: 'Sheet1', exact: true }).click()
  await expect(cell(page, 'A1')).toHaveText('source')
})

test('invalid move destination is rejected before the native transaction', async ({ page }) => {
  await installTauriMock(page, { initialCells: { '0:0': 'Blocked' } })
  await page.goto('/')
  await expect(cell(page, 'A1')).toHaveText('Blocked')
  await useClipboardReadback(page)
  await cell(page, 'B1').click()
  await page.locator('.menu-bar button').filter({ hasText: /^Data$/ }).click()
  await page.getByRole('button', { name: 'Data Validation...' }).click()
  await page.getByLabel('Rule type').selectOption('List')
  await page.getByLabel('Allowed values').fill('Allowed')
  await page.getByRole('button', { name: 'Save Rule' }).click()
  await page.getByRole('button', { name: 'Close' }).click()
  await cell(page, 'A1').click()
  await page.keyboard.press('Control+X')
  await cell(page, 'B1').click()
  await page.keyboard.press('Control+V')
  await expect(page.locator('.toolbar-status')).toContainText('Value must be one of')
  expect(await page.evaluate(() => (window as any).__MOVE_CALLS__)).toEqual([])
  await expect(cell(page, 'A1')).toHaveText('Blocked')
  await expect(cell(page, 'B1')).toHaveText('')
})

test('overlap validates the final nonblank value in a required source cell', async ({ page }) => {
  await installTauriMock(page, {
    initialCells: { '0:0': 'first', '1:0': 'second' },
    initialNativeMetadata: { sheet_states: { '1': { validationRules: [{
      id: 'required', label: 'Required',
      range: { startRow: 1, startCol: 0, endRow: 1, endCol: 0 },
      validation: { validation_type: 'List', operator: 'Between', formula1: null, formula2: null,
        source: 'first,second', allow_blank: false, show_dropdown: true, error_style: 'Stop',
        error_title: null, error_message: null, prompt_title: null, prompt_message: null },
    }] } } },
  })
  await page.goto('/')
  await page.getByRole('button', { name: 'Open', exact: true }).click()
  await expect(page.locator('.toolbar-status')).toContainText('Opened')
  await useClipboardReadback(page)
  const goTo = page.getByRole('textbox', { name: 'Go to cell or range' })
  await goTo.fill('A1:A2')
  await goTo.press('Enter')
  await page.keyboard.press('Control+X')
  await cell(page, 'A2').click()
  await page.keyboard.press('Control+V')
  await expect(page.locator('.toolbar-status')).toContainText('Moved 2 cells')
  await expect(cell(page, 'A1')).toHaveText('')
  await expect(cell(page, 'A2')).toHaveText('first')
  await expect(cell(page, 'A3')).toHaveText('second')
  expect(await page.evaluate(() => (window as any).__MOVE_CALLS__.length)).toBe(1)
})

test('a failed post-commit move refresh can be retried without moving twice', async ({ page }) => {
  await installTauriMock(page, { initialCells: { '0:0': 'source' } })
  await page.goto('/')
  await expect(cell(page, 'A1')).toHaveText('source')
  await useClipboardReadback(page)
  await cell(page, 'A1').click()
  await page.keyboard.press('Control+X')
  await page.evaluate(() => {
    const runtime = (window as any).__TAURI_INTERNALS__
    const invoke = runtime.invoke
    let failNextRead = false
    runtime.invoke = async (command: string, args: Record<string, unknown>) => {
      if (command === 'get_sheet_data' && failNextRead) {
        failNextRead = false
        throw new Error('injected move refresh failure')
      }
      const result = await invoke(command, args)
      if (command === 'commit_workbook_transaction') failNextRead = true
      return result
    }
  })
  await cell(page, 'B1').click()
  await page.keyboard.press('Control+V')
  await expect(page.getByRole('alert')).toContainText('Cells moved.')
  await expect(page.getByRole('alert')).toContainText('injected move refresh failure')
  await page.getByRole('button', { name: 'Retry loading sheet' }).click()
  await expect(cell(page, 'A1')).toHaveText('')
  await expect(cell(page, 'B1')).toHaveText('source')
  expect(await page.evaluate(() => (window as any).__MOVE_CALLS__.length)).toBe(1)
})

test('cut rejects a changed source without erasing the newer edit', async ({ page }) => {
  await openWorkbook(page)
  await useClipboardReadback(page)
  await enterCellText(page, 'A1', 'original')
  await cell(page, 'A1').click()
  await page.keyboard.press('Control+X')
  await expect(page.locator('.toolbar-status')).toContainText('Cut ready')
  await enterCellText(page, 'A1', 'newer')
  await cell(page, 'B1').click()
  await page.keyboard.press('Control+V')
  await expect(page.locator('.toolbar-status')).toContainText('cut source changed')
  await expect(cell(page, 'A1')).toHaveText('newer')
  await expect(cell(page, 'B1')).toHaveText('')
})

test('cut rejects a replacement row even when its value matches the deleted source', async ({ page }) => {
  await installTauriMock(page, { initialCells: { '1:0': '7', '2:0': '7', '0:2': '=A3' } })
  await page.goto('/')
  await useClipboardReadback(page)
  await cell(page, 'A2').click()
  await page.keyboard.press('Control+X')
  await expect(page.locator('.toolbar-status')).toContainText('Cut ready')
  await page.evaluate(() => {
    const runtime = (window as any).__TAURI_INTERNALS__
    const invoke = runtime.invoke
    runtime.invoke = async (command: string, args: Record<string, unknown>) => {
      if (command === 'edit_sheet_structure' && args.operation === 'delete_row' && args.index === 1) {
        // Simulate A3 sliding into A2 with an identical value and its own dependent.
        await invoke('set_cell', { sheetId: 0, row: 2, col: 0, value: '' })
        await invoke('set_cell', { sheetId: 0, row: 0, col: 2, value: '=A2' })
        return null
      }
      return invoke(command, args)
    }
  })
  await page.locator('.menu-bar button').filter({ hasText: /^Insert$/ }).click()
  await page.getByRole('button', { name: 'Delete Row', exact: true }).click()
  await expect(cell(page, 'C1')).toHaveText('=A2')
  await cell(page, 'B2').click()
  await page.keyboard.press('Control+V')
  await expect(page.locator('.toolbar-status')).toContainText('cut source changed')
  await expect(cell(page, 'A2')).toHaveText('7')
  await expect(cell(page, 'B2')).toHaveText('')
  await expect(cell(page, 'C1')).toHaveText('=A2')
  expect(await page.evaluate(() => (window as any).__MOVE_CALLS__)).toEqual([])
})

test('undo invalidates a cut without turning it into a plain paste', async ({ page }) => {
  await openWorkbook(page)
  await useClipboardReadback(page)
  await enterCellText(page, 'A1', 'keep')
  await enterCellText(page, 'C1', 'unrelated')
  await cell(page, 'A1').click()
  await page.keyboard.press('Control+X')
  await expect(page.locator('.toolbar-status')).toContainText('Cut ready')
  await page.keyboard.press('Control+Z')
  await expect(cell(page, 'C1')).toHaveText('')
  await cell(page, 'B1').click()
  await page.keyboard.press('Control+V')
  await expect(page.locator('.toolbar-status')).toContainText('cut source changed')
  await expect(cell(page, 'A1')).toHaveText('keep')
  await expect(cell(page, 'B1')).toHaveText('')
  expect(await page.evaluate(() => (window as any).__MOVE_CALLS__)).toEqual([])
})

test('cut rejects a Goal Seek input write even if the new value has the same digits', async ({ page }) => {
  await installTauriMock(page, { initialCells: { '0:0': '=A2+1', '1:0': '123' } })
  await page.goto('/')
  await useClipboardReadback(page)
  await cell(page, 'A2').click()
  await page.keyboard.press('Control+X')
  await expect(page.locator('.toolbar-status')).toContainText('Cut ready')
  await page.evaluate(() => {
    const runtime = (window as any).__TAURI_INTERNALS__
    const invoke = runtime.invoke
    runtime.invoke = async (command: string, args: Record<string, unknown>) => {
      if (command === 'goal_seek_cmd') {
        return { success: true, input_value: 123, achieved_value: 124, iterations: 0 }
      }
      return invoke(command, args)
    }
  })
  await page.locator('.menu-bar button').filter({ hasText: /^Tools$/ }).click()
  await page.getByRole('button', { name: 'Goal Seek...', exact: true }).click()
  await page.getByLabel('Target value', { exact: true }).fill('124')
  await page.getByRole('button', { name: 'Run Goal Seek' }).click()
  await expect(page.locator('.toolbar-status')).toContainText('Goal seek applied')
  await page.getByRole('button', { name: 'Close', exact: true }).click()
  await cell(page, 'B2').click()
  await page.keyboard.press('Control+V')
  await expect(page.locator('.toolbar-status')).toContainText('cut source changed')
  await expect(cell(page, 'A2')).toHaveText('123')
  await expect(cell(page, 'B2')).toHaveText('')
  expect(await page.evaluate(() => (window as any).__MOVE_CALLS__)).toEqual([])
})

test('a source changed outside the loaded view is rejected at the native move', async ({ page }) => {
  await installTauriMock(page, { initialCells: { '0:0': 'original' } })
  await page.goto('/')
  await expect(cell(page, 'A1')).toHaveText('original')
  await useClipboardReadback(page)
  await cell(page, 'A1').click()
  await page.keyboard.press('Control+X')
  await expect(page.locator('.toolbar-status')).toContainText('Cut ready')
  await page.evaluate(() => {
    const runtime = (window as any).__TAURI_INTERNALS__
    const original = runtime.invoke
    let injected = false
    runtime.invoke = async (command: string, args: Record<string, unknown>) => {
      if (command === 'begin_workbook_transaction' && !injected) {
        injected = true
        await original('set_cell', { sheetId: 0, row: 0, col: 0, value: 'newer' })
      }
      return original(command, args)
    }
  })
  await cell(page, 'B1').click()
  await page.keyboard.press('Control+V')
  await expect(page.locator('.toolbar-status')).toContainText('cut source changed')
  expect(await page.evaluate(() => (window as any).__MOVE_CALLS__.length)).toBe(1)
  await expect(cell(page, 'A1')).toHaveText('newer')
  await expect(cell(page, 'B1')).toHaveText('')
})

test('structural edits reject named range metadata before dispatch and preserve it', async ({ page }) => {
  await openWorkbook(page)
  await enterCellText(page, 'A1', 'retained')
  await page.locator('.menu-bar button').filter({ hasText: /^Data$/ }).click()
  await page.getByRole('button', { name: 'Named Ranges...' }).click()
  await page.getByLabel('Name', { exact: true }).fill('Revenue')
  await page.getByRole('button', { name: 'Add Named Range' }).click()
  await expect(page.getByText('Revenue', { exact: true })).toBeVisible()
  await page.getByRole('button', { name: 'Close', exact: true }).click()
  await page.evaluate(() => {
    const runtime = (window as any).__TAURI_INTERNALS__
    const original = runtime.invoke
    ;(window as any).__STRUCTURE_CALLS__ = []
    runtime.invoke = async (command: string, args: Record<string, unknown>) => {
      if (command === 'edit_sheet_structure') (window as any).__STRUCTURE_CALLS__.push(args)
      return original(command, args)
    }
  })
  for (const action of ['Insert Row Above', 'Delete Row', 'Insert Column Left', 'Delete Column']) {
    await page.locator('.menu-bar button').filter({ hasText: /^Insert$/ }).click()
    await page.getByRole('button', { name: action, exact: true }).click()
    await expect(page.locator('.toolbar-status')).toContainText('cannot preserve these features yet')
  }
  expect(await page.evaluate(() => (window as any).__STRUCTURE_CALLS__)).toEqual([])
  await expect(cell(page, 'A1')).toHaveText('retained')
  await page.locator('.menu-bar button').filter({ hasText: /^Data$/ }).click()
  await page.getByRole('button', { name: 'Named Ranges...' }).click()
  await expect(page.getByText('Revenue', { exact: true })).toBeVisible()
})

test('structural edits show the backend rejection message when comments cannot be preserved', async ({ page }) => {
  await openWorkbook(page)
  await enterCellText(page, 'A1', 'retained')
  for (const action of ['Insert Row Above', 'Delete Row', 'Insert Column Left', 'Delete Column']) {
    await page.locator('.menu-bar button').filter({ hasText: /^Insert$/ }).click()
    await page.getByRole('button', { name: action, exact: true }).click()
    await expect(page.locator('.toolbar-status')).toContainText('cannot preserve yet')
    await expect(page.locator('.toolbar-status')).toContainText('comments')
  }
  await expect(cell(page, 'A1')).toHaveText('retained')
})

test('structural commands flush the formula bar draft before changing coordinates', async ({ page }) => {
  await openWorkbook(page)
  await page.evaluate(() => {
    const runtime = (window as any).__TAURI_INTERNALS__
    const original = runtime.invoke
    ;(window as any).__EDIT_ORDER__ = []
    runtime.invoke = async (command: string, args: Record<string, unknown>) => {
      if (command === 'batch_set_cells' || command === 'edit_sheet_structure') {
        ;(window as any).__EDIT_ORDER__.push({ command, args })
      }
      if (command === 'edit_sheet_structure') return null
      return original(command, args)
    }
  })
  await page.getByRole('textbox', { name: 'Formula bar', exact: true }).fill('draft before insertion')
  await page.locator('.menu-bar button').filter({ hasText: /^Insert$/ }).click()
  await page.getByRole('button', { name: 'Insert Row Above', exact: true }).click()
  await expect(page.locator('.toolbar-status')).toContainText('Inserted row above')
  const edits = await page.evaluate(() => (window as any).__EDIT_ORDER__)
  expect(edits.map((entry: { command: string }) => entry.command)).toEqual(['batch_set_cells', 'edit_sheet_structure'])
  expect(edits[0].args.changes).toEqual([{ row: 0, col: 0, value: 'draft before insertion' }])
})

test('a failed startup recovery remains available after opening a blank workbook', async ({ page }) => {
  await installTauriMock(page, { recoveries: [{ id: 'failed-restore', modified_millis: 2_000 }], recoveryRestoreFails: true })
  page.on('dialog', async (dialog) => dialog.accept())
  await page.goto('/')
  await expect(cell(page, 'A1')).toBeVisible()
  const events = await page.evaluate(() => (window as any).__RECOVERY_TEST__)
  expect(events.restored).toEqual(['failed-restore'])
  expect(events.discardAttempts).not.toContain('failed-restore')
})

test('unsafe partial-range references are rejected by the native move without changing cells', async ({ page }) => {
  await installTauriMock(page, {
    initialCells: { '0:0': 'source', '0:2': '=SUM(A1:A2)' },
    moveError: 'Cannot move part of a referenced range',
  })
  await page.goto('/')
  await expect(cell(page, 'A1')).toHaveText('source')
  await useClipboardReadback(page)
  await cell(page, 'A1').click()
  await page.keyboard.press('Control+X')
  await cell(page, 'B1').click()
  await page.keyboard.press('Control+V')
  await expect(page.locator('.toolbar-status')).toContainText('Cannot move part of a referenced range')
  await expect(cell(page, 'A1')).toHaveText('source')
  await expect(cell(page, 'B1')).toHaveText('')
  await expect(cell(page, 'C1')).toHaveText('=SUM(A1:A2)')
  expect(await page.evaluate(() => (window as any).__MOVE_CALLS__.length)).toBe(1)
})

test('deleting the active sheet commits its draft before sheet indexes change', async ({ page }) => {
  await openWorkbook(page)
  await page.evaluate(() => {
    const runtime = (window as any).__TAURI_INTERNALS__
    const original = runtime.invoke
    ;(window as any).__DELETE_ORDER__ = []
    runtime.invoke = async (command: string, args: Record<string, unknown>) => {
      if (command === 'batch_set_cells' || command === 'delete_sheet') {
        ;(window as any).__DELETE_ORDER__.push({ command, args })
      }
      return original(command, args)
    }
  })
  await page.getByRole('textbox', { name: 'Formula bar', exact: true }).fill('draft belongs to deleted sheet')
  await page.locator('button.sheet-tab-delete[title="Delete sheet"]').click()
  await expect(page.getByRole('button', { name: 'Sheet1', exact: true })).toHaveCount(0)
  const edits = await page.evaluate(() => (window as any).__DELETE_ORDER__)
  expect(edits.map((entry: { command: string }) => entry.command)).toEqual(['batch_set_cells', 'delete_sheet'])
  expect(edits[0].args).toEqual({ sheetId: 0, sheetStableId: '1', changes: [{ row: 0, col: 0, value: 'draft belongs to deleted sheet' }] })
})

test('selection statistics and numeric conditional rules use evaluated values before display formatting', async ({ page }) => {
  await installTauriMock(page, {
    sheetDataById: { '0': { '0:0': '=SUM(B1:C1)', '0:1': '10', '0:2': '20', '0:3': 'text', '0:4': '0012', '0:5': '=1/0' } },
    cellEvaluations: {
      '0:0': { numeric_value: 30, display: '$30.00' },
      '0:1': { numeric_value: 10, display: '1,000%' },
      '0:2': { numeric_value: 20, display: '20.00' },
      '0:3': { numeric_value: null, display: 'text' },
      '0:4': { numeric_value: null, display: '0012' },
      '0:5': { numeric_value: null, display: '#DIV/0!' },
    },
  })
  await page.goto('/')
  await expect(cell(page, 'A1')).toHaveText('$30.00')
  await expect(cell(page, 'A1')).toHaveCSS('text-align', 'right')
  await expect(cell(page, 'E1')).toHaveCSS('text-align', 'left')
  await expect(page.locator('.status-bar')).toContainText('Sum 30')
  await page.getByRole('textbox', { name: 'Go to cell or range' }).fill('A1:F1')
  await page.getByRole('textbox', { name: 'Go to cell or range' }).press('Enter')
  await expect(page.locator('.status-bar')).toContainText('Count 6')
  await expect(page.locator('.status-bar')).toContainText('Sum 60')
  await expect(page.locator('.status-bar')).toContainText('Avg 20')
  await page.locator('.menu-bar button').filter({ hasText: /^Format$/ }).click()
  await page.getByRole('button', { name: 'Conditional Formatting...' }).click()
  await page.getByRole('textbox', { name: 'Value', exact: true }).fill('25')
  await page.getByRole('button', { name: 'Save Live Rule' }).click()
  await expect(page.locator('.toolbar-status')).toContainText('Saved conditional rule')
  await page.getByRole('button', { name: 'Close', exact: true }).click()
  await expect(cell(page, 'A1')).toHaveCSS('background-color', 'rgb(254, 243, 199)')
  await expect(cell(page, 'B1')).not.toHaveCSS('background-color', 'rgb(254, 243, 199)')
  await expect(cell(page, 'E1')).not.toHaveCSS('background-color', 'rgb(254, 243, 199)')
  await expect(cell(page, 'F1')).not.toHaveCSS('background-color', 'rgb(254, 243, 199)')
})

test('successful workbook replacements clear undo and redo controls', async ({ page }) => {
  await openWorkbook(page)
  const undo = page.getByTitle('Undo (Ctrl+Z)', { exact: true })
  const redo = page.getByTitle('Redo (Ctrl+Y)', { exact: true })
  await enterCellText(page, 'A1', 'first')
  await enterCellText(page, 'A1', 'second')
  await undo.click()
  await expect(redo).toBeEnabled()
  await page.getByRole('button', { name: 'Save', exact: true }).click()
  await expect(page.locator('.save-state')).toHaveText('Saved to this computer')
  await page.getByRole('button', { name: 'Open', exact: true }).click()
  await expect(page.locator('.toolbar-status')).toContainText('Opened')
  await expect(undo).toBeDisabled()
  await expect(redo).toBeDisabled()
  await enterCellText(page, 'B1', 'new session')
  await expect(undo).toBeEnabled()
  page.once('dialog', (dialog) => dialog.accept())
  await page.locator('.menu-bar button').filter({ hasText: /^File$/ }).click()
  await page.locator('.app-menu').getByRole('button', { name: 'New Workbook' }).click()
  await expect(page.locator('.toolbar-status')).toContainText('New workbook')
  await expect(undo).toBeDisabled()
  await expect(redo).toBeDisabled()
})

test('formatting an empty cell remains visible in controls before entering data', async ({ page }) => {
  await openWorkbook(page)
  const bold = page.getByRole('button', { name: 'Bold', exact: true })
  await bold.click()
  await expect(bold).toHaveAttribute('aria-pressed', 'true')
  await cell(page, 'B1').click()
  await expect(bold).toHaveAttribute('aria-pressed', 'false')
  await cell(page, 'A1').click()
  await expect(bold).toHaveAttribute('aria-pressed', 'true')
  await page.getByRole('button', { name: 'Save', exact: true }).click()
  await expect(page.locator('.save-state')).toHaveText('Saved to this computer')
  await page.getByRole('button', { name: 'Open', exact: true }).click()
  await expect(bold).toHaveAttribute('aria-pressed', 'true')
  await expect(cell(page, 'A1')).toHaveText('')
})

test('Replace All sends Unicode options, reports changed cells, and undoes as one action', async ({ page }) => {
  await openWorkbook(page)
  await installFindReplaceMock(page)
  const formula = page.getByRole('textbox', { name: 'Formula bar', exact: true })
  await formula.fill('猫 猫 dog')
  await formula.press('Enter')
  await expect(cell(page, 'A1')).toHaveText('猫 猫 dog')
  await page.locator('.menu-bar button').filter({ hasText: /^Edit$/ }).click()
  await page.getByRole('button', { name: 'Find and Replace...' }).click()
  await page.getByLabel('Find', { exact: true }).fill('猫')
  await page.getByLabel('Replace with').fill('🐈')
  await page.getByLabel('Match case').check()
  await page.getByRole('button', { name: 'Preview', exact: true }).click()
  await page.getByRole('button', { name: 'Replace All' }).click()
  await expect(page.locator('.toolbar-status')).toContainText('Updated 1 cell (all occurrences)')
  await expect(cell(page, 'A1')).toHaveText('🐈 🐈 dog')
  const calls = await page.evaluate(() => (window as any).__FIND_REPLACE_CALLS__)
  expect(calls.find((call: any) => call.command === 'replace_in_sheet_cmd').args).toMatchObject({
    sheetId: 0, sheetStableId: '1', find: '猫', replace: '🐈', matchCase: true,
    expected: { count: 1, hidden_count: 0 }, target: null,
  })
  await page.getByRole('button', { name: 'Close', exact: true }).click()
  await page.getByTitle('Undo (Ctrl+Z)', { exact: true }).click()
  await expect(cell(page, 'A1')).toHaveText('猫 猫 dog')
  await page.getByTitle('Redo (Ctrl+Y)', { exact: true }).click()
  await expect(cell(page, 'A1')).toHaveText('🐈 🐈 dog')
})

test('Edit menu undo and redo restore cell content and dismiss the menu', async ({ page }) => {
  await openWorkbook(page)
  await enterCellText(page, 'A1', 'first')
  await enterCellText(page, 'A1', 'second')
  const edit = page.locator('.menu-bar button').filter({ hasText: /^Edit$/ })
  await edit.click()
  await expect(edit).toHaveAttribute('aria-expanded', 'true')
  await page.locator('.app-menu').getByRole('button', { name: /^Undo/ }).click()
  await expect(cell(page, 'A1')).toHaveText('first')
  await expect(edit).toHaveAttribute('aria-expanded', 'false')
  await edit.click()
  await page.locator('.app-menu').getByRole('button', { name: /^Redo/ }).click()
  await expect(cell(page, 'A1')).toHaveText('second')
  await expect(edit).toHaveAttribute('aria-expanded', 'false')
})

test('application menus switch, dismiss, and open keyboard help', async ({ page }) => {
  await openWorkbook(page)
  const file = page.locator('.menu-bar button').filter({ hasText: /^File$/ })
  const help = page.locator('.menu-bar button').filter({ hasText: /^Help$/ })
  await file.click()
  await expect(file).toHaveAttribute('aria-expanded', 'true')
  await expect(page.locator('.app-menu')).toContainText('New Workbook')
  await help.click()
  await expect(file).toHaveAttribute('aria-expanded', 'false')
  await expect(help).toHaveAttribute('aria-expanded', 'true')
  await expect(page.locator('.app-menu')).toContainText('Keyboard Shortcuts')
  await cell(page, 'A1').click()
  await expect(help).toHaveAttribute('aria-expanded', 'false')
  await expect(page.locator('.app-menu')).toHaveCount(0)
  await help.click()
  await page.locator('.app-menu').getByRole('button', { name: 'Keyboard Shortcuts' }).click()
  await expect(page.getByRole('heading', { name: 'Keyboard Shortcuts' })).toBeVisible()
  await expect(page.getByText('Ctrl+Z', { exact: true })).toBeVisible()
  await page.getByRole('button', { name: 'Close', exact: true }).click()
  await expect(page.getByRole('heading', { name: 'Keyboard Shortcuts' })).toHaveCount(0)
})

test('native chart definitions restore inert previews and discard legacy markup', async ({ page }) => {
  const definition = { range: { startRow: 0, endRow: 2, startCol: 0, endCol: 1 }, config: { title: 'Sales', chart_type: 'Column', series: [{ name: 'Sales', x_column: 0, y_column: 1, color: null }], header_row: 0, data_start_row: 1, data_end_row: 2, x_axis_label: 'Month', y_axis_label: 'Sales', legend_position: 'Bottom' } }
  await installTauriMock(page, { initialNativeMetadata: { sheet_states: { '1': { chartDefinition: definition, chartPreviewExists: true }, '2': { chartSvg: '<svg><text>legacy sentinel</text></svg>' } } } })
  await page.goto('/')
  await expect(page.locator('button.cell[aria-label^="A1,"]')).toBeVisible()
  const openChart = async () => {
    await page.getByRole('button', { name: /^Analyze/ }).click()
    await page.locator('.toolbar-popover').getByRole('button', { name: 'Chart', exact: true }).click()
  }
  await page.keyboard.press('Control+O')
  await expect(page.locator('.toolbar-status')).toContainText('Opened')
  await openChart()
  await expect(page.getByAltText('Chart preview')).toHaveAttribute('src', /^data:image\/svg\+xml/)
  await expect.poll(() => page.getByAltText('Chart preview').evaluate((image: HTMLImageElement) => image.complete && image.naturalWidth > 0 && image.naturalHeight > 0)).toBe(true)
  await expect(page.locator('.chart-preview svg')).toHaveCount(0)
  await page.getByRole('button', { name: 'Close' }).click()
  await page.getByRole('button', { name: 'Sheet2', exact: true }).click()
  await openChart()
  await expect(page.getByText('The saved chart preview is unavailable.', { exact: false })).toBeVisible()
  await expect(page.getByText('legacy sentinel')).toHaveCount(0)
  await page.getByRole('button', { name: 'Close' }).click()
  await page.getByRole('button', { name: 'Sheet1', exact: true }).click()
  await openChart()
  await expect(page.getByAltText('Chart preview')).toBeVisible()
  await page.getByRole('button', { name: 'Close' }).click()
  await page.locator('.menu-bar button').filter({ hasText: /^File$/ }).click()
  await page.getByRole('button', { name: 'Save Workbook' }).click()
  await expect(page.locator('.toolbar-status')).toContainText('Saved')
  const saved = await page.evaluate(() => (window as any).__RECOVERY_TEST__.nativeSaves.at(-1))
  expect(saved.sheet_states['1'].chartDefinition).toEqual(definition)
  expect(JSON.stringify(saved)).not.toContain('chartSvg')
  await page.keyboard.press('Control+O')
  await expect(page.locator('.toolbar-status')).toContainText('Opened')
  await openChart()
  await expect(page.getByAltText('Chart preview')).toBeVisible()
  const calls = await page.evaluate(() => (window as any).__RECOVERY_TEST__.charts)
  expect(calls.length).toBeGreaterThanOrEqual(3)
  expect(calls.at(-1).config).toEqual(definition.config)
})

// Rust tests own ordering and formula evaluation. Return the two reordered rows
// here to check the native request, transaction, refresh and undo boundaries.
async function openSortFixture(page: Page, failure?: 'sort' | 'refresh' | 'edit' | 'unchanged') {
  await installTauriMock(page, {
    gateFirstBatch: failure === 'edit', batchFailures: failure === 'edit' ? 1 : 0,
    initialCells: {
      '1:1': 'Category', '1:2': 'Remaining',
      '2:1': 'Alpha', '2:2': '4', '3:1': 'Zulu', '3:2': '12',
    },
  })
  await page.goto('/')
  await expect(cell(page, 'B2')).toHaveText('Category')
  await page.evaluate((failure) => {
    const state = window as any
    const runtime = state.__TAURI_INTERNALS__
    const invoke = runtime.invoke
    state.__SORT_CALLS__ = []
    let failRead = false
    runtime.invoke = async (command: string, args: Record<string, unknown>) => {
      if (command === 'get_sheet_data' && failRead) {
        failRead = false
        throw new Error('injected sort refresh failure')
      }
      if (command !== 'sort_data') return invoke(command, args)
      state.__SORT_CALLS__.push(args)
      if (failure === 'sort' && state.__SORT_CALLS__.length === 1) throw new Error('Choose a different sort column.')
      if (failure === 'unchanged') return false
      failRead = failure === 'refresh'
      for (const [row, col, value] of [[2, 1, 'Zulu'], [2, 2, '12'], [3, 1, 'Alpha'], [3, 2, '4']]) {
        await invoke('set_cell', { sheetId: args.sheetId, row, col, value })
      }
      return true
    }
  }, failure)
}

async function selectSortRange(page: Page, address: string, compact = false) {
  const nameBox = page.getByRole('textbox', { name: 'Go to cell or range' })
  await nameBox.fill(address)
  await nameBox.press('Enter')
  if (compact) await page.getByTitle('Data tools', { exact: true }).click()
  else await page.locator('.menu-bar button').filter({ hasText: /^Data$/ }).click()
  await page.getByRole('button', { name: 'Sort Range...', exact: true }).click()
  return page.getByRole('dialog', { name: 'Sort Range' })
}

test('Sort Range uses the chosen column and order, excludes a header and undoes once', async ({ page }) => {
  await page.setViewportSize({ width: 1024, height: 768 })
  await openSortFixture(page)
  const dialog = await selectSortRange(page, 'C4:B2')
  await expect(dialog).toContainText('B2:C4')
  await expect(dialog).toContainText('3 data rows')
  const column = dialog.getByRole('combobox', { name: 'Sort by' })
  await expect(column).toHaveValue('B')
  await dialog.getByLabel('My data has headers').check()
  await expect(dialog).toContainText('2 data rows')
  await column.selectOption({ label: 'C · Remaining' })
  await dialog.getByRole('combobox', { name: 'Order' }).selectOption({ label: 'Descending' })
  await dialog.getByRole('button', { name: 'Sort', exact: true }).click()
  await expect(dialog).toHaveCount(0)
  expect(await page.evaluate(() => (window as any).__SORT_CALLS__)).toEqual([{
    sheetId: 0, ascending: false, range: { sort_col: 2, start_row: 2, end_row: 3, start_col: 1, end_col: 2 },
  }])
  await expect(cell(page, 'B2')).toHaveText('Category')
  await expect(cell(page, 'B3')).toHaveText('Zulu')
  await page.keyboard.press('Control+z')
  await expect(cell(page, 'B3')).toHaveText('Alpha')
  await expect(page.getByTitle('Undo (Ctrl+Z)')).toBeDisabled()
})

test('Sort Range compact controls handle wide ranges, invalid choices and cancellation', async ({ page }) => {
  await page.setViewportSize({ width: 800, height: 500 })
  await openWorkbook(page)
  const dialog = await selectSortRange(page, 'B1:XFD2', true)
  const sort = dialog.getByRole('button', { name: 'Sort', exact: true })
  const input = dialog.getByRole('textbox', { name: 'Sort by' })
  await expect(dialog.locator('option')).toHaveCount(2)
  await input.fill('A')
  await expect(sort).toBeDisabled()
  await input.fill('xfd')
  await expect(sort).toBeEnabled()
  await expect(sort).toBeInViewport()
  await expect(dialog.getByRole('combobox', { name: 'Order' })).toBeInViewport()
  await dialog.getByLabel('My data has headers').check()
  await expect(sort).toBeDisabled()
  await page.keyboard.press('Escape')
  await expect(dialog).toHaveCount(0)
  await selectSortRange(page, 'A1:XFD1000000')
  await expect(dialog.getByRole('alert')).toContainText('200,000')
  await expect(sort).toBeDisabled()
  await dialog.getByRole('button', { name: 'Cancel' }).click()
  await expect(dialog).toHaveCount(0)
  expect(await page.evaluate(() => (window as any).__COMMAND_COUNTS__.begin_workbook_transaction ?? 0)).toBe(0)
})

test('Sort Range shows a rejected operation and allows a deliberate retry', async ({ page }) => {
  await openSortFixture(page, 'sort')
  const dialog = await selectSortRange(page, 'B3:C4')
  const sort = dialog.getByRole('button', { name: 'Sort', exact: true })
  await sort.click()
  await expect(dialog.getByRole('alert')).toContainText('Choose a different sort column.')
  await expect(cell(page, 'B3')).toHaveText('Alpha')
  await expect(page.getByTitle('Undo (Ctrl+Z)')).toBeDisabled()
  await dialog.getByRole('combobox', { name: 'Sort by' }).selectOption('C')
  await dialog.getByRole('combobox', { name: 'Order' }).selectOption({ label: 'Descending' })
  await sort.click()
  await expect(dialog).toHaveCount(0)
  await expect(cell(page, 'B3')).toHaveText('Zulu')
  await expect(page.getByRole('textbox', { name: 'Formula bar', exact: true })).toHaveValue('Zulu')
  const counts = await page.evaluate(() => (window as any).__COMMAND_COUNTS__)
  expect(counts.abort_workbook_transaction).toBe(1)
  expect(counts.commit_workbook_transaction).toBe(1)
})

test('quick sort uses the first column and retries a failed refresh without sorting twice', async ({ page }) => {
  await openSortFixture(page, 'refresh')
  const nameBox = page.getByRole('textbox', { name: 'Go to cell or range' })
  await nameBox.fill('B3:C4')
  await nameBox.press('Enter')
  await page.locator('.menu-bar button').filter({ hasText: /^Data$/ }).click()
  await page.getByRole('button', { name: 'Sort Descending', exact: true }).click()
  await expect(page.getByRole('alert')).toContainText('Rows sorted.')
  await page.getByRole('button', { name: 'Retry loading sheet' }).click()
  await expect(cell(page, 'B3')).toHaveText('Zulu')
  expect(await page.evaluate(() => (window as any).__SORT_CALLS__)).toEqual([{
    sheetId: 0, ascending: false, range: { sort_col: 1, start_row: 2, end_row: 3, start_col: 1, end_col: 2 },
  }])
})

test('Sort Range can retry after a pending edit fails before dispatch', async ({ page }) => {
  await openSortFixture(page, 'edit')
  await enterCellText(page, 'A1', '7')
  await expect.poll(() => page.evaluate(() => typeof (window as any).__RELEASE_BATCH__)).toBe('function')
  const dialog = await selectSortRange(page, 'B3:C4')
  await dialog.getByRole('combobox', { name: 'Order' }).selectOption({ label: 'Descending' })
  const sort = dialog.getByRole('button', { name: 'Sort', exact: true })
  await sort.click()
  await page.evaluate(() => (window as any).__RELEASE_BATCH__())
  await expect(dialog.getByRole('alert')).toContainText('injected batch failure')
  expect(await page.evaluate(() => (window as any).__SORT_CALLS__)).toHaveLength(0)
  await sort.click()
  await expect(dialog).toHaveCount(0)
  await expect(cell(page, 'B3')).toHaveText('Zulu')
  expect(await page.evaluate(() => (window as any).__SORT_CALLS__)).toHaveLength(1)
})

for (const path of ['quick sort', 'Sort Range'] as const) {
  test(`${path} leaves an already ordered saved workbook unchanged`, async ({ page }) => {
    await openSortFixture(page, 'unchanged')
    await page.keyboard.press('Control+s')
    await expect(page.locator('.save-state')).toHaveText('Saved to this computer')
    await page.clock.install()
    const before = await page.evaluate(() => ({
      reads: (window as any).__COMMAND_COUNTS__.get_sheet_data,
      writes: (window as any).__RECOVERY_TEST__.writes.length,
    }))
    if (path === 'Sort Range') {
      const dialog = await selectSortRange(page, 'B3:C4')
      await dialog.getByRole('button', { name: 'Sort', exact: true }).click()
      await expect(dialog).toHaveCount(0)
    } else {
      const box = page.getByRole('textbox', { name: 'Go to cell or range' })
      await box.fill('B3:C4')
      await box.press('Enter')
      await page.locator('.menu-bar button').filter({ hasText: /^Data$/ }).click()
      await page.getByRole('button', { name: 'Sort Ascending', exact: true }).click()
    }
    await expect(page.locator('.save-state')).toHaveText('Saved to this computer')
    await expect(page.locator('.toolbar-status')).toContainText('already in order')
    await expect(page.getByTitle('Undo (Ctrl+Z)')).toBeDisabled()
    await expect(page.getByTitle('Redo (Ctrl+Y)')).toBeDisabled()
    await expect(page.getByRole('button', { name: 'Retry loading sheet' })).toHaveCount(0)
    await page.clock.fastForward(60_000)
    const after = await page.evaluate(() => ({
      reads: (window as any).__COMMAND_COUNTS__.get_sheet_data,
      writes: (window as any).__RECOVERY_TEST__.writes.length,
      sorts: (window as any).__SORT_CALLS__.length,
    }))
    expect(after).toEqual({ ...before, sorts: 1 })
    let confirmations = 0
    page.on('dialog', async (dialog) => { confirmations++; await dialog.dismiss() })
    await page.keyboard.press('Control+n')
    await expect(page.locator('.toolbar-status')).toContainText('New workbook')
    expect(confirmations).toBe(0)
  })
}

test('unchanged sort preserves dirty history and a pending Cut', async ({ page }) => {
  await openSortFixture(page, 'unchanged')
  await useClipboardReadback(page)
  await enterCellText(page, 'A1', 'first')
  await enterCellText(page, 'A1', 'second')
  await page.getByTitle('Undo (Ctrl+Z)').click()
  await expect(page.getByTitle('Undo (Ctrl+Z)')).toBeEnabled()
  await expect(page.getByTitle('Redo (Ctrl+Y)')).toBeEnabled()
  const saveState = await page.locator('.save-state').innerText()
  await cell(page, 'A1').click()
  await page.keyboard.press('Control+x')
  await expect(page.locator('.toolbar-status')).toContainText('Cut ready')
  const dialog = await selectSortRange(page, 'B3:C4')
  await dialog.getByRole('button', { name: 'Sort', exact: true }).click()
  await expect(page.locator('.toolbar-status')).toContainText('already in order')
  await expect(page.locator('.save-state')).toHaveText(saveState)
  await expect(page.getByTitle('Undo (Ctrl+Z)')).toBeEnabled()
  await expect(page.getByTitle('Redo (Ctrl+Y)')).toBeEnabled()
  await cell(page, 'A2').click()
  await page.keyboard.press('Control+v')
  await expect(page.locator('.toolbar-status')).toContainText('Moved 1 cell')
  await expect(cell(page, 'A1')).toHaveText('')
  await expect(cell(page, 'A2')).toHaveText('first')
})

async function openNumericFilterFixture(page: Page, address = 'A1:A9', failEdit = false) {
  await installTauriMock(page, {
    gateFirstBatch: failEdit, batchFailures: failEdit ? 1 : 0,
    initialCells: {
      '0:0': 'Amount', '1:0': '=600*2', '2:0': '0.5', '3:0': '100.4',
      '4:0': '0', '5:0': '', '6:0': '=1/0', '7:0': 'TRUE', '8:0': '0012',
      '9:0': '=""',
    },
    cellEvaluations: {
      '1:0': { numeric_value: 1200, display: '$1,200.00' },
      '2:0': { numeric_value: 0.5, display: '50%' },
      '3:0': { numeric_value: 100.4, display: '100' },
      '4:0': { numeric_value: 0, display: '0' },
      '5:0': { numeric_value: null, display: '' },
      '6:0': { numeric_value: null, display: '#DIV/0!' },
      '7:0': { numeric_value: null, display: 'TRUE' },
      '8:0': { numeric_value: null, display: '0012' },
      '9:0': { numeric_value: null, display: '' },
    },
  })
  await page.goto('/')
  await expect(cell(page, 'A2')).toHaveText('$1,200.00')
  if (failEdit) {
    await enterCellText(page, 'B1', '7')
    await expect.poll(() => page.evaluate(() => typeof (window as any).__RELEASE_BATCH__)).toBe('function')
  }
  const nameBox = page.getByRole('textbox', { name: 'Go to cell or range' })
  await nameBox.fill(address)
  await nameBox.press('Enter')
  await page.locator('.menu-bar button').filter({ hasText: /^Data$/ }).click()
  await page.getByRole('button', { name: 'Filter...', exact: true }).click()
}

async function expectFilterRows(page: Page, visible: number[], hidden: number[]) {
  for (const row of visible) await expect(cell(page, `A${row}`)).toBeVisible()
  for (const row of hidden) await expect(cell(page, `A${row}`)).toHaveCount(0)
}

test('numeric filters use evaluated numbers and preserve header through undo, redo, save and reopen', async ({ page }) => {
  await openNumericFilterFixture(page)
  await page.getByLabel('First row is headers').check()
  await page.getByLabel('Condition').selectOption('GreaterThan')
  await page.getByLabel('Value', { exact: true }).fill('100')
  await page.getByRole('button', { name: 'Apply Filter' }).click()
  await expectFilterRows(page, [1, 2, 4], [3, 5, 6, 7, 8, 9])
  await expect(page.getByRole('dialog')).toContainText('2 of 8 data rows matched')
  await expect(page.getByRole('dialog')).toContainText('Greater than "100"')

  await page.getByRole('button', { name: 'Close' }).click()
  await page.keyboard.press('Control+Z')
  await expectFilterRows(page, [1, 2, 3, 4, 5, 6, 7, 8, 9], [])
  await page.keyboard.press('Control+Y')
  await expectFilterRows(page, [1, 2, 4], [3, 5, 6, 7, 8, 9])
  await page.locator('.menu-bar button').filter({ hasText: /^File$/ }).click()
  await page.getByRole('button', { name: 'Save Workbook' }).click()
  await expect(page.locator('.toolbar-status')).toContainText('Saved mock-workbook.900sheets')
  await page.locator('.menu-bar button').filter({ hasText: /^File$/ }).click()
  await page.getByRole('button', { name: 'New Workbook' }).click()
  await page.locator('.menu-bar button').filter({ hasText: /^File$/ }).click()
  await page.getByRole('button', { name: 'Open 900Sheets Workbook...' }).click()
  await expectFilterRows(page, [1, 2, 4], [3, 5, 6, 7, 8, 9])
  await page.locator('.menu-bar button').filter({ hasText: /^Data$/ }).click()
  await page.getByRole('button', { name: 'Filter...', exact: true }).click()
  await page.getByRole('button', { name: 'Clear Filter' }).click()
  await expectFilterRows(page, [1, 2, 3, 4, 5, 6, 7, 8, 9], [])
})

test('numeric filters distinguish zero from blank and reject invalid thresholds without changing the filter', async ({ page }) => {
  await openNumericFilterFixture(page)
  await page.getByLabel('First row is headers').check()
  await page.getByLabel('Condition').selectOption('LessThan')
  const value = page.getByLabel('Value', { exact: true })
  await value.fill('1')
  await page.getByRole('button', { name: 'Apply Filter' }).click()
  await expectFilterRows(page, [1, 3, 5], [2, 4, 6, 7, 8, 9])
  for (const invalid of ['', 'not a number', '1e999', '0x10']) {
    await value.fill(invalid)
    await page.getByRole('button', { name: 'Apply Filter' }).click()
    await expect(page.getByRole('dialog').getByRole('alert')).toContainText('finite number')
    await expectFilterRows(page, [1, 3, 5], [2, 4, 6, 7, 8, 9])
    await expect(page.getByText('Active filter:', { exact: false })).toContainText('"1"')
  }
  await value.fill('+.5')
  await page.getByRole('button', { name: 'Apply Filter' }).click()
  await expectFilterRows(page, [1, 5], [2, 3, 4, 6, 7, 8, 9])
  await expect(page.getByRole('dialog').getByRole('alert')).toHaveCount(0)
})

test('Filter uses the displayed text for empty formulas and text comparisons', async ({ page }) => {
  await openNumericFilterFixture(page, 'A1:A10')
  const dialog = page.getByRole('dialog', { name: 'Filter Rows' })
  const condition = dialog.getByLabel('Condition')
  const apply = dialog.getByRole('button', { name: 'Apply Filter' })
  await condition.selectOption({ label: 'Is empty' })
  await expect(dialog.getByPlaceholder('Filter value')).toHaveCount(0)
  await apply.click()
  await expectFilterRows(page, [1, 6, 10], [2, 3, 4, 5, 7, 8, 9])
  await condition.selectOption({ label: 'Starts with' })
  await dialog.getByPlaceholder('Filter value').fill('$1,')
  await apply.click()
  await expectFilterRows(page, [1, 2], [3, 4, 5, 6, 7, 8, 9, 10])
})

test('Filter retries in the same dialog after a pending edit fails', async ({ page }) => {
  await openNumericFilterFixture(page, 'A1:A9', true)
  const dialog = page.getByRole('dialog', { name: 'Filter Rows' })
  await dialog.getByLabel('Condition').selectOption({ label: 'Greater than' })
  await dialog.getByPlaceholder('Filter value').fill('100')
  const apply = dialog.getByRole('button', { name: 'Apply Filter' })
  await apply.click()
  await page.evaluate(() => (window as any).__RELEASE_BATCH__())
  await expect(dialog.getByRole('alert')).toContainText('injected batch failure')
  await expectFilterRows(page, [1, 2, 3, 4, 5, 6, 7, 8, 9], [])
  await apply.click()
  await expectFilterRows(page, [1, 2, 4], [3, 5, 6, 7, 8, 9])
})

test('Filter supports wide ranges and Remove Duplicates protects hidden rows', async ({ page }) => {
  await page.setViewportSize({ width: 800, height: 500 })
  await openNumericFilterFixture(page, 'A1:JA9')
  const dialog = page.getByRole('dialog', { name: 'Filter Rows' })
  const column = dialog.getByRole('textbox', { name: 'Column' })
  await column.fill('JB')
  await dialog.getByLabel('Condition').selectOption({ label: 'Less than' })
  await dialog.getByPlaceholder('Filter value').fill('1e0')
  const apply = dialog.getByRole('button', { name: 'Apply Filter' })
  await apply.click()
  await expect(dialog.getByRole('alert')).toContainText('column')
  await column.fill('a')
  await apply.click()
  await expectFilterRows(page, [1, 3, 5], [2, 4, 6, 7, 8, 9])
  await dialog.getByRole('button', { name: 'Close' }).click()
  await page.locator('.menu-bar button').filter({ hasText: /^Data$/ }).click()
  await page.getByRole('button', { name: 'Remove Duplicates', exact: true }).click()
  const duplicates = page.getByRole('dialog', { name: 'Remove Duplicates' })
  await expect(duplicates.getByRole('alert')).toContainText('hidden')
  await expect(duplicates.getByRole('button', { name: 'Preview', exact: true })).toBeDisabled()
})

async function openDuplicateFixture(page: Page, mode: 'normal' | 'zero' | 'fail' | 'refresh' = 'normal') {
  await installTauriMock(page, { initialCells: {
    '0:0': 'Name', '0:1': 'Group', '0:2': 'Value',
    '1:0': 'Ada', '1:1': 'A', '1:2': '1', '2:0': 'Ada', '2:1': 'A', '2:2': '1',
    '3:0': 'Ben', '3:1': 'B', '3:2': '2',
  } })
  await page.goto('/')
  await expect(cell(page, 'A1')).toHaveText('Name')
  await page.evaluate((mode) => {
    const state = window as any
    const invoke = state.__TAURI_INTERNALS__.invoke
    state.__DUPLICATE_CALLS__ = []
    let failRead = false
    let failed = false
    state.__TAURI_INTERNALS__.invoke = async (command: string, args: Record<string, unknown>) => {
      if (command === 'get_sheet_data' && failRead) {
        failRead = false
        throw new Error('injected duplicate refresh failure')
      }
      if (command !== 'preview_duplicates' && command !== 'remove_duplicates') return invoke(command, args)
      state.__DUPLICATE_CALLS__.push({ command, args })
      if (command === 'preview_duplicates') return mode === 'zero' ? 0 : 1
      if (mode === 'fail' && !failed) {
        failed = true
        throw new Error('injected duplicate removal failure')
      }
      failRead = mode === 'refresh'
      await invoke('set_cell', { sheetId: args.sheetId, row: 2, col: 0, value: 'Ben' })
      return 1
    }
  }, mode)
}

async function selectDuplicateRange(page: Page, compact = false) {
  const nameBox = page.getByRole('textbox', { name: 'Go to cell or range' })
  await nameBox.fill('A1:C4')
  await nameBox.press('Enter')
  if (compact) await page.getByTitle('Data tools', { exact: true }).click()
  else await page.locator('.menu-bar button').filter({ hasText: /^Data$/ }).click()
  await page.getByRole('button', { name: 'Remove Duplicates', exact: true }).click()
  return page.getByRole('dialog', { name: 'Remove Duplicates' })
}

test('Remove Duplicates previews selected keys and sends the header-excluded range', async ({ page }) => {
  await openDuplicateFixture(page)
  const dialog = await selectDuplicateRange(page)
  const remove = dialog.getByRole('button', { name: 'Remove duplicates', exact: true })
  await expect(remove).toBeDisabled()
  await dialog.getByLabel('My data has headers').check()
  await dialog.getByRole('combobox', { name: 'Compare' }).selectOption('A')
  await dialog.getByRole('button', { name: 'Preview', exact: true }).click()
  await expect(dialog).toContainText('1 duplicate row will be removed.')
  await expect(remove).toBeEnabled()
  await dialog.getByRole('combobox', { name: 'Compare' }).selectOption('custom')
  await expect(remove).toBeDisabled()
  for (const keys of ['A,A', 'A,D', 'A,']) {
    await dialog.getByLabel('Column letters').fill(keys)
    await expect(dialog.getByRole('button', { name: 'Preview', exact: true })).toBeDisabled()
  }
  await dialog.getByLabel('Column letters').fill('A,C')
  await dialog.getByRole('button', { name: 'Preview', exact: true }).click()
  await expect(remove).toBeEnabled()
  await remove.click()
  await expect(dialog).toHaveCount(0)
  await expect(page.locator('.toolbar-status')).toContainText('Removed 1 duplicate row from A1:C4')
  await expect(cell(page, 'A3')).toHaveText('Ben')
  await page.keyboard.press('Control+z')
  await expect(cell(page, 'A3')).toHaveText('Ada')
  await page.keyboard.press('Control+y')
  await expect(cell(page, 'A3')).toHaveText('Ben')
  const calls = await page.evaluate(() => (window as any).__DUPLICATE_CALLS__)
  expect(calls).toEqual([
    { command: 'preview_duplicates', args: { sheetId: 0, sheetStableId: '1', range: { start_row: 1, end_row: 3, start_col: 0, end_col: 2, key_columns: [0] } } },
    { command: 'preview_duplicates', args: { sheetId: 0, sheetStableId: '1', range: { start_row: 1, end_row: 3, start_col: 0, end_col: 2, key_columns: [0, 2] } } },
    { command: 'remove_duplicates', args: { sheetId: 0, sheetStableId: '1', range: { start_row: 1, end_row: 3, start_col: 0, end_col: 2, key_columns: [0, 2] }, expectedCount: 1 } },
  ])
})

test('Remove Duplicates compact preview with no matches and cancellation does not mutate', async ({ page }) => {
  await page.setViewportSize({ width: 800, height: 500 })
  await openDuplicateFixture(page, 'zero')
  const dialog = await selectDuplicateRange(page, true)
  await dialog.getByRole('button', { name: 'Preview', exact: true }).click()
  await expect(dialog).toContainText('No duplicate rows found.')
  await expect(dialog.getByRole('button', { name: 'Remove duplicates', exact: true })).toBeDisabled()
  await dialog.getByRole('button', { name: 'Cancel' }).click()
  expect(await page.evaluate(() => (window as any).__DUPLICATE_CALLS__)).toEqual([
    { command: 'preview_duplicates', args: { sheetId: 0, sheetStableId: '1', range: { start_row: 0, end_row: 3, start_col: 0, end_col: 2, key_columns: [] } } },
  ])
})

test('Remove Duplicates requires a fresh preview after a failed removal', async ({ page }) => {
  await openDuplicateFixture(page, 'fail')
  const dialog = await selectDuplicateRange(page)
  const preview = dialog.getByRole('button', { name: 'Preview', exact: true })
  const remove = dialog.getByRole('button', { name: 'Remove duplicates', exact: true })
  await preview.click()
  await remove.click()
  await expect(dialog.getByRole('alert')).toContainText('injected duplicate removal failure')
  await expect(remove).toBeDisabled()
  await preview.click()
  await remove.click()
  await expect(dialog).toHaveCount(0)
  await expect(page.locator('.toolbar-status')).toContainText('Removed 1 duplicate row')
})

test('Remove Duplicates retries a failed refresh without removing twice', async ({ page }) => {
  await openDuplicateFixture(page, 'refresh')
  const dialog = await selectDuplicateRange(page)
  await dialog.getByRole('button', { name: 'Preview', exact: true }).click()
  await dialog.getByRole('button', { name: 'Remove duplicates', exact: true }).click()
  await expect(page.getByRole('alert')).toContainText('Duplicates removed.')
  await page.getByRole('button', { name: 'Retry loading sheet' }).click()
  await expect(cell(page, 'A3')).toHaveText('Ben')
  const calls = await page.evaluate(() => (window as any).__DUPLICATE_CALLS__)
  expect(calls.filter((call: { command: string }) => call.command === 'remove_duplicates')).toHaveLength(1)
})

async function filterMenuCommand(page: Page, name: string) {
  await page.locator('.menu-bar button').filter({ hasText: /^Data$/ }).click()
  await page.getByRole('button', { name, exact: true }).click()
}

async function clearFilteredSelection(page: Page) {
  await filterMenuCommand(page, 'Clear Filter')
  await expect(page.locator('.toolbar-status')).toContainText('Filter cleared')
}

async function applyOpenFilter(page: Page) {
  const box = page.getByRole('textbox', { name: 'Go to cell or range' })
  await box.fill('A1:B4')
  await box.press('Enter')
  await filterMenuCommand(page, 'Filter...')
  const dialog = page.getByRole('dialog', { name: 'Filter Rows' })
  await dialog.getByLabel('Column').selectOption('0')
  await dialog.getByLabel('Condition').selectOption('Equals')
  await dialog.getByPlaceholder('Filter value').fill('Open')
  await dialog.getByRole('button', { name: 'Apply Filter' }).click()
  await expect(dialog).toContainText('2 of 3 data rows matched')
  await dialog.getByRole('button', { name: 'Close' }).click()
  await expect(cell(page, 'B3')).toHaveCount(0)
}

async function openFilteredSelection(
  page: Page,
  extraCells: Record<string, string> = {},
  batch: Pick<MockOptions, 'gateFirstBatch' | 'batchFailures'> = {},
) {
  await installTauriMock(page, {
    incrementalBatch: true, ...batch,
    initialCells: {
      '0:0': 'Status', '0:1': 'Amount',
      '1:0': 'Open', '1:1': '10',
      '2:0': 'Paid', '2:1': '200',
      '3:0': 'Open', '3:1': '30',
      ...extraCells,
    },
  })
  await page.goto('/')
  await expect(cell(page, 'B3')).toHaveText('200')
  await useClipboardReadback(page)
  await applyOpenFilter(page)
  await cell(page, 'B2').click()
  await page.keyboard.press('Shift+ArrowDown')
  await expect(page.getByRole('textbox', { name: 'Go to cell or range' })).toHaveValue('B2:B4')
}

test('Filtered selection pastes external rows into visible cells in one undo step', async ({ page }) => {
  await openFilteredSelection(page)
  await cell(page, 'B2').click()
  await page.evaluate(() => navigator.clipboard.writeText('11\r\n31\r\n'))
  await page.keyboard.press('Control+v')
  await expect(page.locator('.toolbar-status')).toContainText('Pasted 2 cells')
  await expect(cell(page, 'B2')).toHaveText('11')
  await expect(cell(page, 'B4')).toHaveText('31')
  await expect(page.getByRole('textbox', { name: 'Formula bar', exact: true })).toHaveValue('11')
  expect(await page.evaluate(() => (window as any).__COMMAND_COUNTS__.batch_set_cells)).toBe(1)
  await page.keyboard.press('Control+z')
  await expect(cell(page, 'B2')).toHaveText('10')
  await expect(cell(page, 'B4')).toHaveText('30')
  await expect(cell(page, 'B3')).toHaveCount(0)
  await page.keyboard.press('Control+y')
  await expect(cell(page, 'B4')).toHaveText('31')
  await clearFilteredSelection(page)
  await expect(cell(page, 'B2')).toHaveText('11')
  await expect(cell(page, 'B3')).toHaveText('200')
})

test('Filtered selection keeps a newer formula bar draft when a paste finishes', async ({ page }) => {
  await openFilteredSelection(page, {}, { gateFirstBatch: true })
  await page.evaluate(() => navigator.clipboard.writeText('11\n31'))
  await page.keyboard.press('Control+v')
  await expect.poll(() => page.evaluate(() => typeof (window as any).__RELEASE_BATCH__)).toBe('function')
  const formula = page.getByRole('textbox', { name: 'Formula bar', exact: true })
  await expect(formula).toHaveValue('31')
  await formula.fill('32')
  await page.evaluate(() => (window as any).__RELEASE_BATCH__())
  await expect(page.locator('.toolbar-status')).toContainText('Pasted 2 cells')
  await expect(formula).toHaveValue('32')
  await formula.press('Enter')
  await expect(cell(page, 'B4')).toHaveText('32')
  await clearFilteredSelection(page)
  await expect(cell(page, 'B3')).toHaveText('200')
})

test('Filtered selection rebases formulas from and to their actual visible rows', async ({ page }) => {
  await openFilteredSelection(page, {
    '1:2': '=B2+$B2+B$1+$B$1', '2:2': '=B3*2', '3:2': '=B4+$B4+B$1+$B$1',
  })
  await useClipboardReadback(page, true)
  await cell(page, 'C2').click()
  await page.keyboard.press('Shift+ArrowDown')
  await page.keyboard.press('Control+c')
  await expect(page.locator('.toolbar-status')).toContainText('Copied')
  expect(await page.evaluate(() => navigator.clipboard.readText())).toBe('=B2+$B2+B$1+$B$1\r\n=B4+$B4+B$1+$B$1')
  await cell(page, 'E6').click()
  await page.keyboard.press('Control+v')
  await expect(cell(page, 'E6')).toHaveText('=D6+$B6+D$1+$B$1')
  await expect(cell(page, 'E7')).toHaveText('=D7+$B7+D$1+$B$1')
  await cell(page, 'E6').click()
  await page.keyboard.press('Shift+ArrowDown')
  await page.keyboard.press('Control+c')
  await expect(page.locator('.toolbar-status')).toContainText('Copied E6:E7')
  await cell(page, 'D2').click()
  await page.keyboard.press('Shift+ArrowDown')
  await page.keyboard.press('Control+v')
  await expect(cell(page, 'D2')).toHaveText('=C2+$B2+C$1+$B$1')
  await expect(cell(page, 'D4')).toHaveText('=C4+$B4+C$1+$B$1')
  await clearFilteredSelection(page)
  await expect(cell(page, 'C3')).toHaveText('=B3*2')
  await expect(cell(page, 'D3')).toHaveText('')
})

test('Filtered selection never pastes old system text after a denied clipboard write', async ({ page }) => {
  await openFilteredSelection(page, { '4:2': 'original' })
  await page.evaluate(async () => {
    await navigator.clipboard.writeText('old text')
    navigator.clipboard.writeText = async () => { throw new Error('Write denied') }
  })
  await page.keyboard.press('Control+c')
  await expect(page.locator('.toolbar-status')).toContainText('System clipboard unavailable')
  await cell(page, 'C5').click()
  await page.keyboard.press('Control+v')
  await expect(page.locator('.toolbar-status')).toContainText('Paste canceled')
  await expect(cell(page, 'C5')).toHaveText('original')
  expect(await page.evaluate(() => (window as any).__COMMAND_COUNTS__.batch_set_cells ?? 0)).toBe(0)
  await page.keyboard.press('Control+v')
  await expect(cell(page, 'C5')).toHaveText('old text')
})

test('Filtered selection refuses a paste that would spill past the last selected visible row', async ({ page }) => {
  await openFilteredSelection(page, { '4:1': 'outside' })
  await page.evaluate(() => navigator.clipboard.writeText('11\n31\n51'))
  await page.keyboard.press('Control+v')
  await expect(page.locator('.toolbar-status')).toContainText('too few visible rows')
  expect(await page.evaluate(() => (window as any).__COMMAND_COUNTS__.batch_set_cells ?? 0)).toBe(0)
  await expect(cell(page, 'B2')).toHaveText('10')
  await expect(cell(page, 'B4')).toHaveText('30')
  await expect(cell(page, 'B5')).toHaveText('outside')
})

test('Filtered selection blocks Cut and rejects a move across a hidden destination', async ({ page }) => {
  await openFilteredSelection(page, { '4:2': 'first', '5:2': 'last' })
  await page.keyboard.press('Control+x')
  await expect(page.locator('.toolbar-status')).toContainText(/hidden.*Clear Filter/)
  expect(await page.evaluate(() => navigator.clipboard.readText())).toBe('')
  await cell(page, 'C5').click()
  await page.keyboard.press('Shift+ArrowDown')
  await page.keyboard.press('Control+x')
  await expect(page.locator('.toolbar-status')).toContainText('Cut ready')
  await cell(page, 'B2').click()
  await page.keyboard.press('Control+v')
  await expect(page.locator('.toolbar-status')).toContainText(/destination.*hidden/)
  expect(await page.evaluate(() => (window as any).__MOVE_CALLS__)).toHaveLength(0)
  await expect(cell(page, 'C5')).toHaveText('first')
  await expect(cell(page, 'C6')).toHaveText('last')
  await clearFilteredSelection(page)
  await expect(cell(page, 'B3')).toHaveText('200')
  await cell(page, 'B2').click()
  await page.keyboard.press('Control+v')
  await expect(cell(page, 'B2')).toHaveText('first')
  await expect(cell(page, 'B3')).toHaveText('last')
  await expect(cell(page, 'C5')).toHaveText('')
})

test('Filtered selection cancels an earlier Cut when the next Cut is rejected', async ({ page }) => {
  await openFilteredSelection(page, { '4:2': 'previous' })
  await cell(page, 'C5').click()
  await page.keyboard.press('Control+x')
  await expect(page.locator('.toolbar-status')).toContainText('Cut ready')
  await cell(page, 'B2').click()
  await page.keyboard.press('Shift+ArrowDown')
  await page.keyboard.press('Control+x')
  await expect(page.locator('.toolbar-status')).toContainText('hidden')
  await cell(page, 'D5').click()
  await page.keyboard.press('Control+v')
  await expect(page.locator('.toolbar-status')).toContainText('previous Cut was canceled')
  expect(await page.evaluate(() => (window as any).__MOVE_CALLS__)).toHaveLength(0)
  await expect(cell(page, 'C5')).toHaveText('previous')
  await expect(cell(page, 'D5')).toHaveText('')
})

test('Filtered selection rechecks a pending Cut after its source becomes hidden', async ({ page }) => {
  await openFilteredSelection(page)
  await clearFilteredSelection(page)
  await cell(page, 'B3').click()
  await page.keyboard.press('Control+x')
  await expect(page.locator('.toolbar-status')).toContainText('Cut ready')
  await applyOpenFilter(page)
  await cell(page, 'C5').click()
  await page.keyboard.press('Control+v')
  await expect(page.locator('.toolbar-status')).toContainText(/source.*hidden/)
  expect(await page.evaluate(() => (window as any).__MOVE_CALLS__)).toHaveLength(0)
  await expect(cell(page, 'C5')).toHaveText('')
  await clearFilteredSelection(page)
  await expect(cell(page, 'B3')).toHaveText('200')
})

test('Filtered selection with no visible cells blocks editing until the filter is cleared', async ({ page }) => {
  await openNumericFilterFixture(page, 'A2:A2')
  await page.getByLabel('First row is headers').uncheck()
  await page.getByLabel('Condition').selectOption('GreaterThan')
  await page.getByLabel('Value', { exact: true }).fill('2000')
  await page.getByRole('button', { name: 'Apply Filter' }).click()
  await expect(cell(page, 'A2')).toHaveCount(0)
  await page.getByRole('button', { name: 'Close' }).click()
  await expect(page.locator('.selection-visibility')).toHaveText('0 visible · 1 hidden')
  await expect(page.locator('.status-bar')).toContainText('Count 0')
  const formula = page.getByRole('textbox', { name: 'Formula bar', exact: true })
  await expect(formula).toBeDisabled()
  await expect(formula).toHaveValue('')
  await page.locator('.grid-container').focus()
  await page.keyboard.press('F2')
  await expect(page.locator('input.cell-input')).toHaveCount(0)
  await page.keyboard.press('Delete')
  await useClipboardReadback(page)
  await page.evaluate(() => navigator.clipboard.writeText('kept'))
  await page.keyboard.press('Control+c')
  await expect(page.locator('.toolbar-status')).toContainText('only hidden rows')
  expect(await page.evaluate(() => navigator.clipboard.readText())).toBe('kept')
  await page.keyboard.press('Control+v')
  await expect(page.locator('.toolbar-status')).toContainText('hidden row')
  expect(await page.evaluate(() => (window as any).__COMMAND_COUNTS__.batch_set_cells ?? 0)).toBe(0)
  await clearFilteredSelection(page)
  await expect(formula).toBeEnabled()
  await expect(formula).toHaveValue('=600*2')
})

test('Filtered selection restores the active formula when reapplying a filter and switching sheets', async ({ page }) => {
  await openNumericFilterFixture(page, 'A1:A4')
  await page.getByLabel('First row is headers').uncheck()
  await page.getByLabel('Condition').selectOption('GreaterThan')
  const threshold = page.getByLabel('Value', { exact: true })
  const apply = page.getByRole('button', { name: 'Apply Filter' })
  const formula = page.getByRole('textbox', { name: 'Formula bar', exact: true })
  await threshold.fill('1000')
  await apply.click()
  await expect(formula).toHaveValue('=600*2')
  await threshold.fill('2000')
  await apply.click()
  await expect(formula).toBeDisabled()
  await expect(formula).toHaveValue('')
  await threshold.fill('1000')
  await apply.click()
  await expect(formula).toBeEnabled()
  await expect(formula).toHaveValue('=600*2')
  await page.getByRole('button', { name: 'Close' }).click()
  await page.getByRole('button', { name: 'Sheet2', exact: true }).click()
  await expect(cell(page, 'A1')).toBeVisible()
  await cell(page, 'B6').click()
  await page.getByRole('button', { name: 'Sheet1', exact: true }).click()
  await expect(cell(page, 'A1')).toHaveCount(0)
  await expect(cell(page, 'A2')).toHaveAttribute('aria-selected', 'true')
  await expect(formula).toHaveValue('=600*2')
})

test('Filtered selection copies and summarizes only visible cells', async ({ page }) => {
  await openFilteredSelection(page)
  const status = page.locator('.status-bar')
  await expect(status.locator('.selection-visibility')).toHaveText('2 visible · 1 hidden')
  await expect(status).toContainText('Count 2')
  await expect(status).toContainText('Sum 40')
  await expect(status).toContainText('Avg 20')
  await expect(status).toContainText('Min 10')
  await expect(status).toContainText('Max 30')
  await page.keyboard.press('Control+c')
  await expect.poll(() => page.evaluate(() => navigator.clipboard.readText())).toBe('10\n30')
})

for (const key of ['Delete', 'Backspace'] as const) {
  test(`Filtered selection ${key} clears only visible cells through undo, redo and reopen`, async ({ page }) => {
    await openFilteredSelection(page)
    if (key === 'Backspace') {
      // Force the sparse path above 4,096 coordinates.
      const box = page.getByRole('textbox', { name: 'Go to cell or range' })
      await box.fill('B2:B5000')
      await box.press('Enter')
    }
    await page.evaluate(() => {
      const state = window as any, runtime = state.__TAURI_INTERNALS__, invoke = runtime.invoke
      state.__FILTER_WRITES__ = []
      runtime.invoke = async (command: string, args: any) => {
        if (command === 'batch_set_cells') state.__FILTER_WRITES__.push(args.changes)
        return invoke(command, args)
      }
    })
    await page.keyboard.press(key)
    await expect(page.locator('.toolbar-status')).toContainText('Cleared 2 cells')
    await expect(cell(page, 'B2')).toHaveText('')
    await expect(cell(page, 'B4')).toHaveText('')
    await expect(page.getByRole('textbox', { name: 'Formula bar', exact: true })).toHaveValue('')
    expect(await page.evaluate(() => (window as any).__FILTER_WRITES__)).toEqual([[{ row: 1, col: 1, value: '' }, { row: 3, col: 1, value: '' }]])
    await page.keyboard.press('Control+z')
    await expect(cell(page, 'B2')).toHaveText('10')
    await expect(cell(page, 'B4')).toHaveText('30')
    await page.keyboard.press('Control+y')
    await expect(cell(page, 'B2')).toHaveText('')
    await expect(cell(page, 'B4')).toHaveText('')
    await page.keyboard.press('Control+s')
    await expect(page.locator('.toolbar-status')).toContainText('Saved mock-workbook.900sheets')
    await page.locator('.menu-bar button').filter({ hasText: /^File$/ }).click()
    await page.getByRole('button', { name: 'New Workbook' }).click()
    await page.locator('.menu-bar button').filter({ hasText: /^File$/ }).click()
    await page.getByRole('button', { name: 'Open 900Sheets Workbook...' }).click()
    await expect(cell(page, 'B2')).toHaveText('')
    await expect(cell(page, 'B3')).toHaveCount(0)
    await clearFilteredSelection(page)
    await expect(cell(page, 'B3')).toHaveText('200')
    await expect(cell(page, 'B2')).toHaveText('')
    await expect(cell(page, 'B4')).toHaveText('')
  })
}

test('Filtered selection bold targets visible cells and survives undo and redo', async ({ page }) => {
  await openFilteredSelection(page)
  await page.evaluate(() => {
    const state = window as any, runtime = state.__TAURI_INTERNALS__, invoke = runtime.invoke
    state.__FILTER_FORMATS__ = []
    runtime.invoke = async (command: string, args: any) => {
      if (command === 'batch_set_formats') state.__FILTER_FORMATS__.push(args.changes)
      return invoke(command, args)
    }
  })
  await page.keyboard.press('Control+b')
  await expect.poll(() => page.evaluate(() => (window as any).__FILTER_FORMATS__.length)).toBe(1)
  const changes = await page.evaluate(() => (window as any).__FILTER_FORMATS__[0])
  expect(changes.map((change: any) => [change.row, change.col, change.format.bold])).toEqual([[1, 1, true], [3, 1, true]])
  await expect(cell(page, 'B2')).toHaveCSS('font-weight', '700')
  await page.keyboard.press('Control+z')
  await expect(cell(page, 'B2')).not.toHaveCSS('font-weight', '700')
  await page.keyboard.press('Control+y')
  await expect(cell(page, 'B2')).toHaveCSS('font-weight', '700')
  await clearFilteredSelection(page)
  await expect(cell(page, 'B3')).toHaveText('200')
  await expect(cell(page, 'B3')).not.toHaveCSS('font-weight', '700')
})

test('Filtered selection rejects quick sort and Sort Range across hidden rows', async ({ page }) => {
  await openFilteredSelection(page)
  const before = await page.evaluate(() => (window as any).__COMMAND_COUNTS__.sort_data ?? 0)
  await filterMenuCommand(page, 'Sort Ascending')
  await expect(page.locator('.toolbar-status')).toContainText('hidden')
  await expect(page.locator('.toolbar-status')).toContainText('Clear Filter')
  await filterMenuCommand(page, 'Sort Range...')
  const dialog = page.getByRole('dialog', { name: 'Sort Range' })
  await expect(dialog.getByRole('alert')).toContainText('hidden')
  await expect(dialog.getByRole('alert')).toContainText('Clear Filter')
  await expect(dialog.getByRole('button', { name: 'Sort', exact: true })).toBeDisabled()
  expect(await page.evaluate(() => (window as any).__COMMAND_COUNTS__.sort_data ?? 0)).toBe(before)
})

test('Filtered selection blocks rectangular rules and templates that would include hidden rows', async ({ page }) => {
  await openFilteredSelection(page)
  await page.locator('.menu-bar button').filter({ hasText: /^Format$/ }).click()
  await page.getByRole('button', { name: 'Conditional Formatting...' }).click()
  const dialog = page.getByRole('dialog')
  await expect(dialog.getByRole('alert')).toContainText('Clear Filter')
  await expect(dialog.getByRole('button', { name: 'Save Live Rule' })).toBeDisabled()
  await dialog.getByRole('button', { name: 'Close' }).click()
  await cell(page, 'B2').click()
  await page.locator('.menu-bar button').filter({ hasText: /^File$/ }).click()
  await page.getByRole('button', { name: 'New from Template...' }).click()
  const schoolBudget = dialog.getByRole('button', { name: /School Budget/ })
  await expect(schoolBudget).toBeDisabled()
  await expect(schoolBudget).toContainText('Clear Filter')
  await dialog.getByRole('button', { name: 'Close' }).click()
  await cell(page, 'B4').click()
  await page.locator('.menu-bar button').filter({ hasText: /^File$/ }).click()
  await page.getByRole('button', { name: 'New from Template...' }).click()
  await expect(schoolBudget).toBeEnabled()
})

for (const operation of ['Paste', 'Delete'] as const) {
  test(`Filtered selection restores the original value after failed ${operation} and Escape`, async ({ page }) => {
    await openFilteredSelection(page, {}, { gateFirstBatch: true, batchFailures: 1 })
    await cell(page, 'B2').click()
    if (operation === 'Paste') {
      await page.evaluate(() => navigator.clipboard.writeText('11\n31'))
      await page.keyboard.press('Control+v')
    } else {
      await page.keyboard.press('Delete')
    }
    await expect.poll(() => page.evaluate(() => typeof (window as any).__RELEASE_BATCH__)).toBe('function')
    await expect(cell(page, 'B2')).toHaveText(operation === 'Paste' ? '11' : '')
    await page.keyboard.press('F2')
    const editor = page.locator('input.cell-input')
    await editor.fill('99')
    await page.evaluate(() => (window as any).__RELEASE_BATCH__())
    await expect(page.locator('.toolbar-status')).toContainText('injected batch failure')
    await expect(editor).toHaveValue('99')
    await page.keyboard.press('Escape')
    await expect(cell(page, 'B2')).toHaveText('10')
    await expect(page.getByRole('textbox', { name: 'Formula bar', exact: true })).toHaveValue('10')
  })
}

test('Filtered selection keeps the latest Copy when an earlier Cut clipboard write is delayed', async ({ page }) => {
  await openFilteredSelection(page, { '4:2': 'previous', '4:3': 'original' })
  await page.evaluate(() => {
    let writes = 0
    const write = navigator.clipboard.writeText.bind(navigator.clipboard)
    navigator.clipboard.writeText = async (value) => {
      if (++writes === 1) {
        await new Promise<void>((resolve) => { (window as any).__RELEASE_CLIPBOARD_WRITE__ = resolve })
      }
      await write(value)
    }
  })
  await cell(page, 'C5').click()
  await page.keyboard.press('Control+x')
  await expect.poll(() => page.evaluate(() => typeof (window as any).__RELEASE_CLIPBOARD_WRITE__)).toBe('function')
  await cell(page, 'B2').click()
  await page.keyboard.press('Shift+ArrowDown')
  await page.keyboard.press('Control+c')
  await expect(page.locator('.toolbar-status')).toContainText('Copied B2:B4')
  await page.evaluate(() => (window as any).__RELEASE_CLIPBOARD_WRITE__())
  await cell(page, 'D5').click()
  await page.keyboard.press('Control+v')
  await expect(cell(page, 'D5')).toHaveText('10')
  await expect(cell(page, 'D6')).toHaveText('30')
  await expect.poll(() => page.evaluate(() => navigator.clipboard.readText())).toBe('10\n30')
  await expect(cell(page, 'C5')).toHaveText('previous')
  expect(await page.evaluate(() => (window as any).__MOVE_CALLS__)).toHaveLength(0)
  await page.evaluate(() => navigator.clipboard.writeText('external'))
  await cell(page, 'E5').click()
  await page.keyboard.press('Control+v')
  await expect(cell(page, 'E5')).toHaveText('external')
})

// Rust owns search semantics. The mock covers the commands used by the dialog.
async function installFindReplaceMock(page: Page, failRefresh = false) {
  await page.evaluate((failRefresh) => {
    const runtime = (window as any).__TAURI_INTERNALS__
    const invoke = runtime.invoke
    let failNextRead = false
    let hiddenRows: number[] = []
    ;(window as any).__FIND_REPLACE_CALLS__ = []
    runtime.invoke = async (command: string, args: Record<string, any> = {}) => {
      if (command === 'get_sheet_data' && failNextRead) {
        failNextRead = false
        throw new Error('injected replacement refresh failure')
      }
      if (!['find_in_sheet_cmd', 'preview_replace_in_sheet', 'replace_in_sheet_cmd'].includes(command)) return invoke(command, args)
      ;(window as any).__FIND_REPLACE_CALLS__.push({ command, args: JSON.parse(JSON.stringify(args)) })
      if (args.hiddenRows) hiddenRows = args.hiddenRows
      const rows = await invoke('get_sheet_data', { sheetId: args.sheetId })
      const scope = args.scope
      const scoped = rows.filter((row: any) => {
        const range = scope?.range
        return (!range || (row.row >= range[0] && row.col >= range[1] && row.row <= range[2] && row.col <= range[3]))
          && (!scope?.visible_only || !hiddenRows.includes(row.row))
      })
      const contains = (value: string, query: string) => args.matchCase
        ? value.includes(query) : value.toLowerCase().includes(query.toLowerCase())
      if (command === 'find_in_sheet_cmd') {
        const matches = scoped.filter((row: any) => contains(row.value, args.query))
          .map((row: any) => ({ row: row.row, col: row.col, matched_text: row.value }))
        if ((window as any).__HOLD_FIND__) {
          await new Promise<void>((resolve) => { (window as any).__RELEASE_FIND__ = resolve })
        }
        return matches
      }
      const changed = scoped.filter((row: any) => contains(row.value, args.find) && args.find !== args.replace)
      if (command === 'preview_replace_in_sheet') {
        if ((window as any).__HOLD_PREVIEW__) {
          await new Promise<void>((resolve) => { (window as any).__RELEASE_PREVIEW__ = resolve })
        }
        return { count: changed.length, hidden_count: changed.filter((row: any) => hiddenRows.includes(row.row)).length }
      }
      const targets = args.target ? changed.filter((row: any) => row.row === args.target.row && row.col === args.target.col && row.value === args.target.expected_text) : changed
      for (const row of targets) {
        const index = args.matchCase ? row.value.indexOf(args.find) : row.value.toLowerCase().indexOf(args.find.toLowerCase())
        const value = args.target
          ? row.value.slice(0, index) + args.replace + row.value.slice(index + args.find.length)
          : row.value.split(args.find).join(args.replace)
        await invoke('set_cell', { sheetId: args.sheetId, row: row.row, col: row.col, value })
      }
      failNextRead = failRefresh
      return targets.length
    }
  }, failRefresh)
}

async function openFindReplace(page: Page, query: string) {
  await page.locator('.menu-bar button').filter({ hasText: /^Edit$/ }).click()
  await page.getByRole('button', { name: 'Find and Replace...' }).click()
  await page.getByLabel('Find', { exact: true }).fill(query)
  await page.getByLabel('Match case').check()
}

test('Find and Replace keeps the active formula bar synchronized after Replace All', async ({ page }) => {
  await installTauriMock(page, { initialCells: { '0:0': 'Open' } })
  await page.goto('/')
  await expect(cell(page, 'A1')).toHaveText('Open')
  await cell(page, 'A1').click()
  await installFindReplaceMock(page)
  await openFindReplace(page, 'Open')
  await page.getByLabel('Replace with').fill('Paid')
  await page.getByRole('button', { name: 'Preview', exact: true }).click()
  await page.getByRole('button', { name: 'Replace All' }).click()
  await expect(cell(page, 'A1')).toHaveText('Paid')
  await expect(page.getByRole('textbox', { name: 'Formula bar', exact: true })).toHaveValue('Paid')
})

test('Find and Replace sends saved validation rules and recovers after a rejected edit', async ({ page }) => {
  await installTauriMock(page, {
    initialCells: { '0:0': 'Open', '1:0': 'Open' },
    initialNativeMetadata: { sheet_states: { '1': { validationRules: [{
      id: 'status', label: 'Status',
      range: { startRow: 0, startCol: 0, endRow: 0, endCol: 0 },
      validation: { validation_type: 'List', operator: 'Between', formula1: null, formula2: null,
        source: 'Open,Paid', allow_blank: true, show_dropdown: true, error_style: 'Stop',
        error_title: null, error_message: null, prompt_title: null, prompt_message: null },
    }] } } },
  })
  await page.goto('/')
  await page.getByRole('button', { name: 'Open', exact: true }).click()
  await expect(page.locator('.toolbar-status')).toContainText('Opened')
  await expect(cell(page, 'A1')).toHaveText('Open')
  await installFindReplaceMock(page)
  // The native tests check rule evaluation. Here we verify metadata delivery,
  // rollback and user feedback on both the preview and transaction paths.
  await page.evaluate(() => {
    const runtime = (window as any).__TAURI_INTERNALS__
    const invoke = runtime.invoke
    let before: any
    runtime.invoke = async (command: string, args: Record<string, any> = {}) => {
      if (command === 'begin_workbook_transaction') before = args.metadata
      if (args.replace === 'Blocked') {
        const metadata = command === 'preview_replace_in_sheet' ? args.metadata : before
        const rule = metadata?.sheet_states[args.sheetStableId]?.validationRules[0]
        if (rule?.validation.source === 'Open,Paid') throw 'A1 violates a data validation rule'
      }
      return invoke(command, args)
    }
  })
  await openFindReplace(page, 'Open')
  const replacement = page.getByLabel('Replace with')
  const preview = page.getByRole('button', { name: 'Preview', exact: true })
  const all = page.getByRole('button', { name: 'Replace All' })
  const alert = page.getByRole('dialog').getByRole('alert')
  await replacement.fill('Blocked')
  await preview.click()
  await expect(alert).toContainText('A1 violates')
  await expect(all).toBeDisabled()
  await page.getByRole('button', { name: 'Find', exact: true }).click()
  await page.getByRole('button', { name: 'Replace Next' }).click()
  await expect(alert).toContainText('A1 violates')
  expect(await page.evaluate(() => (window as any).__COMMAND_COUNTS__.abort_workbook_transaction)).toBe(1)
  await expect(cell(page, 'A1')).toHaveText('Open')
  await expect(cell(page, 'A2')).toHaveText('Open')
  await replacement.fill('Paid')
  await preview.click()
  await expect(alert).toHaveCount(0)
  await all.click()
  await expect(cell(page, 'A1')).toHaveText('Paid')
  await expect(cell(page, 'A2')).toHaveText('Paid')
})

test('Find and Replace blocks editing after a committed replacement fails to refresh and retries without another mutation', async ({ page }) => {
  await installTauriMock(page, { initialCells: { '0:0': 'Open' } })
  await page.goto('/')
  await expect(cell(page, 'A1')).toHaveText('Open')
  await cell(page, 'A1').click()
  await installFindReplaceMock(page, true)
  await openFindReplace(page, 'Open')
  await page.getByLabel('Replace with').fill('Paid')
  await page.getByRole('button', { name: 'Preview', exact: true }).click()
  await page.getByRole('button', { name: 'Replace All' }).click()
  await expect(page.getByRole('alert')).toContainText('injected replacement refresh failure')
  await page.locator('.grid-container').focus()
  await page.keyboard.press('F2')
  await expect(page.locator('input.cell-input')).toHaveCount(0)
  await expect(page.getByRole('button', { name: 'Retry loading sheet' })).toBeVisible()
  await page.getByRole('button', { name: 'Retry loading sheet' }).click()
  await expect(cell(page, 'A1')).toHaveText('Paid')
  await expect(page.getByRole('textbox', { name: 'Formula bar', exact: true })).toHaveValue('Paid')
  expect(await page.evaluate(() => (window as any).__FIND_REPLACE_CALLS__.filter((call: any) => call.command === 'replace_in_sheet_cmd'))).toHaveLength(1)
  await page.getByTitle('Undo (Ctrl+Z)', { exact: true }).click()
  await expect(cell(page, 'A1')).toHaveText('Open')
})

test('Find and Replace labels a hidden match and does not redirect selection or clear the filter', async ({ page }) => {
  await openFilteredSelection(page)
  await cell(page, 'B2').click()
  await installFindReplaceMock(page)
  await openFindReplace(page, 'Paid')
  await expect(page.getByLabel('Search in')).toHaveValue('visible')
  await page.getByLabel('Search in').selectOption('sheet')
  await page.getByRole('button', { name: 'Find', exact: true }).click()
  const hit = page.locator('.result-row').filter({ hasText: 'Paid' })
  await expect(hit).toHaveCount(1)
  await expect(hit).toContainText('A3')
  await expect(hit).toContainText(/hidden/i)
  await hit.click()
  await expect(page.locator('.cell[aria-selected="true"]')).toHaveAttribute('aria-label', /B2/)
  await expect(cell(page, 'A3')).toHaveCount(0)
  await expect(cell(page, 'A4')).toHaveText('Open')
})

test('Find and Replace does not reuse results from a different sheet', async ({ page }) => {
  await installTauriMock(page, { sheetDataById: { '0': { '0:0': 'First', '2:0': 'Paid' }, '1': { '0:0': 'Other', '2:0': 'Unrelated' } } })
  await page.goto('/')
  await expect(cell(page, 'A1')).toHaveText('First')
  await installFindReplaceMock(page)
  await openFindReplace(page, 'Paid')
  await page.getByRole('button', { name: 'Find', exact: true }).click()
  await expect(page.locator('.result-row')).toContainText('Paid')
  await page.getByRole('button', { name: 'Close', exact: true }).click()
  await page.getByRole('button', { name: 'Sheet2', exact: true }).click()
  await expect(cell(page, 'A1')).toHaveText('Other')
  await page.locator('.menu-bar button').filter({ hasText: /^Edit$/ }).click()
  await page.getByRole('button', { name: 'Find and Replace...' }).click()
  await expect(page.locator('.result-row')).toHaveCount(0)
})

test('Find and Replace navigates and wraps matches and replaces one occurrence at a time', async ({ page }) => {
  await installTauriMock(page, { initialCells: { '0:0': 'Open Open', '1:0': 'Open' } })
  await page.goto('/')
  await expect(cell(page, 'A1')).toHaveText('Open Open')
  await installFindReplaceMock(page)
  await openFindReplace(page, 'Open')
  await expect(page.getByLabel('Search in')).toHaveValue('sheet')
  await page.getByLabel('Replace with').fill('Paid')
  await page.getByRole('button', { name: 'Find', exact: true }).click()
  await expect(page.locator('.cell[aria-selected="true"]')).toHaveAttribute('aria-label', /^A1,/)
  await page.getByRole('button', { name: 'Find Next', exact: true }).click()
  await expect(page.locator('.cell[aria-selected="true"]')).toHaveAttribute('aria-label', /^A2,/)
  await page.getByRole('button', { name: 'Find Next', exact: true }).click()
  await expect(page.locator('.cell[aria-selected="true"]')).toHaveAttribute('aria-label', /^A1,/)
  await page.getByRole('button', { name: 'Find Previous', exact: true }).click()
  await expect(page.locator('.cell[aria-selected="true"]')).toHaveAttribute('aria-label', /^A2,/)
  await page.getByRole('button', { name: 'Find Next', exact: true }).click()
  await page.getByRole('button', { name: 'Replace Next', exact: true }).click()
  await expect(cell(page, 'A1')).toHaveText('Paid Open')
  await expect(cell(page, 'A2')).toHaveText('Open')
  await expect(page.locator('.cell[aria-selected="true"]')).toHaveAttribute('aria-label', /^A2,/)
  const calls = await page.evaluate(() => (window as any).__FIND_REPLACE_CALLS__)
  expect(calls.find((call: any) => call.command === 'replace_in_sheet_cmd').args).toMatchObject({
    expected: null, target: { row: 0, col: 0, expected_text: 'Open Open' },
  })
})

test('Find and Replace previews sheet, visible and captured selection scopes and undoes one replacement', async ({ page }) => {
  await openFilteredSelection(page, { '4:0': 'Open' })
  await cell(page, 'A2').click()
  await page.keyboard.press('Shift+ArrowDown')
  await installFindReplaceMock(page)
  await openFindReplace(page, 'Open')
  const scope = page.getByLabel('Search in')
  const preview = page.getByRole('button', { name: 'Preview', exact: true })
  const replace = page.getByRole('button', { name: 'Replace All', exact: true })
  await page.getByLabel('Replace with').fill('Paid')
  await expect(scope).toHaveValue('visible')
  await expect(replace).toBeDisabled()
  const query = page.getByLabel('Find', { exact: true })
  await query.press('Shift+Enter')
  await expect(page.locator('.result-row[aria-current="true"]')).toContainText('A5')
  await query.press('Enter')
  await expect(page.locator('.result-row[aria-current="true"]')).toContainText('A2')
  await preview.click()
  await expect(page.getByRole('dialog')).toContainText('3 cells will change')
  await expect(replace).toBeEnabled()
  await scope.selectOption('selection')
  await expect(replace).toBeDisabled()
  await preview.click()
  await expect(page.getByRole('dialog')).toContainText('2 cells will change')
  await scope.selectOption('sheet')
  await expect(replace).toBeDisabled()
  await page.getByLabel('Find', { exact: true }).fill('Paid')
  await page.getByLabel('Replace with').fill('Done')
  await preview.click()
  await expect(page.getByRole('dialog')).toContainText('1 hidden')
  await replace.click()
  await page.getByRole('button', { name: 'Close', exact: true }).click()
  await expect(cell(page, 'A3')).toHaveCount(0)
  await expect.poll(() => page.evaluate(async () => (await (window as any).__TAURI_INTERNALS__.invoke('get_sheet_data', { sheetId: 0 })).find((row: any) => row.row === 2 && row.col === 0)?.value)).toBe('Done')
  await page.getByTitle('Undo (Ctrl+Z)', { exact: true }).click()
  await expect.poll(() => page.evaluate(async () => (await (window as any).__TAURI_INTERNALS__.invoke('get_sheet_data', { sheetId: 0 })).find((row: any) => row.row === 2 && row.col === 0)?.value)).toBe('Paid')
  const calls = await page.evaluate(() => (window as any).__FIND_REPLACE_CALLS__)
  const previews = calls.filter((call: any) => call.command === 'preview_replace_in_sheet')
  expect(previews[0].args.metadata.sheet_states[previews[0].args.sheetStableId].hiddenRows).toEqual({ '2': true })
  expect(previews.map((call: any) => call.args.scope)).toEqual([
    { range: null, visible_only: true },
    { range: [1, 0, 3, 0], visible_only: true },
    { range: null, visible_only: false },
  ])
  expect(previews.map((call: any) => call.args.hiddenRows)).toEqual([[2], [2], [2]])
})

test('Find and Replace invalidates preview when inputs change and rejects zero-change previews', async ({ page }) => {
  await installTauriMock(page, { initialCells: { '0:0': 'Open', '1:0': 'Open' } })
  await page.goto('/')
  await expect(cell(page, 'A1')).toHaveText('Open')
  await installFindReplaceMock(page)
  await openFindReplace(page, 'Open')
  const query = page.getByLabel('Find', { exact: true })
  const replacement = page.getByLabel('Replace with')
  const preview = page.getByRole('button', { name: 'Preview', exact: true })
  const replace = page.getByRole('button', { name: 'Replace All', exact: true })
  await replacement.fill('Paid')
  for (const change of [
    () => query.fill('Other'),
    () => replacement.fill('Done'),
    () => page.getByLabel('Match case').uncheck(),
    () => page.getByLabel('Search in').selectOption('visible'),
  ]) {
    await query.fill('Open')
    await replacement.fill('Paid')
    await preview.click()
    await expect(replace).toBeEnabled()
    await change()
    await expect(replace).toBeDisabled()
  }
  await query.fill('Missing')
  await preview.click()
  await expect(replace).toBeDisabled()
  await query.fill('Open')
  await replacement.fill('Open')
  await preview.click()
  await expect(replace).toBeDisabled()
})

test('Find and Replace ignores a delayed search after the query changes and the dialog closes', async ({ page }) => {
  await installTauriMock(page, { initialCells: { '0:0': 'Open', '1:0': 'Paid' } })
  await page.goto('/')
  await expect(cell(page, 'A1')).toHaveText('Open')
  await installFindReplaceMock(page)
  await openFindReplace(page, 'Open')
  await page.evaluate(() => { (window as any).__HOLD_FIND__ = true })
  await page.getByRole('button', { name: 'Find', exact: true }).click()
  await expect.poll(() => page.evaluate(() => typeof (window as any).__RELEASE_FIND__)).toBe('function')
  await page.getByLabel('Find', { exact: true }).fill('Paid')
  await page.getByRole('button', { name: 'Close', exact: true }).click()
  await page.evaluate(() => { (window as any).__HOLD_FIND__ = false; (window as any).__RELEASE_FIND__() })
  await page.locator('.menu-bar button').filter({ hasText: /^Edit$/ }).click()
  await page.getByRole('button', { name: 'Find and Replace...' }).click()
  await expect(page.locator('.result-row')).toHaveCount(0)
})

test('Find and Replace keeps keyboard shortcuts inside the dialog during a slow search', async ({ page }) => {
  await installTauriMock(page, { initialCells: { '0:0': 'Open', '1:0': 'Paid' } })
  await page.goto('/')
  await expect(cell(page, 'A1')).toHaveText('Open')
  await cell(page, 'A1').click()
  await installFindReplaceMock(page)
  await page.keyboard.press('Control+f')
  const query = page.getByLabel('Find', { exact: true })
  await expect(query).toBeFocused()
  await query.fill('Paid')
  await page.evaluate(() => { (window as any).__HOLD_FIND__ = true })
  const find = page.getByRole('button', { name: 'Find', exact: true })
  await find.focus()
  await page.keyboard.press('Enter')
  await expect.poll(() => page.evaluate(() => typeof (window as any).__RELEASE_FIND__)).toBe('function')
  await expect(find).toBeFocused()
  await page.keyboard.press('Tab')
  await expect(page.getByRole('button', { name: 'Find Previous' })).toBeFocused()
  // Simulate a webview dropping focus to the body while a control is busy.
  await page.evaluate(() => (document.activeElement as HTMLElement)?.blur())
  await page.keyboard.press('Delete')
  await page.keyboard.press('Escape')
  await expect(page.getByRole('dialog')).toHaveCount(0)
  await page.evaluate(() => (window as any).__RELEASE_FIND__())
  await expect(cell(page, 'A1')).toHaveText('Open')
  await expect(page.locator('.cell[aria-selected="true"]')).toHaveAttribute('aria-label', /^A1,/)
  await expect(page.getByTitle('Undo (Ctrl+Z)', { exact: true })).toBeDisabled()
})

test('Find and Replace discards a late preview when the replacement text changes', async ({ page }) => {
  await installTauriMock(page, { initialCells: { '0:0': 'Open' } })
  await page.goto('/')
  await expect(cell(page, 'A1')).toHaveText('Open')
  await installFindReplaceMock(page)
  await openFindReplace(page, 'Open')
  await page.getByLabel('Replace with').fill('Paid')
  await page.evaluate(() => { (window as any).__HOLD_PREVIEW__ = true })
  const preview = page.getByRole('button', { name: 'Preview', exact: true })
  await preview.click()
  await expect.poll(() => page.evaluate(() => typeof (window as any).__RELEASE_PREVIEW__)).toBe('function')
  await expect(preview).toBeFocused()
  await page.getByLabel('Replace with').fill('Open')
  await page.evaluate(() => { (window as any).__HOLD_PREVIEW__ = false; (window as any).__RELEASE_PREVIEW__() })
  await expect(page.getByRole('button', { name: 'Replace All' })).toBeDisabled()
  await expect(page.getByRole('dialog')).not.toContainText('will change')
  await preview.click()
  await expect(page.getByRole('dialog')).toContainText('0 cells will change')
})

test('Find and Replace pages long result lists and wraps across page boundaries', async ({ page }) => {
  const initialCells = Object.fromEntries(Array.from({ length: 51 }, (_, row) => [row + ':0', 'Open']))
  await installTauriMock(page, { initialCells })
  await page.setViewportSize({ width: 800, height: 500 })
  await page.goto('/')
  await expect(cell(page, 'A1')).toHaveText('Open')
  await installFindReplaceMock(page)
  await openFindReplace(page, 'Open')
  const query = page.getByLabel('Find', { exact: true })
  const current = page.locator('.result-row[aria-current="true"]')
  await query.press('Enter')
  await expect(page.locator('.result-row')).toHaveCount(50)
  await page.getByRole('button', { name: 'Next page' }).click()
  await expect(current).toContainText('A51')
  await expect(current).toBeInViewport()
  await expect(page.locator('.result-row')).toHaveCount(1)
  await query.press('Enter')
  await expect(current).toContainText('A1')
  await query.press('Shift+Enter')
  await expect(current).toContainText('A51')
  await query.press('Shift+Enter')
  await expect(current).toContainText('A50')
  await expect(current).toBeInViewport()
  await query.press('Enter')
  await expect(current).toContainText('A51')
  await page.getByRole('button', { name: 'Previous page' }).click()
  await expect(current).toContainText('A1')
})

async function openSavedValidationWorkbook(page: Page, features: Record<string, unknown> = {}) {
  await installTauriMock(page, {
    initialCells: { '0:0': 'Open', '1:0': 'Open' },
    initialNativeMetadata: { sheet_states: { '1': { validationRules: [{
      id: 'required', label: 'Status',
      range: { startRow: 1, startCol: 0, endRow: 1, endCol: 0 },
      validation: { validation_type: 'List', operator: 'Between', formula1: null, formula2: null,
        source: 'Open,Paid', allow_blank: false, show_dropdown: true, error_style: 'Stop',
        error_title: null, error_message: null, prompt_title: null, prompt_message: null },
    }, {
      id: 'short', label: 'Name',
      range: { startRow: 0, startCol: 1, endRow: 0, endCol: 1 },
      validation: { validation_type: 'TextLength', operator: 'LessThanOrEqual', formula1: '3', formula2: null,
        source: null, allow_blank: true, show_dropdown: false, error_style: 'Stop',
        error_title: null, error_message: null, prompt_title: null, prompt_message: null },
    }], ...features } } },
  })
  await page.goto('/')
  await page.getByRole('button', { name: 'Open', exact: true }).click()
  await expect(page.locator('.toolbar-status')).toContainText('Opened')
}

for (const key of ['Delete', 'Backspace']) {
  test(`validation: ${key} refuses to clear an entire range containing a required cell`, async ({ page }) => {
    await openSavedValidationWorkbook(page)
    const before = await page.evaluate(() => (window as any).__COMMAND_COUNTS__.begin_workbook_transaction ?? 0)
    const goTo = page.getByRole('textbox', { name: 'Go to cell or range' })
    await goTo.fill('A1:A2')
    await goTo.press('Enter')
    await page.keyboard.press(key)
    await expect(page.locator('.toolbar-status')).toContainText('A2')
    await expect(cell(page, 'A1')).toHaveText('Open')
    await expect(cell(page, 'A2')).toHaveText('Open')
    expect(await page.evaluate(() => (window as any).__COMMAND_COUNTS__.begin_workbook_transaction ?? 0)).toBe(before)
  })
}

test('validation: Enter on a saved rule keeps focus inside the dialog', async ({ page }) => {
  await openSavedValidationWorkbook(page)
  await filterMenuCommand(page, 'Data Validation...')
  const dialog = page.getByRole('dialog', { name: 'Data Validation' })
  const rule = dialog.locator('.rule-list .result-row').filter({ hasText: 'Status' })
  await rule.focus()
  await rule.press('Enter')
  await expect(rule).toBeFocused()
  await expect(rule).toHaveAttribute('aria-pressed', 'true')
  await expect(page.getByRole('grid')).toHaveAttribute('aria-activedescendant', 'grid-cell-1-0')
  await page.keyboard.press('Tab')
  await expect.poll(() => dialog.evaluate(element => element.contains(document.activeElement))).toBe(true)
})

test('validation: selecting a saved rule validates with its actual settings', async ({ page }) => {
  await openSavedValidationWorkbook(page)
  await page.evaluate(() => {
    const runtime = (window as any).__TAURI_INTERNALS__
    const invoke = runtime.invoke
    runtime.invoke = async (command: string, args: Record<string, unknown>) => {
      if (command === 'validate_range_cmd') { (window as any).__VALIDATING__ = args.rule; return [] }
      return invoke(command, args)
    }
  })
  await filterMenuCommand(page, 'Data Validation...')
  await page.locator('.rule-list .result-row').filter({ hasText: 'Status' }).click()
  await page.getByRole('button', { name: /^Validate A2/ }).click()
  await expect.poll(() => page.evaluate(() => (window as any).__VALIDATING__)).toMatchObject({
    range: [1, 0, 1, 0],
    validation: { validation_type: 'List', source: 'Open,Paid', allow_blank: false, error_style: 'Stop' },
  })
})

test('validation: text length accepts Åsa but rejects four characters', async ({ page }) => {
  await openSavedValidationWorkbook(page)
  await cell(page, 'B1').dblclick()
  await page.locator('input.cell-input').fill('Åsa')
  await page.locator('input.cell-input').press('Enter')
  await expect(cell(page, 'B1')).toHaveText('Åsa')
  await cell(page, 'B1').dblclick()
  await page.locator('input.cell-input').fill('Åsas')
  await page.locator('input.cell-input').press('Enter')
  await expect(page.locator('.toolbar-status')).toContainText('3')
  await page.keyboard.press('Escape')
  await expect(cell(page, 'B1')).toHaveText('Åsa')
})

test('validation: update a saved rule and its blank setting without creating a duplicate', async ({ page }) => {
  await openSavedValidationWorkbook(page)
  await filterMenuCommand(page, 'Data Validation...')
  const statusRule = page.locator('.rule-list .result-row').filter({ hasText: 'Status' })
  await statusRule.click()
  await expect(page.getByLabel('Rule type')).toHaveValue('List')
  await expect(page.getByLabel('Allowed values')).toHaveValue('Open,Paid')
  await expect(page.getByLabel('Allow blank cells')).not.toBeChecked()
  await page.getByLabel('Allowed values').fill('Open,Paid,Pending')
  await page.getByLabel('Allow blank cells').check()
  await page.getByRole('button', { name: 'Update Rule' }).click()
  await expect(page.getByRole('dialog').getByRole('status')).toContainText('Updated Status')
  await expect(statusRule).toHaveCount(1)
  await statusRule.click()
  await expect(page.getByLabel('Allowed values')).toHaveValue('Open,Paid,Pending')
  await expect(page.getByLabel('Allow blank cells')).toBeChecked()
})

test('validation: list choices update the active cell, formula bar and history', async ({ page }) => {
  await openSavedValidationWorkbook(page, { frozenColCount: 1 })
  await cell(page, 'A2').click()
  const picker = page.getByRole('combobox', { name: 'Allowed values for A2' })
  await expect(picker).toBeVisible()
  await picker.selectOption('Paid')
  await expect(cell(page, 'A2')).toHaveText('Paid')
  await expect(page.getByRole('textbox', { name: 'Formula bar' })).toHaveValue('Paid')
  await expect(page.getByRole('grid')).toBeFocused()
  await page.keyboard.press('Control+Z')
  await expect(cell(page, 'A2')).toHaveText('Open')
  await page.keyboard.press('Control+Y')
  await expect(cell(page, 'A2')).toHaveText('Paid')
  await page.keyboard.press('Control+S')
  await expect(page.locator('.toolbar-status')).toContainText('Saved')
  await page.keyboard.press('Control+O')
  await expect(page.locator('.toolbar-status')).toContainText('Opened')
  await cell(page, 'A2').click()
  await expect(picker).toBeVisible()
  await expect(cell(page, 'A2')).toHaveText('Paid')
  await cell(page, 'A1').click()
  await expect(picker).toHaveCount(0)
})

test('validation: updating a list is undoable and preserves the original rule on reopen', async ({ page }) => {
  await openSavedValidationWorkbook(page)
  await filterMenuCommand(page, 'Data Validation...')
  await page.locator('.rule-list .result-row').filter({ hasText: 'Status' }).click()
  await page.getByLabel('Allowed values').fill('Open,Paid,Öppen')
  await page.getByLabel('Show dropdown in cell').uncheck()
  await page.getByRole('button', { name: 'Update Rule' }).click()
  await expect(page.getByRole('dialog').getByRole('status')).toContainText('Updated Status')
  await page.getByRole('button', { name: 'Close' }).click()
  const picker = page.getByRole('combobox', { name: 'Allowed values for A2' })
  await expect(picker).toHaveCount(0)
  await page.keyboard.press('Control+Z')
  await expect(cell(page, 'A1')).toHaveAttribute('aria-selected', 'true')
  await cell(page, 'A2').click()
  await expect(picker).toBeVisible()
  await page.keyboard.press('Control+Y')
  await expect(cell(page, 'A1')).toHaveAttribute('aria-selected', 'true')
  await page.keyboard.press('Control+S')
  await expect(page.locator('.toolbar-status')).toContainText('Saved')
  const rules = await page.evaluate(() => (window as any).__RECOVERY_TEST__.nativeSaves.at(-1).sheet_states['1'].validationRules)
  expect(rules).toHaveLength(2)
  expect(rules[0]).toMatchObject({
    id: 'required', range: { startRow: 1, endRow: 1, startCol: 0, endCol: 0 },
    validation: { source: 'Open,Paid,Öppen', allow_blank: false, show_dropdown: false, error_title: null },
  })
  await page.keyboard.press('Control+O')
  await expect(page.locator('.toolbar-status')).toContainText('Opened')
  await cell(page, 'A2').click()
  await expect(picker).toHaveCount(0)
  await page.keyboard.press('Delete')
  await expect(page.locator('.toolbar-status')).toContainText('Value is required')
})

test('validation: sparse deletion skips filtered required cells', async ({ page }) => {
  await openSavedValidationWorkbook(page, { hiddenRows: { '1': true }, activeFilterLabel: 'Filtered' })
  const box = page.getByRole('textbox', { name: 'Go to cell or range' })
  await box.fill('A1:A5000')
  await box.press('Enter')
  await page.keyboard.press('Delete')
  await expect(page.locator('.toolbar-status')).toContainText('Cleared 1 cell')
  await expect(cell(page, 'A1')).toHaveText('')
  await clearFilteredSelection(page)
  await expect(cell(page, 'A2')).toHaveText('Open')
})

test('validation: issue pages identify hidden cells and navigate to visible addresses', async ({ page }) => {
  await openSavedValidationWorkbook(page, { hiddenRows: { '1': true } })
  await page.evaluate(() => {
    const runtime = (window as any).__TAURI_INTERNALS__
    const invoke = runtime.invoke
    runtime.invoke = (command: string, args: any) => command === 'validate_range_cmd'
      ? Promise.resolve(Array.from({ length: 26 }, (_, row) => ({ row, col: 0, error: 'Value is required' })))
      : invoke(command, args)
  })
  const box = page.getByRole('textbox', { name: 'Go to cell or range' })
  await box.fill('A1:A26')
  await box.press('Enter')
  await filterMenuCommand(page, 'Data Validation...')
  await page.getByRole('button', { name: 'Validate A1:A26' }).click()
  const dialog = page.getByRole('dialog')
  await expect(dialog.getByRole('status')).toContainText('26 issues')
  await expect(dialog.getByRole('button', { name: /^A2 Value is required/ })).toBeDisabled()
  await dialog.getByRole('button', { name: 'Next', exact: true }).click()
  await dialog.getByRole('button', { name: /^A26 Value is required/ }).click()
  await expect(dialog).toHaveCount(0)
  await expect(cell(page, 'A26')).toHaveAttribute('aria-selected', 'true')
  await expect(page.getByRole('grid')).toBeFocused()
})

test('validation: list choices respect overlapping rules, including a hidden dropdown', async ({ page }) => {
  const rule = (source: string, dropdown: boolean) => ({
    id: source, label: 'Code', range: { startRow: 0, endRow: 0, startCol: 0, endCol: 0 },
    validation: {
      validation_type: 'List', operator: 'Between', formula1: null, formula2: null, source,
      allow_blank: false, show_dropdown: dropdown, error_style: 'Stop',
      error_title: null, error_message: null, prompt_title: null, prompt_message: null,
    },
  })
  await openSavedValidationWorkbook(page, { validationRules: [
    rule('Open,Öppen,001,=2+2', true), rule('öppen,001,=2+2', false),
  ] })
  const picker = page.getByRole('combobox', { name: 'Allowed values for A1' })
  await expect(picker.locator('option:not([hidden])')).toHaveText(['Öppen', '001'])
  await picker.selectOption('001')
  await expect(cell(page, 'A1')).toHaveText('001')
  await expect(page.getByRole('textbox', { name: 'Formula bar' })).toHaveValue('001')
  await cell(page, 'B1').click()
  await cell(page, 'A1').dblclick()
  await expect(page.locator('.cell-input')).toHaveValue('001')
  await page.keyboard.press('Escape')
})

test('validation: imported formula limits survive a label change without claiming success', async ({ page }) => {
  await openSavedValidationWorkbook(page, { validationRules: [{
    id: 'legacy', label: 'Budget', range: { startRow: 0, endRow: 2, startCol: 1, endCol: 1 },
    validation: {
      validation_type: 'Decimal', operator: 'LessThan', formula1: '$D$1', formula2: null, source: null,
      allow_blank: true, show_dropdown: false, error_style: 'Warning', prompt_title: 'Budget limit',
      error_title: null, error_message: null, prompt_message: null,
    },
  }] })
  await filterMenuCommand(page, 'Data Validation...')
  const dialog = page.getByRole('dialog')
  await dialog.locator('.rule-list .result-row').click()
  await expect(dialog.getByRole('button', { name: 'Validate B1:B3' })).toBeDisabled()
  await expect(dialog).toContainText('cannot be checked')
  await dialog.getByLabel('Rule name').fill('Revised budget')
  await dialog.getByRole('button', { name: 'Update Rule' }).click()
  await expect(dialog.getByRole('status')).toContainText('Existing limits preserved')
  await dialog.getByRole('button', { name: 'Close' }).click()
  await page.keyboard.press('Control+S')
  await expect(page.locator('.toolbar-status')).toContainText('Saved')
  const saved = await page.evaluate(() => (window as any).__RECOVERY_TEST__.nativeSaves.at(-1))
  expect(saved.sheet_states['1'].validationRules[0]).toMatchObject({
    id: 'legacy', label: 'Revised budget',
    validation: { formula1: '$D$1', formula2: null, error_style: 'Warning', prompt_title: 'Budget limit' },
  })
})

test('validation: a delayed read cannot report results for another rule', async ({ page }) => {
  await openSavedValidationWorkbook(page)
  await page.evaluate(() => {
    const w = window as any
    const invoke = w.__TAURI_INTERNALS__.invoke
    w.__TAURI_INTERNALS__.invoke = (command: string, args: any) => command === 'validate_range_cmd'
      ? new Promise(resolve => { w.finishCheck = () => resolve([{ row: 1, col: 0, error: 'Old issue' }]) })
      : invoke(command, args)
  })
  await filterMenuCommand(page, 'Data Validation...')
  const dialog = page.getByRole('dialog')
  await dialog.locator('.rule-list .result-row').filter({ hasText: 'Status' }).click()
  await dialog.getByRole('button', { name: 'Validate A2' }).click()
  await expect.poll(() => page.evaluate(() => !!(window as any).finishCheck)).toBe(true)
  await dialog.locator('.rule-list .result-row').filter({ hasText: 'Name' }).click()
  await page.evaluate(() => (window as any).finishCheck())
  await expect(dialog.getByRole('button', { name: 'Validate B1' })).toBeEnabled()
  await expect(dialog).not.toContainText('Old issue')
  await expect(dialog.getByLabel('Comparison').locator('option:checked')).toHaveText('Less than or equal to')
})

test('validation: invalid paste leaves earlier cells untouched and creates no history', async ({ page }) => {
  await openSavedValidationWorkbook(page)
  await page.evaluate(() => {
    Object.defineProperty(navigator, 'clipboard', { configurable: true, value: { readText: async () => 'Paid\nRejected' } })
  })
  await cell(page, 'A1').click()
  await page.keyboard.press('Control+V')
  await expect(page.locator('.toolbar-status')).toContainText('A2')
  await expect(cell(page, 'A1')).toHaveText('Open')
  await expect(cell(page, 'A2')).toHaveText('Open')
  expect(await page.evaluate(() => (window as any).__COMMAND_COUNTS__.begin_workbook_transaction ?? 0)).toBe(0)
})

test('validation: create, use and remove a required list on a compact screen', async ({ page }) => {
  await page.setViewportSize({ width: 390, height: 715 })
  await openWorkbook(page)
  await filterMenuCommand(page, 'Data Validation...')
  const dialog = page.getByRole('dialog')
  await dialog.getByLabel('Rule type').selectOption('List')
  await dialog.getByLabel('Allowed values').fill('Open,Paid')
  await dialog.getByLabel('Allow blank cells').uncheck()
  await dialog.getByRole('button', { name: 'Save Rule' }).click()
  await expect(dialog.getByRole('status')).toContainText('Saved')
  await dialog.getByRole('button', { name: 'Close' }).click()
  const picker = page.getByRole('combobox', { name: 'Allowed values for A1' })
  await picker.selectOption('Open')
  await page.keyboard.press('Backspace')
  await expect(page.locator('.toolbar-status')).toBeVisible()
  await expect(page.locator('.toolbar-status')).toContainText('A1')
  await expect(cell(page, 'A1')).toHaveText('Open')
  await filterMenuCommand(page, 'Data Validation...')
  await dialog.getByRole('button', { name: /Remove validation rule/ }).click()
  await expect(dialog.getByRole('status')).toContainText('Removed')
  await dialog.getByRole('button', { name: 'Close' }).click()
  await expect(picker).toHaveCount(0)
  await cell(page, 'A1').press('Delete')
  await expect(cell(page, 'A1')).toHaveText('')
})

test('validation: unsupported rules do not block unrelated entries or offer list choices', async ({ page }) => {
  await openSavedValidationWorkbook(page, { validationRules: [{
    id: 'legacy', label: 'Older rule', range: { startRow: 1, endRow: 1, startCol: 0, endCol: 0 },
    validation: { validation_type: 'UnknownLegacyRule' },
  }] })
  await enterCellText(page, 'B1', 'abc')
  await cell(page, 'A2').click()
  await expect(page.locator('.list-cell select')).toHaveCount(0)
  await page.keyboard.press('Delete')
  await expect(page.locator('.toolbar-status')).toContainText('cannot be read')
  await expect(cell(page, 'A2')).toHaveText('Open')
  await filterMenuCommand(page, 'Data Validation...')
  await expect(page.locator('.rule-list .result-row')).toBeDisabled()
})

test('validation: large imported rules allow metadata updates without a dense scan', async ({ page }) => {
  await openSavedValidationWorkbook(page, { validationRules: [{
    id: 'statuses', label: 'Status', range: { startRow: 1, endRow: 499999, startCol: 0, endCol: 0 },
    validation: {
      validation_type: 'List', operator: 'Between', formula1: null, formula2: null, source: 'Open,Paid',
      allow_blank: true, show_dropdown: true, error_style: 'Stop',
      error_title: null, error_message: null, prompt_title: null, prompt_message: null,
    },
  }] })
  await filterMenuCommand(page, 'Data Validation...')
  const dialog = page.getByRole('dialog')
  await dialog.locator('.rule-list .result-row').click()
  await dialog.getByLabel('Rule name').fill('Payment status')
  await dialog.getByRole('button', { name: 'Update Rule' }).click()
  await expect(dialog.getByRole('status')).toContainText('Updated Payment status')
  await expect(dialog.locator('.rule-list .result-row')).toContainText('A2:A500000')
  await dialog.getByRole('button', { name: 'Validate A2:A500000' }).click()
  await expect(dialog.getByRole('alert')).toContainText('200,000 cells')
  expect(await page.evaluate(() => (window as any).__COMMAND_COUNTS__.validate_range_cmd ?? 0)).toBe(0)
})

test('validation: Cut checks literal equals text but permits a real formula after an incremental edit', async ({ page }) => {
  await installTauriMock(page, {
    initialCells: { '0:0': '=1+2', '1:0': 'Paid' },
    cellEvaluations: { '0:0': { cell_type: 'text', numeric_value: null, display: '=1+2' } },
    incrementalBatch: true,
    initialNativeMetadata: { sheet_states: { '1': { validationRules: [{
      id: 'required', label: 'Status',
      range: { startRow: 1, startCol: 0, endRow: 1, endCol: 0 },
      validation: { validation_type: 'List', operator: 'Between', formula1: null, formula2: null,
        source: 'Open,Paid', allow_blank: false, show_dropdown: true, error_style: 'Stop',
        error_title: null, error_message: null, prompt_title: null, prompt_message: null },
    }] } } },
  })
  await page.goto('/')
  await page.getByRole('button', { name: 'Open', exact: true }).click()
  await expect(page.locator('.toolbar-status')).toContainText('Opened')
  await useClipboardReadback(page)
  async function moveToStatus() {
    await cell(page, 'A1').click()
    await page.keyboard.press('Control+X')
    await expect(page.locator('.toolbar-status')).toContainText('Cut ready')
    await cell(page, 'A2').click()
    await page.keyboard.press('Control+V')
  }
  await moveToStatus()
  await expect(page.locator('.toolbar-status')).toContainText('A2 violates Status')
  await expect(cell(page, 'A1')).toHaveText('=1+2')
  await expect(cell(page, 'A2')).toHaveText('Paid')
  expect(await page.evaluate(() => (window as any).__COMMAND_COUNTS__.begin_workbook_transaction ?? 0)).toBe(0)
  await enterCellText(page, 'A1', '=1+3')
  await moveToStatus()
  await expect(page.locator('.toolbar-status')).toContainText('Moved 1 cell')
  await expect(cell(page, 'A2')).toHaveText('=1+3')
  expect(await page.evaluate(() => (window as any).__MOVE_CALLS__.length)).toBe(1)
})
