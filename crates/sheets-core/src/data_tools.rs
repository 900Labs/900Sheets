use crate::cell::{CellType, CellValue};
use crate::sheet::Sheet;
use std::cmp::Ordering;

/// A sort key is a calculated scalar, independent of formula spelling or display format.
/// The variant order is the ascending order of unlike values.
#[derive(Debug, PartialEq, PartialOrd)]
pub enum SortKey {
    Empty,
    Number(f64),
    Boolean(bool),
    Text(String),
}

impl SortKey {
    fn literal(cell: Option<&CellValue>) -> Result<Self, String> {
        let Some(cell) = cell else {
            return Ok(Self::Empty);
        };
        match cell.cell_type {
            CellType::Empty => Ok(Self::Empty),
            CellType::Number => cell
                .as_number()
                .filter(|n| n.is_finite())
                .map(Self::Number)
                .ok_or_else(|| "Invalid numeric sort key".into()),
            CellType::Boolean => Ok(Self::Boolean(cell.raw.eq_ignore_ascii_case("true"))),
            CellType::Text => Ok(Self::Text(cell.raw.clone())),
            CellType::Error => Err("Resolve the cell error before sorting.".into()),
            CellType::Formula => Err(FORMULA_CONTEXT_REQUIRED.into()),
        }
    }
}

const FORMULA_CONTEXT_REQUIRED: &str =
    "Sorting formulas requires workbook calculation and reference translation.";

/// Compare text for sorting and lookups using each character's Unicode lowercase mapping.
pub fn compare_text_keys(left: &str, right: &str) -> Ordering {
    left.chars()
        .flat_map(char::to_lowercase)
        .cmp(right.chars().flat_map(char::to_lowercase))
}

fn order_rows<T>(rows: &mut [(SortKey, T)], ascending: bool) {
    // All keys are finite. Stable sorting preserves ties in both directions.
    rows.sort_by(|(a, _), (b, _)| {
        let order = match (a, b) {
            (SortKey::Text(left), SortKey::Text(right)) => compare_text_keys(left, right),
            _ => a.partial_cmp(b).expect("finite sort keys"),
        };
        if ascending {
            order
        } else {
            order.reverse()
        }
    });
}

type SortCell = ((u32, u32), CellValue);

/// Collect populated rows from a literal-only sheet. Use SortRange::apply_with_formulas
/// for workbooks where the caller must supply calculation and formula translation.
pub fn sort_sheet(
    sheet: &Sheet,
    sort_col: u32,
    start_row: u32,
    end_row: u32,
    ascending: bool,
) -> Result<Vec<SortCell>, String> {
    let mut populated = std::collections::BTreeMap::new();
    for ((row, col), cell) in sheet.iter_cells() {
        if (start_row..=end_row).contains(&row) {
            if cell.is_formula() {
                return Err(FORMULA_CONTEXT_REQUIRED.into());
            }
            populated
                .entry(row)
                .or_insert_with(Vec::new)
                .push((col, cell));
        }
    }
    let mut rows = Vec::with_capacity(populated.len());
    for (row, mut cells) in populated {
        cells.sort_unstable_by_key(|(col, _)| *col);
        rows.push((SortKey::literal(sheet.cell(row, sort_col))?, cells));
    }
    order_rows(&mut rows, ascending);
    let mut result = Vec::new();
    for (offset, (_, cells)) in rows.into_iter().enumerate() {
        for (col, cell) in cells {
            result.push(((start_row + offset as u32, col), cell.clone()));
        }
    }
    Ok(result)
}

pub fn apply_sort(
    sheet: &mut Sheet,
    sort_col: u32,
    start_row: u32,
    end_row: u32,
    ascending: bool,
) -> Result<(), String> {
    let max_col = sheet
        .iter_cells()
        .map(|(coord, _)| coord)
        .chain(sheet.iter_formats().map(|(coord, _)| coord))
        .filter(|(row, _)| (start_row..=end_row).contains(row))
        .map(|(_, col)| col)
        .max()
        .unwrap_or(sort_col);
    apply_sort_range(sheet, sort_col, start_row, end_row, 0, max_col, ascending)
}

/// Sort a rectangular range without a formula engine. Never guess a formula's value
/// or silently move a formula without adjusting its references.
pub fn apply_sort_range(
    sheet: &mut Sheet,
    sort_col: u32,
    start_row: u32,
    end_row: u32,
    start_col: u32,
    end_col: u32,
    ascending: bool,
) -> Result<(), String> {
    SortRange {
        sort_col,
        start_row,
        end_row,
        start_col,
        end_col,
    }
    .apply_with_formulas(
        sheet,
        ascending,
        |_| Err(FORMULA_CONTEXT_REQUIRED.into()),
        |_, _| Err(FORMULA_CONTEXT_REQUIRED.into()),
    )
    .map(|_| ())
}

#[derive(Clone, Copy, serde::Deserialize)]
pub struct SortRange {
    pub sort_col: u32,
    pub start_row: u32,
    pub end_row: u32,
    pub start_col: u32,
    pub end_col: u32,
}

/// A run of original rows that remain consecutive and in the same order.
/// Only these rows are guaranteed to share the formula's displacement.
#[derive(Clone, Copy)]
pub struct SortBlock {
    pub selection: SortRange,
    pub first_row: u32,
    pub last_row: u32,
    pub row_delta: i64,
}

impl SortRange {
    /// Evaluate keys once against the original workbook. Prepare all references
    /// and formats before touching the sheet so a rejected edit is atomic.
    /// Return `None` if every row stays in place. Otherwise return the expected
    /// formula results at their new rows for the caller to check against the
    /// recalculated candidate before committing. A reordered range with only
    /// literal keys returns `Some` with an empty vector.
    pub fn apply_with_formulas(
        self,
        sheet: &mut Sheet,
        ascending: bool,
        mut formula_key: impl FnMut(u32) -> Result<SortKey, String>,
        rebase: impl Fn(&str, SortBlock) -> Result<String, String>,
    ) -> Result<Option<Vec<(u32, SortKey)>>, String> {
        let Self {
            sort_col,
            start_row,
            end_row,
            start_col,
            end_col,
        } = self;
        if start_row > end_row
            || !(start_col..=end_col).contains(&sort_col)
            || !sheet.in_bounds(end_row, end_col)
        {
            return Err("Invalid sort range or column".into());
        }
        let mut rows = Vec::with_capacity((end_row - start_row + 1) as usize);
        for row in start_row..=end_row {
            let cell = sheet.cell(row, sort_col);
            let key = if cell.is_some_and(CellValue::is_formula) {
                formula_key(row)
            } else {
                SortKey::literal(cell)
            }
            .map_err(|error| {
                format!(
                    "Cannot sort by {}. {error}",
                    crate::index_to_cell_address(row, sort_col)
                )
            })?;
            if matches!(key, SortKey::Number(n) if !n.is_finite()) {
                return Err("Sort requires finite numeric keys.".into());
            }
            rows.push((key, row));
        }
        order_rows(&mut rows, ascending);

        if rows
            .iter()
            .enumerate()
            .all(|(offset, (_, row))| *row == start_row + offset as u32)
        {
            return Ok(None);
        }

        // Splitting the permutation into runs makes checking a relative
        // range constant-time, even for long, overlapping formula ranges.
        let mut values = Vec::new();
        let mut formats = Vec::new();
        let mut target = start_row;
        for run in rows.chunk_by(|(_, a), (_, b)| *a + 1 == *b) {
            let first_row = run[0].1;
            let block = SortBlock {
                selection: self,
                first_row,
                last_row: first_row + run.len() as u32 - 1,
                row_delta: i64::from(target) - i64::from(first_row),
            };
            for &(_, source) in run {
                for col in start_col..=end_col {
                    if let Some(cell) = sheet.cell(source, col) {
                        // Stationary formulas can also refer to records that move.
                        if cell.is_formula() {
                            let raw = rebase(&cell.raw, block).map_err(|error| {
                                format!(
                                    "Cannot sort {}. {error}",
                                    crate::index_to_cell_address(source, col)
                                )
                            })?;
                            if source != target {
                                values.push((target, col, CellValue::formula(raw)));
                            }
                        } else if source != target {
                            values.push((target, col, cell.clone()));
                        }
                    }
                    if source != target {
                        if let Some(format) = sheet.get_format(source, col) {
                            formats.push((target, col, format.clone()));
                        }
                    }
                }
                target += 1;
            }
        }
        let mut expected = Vec::new();
        for (offset, (key, source)) in rows.into_iter().enumerate() {
            let target = start_row + offset as u32;
            if sheet
                .cell(source, sort_col)
                .is_some_and(CellValue::is_formula)
            {
                expected.push((target, key));
            }
            if source != target {
                for col in start_col..=end_col {
                    sheet.clear_cell(source, col);
                }
            }
        }
        for (row, col, value) in values {
            sheet.set_cell(row, col, value);
        }
        for (row, col, format) in formats {
            sheet.set_format(row, col, format);
        }
        Ok(Some(expected))
    }
}

pub struct FilterCriteria {
    pub col: u32,
    pub condition: FilterCondition,
}

pub enum FilterCondition {
    Equals(String),
    Contains(String),
    StartsWith(String),
    EndsWith(String),
    NotEquals(String),
    NotContains(String),
    GreaterThan(f64),
    LessThan(f64),
    GreaterThanOrEqual(f64),
    LessThanOrEqual(f64),
    IsEmpty,
    IsNotEmpty,
}

impl FilterCondition {
    fn matches(&self, cell: &CellValue) -> bool {
        match self {
            FilterCondition::Equals(s) => cell.raw.eq_ignore_ascii_case(s),
            FilterCondition::Contains(s) => cell.raw.to_lowercase().contains(&s.to_lowercase()),
            FilterCondition::StartsWith(s) => {
                cell.raw.to_lowercase().starts_with(&s.to_lowercase())
            }
            FilterCondition::EndsWith(s) => cell.raw.to_lowercase().ends_with(&s.to_lowercase()),
            FilterCondition::NotEquals(s) => !cell.raw.eq_ignore_ascii_case(s),
            FilterCondition::NotContains(s) => !cell.raw.to_lowercase().contains(&s.to_lowercase()),
            FilterCondition::GreaterThan(n) => cell.as_number().is_some_and(|v| v > *n),
            FilterCondition::LessThan(n) => cell.as_number().is_some_and(|v| v < *n),
            FilterCondition::GreaterThanOrEqual(n) => cell.as_number().is_some_and(|v| v >= *n),
            FilterCondition::LessThanOrEqual(n) => cell.as_number().is_some_and(|v| v <= *n),
            FilterCondition::IsEmpty => cell.is_empty(),
            FilterCondition::IsNotEmpty => !cell.is_empty(),
        }
    }
}

pub fn filter_sheet(
    sheet: &Sheet,
    start_row: u32,
    end_row: u32,
    criteria: &[FilterCriteria],
) -> Vec<u32> {
    let mut matching_rows = Vec::new();

    for row in start_row..=end_row {
        let mut matches = true;
        for criterion in criteria {
            let cell = sheet
                .cell(row, criterion.col)
                .cloned()
                .unwrap_or(CellValue::empty());
            if !criterion.condition.matches(&cell) {
                matches = false;
                break;
            }
        }
        if matches {
            matching_rows.push(row);
        }
    }

    matching_rows
}

pub fn apply_filter(
    sheet: &Sheet,
    start_row: u32,
    end_row: u32,
    criteria: &[FilterCriteria],
) -> Vec<((u32, u32), CellValue)> {
    let matching_rows = filter_sheet(sheet, start_row, end_row, criteria);
    let mut result = Vec::new();

    for (new_row_idx, &src_row) in matching_rows.iter().enumerate() {
        let new_row = start_row + new_row_idx as u32;
        for col in 0..sheet.max_cols() {
            if let Some(cell) = sheet.cell(src_row, col) {
                if !cell.is_empty() {
                    result.push(((new_row, col), cell.clone()));
                }
            }
        }
    }

    result
}

#[derive(serde::Serialize)]
pub struct SearchResult {
    pub row: u32,
    pub col: u32,
    pub matched_text: String,
}

pub fn find_in_sheet(sheet: &Sheet, query: &str, match_case: bool) -> Vec<SearchResult> {
    find_in_sheet_where(sheet, query, match_case, |_, _| true)
}

pub fn find_in_sheet_where(
    sheet: &Sheet,
    query: &str,
    match_case: bool,
    includes: impl Fn(u32, u32) -> bool,
) -> Vec<SearchResult> {
    let query = SearchQuery::new(query, match_case);
    let mut results = Vec::new();
    for ((row, col), cell) in sheet.iter_cells() {
        if includes(row, col) && query.matches(&cell.raw) {
            results.push(SearchResult {
                row,
                col,
                matched_text: cell.raw.clone(),
            });
        }
    }

    results.sort_by_key(|r| (r.row, r.col));
    results
}

struct SearchQuery<'a> {
    original: &'a str,
    lowercase: Option<String>,
}

impl<'a> SearchQuery<'a> {
    fn new(query: &'a str, match_case: bool) -> Self {
        Self {
            original: query,
            lowercase: (!match_case && !query.is_empty()).then(|| query.to_lowercase()),
        }
    }

    fn matches(&self, text: &str) -> bool {
        let folded = self.lowercase.as_ref().map(|_| text.to_lowercase());
        let matched = self.ranges(text, folded.as_deref()).next().is_some();
        matched
    }

    fn ranges<'b>(
        &'b self,
        text: &'b str,
        folded: Option<&'b str>,
    ) -> impl Iterator<Item = (usize, usize)> + 'b {
        let exact = self
            .lowercase
            .is_none()
            .then(|| text.match_indices(self.original))
            .into_iter()
            .flatten()
            .map(|(start, matched)| (start, start + matched.len()));
        let folded =
            self.lowercase
                .as_deref()
                .zip(folded)
                .into_iter()
                .flat_map(move |(query, folded)| {
                    folded_case_insensitive_match_ranges(text, folded, query)
                });
        exact.chain(folded)
    }
}

pub fn find_first_in_sheet(sheet: &Sheet, query: &str, match_case: bool) -> Option<SearchResult> {
    find_in_sheet(sheet, query, match_case).into_iter().next()
}

pub fn replace_in_sheet(sheet: &mut Sheet, find: &str, replace: &str, match_case: bool) -> usize {
    replace_with_limits(
        sheet,
        Replacement::new(find, replace, match_case, true),
        usize::MAX,
        usize::MAX,
    )
    .expect("unbounded replacement")
    .0
}

pub fn replace_all_in_sheet(
    sheet: &mut Sheet,
    find: &str,
    replace: &str,
    match_case: bool,
) -> usize {
    replace_with_limits(
        sheet,
        Replacement::new(find, replace, match_case, false),
        usize::MAX,
        usize::MAX,
    )
    .expect("unbounded replacement")
    .0
}

#[derive(Debug, PartialEq, Eq)]
pub enum ReplaceAllLimitError {
    Cells,
    Bytes,
}

/// Replaces all occurrences atomically and returns the number of changed cells.
/// The byte limit bounds the generated UTF-8 text and the retained before/after
/// cell strings. Callers with a serialized history can check its overhead separately.
pub fn replace_all_in_sheet_bounded(
    sheet: &mut Sheet,
    find: &str,
    replace: &str,
    match_case: bool,
    max_cells: usize,
    max_bytes: usize,
) -> Result<usize, ReplaceAllLimitError> {
    replace_with_limits(
        sheet,
        Replacement::new(find, replace, match_case, false),
        max_cells,
        max_bytes,
    )
    .map(|(_, changed)| changed)
}

fn replace_with_limits(
    sheet: &mut Sheet,
    replacement: Replacement<'_>,
    max_cells: usize,
    max_bytes: usize,
) -> Result<(usize, usize), ReplaceAllLimitError> {
    let plan = replacement.plan(sheet.iter_cells(), max_cells, max_bytes)?;
    let changed = plan.changes.len();
    for ((row, col), new_cell) in plan.changes {
        sheet.set_cell(row, col, new_cell);
    }
    Ok((plan.matched, changed))
}

pub struct Replacement<'a> {
    query: SearchQuery<'a>,
    replacement: &'a str,
    occurrence_limit: usize,
}

pub struct ReplacementPlan {
    pub matched: usize,
    pub changes: Vec<((u32, u32), CellValue)>,
}

/// The proposed replacement, before numeric normalization.
pub enum ReplacementInput<'a> {
    Formula,
    Literal {
        raw: &'a str,
        unchanged_number: bool,
    },
}

impl<'a> Replacement<'a> {
    pub fn new(find: &'a str, replacement: &'a str, match_case: bool, first_only: bool) -> Self {
        Self {
            query: SearchQuery::new(find, match_case),
            replacement,
            occurrence_limit: if first_only { 1 } else { usize::MAX },
        }
    }

    /// Builds a bounded plan without modifying any cells. The caller chooses which sparse
    /// cells to consider, and can validate the result before applying the changes.
    pub fn plan<'cell>(
        &self,
        cells: impl IntoIterator<Item = ((u32, u32), &'cell CellValue)>,
        max_cells: usize,
        max_bytes: usize,
    ) -> Result<ReplacementPlan, ReplaceAllLimitError> {
        self.plan_checked(cells, max_cells, max_bytes, |_, _, _| Ok(()))
    }

    /// Validate changed literals before numeric normalization.
    pub fn plan_checked<'cell, E: From<ReplaceAllLimitError>>(
        &self,
        cells: impl IntoIterator<Item = ((u32, u32), &'cell CellValue)>,
        max_cells: usize,
        max_bytes: usize,
        validate: impl Fn(u32, u32, &str) -> Result<(), E>,
    ) -> Result<ReplacementPlan, E> {
        self.plan_with_input(cells, max_cells, max_bytes, |row, col, input| {
            if let ReplacementInput::Literal {
                raw,
                unchanged_number: false,
            } = input
            {
                validate(row, col, raw)?;
            }
            Ok(false)
        })
    }

    /// Preflight each changed value before applying the plan. Return true from
    /// the check to preserve a literal spelling that numeric conversion would change.
    pub fn plan_with_input<'cell, E: From<ReplaceAllLimitError>>(
        &self,
        cells: impl IntoIterator<Item = ((u32, u32), &'cell CellValue)>,
        max_cells: usize,
        max_bytes: usize,
        check: impl Fn(u32, u32, ReplacementInput<'_>) -> Result<bool, E>,
    ) -> Result<ReplacementPlan, E> {
        let mut matched = 0;
        let mut changes = Vec::new();
        let mut remaining_bytes = max_bytes;
        for ((row, col), cell) in cells {
            let before_bytes = cell.raw.len().saturating_add(cell.display.len());
            let output_budget = if cell.cell_type == CellType::Number {
                // Check numeric equality before charging for the canonical cell.
                max_bytes
            } else {
                remaining_bytes.saturating_sub(before_bytes)
            };
            let folded = self
                .query
                .lowercase
                .as_ref()
                .map(|_| cell.raw.to_lowercase());
            let (has_match, new_raw) =
                replacement_text(&cell.raw, self.replacement, output_budget, || {
                    self.query
                        .ranges(&cell.raw, folded.as_deref())
                        .take(self.occurrence_limit)
                })?;
            matched += usize::from(has_match);
            if let Some(new_raw) = new_raw {
                let new_cell = if cell.is_formula() && new_raw.starts_with('=') {
                    check(row, col, ReplacementInput::Formula)?;
                    CellValue::formula(new_raw)
                } else {
                    // Keep the original spelling available to rules that compare text.
                    let number = if cell.cell_type == CellType::Number {
                        new_raw
                            .parse::<f64>()
                            .ok()
                            .filter(|n| n.is_finite())
                            .map(CellValue::number)
                    } else {
                        None
                    };
                    let unchanged_number = number.as_ref() == Some(cell);
                    let preserve_spelling = check(
                        row,
                        col,
                        ReplacementInput::Literal {
                            raw: &new_raw,
                            unchanged_number,
                        },
                    )?;
                    let preserve_spelling = preserve_spelling
                        && number.as_ref().is_some_and(|number| number.raw != new_raw);
                    if unchanged_number && !preserve_spelling {
                        continue;
                    }
                    if new_raw.is_empty() {
                        CellValue::empty()
                    } else {
                        number
                            .filter(|_| !preserve_spelling)
                            .unwrap_or_else(|| CellValue::text(new_raw))
                    }
                };
                if changes.len() == max_cells {
                    return Err(ReplaceAllLimitError::Cells.into());
                }
                remaining_bytes = remaining_bytes
                    .checked_sub(before_bytes)
                    .and_then(|remaining| remaining.checked_sub(new_cell.raw.len()))
                    .and_then(|remaining| remaining.checked_sub(new_cell.display.len()))
                    .ok_or(ReplaceAllLimitError::Bytes)?;
                changes.push(((row, col), new_cell));
            }
        }

        Ok(ReplacementPlan { matched, changes })
    }
}

fn replacement_text<I: Iterator<Item = (usize, usize)>>(
    text: &str,
    replace: &str,
    max_bytes: usize,
    ranges: impl Fn() -> I,
) -> Result<(bool, Option<String>), ReplaceAllLimitError> {
    let segments = || {
        ranges()
            .map(Some)
            .chain(std::iter::once(None))
            .scan(0, |previous_end, range| {
                let segments = if let Some((start, end)) = range {
                    let gap = &text[*previous_end..start];
                    *previous_end = end;
                    (gap, Some(replace))
                } else {
                    (&text[*previous_end..], None)
                };
                Some(segments)
            })
    };
    // Measure the exact UTF-8 output and detect no-ops before allocating it.
    let mut bytes = 0usize;
    let mut unchanged = true;
    let mut matched = false;
    for (gap, replacement) in segments() {
        matched |= replacement.is_some();
        for segment in [Some(gap), replacement].into_iter().flatten() {
            unchanged = unchanged && text.as_bytes()[bytes..].starts_with(segment.as_bytes());
            bytes = bytes
                .checked_add(segment.len())
                .ok_or(ReplaceAllLimitError::Bytes)?;
            if !unchanged && bytes > max_bytes {
                return Err(ReplaceAllLimitError::Bytes);
            }
        }
    }

    if unchanged && bytes == text.len() {
        return Ok((matched, None));
    }
    if bytes > max_bytes {
        return Err(ReplaceAllLimitError::Bytes);
    }
    let mut result = String::with_capacity(bytes);
    for (gap, replacement) in segments() {
        result.push_str(gap);
        if let Some(replacement) = replacement {
            result.push_str(replacement);
        }
    }
    Ok((matched, Some(result)))
}

fn folded_case_insensitive_match_ranges<'a>(
    text: &'a str,
    text_lower: impl AsRef<str> + 'a,
    query_lower: &'a str,
) -> impl Iterator<Item = (usize, usize)> + 'a {
    debug_assert!(!query_lower.is_empty());
    // Whole-string lowercase retains contextual mappings such as Greek final sigma.
    let is_ascii = text.is_ascii();
    // Candidate starts and ends each increase monotonically, even when candidates overlap.
    let mut original_start = original_offset_cursor(text);
    let mut original_end = original_offset_cursor(text);

    let mut search_from = 0;
    std::iter::from_fn(move || {
        let text_lower = text_lower.as_ref();
        while let Some(offset) = text_lower[search_from..].find(query_lower) {
            let start = search_from + offset;
            let end = start + query_lower.len();
            if is_ascii {
                search_from = end;
                return Some((start, end));
            }
            // Both endpoints must align to original characters. A fragment of
            // an expansion, such as "i" within "İ" lowered to "i\u{307}", is not a match.
            if let (Some(start), Some(end_offset)) = (original_start(start), original_end(end)) {
                search_from = end;
                return Some((start, end_offset));
            }
            // A rejected candidate can overlap a valid match, so retry one character later.
            search_from = start + text_lower[start..].chars().next()?.len_utf8();
        }
        None
    })
}

fn original_offset_cursor(text: &str) -> impl FnMut(usize) -> Option<usize> + '_ {
    let mut characters = text.chars();
    let mut original_offset = 0;
    let mut lower_offset = 0;
    move |target| {
        while lower_offset < target {
            let character = characters.next()?;
            original_offset += character.len_utf8();
            // Contextual sigma changes the character but preserves its UTF-8 length.
            lower_offset += character.to_lowercase().map(char::len_utf8).sum::<usize>();
        }
        (lower_offset == target).then_some(original_offset)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn case_insensitive_replace(text: &str, find: &str, replace: &str) -> String {
        let mut sheet = Sheet::new("Test");
        sheet.set_cell(0, 0, CellValue::text(text));
        replace_all_in_sheet(&mut sheet, find, replace, false);
        sheet.cell(0, 0).unwrap().raw.clone()
    }

    fn make_sheet() -> Sheet {
        let mut sheet = Sheet::new("Test");
        sheet.set_cell_value(0, 0, "Name".into());
        sheet.set_cell_value(0, 1, "Age".into());
        sheet.set_cell_value(1, 0, "Charlie".into());
        sheet.set_cell_value(1, 1, "30".into());
        sheet.set_cell_value(2, 0, "Alice".into());
        sheet.set_cell_value(2, 1, "25".into());
        sheet.set_cell_value(3, 0, "Bob".into());
        sheet.set_cell_value(3, 1, "35".into());
        sheet
    }

    #[test]
    fn test_sort_ascending() {
        let sheet = make_sheet();
        let sorted = sort_sheet(&sheet, 0, 1, 3, true).unwrap();
        let names: Vec<&str> = sorted
            .iter()
            .filter(|((_, c), _)| *c == 0)
            .map(|(_, v)| v.raw.as_str())
            .collect();
        assert_eq!(names, vec!["Alice", "Bob", "Charlie"]);
    }

    #[test]
    fn test_sort_descending() {
        let sheet = make_sheet();
        let sorted = sort_sheet(&sheet, 0, 1, 3, false).unwrap();
        let names: Vec<&str> = sorted
            .iter()
            .filter(|((_, c), _)| *c == 0)
            .map(|(_, v)| v.raw.as_str())
            .collect();
        assert_eq!(names, vec!["Charlie", "Bob", "Alice"]);
    }

    #[test]
    fn test_sort_by_number() {
        let sheet = make_sheet();
        let sorted = sort_sheet(&sheet, 1, 1, 3, true).unwrap();
        let ages: Vec<&str> = sorted
            .iter()
            .filter(|((_, c), _)| *c == 1)
            .map(|(_, v)| v.raw.as_str())
            .collect();
        assert_eq!(ages, vec!["25", "30", "35"]);
    }

    #[test]
    fn test_apply_sort() {
        let mut sheet = make_sheet();
        apply_sort(&mut sheet, 0, 1, 3, true).unwrap();
        assert_eq!(sheet.cell_value(1, 0), Some("Alice".into()));
        assert_eq!(sheet.cell_value(2, 0), Some("Bob".into()));
        assert_eq!(sheet.cell_value(3, 0), Some("Charlie".into()));
    }

    #[test]
    fn test_apply_sort_range_moves_formats_and_leaves_outside_columns_unchanged() {
        use crate::format::CellFormat;

        let mut sheet = make_sheet();
        sheet.set_format(1, 0, CellFormat::new().bold(true));
        sheet.set_format(2, 0, CellFormat::new().italic(true));
        sheet.set_cell_value(1, 2, "outside".into());

        apply_sort_range(&mut sheet, 0, 1, 3, 0, 1, true).unwrap();

        assert_eq!(sheet.cell_value(1, 0), Some("Alice".into()));
        assert_eq!(sheet.get_format(1, 0).unwrap().italic, Some(true));
        assert_eq!(sheet.get_format(3, 0).unwrap().bold, Some(true));
        assert_eq!(sheet.cell_value(1, 2), Some("outside".into()));
    }

    #[test]
    fn sorting_without_a_formula_context_does_not_move_or_compare_raw_formulas() {
        let mut sheet = make_sheet();
        sheet.set_cell_value(2, 1, "=3+1".into());
        assert!(sort_sheet(&sheet, 1, 1, 3, true).is_err());
        assert!(apply_sort(&mut sheet, 1, 1, 3, false).is_err());
        assert!(apply_sort_range(&mut sheet, 0, 1, 3, 0, 1, true).is_err());
        assert_eq!(sheet.cell_value(1, 0).as_deref(), Some("Charlie"));
        assert_eq!(sheet.cell_value(2, 1).as_deref(), Some("=3+1"));
    }

    #[test]
    fn sort_text_preserves_case_only_ties_in_both_directions() {
        for (ascending, markers) in [(true, [2, 3, 4, 0, 1]), (false, [0, 1, 3, 4, 2])] {
            let mut sheet = Sheet::new("Rows");
            let keys = ["ZEBRA", "zebra", "apple", "İTEM", "i\u{307}tem"];
            for (row, key) in keys.into_iter().enumerate() {
                let row = row as u32;
                let cell = match row {
                    0 | 3 => CellValue::formula("=\"calculated\""),
                    _ => CellValue::text(key),
                };
                sheet.set_cell(row, 0, cell);
                sheet.set_cell(row, 1, CellValue::number(f64::from(row)));
            }
            let range = SortRange {
                start_row: 0,
                end_row: 4,
                start_col: 0,
                end_col: 1,
                sort_col: 0,
            };
            let expected = range
                .apply_with_formulas(
                    &mut sheet,
                    ascending,
                    |row| Ok(SortKey::Text(keys[row as usize].into())),
                    |raw, _| Ok(raw.to_owned()),
                )
                .unwrap()
                .unwrap();
            assert_eq!(
                expected,
                if ascending {
                    vec![
                        (1, SortKey::Text("İTEM".into())),
                        (3, SortKey::Text("ZEBRA".into())),
                    ]
                } else {
                    vec![
                        (0, SortKey::Text("ZEBRA".into())),
                        (2, SortKey::Text("İTEM".into())),
                    ]
                }
            );
            for (row, marker) in markers.into_iter().enumerate() {
                assert_eq!(
                    sheet.cell(row as u32, 1).and_then(CellValue::as_number),
                    Some(f64::from(marker))
                );
            }
        }
    }

    #[test]
    fn sort_distinguishes_reordered_literal_rows_from_an_identity_order() {
        let mut sheet = Sheet::new("Rows");
        sheet.set_cell(0, 0, CellValue::text("ZEBRA"));
        sheet.set_cell(1, 0, CellValue::text("apple"));
        let range = SortRange {
            start_row: 0,
            end_row: 1,
            start_col: 0,
            end_col: 0,
            sort_col: 0,
        };
        let mut sort = || {
            range.apply_with_formulas(
                &mut sheet,
                true,
                |_| unreachable!("literal sort key"),
                |_, _| unreachable!("literal cell"),
            )
        };

        assert_eq!(sort().unwrap(), Some(Vec::new()));
        assert_eq!(sort().unwrap(), None);
        assert_eq!(sheet.cell_value(0, 0).as_deref(), Some("apple"));
        assert_eq!(sheet.cell_value(1, 0).as_deref(), Some("ZEBRA"));
    }

    #[test]
    fn sorted_rows_use_typed_keys_once_and_move_blanks_and_formats_together() {
        let mut sheet = Sheet::new("Rows");
        sheet.set_cell(0, 0, CellValue::text("001"));
        sheet.set_cell(1, 0, CellValue::formula("=1+1"));
        sheet.set_cell(2, 0, CellValue::boolean(false));
        sheet.set_cell(0, 1, CellValue::text("=A1"));
        sheet.set_format(3, 1, crate::CellFormat::new().bold(true));
        let range = SortRange {
            start_row: 0,
            end_row: 3,
            start_col: 0,
            end_col: 1,
            sort_col: 0,
        };
        let mut reads = Vec::new();
        let expected = range
            .apply_with_formulas(
                &mut sheet,
                true,
                |row| {
                    reads.push(row);
                    Ok(SortKey::Number(2.0))
                },
                |raw, block| {
                    assert_eq!(block.row_delta, 0);
                    Ok(raw.to_owned())
                },
            )
            .unwrap();
        assert_eq!(reads, vec![1]);
        assert_eq!(expected, Some(vec![(1, SortKey::Number(2.0))]));
        assert!(sheet.cell(0, 0).is_none());
        assert!(sheet.cell(0, 1).is_none());
        assert_eq!(sheet.get_format(0, 1).unwrap().bold, Some(true));
        assert!(sheet.get_format(3, 1).is_none());
        assert_eq!(sheet.cell(1, 0), Some(&CellValue::formula("=1+1")));
        assert_eq!(sheet.cell(2, 0), Some(&CellValue::boolean(false)));
        assert_eq!(sheet.cell(3, 0), Some(&CellValue::text("001")));
        assert_eq!(sheet.cell(3, 1), Some(&CellValue::text("=A1")));
    }

    #[test]
    fn test_filter_contains() {
        let sheet = make_sheet();
        let criteria = vec![FilterCriteria {
            col: 0,
            condition: FilterCondition::Contains("a".into()),
        }];
        let rows = filter_sheet(&sheet, 1, 3, &criteria);
        assert_eq!(rows.len(), 2);
        assert!(rows.contains(&1));
        assert!(rows.contains(&2));
    }

    #[test]
    fn test_filter_equals() {
        let sheet = make_sheet();
        let criteria = vec![FilterCriteria {
            col: 0,
            condition: FilterCondition::Equals("Alice".into()),
        }];
        let rows = filter_sheet(&sheet, 1, 3, &criteria);
        assert_eq!(rows, vec![2]);
    }

    #[test]
    fn test_filter_greater_than() {
        let sheet = make_sheet();
        let criteria = vec![FilterCriteria {
            col: 1,
            condition: FilterCondition::GreaterThan(28.0),
        }];
        let rows = filter_sheet(&sheet, 1, 3, &criteria);
        assert_eq!(rows.len(), 2);
        assert!(rows.contains(&1));
        assert!(rows.contains(&3));
    }

    #[test]
    fn test_filter_multiple_criteria() {
        let sheet = make_sheet();
        let criteria = vec![
            FilterCriteria {
                col: 0,
                condition: FilterCondition::Contains("a".into()),
            },
            FilterCriteria {
                col: 1,
                condition: FilterCondition::GreaterThan(28.0),
            },
        ];
        let rows = filter_sheet(&sheet, 1, 3, &criteria);
        assert_eq!(rows, vec![1]);
    }

    #[test]
    fn test_apply_filter() {
        let sheet = make_sheet();
        let criteria = vec![FilterCriteria {
            col: 1,
            condition: FilterCondition::GreaterThan(28.0),
        }];
        let result = apply_filter(&sheet, 1, 3, &criteria);
        let names: Vec<&str> = result
            .iter()
            .filter(|((_, c), _)| *c == 0)
            .map(|(_, v)| v.raw.as_str())
            .collect();
        assert_eq!(names, vec!["Charlie", "Bob"]);
    }

    #[test]
    fn test_find_simple() {
        let sheet = make_sheet();
        let results = find_in_sheet(&sheet, "Alice", false);
        assert_eq!(results.len(), 1);
        assert_eq!(results[0].row, 2);
        assert_eq!(results[0].col, 0);
    }

    #[test]
    fn test_find_case_insensitive() {
        let sheet = make_sheet();
        let results = find_in_sheet(&sheet, "alice", false);
        assert_eq!(results.len(), 1);
        assert_eq!(results[0].matched_text, "Alice");
    }

    #[test]
    fn test_find_case_sensitive() {
        let sheet = make_sheet();
        let results = find_in_sheet(&sheet, "alice", true);
        assert_eq!(results.len(), 0);
    }

    #[test]
    fn test_find_partial() {
        let sheet = make_sheet();
        let results = find_in_sheet(&sheet, "ar", false);
        assert_eq!(results.len(), 1);
        assert_eq!(results[0].matched_text, "Charlie");
    }

    #[test]
    fn test_find_first() {
        let sheet = make_sheet();
        let result = find_first_in_sheet(&sheet, "Bob", false);
        assert!(result.is_some());
        assert_eq!(result.unwrap().row, 3);
    }

    #[test]
    fn replacing_formula_prefixes_and_nonfinite_numbers_preserves_literal_text() {
        let mut sheet = Sheet::new("Test");
        sheet.set_cell_value(0, 0, "=1+2".into());
        sheet.set_cell_value(1, 0, "7".into());
        assert_eq!(replace_all_in_sheet(&mut sheet, "=", "", true), 1);
        assert_eq!(sheet.cell(0, 0), Some(&CellValue::text("1+2")));
        assert_eq!(replace_in_sheet(&mut sheet, "7", "NaN", true), 1);
        assert_eq!(sheet.cell(1, 0), Some(&CellValue::text("NaN")));
    }

    #[test]
    fn replacing_all_contents_clears_value_and_preserves_format() {
        for first_only in [true, false] {
            for value in [
                CellValue::text("123"),
                CellValue::number(123.0),
                CellValue::formula("=123"),
                CellValue::boolean(true),
                CellValue::error("#ERROR"),
            ] {
                let mut sheet = Sheet::new("Test");
                let query = value.raw.clone();
                sheet.set_cell(0, 0, value);
                let format = crate::CellFormat::new().bold(true);
                sheet.set_format(0, 0, format.clone());
                let plan = Replacement::new(&query, "", true, first_only)
                    .plan(sheet.iter_cells(), usize::MAX, usize::MAX)
                    .unwrap();
                assert_eq!(plan.changes[0].1, CellValue::empty());
                let count = if first_only {
                    replace_in_sheet(&mut sheet, &query, "", true)
                } else {
                    replace_all_in_sheet(&mut sheet, &query, "", true)
                };
                assert_eq!(count, 1);
                assert!(sheet.cell(0, 0).is_none());
                assert_eq!(sheet.get_format(0, 0), Some(&format));
            }
        }
    }

    #[test]
    fn test_replace() {
        let mut sheet = make_sheet();
        let count = replace_in_sheet(&mut sheet, "Alice", "Alicia", false);
        assert_eq!(count, 1);
        assert_eq!(sheet.cell_value(2, 0), Some("Alicia".into()));
    }

    #[test]
    fn test_replace_case_insensitive() {
        let mut sheet = make_sheet();
        let count = replace_in_sheet(&mut sheet, "alice", "Alicia", false);
        assert_eq!(count, 1);
        assert_eq!(sheet.cell_value(2, 0), Some("Alicia".into()));
    }

    #[test]
    fn test_replace_all() {
        let mut sheet = Sheet::new("Test");
        sheet.set_cell_value(0, 0, "foo bar".into());
        sheet.set_cell_value(1, 0, "foo baz".into());
        let count = replace_in_sheet(&mut sheet, "foo", "qux", false);
        assert_eq!(count, 2);
        assert_eq!(sheet.cell_value(0, 0), Some("qux bar".into()));
        assert_eq!(sheet.cell_value(1, 0), Some("qux baz".into()));
    }

    #[test]
    fn bounded_replace_checks_utf8_bytes_and_counts_only_changes() {
        let mut sheet = Sheet::new("Test");
        sheet.set_cell(0, 0, CellValue::text("x"));
        sheet.set_cell(1, 0, CellValue::text("éé"));
        assert_eq!(
            replace_all_in_sheet_bounded(&mut sheet, "x", "éé", false, 1, 9),
            Err(ReplaceAllLimitError::Bytes)
        );
        assert_eq!(sheet.cell(0, 0).unwrap().raw, "x");
        assert_eq!(
            replace_all_in_sheet_bounded(&mut sheet, "x", "éé", false, 1, 10),
            Ok(1)
        );
        assert_eq!(sheet.cell(0, 0).unwrap().raw, "éé");
        assert_eq!(
            replace_all_in_sheet_bounded(&mut sheet, "é", "é", false, 0, 0),
            Ok(0)
        );
        assert_eq!(replace_all_in_sheet(&mut sheet, "é", "é", false), 2);
    }

    #[test]
    fn test_case_insensitive_replace() {
        assert_eq!(
            case_insensitive_replace("Hello World", "world", "Universe"),
            "Hello Universe"
        );
        assert_eq!(case_insensitive_replace("ABC abc AbC", "abc", "X"), "X X X");
    }

    #[test]
    fn test_case_insensitive_replace_after_lowercase_expansion() {
        assert_eq!(case_insensitive_replace("İstanbul", "s", "X"), "İXtanbul");
        assert_eq!(case_insensitive_replace("İå", "å", "X"), "İX");
    }

    #[test]
    fn test_case_insensitive_replace_different_byte_lengths() {
        assert_eq!(case_insensitive_replace("KKk", "k", "X"), "XXX");
        assert_eq!(case_insensitive_replace("kKK", "K", "X"), "XXX");
        assert_eq!(
            case_insensitive_replace("İ i\u{307}", "i\u{307}", "X"),
            "X X"
        );
        assert_eq!(case_insensitive_replace("İ i\u{307}", "İ", "X"), "X X");
    }

    #[test]
    fn test_case_insensitive_find_and_replace_require_whole_characters() {
        let mut sheet = Sheet::new("Test");
        sheet.set_cell_value(0, 0, "İ".into());
        sheet.set_cell_value(1, 0, "İiI".into());
        assert_eq!(find_in_sheet(&sheet, "i", false).len(), 1);
        assert_eq!(find_first_in_sheet(&sheet, "i", false).unwrap().row, 1);
        assert_eq!(find_in_sheet(&sheet, "\u{307}", false).len(), 0);
        assert_eq!(replace_in_sheet(&mut sheet, "i", "X", false), 1);
        assert_eq!(sheet.cell_value(1, 0), Some("İXI".into()));
        assert_eq!(replace_all_in_sheet(&mut sheet, "i", "Y", false), 1);
        assert_eq!(sheet.cell_value(0, 0), Some("İ".into()));
        assert_eq!(sheet.cell_value(1, 0), Some("İXY".into()));

        assert_eq!(
            case_insensitive_replace("İ\u{307}\u{307}", "\u{307}\u{307}", "X"),
            "İX"
        );
    }

    #[test]
    fn test_case_insensitive_replace_preserves_contextual_sigma() {
        let mut sheet = Sheet::new("Test");
        sheet.set_cell_value(0, 0, "ΟΣ ΟΣΑ".into());
        assert_eq!(find_in_sheet(&sheet, "ος", false).len(), 1);
        assert_eq!(replace_all_in_sheet(&mut sheet, "ος", "X", false), 1);
        assert_eq!(sheet.cell_value(0, 0), Some("X ΟΣΑ".into()));
    }

    #[test]
    fn test_replace_empty_query_uses_original_character_boundaries() {
        for match_case in [false, true] {
            let mut sheet = Sheet::new("Test");
            sheet.set_cell_value(0, 0, "İå".into());
            assert_eq!(find_in_sheet(&sheet, "", match_case).len(), 1);
            assert_eq!(replace_in_sheet(&mut sheet, "", "X", match_case), 1);
            assert_eq!(sheet.cell_value(0, 0), Some("Xİå".into()));
            assert_eq!(replace_all_in_sheet(&mut sheet, "", "Y", match_case), 1);
            assert_eq!(sheet.cell_value(0, 0), Some("YXYİYåY".into()));
        }
    }

    #[test]
    fn test_case_sensitive_replace_counts_matching_cells() {
        let mut sheet = Sheet::new("Test");
        sheet.set_cell_value(0, 0, "ABC abc abc abc".into());
        sheet.set_cell_value(1, 0, "ABC".into());
        assert_eq!(replace_in_sheet(&mut sheet, "abc", "X", true), 1);
        assert_eq!(sheet.cell_value(0, 0), Some("ABC X abc abc".into()));
        assert_eq!(replace_all_in_sheet(&mut sheet, "abc", "Y", true), 1);
        assert_eq!(sheet.cell_value(0, 0), Some("ABC X Y Y".into()));
        assert_eq!(sheet.cell_value(1, 0), Some("ABC".into()));
    }

    #[test]
    fn test_filter_is_empty() {
        let mut sheet = make_sheet();
        sheet.set_cell_value(4, 0, "".into());
        let criteria = vec![FilterCriteria {
            col: 0,
            condition: FilterCondition::IsNotEmpty,
        }];
        let rows = filter_sheet(&sheet, 1, 4, &criteria);
        assert_eq!(rows.len(), 3);
    }
}
