<script lang="ts">
  import { invoke as invokeNative, type InvokeArgs } from '@tauri-apps/api/core'
  import { getCurrentWindow } from '@tauri-apps/api/window'
  import { open, save } from '@tauri-apps/plugin-dialog'
  import { onMount, tick } from 'svelte'
  import FindReplace, { type FindMatch, type FindPreview, type ReplaceRequest } from './lib/FindReplace.svelte'
  import type {
    SheetInfo, CellData, CellRange, ClipboardData, CellFormat, CellFormatMap,
    NativeBackupEntry, NativeBackupInspection, NativeBackupWriteResult, NativeSaveResult,
    RecoveryEntry, RecoveryInspection,
  } from './lib/types'
  import {
    MAX_GRID_COLS,
    MAX_GRID_ROWS,
    colLabel,
    cellKey,
    countIndexesBefore,
    normalizeRange,
    parseA1Range,
    parseCellKey,
    rangeContains,
    rangeLabel,
    rangeSize,
    sortedHiddenRows,
    visibleRowAt,
  } from './lib/utils/grid'
  import { APP_LOCALES, isAppLocale, translate, type AppLocale } from './lib/utils/locale'
  import { MutationQueue } from './lib/utils/mutationQueue.js'
  import { createOperationProgress } from './lib/utils/operationProgress.js'
  import { RecoveryAutosave } from './lib/utils/recoveryAutosave.js'
  import { rebaseCopiedFormula, structuralMetadataBlockers } from './lib/utils/clipboard.js'
  import { cleanSheetStates, safeCellColor, isSafeChartDefinition, canonicalChartDefinition } from './lib/utils/previewSafety.js'
  import {
    STARTER_TEMPLATES,
    FIRST_RUN_STEPS,
    completeFirstRun,
    shouldShowFirstRun,
    templateCellChanges,
  } from './lib/utils/starterTemplates.js'

  type CellValueChange = { row: number; col: number; value: string }
  type SheetContext = { sheetId: number; stableId: string; session: number }
  type CellText = { value: string | undefined; display: string | undefined }
  type PendingCellChange = { value: string; display: string; sheet: SheetContext; confirmed: CellText }

  type EditFocusOptions = { selectText: boolean; cursorPosition?: number }

  function focusInput(node: HTMLInputElement, options: EditFocusOptions = { selectText: true }) {
    node.focus({ preventScroll: true })
    if (options.selectText) {
      node.select()
    } else {
      const cursorPosition = Math.max(0, Math.min(options.cursorPosition ?? node.value.length, node.value.length))
      node.setSelectionRange(cursorPosition, cursorPosition)
    }
  }

  let sheets: SheetInfo[] = $state([])
  let activeSheetId: number = $state(0)
  let activeSheetStableId: string = $state('')
  let cellContents: Record<string, string> = $state({})
  let cellDisplays: Record<string, string> = $state({})
  let cellNumericValues: Record<string, { source: string; value: number | null }> = $state({})
  let selectedRow: number = $state(0)
  let selectedCol: number = $state(0)
  let selectionStart: { row: number; col: number } = $state({ row: 0, col: 0 })
  let selectionEnd: { row: number; col: number } = $state({ row: 0, col: 0 })
  let editingCell: string | null = $state(null)
  let editValue: string = $state('')
  let editFocusOptions: EditFocusOptions = $state({ selectText: true })
  let formulaBarValue: string = $state('')
  let formulaBarDraftDirty: boolean = $state(false)
  let isSelecting: boolean = $state(false)
  let clipboard: (ClipboardData & {
    sourceRows: number[]
    sheetStableId: string
    sessionGeneration: number
    text: string
    written: Promise<boolean>
    invalidated?: 'changed' | 'canceled'
  }) | null = null
  let clipboardWriteGeneration = 0
  let pendingClipboardWrite: Promise<boolean> | null = null
  let renamingSheetId: number | null = $state(null)
  let renameValue: string = $state('')
  let canUndo: boolean = $state(false)
  let canRedo: boolean = $state(false)
  let statusMessage: string = $state('')
  let errorMessage: string = $state('')
  let sheetRefreshError: string = $state('')
  const toolbarError = $derived(errorMessage || sheetRefreshError)
  let progressLabel = $state('')
  const progress = createOperationProgress((label) => { progressLabel = label })
  const progressLabels: Record<string, string> = {
    import_native_file: 'Opening workbook',
    import_xlsx_file: 'Opening Excel workbook',
    import_csv_file: 'Importing CSV',
    import_json_file: 'Opening JSON',
    export_native_file: 'Saving workbook',
    export_xlsx_file: 'Exporting Excel workbook',
    export_csv_file: 'Exporting CSV',
    export_json_file: 'Exporting JSON',
    save_pdf_to_file: 'Exporting PDF',
    get_sheet_data: 'Loading sheet',
    batch_set_cells: 'Updating cells',
    move_cells: 'Moving cells',
    batch_set_formats: 'Formatting cells',
    sort_data: 'Sorting cells',
    preview_duplicates: 'Checking for duplicates',
    remove_duplicates: 'Removing duplicates',
    find_in_sheet_cmd: 'Finding cells',
    preview_replace_in_sheet: 'Checking replacements',
    replace_in_sheet_cmd: 'Replacing values',
    create_pivot_sheet: 'Building pivot table',
    undo_workbook_transaction: 'Undoing changes',
    redo_workbook_transaction: 'Redoing changes',
    list_native_backups: 'Loading backups',
    create_native_backup: 'Creating backup',
  }

  // Only time actual work. A file picker waiting for a choice is not busy.
  async function invoke<T>(command: string, args?: InvokeArgs): Promise<T> {
    const label = progressLabels[command]
    if (!label) return invokeNative<T>(command, args)
    const finish = progress.start(label)
    try {
      return await invokeNative<T>(command, args)
    } finally {
      finish()
    }
  }

  let currentFilePath: string | null = $state(null)
  let isDirty: boolean = $state(false)
  let mutationGeneration = 0
  let sessionGeneration = 0
  let sheetSelectionGeneration = 0
  let sheetSelectionTail: Promise<void> = Promise.resolve()
  let selectingSheetId: number | null = $state(null)
  const sheetSelectionInProgress = $derived(selectingSheetId !== null)
  let sheetSelectionSucceeded = false
  let sheetNeedsRetry = $state(false)
  let saveInProgress: boolean = $state(false)
  let saveCompletion: Promise<void> = Promise.resolve()
  let gridChangeInProgress = $state(false)
  let gridGeneration = 0
  let clipboardActionGeneration = 0
  let replacementInProgress: boolean = $state(false)
  let closeInProgress: boolean = $state(false)
  const controlsPaused = $derived(sheetSelectionInProgress || replacementInProgress || closeInProgress)
  const sheetControlsPaused = $derived(controlsPaused || sheetNeedsRetry)
  let autosaveDelay: number = $state(750)
  let recoveryEntries: RecoveryEntry[] = $state([])
  let backupEntries: NativeBackupEntry[] = $state([])
  let storageInspection: RecoveryInspection | NativeBackupInspection | null = $state(null)
  let storageInspectionKind: 'recovery' | 'backup' | null = $state(null)
  let showFirstRun: boolean = $state(false)
  const mutationQueue = new MutationQueue()
  let transactionTail: Promise<void> = Promise.resolve()
  let sheetDataTail: Promise<void> = Promise.resolve()
  let loadedSheet: SheetContext | null = null
  let latestCellEditFailure: { error: unknown } | undefined
  const pendingCellChanges = new Map<string, PendingCellChange>()
  let recoveryId = $state(newRecoveryId())
  let recoveryCleanupPending: { id: string; rotateAfterCleanup: boolean } | null = $state(null)
  let recoveryAutosaveFailed = false
  let recoveryAutosaveFailureMessage: string = $state('')
  const recoveryAutosave = new RecoveryAutosave({
    delay: 750,
    flush: () => flushPendingMutations(),
    write: () => invoke('write_recovery_snapshot', {
      recoveryId,
      metadata: nativeMetadata(),
    }),
    onError: (error) => {
      recoveryAutosaveFailed = true
      recoveryAutosaveFailureMessage = `Crash recovery is not current: ${describeError(error)}`
      // The recovery banner already reports the failed flush. Keep the edit
      // error in the toolbar so the user knows which action to retry.
      if (!latestCellEditFailure || latestCellEditFailure.error !== error || !errorMessage) {
        setError(error, 'Unable to update crash recovery')
      }
    },
    onSuccess: () => {
      if (!recoveryAutosaveFailed) return
      recoveryAutosaveFailed = false
      recoveryAutosaveFailureMessage = ''
      if (errorMessage.startsWith('Unable to update crash recovery:')) setStatus('Crash recovery resumed')
    },
  })

  function newRecoveryId(): string {
    return globalThis.crypto?.randomUUID?.() ?? `session-${Date.now()}-${Math.random().toString(36).slice(2)}`
  }
  let cellFormats: CellFormatMap = $state({})
  const selectedFormat = $derived(cellFormats[cellKey(selectedRow, selectedCol)] ?? {})
  const numberFormats = [
    { value: '', label: 'General' },
    { value: '#,##0', label: 'Number' },
    { value: '#,##0.00', label: 'Number · 2 decimals' },
    { value: '$#,##0.00', label: 'Currency · USD ($)' },
    { value: '0%', label: 'Percentage' },
    { value: '0.00%', label: 'Percentage · 2 decimals' },
    { value: 'yyyy-mm-dd', label: 'Date · YYYY-MM-DD' },
    { value: 'mm/dd/yyyy', label: 'Date · MM/DD/YYYY' },
    { value: 'hh:mm', label: 'Time · HH:MM' },
  ]
  const hasUnsavedDraft = $derived(
    (editingCell !== null && editValue !== (cellContents[editingCell] ?? ''))
    || (formulaBarDraftDirty && formulaBarValue !== (cellContents[cellKey(selectedRow, selectedCol)] ?? ''))
  )
  const documentSaveLabel = $derived(saveInProgress ? 'Saving…'
    : isDirty || hasUnsavedDraft ? 'Unsaved changes'
      : currentFilePath ? 'Saved to this computer' : 'Not saved yet')
  type MenuKey = 'file' | 'edit' | 'view' | 'insert' | 'format' | 'data' | 'tools' | 'help'
  type ToolbarMenuKey = 'data' | 'analyze' | 'output'
  type PanelKey =
    | 'sortRange' | 'duplicates' | 'functions' | 'find' | 'chart' | 'pivot' | 'validation' | 'conditional' | 'print' | 'protection'
    | 'comment' | 'goalSeek' | 'filter' | 'namedRanges' | 'structure' | 'templates' | 'shortcuts' | 'storage' | 'locale' | 'about'
  type MenuAction =
    | 'newWorkbook' | 'templates' | 'openNative' | 'openXlsx' | 'importCsv' | 'importJson' | 'saveNative' | 'saveXlsx' | 'exportCsv' | 'exportJson' | 'exportPdf'
    | 'undo' | 'redo' | 'cut' | 'copy' | 'paste' | 'delete' | 'findReplace'
    | 'toggleFormulaBar' | 'toggleGridlines' | 'toggleCompact' | 'zoomIn' | 'zoomOut' | 'zoomReset' | 'freezePanes' | 'unfreezePanes'
    | 'functions' | 'addSheet' | 'comment' | 'chart' | 'pivot' | 'structure' | 'insertRow' | 'deleteRow' | 'insertColumn' | 'deleteColumn'
    | 'bold' | 'italic' | 'underline' | 'strike' | 'alignLeft' | 'alignCenter' | 'alignRight' | 'wrapText' | 'fillYellow' | 'fillGreen' | 'fillRed' | 'textBlue' | 'textRed' | 'conditional'
    | 'sortRange' | 'sortAsc' | 'sortDesc' | 'filter' | 'clearFilter' | 'removeDuplicates' | 'namedRanges' | 'validation'
    | 'protection' | 'lockRange' | 'unlockRange' | 'goalSeek' | 'shortcuts' | 'storage' | 'locale' | 'about' | 'notReady'

  interface MenuItem {
    label: string
    action: MenuAction
    shortcut?: string
    disabled?: boolean
  }

  interface MenuDefinition {
    key: MenuKey
    label: string
    sections: MenuItem[][]
  }

  interface ValidationErrorData {
    row: number
    col: number
    error: string
  }

  interface ChartResult {
    title: string
    chart_type: string
    svg: string
  }

  interface ColumnInfo {
    col: number
    name: string
  }

  interface GoalSeekResult {
    success: boolean
    input_value: number
    achieved_value: number
    iterations: number
    error?: string | null
  }

  interface NativeOpenResult {
    sheets: SheetInfo[]
    metadata: Record<string, unknown>
  }

  interface TransactionStatus {
    can_undo: boolean
    can_redo: boolean
  }

  interface TransactionRestoreResult extends TransactionStatus {
    sheets: SheetInfo[]
    metadata: Record<string, unknown>
  }

  interface ExportPreflight {
    format: string
    estimated_dense_cells: number
    populated_cells: number
    max_row: number | null
    max_col: number | null
    limit: number | null
    blocked: boolean
    message: string
  }

  interface CellComment {
    row: number
    col: number
    text: string
    author: string
    visible: boolean
  }

  interface ValidationDefinition {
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

  interface StoredValidationRule {
    id: string
    label: string
    range: CellRange
    validation: ValidationDefinition
  }

  interface ConditionalRuleDefinition {
    id: string
    condition_type: string
    range: [number, number, number, number]
    operator: string | null
    value1: string | null
    value2: string | null
    format: CellFormat
    color_scale_stops: unknown[]
    bar_color: string | null
    show_bar_value: boolean
    icon_set_type: string | null
    is_top: boolean
    rank: number
    is_above_average: boolean
    std_dev: number
    priority: number
    stop_if_true: boolean
  }

  interface StoredConditionalRule {
    id: string
    label: string
    rule: ConditionalRuleDefinition
  }

  interface NamedRange {
    id: string
    name: string
    range: CellRange
  }

  interface StoredTableColumn {
    id: number
    name: string
    totals_row_function: string | null
    totals_row_label: string | null
  }

  interface StoredTableStyle {
    name: string | null
    show_first_column: boolean
    show_last_column: boolean
    show_row_stripes: boolean
    show_column_stripes: boolean
  }

  interface StoredTable {
    id: string
    label: string
    table: {
      name: string
      display_name: string
      range: [number, number, number, number]
      header_row_count: number
      totals_row_shown: boolean
      columns: StoredTableColumn[]
      style: StoredTableStyle
      auto_filter_range: [number, number, number, number] | null
    }
  }

  interface StoredChartSeries {
    name_ref: string | null
    category_ref: string | null
    value_ref: string | null
  }

  interface StoredChartAnchor {
    kind: 'TwoCell' | 'OneCell' | 'Absolute'
    from_row: number
    from_col: number
    to_row: number
    to_col: number
    ext_cx: number
    ext_cy: number
    pos_x: number
    pos_y: number
  }

  interface StoredChart {
    id: string
    label: string
    chart: {
      title: string | null
      chart_type: string
      anchor: StoredChartAnchor
      series: StoredChartSeries[]
      legend_position: string
    }
  }

  interface SheetFeatureState {
    validationRules: StoredValidationRule[]
    conditionalRules: StoredConditionalRule[]
    namedRanges: NamedRange[]
    tables: StoredTable[]
    charts: StoredChart[]
    frozenRowCount: number
    frozenColCount: number
    hiddenRows: Record<number, boolean>
    activeFilterLabel: string
    chartTitle: string
    chartType: string
    chartSeriesName: string
    chartXColumn: string
    chartYColumn: string
    chartLegendPosition: string
    chartPreviewExists: boolean
    chartDefinition: unknown
    printPageSize: string
    printOrientation: string
    showGridlines: boolean
  }

  interface FunctionHelp {
    syntax: string
    description: string
    example: string
  }

  let openMenu: MenuKey | null = $state(null)
  let toolbarMenuOpen: ToolbarMenuKey | null = $state(null)
  let toolbarMenuX: number = $state(0)
  let toolbarMenuY: number = $state(0)
  let formulaMenuOpen: boolean = $state(false)
  let formulaMenuX: number = $state(0)
  let formulaMenuY: number = $state(0)
  let activePanel: PanelKey | null = $state(null)
  let showFormulaBar: boolean = $state(true)
  let showGridlines: boolean = $state(true)
  let compactControls: boolean = $state(false)
  let zoomPercent: number = $state(100)
  let findQuery: string = $state('')
  let replaceValue: string = $state('')
  let findMatchCase: boolean = $state(false)
  let findRange: CellRange = $state({ startRow: 0, endRow: 0, startCol: 0, endCol: 0 })
  let functionSearch: string = $state('')
  let chartTitle: string = $state('Chart')
  let chartType: string = $state('Column')
  let chartSeriesName: string = $state('Series 1')
  let chartColumns: ColumnInfo[] = $state([])
  let chartXColumn: string = $state('')
  let chartYColumn: string = $state('')
  let chartLegendPosition: string = $state('Bottom')
  let chartSvg: string = $state('')
  let chartPreviewExists: boolean = $state(false)
  let chartDefinition: unknown = $state(null)
  let chartPreviewGeneration = 0
  let savedChartTitle: string = $state('Chart')
  let savedChartType: string = $state('Column')
  let savedChartSeriesName: string = $state('Series 1')
  let savedChartXColumn: string = $state('')
  let savedChartYColumn: string = $state('')
  let savedChartLegendPosition: string = $state('Bottom')
  let pivotAggregation: string = $state('Sum')
  let pivotColumns: ColumnInfo[] = $state([])
  let pivotRowColumn: string = $state('')
  let pivotColumnColumn: string = $state('')
  let pivotValueColumn: string = $state('')
  let pivotFilterColumn: string = $state('')
  let pivotFilterValue: string = $state('')
  let filterColumn: string = $state('')
  const filterConditions = {
    Contains: 'Contains', Equals: 'Equals', NotEquals: 'Does not equal',
    StartsWith: 'Starts with', EndsWith: 'Ends with', GreaterThan: 'Greater than',
    LessThan: 'Less than', Empty: 'Is empty', NotEmpty: 'Is not empty',
  }
  let filterCondition = $state<keyof typeof filterConditions>('Contains')
  const numericFilter = $derived(filterCondition === 'GreaterThan' || filterCondition === 'LessThan')
  const filterNeedsValue = $derived(filterCondition !== 'Empty' && filterCondition !== 'NotEmpty')
  let filterValue: string = $state('')
  let filterHasHeader: boolean = $state(true)
  let filterRange: CellRange = $state({ startRow: 0, endRow: 0, startCol: 0, endCol: 0 })
  const filterColumns = $derived(columnChoices(filterRange))
  let filterSummary = $state('')
  let filterSheet: SheetContext | null = null
  let filterGridGeneration = 0
  let filterColumnLetter = $state('')
  let filterDialogError = $state('')
  let hiddenRows: Record<number, boolean> = $state({})
  let activeFilterLabel: string = $state('')
  let namedRangeName: string = $state('')
  let namedRanges: NamedRange[] = $state([])
  let validationRuleName: string = $state('Rule 1')
  let validationType: string = $state('WholeNumber')
  let validationOperator: string = $state('Between')
  let validationFormula1: string = $state('0')
  let validationFormula2: string = $state('100')
  let validationSource: string = $state('')
  let validationResults: ValidationErrorData[] = $state([])
  let validationRules: StoredValidationRule[] = $state([])
  let conditionalRuleName: string = $state('Highlight rule')
  let conditionalType: string = $state('CellValue')
  let conditionalOperator: string = $state('GreaterThan')
  let conditionalValue1: string = $state('0')
  let conditionalValue2: string = $state('')
  let conditionalFill: string = $state('#fef3c7')
  let conditionalMatches: Array<[number, number]> = $state([])
  let conditionalRules: StoredConditionalRule[] = $state([])
  let tables: StoredTable[] = $state([])
  let charts: StoredChart[] = $state([])
  let duplicateValueCounts: Record<string, Map<string, number>> = $derived(buildDuplicateValueCounts())
  let sheetFeatureStates: Record<string, SheetFeatureState> = $state({})
  let printPageSize: string = $state('Letter')
  let printOrientation: string = $state('Portrait')
  let printPageCount: number | null = $state(null)
  let protectionPassword: string = $state('')
  let commentText: string = $state('')
  let commentAuthor: string = $state('900Sheets user')
  let commentPanelGeneration = 0
  let currentComment: CellComment | null = $state(null)
  let allComments: CellComment[] = $state([])
  let goalSeekTargetCell: string = $state('A1')
  let goalSeekInputCell: string = $state('A2')
  let goalSeekTargetValue: string = $state('0')
  let goalSeekResult: GoalSeekResult | null = $state(null)
  let frozenRowCount: number = $state(0)
  let frozenColCount: number = $state(0)
  let dragScrollTimer: ReturnType<typeof setInterval> | null = null
  let dragScrollDir: 'down' | 'up' | 'left' | 'right' | null = null
  let gridContainerEl: HTMLElement | null = $state(null)
  let goToInputEl: HTMLInputElement | null = $state(null)
  let panelEl: HTMLElement | null = $state(null)
  let lastFocusedElement: HTMLElement | null = null
  let goToValue: string = $state('A1')
  let gridViewportWidth: number = $state(1200)
  let gridViewportHeight: number = $state(960)
  let locale: AppLocale = $state('en')

  const FORMULA_FUNCTIONS: Record<string, string[]> = {
    Math: ['SUM', 'AVERAGE', 'MIN', 'MAX', 'COUNT', 'COUNTA', 'PRODUCT', 'ABS', 'ROUND', 'ROUNDUP', 'ROUNDDOWN', 'FLOOR', 'CEILING', 'MOD', 'POWER', 'SQRT', 'SQRTPI', 'INT', 'EXP', 'LN', 'LOG10', 'LOG', 'LOG2', 'PI', 'RAND', 'RANDBETWEEN', 'SIGN', 'TRUNC', 'QUOTIENT', 'GCD', 'LCM', 'COMBIN', 'COMBINA', 'PERMUT', 'PERMUTA', 'PERMUTATIONA', 'FACT', 'FACTDOUBLE', 'MROUND', 'MULTINOMIAL', 'SERIESSUM'],
    Trig: ['SIN', 'COS', 'TAN', 'ASIN', 'ACOS', 'ATAN', 'ATAN2', 'DEGREES', 'RADIANS', 'SINH', 'COSH', 'TANH', 'ASINH', 'ACOSH', 'ATANH'],
    Statistical: ['MEDIAN', 'MODE', 'STDEV', 'STDEVP', 'VAR', 'VARP', 'LARGE', 'SMALL', 'RANK', 'PERCENTILE', 'QUARTILE', 'PERCENTRANK', 'FORECAST', 'SLOPE', 'INTERCEPT', 'CORREL', 'COVAR', 'AVERAGEIF'],
    Logical: ['IF', 'AND', 'OR', 'NOT', 'TRUE', 'FALSE', 'IFERROR', 'IFNA', 'XOR'],
    Text: ['LEN', 'UPPER', 'LOWER', 'PROPER', 'TRIM', 'LEFT', 'RIGHT', 'MID', 'MIDB', 'CONCATENATE', 'SUBSTITUTE', 'REPT', 'FIND', 'SEARCH', 'REPLACE', 'TEXT', 'VALUE', 'CONCAT', 'TEXTJOIN', 'EXACT', 'CHAR', 'CODE', 'CLEAN', 'FIXED', 'T', 'N', 'UNICODE', 'TEXTBEFORE', 'TEXTAFTER'],
    Date: ['DATE', 'TIME', 'NOW', 'TODAY', 'YEAR', 'MONTH', 'DAY', 'HOUR', 'MINUTE', 'SECOND', 'WEEKDAY', 'WEEKNUM', 'ISOWEEKNUM', 'DATEVALUE', 'TIMEVALUE', 'EDATE', 'EOMONTH', 'DATEDIF', 'DAYS'],
    Lookup: ['VLOOKUP', 'HLOOKUP', 'INDEX', 'MATCH', 'CHOOSE', 'ROW', 'COLUMN', 'ROWS', 'COLUMNS', 'ADDRESS', 'LOOKUP'],
    Financial: ['PMT', 'PV', 'FV', 'NPV', 'RATE', 'NPER', 'SLN', 'SYD', 'DDB'],
    Engineering: ['BIN2DEC', 'DEC2BIN', 'HEX2DEC', 'DEC2HEX', 'OCT2DEC', 'DEC2OCT', 'BITAND', 'BITOR', 'BITXOR', 'BITLSHIFT', 'BITRSHIFT', 'GESTEP', 'DELTA'],
    Info: ['ISNUMBER', 'ISTEXT', 'ISLOGICAL', 'ISERROR', 'ISEMPTY', 'ISBLANK', 'ISNONTEXT', 'ISODD', 'ISEVEN', 'NA', 'TYPE'],
  }

  const FUNCTION_HELP: Record<string, FunctionHelp> = {
    SUM: { syntax: 'SUM(number1, [number2], ...)', description: 'Adds numbers or ranges.', example: '=SUM(B2:B12)' },
    AVERAGE: { syntax: 'AVERAGE(number1, [number2], ...)', description: 'Returns the arithmetic mean.', example: '=AVERAGE(C2:C12)' },
    COUNT: { syntax: 'COUNT(value1, [value2], ...)', description: 'Counts numeric values.', example: '=COUNT(D2:D100)' },
    COUNTA: { syntax: 'COUNTA(value1, [value2], ...)', description: 'Counts non-empty values.', example: '=COUNTA(A2:A100)' },
    IF: { syntax: 'IF(condition, value_if_true, value_if_false)', description: 'Returns one value when a condition is true and another when false.', example: '=IF(C2>0,"Open","Closed")' },
    VLOOKUP: { syntax: 'VLOOKUP(search_key, range, column, [range_lookup])', description: 'Searches the first column. Use FALSE for an exact match. Approximate matching is the default and requires ascending keys.', example: '=VLOOKUP(A2,Products!A2:D100,4,FALSE)' },
    HLOOKUP: { syntax: 'HLOOKUP(search_key, range, row, [range_lookup])', description: 'Searches the first row. Use FALSE for an exact match. Approximate matching is the default and requires ascending keys.', example: '=HLOOKUP("March",B1:E2,2,FALSE)' },
    INDEX: { syntax: 'INDEX(range, row, [column])', description: 'Returns the value at a row and column inside a range.', example: '=INDEX(B2:D20,3,2)' },
    MATCH: { syntax: 'MATCH(search_key, range, [search_type])', description: 'Returns a value position within a range.', example: '=MATCH("Rice",A2:A50,0)' },
    TEXTJOIN: { syntax: 'TEXTJOIN(delimiter, ignore_empty, text1, ...)', description: 'Joins text values with a delimiter.', example: '=TEXTJOIN(", ",TRUE,A2:A5)' },
    PMT: { syntax: 'PMT(rate, periods, present_value)', description: 'Calculates a loan payment.', example: '=PMT(8%/12,24,5000)' },
    TODAY: { syntax: 'TODAY()', description: 'Returns the current date.', example: '=TODAY()' },
    ROUND: { syntax: 'ROUND(value, places)', description: 'Rounds a number to a fixed number of decimal places.', example: '=ROUND(B2,2)' },
  }

  const MENU_DEFINITIONS: MenuDefinition[] = [
    {
      key: 'file',
      label: 'File',
      sections: [
        [
          { label: 'New Workbook', action: 'newWorkbook', shortcut: 'Ctrl+N' },
          { label: 'New from Template...', action: 'templates' },
          { label: 'Open 900Sheets Workbook...', action: 'openNative', shortcut: 'Ctrl+O' },
        ],
        [
          { label: 'Open XLSX...', action: 'openXlsx' },
          { label: 'Import CSV...', action: 'importCsv' },
          { label: 'Open JSON...', action: 'importJson' },
        ],
        [
          { label: 'Save Workbook', action: 'saveNative', shortcut: 'Ctrl+S' },
          { label: 'Export as XLSX...', action: 'saveXlsx' },
          { label: 'Export as CSV...', action: 'exportCsv' },
          { label: 'Export as JSON...', action: 'exportJson' },
          { label: 'Export as PDF...', action: 'exportPdf', shortcut: 'Ctrl+P' },
        ],
      ],
    },
    {
      key: 'edit',
      label: 'Edit',
      sections: [
        [
          { label: 'Undo', action: 'undo', shortcut: 'Ctrl+Z' },
          { label: 'Redo', action: 'redo', shortcut: 'Ctrl+Y' },
        ],
        [
          { label: 'Cut', action: 'cut', shortcut: 'Ctrl+X' },
          { label: 'Copy', action: 'copy', shortcut: 'Ctrl+C' },
          { label: 'Paste', action: 'paste', shortcut: 'Ctrl+V' },
          { label: 'Delete Selection', action: 'delete', shortcut: 'Delete' },
        ],
        [
          { label: 'Find and Replace...', action: 'findReplace', shortcut: 'Ctrl+F' },
        ],
      ],
    },
    {
      key: 'view',
      label: 'View',
      sections: [
        [
          { label: 'Toggle Formula Bar', action: 'toggleFormulaBar' },
          { label: 'Toggle Gridlines', action: 'toggleGridlines' },
          { label: 'Compact Controls', action: 'toggleCompact' },
        ],
        [
          { label: 'Zoom In', action: 'zoomIn' },
          { label: 'Zoom Out', action: 'zoomOut' },
          { label: 'Reset Zoom', action: 'zoomReset' },
        ],
        [
          { label: 'Freeze Panes at Selection', action: 'freezePanes' },
          { label: 'Unfreeze Panes', action: 'unfreezePanes' },
        ],
      ],
    },
    {
      key: 'insert',
      label: 'Insert',
      sections: [
        [
          { label: 'Function...', action: 'functions' },
          { label: 'Chart...', action: 'chart' },
          { label: 'Pivot Table...', action: 'pivot' },
          { label: 'Comment...', action: 'comment' },
        ],
        [
          { label: 'New Sheet', action: 'addSheet', shortcut: 'Shift+F11' },
          { label: 'Rows / Columns...', action: 'structure' },
          { label: 'Insert Row Above', action: 'insertRow' },
          { label: 'Insert Column Left', action: 'insertColumn' },
          { label: 'Delete Row', action: 'deleteRow' },
          { label: 'Delete Column', action: 'deleteColumn' },
        ],
      ],
    },
    {
      key: 'format',
      label: 'Format',
      sections: [
        [
          { label: 'Bold', action: 'bold', shortcut: 'Ctrl+B' },
          { label: 'Italic', action: 'italic', shortcut: 'Ctrl+I' },
          { label: 'Underline', action: 'underline', shortcut: 'Ctrl+U' },
          { label: 'Wrap Text', action: 'wrapText' },
        ],
        [
          { label: 'Align Left', action: 'alignLeft' },
          { label: 'Align Center', action: 'alignCenter' },
          { label: 'Align Right', action: 'alignRight' },
        ],
        [
          { label: 'Yellow Fill', action: 'fillYellow' },
          { label: 'Green Fill', action: 'fillGreen' },
          { label: 'Red Fill', action: 'fillRed' },
          { label: 'Blue Text', action: 'textBlue' },
          { label: 'Red Text', action: 'textRed' },
        ],
        [
          { label: 'Conditional Formatting...', action: 'conditional' },
        ],
      ],
    },
    {
      key: 'data',
      label: 'Data',
      sections: [
        [
          { label: 'Sort Range...', action: 'sortRange' },
          { label: 'Sort Ascending', action: 'sortAsc' },
          { label: 'Sort Descending', action: 'sortDesc' },
          { label: 'Find and Replace...', action: 'findReplace' },
        ],
        [
          { label: 'Data Validation...', action: 'validation' },
          { label: 'Pivot Table...', action: 'pivot' },
          { label: 'Goal Seek...', action: 'goalSeek' },
        ],
        [
          { label: 'Filter...', action: 'filter' },
          { label: 'Clear Filter', action: 'clearFilter' },
          { label: 'Remove Duplicates', action: 'removeDuplicates' },
          { label: 'Named Ranges...', action: 'namedRanges' },
        ],
      ],
    },
    {
      key: 'tools',
      label: 'Tools',
      sections: [
        [
          { label: 'Protect Sheet...', action: 'protection' },
          { label: 'Lock Selected Range', action: 'lockRange' },
          { label: 'Unlock Selected Range', action: 'unlockRange' },
        ],
        [
          { label: 'Goal Seek...', action: 'goalSeek' },
          { label: 'Scenarios', action: 'notReady', disabled: true },
          { label: 'Recovery and Backups...', action: 'storage' },
          { label: 'Locale Settings...', action: 'locale' },
        ],
      ],
    },
    {
      key: 'help',
      label: 'Help',
      sections: [
        [
          { label: 'Keyboard Shortcuts', action: 'shortcuts' },
          { label: 'About 900Sheets', action: 'about' },
        ],
      ],
    },
  ]

  const COLS = MAX_GRID_COLS
  const ROWS = MAX_GRID_ROWS
  const COL_WIDTH = 80
  const ROW_HEADER_WIDTH = COL_WIDTH * 0.6
  const ROW_HEIGHT = 24
  const SCROLL_ROW_PITCH = 8
  const HEADER_HEIGHT = 28
  const ROW_OVERSCAN = 5
  const COL_OVERSCAN = 3
  const MAX_FROZEN_ROWS = 20
  const MAX_FROZEN_COLUMNS = 20
  const MAX_DENSE_SELECTION_CELLS = 200_000
  let sortRange: CellRange = $state({ startRow: 0, endRow: 0, startCol: 0, endCol: 0 })
  let sortSheet: SheetContext | null = null
  let sortGridGeneration = 0
  let sortColumn = $state('A')
  let sortHeaders = $state(false)
  let sortAscending = $state(true)
  let sortDialogError = $state('')
  const sortTooLarge = $derived(rangeArea(sortRange) > MAX_DENSE_SELECTION_CELLS)
  const sortHasHiddenRows = $derived(hasHiddenRows(sortRange.startRow, sortRange.endRow))
  const hiddenSortMessage = 'Some selected rows are hidden. Use Clear Filter before sorting.'
  const sortRowCount = $derived(sortRange.endRow - sortRange.startRow + 1 - (sortHeaders ? 1 : 0))
  const sortColumnIndex = $derived(colIndexFromLabel(sortColumn))
  const sortColumnValid = $derived(sortColumnIndex !== null && sortColumnIndex >= sortRange.startCol && sortColumnIndex <= sortRange.endCol)
  const sortColumns = $derived(columnChoices(sortRange))

  let duplicateRange: CellRange = $state({ startRow: 0, endRow: 0, startCol: 0, endCol: 0 })
  let duplicateSheet: SheetContext | null = null
  let duplicateGridGeneration = 0
  let duplicateCompare = $state('all')
  let duplicateLetters = $state('')
  let duplicateHeaders = $state(false)
  let duplicateError = $state('')
  let duplicatePreview = $state<{ count: number; generation: number; options: number } | null>(null)
  let duplicateOptions = 0
  const duplicateKeys = $derived(duplicateKeyColumns())
  const duplicateRowCount = $derived(duplicateRange.endRow - duplicateRange.startRow + 1 - (duplicateHeaders ? 1 : 0))
  const duplicateColumns = $derived(columnChoices(duplicateRange))
  const duplicateWarning = $derived.by(() => {
    if (rangeArea(duplicateRange) > MAX_DENSE_SELECTION_CELLS) return `Select at most ${MAX_DENSE_SELECTION_CELLS.toLocaleString()} cells.`
    if (duplicateRowCount < 2) return 'Select at least two data rows.'
    if (hasHiddenRows(duplicateRange.startRow, duplicateRange.endRow)) {
      return 'Some selected rows are hidden. Clear the filter before removing duplicates.'
    }
    if (!duplicateKeys) return 'Enter each column letter once, using columns in the selected range.'
    return ''
  })

  let scrollTop: number = $state(0)
  let scrollLeft: number = $state(0)

  let hiddenRowIndexes: number[] = $derived(sortedHiddenRows(hiddenRows, ROWS))
  let displayedRowCount: number = $derived(ROWS - hiddenRowIndexes.length)
  let frozenDisplayRows: number[] = $derived(buildFrozenDisplayRows())
  let firstScrollableVisibleIndex: number = $derived(
    frozenRowCount - countIndexesBefore(hiddenRowIndexes, frozenRowCount)
  )
  let scrollableDisplayRowCount: number = $derived(displayedRowCount - firstScrollableVisibleIndex)
  let scaledRowHeight: number = $derived(ROW_HEIGHT * zoomPercent / 100)
  let scaledScrollRowPitch: number = $derived(SCROLL_ROW_PITCH * zoomPercent / 100)
  let scaledColWidth: number = $derived(COL_WIDTH * zoomPercent / 100)
  let visibleRowStart: number = $derived(Math.max(0, Math.floor(scrollTop / scaledScrollRowPitch) - ROW_OVERSCAN))
  let visibleRowCapacity: number = $derived(
    Math.ceil(gridViewportHeight / scaledRowHeight) + ROW_OVERSCAN * 2
  )
  let visibleRowEnd: number = $derived(Math.min(visibleRowStart + visibleRowCapacity, scrollableDisplayRowCount))
  let visibleRows: number[] = $derived(buildVisibleRows())
  let renderedFrozenCols: number[] = $derived(
    Array.from({ length: Math.min(frozenColCount, MAX_FROZEN_COLUMNS) }, (_, col) => col)
  )
  let visibleColStart: number = $derived(buildVisibleColStart())
  let visibleColCapacity: number = $derived(
    Math.ceil(gridViewportWidth / Math.max(1, scaledColWidth)) + COL_OVERSCAN * 2
  )
  let visibleColEnd: number = $derived(Math.min(COLS, visibleColStart + visibleColCapacity))
  let visibleCols: number[] = $derived(
    Array.from({ length: Math.max(0, visibleColEnd - visibleColStart) }, (_, offset) => visibleColStart + offset)
  )
  let leftColSpacerWidth: number = $derived(Math.max(0, visibleColStart - frozenColCount) * COL_WIDTH)
  let rightColSpacerWidth: number = $derived(Math.max(0, COLS - visibleColEnd) * COL_WIDTH)
  let gridTemplateColumns: string = $derived([
    `${ROW_HEADER_WIDTH}px`,
    ...renderedFrozenCols.map(() => `${COL_WIDTH}px`),
    `${leftColSpacerWidth}px`,
    ...visibleCols.map(() => `${COL_WIDTH}px`),
    `${rightColSpacerWidth}px`,
  ].join(' '))

  let currentRange: CellRange = $derived(
    normalizeRange({
      startRow: selectionStart.row,
      startCol: selectionStart.col,
      endRow: selectionEnd.row,
      endCol: selectionEnd.col,
    })
  )

  let selectionLabel: string = $derived(
    rangeLabel(currentRange)
  )
  const selectedHiddenRows = $derived(hiddenRowCount(currentRange.startRow, currentRange.endRow))
  const selectedVisibleRows = $derived(currentRange.endRow - currentRange.startRow + 1 - selectedHiddenRows)
  let isMultiSelection: boolean = $derived(
    currentRange.startRow !== currentRange.endRow || currentRange.startCol !== currentRange.endCol
  )
  let formulaFunctionEntries = $derived(
    Object.entries(FORMULA_FUNCTIONS).flatMap(([category, funcs]) =>
      funcs.map((name) => ({ category, name }))
    )
  )
  let filteredFormulaFunctions = $derived(
    formulaFunctionEntries.filter((fn) => {
      const query = functionSearch.trim().toLowerCase()
      if (!query) return true
      return fn.name.toLowerCase().includes(query) || fn.category.toLowerCase().includes(query)
    })
  )
  let selectionStats = $derived(calculateSelectionStats())

  function filename(path: string): string {
    return path.split(/[\\/]/).pop() || path
  }

  // Selection endpoints are logical row numbers, even when navigation skips a row.
  function hiddenRowCount(startRow: number, endRow: number): number {
    return countIndexesBefore(hiddenRowIndexes, endRow + 1) - countIndexesBefore(hiddenRowIndexes, startRow)
  }

  function hasHiddenRows(startRow: number, endRow: number): boolean {
    return hiddenRowCount(startRow, endRow) > 0
  }

  function calculateSelectionStats() {
    const r = normalizeRange(currentRange)
    if (!selectedVisibleRows) return { count: 0, numericCount: 0, sum: 0, average: 0, min: 0, max: 0 }
    let count = 0
    let numericCount = 0
    let sum = 0
    let min = Number.POSITIVE_INFINITY
    let max = Number.NEGATIVE_INFINITY
    if (r.startRow === r.endRow && r.startCol === r.endCol) {
      const raw = cellContents[cellKey(r.startRow, r.startCol)]
      const value = cellNumericValue(cellKey(r.startRow, r.startCol))
      return {
        count: raw == null || raw === '' ? 0 : 1,
        numericCount: Number.isFinite(value) ? 1 : 0,
        sum: Number.isFinite(value) ? value : 0,
        average: Number.isFinite(value) ? value : 0,
        min: Number.isFinite(value) ? value : 0,
        max: Number.isFinite(value) ? value : 0,
      }
    }
    for (const [key, raw] of Object.entries(cellContents)) {
      if (raw === '') continue
      const { row, col } = parseCellKey(key)
      if (!rangeContains(r, row, col) || hiddenRows[row]) continue
      count += 1
      const value = cellNumericValue(key)
      if (Number.isFinite(value)) {
        numericCount += 1
        sum += value
        min = Math.min(min, value)
        max = Math.max(max, value)
      }
    }
    return {
      count,
      numericCount,
      sum,
      average: numericCount > 0 ? sum / numericCount : 0,
      min: numericCount > 0 ? min : 0,
      max: numericCount > 0 ? max : 0,
    }
  }

  function formatStat(value: number): string {
    if (!Number.isFinite(value)) return ''
    return Number.isInteger(value) ? String(value) : value.toFixed(2)
  }

  // Wider selections use a letter input instead of thousands of options.
  function columnChoices(range: CellRange): number[] {
    const width = range.endCol - range.startCol + 1
    return width <= 256 ? Array.from({ length: width }, (_, i) => range.startCol + i) : []
  }

  function colIndexFromLabel(label: string): number | null {
    const cleaned = label.trim().toUpperCase()
    if (!/^[A-Z]+$/.test(cleaned)) return null
    let value = 0
    for (const ch of cleaned) {
      value = value * 26 + (ch.charCodeAt(0) - 64)
    }
    return value - 1
  }

  function parseCellAddress(address: string): { row: number; col: number } | null {
    const match = address.trim().toUpperCase().match(/^([A-Z]+)([1-9]\d*)$/)
    if (!match) return null
    const col = colIndexFromLabel(match[1])
    if (col == null) return null
    return { row: Number(match[2]) - 1, col }
  }

  function activeSheetName(): string {
    return sheets.find((sheet) => sheet.id === activeSheetId)?.name ?? 'Sheet'
  }

  function defaultPrintConfig() {
    return {
      page_size: printPageSize,
      orientation: printOrientation,
      margins: {
        top: 36,
        bottom: 36,
        left: 36,
        right: 36,
        header: 18,
        footer: 18,
      },
      scaling: 'FitToPageWidth',
      header: { left: activeSheetName(), center: null, right: null },
      footer: { left: null, center: 'Page {page} of {pages}', right: null },
      gridlines: showGridlines,
      headings: true,
      print_area: isMultiSelection
        ? [currentRange.startRow, currentRange.startCol, currentRange.endRow, currentRange.endCol]
        : null,
      repeat_rows: null,
      repeat_cols: null,
      horizontal_center: false,
      vertical_center: false,
    }
  }

  function selectedPath(path: string | string[] | null): string | null {
    if (Array.isArray(path)) return path[0] ?? null
    return path
  }

  function buildFrozenDisplayRows(): number[] {
    const rows: number[] = []
    for (let row = 0; row < Math.min(frozenRowCount, ROWS); row++) {
      if (!hiddenRows[row]) rows.push(row)
    }
    return rows
  }

  function buildVisibleRows(): number[] {
    const rows: number[] = [...frozenDisplayRows]
    for (let offset = visibleRowStart; offset < visibleRowEnd; offset++) {
      const row = visibleRowAt(firstScrollableVisibleIndex + offset, hiddenRowIndexes, ROWS)
      if (row !== null && row >= frozenRowCount) rows.push(row)
    }
    return rows
  }

  function buildVisibleColStart(): number {
    const logicalScrollLeft = scrollLeft / (zoomPercent / 100)
    const firstScrolledCol = Math.floor(Math.max(0, logicalScrollLeft - ROW_HEADER_WIDTH) / COL_WIDTH)
    return Math.min(COLS - 1, Math.max(frozenColCount, firstScrolledCol - COL_OVERSCAN))
  }

  function rangeToTuple(range: CellRange): [number, number, number, number] {
    const r = normalizeRange(range)
    return [r.startRow, r.startCol, r.endRow, r.endCol]
  }

  function tupleToRange(range: [number, number, number, number]): CellRange {
    return {
      startRow: range[0],
      startCol: range[1],
      endRow: range[2],
      endCol: range[3],
    }
  }

  function cellInRange(range: CellRange, row: number, col: number): boolean {
    const r = normalizeRange(range)
    return row >= r.startRow && row <= r.endRow && col >= r.startCol && col <= r.endCol
  }

  function functionHelp(name: string): FunctionHelp {
    return FUNCTION_HELP[name] ?? {
      syntax: `${name}(...)`,
      description: 'Available in the formula engine. Use the function name followed by arguments in parentheses.',
      example: `=${name}()`,
    }
  }

  function cssDecls(styles: Array<string | null | undefined>): string {
    return styles.filter(Boolean).join('; ')
  }

  function rangeArea(range: CellRange): number {
    const r = normalizeRange(range)
    return (r.endRow - r.startRow + 1) * (r.endCol - r.startCol + 1)
  }

  function allowDenseRange(range: CellRange, operation: string, limit = MAX_DENSE_SELECTION_CELLS): boolean {
    const area = rangeArea(range)
    if (area <= limit) return true
    setError(
      `${operation} is limited to ${limit.toLocaleString()} cells at a time. The current selection contains ${area.toLocaleString()} cells.`,
      `${operation} unavailable`,
    )
    return false
  }

  function populatedRange(): CellRange | null {
    let startRow = ROWS
    let startCol = COLS
    let endRow = -1
    let endCol = -1
    for (const key of Object.keys(cellContents)) {
      const { row, col } = parseCellKey(key)
      startRow = Math.min(startRow, row)
      startCol = Math.min(startCol, col)
      endRow = Math.max(endRow, row)
      endCol = Math.max(endCol, col)
    }
    return endRow < 0 ? null : { startRow, startCol, endRow, endCol }
  }

  function describeError(error: unknown): string {
    return error instanceof Error ? error.message : String(error)
  }

  function setStatus(message: string) {
    statusMessage = message
    errorMessage = ''
  }

  function markDirty() {
    mutationGeneration += 1
    isDirty = true
    recoveryAutosave.schedule()
  }

  function resumeRecoveryIfDirty() {
    if (isDirty) recoveryAutosave.schedule()
  }

  async function cleanupRecovery(
    id: string,
    rotateAfterCleanup: boolean,
    context: string,
  ): Promise<boolean> {
    if (rotateAfterCleanup && recoveryId === id) recoveryId = newRecoveryId()
    try {
      await invoke('discard_recovery_snapshot', { recoveryId: id })
      if (recoveryCleanupPending?.id === id) recoveryCleanupPending = null
      return true
    } catch (error) {
      recoveryCleanupPending = { id, rotateAfterCleanup }
      setError(error, `${context}. Choose Save Workbook to retry recovery cleanup`)
      return false
    }
  }

  function finishSuccessfulReplacement(previousRecoveryId: string): Promise<boolean> {
    return cleanupRecovery(previousRecoveryId, true, 'Replacement succeeded, but recovery cleanup failed')
  }

  function applyTransactionStatus(status: TransactionStatus) {
    canUndo = status.can_undo
    canRedo = status.can_redo
  }

  function runWorkbookTransaction<T>(operation: () => Promise<T>): Promise<T> {
    const execution = transactionTail.then(() => {
      const finish = progress.start('Updating workbook')
      return executeWorkbookTransaction(operation).finally(finish)
    })
    transactionTail = execution.then(() => undefined, () => undefined)
    return execution
  }

  async function executeWorkbookTransaction<T>(operation: () => Promise<T>): Promise<T> {
    const metadataBefore = clonePlain(nativeMetadata())
    await invoke('begin_workbook_transaction', { metadata: metadataBefore })
    try {
      const result = await operation()
      const status = await invoke<TransactionStatus>('commit_workbook_transaction', {
        metadata: nativeMetadata(),
      })
      applyTransactionStatus(status)
      return result
    } catch (error) {
      try {
        const status = await invoke<TransactionStatus>('abort_workbook_transaction')
        applyTransactionStatus(status)
      } catch (abortError) {
        console.error('Unable to roll back workbook transaction', abortError)
      }
      restoreNativeMetadata(metadataBefore)
      restoreSheetFeatureState(activeSheetStableId)
      throw error
    }
  }

  async function applyMetadataChange(mutation: () => void, context: string): Promise<boolean> {
    try {
      await runWorkbookTransaction(async () => mutation())
      markDirty()
      return true
    } catch (error) {
      setError(error, context)
      return false
    }
  }

  async function toggleGridlines() {
    const visible = !showGridlines
    const changed = await applyMetadataChange(() => {
      showGridlines = visible
    }, 'Unable to update gridlines')
    if (changed) setStatus(`Gridlines ${visible ? 'shown' : 'hidden'}`)
  }

  async function setPrintPageSize(value: string) {
    if (value === printPageSize) return
    const changed = await applyMetadataChange(() => {
      printPageSize = value
      printPageCount = null
    }, 'Unable to update print page size')
    if (changed) setStatus(`Print page size set to ${value}`)
  }

  async function setPrintOrientation(value: string) {
    if (value === printOrientation) return
    const changed = await applyMetadataChange(() => {
      printOrientation = value
      printPageCount = null
    }, 'Unable to update print orientation')
    if (changed) setStatus(`Print orientation set to ${value}`)
  }

  function canDiscardUnsavedChanges(): boolean {
    return !isDirty || window.confirm('This workbook has unsaved changes. Discard them?')
  }

  function commitFormulaBarDraft(): boolean {
    if (editingCell || !formulaBarDraftDirty) return true
    const key = cellKey(selectedRow, selectedCol)
    const oldValue = cellContents[key] ?? ''
    if (formulaBarValue === oldValue) {
      formulaBarDraftDirty = false
      return true
    }
    const validationError = validationMessageForValue(selectedRow, selectedCol, formulaBarValue)
    if (validationError) {
      setError(validationError, 'Validation failed')
      return false
    }
    queueSetCell(selectedRow, selectedCol, formulaBarValue, 'Unable to update formula bar')
    formulaBarDraftDirty = false
    return true
  }

  function commitActiveDrafts(): boolean {
    if (editingCell && !commitEdit()) return false
    return commitFormulaBarDraft()
  }

  async function prepareWorkbookReplacement(confirmDiscard: boolean = true): Promise<boolean> {
    if (replacementInProgress || closeInProgress || gridChangeInProgress) {
      setStatus('Another workbook replacement is already in progress')
      return false
    }
    if (!commitActiveDrafts()) return false
    replacementInProgress = true
    activePanel = null
    closePopovers()
    try {
      // The native save worker may still be waiting to capture the workbook.
      // Never replace its source until it has finished writing and cleaning up.
      await saveCompletion
      await sheetSelectionTail
      await recoveryAutosave.cancelAndWait()
      await flushPendingMutations()
      if (confirmDiscard && !canDiscardUnsavedChanges()) {
        resumeRecoveryIfDirty()
        replacementInProgress = false
        return false
      }
      sessionGeneration += 1
      sheetSelectionGeneration += 1
      return true
    } catch (error) {
      replacementInProgress = false
      resumeRecoveryIfDirty()
      setError(error, 'Unable to prepare the workbook replacement')
      return false
    }
  }

  function endWorkbookReplacement() {
    replacementInProgress = false
  }

  async function flushPendingMutations(): Promise<number> {
    // Work can arrive while a different queue is settling. A save must never
    // count a newly queued edit as part of an older, already flushed snapshot.
    const failureAtStart = latestCellEditFailure
    for (;;) {
      const generation = mutationGeneration
      await mutationQueue.flush()
      const tail = transactionTail
      await tail
      if (latestCellEditFailure && latestCellEditFailure !== failureAtStart) throw latestCellEditFailure.error
      if (generation === mutationGeneration && tail === transactionTail) return generation
    }
  }

  // Keep the grid stable through a structural edit, history restore or export.
  function gridChange<Args extends unknown[]>(operation: (...args: Args) => Promise<void>) {
    return async (...args: Args) => {
      if (gridChangeInProgress || replacementInProgress || closeInProgress) return
      if (saveInProgress) {
        setStatus('Wait for the workbook save to finish')
        return
      }
      if (!commitActiveDrafts()) return
      gridChangeInProgress = true
      gridGeneration++
      try {
        await sheetSelectionTail
        await flushPendingMutations()
        await operation(...args)
      } catch (error) {
        setError(error, 'Unable to finish pending edits')
      } finally {
        gridChangeInProgress = false
      }
    }
  }

  function setError(error: unknown, context: string) {
    const message = describeError(error)
    errorMessage = `${context}: ${message}`
    statusMessage = ''
    console.error(context, error)
  }

  async function loadSheetList(result: SheetInfo[], preferredSheetId: number = 0) {
    sheets = result
    const nextSheet = result.find((sheet) => sheet.id === preferredSheetId) ?? result[0]
    if (nextSheet) {
      await selectSheet(nextSheet.id, true)
    } else {
      activeSheetId = 0
      loadedSheet = null
      sheetNeedsRetry = false
      sheetRefreshError = ''
      cellContents = {}
      cellDisplays = {}
      cellNumericValues = {}
    }
  }

  function currentSheetContext(): SheetContext {
    return { sheetId: activeSheetId, stableId: activeSheetStableId, session: sessionGeneration }
  }

  function isCurrentSheet(sheet: SheetContext): boolean {
    return sheet.sheetId === activeSheetId && sheet.stableId === activeSheetStableId && sheet.session === sessionGeneration
  }

  function showPendingCellChange(key: string, change: PendingCellChange) {
    if (change.value === '') {
      delete cellContents[key]
      delete cellDisplays[key]
    } else {
      cellContents[key] = change.value
      cellDisplays[key] = change.display
    }
  }

  function enqueueCellValueChanges(
    changes: CellValueChange[],
    context: string,
    delivery: 'queued' | 'awaited',
  ): Promise<boolean> {
    const sheet = currentSheetContext()
    const pending = new Map<string, PendingCellChange>()
    for (const change of changes) {
      const key = cellKey(change.row, change.col)
      const display = change.value.startsWith('=') ? (cellDisplays[key] ?? change.value) : change.value
      const previous = pendingCellChanges.get(key)
      // Shares the last confirmed value across queued edits to the same coordinate.
      const confirmed = previous && isCurrentSheet(previous.sheet)
        ? previous.confirmed
        : { value: cellContents[key], display: cellDisplays[key] }
      const edit = { value: change.value, display, sheet, confirmed }
      pending.set(key, edit)
      pendingCellChanges.set(key, edit)
      showPendingCellChange(key, edit)
    }
    // Keep the bar in sync with the optimistic batch and any later rollback.
    // A user may already be drafting a newer value when the request finishes.
    function syncBatchFormulaBar() {
      if (delivery !== 'awaited' || editingCell || formulaBarDraftDirty || !isCurrentSheet(sheet)) return
      if (pending.has(cellKey(selectedRow, selectedCol))) formulaBarValue = selectedFormulaBarValue()
    }
    syncBatchFormulaBar()
    markDirty()

    function retirePendingChanges(restore: boolean = false) {
      for (const [key, change] of pending) {
        if (pendingCellChanges.get(key) !== change) continue
        pendingCellChanges.delete(key)
        if (!restore || !isCurrentSheet(change.sheet)) continue
        if (change.confirmed.value === undefined) delete cellContents[key]
        else cellContents[key] = change.confirmed.value
        if (change.confirmed.display === undefined) delete cellDisplays[key]
        else cellDisplays[key] = change.confirmed.display
      }
    }

    return new Promise((resolve) => {
      mutationQueue.enqueue(async () => {
        let committed = false
        try {
          const { sheetId } = sheet
          const data = await runWorkbookTransaction(() =>
            invoke<CellData[] | null>('batch_set_cells', { sheetId, sheetStableId: sheet.stableId, changes })
          )
          committed = true
          invalidateCut(sheet.stableId, changes)
          let needsFullRefresh = false
          await queueSheetDataUpdate(async () => {
            if (!isCurrentSheet(sheet)) {
              retirePendingChanges()
            } else if (Array.isArray(data) && loadedSheet && isCurrentSheet(loadedSheet)) {
              retirePendingChanges()
              applySheetCellDelta(data)
            } else {
              needsFullRefresh = true
            }
          })
          if (needsFullRefresh) {
            await refreshSheetData(sheet, undefined, retirePendingChanges)
            // Release the optimistic edit even if the sheet changed or the read failed.
            retirePendingChanges()
          }
        } catch (error) {
          if (!committed) latestCellEditFailure = { error }
          retirePendingChanges(!committed)
          if (isCurrentSheet(sheet)) setError(error, context)
          await refreshSheetData(sheet)
          // An awaited paste reports failure directly to its caller. The
          // failure marker stops an overlapping save without consuming a retry.
          if (delivery === 'queued') throw error
        } finally {
          syncBatchFormulaBar()
          resolve(committed)
        }
      }, async () => {})
    })
  }

  function queueSetCell(row: number, col: number, value: string, context: string) {
    void enqueueCellValueChanges([{ row, col, value }], context, 'queued')
  }

  async function applyCellValueChanges(
    changes: CellValueChange[],
    context: string,
    successMessage?: string,
  ): Promise<boolean> {
    const backendChanges = changes.filter(({ row, col, value }) => {
      if (row < 0 || row >= ROWS || col < 0 || col >= COLS) return false
      const key = cellKey(row, col)
      return pendingCellChanges.has(key) || (cellContents[key] ?? '') !== value
    })
    const sheet = currentSheetContext()
    const changed = backendChanges.length === 0 || await enqueueCellValueChanges(backendChanges, context, 'awaited')
    if (changed && successMessage && isCurrentSheet(sheet) && loadedSheet && isCurrentSheet(loadedSheet)) setStatus(successMessage)
    return changed
  }

  async function replaceSheetSnapshot(
    nextContents: Record<string, string>,
    nextDisplays: Record<string, string>,
    nextFormats: CellFormatMap,
    context: string,
    successMessage: string,
  ) {
    cellContents = nextContents
    cellDisplays = nextDisplays
    cellFormats = nextFormats
    markDirty()
    try {
      const cells = Object.entries(nextContents).map(([key, value]) => ({ ...parseCellKey(key), value }))
      const formats = Object.entries(nextFormats).map(([key, format]) => ({ ...parseCellKey(key), format }))
      await runWorkbookTransaction(() =>
        invoke('replace_sheet_snapshot', { sheetId: activeSheetId, cells, formats })
      )
      await refreshSheetData()
      setStatus(successMessage)
    } catch (e) {
      setError(e, context)
      await refreshSheetData()
    }
  }

  function getCellValue(row: number, col: number): string {
    return cellContents[cellKey(row, col)] ?? ''
  }

  function selectedFormulaBarValue(): string {
    return sheetNeedsRetry || hiddenRows[selectedRow] ? '' : getCellValue(selectedRow, selectedCol)
  }

  function getCellDisplay(row: number, col: number): string {
    return cellDisplays[cellKey(row, col)] ?? ''
  }

  function cellNumericValue(key: string): number {
    const source = cellContents[key] ?? ''
    const evaluated = cellNumericValues[key]
    if (evaluated && evaluated.source === source) return evaluated.value ?? Number.NaN
    if (source.trim() === '' || source.startsWith('=')) return Number.NaN
    const value = Number(source)
    return Number.isFinite(value) ? value : Number.NaN
  }

  function evaluatedCellValue(cell: CellData) {
    return {
      source: cell.value,
      value: typeof cell.numeric_value === 'number' && Number.isFinite(cell.numeric_value) ? cell.numeric_value : null,
    }
  }

  function cellAccessibleName(row: number, col: number): string {
    const state = selectedRow === row && selectedCol === col ? translate(locale, 'selected') : translate(locale, 'notSelected')
    return `${cellKey(row, col)}, ${getCellDisplay(row, col) || translate(locale, 'blank')}, ${state}`
  }

  function cellDomId(row: number, col: number): string {
    return `grid-cell-${row}-${col}`
  }

  function getCellFormat(row: number, col: number): CellFormat {
    return cellFormats[cellKey(row, col)] ?? {}
  }

  function getEffectiveCellFormat(row: number, col: number): CellFormat {
    let fmt: CellFormat = { ...getCellFormat(row, col) }
    for (const stored of conditionalRules) {
      if (!conditionalApplies(stored.rule, row, col)) continue
      fmt = { ...fmt, ...stored.rule.format }
    }
    return fmt
  }

  function getCellStyle(row: number, col: number): string {
    const fmt = getEffectiveCellFormat(row, col)
    const styles: string[] = []
    if (fmt.bold) styles.push('font-weight: bold')
    if (fmt.italic) styles.push('font-style: italic')
    if (fmt.underline) styles.push('text-decoration: underline')
    if (fmt.strikethrough) styles.push('text-decoration: line-through')
    if (fmt.underline && fmt.strikethrough) styles.push('text-decoration: underline line-through')
    if (typeof fmt.font_size === 'number' && Number.isFinite(fmt.font_size) && fmt.font_size > 0 && fmt.font_size <= 409) styles.push(`font-size: ${fmt.font_size}px`)
    const fontColor = safeCellColor(fmt.font_color)
    const bgColor = safeCellColor(fmt.bg_color)
    if (fontColor) styles.push(`color: ${fontColor}`)
    if (bgColor) styles.push(`background: ${bgColor}`)
    const alignment = ['left', 'center', 'right'].includes(fmt.h_align ?? '') ? fmt.h_align
      : Number.isFinite(cellNumericValue(cellKey(row, col))) ? 'right' : 'left'
    styles.push(`text-align: ${alignment}`)
    return cssDecls([...styles, getFreezeStyle(row, col)])
  }

  function getFreezeStyle(row: number, col: number): string {
    const styles: string[] = []
    const isFrozenRow = row < frozenRowCount
    const isFrozenCol = col < frozenColCount
    if (isFrozenRow) {
      const frozenIndex = frozenDisplayRows.indexOf(row)
      styles.push('position: sticky')
      styles.push(`top: ${HEADER_HEIGHT + Math.max(0, frozenIndex) * ROW_HEIGHT}px`)
    }
    if (isFrozenCol) {
      styles.push('position: sticky')
      styles.push(`left: ${COL_WIDTH * 0.6 + col * COL_WIDTH}px`)
    }
    if (isFrozenRow || isFrozenCol) {
      styles.push(`z-index: ${isFrozenRow && isFrozenCol ? 6 : 4}`)
      styles.push('background: var(--bg)')
    }
    return styles.join('; ')
  }

  function getRowHeaderStyle(row: number): string {
    if (row >= frozenRowCount) return `height: ${ROW_HEIGHT}px`
    const frozenIndex = frozenDisplayRows.indexOf(row)
    return cssDecls([
      `height: ${ROW_HEIGHT}px`,
      'top: ' + (HEADER_HEIGHT + Math.max(0, frozenIndex) * ROW_HEIGHT) + 'px',
      'z-index: 7',
    ])
  }

  function getColHeaderStyle(col: number): string {
    if (col >= frozenColCount) return ''
    return cssDecls([
      `left: ${COL_WIDTH * 0.6 + col * COL_WIDTH}px`,
      'z-index: 7',
    ])
  }

  async function applyFormatToSelection(format: Partial<CellFormat>) {
    const r = normalizeRange(currentRange)
    if (!selectedVisibleRows) return setStatus('Select a visible row or use Clear Filter before formatting.')
    if (!allowDenseRange(r, 'Format selection')) return
    const changes: Array<{ row: number; col: number; format: CellFormat }> = []
    for (let row = r.startRow; row <= r.endRow; row++) {
      if (hiddenRows[row]) continue
      for (let col = r.startCol; col <= r.endCol; col++) {
        const key = cellKey(row, col)
        const existing = cellFormats[key] ?? {}
        cellFormats[key] = { ...existing, ...format }
        changes.push({ row, col, format: { ...existing, ...format } })
      }
    }
    try {
      await runWorkbookTransaction(() =>
        invoke('batch_set_formats', { sheetId: activeSheetId, changes })
      )
      markDirty()
      await refreshSheetData()
    } catch (e) {
      setError(e, 'Failed to apply format')
      await refreshSheetData()
    }
  }

  function toggleBold() {
    const fmt = getCellFormat(selectedRow, selectedCol)
    applyFormatToSelection({ bold: !fmt.bold })
  }

  function toggleItalic() {
    const fmt = getCellFormat(selectedRow, selectedCol)
    applyFormatToSelection({ italic: !fmt.italic })
  }

  function toggleUnderline() {
    const fmt = getCellFormat(selectedRow, selectedCol)
    applyFormatToSelection({ underline: !fmt.underline })
  }

  function toggleStrikethrough() {
    const fmt = getCellFormat(selectedRow, selectedCol)
    applyFormatToSelection({ strikethrough: !fmt.strikethrough })
  }

  function setAlignment(align: 'left' | 'center' | 'right') {
    applyFormatToSelection({ h_align: align })
  }

  function setNumberFormat(format: string) {
    applyFormatToSelection({ number_format: format })
  }

  function setSelectedFontSize(event: Event) {
    const input = event.currentTarget as HTMLInputElement
    const size = Number(input.value)
    if (!Number.isFinite(size) || size < 8 || size > 72) {
      input.value = String(selectedFormat.font_size ?? 13)
      setStatus('Choose a font size from 8 to 72 pixels')
      return
    }
    void applyFormatToSelection({ font_size: size })
  }

  function increaseFontSize() {
    const fmt = getCellFormat(selectedRow, selectedCol)
    const size = fmt.font_size ?? 13
    applyFormatToSelection({ font_size: Math.min(size + 1, 72) })
  }

  function decreaseFontSize() {
    const fmt = getCellFormat(selectedRow, selectedCol)
    const size = fmt.font_size ?? 13
    applyFormatToSelection({ font_size: Math.max(size - 1, 8) })
  }

  const handleSort = gridChange(async (ascending: boolean, fromDialog = false) => {
    const sheet = currentSheetContext()
    const r = normalizeRange(currentRange)
    if (fromDialog && (!sortSheet || !isCurrentSheet(sortSheet) || activePanel !== 'sortRange' ||
        sortGridGeneration + 1 !== gridGeneration || rangeLabel(r) !== rangeLabel(sortRange))) {
      sortDialogError = 'The selection changed. Reopen Sort Range and try again.'
      return
    }
    if (hasHiddenRows(r.startRow, r.endRow)) {
      if (fromDialog) sortDialogError = hiddenSortMessage
      else setStatus(hiddenSortMessage)
      return
    }
    const col = fromDialog ? sortColumnIndex : r.startCol
    const startRow = r.startRow + (fromDialog && sortHeaders ? 1 : 0)
    if (sheetControlsPaused || col === null || col < r.startCol || col > r.endCol ||
        (fromDialog && startRow >= r.endRow) || !allowDenseRange(r, 'Sort')) return
    let changed: boolean
    try {
      changed = await runWorkbookTransaction(() => invoke<boolean>('sort_data', {
        sheetId: sheet.sheetId,
        range: {
          sort_col: col,
          start_row: startRow,
          end_row: r.endRow,
          start_col: r.startCol,
          end_col: r.endCol,
        },
        ascending,
      }))
    } catch (error) {
      if (fromDialog) {
        sortDialogError = describeError(error)
      } else {
        setError(error, 'Sort failed')
      }
      return
    }
    if (!changed) {
      if (fromDialog) activePanel = null
      setStatus('Rows are already in order')
      return
    }
    if (fromDialog) activePanel = null
    await refreshAfterBulkChange(sheet, 'Rows sorted', `Sorted ${(r.endRow - startRow + 1).toLocaleString()} rows by ${colLabel(col)} ${ascending ? 'ascending' : 'descending'}`)
  })

  // Once the transaction has committed, a failed read must retry only the refresh.
  async function refreshAfterBulkChange(sheet: SheetContext, completed: string, success: string) {
    invalidateCut(sheet.stableId)
    markDirty()
    loadedSheet = null
    await refreshSheetData(sheet)
    sheetNeedsRetry = !loadedSheet
    formulaBarValue = selectedFormulaBarValue()
    formulaBarDraftDirty = false
    if (sheetNeedsRetry) {
      errorMessage = ''
      sheetRefreshError = `${completed}. ${sheetRefreshError}`
    } else {
      setStatus(success)
    }
  }

  async function submitSortRange() {
    if (gridChangeInProgress) return
    sortDialogError = ''
    await handleSort(sortAscending, true)
    if (activePanel === 'sortRange') {
      // gridChange advances before it flushes edits, even when that flush fails.
      if (sortGridGeneration + 1 === gridGeneration) sortGridGeneration = gridGeneration
      if (!sortDialogError) sortDialogError = toolbarError || 'Finish the pending edit before sorting.'
      void tick().then(() => panelEl?.querySelector<HTMLElement>('.primary-btn')?.focus())
    } else if (!activePanel && !sheetNeedsRetry) {
      focusGrid()
    }
  }

  function toggleMenu(menu: MenuKey) {
    openMenu = openMenu === menu ? null : menu
    formulaMenuOpen = false
    toolbarMenuOpen = null
  }

  function toggleToolbarMenu(menu: ToolbarMenuKey, event: MouseEvent) {
    const trigger = event.currentTarget as HTMLElement
    const rect = trigger.getBoundingClientRect()
    const toolbarRect = trigger.closest('.format-toolbar')?.getBoundingClientRect()
    const menuWidth = 190
    toolbarMenuX = Math.max(8, Math.min(rect.left, window.innerWidth - menuWidth - 8))
    toolbarMenuY = Math.max(rect.bottom + 4, (toolbarRect?.bottom ?? rect.bottom) + 4)
    toolbarMenuOpen = toolbarMenuOpen === menu ? null : menu
    openMenu = null
    formulaMenuOpen = false
  }

  function closeMenus() {
    openMenu = null
    toolbarMenuOpen = null
  }

  function closePopovers() {
    openMenu = null
    toolbarMenuOpen = null
    formulaMenuOpen = false
  }

  function toggleFormulaMenu(event: MouseEvent) {
    const trigger = event.currentTarget as HTMLElement
    const rect = trigger.getBoundingClientRect()
    const toolbarRect = trigger.closest('.format-toolbar')?.getBoundingClientRect()
    const menuWidth = 220
    formulaMenuX = Math.max(8, Math.min(rect.left, window.innerWidth - menuWidth - 8))
    formulaMenuY = Math.max(rect.bottom + 4, (toolbarRect?.bottom ?? rect.bottom) + 4)
    formulaMenuOpen = !formulaMenuOpen
    openMenu = null
    toolbarMenuOpen = null
  }

  function closeFormulaMenu() {
    formulaMenuOpen = false
  }

  function insertFunction(name: string) {
    closeFormulaMenu()
    activePanel = null
    const prefix = '='
    const snippet = `${name}()`
    if (editingCell) {
      const current = editValue
      if (current.startsWith('=')) {
        editValue = current + snippet
      } else {
        editValue = prefix + snippet
      }
    } else {
      const nextValue = prefix + snippet
      startEdit(selectedRow, selectedCol, nextValue, nextValue.length - 1)
    }
  }

  function openPanel(panel: PanelKey) {
    if (panel === 'find') findRange = { ...currentRange }
    lastFocusedElement = document.activeElement instanceof HTMLElement ? document.activeElement : gridContainerEl
    activePanel = panel
    closePopovers()
    void tick().then(() => {
      if (panel === 'find') {
        const query = panelEl?.querySelector<HTMLInputElement>('input')
        query?.focus()
        query?.select()
        return
      }
      const firstControl = panelEl?.querySelector<HTMLElement>('input, select, textarea, button:not([disabled])')
      ;(firstControl ?? panelEl)?.focus()
    })
    if (panel === 'duplicates') {
      duplicateRange = { ...currentRange }
      duplicateSheet = currentSheetContext()
      duplicateGridGeneration = gridGeneration
      duplicateCompare = 'all'
      duplicateLetters = ''
      duplicateHeaders = false
      resetDuplicatePreview()
    }
    if (panel === 'sortRange') {
      sortRange = { ...normalizeRange(currentRange) }
      sortDialogError = ''
      sortSheet = currentSheetContext()
      sortGridGeneration = gridGeneration
      sortColumn = colLabel(sortRange.startCol)
      sortHeaders = false
      sortAscending = true
    }
    if (panel === 'comment') {
      loadCommentPanel()
    }
    if (panel === 'pivot') {
      loadPivotColumns()
    }
    if (panel === 'chart') {
      const r = normalizeRange(currentRange)
      chartTitle = `${activeSheetName()} ${rangeLabel(r)}`
      loadChartColumns()
      void restoreChartPreview()
    }
    if (panel === 'filter') {
      const r = normalizeRange(currentRange)
      filterRange = { ...r }
      filterSheet = currentSheetContext()
      filterGridGeneration = gridGeneration
      filterColumn = String(selectedCol >= r.startCol && selectedCol <= r.endCol ? selectedCol : r.startCol)
      filterColumnLetter = colLabel(Number(filterColumn))
      filterDialogError = ''
      filterSummary = ''
      filterValue = ''
    }
    if (panel === 'namedRanges') {
      namedRangeName = nextNamedRangeName()
    }
    if (panel === 'validation') {
      validationRuleName = `Validation ${validationRules.length + 1}`
    }
    if (panel === 'conditional') {
      conditionalRuleName = `Highlight ${conditionalRules.length + 1}`
    }
    if (panel === 'print') {
      printPageCount = null
    }
    if (panel === 'storage') {
      void refreshStorageManager()
    }
  }

  function closePanel() {
    if (gridChangeInProgress && (activePanel === 'sortRange' || activePanel === 'duplicates' || activePanel === 'filter' || activePanel === 'find')) return
    closeCommentPanelForContextChange()
    activePanel = null
    void tick().then(() => (lastFocusedElement?.isConnected ? lastFocusedElement : gridContainerEl)?.focus())
  }

  function handlePanelKeydown(event: KeyboardEvent) {
    event.stopPropagation()
    if (event.key === 'Escape') {
      event.preventDefault()
      closePanel()
      return
    }
    if (event.key !== 'Tab' || !panelEl) return
    const controls = Array.from(panelEl.querySelectorAll<HTMLElement>(
      'button:not([disabled]), input:not([disabled]), select:not([disabled]), textarea:not([disabled]), [tabindex]:not([tabindex="-1"])'
    )).filter((element) => element.offsetParent !== null)
    if (controls.length === 0) {
      event.preventDefault()
      panelEl.focus()
      return
    }
    const first = controls[0]
    const last = controls[controls.length - 1]
    if (event.shiftKey && document.activeElement === first) {
      event.preventDefault()
      last.focus()
    } else if (!event.shiftKey && document.activeElement === last) {
      event.preventDefault()
      first.focus()
    }
  }

  function handleFirstRunKeydown(event: KeyboardEvent) {
    if (event.key === 'Escape') {
      event.preventDefault()
      finishFirstRun()
      return
    }
    handlePanelKeydown(event)
  }

  function updateLocale(value: string) {
    if (!isAppLocale(value)) return
    locale = value
    try {
      localStorage.setItem('900sheets.locale', locale)
    } catch (error) {
      console.warn('Unable to persist locale preference', error)
    }
    setStatus(translate(locale, 'settingsSaved'))
  }

  function resetCommentPanelState() {
    commentText = ''
    currentComment = null
    allComments = []
  }

  function closeCommentPanelForContextChange() {
    if (activePanel !== 'comment') return
    commentPanelGeneration += 1
    activePanel = null
    resetCommentPanelState()
  }

  function clonePlain<T>(value: T): T {
    return JSON.parse(JSON.stringify(value)) as T
  }

  function currentSheetFeatureState(): SheetFeatureState {
    return {
      validationRules: clonePlain(validationRules),
      conditionalRules: clonePlain(conditionalRules),
      namedRanges: clonePlain(namedRanges),
      tables: clonePlain(tables),
      charts: clonePlain(charts),
      frozenRowCount,
      frozenColCount,
      hiddenRows: { ...hiddenRows },
      activeFilterLabel,
      chartTitle: savedChartTitle,
      chartType: savedChartType,
      chartSeriesName: savedChartSeriesName,
      chartXColumn: savedChartXColumn,
      chartYColumn: savedChartYColumn,
      chartLegendPosition: savedChartLegendPosition,
      chartPreviewExists,
      chartDefinition: clonePlain(chartDefinition),
      printPageSize,
      printOrientation,
      showGridlines,
    }
  }

  function saveActiveSheetFeatureState() {
    if (!activeSheetStableId) return
    sheetFeatureStates[activeSheetStableId] = currentSheetFeatureState()
  }

  function restoreSheetFeatureState(stableId: string) {
    const state = sheetFeatureStates[stableId]
    validationRules = clonePlain(state?.validationRules ?? [])
    conditionalRules = clonePlain(state?.conditionalRules ?? [])
    namedRanges = clonePlain(state?.namedRanges ?? [])
    tables = clonePlain(state?.tables ?? [])
    charts = clonePlain(state?.charts ?? [])
    frozenRowCount = Math.min(state?.frozenRowCount ?? 0, MAX_FROZEN_ROWS)
    frozenColCount = Math.min(state?.frozenColCount ?? 0, MAX_FROZEN_COLUMNS)
    hiddenRows = { ...(state?.hiddenRows ?? {}) }
    activeFilterLabel = state?.activeFilterLabel ?? ''
    savedChartTitle = state?.chartTitle ?? 'Chart'
    savedChartType = state?.chartType ?? 'Column'
    savedChartSeriesName = state?.chartSeriesName ?? 'Series 1'
    savedChartXColumn = state?.chartXColumn ?? ''
    savedChartYColumn = state?.chartYColumn ?? ''
    savedChartLegendPosition = state?.chartLegendPosition ?? 'Bottom'
    chartTitle = savedChartTitle
    chartType = savedChartType
    chartSeriesName = savedChartSeriesName
    chartXColumn = savedChartXColumn
    chartYColumn = savedChartYColumn
    chartLegendPosition = savedChartLegendPosition
    chartPreviewGeneration += 1
    chartSvg = ''
    chartPreviewExists = state?.chartPreviewExists === true
    chartDefinition = canonicalChartDefinition(state?.chartDefinition)
    printPageSize = state?.printPageSize ?? 'Letter'
    printOrientation = state?.printOrientation ?? 'Portrait'
    showGridlines = state?.showGridlines ?? true
    if (activePanel === 'chart') void restoreChartPreview()
  }

  function assertStructuralMetadataSupported() {
    const blockers = structuralMetadataBlockers(currentSheetFeatureState())
    if (blockers.length > 0) {
      throw new Error(`This sheet uses ${blockers.join(', ')}. Row and column edits cannot preserve these features yet. Remove the affected features explicitly, or work in a separate sheet.`)
    }
  }

  function resetWorkbookSessionState(options: { clearComments?: boolean } = {}) {
    canUndo = false
    canRedo = false
    clipboard = null
    findQuery = ''
    replaceValue = ''
    hiddenRows = {}
    activeFilterLabel = ''
    namedRanges = []
    tables = []
    charts = []
    validationRules = []
    conditionalRules = []
    conditionalMatches = []
    validationResults = []
    frozenRowCount = 0
    frozenColCount = 0
    sheetFeatureStates = {}
    activeSheetStableId = ''
    if (options.clearComments) resetCommentPanelState()
  }

  function isInSelection(row: number, col: number): boolean {
    return rangeContains(currentRange, row, col)
  }

  function selectCell(row: number, col: number, extend: boolean = false): boolean {
    if (!commitActiveDrafts()) return false
    if (hiddenRows[row]) {
      const direction = row >= selectedRow ? 1 : -1
      let visibleRow = row
      while (visibleRow >= 0 && visibleRow < ROWS && hiddenRows[visibleRow]) visibleRow += direction
      if (visibleRow < 0 || visibleRow >= ROWS) {
        setStatus(`Row ${row + 1} is hidden by the active filter`)
        return false
      }
      row = visibleRow
    }
    if (row !== selectedRow || col !== selectedCol) closeCommentPanelForContextChange()
    selectedRow = row
    selectedCol = col
    if (extend) {
      selectionEnd = { row, col }
    } else {
      selectionStart = { row, col }
      selectionEnd = { row, col }
    }
    formulaBarValue = getCellValue(row, col)
    formulaBarDraftDirty = false
    goToValue = extend ? rangeLabel(normalizeRange({
      startRow: selectionStart.row,
      startCol: selectionStart.col,
      endRow: row,
      endCol: col,
    })) : cellKey(row, col)
    editingCell = null
    revealCell(row, col)
    return true
  }

  function revealCell(row: number, col: number) {
    if (!gridContainerEl) return
    const scale = zoomPercent / 100
    const viewportWidth = gridContainerEl.clientWidth
    if (row >= frozenRowCount && !hiddenRows[row]) {
      const globalVisibleIndex = row - countIndexesBefore(hiddenRowIndexes, row)
      const scrollableIndex = Math.max(0, globalVisibleIndex - firstScrollableVisibleIndex)
      const windowStart = Math.max(0, Math.floor(gridContainerEl.scrollTop / (SCROLL_ROW_PITCH * scale)) - ROW_OVERSCAN)
      const windowEnd = Math.min(scrollableDisplayRowCount, windowStart + visibleRowCapacity)
      if (scrollableIndex < windowStart || scrollableIndex >= windowEnd) {
        const desiredStart = Math.max(
          0,
          Math.min(scrollableDisplayRowCount - visibleRowCapacity, scrollableIndex - Math.floor(visibleRowCapacity / 2)),
        )
        gridContainerEl.scrollTop = Math.max(0, (desiredStart + ROW_OVERSCAN) * SCROLL_ROW_PITCH * scale)
      }
    }
    if (col >= frozenColCount) {
      const colLeft = (ROW_HEADER_WIDTH + col * COL_WIDTH) * scale
      const colRight = colLeft + COL_WIDTH * scale
      const visibleLeft = gridContainerEl.scrollLeft + (ROW_HEADER_WIDTH + frozenColCount * COL_WIDTH) * scale
      const visibleRight = gridContainerEl.scrollLeft + viewportWidth
      if (colLeft < visibleLeft) {
        gridContainerEl.scrollLeft = Math.max(0, (ROW_HEADER_WIDTH + (col - 1) * COL_WIDTH) * scale)
      } else if (colRight > visibleRight) {
        gridContainerEl.scrollLeft = Math.max(0, colRight - viewportWidth + COL_WIDTH * scale)
      }
    }
  }

  function focusGrid() {
    void tick().then(() => gridContainerEl?.focus({ preventScroll: true }))
  }

  function startEdit(row: number, col: number, initialValue?: string, cursorPosition?: number) {
    if (hiddenRows[row]) return setStatus('Select a visible row or use Clear Filter before editing.')
    editingCell = cellKey(row, col)
    editValue = initialValue ?? getCellValue(row, col)
    editFocusOptions = initialValue === undefined
      ? { selectText: true }
      : { selectText: false, cursorPosition }
  }

  function commitEdit(): boolean {
    if (editingCell) {
      const key = editingCell
      const { row, col } = parseCellKey(key)
      const oldValue = cellContents[key] ?? ''
      if (editValue !== oldValue) {
        const validationError = validationMessageForValue(row, col, editValue)
        if (validationError) {
          setError(validationError, 'Validation failed')
          return false
        }
        queueSetCell(row, col, editValue, 'Unable to edit cell')
      }
      formulaBarValue = editValue
      formulaBarDraftDirty = false
      editingCell = null
    }
    return true
  }

  function cancelEdit() {
    editingCell = null
    // A pending Paste or Delete may have rolled back while the editor was open.
    if (!formulaBarDraftDirty) formulaBarValue = selectedFormulaBarValue()
  }

  function queueSheetDataUpdate(update: () => Promise<void>): Promise<void> {
    const result = sheetDataTail.then(update)
    sheetDataTail = result.catch(() => {})
    return result
  }

  function applySheetCellDelta(data: CellData[]) {
    for (const cell of data) {
      const key = cellKey(cell.row, cell.col)
      const pending = pendingCellChanges.get(key)
      const removed = cell.cell_type === 'empty' && cell.value === '' && cell.display === '' && !cell.format
      if (pending && isCurrentSheet(pending.sheet)) {
        pending.confirmed.value = removed ? undefined : cell.value
        pending.confirmed.display = removed ? undefined : cell.display
      } else if (removed) {
        delete cellContents[key]
        delete cellDisplays[key]
      } else {
        cellContents[key] = cell.value
        cellDisplays[key] = cell.display
      }
      if (cell.format) cellFormats[key] = cell.format
      else delete cellFormats[key]
      if (cell.numeric_value !== undefined && cell.cell_type !== 'empty') {
        cellNumericValues[key] = evaluatedCellValue(cell)
      } else {
        delete cellNumericValues[key]
      }
    }
  }

  function refreshSheetData(
    sheet: SheetContext = currentSheetContext(),
    selection?: number,
    beforeApply?: () => void,
  ): Promise<void> {
    const canApply = () => isCurrentSheet(sheet) && (selection === undefined || selection === sheetSelectionGeneration)
    return queueSheetDataUpdate(async () => {
      if (!canApply()) return
      try {
        const data = await invoke<CellData[]>('get_sheet_data', { sheetId: sheet.sheetId })
        if (!canApply()) return
        const contents: Record<string, string> = {}
        const displays: Record<string, string> = {}
        const formats: CellFormatMap = {}
        const numericValues: typeof cellNumericValues = {}
        for (const cell of data) {
          const key = cellKey(cell.row, cell.col)
          contents[key] = cell.value
          displays[key] = cell.display
          if (cell.format) formats[key] = cell.format
          if (cell.numeric_value !== undefined && cell.cell_type !== 'empty') {
            numericValues[key] = evaluatedCellValue(cell)
          }
        }
        beforeApply?.()
        cellContents = contents
        cellDisplays = displays
        cellFormats = formats
        cellNumericValues = numericValues
        loadedSheet = sheet
        sheetRefreshError = ''
        for (const [key, pending] of pendingCellChanges) {
          if (!isCurrentSheet(pending.sheet)) continue
          pending.confirmed.value = contents[key]
          pending.confirmed.display = displays[key]
          showPendingCellChange(key, pending)
        }
      } catch (error) {
        if (!canApply()) return
        loadedSheet = null
        sheetRefreshError = `Unable to refresh sheet data: ${describeError(error)}. Reselect the sheet to retry.`
        console.error('Unable to refresh sheet data', error)
      }
    })
  }

  const doUndo = gridChange(async () => {
    try {
      saveActiveSheetFeatureState()
      const previousStableId = activeSheetStableId
      const result = await invoke<TransactionRestoreResult>('undo_workbook_transaction')
      invalidateCut()
      restoreNativeMetadata(result.metadata)
      sheets = result.sheets
      activeSheetStableId = ''
      const target = sheets.find((sheet) => String(sheet.stable_id) === previousStableId) ?? sheets[0]
      if (target) await selectSheet(target.id)
      applyTransactionStatus(result)
      markDirty()
    } catch (error) {
      setError(error, 'Unable to undo transaction')
    }
  })

  const doRedo = gridChange(async () => {
    try {
      saveActiveSheetFeatureState()
      const previousStableId = activeSheetStableId
      const result = await invoke<TransactionRestoreResult>('redo_workbook_transaction')
      invalidateCut()
      restoreNativeMetadata(result.metadata)
      sheets = result.sheets
      activeSheetStableId = ''
      const target = sheets.find((sheet) => String(sheet.stable_id) === previousStableId) ?? sheets[0]
      if (target) await selectSheet(target.id)
      applyTransactionStatus(result)
      markDirty()
    } catch (error) {
      setError(error, 'Unable to redo transaction')
    }
  })

  // An equal value may occupy the old address after a row edit, sort or undo.
  // Keep the marker so Paste cannot fall back to treating the same TSV as a copy.
  function invalidateCut(stableId?: string, edits?: { row: number; col: number }[]) {
    const cut = clipboard
    if (!cut?.isCut || (stableId !== undefined && cut.sheetStableId !== stableId)) return
    if (!edits || edits.some(({ row, col }) => rangeContains(cut.range, row, col))) {
      cut.invalidated = 'changed'
    }
  }

  async function writeClipboardText(text: string): Promise<boolean> {
    try {
      await navigator.clipboard.writeText(text)
      return true
    } catch {
      return false
    }
  }

  async function copySelection(isCut: boolean = false) {
    // A rejected new selection must never move the previous Cut on the next Paste.
    // Keep its TSV marker so the system clipboard cannot turn it into a plain paste.
    if (clipboard?.isCut) clipboard.invalidated = 'canceled'
    // Supersede any pending paste before waiting for this Copy or Cut to finish.
    clipboardActionGeneration++
    const write = ++clipboardWriteGeneration
    if (!commitActiveDrafts()) return
    const r = normalizeRange(currentRange)
    if (isCut && hasHiddenRows(r.startRow, r.endRow)) {
      setError('The cut selection contains hidden rows. Use Clear Filter first.', 'Cut unavailable')
      return
    }
    if (!allowDenseRange(r, isCut ? 'Cut selection' : 'Copy selection')) return
    const sourceGrid = gridGeneration
    const sourceStableId = activeSheetStableId
    const sourceGeneration = sessionGeneration
    try {
      await flushPendingMutations()
    } catch (error) {
      setError(error, 'Unable to copy cells')
      return
    }
    if (write !== clipboardWriteGeneration || sourceGrid !== gridGeneration
      || sourceStableId !== activeSheetStableId || sourceGeneration !== sessionGeneration) return
    const cells: string[][] = []
    const sourceRows: number[] = []
    for (let row = r.startRow; row <= r.endRow; row++) {
      if (hiddenRows[row]) continue
      const rowData: string[] = []
      for (let col = r.startCol; col <= r.endCol; col++) {
        rowData.push(getCellValue(row, col))
      }
      cells.push(rowData)
      sourceRows.push(row)
    }
    if (sourceRows.length === 0) {
      setError('The selection contains only hidden rows. Select visible cells or use Clear Filter.', 'Copy unavailable')
      return
    }
    const tsv = cells.map((row) => row.join('\t')).join('\n')
    // Keep system writes in order. Only a newer accepted copy can replace a queued one.
    const previousWrite = pendingClipboardWrite
    const written: Promise<boolean> = previousWrite
      ? previousWrite.then(() => {
          if (clipboard?.written !== written || sourceGeneration !== sessionGeneration) return false
          return writeClipboardText(tsv)
        })
      : writeClipboardText(tsv)
    pendingClipboardWrite = written
    clipboard = { range: r, cells, sourceRows, isCut, sheetStableId: sourceStableId, sessionGeneration: sourceGeneration, text: tsv, written }
    const message = isCut ? 'Cut ready. Source cells stay in place until a successful paste in this sheet.' : `Copied ${rangeLabel(r)}`
    setStatus(message)
    const succeeded = await written
    if (pendingClipboardWrite === written) pendingClipboardWrite = null
    if (!succeeded && clipboard?.written === written && statusMessage === message) {
      setStatus(`${message} System clipboard unavailable.`)
    }
  }

  const moveCutCells = gridChange(async (cells: string[][], destination: CellRange, source: NonNullable<typeof clipboard>) => {
    const sheet = currentSheetContext()
    const sourceCells: CellValueChange[] = []
    let submitted = false
    let committed = false
    try {
      if (source.sheetStableId !== sheet.stableId || source.sessionGeneration !== sheet.session) {
        throw new Error('Cut can move cells only within the original sheet and workbook. Use Copy to transfer cells between sheets.')
      }
      if (source.invalidated === 'canceled') {
        throw new Error('The previous Cut was canceled. Copy or cut the intended cells again.')
      }
      if (source.invalidated === 'changed') {
        throw new Error('The cut source changed. Cut the selection again before pasting.')
      }
      if (!loadedSheet || !isCurrentSheet(loadedSheet)) {
        throw new Error('Sheet data is unavailable. Reselect the sheet to retry.')
      }
      const r = normalizeRange(destination)
      const size = rangeSize(source.range)
      if (hasHiddenRows(source.range.startRow, source.range.endRow)) {
        throw new Error('The cut source now contains hidden rows. Use Clear Filter before pasting.')
      }
      if (hasHiddenRows(r.startRow, r.startRow + size.rows - 1)) {
        throw new Error('The cut destination contains hidden rows. Choose a visible rectangle or use Clear Filter.')
      }
      const sameLocation = r.startRow === source.range.startRow && r.startCol === source.range.startCol
      for (let row = 0; row < cells.length; row++) {
        for (let col = 0; col < cells[row].length; col++) {
          const sourceRow = source.range.startRow + row
          const sourceCol = source.range.startCol + col
          const targetRow = r.startRow + row
          const targetCol = r.startCol + col
          if (targetRow < 0 || targetRow >= ROWS || targetCol < 0 || targetCol >= COLS) {
            throw new Error('The complete paste must fit inside the sheet. Choose an earlier destination cell.')
          }
          if (getCellValue(sourceRow, sourceCol) !== cells[row][col]) {
            throw new Error('The cut source changed. Cut the selection again before pasting; source cells have been kept.')
          }
          sourceCells.push({ row: sourceRow, col: sourceCol, value: cells[row][col] })
          if (!sameLocation && validationRules.length > 0) {
            const destinationError = validationMessageForValue(targetRow, targetCol, cells[row][col])
            if (destinationError) throw new Error(destinationError)
            const sourceIsOverwritten = sourceRow >= r.startRow && sourceRow < r.startRow + size.rows
              && sourceCol >= r.startCol && sourceCol < r.startCol + size.cols
            if (!sourceIsOverwritten) {
              const sourceError = validationMessageForValue(sourceRow, sourceCol, '')
              if (sourceError) throw new Error(sourceError)
            }
          }
        }
      }
      if (sameLocation) {
        setStatus('Cut destination is unchanged')
        return
      }
      submitted = true
      await runWorkbookTransaction(() => invoke<null>('move_cells', {
        sheetId: sheet.sheetId,
        sourceStableSheetId: source.sheetStableId,
        source: sourceCells,
        destinationRow: r.startRow,
        destinationCol: r.startCol,
      }))
      committed = true
      markDirty()
      if (clipboard === source) clipboard = null
    } catch (error) {
      setError(error, 'Paste unavailable. No cells changed')
    }
    // A native rejection can mean a source edit was missing from the projection.
    // Read only after commit or abort, when the live state is authoritative.
    if (!submitted) return
    loadedSheet = null
    await refreshSheetData(sheet)
    sheetNeedsRetry = !loadedSheet
    formulaBarValue = selectedFormulaBarValue()
    formulaBarDraftDirty = false
    if (!committed) return
    if (sheetNeedsRetry) {
      errorMessage = ''
      sheetRefreshError = `Cells moved. ${sheetRefreshError}`
    } else {
      setStatus(`Moved ${sourceCells.length} cell${sourceCells.length === 1 ? '' : 's'}`)
    }
  })

  async function pasteCells(cells: string[][], destination: CellRange, source: typeof clipboard = null) {
    const clipboardArea = cells.reduce((total, row) => total + row.length, 0)
    if (clipboardArea > MAX_DENSE_SELECTION_CELLS) {
      setError(`Paste is limited to ${MAX_DENSE_SELECTION_CELLS.toLocaleString()} cells at a time.`, 'Paste unavailable')
      return
    }
    if (source?.isCut) {
      await moveCutCells(cells, destination, source)
      return
    }
    const r = normalizeRange(destination)
    const changes: CellValueChange[] = []
    const colDelta = source ? r.startCol - source.range.startCol : 0
    try {
      const boundedSelection = r.startRow < r.endRow && hasHiddenRows(r.startRow, r.endRow)
      if (r.startRow === r.endRow && hiddenRows[r.startRow]) {
        throw new Error('The paste destination is a hidden row. Select a visible cell or use Clear Filter.')
      }
      const lastRow = boundedSelection ? r.endRow : ROWS - 1
      const hasValidation = validationRules.length > 0
      let targetRow = r.startRow
      for (let row = 0; row < cells.length; row++) {
        while (targetRow <= lastRow && hiddenRows[targetRow]) targetRow++
        if (targetRow > lastRow) {
          throw new Error(hasHiddenRows(r.startRow, lastRow)
            ? 'There are too few visible rows for the paste because some rows are hidden. Choose a larger destination or use Clear Filter.'
            : 'The complete paste must fit inside the sheet. Choose an earlier destination cell.')
        }
        const rowDelta = source ? targetRow - source.sourceRows[row] : 0
        for (let col = 0; col < cells[row].length; col++) {
          const targetCol = r.startCol + col
          if (targetCol >= COLS) {
            throw new Error('The complete paste must fit inside the sheet. Choose an earlier destination cell.')
          }
          const newValue = source ? rebaseCopiedFormula(cells[row][col], rowDelta, colDelta) : cells[row][col]
          if (hasValidation) {
            const validationError = validationMessageForValue(targetRow, targetCol, newValue)
            if (validationError) throw new Error(validationError)
          }
          changes.push({ row: targetRow, col: targetCol, value: newValue })
        }
        targetRow++
      }
      await applyCellValueChanges(changes, 'Unable to paste cells', `Pasted ${clipboardArea} cell${clipboardArea === 1 ? '' : 's'}`)
    } catch (error) {
      setError(error, 'Paste unavailable; no cells changed')
    }
  }

  async function pasteFromSystemClipboard() {
    if (gridChangeInProgress || sheetControlsPaused || !commitActiveDrafts()) return
    const action = ++clipboardActionGeneration
    const sheet = currentSheetContext()
    const destinationGrid = gridGeneration
    const destinationMutation = mutationGeneration
    const destination = normalizeRange(currentRange)
    const isCurrentPaste = () => action === clipboardActionGeneration
      && destinationGrid === gridGeneration && isCurrentSheet(sheet)
      && !gridChangeInProgress && !sheetControlsPaused

    function canApplyPaste() {
      if (!isCurrentPaste()) return false
      // The grid remains editable during a system clipboard read. Never commit
      // a newer draft or overwrite an edit that arrived while we were waiting.
      if (destinationMutation !== mutationGeneration || editingCell !== null || formulaBarDraftDirty) {
        if (!errorMessage) setStatus('Paste canceled after a newer edit. Paste again to retry.')
        return false
      }
      return true
    }

    try {
      await flushPendingMutations()
      if (!canApplyPaste()) return
      const source = clipboard
      const written = !source || await source.written
      if (source !== clipboard || !canApplyPaste()) return
      let text: string | null = null
      try {
        text = await navigator.clipboard.readText()
      } catch {
        // Desktop WebViews may deny system clipboard access; retain local copy semantics.
      }
      if (source !== clipboard || !canApplyPaste()) return
      // Some system clipboards return CRLF for the newlines in our TSV.
      if (source && (text === null || text === source.text
        || text.replace(/\r\n/g, '\n') === source.text.replace(/\r\n/g, '\n'))) {
        await pasteCells(source.cells, destination, source)
        return
      }
      if (!written) {
        // A failed write may have left unrelated text on the system clipboard.
        clipboard = null
        setStatus('Paste canceled. The system clipboard was not updated. Copy again or paste again to use the system clipboard.')
        return
      }
      if (!text) return
      const rows = text.replace(/\r\n/g, '\n').split('\n')
      if (rows[rows.length - 1] === '') rows.pop()
      await pasteCells(rows.map((row) => row.split('\t')), destination)
    } catch (error) {
      if (isCurrentPaste()) setError(error, 'Unable to paste cells')
    }
  }

  function deleteSelection() {
    if (editingCell) return
    if (!selectedVisibleRows) return setStatus('Select a visible row or use Clear Filter before deleting.')
    const r = normalizeRange(currentRange)
    const changes: CellValueChange[] = []
    const size = rangeSize(r)
    if (size.rows * size.cols <= 4096) {
      for (let row = r.startRow; row <= r.endRow; row++) {
        if (hiddenRows[row]) continue
        for (let col = r.startCol; col <= r.endCol; col++) {
          if (getCellValue(row, col) !== '') changes.push({ row, col, value: '' })
        }
      }
    } else {
      for (const key of Object.keys(cellContents)) {
        if (cellContents[key] === '') continue
        const { row, col } = parseCellKey(key)
        if (!rangeContains(r, row, col) || hiddenRows[row]) continue
        changes.push({ row, col, value: '' })
        if (changes.length > MAX_DENSE_SELECTION_CELLS) {
          setError(`Delete is limited to ${MAX_DENSE_SELECTION_CELLS.toLocaleString()} populated cells at a time.`, 'Delete unavailable')
          return
        }
      }
    }
    void applyCellValueChanges(changes, 'Unable to delete cells', `Cleared ${changes.length} cell${changes.length === 1 ? '' : 's'}`)
  }

  function isClearSelectionKey(e: KeyboardEvent): boolean {
    return e.key === 'Delete'
      || e.key === 'Backspace'
      || e.key === 'Del'
      || e.code === 'Delete'
      || e.code === 'Backspace'
  }

  function handleGridKeydown(e: KeyboardEvent) {
    if (activePanel) return
    if (replacementInProgress || closeInProgress) {
      e.preventDefault()
      return
    }
    if (editingCell) return
    if (isClearSelectionKey(e)) {
      e.preventDefault()
      e.stopPropagation()
      deleteSelection()
    }
  }

  function handleKeydown(e: KeyboardEvent) {
    // Panel key events stop at the dialog. If a control loses focus while
    // waiting for a read, never dispatch the next keystroke to the workbook.
    if (activePanel) {
      if (e.key === 'Escape' || e.key === 'Tab') {
        e.preventDefault()
        if (e.key === 'Escape') closePanel()
        else panelEl?.focus()
      }
      return
    }
    if (gridChangeInProgress || controlsPaused) {
      if (sheetSelectionInProgress && e.key === 'Escape') renamingSheetId = null
      e.preventDefault()
      return
    }
    if (sheetNeedsRetry) return
    if (editingCell) {
      if ((e.ctrlKey || e.metaKey) && e.key.toLowerCase() === 's') {
        e.preventDefault()
        if (!commitEdit()) return
        void handleSaveNative()
      } else if (e.key === 'Enter') {
        e.preventDefault()
        if (!commitEdit()) return
        if (selectedRow < ROWS - 1) selectCell(selectedRow + 1, selectedCol)
        focusGrid()
      } else if (e.key === 'Escape') {
        e.preventDefault()
        cancelEdit()
      } else if (e.key === 'Tab') {
        e.preventDefault()
        if (!commitEdit()) return
        exitGridFocus(e.shiftKey)
      }
      return
    }

    const target = e.target as HTMLElement | null
    const targetIsGrid = target === gridContainerEl || target?.classList.contains('cell')
    if (target && !targetIsGrid && target.matches('input, textarea, select, button, [contenteditable="true"]')) return

    const ctrl = e.ctrlKey || e.metaKey
    const key = e.key.toLowerCase()

    if ((ctrl && key === 'g') || e.key === 'F5') {
      e.preventDefault()
      showFormulaBar = true
      goToValue = rangeLabel(currentRange)
      void tick().then(() => {
        goToInputEl?.focus()
        goToInputEl?.select()
      })
      return
    }

    if (ctrl && key === 'n') {
      e.preventDefault()
      handleNewWorkbook()
      return
    }
    if (ctrl && key === 'o') {
      e.preventDefault()
      handleOpenNative()
      return
    }
    if (ctrl && key === 's') {
      e.preventDefault()
      handleSaveNative()
      return
    }
    if (ctrl && key === 'p') {
      e.preventDefault()
      openPanel('print')
      return
    }
    if (ctrl && key === 'f') {
      e.preventDefault()
      openPanel('find')
      return
    }

    if (ctrl && key === 'z' && !e.shiftKey) {
      e.preventDefault()
      doUndo()
      return
    }
    if ((ctrl && key === 'y') || (ctrl && e.shiftKey && key === 'z')) {
      e.preventDefault()
      doRedo()
      return
    }
    if (ctrl && key === 'c') {
      e.preventDefault()
      copySelection(false)
      return
    }
    if (ctrl && key === 'b') {
      e.preventDefault()
      toggleBold()
      return
    }
    if (ctrl && key === 'i') {
      e.preventDefault()
      toggleItalic()
      return
    }
    if (ctrl && key === 'u') {
      e.preventDefault()
      toggleUnderline()
      return
    }
    if (ctrl && key === 'x') {
      e.preventDefault()
      copySelection(true)
      return
    }
    if (ctrl && key === 'v') {
      e.preventDefault()
      pasteFromSystemClipboard()
      return
    }
    if (ctrl && key === 'a') {
      e.preventDefault()
      const used = populatedRange()
      if (used) selectRange(used)
      else selectCell(selectedRow, selectedCol)
      return
    }

    if (isClearSelectionKey(e)) {
      e.preventDefault()
      deleteSelection()
      return
    }

    const shift = e.shiftKey

    if (e.key === 'ArrowDown') {
      e.preventDefault()
      const newRow = Math.min(selectedRow + 1, ROWS - 1)
      selectCell(newRow, selectedCol, shift)
    } else if (e.key === 'ArrowUp') {
      e.preventDefault()
      const newRow = Math.max(selectedRow - 1, 0)
      selectCell(newRow, selectedCol, shift)
    } else if (e.key === 'ArrowRight') {
      e.preventDefault()
      const newCol = Math.min(selectedCol + 1, COLS - 1)
      selectCell(selectedRow, newCol, shift)
    } else if (e.key === 'ArrowLeft') {
      e.preventDefault()
      const newCol = Math.max(selectedCol - 1, 0)
      selectCell(selectedRow, newCol, shift)
    } else if (e.key === 'Home') {
      e.preventDefault()
      selectCell(ctrl ? 0 : selectedRow, 0, shift)
    } else if (e.key === 'End' && ctrl) {
      e.preventDefault()
      const used = populatedRange()
      selectCell(used?.endRow ?? 0, used?.endCol ?? 0, shift)
    } else if (e.key === 'PageDown' || e.key === 'PageUp') {
      e.preventDefault()
      const pageRows = Math.max(1, Math.floor((gridContainerEl?.clientHeight ?? 600) / scaledRowHeight) - 2)
      const direction = e.key === 'PageDown' ? 1 : -1
      selectCell(Math.max(0, Math.min(ROWS - 1, selectedRow + direction * pageRows)), selectedCol, shift)
    } else if (e.key === 'Enter' || e.key === 'F2') {
      e.preventDefault()
      startEdit(selectedRow, selectedCol)
    } else if (e.key.length === 1 && !ctrl && !e.metaKey) {
      e.preventDefault()
      startEdit(selectedRow, selectedCol, e.key)
    }
  }

  function exitGridFocus(backwards: boolean) {
    void tick().then(() => {
      if (!gridContainerEl) return
      const focusable = Array.from(document.querySelectorAll<HTMLElement>(
        'button:not([disabled]), input:not([disabled]), select:not([disabled]), textarea:not([disabled]), [tabindex]:not([tabindex="-1"])'
      )).filter((element) => element.offsetParent !== null)
      const gridIndex = focusable.indexOf(gridContainerEl)
      const target = focusable[gridIndex + (backwards ? -1 : 1)]
      target?.focus()
    })
  }

  function handleFormulaBarKeydown(e: KeyboardEvent) {
    if (replacementInProgress || closeInProgress) {
      e.preventDefault()
      return
    }
    if ((e.ctrlKey || e.metaKey) && e.key.toLowerCase() === 's') {
      e.preventDefault()
      e.stopPropagation()
      if (!commitFormulaBarDraft()) return
      void handleSaveNative()
      return
    }
    e.stopPropagation()
    if (e.key === 'Enter') {
      e.preventDefault()
      commitFormulaBarDraft()
    }
  }

  function handleMouseDown(row: number, col: number, e: MouseEvent) {
    e.preventDefault()
    if (replacementInProgress || closeInProgress) return
    if (e.shiftKey) {
      if (!commitActiveDrafts()) return
      selectionEnd = { row, col }
      selectedRow = row
      selectedCol = col
      formulaBarValue = getCellValue(row, col)
      formulaBarDraftDirty = false
    } else {
      if (!selectCell(row, col)) return
      isSelecting = true
    }
    focusGrid()
  }

  function handleMouseEnter(row: number, col: number) {
    if (isSelecting) {
      selectionEnd = { row, col }
      selectedRow = row
      selectedCol = col
    }
  }

  function handleMouseUp() {
    isSelecting = false
    stopDragScroll()
  }

  function stopDragScroll() {
    if (dragScrollTimer) {
      clearInterval(dragScrollTimer)
      dragScrollTimer = null
      dragScrollDir = null
    }
  }

  function startDragScroll(direction: 'down' | 'up' | 'left' | 'right') {
    if (dragScrollDir === direction && dragScrollTimer) return
    stopDragScroll()
    dragScrollDir = direction
    dragScrollTimer = setInterval(() => {
      if (!gridContainerEl) return
      const STEP = ROW_HEIGHT
      if (direction === 'down') {
        gridContainerEl.scrollTop = Math.min(gridContainerEl.scrollTop + STEP, gridContainerEl.scrollHeight)
      } else if (direction === 'up') {
        gridContainerEl.scrollTop = Math.max(gridContainerEl.scrollTop - STEP, 0)
      } else if (direction === 'right') {
        gridContainerEl.scrollLeft = Math.min(gridContainerEl.scrollLeft + COL_WIDTH, gridContainerEl.scrollWidth)
      } else if (direction === 'left') {
        gridContainerEl.scrollLeft = Math.max(gridContainerEl.scrollLeft - COL_WIDTH, 0)
      }
    }, 50)
  }

  function handleGridMouseMove(e: MouseEvent) {
    if (!isSelecting || !gridContainerEl) return
    const rect = gridContainerEl.getBoundingClientRect()
    const margin = 30
    const relX = e.clientX - rect.left
    const relY = e.clientY - rect.top

    if (relY > rect.height - margin) {
      startDragScroll('down')
    } else if (relY < margin + HEADER_HEIGHT) {
      startDragScroll('up')
    } else if (relX > rect.width - margin) {
      startDragScroll('right')
    } else if (relX < margin + COL_WIDTH * 0.6) {
      startDragScroll('left')
    } else {
      stopDragScroll()
    }
  }

  function handleScroll(e: Event) {
    const target = e.target as HTMLElement
    scrollTop = target.scrollTop
    scrollLeft = target.scrollLeft
    gridViewportWidth = target.clientWidth
    gridViewportHeight = target.clientHeight
  }

  function selectSheet(id: number, allowDuringReplacement: boolean = false): Promise<void> {
    if (closeInProgress) return Promise.resolve()
    if (replacementInProgress && !allowDuringReplacement) return Promise.resolve()
    if (saveInProgress && !(replacementInProgress && allowDuringReplacement)) return Promise.resolve()
    const generation = ++sheetSelectionGeneration
    gridGeneration++
    selectingSheetId = id
    sheetSelectionSucceeded = false
    renamingSheetId = null
    const selection = sheetSelectionTail.then(() => selectSheetInner(id, generation)).finally(() => {
      if (generation !== sheetSelectionGeneration) return
      if (!sheetSelectionSucceeded || replacementInProgress || closeInProgress) renamingSheetId = null
      selectingSheetId = null
    })
    sheetSelectionTail = selection.catch(() => undefined)
    return selection
  }

  async function selectSheetInner(id: number, generation: number) {
    if (generation !== sheetSelectionGeneration) return
    if (!commitActiveDrafts()) return
    closeCommentPanelForContextChange()
    await flushPendingMutations()
    if (generation !== sheetSelectionGeneration) return
    await invoke('set_active_sheet', { sheetId: id })
    if (generation !== sheetSelectionGeneration) return
    closeCommentPanelForContextChange()
    saveActiveSheetFeatureState()
    const selectedSheet = sheets.find((sheet) => sheet.id === id)
    activeSheetId = id
    activeSheetStableId = selectedSheet ? String(selectedSheet.stable_id) : ''
    restoreSheetFeatureState(activeSheetStableId)
    loadedSheet = null
    sheetRefreshError = ''
    cellContents = {}
    cellDisplays = {}
    cellFormats = {}
    cellNumericValues = {}
    await refreshSheetData(currentSheetContext(), generation)
    if (generation !== sheetSelectionGeneration) return
    sheetNeedsRetry = !loadedSheet
    // A previous sheet's cursor can be below row one, which may itself be hidden.
    selectCell(visibleRowAt(0, hiddenRowIndexes, ROWS) ?? 0, 0)
    sheetSelectionSucceeded = !sheetNeedsRetry
  }

  function selectSheetTab(id: number) {
    if (sheetSelectionInProgress) return
    void selectSheet(id).catch((error) => setError(error, 'Unable to select sheet'))
  }

  const handleAddSheet = gridChange(async () => {
    try {
      const result = await runWorkbookTransaction(() => invoke<SheetInfo[]>('add_generated_sheet'))
      sheets = result
      markDirty()
      const newId = result[result.length - 1].id
      await selectSheet(newId)
    } catch (e) {
      setError(e, 'Failed to add sheet')
    }
  })

  const handleDeleteSheet = gridChange(async (id: number) => {
    if (sheets.length <= 1) return
    const previousActiveSheetId = activeSheetId
    const previousActiveStableId = activeSheetStableId
    try {
      saveActiveSheetFeatureState()
      const deletedStableId = String(sheets.find((sheet) => sheet.id === id)?.stable_id ?? '')
      const remaining = sheets.filter((sheet) => sheet.id !== id)
      const plannedNextActive = remaining.find((sheet) => String(sheet.stable_id) === previousActiveStableId)
        ?? remaining[Math.min(id, remaining.length - 1)]
        ?? remaining[0]
      const result = await runWorkbookTransaction(async () => {
        if (previousActiveStableId === deletedStableId) {
          activeSheetStableId = plannedNextActive ? String(plannedNextActive.stable_id) : ''
          restoreSheetFeatureState(activeSheetStableId)
        }
        const next = await invoke<SheetInfo[]>('delete_sheet', { sheetId: id })
        if (deletedStableId) delete sheetFeatureStates[deletedStableId]
        return next
      })
      sheets = result
      markDirty()
      const nextActive = result.find((sheet) => String(sheet.stable_id) === previousActiveStableId)
        ?? result.find((sheet) => String(sheet.stable_id) === String(plannedNextActive?.stable_id ?? ''))
        ?? result[0]
      if (nextActive) await selectSheet(nextActive.id)
    } catch (e) {
      activeSheetId = previousActiveSheetId
      activeSheetStableId = previousActiveStableId
      restoreSheetFeatureState(previousActiveStableId)
      setError(e, 'Failed to delete sheet')
    }
  })

  function requestSheetRename(sheet: SheetInfo) {
    if (gridChangeInProgress || replacementInProgress || closeInProgress || saveInProgress) return
    if (sheetSelectionInProgress) {
      if (selectingSheetId !== sheet.id) return
    } else if (!sheetSelectionSucceeded || sheetNeedsRetry || activeSheetId !== sheet.id) return
    renamingSheetId = sheet.id
    renameValue = sheet.name
  }

  const renameSheet = gridChange(async (sheetId: number, name: string) => {
    try {
      sheets = await runWorkbookTransaction(() => invoke<SheetInfo[]>('rename_sheet', { sheetId, name }))
    } catch (e) {
      setError(e, 'Failed to rename sheet')
      return
    }
    markDirty()
    // The native rename can rewrite formulas anywhere in the workbook.
    loadedSheet = null
    await refreshSheetData()
    sheetNeedsRetry = !loadedSheet
    formulaBarValue = selectedFormulaBarValue()
  })

  function commitRename() {
    const id = renamingSheetId
    const name = renameValue.trim()
    renamingSheetId = null
    if (id !== null && name && name !== sheets.find((sheet) => sheet.id === id)?.name) void renameSheet(id, name)
  }

  function handleRenameKeydown(e: KeyboardEvent) {
    if (e.key === 'Enter' || e.key === 'Escape') {
      e.preventDefault()
      e.stopPropagation()
      if (e.key === 'Enter') commitRename()
      else renamingSheetId = null
    }
  }

  async function handleNewWorkbook(confirmDiscard: boolean = true) {
    if (!await prepareWorkbookReplacement(confirmDiscard)) return
    const previousRecoveryId = recoveryId
    try {
      const result = await invoke<SheetInfo[]>('new_workbook')
      currentFilePath = null
      resetWorkbookSessionState({ clearComments: true })
      await loadSheetList(result)
      isDirty = false
      const cleaned = await finishSuccessfulReplacement(previousRecoveryId)
      if (cleaned) setStatus('New workbook')
    } catch (e) {
      resumeRecoveryIfDirty()
      setError(e, 'Failed to create workbook')
    } finally {
      endWorkbookReplacement()
    }
  }

  async function handleOpenNative() {
    if (!await prepareWorkbookReplacement()) return
    const previousRecoveryId = recoveryId
    try {
      const path = selectedPath(await open({
        multiple: false,
        filters: [{ name: '900Sheets Workbook', extensions: ['900sheets'] }],
      }))
      if (!path) {
        resumeRecoveryIfDirty()
        return
      }
      const result = await invoke<NativeOpenResult>('import_native_file', { filePath: path })
      currentFilePath = path
      resetWorkbookSessionState({ clearComments: true })
      restoreNativeMetadata(result.metadata)
      await loadSheetList(result.sheets)
      isDirty = false
      const cleaned = await finishSuccessfulReplacement(previousRecoveryId)
      if (cleaned) setStatus(`Opened ${filename(path)}`)
    } catch (e) {
      resumeRecoveryIfDirty()
      setError(e, 'Failed to open workbook')
    } finally {
      endWorkbookReplacement()
    }
  }

  async function handleOpenXlsx() {
    if (!await prepareWorkbookReplacement()) return
    const previousRecoveryId = recoveryId
    try {
      const path = selectedPath(await open({
        multiple: false,
        filters: [{ name: 'Excel Workbook', extensions: ['xlsx'] }],
      }))
      if (!path) {
        resumeRecoveryIfDirty()
        return
      }
      const result = await invoke<NativeOpenResult>('import_xlsx_file', { filePath: path })
      currentFilePath = null
      resetWorkbookSessionState({ clearComments: true })
      restoreNativeMetadata(result.metadata)
      await loadSheetList(result.sheets)
      const cleaned = await finishSuccessfulReplacement(previousRecoveryId)
      markDirty()
      if (cleaned) setStatus(`Opened ${filename(path)} as a replacement workbook. Save as 900Sheets to keep editing.`)
    } catch (e) {
      resumeRecoveryIfDirty()
      setError(e, 'Failed to open XLSX')
    } finally {
      endWorkbookReplacement()
    }
  }

  const handleImportCsv = gridChange(async () => {
    const sheetId = activeSheetId
    const stableId = activeSheetStableId
    const generation = sessionGeneration
    try {
      await recoveryAutosave.cancelAndWait()
      const path = selectedPath(await open({
        multiple: false,
        filters: [{ name: 'CSV', extensions: ['csv', 'tsv', 'txt'] }],
      }))
      if (!path) {
        resumeRecoveryIfDirty()
        return
      }
      if (stableId !== activeSheetStableId || generation !== sessionGeneration) {
        resumeRecoveryIfDirty()
        return
      }
      const delimiter = path.toLowerCase().endsWith('.tsv') ? '\t' : ','
      const result = await runWorkbookTransaction(() => invoke<SheetInfo[]>('import_csv_file', {
        filePath: path,
        delimiter,
        sheetId,
      }))
      invalidateCut(stableId)
      await loadSheetList(result, sheetId)
      markDirty()
      setStatus(`Imported ${filename(path)}`)
    } catch (e) {
      resumeRecoveryIfDirty()
      setError(e, 'Failed to import CSV')
    }
  })

  async function handleImportJson() {
    if (!await prepareWorkbookReplacement()) return
    const previousRecoveryId = recoveryId
    try {
      const path = selectedPath(await open({
        multiple: false,
        filters: [{ name: 'JSON', extensions: ['json'] }],
      }))
      if (!path) {
        resumeRecoveryIfDirty()
        return
      }
      const result = await invoke<SheetInfo[]>('import_json_file', { filePath: path })
      currentFilePath = null
      resetWorkbookSessionState({ clearComments: true })
      await loadSheetList(result)
      const cleaned = await finishSuccessfulReplacement(previousRecoveryId)
      markDirty()
      if (cleaned) setStatus(`Opened ${filename(path)} as a replacement workbook`)
    } catch (e) {
      resumeRecoveryIfDirty()
      setError(e, 'Failed to open JSON')
    } finally {
      endWorkbookReplacement()
    }
  }

  function handleSaveNative() {
    if (replacementInProgress || gridChangeInProgress || closeInProgress) return
    if (saveInProgress) {
      setStatus('A workbook save is already in progress')
      return saveCompletion
    }
    saveCompletion = saveNativeWorkbook()
    return saveCompletion
  }

  async function saveNativeWorkbook() {
    saveInProgress = true
    const failureAtStart = latestCellEditFailure
    const savedSessionGeneration = sessionGeneration
    try {
      if (!commitActiveDrafts()) return
      await sheetSelectionTail
      await recoveryAutosave.cancelAndWait()
      let savedGeneration = await flushPendingMutations()
      if (savedSessionGeneration !== sessionGeneration) return
      if (latestCellEditFailure && latestCellEditFailure !== failureAtStart) throw latestCellEditFailure.error
      let path = currentFilePath
      if (!path) {
        path = await save({
          defaultPath: 'Workbook.900sheets',
          filters: [{ name: '900Sheets Workbook', extensions: ['900sheets'] }],
        })
        if (savedSessionGeneration !== sessionGeneration) return
        if (!path) {
          resumeRecoveryIfDirty()
          return
        }
        // A first save can wait in the file chooser while another edit settles.
        savedGeneration = await flushPendingMutations()
        if (savedSessionGeneration !== sessionGeneration) return
        if (latestCellEditFailure && latestCellEditFailure !== failureAtStart) throw latestCellEditFailure.error
      }
      const result = await invoke<NativeSaveResult>('export_native_file', {
        filePath: path,
        metadata: nativeMetadata(),
      })
      if (sessionGeneration !== savedSessionGeneration) {
        setStatus(`The previous workbook finished saving to ${filename(path)}. The replacement workbook was not changed.`)
        return
      }
      currentFilePath = path
      if (mutationGeneration !== savedGeneration) {
        isDirty = true
        recoveryAutosave.schedule()
        const warning = result.backup_warning ? ` ${result.backup_warning}` : ''
        setError(
          `The saved file is valid, but edits made while saving are still unsaved.${warning}`,
          `Saved ${filename(path)} with newer edits pending`,
        )
        return
      }
      isDirty = false
      const pendingCleanup = recoveryCleanupPending
      let cleaned = true
      if (pendingCleanup) {
        cleaned = await cleanupRecovery(
          pendingCleanup.id,
          pendingCleanup.rotateAfterCleanup,
          'Workbook saved, but earlier recovery cleanup still failed',
        )
      }
      if (cleaned) {
        const savedRecoveryId = recoveryId
        recoveryId = newRecoveryId()
        cleaned = await cleanupRecovery(
          savedRecoveryId,
          false,
          'Workbook saved, but recovery cleanup failed',
        )
      }
      if (result.backup_warning) {
        if (cleaned) {
          setError(result.backup_warning, `Saved ${filename(path)}, but durability or backup maintenance needs attention`)
        } else {
          errorMessage = `${errorMessage} Additional save warning: ${result.backup_warning}`
          statusMessage = ''
        }
      } else if (cleaned) {
        setStatus(`Saved ${filename(path)} with a rotating local backup`)
      }
    } catch (e) {
      resumeRecoveryIfDirty()
      setError(e, 'Failed to save workbook')
    } finally {
      saveInProgress = false
    }
  }

  function nativeMetadata(): Record<string, unknown> {
    saveActiveSheetFeatureState()
    return {
      sheet_states: sheetFeatureStates,
    }
  }

  function restoreNativeMetadata(metadata: Record<string, unknown>) {
    sheetFeatureStates = metadata.sheet_states && typeof metadata.sheet_states === 'object'
      ? cleanSheetStates(metadata.sheet_states) as Record<string, SheetFeatureState>
      : {}
  }

  async function approveExport(
    format: 'csv' | 'json' | 'pdf' | 'xlsx',
    sheetId: number | null = null,
    printArea: [number, number, number, number] | null = null,
  ): Promise<boolean> {
    const preflight = await invoke<ExportPreflight>('get_export_preflight', {
      format,
      sheetId,
      printArea,
    })
    if (preflight.blocked) {
      setError(preflight.message, `${preflight.format} export blocked`)
      return false
    }
    if (preflight.estimated_dense_cells >= 1_000_000) {
      return window.confirm(`${preflight.message}\n\nContinue with this export?`)
    }
    return true
  }

  const handleSaveXlsx = gridChange(async () => {
    try {
      if (!await approveExport('xlsx')) return
      const path = await save({
        defaultPath: '900Sheets.xlsx',
        filters: [{ name: 'Excel Workbook', extensions: ['xlsx'] }],
      })
      if (!path) {
        resumeRecoveryIfDirty()
        return
      }
      await invoke('export_xlsx_file', { filePath: path, metadata: nativeMetadata() })
      setStatus(`Exported ${filename(path)}`)
    } catch (e) {
      setError(e, 'Failed to save XLSX')
    }
  })

  const handleExportCsv = gridChange(async () => {
    try {
      if (!await approveExport('csv', activeSheetId)) return
      const path = await save({
        defaultPath: `${sheets.find((sheet) => sheet.id === activeSheetId)?.name ?? 'Sheet'}.csv`,
        filters: [{ name: 'CSV', extensions: ['csv'] }],
      })
      if (!path) {
        resumeRecoveryIfDirty()
        return
      }
      await invoke('export_csv_file', {
        sheetId: activeSheetId,
        delimiter: ',',
        filePath: path,
      })
      setStatus(`Exported ${filename(path)}`)
    } catch (e) {
      setError(e, 'Failed to export CSV')
    }
  })

  const handleExportJson = gridChange(async () => {
    try {
      if (!await approveExport('json')) return
      const path = await save({
        defaultPath: '900Sheets.json',
        filters: [{ name: 'JSON', extensions: ['json'] }],
      })
      if (!path) {
        resumeRecoveryIfDirty()
        return
      }
      await invoke('export_json_file', { filePath: path })
      setStatus(`Exported ${filename(path)}`)
    } catch (e) {
      setError(e, 'Failed to export JSON')
    }
  })

  const handleExportPdf = gridChange(async () => {
    try {
      const config = defaultPrintConfig()
      const printArea = config.print_area as [number, number, number, number] | null
      if (!await approveExport('pdf', activeSheetId, printArea)) return
      const path = await save({
        defaultPath: `${activeSheetName()}.pdf`,
        filters: [{ name: 'PDF', extensions: ['pdf'] }],
      })
      if (!path) {
        resumeRecoveryIfDirty()
        return
      }
      await invoke('save_pdf_to_file', {
        sheetId: activeSheetId,
        config,
        filePath: path,
      })
      setStatus(`Exported ${filename(path)}`)
    } catch (e) {
      setError(e, 'Failed to export PDF')
    }
  })

  function formatStorageSize(bytes: number): string {
    if (bytes < 1024) return `${bytes} B`
    if (bytes < 1024 * 1024) return `${(bytes / 1024).toFixed(1)} KiB`
    return `${(bytes / (1024 * 1024)).toFixed(1)} MiB`
  }

  async function refreshStorageManager() {
    try {
      const [recoveries, backups] = await Promise.all([
        invoke<RecoveryEntry[]>('list_recovery_snapshots'),
        invoke<NativeBackupEntry[]>('list_native_backups', { filePath: null }),
      ])
      recoveryEntries = recoveries
      backupEntries = backups
    } catch (error) {
      setError(error, 'Could not load recovery and backup records')
    }
  }

  async function createBackupNow() {
    if (!currentFilePath) {
      setError('Save this workbook first so the backup has a source document.', 'Back Up Now unavailable')
      return
    }
    try {
      const result = await invoke<NativeBackupWriteResult>('create_native_backup', {
        filePath: currentFilePath,
      })
      await refreshStorageManager()
      if (result.rotation_warning) {
        setError(result.rotation_warning, 'Backup created, but rotation needs attention')
      } else {
        setStatus(`Backed up the last saved copy of ${filename(currentFilePath)}`)
      }
    } catch (error) {
      setError(error, 'Back Up Now failed')
    }
  }

  async function inspectRecovery(entry: RecoveryEntry) {
    try {
      storageInspection = await invoke<RecoveryInspection>('inspect_recovery_snapshot', {
        recoveryId: entry.id,
      })
      storageInspectionKind = 'recovery'
    } catch (error) {
      setError(error, 'Recovery inspection failed')
    }
  }

  async function inspectBackup(entry: NativeBackupEntry) {
    try {
      storageInspection = await invoke<NativeBackupInspection>('inspect_native_backup', {
        backupId: entry.id,
      })
      storageInspectionKind = 'backup'
    } catch (error) {
      setError(error, 'Backup inspection failed')
    }
  }

  async function deleteManagedRecovery(entry: RecoveryEntry) {
    if (!window.confirm('Delete this crash recovery snapshot? This cannot be undone.')) return
    try {
      await invoke('delete_recovery_snapshot', { recoveryId: entry.id })
      if (storageInspectionKind === 'recovery' && storageInspection?.entry.id === entry.id) {
        storageInspection = null
        storageInspectionKind = null
      }
      await refreshStorageManager()
      setStatus('Recovery snapshot deleted')
    } catch (error) {
      setError(error, 'Recovery deletion failed')
    }
  }

  async function deleteManagedBackup(entry: NativeBackupEntry) {
    if (!window.confirm('Delete this saved-workbook backup? This cannot be undone.')) return
    try {
      await invoke('delete_native_backup', { backupId: entry.id })
      if (storageInspectionKind === 'backup' && storageInspection?.entry.id === entry.id) {
        storageInspection = null
        storageInspectionKind = null
      }
      await refreshStorageManager()
      setStatus('Native backup deleted')
    } catch (error) {
      setError(error, 'Backup deletion failed')
    }
  }

  async function restoreManagedRecovery(entry: RecoveryEntry) {
    if (!await prepareWorkbookReplacement()) return
    try {
      const result = await invoke<NativeOpenResult>('restore_recovery_snapshot', {
        recoveryId: entry.id,
      })
      currentFilePath = null
      resetWorkbookSessionState({ clearComments: true })
      restoreNativeMetadata(result.metadata)
      await loadSheetList(result.sheets)
      recoveryId = entry.id
      canUndo = false
      canRedo = false
      markDirty()
      closePanel()
      setStatus('Restored crash recovery. Save the workbook to keep it.')
    } catch (error) {
      resumeRecoveryIfDirty()
      setError(error, 'Recovery restore failed')
    } finally {
      endWorkbookReplacement()
    }
  }

  async function restoreManagedBackup(entry: NativeBackupEntry) {
    if (!await prepareWorkbookReplacement()) return
    const previousRecoveryId = recoveryId
    try {
      const result = await invoke<NativeOpenResult>('restore_native_backup', {
        backupId: entry.id,
      })
      currentFilePath = null
      resetWorkbookSessionState({ clearComments: true })
      restoreNativeMetadata(result.metadata)
      await loadSheetList(result.sheets)
      const cleaned = await finishSuccessfulReplacement(previousRecoveryId)
      canUndo = false
      canRedo = false
      markDirty()
      closePanel()
      if (cleaned) setStatus(`Restored backup of ${entry.document_name}. Save as a workbook to keep it.`)
    } catch (error) {
      resumeRecoveryIfDirty()
      setError(error, 'Backup restore failed')
    } finally {
      endWorkbookReplacement()
    }
  }

  function updateAutosaveDelay(value: string) {
    const delay = Number(value)
    if (!Number.isFinite(delay) || delay < 250) return
    autosaveDelay = delay
    recoveryAutosave.setDelay(delay)
    try {
      localStorage.setItem('900sheets.autosave-delay', String(delay))
    } catch (error) {
      console.warn('Unable to persist autosave preference', error)
    }
    setStatus(`Crash recovery delay set to ${(delay / 1000).toFixed(delay < 1000 ? 2 : 0)} seconds`)
  }

  function finishFirstRun() {
    try {
      completeFirstRun(localStorage)
    } catch (error) {
      console.warn('Unable to persist first-run completion', error)
    }
    showFirstRun = false
    focusGrid()
  }

  async function chooseFirstRunTemplate(templateId: string) {
    if (await applyTemplate(templateId)) finishFirstRun()
  }

  // The dialog owns its query and results. Only the workbook can settle drafts,
  // verify the active sheet and authorize a write against a current preview.
  async function readForFind<T>(command: string, args: Record<string, unknown>) {
    if (!commitActiveDrafts()) throw new Error(toolbarError || 'Finish the pending edit first.')
    const sheet = currentSheetContext()
    await flushPendingMutations()
    const generation = mutationGeneration
    const ready = () => activePanel === 'find' && !gridChangeInProgress && !sheetControlsPaused
      && isCurrentSheet(sheet) && loadedSheet && isCurrentSheet(loadedSheet) && generation === mutationGeneration
    if (!ready()) throw new Error('The sheet changed. Reopen Find and Replace.')
    const value = await invoke<T>(command, {
      sheetId: sheet.sheetId, sheetStableId: sheet.stableId, hiddenRows: hiddenRowIndexes, ...args,
      ...(command === 'preview_replace_in_sheet' ? { metadata: nativeMetadata() } : {}),
    })
    if (!ready()) throw new Error('The sheet changed. Search again.')
    return { value, generation }
  }

  async function applyReplacement({ generation, ...args }: ReplaceRequest): Promise<string> {
    const sheet = currentSheetContext()
    let message = ''
    const apply = gridChange(async () => {
      if (activePanel !== 'find' || sheetControlsPaused || !isCurrentSheet(sheet)
        || !loadedSheet || !isCurrentSheet(loadedSheet) || generation !== mutationGeneration) {
        setError('The sheet changed. Search or preview again.', 'Replace stopped')
        return
      }
      try {
        const count = await runWorkbookTransaction(() => invoke<number>('replace_in_sheet_cmd', {
          sheetId: sheet.sheetId, sheetStableId: sheet.stableId, ...args,
        }))
        message = args.target
          ? (count ? `Replaced one occurrence in ${cellKey(args.target.row, args.target.col)}` : 'No change')
          : `Updated ${count} cell${count === 1 ? '' : 's'} (all occurrences)`
        if (!count) return setStatus(message)
        await refreshAfterBulkChange(sheet, 'Replacement completed', message)
        if (sheetNeedsRetry) activePanel = null
      } catch (error) {
        setError(error, 'Replace failed')
      }
    })
    await apply()
    if (!message) throw new Error(toolbarError || statusMessage || 'Finish the pending edit first.')
    return message
  }

  function jumpToResult(result: { row: number; col: number }) {
    if (hiddenRows[result.row]) {
      setStatus(`${cellKey(result.row, result.col)} is hidden by the active filter. Use Clear Filter to reveal it.`)
      return
    }
    selectCell(result.row, result.col)
  }

  async function restoreChartPreview() {
    const generation = ++chartPreviewGeneration
    const session = sessionGeneration
    const sheet = activeSheetStableId
    const selection = sheetSelectionGeneration
    const definition = chartDefinition
    chartSvg = ''
    if (!isSafeChartDefinition(definition)) return
    try {
      const result = await invoke<ChartResult>('create_chart', { sheetId: activeSheetId, config: definition.config })
      if (generation === chartPreviewGeneration && session === sessionGeneration && sheet === activeSheetStableId && selection === sheetSelectionGeneration && activePanel === 'chart') chartSvg = result.svg
    } catch {
      // Keep the regeneration message if the source data no longer supports a chart.
    }
  }

  async function runChart() {
    const r = normalizeRange(currentRange)
    if (!allowDenseRange(r, 'Create chart')) return
    const xCol = Number(chartXColumn)
    const yCol = Number(chartYColumn)
    if (xCol === yCol || r.startRow === r.endRow) {
      setError('Choose different label and value columns from a range with headers and data rows', 'Chart unavailable')
      return
    }
    if (!Number.isInteger(xCol) || !Number.isInteger(yCol) || xCol < r.startCol || xCol > r.endCol || yCol < r.startCol || yCol > r.endCol) {
      setError('Choose chart columns inside the selected range', 'Chart unavailable')
      return
    }
    const yLabel = chartColumns.find((col) => col.col === yCol)?.name ?? colLabel(yCol)
    const xLabel = chartColumns.find((col) => col.col === xCol)?.name ?? colLabel(xCol)
    const session = sessionGeneration
    const sheet = activeSheetStableId
    const selection = sheetSelectionGeneration
    const generation = ++chartPreviewGeneration
    const config = {
      title: chartTitle || 'Chart',
      chart_type: chartType,
      series: [{ name: chartSeriesName || yLabel, x_column: xCol, y_column: yCol, color: null }],
      header_row: r.startRow,
      data_start_row: r.startRow + 1,
      data_end_row: r.endRow,
      x_axis_label: xLabel,
      y_axis_label: yLabel,
      legend_position: chartLegendPosition,
    }
    const definition = { range: r, config }
    if (!isSafeChartDefinition(definition)) {
      setError('Chart settings are invalid or too long', 'Chart unavailable')
      return
    }
    const isCurrentChartRequest = () => generation === chartPreviewGeneration
      && session === sessionGeneration && sheet === activeSheetStableId && selection === sheetSelectionGeneration
    try {
      const result = await invoke<ChartResult>('create_chart', { sheetId: activeSheetId, config })
      if (!isCurrentChartRequest()) return
      const changed = await runWorkbookTransaction(async () => {
        if (!isCurrentChartRequest()) return false
        savedChartTitle = config.title
        savedChartType = config.chart_type
        savedChartSeriesName = config.series[0].name
        savedChartXColumn = String(xCol)
        savedChartYColumn = String(yCol)
        savedChartLegendPosition = config.legend_position
        chartSvg = result.svg
        chartPreviewExists = true
        chartDefinition = definition
        return true
      })
      if (changed) {
        markDirty()
        setStatus(`Created ${config.chart_type.toLowerCase()} chart from ${rangeLabel(r)}`)
      }
    } catch (e) {
      setError(e, 'Chart failed')
    }
  }

  async function loadPivotColumns() {
    const r = normalizeRange(currentRange)
    try {
      pivotColumns = await invoke<ColumnInfo[]>('get_pivot_columns', {
        sheetId: activeSheetId,
        headerRow: r.startRow,
        startCol: r.startCol,
        endCol: r.endCol,
      })
      pivotRowColumn = String(pivotColumns[0]?.col ?? r.startCol)
      pivotValueColumn = String(pivotColumns[pivotColumns.length - 1]?.col ?? r.endCol)
      pivotColumnColumn = ''
      pivotFilterColumn = ''
      pivotFilterValue = ''
    } catch {
      pivotColumns = []
      pivotRowColumn = String(r.startCol)
      pivotValueColumn = String(r.endCol)
    }
  }

  async function loadChartColumns() {
    const r = normalizeRange(currentRange)
    try {
      chartColumns = await invoke<ColumnInfo[]>('get_pivot_columns', {
        sheetId: activeSheetId,
        headerRow: r.startRow,
        startCol: r.startCol,
        endCol: r.endCol,
      })
      chartXColumn = String(chartColumns[0]?.col ?? r.startCol)
      chartYColumn = String(chartColumns[1]?.col ?? Math.min(r.startCol + 1, r.endCol))
      chartSeriesName = chartColumns.find((col) => String(col.col) === chartYColumn)?.name ?? 'Series 1'
    } catch {
      chartColumns = []
      chartXColumn = String(r.startCol)
      chartYColumn = String(Math.min(r.startCol + 1, r.endCol))
    }
  }

  const runPivotSheet = gridChange(async () => {
    const r = normalizeRange(currentRange)
    if (!allowDenseRange(r, 'Create pivot table')) return
    if (r.startRow === r.endRow || r.startCol === r.endCol) {
      setError('Select a table with headers, row labels, and at least one value column', 'Pivot unavailable')
      return
    }
    const rowCol = Number(pivotRowColumn)
    const valueCol = Number(pivotValueColumn)
    const columnCol = pivotColumnColumn ? Number(pivotColumnColumn) : null
    const filterCol = pivotFilterColumn ? Number(pivotFilterColumn) : null
    if (!Number.isInteger(rowCol) || !Number.isInteger(valueCol)) {
      setError('Choose row and value fields before creating a pivot', 'Pivot unavailable')
      return
    }
    try {
      const result = await runWorkbookTransaction(() => invoke<SheetInfo[]>('create_pivot_sheet', {
        sheetId: activeSheetId,
        config: {
          source_sheet: activeSheetId,
          data_range: [r.startRow, r.startCol, r.endRow, r.endCol],
          header_row: r.startRow,
          row_fields: [{ column: rowCol, label: pivotColumns.find((c) => c.col === rowCol)?.name ?? colLabel(rowCol) }],
          column_fields: columnCol == null ? [] : [{ column: columnCol, label: pivotColumns.find((c) => c.col === columnCol)?.name ?? colLabel(columnCol) }],
          value_fields: [{
            column: valueCol,
            label: pivotColumns.find((c) => c.col === valueCol)?.name ?? colLabel(valueCol),
            aggregation: pivotAggregation,
          }],
          filter_field: filterCol == null ? null : { column: filterCol, label: pivotColumns.find((c) => c.col === filterCol)?.name ?? colLabel(filterCol) },
          filter_values: pivotFilterValue.trim() ? pivotFilterValue.split(',').map((value) => value.trim()).filter(Boolean) : [],
        },
      }))
      await loadSheetList(result, result[result.length - 1]?.id ?? activeSheetId)
      markDirty()
      setStatus(`Created pivot sheet from ${rangeLabel(r)}`)
      closePanel()
    } catch (e) {
      setError(e, 'Pivot failed')
    }
  })

  function filterMatches(row: number, col: number, needle: string, threshold: number | null): boolean {
    const key = cellKey(row, col)
    if (threshold !== null) {
      const evaluated = cellNumericValues[key]
      const numeric = evaluated?.source === getCellValue(row, col) ? evaluated.value : null
      return numeric !== null && (filterCondition === 'GreaterThan' ? numeric > threshold : numeric < threshold)
    }

    const text = (cellDisplays[key] ?? getCellValue(row, col)).trim()
    switch (filterCondition) {
      case 'Equals': return text.localeCompare(needle, undefined, { sensitivity: 'accent' }) === 0
      case 'NotEquals': return text.localeCompare(needle, undefined, { sensitivity: 'accent' }) !== 0
      case 'Contains': return text.toLowerCase().includes(needle.toLowerCase())
      case 'StartsWith': return text.toLowerCase().startsWith(needle.toLowerCase())
      case 'EndsWith': return text.toLowerCase().endsWith(needle.toLowerCase())
      case 'Empty': return text === ''
      case 'NotEmpty': return text !== ''
      default: return false
    }
  }

  const changeFilter = gridChange(async (clear: boolean, sheet: SheetContext, fromDialog: boolean) => {
    const r = currentRange
    if (!isCurrentSheet(sheet) || sheetControlsPaused || !loadedSheet || !isCurrentSheet(loadedSheet) ||
        (fromDialog && (activePanel !== 'filter' || filterGridGeneration + 1 !== gridGeneration ||
          !filterSheet || !isCurrentSheet(filterSheet) || rangeLabel(r) !== rangeLabel(filterRange)))) {
      const message = 'The sheet or selection changed. Reopen Filter and try again.'
      if (fromDialog) filterDialogError = message
      else setError(message, 'Clear filter failed')
      return
    }
    if (clear) {
      if ((activeFilterLabel || hiddenRowIndexes.length) && !await applyMetadataChange(() => {
        hiddenRows = {}
        activeFilterLabel = ''
      }, 'Clear filter failed')) {
        filterDialogError = errorMessage
        return
      }
      filterSummary = ''
      formulaBarValue = getCellValue(selectedRow, selectedCol)
      setStatus('Filter cleared')
      return
    }
    const rows = r.endRow - r.startRow + 1
    if (rows > MAX_DENSE_SELECTION_CELLS) {
      filterDialogError = `Select at most ${MAX_DENSE_SELECTION_CELLS.toLocaleString()} rows to filter.`
      return
    }
    const col = filterColumns.length ? Number(filterColumn) : colIndexFromLabel(filterColumnLetter)
    if (col === null || !Number.isInteger(col) || col < r.startCol || col > r.endCol) {
      filterDialogError = 'Choose a filter column inside the selected range.'
      return
    }
    const needle = filterValue.trim()
    const threshold = numericFilter ? Number(needle) : null
    if (threshold !== null && (!/^[+-]?(?:\d+(?:\.\d*)?|\.\d+)(?:[eE][+-]?\d+)?$/.test(needle) || !Number.isFinite(threshold))) {
      filterDialogError = 'Enter a finite number for the filter value.'
      return
    }
    const nextHidden: Record<number, boolean> = {}
    const firstDataRow = r.startRow + (filterHasHeader ? 1 : 0)
    const total = r.endRow - firstDataRow + 1
    let matches = 0
    for (let row = firstDataRow; row <= r.endRow; row++) {
      if (filterMatches(row, col, needle, threshold)) matches++
      else nextHidden[row] = true
    }
    const label = `${colLabel(col)} · ${filterConditions[filterCondition]}${filterNeedsValue ? ` "${needle}"` : ''}`
    const changed = await applyMetadataChange(() => {
      hiddenRows = nextHidden
      activeFilterLabel = label
    }, 'Filter failed')
    if (!changed) {
      filterDialogError = errorMessage
      return
    }
    // Keep the original rectangle for reapplying the filter, even with no matches.
    if (hiddenRows[selectedRow]) {
      closeCommentPanelForContextChange()
      const firstVisible = visibleRowAt(r.startRow - countIndexesBefore(hiddenRowIndexes, r.startRow), hiddenRowIndexes, ROWS)
      if (firstVisible !== null && firstVisible <= r.endRow) selectedRow = firstVisible
    }
    formulaBarValue = selectedFormulaBarValue()
    filterSummary = `${matches.toLocaleString()} of ${total.toLocaleString()} data ${total === 1 ? 'row' : 'rows'} matched`
    setStatus(`Filter applied to ${rangeLabel(r)}. ${filterSummary}.`)
  })

  async function submitFilter(clear: boolean) {
    if (gridChangeInProgress) return
    const fromDialog = activePanel === 'filter'
    if (!clear && !fromDialog) return
    filterDialogError = ''
    await changeFilter(clear, currentSheetContext(), fromDialog)
    if (!fromDialog || activePanel !== 'filter') return
    // A failed pending edit advances the grid before the filter callback runs.
    if (filterGridGeneration + 1 === gridGeneration) filterGridGeneration = gridGeneration
    if (!filterDialogError && toolbarError) filterDialogError = toolbarError
    await tick()
    panelEl?.querySelector<HTMLElement>(clear ? '.secondary-btn' : '.primary-btn')?.focus()
  }

  function duplicateKeyColumns(): number[] | null {
    if (duplicateCompare === 'all') return []
    const labels = duplicateCompare === 'custom' ? duplicateLetters.split(',') : [duplicateCompare]
    const columns = new Set<number>()
    for (const label of labels) {
      const col = colIndexFromLabel(label)
      if (col === null || col < duplicateRange.startCol || col > duplicateRange.endCol || columns.has(col)) return null
      columns.add(col)
    }
    return [...columns]
  }

  function resetDuplicatePreview() {
    duplicateOptions++
    duplicatePreview = null
    duplicateError = ''
  }

  const checkOrRemoveDuplicates = gridChange(async (apply: boolean) => {
    const sheet = duplicateSheet
    const r = duplicateRange
    const keys = duplicateKeys
    if (activePanel !== 'duplicates' || sheetControlsPaused || !sheet || !isCurrentSheet(sheet) ||
        !loadedSheet || !isCurrentSheet(loadedSheet) || duplicateGridGeneration + 1 !== gridGeneration ||
        rangeLabel(currentRange) !== rangeLabel(r)) {
      duplicateError = 'The sheet or selection changed. Reopen Remove Duplicates and try again.'
      return
    }
    if (duplicateWarning || !keys) return
    const args = {
      sheetId: sheet.sheetId,
      sheetStableId: sheet.stableId,
      range: {
        start_row: r.startRow + (duplicateHeaders ? 1 : 0), end_row: r.endRow,
        start_col: r.startCol, end_col: r.endCol, key_columns: keys,
      },
    }
    let count: number
    try {
      if (!apply) {
        const options = duplicateOptions
        const generation = mutationGeneration
        count = await invoke<number>('preview_duplicates', args)
        if (options !== duplicateOptions || generation !== mutationGeneration) {
          duplicateError = 'The data or comparison changed. Preview the range again.'
          return
        }
        duplicatePreview = { count, generation, options }
        return
      }
      if (!duplicatePreview?.count || duplicatePreview.generation !== mutationGeneration || duplicatePreview.options !== duplicateOptions) {
        duplicateError = 'The data changed. Preview the range again.'
        return
      }
      const expectedCount = duplicatePreview.count
      count = await runWorkbookTransaction(() => invoke<number>('remove_duplicates', { ...args, expectedCount }))
    } catch (error) {
      duplicateError = describeError(error)
      return
    }
    activePanel = null
    if (count > 0) {
      await refreshAfterBulkChange(sheet, 'Duplicates removed', `Removed ${count} duplicate row${count === 1 ? '' : 's'} from ${rangeLabel(r)}`)
    } else {
      setStatus('No duplicate rows found')
    }
  })

  async function submitDuplicates(apply: boolean) {
    if (gridChangeInProgress) return
    duplicateError = ''
    if (!apply) duplicatePreview = null
    await checkOrRemoveDuplicates(apply)
    if (activePanel === 'duplicates') {
      // A failed flush also advances gridGeneration. Require a fresh preview on retry.
      if (duplicateGridGeneration + 1 === gridGeneration) duplicateGridGeneration = gridGeneration
      if (apply || !duplicatePreview) {
        duplicatePreview = null
        if (!duplicateError) duplicateError = toolbarError || 'Finish the pending edit before previewing.'
      }
      await tick()
      panelEl?.querySelector<HTMLElement>(duplicatePreview?.count ? '.primary-btn' : '.preview-btn')?.focus()
    } else if (!activePanel && !sheetNeedsRetry) {
      focusGrid()
    }
  }

  function nextNamedRangeName(): string {
    let index = namedRanges.length + 1
    let name = `Range_${index}`
    while (namedRanges.some((range) => range.name.toLowerCase() === name.toLowerCase())) {
      index += 1
      name = `Range_${index}`
    }
    return name
  }

  async function addNamedRange() {
    const name = namedRangeName.trim()
    if (!/^[A-Za-z_][A-Za-z0-9_]*$/.test(name)) {
      setError('Use letters, numbers, and underscores; start with a letter or underscore', 'Named range failed')
      return
    }
    if (parseCellAddress(name)) {
      setError('Named ranges cannot look like cell addresses', 'Named range failed')
      return
    }
    if (namedRanges.some((range) => range.name.toLowerCase() === name.toLowerCase())) {
      setError('A named range with that name already exists', 'Named range failed')
      return
    }
    const changed = await applyMetadataChange(() => {
      namedRanges = [...namedRanges, { id: `named-${Date.now()}`, name, range: normalizeRange(currentRange) }]
    }, 'Named range failed')
    if (changed) {
      namedRangeName = nextNamedRangeName()
      setStatus(`Named ${rangeLabel(currentRange)} as ${name}`)
    }
  }

  async function removeNamedRange(id: string) {
    const removed = namedRanges.find((range) => range.id === id)
    const changed = await applyMetadataChange(() => {
      namedRanges = namedRanges.filter((range) => range.id !== id)
    }, 'Named range removal failed')
    if (changed && removed) setStatus(`Removed named range ${removed.name}`)
  }

  function selectNamedRange(range: NamedRange) {
    selectRange(range.range)
  }

  function selectRange(range: CellRange) {
    const r = normalizeRange(range)
    if (hiddenRows[r.startRow]) {
      setStatus(`Row ${r.startRow + 1} is hidden by the active filter`)
      return
    }
    selectedRow = r.startRow
    selectedCol = r.startCol
    selectionStart = { row: r.startRow, col: r.startCol }
    selectionEnd = { row: r.endRow, col: r.endCol }
    formulaBarValue = getCellValue(r.startRow, r.startCol)
    formulaBarDraftDirty = false
    goToValue = rangeLabel(r)
    revealCell(r.startRow, r.startCol)
    focusGrid()
  }

  function goToAddress() {
    const range = parseA1Range(goToValue)
    if (!range) {
      setError(`${translate(locale, 'goToHint')}.`, 'Go To failed')
      goToInputEl?.focus()
      goToInputEl?.select()
      return
    }
    if (hiddenRows[range.startRow]) {
      setError(`Row ${range.startRow + 1} is hidden by the active filter. Clear the filter or choose a visible row.`, 'Go To failed')
      goToInputEl?.focus()
      goToInputEl?.select()
      return
    }
    errorMessage = ''
    selectRange(range)
    setStatus(`${translate(locale, 'activeCell')}: ${rangeLabel(range)}`)
  }

  function handleGoToKeydown(event: KeyboardEvent) {
    event.stopPropagation()
    if (event.key === 'Enter') {
      event.preventDefault()
      goToAddress()
    } else if (event.key === 'Escape') {
      event.preventDefault()
      goToValue = rangeLabel(currentRange)
      focusGrid()
    }
  }

  function insertNamedRangeReference(range: NamedRange) {
    const ref = rangeLabel(range.range)
    if (!editingCell) {
      startEdit(selectedRow, selectedCol)
      editValue = editValue || '='
    }
    editValue = editValue.endsWith('=') || editValue.endsWith('(') ? `${editValue}${ref}` : `${editValue}${ref}`
  }

  const insertRowAbove = gridChange(async () => {
    const rowIndex = selectedRow
    const sheetId = activeSheetId
    try {
      assertStructuralMetadataSupported()
      await runWorkbookTransaction(async () => {
        assertStructuralMetadataSupported()
        await invoke('edit_sheet_structure', { sheetId, operation: 'insert_row', index: rowIndex })
      })
      invalidateCut(activeSheetStableId)
      closeCommentPanelForContextChange()
      await refreshSheetData()
      markDirty()
      setStatus(`Inserted row above ${rowIndex + 1}`)
    } catch (e) {
      setError(e, 'Insert row failed')
    }
    selectCell(rowIndex, selectedCol)
  })

  const deleteSelectedRow = gridChange(async () => {
    const rowIndex = selectedRow
    const sheetId = activeSheetId
    try {
      assertStructuralMetadataSupported()
      await runWorkbookTransaction(async () => {
        assertStructuralMetadataSupported()
        await invoke('edit_sheet_structure', { sheetId, operation: 'delete_row', index: rowIndex })
      })
      invalidateCut(activeSheetStableId)
      closeCommentPanelForContextChange()
      await refreshSheetData()
      markDirty()
      setStatus(`Deleted row ${rowIndex + 1}`)
    } catch (e) {
      setError(e, 'Delete row failed')
    }
    selectCell(Math.min(rowIndex, ROWS - 1), selectedCol)
  })

  const insertColumnLeft = gridChange(async () => {
    const colIndex = selectedCol
    const sheetId = activeSheetId
    try {
      assertStructuralMetadataSupported()
      await runWorkbookTransaction(async () => {
        assertStructuralMetadataSupported()
        await invoke('edit_sheet_structure', { sheetId, operation: 'insert_column', index: colIndex })
      })
      invalidateCut(activeSheetStableId)
      closeCommentPanelForContextChange()
      await refreshSheetData()
      markDirty()
      setStatus(`Inserted column before ${colLabel(colIndex)}`)
    } catch (e) {
      setError(e, 'Insert column failed')
    }
    selectCell(selectedRow, colIndex)
  })

  const deleteSelectedColumn = gridChange(async () => {
    const colIndex = selectedCol
    const sheetId = activeSheetId
    try {
      assertStructuralMetadataSupported()
      await runWorkbookTransaction(async () => {
        assertStructuralMetadataSupported()
        await invoke('edit_sheet_structure', { sheetId, operation: 'delete_column', index: colIndex })
      })
      invalidateCut(activeSheetStableId)
      closeCommentPanelForContextChange()
      await refreshSheetData()
      markDirty()
      setStatus(`Deleted column ${colLabel(colIndex)}`)
    } catch (e) {
      setError(e, 'Delete column failed')
    }
    selectCell(selectedRow, Math.min(colIndex, COLS - 1))
  })

  async function freezePanesAtSelection() {
    const scale = zoomPercent / 100
    const viewportHeight = gridContainerEl?.clientHeight ?? gridViewportHeight
    const viewportWidth = gridContainerEl?.clientWidth ?? gridViewportWidth
    const viewportRowLimit = Math.max(0, Math.floor((viewportHeight - HEADER_HEIGHT * scale) / (ROW_HEIGHT * scale)) - 2)
    const viewportColLimit = Math.max(0, Math.floor((viewportWidth - ROW_HEADER_WIDTH * scale) / (COL_WIDTH * scale)) - 2)
    const rowLimit = Math.min(MAX_FROZEN_ROWS, viewportRowLimit)
    const colLimit = Math.min(MAX_FROZEN_COLUMNS, viewportColLimit)
    if (selectedRow > rowLimit) {
      setError(`Freeze panes can keep at most ${rowLimit} rows frozen in the current viewport. Choose an earlier row or enlarge the window.`, 'Freeze panes failed')
      return
    }
    if (selectedCol > colLimit) {
      setError(`Freeze panes can keep at most ${colLimit} columns frozen in the current viewport. Choose an earlier column or enlarge the window.`, 'Freeze panes failed')
      return
    }
    const changed = await applyMetadataChange(() => {
      frozenRowCount = selectedRow
      frozenColCount = selectedCol
      if (selectedRow === 0 && selectedCol === 0) frozenRowCount = 1
    }, 'Freeze panes failed')
    if (changed) setStatus(`Frozen ${frozenRowCount} row${frozenRowCount === 1 ? '' : 's'} and ${frozenColCount} column${frozenColCount === 1 ? '' : 's'}`)
  }

  async function unfreezePanes() {
    const changed = await applyMetadataChange(() => {
      frozenRowCount = 0
      frozenColCount = 0
    }, 'Unfreeze panes failed')
    if (changed) setStatus('Panes unfrozen')
  }

  function templateOverlapsFilter(rowCount: number) {
    return hasHiddenRows(currentRange.startRow, currentRange.startRow + rowCount - 1)
  }

  async function applyTemplate(key: string): Promise<boolean> {
    const template = STARTER_TEMPLATES.find((candidate) => candidate.id === key)
    if (!template) return false
    if (templateOverlapsFilter(template.rows.length)) {
      setStatus('The template would overwrite hidden rows. Choose a visible range or use Clear Filter.')
      return false
    }
    const start = normalizeRange(currentRange)
    try {
      const changes = templateCellChanges(key, start.startRow, start.startCol)
      if (!await applyCellValueChanges(changes, 'Template insert failed', `Inserted ${template.title} template`)) return false
      selectionStart = { row: start.startRow, col: start.startCol }
      selectionEnd = {
        row: start.startRow + template.rows.length - 1,
        col: start.startCol + Math.max(...template.rows.map((row) => row.length)) - 1,
      }
      return true
    } catch (error) {
      setError(error, 'Template insert failed')
      return false
    }
  }

  function buildValidation(): ValidationDefinition {
    return {
      validation_type: validationType,
      operator: validationOperator,
      formula1: validationType === 'List' ? null : validationFormula1,
      formula2: validationType === 'List' || validationOperator !== 'Between' && validationOperator !== 'NotBetween' ? null : validationFormula2,
      source: validationType === 'List' ? validationSource : null,
      allow_blank: true,
      show_dropdown: validationType === 'List',
      error_style: 'Stop',
      error_title: 'Invalid value',
      error_message: 'The selected value does not match the validation rule.',
      prompt_title: null,
      prompt_message: null,
    }
  }

  function validationLabel(rule: StoredValidationRule): string {
    if (rule.validation.validation_type === 'List') {
      return `${rule.label}: list values in ${rangeLabel(rule.range)}`
    }
    return `${rule.label}: ${rule.validation.validation_type} ${rule.validation.operator} ${rule.validation.formula1 ?? ''}${rule.validation.formula2 ? ` and ${rule.validation.formula2}` : ''} in ${rangeLabel(rule.range)}`
  }

  function checkValidationValue(validation: ValidationDefinition, value: string): string | null {
    if (value.startsWith('=')) return null
    if (!value.trim()) return validation.allow_blank ? null : 'Value is required'
    if (validation.validation_type === 'List') {
      if ((validation.source ?? '').startsWith('=')) return null
      const allowed = (validation.source ?? '').split(',').map((entry) => entry.trim()).filter(Boolean)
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

    return passes ? null : `Value does not satisfy ${validation.validation_type} ${validation.operator}`
  }

  function validationMessageForValue(row: number, col: number, value: string): string | null {
    for (const rule of validationRules) {
      if (!cellInRange(rule.range, row, col)) continue
      const error = checkValidationValue(rule.validation, value)
      if (error) return `${cellKey(row, col)} violates ${rule.label}: ${error}`
    }
    return null
  }

  async function runValidation() {
    const r = normalizeRange(currentRange)
    if (!allowDenseRange(r, 'Validate range')) return
    try {
      validationResults = await invoke<ValidationErrorData[]>('validate_range_cmd', {
        sheetId: activeSheetId,
        rule: {
          range: [r.startRow, r.startCol, r.endRow, r.endCol],
          validation: buildValidation(),
        },
      })
      setStatus(validationResults.length === 0 ? `Validation passed for ${rangeLabel(r)}` : `${validationResults.length} validation issue${validationResults.length === 1 ? '' : 's'} found`)
    } catch (e) {
      setError(e, 'Validation failed')
    }
  }

  async function saveValidationRule() {
    const label = validationRuleName.trim() || `Validation ${validationRules.length + 1}`
    const r = normalizeRange(currentRange)
    if (!allowDenseRange(r, 'Save validation rule')) return
    const rule: StoredValidationRule = {
      id: `validation-${Date.now()}`,
      label,
      range: r,
      validation: buildValidation(),
    }
    const changed = await applyMetadataChange(() => {
      validationRules = [...validationRules, rule]
    }, 'Validation rule save failed')
    if (!changed) return
    await runValidation()
    setStatus(`Saved validation rule for ${rangeLabel(r)}`)
  }

  async function removeValidationRule(id: string) {
    const removed = validationRules.find((rule) => rule.id === id)
    const changed = await applyMetadataChange(() => {
      validationRules = validationRules.filter((rule) => rule.id !== id)
    }, 'Validation rule removal failed')
    if (changed && removed) setStatus(`Removed ${removed.label}`)
  }

  function buildConditionalRule(): ConditionalRuleDefinition {
    const r = normalizeRange(currentRange)
    return {
      id: `rule-${Date.now()}`,
      condition_type: conditionalType,
      range: [r.startRow, r.startCol, r.endRow, r.endCol],
      operator: conditionalType === 'CellValue' ? conditionalOperator : null,
      value1: conditionalType === 'Blanks' || conditionalType === 'NoBlanks' || conditionalType === 'Duplicate' ? null : conditionalValue1,
      value2: conditionalOperator === 'Between' || conditionalOperator === 'NotBetween' ? conditionalValue2 : null,
      format: { bg_color: conditionalFill, bold: true },
      color_scale_stops: [],
      bar_color: null,
      show_bar_value: true,
      icon_set_type: null,
      is_top: true,
      rank: 10,
      is_above_average: true,
      std_dev: 0,
      priority: 0,
      stop_if_true: false,
    }
  }

  function compareConditionalNumber(value: number, rule: ConditionalRuleDefinition): boolean {
    const first = rule.value1 == null || rule.value1 === '' ? null : Number(rule.value1)
    const second = rule.value2 == null || rule.value2 === '' ? null : Number(rule.value2)
    if (!Number.isFinite(value)) return false
    switch (rule.operator) {
      case 'Between': return (first == null || value >= first) && (second == null || value <= second)
      case 'NotBetween': return !((first == null || value >= first) && (second == null || value <= second))
      case 'Equal': return first == null || value === first
      case 'NotEqual': return first == null || value !== first
      case 'GreaterThan': return first == null || value > first
      case 'LessThan': return first == null || value < first
      case 'GreaterThanOrEqual': return first == null || value >= first
      case 'LessThanOrEqual': return first == null || value <= first
      default: return true
    }
  }

  function conditionalApplies(rule: ConditionalRuleDefinition, row: number, col: number): boolean {
    const range = tupleToRange(rule.range)
    if (!cellInRange(range, row, col)) return false
    const raw = getCellValue(row, col)
    const text = raw.trim()
    switch (rule.condition_type) {
      case 'CellValue':
        return compareConditionalNumber(cellNumericValue(cellKey(row, col)), rule)
      case 'TextContains':
        return text.toLowerCase().includes((rule.value1 ?? '').toLowerCase())
      case 'TextNotContains':
        return !text.toLowerCase().includes((rule.value1 ?? '').toLowerCase())
      case 'TextBeginsWith':
        return text.toLowerCase().startsWith((rule.value1 ?? '').toLowerCase())
      case 'TextEndsWith':
        return text.toLowerCase().endsWith((rule.value1 ?? '').toLowerCase())
      case 'Blanks':
        return text === ''
      case 'NoBlanks':
        return text !== ''
      case 'Duplicate': {
        if (!text) return false
        return (duplicateValueCounts[rule.id]?.get(text.toLowerCase()) ?? 0) > 1
      }
      default:
        return false
    }
  }

  function buildDuplicateValueCounts(): Record<string, Map<string, number>> {
    const result: Record<string, Map<string, number>> = {}
    for (const stored of conditionalRules) {
      if (stored.rule.condition_type !== 'Duplicate') continue
      const range = tupleToRange(stored.rule.range)
      const counts = new Map<string, number>()
      for (const [key, raw] of Object.entries(cellContents)) {
        const value = raw.trim().toLowerCase()
        if (!value) continue
        const { row, col } = parseCellKey(key)
        if (!cellInRange(range, row, col)) continue
        counts.set(value, (counts.get(value) ?? 0) + 1)
      }
      result[stored.rule.id] = counts
    }
    return result
  }

  async function applyConditionalFormat() {
    if (selectedHiddenRows) return
    try {
      const rule = buildConditionalRule()
      const range = tupleToRange(rule.range)
      if (!allowDenseRange(range, 'Conditional formatting')) return
      const matches = await invoke<Array<[number, number]>>('find_conditional_format_matches', {
        sheetId: activeSheetId,
        rule,
      })
      const label = conditionalRuleName.trim() || `Highlight ${conditionalRules.length + 1}`
      const changed = await applyMetadataChange(() => {
        conditionalMatches = matches
        conditionalRules = [...conditionalRules, { id: rule.id, label, rule }]
      }, 'Conditional formatting failed')
      if (changed) setStatus(`Saved conditional rule; ${matches.length} current match${matches.length === 1 ? '' : 'es'}`)
    } catch (e) {
      setError(e, 'Conditional formatting failed')
    }
  }

  async function removeConditionalRule(id: string) {
    const removed = conditionalRules.find((rule) => rule.id === id)
    const changed = await applyMetadataChange(() => {
      conditionalRules = conditionalRules.filter((rule) => rule.id !== id)
      conditionalMatches = []
    }, 'Conditional rule removal failed')
    if (changed && removed) setStatus(`Removed ${removed.label}`)
  }

  async function updatePrintPreview() {
    try {
      printPageCount = await invoke<number>('get_page_count', {
        sheetId: activeSheetId,
        config: defaultPrintConfig(),
      })
      setStatus(`${printPageCount} print page${printPageCount === 1 ? '' : 's'} estimated`)
    } catch (e) {
      setError(e, 'Print preview failed')
    }
  }

  async function setProtection(protectedSheet: boolean) {
    if (!protectionPassword) {
      setError('Enter a password first', 'Protection failed')
      return
    }
    try {
      if (protectedSheet) {
        await runWorkbookTransaction(() =>
          invoke('protect_sheet', { sheetId: activeSheetId, password: protectionPassword })
        )
        markDirty()
        setStatus('Sheet protected')
      } else {
        const ok = await runWorkbookTransaction(() =>
          invoke<boolean>('unprotect_sheet', { sheetId: activeSheetId, password: protectionPassword })
        )
        if (ok) markDirty()
        setStatus(ok ? 'Sheet unprotected' : 'Password did not match')
      }
      protectionPassword = ''
    } catch (e) {
      setError(e, protectedSheet ? 'Protect sheet failed' : 'Unprotect sheet failed')
    }
  }

  async function setRangeLock(locked: boolean) {
    const r = normalizeRange(currentRange)
    if (!allowDenseRange(r, locked ? 'Lock range' : 'Unlock range')) return
    try {
      await runWorkbookTransaction(() => invoke('lock_cell_range', {
        sheetId: activeSheetId,
        startRow: r.startRow,
        startCol: r.startCol,
        endRow: r.endRow,
        endCol: r.endCol,
        locked,
      }))
      markDirty()
      setStatus(`${locked ? 'Locked' : 'Unlocked'} ${rangeLabel(r)}`)
    } catch (e) {
      setError(e, locked ? 'Lock range failed' : 'Unlock range failed')
    }
  }

  async function loadCommentPanel() {
    const generation = ++commentPanelGeneration
    const sheetId = activeSheetId
    const row = selectedRow
    const col = selectedCol
    try {
      const loadedComment = await invoke<CellComment | null>('get_cell_comment', {
        sheetId,
        row,
        col,
      })
      const loadedComments = await invoke<CellComment[]>('list_comments', { sheetId })
      if (
        generation !== commentPanelGeneration
        || activePanel !== 'comment'
        || sheetId !== activeSheetId
        || row !== selectedRow
        || col !== selectedCol
      ) return
      currentComment = loadedComment
      commentText = loadedComment?.text ?? ''
      allComments = loadedComments
    } catch (e) {
      if (generation !== commentPanelGeneration) return
      setError(e, 'Comment load failed')
    }
  }

  async function saveComment() {
    try {
      await runWorkbookTransaction(() => invoke('add_cell_comment', {
        sheetId: activeSheetId,
        row: selectedRow,
        col: selectedCol,
        text: commentText,
        author: commentAuthor || '900Sheets user',
      }))
      await loadCommentPanel()
      markDirty()
      setStatus(`Saved comment on ${cellKey(selectedRow, selectedCol)}`)
    } catch (e) {
      setError(e, 'Comment save failed')
    }
  }

  async function removeCurrentComment() {
    try {
      const removed = await runWorkbookTransaction(() =>
        invoke<boolean>('remove_cell_comment', { sheetId: activeSheetId, row: selectedRow, col: selectedCol })
      )
      commentText = ''
      await loadCommentPanel()
      if (removed) markDirty()
      setStatus(`Removed comment from ${cellKey(selectedRow, selectedCol)}`)
    } catch (e) {
      setError(e, 'Comment removal failed')
    }
  }

  const runGoalSeek = gridChange(async () => {
    const target = parseCellAddress(goalSeekTargetCell)
    const input = parseCellAddress(goalSeekInputCell)
    const targetValue = Number(goalSeekTargetValue)
    if (!target || !input || !Number.isFinite(targetValue)) {
      setError('Use addresses like A1 and a numeric target value', 'Goal seek failed')
      return
    }
    try {
      goalSeekResult = await invoke<GoalSeekResult>('goal_seek_cmd', {
        sheetId: activeSheetId,
        config: {
          target_cell_row: target.row,
          target_cell_col: target.col,
          target_value: targetValue,
          input_cell_row: input.row,
          input_cell_col: input.col,
          max_iterations: 100,
          tolerance: 0.001,
        },
      })
      if (goalSeekResult.success) {
        const newValue = String(goalSeekResult.input_value)
        await runWorkbookTransaction(() => invoke('set_cell', {
          sheetId: activeSheetId,
          row: input.row,
          col: input.col,
          value: newValue,
        }))
        invalidateCut(activeSheetStableId, [input])
        await refreshSheetData()
        markDirty()
        selectCell(input.row, input.col)
      }
      setStatus(goalSeekResult.success ? `Goal seek applied ${formatStat(goalSeekResult.input_value)}` : goalSeekResult.error ?? 'Goal seek did not converge')
    } catch (e) {
      setError(e, 'Goal seek failed')
    }
  })

  async function executeMenuAction(action: MenuAction) {
    if (replacementInProgress || closeInProgress) {
      setStatus('Wait for the workbook replacement to finish')
      return
    }
    closePopovers()
    switch (action) {
      case 'newWorkbook': return handleNewWorkbook()
      case 'templates': return openPanel('templates')
      case 'openNative': return handleOpenNative()
      case 'openXlsx': return handleOpenXlsx()
      case 'importCsv': return handleImportCsv()
      case 'importJson': return handleImportJson()
      case 'saveNative': return handleSaveNative()
      case 'saveXlsx': return handleSaveXlsx()
      case 'exportCsv': return handleExportCsv()
      case 'exportJson': return handleExportJson()
      case 'exportPdf': return handleExportPdf()
      case 'undo': return doUndo()
      case 'redo': return doRedo()
      case 'cut': return copySelection(true)
      case 'copy': return copySelection(false)
      case 'paste': return pasteFromSystemClipboard()
      case 'delete': return deleteSelection()
      case 'findReplace': return openPanel('find')
      case 'toggleFormulaBar': showFormulaBar = !showFormulaBar; return
      case 'toggleGridlines': return toggleGridlines()
      case 'toggleCompact': compactControls = !compactControls; return
      case 'zoomIn': zoomPercent = Math.min(150, zoomPercent + 10); return
      case 'zoomOut': zoomPercent = Math.max(70, zoomPercent - 10); return
      case 'zoomReset': zoomPercent = 100; return
      case 'freezePanes': return freezePanesAtSelection()
      case 'unfreezePanes': return unfreezePanes()
      case 'functions': return openPanel('functions')
      case 'addSheet': return handleAddSheet()
      case 'comment': return openPanel('comment')
      case 'chart': return openPanel('chart')
      case 'pivot': return openPanel('pivot')
      case 'structure': return openPanel('structure')
      case 'insertRow': return insertRowAbove()
      case 'deleteRow': return deleteSelectedRow()
      case 'insertColumn': return insertColumnLeft()
      case 'deleteColumn': return deleteSelectedColumn()
      case 'bold': return toggleBold()
      case 'italic': return toggleItalic()
      case 'underline': return toggleUnderline()
      case 'strike': return toggleStrikethrough()
      case 'alignLeft': return setAlignment('left')
      case 'alignCenter': return setAlignment('center')
      case 'alignRight': return setAlignment('right')
      case 'wrapText': return applyFormatToSelection({ wrap_text: !getCellFormat(selectedRow, selectedCol).wrap_text })
      case 'fillYellow': return applyFormatToSelection({ bg_color: '#fef3c7' })
      case 'fillGreen': return applyFormatToSelection({ bg_color: '#dcfce7' })
      case 'fillRed': return applyFormatToSelection({ bg_color: '#fee2e2' })
      case 'textBlue': return applyFormatToSelection({ font_color: '#1d4ed8' })
      case 'textRed': return applyFormatToSelection({ font_color: '#b91c1c' })
      case 'conditional': return openPanel('conditional')
      case 'sortRange': return openPanel('sortRange')
      case 'sortAsc': return handleSort(true)
      case 'sortDesc': return handleSort(false)
      case 'filter': return openPanel('filter')
      case 'clearFilter': return submitFilter(true)
      case 'removeDuplicates': return openPanel('duplicates')
      case 'namedRanges': return openPanel('namedRanges')
      case 'validation': return openPanel('validation')
      case 'protection': return openPanel('protection')
      case 'lockRange': return setRangeLock(true)
      case 'unlockRange': return setRangeLock(false)
      case 'goalSeek': return openPanel('goalSeek')
      case 'shortcuts': return openPanel('shortcuts')
      case 'storage': return openPanel('storage')
      case 'locale': return openPanel('locale')
      case 'about': return openPanel('about')
      case 'notReady': setStatus('This workflow is planned but not wired yet'); return
    }
  }

  async function initializeWorkbook() {
    try {
      const recoveries = await invoke<RecoveryEntry[]>('list_recovery_snapshots')
      if (recoveries.length > 0) {
        window.alert([
          `900Sheets found ${recoveries.length} autosaved recover${recoveries.length === 1 ? 'y' : 'ies'}:`,
          ...recoveries.map((entry, index) => `${index + 1}. ${new Date(entry.modified_millis).toLocaleString()} (${entry.id})`),
          'Each recovery will be offered in newest-first order.',
        ].join('\n'))
        for (let index = 0; index < recoveries.length; index++) {
          const entry = recoveries[index]
          const restore = window.confirm(
            `Restore recovery ${index + 1} of ${recoveries.length} from ${new Date(entry.modified_millis).toLocaleString()}?\n\nCancel keeps this recovery for later and shows the next one. Manage saved recoveries in Tools > Recovery and Backups.`
          )
          if (restore) {
            if (!await prepareWorkbookReplacement(false)) continue
            try {
              const result = await invoke<NativeOpenResult>('restore_recovery_snapshot', {
                recoveryId: entry.id,
              })
              resetWorkbookSessionState({ clearComments: true })
              restoreNativeMetadata(result.metadata)
              await loadSheetList(result.sheets)
              recoveryId = entry.id
              canUndo = false
              canRedo = false
              markDirty()
              setStatus('Restored autosaved recovery. Save to keep it.')
              return
            } catch (error) {
              window.alert(`Recovery could not be restored: ${describeError(error)}`)
              continue
            } finally {
              endWorkbookReplacement()
            }
          }
        }
      }
    } catch (error) {
      console.error('Recovery discovery failed', error)
      window.alert(`Recovery could not be restored: ${describeError(error)}`)
    }
    await handleNewWorkbook(false)
  }

  let removeCloseListener: (() => void) | null = null
  async function handleAppClose(event: { preventDefault: () => void }) {
    event.preventDefault()
    if (closeInProgress) return
    if (gridChangeInProgress) {
      setStatus('Wait for the sheet update to finish before closing')
      return
    }
    if (replacementInProgress || saveInProgress) {
      setStatus(replacementInProgress
        ? 'Wait for the workbook replacement to finish before closing'
        : 'Wait for the workbook save to finish before closing')
      return
    }
    closeInProgress = true
    try {
      if (!commitActiveDrafts()) {
        closeInProgress = false
        return
      }
      await sheetSelectionTail
      await recoveryAutosave.cancelAndWait()
      await flushPendingMutations()
      if (isDirty) await recoveryAutosave.runNow()
      await getCurrentWindow().destroy()
    } catch (error) {
      closeInProgress = false
      setError(error, 'Could not create a final recovery snapshot')
      if (window.confirm('900Sheets could not preserve the latest edits. Close anyway?')) {
        await getCurrentWindow().destroy()
      }
    }
  }

  onMount(() => {
    try {
      const storedLocale = localStorage.getItem('900sheets.locale')
      if (isAppLocale(storedLocale)) locale = storedLocale
      const storedDelay = Number(localStorage.getItem('900sheets.autosave-delay'))
      if (Number.isFinite(storedDelay) && storedDelay >= 250 && storedDelay <= 60_000) {
        autosaveDelay = storedDelay
        recoveryAutosave.setDelay(storedDelay)
      }
    } catch (error) {
      console.warn('Unable to read locale preference', error)
    }
    const warnBeforeClose = (event: BeforeUnloadEvent) => {
      if (!isDirty && !formulaBarDraftDirty && !editingCell) return
      event.preventDefault()
      event.returnValue = ''
    }
    window.addEventListener('beforeunload', warnBeforeClose)
    const resizeObserver = new ResizeObserver(() => {
      if (gridContainerEl) {
        gridViewportWidth = gridContainerEl.clientWidth
        gridViewportHeight = gridContainerEl.clientHeight
      }
    })
    if (gridContainerEl) resizeObserver.observe(gridContainerEl)
    void getCurrentWindow()
      .onCloseRequested(handleAppClose)
      .then((remove) => { removeCloseListener = remove })
      .catch((error) => console.error('Unable to register close recovery handler', error))
    void initializeWorkbook().finally(() => {
      try {
        showFirstRun = shouldShowFirstRun(localStorage)
      } catch (error) {
        console.warn('Unable to read first-run preference', error)
        showFirstRun = true
      }
      if (showFirstRun) {
        void tick().then(() => panelEl?.querySelector<HTMLElement>('button')?.focus())
      }
    })
    return () => {
      progress.dispose()
      window.removeEventListener('beforeunload', warnBeforeClose)
      resizeObserver.disconnect()
      removeCloseListener?.()
      void recoveryAutosave.cancelAndWait()
    }
  })
</script>

<svelte:window onkeydown={handleKeydown} onmouseup={handleMouseUp} onclick={closePopovers} />

{#if progressLabel}
  <div class="operation-progress" role="status" aria-live="polite">
    <progress aria-label={progressLabel}></progress>
    {progressLabel}…
  </div>
{/if}

<div class="app" inert={gridChangeInProgress} class:compact={compactControls} class:no-gridlines={!showGridlines}>
  {#if replacementInProgress || closeInProgress}
    <div class="modal-backdrop" role="status" aria-live="assertive" aria-label={closeInProgress ? 'Workbook close in progress' : 'Workbook replacement in progress'}>
      <div class="panel" aria-busy="true">
        <div class="panel-body"><p>{closeInProgress ? 'Preserving the latest edits before closing. Editing is paused.' : 'Replacing the workbook. Editing is paused until validation finishes.'}</p></div>
      </div>
    </div>
  {/if}
  <header class="workbook-header" inert={controlsPaused} aria-hidden={replacementInProgress || closeInProgress}>
    <div class="brand-lockup">
      <svg class="app-mark" viewBox="0 0 28 28" fill="none" aria-hidden="true"><rect width="28" height="28" rx="6" fill="currentColor"/><path d="M7 8.5h14M7 14h14M7 19.5h14M12 8.5v11M18 8.5v11" stroke="white" stroke-width="1.5"/></svg>
      <span class="app-title">900Sheets{isDirty ? ' •' : ''}</span>
    </div>
    <div class="workbook-identity">
      <span class="workbook-name" title={currentFilePath ?? 'Save this workbook to choose a filename'}>{currentFilePath ? filename(currentFilePath) : 'Untitled workbook'}</span>
      <span class="save-state" class:unsaved={isDirty || hasUnsavedDraft} role="status" aria-live="polite">{documentSaveLabel}</span>
    </div>
    <div class="document-actions">
      <span class="local-indicator" title="Workbook processing stays on this computer. No account or connection is required."><span aria-hidden="true"></span>Local workspace</span>
      <button type="button" class="document-btn" onclick={() => executeMenuAction('openNative')} title="Open 900Sheets workbook (Ctrl+O)">
        <svg viewBox="0 0 20 20" fill="none" aria-hidden="true"><path d="M2.5 5.5h5l2-2h4.8a1.2 1.2 0 0 1 1.2 1.2V8M2.5 5.5v10h13l2-7.5h-12l-3 7.5" stroke="currentColor" stroke-width="1.4" stroke-linejoin="round"/></svg>
        Open
      </button>
      <button type="button" class="document-btn save-btn" onclick={() => executeMenuAction('saveNative')} disabled={saveInProgress} title="Save workbook (Ctrl+S)">
        <svg viewBox="0 0 20 20" fill="none" aria-hidden="true"><path d="M3.5 3.5h11l2 2v11h-13zM6 3.5v5h7v-5M6 16.5v-5h8v5" stroke="currentColor" stroke-width="1.4" stroke-linejoin="round"/></svg>
        {saveInProgress ? 'Saving…' : 'Save'}
      </button>
    </div>
  </header>
  {#if sheetNeedsRetry && !replacementInProgress && !closeInProgress}
    <div class="recovery-warning" role="alert">
      {sheetRefreshError}
      <button type="button" class="document-btn" disabled={sheetSelectionInProgress} onclick={() => selectSheetTab(activeSheetId)}>Retry loading sheet</button>
    </div>
  {/if}
  <div class="toolbar" inert={sheetControlsPaused} aria-hidden={replacementInProgress || closeInProgress}>
    <nav class="menu-bar" aria-label="Application menus">
      {#each MENU_DEFINITIONS as menu}
        <div class="menu-wrapper">
          <button
            type="button"
            class="toolbar-btn text"
            class:active={openMenu === menu.key}
            aria-haspopup="menu"
            aria-expanded={openMenu === menu.key}
            onclick={(e) => { e.stopPropagation(); toggleMenu(menu.key) }}
          >
            {menu.label}
          </button>
          {#if openMenu === menu.key}
            <div class="dropdown-menu app-menu" role="menu" tabindex="-1" onclick={(e) => e.stopPropagation()} onkeydown={(e) => e.stopPropagation()}>
              {#each menu.sections as section, sectionIndex}
                {#if sectionIndex > 0}
                  <div class="dropdown-divider"></div>
                {/if}
                {#each section as item}
                  <button
                    type="button"
                    class="dropdown-item menu-item"
                    disabled={item.disabled}
                    onclick={(e) => { e.preventDefault(); e.stopPropagation(); executeMenuAction(item.action) }}
                  >
                    <span>{item.label}</span>
                    {#if item.shortcut}
                      <span class="menu-shortcut">{item.shortcut}</span>
                    {/if}
                  </button>
                {/each}
              {/each}
            </div>
          {/if}
        </div>
      {/each}
    </nav>
    <div class="toolbar-divider"></div>
    <button type="button" class="toolbar-btn" onclick={doUndo} disabled={!canUndo || saveInProgress} title="Undo (Ctrl+Z)">↶</button>
    <button type="button" class="toolbar-btn" onclick={doRedo} disabled={!canRedo || saveInProgress} title="Redo (Ctrl+Y)">↷</button>
    <div class="toolbar-status" class:error={!!toolbarError} title={toolbarError || statusMessage || 'Ready'} role="status" aria-live="polite">
      {toolbarError || statusMessage || 'Ready'}
    </div>
  </div>

  {#if recoveryAutosaveFailureMessage}
    <div class="recovery-warning" role="alert">{recoveryAutosaveFailureMessage}</div>
  {/if}

  <div class="format-toolbar" inert={sheetControlsPaused} aria-hidden={replacementInProgress || closeInProgress}>
    <div class="ribbon-group" role="group" aria-label="Functions">
      <button type="button" class="fmt-btn fx-btn" onclick={(e) => { e.stopPropagation(); toggleFormulaMenu(e) }} title="Insert function">fx ▾</button>
      <button type="button" class="fmt-btn" onclick={() => openPanel('functions')} title="Function browser">Functions</button>
    </div>
    <div class="fmt-divider clipboard-divider"></div>
    <div class="ribbon-group clipboard-group" role="group" aria-label="Clipboard">
      <button type="button" class="fmt-btn" onclick={() => copySelection(false)} title="Copy (Ctrl+C)">Copy</button>
      <button type="button" class="fmt-btn" onclick={() => pasteFromSystemClipboard()} title="Paste (Ctrl+V)">Paste</button>
    </div>
    <div class="fmt-divider"></div>
    <div class="ribbon-group" role="group" aria-label="Text style">
      <button type="button" class="fmt-btn" class:active={!!selectedFormat.bold} aria-pressed={!!selectedFormat.bold} aria-label="Bold" onclick={toggleBold} title="Bold (Ctrl+B)"><b>B</b></button>
      <button type="button" class="fmt-btn" class:active={!!selectedFormat.italic} aria-pressed={!!selectedFormat.italic} aria-label="Italic" onclick={toggleItalic} title="Italic (Ctrl+I)"><i>I</i></button>
      <button type="button" class="fmt-btn" class:active={!!selectedFormat.underline} aria-pressed={!!selectedFormat.underline} aria-label="Underline" onclick={toggleUnderline} title="Underline (Ctrl+U)"><u>U</u></button>
      <button type="button" class="fmt-btn" class:active={!!selectedFormat.strikethrough} aria-pressed={!!selectedFormat.strikethrough} aria-label="Strikethrough" onclick={toggleStrikethrough} title="Strikethrough"><s>S</s></button>
      <button type="button" class="fmt-btn" class:active={!!selectedFormat.wrap_text} aria-pressed={!!selectedFormat.wrap_text} onclick={() => applyFormatToSelection({ wrap_text: !selectedFormat.wrap_text })} title="Wrap text">Wrap</button>
    </div>
    <div class="fmt-divider"></div>
    <div class="ribbon-group" role="group" aria-label="Alignment">
      <button type="button" class="fmt-btn alignment-btn" class:active={selectedFormat.h_align === 'left'} aria-pressed={selectedFormat.h_align === 'left'} aria-label="Align left" onclick={() => setAlignment('left')} title="Align left"><svg viewBox="0 0 18 18" aria-hidden="true"><path d="M3 4h12M3 8h8M3 12h12M3 16h8"/></svg></button>
      <button type="button" class="fmt-btn alignment-btn" class:active={selectedFormat.h_align === 'center'} aria-pressed={selectedFormat.h_align === 'center'} aria-label="Align center" onclick={() => setAlignment('center')} title="Align center"><svg viewBox="0 0 18 18" aria-hidden="true"><path d="M3 4h12M5 8h8M3 12h12M5 16h8"/></svg></button>
      <button type="button" class="fmt-btn alignment-btn" class:active={selectedFormat.h_align === 'right'} aria-pressed={selectedFormat.h_align === 'right'} aria-label="Align right" onclick={() => setAlignment('right')} title="Align right"><svg viewBox="0 0 18 18" aria-hidden="true"><path d="M3 4h12M7 8h8M3 12h12M7 16h8"/></svg></button>
    </div>
    <div class="fmt-divider"></div>
    <div class="ribbon-group" role="group" aria-label="Font size and fill">
      <input class="fmt-select font-size-input" type="number" min="8" max="72" step="1" aria-label="Font size" title="Font size in pixels" value={selectedFormat.font_size ?? 13} onchange={setSelectedFontSize} />
      <button type="button" class="fmt-btn font-step-btn" onclick={increaseFontSize} title="Increase font size">A+</button>
      <button type="button" class="fmt-btn font-step-btn" onclick={decreaseFontSize} title="Decrease font size">A−</button>
      <button type="button" class="swatch-btn yellow" onclick={() => applyFormatToSelection({ bg_color: '#fef3c7' })} title="Yellow fill"></button>
      <button type="button" class="swatch-btn green" onclick={() => applyFormatToSelection({ bg_color: '#dcfce7' })} title="Green fill"></button>
      <button type="button" class="swatch-btn red" onclick={() => applyFormatToSelection({ bg_color: '#fee2e2' })} title="Red fill"></button>
    </div>
    <div class="fmt-divider"></div>
    <div class="ribbon-group" role="group" aria-label="Number format">
      <select class="fmt-select number-format-select" value={selectedFormat.number_format ?? ''} onchange={(e) => setNumberFormat((e.target as HTMLSelectElement).value)} title="Number format" aria-label="Number format">
        {#each numberFormats as format}
          <option value={format.value}>{format.label}</option>
        {/each}
        {#if selectedFormat.number_format && !numberFormats.some((format) => format.value === selectedFormat.number_format)}
          <option value={selectedFormat.number_format}>Custom · {selectedFormat.number_format}</option>
        {/if}
      </select>
    </div>
    <div class="fmt-divider"></div>
    <div class="ribbon-group compact-workflow-group">
      <div class="toolbar-menu-wrapper">
        <button
          type="button"
          class="fmt-btn toolbar-menu-trigger"
          class:active={toolbarMenuOpen === 'data'}
          onclick={(e) => { e.stopPropagation(); toggleToolbarMenu('data', e) }}
          title="Data tools"
        >Data ▾</button>
        {#if toolbarMenuOpen === 'data'}
          <div class="toolbar-popover" style="left: {toolbarMenuX}px; top: {toolbarMenuY}px;" role="menu" tabindex="-1" onclick={(e) => e.stopPropagation()} onkeydown={(e) => e.stopPropagation()}>
            <button type="button" class="toolbar-menu-item" onclick={() => executeMenuAction('sortRange')}>Sort Range...</button>
            <button type="button" class="toolbar-menu-item" onclick={() => executeMenuAction('sortAsc')}>Sort Ascending</button>
            <button type="button" class="toolbar-menu-item" onclick={() => executeMenuAction('sortDesc')}>Sort Descending</button>
            <div class="toolbar-menu-divider"></div>
            <button type="button" class="toolbar-menu-item" onclick={() => executeMenuAction('filter')}>Filter</button>
            <button type="button" class="toolbar-menu-item" onclick={() => executeMenuAction('removeDuplicates')}>Remove Duplicates</button>
            <button type="button" class="toolbar-menu-item" onclick={() => executeMenuAction('findReplace')}>Find</button>
            <button type="button" class="toolbar-menu-item" onclick={() => executeMenuAction('validation')}>Validate</button>
            <button type="button" class="toolbar-menu-item" onclick={() => executeMenuAction('namedRanges')}>Named Ranges</button>
          </div>
        {/if}
      </div>
      <div class="toolbar-menu-wrapper">
        <button
          type="button"
          class="fmt-btn toolbar-menu-trigger"
          class:active={toolbarMenuOpen === 'analyze'}
          onclick={(e) => { e.stopPropagation(); toggleToolbarMenu('analyze', e) }}
          title="Analysis tools"
        >Analyze ▾</button>
        {#if toolbarMenuOpen === 'analyze'}
          <div class="toolbar-popover" style="left: {toolbarMenuX}px; top: {toolbarMenuY}px;" role="menu" tabindex="-1" onclick={(e) => e.stopPropagation()} onkeydown={(e) => e.stopPropagation()}>
            <button type="button" class="toolbar-menu-item" onclick={() => executeMenuAction('chart')}>Chart</button>
            <button type="button" class="toolbar-menu-item" onclick={() => executeMenuAction('pivot')}>Pivot Table</button>
          </div>
        {/if}
      </div>
      <div class="toolbar-menu-wrapper">
        <button
          type="button"
          class="fmt-btn toolbar-menu-trigger"
          class:active={toolbarMenuOpen === 'output'}
          onclick={(e) => { e.stopPropagation(); toggleToolbarMenu('output', e) }}
          title="Templates and output"
        >Output ▾</button>
        {#if toolbarMenuOpen === 'output'}
          <div class="toolbar-popover" style="left: {toolbarMenuX}px; top: {toolbarMenuY}px;" role="menu" tabindex="-1" onclick={(e) => e.stopPropagation()} onkeydown={(e) => e.stopPropagation()}>
            <button type="button" class="toolbar-menu-item" onclick={() => executeMenuAction('templates')}>Templates</button>
            <button type="button" class="toolbar-menu-item" onclick={() => openPanel('print')}>Print / PDF</button>
          </div>
        {/if}
      </div>
    </div>
    <div class="ribbon-group workflow-group">
      <button type="button" class="fmt-btn" onclick={() => handleSort(true)} title="Sort ascending">↑ Sort</button>
      <button type="button" class="fmt-btn" onclick={() => handleSort(false)} title="Sort descending">↓ Sort</button>
      <button type="button" class="fmt-btn" onclick={() => openPanel('filter')} title="Filter selected range">Filter</button>
      <button type="button" class="fmt-btn" onclick={() => openPanel('duplicates')} title="Remove duplicate rows in selected range">Deduplicate</button>
      <button type="button" class="fmt-btn" onclick={() => openPanel('find')} title="Find and replace">Find</button>
      <button type="button" class="fmt-btn" onclick={() => openPanel('validation')} title="Validate selected range">Validate</button>
      <button type="button" class="fmt-btn" onclick={() => openPanel('namedRanges')} title="Manage named ranges">Names</button>
    </div>
    <div class="fmt-divider workflow-divider"></div>
    <div class="ribbon-group workflow-group">
      <button type="button" class="fmt-btn" onclick={() => openPanel('chart')} title="Create chart">Chart</button>
      <button type="button" class="fmt-btn" onclick={() => openPanel('pivot')} title="Create pivot table">Pivot</button>
      <button type="button" class="fmt-btn" onclick={() => openPanel('templates')} title="Insert template">Templates</button>
      <button type="button" class="fmt-btn" onclick={() => openPanel('print')} title="Print and export PDF">Print</button>
    </div>
  </div>

  {#if formulaMenuOpen}
    <div
      class="dropdown-menu formula-menu"
      inert={sheetControlsPaused}
      style="left: {formulaMenuX}px; top: {formulaMenuY}px;"
      role="menu"
      tabindex="-1"
      onclick={(e) => e.stopPropagation()}
      onkeydown={(e) => e.stopPropagation()}
    >
      {#each Object.entries(FORMULA_FUNCTIONS) as [category, funcs]}
        <div class="dropdown-category">{category}</div>
        {#each funcs as fn}
          <button type="button" class="dropdown-item" onclick={() => insertFunction(fn)}>{fn}</button>
        {/each}
      {/each}
    </div>
  {/if}

  {#if showFormulaBar}
    <div class="formula-bar" inert={sheetControlsPaused} aria-hidden={replacementInProgress || closeInProgress}>
      <input
        class="cell-ref go-to-input"
        type="text"
        bind:this={goToInputEl}
        bind:value={goToValue}
        aria-label={translate(locale, 'goTo')}
        title={`${translate(locale, 'goTo')} (Ctrl+G or F5)`}
        onfocus={(event) => event.currentTarget.select()}
        onkeydown={handleGoToKeydown}
      />
      <span class="fx">fx</span>
      <input
        type="text"
        bind:value={formulaBarValue}
        disabled={!!hiddenRows[selectedRow]}
        oninput={() => { formulaBarDraftDirty = true }}
        onkeydown={handleFormulaBarKeydown}
        placeholder="Enter value or formula"
        aria-label="Formula bar"
      />
    </div>
  {/if}

  <p id="grid-keyboard-help" class="sr-only">Use arrow keys to move, Shift plus arrow keys to extend the selection, Enter or F2 to edit, and Ctrl+G or F5 to go to an address.</p>
  <div
    class="grid-container"
    inert={sheetControlsPaused}
    aria-hidden={replacementInProgress || closeInProgress}
    style="--grid-zoom: {zoomPercent / 100};"
    role="grid"
    aria-label={translate(locale, 'grid')}
    aria-describedby="grid-keyboard-help"
    aria-rowcount={ROWS}
    aria-colcount={COLS}
    aria-activedescendant={cellDomId(selectedRow, selectedCol)}
    tabindex="0"
    bind:this={gridContainerEl}
    onscroll={handleScroll}
    onmousemove={handleGridMouseMove}
    onkeydown={handleGridKeydown}
  >
    <div
      class="grid"
      style="grid-template-columns: {gridTemplateColumns};"
    >
      <div class="corner-cell" aria-hidden="true"></div>
      {#each renderedFrozenCols as c}
        <div class="col-header" class:header-selected={c >= currentRange.startCol && c <= currentRange.endCol} role="columnheader" aria-colindex={c + 1} style={getColHeaderStyle(c)}>{colLabel(c)}</div>
      {/each}
      <div class="col-window-spacer header-spacer" style="width: {leftColSpacerWidth}px;" aria-hidden="true"></div>
      {#each visibleCols as c}
        <div class="col-header" class:header-selected={c >= currentRange.startCol && c <= currentRange.endCol} role="columnheader" aria-colindex={c + 1}>{colLabel(c)}</div>
      {/each}
      <div class="col-window-spacer header-spacer" style="width: {rightColSpacerWidth}px;" aria-hidden="true"></div>

      <div class="grid-spacer" style="height: {visibleRowStart * SCROLL_ROW_PITCH}px;"></div>

      {#each visibleRows as r}
        <div class="row-header" class:header-selected={r >= currentRange.startRow && r <= currentRange.endRow} role="rowheader" aria-rowindex={r + 1} style={getRowHeaderStyle(r)}>{r + 1}</div>
        {#each renderedFrozenCols as c}
          <button
            id={cellDomId(r, c)}
            type="button"
            class="cell"
            class:selected={isInSelection(r, c)}
            class:active={selectedRow === r && selectedCol === c}
            class:frozen={r < frozenRowCount || c < frozenColCount}
            onmousedown={(e) => handleMouseDown(r, c, e)}
            onmouseenter={() => handleMouseEnter(r, c)}
            ondblclick={() => startEdit(r, c)}
            role="gridcell"
            aria-rowindex={r + 1}
            aria-colindex={c + 1}
            aria-label={cellAccessibleName(r, c)}
            aria-selected={selectedRow === r && selectedCol === c}
            tabindex="-1"
            title={`${cellKey(r, c)}: ${getCellDisplay(r, c) || 'blank'}`}
            style="height: {ROW_HEIGHT}px; {getCellStyle(r, c)}"
          >
            {#if editingCell === cellKey(r, c)}
              <input
                type="text"
                bind:value={editValue}
                onblur={commitEdit}
                use:focusInput={editFocusOptions}
                class="cell-input"
              />
            {:else}
              <span class="cell-value">{getCellDisplay(r, c)}</span>
            {/if}
          </button>
        {/each}
        <div class="col-window-spacer" style="width: {leftColSpacerWidth}px; height: {ROW_HEIGHT}px;" aria-hidden="true"></div>
        {#each visibleCols as c}
          <button
            id={cellDomId(r, c)}
            type="button"
            class="cell"
            class:selected={isInSelection(r, c)}
            class:active={selectedRow === r && selectedCol === c}
            onmousedown={(e) => handleMouseDown(r, c, e)}
            onmouseenter={() => handleMouseEnter(r, c)}
            ondblclick={() => startEdit(r, c)}
            role="gridcell"
            aria-rowindex={r + 1}
            aria-colindex={c + 1}
            aria-label={cellAccessibleName(r, c)}
            aria-selected={selectedRow === r && selectedCol === c}
            tabindex="-1"
            title={`${cellKey(r, c)}: ${getCellDisplay(r, c) || translate(locale, 'blank')}`}
            style="height: {ROW_HEIGHT}px; {getCellStyle(r, c)}"
          >
            {#if editingCell === cellKey(r, c)}
              <input
                type="text"
                bind:value={editValue}
                onblur={commitEdit}
                use:focusInput={editFocusOptions}
                class="cell-input"
                aria-label={`${translate(locale, 'cell')} ${cellKey(r, c)}`}
              />
            {:else}
              <span class="cell-value">{getCellDisplay(r, c)}</span>
            {/if}
          </button>
        {/each}
        <div class="col-window-spacer" style="width: {rightColSpacerWidth}px; height: {ROW_HEIGHT}px;" aria-hidden="true"></div>
      {/each}

      <div class="grid-spacer" style="height: {Math.max(0, (scrollableDisplayRowCount - visibleRowEnd) * SCROLL_ROW_PITCH)}px;"></div>
    </div>
    {#if isMultiSelection}
      <div class="selection-label">{selectionLabel}</div>
    {/if}
  </div>

  <div class="sheet-tabs" inert={replacementInProgress || closeInProgress} aria-hidden={replacementInProgress || closeInProgress}>
    <div class="sheet-tab-list" role="group" aria-label="Worksheets">
    {#each sheets as sheet}
      <div class="sheet-tab-wrapper">
        {#if renamingSheetId === sheet.id && !sheetSelectionInProgress}
          <input
            type="text"
            class="sheet-rename-input"
            aria-label="Rename sheet"
            use:focusInput
            bind:value={renameValue}
            onblur={commitRename}
            onkeydown={handleRenameKeydown}
          />
        {:else}
          <button
            type="button"
            class="sheet-tab"
            class:active={activeSheetId === sheet.id}
            aria-pressed={activeSheetId === sheet.id}
            title={`${sheet.name} · Double-click to rename`}
            disabled={sheetSelectionInProgress && selectingSheetId !== sheet.id}
            onclick={(e) => {
              // Return keystrokes to the grid after a pointer selection. Keep keyboard navigation on the tab.
              if (e.detail > 0) e.currentTarget.blur()
              if (e.detail < 2) selectSheetTab(sheet.id)
            }}
            ondblclick={() => requestSheetRename(sheet)}
          >
            {sheet.name}
          </button>
          {#if activeSheetId === sheet.id && sheets.length > 1}
            <button
              type="button"
              class="sheet-tab-delete"
              disabled={sheetSelectionInProgress}
              onclick={() => handleDeleteSheet(sheet.id)}
              title="Delete sheet"
            >×</button>
          {/if}
        {/if}
      </div>
    {/each}
    </div>
    <button type="button" class="sheet-tab-add" disabled={sheetSelectionInProgress} onclick={handleAddSheet} title="Add sheet" aria-label="Add sheet">+</button>
    <span class="sheet-count">{sheets.length} {sheets.length === 1 ? 'sheet' : 'sheets'}</span>
  </div>

  <div class="status-bar" inert={controlsPaused} aria-hidden={replacementInProgress || closeInProgress}>
    <span class="status-sheet-name" title={activeSheetName()}>{activeSheetName()}</span>
    <span class="status-selection">{rangeLabel(currentRange)}</span>
    {#if selectedHiddenRows}
      <span class="selection-visibility" aria-live="polite" title="Rows in the selection. Statistics include visible cells only.">{selectedVisibleRows.toLocaleString()} visible · {selectedHiddenRows.toLocaleString()} hidden</span>
    {/if}
    {#if activeFilterLabel}
      <span class="status-filter" title={activeFilterLabel}>Filter {activeFilterLabel}</span>
    {/if}
    {#if frozenRowCount || frozenColCount}
      <span>Frozen {frozenRowCount}R/{frozenColCount}C</span>
    {/if}
    <span>Count {selectionStats.count}</span>
    {#if selectionStats.numericCount > 0}
      <span>Sum {formatStat(selectionStats.sum)}</span>
      <span>Avg {formatStat(selectionStats.average)}</span>
      <span class="secondary-stat">Min {formatStat(selectionStats.min)}</span>
      <span class="secondary-stat">Max {formatStat(selectionStats.max)}</span>
    {/if}
    <span class="status-spacer"></span>
    <div class="zoom-controls" role="group" aria-label="Grid zoom">
      <button type="button" class="zoom-btn" title="Zoom out" aria-label="Zoom out" disabled={zoomPercent <= 70} onclick={() => executeMenuAction('zoomOut')}>−</button>
      <button type="button" class="zoom-btn zoom-value" title="Reset zoom to 100%" onclick={() => executeMenuAction('zoomReset')}>{zoomPercent}%</button>
      <button type="button" class="zoom-btn" title="Zoom in" aria-label="Zoom in" disabled={zoomPercent >= 150} onclick={() => executeMenuAction('zoomIn')}>+</button>
    </div>
  </div>

  {#if showFirstRun && !activePanel}
    <div class="modal-backdrop" inert={sheetSelectionInProgress} role="presentation">
      <div class="panel" role="dialog" aria-modal="true" aria-labelledby="first-run-title" tabindex="-1" bind:this={panelEl} onkeydown={handleFirstRunKeydown}>
        <header class="panel-header">
          <div>
            <p class="panel-kicker">Welcome</p>
            <h2 id="first-run-title">Make a useful workbook</h2>
          </div>
        </header>
        <div class="panel-body form-grid">
          {#each FIRST_RUN_STEPS as step}
            <div class="panel-note"><strong>{step.title}</strong><br />{step.detail}</div>
          {/each}
          <div class="template-grid">
            {#each STARTER_TEMPLATES as template}
              <button type="button" class="template-card" onclick={() => chooseFirstRunTemplate(template.id)}>
                <span>{template.title}</span>
                <small>{template.summary}</small>
              </button>
            {/each}
          </div>
          <div class="panel-actions">
            <button type="button" class="secondary-btn" onclick={finishFirstRun}>Continue with a blank workbook</button>
            <button type="button" class="secondary-btn" onclick={() => { finishFirstRun(); openPanel('shortcuts') }}>Keyboard shortcuts</button>
          </div>
          <p class="panel-note">This preference stays on this computer. No account, analytics identifier, or workbook content is sent anywhere.</p>
        </div>
      </div>
    </div>
  {/if}

  {#if activePanel}
    <div class="modal-backdrop" inert={sheetSelectionInProgress} role="presentation" onclick={closePanel}>
      <div
        class="panel"
        role="dialog"
        aria-modal="true"
        aria-labelledby="active-panel-title"
        tabindex="-1"
        bind:this={panelEl}
        onclick={(e) => e.stopPropagation()}
        onkeydown={handlePanelKeydown}
      >
        <header class="panel-header">
          <div>
            <p class="panel-kicker">
              {#if activePanel === 'sortRange' || activePanel === 'duplicates'}Data
              {:else if activePanel === 'functions'}Insert
              {:else if activePanel === 'find'}Edit
              {:else if activePanel === 'chart'}Analyze
              {:else if activePanel === 'pivot'}Analyze
              {:else if activePanel === 'validation'}Data
              {:else if activePanel === 'filter'}Data
              {:else if activePanel === 'namedRanges'}Data
              {:else if activePanel === 'structure'}Insert
              {:else if activePanel === 'templates'}File
              {:else if activePanel === 'conditional'}Format
              {:else if activePanel === 'print'}File
              {:else if activePanel === 'protection'}Tools
              {:else if activePanel === 'comment'}Review
              {:else if activePanel === 'goalSeek'}Tools
              {:else if activePanel === 'storage'}Tools
              {:else if activePanel === 'locale'}Tools
              {:else}Help{/if}
            </p>
            <h2 id="active-panel-title">
              {#if activePanel === 'sortRange'}Sort Range
              {:else if activePanel === 'duplicates'}Remove Duplicates
              {:else if activePanel === 'functions'}Function Browser
              {:else if activePanel === 'find'}Find and Replace
              {:else if activePanel === 'chart'}Chart Builder
              {:else if activePanel === 'pivot'}Pivot Table
              {:else if activePanel === 'validation'}Validate Range
              {:else if activePanel === 'filter'}Filter Rows
              {:else if activePanel === 'namedRanges'}Named Ranges
              {:else if activePanel === 'structure'}Rows and Columns
              {:else if activePanel === 'templates'}Templates
              {:else if activePanel === 'conditional'}Conditional Formatting
              {:else if activePanel === 'print'}Print and PDF
              {:else if activePanel === 'protection'}Protection
              {:else if activePanel === 'comment'}Cell Comment
              {:else if activePanel === 'goalSeek'}Goal Seek
              {:else if activePanel === 'shortcuts'}Keyboard Shortcuts
              {:else if activePanel === 'storage'}Recovery and Backups
              {:else if activePanel === 'locale'}Locale Settings
              {:else}About 900Sheets{/if}
            </h2>
          </div>
          <button type="button" class="icon-btn" onclick={closePanel} aria-label="Close">×</button>
        </header>

        {#if activePanel === 'sortRange'}
          <div class="panel-body form-grid sort-range-body">
            <div class="sort-range-summary">
              <span>Selected range</span><strong>{rangeLabel(sortRange)}</strong>
              <span aria-live="polite">
                {#if sortHasHiddenRows}
                  {selectedVisibleRows.toLocaleString()} visible · {selectedHiddenRows.toLocaleString()} hidden
                {:else}
                  {sortRowCount.toLocaleString()} data {sortRowCount === 1 ? 'row' : 'rows'} to sort
                {/if}
              </span>
            </div>
            <label class="check-row"><input type="checkbox" bind:checked={sortHeaders} disabled={gridChangeInProgress} /> My data has headers</label>
            <div class="sort-range-fields">
              <label>Sort by
                {#if sortColumns.length}
                  <select class="panel-input" bind:value={sortColumn} disabled={gridChangeInProgress}>
                    {#each sortColumns as col}
                      {@const header = sortHeaders && cellDisplays[cellKey(sortRange.startRow, col)]}
                      <option value={colLabel(col)}>{colLabel(col)}{header ? ` · ${header.slice(0, 64)}${header.length > 64 ? '…' : ''}` : ''}</option>
                    {/each}
                  </select>
                {:else}
                  <input class="panel-input" bind:value={sortColumn} disabled={gridChangeInProgress} maxlength="3" aria-label="Sort by" aria-describedby="sort-column-help" autocomplete="off" />
                  <small id="sort-column-help">Enter a column letter from {colLabel(sortRange.startCol)} to {colLabel(sortRange.endCol)}.</small>
                {/if}
              </label>
              <label>Order
                <select class="panel-input" bind:value={sortAscending} disabled={gridChangeInProgress}>
                  <option value={true}>Ascending</option><option value={false}>Descending</option>
                </select>
              </label>
            </div>
            {#if sortHasHiddenRows}
              <p class="sort-range-error" role="alert">{hiddenSortMessage}</p>
            {:else if sortTooLarge}
              <p class="sort-range-error" role="alert">Select at most {MAX_DENSE_SELECTION_CELLS.toLocaleString()} cells to sort.</p>
            {:else if sortRowCount < 2}
              <p class="panel-note">Select at least two data rows to sort.</p>
            {:else if !sortColumnValid}
              <p class="panel-note">Choose a column within the selected range.</p>
            {:else if sortDialogError}
              <p class="sort-range-error" role="alert">{sortDialogError}</p>
            {:else}
              <p class="panel-note">Only the selected columns move. Include every column that belongs to each record.</p>
            {/if}
            <div class="panel-actions">
              <button type="button" class="secondary-btn" disabled={gridChangeInProgress} onclick={closePanel}>Cancel</button>
              <button type="button" class="primary-btn" disabled={gridChangeInProgress || saveInProgress || sortHasHiddenRows || sortTooLarge || sortRowCount < 2 || !sortColumnValid} onclick={submitSortRange}>Sort</button>
            </div>
          </div>
        {:else if activePanel === 'duplicates'}
          <div class="panel-body form-grid sort-range-body">
            <div class="sort-range-summary">
              <span>Selected range</span><strong>{rangeLabel(duplicateRange)}</strong>
              <span>{duplicateRowCount.toLocaleString()} data {duplicateRowCount === 1 ? 'row' : 'rows'}</span>
            </div>
            <label class="check-row"><input type="checkbox" bind:checked={duplicateHeaders} onchange={resetDuplicatePreview} disabled={gridChangeInProgress} /> My data has headers</label>
            <label>Compare
              <select class="panel-input" bind:value={duplicateCompare} onchange={resetDuplicatePreview} disabled={gridChangeInProgress}>
                <option value="all">All selected columns</option>
                {#each duplicateColumns as col}
                  {@const header = duplicateHeaders && cellDisplays[cellKey(duplicateRange.startRow, col)]}
                  <option value={colLabel(col)}>{colLabel(col)}{header ? ` · ${header.slice(0, 64)}${header.length > 64 ? '…' : ''}` : ''}</option>
                {/each}
                <option value="custom">Choose columns by letter…</option>
              </select>
            </label>
            {#if duplicateCompare === 'custom'}
              <label>Column letters
                <input class="panel-input" bind:value={duplicateLetters} oninput={resetDuplicatePreview} disabled={gridChangeInProgress} autocomplete="off" aria-describedby="duplicate-column-help" />
                <small id="duplicate-column-help">Separate letters with commas. Use columns {colLabel(duplicateRange.startCol)} to {colLabel(duplicateRange.endCol)}.</small>
              </label>
            {/if}
            <p class="panel-note">The first match stays. All selected columns move together. Include the full record and leave out totals.</p>
            {#if duplicateWarning || duplicateError}
              <p class="sort-range-error" role="alert">{duplicateWarning || duplicateError}</p>
            {/if}
            <div aria-live="polite">
              {#if duplicatePreview}
                <p class="duplicate-preview">{duplicatePreview.count === 0 ? 'No duplicate rows found.' : `${duplicatePreview.count.toLocaleString()} duplicate row${duplicatePreview.count === 1 ? '' : 's'} will be removed.`}</p>
              {/if}
            </div>
            <div class="panel-actions">
              <button type="button" class="secondary-btn" onclick={closePanel}>Cancel</button>
              <button type="button" class="secondary-btn preview-btn" disabled={gridChangeInProgress || saveInProgress || !!duplicateWarning} onclick={() => submitDuplicates(false)}>Preview</button>
              <button type="button" class="primary-btn" disabled={gridChangeInProgress || saveInProgress || !!duplicateWarning || !duplicatePreview?.count} onclick={() => submitDuplicates(true)}>Remove duplicates</button>
            </div>
          </div>
        {:else if activePanel === 'functions'}
          <div class="panel-body">
            <input class="panel-input" type="search" bind:value={functionSearch} placeholder="Search functions by name or category" />
            <div class="function-list">
              {#each filteredFormulaFunctions as fn}
                <button type="button" class="function-row" onclick={() => insertFunction(fn.name)}>
                  <span class="function-name">{fn.name}</span>
                  <span>
                    <span class="function-category">{fn.category}</span>
                    <span class="function-syntax">{functionHelp(fn.name).syntax}</span>
                    <span class="function-description">{functionHelp(fn.name).description}</span>
                    <span class="function-example">{functionHelp(fn.name).example}</span>
                  </span>
                </button>
              {/each}
            </div>
          </div>
        {:else if activePanel === 'find'}
          {#key activeSheetStableId}
            <FindReplace
              bind:query={findQuery} bind:replacement={replaceValue} bind:matchCase={findMatchCase}
              selection={findRange} {hiddenRows} filtered={hiddenRowIndexes.length > 0}
              busy={gridChangeInProgress || sheetControlsPaused || saveInProgress}
              search={(args) => readForFind<FindMatch[]>('find_in_sheet_cmd', args)}
              preview={(args) => readForFind<FindPreview>('preview_replace_in_sheet', args)}
              apply={applyReplacement} select={jumpToResult}
            />
          {/key}
        {:else if activePanel === 'chart'}
          <div class="panel-body form-grid">
            <label>Title<input class="panel-input" bind:value={chartTitle} /></label>
            <label>Type
              <select class="panel-input" bind:value={chartType}>
                <option>Column</option>
                <option>Bar</option>
                <option>Line</option>
                <option>Area</option>
                <option>Pie</option>
                <option>Doughnut</option>
                <option>Scatter</option>
              </select>
            </label>
            <label>Label column
              <select class="panel-input" bind:value={chartXColumn}>
                {#each chartColumns as col}
                  <option value={String(col.col)}>{col.name || colLabel(col.col)}</option>
                {/each}
              </select>
            </label>
            <label>Value column
              <select class="panel-input" bind:value={chartYColumn} onchange={() => chartSeriesName = chartColumns.find((col) => String(col.col) === chartYColumn)?.name ?? chartSeriesName}>
                {#each chartColumns as col}
                  <option value={String(col.col)}>{col.name || colLabel(col.col)}</option>
                {/each}
              </select>
            </label>
            <label>Series name<input class="panel-input" bind:value={chartSeriesName} /></label>
            <label>Legend
              <select class="panel-input" bind:value={chartLegendPosition}>
                <option>Bottom</option>
                <option>Top</option>
                <option>Left</option>
                <option>Right</option>
                <option>None</option>
              </select>
            </label>
            <p class="panel-note">Uses the selected range as a table with headers. Current range: {rangeLabel(currentRange)}.</p>
            <div class="panel-actions">
              <button type="button" class="primary-btn" onclick={runChart}>Create Chart</button>
            </div>
            {#if chartSvg}
              <div class="chart-preview"><img src={"data:image/svg+xml;charset=utf-8," + encodeURIComponent(chartSvg)} alt="Chart preview" /></div>
            {:else if chartPreviewExists}
              <p class="panel-note">The saved chart preview is unavailable. Select its source range and create the chart again. If it exceeds a chart limit, use a smaller range or shorter labels.</p>
            {/if}
          </div>
        {:else if activePanel === 'pivot'}
          <div class="panel-body form-grid">
            <p class="panel-note">Builds a pivot sheet from the selected table. Current range: {rangeLabel(currentRange)}.</p>
            <label>Rows
              <select class="panel-input" bind:value={pivotRowColumn}>
                {#each pivotColumns as col}
                  <option value={String(col.col)}>{col.name || colLabel(col.col)}</option>
                {/each}
              </select>
            </label>
            <label>Columns
              <select class="panel-input" bind:value={pivotColumnColumn}>
                <option value="">None</option>
                {#each pivotColumns as col}
                  <option value={String(col.col)}>{col.name || colLabel(col.col)}</option>
                {/each}
              </select>
            </label>
            <label>Values
              <select class="panel-input" bind:value={pivotValueColumn}>
                {#each pivotColumns as col}
                  <option value={String(col.col)}>{col.name || colLabel(col.col)}</option>
                {/each}
              </select>
            </label>
            <label>Aggregation
              <select class="panel-input" bind:value={pivotAggregation}>
                <option>Sum</option>
                <option>Count</option>
                <option>Average</option>
                <option>Min</option>
                <option>Max</option>
                <option>Product</option>
              </select>
            </label>
            <label>Filter field
              <select class="panel-input" bind:value={pivotFilterColumn}>
                <option value="">None</option>
                {#each pivotColumns as col}
                  <option value={String(col.col)}>{col.name || colLabel(col.col)}</option>
                {/each}
              </select>
            </label>
            <label>Filter values<input class="panel-input" bind:value={pivotFilterValue} placeholder="Comma-separated values" /></label>
            <div class="chip-row">
              {#each pivotColumns as col}
                <span class="chip">{col.name || colLabel(col.col)}</span>
              {/each}
            </div>
            <div class="panel-actions">
              <button type="button" class="primary-btn" onclick={runPivotSheet}>Create Pivot Sheet</button>
            </div>
          </div>
        {:else if activePanel === 'validation'}
          <div class="panel-body form-grid">
            <label>Rule name<input class="panel-input" bind:value={validationRuleName} /></label>
            <label>Rule type
              <select class="panel-input" bind:value={validationType}>
                <option>WholeNumber</option>
                <option>Decimal</option>
                <option>TextLength</option>
                <option>List</option>
                <option>Date</option>
                <option>Time</option>
                <option>Custom</option>
              </select>
            </label>
            <label>Operator
              <select class="panel-input" bind:value={validationOperator}>
                <option>Between</option>
                <option>NotBetween</option>
                <option>Equal</option>
                <option>NotEqual</option>
                <option>GreaterThan</option>
                <option>LessThan</option>
                <option>GreaterThanOrEqual</option>
                <option>LessThanOrEqual</option>
              </select>
            </label>
            {#if validationType === 'List'}
              <label>Allowed values<input class="panel-input" bind:value={validationSource} placeholder="Open,Closed,Pending" /></label>
            {:else}
              <label>Value 1<input class="panel-input" bind:value={validationFormula1} /></label>
              <label>Value 2<input class="panel-input" bind:value={validationFormula2} /></label>
            {/if}
            <div class="panel-actions">
              <button type="button" class="primary-btn" onclick={runValidation}>Validate {rangeLabel(currentRange)}</button>
              <button type="button" class="secondary-btn" onclick={saveValidationRule}>Save Rule</button>
            </div>
            {#if validationRules.length > 0}
              <div class="rule-list">
                {#each validationRules as rule}
                  <div class="rule-row">
                    <button type="button" class="result-row" onclick={() => selectRange(rule.range)}>
                      <span>{rangeLabel(rule.range)}</span>
                      <span>{validationLabel(rule)}</span>
                    </button>
                    <button type="button" class="icon-btn small" onclick={() => removeValidationRule(rule.id)} aria-label="Remove validation rule">×</button>
                  </div>
                {/each}
              </div>
            {/if}
            <div class="result-list">
              {#each validationResults as result}
                <button type="button" class="result-row" onclick={() => jumpToResult(result)}>
                  <span>{cellKey(result.row, result.col)}</span>
                  <span>{result.error}</span>
                </button>
              {/each}
            </div>
          </div>
        {:else if activePanel === 'filter'}
          <div class="panel-body form-grid sort-range-body">
            <div class="sort-range-summary">
              <span>Selected range</span><strong>{rangeLabel(filterRange)}</strong>
              <span aria-live="polite">{filterSummary}</span>
            </div>
            <label class="check-row"><input type="checkbox" bind:checked={filterHasHeader} disabled={gridChangeInProgress} /> First row is headers</label>
            <div class="sort-range-fields">
              <label>Column
                {#if filterColumns.length}
                  <select class="panel-input" bind:value={filterColumn} disabled={gridChangeInProgress}>
                    {#each filterColumns as col}
                      {@const header = filterHasHeader && cellDisplays[cellKey(filterRange.startRow, col)]}
                      <option value={String(col)}>{colLabel(col)}{header ? ` · ${header.slice(0, 64)}${header.length > 64 ? '…' : ''}` : ''}</option>
                    {/each}
                  </select>
                {:else}
                  <input class="panel-input" bind:value={filterColumnLetter} disabled={gridChangeInProgress} maxlength="3" aria-label="Column" aria-describedby="filter-column-help" autocomplete="off" />
                  <small id="filter-column-help">Enter a column letter from {colLabel(filterRange.startCol)} to {colLabel(filterRange.endCol)}.</small>
                {/if}
              </label>
              <label>Condition
                <select class="panel-input" bind:value={filterCondition} disabled={gridChangeInProgress}>
                  {#each Object.entries(filterConditions) as [key, label]}
                    <option value={key}>{label}</option>
                  {/each}
                </select>
              </label>
            </div>
            {#if filterNeedsValue}
              <label>Value<input class="panel-input" bind:value={filterValue} placeholder="Filter value" disabled={gridChangeInProgress} aria-describedby={numericFilter ? 'filter-value-help' : undefined} /></label>
              {#if numericFilter}
                <p class="panel-note" id="filter-value-help">Enter a number without formatting. For 50%, enter 0.5.</p>
              {/if}
            {/if}
            {#if filterDialogError}<p class="sort-range-error" role="alert">{filterDialogError}</p>{/if}
            {#if activeFilterLabel}
              <p class="panel-note">Active filter: {activeFilterLabel}</p>
            {/if}
            <div class="panel-actions">
              <button type="button" class="secondary-btn" disabled={gridChangeInProgress || saveInProgress} onclick={() => submitFilter(true)}>Clear Filter</button>
              <button type="button" class="primary-btn" disabled={gridChangeInProgress || saveInProgress} onclick={() => submitFilter(false)}>Apply Filter</button>
            </div>
          </div>
        {:else if activePanel === 'namedRanges'}
          <div class="panel-body form-grid">
            <p class="panel-note">Current selection: {rangeLabel(currentRange)}.</p>
            <label>Name<input class="panel-input" bind:value={namedRangeName} placeholder="Revenue_Q1" /></label>
            <div class="panel-actions">
              <button type="button" class="primary-btn" onclick={addNamedRange}>Add Named Range</button>
            </div>
            {#if namedRanges.length > 0}
              <div class="rule-list">
                {#each namedRanges as named}
                  <div class="rule-row">
                    <button type="button" class="result-row" onclick={() => selectNamedRange(named)}>
                      <span>{named.name}</span>
                      <span>{rangeLabel(named.range)}</span>
                    </button>
                    <button type="button" class="secondary-btn" onclick={() => insertNamedRangeReference(named)}>Insert Ref</button>
                    <button type="button" class="icon-btn small" onclick={() => removeNamedRange(named.id)} aria-label="Remove named range">×</button>
                  </div>
                {/each}
              </div>
            {/if}
          </div>
        {:else if activePanel === 'structure'}
          <div class="panel-body form-grid">
            <p class="panel-note">Active cell: {cellKey(selectedRow, selectedCol)}. Row and column operations shift existing cells and are undoable.</p>
            <div class="panel-actions">
              <button type="button" class="primary-btn" onclick={insertRowAbove}>Insert Row Above</button>
              <button type="button" class="secondary-btn" onclick={deleteSelectedRow}>Delete Row</button>
              <button type="button" class="primary-btn" onclick={insertColumnLeft}>Insert Column Left</button>
              <button type="button" class="secondary-btn" onclick={deleteSelectedColumn}>Delete Column</button>
            </div>
            <div class="panel-actions">
              <button type="button" class="secondary-btn" onclick={freezePanesAtSelection}>Freeze Panes at Selection</button>
              <button type="button" class="secondary-btn" onclick={unfreezePanes}>Unfreeze Panes</button>
            </div>
            <p class="panel-note">Frozen rows: {frozenRowCount}. Frozen columns: {frozenColCount}.</p>
          </div>
        {:else if activePanel === 'templates'}
          <div class="panel-body form-grid">
            <p class="panel-note">Templates insert practical starter tables at the current selection.</p>
            <div class="template-grid">
              {#each STARTER_TEMPLATES as template}
                {@const overlapsFilter = templateOverlapsFilter(template.rows.length)}
                <button type="button" class="template-card" disabled={overlapsFilter} onclick={() => applyTemplate(template.id)}>
                  <span>{template.title}</span>
                  <small>{overlapsFilter ? 'This template would overwrite hidden rows. Use Clear Filter first.' : template.summary}</small>
                  <small>{template.rows.length} rows × {template.rows[0].length} columns</small>
                </button>
              {/each}
            </div>
          </div>
        {:else if activePanel === 'conditional'}
          <div class="panel-body form-grid">
            <label>Rule name<input class="panel-input" bind:value={conditionalRuleName} /></label>
            <label>Condition
              <select class="panel-input" bind:value={conditionalType}>
                <option>CellValue</option>
                <option>TextContains</option>
                <option>TextNotContains</option>
                <option>TextBeginsWith</option>
                <option>TextEndsWith</option>
                <option>Blanks</option>
                <option>NoBlanks</option>
                <option>Duplicate</option>
              </select>
            </label>
            <label>Operator
              <select class="panel-input" bind:value={conditionalOperator}>
                <option>GreaterThan</option>
                <option>LessThan</option>
                <option>Equal</option>
                <option>NotEqual</option>
                <option>Between</option>
                <option>NotBetween</option>
              </select>
            </label>
            <label>Value<input class="panel-input" bind:value={conditionalValue1} /></label>
            <label>Second value<input class="panel-input" bind:value={conditionalValue2} /></label>
            <label>Fill color<input class="panel-input" type="color" bind:value={conditionalFill} /></label>
            {#if selectedHiddenRows}
              <p class="sort-range-error" role="alert">Some selected rows are hidden. Use Clear Filter before creating a rule.</p>
            {/if}
            <div class="panel-actions">
              <button type="button" class="primary-btn" disabled={selectedHiddenRows > 0} onclick={applyConditionalFormat}>Save Live Rule</button>
            </div>
            <p class="panel-note">{conditionalMatches.length} current cell{conditionalMatches.length === 1 ? '' : 's'} match the last saved rule.</p>
            {#if conditionalRules.length > 0}
              <div class="rule-list">
                {#each conditionalRules as stored}
                  <div class="rule-row">
                    <button type="button" class="result-row" onclick={() => selectRange(tupleToRange(stored.rule.range))}>
                      <span>{rangeLabel(tupleToRange(stored.rule.range))}</span>
                      <span>{stored.label}: {stored.rule.condition_type}</span>
                    </button>
                    <button type="button" class="icon-btn small" onclick={() => removeConditionalRule(stored.id)} aria-label="Remove conditional rule">×</button>
                  </div>
                {/each}
              </div>
            {/if}
          </div>
        {:else if activePanel === 'print'}
          <div class="panel-body form-grid">
            <label>Page size
              <select class="panel-input" value={printPageSize} onchange={(event) => setPrintPageSize(event.currentTarget.value)}>
                <option>Letter</option>
                <option>A4</option>
                <option>A3</option>
                <option>Legal</option>
                <option>Tabloid</option>
              </select>
            </label>
            <label>Orientation
              <select class="panel-input" value={printOrientation} onchange={(event) => setPrintOrientation(event.currentTarget.value)}>
                <option>Portrait</option>
                <option>Landscape</option>
              </select>
            </label>
            <p class="panel-note">Print area uses the current selection when more than one cell is selected.</p>
            <div class="panel-actions">
              <button type="button" class="secondary-btn" onclick={updatePrintPreview}>Estimate Pages</button>
              <button type="button" class="primary-btn" onclick={handleExportPdf}>Export PDF</button>
            </div>
            {#if printPageCount !== null}
              <p class="panel-note">{printPageCount} page{printPageCount === 1 ? '' : 's'} estimated.</p>
            {/if}
          </div>
        {:else if activePanel === 'protection'}
          <div class="panel-body form-grid">
            <label>Password<input class="panel-input" type="password" bind:value={protectionPassword} /></label>
            <div class="panel-actions">
              <button type="button" class="primary-btn" onclick={() => setProtection(true)}>Protect Sheet</button>
              <button type="button" class="secondary-btn" onclick={() => setProtection(false)}>Unprotect Sheet</button>
            </div>
            <div class="panel-actions">
              <button type="button" class="secondary-btn" onclick={() => setRangeLock(true)}>Lock {rangeLabel(currentRange)}</button>
              <button type="button" class="secondary-btn" onclick={() => setRangeLock(false)}>Unlock {rangeLabel(currentRange)}</button>
            </div>
          </div>
        {:else if activePanel === 'comment'}
          <div class="panel-body form-grid">
            <p class="panel-note">Selected cell: {cellKey(selectedRow, selectedCol)}</p>
            <label>Author<input class="panel-input" bind:value={commentAuthor} /></label>
            <label>Comment<textarea class="panel-input" bind:value={commentText}></textarea></label>
            <div class="panel-actions">
              <button type="button" class="primary-btn" onclick={saveComment}>Save Comment</button>
              <button type="button" class="secondary-btn" onclick={removeCurrentComment}>Remove</button>
            </div>
            <div class="result-list">
              {#each allComments as comment}
                <button type="button" class="result-row" onclick={() => jumpToResult(comment)}>
                  <span>{cellKey(comment.row, comment.col)}</span>
                  <span>{comment.text}</span>
                </button>
              {/each}
            </div>
          </div>
        {:else if activePanel === 'goalSeek'}
          <div class="panel-body form-grid">
            <label>Formula cell<input class="panel-input" bind:value={goalSeekTargetCell} placeholder="B1" /></label>
            <label>Target value<input class="panel-input" bind:value={goalSeekTargetValue} placeholder="100" /></label>
            <label>Changing cell<input class="panel-input" bind:value={goalSeekInputCell} placeholder="A1" /></label>
            <div class="panel-actions">
              <button type="button" class="primary-btn" onclick={runGoalSeek}>Run Goal Seek</button>
            </div>
            {#if goalSeekResult}
              <p class="panel-note">
                {goalSeekResult.success ? 'Solved' : 'Not solved'} after {goalSeekResult.iterations} iterations.
                Input {formatStat(goalSeekResult.input_value)}, achieved {formatStat(goalSeekResult.achieved_value)}.
              </p>
            {/if}
          </div>
        {:else if activePanel === 'shortcuts'}
          <div class="panel-body shortcut-grid">
            <span>Ctrl+Z</span><span>Undo</span>
            <span>Ctrl+Y</span><span>Redo</span>
            <span>Ctrl+C / X / V</span><span>Copy, cut, paste</span>
            <span>Ctrl+B / I / U</span><span>Bold, italic, underline</span>
            <span>Ctrl+F</span><span>Find and replace</span>
            <span>Ctrl+G / F5</span><span>Go to cell or range</span>
            <span>Home / Ctrl+Home</span><span>Start of row or sheet</span>
            <span>Page Up / Page Down</span><span>Move by one viewport</span>
            <span>Delete</span><span>Clear selection</span>
            <span>F2</span><span>Edit active cell</span>
          </div>
        {:else if activePanel === 'storage'}
          <div class="panel-body form-grid">
            <label>Crash recovery delay
              <select class="panel-input" value={String(autosaveDelay)} onchange={(event) => updateAutosaveDelay(event.currentTarget.value)}>
                <option value="750">0.75 seconds</option>
                <option value="2000">2 seconds</option>
                <option value="5000">5 seconds</option>
                <option value="15000">15 seconds</option>
              </select>
            </label>
            <p class="panel-note">Crash recoveries protect unsaved edits. Native backups are separate saved-workbook copies, rotated to five per document after successful saves.</p>
            <div class="panel-actions">
              <button type="button" class="secondary-btn" onclick={refreshStorageManager}>Refresh</button>
              <button type="button" class="primary-btn" onclick={createBackupNow} disabled={!currentFilePath}>Back Up Now</button>
            </div>
            <p class="panel-note">Back Up Now copies the last saved native workbook. Save current edits first if they should be included.</p>
            <h3>Crash recoveries</h3>
            {#if recoveryEntries.length === 0}
              <p class="panel-note">No crash recovery snapshots are retained.</p>
            {:else}
              <div class="result-list">
                {#each recoveryEntries as entry}
                  <div class="rule-row">
                    <button type="button" class="result-row" onclick={() => inspectRecovery(entry)}>
                      <span>{new Date(entry.modified_millis).toLocaleString()}</span>
                      <span>{formatStorageSize(entry.size_bytes)}</span>
                    </button>
                    <button type="button" class="secondary-btn" onclick={() => restoreManagedRecovery(entry)}>Restore</button>
                    <button type="button" class="icon-btn small" onclick={() => deleteManagedRecovery(entry)} aria-label="Delete recovery">×</button>
                  </div>
                {/each}
              </div>
            {/if}
            <h3>Saved-workbook backups</h3>
            {#if backupEntries.length === 0}
              <p class="panel-note">No native backups are retained yet. Save a .900sheets workbook to create one.</p>
            {:else}
              <div class="result-list">
                {#each backupEntries as entry}
                  <div class="rule-row">
                    <button type="button" class="result-row" onclick={() => inspectBackup(entry)}>
                      <span>{entry.document_name}</span>
                      <span>{new Date(entry.created_millis).toLocaleString()} · {formatStorageSize(entry.size_bytes)}</span>
                    </button>
                    <button type="button" class="secondary-btn" onclick={() => restoreManagedBackup(entry)}>Restore copy</button>
                    <button type="button" class="icon-btn small" onclick={() => deleteManagedBackup(entry)} aria-label="Delete backup">×</button>
                  </div>
                {/each}
              </div>
            {/if}
            {#if storageInspection}
              <div class="panel-note" role="status">
                <strong>{storageInspectionKind === 'recovery' ? 'Recovery' : 'Backup'} inspection:</strong>
                {storageInspection.sheets.length} sheet{storageInspection.sheets.length === 1 ? '' : 's'}:
                {storageInspection.sheets.map((sheet) => sheet.name).join(', ')}.
                Inspection does not change the open workbook.
              </div>
            {/if}
          </div>
        {:else if activePanel === 'locale'}
          <div class="panel-body form-grid">
            <label>{translate(locale, 'language')}
              <select
                class="panel-input"
                aria-label={translate(locale, 'language')}
                value={locale}
                onchange={(event) => updateLocale(event.currentTarget.value)}
              >
                {#each APP_LOCALES as option}
                  <option value={option.code}>{option.label}</option>
                {/each}
              </select>
            </label>
            <p class="panel-note">English, Swedish, and Spanish are verified for grid navigation and core accessibility labels. Workbook content is never translated.</p>
          </div>
        {:else if activePanel === 'about'}
          <div class="panel-body">
            <p class="panel-note">Version 0.5.0</p>
            <p class="panel-note">900Sheets is a local-first spreadsheet editor from 900 Labs. It works without an account or subscription and keeps workbook processing on your computer.</p>
            <p class="panel-note">900 Labs builds enterprise-grade open-source tools for people and communities priced out of modern software, especially in developing economies. 900Sheets is part of that work.</p>
            <p class="panel-note">Create or edit a workbook in the grid, use cross-sheet formulas when needed, then choose File &gt; Save Workbook to keep an editable .900sheets file. Open XLSX or JSON as a replacement workbook, import CSV into the active sheet, and use export commands for exchange files. Unsaved edits receive local recovery snapshots.</p>
            <div class="chip-row">
              <span class="chip">Tauri</span>
              <span class="chip">Svelte</span>
              <span class="chip">Rust engine</span>
              <span class="chip">Offline-first</span>
            </div>
          </div>
        {/if}
      </div>
    </div>
  {/if}
</div>
