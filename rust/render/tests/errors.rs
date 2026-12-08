//! The messages of `ThemeError` equal the Python `ThemeError` texts (expected strings taken from the
//! original: `python -c "import build_and_deploy_theme as b; ..."`).

use render::assets::discover_assets;
use render::fonts::find_font;
use render::options::parse_hex_color;
use render::{ThemeError, load_skin};
use std::path::Path;

#[test]
fn messages_match_python() {
    let dir = tempfile::tempdir().unwrap();
    // discover_assets: a missing folder, then an empty one
    let missing = dir.path().join("nope");
    let e = discover_assets(&missing).unwrap_err();
    assert_eq!(
        e.to_string(),
        format!("source directory does not exist: {}", missing.display())
    );
    let e = discover_assets(dir.path()).unwrap_err();
    assert!(matches!(e, ThemeError::MissingAsset { .. }));
    assert_eq!(
        e.to_string(),
        format!("background: missing PNG/JPG/JPEG asset in {}", dir.path().display())
    );
    // two files with the same stem
    for name in ["background.png", "BACKGROUND.jpg"] {
        std::fs::write(dir.path().join(name), b"x").unwrap();
    }
    assert_eq!(
        discover_assets(dir.path()).unwrap_err().to_string(),
        "background: multiple matching assets: BACKGROUND.jpg, background.png"
    );
    // colours
    assert_eq!(
        parse_hex_color("#GG0000").unwrap_err().to_string(),
        "invalid color (expected #RRGGBB): #GG0000"
    );
    assert_eq!(parse_hex_color(" #ff003c ").unwrap(), [255, 0, 60]);
    // skins
    let repo = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../themes");
    let e = load_skin("Bad Name", &repo).unwrap_err().to_string();
    assert!(
        e.starts_with("unknown theme 'Bad Name'; available: ghoul-cyber, chainsaw-devil, "),
        "{e}"
    );
    // --font
    let e = find_font(Some(Path::new("no-such-font.ttf")), 12).err().unwrap();
    assert_eq!(e.to_string(), "--font no-such-font.ttf: no such file");
    let fake = dir.path().join("fake.ttf");
    std::fs::write(&fake, b"not a font").unwrap();
    let e = find_font(Some(&fake), 12).err().unwrap().to_string();
    assert!(
        e.starts_with(&format!(
            "--font {}: not a readable TrueType/OpenType font (",
            fake.display()
        )),
        "{e}"
    );
}
