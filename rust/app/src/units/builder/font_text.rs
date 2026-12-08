//! The wording of a font that FreeType refuses, as Pillow prints it (`FT_Error_String`), for the
//! message of `--font`. `pilkit` reports the error by the name `freetype-rs` gives it ("Locations
//! missing"); the original prints FreeType's own text ("locations (loca) table missing").

/// `freetype-rs` display text, FreeType text (generated from `freetype-rs` 0.38 `error.rs` and the
/// `fterrdef.h` of the bundled FreeType).
const FREETYPE_TEXT: &[(&str, &str)] = &[
    ("Cannot open resource", "cannot open resource"),
    ("Unknown file format", "unknown file format"),
    ("Invalid file format", "broken file"),
    ("Invalid version", "invalid FreeType version"),
    ("Lower module version", "module version is too low"),
    ("Invalid argument", "invalid argument"),
    ("Unimplemented feature", "unimplemented feature"),
    ("Invalid table", "broken table"),
    ("Invalid offset", "broken offset within table"),
    ("Array too large", "array allocation size too large"),
    ("Missing module", "missing module"),
    ("Missing property", "missing property"),
    ("Invalid glyph index", "invalid glyph index"),
    ("Invalid character code", "invalid character code"),
    ("Invalid glyph format", "unsupported glyph image format"),
    ("Cannot render glyph", "cannot render this glyph format"),
    ("Invalid outline", "invalid outline"),
    ("Invalid composite", "invalid composite glyph"),
    ("Too many hints", "too many hints"),
    ("Invalid pixel size", "invalid pixel size"),
    ("Invalid handle", "invalid object handle"),
    ("Invalid library handle", "invalid library handle"),
    ("Invalid driver handle", "invalid module handle"),
    ("Invalid face handle", "invalid face handle"),
    ("Invalid size handle", "invalid size handle"),
    ("Invalid slot handle", "invalid glyph slot handle"),
    ("Invalid char map handle", "invalid charmap handle"),
    ("Invalid cache handle", "invalid cache manager handle"),
    ("Invalid stream handle", "invalid stream handle"),
    ("Too many drivers", "too many modules"),
    ("Too many extensions", "too many extensions"),
    ("Out of memory", "out of memory"),
    ("Unlisted object", "unlisted object"),
    ("Cannot open stream", "cannot open stream"),
    ("Invalid stream seek", "invalid stream seek"),
    ("Invalid stream skip", "invalid stream skip"),
    ("Invalid stream read", "invalid stream read"),
    ("Invalid stream operation", "invalid stream operation"),
    ("Invalid frame operation", "invalid frame operation"),
    ("Nested frame access", "nested frame access"),
    ("Invalid frame read", "invalid frame read"),
    ("Raster uninitialized", "raster uninitialized"),
    ("Raster corrupted", "raster corrupted"),
    ("Raster overflow", "raster overflow"),
    ("Raster negative height", "negative height while rastering"),
    ("Too many caches", "too many registered caches"),
    ("Invalid opcode", "invalid opcode"),
    ("Too few arguments", "too few arguments"),
    ("Stack overflow", "stack overflow"),
    ("Code overflow", "code overflow"),
    ("Bad argument", "bad argument"),
    ("Divide by zero", "division by zero"),
    ("Invalid reference", "invalid reference"),
    ("Debug op code", "found debug opcode"),
    (
        "ENDF in exec stream",
        "found ENDF opcode in execution stream",
    ),
    ("Nested DEFS", "nested DEFS"),
    ("Invalid code range", "invalid code range"),
    ("Execution too long", "execution context too long"),
    ("Too many function defs", "too many function definitions"),
    (
        "Too many instruction defs",
        "too many instruction definitions",
    ),
    ("Table missing", "SFNT font table missing"),
    (
        "Horiz header missing",
        "horizontal header (hhea) table missing",
    ),
    ("Locations missing", "locations (loca) table missing"),
    ("Name table missing", "name table missing"),
    ("C map table missing", "character map (cmap) table missing"),
    (
        "Hmtx table missing",
        "horizontal metrics (hmtx) table missing",
    ),
    ("Post table missing", "PostScript (post) table missing"),
    ("Invalid horiz metrics", "invalid horizontal metrics"),
    (
        "Invalid char map format",
        "invalid character map (cmap) format",
    ),
    ("Invalid p pem", "invalid ppem value"),
    ("Invalid vert metrics", "invalid vertical metrics"),
    ("Could not find context", "could not find context"),
    (
        "Invalid post table format",
        "invalid PostScript (post) table format",
    ),
    ("Invalid post table", "invalid PostScript (post) table"),
    ("Syntax", "opcode syntax error"),
    ("Stack underflow", "argument stack underflow"),
    ("Ignore", "ignore"),
    ("No unicode glyph name", "no Unicode glyph name found"),
    ("Missing startfont field", "`STARTFONT' field missing"),
    ("Missing font field", "`FONT' field missing"),
    ("Missing size field", "`SIZE' field missing"),
    (
        "Missing fontboundingbox field",
        "`FONTBOUNDINGBOX' field missing",
    ),
    ("Missing chars field", "`CHARS' field missing"),
    ("Missing startchar field", "`STARTCHAR' field missing"),
    ("Missing encoding field", "`ENCODING' field missing"),
    ("Missing bbx field", "`BBX' field missing"),
    ("Bbx too big", "`BBX' too big"),
    (
        "Corrupted font header",
        "Font header corrupted or missing fields",
    ),
    (
        "Corrupted font glyphs",
        "Font glyphs corrupted or missing fields",
    ),
];

const MARK: &str = "(FontError: ";

/// `message` with a trailing `(FontError: <freetype-rs text>)` reworded as the original prints it.
/// `bytes` is the font file: FreeType 2.13 (in memory, here) and the 2.14 of Pillow's wheel answer
/// differently for a file too short for any header, which `pilkit` reports as "Invalid stream
/// operation"; the original then says "broken file" for a plain-text file of at least 17 bytes and
/// "unknown file format" for anything else (measured; a few short text files differ).
pub fn pillow_wording(message: &str, bytes: &[u8]) -> String {
    let Some(at) = message.rfind(MARK) else {
        return message.to_string();
    };
    let Some(name) = message[at + MARK.len()..].strip_suffix(')') else {
        return message.to_string();
    };
    let text = if name == "Invalid stream operation" {
        if bytes.len() >= 17 && bytes.is_ascii() {
            "broken file"
        } else {
            "unknown file format"
        }
    } else {
        match FREETYPE_TEXT.iter().find(|(shown, _)| *shown == name) {
            Some((_, text)) => text,
            None => return message.to_string(),
        }
    };
    format!("{}({text})", &message[..at])
}

#[cfg(test)]
mod tests {
    use super::pillow_wording;

    const HEAD: &str = "--font f.ttf: not a readable TrueType/OpenType font ";

    fn reworded(freetype: &str, bytes: &[u8]) -> String {
        pillow_wording(&format!("{HEAD}(FontError: {freetype})"), bytes)
            .strip_prefix(HEAD)
            .unwrap()
            .to_string()
    }

    #[test]
    fn a_text_file_an_empty_file_and_a_truncated_font_read_as_in_the_original() {
        // the original, run on the same files (Pillow 12.1.1 / FreeType 2.14.1)
        assert_eq!(
            reworded("Invalid stream operation", b"this is not a font"),
            "(broken file)"
        );
        assert_eq!(
            reworded("Invalid stream operation", b""),
            "(unknown file format)"
        );
        assert_eq!(
            reworded("Invalid stream operation", b"short"),
            "(unknown file format)"
        );
        assert_eq!(reworded("Invalid file format", b"x"), "(broken file)");
        assert_eq!(
            reworded("Unknown file format", b"x"),
            "(unknown file format)"
        );
        assert_eq!(
            reworded("Locations missing", b"x"),
            "(locations (loca) table missing)"
        );
        assert_eq!(
            reworded("Hmtx table missing", b"x"),
            "(horizontal metrics (hmtx) table missing)"
        );
        assert_eq!(reworded("Invalid table", b"x"), "(broken table)");
    }

    #[test]
    fn what_is_not_a_freetype_error_is_left_alone() {
        for text in [
            "--font f.ttf: no such file",
            "x (FontError: cannot open resource: denied)",
            "x (FontError: Locations missing) tail",
        ] {
            assert_eq!(pillow_wording(text, b"x"), text);
        }
    }
}
