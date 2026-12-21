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

/// A literal `_xHHHH` prefix must be escaped even without a trailing `_`:
/// if the next character is itself encoded as `_xHHHH_`, its leading `_`
/// would otherwise complete an escape across the literal/encoded boundary.
fn escape_prefix_at(bytes: &[u8]) -> bool {
    bytes.len() >= 6
        && bytes[0] == b'_'
        && bytes[1] == b'x'
        && bytes[2..6].iter().all(|b| b.is_ascii_hexdigit())
}

pub(crate) struct Encoded<'a>(pub &'a str);

impl std::fmt::Display for Encoded<'_> {
    fn fmt(&self, out: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        let text = self.0;
        let mut start = 0;
        for (i, c) in text.char_indices() {
            let entity = match c {
                '_' if escape_prefix_at(&text.as_bytes()[i..]) => Some("_x005F_"),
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
    let mut out = String::new();
    let mut i = 0;
    while i < text.len() {
        if let Some(value) = escape_at(&text.as_bytes()[i..]) {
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
    }
}
