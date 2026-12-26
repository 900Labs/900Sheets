use std::fmt::Write;

use crate::ast::{parse_cell_ref, MAX_COLS, MAX_ROWS};
use crate::parser::{Parser, MAX_FORMULA_BYTES, MAX_FORMULA_TOKENS};
use crate::tokenizer::{Token, Tokenizer};

const UNSUPPORTED_FORMULA: &str =
    "Cut and Paste couldn't read a formula's references. Use Copy instead.";
const FORMULA_TOO_LARGE: &str =
    "A formula exceeds the size limit for Cut and Paste. Use Copy instead.";
const EXTERNAL_REFERENCE: &str =
    "Cut and Paste can't follow references to another workbook. Use Copy instead.";

/// Rewrite the references that follow cells moved within a sheet. Coordinates are zero-based
/// (row, column) and size is (height, width). The formula sheet is the same before and after the
/// move. `None` means the original formula text can be kept as-is.
pub fn rewrite_for_move(
    formula: &str,
    formula_sheet: &str,
    moved_sheet: &str,
    source: (u32, u32),
    destination: (u32, u32),
    size: (u32, u32),
) -> Result<Option<String>, String> {
    let source_area = Rectangle::for_move(source, size)?;
    Rectangle::for_move(destination, size)?;
    if source == destination {
        return Ok(None);
    }
    let moved_sheet = moved_sheet.trim().to_lowercase();
    let unqualified_refs_move = formula_sheet.trim().to_lowercase() == moved_sheet;
    let targets_moved_sheet = |sheet: Option<&str>| {
        sheet.map_or(unqualified_refs_move, |name| {
            name.trim().to_lowercase() == moved_sheet
        })
    };
    let translate = |(row, col)| {
        (
            destination.0 + (row - source.0),
            destination.1 + (col - source.1),
        )
    };

    rewrite_references(formula, UNSUPPORTED_FORMULA, FORMULA_TOO_LARGE, |token| {
        let replacement = match token {
            Token::CellRef(text) => {
                let reference = CellReference::parse(text)?;
                if targets_moved_sheet(reference.sheet.as_deref())
                    && source_area.contains(reference.position)
                {
                    let mut replacement = String::new();
                    reference.write_moved(&mut replacement, translate(reference.position));
                    Some(replacement)
                } else {
                    None
                }
            }
            Token::RangeRef(text) => {
                let (first, last) = text.split_once(':').ok_or(UNSUPPORTED_FORMULA)?;
                let first = CellReference::parse(first)?;
                let last = CellReference::parse(last)?;
                let sheet = first.sheet.as_deref().or(last.sheet.as_deref());
                let range = Rectangle::between(first.position, last.position);
                if targets_moved_sheet(sheet) && source_area.intersects(range) {
                    if !source_area.contains(first.position) || !source_area.contains(last.position)
                    {
                        return Err("Cut and Paste would split a formula range. Select the entire referenced range or use Copy instead.".into());
                    }
                    let mut replacement = String::new();
                    first.write_moved(&mut replacement, translate(first.position));
                    replacement.push(':');
                    last.write_moved(&mut replacement, translate(last.position));
                    Some(replacement)
                } else {
                    None
                }
            }
            Token::Function(name)
                if matches!(
                    name.strip_prefix("_XLFN.").unwrap_or(name),
                    "INDIRECT" | "OFFSET"
                ) =>
            {
                return Err(format!(
                    "Cut and Paste can't follow references calculated by {name}. Use Copy instead."
                ));
            }
            _ => None,
        };
        Ok(replacement)
    })
}

/// Rewrite whole reference tokens while retaining the original bytes between replacements.
pub(crate) fn rewrite_references(
    formula: &str,
    unsupported: &str,
    too_large: &str,
    mut replacement_for: impl FnMut(&Token) -> Result<Option<String>, String>,
) -> Result<Option<String>, String> {
    if formula.len() > MAX_FORMULA_BYTES {
        return Err(too_large.into());
    }
    let body = formula.trim_start().strip_prefix('=').ok_or(unsupported)?;
    let body_start = formula.len() - body.len();
    let mut tokenizer = Tokenizer::new(body);
    let mut tokens = Vec::new();
    let mut replacements = Vec::new();
    while let Some((span, token)) = tokenizer.next_spanned_token().map_err(|_| unsupported)? {
        if tokens.len() == MAX_FORMULA_TOKENS {
            return Err(too_large.into());
        }
        if let Some(replacement) = replacement_for(&token)? {
            replacements.push((span, replacement));
        }
        tokens.push(token);
    }

    // Validate the full expression so a recognizable fragment of unsupported syntax cannot be
    // mistaken for a reference. Parsing does not expand ranges into cells.
    Parser::new(tokens).parse().map_err(|_| unsupported)?;
    if replacements.is_empty() {
        return Ok(None);
    }

    let byte_offsets: Vec<_> = body
        .char_indices()
        .map(|(index, _)| body_start + index)
        .chain(std::iter::once(formula.len()))
        .collect();
    let mut output = String::with_capacity(formula.len());
    let mut cursor = 0;
    for (span, replacement) in replacements {
        output.push_str(&formula[cursor..byte_offsets[span.start]]);
        output.push_str(&replacement);
        cursor = byte_offsets[span.end];
    }
    output.push_str(&formula[cursor..]);
    if output.len() > MAX_FORMULA_BYTES {
        return Err(too_large.into());
    }
    Ok(Some(output))
}

pub(crate) struct Rectangle {
    start: (u32, u32),
    end: (u32, u32),
}

impl Rectangle {
    fn for_move(start: (u32, u32), size: (u32, u32)) -> Result<Self, String> {
        let invalid = "The Cut and Paste selection is outside the sheet bounds.";
        let end = (
            start.0.checked_add(size.0).ok_or(invalid)?,
            start.1.checked_add(size.1).ok_or(invalid)?,
        );
        if size.0 == 0 || size.1 == 0 || end.0 > MAX_ROWS || end.1 > MAX_COLS {
            return Err(invalid.into());
        }
        Ok(Self { start, end })
    }

    pub(crate) fn between(first: (u32, u32), last: (u32, u32)) -> Self {
        Self {
            start: (first.0.min(last.0), first.1.min(last.1)),
            end: (first.0.max(last.0) + 1, first.1.max(last.1) + 1),
        }
    }

    pub(crate) fn contains(&self, (row, col): (u32, u32)) -> bool {
        (self.start.0..self.end.0).contains(&row) && (self.start.1..self.end.1).contains(&col)
    }

    pub(crate) fn intersects(&self, other: Self) -> bool {
        self.start.0 < other.end.0
            && other.start.0 < self.end.0
            && self.start.1 < other.end.1
            && other.start.1 < self.end.1
    }
}

pub(crate) struct CellReference<'a> {
    pub(crate) sheet: Option<String>,
    prefix: &'a str,
    column: &'a str,
    row: &'a str,
    pub(crate) position: (u32, u32),
    abs_col: bool,
    pub(crate) abs_row: bool,
}

impl<'a> CellReference<'a> {
    pub(crate) fn parse(text: &'a str) -> Result<Self, &'static str> {
        let coordinate_start = text.rfind('!').map_or(0, |index| index + 1);
        let (prefix, coordinate) = text.split_at(coordinate_start);
        let coordinate = coordinate.strip_prefix('$').unwrap_or(coordinate);
        let column_len = coordinate
            .bytes()
            .take_while(u8::is_ascii_alphabetic)
            .count();
        let (column, row) = coordinate.split_at(column_len);
        let row = row.strip_prefix('$').unwrap_or(row);
        // Check the A1 spelling and bounded column width before parsing an untrusted identifier.
        if !(1..=3).contains(&column_len)
            || row.is_empty()
            || !row.bytes().all(|b| b.is_ascii_digit())
        {
            return Err(UNSUPPORTED_FORMULA);
        }
        let (sheet, col, row_index, abs_col, abs_row) =
            parse_cell_ref(text).ok_or(UNSUPPORTED_FORMULA)?;
        if sheet.as_deref().is_some_and(|name| {
            name.split_once('[')
                .is_some_and(|(_, suffix)| suffix.contains(']'))
        }) {
            return Err(EXTERNAL_REFERENCE);
        }
        Ok(Self {
            sheet,
            prefix,
            column,
            row,
            position: (row_index, col),
            abs_col,
            abs_row,
        })
    }

    pub(crate) fn write_moved(&self, output: &mut String, (row, col): (u32, u32)) {
        output.push_str(self.prefix);
        if self.abs_col {
            output.push('$');
        }
        if col == self.position.1 {
            output.push_str(self.column);
        } else {
            let first_letter = if self.column.bytes().all(|b| b.is_ascii_lowercase()) {
                b'a'
            } else {
                b'A'
            };
            let mut letters = [' '; 3];
            let mut start = letters.len();
            let mut value = col + 1;
            while value > 0 {
                start -= 1;
                letters[start] = char::from(first_letter + ((value - 1) % 26) as u8);
                value = (value - 1) / 26;
            }
            output.extend(&letters[start..]);
        }
        if self.abs_row {
            output.push('$');
        }
        if row == self.position.0 {
            output.push_str(self.row);
        } else {
            write!(output, "{}", row + 1).expect("writing to a String cannot fail");
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn unrelated_formulas_and_ranges_remain_byte_for_byte() {
        for formula in [
            "=SUM(C2:C10)",
            "=SUM('Other Sheet'!A1:B2) + C3",
            " \t= 2*3 + 1e5   ",
            "=\"A1 and $A$1\" & #REF!",
            "=ADDRESS(1,1)",
            "=LOG10(10)",
        ] {
            assert_eq!(
                rewrite_for_move(formula, "Data", "Data", (0, 0), (5, 6), (2, 2)),
                Ok(None),
                "{formula}"
            );
        }
        assert_eq!(
            rewrite_for_move("=SUM(A1:B2)", "Other", "Data", (0, 0), (5, 6), (2, 2)),
            Ok(None)
        );
    }

    #[test]
    fn direct_references_move_once_without_rebasing_unrelated_coordinates() {
        // A1:B2 moves onto B2:C3 with one overlapping cell.
        let rewritten = rewrite_for_move(
            "= A1 + b2 + $A1 + A$1 + $A$1 + C3",
            "Data",
            "data",
            (0, 0),
            (1, 1),
            (2, 2),
        );
        assert_eq!(
            rewritten,
            Ok(Some("= B2 + c3 + $B2 + B$2 + $B$2 + C3".into()))
        );
    }

    #[test]
    fn qualifier_matching_uses_workbook_names_and_preserves_lexical_text() {
        let rewritten = rewrite_for_move(
            "  =  \"café and \"\"A1\"\"\" & loG10('Sam''s åR'!$a$1) + A1 + 'Other'!A1  \n",
            "Other",
            " Sam's År ",
            (0, 0),
            (2, 26),
            (1, 1),
        );
        assert_eq!(
            rewritten,
            Ok(Some(
                "  =  \"café and \"\"A1\"\"\" & loG10('Sam''s åR'!$aa$3) + A1 + 'Other'!A1  \n"
                    .into()
            ))
        );
        assert_eq!(
            rewrite_for_move(
                "=DaTa!A1 + 'Budget:2026!'!A1 + #REF!",
                "Other",
                "Data",
                (0, 0),
                (0, 1),
                (1, 1)
            ),
            Ok(Some("=DaTa!B1 + 'Budget:2026!'!A1 + #REF!".into()))
        );
    }

    #[test]
    fn entire_ranges_keep_endpoint_order_qualifiers_and_dollar_markers() {
        assert_eq!(
            rewrite_for_move(
                "=SUM( 'O''Brien'!$B$2:a1 , 'O''Brien'!A2:'O''Brien'!$B1 )",
                "Other",
                "o'brien",
                (0, 0),
                (8, 24),
                (2, 2),
            ),
            Ok(Some(
                "=SUM( 'O''Brien'!$Z$10:y9 , 'O''Brien'!Y10:'O''Brien'!$Z9 )".into()
            ))
        );
    }

    #[test]
    fn partly_intersecting_ranges_refuse_even_without_any_intersecting_endpoint() {
        for formula in [
            "=SUM(A1:B2)",
            "=SUM(C3:A1)",
            "=SUM('Data'!A1:XFD1000000)",
            "=SUM(A2:C2)",
        ] {
            let error = rewrite_for_move(formula, "Data", "Data", (1, 1), (2, 2), (1, 1))
                .expect_err(formula);
            assert!(error.contains("split a formula range"), "{error}");
        }
        assert_eq!(
            rewrite_for_move(
                "=SUM(A1:XFD1000000)",
                "Other",
                "Data",
                (1, 1),
                (2, 2),
                (1, 1)
            ),
            Ok(None)
        );
    }

    #[test]
    fn dynamic_and_unsupported_references_require_copy() {
        for formula in [
            "=INDIRECT(\"A1\")",
            "=_xlfn.INDIRECT(\"A1\")",
            "=offset(Z10,-9,-25)",
            "=A1 + Table1[Amount]",
            "='[External.xlsx]Data'!A1",
            "=[External.xlsx]Data!A1",
            "=A1 + R1C1",
            "=A1 + $$B2",
            "=A1 + B2 +",
            "=A1+SUM(A:B)",
            "=A1:OtherSheet!B2",
            "='One'!A1:'Two'!B2",
            "=AAAAAAAAAAAAAAA1",
        ] {
            let error = rewrite_for_move(formula, "Data", "Data", (0, 0), (1, 1), (1, 1))
                .expect_err(formula);
            assert!(error.contains("Use Copy instead"), "{error}");
        }
    }

    #[test]
    fn formula_limits_apply_to_original_and_rewritten_text() {
        let oversized = format!("=A1{}", " ".repeat(MAX_FORMULA_BYTES));
        let maximum_size = format!("=A1{}", " ".repeat(MAX_FORMULA_BYTES - 3));
        let excessive_tokens = format!("=SUM({})", vec!["A1"; MAX_FORMULA_TOKENS].join(","));
        for formula in [oversized, maximum_size, excessive_tokens] {
            let error = rewrite_for_move(
                &formula,
                "Data",
                "Data",
                (0, 0),
                (MAX_ROWS - 1, MAX_COLS - 1),
                (1, 1),
            )
            .unwrap_err();
            assert_eq!(error, FORMULA_TOO_LARGE);
        }
        let depth = crate::parser::MAX_FORMULA_DEPTH + 1;
        let deep = format!("={}A1{}", "(".repeat(depth), ")".repeat(depth));
        let chained_ranges = format!("='Data'!A1{}", ":'Data'!A1".repeat(3_000));
        for formula in [deep, chained_ranges] {
            assert_eq!(
                rewrite_for_move(&formula, "Data", "Data", (0, 0), (1, 1), (1, 1)),
                Err(UNSUPPORTED_FORMULA.into())
            );
        }
    }

    #[test]
    fn rejects_invalid_bounds_and_uses_last_valid_cell() {
        let last_cell = (MAX_ROWS - 1, MAX_COLS - 1);
        assert_eq!(
            rewrite_for_move("=A1", "Data", "Data", (0, 0), last_cell, (1, 1)),
            Ok(Some("=XFD1000000".into()))
        );
        assert_eq!(
            rewrite_for_move("=XFD1000000", "Data", "Data", last_cell, (0, 0), (1, 1)),
            Ok(Some("=A1".into()))
        );
        for (destination, size) in [
            (last_cell, (2, 1)),
            ((u32::MAX, 0), (1, 1)),
            ((0, 0), (0, 1)),
        ] {
            assert!(rewrite_for_move("=A1", "Data", "Data", (0, 0), destination, size).is_err());
        }
    }
}
