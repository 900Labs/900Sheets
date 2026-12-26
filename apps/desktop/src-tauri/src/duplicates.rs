use super::{
    bounded_range_cells, dependency_graphs_for_workbook, AppState, CellValue, HashSet, Sheet,
    SheetProtection, SortRange, Workbook,
};
use sheets_core::cell::CellType;
use sheets_core::data_tools::SortBlock;
use sheets_formula::sort::rebase_compacted_formula;
use tauri::State;

const OPERATION: &str = "Remove duplicates";

#[derive(serde::Deserialize)]
pub(super) struct DuplicateRange {
    pub(super) start_row: u32,
    pub(super) end_row: u32,
    pub(super) start_col: u32,
    pub(super) end_col: u32,
    pub(super) key_columns: Vec<u32>,
}

#[derive(Eq, Hash, PartialEq)]
enum DuplicateKey<'a> {
    Empty,
    Text(String),
    Number(u64),
    Boolean(bool),
    Formula(&'a str),
    Error(&'a str),
    InvalidNumber(&'a str),
    InvalidBoolean(&'a str),
}

fn duplicate_key(cell: Option<&CellValue>) -> DuplicateKey<'_> {
    let Some(cell) = cell else {
        return DuplicateKey::Empty;
    };
    match cell.cell_type {
        CellType::Empty => DuplicateKey::Empty,
        CellType::Text => DuplicateKey::Text(cell.raw.trim().to_lowercase()),
        CellType::Number => match cell.raw.parse::<f64>() {
            Ok(number) if number.is_finite() => {
                DuplicateKey::Number(if number == 0.0 { 0 } else { number.to_bits() })
            }
            _ => DuplicateKey::InvalidNumber(&cell.raw),
        },
        CellType::Boolean if cell.raw.eq_ignore_ascii_case("true") => DuplicateKey::Boolean(true),
        CellType::Boolean if cell.raw.eq_ignore_ascii_case("false") => DuplicateKey::Boolean(false),
        CellType::Boolean => DuplicateKey::InvalidBoolean(&cell.raw),
        CellType::Formula => DuplicateKey::Formula(&cell.raw),
        CellType::Error => DuplicateKey::Error(&cell.raw),
    }
}

impl DuplicateRange {
    fn validate_sheet<'a>(
        &self,
        workbook: &'a Workbook,
        sheet_id: u32,
        sheet_stable_id: &str,
    ) -> Result<&'a Sheet, String> {
        let sheet = workbook
            .sheet(sheet_id as usize)
            .ok_or_else(|| format!("Sheet {sheet_id} not found"))?;
        if sheet.stable_id().to_string() != sheet_stable_id {
            return Err("The selected sheet has changed. Select the range again.".into());
        }
        bounded_range_cells(
            sheet,
            (self.start_row, self.start_col, self.end_row, self.end_col),
            OPERATION,
        )?;
        let mut keys = HashSet::new();
        for &col in &self.key_columns {
            if !(self.start_col..=self.end_col).contains(&col) {
                return Err("A key column is outside the selected range.".into());
            }
            if !keys.insert(col) {
                return Err("Each key column must be selected only once.".into());
            }
        }
        Ok(sheet)
    }

    fn plan(&self, sheet: &Sheet) -> (u32, Vec<u32>) {
        // Blank space below the records has no duplicate rows to remove. A
        // blank row within the records, or one with a direct format, still counts.
        let Some(last_record) = (self.start_row..=self.end_row).rev().find(|&row| {
            (self.start_col..=self.end_col)
                .any(|col| sheet.cell(row, col).is_some() || sheet.get_format(row, col).is_some())
        }) else {
            return (0, Vec::new());
        };
        let all_columns;
        let columns = if self.key_columns.is_empty() {
            all_columns = (self.start_col..=self.end_col).collect::<Vec<_>>();
            &all_columns
        } else {
            &self.key_columns
        };
        let row_count = last_record - self.start_row + 1;
        let mut seen = HashSet::with_capacity(row_count as usize);
        let kept: Vec<_> = (self.start_row..=last_record)
            .filter(|&row| {
                let key: Vec<_> = columns
                    .iter()
                    .map(|&col| duplicate_key(sheet.cell(row, col)))
                    .collect();
                seen.insert(key)
            })
            .collect();
        (row_count - kept.len() as u32, kept)
    }

    fn compact(&self, original: &Sheet, candidate: &mut Sheet, kept: &[u32]) -> Result<(), String> {
        let selection = SortRange {
            start_row: self.start_row,
            end_row: self.end_row,
            start_col: self.start_col,
            end_col: self.end_col,
            sort_col: self.start_col,
        };
        let mut target = self.start_row;
        for run in kept.chunk_by(|a, b| *a + 1 == *b) {
            let block = SortBlock {
                selection,
                first_row: run[0],
                last_row: run[run.len() - 1],
                row_delta: i64::from(target) - i64::from(run[0]),
            };
            for &source in run {
                for col in self.start_col..=self.end_col {
                    let cell = original.cell(source, col);
                    // Validate stationary formulas too, because their inputs can still move.
                    let formula = cell
                        .filter(|cell| cell.is_formula())
                        .map(|cell| {
                            rebase_compacted_formula(&cell.raw, block, original.name()).map_err(
                                |error| {
                                    let address = sheets_core::index_to_cell_address(source, col);
                                    format!("Cannot remove duplicates at {address}. {error}")
                                },
                            )
                        })
                        .transpose()?;
                    if source != target {
                        candidate.clear_cell(target, col);
                        if let Some(cell) = cell {
                            let mut value = cell.clone();
                            if let Some(raw) = formula {
                                value.raw = raw;
                            }
                            candidate.set_cell(target, col, value);
                        }
                        if let Some(format) = original.get_format(source, col) {
                            candidate.set_format(target, col, format.clone());
                        }
                    }
                }
                target += 1;
            }
        }
        for row in target..=self.end_row {
            for col in self.start_col..=self.end_col {
                candidate.clear_cell(row, col);
            }
        }
        Ok(())
    }
}

#[tauri::command(async)]
pub(super) fn remove_duplicates(
    sheet_id: u32,
    sheet_stable_id: String,
    range: DuplicateRange,
    expected_count: u32,
    state: State<AppState>,
) -> Result<u32, String> {
    remove_duplicates_inner(
        sheet_id,
        &sheet_stable_id,
        range,
        expected_count,
        state.inner(),
    )
}

pub(super) fn remove_duplicates_inner(
    sheet_id: u32,
    sheet_stable_id: &str,
    range: DuplicateRange,
    expected_count: u32,
    state: &AppState,
) -> Result<u32, String> {
    let mut history = state.history.lock().map_err(|error| error.to_string())?;
    let pending = history
        .pending
        .as_mut()
        .ok_or_else(|| "Mutating command requires an active workbook transaction".to_string())?;
    let sheet = range.validate_sheet(&pending.workbook, sheet_id, sheet_stable_id)?;
    ensure_unprotected(&pending.protections, sheet_id)?;
    let (count, kept) = range.plan(sheet);
    if expected_count != count {
        return Err("The duplicate count has changed. Preview the range again.".into());
    }
    if count == 0 {
        return Ok(0);
    }
    let mut candidate = pending.workbook.clone();
    let target = candidate
        .sheet_mut(sheet_id as usize)
        .ok_or_else(|| format!("Sheet {sheet_id} not found"))?;
    range.compact(sheet, target, &kept)?;
    let graph = dependency_graphs_for_workbook(&candidate)?;
    pending.workbook = candidate;
    pending.dep_graph = graph;
    pending.value_edit_keys = None;
    Ok(count)
}

#[tauri::command(async)]
pub(super) fn preview_duplicates(
    sheet_id: u32,
    sheet_stable_id: String,
    range: DuplicateRange,
    state: State<AppState>,
) -> Result<u32, String> {
    preview_duplicates_inner(sheet_id, &sheet_stable_id, range, state.inner())
}

pub(super) fn preview_duplicates_inner(
    sheet_id: u32,
    sheet_stable_id: &str,
    range: DuplicateRange,
    state: &AppState,
) -> Result<u32, String> {
    let workbook = state.workbook.lock().map_err(|error| error.to_string())?;
    let sheet = range.validate_sheet(&workbook, sheet_id, sheet_stable_id)?;
    let protections = state
        .protections
        .lock()
        .map_err(|error| error.to_string())?;
    ensure_unprotected(&protections, sheet_id)?;
    drop(protections);
    Ok(range.plan(sheet).0)
}

fn ensure_unprotected(protections: &[SheetProtection], sheet_id: u32) -> Result<(), String> {
    if protections
        .get(sheet_id as usize)
        .is_some_and(|entry| entry.protected)
    {
        return Err(format!("Sheet {sheet_id} is protected"));
    }
    Ok(())
}
