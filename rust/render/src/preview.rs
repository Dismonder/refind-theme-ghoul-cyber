//! `render_preview`: an approximation of the final rEFInd screen without a full build (Theme Studio).
//!
//! Layout constants were measured on real rEFInd screenshots (OVMF/QEMU): the OS row is centred at 50%
//! of the height with a 1.135x icon pitch, the tool row at 78%.

use crate::assets::{discover_assets, load_ai_icon, open_rgba, recolor_accent, resize_asset, tool_card};
use crate::background::{BackgroundArgs, render_background};
use crate::build::load_skin;
use crate::error::Result;
use crate::icons::{render_cyber_icon, render_cyber_selection_frame};
use crate::numbers::{apply_card_number, card_number_for, card_numbers};
use crate::options::{Opts, accent_of, builder, icon_geometry};
use crate::types::{ASSET_STEMS, DEFAULT_ACCENT, HardwareInfo, Resolution, THEME_NAME, resolve};
use crate::util::round;
use pilkit::{Image, Mode};
use serde_json::Value;
use std::path::Path;

/// rEFInd tool -> `ai_icons/<name>` artwork (what `build_theme` uses for it).
const PREVIEW_TOOL_ART: [(&str, &str); 16] = [
    ("reboot", "reboot"),
    ("about", "about"),
    ("exit", "exit"),
    ("bootorder", "bootorder"),
    ("hidden_tags", "hidden"),
    ("shell", "shell"),
    ("memtest", "memtest"),
    ("gdisk", "part"),
    ("gptsync", "part"),
    ("netboot", "netboot"),
    ("mok_tool", "mok"),
    ("fwupdate", "fwupdate"),
    ("install", "install"),
    ("apple_recovery", "rescue"),
    ("windows_recovery", "rescue"),
    ("csr_rotate", "csr_rotate"),
];
const PREVIEW_ALWAYS_TOOLS: [&str; 7] = [
    "firmware",
    "reboot",
    "shutdown",
    "about",
    "exit",
    "bootorder",
    "hidden_tags",
];

fn tint(image: &Image, accent: [u8; 3]) -> Result<Image> {
    if accent == DEFAULT_ACCENT {
        Ok(image.clone())
    } else {
        recolor_accent(image, accent)
    }
}

/// `render_preview(theme, options, hardware=..., width=..., source_dir=...)`. `detected` stands for
/// `detect_systems()` (`None`: ask this machine).
pub fn render_preview(
    theme: &str,
    options: &Value,
    hardware: Option<&HardwareInfo>,
    width: i64,
    source_dir: &Path,
    detected: Option<&[String]>,
) -> Result<Image> {
    let opts = Opts(options);
    let skin = if theme == THEME_NAME {
        None
    } else {
        Some(load_skin(theme, &source_dir.join("themes"))?)
    };
    let mut assets = discover_assets(source_dir)?;
    if let Some(skin) = &skin {
        let folder = skin.art.parent().unwrap_or(Path::new("."));
        for stem in ASSET_STEMS.iter().copied().chain(["card_linux"]) {
            let candidate = folder.join(format!("{stem}.png"));
            if stem != "background" && candidate.is_file() {
                assets.insert(stem.to_string(), candidate);
            }
        }
    }
    let real = builder_core::port::parse_resolution_text(opts.str("layout.resolution")).map_err(builder)?;
    let real = Resolution {
        width: real.width,
        height: real.height,
    };
    let preview = Resolution {
        width,
        height: round(width as f64 * 9.0 / 16.0),
    };
    let scale = preview.width as f64 / real.width as f64;
    let (big, small) = icon_geometry(options, real)?;
    let big_px = 24.max(round(big as f64 * scale));
    let small_px = 12.max(round(small as f64 * scale));
    let accent = accent_of(options, skin.as_ref())?;

    let mut canvas = if opts.list("refind.hideui").iter().any(|v| v.as_str() == Some("banner")) {
        Image::new(
            Mode::Rgba,
            preview.width as usize,
            preview.height as usize,
            &[0, 0, 0, 255],
        )?
    } else {
        let placeholder = HardwareInfo {
            cpu: "Your CPU".into(),
            ram: "32 GB".into(),
            gpu: "Your GPU".into(),
            nvme: "2 TB".into(),
            ..HardwareInfo::default()
        };
        let overlay = if skin.is_none() && opts.truthy("hud.ghoul_overlay") {
            assets.get("background_overlay").map(|p| p.as_path())
        } else {
            None
        };
        render_background(
            skin.as_ref().map_or(&assets["background"], |s| &s.art),
            preview,
            hardware.unwrap_or(&placeholder),
            &BackgroundArgs {
                font_path: None,
                overlay_path: overlay,
                effect_path: assets.get("background_effect").map(|p| p.as_path()),
                skin: skin.as_ref(),
                options: Some(options),
            },
        )?
    };

    let mut cards: Vec<(String, &Path)> = vec![
        ("cachyos".into(), &assets["selection_item_linux"]),
        ("win_dev".into(), &assets["selection_item_windev"]),
        ("win_game".into(), &assets["selection_item_wingame"]),
    ];
    for entry in opts.list("entries") {
        if entry.get("disabled").is_some_and(|d| d.as_bool() == Some(true)) {
            continue;
        }
        let card = entry.get("card").and_then(Value::as_str).unwrap_or("");
        let stem = match card {
            "cachyos" => "selection_item_linux",
            "win_dev" => "selection_item_windev",
            "win_game" => "selection_item_wingame",
            "linux" if assets.contains_key("card_linux") => "card_linux",
            _ => "selection_item_windev",
        };
        cards.push((card.to_string(), &assets[stem]));
    }
    if let Some(max_tags) = opts.get("refind.max_tags").as_i64().filter(|n| *n > 0) {
        cards.truncate(max_tags as usize);
    }
    let numbers = card_numbers(options, detected)?;
    let visible = builder_core::port::visible_tiles(options.clone(), real.to_value()).map_err(builder)?;
    let more = cards.len() as i64 > visible;
    cards.truncate(visible as usize);
    let pitch = big_px as f64 * 1.135;
    let left = (preview.width as f64 - pitch * (cards.len() as f64 - 1.0)) / 2.0;
    let row_y = preview.height as f64 * 0.5;
    let frame = tint(
        &render_cyber_selection_frame(
            &assets["selection_box"],
            round(big_px as f64 * opts.f64("layout.selection_scale")),
        )?,
        accent,
    )?;
    let skin_dir = skin.as_ref().and_then(|s| s.art.parent());
    for (index, (card_key, card_path)) in cards.iter().enumerate() {
        let cx = left + index as f64 * pitch;
        if index == 0 {
            canvas.alpha_composite_at(
                &frame,
                (
                    round(cx - frame.width as f64 / 2.0) as i32,
                    round(row_y - frame.height as f64 / 2.0) as i32,
                ),
            )?;
        }
        let mut card = apply_card_number(
            &resize_asset(card_path, big_px, false)?,
            card_number_for(card_path)?.as_ref(),
            numbers.get(card_key).copied(),
            None,
        )?;
        // the build recolours inherited cards, not a skin's own
        if !skin_dir.is_some_and(|dir| card_path.ancestors().skip(1).any(|p| p == dir)) {
            card = tint(&card, accent)?;
        }
        canvas.alpha_composite_at(
            &card,
            (
                round(cx - big_px as f64 / 2.0) as i32,
                round(row_y - big_px as f64 / 2.0) as i32,
            ),
        )?;
    }

    if more && opts.truthy("layout.scroll_arrows") {
        // the row starts unscrolled, so rEFInd shows only the right arrow
        let x = left + pitch * (cards.len() as f64 - 1.0) + big_px as f64 / 2.0 + small_px as f64 * 0.1;
        let arrow = render_cyber_icon(small_px, "arrow_right")?;
        canvas.alpha_composite_at(
            &tint(&arrow, accent)?,
            (round(x) as i32, round(row_y - small_px as f64 / 2.0) as i32),
        )?;
    }

    let extra = opts.list("refind.extra_tools");
    let shown = builder_core::port::shown_tools(options.clone()).map_err(builder)?;
    let tools: Vec<&str> = shown
        .get("$tuple")
        .and_then(Value::as_array)
        .map(|a| a.iter().filter_map(Value::as_str).collect())
        .unwrap_or_default();
    let tools: Vec<&str> = tools
        .into_iter()
        .filter(|t| PREVIEW_ALWAYS_TOOLS.contains(t) || extra.iter().any(|e| e.as_str() == Some(t)))
        .collect();
    let tool_pitch = small_px as f64 * 1.37;
    let tool_left = (preview.width as f64 - tool_pitch * (tools.len() as f64 - 1.0)) / 2.0;
    let ai_dir = resolve(source_dir).join("ai_icons");
    for (index, tool) in tools.iter().enumerate() {
        let icon = if matches!(*tool, "firmware" | "shutdown") {
            let path = &assets[if *tool == "firmware" { "bios" } else { "power" }];
            tool_card(&open_rgba(path, false)?, small_px)?
        } else {
            // the same artwork and shared frame as the build, never a stale dist/ copy
            let name = PREVIEW_TOOL_ART
                .iter()
                .find(|(t, _)| t == tool)
                .map_or(*tool, |(_, art)| art);
            match load_ai_icon(&ai_dir, name, small_px)? {
                Some(art) => tool_card(&art, small_px)?,
                None => render_cyber_icon(small_px, name)?,
            }
        };
        let cx = tool_left + index as f64 * tool_pitch;
        canvas.alpha_composite_at(
            &tint(&icon, accent)?,
            (
                round(cx - small_px as f64 / 2.0) as i32,
                round(preview.height as f64 * 0.78 - small_px as f64 / 2.0) as i32,
            ),
        )?;
    }
    Ok(canvas)
}
