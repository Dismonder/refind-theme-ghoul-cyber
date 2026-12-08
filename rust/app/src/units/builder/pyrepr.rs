//! Python's `repr()` of a `str`, as argparse prints values in its error messages.

use super::non_printable::NON_PRINTABLE;

/// `str.isprintable()` for one character: ASCII space is printable, the other separators are not.
fn printable(c: char) -> bool {
    let code = u32::from(c);
    if code < 0x80 {
        return (0x20..0x7f).contains(&code);
    }
    NON_PRINTABLE
        .binary_search_by(|&(low, high)| {
            if code < low {
                std::cmp::Ordering::Greater
            } else if code > high {
                std::cmp::Ordering::Less
            } else {
                std::cmp::Ordering::Equal
            }
        })
        .is_err()
}

/// `repr(text)`: single quotes unless the text holds a `'` and no `"`.
pub fn repr(text: &str) -> String {
    let quote = if text.contains('\'') && !text.contains('"') {
        '"'
    } else {
        '\''
    };
    let mut out = String::with_capacity(text.len() + 2);
    out.push(quote);
    for c in text.chars() {
        match c {
            '\\' => out.push_str("\\\\"),
            '\t' => out.push_str("\\t"),
            '\n' => out.push_str("\\n"),
            '\r' => out.push_str("\\r"),
            c if c == quote => {
                out.push('\\');
                out.push(c);
            }
            c if printable(c) => out.push(c),
            c => {
                let code = u32::from(c);
                if code < 0x100 {
                    out.push_str(&format!("\\x{code:02x}"));
                } else if code < 0x1_0000 {
                    out.push_str(&format!("\\u{code:04x}"));
                } else {
                    out.push_str(&format!("\\U{code:08x}"));
                }
            }
        }
    }
    out.push(quote);
    out
}

#[cfg(test)]
mod tests {
    use super::repr;

    #[test]
    fn follows_python() {
        assert_eq!(repr("abc"), "'abc'");
        assert_eq!(repr("it's"), "\"it's\"");
        assert_eq!(repr("it's \"x\""), "'it\\'s \"x\"'");
        assert_eq!(repr("a\tb\\c\n"), "'a\\tb\\\\c\\n'");
        assert_eq!(repr("h\u{e9}llo w\u{f6}rld"), "'h\u{e9}llo w\u{f6}rld'");
        assert_eq!(repr("\u{7f}\u{0}\u{a0}"), "'\\x7f\\x00\\xa0'");
        assert_eq!(repr("\u{200d}\u{2028}"), "'\\u200d\\u2028'");
        assert_eq!(repr("\u{1F44D}\u{1F3FD} x"), "'\u{1F44D}\u{1F3FD} x'");
        assert_eq!(repr("\u{e0001}"), "'\\U000e0001'");
    }
}
