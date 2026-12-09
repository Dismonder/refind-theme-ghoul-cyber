//! Read access to the options dictionary (the JSON form of builder-core: tuples are `{"$tuple": [...]}`)
//! and the calls into builder-core for the option/theme.conf logic that is ported there.

use crate::error::{Result, ThemeError};
use crate::types::{DEFAULT_ACCENT, HardwareInfo, Resolution, Skin};
use serde_json::Value;

/// A key of the options dictionary, by Python's truthiness rules.
pub struct Opts<'a>(pub &'a Value);

impl<'a> Opts<'a> {
    pub fn get(&self, key: &str) -> &'a Value {
        self.0.get(key).unwrap_or(&Value::Null)
    }

    pub fn truthy(&self, key: &str) -> bool {
        match self.get(key) {
            Value::Null => false,
            Value::Bool(b) => *b,
            Value::Number(n) => n.as_f64().is_some_and(|v| v != 0.0),
            Value::String(s) => !s.is_empty(),
            Value::Array(a) => !a.is_empty(),
            Value::Object(o) => match o.get("$tuple") {
                Some(Value::Array(a)) => !a.is_empty(),
                _ => !o.is_empty(),
            },
        }
    }

    pub fn str(&self, key: &str) -> &'a str {
        self.get(key).as_str().unwrap_or("")
    }

    pub fn f64(&self, key: &str) -> f64 {
        self.get(key).as_f64().unwrap_or(0.0)
    }

    /// A list or tuple value as its items.
    pub fn list(&self, key: &str) -> Vec<&'a Value> {
        match self.get(key) {
            Value::Array(a) => a.iter().collect(),
            Value::Object(o) => match o.get("$tuple") {
                Some(Value::Array(a)) => a.iter().collect(),
                _ => Vec::new(),
            },
            _ => Vec::new(),
        }
    }
}

/// `parse_hex_color(value)`: `#RRGGBB` (the `#` is optional).
pub fn parse_hex_color(value: &str) -> Result<[u8; 3]> {
    let trimmed = value.trim();
    let digits = trimmed.strip_prefix('#').unwrap_or(trimmed);
    if digits.len() == 6 && digits.bytes().all(|b| b.is_ascii_hexdigit()) {
        let channel = |i: usize| u8::from_str_radix(&digits[i..i + 2], 16).unwrap_or(0);
        return Ok([channel(0), channel(2), channel(4)]);
    }
    Err(ThemeError::InvalidColor(value.to_string()))
}

/// `parse_hex_color(opts["hud.accent"]) if opts["hud.accent"] else skin.accent if skin else DEFAULT_ACCENT`.
pub fn accent_of(options: &Value, skin: Option<&Skin>) -> Result<[u8; 3]> {
    let opts = Opts(options);
    if opts.truthy("hud.accent") {
        parse_hex_color(opts.str("hud.accent"))
    } else {
        Ok(skin.map_or(DEFAULT_ACCENT, |s| s.accent))
    }
}

pub(crate) fn builder(e: String) -> ThemeError {
    // builder-core errors read "build_and_deploy_theme.ThemeError: text"
    ThemeError::Message(e.split_once(": ").map_or(e.clone(), |(_, text)| text.to_string()))
}

pub fn default_options() -> Result<Value> {
    builder_core::port::default_options().map_err(builder)
}

/// `icon_geometry(options, resolution)` -> (big, small).
pub fn icon_geometry(options: &Value, resolution: Resolution) -> Result<(i64, i64)> {
    let v = builder_core::port::icon_geometry(options.clone(), resolution.to_value()).map_err(builder)?;
    let items = v
        .get("$tuple")
        .and_then(Value::as_array)
        .ok_or_else(|| ThemeError::Message("icon_geometry".into()))?;
    Ok((items[0].as_i64().unwrap_or(0), items[1].as_i64().unwrap_or(0)))
}

/// `render_theme_conf(options, resolution)` with the icon sizes of this build (`big_icon_size` and
/// `small_icon_size`, which the original reads from the module globals `configure_geometry` sets).
pub fn render_theme_conf(options: &Value, resolution: Resolution, big: i64, small: i64) -> Result<String> {
    builder_core::port::render_theme_conf_with_icons(options.clone(), resolution.to_value(), big, small)
        .map_err(builder)
}

pub fn hud_text_lines(hardware: &HardwareInfo, options: &Value) -> Result<Vec<String>> {
    builder_core::port::hud_text_lines(hardware.to_value(), options.clone()).map_err(builder)
}

pub fn auto_card_order(options: &Value, detected: &[String]) -> Result<Vec<String>> {
    let v = builder_core::port::auto_card_order(options.clone(), Some(detected.to_vec())).map_err(builder)?;
    Ok(v.get("$tuple")
        .and_then(Value::as_array)
        .map(|a| a.iter().filter_map(|x| x.as_str().map(str::to_string)).collect())
        .unwrap_or_default())
}

pub fn nest_options(flat: Value) -> Result<Value> {
    builder_core::port::nest_options(flat).map_err(builder)
}

/// Python `a == b` for option values: numbers compare by value, tuples and lists alike by items.
pub fn py_eq(a: &Value, b: &Value) -> bool {
    match (a, b) {
        (Value::Number(x), Value::Number(y)) => x.as_f64() == y.as_f64(),
        (Value::Array(x), Value::Array(y)) => x.len() == y.len() && x.iter().zip(y).all(|(p, q)| py_eq(p, q)),
        (Value::Object(x), Value::Object(y)) => {
            x.len() == y.len() && x.iter().all(|(k, v)| y.get(k).is_some_and(|w| py_eq(v, w)))
        }
        _ => a == b,
    }
}
