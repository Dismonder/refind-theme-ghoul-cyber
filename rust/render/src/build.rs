//! `build_theme` and the orchestration around it: skins, validation, publication.

use crate::assets::{discover_assets, load_ai_icon, open_rgba, read_rgba, recolor_accent, resize_asset, tool_card};
use crate::background::{BackgroundArgs, render_background};
use crate::error::{Result, ThemeError};
use crate::fonts::set_preferred_font;
use crate::icons::{CardSpec, render_cyber_card, render_cyber_icon, render_cyber_selection_frame, render_reboot_icon};
use crate::numbers::{apply_card_number, card_number_for, card_numbers};
use crate::options::render_theme_conf;
use crate::options::{Opts, accent_of, default_options, icon_geometry, nest_options, parse_hex_color, py_eq};
use crate::pyjson;
use crate::types::{
    CARD_STEMS, DEFAULT_ACCENT, Geometry, HardwareInfo, Resolution, Skin, THEME_NAME, ThemeBuild, resolve,
};
use pilkit::{Image, Mode, codec};
use serde_json::{Map, Value, json};
use sha2::{Digest, Sha256};
use std::collections::BTreeSet;
use std::path::{Path, PathBuf};

/// `read_json_file(path, what)`: a small JSON file with every failure as a readable `ThemeError`.
pub fn read_json_file(path: &Path, what: &str) -> Result<Value> {
    const MAX_CONFIG_BYTES: u64 = 1_000_000;
    let meta = std::fs::metadata(path).map_err(|e| {
        if e.kind() == std::io::ErrorKind::NotFound {
            ThemeError::Message(format!("{what} not found: {}", path.display()))
        } else {
            ThemeError::Message(format!("cannot read {what} {}: {e}", path.display()))
        }
    })?;
    if meta.len() > MAX_CONFIG_BYTES {
        return Err(ThemeError::Message(format!(
            "{what} {} is larger than {} kB",
            path.display(),
            MAX_CONFIG_BYTES / 1000
        )));
    }
    let bytes =
        std::fs::read(path).map_err(|e| ThemeError::Message(format!("cannot read {what} {}: {e}", path.display())))?;
    let bytes = bytes.strip_prefix(b"\xEF\xBB\xBF").unwrap_or(&bytes);
    let text = std::str::from_utf8(bytes)
        .map_err(|_| ThemeError::Message(format!("{what} {} is not UTF-8 text", path.display())))?;
    serde_json::from_str(text).map_err(|e| ThemeError::Message(format!("cannot read {what} {}: {e}", path.display())))
}

/// `list_skins(skins_dir)`.
pub fn list_skins(skins_dir: &Path) -> Vec<String> {
    let Ok(entries) = std::fs::read_dir(skins_dir) else {
        return Vec::new();
    };
    let mut names: Vec<String> = entries
        .flatten()
        .filter(|e| e.path().join("theme.json").is_file())
        .map(|e| e.file_name().to_string_lossy().into_owned())
        .collect();
    names.sort();
    names
}

/// `load_skin(name, skins_dir)`: `themes/<name>/theme.json` and its `art.png`/`art.jpg`.
pub fn load_skin(name: &str, skins_dir: &Path) -> Result<Skin> {
    let folder = skins_dir.join(name);
    let config_path = folder.join("theme.json");
    let valid_name = name
        .chars()
        .next()
        .is_some_and(|c| c.is_ascii_lowercase() || c.is_ascii_digit())
        && name
            .chars()
            .all(|c| c.is_ascii_lowercase() || c.is_ascii_digit() || c == '-');
    if !valid_name || !config_path.is_file() {
        let mut available = vec![THEME_NAME.to_string()];
        available.extend(list_skins(skins_dir));
        return Err(ThemeError::UnknownTheme {
            name: name.into(),
            available: available.join(", "),
        });
    }
    let config = read_json_file(&config_path, "theme settings")?;
    let Value::Object(config) = config else {
        return Err(ThemeError::NotAnObject(config_path));
    };
    let art = [".png", ".jpg", ".jpeg"]
        .iter()
        .map(|s| folder.join(format!("art{s}")))
        .find(|p| p.is_file())
        .ok_or_else(|| ThemeError::MissingArt {
            name: name.into(),
            folder: folder.clone(),
        })?;
    let text = |key: &str, default: String| match config.get(key) {
        None => default,
        Some(Value::String(s)) => s.clone(),
        Some(other) => other.to_string(),
    };
    let accent_text = text("accent", "#FF003C".into());
    let brightness = match config.get("art_brightness") {
        None => 1.0,
        Some(Value::Number(n)) => n.as_f64().unwrap_or(1.0),
        Some(Value::String(s)) => s.trim().parse().unwrap_or(1.0),
        Some(Value::Bool(b)) => f64::from(u8::from(*b)),
        Some(_) => 1.0,
    };
    Ok(Skin {
        name: name.into(),
        art,
        accent: parse_hex_color(&accent_text)?,
        title: text("title", name.to_uppercase().replace('-', "_")),
        kanji: text("kanji", String::new()),
        tagline: text("tagline", String::new()),
        art_brightness: brightness,
    })
}

/// `OPTION_BY_KEY[key].default`: what `default_options()` holds, except for the two "multi" options whose
/// declared default lists the tools in another order than `default_options()` (which uses the order of
/// the choices). `install-state.json` compares against the declared one, so those two are always listed.
fn spec_default(key: &str, defaults: &Value) -> Option<Value> {
    let declared: Option<&[&str]> = match key {
        "refind.showtools" => Some(&[
            "firmware",
            "reboot",
            "shutdown",
            "shell",
            "memtest",
            "gdisk",
            "gptsync",
            "netboot",
            "mok_tool",
            "fwupdate",
            "apple_recovery",
            "windows_recovery",
            "csr_rotate",
            "install",
            "about",
            "bootorder",
            "hidden_tags",
        ]),
        "refind.hideui" => Some(&["hints", "badges", "label"]),
        _ => None,
    };
    match declared {
        Some(items) => Some(json!({"$tuple": items})),
        None => defaults.get(key).cloned(),
    }
}

fn sha256_file(path: &Path) -> Result<String> {
    let bytes = std::fs::read(path)?;
    Ok(Sha256::digest(&bytes).iter().map(|b| format!("{b:02x}")).collect())
}

fn native_path(root: &Path, relative: &str) -> PathBuf {
    relative.split('/').fold(root.to_path_buf(), |p, part| p.join(part))
}

/// `_safe_child(root, relative)`: the resolved child, which must stay inside the resolved root
/// (a link that leads out of it is refused).
fn safe_child(root: &Path, relative: &str) -> Result<PathBuf> {
    let root = resolve(root);
    let target = resolve(&native_path(&root, relative));
    if target.strip_prefix(&root).is_err() {
        return Err(ThemeError::Message(format!("path escapes managed root: {relative}")));
    }
    Ok(target)
}

fn png_header(path: &Path) -> std::io::Result<Option<(u32, u32, u8, u8)>> {
    let bytes = std::fs::read(path)?;
    if bytes.len() < 26 || !bytes.starts_with(b"\x89PNG\r\n\x1a\n") {
        return Ok(None);
    }
    let be = |i: usize| u32::from_be_bytes([bytes[i], bytes[i + 1], bytes[i + 2], bytes[i + 3]]);
    Ok(Some((be(16), be(20), bytes[24], bytes[25])))
}

/// `validate_theme(root, resolution, verify_images=...)`: re-open and validate every generated artifact.
pub fn validate_theme(root: &Path, resolution: Resolution, verify_images: bool) -> Result<Vec<PathBuf>> {
    let root = resolve(root);
    let mut files = Vec::new();
    let state_path = root.join("install-state.json");
    let invalid = |e: String| ThemeError::Message(format!("generated install-state.json is invalid: {e}"));
    let state: Value = serde_json::from_slice(&std::fs::read(&state_path).map_err(|e| invalid(e.to_string()))?)
        .map_err(|e| invalid(e.to_string()))?;
    if state.get("format_version") != Some(&json!(1))
        || state.get("resolution").and_then(Value::as_str) != Some(&resolution.to_string())
    {
        return Err(ThemeError::Message(
            "generated install-state.json has incompatible metadata".into(),
        ));
    }
    let mut geometry = Geometry::configure(768, 240, 1.125);
    if let Some(Value::Object(g)) = state.get("geometry") {
        // a theme built with custom icon sizes validates against those sizes
        geometry = Geometry::configure(
            g.get("big").and_then(Value::as_i64).unwrap_or(768),
            g.get("small").and_then(Value::as_i64).unwrap_or(240),
            g.get("selection_scale").and_then(Value::as_f64).unwrap_or(1.125),
        );
    }
    let hashes = state.get("sha256");
    for (relative_text, expected_size) in geometry.image_sizes() {
        let path = safe_child(&root, &relative_text)?;
        if !path.is_file() {
            return Err(ThemeError::Message(format!(
                "generated image is missing: {}",
                path.display()
            )));
        }
        let expected = if relative_text == "background.png" {
            (resolution.width, resolution.height)
        } else {
            expected_size
        };
        if !verify_images {
            let recorded = hashes.and_then(|h| h.get(&relative_text)).and_then(Value::as_str);
            if recorded.is_none_or(str::is_empty) || recorded != Some(sha256_file(&path)?.as_str()) {
                return Err(ThemeError::Message(format!(
                    "generated image has changed since the build: {}",
                    path.display()
                )));
            }
            files.push(path);
            continue;
        }
        let bad = |e: String| ThemeError::Message(format!("generated image is invalid: {}: {e}", path.display()));
        let (w, h, depth, color) = png_header(&path)
            .map_err(|e| bad(e.to_string()))?
            .ok_or_else(|| bad("cannot identify image file".into()))?;
        codec::open_rgba(&path).map_err(|e| bad(e.to_string()))?; // decodes every row, like verify()
        if (i64::from(w), i64::from(h)) != expected {
            return Err(ThemeError::Message(format!(
                "generated image has wrong size: {}: ({w}, {h}), expected ({}, {})",
                path.display(),
                expected.0,
                expected.1
            )));
        }
        if !(depth == 8 && color == 6) {
            return Err(ThemeError::Message(format!(
                "generated image has wrong mode: {}: not RGBA, expected RGBA",
                path.display()
            )));
        }
        files.push(path);
    }

    let config_path = root.join("theme.conf");
    let config_text = std::fs::read_to_string(&config_path)
        .map_err(|_| ThemeError::Message(format!("generated theme.conf is missing: {}", config_path.display())))?;
    let expected_hash = hashes.and_then(|h| h.get("theme.conf")).and_then(Value::as_str);
    if !config_text.starts_with("banner themes/ghoul-cyber/background.png\n")
        || expected_hash != Some(sha256_file(&config_path)?.as_str())
    {
        return Err(ThemeError::Message(format!(
            "generated theme.conf is inconsistent: {}",
            config_path.display()
        )));
    }
    files.push(config_path);
    files.push(state_path);
    Ok(files)
}

/// `publish_owned_theme(staging, output)`: publish only the files owned by this script, each through
/// a temporary file in the target folder and a rename.
pub fn publish_owned_theme(staging: &Path, output: &Path, geometry: &Geometry) -> Result<Vec<PathBuf>> {
    let staging = resolve(staging);
    std::fs::create_dir_all(output)?;
    let output = resolve(output);
    let mut published = Vec::new();
    for relative in geometry.owned_relative_paths() {
        let source = safe_child(&staging, &relative)?;
        let target = safe_child(&output, &relative)?;
        if !source.is_file() {
            return Err(ThemeError::Message(format!(
                "staging file is missing: {}",
                source.display()
            )));
        }
        let parent = target.parent().unwrap_or(&output);
        std::fs::create_dir_all(parent)?;
        let name = target.file_name().unwrap_or_default().to_string_lossy().into_owned();
        let temporary = parent.join(format!(".{name}.{}.tmp", std::process::id()));
        let result = std::fs::copy(&source, &temporary).and_then(|_| std::fs::rename(&temporary, &target));
        if result.is_err() {
            let _ = std::fs::remove_file(&temporary);
        }
        result?;
        published.push(target);
    }
    Ok(published)
}

/// `_save_png(image, path)`: RGBA PNG, parents created.
pub fn save_png(image: &Image, path: &Path) -> Result<()> {
    if let Some(parent) = path.parent() {
        std::fs::create_dir_all(parent)?;
    }
    Ok(codec::save_png(&image.convert(Mode::Rgba)?, path)?)
}

type Progress<'a> = &'a mut dyn FnMut(u32, &str);

/// `build_theme(...)` without progress messages.
pub fn build_theme(
    source_dir: &Path,
    output_dir: &Path,
    resolution: Resolution,
    hardware: &HardwareInfo,
    font_path: Option<&Path>,
    skin: Option<&Skin>,
    options: Option<&Value>,
) -> Result<ThemeBuild> {
    build_theme_with_progress(
        source_dir,
        output_dir,
        resolution,
        hardware,
        font_path,
        skin,
        options,
        &mut |_, _| {},
    )
}

/// `build_theme(...)`: build a complete, validated theme through an external staging folder.
/// `progress(step, message)` receives the `[n/5] ...` lines the original prints.
///
/// Unlike the CLI of the original, `font_path` also becomes `PREFERRED_FONT` for the duration of the
/// build (the CLI sets both from `--font`), and `ai_icons/` is read from `source_dir` (the original
/// reads it next to the script, which is `source_dir` by default).
#[allow(clippy::too_many_arguments)]
pub fn build_theme_with_progress(
    source_dir: &Path,
    output_dir: &Path,
    resolution: Resolution,
    hardware: &HardwareInfo,
    font_path: Option<&Path>,
    skin: Option<&Skin>,
    options: Option<&Value>,
    progress: Progress,
) -> Result<ThemeBuild> {
    let previous = set_preferred_font(font_path.map(Path::to_path_buf));
    let result = build_inner(
        source_dir, output_dir, resolution, hardware, font_path, skin, options, progress,
    );
    set_preferred_font(previous);
    result
}

#[allow(clippy::too_many_arguments)]
fn build_inner(
    source_dir: &Path,
    output_dir: &Path,
    resolution: Resolution,
    hardware: &HardwareInfo,
    font_path: Option<&Path>,
    skin: Option<&Skin>,
    options: Option<&Value>,
    progress: Progress,
) -> Result<ThemeBuild> {
    let defaults = default_options()?;
    let options: Value = options.cloned().unwrap_or_else(|| defaults.clone());
    let opts = Opts(&options);
    let (big, small) = icon_geometry(&options, resolution)?;
    let geometry = Geometry::configure(big, small, opts.f64("layout.selection_scale"));
    let accent = accent_of(&options, skin)?;
    let mut assets = discover_assets(source_dir)?;
    let ai_dir = resolve(source_dir).join("ai_icons");
    let mut skin_stems: BTreeSet<String> = BTreeSet::new();
    if let Some(skin) = skin {
        // a skin may ship its own cards/frames under the same asset stems
        let stems = crate::types::ASSET_STEMS.iter().copied().chain(["card_linux"]);
        for stem in stems {
            let folder = skin.art.parent().unwrap_or(Path::new("."));
            let found = [".png", ".jpg", ".jpeg"]
                .iter()
                .map(|s| folder.join(format!("{stem}{s}")))
                .find(|p| p.is_file());
            if let Some(over) = found
                && stem != "background"
            {
                assets.insert(stem.to_string(), over);
                skin_stems.insert(stem.to_string());
            }
        }
    }
    let output_dir = resolve(output_dir);
    let staging_root = tempfile::Builder::new().prefix("ghoul-cyber-build-").tempdir()?;
    let staging = staging_root.path().join(THEME_NAME);
    std::fs::create_dir_all(staging.join("icons"))?;
    let icons = staging.join("icons");

    progress(
        1,
        &format!(
            "background {resolution} ({})",
            skin.map_or(THEME_NAME, |s| s.name.as_str())
        ),
    );
    let background_source = skin.map_or_else(|| assets["background"].clone(), |s| s.art.clone());
    let overlay = if skin.is_none() && opts.truthy("hud.ghoul_overlay") {
        assets.get("background_overlay").map(PathBuf::as_path)
    } else {
        None
    };
    save_png(
        &render_background(
            &background_source,
            resolution,
            hardware,
            &BackgroundArgs {
                font_path,
                overlay_path: overlay,
                effect_path: assets.get("background_effect").map(PathBuf::as_path),
                skin,
                options: Some(&options),
            },
        )?,
        &staging.join("background.png"),
    )?;
    save_png(
        &render_cyber_selection_frame(&assets["selection_box"], geometry.selection_big)?,
        &staging.join("selection_big.png"),
    )?;
    save_png(
        &render_cyber_selection_frame(&assets["selection_box"], geometry.selection_small)?,
        &staging.join("selection_small.png"),
    )?;
    let source_mapping: [(&str, &str, i64); 5] = [
        ("selection_item_windev", "os_win_dev.png", geometry.big),
        ("selection_item_wingame", "os_win_game.png", geometry.big),
        ("selection_item_linux", "os_cachyos.png", geometry.big),
        ("bios", "tool_firmware.png", geometry.small),
        ("power", "tool_shutdown.png", geometry.small),
    ];
    progress(2, "OS cards and selection frames");
    let numbers = card_numbers(&options, None)?;
    for (stem, filename, size) in source_mapping {
        let mut icon = if stem == "bios" || stem == "power" {
            tool_card(&open_rgba(&assets[stem], false)?, size)?
        } else {
            resize_asset(&assets[stem], size, false)?
        };
        if let Some((_, card)) = CARD_STEMS.iter().find(|(s, _)| *s == stem) {
            icon = apply_card_number(
                &icon,
                card_number_for(&assets[stem])?.as_ref(),
                numbers.get(*card).copied(),
                font_path,
            )?;
        }
        save_png(&icon, &icons.join(filename))?;
    }
    let ai_reboot = match load_ai_icon(&ai_dir, "reboot", geometry.small)? {
        Some(icon) => Some(icon),
        None => load_ai_icon(&ai_dir, "tool_reboot", geometry.small)?,
    };
    save_png(
        &match &ai_reboot {
            Some(icon) => tool_card(icon, geometry.small)?,
            None => render_reboot_icon(geometry.small)?,
        },
        &icons.join("tool_reboot.png"),
    )?;

    let (small_px, badge, big_px) = (geometry.small, geometry.badge, geometry.big);
    let generated_icons: [(&str, i64, &str); 25] = [
        ("tool_shell.png", small_px, "shell"),
        ("tool_memtest.png", small_px, "memtest"),
        ("tool_mok_tool.png", small_px, "mok"),
        ("tool_netboot.png", small_px, "netboot"),
        ("tool_part.png", small_px, "part"),
        ("tool_rescue.png", small_px, "rescue"),
        ("tool_fwupdate.png", small_px, "fwupdate"),
        ("func_about.png", small_px, "about"),
        ("func_exit.png", small_px, "exit"),
        ("func_hidden.png", small_px, "hidden"),
        ("func_bootorder.png", small_px, "bootorder"),
        ("func_csr_rotate.png", small_px, "csr_rotate"),
        ("mouse.png", small_px, "mouse"),
        ("arrow_left.png", small_px, "arrow_left"),
        ("arrow_right.png", small_px, "arrow_right"),
        ("vol_internal.png", badge, "vol_internal"),
        ("vol_external.png", badge, "vol_external"),
        ("vol_optical.png", badge, "vol_optical"),
        ("vol_net.png", badge, "vol_net"),
        ("vol_efi.png", badge, "vol_efi"),
        ("os_unknown.png", big_px, "os_unknown"),
        ("os_ubuntu.png", big_px, "os_ubuntu"),
        ("os_debian.png", big_px, "os_debian"),
        ("os_fedora.png", big_px, "os_fedora"),
        ("os_mac.png", big_px, "os_mac"),
    ];
    progress(3, "tool and distro icons");
    for (filename, sz, itype) in generated_icons {
        // prefer an AI-generated icon if available in the ai_icons/ directory
        match load_ai_icon(&ai_dir, itype, sz)? {
            Some(mut ai_img) => {
                if sz == small_px {
                    ai_img = tool_card(&ai_img, sz)?;
                }
                save_png(&ai_img, &icons.join(filename))?;
            }
            None => save_png(&render_cyber_icon(sz, itype)?, &icons.join(filename))?,
        }
    }

    // distro cards rEFInd falls back to: they must NOT be copies of the CachyOS/DEV cards (those carry
    // baked-in "CACHY" and "DEV" labels)
    struct CardIcon {
        file: &'static str,
        card: &'static str,
        glyph: &'static str,
        title: &'static str,
        label: &'static str,
        katakana: &'static str,
    }
    let card_icons = [
        CardIcon {
            file: "os_win.png",
            card: "windows",
            glyph: "win",
            title: "WINDOWS // 11",
            label: "WIN_OS",
            katakana: "ウィン",
        },
        CardIcon {
            file: "os_arch.png",
            card: "arch",
            glyph: "arch",
            title: "ARCH // LINUX",
            label: "ARCH_OS",
            katakana: "アーチ",
        },
        CardIcon {
            file: "os_linux.png",
            card: "linux",
            glyph: "penguin",
            title: "GNU // LINUX",
            label: "LINUX",
            katakana: "リナクス",
        },
    ];
    for spec in &card_icons {
        let number = numbers.get(spec.card).copied();
        if spec.file == "os_linux.png"
            && let Some(card_linux) = assets.get("card_linux")
        {
            let icon = apply_card_number(
                &resize_asset(card_linux, big_px, false)?,
                card_number_for(card_linux)?.as_ref(),
                number,
                font_path,
            )?;
            save_png(&icon, &icons.join(spec.file))?;
            continue;
        }
        let ai_img = load_ai_icon(&ai_dir, spec.file.trim_end_matches(".png"), big_px)?;
        let index = match number {
            Some(n) if n != 0 => format!("{n:02}"),
            _ => String::new(),
        };
        let image = match ai_img {
            Some(img) => img,
            None => render_cyber_card(
                big_px,
                &CardSpec {
                    glyph: spec.glyph,
                    title: spec.title,
                    label: spec.label,
                    index: &index,
                    katakana: spec.katakana,
                    footer: "+OS.BOOT",
                },
            )?,
        };
        save_png(&image, &icons.join(spec.file))?;
    }

    let mut aliases: Vec<(&str, &str)> = vec![
        ("func_firmware.png", "tool_firmware.png"),
        ("func_shutdown.png", "tool_shutdown.png"),
        ("func_reset.png", "tool_reboot.png"),
        // rEFInd asks for these when the matching tools are present; without them it draws a
        // placeholder in the tool row
        ("tool_windows_rescue.png", "tool_rescue.png"),
        ("tool_apple_rescue.png", "tool_rescue.png"),
    ];
    match load_ai_icon(&ai_dir, "install", small_px)? {
        Some(install_icon) => save_png(&tool_card(&install_icon, small_px)?, &icons.join("func_install.png"))?,
        None => aliases.push(("func_install.png", "tool_fwupdate.png")),
    }
    for (alias, source_name) in aliases {
        std::fs::copy(icons.join(source_name), icons.join(alias))?;
    }

    if accent != DEFAULT_ACCENT {
        progress(4, "accent color");
        // the skin's own cards are already drawn in its accent
        let mut own: BTreeSet<String> = BTreeSet::new();
        for stem in &skin_stems {
            if let Some((_, filename, _)) = source_mapping.iter().find(|(s, _, _)| s == stem) {
                own.insert(format!("icons/{filename}"));
            }
        }
        if skin_stems.contains("card_linux") {
            own.insert("icons/os_linux.png".into());
        }
        if skin_stems.contains("selection_box") {
            own.insert("selection_big.png".into());
            own.insert("selection_small.png".into());
        }
        let mut pngs: Vec<PathBuf> = std::fs::read_dir(&icons)?
            .flatten()
            .map(|e| e.path())
            .filter(|p| p.extension().is_some_and(|e| e == "png"))
            .collect();
        pngs.sort();
        pngs.push(staging.join("selection_big.png"));
        pngs.push(staging.join("selection_small.png"));
        for png in pngs {
            let relative = png
                .strip_prefix(&staging)
                .unwrap_or(&png)
                .to_string_lossy()
                .replace('\\', "/");
            if own.contains(&relative) {
                continue;
            }
            let recolored = recolor_accent(&read_rgba(&png)?, accent)?;
            save_png(&recolored, &png)?;
        }
    }

    std::fs::write(
        staging.join("theme.conf"),
        render_theme_conf(&options, resolution, geometry.big, geometry.small)?,
    )?;
    let mut hashes = Map::new();
    let hashed_paths: Vec<String> = geometry
        .image_sizes()
        .into_iter()
        .map(|(p, _)| p)
        .chain(["theme.conf".to_string()])
        .collect();
    for relative in &hashed_paths {
        hashes.insert(
            relative.clone(),
            Value::String(sha256_file(&safe_child(&staging, relative)?)?),
        );
    }
    let changed: Map<String, Value> = options
        .as_object()
        .map(|all| {
            all.iter()
                .filter(|(k, v)| spec_default(k, &defaults).is_none_or(|d| !py_eq(v, &d)))
                .map(|(k, v)| (k.clone(), v.clone()))
                .collect()
        })
        .unwrap_or_default();
    let state = json!({
        "format_version": 1,
        "theme": THEME_NAME,
        "skin": skin.map_or(THEME_NAME, |s| s.name.as_str()),
        "geometry": {"big": geometry.big, "small": geometry.small, "selection_scale": geometry.selection_scale},
        "options": nest_options(Value::Object(changed))?,
        "resolution": resolution.to_string(),
        "assignments": {},
        "sha256": hashes,
    });
    std::fs::write(staging.join("install-state.json"), pyjson::dumps(&state) + "\n")?;
    progress(5, &format!("validating and publishing to {}", output_dir.display()));
    validate_theme(&staging, resolution, true)?;
    let files = publish_owned_theme(&staging, &output_dir, &geometry)?;
    drop(staging_root);
    validate_theme(&output_dir, resolution, true)?;
    Ok(ThemeBuild {
        output_dir,
        resolution,
        files,
    })
}
