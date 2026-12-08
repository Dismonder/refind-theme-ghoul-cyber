//! Pillow's decompression-bomb guard: a header that claims more than `2 * MAX_IMAGE_PIXELS` pixels
//! is refused before anything is allocated (`Image._decompression_bomb_check`, error case).

use pilkit::Error;
use pilkit::codec::decode_rgba;

const BOMB: &str =
    "Image size (4294836225 pixels) exceeds limit of 178956970 pixels, could be decompression bomb DOS attack.";

fn crc32(data: &[u8]) -> u32 {
    let mut c = !0u32;
    for &b in data {
        c ^= b as u32;
        for _ in 0..8 {
            c = if c & 1 != 0 { 0xEDB88320 ^ (c >> 1) } else { c >> 1 };
        }
    }
    !c
}

fn chunk(out: &mut Vec<u8>, kind: &[u8; 4], body: &[u8]) {
    out.extend((body.len() as u32).to_be_bytes());
    let start = out.len();
    out.extend(kind);
    out.extend(body);
    let crc = crc32(&out[start..]);
    out.extend(crc.to_be_bytes());
}

fn msg(e: Error) -> String {
    match e {
        Error::Decode(m) => m,
        other => panic!("unexpected error kind: {other}"),
    }
}

#[test]
fn jpeg_header_bomb_refused() {
    // SOI, SOF0 (65535x65535, 3 components 4:4:4), nothing else: ~100 bytes that used to ask for 8 GB.
    let mut j = vec![0xFF, 0xD8, 0xFF, 0xC0, 0, 17, 8, 0xFF, 0xFF, 0xFF, 0xFF, 3];
    j.extend([1, 0x11, 0, 2, 0x11, 1, 3, 0x11, 1]);
    assert_eq!(msg(decode_rgba(&j).err().unwrap()), BOMB);
}

#[test]
fn png_header_bomb_refused() {
    let mut p = b"\x89PNG\r\n\x1a\n".to_vec();
    let mut ihdr = Vec::new();
    ihdr.extend(65535u32.to_be_bytes());
    ihdr.extend(65535u32.to_be_bytes());
    ihdr.extend([8, 6, 0, 0, 0]);
    chunk(&mut p, b"IHDR", &ihdr);
    chunk(&mut p, b"IDAT", &[0x78, 0x9c, 0, 0]);
    assert_eq!(msg(decode_rgba(&p).err().unwrap()), BOMB);
}
