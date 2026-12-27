/**
 * Normalize saved filters and strip legacy preview markup across all sheets.
 * @param {object} states
 */
export function cleanSheetStates(states) {
  return Object.fromEntries(Object.entries(states).map(([id, state]) => {
    if (!state || typeof state !== 'object' || Array.isArray(state)) return [id, {}]
    const { chartSvg, chartDefinition, ...rest } = state
    // The grid, direct edits and native commands must agree on each hidden row.
    if (rest.hiddenRows !== undefined) {
      /** @type {Record<number, boolean>} */
      const rows = {}
      for (const [key, hidden] of Object.entries(rest.hiddenRows ?? {})) {
        const row = Number(key)
        if (hidden && Number.isInteger(row) && row >= 0 && row < 1_000_000) rows[row] = true
      }
      rest.hiddenRows = rows
    }
    const definition = canonicalChartDefinition(chartDefinition)
    const hadLegacyPreview = typeof chartSvg === 'string' && chartSvg.length > 0
    return [id, {
      ...rest,
      chartDefinition: definition,
      chartPreviewExists: definition !== null || rest.chartPreviewExists === true || hadLegacyPreview,
    }]
  }))
}

/**
 * Workbook colors use hex RGB.
 * @param {unknown} value
 */
export function safeCellColor(value) {
  if (typeof value !== 'string' || !/^#[0-9a-f]{6}$/i.test(value)) return null
  return value
}

/**
 * Validate the exact bounded chart input before passing native metadata to IPC.
 * @param {unknown} value
 * @returns {value is {range: {startRow: number, endRow: number, startCol: number, endCol: number}, config: {title: string, chart_type: string, series: Array<{name: string, x_column: number, y_column: number, color: null}>, header_row: number, data_start_row: number, data_end_row: number, x_axis_label: string, y_axis_label: string, legend_position: string}}}
 */
export function isSafeChartDefinition(value) {
  if (!value || typeof value !== 'object') return false
  const v = /** @type {Record<string, any>} */ (value)
  const r = v.range, c = v.config
  if (!r || typeof r !== 'object' || !c || typeof c !== 'object') return false
  const integer = (/** @type {unknown} */ n, /** @type {number} */ max) => Number.isInteger(n) && /** @type {number} */ (n) >= 0 && /** @type {number} */ (n) < max
  if (!integer(r.startRow, 1000000) || !integer(r.endRow, 1000000) || !integer(r.startCol, 16384) || !integer(r.endCol, 16384)) return false
  if (r.startRow >= r.endRow || r.startCol > r.endCol || (r.endRow - r.startRow + 1) * (r.endCol - r.startCol + 1) > 200000) return false
  const text = (/** @type {unknown} */ s) => typeof s === 'string' && s.length <= 1000
  if (!text(c.title) || !text(c.x_axis_label) || !text(c.y_axis_label) || !['Column', 'Bar', 'Line', 'Area', 'Pie', 'Doughnut', 'Scatter'].includes(c.chart_type) || !['Bottom', 'Top', 'Left', 'Right', 'None'].includes(c.legend_position)) return false
  if (c.header_row !== r.startRow || c.data_start_row !== r.startRow + 1 || c.data_end_row !== r.endRow || !Array.isArray(c.series) || c.series.length !== 1) return false
  const s = c.series[0]
  return !!s && text(s.name) && s.color === null && integer(s.x_column, 16384) && integer(s.y_column, 16384) && s.x_column !== s.y_column && s.x_column >= r.startCol && s.x_column <= r.endCol && s.y_column >= r.startCol && s.y_column <= r.endCol
}

/** @param {unknown} value */
export function canonicalChartDefinition(value) {
  if (!isSafeChartDefinition(value)) return null
  const { range: r, config: c } = value
  const s = c.series[0]
  return { range: { startRow: r.startRow, endRow: r.endRow, startCol: r.startCol, endCol: r.endCol }, config: { title: c.title, chart_type: c.chart_type, series: [{ name: s.name, x_column: s.x_column, y_column: s.y_column, color: null }], header_row: c.header_row, data_start_row: c.data_start_row, data_end_row: c.data_end_row, x_axis_label: c.x_axis_label, y_axis_label: c.y_axis_label, legend_position: c.legend_position } }
}
