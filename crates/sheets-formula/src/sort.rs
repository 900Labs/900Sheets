use sheets_core::data_tools::SortBlock;

use crate::ast::{MAX_COLS, MAX_ROWS};
use crate::moves::{rewrite_references, CellReference, Rectangle};
use crate::tokenizer::Token;

const UNSUPPORTED_FORMULA: &str = "Sort couldn't read a formula's references.";
const FORMULA_TOO_LARGE: &str = "A formula exceeds the size limit for Sort.";
const OUT_OF_BOUNDS: &str = "Sort would move a formula reference outside the sheet bounds.";

const SPLIT_RANGE: &str = "Sort would split a formula range. Select the entire referenced range.";

/// Rebase relative row references to cells inside the sorted data area.
/// References to other sheets and cells outside the sorted area keep their coordinates.
pub fn rebase_sorted_formula(
    formula: &str,
    block: SortBlock,
    sheet_name: &str,
) -> Result<String, String> {
    rebase_reordered_formula(formula, block, sheet_name, false)
}

/// Rebase consecutive kept rows, rejecting mixed ranges whose relative and
/// fixed endpoints would no longer describe the same set of records.
pub fn rebase_compacted_formula(
    formula: &str,
    block: SortBlock,
    sheet_name: &str,
) -> Result<String, String> {
    rebase_reordered_formula(formula, block, sheet_name, true)
}

fn rebase_reordered_formula(
    formula: &str,
    block: SortBlock,
    sheet_name: &str,
    compacting: bool,
) -> Result<String, String> {
    let (operation, unsupported_formula, formula_too_large, split_range) = if compacting {
        (
            "Remove duplicates",
            "Remove duplicates couldn't read a formula's references.",
            "A formula exceeds the size limit for Remove duplicates.",
            "Removing duplicates would split a formula range. Select the entire referenced range.",
        )
    } else {
        ("Sort", UNSUPPORTED_FORMULA, FORMULA_TOO_LARGE, SPLIT_RANGE)
    };
    let SortBlock {
        selection,
        first_row,
        last_row,
        row_delta,
    } = block;
    if row_delta == 0 && first_row == selection.start_row && last_row == selection.end_row {
        return Ok(formula.to_owned());
    }
    if !formula.starts_with('=') {
        return Err(unsupported_formula.into());
    }
    if selection.start_row > selection.end_row
        || selection.start_col > selection.end_col
        || selection.end_row >= MAX_ROWS
        || selection.end_col >= MAX_COLS
        || first_row < selection.start_row
        || last_row > selection.end_row
        || first_row > last_row
    {
        return Err(if compacting {
            "The selected area is outside the sheet bounds.".into()
        } else {
            "The sorted area is outside the sheet bounds.".into()
        });
    }
    let area = Rectangle::between(
        (selection.start_row, selection.start_col),
        (selection.end_row, selection.end_col),
    );
    let sheet_name = sheet_name.trim().to_lowercase();
    let on_sorted_sheet =
        |name: Option<&str>| name.is_none_or(|name| name.trim().to_lowercase() == sheet_name);

    let write_endpoint = |output: &mut String,
                          reference: &CellReference<'_>|
     -> Result<(), String> {
        let (row, col) = reference.position;
        let new_row = if reference.abs_row {
            row
        } else {
            if !(first_row..=last_row).contains(&row) {
                let action = if compacting {
                    "Select a different range"
                } else {
                    "Sort a different range"
                };
                return Err(format!("The formula and its referenced rows would not move together. {action} or use fixed row references."));
            }
            i64::from(row)
                .checked_add(row_delta)
                .and_then(|row| u32::try_from(row).ok())
                .filter(|&row| row < MAX_ROWS)
                .ok_or(if compacting {
                    "Removing duplicates would move a formula reference outside the sheet bounds."
                } else {
                    OUT_OF_BOUNDS
                })?
        };
        if !(selection.start_row..=selection.end_row).contains(&new_row) {
            return Err(format!(
                "{operation} would shift a formula reference outside the selected data rows."
            ));
        }
        reference.write_moved(output, (new_row, col));
        Ok(())
    };

    let rewritten = rewrite_references(formula, unsupported_formula, formula_too_large, |token| {
        let mut replacement = String::new();
        match token {
            Token::CellRef(text) => {
                let reference = CellReference::parse(text).map_err(|_| unsupported_formula)?;
                if reference.abs_row
                    || !on_sorted_sheet(reference.sheet.as_deref())
                    || !area.contains(reference.position)
                {
                    return Ok(None);
                }
                write_endpoint(&mut replacement, &reference)?;
            }
            Token::RangeRef(text) => {
                let (first, last) = text.split_once(':').ok_or(unsupported_formula)?;
                let first = CellReference::parse(first).map_err(|_| unsupported_formula)?;
                let last = CellReference::parse(last).map_err(|_| unsupported_formula)?;
                let sheet = first.sheet.as_deref().or(last.sheet.as_deref());
                if (first.abs_row && last.abs_row)
                    || !on_sorted_sheet(sheet)
                    || !area.intersects(Rectangle::between(first.position, last.position))
                {
                    return Ok(None);
                }
                if !area.contains(first.position) || !area.contains(last.position) {
                    return Err(split_range.into());
                }
                if compacting
                    && first.abs_row != last.abs_row
                    && (row_delta != 0
                        || !(first_row..=last_row).contains(&first.position.0)
                        || !(first_row..=last_row).contains(&last.position.0))
                {
                    return Err("The fixed and relative endpoints of a formula range would not move together.".into());
                }
                write_endpoint(&mut replacement, &first)?;
                replacement.push(':');
                write_endpoint(&mut replacement, &last)?;
            }
            Token::Function(name)
                if matches!(
                    name.strip_prefix("_XLFN.").unwrap_or(name),
                    "INDIRECT" | "OFFSET"
                ) =>
            {
                return Err(format!(
                    "{operation} can't translate references calculated by {name}."
                ));
            }
            _ => return Ok(None),
        }
        Ok(Some(replacement))
    })?;
    Ok(rewritten.unwrap_or_else(|| formula.to_owned()))
}

#[cfg(test)]
mod tests {
    use super::*;

    use sheets_core::data_tools::SortRange;

    fn translate(
        formula: &str,
        row_delta: i64,
        sheet_name: &str,
        selection: SortRange,
    ) -> Result<String, String> {
        let block = SortBlock {
            selection,
            first_row: selection.start_row,
            last_row: selection.end_row,
            row_delta,
        };
        rebase_sorted_formula(formula, block, sheet_name)
    }

    const WHOLE_SHEET: SortRange = SortRange {
        sort_col: 0,
        start_row: 0,
        end_row: MAX_ROWS - 1,
        start_col: 0,
        end_col: MAX_COLS - 1,
    };

    fn rebase(formula: &str, row_delta: i64) -> Result<String, String> {
        translate(formula, row_delta, "A8", WHOLE_SHEET)
    }

    #[test]
    fn shifts_relative_rows_and_retains_formula_spelling() {
        let formula = "=  \"café and \"\"A8\"\"\" & loG10(B8) + b8 + $C8 + c$8 + $D$8 + A8!A8 ";
        let expected = "=  \"café and \"\"A8\"\"\" & loG10(B3) + b3 + $C3 + c$8 + $D$8 + A8!A3 ";
        assert_eq!(rebase(formula, -5).as_deref(), Ok(expected));
    }

    #[test]
    fn shifts_range_endpoints_and_preserves_qualifiers() {
        let formula = "=SUM(B9:$a$002, 'Sam''s åR!'!$C$1:b2, Data!A2:Data!C3)";
        let expected = "=SUM(B12:$a$002, 'Sam''s åR!'!$C$1:b2, Data!A2:Data!C3)";
        assert_eq!(rebase(formula, 3).as_deref(), Ok(expected));
    }

    #[test]
    fn only_rebases_references_in_the_inclusive_sorted_rectangle() {
        let selection = SortRange {
            start_row: 2,
            end_row: 5,
            start_col: 1,
            end_col: 3,
            sort_col: 1,
        };
        let formula = "=B3+D5+A4+E4+B2+D7+'  Sam''s åR!  '!b3+'Other'!D6+SUM('sam''s år!'!C$3:d5,'Other'!B3:E6,B1:D2,E3:F6)";
        let expected = "=B4+D6+A4+E4+B2+D7+'  Sam''s åR!  '!b4+'Other'!D6+SUM('sam''s år!'!C$3:d6,'Other'!B3:E6,B1:D2,E3:F6)";
        assert_eq!(
            translate(formula, 1, "Sam's År!", selection).as_deref(),
            Ok(expected)
        );
    }

    #[test]
    fn refuses_to_shift_into_an_excluded_header_or_total() {
        let selection = SortRange {
            start_row: 2,
            end_row: 5,
            ..WHOLE_SHEET
        };
        for (formula, delta) in [("=B3", -1), ("=SUM(B3:B6)", 1)] {
            let error = translate(formula, delta, "Data", selection).unwrap_err();
            assert!(error.contains("outside the selected data rows"));
        }
        assert_eq!(
            translate("=B2+B7", 1, "Data", selection).as_deref(),
            Ok("=B2+B7")
        );
    }

    #[test]
    fn rejects_partially_intersecting_ranges_with_relative_endpoints() {
        let selection = SortRange {
            start_row: 2,
            end_row: 5,
            start_col: 1,
            end_col: 3,
            sort_col: 1,
        };
        for formula in [
            "=SUM(A3:B3)",
            "=SUM(D6:D7)",
            "=SUM(A1:E9)",
            "=SUM('Data'!B$2:B3)",
        ] {
            assert_eq!(
                translate(formula, 1, " DATA ", selection),
                Err(SPLIT_RANGE.into()),
                "{formula}"
            );
        }
        let fixed_rows = "=SUM($A$1:E$9)";
        assert_eq!(
            translate(fixed_rows, 1, "Data", selection).as_deref(),
            Ok(fixed_rows)
        );
    }

    #[test]
    fn returns_the_original_for_zero_delta_and_formulas_without_relative_rows() {
        let unsupported = "=Table1[Amount]";
        assert_eq!(rebase(unsupported, 0).as_deref(), Ok(unsupported));
        let unchanged = "= 2*3 + B$1 + SUM($C$12:$C$30) + #REF! ";
        assert_eq!(rebase(unchanged, -4).as_deref(), Ok(unchanged));
    }

    #[test]
    fn rejects_invalid_and_unsupported_references() {
        for formula in [
            "A1",
            "=B2+A1+",
            "=XFE1",
            "=A0",
            "=A1000001",
            "=AAAAAAAAAAAAAAA1",
            "=A1 + Table1[Amount]",
            "='[External.xlsx]Data'!A1",
            "=SomeName + A1",
            "=SUM(A:B)",
            "='A'!A1:'B'!A2",
            "=_xlfn.INDIRECT(\"A1\")",
            "=OFFSET(A1,1,1)",
        ] {
            assert!(rebase(formula, 1).is_err(), "{formula}");
        }
    }

    #[test]
    fn checks_bounds_for_every_shifted_endpoint() {
        assert_eq!(rebase("=A999999", 1).as_deref(), Ok("=A1000000"));
        assert_eq!(rebase("=A2", -1).as_deref(), Ok("=A1"));
        for (formula, delta) in [
            ("=SUM(A2:A1)", -1),
            ("=SUM(A1:A1000000)", 1),
            ("=A2", i64::MAX),
            ("=A2", i64::MIN),
        ] {
            assert_eq!(rebase(formula, delta), Err(OUT_OF_BOUNDS.into()));
        }
    }

    #[test]
    fn rejects_new_formula_text_that_exceeds_the_size_limit() {
        let padding = " ".repeat(crate::parser::MAX_FORMULA_BYTES - 3);
        assert_eq!(
            rebase(&format!("=A9{padding}"), 1),
            Err(FORMULA_TOO_LARGE.into())
        );
    }
}
