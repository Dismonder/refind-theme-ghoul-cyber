//! The real `Host`: `git` as a child process, the folder rule of the builder's program folder, and
//! `build_package` on `render::build_theme_with_progress` and the `zip` crate.

use std::fs::File;
use std::io::Write;
use std::path::{Path, PathBuf};
use std::time::SystemTime;

use render::types::{HardwareInfo, NUMBERED_CARDS, Resolution, THEME_NAME, resolve};
use serde_json::{Value, json};
use zip::write::SimpleFileOptions;
use zip::{CompressionMethod, DateTime, ZipWriter};

use crate::release::{
    Console, GitRun, Host, RESOLUTIONS, install_txt, package_name, sort_key, truthy,
};

const HOME_ENV: &str = "GHOUL_CYBER_HOME";

/// The original's `REPO`: the program folder of the builder (`GHOUL_CYBER_HOME`, else the nearest
/// ancestor of the executable that holds `themes/`, else the current directory).
pub fn repo_dir() -> PathBuf {
    if let Some(home) = std::env::var_os(HOME_ENV).filter(|home| !home.is_empty()) {
        return resolve(Path::new(&home));
    }
    if let Ok(exe) = std::env::current_exe()
        && let Some(found) = resolve(&exe)
            .ancestors()
            .skip(1)
            .find(|dir| dir.join("themes").is_dir())
    {
        return found.to_path_buf();
    }
    resolve(&std::env::current_dir().unwrap_or_default())
}

pub struct RealHost {
    pub repo: PathBuf,
}

impl Host for RealHost {
    fn repo(&self) -> &Path {
        &self.repo
    }

    fn skins(&self) -> Vec<String> {
        render::list_skins(&self.repo.join("themes"))
    }

    fn git(&self, args: &[String]) -> std::io::Result<GitRun> {
        let output = std::process::Command::new("git").args(args).output()?;
        Ok(GitRun {
            success: output.status.success(),
            stdout: String::from_utf8_lossy(&output.stdout).into_owned(),
        })
    }

    fn cpu_count(&self) -> usize {
        std::thread::available_parallelism().map_or(2, std::num::NonZero::get)
    }

    fn build_package(
        &self,
        console: &Console,
        theme: &str,
        res: &str,
        version: &str,
        out_dir: &Path,
    ) -> Result<(String, u64), String> {
        build_package(&self.repo, console, theme, res, version, out_dir)
    }
}

/// The options of a ready-made package: its resolution, no hardware rows, the default numbering.
pub fn package_options(width: i64, height: i64) -> Result<Value, String> {
    let mut options = render::options::default_options().map_err(|e| e.to_string())?;
    let Value::Object(map) = &mut options else {
        return Err("default options are not an object".to_string());
    };
    map.insert(
        "layout.resolution".to_string(),
        json!(format!("{width}x{height}")),
    );
    map.insert("hud.hardware".to_string(), json!(false));
    map.insert("cards.order".to_string(), json!({"$tuple": NUMBERED_CARDS}));
    Ok(options)
}

/// `Path.rglob("*")` files below `root`, as slash-separated names, in `sorted()` order.
fn files_below(root: &Path) -> std::io::Result<Vec<(Vec<String>, PathBuf)>> {
    fn walk(
        dir: &Path,
        prefix: &[String],
        out: &mut Vec<(Vec<String>, PathBuf)>,
    ) -> std::io::Result<()> {
        for entry in std::fs::read_dir(dir)? {
            let entry = entry?;
            let path = entry.path();
            let mut parts = prefix.to_vec();
            parts.push(entry.file_name().to_string_lossy().into_owned());
            if path.is_dir() {
                walk(&path, &parts, out)?;
            } else if path.is_file() {
                out.push((parts, path));
            }
        }
        Ok(())
    }
    let mut files = Vec::new();
    walk(root, &[], &mut files)?;
    files.sort_by_cached_key(|(parts, _)| parts.iter().map(|p| sort_key(p)).collect::<Vec<_>>());
    Ok(files)
}

/// The zip timestamp of a file (`ZipInfo.from_file`: its modification time, not before 1980).
fn zip_time(time: SystemTime) -> DateTime {
    let seconds = time
        .duration_since(SystemTime::UNIX_EPOCH)
        .map_or(0, |d| d.as_secs());
    let (days, rest) = (
        i64::try_from(seconds / 86_400).unwrap_or(0),
        seconds % 86_400,
    );
    // civil date from days since 1970-01-01 (Howard Hinnant's algorithm)
    let z = days + 719_468;
    let era = z.div_euclid(146_097);
    let doe = z.rem_euclid(146_097);
    let yoe = (doe - doe / 1_460 + doe / 36_524 - doe / 146_096) / 365;
    let year = yoe + era * 400;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let day = doy - (153 * mp + 2) / 5 + 1;
    let month = if mp < 10 { mp + 3 } else { mp - 9 };
    let year = year + i64::from(month <= 2);
    DateTime::from_date_and_time(
        u16::try_from(year).unwrap_or(1980).max(1980),
        u8::try_from(month).unwrap_or(1),
        u8::try_from(day).unwrap_or(1),
        u8::try_from(rest / 3_600).unwrap_or(0),
        u8::try_from(rest % 3_600 / 60).unwrap_or(0),
        u8::try_from(rest % 60).unwrap_or(0),
    )
    .unwrap_or_default()
}

fn file_options(path: &Path) -> SimpleFileOptions {
    let modified = std::fs::metadata(path)
        .and_then(|m| m.modified())
        .unwrap_or(SystemTime::now());
    SimpleFileOptions::default()
        .compression_method(CompressionMethod::Deflated)
        .compression_level(Some(9))
        .last_modified_time(zip_time(modified))
        .unix_permissions(0o644)
}

fn add_file(
    archive: &mut ZipWriter<File>,
    path: &Path,
    name: &str,
) -> Result<(), Box<dyn std::error::Error>> {
    archive.start_file(name, file_options(path))?;
    archive.write_all(&std::fs::read(path)?)?;
    Ok(())
}

/// `build_package(theme, res, version, out_dir)`: build one theme at one resolution and zip it.
pub fn build_package(
    repo: &Path,
    console: &Console,
    theme: &str,
    res: &str,
    version: &str,
    out_dir: &Path,
) -> Result<(String, u64), String> {
    let Some((_, (width, height))) = RESOLUTIONS.iter().find(|(name, _)| *name == res) else {
        return Err(format!("unknown resolution {res}"));
    };
    let (width, height) = (*width, *height);
    let options = package_options(width, height)?;
    let skin = if theme == THEME_NAME {
        None
    } else {
        Some(render::load_skin(theme, &repo.join("themes")).map_err(|e| e.to_string())?)
    };
    let fan_art = match &skin {
        Some(skin) => {
            let folder = skin.art.parent().unwrap_or(Path::new("."));
            let text =
                std::fs::read_to_string(folder.join("theme.json")).map_err(|e| e.to_string())?;
            let config: Value = serde_json::from_str(&text).map_err(|e| e.to_string())?;
            config.get("fan_art").is_some_and(truthy)
        }
        None => false,
    };
    let target = out_dir.join(package_name(version, theme, res));
    let raw = tempfile::Builder::new()
        .prefix("ghoul-release-")
        .tempdir()
        .map_err(|e| e.to_string())?;
    let built = raw.path().join(THEME_NAME);
    render::build_theme_with_progress(
        repo,
        &built,
        Resolution { width, height },
        &HardwareInfo::default(),
        None,
        skin.as_ref(),
        Some(&options),
        &mut |step, message| console.println(&format!("[{step}/5] {message}")),
    )
    .map_err(|e| e.to_string())?;

    let write = || -> Result<(), Box<dyn std::error::Error>> {
        let mut archive = ZipWriter::new(File::create(&target)?);
        for (parts, path) in files_below(&built)? {
            add_file(
                &mut archive,
                &path,
                &format!("{THEME_NAME}/{}", parts.join("/")),
            )?;
        }
        let install = install_txt(version, theme, res, width, height);
        archive.start_file(
            "INSTALL.txt",
            SimpleFileOptions::default()
                .compression_method(CompressionMethod::Deflated)
                .compression_level(Some(9))
                .last_modified_time(zip_time(SystemTime::now()))
                .unix_permissions(0o600),
        )?;
        archive.write_all(install.as_bytes())?;
        if fan_art {
            add_file(
                &mut archive,
                &repo.join("themes").join("FAN-ART.md"),
                "FAN-ART.md",
            )?;
        }
        add_file(&mut archive, &repo.join("LICENSE"), "LICENSE")?;
        archive.finish()?;
        Ok(())
    };
    write().map_err(|e| e.to_string())?;
    let size = std::fs::metadata(&target).map_err(|e| e.to_string())?.len();
    let name = target
        .file_name()
        .map(|n| n.to_string_lossy().into_owned())
        .unwrap_or_default();
    Ok((name, size))
}
