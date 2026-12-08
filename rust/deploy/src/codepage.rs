//! Windows code pages, for the output of native Windows tools.
//!
//! The original decodes it with Python's `"oem"` codec (`_command_encoding`): the OEM code page the
//! system reports (`GetOEMCP`, 852 on Polish Windows), with `errors="replace"`. This file does the
//! same for every page a Windows can have as OEM page:
//!
//! * 65001: UTF-8 (the "Beta: use Unicode UTF-8" setting makes it the OEM page);
//! * 437, 720, 737, 775, 850, 852, 855, 857, 858, 860-863, 865, 869: the tables of `cp_tables.rs`
//!   (`encoding_rs` has none of the IBM pages except 866);
//! * 866, 874, 1250-1258, 932, 936, 949, 950: `encoding_rs`.
//!
//! A byte that is invalid in the page becomes U+FFFD. A page that is none of these gives `None`
//! (Python's `LookupError` case: the caller reads the bytes as UTF-8).

use crate::cp_tables::HIGH_HALF;

/// `"cp852"` -> 852; `None` for any other spelling.
pub fn code_page_of(codec: &str) -> Option<u32> {
    let digits = codec.get(..2).filter(|p| p.eq_ignore_ascii_case("cp"))?;
    codec[digits.len()..].parse().ok()
}

/// `data` read in `code_page`, or `None` when the page is not supported.
pub fn decode(code_page: u32, data: &[u8]) -> Option<String> {
    if code_page == 65001 {
        return Some(String::from_utf8_lossy(data).into_owned());
    }
    if let Some((_, high)) = HIGH_HALF.iter().find(|(page, _)| *page == code_page) {
        let high: Vec<char> = high.chars().collect();
        return Some(
            data.iter()
                .map(|&byte| match byte {
                    0..=0x7f => char::from(byte),
                    _ => high[usize::from(byte) - 0x80],
                })
                .collect(),
        );
    }
    let label = match code_page {
        866 => "ibm866".to_string(),
        874 => "windows-874".to_string(),
        932 => "shift_jis".to_string(),
        936 => "gbk".to_string(),
        949 => "euc-kr".to_string(),
        950 => "big5".to_string(),
        1250..=1258 => format!("windows-{code_page}"),
        _ => return None,
    };
    let encoding = encoding_rs::Encoding::for_label(label.as_bytes())?;
    Some(encoding.decode_without_bom_handling(data).0.into_owned())
}
