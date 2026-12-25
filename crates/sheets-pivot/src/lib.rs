use serde::{Deserialize, Serialize};
use sheets_core::sheet::Sheet;
use std::collections::{HashMap, HashSet};
use thiserror::Error;

#[derive(Debug, Clone, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub enum Aggregation {
    Sum,
    Count,
    Average,
    Min,
    Max,
    CountNumbers,
    CountNonEmpty,
    Product,
}

impl Aggregation {
    pub fn parse(s: &str) -> Option<Self> {
        match s.to_lowercase().as_str() {
            "sum" => Some(Self::Sum),
            "count" => Some(Self::Count),
            "counta" => Some(Self::CountNonEmpty),
            "countnum" => Some(Self::CountNumbers),
            "average" | "avg" | "mean" => Some(Self::Average),
            "min" => Some(Self::Min),
            "max" => Some(Self::Max),
            "product" | "prod" => Some(Self::Product),
            _ => None,
        }
    }

    pub fn label(&self) -> &'static str {
        match self {
            Self::Sum => "Sum",
            Self::Count => "Count",
            Self::CountNonEmpty => "CountA",
            Self::CountNumbers => "CountNum",
            Self::Average => "Average",
            Self::Min => "Min",
            Self::Max => "Max",
            Self::Product => "Product",
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct PivotField {
    pub column: u32,
    pub label: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct PivotValueField {
    pub column: u32,
    pub label: String,
    pub aggregation: Aggregation,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct PivotConfig {
    pub source_sheet: usize,
    pub data_range: (u32, u32, u32, u32), // (start_row, start_col, end_row, end_col)
    pub header_row: u32,
    pub row_fields: Vec<PivotField>,
    pub column_fields: Vec<PivotField>,
    pub value_fields: Vec<PivotValueField>,
    pub filter_field: Option<PivotField>,
    pub filter_values: Vec<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct PivotResult {
    pub row_headers: Vec<String>,
    pub column_headers: Vec<String>,
    pub data: Vec<Vec<Vec<f64>>>, // [row][col][value_field]
    pub grand_totals_row: Vec<f64>,
    pub grand_totals_col: Vec<Vec<f64>>, // [row][value_field]
    pub value_field_labels: Vec<String>,
}

pub const MAX_PIVOT_INPUT_CELLS: u64 = 200_000;
pub const MAX_PIVOT_FIELDS: usize = 64;
pub const MAX_PIVOT_COMPUTATION_VALUES: u64 = 1_000_000;
pub const MAX_PIVOT_OUTPUT_CELLS: u64 = 200_000;

#[derive(Debug, Error, Serialize)]
pub enum PivotError {
    #[error("Invalid data range: {0}")]
    InvalidRange(String),
    #[error("No data rows found")]
    NoData,
    #[error("Column index {0} out of range")]
    ColumnOutOfRange(u32),
    #[error("No row fields specified")]
    NoRowFields,
    #[error("No value fields specified")]
    NoValueFields,
    #[error("Pivot selection contains {0} cells; maximum is {1}")]
    InputTooLarge(u64, u64),
    #[error("Pivot configuration uses {0} fields; maximum is {1}")]
    TooManyFields(usize, usize),
    #[error("Pivot computation would scan {0} value cells; maximum is {1}")]
    ComputationTooLarge(u64, u64),
    #[error("Pivot filter work is {0}; maximum is {1}")]
    FilterTooLarge(u64, u64),
    #[error("Pivot result would contain {0} cells; maximum is {1}")]
    OutputTooLarge(u64, u64),
    #[error("Pivot {0} result is outside the finite numeric range")]
    NonFiniteAggregate(String),
}

type RowData = Vec<String>;

fn extract_column_name(sheet: &Sheet, row: u32, col: u32) -> String {
    sheet
        .cell_value(row, col)
        .unwrap_or_else(|| format!("Col{}", col + 1))
}

fn extract_cell_text(sheet: &Sheet, row: u32, col: u32) -> String {
    sheet.cell_value(row, col).unwrap_or_default()
}

fn extract_cell_number(sheet: &Sheet, row: u32, col: u32) -> Option<f64> {
    sheet
        .cell(row, col)
        .and_then(|c| c.as_number())
        .filter(|n| n.is_finite())
}

fn filter_cell_text(sheet: &Sheet, row: u32, column: u32) -> &str {
    sheet
        .cell(row, column)
        .filter(|cell| !cell.is_empty())
        .map_or("", |cell| cell.raw.as_str())
}

fn passes_filter(sheet: &Sheet, row: u32, filter: Option<(u32, &HashSet<&str>)>) -> bool {
    match filter {
        Some((column, values)) => values.contains(filter_cell_text(sheet, row, column)),
        None => true,
    }
}

#[derive(Clone, Default)]
struct Accumulator {
    value: f64,
    count: usize,
}

impl Accumulator {
    fn add(&mut self, value: f64, aggregation: &Aggregation) {
        self.value = match aggregation {
            Aggregation::Sum | Aggregation::Average => self.value + value,
            Aggregation::Count | Aggregation::CountNumbers | Aggregation::CountNonEmpty => {
                self.value
            }
            Aggregation::Min if self.count > 0 => self.value.min(value),
            Aggregation::Max if self.count > 0 => self.value.max(value),
            Aggregation::Min | Aggregation::Max => value,
            Aggregation::Product if self.count == 0 => value,
            // A zero factor still determines the product after an intermediate overflow.
            Aggregation::Product if value == 0.0 || self.value == 0.0 => 0.0,
            Aggregation::Product => self.value * value,
        };
        self.count += 1;
    }

    fn result(&self, aggregation: &Aggregation) -> Result<f64, PivotError> {
        let result = match aggregation {
            Aggregation::Count | Aggregation::CountNumbers | Aggregation::CountNonEmpty => {
                self.count as f64
            }
            Aggregation::Average if self.count > 0 => self.value / self.count as f64,
            _ => self.value,
        };
        if result.is_finite() {
            Ok(result)
        } else {
            Err(PivotError::NonFiniteAggregate(aggregation.label().into()))
        }
    }
}

fn check_field_column(
    column: u32,
    start_col: u32,
    end_col: u32,
    max_cols: u32,
) -> Result<(), PivotError> {
    if column < start_col || column > end_col || column >= max_cols {
        return Err(PivotError::ColumnOutOfRange(column));
    }
    Ok(())
}

/// Validate a pivot request before scanning sheet data. Both the desktop
/// preview command and pivot-sheet creation share this through `build_pivot`.
pub fn validate_pivot_config(sheet: &Sheet, config: &PivotConfig) -> Result<(), PivotError> {
    if config.row_fields.is_empty() {
        return Err(PivotError::NoRowFields);
    }
    if config.value_fields.is_empty() {
        return Err(PivotError::NoValueFields);
    }
    let (start_row, start_col, end_row, end_col) = config.data_range;
    if start_row > end_row || start_col > end_col {
        return Err(PivotError::InvalidRange(format!(
            "start ({start_row},{start_col}) > end ({end_row},{end_col})"
        )));
    }
    if end_row >= sheet.max_rows() || end_col >= sheet.max_cols() {
        return Err(PivotError::InvalidRange(format!(
            "end ({end_row},{end_col}) exceeds sheet bounds ({},{})",
            sheet.max_rows() - 1,
            sheet.max_cols() - 1
        )));
    }
    let rows = u64::from(end_row) - u64::from(start_row) + 1;
    let cols = u64::from(end_col) - u64::from(start_col) + 1;
    let cells = rows
        .checked_mul(cols)
        .ok_or_else(|| PivotError::InvalidRange("selection size overflowed".into()))?;
    if cells > MAX_PIVOT_INPUT_CELLS {
        return Err(PivotError::InputTooLarge(cells, MAX_PIVOT_INPUT_CELLS));
    }
    if config.header_row < start_row || config.header_row > end_row {
        return Err(PivotError::InvalidRange(format!(
            "header row {} is outside selected rows {start_row}..={end_row}",
            config.header_row
        )));
    }
    let field_count = config
        .row_fields
        .len()
        .saturating_add(config.column_fields.len())
        .saturating_add(config.value_fields.len())
        .saturating_add(usize::from(config.filter_field.is_some()));
    if field_count > MAX_PIVOT_FIELDS {
        return Err(PivotError::TooManyFields(field_count, MAX_PIVOT_FIELDS));
    }
    for field in config
        .row_fields
        .iter()
        .chain(config.column_fields.iter())
        .chain(config.filter_field.iter())
    {
        check_field_column(field.column, start_col, end_col, sheet.max_cols())?;
    }
    for field in &config.value_fields {
        check_field_column(field.column, start_col, end_col, sheet.max_cols())?;
    }
    let data_rows = u64::from(end_row) - u64::from(config.header_row);
    let value_lookups = data_rows
        .checked_mul(config.value_fields.len() as u64)
        .ok_or_else(|| PivotError::InvalidRange("pivot computation size overflowed".into()))?;
    if value_lookups > MAX_PIVOT_COMPUTATION_VALUES {
        return Err(PivotError::ComputationTooLarge(
            value_lookups,
            MAX_PIVOT_COMPUTATION_VALUES,
        ));
    }
    if let Some(field) = config
        .filter_field
        .as_ref()
        .filter(|_| !config.filter_values.is_empty())
    {
        // Include entry count, setup bytes, row lookups, and source bytes hashed.
        let mut work = data_rows;
        for value in &config.filter_values {
            work = work.saturating_add(1).saturating_add(value.len() as u64);
            if work > MAX_PIVOT_COMPUTATION_VALUES {
                return Err(PivotError::FilterTooLarge(
                    work,
                    MAX_PIVOT_COMPUTATION_VALUES,
                ));
            }
        }
        for row in (config.header_row + 1)..=end_row {
            work = work.saturating_add(filter_cell_text(sheet, row, field.column).len() as u64);
            if work > MAX_PIVOT_COMPUTATION_VALUES {
                return Err(PivotError::FilterTooLarge(
                    work,
                    MAX_PIVOT_COMPUTATION_VALUES,
                ));
            }
        }
    }
    Ok(())
}

fn projected_output_cells(num_rows: usize, num_cols: usize, num_values: usize) -> Option<u64> {
    let data_cols = (num_cols as u64).checked_mul(num_values as u64)?;
    let cols = data_cols.checked_add(1)?;
    let rows = (num_rows as u64).checked_add(2)?;
    rows.checked_mul(cols)
}

fn check_projected_output(
    num_rows: usize,
    num_cols: usize,
    num_values: usize,
) -> Result<(), PivotError> {
    let projected = projected_output_cells(num_rows, num_cols, num_values)
        .ok_or(PivotError::OutputTooLarge(u64::MAX, MAX_PIVOT_OUTPUT_CELLS))?;
    if projected > MAX_PIVOT_OUTPUT_CELLS {
        return Err(PivotError::OutputTooLarge(
            projected,
            MAX_PIVOT_OUTPUT_CELLS,
        ));
    }
    Ok(())
}

pub fn build_pivot(sheet: &Sheet, config: &PivotConfig) -> Result<PivotResult, PivotError> {
    validate_pivot_config(sheet, config)?;

    let (_, _, end_row, _) = config.data_range;
    let data_start_row = config
        .header_row
        .checked_add(1)
        .ok_or_else(|| PivotError::InvalidRange("header row overflowed".into()))?;

    let filter_values: HashSet<&str> = if config.filter_field.is_some() {
        config.filter_values.iter().map(String::as_str).collect()
    } else {
        HashSet::new()
    };
    let filter = config
        .filter_field
        .as_ref()
        .filter(|_| !filter_values.is_empty())
        .map(|field| (field.column, &filter_values));

    let mut row_keys: Vec<RowData> = Vec::new();
    let mut row_key_index: HashMap<RowData, usize> = HashMap::new();
    let mut col_keys: Vec<RowData> = Vec::new();
    let mut col_key_index: HashMap<RowData, usize> = HashMap::new();

    let mut buckets: HashMap<(usize, usize), Vec<Accumulator>> = HashMap::new();
    let mut row_totals: Vec<Vec<Accumulator>> = Vec::new();
    let mut overall_totals = vec![Accumulator::default(); config.value_fields.len()];

    for row in data_start_row..=end_row {
        if !passes_filter(sheet, row, filter) {
            continue;
        }

        let row_key: RowData = config
            .row_fields
            .iter()
            .map(|f| extract_cell_text(sheet, row, f.column))
            .collect();

        let col_key: RowData = config
            .column_fields
            .iter()
            .map(|f| extract_cell_text(sheet, row, f.column))
            .collect();

        let row_idx = if let Some(&idx) = row_key_index.get(&row_key) {
            idx
        } else {
            check_projected_output(
                row_keys.len() + 1,
                col_keys.len().max(1),
                config.value_fields.len(),
            )?;
            let idx = row_keys.len();
            row_key_index.insert(row_key.clone(), idx);
            row_keys.push(row_key);
            row_totals.push(vec![Accumulator::default(); config.value_fields.len()]);
            idx
        };

        let col_idx = if let Some(&idx) = col_key_index.get(&col_key) {
            idx
        } else {
            check_projected_output(
                row_keys.len(),
                col_keys.len() + 1,
                config.value_fields.len(),
            )?;
            let idx = col_keys.len();
            col_key_index.insert(col_key.clone(), idx);
            col_keys.push(col_key);
            idx
        };

        let entry = buckets
            .entry((row_idx, col_idx))
            .or_insert_with(|| vec![Accumulator::default(); config.value_fields.len()]);

        for (vi, vf) in config.value_fields.iter().enumerate() {
            if let Some(n) = extract_cell_number(sheet, row, vf.column) {
                entry[vi].add(n, &vf.aggregation);
                row_totals[row_idx][vi].add(n, &vf.aggregation);
                overall_totals[vi].add(n, &vf.aggregation);
            }
        }
    }

    if row_keys.is_empty() {
        return Err(PivotError::NoData);
    }

    let num_rows = row_keys.len();
    let num_cols = if col_keys.is_empty() {
        1
    } else {
        col_keys.len()
    };
    let num_values = config.value_fields.len();
    check_projected_output(num_rows, num_cols, num_values)?;

    let mut data = vec![vec![vec![0.0; num_values]; num_cols]; num_rows];

    for ((ri, ci), values) in &buckets {
        for (vi, value) in values.iter().enumerate() {
            data[*ri][*ci][vi] = value.result(&config.value_fields[vi].aggregation)?;
        }
    }

    let finish_totals = |totals: &[Accumulator]| {
        totals
            .iter()
            .zip(&config.value_fields)
            .map(|(value, field)| value.result(&field.aggregation))
            .collect::<Result<Vec<_>, _>>()
    };
    let grand_totals_row = finish_totals(&overall_totals)?;
    let grand_totals_col = row_totals
        .iter()
        .map(|row| finish_totals(row))
        .collect::<Result<Vec<_>, _>>()?;

    let row_headers: Vec<String> = row_keys
        .iter()
        .map(|rk| {
            if rk.len() == 1 {
                rk[0].clone()
            } else {
                rk.join(" / ")
            }
        })
        .collect();

    let column_headers: Vec<String> = if col_keys.is_empty() {
        config
            .value_fields
            .iter()
            .map(|vf| format!("{} of {}", vf.aggregation.label(), vf.label))
            .collect()
    } else {
        let mut headers = Vec::new();
        for ck in &col_keys {
            let col_label = if ck.len() == 1 {
                ck[0].clone()
            } else {
                ck.join(" / ")
            };
            for vf in &config.value_fields {
                headers.push(format!(
                    "{} of {} ({})",
                    vf.aggregation.label(),
                    vf.label,
                    col_label
                ));
            }
        }
        headers
    };

    let value_field_labels: Vec<String> = config
        .value_fields
        .iter()
        .map(|vf| format!("{} of {}", vf.aggregation.label(), vf.label))
        .collect();

    Ok(PivotResult {
        row_headers,
        column_headers,
        data,
        grand_totals_row,
        grand_totals_col,
        value_field_labels,
    })
}

pub fn auto_detect_columns(
    sheet: &Sheet,
    header_row: u32,
    start_col: u32,
    end_col: u32,
) -> Vec<(u32, String)> {
    let mut cols = Vec::new();
    for col in start_col..=end_col {
        let name = extract_column_name(sheet, header_row, col);
        if !name.is_empty() {
            cols.push((col, name));
        }
    }
    cols
}

fn result_output_shape(result: &PivotResult) -> Option<(u64, u64)> {
    let header_rows = u64::from(!result.column_headers.is_empty());
    let rows = header_rows
        .checked_add(result.row_headers.len() as u64)?
        .checked_add(1)?;
    let header_cols = if result.column_headers.is_empty() {
        0
    } else {
        1u64.checked_add(result.column_headers.len() as u64)?
    };
    let value_count = result.value_field_labels.len().max(1) as u64;
    let mut max_data_cols = 0u64;
    for row in &result.data {
        max_data_cols = max_data_cols.max((row.len() as u64).checked_mul(value_count)?);
    }
    let data_cols = 1u64.checked_add(max_data_cols)?;
    let total_cols = 1u64.checked_add(result.grand_totals_row.len() as u64)?;
    let cols = header_cols.max(data_cols).max(total_cols);
    Some((rows, cols))
}

/// Validate the projected sheet layout, including headers and totals, before
/// writing any cells.
pub fn validate_pivot_output(
    result: &PivotResult,
    max_rows: u32,
    max_cols: u32,
    start_row: u32,
    start_col: u32,
) -> Result<(), PivotError> {
    let (rows, cols) = result_output_shape(result)
        .ok_or(PivotError::OutputTooLarge(u64::MAX, MAX_PIVOT_OUTPUT_CELLS))?;
    let cells = rows
        .checked_mul(cols)
        .ok_or(PivotError::OutputTooLarge(u64::MAX, MAX_PIVOT_OUTPUT_CELLS))?;
    if cells > MAX_PIVOT_OUTPUT_CELLS {
        return Err(PivotError::OutputTooLarge(cells, MAX_PIVOT_OUTPUT_CELLS));
    }
    let end_row = u64::from(start_row)
        .checked_add(rows)
        .and_then(|value| value.checked_sub(1))
        .ok_or_else(|| PivotError::InvalidRange("pivot result row range overflowed".into()))?;
    let end_col = u64::from(start_col)
        .checked_add(cols)
        .and_then(|value| value.checked_sub(1))
        .ok_or_else(|| PivotError::InvalidRange("pivot result column range overflowed".into()))?;
    if end_row >= u64::from(max_rows) || end_col >= u64::from(max_cols) {
        return Err(PivotError::InvalidRange(format!(
            "pivot result ({rows}x{cols}) does not fit at ({start_row},{start_col}) within sheet bounds"
        )));
    }
    Ok(())
}

pub fn write_pivot_to_sheet(
    sheet: &mut Sheet,
    result: &PivotResult,
    start_row: u32,
    start_col: u32,
) -> Result<(), PivotError> {
    validate_pivot_output(
        result,
        sheet.max_rows(),
        sheet.max_cols(),
        start_row,
        start_col,
    )?;
    let mut r = start_row;

    if !result.column_headers.is_empty() {
        sheet.set_cell_value(r, start_col, "".into());
        for (ci, ch) in result.column_headers.iter().enumerate() {
            sheet.set_cell_value(r, start_col + 1 + ci as u32, ch.clone());
        }
        r += 1;
    }

    for (ri, rh) in result.row_headers.iter().enumerate() {
        sheet.set_cell_value(r, start_col, rh.clone());
        for ci in 0..result.column_headers.len() {
            if ri < result.data.len() && ci < result.data[ri].len() {
                for vi in 0..result.data[ri][ci].len() {
                    let val = result.data[ri][ci][vi];
                    let col_offset = if result.value_field_labels.len() == 1 {
                        ci as u32
                    } else {
                        (ci * result.value_field_labels.len() + vi) as u32
                    };
                    sheet.set_cell_value(r, start_col + 1 + col_offset, val.to_string());
                }
            }
        }
        r += 1;
    }

    sheet.set_cell_value(r, start_col, "Grand Total".into());
    for (vi, &total) in result.grand_totals_row.iter().enumerate() {
        sheet.set_cell_value(r, start_col + 1 + vi as u32, total.to_string());
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use sheets_core::workbook::Workbook;

    fn aggregate(values: &[f64], agg: &Aggregation) -> f64 {
        let mut accumulator = Accumulator::default();
        for &value in values {
            accumulator.add(value, agg);
        }
        accumulator.result(agg).unwrap()
    }

    fn make_test_sheet() -> Sheet {
        let mut sheet = Sheet::new("Sales");
        // Headers
        sheet.set_cell_value(0, 0, "Region".into());
        sheet.set_cell_value(0, 1, "Product".into());
        sheet.set_cell_value(0, 2, "Amount".into());
        sheet.set_cell_value(0, 3, "Quantity".into());

        // Data
        sheet.set_cell_value(1, 0, "North".into());
        sheet.set_cell_value(1, 1, "Widget".into());
        sheet.set_cell_value(1, 2, "100".into());
        sheet.set_cell_value(1, 3, "5".into());

        sheet.set_cell_value(2, 0, "North".into());
        sheet.set_cell_value(2, 1, "Gadget".into());
        sheet.set_cell_value(2, 2, "200".into());
        sheet.set_cell_value(2, 3, "10".into());

        sheet.set_cell_value(3, 0, "South".into());
        sheet.set_cell_value(3, 1, "Widget".into());
        sheet.set_cell_value(3, 2, "150".into());
        sheet.set_cell_value(3, 3, "7".into());

        sheet.set_cell_value(4, 0, "South".into());
        sheet.set_cell_value(4, 1, "Gadget".into());
        sheet.set_cell_value(4, 2, "300".into());
        sheet.set_cell_value(4, 3, "15".into());

        sheet
    }

    #[test]
    fn test_aggregation_parse() {
        assert_eq!(Aggregation::parse("sum"), Some(Aggregation::Sum));
        assert_eq!(Aggregation::parse("AVERAGE"), Some(Aggregation::Average));
        assert_eq!(Aggregation::parse("xyz"), None);
    }

    #[test]
    fn test_aggregate_sum() {
        let vals = vec![1.0, 2.0, 3.0];
        assert_eq!(aggregate(&vals, &Aggregation::Sum), 6.0);
    }

    #[test]
    fn test_aggregate_average() {
        let vals = vec![1.0, 2.0, 3.0, 4.0];
        assert_eq!(aggregate(&vals, &Aggregation::Average), 2.5);
    }

    #[test]
    fn test_aggregate_min_max() {
        let vals = vec![3.0, 1.0, 4.0, 1.0, 5.0];
        assert_eq!(aggregate(&vals, &Aggregation::Min), 1.0);
        assert_eq!(aggregate(&vals, &Aggregation::Max), 5.0);
    }

    #[test]
    fn test_aggregate_product() {
        let vals = vec![2.0, 3.0, 4.0];
        assert_eq!(aggregate(&vals, &Aggregation::Product), 24.0);
    }

    #[test]
    fn product_zero_after_overflow_and_non_finite_results() {
        let mut sheet = Sheet::new("Products");
        for (row, group, value) in [(1, "A", "1e200"), (2, "B", "1e200"), (3, "C", "0")] {
            sheet.set_cell_value(row, 0, group.into());
            sheet.set_cell_value(row, 2, value.into());
        }
        let mut config = base_config();
        config.data_range = (0, 0, 3, 3);
        config.column_fields.clear();
        config.value_fields[0].aggregation = Aggregation::Product;
        assert_eq!(
            build_pivot(&sheet, &config).unwrap().grand_totals_row,
            vec![0.0]
        );

        config.data_range.2 = 2;
        assert!(matches!(
            build_pivot(&sheet, &config),
            Err(PivotError::NonFiniteAggregate(_))
        ));
        sheet.set_cell_value(2, 0, "A".into());
        assert!(matches!(
            build_pivot(&sheet, &config),
            Err(PivotError::NonFiniteAggregate(_))
        ));

        // Distinct column groups keep the buckets finite while their row total overflows.
        sheet.set_cell_value(1, 1, "X".into());
        sheet.set_cell_value(2, 1, "Y".into());
        config.column_fields = base_config().column_fields;
        config.data_range.2 = 3; // The zero makes the overall total finite, but A still overflows.
        assert!(matches!(
            build_pivot(&sheet, &config),
            Err(PivotError::NonFiniteAggregate(_))
        ));
    }

    #[test]
    fn pivot_totals_use_source_values_for_unequal_groups() {
        let mut sheet = Sheet::new("Totals");
        for (row, group, value) in [(1, "A", "10"), (2, "A", "20"), (3, "B", "30")] {
            sheet.set_cell_value(row, 0, group.into());
            sheet.set_cell_value(row, 2, value.into());
        }
        sheet.set_cell_value(1, 3, "4".into());
        sheet.set_cell_value(3, 3, "8".into());
        let mut config = base_config();
        config.data_range = (0, 0, 3, 3);
        config.column_fields.clear();
        config.value_fields = [
            Aggregation::Average,
            Aggregation::Min,
            Aggregation::Max,
            Aggregation::Product,
        ]
        .into_iter()
        .map(|aggregation| PivotValueField {
            column: 2,
            label: "Amount".into(),
            aggregation,
        })
        .collect();
        config.value_fields.push(PivotValueField {
            column: 3,
            label: "Quantity".into(),
            aggregation: Aggregation::Average,
        });
        let result = build_pivot(&sheet, &config).unwrap();
        assert_eq!(result.grand_totals_row, vec![20.0, 10.0, 30.0, 6000.0, 6.0]);
        assert_eq!(
            result.grand_totals_col,
            vec![
                vec![15.0, 10.0, 20.0, 200.0, 4.0],
                vec![30.0, 30.0, 30.0, 30.0, 8.0]
            ]
        );
    }

    #[test]
    fn pivot_totals_respect_filters_sparse_cells_zero_and_negatives() {
        let mut sheet = Sheet::new("Totals");
        for (row, group, column, value, filter) in [
            (1, "A", "X", Some("-2"), "keep"),
            (2, "A", "Y", Some("0"), "keep"),
            (3, "A", "Y", Some("6"), "keep"),
            (4, "B", "X", Some("text"), "keep"),
            (5, "B", "Y", None, "keep"),
            (6, "B", "X", Some("100"), "exclude"),
            (7, "B", "X", Some("NaN"), "keep"),
            (8, "B", "Y", Some("inf"), "keep"),
        ] {
            sheet.set_cell_value(row, 0, group.into());
            sheet.set_cell_value(row, 1, column.into());
            if let Some(value) = value {
                sheet.set_cell_value(row, 2, value.into());
            }
            sheet.set_cell_value(row, 3, filter.into());
        }
        let mut config = base_config();
        config.data_range = (0, 0, 8, 3);
        config.filter_field = Some(PivotField {
            column: 3,
            label: "Filter".into(),
        });
        config.filter_values = vec!["keep".into()];
        config.value_fields = [
            Aggregation::Sum,
            Aggregation::Count,
            Aggregation::CountNumbers,
            Aggregation::CountNonEmpty,
            Aggregation::Average,
            Aggregation::Min,
            Aggregation::Max,
            Aggregation::Product,
        ]
        .into_iter()
        .map(|aggregation| PivotValueField {
            column: 2,
            label: "Amount".into(),
            aggregation,
        })
        .collect();
        let result = build_pivot(&sheet, &config).unwrap();
        assert_eq!(result.row_headers, vec!["A", "B"]);
        assert_eq!(
            result.grand_totals_row,
            vec![4.0, 3.0, 3.0, 3.0, 4.0 / 3.0, -2.0, 6.0, 0.0]
        );
        assert_eq!(result.grand_totals_col[0], result.grand_totals_row);
        assert_eq!(result.grand_totals_col[1], vec![0.0; 8]);
        assert_eq!(
            result.data[0][0],
            vec![-2.0, 1.0, 1.0, 1.0, -2.0, -2.0, -2.0, -2.0]
        );
        assert_eq!(
            result.data[0][1],
            vec![6.0, 2.0, 2.0, 2.0, 3.0, 0.0, 6.0, 0.0]
        );
        assert_eq!(result.data[1][0], vec![0.0; 8]);
        assert_eq!(result.data[1][1], vec![0.0; 8]);
    }

    #[test]
    fn test_pivot_simple_sum() {
        let sheet = make_test_sheet();
        let config = PivotConfig {
            source_sheet: 0,
            data_range: (0, 0, 4, 3),
            header_row: 0,
            row_fields: vec![PivotField {
                column: 0,
                label: "Region".into(),
            }],
            column_fields: vec![PivotField {
                column: 1,
                label: "Product".into(),
            }],
            value_fields: vec![PivotValueField {
                column: 2,
                label: "Amount".into(),
                aggregation: Aggregation::Sum,
            }],
            filter_field: None,
            filter_values: vec![],
        };

        let result = build_pivot(&sheet, &config).unwrap();
        assert_eq!(result.row_headers.len(), 2);
        assert!(result.row_headers.contains(&"North".to_string()));
        assert!(result.row_headers.contains(&"South".to_string()));
        assert_eq!(result.column_headers.len(), 2);
        assert_eq!(result.grand_totals_row[0], 750.0);
    }

    #[test]
    fn test_pivot_with_filter() {
        let sheet = make_test_sheet();
        let config = PivotConfig {
            source_sheet: 0,
            data_range: (0, 0, 4, 3),
            header_row: 0,
            row_fields: vec![PivotField {
                column: 0,
                label: "Region".into(),
            }],
            column_fields: vec![],
            value_fields: vec![PivotValueField {
                column: 2,
                label: "Amount".into(),
                aggregation: Aggregation::Sum,
            }],
            filter_field: Some(PivotField {
                column: 1,
                label: "Product".into(),
            }),
            filter_values: vec!["Widget".into(), "Widget".into(), "gadget".into()],
        };

        let result = build_pivot(&sheet, &config).unwrap();
        assert_eq!(result.row_headers.len(), 2);
        // North Widget = 100, South Widget = 150
        assert_eq!(result.grand_totals_row[0], 250.0);
    }

    #[test]
    fn test_pivot_no_row_fields() {
        let sheet = make_test_sheet();
        let config = PivotConfig {
            source_sheet: 0,
            data_range: (0, 0, 4, 3),
            header_row: 0,
            row_fields: vec![],
            column_fields: vec![],
            value_fields: vec![PivotValueField {
                column: 2,
                label: "Amount".into(),
                aggregation: Aggregation::Sum,
            }],
            filter_field: None,
            filter_values: vec![],
        };

        let result = build_pivot(&sheet, &config);
        assert!(result.is_err());
    }

    #[test]
    fn test_pivot_multiple_value_fields() {
        let sheet = make_test_sheet();
        let config = PivotConfig {
            source_sheet: 0,
            data_range: (0, 0, 4, 3),
            header_row: 0,
            row_fields: vec![PivotField {
                column: 0,
                label: "Region".into(),
            }],
            column_fields: vec![PivotField {
                column: 1,
                label: "Product".into(),
            }],
            value_fields: vec![
                PivotValueField {
                    column: 2,
                    label: "Amount".into(),
                    aggregation: Aggregation::Sum,
                },
                PivotValueField {
                    column: 3,
                    label: "Quantity".into(),
                    aggregation: Aggregation::Sum,
                },
            ],
            filter_field: None,
            filter_values: vec![],
        };

        let result = build_pivot(&sheet, &config).unwrap();
        assert_eq!(result.value_field_labels.len(), 2);
        assert_eq!(result.grand_totals_row.len(), 2);
    }

    #[test]
    fn test_pivot_write_to_sheet() {
        let sheet = make_test_sheet();
        let config = PivotConfig {
            source_sheet: 0,
            data_range: (0, 0, 4, 3),
            header_row: 0,
            row_fields: vec![PivotField {
                column: 0,
                label: "Region".into(),
            }],
            column_fields: vec![PivotField {
                column: 1,
                label: "Product".into(),
            }],
            value_fields: vec![PivotValueField {
                column: 2,
                label: "Amount".into(),
                aggregation: Aggregation::Sum,
            }],
            filter_field: None,
            filter_values: vec![],
        };

        let result = build_pivot(&sheet, &config).unwrap();
        let mut wb = Workbook::new();
        let pivot_sheet = wb.sheet_mut(0).unwrap();
        write_pivot_to_sheet(pivot_sheet, &result, 0, 0).unwrap();
        assert!(pivot_sheet.cell(0, 1).is_some());
        assert!(pivot_sheet.cell(3, 0).is_some());
    }

    fn base_config() -> PivotConfig {
        PivotConfig {
            source_sheet: 0,
            data_range: (0, 0, 4, 3),
            header_row: 0,
            row_fields: vec![PivotField {
                column: 0,
                label: "Region".into(),
            }],
            column_fields: vec![PivotField {
                column: 1,
                label: "Product".into(),
            }],
            value_fields: vec![PivotValueField {
                column: 2,
                label: "Amount".into(),
                aggregation: Aggregation::Sum,
            }],
            filter_field: None,
            filter_values: vec![],
        }
    }

    #[test]
    fn pivot_validation_rejects_invalid_selections_before_processing() {
        let sheet = make_test_sheet();

        let mut reversed = base_config();
        reversed.data_range = (2, 0, 1, 3);
        assert!(matches!(
            build_pivot(&sheet, &reversed),
            Err(PivotError::InvalidRange(_))
        ));

        let mut out_of_grid = base_config();
        out_of_grid.data_range = (0, 0, 1_000_000, 3);
        assert!(matches!(
            build_pivot(&sheet, &out_of_grid),
            Err(PivotError::InvalidRange(_))
        ));

        let mut bad_header = base_config();
        bad_header.header_row = 5;
        assert!(matches!(
            build_pivot(&sheet, &bad_header),
            Err(PivotError::InvalidRange(_))
        ));

        let mut bad_field = base_config();
        bad_field.row_fields[0].column = 9;
        assert!(matches!(
            build_pivot(&sheet, &bad_field),
            Err(PivotError::ColumnOutOfRange(9))
        ));

        let mut too_many_fields = base_config();
        too_many_fields.value_fields = (0..65)
            .map(|_| PivotValueField {
                column: 2,
                label: "Amount".into(),
                aggregation: Aggregation::Sum,
            })
            .collect();
        assert!(matches!(
            build_pivot(&sheet, &too_many_fields),
            Err(PivotError::TooManyFields(67, MAX_PIVOT_FIELDS))
        ));

        let mut too_many_input_cells = base_config();
        too_many_input_cells.data_range = (0, 0, 200_000, 1);
        assert!(matches!(
            build_pivot(&sheet, &too_many_input_cells),
            Err(PivotError::InputTooLarge(400_002, MAX_PIVOT_INPUT_CELLS))
        ));

        let mut too_many_lookups = base_config();
        too_many_lookups.data_range = (0, 0, 199_999, 0);
        too_many_lookups.row_fields = vec![PivotField {
            column: 0,
            label: "Region".into(),
        }];
        too_many_lookups.column_fields = vec![];
        too_many_lookups.value_fields = (0..6)
            .map(|_| PivotValueField {
                column: 0,
                label: "Amount".into(),
                aggregation: Aggregation::Sum,
            })
            .collect();
        assert!(matches!(
            build_pivot(&sheet, &too_many_lookups),
            Err(PivotError::ComputationTooLarge(
                1_199_994,
                MAX_PIVOT_COMPUTATION_VALUES
            ))
        ));
    }

    #[test]
    fn active_filter_setup_obeys_work_budget() {
        let sheet = Sheet::new("Sales");
        let mut config = base_config();
        config.filter_field = Some(PivotField {
            column: 0,
            label: "Region".into(),
        });
        config.filter_values = vec!["x".repeat(MAX_PIVOT_COMPUTATION_VALUES as usize)];
        assert!(matches!(
            build_pivot(&sheet, &config),
            Err(PivotError::FilterTooLarge(_, MAX_PIVOT_COMPUTATION_VALUES))
        ));
        config.filter_field = None;
        assert!(!matches!(
            build_pivot(&sheet, &config),
            Err(PivotError::FilterTooLarge(_, _))
        ));
    }

    #[test]
    fn active_filter_source_bytes_obey_work_budget() {
        let mut sheet = Sheet::new("Sales");
        sheet.set_cell_value(1, 0, "x".repeat(MAX_PIVOT_COMPUTATION_VALUES as usize));
        let mut config = base_config();
        config.filter_field = Some(PivotField {
            column: 0,
            label: "Region".into(),
        });
        config.filter_values = vec!["x".into()];
        assert!(matches!(
            build_pivot(&sheet, &config),
            Err(PivotError::FilterTooLarge(_, MAX_PIVOT_COMPUTATION_VALUES))
        ));
    }

    #[test]
    fn pivot_output_limit_rejects_large_distinct_groups() {
        let mut sheet = Sheet::new("Sales");
        sheet.set_cell_value(0, 0, "Row".into());
        sheet.set_cell_value(0, 1, "Column".into());
        sheet.set_cell_value(0, 2, "Amount".into());
        for row in 1..=1_000u32 {
            sheet.set_cell_value(row, 0, format!("r{row}"));
            sheet.set_cell_value(row, 1, format!("c{row}"));
            sheet.set_cell_value(row, 2, row.to_string());
        }
        let config = PivotConfig {
            source_sheet: 0,
            data_range: (0, 0, 1_000, 2),
            header_row: 0,
            row_fields: vec![PivotField {
                column: 0,
                label: "Row".into(),
            }],
            column_fields: vec![PivotField {
                column: 1,
                label: "Column".into(),
            }],
            value_fields: vec![PivotValueField {
                column: 2,
                label: "Amount".into(),
                aggregation: Aggregation::Sum,
            }],
            filter_field: None,
            filter_values: vec![],
        };
        assert!(matches!(
            build_pivot(&sheet, &config),
            Err(PivotError::OutputTooLarge(_, MAX_PIVOT_OUTPUT_CELLS))
        ));
    }

    #[test]
    fn pivot_output_validation_rejects_large_or_out_of_bounds_sheet_writes() {
        let oversized = PivotResult {
            row_headers: vec!["r".into(); 1_000],
            column_headers: vec!["c".into(); 1_000],
            data: Vec::new(),
            grand_totals_row: vec![0.0],
            grand_totals_col: Vec::new(),
            value_field_labels: vec!["Sum of Amount".into()],
        };
        let mut sheet = Sheet::new("Pivot");
        assert!(matches!(
            write_pivot_to_sheet(&mut sheet, &oversized, 0, 0),
            Err(PivotError::OutputTooLarge(_, MAX_PIVOT_OUTPUT_CELLS))
        ));
        assert_eq!(sheet.cell_count(), 0);

        let small = PivotResult {
            row_headers: vec!["r".into()],
            column_headers: vec!["c".into(), "d".into()],
            data: vec![vec![vec![1.0], vec![2.0]]],
            grand_totals_row: vec![3.0],
            grand_totals_col: vec![vec![3.0]],
            value_field_labels: vec!["Sum of Amount".into()],
        };
        let mut sheet = Sheet::new("Pivot");
        assert!(matches!(
            write_pivot_to_sheet(&mut sheet, &small, 0, 16_383),
            Err(PivotError::InvalidRange(_))
        ));
        assert_eq!(sheet.cell_count(), 0);
        assert!(write_pivot_to_sheet(&mut sheet, &small, 0, 0).is_ok());
    }

    #[test]
    fn test_auto_detect_columns() {
        let sheet = make_test_sheet();
        let cols = auto_detect_columns(&sheet, 0, 0, 3);
        assert_eq!(cols.len(), 4);
        assert_eq!(cols[0].1, "Region");
        assert_eq!(cols[2].1, "Amount");
    }
}
