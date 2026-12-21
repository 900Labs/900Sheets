//! SpreadsheetML ST_Xstring escaping for cell text.

pub(crate) fn xml_char(c: char) -> bool {
    matches!(c, '\u{9}' | '\u{a}' | '\u{d}' | '\u{20}'..='\u{d7ff}' | '\u{e000}'..='\u{fffd}' | '\u{10000}'..='\u{10ffff}')
}

fn escape_at(bytes: &[u8]) -> Option<u16> {
    if bytes.len() < 7 || bytes[0] != b'_' || bytes[1] != b'x' || bytes[6] != b'_' {
        return None;
    }
    let digits = std::str::from_utf8(&bytes[2..6]).ok()?;
    if !digits.bytes().all(|b| b.is_ascii_hexdigit()) {
        return None;
    }
    u16::from_str_radix(digits, 16).ok()
}

/// An underscore can complete an escape in the source text or be introduced
/// by encoding the next character.
fn literal_prefix_would_be_escape(text: &str) -> bool {
    let bytes = text.as_bytes();
    bytes.len() >= 7
        && bytes[0] == b'_'
        && bytes[1] == b'x'
        && bytes[2..6].iter().all(|b| b.is_ascii_hexdigit())
        && text[6..]
            .chars()
            .next()
            .is_some_and(|next| next == '_' || next == '\r' || !xml_char(next))
}

pub(crate) struct Encoded<'a>(pub &'a str);

impl std::fmt::Display for Encoded<'_> {
    fn fmt(&self, out: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        let text = self.0;
        let mut start = 0;
        for (i, c) in text.char_indices() {
            let entity = match c {
                '_' if literal_prefix_would_be_escape(&text[i..]) => Some("_x005F_"),
                '&' => Some("&amp;"),
                '<' => Some("&lt;"),
                '>' => Some("&gt;"),
                '"' => Some("&quot;"),
                '\'' => Some("&apos;"),
                _ => None,
            };
            if entity.is_some() || !xml_char(c) || c == '\r' {
                out.write_str(&text[start..i])?;
                if let Some(entity) = entity {
                    out.write_str(entity)?;
                } else {
                    write!(out, "_x{:04X}_", c as u32)?;
                }
                start = i + c.len_utf8();
            }
        }
        out.write_str(&text[start..])
    }
}

pub(crate) fn decode(text: &str) -> String {
    decode_with_calc_recovery(text, || false)
}

/// Calc can introduce an overlap when it escapes an XML-invalid character
/// immediately after a literal `_xHHHH` prefix. Only consider that overlap
/// when the first token could not have been emitted as a Calc escape.
pub(crate) fn decode_with_calc_recovery(text: &str, mut is_calc: impl FnMut() -> bool) -> String {
    let mut out = String::new();
    let mut i = 0;
    while i < text.len() {
        if let Some(value) = escape_at(&text.as_bytes()[i..]) {
            if let Some(control) = calc_overlapping_control(value, &text.as_bytes()[i + 6..]) {
                if is_calc() {
                    out.push_str(&text[i..i + 6]);
                    out.push(control);
                    i += 13;
                    continue;
                }
            }
            if (0xD800..=0xDBFF).contains(&value) {
                if let Some(low) = escape_at(&text.as_bytes()[i + 7..]) {
                    if (0xDC00..=0xDFFF).contains(&low) {
                        let scalar =
                            0x10000 + (((value as u32 - 0xD800) << 10) | (low as u32 - 0xDC00));
                        out.push(char::from_u32(scalar).unwrap());
                        i += 14;
                        continue;
                    }
                }
            } else if let Some(c) = char::from_u32(value as u32) {
                out.push(c);
                i += 7;
                continue;
            }
        }
        let c = text[i..].chars().next().unwrap();
        out.push(c);
        i += c.len_utf8();
    }
    out
}

fn calc_overlapping_control(first: u16, overlap: &[u8]) -> Option<char> {
    // Restrict recovery to graphic ASCII, excluding underscore. Calc treats
    // _x0020_ specially and also uses _x005F_ to protect literal escapes.
    if !matches!(first, 0x21..=0x5E | 0x60..=0x7E) {
        return None;
    }
    let control = char::from_u32(u32::from(escape_at(overlap)?))?;
    // Its serializer uses lowercase hexadecimal for XML-invalid characters.
    if xml_char(control) || overlap[2..6].iter().any(u8::is_ascii_uppercase) {
        return None;
    }
    Some(control)
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn text_escapes_round_trip() {
        let s = "a\u{c}\0\r\n\t _x000C_ _x005F_ 😀 Å ";
        assert_eq!(decode(&Encoded(s).to_string()), s);
        assert_eq!(decode("_xD83D__xDE00_"), "😀");
        assert_eq!(decode("_xD800_"), "_xD800_");
    }

    #[test]
    fn literal_escape_prefix_before_encoded_character_round_trips() {
        for value in [
            "_x0041\u{c}",
            "_x0041\r",
            "_x0041\0",
            "_x0041\u{c}_x000C_",
            "_x0041\r_x0041",
            "_x005F\u{c}",
        ] {
            assert_eq!(
                decode(&Encoded(value).to_string()),
                value,
                "value {value:?}"
            );
        }
        for value in ["_x0041", "_x0041 north", "_x0041Å"] {
            assert_eq!(Encoded(value).to_string(), value);
        }
    }

    #[test]
    fn calc_recovery_only_decodes_the_emitted_invalid_character_in_a_known_overlap() {
        for (encoded, expected) in [
            ("_x0041_x000c_", "_x0041\u{c}"),
            ("_x0042_x0000_", "_x0042\0"),
            ("_x007e_xffff_", "_x007e\u{ffff}"),
            ("_x0041_x000c__x0042_x001f_", "_x0041\u{c}_x0042\u{1f}"),
        ] {
            assert_eq!(decode_with_calc_recovery(encoded, || true), expected);
        }
        for encoded in [
            "_x0041_",             // ordinary escape
            "_x0041_x000C_",       // non-Calc hexadecimal
            "_x0041_x000d_",       // Calc emits CR as an XML reference
            "_x0041__x000c_",      // two non-overlapping escapes
            "_x005F_x0041_x000c_", // explicit literal underscore escape
            "_x005F_x000c_",       // ambiguous protection / literal prefix
            "_x0008_x000c_",       // ambiguous invalid control / literal prefix
            "_x0020_x000c_",       // Calc treats space as a special case
            "_xD83D__xDE00_",      // valid surrogate pair
            "_xD800_x000c_",       // malformed high surrogate
            "_xDC00_x000c_",       // malformed low surrogate
        ] {
            assert_eq!(
                decode_with_calc_recovery(encoded, || true),
                decode(encoded),
                "{encoded}"
            );
        }
    }
}
