# Sprint 20 — XLSX text and lookup compatibility

## Goal

Keep XLSX exports readable after users paste text with control characters, then make `HLOOKUP` and `VLOOKUP` dependable for rectangular ranges.

## Delivered

- [x] Preserve form feeds, carriage returns, and literal escape markers in XLSX cell text using SpreadsheetML escaping.
- [x] Escape literal `_xHHHH` prefixes when the next character would complete a new SpreadsheetML escape.
- [x] Recover identifiable overlaps introduced when LibreOffice Calc re-saves plain shared strings.
- [x] Reject XML-invalid workbook content outside the supported cell text encoding before replacing the export destination.
- [x] Support exact and sorted approximate matching in `HLOOKUP` and `VLOOKUP`, with one-based return indices and clear errors for invalid inputs.
- [x] Update the formula picker, user guide, and compatibility documentation.

## Decisions

XLSX escapes stream into the existing bounded XML writer. Imported rich-text runs decode individually so a literal sequence split across runs stays literal.

Both lookups use approximate matching when the final argument is omitted. Exact matching uses literal keys and picks the first match. Approximate matching requires ascending comparable keys and picks the last match at or below the target. Existing formulas that relied on the earlier exact default should pass `FALSE` explicitly.

## Verification

Independent local verification exercised an XLSX containing a form feed, literal escape text, leading and trailing whitespace, and Unicode. 900Sheets preserved the entire sample on reopen and again after LibreOffice opened and resaved it.

LibreOffice also produced the expected results for six synthetic `HLOOKUP` and `VLOOKUP` formulas covering exact, approximate, and omitted-mode matching with duplicate keys.

Focused checks passed all 57 XLSX unit tests, the LibreOffice integration test, and all 137 formula tests.

The full local gate passed with 604 Rust tests, 34 frontend unit tests, and 55 Chromium tests.

Follow-up tests verify the exact cell text after export and reopen for carriage returns, form feeds, NUL, and adjacent escape-looking strings. The external fixture covers text that LibreOffice imports correctly and then re-encodes with overlapping escapes when it saves the file. The importer recovers the identifiable form in plain shared strings with LibreOffice producer metadata. Standard decoding continues to apply where the saved string could represent more than one original value. [LibreOffice serializer](https://github.com/LibreOffice/core/blob/2c87e51eeaa2b413ff4ae097b2705eea1995d8e5/sax/source/tools/fastserializer.cxx#L215-L272)

On 2026-12-21, LibreOfficeDev 26.8.0.0.alpha0 opened and re-saved the updated fixture on macOS, and 900Sheets recovered the exact cell text on reimport.
The full quality gate passed with 61 XLSX unit tests, the LibreOffice integration test, 34 frontend unit tests, and 55 Chromium tests.

## Carry-over

The new XLSX control-character fixture still needs an Excel desktop round trip. Lookup text comparison uses locale-independent Unicode lowercase ordering, with wildcard characters treated as literal text.
