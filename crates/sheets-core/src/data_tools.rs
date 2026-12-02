use crate::cell::{CellType, CellValue};
use crate::sheet::Sheet;

type SortCell = (u32, Option<CellValue>, Option<crate::format::CellFormat>);
type SortRow = (CellValue, Vec<SortCell>);

pub fn sort_sheet(
    sheet: &Sheet,
    sort_col: u32,
    start_row: u32,
    end_row: u32,
    ascending: bool,
) -> Vec<((u32, u32), CellValue)> {
    let mut rows: Vec<Vec<((u32, u32), CellValue)>> = Vec::new();

    let max_used_col = sheet
        .iter_cells()
        .filter(|((row, _), _)| *row >= start_row && *row <= end_row)
        .map(|((_, col), _)| col)
        .max()
        .unwrap_or(sort_col);

    for row in start_row..=end_row {
        let mut row_data = Vec::new();
        let mut has_data = false;
        for col in 0..=max_used_col {
            if let Some(cell) = sheet.cell(row, col) {
                if !cell.is_empty() {
                    row_data.push(((row, col), cell.clone()));
                    has_data = true;
                }
            }
        }
        if has_data {
            rows.push(row_data);
        }
    }

    rows.sort_by(|a, b| {
        let a_val = a
            .iter()
            .find(|((_, c), _)| *c == sort_col)
            .map(|(_, v)| v)
            .cloned()
            .unwrap_or(CellValue::empty());
        let b_val = b
            .iter()
            .find(|((_, c), _)| *c == sort_col)
            .map(|(_, v)| v)
            .cloned()
            .unwrap_or(CellValue::empty());
        let cmp = compare_cells(&a_val, &b_val);
        if ascending {
            cmp
        } else {
            cmp.reverse()
        }
    });

    let mut result = Vec::new();
    for (new_row_idx, row_data) in rows.iter().enumerate() {
        let new_row = start_row + new_row_idx as u32;
        for ((_, col), cell) in row_data {
            result.push(((new_row, *col), cell.clone()));
        }
    }
    result
}

pub fn apply_sort(sheet: &mut Sheet, sort_col: u32, start_row: u32, end_row: u32, ascending: bool) {
    let max_col = sheet
        .iter_cells()
        .filter(|((row, _), _)| *row >= start_row && *row <= end_row)
        .map(|((_, col), _)| col)
        .chain(
            sheet
                .iter_formats()
                .filter(|((row, _), _)| *row >= start_row && *row <= end_row)
                .map(|((_, col), _)| col),
        )
        .max()
        .unwrap_or(sort_col);
    apply_sort_range(sheet, sort_col, start_row, end_row, 0, max_col, ascending);
}

pub fn apply_sort_range(
    sheet: &mut Sheet,
    sort_col: u32,
    start_row: u32,
    end_row: u32,
    start_col: u32,
    end_col: u32,
    ascending: bool,
) {
    if start_row > end_row
        || start_col > end_col
        || sort_col < start_col
        || sort_col > end_col
        || !sheet.in_bounds(end_row, end_col)
    {
        return;
    }

    let mut rows: Vec<SortRow> = Vec::new();
    for row in start_row..=end_row {
        let key = sheet
            .cell(row, sort_col)
            .cloned()
            .unwrap_or_else(CellValue::empty);
        let cells = (start_col..=end_col)
            .map(|col| {
                (
                    col,
                    sheet.cell(row, col).cloned(),
                    sheet.get_format(row, col).cloned(),
                )
            })
            .collect();
        rows.push((key, cells));
    }

    rows.sort_by(|(a, _), (b, _)| {
        let comparison = compare_cells(a, b);
        if ascending {
            comparison
        } else {
            comparison.reverse()
        }
    });

    for row in start_row..=end_row {
        for col in start_col..=end_col {
            sheet.clear_value(row, col);
            sheet.clear_format(row, col);
        }
    }

    for (offset, (_, cells)) in rows.into_iter().enumerate() {
        let row = start_row + offset as u32;
        for (col, cell, format) in cells {
            if let Some(cell) = cell {
                sheet.set_cell(row, col, cell);
            }
            if let Some(format) = format {
                sheet.set_format(row, col, format);
            }
        }
    }
}

fn compare_cells(a: &CellValue, b: &CellValue) -> std::cmp::Ordering {
    use std::cmp::Ordering;

    if a.is_empty() && b.is_empty() {
        return Ordering::Equal;
    }
    if a.is_empty() {
        return Ordering::Less;
    }
    if b.is_empty() {
        return Ordering::Greater;
    }

    if a.cell_type == CellType::Number && b.cell_type == CellType::Number {
        let a_num = a.as_number().unwrap_or(0.0);
        let b_num = b.as_number().unwrap_or(0.0);
        return a_num.partial_cmp(&b_num).unwrap_or(Ordering::Equal);
    }

    if a.cell_type == CellType::Number {
        return Ordering::Less;
    }
    if b.cell_type == CellType::Number {
        return Ordering::Greater;
    }

    if a.cell_type == CellType::Boolean && b.cell_type == CellType::Boolean {
        let a_val = a.raw.eq_ignore_ascii_case("true");
        let b_val = b.raw.eq_ignore_ascii_case("true");
        return a_val.cmp(&b_val);
    }

    a.raw.cmp(&b.raw)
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

pub struct SearchResult {
    pub row: u32,
    pub col: u32,
    pub matched_text: String,
}

pub fn find_in_sheet(sheet: &Sheet, query: &str, match_case: bool) -> Vec<SearchResult> {
    let mut results = Vec::new();
    let query_lower = (!match_case).then(|| query.to_lowercase());

    for ((row, col), cell) in sheet.iter_cells() {
        let matches = match &query_lower {
            Some(lower) => {
                lower.is_empty()
                    || case_insensitive_match_ranges(&cell.raw, lower)
                        .next()
                        .is_some()
            }
            None => cell.raw.contains(query),
        };

        if matches {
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

pub fn find_first_in_sheet(sheet: &Sheet, query: &str, match_case: bool) -> Option<SearchResult> {
    find_in_sheet(sheet, query, match_case).into_iter().next()
}

pub fn replace_in_sheet(sheet: &mut Sheet, find: &str, replace: &str, match_case: bool) -> usize {
    let results = find_in_sheet(sheet, find, match_case);
    let count = results.len();

    for result in &results {
        let cell = sheet
            .cell(result.row, result.col)
            .cloned()
            .unwrap_or(CellValue::empty());
        let new_raw = if match_case {
            cell.raw.replacen(find, replace, 1)
        } else {
            case_insensitive_replace_n(&cell.raw, find, replace, 1)
        };

        if new_raw != cell.raw {
            sheet.set_cell(result.row, result.col, replacement_cell(&cell, new_raw));
        }
    }

    count
}

pub fn replace_all_in_sheet(
    sheet: &mut Sheet,
    find: &str,
    replace: &str,
    match_case: bool,
) -> usize {
    replace_all_with_limits(sheet, find, replace, match_case, usize::MAX, usize::MAX)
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
    replace_all_with_limits(sheet, find, replace, match_case, max_cells, max_bytes)
        .map(|(_, changed)| changed)
}

fn replace_all_with_limits(
    sheet: &mut Sheet,
    find: &str,
    replace: &str,
    match_case: bool,
    max_cells: usize,
    mut remaining_bytes: usize,
) -> Result<(usize, usize), ReplaceAllLimitError> {
    let query_lower = (!match_case && !find.is_empty()).then(|| find.to_lowercase());
    let mut matched = 0;
    let mut changes = Vec::new();
    for ((row, col), cell) in sheet.iter_cells() {
        let before_bytes = cell.raw.len().saturating_add(cell.display.len());
        let output_budget = remaining_bytes.saturating_sub(before_bytes);
        let (has_match, new_raw) = if let Some(lower) = &query_lower {
            let text_lower = cell.raw.to_lowercase();
            replacement_text(&cell.raw, replace, output_budget, || {
                folded_case_insensitive_match_ranges(&cell.raw, &text_lower, lower)
            })?
        } else {
            replacement_text(&cell.raw, replace, output_budget, || {
                cell.raw
                    .match_indices(find)
                    .map(|(start, matched)| (start, start + matched.len()))
            })?
        };
        matched += usize::from(has_match);
        if let Some(new_raw) = new_raw {
            let new_cell = replacement_cell(cell, new_raw);
            if new_cell == *cell {
                continue;
            }
            if changes.len() == max_cells {
                return Err(ReplaceAllLimitError::Cells);
            }
            remaining_bytes = remaining_bytes
                .checked_sub(before_bytes)
                .and_then(|remaining| remaining.checked_sub(new_cell.raw.len()))
                .and_then(|remaining| remaining.checked_sub(new_cell.display.len()))
                .ok_or(ReplaceAllLimitError::Bytes)?;
            changes.push(((row, col), new_cell));
        }
    }

    let changed = changes.len();
    for ((row, col), new_cell) in changes {
        sheet.set_cell(row, col, new_cell);
    }
    Ok((matched, changed))
}

fn replacement_cell(cell: &CellValue, new_raw: String) -> CellValue {
    match cell.cell_type {
        CellType::Number => match new_raw.parse::<f64>() {
            Ok(number) => CellValue::number(number),
            Err(_) => CellValue::text(new_raw),
        },
        CellType::Formula => CellValue::formula(new_raw),
        _ => CellValue::text(new_raw),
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

fn case_insensitive_replace_n(text: &str, find: &str, replace: &str, max: usize) -> String {
    if find.is_empty() {
        return text.replacen(find, replace, max);
    }

    let find_lower = find.to_lowercase();
    let mut result = String::with_capacity(text.len());
    let mut last_end = 0;

    for (start, end) in case_insensitive_match_ranges(text, &find_lower).take(max) {
        result.push_str(&text[last_end..start]);
        result.push_str(replace);
        last_end = end;
    }

    result.push_str(&text[last_end..]);
    result
}

fn case_insensitive_match_ranges<'a>(
    text: &'a str,
    query_lower: &'a str,
) -> impl Iterator<Item = (usize, usize)> + 'a {
    folded_case_insensitive_match_ranges(text, text.to_lowercase(), query_lower)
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
        let sorted = sort_sheet(&sheet, 0, 1, 3, true);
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
        let sorted = sort_sheet(&sheet, 0, 1, 3, false);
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
        let sorted = sort_sheet(&sheet, 1, 1, 3, true);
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
        apply_sort(&mut sheet, 0, 1, 3, true);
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

        apply_sort_range(&mut sheet, 0, 1, 3, 0, 1, true);

        assert_eq!(sheet.cell_value(1, 0), Some("Alice".into()));
        assert_eq!(sheet.get_format(1, 0).unwrap().italic, Some(true));
        assert_eq!(sheet.get_format(3, 0).unwrap().bold, Some(true));
        assert_eq!(sheet.cell_value(1, 2), Some("outside".into()));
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
