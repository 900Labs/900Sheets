//! Find and Replace for the active sheet, with read-only previews and atomic edits.
use super::{
    dependency_graphs_for_workbook, history_size, metadata_with_backend_sheet_states, AppState,
    CellKey, CellValue, DependencyGraph, FrontendValidationRule, HiddenRows, HistoryCells,
    HistoryOperation, HistoryRecord, Mutex, ReplacementPlan, Sheet, SheetComments, SheetProtection,
    Workbook, MAX_TRACKED_VALUE_EDITS, MAX_TRANSACTION_BYTES, MAX_TRANSACTION_CELLS,
};
use serde::Deserialize;
use sheets_core::data_tools::{
    find_in_sheet_where, ReplaceAllLimitError, Replacement, SearchResult,
};
use sheets_core::index_to_cell_address;
use sheets_validation::{DataValidation, ValidationOperator, ValidationType};
use tauri::State;

#[cfg(test)]
mod tests;

#[derive(Clone, Copy, Default, serde::Deserialize)]
#[serde(deny_unknown_fields)]
pub(super) struct FindScope {
    #[serde(deserialize_with = "serde::Deserialize::deserialize")]
    range: Option<[u32; 4]>,
    visible_only: bool,
}

impl FindScope {
    fn validate(self, sheet: &Sheet) -> Result<(), String> {
        if let Some([first_row, first_col, last_row, last_col]) = self.range {
            if first_row > last_row || first_col > last_col || !sheet.in_bounds(last_row, last_col)
            {
                return Err("The Find and Replace range is outside the sheet or reversed.".into());
            }
        }
        Ok(())
    }

    fn includes(self, row: u32, col: u32, hidden: impl Fn(u32) -> bool) -> bool {
        self.range
            .is_none_or(|[first_row, first_col, last_row, last_col]| {
                (first_row..=last_row).contains(&row) && (first_col..=last_col).contains(&col)
            })
            && (!self.visible_only || !hidden(row))
    }
}

fn lookup_find_sheet<'a>(
    workbook: &'a Workbook,
    sheet_id: u32,
    stable_id: &str,
    scope: FindScope,
) -> Result<&'a Sheet, String> {
    let sheet = workbook
        .sheet(sheet_id as usize)
        .ok_or_else(|| format!("Sheet {sheet_id} not found"))?;
    if sheet.stable_id().to_string() != stable_id {
        return Err("The Find and Replace sheet has changed. Search again.".into());
    }
    scope.validate(sheet)?;
    Ok(sheet)
}

fn validate_find_hidden_rows(sheet: &Sheet, hidden_rows: &[u32]) -> Result<(), String> {
    if hidden_rows.windows(2).any(|pair| pair[0] >= pair[1])
        || hidden_rows
            .last()
            .is_some_and(|row| !sheet.in_bounds(*row, 0))
    {
        return Err("The Find and Replace hidden rows are invalid.".into());
    }
    Ok(())
}

#[tauri::command(async)]
pub(super) fn find_in_sheet_cmd(
    sheet_id: u32,
    sheet_stable_id: String,
    query: String,
    match_case: bool,
    scope: FindScope,
    hidden_rows: Vec<u32>,
    state: State<AppState>,
) -> Result<Vec<SearchResult>, String> {
    find_in_workbook(
        state.inner(),
        sheet_id,
        &sheet_stable_id,
        &query,
        match_case,
        scope,
        &hidden_rows,
    )
}

fn find_in_workbook(
    state: &AppState,
    sheet_id: u32,
    stable_id: &str,
    query: &str,
    match_case: bool,
    scope: FindScope,
    hidden_rows: &[u32],
) -> Result<Vec<SearchResult>, String> {
    let workbook = state.workbook.lock().map_err(|error| error.to_string())?;
    let sheet = lookup_find_sheet(&workbook, sheet_id, stable_id, scope)?;
    validate_find_hidden_rows(sheet, hidden_rows)?;
    if query.is_empty() {
        return Ok(Vec::new());
    }
    Ok(find_in_sheet_where(sheet, query, match_case, |row, col| {
        scope.includes(row, col, |row| hidden_rows.binary_search(&row).is_ok())
    }))
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, serde::Deserialize, serde::Serialize)]
#[serde(deny_unknown_fields)]
pub(super) struct ReplaceCounts {
    count: usize,
    hidden_count: usize,
}

#[derive(serde::Deserialize)]
#[serde(deny_unknown_fields)]
pub(super) struct ReplaceTarget {
    row: u32,
    col: u32,
    expected_text: String,
}

struct ReplaceRequest<'a> {
    sheet_id: u32,
    stable_id: &'a str,
    find: &'a str,
    replace: &'a str,
    match_case: bool,
    scope: FindScope,
}

struct PlanError(String);

impl From<ReplaceAllLimitError> for PlanError {
    fn from(error: ReplaceAllLimitError) -> Self {
        Self(
            match error {
                ReplaceAllLimitError::Cells => {
                    "Operation exceeds the bounded undo coordinate budget"
                }
                ReplaceAllLimitError::Bytes => "Operation exceeds the bounded undo history budget",
            }
            .into(),
        )
    }
}

impl ReplaceRequest<'_> {
    fn plan(
        &self,
        sheet: &Sheet,
        metadata: &serde_json::Value,
        hidden: impl Fn(u32) -> bool,
        target: Option<&ReplaceTarget>,
        max_cells: usize,
        max_bytes: usize,
    ) -> Result<ReplacementPlan, String> {
        let replacement =
            Replacement::new(self.find, self.replace, self.match_case, target.is_some());
        let rules = replacement_rules(sheet, metadata)?;
        let validate = |row, col, input: &str| {
            for rule in &rules {
                let (r1, c1, r2, c2) = rule.range.tuple();
                if (r1.min(r2)..=r1.max(r2)).contains(&row)
                    && (c1.min(c2)..=c1.max(c2)).contains(&col)
                {
                    check_replacement_value(&rule.validation, input).map_err(|message| {
                        let address = index_to_cell_address(row, col);
                        PlanError(format!(
                            "{address} violates a data validation rule: {message}"
                        ))
                    })?;
                }
            }
            Ok::<_, PlanError>(())
        };
        let plan = if let Some(target) = target {
            let (row, col) = (target.row, target.col);
            if !sheet.in_bounds(row, col) || !self.scope.includes(row, col, &hidden) {
                return Err("The replacement target is outside the current search scope.".into());
            }
            let cell = sheet
                .cell(row, col)
                .filter(|cell| cell.raw == target.expected_text)
                .ok_or("The replacement target has changed. Search again.")?;
            replacement.plan_checked([((row, col), cell)], max_cells, max_bytes, validate)
        } else {
            replacement.plan_checked(
                sheet
                    .iter_cells()
                    .filter(|((row, col), _)| self.scope.includes(*row, *col, &hidden)),
                max_cells,
                max_bytes,
                validate,
            )
        };
        let plan = plan.map_err(|error| error.0)?;
        if target.is_some() && plan.matched == 0 {
            return Err("The replacement target no longer matches. Search again.".into());
        }
        Ok(plan)
    }
}

fn replacement_counts(plan: &ReplacementPlan, hidden: impl Fn(u32) -> bool) -> ReplaceCounts {
    ReplaceCounts {
        count: plan.changes.len(),
        hidden_count: plan
            .changes
            .iter()
            .filter(|((row, _), _)| hidden(*row))
            .count(),
    }
}

#[tauri::command(async)]
#[allow(clippy::too_many_arguments)]
pub(super) fn preview_replace_in_sheet(
    sheet_id: u32,
    sheet_stable_id: String,
    find: String,
    replace: String,
    match_case: bool,
    scope: FindScope,
    hidden_rows: Vec<u32>,
    metadata: serde_json::Value,
    state: State<AppState>,
    comments: State<'_, Mutex<SheetComments>>,
) -> Result<ReplaceCounts, String> {
    preview_replacement(
        state.inner(),
        &ReplaceRequest {
            sheet_id,
            stable_id: &sheet_stable_id,
            find: &find,
            replace: &replace,
            match_case,
            scope,
        },
        &hidden_rows,
        &metadata,
        comments.inner(),
        MAX_TRANSACTION_BYTES,
    )
}

fn preview_replacement(
    state: &AppState,
    request: &ReplaceRequest<'_>,
    hidden_rows: &[u32],
    metadata: &serde_json::Value,
    comments: &Mutex<SheetComments>,
    max_bytes: usize,
) -> Result<ReplaceCounts, String> {
    let workbook = state.workbook.lock().map_err(|error| error.to_string())?;
    let sheet = lookup_find_sheet(
        &workbook,
        request.sheet_id,
        request.stable_id,
        request.scope,
    )?;
    let protections = state
        .protections
        .lock()
        .map_err(|error| error.to_string())?;
    check_replace_protection(&protections, request.sheet_id)?;
    validate_find_hidden_rows(sheet, hidden_rows)?;
    if request.find.is_empty() {
        return Ok(ReplaceCounts::default());
    }
    let hidden = |row| hidden_rows.binary_search(&row).is_ok();
    let plan = request.plan(
        sheet,
        metadata,
        hidden,
        None,
        MAX_TRANSACTION_CELLS,
        max_bytes,
    )?;
    if plan.changes.is_empty() {
        return Ok(ReplaceCounts::default());
    }

    let backend_state = {
        let cell_locks = state.cell_locks.lock().map_err(|error| error.to_string())?;
        let comments = comments.lock().map_err(|error| error.to_string())?;
        metadata_with_backend_sheet_states(
            &workbook,
            serde_json::json!({}),
            &comments,
            &protections,
            &cell_locks,
        )?
    };
    drop(protections);
    // Replacement changes only values. The same frontend and backend metadata
    // are recorded on both sides of the transaction.
    history_size(
        &HistoryRecord {
            operations: [HistoryOperation::Cells {
                values: HistoryCells::Replacement(sheet, &plan),
            }],
            metadata_before: metadata,
            metadata_after: metadata,
            backend_state_before: &backend_state,
            backend_state_after: &backend_state,
        },
        max_bytes,
    )?;
    replacement_formula_graph(&workbook, sheet, request.sheet_id, &plan)?;
    Ok(replacement_counts(&plan, hidden))
}

fn replacement_rules(
    sheet: &Sheet,
    metadata: &serde_json::Value,
) -> Result<Vec<FrontendValidationRule>, String> {
    let Some(stored_rules) = metadata
        .get("sheet_states")
        .and_then(|states| states.get(sheet.stable_id().to_string()))
        .and_then(|state| state.get("validationRules"))
    else {
        return Ok(Vec::new());
    };
    Vec::<FrontendValidationRule>::deserialize(stored_rules)
        .map_err(|_| "The sheet has invalid data validation rules.".to_string())
}

// Match the editor's validation for literal inputs, including UTF-16 text length.
fn check_replacement_value(validation: &DataValidation, value: &str) -> Result<(), String> {
    let trimmed = trim_editor_input(value);
    if trimmed.is_empty() {
        return if validation.allow_blank {
            Ok(())
        } else {
            Err("Value is required".into())
        };
    }

    let measured = match validation.validation_type {
        ValidationType::List => {
            let source = validation.source.as_deref().unwrap_or_default();
            if source.starts_with('=') {
                return Ok(());
            }
            let input = trimmed.to_lowercase();
            if source
                .split(',')
                .map(trim_editor_input)
                .any(|entry| !entry.is_empty() && entry.to_lowercase() == input)
            {
                return Ok(());
            }
            return Err("Value must be one of the allowed list entries".into());
        }
        ValidationType::Custom => return Ok(()),
        ValidationType::TextLength => value.encode_utf16().count() as f64,
        _ => {
            let number = editor_number(trimmed);
            if !number.is_finite() {
                return Err("Value must be numeric".into());
            }
            if validation.validation_type == ValidationType::WholeNumber && number.fract() != 0.0 {
                return Err("Value must be a whole number".into());
            }
            number
        }
    };
    let first = validation
        .formula1
        .as_deref()
        .filter(|s| !s.is_empty())
        .map(editor_number);
    let second = validation
        .formula2
        .as_deref()
        .filter(|s| !s.is_empty())
        .map(editor_number);
    let between = || {
        first.is_none_or(|bound| measured >= bound) && second.is_none_or(|bound| measured <= bound)
    };
    let passes = match validation.operator {
        ValidationOperator::Between => between(),
        ValidationOperator::NotBetween => !between(),
        ValidationOperator::Equal => first.is_none_or(|bound| measured == bound),
        ValidationOperator::NotEqual => first.is_none_or(|bound| measured != bound),
        ValidationOperator::GreaterThan => first.is_none_or(|bound| measured > bound),
        ValidationOperator::LessThan => first.is_none_or(|bound| measured < bound),
        ValidationOperator::GreaterThanOrEqual => first.is_none_or(|bound| measured >= bound),
        ValidationOperator::LessThanOrEqual => first.is_none_or(|bound| measured <= bound),
    };
    if passes {
        Ok(())
    } else {
        Err(format!(
            "Value does not satisfy {:?} {:?}",
            validation.validation_type, validation.operator
        ))
    }
}

fn trim_editor_input(value: &str) -> &str {
    // JavaScript trim includes the byte-order mark and excludes NEL.
    value.trim_matches(|ch: char| (ch.is_whitespace() && ch != '\u{0085}') || ch == '\u{feff}')
}

fn editor_number(value: &str) -> f64 {
    let value = trim_editor_input(value);
    let radix = match value.as_bytes() {
        [] => return 0.0,
        [b'0', b'x' | b'X', _, ..] => 16,
        [b'0', b'o' | b'O', _, ..] => 8,
        [b'0', b'b' | b'B', _, ..] => 2,
        _ => {
            return match value {
                "Infinity" | "+Infinity" => f64::INFINITY,
                "-Infinity" => f64::NEG_INFINITY,
                _ if value.trim_start_matches(['+', '-']).starts_with(['i', 'I']) => f64::NAN,
                _ => value.parse().unwrap_or(f64::NAN),
            }
        }
    };
    value[2..]
        .chars()
        .try_fold(0.0, |number, ch| {
            ch.to_digit(radix)
                .map(|digit| number * f64::from(radix) + f64::from(digit))
        })
        .unwrap_or(f64::NAN)
}

// A plain-value replacement leaves the formula graph valid. Rebuild the graph against
// a candidate only if the plan edits formulas, so a failed validation cannot stage changes.
fn replacement_formula_graph(
    workbook: &Workbook,
    sheet: &Sheet,
    sheet_id: u32,
    plan: &ReplacementPlan,
) -> Result<Option<DependencyGraph>, String> {
    if !plan.changes.iter().any(|((row, col), new_cell)| {
        new_cell.is_formula() || sheet.cell(*row, *col).is_some_and(CellValue::is_formula)
    }) {
        return Ok(None);
    }
    let mut candidate = workbook.clone();
    let sheet = candidate
        .sheet_mut(sheet_id as usize)
        .expect("validated sheet");
    for ((row, col), cell) in &plan.changes {
        sheet.set_cell(*row, *col, cell.clone());
    }
    dependency_graphs_for_workbook(&candidate).map(Some)
}

#[tauri::command(async)]
#[allow(clippy::too_many_arguments)]
pub(super) fn replace_in_sheet_cmd(
    sheet_id: u32,
    sheet_stable_id: String,
    find: String,
    replace: String,
    match_case: bool,
    scope: FindScope,
    expected: Option<ReplaceCounts>,
    target: Option<ReplaceTarget>,
    state: State<AppState>,
) -> Result<usize, String> {
    let mode = match (expected, target.as_ref()) {
        (Some(expected), None) => ReplaceMode::All(expected),
        (None, Some(target)) => ReplaceMode::Next(target),
        _ => {
            return Err(
                "Confirm a replacement preview or choose a single replacement target.".into(),
            )
        }
    };
    replace_in_transaction(
        state.inner(),
        &ReplaceRequest {
            sheet_id,
            stable_id: &sheet_stable_id,
            find: &find,
            replace: &replace,
            match_case,
            scope,
        },
        mode,
        MAX_TRANSACTION_CELLS,
        MAX_TRANSACTION_BYTES,
    )
}

enum ReplaceMode<'a> {
    All(ReplaceCounts),
    Next(&'a ReplaceTarget),
}

fn check_replace_protection(protections: &[SheetProtection], sheet_id: u32) -> Result<(), String> {
    if protections
        .get(sheet_id as usize)
        .is_some_and(|protection| protection.protected)
    {
        return Err(format!("Sheet {sheet_id} is protected"));
    }
    Ok(())
}

fn replace_in_transaction(
    state: &AppState,
    request: &ReplaceRequest<'_>,
    mode: ReplaceMode<'_>,
    max_cells: usize,
    max_bytes: usize,
) -> Result<usize, String> {
    let mut history = state.history.lock().map_err(|error| error.to_string())?;
    let pending = history
        .pending
        .as_mut()
        .ok_or_else(|| "Mutating command requires an active workbook transaction".to_string())?;
    let sheet_id = request.sheet_id;
    let sheet = lookup_find_sheet(
        &pending.workbook,
        sheet_id,
        request.stable_id,
        request.scope,
    )?;
    check_replace_protection(&pending.protections, sheet_id)?;
    if request.find.is_empty() {
        return match mode {
            ReplaceMode::All(expected) if expected == ReplaceCounts::default() => Ok(0),
            _ => Err("Enter a non-empty search before replacing.".into()),
        };
    }
    let hidden_rows = HiddenRows::for_sheet(pending, sheet);
    let hidden = |row| hidden_rows.contains(row);
    let target = match mode {
        ReplaceMode::All(_) => None,
        ReplaceMode::Next(target) => Some(target),
    };
    let plan = request.plan(
        sheet,
        &pending.metadata_before,
        hidden,
        target,
        max_cells,
        max_bytes,
    )?;
    let counts = replacement_counts(&plan, hidden);
    if let ReplaceMode::All(expected) = mode {
        if expected != counts {
            return Err("The replacement preview has changed. Preview the changes again.".into());
        }
    }
    if counts.count == 0 {
        return Ok(0);
    }
    history_size(&HistoryCells::Replacement(sheet, &plan), max_bytes)?;
    if let Some(graph) = replacement_formula_graph(&pending.workbook, sheet, sheet_id, &plan)? {
        pending.dep_graph = graph;
        pending.value_edit_keys = None;
    } else if let Some(keys) = pending.value_edit_keys.as_mut() {
        if keys.len() + counts.count <= MAX_TRACKED_VALUE_EDITS {
            keys.extend(
                plan.changes
                    .iter()
                    .map(|((row, col), _)| CellKey::new(sheet.stable_id(), *row, *col)),
            );
        } else {
            pending.value_edit_keys = None;
        }
    }
    let sheet = pending
        .workbook
        .sheet_mut(sheet_id as usize)
        .expect("validated sheet");
    for ((row, col), cell) in plan.changes {
        sheet.set_cell(row, col, cell);
    }
    Ok(counts.count)
}
