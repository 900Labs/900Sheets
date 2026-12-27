<script module lang="ts">
  export type FindMatch = { row: number; col: number; matched_text: string }
  export type FindPreview = { count: number; hidden_count: number }
  type Options = {
    scope: { range: [number, number, number, number] | null; visible_only: boolean }
    matchCase: boolean
  }
  type Replacement = Options & { find: string; replace: string }
  export type ReplaceRequest = Replacement & {
    generation: number
    expected: FindPreview | null
    target: { row: number; col: number; expected_text: string } | null
  }
  type Snapshot<T> = { value: T; generation: number }
</script>

<script lang="ts">
  import { onDestroy, untrack } from 'svelte'
  import type { CellRange } from './types'
  import { cellKey, rangeLabel } from './utils/grid'

  let {
    query = $bindable(), replacement = $bindable(), matchCase = $bindable(),
    selection, hiddenRows, filtered, busy, search, preview, apply, select,
  }: {
    query: string
    replacement: string
    matchCase: boolean
    selection: CellRange
    hiddenRows: Record<number, boolean>
    filtered: boolean
    busy: boolean
    search: (args: Options & { query: string }) => Promise<Snapshot<FindMatch[]>>
    preview: (args: Replacement) => Promise<Snapshot<FindPreview>>
    apply: (args: ReplaceRequest) => Promise<string>
    select: (result: FindMatch) => void
  } = $props()

  let scope = $state(untrack(() => filtered ? 'visible' : 'sheet'))
  let results = $state.raw<Snapshot<FindMatch[]> | null>(null)
  let plan = $state.raw<Snapshot<FindPreview> | null>(null)
  let index = $state(0)
  let pending = $state('')
  let error = $state('')
  let message = $state('')
  let list = $state<HTMLDivElement>()
  let listHeight = $state(0)
  let queryInput: HTMLInputElement
  let request = 0
  const current = $derived(results?.value[index])
  const unavailable = $derived(busy || !query.trim())
  const disabled = $derived(unavailable || !!pending)
  // Keep the rendered list small without limiting keyboard navigation.
  const pageSize = 50
  const start = $derived(Math.floor(index / pageSize) * pageSize)
  const matches = $derived(results?.value ?? [])
  const options: Options = $derived({
    matchCase,
    scope: {
      range: scope === 'selection' ? [selection.startRow, selection.startCol, selection.endRow, selection.endCol] : null,
      visible_only: scope !== 'sheet',
    },
  })

  onDestroy(() => { request++ })

  // Preview and error messages can shrink the list on a short screen.
  $effect(() => {
    if (current && listHeight) {
      list?.querySelector('[aria-current="true"]')?.scrollIntoView({ block: 'nearest' })
    }
  })

  function invalidate(clearMatches = true) {
    request++
    pending = ''
    error = ''
    message = ''
    plan = null
    if (clearMatches) {
      results = null
      index = 0
    }
  }

  function goTo(next: number) {
    if (!matches.length) return
    index = (next + matches.length) % matches.length
    select(matches[index])
  }

  async function find(backward = false, after?: FindMatch) {
    if (disabled) return
    const id = ++request
    error = ''
    pending = 'Searching…'
    try {
      const found = await search({ ...options, query })
      if (id !== request) return
      results = found
      if (plan && plan.generation !== found.generation) plan = null
      const next = after
        ? found.value.findIndex(hit => hit.row > after.row || (hit.row === after.row && hit.col > after.col))
        : backward ? found.value.length - 1 : 0
      goTo(Math.max(0, next))
    } catch (reason) {
      if (id !== request) return
      results = null
      error = String(reason)
    } finally {
      if (id === request) pending = ''
    }
  }

  function step(backward: boolean) {
    if (disabled) return
    if (matches.length) goTo(index + (backward ? -1 : 1))
    else void find(backward)
  }

  function changePage(offset: number) {
    const next = start + offset * pageSize
    if (!disabled && next >= 0 && next < matches.length) goTo(next)
  }

  async function checkChanges() {
    if (disabled) return
    invalidate(false)
    const id = request
    pending = 'Checking replacements…'
    try {
      const checked = await preview({ ...options, find: query, replace: replacement })
      if (id === request) plan = checked
    } catch (reason) {
      if (id === request) error = String(reason)
    } finally {
      if (id === request) pending = ''
    }
  }

  async function replace(all: boolean) {
    if (disabled) return
    const snapshot = all ? plan : results
    const hit = all ? undefined : current
    if (!snapshot || (all ? !plan?.value.count : !hit)) return
    const args = {
      ...options, find: query, replace: replacement, generation: snapshot.generation,
      expected: all && plan ? plan.value : null,
      target: hit ? { row: hit.row, col: hit.col, expected_text: hit.matched_text } : null,
    }
    invalidate()
    const id = request
    pending = 'Replacing…'
    try {
      const status = await apply(args)
      if (id !== request) return
      message = status
      pending = ''
      if (hit) await find(false, hit)
    } catch (reason) {
      if (id === request) error = String(reason)
    } finally {
      if (id === request) pending = ''
      if (queryInput?.isConnected && document.activeElement === document.body) queryInput.focus()
    }
  }
</script>

<div class="panel-body form-grid find-body">
  <div class="fields">
    <label>Find
      <input class="panel-input" placeholder="Text or value" readonly={busy} bind:this={queryInput} bind:value={query} oninput={() => invalidate()}
        onkeydown={(event) => {
          if (event.key === 'Enter' && !event.isComposing) {
            event.preventDefault()
            step(event.shiftKey)
          }
        }} />
    </label>
    <label>Replace with
      <input class="panel-input" placeholder="Replacement" readonly={busy} bind:value={replacement} oninput={() => invalidate(false)} />
    </label>
    <label>Search in
      <select class="panel-input" disabled={busy} bind:value={scope} onchange={() => invalidate()}>
        <option value="sheet">Entire sheet</option>
        <option value="visible">Visible rows</option>
        <option value="selection">Selection · {rangeLabel(selection)}</option>
      </select>
    </label>
    <label class="check-row"><input type="checkbox" disabled={busy} bind:checked={matchCase} onchange={() => invalidate()} /> Match case</label>
  </div>
  {#if filtered}
    <p class="panel-note">{scope === 'sheet' ? 'Includes hidden rows. A hidden match leaves the grid selection in place.' : 'Hidden rows are excluded.'}</p>
  {/if}
  <div class="panel-actions">
    <button type="button" class="primary-btn" disabled={unavailable} aria-disabled={disabled} onclick={() => find()}>Find</button>
    <button type="button" class="secondary-btn" disabled={unavailable} aria-disabled={disabled} onclick={() => step(true)} title="Shift+Enter in Find">Find Previous</button>
    <button type="button" class="secondary-btn" disabled={unavailable} aria-disabled={disabled} onclick={() => step(false)} title="Enter in Find">Find Next</button>
  </div>
  <div class="panel-actions replacements">
    <button type="button" class="secondary-btn" disabled={disabled || !current} onclick={() => replace(false)}>Replace Next</button>
    <button type="button" class="secondary-btn" disabled={unavailable} aria-disabled={disabled} onclick={checkChanges}>Preview</button>
    <button type="button" class="primary-btn" disabled={disabled || !plan?.value.count} onclick={() => replace(true)}>Replace All</button>
  </div>
  {#if error}
    <p class="sort-range-error" role="alert">{error}</p>
  {/if}
  <div role="status" aria-live="polite">
    {#if pending}
      {pending}
    {:else if plan}
      <p class="summary">{plan.value.count.toLocaleString()} {plan.value.count === 1 ? 'cell' : 'cells'} will change{plan.value.hidden_count ? ` · ${plan.value.hidden_count.toLocaleString()} hidden` : ''}</p>
    {:else if message}
      <p class="summary">{message}</p>
    {:else if !error}
      <p class="panel-note">Find a cell to replace one occurrence. Preview the changes before replacing all.</p>
    {/if}
    {#if results}
      <p class="position">{current ? `${index + 1} of ${matches.length.toLocaleString()} · ${cellKey(current.row, current.col)}${hiddenRows[current.row] ? ' · Hidden' : ''}` : 'No matches'}</p>
    {/if}
  </div>
  {#if current}
    {#if matches.length > pageSize}
      <div class="pager">
        <button type="button" class="secondary-btn" aria-disabled={disabled || start === 0} onclick={() => changePage(-1)}>Previous page</button>
        <span>{start + 1}–{Math.min(start + pageSize, matches.length)}</span>
        <button type="button" class="secondary-btn" aria-disabled={disabled || start + pageSize >= matches.length} onclick={() => changePage(1)}>Next page</button>
      </div>
    {/if}
    <div class="result-list" bind:this={list} bind:clientHeight={listHeight}>
      {#each matches.slice(start, start + pageSize) as hit, offset}
        <button type="button" class="result-row" aria-current={start + offset === index} onclick={() => goTo(start + offset)}>
          <span>{cellKey(hit.row, hit.col)}{hiddenRows[hit.row] ? ' · Hidden' : ''}</span>
          <span title={hit.matched_text}>{hit.matched_text}</span>
        </button>
      {/each}
    </div>
  {/if}
</div>

<style>
  .find-body { grid-template-columns: minmax(0, 1fr); gap: 10px; }
  .fields { display: grid; grid-template-columns: repeat(2, minmax(0, 1fr)); gap: 8px 12px; }
  .fields label { min-width: 0; }
  .check-row { align-self: end; min-height: 30px; }
  button:disabled, button[aria-disabled="true"] { opacity: .5; cursor: default; }
  .pager { display: flex; align-items: center; justify-content: space-between; gap: 4px; font-size: 12px; }
  .pager button { padding: 4px 7px; }
  .replacements { border-top: 1px solid var(--border); padding-top: 10px; }
  .replacements button:first-child { margin-right: auto; }
  .summary { border-left: 3px solid var(--accent); background: var(--accent-bg); padding: 7px 10px; overflow-wrap: anywhere; }
  .position { color: var(--text-muted); margin-top: 6px; font-size: 12px; }
  .result-list { margin-top: 0; min-height: 44px; max-height: min(320px, 32vh); grid-template-columns: minmax(0, 1fr); }
  .result-row[aria-current="true"] { background: var(--accent-bg); box-shadow: inset 3px 0 var(--accent); }
  .result-row span { white-space: nowrap; overflow: hidden; text-overflow: ellipsis; }
  .result-row span:first-child { font-weight: 600; }
  @media (max-width: 420px) {
    .fields { grid-template-columns: 1fr; }
    .panel-actions { gap: 5px; }
    .panel-actions button { padding: 5px 7px; }
  }
</style>
