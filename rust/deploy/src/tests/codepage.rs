//! `_decode_output` with Python's `"oem"` codec: the output of a native Windows tool in the OEM code
//! page of the PC. Expected texts come from Python 3.12 (`bytes(...).decode("cp852")` and so on).

use crate::codepage::{code_page_of, decode};
use crate::sys::{decode_output, finish_command};

fn read(page: u32, bytes: &[u8]) -> String {
    decode(page, bytes).unwrap_or_else(|| panic!("code page {page} is not supported"))
}

#[test]
fn polish_and_central_european_pages() {
    // cp852 (OEM of Polish Windows): 0xA9 e with ogonek, 0xE7 s with caron
    assert_eq!(read(852, b"dost\xa9pu \xe7"), "dost\u{119}pu \u{161}");
    // cp1250 (ANSI of Polish Windows): a, s, z with their marks
    assert_eq!(read(1250, &[0xb9, 0x9c, 0xbf]), "\u{105}\u{15b}\u{17c}");
}

#[test]
fn western_pages() {
    assert_eq!(
        read(437, &[0x82, 0x81, 0xe1, 0xf8]),
        "\u{e9}\u{fc}\u{df}\u{b0}"
    );
    assert_eq!(read(850, &[0x9b, 0xd5, 0xe7]), "\u{f8}\u{131}\u{fe}");
    assert_eq!(read(858, &[0xd5]), "\u{20ac}");
    assert_eq!(read(1252, &[0x80, 0xe9]), "\u{20ac}\u{e9}");
}

#[test]
fn other_oem_pages() {
    assert_eq!(read(866, &[0x80, 0xa0, 0xf1]), "\u{410}\u{430}\u{451}");
    assert_eq!(read(737, &[0x80, 0xe0]), "\u{391}\u{3c9}");
    assert_eq!(read(775, &[0xa7]), "\u{a6}");
    assert_eq!(read(932, &[0x82, 0xa0]), "\u{3042}");
}

#[test]
fn utf8_as_oem_page_and_ascii_everywhere() {
    assert_eq!(read(65001, "zażółć".as_bytes()), "zażółć");
    for page in [
        437, 737, 775, 850, 852, 857, 858, 866, 932, 1250, 1252, 65001,
    ] {
        assert_eq!(
            read(page, b"Boot0001* rEFInd"),
            "Boot0001* rEFInd",
            "{page}"
        );
    }
}

#[test]
fn bytes_the_page_leaves_undefined_become_replacement_characters() {
    // cp857 has no character at 0xD5; Python's "replace" gives U+FFFD, and so does the table
    assert_eq!(read(857, &[b'a', 0xd5]), "a\u{fffd}");
    // a broken UTF-8 sequence
    assert_eq!(read(65001, b"a\xffb"), "a\u{fffd}b");
}

#[test]
fn a_page_without_a_table_is_not_supported() {
    assert!(decode(9999, b"x").is_none());
    assert!(decode(0, b"x").is_none());
}

#[test]
fn codec_names() {
    assert_eq!(code_page_of("cp852"), Some(852));
    assert_eq!(code_page_of("CP437"), Some(437));
    assert_eq!(code_page_of("utf-8"), None);
    assert_eq!(code_page_of("cp"), None);
    assert_eq!(code_page_of("cpx1"), None);
}

#[test]
fn decode_output_reads_the_named_page_and_normalises_newlines() {
    assert_eq!(
        decode_output(b"e\x82\r\nz\xa9\r", "cp437"),
        "e\u{e9}\nz\u{2310}\n"
    );
    assert_eq!(decode_output(b"\xa9", "cp852"), "\u{119}");
    // an unknown codec is Python's LookupError case: the bytes are read as UTF-8
    assert_eq!(decode_output("ż".as_bytes(), "cp9999"), "ż");
    assert_eq!(decode_output("ż".as_bytes(), "no-such-codec"), "ż");
}

#[test]
fn oem_output_of_a_windows_tool_goes_through_the_chosen_page() {
    // bcdedit in German OEM page 850: "Zugriff verweigert" with u-umlaut at 0x81 in cp437 and cp850
    let out = finish_command(
        "bcdedit",
        5,
        b"Zugriff verweigert, f\x81r Admin\r\n",
        b"",
        "cp850",
        true,
    );
    assert_eq!(out.stdout, "Zugriff verweigert, f\u{fc}r Admin\n");
    // the same bytes of a PowerShell child are UTF-8 and stay what they are
    let ps = finish_command("pwsh", 0, "f\u{fc}r\r\n".as_bytes(), b"", "cp850", true);
    assert_eq!(ps.stdout, "f\u{fc}r\n");
}
