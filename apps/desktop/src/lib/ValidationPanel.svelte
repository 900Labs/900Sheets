<script lang="ts">
  import { onDestroy, untrack } from 'svelte'
  import type { CellRange } from './types'
  import { cellKey, normalizeRange, rangeLabel } from './utils/grid'
  import {
    comparisons, describeRule, isKnownValidation, listValues, ruleTypes, twoBounds,
    type StoredValidationRule, type ValidationErrorData,
  } from './utils/validation'

  let { selection, rules, hiddenRows, busy, canScan, validate, change, select, navigate }: {
    selection: CellRange
    rules: StoredValidationRule[]
    hiddenRows: Record<number, boolean>
    busy: boolean
    canScan: (range: CellRange) => boolean
    validate: (rule: StoredValidationRule) => Promise<ValidationErrorData[]>
    change: (previous: StoredValidationRule | null, next: StoredValidationRule | null) => Promise<void>
    select: (range: CellRange) => void
    navigate: (result: ValidationErrorData) => void
  } = $props()

  // Choosing a saved rule must never retarget it to the current grid selection.
  const original = untrack(() => normalizeRange(selection))
  const pageSize = 25
  let editing = $state<StoredValidationRule | null>(null)
  let draft = $state<StoredValidationRule>(untrack(newRule))
  const rule = $derived(draft.validation)
  const isList = $derived(rule.validation_type === 'List')
  const custom = $derived(rule.validation_type === 'Custom')
  const fromRange = $derived(isList && rule.source?.startsWith('='))
  const range = $derived(rangeLabel(draft.range))
  // Imported formula bounds can be preserved even though we cannot evaluate them.
  const preserved = $derived(!!editing && !isList && !custom
    && rule.validation_type === editing.validation.validation_type && rule.operator === editing.validation.operator
    && rule.formula1 === editing.validation.formula1 && rule.formula2 === editing.validation.formula2
    && !!problem())
  let request = 0
  let saving = $state(false)
  let checking = $state(false)
  let message = $state('')
  let error = $state('')
  let issues = $state.raw<ValidationErrorData[]>([])
  let start = $state(0)
  let resultList = $state<HTMLDivElement>()
  const disabled = $derived(busy || saving)
  onDestroy(() => { request++ })

  function newRule(): StoredValidationRule {
    return {
      id: '', label: `Validation ${rules.length + 1}`, range: original,
      validation: {
        validation_type: 'WholeNumber', operator: 'Between', formula1: '0', formula2: '100',
        source: null, allow_blank: true, show_dropdown: false, error_style: 'Stop',
        error_title: 'Invalid value', error_message: 'The selected value does not match the validation rule.',
        prompt_title: null, prompt_message: null,
      },
    }
  }

  function invalidate() {
    request++
    checking = false
    issues = []
    start = 0
    message = ''
    error = ''
  }

  function load(saved: StoredValidationRule | null) {
    invalidate()
    editing = saved
    draft = saved ? $state.snapshot(saved) : newRule()
    if (!hiddenRows[draft.range.startRow]) select(draft.range)
  }

  function setType(type: string) {
    invalidate()
    const list = type === 'List'
    rule.validation_type = type
    rule.operator = 'Between'
    rule.source = list ? '' : null
    rule.show_dropdown = list
    rule.formula1 = list ? null : type === 'Custom' ? '' : '0'
    rule.formula2 = list || type === 'Custom' ? null : '100'
  }

  function setOperator(operator: string) {
    invalidate()
    rule.operator = operator
    rule.formula2 = twoBounds(operator) ? rule.formula2 ?? '' : null
  }

  function problem(): string {
    if (isList) return fromRange || listValues(rule).length ? '' : 'Enter at least one allowed value.'
    if (custom) return rule.formula1?.trim() ? '' : 'Enter a formula to preserve in the workbook.'
    if (!Object.hasOwn(ruleTypes, rule.validation_type) || !Object.hasOwn(comparisons, rule.operator)) {
      return 'Choose a supported rule type and comparison.'
    }
    const limits = twoBounds(rule.operator)
      ? [rule.formula1, rule.formula2].filter(n => n !== null && n !== '') : [rule.formula1]
    if (!limits.length) return 'Enter a minimum, a maximum or both.'
    if (limits.some(n => !n?.trim() || !Number.isFinite(Number(n)))) return 'Enter a number for each limit.'
    if (rule.validation_type === 'TextLength' && limits.some(n => Number(n) < 0 || !Number.isInteger(Number(n)))) {
      return 'Use whole numbers of zero or more for text length.'
    }
    if (Number(limits[0]) > Number(limits[1])) return 'The minimum cannot exceed the maximum.'
    return ''
  }

  async function check(prefix = '') {
    invalidate()
    error = problem()
    if (error) return
    const id = request
    checking = true
    try {
      const results = await validate($state.snapshot(draft))
      if (request !== id) return
      issues = results
      const count = results.length
      message = prefix + (count ? `${count.toLocaleString()} issue${count === 1 ? '' : 's'} in ${range}`
        : custom || fromRange ? 'No blank-cell issues found.' : `No issues found in ${range}.`)
    } catch (reason) {
      if (id === request) error = prefix + (reason instanceof Error ? reason.message : String(reason))
    } finally {
      if (id === request) checking = false
    }
  }

  async function save() {
    invalidate()
    error = preserved ? '' : problem()
    if (error) return
    const next = $state.snapshot(draft)
    next.id = editing?.id ?? `validation-${Date.now()}`
    next.label = next.label.trim() || newRule().label
    const action = editing ? 'Updated' : 'Saved'
    saving = true
    try {
      await change(editing, next)
      editing = next
      draft = $state.snapshot(next)
      if (preserved) message = `${action} ${next.label}. Existing limits preserved.`
      else if (!canScan(next.range)) message = `${action} ${next.label}. This range is too large to check at once.`
      else void check(`${action} ${next.label}. `)
    } catch (reason) {
      error = reason instanceof Error ? reason.message : String(reason)
    } finally {
      saving = false
    }
  }

  async function remove(saved: StoredValidationRule) {
    invalidate()
    saving = true
    try {
      await change(saved, null)
      if (editing?.id === saved.id) load(null)
      message = `Removed ${saved.label}.`
    } catch (reason) {
      error = reason instanceof Error ? reason.message : String(reason)
    } finally {
      saving = false
    }
  }

  function page(offset: number) {
    start += offset
    if (resultList) resultList.scrollTop = 0
  }
</script>

<div class="panel-body form-grid validation-panel">
  <div class="summary">
    <strong>{editing ? 'Edit rule' : 'New rule'} · {range}</strong>
    {#if editing}
      <button type="button" class="secondary-btn" disabled={disabled} onclick={() => load(null)}>New rule for {rangeLabel(original)}</button>
    {/if}
  </div>
  <fieldset disabled={disabled} oninput={invalidate} onchange={invalidate}>
    <label>Rule name<input class="panel-input" bind:value={draft.label} /></label>
    <div class="pair">
      <label>Rule type
        <select class="panel-input" value={rule.validation_type} onchange={event => setType(event.currentTarget.value)}>
          {#each Object.entries(ruleTypes) as [key, label]}<option value={key}>{label}</option>{/each}
        </select>
      </label>
      {#if !isList && !custom}
        <label>Comparison
          <select class="panel-input" value={rule.operator} onchange={event => setOperator(event.currentTarget.value)}>
            {#each Object.entries(comparisons) as [key, label]}<option value={key}>{label}</option>{/each}
          </select>
        </label>
      {/if}
    </div>
    {#if isList}
      <label>Allowed values<input class="panel-input" bind:value={rule.source} placeholder="Open, Paid, Pending" /></label>
      <p class="hint">{fromRange ? 'Range and named lists are preserved for Excel. Only the blank setting is checked here.' : 'Separate entries with commas.'}</p>
    {:else if custom}
      <label>Formula<input class="panel-input" bind:value={rule.formula1} /></label>
      <p class="hint">Custom formulas are preserved for Excel. Only the blank setting is checked here.</p>
    {:else}
      <div class="pair">
        <label>{twoBounds(rule.operator) ? 'Minimum' : 'Value'}<input class="panel-input" bind:value={rule.formula1} /></label>
        {#if twoBounds(rule.operator)}
          <label>Maximum<input class="panel-input" bind:value={rule.formula2} /></label>
        {/if}
      </div>
      {#if preserved}
        <p class="hint">These saved limits cannot be checked here. You can keep them or enter numeric limits.</p>
      {:else if rule.validation_type === 'Date' || rule.validation_type === 'Time'}
        <p class="hint">Use spreadsheet serial numbers for dates and fractions of a day for times.</p>
      {/if}
    {/if}
    <div class="checks">
      <label class="check-row"><input type="checkbox" bind:checked={rule.allow_blank} /> Allow blank cells</label>
      {#if isList}
        <label class="check-row"><input type="checkbox" bind:checked={rule.show_dropdown} /> Show dropdown in cell</label>
      {/if}
    </div>
  </fieldset>
  <div class="panel-actions">
    <button type="button" class="secondary-btn" disabled={disabled || checking || preserved} onclick={() => check()}>Validate {range}</button>
    <button type="button" class="primary-btn" disabled={disabled} onclick={save}>{editing ? 'Update Rule' : 'Save Rule'}</button>
  </div>
  {#if error}
    <p role="alert">{error}</p>
  {:else if checking || message}
    <p role="status">{checking ? 'Checking cells…' : message}</p>
  {/if}
  {#if issues.length}
    <section aria-label="Validation issues">
      <div class="summary">
        <span>Choose a cell to edit it.</span>
        {#if issues.length > pageSize}
          <div class="pages">
            <button type="button" class="secondary-btn" disabled={!start} onclick={() => page(-pageSize)}>Previous</button>
            {start + 1}–{Math.min(start + pageSize, issues.length)}
            <button type="button" class="secondary-btn" disabled={start + pageSize >= issues.length} onclick={() => page(pageSize)}>Next</button>
          </div>
        {/if}
      </div>
      <div class="result-list" bind:this={resultList}>
        {#each issues.slice(start, start + pageSize) as issue}
          <button type="button" class="result-row" disabled={!!hiddenRows[issue.row]} onclick={() => navigate(issue)}>
            <strong>{cellKey(issue.row, issue.col)}</strong>
            <span>{issue.error}{hiddenRows[issue.row] ? ' · Hidden. Clear the filter to edit.' : ''}</span>
          </button>
        {/each}
      </div>
    </section>
  {/if}
  {#if rules.length}
    <section aria-label="Saved rules">
      <h3>Saved rules on this sheet</h3>
      <div class="rule-list">
        {#each rules as saved}
          {@const readable = isKnownValidation(saved.validation)}
          <div class="rule-row">
            <button type="button" class="result-row" disabled={disabled || !readable} aria-pressed={editing?.id === saved.id} onclick={() => load(saved)}>
              <strong>{rangeLabel(saved.range)}</strong>
              <span>{saved.label}<small>{readable ? describeRule(saved.validation) : 'Unsupported saved rule'}</small></span>
            </button>
            <button type="button" class="icon-btn small" disabled={disabled} onclick={() => remove(saved)} aria-label={`Remove validation rule ${saved.label} from ${rangeLabel(saved.range)}`}>×</button>
          </div>
        {/each}
      </div>
    </section>
  {/if}
</div>

<style>
  .validation-panel, fieldset, section, label, .rule-row { min-width: 0; grid-template-columns: minmax(0, 1fr); }
  .validation-panel { overflow-wrap: anywhere; }
  .summary, .pages, .checks { display: flex; align-items: center; flex-wrap: wrap; gap: 8px; }
  .summary { justify-content: space-between; }
  .checks { gap: 8px 18px; }
  fieldset { display: grid; border: 0; gap: 10px; }
  .pair { display: grid; grid-template-columns: repeat(auto-fit, minmax(min(155px, 100%), 1fr)); gap: 10px; }
  .panel-input { min-width: 0; }
  .panel-actions { justify-content: flex-end; }
  .hint, small, .summary > span { color: var(--text-muted); font-size: 12px; }
  h3 { font-size: 13px; font-weight: 600; margin-bottom: 6px; }
  section { border-top: 1px solid var(--border); padding-top: 10px; }
  .rule-row { grid-template-columns: minmax(0, 1fr) auto; }
  .result-row { grid-template-columns: minmax(48px, 24%) minmax(0, 1fr); }
  small { display: block; white-space: nowrap; overflow: hidden; text-overflow: ellipsis; }
  .result-row[aria-pressed=true] { background: var(--accent-bg); box-shadow: inset 3px 0 var(--accent); }
  [role=status], [role=alert] { padding: 8px 10px; background: var(--bg-alt); border-radius: 4px; }
  [role=alert] { color: #983224; background: #fff3f0; }
  button:disabled { opacity: .65; cursor: default; }
</style>
