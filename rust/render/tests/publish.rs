//! `publish_owned_theme` keeps every published file inside the output folder (`_safe_child` in the
//! original raises "path escapes managed root" when a path resolves outside it, e.g. through a link).

use render::build::publish_owned_theme;
use render::types::{Geometry, resolve};
use std::path::Path;

fn staging_with_all_files(geometry: &Geometry) -> tempfile::TempDir {
    let staging = tempfile::tempdir().unwrap();
    for relative in geometry.owned_relative_paths() {
        let path = staging.path().join(relative);
        std::fs::create_dir_all(path.parent().unwrap()).unwrap();
        std::fs::write(path, b"new").unwrap();
    }
    staging
}

/// A directory link `link` -> `target` (a junction on Windows: symlinks need a privilege there).
fn dir_link(target: &Path, link: &Path) -> bool {
    #[cfg(unix)]
    let made = std::os::unix::fs::symlink(target, link).is_ok();
    #[cfg(windows)]
    let made = std::process::Command::new("cmd")
        .args(["/C", "mklink", "/J"])
        .arg(link)
        .arg(target)
        .output()
        .is_ok_and(|o| o.status.success());
    if !made {
        println!("SKIP: cannot create a directory link here");
    }
    made
}

#[test]
fn publishes_the_owned_files() {
    let geometry = Geometry::configure(768, 240, 1.125);
    let staging = staging_with_all_files(&geometry);
    let output = tempfile::tempdir().unwrap();
    let files = publish_owned_theme(staging.path(), &output.path().join("theme"), &geometry).unwrap();
    assert_eq!(files.len(), geometry.owned_relative_paths().len());
    assert!(files.iter().all(|f| f.is_file()));
}

#[test]
fn a_link_leading_out_of_the_output_folder_is_refused() {
    let geometry = Geometry::configure(768, 240, 1.125);
    let staging = staging_with_all_files(&geometry);
    let temp = tempfile::tempdir().unwrap();
    let output = resolve(&temp.path().join("theme"));
    let outside = temp.path().join("outside");
    std::fs::create_dir_all(&output).unwrap();
    std::fs::create_dir_all(&outside).unwrap();
    if !dir_link(&outside, &output.join("icons")) {
        return;
    }
    let first_icon = geometry
        .owned_relative_paths()
        .into_iter()
        .find(|p| p.starts_with("icons/"))
        .unwrap();
    let e = publish_owned_theme(staging.path(), &output, &geometry).unwrap_err();
    assert_eq!(e.to_string(), format!("path escapes managed root: {first_icon}"));
    assert_eq!(
        std::fs::read_dir(&outside).unwrap().count(),
        0,
        "nothing written through the link"
    );
}
