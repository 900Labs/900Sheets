import type { CellRange } from '../types'

export interface ValidationDefinition {
  validation_type: string
  operator: string
  formula1: string | null
  formula2: string | null
  source: string | null
  allow_blank: boolean
  show_dropdown: boolean
  error_style: string
  error_title: string | null
  error_message: string | null
  prompt_title: string | null
  prompt_message: string | null
}

export interface StoredValidationRule {
  id: string
  label: string
  range: CellRange
  validation: ValidationDefinition
}

export interface ValidationErrorData {
  row: number
  col: number
  error: string
}

export function checkValidationValue(validation: ValidationDefinition, value: string, isFormula = value.startsWith('=')): string | null {
  if (!isKnownValidation(validation)) return 'This saved rule cannot be read.'
  if (isFormula) return null
  if (!value.trim()) return validation.allow_blank ? null : 'Value is required'
  if (validation.validation_type === 'List') {
    if ((validation.source ?? '').startsWith('=')) return null
    const allowed = listValues(validation)
    return allowed.some((entry) => entry.toLowerCase() === value.trim().toLowerCase())
      ? null
      : `Value must be one of: ${allowed.join(', ')}`
  }
  const checkNumber = validation.validation_type === 'WholeNumber'
    || validation.validation_type === 'Decimal'
    || validation.validation_type === 'Date'
    || validation.validation_type === 'Time'
  const measured = validation.validation_type === 'TextLength' ? value.length : Number(value)
  if (checkNumber && !Number.isFinite(measured)) return 'Value must be numeric'
  if (validation.validation_type === 'WholeNumber' && !Number.isInteger(measured)) return 'Value must be a whole number'
  if (validation.validation_type === 'TextLength' && !Number.isFinite(measured)) return 'Text length could not be measured'
  if (validation.validation_type === 'Custom') return null

  const first = validation.formula1 == null || validation.formula1 === '' ? null : Number(validation.formula1)
  const second = validation.formula2 == null || validation.formula2 === '' ? null : Number(validation.formula2)
  const op = validation.operator
  const passes =
    op === 'Between' ? (first == null || measured >= first) && (second == null || measured <= second)
    : op === 'NotBetween' ? !((first == null || measured >= first) && (second == null || measured <= second))
    : op === 'Equal' ? first == null || measured === first
    : op === 'NotEqual' ? first == null || measured !== first
    : op === 'GreaterThan' ? first == null || measured > first
    : op === 'LessThan' ? first == null || measured < first
    : op === 'GreaterThanOrEqual' ? first == null || measured >= first
    : op === 'LessThanOrEqual' ? first == null || measured <= first
    : true

  return passes ? null : `Expected ${describeRule(validation)}`
}

export const ruleTypes: Record<string, string> = {
  WholeNumber: 'Whole number', Decimal: 'Decimal', TextLength: 'Text length',
  List: 'List', Date: 'Date', Time: 'Time', Custom: 'Custom formula',
}

export const comparisons: Record<string, string> = {
  Between: 'Between', NotBetween: 'Not between', Equal: 'Equal to', NotEqual: 'Not equal to',
  GreaterThan: 'Greater than', LessThan: 'Less than',
  GreaterThanOrEqual: 'Greater than or equal to', LessThanOrEqual: 'Less than or equal to',
}

export function isKnownValidation(rule: ValidationDefinition) {
  return !!rule && Object.hasOwn(ruleTypes, rule.validation_type)
    && Object.hasOwn(comparisons, rule.operator)
    && typeof rule.allow_blank === 'boolean'
    && [rule.formula1, rule.formula2, rule.source].every(value => value == null || typeof value === 'string')
}

export function twoBounds(operator: string) {
  return operator === 'Between' || operator === 'NotBetween'
}

export function listValues(rule: ValidationDefinition): string[] {
  const values = rule.source ?? ''
  if (values.startsWith('=')) return []
  return values.split(',').map(entry => entry.trim()).filter(Boolean)
}

export function describeRule(rule: ValidationDefinition) {
  const type = ruleTypes[rule.validation_type] ?? 'Unsupported rule'
  if (rule.validation_type === 'List') return `List · ${rule.source ?? ''}`
  if (rule.validation_type === 'Custom') return type
  if (twoBounds(rule.operator)) {
    const outside = rule.operator === 'NotBetween'
    if (!rule.formula1 && !rule.formula2) return type
    if (!rule.formula1) return `${type} ${outside ? 'greater than' : 'at most'} ${rule.formula2}`
    if (!rule.formula2) return `${type} ${outside ? 'less than' : 'at least'} ${rule.formula1}`
  }
  const limits = twoBounds(rule.operator) ? `${rule.formula1} and ${rule.formula2}` : rule.formula1
  return `${type} ${comparisons[rule.operator]?.toLowerCase() ?? ''} ${limits ?? ''}`.trim()
}

// A list with its arrow hidden still constrains choices from an overlapping rule.
export function dropdownValues(rules: StoredValidationRule[]): string[] {
  if (rules.some(rule => !isKnownValidation(rule.validation))) return []
  const lists = rules.filter(({ validation: v }) => v.validation_type === 'List' && !v.source?.startsWith('='))
  const primary = lists.find(({ validation: v }) => v.show_dropdown)
  if (!primary) return []
  const others = lists.filter(rule => rule !== primary)
    .map(rule => new Set(listValues(rule.validation).map(value => value.toLowerCase())))
  const constraints = rules.filter(rule => rule.validation.validation_type !== 'List')
  const seen = new Set<string>()
  return listValues(primary.validation).filter(value => {
    // A literal list choice must never cause the editor to insert a formula.
    const key = value.toLowerCase()
    if (value.startsWith('=') || seen.has(key) || !others.every(list => list.has(key))) return false
    if (constraints.some(rule => checkValidationValue(rule.validation, value))) return false
    seen.add(key)
    return true
  })
}
