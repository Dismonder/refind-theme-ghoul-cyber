//! `render::types::resolve` is `Path.resolve()` (non-strict): a path that does not exist yet still has
//! its `.` and `..` folded. Expected values come from Python 3.12.10 on Windows (`Path(x).resolve()`
//! on a folder holding `real/`), e.g. `T\new\..\x` -> `T\x`, `T\new\..\..\zz` -> `parent(T)\zz`.

use render::types::resolve;
use std::path::PathBuf;

fn fixture() -> (tempfile::TempDir, PathBuf) {
    let dir = tempfile::tempdir().unwrap();
    std::fs::create_dir(dir.path().join("real")).unwrap();
    let root = resolve(dir.path());
    (dir, root)
}

#[test]
fn dot_dot_after_a_missing_folder_is_folded() {
    let (dir, root) = fixture();
    let base = dir.path();
    assert_eq!(resolve(&base.join("new").join("..").join("x")), root.join("x"));
    assert_eq!(
        resolve(&base.join("new").join("deeper").join("..").join("..").join("x")),
        root.join("x")
    );
    assert_eq!(
        resolve(&base.join("real").join("..").join("new").join("..").join("y")),
        root.join("y")
    );
    assert_eq!(
        resolve(&base.join("new").join("..").join("..").join("zz")),
        root.parent().unwrap().join("zz")
    );
}

#[test]
fn single_dot_and_plain_missing_tail() {
    let (dir, root) = fixture();
    assert_eq!(
        resolve(&dir.path().join("new").join(".").join("x")),
        root.join("new").join("x")
    );
}

#[test]
fn relative_path_goes_through_the_current_folder() {
    let cwd = resolve(&std::env::current_dir().unwrap());
    assert_eq!(resolve(&PathBuf::from("new/../rel")), cwd.join("rel"));
}

#[cfg(windows)]
#[test]
fn existing_part_takes_the_case_of_the_file_system() {
    // Python: R:\PROJECTS\...\T\real\new\..\w -> R:\projects\...\T\real\w
    let (dir, root) = fixture();
    let shouty = PathBuf::from(dir.path().to_string_lossy().to_uppercase());
    assert_eq!(
        resolve(&shouty.join("real").join("new").join("..").join("w")),
        root.join("real").join("w")
    );
}

#[cfg(windows)]
#[test]
fn root_has_no_parent() {
    // Python: C:\..\q -> C:\q
    assert_eq!(resolve(&PathBuf::from(r"C:\..\q")), PathBuf::from(r"C:\q"));
}
