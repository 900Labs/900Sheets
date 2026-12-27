import { test } from 'node:test'
import assert from 'node:assert/strict'
import { canonicalChartDefinition, cleanSheetStates, safeCellColor } from '../../src/lib/utils/previewSafety.js'
import { structuralMetadataBlockers } from '../../src/lib/utils/clipboard.js'

test('removes legacy chart markup across sheets while preserving the chart guard', () => {
  const states = cleanSheetStates({ first: { chartSvg: '<svg>sentinel</svg>', chartTitle: 'Sales' }, second: { chartSvg: '<div>sentinel</div>' }, third: {} })
  assert.deepEqual(states.first, { chartTitle: 'Sales', chartDefinition: null, chartPreviewExists: true })
  assert.equal('chartSvg' in states.second, false)
  assert.deepEqual(structuralMetadataBlockers(states.second), ['charts'])
  assert.equal(states.third.chartPreviewExists, false)
})

test('restored filters use unique in-grid row numbers and boolean flags on every sheet', () => {
  const states = cleanSheetStates({
    first: { hiddenRows: { '02': 1, '2': true, '3': false, '-1': true, '1.5': true, '1000000': true } },
    second: { hiddenRows: { '999999': 1 } },
  })
  assert.deepEqual(states.first.hiddenRows, { '2': true })
  assert.deepEqual(states.second.hiddenRows, { '999999': true })
})

test('accepts supported workbook colors and rejects CSS declarations', () => {
  assert.equal(safeCellColor('#aBc123'), '#aBc123')
  assert.equal(safeCellColor('#aBc123; color: red'), null)
  assert.equal(safeCellColor('red'), null)
  assert.equal(safeCellColor(null), null)
})

test('validates chart definitions and strips unknown metadata', () => {
  const definition = { range: { startRow: 0, endRow: 2, startCol: 0, endCol: 1 }, config: { title: 'Sales', chart_type: 'Column', series: [{ name: 'Amount', x_column: 0, y_column: 1, color: null }], header_row: 0, data_start_row: 1, data_end_row: 2, x_axis_label: 'Month', y_axis_label: 'Amount', legend_position: 'Bottom', chartSvg: '<svg>sentinel</svg>' } }
  assert.equal(canonicalChartDefinition(definition).config.chartSvg, undefined)
  assert.equal(canonicalChartDefinition({ ...definition, range: { ...definition.range, endRow: 999999 } }), null)
  assert.equal(canonicalChartDefinition({ ...definition, config: { ...definition.config, chart_type: 'Other' } }), null)
  const states = cleanSheetStates({ first: { chartDefinition: definition, chartPreviewExists: false } })
  assert.deepEqual(structuralMetadataBlockers(states.first), ['charts'])
})
