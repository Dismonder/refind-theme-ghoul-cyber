//! Golden tests for everything except text and codecs: byte-exact against Pillow 12.1.1.

mod common;
use common::*;
use pilkit::draw::Draw;
use pilkit::{Error, Image, Mode, Resample, chops, enhance, filter, ops};
use serde_json::Value;

fn filt(p: &Value) -> Resample {
    match p["filter"].as_str().unwrap() {
        "BOX" => Resample::Box,
        "BILINEAR" => Resample::Bilinear,
        "BICUBIC" => Resample::Bicubic,
        "LANCZOS" => Resample::Lanczos,
        f => panic!("filter {f}"),
    }
}

fn u(p: &Value, k: &str) -> usize {
    p[k].as_u64().unwrap() as usize
}

fn mode(p: &Value, k: &str) -> Mode {
    Mode::from_name(p[k].as_str().unwrap()).unwrap()
}

fn img(o: Result<Image, Error>) -> Result<Out, Error> {
    o.map(Out::Image)
}

fn box4(v: &Value) -> [i32; 4] {
    let a = v.as_array().unwrap();
    [0, 1, 2, 3].map(|i| a[i].as_i64().unwrap() as i32)
}

#[test]
fn resize_and_fit() {
    check(&["resize", "fit"], |op, p, ins| match op {
        "resize" => {
            let b = p["box"]
                .as_array()
                .map(|_| f64s(&p["box"]))
                .map(|v| [v[0], v[1], v[2], v[3]]);
            img(ins[0].resize(u(p, "w"), u(p, "h"), filt(p), b))
        }
        _ => img(ops::fit(&ins[0], u(p, "w"), u(p, "h"), filt(p))),
    });
}

#[test]
fn blur_and_min() {
    check(&["gaussian_blur", "min_filter"], |op, p, ins| match op {
        "gaussian_blur" => img(filter::gaussian_blur(&ins[0], p["radius"].as_f64().unwrap())),
        _ => img(filter::min_filter(&ins[0], u(p, "size"))),
    });
}

#[test]
fn compositing() {
    check(
        &["alpha_composite", "blend", "brightness", "color", "chops", "composite"],
        |op, p, ins| match op {
            "alpha_composite" => img(pilkit::alpha_composite(&ins[0], &ins[1])),
            "blend" => img(pilkit::blend(&ins[0], &ins[1], p["alpha"].as_f64().unwrap())),
            "brightness" => img(enhance::brightness(&ins[0], p["factor"].as_f64().unwrap())),
            "color" => img(enhance::color(&ins[0], p["factor"].as_f64().unwrap())),
            "composite" => img(pilkit::composite(&ins[0], &ins[1], &ins[2])),
            _ => {
                let (a, b) = (&ins[0], &ins[1]);
                img(match p["name"].as_str().unwrap() {
                    "multiply" => chops::multiply(a, b),
                    "screen" => chops::screen(a, b),
                    "lighter" => chops::lighter(a, b),
                    _ => chops::subtract(a, b, p["scale"].as_f64().unwrap(), p["offset"].as_i64().unwrap() as i32),
                })
            }
        },
    );
}

#[test]
fn convert_and_bands() {
    check(
        &[
            "convert",
            "getchannel",
            "merge",
            "putalpha",
            "point",
            "getbbox",
            "getextrema",
            "crop",
            "transpose",
            "exif_transpose",
            "new",
        ],
        |op, p, ins| match op {
            "convert" => img(ins[0].convert(mode(p, "to"))),
            "getchannel" => img(ins[0].getchannel(u(p, "band"))),
            "merge" => {
                let refs: Vec<&Image> = ins.iter().collect();
                img(Image::merge(mode(p, "mode"), &refs))
            }
            "putalpha" => {
                let mut o = ins[0].clone();
                o.putalpha(&ins[1]).map(|_| Out::Image(o))
            }
            "point" => {
                let t: Vec<u8> = p["table"]
                    .as_array()
                    .unwrap()
                    .iter()
                    .map(|v| v.as_u64().unwrap() as u8)
                    .collect();
                img(ins[0].point(&t))
            }
            "getbbox" => Ok(Out::Value(match ins[0].getbbox() {
                Some(b) => serde_json::json!(b),
                None => Value::Null,
            })),
            "getextrema" => ins[0].getextrema().map(|(a, b)| Out::Value(serde_json::json!([a, b]))),
            "crop" => img(ins[0].crop(box4(&p["box"]))),
            "transpose" => img(ins[0].transpose(u(p, "method") as u8)),
            "exif_transpose" => img(ops::exif_transpose(
                &ins[0],
                p["orientation"].as_u64().map(|v| v as u16),
            )),
            _ => img(Image::new(
                mode(p, "mode"),
                u(p, "w"),
                u(p, "h"),
                &color_of(&p["color"]).unwrap(),
            )),
        },
    );
}

#[test]
fn paste() {
    check(&["paste_color", "paste_image"], |op, p, ins| {
        let mut o = ins[0].clone();
        let r = if op == "paste_color" {
            o.paste_color(&color_of(&p["color"]).unwrap(), box4(&p["box"]), ins.get(1))
        } else {
            let pos = p["pos"].as_array().unwrap();
            o.paste_image(
                &ins[1],
                (pos[0].as_i64().unwrap() as i32, pos[1].as_i64().unwrap() as i32),
                ins.get(2),
            )
        };
        r.map(|_| Out::Image(o))
    });
}

fn run_draw(p: &Value, ins: Vec<Image>) -> Result<Out, Error> {
    let mut o = ins[0].clone();
    {
        let mut d = Draw::new(&mut o);
        let xy = f64s(&p["xy"]);
        let fill = color_of(&p["fill"]);
        let outline = color_of(&p["outline"]);
        let width = p["width"].as_i64().unwrap_or(1) as i32;
        let (f, ol) = (fill.as_deref(), outline.as_deref());
        match p["shape"].as_str().unwrap() {
            "line" => d.line(&xy, f.unwrap(), width)?,
            "line_curve" => d.line_curve(&xy, f.unwrap(), width)?,
            "rectangle" => d.rectangle(&xy, f, ol, width)?,
            "ellipse" => d.ellipse(&xy, f, ol, width)?,
            "arc" => d.arc(
                &xy,
                p["start"].as_f64().unwrap(),
                p["end"].as_f64().unwrap(),
                f.unwrap(),
                width,
            )?,
            "pieslice" => d.pieslice(
                &xy,
                p["start"].as_f64().unwrap(),
                p["end"].as_f64().unwrap(),
                f.unwrap(),
            )?,
            "polygon" => d.polygon(&xy, f, ol, width)?,
            "rounded_rectangle" => d.rounded_rectangle(&xy, p["radius"].as_f64().unwrap(), f, ol, width)?,
            s => panic!("shape {s}"),
        }
    }
    Ok(Out::Image(o))
}

#[test]
fn alpha_composite_at() {
    check(&["alpha_composite_at"], |_, p, ins| {
        let mut o = ins[0].clone();
        o.alpha_composite_at(
            &ins[1],
            (p["x"].as_i64().unwrap() as i32, p["y"].as_i64().unwrap() as i32),
        )
        .map(|_| Out::Image(o))
    });
}

#[test]
fn draw() {
    check(&["draw"], |_, p, ins| run_draw(p, ins));
}
