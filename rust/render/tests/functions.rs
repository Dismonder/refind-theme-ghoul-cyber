//! Function by function: each image a renderer returns against the one the Python original returned
//! (`tools/make_reference.py functions`, `reference/functions/<id>.png`). Every image must be exact,
//! the ones that come from a JPEG file too (pilkit's JPEG decoder is bit-exact with Pillow's libjpeg-turbo).

mod common;
use common::*;
use pilkit::Image;
use render::assets::{load_ai_icon, open_rgba, recolor_accent, resize_asset, tool_card};
use render::background::{BackgroundArgs, darken_ui_zones, pin_art_to_corners, render_background};
use render::fonts::set_preferred_font;
use render::icons::{CardSpec, render_cyber_card, render_cyber_icon, render_cyber_selection_frame, render_reboot_icon};
use render::numbers::{apply_card_number, card_number_for};
use render::types::{Resolution, windows_dir};
use std::path::PathBuf;

type Case = (String, bool, Box<dyn Fn() -> Image>);

fn asset(name: &str) -> PathBuf {
    repo().join(name)
}

fn cases() -> Vec<Case> {
    let mut list: Vec<Case> = Vec::new();
    let mut add = |id: &str, jpeg: bool, f: Box<dyn Fn() -> Image>| list.push((id.to_string(), jpeg, f));
    let cards = [
        ("win", "WINDOWS // 11", "WIN_OS", "02", "ウィン"),
        ("arch", "ARCH // LINUX", "ARCH_OS", "04", "アーチ"),
        ("penguin", "GNU // LINUX", "LINUX", "05", "リナクス"),
        ("prompt", "TEST // SHELL", "SHELL", "", ""),
    ];
    for (glyph, title, label, index, katakana) in cards {
        for size in [384, 768] {
            add(
                &format!("card-{glyph}-{size}"),
                false,
                Box::new(move || {
                    render_cyber_card(
                        size,
                        &CardSpec {
                            glyph,
                            title,
                            label,
                            index,
                            katakana,
                            footer: "+OS.BOOT",
                        },
                    )
                    .unwrap()
                }),
            );
        }
    }
    for kind in [
        "shell",
        "about",
        "exit",
        "memtest",
        "mok",
        "netboot",
        "part",
        "rescue",
        "fwupdate",
        "hidden",
        "bootorder",
        "csr_rotate",
        "mouse",
        "arrow_left",
        "arrow_right",
        "os_unknown",
        "os_ubuntu",
        "vol_internal",
        "vol_external",
        "vol_optical",
        "vol_net",
        "vol_efi",
    ] {
        let size = if kind.starts_with("vol_") { 96 } else { 120 };
        add(
            &format!("icon-{kind}-{size}"),
            false,
            Box::new(move || render_cyber_icon(size, kind).unwrap()),
        );
    }
    add(
        "icon-shell-240",
        false,
        Box::new(|| render_cyber_icon(240, "shell").unwrap()),
    );
    add(
        "icon-arrow_right-240",
        false,
        Box::new(|| render_cyber_icon(240, "arrow_right").unwrap()),
    );
    add(
        "icon-vol_external-192",
        false,
        Box::new(|| render_cyber_icon(192, "vol_external").unwrap()),
    );
    add("reboot-120", false, Box::new(|| render_reboot_icon(120).unwrap()));
    add("reboot-240", false, Box::new(|| render_reboot_icon(240).unwrap()));
    for size in [432, 135, 864] {
        add(
            &format!("frame-{size}"),
            false,
            Box::new(move || render_cyber_selection_frame(&asset("selection_box.png"), size).unwrap()),
        );
    }
    add(
        "toolcard-bios-120",
        false,
        Box::new(|| tool_card(&open_rgba(&asset("bios.png"), false).unwrap(), 120).unwrap()),
    );
    add(
        "toolcard-power-240",
        false,
        Box::new(|| tool_card(&open_rgba(&asset("power.png"), false).unwrap(), 240).unwrap()),
    );
    add(
        "open-selection_box",
        false,
        Box::new(|| open_rgba(&asset("selection_box.png"), true).unwrap()),
    );
    add(
        "resize-windev-384",
        false,
        Box::new(|| resize_asset(&asset("selection_item_windev.png"), 384, false).unwrap()),
    );
    add(
        "resize-linux-768",
        false,
        Box::new(|| resize_asset(&asset("selection_item_linux.png"), 768, false).unwrap()),
    );
    add(
        "resize-card_linux-384",
        false,
        Box::new(|| resize_asset(&asset("card_linux.png"), 384, false).unwrap()),
    );
    for (stem, size) in [("windev", 384), ("linux", 768)] {
        let path = asset(&format!("selection_item_{stem}.png"));
        let p = path.clone();
        add(
            &format!("number-{stem}-{size}-3"),
            false,
            Box::new(move || {
                let info = card_number_for(&p).unwrap();
                apply_card_number(&resize_asset(&p, size, false).unwrap(), info.as_ref(), Some(3), None).unwrap()
            }),
        );
        add(
            &format!("number-{stem}-{size}-none"),
            false,
            Box::new(move || {
                let info = card_number_for(&path).unwrap();
                apply_card_number(&resize_asset(&path, size, false).unwrap(), info.as_ref(), None, None).unwrap()
            }),
        );
    }
    for name in [
        "about",
        "reboot",
        "shell",
        "bootorder",
        "install",
        "os_debian",
        "os_win",
    ] {
        let size = if name.starts_with("os_") { 384 } else { 120 };
        let jpeg = ["about", "reboot", "shell", "os_win"].contains(&name);
        add(
            &format!("ai-{name}-{size}"),
            jpeg,
            Box::new(move || load_ai_icon(&asset("ai_icons"), name, size).unwrap().unwrap()),
        );
    }
    add(
        "recolor-windev-384",
        false,
        Box::new(|| {
            recolor_accent(
                &resize_asset(&asset("selection_item_windev.png"), 384, false).unwrap(),
                [0, 200, 255],
            )
            .unwrap()
        }),
    );
    let art = asset("themes/night-city/art.jpg");
    let fitted = move || {
        let loaded = render::assets::read_rgba(&art).unwrap();
        pilkit::ops::fit(&loaded, 1920, 1080, pilkit::Resample::Lanczos).unwrap()
    };
    add("skin-fit", true, Box::new(fitted.clone()));
    let f = fitted.clone();
    add(
        "skin-pinned",
        true,
        Box::new(move || pin_art_to_corners(&f(), 0.84).unwrap()),
    );
    add(
        "skin-dark",
        true,
        Box::new(move || darken_ui_zones(&pin_art_to_corners(&fitted(), 0.84).unwrap(), 1.0).unwrap()),
    );
    add(
        "bg-ghoul-640",
        false,
        Box::new(|| {
            render_background(
                &asset("background.png"),
                Resolution {
                    width: 1280,
                    height: 720,
                },
                &hardware(),
                &BackgroundArgs {
                    overlay_path: Some(&asset("background_overlay.png")),
                    effect_path: Some(&asset("background_effect.png")),
                    ..Default::default()
                },
            )
            .unwrap()
        }),
    );
    add(
        "bg-night-640",
        true,
        Box::new(|| {
            let skin = render::load_skin("night-city", &asset("themes")).unwrap();
            render_background(
                &skin.art,
                Resolution {
                    width: 1280,
                    height: 720,
                },
                &hardware(),
                &BackgroundArgs {
                    effect_path: Some(&asset("background_effect.png")),
                    skin: Some(&skin),
                    ..Default::default()
                },
            )
            .unwrap()
        }),
    );
    // --font override: an explicit font for the HUD, and PREFERRED_FONT for the fallback cards
    add(
        "bg-font-640",
        false,
        Box::new(|| {
            let font = windows_dir().join("Fonts").join("consola.ttf");
            render_background(
                &asset("background.png"),
                Resolution {
                    width: 1280,
                    height: 720,
                },
                &hardware(),
                &BackgroundArgs {
                    font_path: Some(&font),
                    overlay_path: Some(&asset("background_overlay.png")),
                    effect_path: Some(&asset("background_effect.png")),
                    ..Default::default()
                },
            )
            .unwrap()
        }),
    );
    add(
        "card-win-preferred-font-384",
        false,
        Box::new(|| {
            let previous = set_preferred_font(Some(windows_dir().join("Fonts").join("lucon.ttf")));
            let card = render_cyber_card(
                384,
                &CardSpec {
                    glyph: "win",
                    title: "WINDOWS // 11",
                    label: "WIN_OS",
                    index: "02",
                    katakana: "ウィン",
                    footer: "+OS.BOOT",
                },
            );
            set_preferred_font(previous);
            card.unwrap()
        }),
    );
    // render_preview (Theme Studio); the detected systems are fixed, as in tools/make_reference.py
    let table: serde_json::Value =
        serde_json::from_str(&std::fs::read_to_string(manifest_dir().join("tests/data/preview-cases.json")).unwrap())
            .unwrap();
    for (id, spec) in table.as_object().unwrap().clone() {
        add(
            &id,
            false,
            Box::new(move || {
                let checked = builder_core::port::validate_options(Some(spec["raw"].clone())).unwrap();
                let items = checked["$tuple"].as_array().unwrap();
                assert_eq!(items[1], serde_json::json!([]), "config errors: {}", items[1]);
                render::render_preview(
                    spec["theme"].as_str().unwrap(),
                    &items[0],
                    None,
                    spec["width"].as_i64().unwrap(),
                    &repo(),
                    Some(&["win_dev".to_string()]),
                )
                .unwrap()
            }),
        );
    }
    list
}

#[test]
fn functions_match_python() {
    let manifest = load_manifest();
    if skip_for_fonts(&manifest, "functions") {
        return;
    }
    let dir = manifest_dir().join("reference").join("functions");
    // no reference folder (clean checkout): the committed manifest of hashes stands in for it
    let have_reference = reference_present(&dir);
    let mut failures = Vec::new();
    let (mut exact, mut total) = (0, 0);
    for (id, jpeg, run) in cases() {
        total += 1;
        let listed = manifest["functions"]
            .get(&id)
            .unwrap_or_else(|| panic!("{id}: not in {}", manifest_path().display()));
        let have = run().convert(pilkit::Mode::Rgba).unwrap();
        if !have_reference {
            if png_entry(&have) == *listed {
                exact += 1;
                println!("EXACT {id} (manifest)");
            } else {
                failures.push(format!("{id}.png: manifest {listed} != rendered {}", png_entry(&have)));
            }
            continue;
        }
        let want = load(&dir.join(format!("{id}.png")));
        if png_entry(&want) != *listed {
            failures.push(format!(
                "{id}.png: stale manifest {listed} != reference {}",
                png_entry(&want)
            ));
        }
        if std::env::var("RENDER_DUMP").is_ok() {
            let out = manifest_dir().join("reference").join("functions-rust");
            std::fs::create_dir_all(&out).unwrap();
            pilkit::codec::save_png(&have, &out.join(format!("{id}.png"))).unwrap();
        }
        match diff(&want, &have) {
            Err(e) => failures.push(format!("{id}: {e}")),
            Ok(d) if d.exact() => {
                exact += 1;
                println!("EXACT {id}{}", if jpeg { " (jpeg-derived)" } else { "" });
            }
            Ok(d) => {
                println!(
                    "DIFF  {id}{}: max {} mean {:.5} share {:.4}% ({} of {})",
                    if jpeg { " (jpeg-derived)" } else { "" },
                    d.max,
                    d.mean,
                    d.share * 100.0,
                    d.differing,
                    d.pixels
                );
                failures.push(format!(
                    "{id}: not exact: max {} mean {:.5} share {:.4}%, first {:?}",
                    d.max,
                    d.mean,
                    d.share * 100.0,
                    first_difference(&want, &have)
                ));
            }
        }
    }
    println!("functions: {exact}/{total} exact");
    assert!(failures.is_empty(), "{}", failures.join("\n"));
}
