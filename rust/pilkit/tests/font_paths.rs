//! Fonts under a non-ASCII path must open (FreeType's path API is narrow-string only; Pillow reads
//! such files into memory), with the same metrics and glyphs as from an ASCII path, collections included.

use pilkit::draw::Draw;
use pilkit::font::Font;
use pilkit::{Image, Mode};
use std::path::{Path, PathBuf};

const TEXT: &str = "Zażółć gęślą jaźń フォント 0O1l";

fn snapshot(path: &Path, index: isize) -> (f64, [f64; 4], Vec<u8>) {
    let font = Font::truetype_index(path, 24.0, index).unwrap_or_else(|e| panic!("{}: {e}", path.display()));
    let mut img = Image::new(Mode::Rgba, 400, 48, &[0, 0, 0, 255]).unwrap();
    Draw::new(&mut img)
        .text((4.0, 4.0), TEXT, Some(&[255, 255, 255, 255]), &font, None, 0.0, None)
        .unwrap();
    (
        font.getlength(TEXT).unwrap(),
        font.getbbox(TEXT, None, 0.0).unwrap(),
        img.data,
    )
}

/// Copies `src` to `<tmp>/<dir>/<name>`; the file is left for the OS temp cleanup.
fn copy_to(dir: &str, name: &str, src: &str) -> PathBuf {
    let d = PathBuf::from(env!("CARGO_TARGET_TMPDIR")).join(dir);
    std::fs::create_dir_all(&d).unwrap();
    let dst = d.join(name);
    std::fs::copy(src, &dst).unwrap();
    dst
}

fn same_from_unicode_path(src: &str, index: isize, tag: &str) {
    if !Path::new(src).exists() {
        eprintln!("SKIP {tag}: {src} not present on this machine");
        return;
    }
    let plain = copy_to(tag, "plain.font", src);
    let unicode = copy_to(&format!("{tag}-ścieżka"), "zażółć-フォント.ttf", src);
    assert_eq!(snapshot(&plain, index), snapshot(&unicode, index));
}

#[test]
fn ttf_from_non_ascii_path() {
    same_from_unicode_path("C:/Windows/Fonts/consola.ttf", 0, "font-ttf");
}

#[test]
fn ttc_face_index_from_non_ascii_path() {
    // msgothic.ttc holds several faces: index 1 must still select the second one.
    same_from_unicode_path("C:/Windows/Fonts/msgothic.ttc", 1, "font-ttc");
}

#[test]
fn missing_font_is_a_font_error() {
    let e = Font::truetype(Path::new("no-such-dir/ń.ttf"), 12.0).err().unwrap();
    assert!(matches!(e, pilkit::Error::Font(_)), "{e}");
}
