//! ANSI escape sequence stripper for clean log output

/// Strip ANSI escape sequences from text
pub fn strip_ansi(input: &str) -> String {
    let mut output = String::with_capacity(input.len());
    let mut chars = input.chars().peekable();

    while let Some(ch) = chars.next() {
        if ch == '\x1b' {
            // Potential ANSI escape sequence
            if let Some(&'[') = chars.peek() {
                chars.next(); // consume '['

                // Skip CSI sequence: ESC [ <params> <intermediates> <final>
                // Params: 0-9, ;, ?, >
                // Intermediates: 0x20-0x2F
                // Final: 0x40-0x7E
                let mut in_params = true;
                let mut in_intermediates = false;

                while let Some(&c) = chars.peek() {
                    if in_params {
                        if c.is_ascii_digit() || c == ';' || c == '?' || c == '>' {
                            chars.next();
                        } else if (0x20..=0x2F).contains(&(c as u8)) {
                            in_params = false;
                            in_intermediates = true;
                            chars.next();
                        } else if (0x40..=0x7E).contains(&(c as u8)) {
                            chars.next(); // consume final byte
                            break;
                        } else {
                            // Not a valid CSI sequence, keep the ESC and [
                            output.push('\x1b');
                            output.push('[');
                            break;
                        }
                    } else if in_intermediates {
                        if (0x20..=0x2F).contains(&(c as u8)) {
                            chars.next();
                        } else if (0x40..=0x7E).contains(&(c as u8)) {
                            chars.next(); // consume final byte
                            break;
                        } else {
                            // Invalid, keep what we have
                            output.push('\x1b');
                            output.push('[');
                            break;
                        }
                    }
                }
            } else if let Some(&']') = chars.peek() {
                // OSC sequence: ESC ] <data> ST (ESC \) or BEL
                chars.next(); // consume ']'
                while let Some(c) = chars.next() {
                    if c == '\x07' || (c == '\x1b' && chars.peek() == Some(&'\\')) {
                        if c == '\x1b' { chars.next(); } // consume '\'
                        break;
                    }
                }
            } else {
                // Other escape sequence (ESC #, ESC %, etc.) - just skip the next char
                chars.next();
            }
        } else {
            output.push(ch);
        }
    }

    output
}

/// Strip ANSI and also normalize whitespace
pub fn strip_ansi_and_normalize(input: &str) -> String {
    let stripped = strip_ansi(input);
    // Replace multiple spaces/tabs with single space, but preserve newlines
    let mut result = String::with_capacity(stripped.len());
    let mut last_was_space = false;

    for ch in stripped.chars() {
        if ch == ' ' || ch == '\t' {
            if !last_was_space {
                result.push(' ');
                last_was_space = true;
            }
        } else if ch == '\n' || ch == '\r' {
            result.push(ch);
            last_was_space = false;
        } else {
            result.push(ch);
            last_was_space = false;
        }
    }

    result.trim().to_string()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_basic_ansi() {
        assert_eq!(strip_ansi("\x1b[31mRed\x1b[0m"), "Red");
        assert_eq!(strip_ansi("\x1b[1;32mBold Green\x1b[0m"), "Bold Green");
    }

    #[test]
    fn test_sgr_sequences() {
        assert_eq!(strip_ansi("\x1b[0m"), "");
        assert_eq!(strip_ansi("\x1b[1mBold\x1b[22mNormal"), "BoldNormal");
        assert_eq!(strip_ansi("\x1b[38;5;196mRGB\x1b[0m"), "RGB");
    }

    #[test]
    fn test_cursor_sequences() {
        assert_eq!(strip_ansi("\x1b[H"), "");
        assert_eq!(strip_ansi("\x1b[2J"), "");
        assert_eq!(strip_ansi("\x1b[10;20H"), "");
    }

    #[test]
    fn test_osc_sequences() {
        assert_eq!(strip_ansi("\x1b]0;Title\x07"), "");
        assert_eq!(strip_ansi("\x1b]0;Title\x1b\\"), "");
    }

    #[test]
    fn test_no_ansi() {
        assert_eq!(strip_ansi("Plain text"), "Plain text");
    }

    #[test]
    fn test_mixed() {
        let input = "Start \x1b[31mRed\x1b[0m End";
        assert_eq!(strip_ansi(input), "Start Red End");
    }
}