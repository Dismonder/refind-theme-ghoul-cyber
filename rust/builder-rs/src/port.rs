//! The Rust port of `build_and_deploy_theme.py`.
//!
//! The functions work on `Py`, a small model of the Python values the originals receive (dicts,
//! tuples, dataclass instances, paths), so a wrong-typed argument fails with the Python exception
//! the original raises. The exported functions are thin JSON adapters over those.

#![forbid(unsafe_code)]

use regex::Regex;
use serde_json::{Map, Value, json};
use std::path::{Path, PathBuf};
use std::sync::LazyLock;

type R<T> = Result<T, String>;

fn err<T>(kind: &str, msg: impl AsRef<str>) -> R<T> {
    Err(format!("{kind}: {}", msg.as_ref()))
}

fn theme<T>(msg: impl AsRef<str>) -> R<T> {
    err("build_and_deploy_theme.ThemeError", msg)
}

fn re(pattern: &str) -> Regex {
    // INFALLIBLE: every pattern is a literal of this file, compiled by the unit tests.
    Regex::new(pattern).expect("valid pattern")
}

/// Python's `\s` also matches the separators U+001C..U+001F, which the `regex` crate leaves out.
const WS: &str = r"\s\x1c-\x1f";

// ---------------------------------------------------------------------------------------------
// Python strings
// ---------------------------------------------------------------------------------------------

fn is_py_space(c: char) -> bool {
    c.is_whitespace() || ('\u{1c}'..='\u{1f}').contains(&c)
}

fn py_strip(s: &str) -> &str {
    s.trim_matches(is_py_space)
}

fn py_split_ws(s: &str) -> Vec<&str> {
    s.split(is_py_space).filter(|p| !p.is_empty()).collect()
}

/// `s.split(None, 1)`.
fn py_split_ws_once(s: &str) -> Vec<&str> {
    let s = s.trim_start_matches(is_py_space);
    if s.is_empty() {
        return Vec::new();
    }
    match s.find(is_py_space) {
        None => vec![s],
        Some(i) => {
            let rest = s[i..].trim_start_matches(is_py_space);
            if rest.is_empty() {
                vec![&s[..i]]
            } else {
                vec![&s[..i], rest]
            }
        }
    }
}

/// `str.splitlines()`.
fn py_splitlines(s: &str) -> Vec<&str> {
    let mut lines = Vec::new();
    let mut start = 0;
    let mut chars = s.char_indices().peekable();
    while let Some((i, c)) = chars.next() {
        if matches!(
            c,
            '\n' | '\r'
                | '\u{b}'
                | '\u{c}'
                | '\u{1c}'
                | '\u{1d}'
                | '\u{1e}'
                | '\u{85}'
                | '\u{2028}'
                | '\u{2029}'
        ) {
            lines.push(&s[start..i]);
            start = i + c.len_utf8();
            if c == '\r' && matches!(chars.peek(), Some((_, '\n'))) {
                chars.next();
                start += 1;
            }
        }
    }
    if start < s.len() {
        lines.push(&s[start..]);
    }
    lines
}

fn casefold(s: &str) -> String {
    caseless::default_case_fold_str(s)
}

/// The value of a decimal digit of any script (`\d` in Python), by its position in its block of ten.
fn digit_value(c: char) -> Option<u32> {
    static DIGIT: LazyLock<Regex> = LazyLock::new(|| re(r"^\d$"));
    let is_digit = |c: char| DIGIT.is_match(c.encode_utf8(&mut [0; 4]));
    if !is_digit(c) {
        return None;
    }
    let mut first = c as u32;
    while first > 0 && char::from_u32(first - 1).is_some_and(is_digit) {
        first -= 1;
    }
    Some((c as u32 - first) % 10)
}

/// `int(text)` for a base 10 string.
fn parse_int_str(s: &str) -> R<Big> {
    let t = py_strip(s);
    let (negative, body) = match t.strip_prefix('-') {
        Some(rest) => (true, rest),
        None => (false, t.strip_prefix('+').unwrap_or(t)),
    };
    let invalid = || {
        err(
            "ValueError",
            format!("invalid literal for int() with base 10: {}", str_repr(s)),
        )
    };
    let mut digits: Vec<u32> = Vec::new();
    let mut after_underscore = true;
    for c in body.chars() {
        if c == '_' {
            if after_underscore {
                return invalid();
            }
            after_underscore = true;
            continue;
        }
        let Some(d) = digit_value(c) else {
            return invalid();
        };
        after_underscore = false;
        digits.push(d);
    }
    if after_underscore {
        return invalid();
    }
    Ok(Big::from_digits(digits.into_iter(), negative))
}

fn is_printable(c: char) -> bool {
    !(c.is_control()
        || (c.is_whitespace() && c != ' ')
        || matches!(c, '\u{ad}' | '\u{600}'..='\u{605}' | '\u{61c}' | '\u{6dd}' | '\u{70f}' | '\u{180e}'
            | '\u{200b}'..='\u{200f}' | '\u{202a}'..='\u{202e}' | '\u{2060}'..='\u{206f}' | '\u{e000}'..='\u{f8ff}'
            | '\u{feff}' | '\u{fff9}'..='\u{fffb}'))
}

fn str_repr(s: &str) -> String {
    let quote = if s.contains('\'') && !s.contains('"') {
        '"'
    } else {
        '\''
    };
    let mut out = String::from(quote);
    for c in s.chars() {
        match c {
            '\\' => out.push_str("\\\\"),
            '\n' => out.push_str("\\n"),
            '\r' => out.push_str("\\r"),
            '\t' => out.push_str("\\t"),
            c if c == quote => {
                out.push('\\');
                out.push(c);
            }
            c if is_printable(c) => out.push(c),
            c if (c as u32) < 0x100 => out.push_str(&format!("\\x{:02x}", c as u32)),
            c if (c as u32) < 0x10000 => out.push_str(&format!("\\u{:04x}", c as u32)),
            c => out.push_str(&format!("\\U{:08x}", c as u32)),
        }
    }
    out.push(quote);
    out
}

/// `repr(float)`.
fn float_repr(x: f64) -> String {
    if x.is_nan() {
        return "nan".into();
    }
    if x.is_infinite() {
        return if x > 0.0 { "inf" } else { "-inf" }.into();
    }
    let sci = format!("{x:e}");
    let (mantissa, exponent) = sci.split_once('e').unwrap_or((&sci, "0"));
    let exponent: i32 = exponent.parse().unwrap_or(0);
    let negative = mantissa.starts_with('-');
    let digits: String = mantissa.chars().filter(char::is_ascii_digit).collect();
    let sign = if negative { "-" } else { "" };
    if !(-4..16).contains(&exponent) {
        let rest = &digits[1..];
        let dot = if rest.is_empty() {
            String::new()
        } else {
            format!(".{rest}")
        };
        return format!(
            "{sign}{}{dot}e{}{:02}",
            &digits[..1],
            if exponent < 0 { '-' } else { '+' },
            exponent.abs()
        );
    }
    let point = exponent + 1;
    let body = if point <= 0 {
        format!("0.{}{digits}", "0".repeat(point.unsigned_abs() as usize))
    } else if point as usize >= digits.len() {
        format!("{digits}{}.0", "0".repeat(point as usize - digits.len()))
    } else {
        format!(
            "{}.{}",
            &digits[..point as usize],
            &digits[point as usize..]
        )
    };
    format!("{sign}{body}")
}

/// `format(x, 'g')` for the integral or short limits of the option table.
fn fmt_g(x: f64) -> String {
    if x.fract() == 0.0 {
        format!("{}", x as i64)
    } else {
        float_repr(x)
    }
}

// ---------------------------------------------------------------------------------------------
// Python numbers
// ---------------------------------------------------------------------------------------------

#[derive(Clone, Copy, Debug)]
enum N {
    I(i128),
    F(f64),
}

impl N {
    fn f(self) -> f64 {
        match self {
            N::I(i) => i as f64,
            N::F(x) => x,
        }
    }

    fn cmp(self, o: N) -> Option<std::cmp::Ordering> {
        match (self, o) {
            (N::I(a), N::I(b)) => Some(a.cmp(&b)),
            (a, b) => a.f().partial_cmp(&b.f()),
        }
    }

    fn lt(self, o: N) -> bool {
        self.cmp(o) == Some(std::cmp::Ordering::Less)
    }

    fn gt(self, o: N) -> bool {
        self.cmp(o) == Some(std::cmp::Ordering::Greater)
    }

    fn eq(self, o: N) -> bool {
        self.cmp(o) == Some(std::cmp::Ordering::Equal)
    }

    fn add(self, o: N) -> R<N> {
        match (self, o) {
            (N::I(a), N::I(b)) => a
                .checked_add(b)
                .map(N::I)
                .ok_or_else(|| "OverflowError: int too large".into()),
            (a, b) => Ok(N::F(a.f() + b.f())),
        }
    }

    fn sub(self, o: N) -> R<N> {
        match (self, o) {
            (N::I(a), N::I(b)) => a
                .checked_sub(b)
                .map(N::I)
                .ok_or_else(|| "OverflowError: int too large".into()),
            (a, b) => Ok(N::F(a.f() - b.f())),
        }
    }

    fn floordiv(self, o: N) -> R<N> {
        match (self, o) {
            (N::I(_), N::I(0)) => err("ZeroDivisionError", "integer division or modulo by zero"),
            (N::I(a), N::I(b)) => {
                let q = a / b;
                Ok(N::I(if a % b != 0 && ((a < 0) != (b < 0)) {
                    q - 1
                } else {
                    q
                }))
            }
            (a, b) if b.f() == 0.0 => {
                let _ = a;
                err("ZeroDivisionError", "float floor division by zero")
            }
            (a, b) => Ok(N::F((a.f() / b.f()).floor())),
        }
    }

    fn true_div(self, o: N) -> R<f64> {
        if o.f() == 0.0 {
            return err("ZeroDivisionError", "division by zero");
        }
        Ok(self.f() / o.f())
    }

    fn to_value(self) -> Py {
        match self {
            N::I(i) => Py::Int(i),
            N::F(x) => Py::Float(x),
        }
    }
}

/// `max(a, b)` and `min(a, b)`: the first value wins unless the second compares greater (smaller).
fn n_max(a: N, b: N) -> N {
    if b.gt(a) { b } else { a }
}

fn n_min(a: N, b: N) -> N {
    if b.lt(a) { b } else { a }
}

/// `round(x)` for a float: halves to even.
fn py_round(x: f64) -> R<i128> {
    py_round_big(x)?
        .to_i128()
        .map_or_else(|| err("OverflowError", "int too large"), Ok)
}

// ---------------------------------------------------------------------------------------------
// Integers of any size (a JSON number can be 1e308; Python ints never overflow)
// ---------------------------------------------------------------------------------------------

#[derive(Clone, Debug, Default, PartialEq, Eq)]
struct Big {
    neg: bool,
    mag: Vec<u32>, // little endian, no trailing zero limbs; zero is empty and never negative
}

impl Big {
    fn trimmed(mut self) -> Big {
        while self.mag.last() == Some(&0) {
            self.mag.pop();
        }
        if self.mag.is_empty() {
            self.neg = false;
        }
        self
    }

    fn from_i128(v: i128) -> Big {
        let (mut rest, mut mag) = (v.unsigned_abs(), Vec::new());
        while rest > 0 {
            mag.push(rest as u32);
            rest >>= 32;
        }
        Big { neg: v < 0, mag }
    }

    fn from_digits(digits: impl Iterator<Item = u32>, neg: bool) -> Big {
        let mut mag: Vec<u32> = Vec::new();
        for digit in digits {
            let mut carry = u64::from(digit);
            for limb in &mut mag {
                let v = u64::from(*limb) * 10 + carry;
                *limb = v as u32;
                carry = v >> 32;
            }
            if carry > 0 {
                mag.push(carry as u32);
            }
        }
        Big { neg, mag }.trimmed()
    }

    fn is_zero(&self) -> bool {
        self.mag.is_empty()
    }

    fn to_dec(&self) -> String {
        let (mut rest, mut chunks) = (self.mag.clone(), Vec::new());
        while !rest.is_empty() {
            let mut remainder = 0u64;
            for limb in rest.iter_mut().rev() {
                let current = (remainder << 32) | u64::from(*limb);
                *limb = (current / 1_000_000_000) as u32;
                remainder = current % 1_000_000_000;
            }
            chunks.push(remainder);
            while rest.last() == Some(&0) {
                rest.pop();
            }
        }
        let mut out = String::from(if self.neg { "-" } else { "" });
        out.push_str(&chunks.pop().unwrap_or(0).to_string());
        for chunk in chunks.iter().rev() {
            out.push_str(&format!("{chunk:09}"));
        }
        out
    }

    /// The integer part of a finite float, exactly.
    fn from_f64_trunc(x: f64) -> Big {
        let t = x.trunc();
        let bits = t.abs().to_bits();
        let (exponent, fraction) = (((bits >> 52) & 0x7ff) as i64, bits & ((1 << 52) - 1));
        if exponent == 0 {
            return Big::default();
        }
        let (mantissa, shift) = (fraction | (1 << 52), exponent - 1075);
        let mut big = Big::from_i128(i128::from(mantissa >> shift.min(0).unsigned_abs()));
        let left = shift.max(0) as usize;
        if left > 0 {
            let (limbs, bits) = (left / 32, left % 32);
            let mut mag = vec![0u32; limbs];
            let mut carry = 0u32;
            for limb in &big.mag {
                mag.push(if bits == 0 {
                    *limb
                } else {
                    (limb << bits) | carry
                });
                carry = if bits == 0 { 0 } else { limb >> (32 - bits) };
            }
            mag.push(carry);
            big.mag = mag;
        }
        big.neg = t < 0.0;
        big.trimmed()
    }

    fn to_i128(&self) -> Option<i128> {
        if self.mag.len() > 4 {
            return None;
        }
        let value = self
            .mag
            .iter()
            .rev()
            .fold(0u128, |acc, limb| (acc << 32) | u128::from(*limb));
        if self.neg {
            i128::try_from(value)
                .ok()
                .map(|v| -v)
                .or((value == 1 << 127).then_some(i128::MIN))
        } else {
            i128::try_from(value).ok()
        }
    }

    fn bit_len(&self) -> usize {
        self.mag
            .last()
            .map_or(0, |top| self.mag.len() * 32 - top.leading_zeros() as usize)
    }

    fn add(&self, other: &Big) -> Big {
        if self.neg == other.neg {
            let (long, short) = if self.mag.len() >= other.mag.len() {
                (self, other)
            } else {
                (other, self)
            };
            let (mut mag, mut carry) = (Vec::with_capacity(long.mag.len() + 1), 0u64);
            for (i, limb) in long.mag.iter().enumerate() {
                let sum =
                    u64::from(*limb) + u64::from(short.mag.get(i).copied().unwrap_or(0)) + carry;
                mag.push(sum as u32);
                carry = sum >> 32;
            }
            mag.push(carry as u32);
            return Big { neg: self.neg, mag }.trimmed();
        }
        let (big, small) = if self.cmp_mag(other).is_ge() {
            (self, other)
        } else {
            (other, self)
        };
        let (mut mag, mut borrow) = (Vec::with_capacity(big.mag.len()), 0i64);
        for (i, limb) in big.mag.iter().enumerate() {
            let mut diff =
                i64::from(*limb) - i64::from(small.mag.get(i).copied().unwrap_or(0)) - borrow;
            borrow = i64::from(diff < 0);
            if diff < 0 {
                diff += 1 << 32;
            }
            mag.push(diff as u32);
        }
        Big { neg: big.neg, mag }.trimmed()
    }

    fn mul_small(&self, k: u32) -> Big {
        let (mut mag, mut carry) = (Vec::with_capacity(self.mag.len() + 1), 0u64);
        for limb in &self.mag {
            let v = u64::from(*limb) * u64::from(k) + carry;
            mag.push(v as u32);
            carry = v >> 32;
        }
        mag.push(carry as u32);
        Big { neg: self.neg, mag }.trimmed()
    }

    fn cmp_mag(&self, other: &Big) -> std::cmp::Ordering {
        self.mag
            .len()
            .cmp(&other.mag.len())
            .then_with(|| self.mag.iter().rev().cmp(other.mag.iter().rev()))
    }

    fn cmp(&self, other: &Big) -> std::cmp::Ordering {
        match (self.neg, other.neg) {
            (false, true) => std::cmp::Ordering::Greater,
            (true, false) => std::cmp::Ordering::Less,
            (false, false) => self.cmp_mag(other),
            (true, true) => other.cmp_mag(self),
        }
    }

    /// `self / 2**k` as a float, rounded once to nearest even (what Python's int division gives).
    fn to_f64_div_pow2(&self, k: u32) -> f64 {
        let len = self.bit_len();
        if len == 0 {
            return 0.0;
        }
        let low = len.saturating_sub(64);
        let bit = |i: usize| {
            self.mag
                .get(i / 32)
                .is_some_and(|limb| limb >> (i % 32) & 1 == 1)
        };
        let top = (low..len)
            .rev()
            .fold(0u64, |acc, i| (acc << 1) | u64::from(bit(i)));
        let sticky = (0..low).any(bit);
        let (mut mantissa, mut exponent) = (top, low as i64);
        let top_bits = len - low;
        if top_bits > 53 {
            let drop = top_bits - 53;
            let (remainder, half) = (top & ((1 << drop) - 1), 1u64 << (drop - 1));
            mantissa = top >> drop;
            if remainder > half || (remainder == half && (sticky || mantissa & 1 == 1)) {
                mantissa += 1;
            }
            exponent += drop as i64;
        }
        let (mut value, mut scale) = (mantissa as f64, exponent - i64::from(k));
        while scale != 0 && value != 0.0 && value.is_finite() {
            let step = scale.clamp(-1000, 1000);
            value *= 2f64.powi(step as i32);
            scale -= step;
        }
        if self.neg { -value } else { value }
    }

    fn to_f64(&self) -> f64 {
        self.to_f64_div_pow2(0)
    }
}

/// `int(x)` for a float.
fn float_to_big(x: f64) -> R<Big> {
    if x.is_nan() {
        return err("ValueError", "cannot convert float NaN to integer");
    }
    if x.is_infinite() {
        return err("OverflowError", "cannot convert float infinity to integer");
    }
    Ok(Big::from_f64_trunc(x))
}

/// `round(x)` for a float: halves to even, and any size.
fn py_round_big(x: f64) -> R<Big> {
    float_to_big(x.round_ties_even())
}

// ---------------------------------------------------------------------------------------------
// The Python values
// ---------------------------------------------------------------------------------------------

#[derive(Clone, Debug)]
enum Py {
    None,
    Bool(bool),
    Int(i128),
    Big(Big),
    Float(f64),
    Str(String),
    List(Vec<Py>),
    Tuple(Vec<Py>),
    Set(Vec<Py>),
    Bytes(Vec<u8>),
    Dict(Vec<(Py, Py)>),
    Path(String),
    Obj(String, Vec<(String, Py)>),
}

fn float_value(x: f64) -> Value {
    if x.is_nan() {
        json!({"$num": "NaN"})
    } else if x.is_infinite() {
        // recorded-literal: the marker the recordings use for an infinite float
        json!({"$num": if x > 0.0 { "Infinity" } else { "-Infinity" }})
    } else if x == 0.0 && x.is_sign_negative() {
        json!({"$num": "-0"})
    } else {
        json!(x)
    }
}

fn s(text: &str) -> Py {
    Py::Str(text.to_string())
}

fn strs<S: AsRef<str>>(items: &[S]) -> Vec<Py> {
    items.iter().map(|x| s(x.as_ref())).collect()
}

fn tuple_of(items: &[String]) -> Py {
    Py::Tuple(strs(items))
}

impl Py {
    fn from_value(v: &Value) -> Py {
        match v {
            Value::Null => Py::None,
            Value::Bool(b) => Py::Bool(*b),
            Value::Number(n) => match (n.is_f64(), n.as_i64(), n.as_u64()) {
                (false, Some(i), _) => Py::Int(i128::from(i)),
                (false, None, Some(u)) => Py::Int(i128::from(u)),
                _ => Py::Float(n.as_f64().unwrap_or(f64::NAN)),
            },
            Value::String(text) => Py::Str(text.clone()),
            Value::Array(items) => Py::List(items.iter().map(Py::from_value).collect()),
            Value::Object(o) => {
                if o.len() == 1
                    && let Some((key, inner)) = o.iter().next()
                    && let Some(found) = Py::marker(key, inner)
                {
                    return found;
                }
                if o.len() == 2
                    && let (Some(Value::String(name)), Some(Value::Object(attrs))) =
                        (o.get("$object"), o.get("attrs"))
                {
                    return Py::Obj(
                        name.clone(),
                        attrs
                            .iter()
                            .map(|(k, x)| (k.clone(), Py::from_value(x)))
                            .collect(),
                    );
                }
                Py::Dict(
                    o.iter()
                        .map(|(k, x)| (Py::Str(k.clone()), Py::from_value(x)))
                        .collect(),
                )
            }
        }
    }

    fn marker(key: &str, inner: &Value) -> Option<Py> {
        let items = || {
            inner
                .as_array()
                .map(|a| a.iter().map(Py::from_value).collect::<Vec<_>>())
        };
        Some(match key {
            "$tuple" => Py::Tuple(items()?),
            "$set" => Py::Set(items()?),
            "$bytes" => Py::Bytes(
                inner
                    .as_array()?
                    .iter()
                    .filter_map(|b| b.as_u64().map(|b| b as u8))
                    .collect(),
            ),
            "$dict" => Py::Dict(
                inner
                    .as_array()?
                    .iter()
                    .filter_map(|pair| match pair.as_array()?.as_slice() {
                        [k, v] => Some((Py::from_value(k), Py::from_value(v))),
                        _ => None,
                    })
                    .collect(),
            ),
            "$path" => Py::Path(inner.as_str()?.to_string()),
            "$int" => Py::from_big(parse_int_str(inner.as_str()?).ok()?),
            "$float" => Py::Float(inner.as_str()?.parse().unwrap_or(f64::NAN)),
            "$num" => Py::Float(match inner.as_str()? {
                "Infinity" => f64::INFINITY,
                "-Infinity" => f64::NEG_INFINITY,
                "-0" => -0.0,
                _ => f64::NAN,
            }),
            _ => return None,
        })
    }

    fn to_value(&self) -> Value {
        let list = |items: &[Py]| items.iter().map(Py::to_value).collect::<Vec<_>>();
        match self {
            Py::None => Value::Null,
            Py::Bool(b) => Value::Bool(*b),
            Py::Int(i) => match i64::try_from(*i) {
                Ok(x) => json!(x),
                Err(_) => json!({"$int": i.to_string()}),
            },
            Py::Big(big) => json!({"$int": big.to_dec()}),
            Py::Float(x) => float_value(*x),
            Py::Str(text) => Value::String(text.clone()),
            Py::List(items) => Value::Array(list(items)),
            Py::Tuple(items) => json!({"$tuple": list(items)}),
            Py::Set(items) => json!({"$set": list(items)}),
            Py::Bytes(b) => json!({"$bytes": b}),
            Py::Dict(pairs) => {
                if pairs.iter().all(|(k, _)| matches!(k, Py::Str(_))) {
                    Value::Object(
                        pairs
                            .iter()
                            .filter_map(|(k, v)| Some((k.as_str()?.to_string(), v.to_value())))
                            .collect(),
                    )
                } else {
                    json!({"$dict": pairs.iter().map(|(k, v)| json!([k.to_value(), v.to_value()])).collect::<Vec<_>>()})
                }
            }
            Py::Path(text) => json!({"$path": text}),
            Py::Obj(name, attrs) => {
                let attrs: Map<String, Value> = attrs
                    .iter()
                    .map(|(k, v)| (k.clone(), v.to_value()))
                    .collect();
                json!({"$object": name, "attrs": attrs})
            }
        }
    }

    fn as_str(&self) -> Option<&str> {
        match self {
            Py::Str(text) => Some(text),
            _ => None,
        }
    }

    fn type_name(&self) -> String {
        match self {
            Py::None => "NoneType".into(),
            Py::Bool(_) => "bool".into(),
            Py::Int(_) | Py::Big(_) => "int".into(),
            Py::Float(_) => "float".into(),
            Py::Str(_) => "str".into(),
            Py::List(_) => "list".into(),
            Py::Tuple(_) => "tuple".into(),
            Py::Set(_) => "set".into(),
            Py::Bytes(_) => "bytes".into(),
            Py::Dict(_) => "dict".into(),
            Py::Path(_) => "WindowsPath".into(),
            Py::Obj(name, _) => name.clone(),
        }
    }

    fn truthy(&self) -> bool {
        match self {
            Py::None => false,
            Py::Bool(b) => *b,
            Py::Int(i) => *i != 0,
            Py::Big(_) => true,
            Py::Float(x) => *x != 0.0,
            Py::Str(text) => !text.is_empty(),
            Py::List(v) | Py::Tuple(v) | Py::Set(v) => !v.is_empty(),
            Py::Bytes(b) => !b.is_empty(),
            Py::Dict(d) => !d.is_empty(),
            Py::Path(_) | Py::Obj(..) => true,
        }
    }

    fn num(&self) -> Option<N> {
        match self {
            Py::Bool(b) => Some(N::I(i128::from(*b))),
            Py::Int(i) => Some(N::I(*i)),
            Py::Big(big) => Some(N::F(big.to_f64())),
            Py::Float(x) => Some(N::F(*x)),
            _ => None,
        }
    }

    /// An int of any size.
    fn from_big(big: Big) -> Py {
        big.to_i128().map_or(Py::Big(big), Py::Int)
    }

    /// `int(self)` of any size.
    fn to_big(&self) -> R<Big> {
        match self {
            Py::Bool(b) => Ok(Big::from_i128(i128::from(*b))),
            Py::Int(i) => Ok(Big::from_i128(*i)),
            Py::Big(big) => Ok(big.clone()),
            Py::Float(x) => float_to_big(*x),
            Py::Str(text) => parse_int_str(text),
            other => err(
                "TypeError",
                format!(
                    "int() argument must be a string, a bytes-like object or a real number, not '{}'",
                    other.type_name()
                ),
            ),
        }
    }

    fn is_dict(&self) -> bool {
        matches!(self, Py::Dict(_))
    }

    fn is_seq(&self) -> bool {
        matches!(self, Py::List(_) | Py::Tuple(_))
    }

    /// `obj.name`.
    fn attr(&self, name: &str) -> R<&Py> {
        if let Py::Obj(_, attrs) = self
            && let Some((_, v)) = attrs.iter().find(|(k, _)| k == name)
        {
            return Ok(v);
        }
        err(
            "AttributeError",
            format!("'{}' object has no attribute '{name}'", self.type_name()),
        )
    }

    /// `mapping.get(key)`: `None` when the key is missing.
    fn get(&self, key: &str) -> R<Option<&Py>> {
        match self {
            Py::Dict(pairs) => Ok(pairs
                .iter()
                .find(|(k, _)| k.as_str() == Some(key))
                .map(|(_, v)| v)),
            _ => err(
                "AttributeError",
                format!("'{}' object has no attribute 'get'", self.type_name()),
            ),
        }
    }

    /// `mapping[key]`.
    fn item(&self, key: &str) -> R<&Py> {
        match self {
            Py::Dict(pairs) => match pairs.iter().find(|(k, _)| k.as_str() == Some(key)) {
                Some((_, v)) => Ok(v),
                None => err("KeyError", str_repr(key)),
            },
            _ => err(
                "TypeError",
                format!("'{}' object is not subscriptable", self.type_name()),
            ),
        }
    }

    /// `iter(value)` collected: the items, the keys of a dict, the characters of a string.
    fn items(&self) -> R<Vec<Py>> {
        match self {
            Py::List(v) | Py::Tuple(v) | Py::Set(v) => Ok(v.clone()),
            Py::Dict(d) => Ok(d.iter().map(|(k, _)| k.clone()).collect()),
            Py::Str(text) => Ok(text.chars().map(|c| Py::Str(c.to_string())).collect()),
            Py::Bytes(b) => Ok(b.iter().map(|x| Py::Int(i128::from(*x))).collect()),
            _ => err(
                "TypeError",
                format!("'{}' object is not iterable", self.type_name()),
            ),
        }
    }

    /// `needle in self`.
    fn contains(&self, needle: &Py) -> R<bool> {
        match self {
            Py::List(v) | Py::Tuple(v) | Py::Set(v) => Ok(v.iter().any(|x| py_eq(x, needle))),
            Py::Dict(d) => Ok(d.iter().any(|(k, _)| py_eq(k, needle))),
            Py::Str(text) => match needle {
                Py::Str(n) => Ok(text.contains(n.as_str())),
                _ => err("TypeError", "'in <string>' requires string as left operand"),
            },
            Py::Bytes(_) => err("TypeError", "a bytes-like object is required, not 'str'"),
            _ => err(
                "TypeError",
                format!("argument of type '{}' is not iterable", self.type_name()),
            ),
        }
    }

    /// `",".join(self)`.
    fn join(&self, sep: &str) -> R<String> {
        let mut parts = Vec::new();
        for (i, item) in self.items()?.into_iter().enumerate() {
            match item {
                Py::Str(text) => parts.push(text),
                other => {
                    return err(
                        "TypeError",
                        format!(
                            "sequence item {i}: expected str instance, {} found",
                            other.type_name()
                        ),
                    );
                }
            }
        }
        Ok(parts.join(sep))
    }
}

fn py_eq(a: &Py, b: &Py) -> bool {
    match (a, b) {
        (Py::None, Py::None) => true,
        (Py::Str(x), Py::Str(y)) | (Py::Path(x), Py::Path(y)) => x == y,
        (Py::List(x), Py::List(y)) | (Py::Tuple(x), Py::Tuple(y)) | (Py::Set(x), Py::Set(y)) => {
            x.len() == y.len() && x.iter().zip(y).all(|(p, q)| py_eq(p, q))
        }
        (Py::Dict(x), Py::Dict(y)) => {
            x.len() == y.len()
                && x.iter()
                    .all(|(k, v)| y.iter().any(|(k2, v2)| py_eq(k, k2) && py_eq(v, v2)))
        }
        (Py::Bytes(x), Py::Bytes(y)) => x == y,
        (Py::Big(x), Py::Big(y)) => x == y,
        _ => match (a.num(), b.num()) {
            (Some(x), Some(y)) => x.eq(y),
            _ => false,
        },
    }
}

fn py_repr(v: &Py) -> String {
    let join = |items: &[Py]| items.iter().map(py_repr).collect::<Vec<_>>().join(", ");
    match v {
        Py::None => "None".into(),
        Py::Bool(b) => if *b { "True" } else { "False" }.into(),
        Py::Int(i) => i.to_string(),
        Py::Big(big) => big.to_dec(),
        Py::Float(x) => float_repr(*x),
        Py::Str(text) => str_repr(text),
        Py::List(items) => format!("[{}]", join(items)),
        Py::Tuple(items) if items.len() == 1 => format!("({},)", join(items)),
        Py::Tuple(items) => format!("({})", join(items)),
        Py::Set(items) if items.is_empty() => "set()".into(),
        Py::Set(items) => format!("{{{}}}", join(items)),
        Py::Bytes(b) => format!(
            "b'{}'",
            b.iter().map(|x| format!("\\x{x:02x}")).collect::<String>()
        ),
        Py::Dict(pairs) => format!(
            "{{{}}}",
            pairs
                .iter()
                .map(|(k, x)| format!("{}: {}", py_repr(k), py_repr(x)))
                .collect::<Vec<_>>()
                .join(", ")
        ),
        Py::Path(text) => format!("WindowsPath({})", str_repr(text)),
        Py::Obj(name, attrs) => format!(
            "{name}({})",
            attrs
                .iter()
                .map(|(k, x)| format!("{k}={}", py_repr(x)))
                .collect::<Vec<_>>()
                .join(", ")
        ),
    }
}

/// `str(value)`.
fn py_str(v: &Py) -> String {
    match v {
        Py::Str(text) | Py::Path(text) => text.clone(),
        other => py_repr(other),
    }
}

/// `int(value)` where the result is known to be small.
fn py_int(v: &Py) -> R<i128> {
    v.to_big()?.to_i128().map_or_else(
        || err("OverflowError", "Python int too large to convert to C long"),
        Ok,
    )
}

/// `int(value or 0)`.
fn int_or_zero(v: Option<&Py>) -> R<i128> {
    match v {
        Some(x) if x.truthy() => py_int(x),
        _ => Ok(0),
    }
}

/// `int(value or 0)` of any size.
fn big_or_zero(v: Option<&Py>) -> R<Big> {
    match v {
        Some(x) if x.truthy() => x.to_big(),
        _ => Ok(Big::default()),
    }
}

/// `dict(value)`.
fn py_dict(v: &Py) -> R<Vec<(Py, Py)>> {
    if let Py::Dict(pairs) = v {
        return Ok(pairs.clone());
    }
    let mut out: Vec<(Py, Py)> = Vec::new();
    for (i, item) in v
        .items()
        .map_err(|_| format!("TypeError: '{}' object is not iterable", v.type_name()))?
        .into_iter()
        .enumerate()
    {
        let pair = item.items().map_err(|_| {
            format!(
                "TypeError: cannot convert dictionary update sequence element #{i} to a sequence"
            )
        })?;
        let [key, value] = <[Py; 2]>::try_from(pair).map_err(|p| {
            format!(
                "ValueError: dictionary update sequence element #{i} has length {}; 2 is required",
                p.len()
            )
        })?;
        match out.iter_mut().find(|(k, _)| py_eq(k, &key)) {
            Some(slot) => slot.1 = value,
            None => out.push((key, value)),
        }
    }
    Ok(out)
}

fn dict_set(pairs: &mut Vec<(Py, Py)>, key: &str, value: Py) {
    match pairs.iter_mut().find(|(k, _)| k.as_str() == Some(key)) {
        Some(slot) => slot.1 = value,
        None => pairs.push((s(key), value)),
    }
}

fn dict_of(entries: Vec<(&str, Py)>) -> Py {
    Py::Dict(entries.into_iter().map(|(k, v)| (s(k), v)).collect())
}

fn py_unhashable(v: &Py) -> bool {
    matches!(v, Py::List(_) | Py::Set(_) | Py::Dict(_))
}

// ---------------------------------------------------------------------------------------------
// json.loads and json.dumps
// ---------------------------------------------------------------------------------------------

enum JsonError {
    Decode(String),
    Recursion,
}

/// Python allows 2997 nested containers (the C recursion limit) when `json.loads` is called.
const JSON_MAX_DEPTH: usize = 2997;

struct JsonParser<'a> {
    text: &'a str,
    pos: usize,
    depth: usize,
}

impl JsonParser<'_> {
    fn fail<T>(&self, what: &str) -> Result<T, JsonError> {
        Err(JsonError::Decode(format!("{what}: char {}", self.pos)))
    }

    fn peek(&self) -> Option<u8> {
        self.text.as_bytes().get(self.pos).copied()
    }

    fn skip_ws(&mut self) {
        while matches!(self.peek(), Some(b' ' | b'\t' | b'\n' | b'\r')) {
            self.pos += 1;
        }
    }

    fn literal(&mut self, word: &str, value: Py) -> Result<Py, JsonError> {
        if self.text[self.pos..].starts_with(word) {
            self.pos += word.len();
            Ok(value)
        } else {
            self.fail("Expecting value")
        }
    }

    fn value(&mut self) -> Result<Py, JsonError> {
        match self.peek() {
            Some(b'"') => Ok(Py::Str(self.string()?)),
            Some(b'{') => self.object(),
            Some(b'[') => self.array(),
            Some(b'n') => self.literal("null", Py::None),
            Some(b't') => self.literal("true", Py::Bool(true)),
            Some(b'f') => self.literal("false", Py::Bool(false)),
            Some(b'N') => self.literal("NaN", Py::Float(f64::NAN)),
            Some(b'I') => self.literal("Infinity", Py::Float(f64::INFINITY)),
            Some(b'-') if self.text[self.pos..].starts_with("-Infinity") => {
                self.literal("-Infinity", Py::Float(f64::NEG_INFINITY))
            }
            Some(b'-' | b'0'..=b'9') => self.number(),
            _ => self.fail("Expecting value"),
        }
    }

    fn digits(&mut self) -> usize {
        let start = self.pos;
        while matches!(self.peek(), Some(b'0'..=b'9')) {
            self.pos += 1;
        }
        self.pos - start
    }

    fn number(&mut self) -> Result<Py, JsonError> {
        let start = self.pos;
        if self.peek() == Some(b'-') {
            self.pos += 1;
        }
        match self.peek() {
            Some(b'0') => self.pos += 1,
            Some(b'1'..=b'9') => {
                self.digits();
            }
            _ => {
                self.pos = start;
                return self.fail("Expecting value");
            }
        }
        let mut is_float = false;
        let bytes = self.text.as_bytes();
        if self.peek() == Some(b'.') && matches!(bytes.get(self.pos + 1), Some(b'0'..=b'9')) {
            is_float = true;
            self.pos += 1;
            self.digits();
        }
        if matches!(self.peek(), Some(b'e' | b'E')) {
            let mut at = self.pos + 1;
            if matches!(bytes.get(at), Some(b'+' | b'-')) {
                at += 1;
            }
            if matches!(bytes.get(at), Some(b'0'..=b'9')) {
                is_float = true;
                self.pos = at;
                self.digits();
            }
        }
        let literal = &self.text[start..self.pos];
        if !is_float {
            return Ok(match literal.parse::<i128>() {
                Ok(i) => Py::Int(i),
                Err(_) => Py::from_big(parse_int_str(literal).map_err(|_| JsonError::Recursion)?),
            });
        }
        Ok(Py::Float(literal.parse().unwrap_or(f64::NAN)))
    }

    fn hex4(&mut self) -> Result<u32, JsonError> {
        let digits = self
            .text
            .get(self.pos..self.pos + 4)
            .filter(|d| d.bytes().all(|b| b.is_ascii_hexdigit()));
        match digits.and_then(|d| u32::from_str_radix(d, 16).ok()) {
            Some(code) => {
                self.pos += 4;
                Ok(code)
            }
            None => self.fail("Invalid \\uXXXX escape"),
        }
    }

    fn string(&mut self) -> Result<String, JsonError> {
        self.pos += 1;
        let mut out = String::new();
        loop {
            let Some(c) = self.text[self.pos..].chars().next() else {
                return self.fail("Unterminated string starting at");
            };
            self.pos += c.len_utf8();
            match c {
                '"' => return Ok(out),
                '\\' => {
                    let Some(e) = self.peek() else {
                        return self.fail("Unterminated string starting at");
                    };
                    self.pos += 1;
                    match e {
                        b'"' => out.push('"'),
                        b'\\' => out.push('\\'),
                        b'/' => out.push('/'),
                        b'b' => out.push('\u{8}'),
                        b'f' => out.push('\u{c}'),
                        b'n' => out.push('\n'),
                        b'r' => out.push('\r'),
                        b't' => out.push('\t'),
                        b'u' => {
                            let mut code = self.hex4()?;
                            if (0xd800..0xdc00).contains(&code)
                                && self.text[self.pos..].starts_with("\\u")
                            {
                                let save = self.pos;
                                self.pos += 2;
                                let low = self.hex4()?;
                                if (0xdc00..0xe000).contains(&low) {
                                    code = 0x10000 + ((code - 0xd800) << 10) + (low - 0xdc00);
                                } else {
                                    self.pos = save;
                                }
                            }
                            // shortcut: a lone surrogate becomes U+FFFD, as a Rust `String` cannot hold it
                            out.push(char::from_u32(code).unwrap_or('\u{fffd}'));
                        }
                        _ => return self.fail("Invalid \\escape"),
                    }
                }
                c if (c as u32) < 0x20 => return self.fail("Invalid control character at"),
                c => out.push(c),
            }
        }
    }

    fn enter(&mut self) -> Result<(), JsonError> {
        self.depth += 1;
        if self.depth > JSON_MAX_DEPTH {
            Err(JsonError::Recursion)
        } else {
            Ok(())
        }
    }

    fn array(&mut self) -> Result<Py, JsonError> {
        self.enter()?;
        self.pos += 1;
        let mut items = Vec::new();
        self.skip_ws();
        if self.peek() == Some(b']') {
            self.pos += 1;
        } else {
            loop {
                self.skip_ws();
                items.push(self.value()?);
                self.skip_ws();
                match self.peek() {
                    Some(b',') => self.pos += 1,
                    Some(b']') => {
                        self.pos += 1;
                        break;
                    }
                    _ => return self.fail("Expecting ',' delimiter"),
                }
            }
        }
        self.depth -= 1;
        Ok(Py::List(items))
    }

    fn object(&mut self) -> Result<Py, JsonError> {
        self.enter()?;
        self.pos += 1;
        let mut pairs: Vec<(Py, Py)> = Vec::new();
        self.skip_ws();
        if self.peek() == Some(b'}') {
            self.pos += 1;
        } else {
            loop {
                self.skip_ws();
                if self.peek() != Some(b'"') {
                    return self.fail("Expecting property name enclosed in double quotes");
                }
                let key = self.string()?;
                self.skip_ws();
                if self.peek() != Some(b':') {
                    return self.fail("Expecting ':' delimiter");
                }
                self.pos += 1;
                self.skip_ws();
                let value = self.value()?;
                dict_set(&mut pairs, &key, value);
                self.skip_ws();
                match self.peek() {
                    Some(b',') => self.pos += 1,
                    Some(b'}') => {
                        self.pos += 1;
                        break;
                    }
                    _ => return self.fail("Expecting ',' delimiter"),
                }
            }
        }
        self.depth -= 1;
        Ok(Py::Dict(pairs))
    }
}

fn json_parse(text: &str) -> Result<Py, JsonError> {
    let mut parser = JsonParser {
        text,
        pos: 0,
        depth: 0,
    };
    if text.starts_with('\u{feff}') {
        return Err(JsonError::Decode(
            "Unexpected UTF-8 BOM (decode using utf-8-sig): line 1 column 1 (char 0)".into(),
        ));
    }
    parser.skip_ws();
    let value = parser.value()?;
    parser.skip_ws();
    if parser.pos != text.len() {
        return parser.fail("Extra data");
    }
    Ok(value)
}

/// `json.loads(text)`; a deep document is parsed on a thread with room for the recursion.
fn json_loads(text: &str) -> Result<Py, JsonError> {
    let nesting = text.bytes().filter(|b| matches!(b, b'[' | b'{')).count();
    if nesting < 100 {
        return json_parse(text);
    }
    std::thread::scope(|scope| {
        let worker = std::thread::Builder::new()
            .stack_size(256 << 20)
            .spawn_scoped(scope, || json_parse(text));
        match worker.map(std::thread::ScopedJoinHandle::join) {
            Ok(Ok(result)) => result,
            _ => Err(JsonError::Recursion),
        }
    })
}

fn json_string(text: &str, out: &mut String) {
    out.push('"');
    for c in text.chars() {
        match c {
            '"' => out.push_str("\\\""),
            '\\' => out.push_str("\\\\"),
            '\n' => out.push_str("\\n"),
            '\r' => out.push_str("\\r"),
            '\t' => out.push_str("\\t"),
            '\u{8}' => out.push_str("\\b"),
            '\u{c}' => out.push_str("\\f"),
            c if (c as u32) < 0x20 || c == '\u{7f}' => {
                out.push_str(&format!("\\u{:04x}", c as u32))
            }
            c if c.is_ascii() => out.push(c),
            c => {
                let mut units = [0u16; 2];
                for unit in c.encode_utf16(&mut units) {
                    out.push_str(&format!("\\u{unit:04x}"));
                }
            }
        }
    }
    out.push('"');
}

/// `json.dumps(value, indent=2, sort_keys=True)`.
fn json_dumps(v: &Py, level: usize, out: &mut String) -> R<()> {
    let pad = |n: usize| "  ".repeat(n);
    match v {
        Py::None => out.push_str("null"),
        Py::Bool(b) => out.push_str(if *b { "true" } else { "false" }),
        Py::Int(i) => out.push_str(&i.to_string()),
        Py::Big(big) => out.push_str(&big.to_dec()),
        Py::Float(x) if x.is_nan() => out.push_str("NaN"),
        Py::Float(x) if x.is_infinite() => {
            out.push_str(if *x > 0.0 { "Infinity" } else { "-Infinity" })
        }
        Py::Float(x) => out.push_str(&float_repr(*x)),
        Py::Str(text) => json_string(text, out),
        Py::List(items) | Py::Tuple(items) => {
            if items.is_empty() {
                out.push_str("[]");
                return Ok(());
            }
            out.push_str("[\n");
            for (i, item) in items.iter().enumerate() {
                out.push_str(&pad(level + 1));
                json_dumps(item, level + 1, out)?;
                out.push_str(if i + 1 < items.len() { ",\n" } else { "\n" });
            }
            out.push_str(&pad(level));
            out.push(']');
        }
        Py::Dict(pairs) => {
            if pairs.is_empty() {
                out.push_str("{}");
                return Ok(());
            }
            let mut keyed = Vec::new();
            for (k, x) in pairs {
                let key = match k {
                    Py::Str(text) => text.clone(),
                    Py::Int(_) | Py::Bool(_) | Py::None | Py::Float(_) => match k {
                        Py::Bool(b) => if *b { "true" } else { "false" }.to_string(),
                        Py::None => "null".to_string(),
                        other => py_str(other),
                    },
                    _ => return err("TypeError", "keys must be str, int, float, bool or None"),
                };
                keyed.push((key, x));
            }
            keyed.sort_by(|a, b| a.0.cmp(&b.0));
            out.push_str("{\n");
            for (i, (key, x)) in keyed.iter().enumerate() {
                out.push_str(&pad(level + 1));
                json_string(key, out);
                out.push_str(": ");
                json_dumps(x, level + 1, out)?;
                out.push_str(if i + 1 < keyed.len() { ",\n" } else { "\n" });
            }
            out.push_str(&pad(level));
            out.push('}');
        }
        other => {
            return err(
                "TypeError",
                format!(
                    "Object of type {} is not JSON serializable",
                    other.type_name()
                ),
            );
        }
    }
    Ok(())
}

// ---------------------------------------------------------------------------------------------
// The option table
// ---------------------------------------------------------------------------------------------

#[derive(Clone, Copy, PartialEq)]
enum K {
    Bool,
    Int,
    Float,
    Choice,
    Multi,
    Order,
    Text,
    Lines,
    Color,
    Entries,
}

enum D {
    B(bool),
    I(i64),
    F(f64),
    S(&'static str),
    L(&'static [&'static str]),
}

struct Spec {
    key: &'static str,
    kind: K,
    def: D,
    lo: Option<f64>,
    hi: Option<f64>,
    choices: &'static [&'static str],
    max_len: usize,
}

#[rustfmt::skip]
const SPECS: &[Spec] = &[
    Spec { key: "layout.resolution", kind: K::Choice, def: D::S("3840x2160"), lo: None, hi: None, choices: &["3840x2160", "2560x1440", "1920x1080", "1600x900", "1280x720"], max_len: 80 },
    Spec { key: "layout.icon_size", kind: K::Int, def: D::I(0), lo: Some(0.0), hi: Some(1024.0), choices: &[], max_len: 80 },
    Spec { key: "layout.tool_size", kind: K::Int, def: D::I(0), lo: Some(0.0), hi: Some(512.0), choices: &[], max_len: 80 },
    Spec { key: "layout.visible_tiles", kind: K::Int, def: D::I(0), lo: Some(0.0), hi: Some(8.0), choices: &[], max_len: 80 },
    Spec { key: "layout.scroll_arrows", kind: K::Bool, def: D::B(false), lo: None, hi: None, choices: &[], max_len: 80 },
    Spec { key: "layout.selection_scale", kind: K::Float, def: D::F(1.125), lo: Some(1.0), hi: Some(1.5), choices: &[], max_len: 80 },
    Spec { key: "layout.art_scale", kind: K::Float, def: D::F(0.84), lo: Some(0.5), hi: Some(1.0), choices: &[], max_len: 80 },
    Spec { key: "layout.art_brightness", kind: K::Float, def: D::F(0.0), lo: Some(0.0), hi: Some(1.5), choices: &[], max_len: 80 },
    Spec { key: "layout.ui_dim", kind: K::Float, def: D::F(1.0), lo: Some(0.0), hi: Some(1.0), choices: &[], max_len: 80 },
    Spec { key: "hud.accent", kind: K::Color, def: D::S(""), lo: None, hi: None, choices: &[], max_len: 80 },
    Spec { key: "hud.title", kind: K::Bool, def: D::B(true), lo: None, hi: None, choices: &[], max_len: 80 },
    Spec { key: "hud.title_text", kind: K::Text, def: D::S(""), lo: None, hi: None, choices: &[], max_len: 40 },
    Spec { key: "hud.tagline", kind: K::Bool, def: D::B(true), lo: None, hi: None, choices: &[], max_len: 80 },
    Spec { key: "hud.tagline_text", kind: K::Text, def: D::S(""), lo: None, hi: None, choices: &[], max_len: 40 },
    Spec { key: "hud.kanji", kind: K::Bool, def: D::B(true), lo: None, hi: None, choices: &[], max_len: 80 },
    Spec { key: "hud.kanji_text", kind: K::Text, def: D::S(""), lo: None, hi: None, choices: &[], max_len: 5 },
    Spec { key: "hud.hardware", kind: K::Bool, def: D::B(true), lo: None, hi: None, choices: &[], max_len: 80 },
    Spec { key: "hud.hardware_lines", kind: K::Multi, def: D::L(&["uefi", "cpu", "ram", "gpu", "nvme"]), lo: None, hi: None, choices: &["uefi", "cpu", "ram", "gpu", "nvme"], max_len: 80 },
    Spec { key: "hud.custom_lines", kind: K::Lines, def: D::L(&[]), lo: None, hi: None, choices: &[], max_len: 60 },
    Spec { key: "hud.status_line", kind: K::Bool, def: D::B(true), lo: None, hi: None, choices: &[], max_len: 80 },
    Spec { key: "hud.status_text", kind: K::Text, def: D::S("INIT_CORE_v2.6..."), lo: None, hi: None, choices: &[], max_len: 40 },
    Spec { key: "hud.decorations", kind: K::Bool, def: D::B(true), lo: None, hi: None, choices: &[], max_len: 80 },
    Spec { key: "hud.nav_bar", kind: K::Bool, def: D::B(true), lo: None, hi: None, choices: &[], max_len: 80 },
    Spec { key: "hud.scanlines", kind: K::Bool, def: D::B(true), lo: None, hi: None, choices: &[], max_len: 80 },
    Spec { key: "hud.glitch", kind: K::Bool, def: D::B(true), lo: None, hi: None, choices: &[], max_len: 80 },
    Spec { key: "hud.ghoul_overlay", kind: K::Bool, def: D::B(true), lo: None, hi: None, choices: &[], max_len: 80 },
    Spec { key: "cards.numbers", kind: K::Bool, def: D::B(true), lo: None, hi: None, choices: &[], max_len: 80 },
    Spec { key: "cards.order", kind: K::Order, def: D::L(&[]), lo: None, hi: None, choices: &["win_dev", "win_game", "cachyos", "linux", "windows", "arch"], max_len: 80 },
    Spec { key: "refind.timeout", kind: K::Int, def: D::I(10), lo: Some(-1.0), hi: Some(600.0), choices: &[], max_len: 80 },
    Spec { key: "refind.default_selection", kind: K::Text, def: D::S(""), lo: None, hi: None, choices: &[], max_len: 40 },
    Spec { key: "refind.showtools", kind: K::Multi, def: D::L(&["firmware", "reboot", "shutdown", "shell", "memtest", "gdisk", "gptsync", "netboot", "mok_tool", "fwupdate", "apple_recovery", "windows_recovery", "csr_rotate", "install", "about", "bootorder", "hidden_tags"]), lo: None, hi: None, choices: &["firmware", "reboot", "shutdown", "shell", "memtest", "about", "bootorder", "hidden_tags", "fwupdate", "install", "mok_tool", "gdisk", "gptsync", "netboot", "apple_recovery", "windows_recovery", "csr_rotate", "exit"], max_len: 80 },
    Spec { key: "refind.max_tools", kind: K::Int, def: D::I(0), lo: Some(0.0), hi: Some(18.0), choices: &[], max_len: 80 },
    Spec { key: "refind.hideui", kind: K::Multi, def: D::L(&["hints", "badges", "label"]), lo: None, hi: None, choices: &["banner", "label", "singleuser", "safemode", "hwtest", "hints", "editor", "badges"], max_len: 80 },
    Spec { key: "refind.scanfor", kind: K::Multi, def: D::L(&[]), lo: None, hi: None, choices: &["internal", "external", "optical", "netboot", "manual", "firmware", "hdbios", "biosexternal", "cd"], max_len: 80 },
    Spec { key: "refind.extra_tools", kind: K::Multi, def: D::L(&["shell", "memtest"]), lo: None, hi: None, choices: &["shell", "memtest"], max_len: 80 },
    Spec { key: "refind.enable_mouse", kind: K::Bool, def: D::B(false), lo: None, hi: None, choices: &[], max_len: 80 },
    Spec { key: "refind.enable_touch", kind: K::Bool, def: D::B(false), lo: None, hi: None, choices: &[], max_len: 80 },
    Spec { key: "input.bluetooth", kind: K::Choice, def: D::S("auto"), lo: None, hi: None, choices: &["auto", "on", "off"], max_len: 80 },
    Spec { key: "refind.dont_scan_dirs", kind: K::Text, def: D::S("EFI/refind,EFI/BOOT"), lo: None, hi: None, choices: &[], max_len: 200 },
    Spec { key: "refind.dont_scan_files", kind: K::Text, def: D::S("refind_x64.efi,BOOTX64.EFI,bootx64.efi"), lo: None, hi: None, choices: &[], max_len: 200 },
    Spec { key: "refind.max_tags", kind: K::Int, def: D::I(0), lo: Some(0.0), hi: Some(30.0), choices: &[], max_len: 80 },
    Spec { key: "entries", kind: K::Entries, def: D::L(&[]), lo: None, hi: None, choices: &[], max_len: 80 },
];

/// Menu entry card -> icon file stem.
const ENTRY_CARDS: &[(&str, &str)] = &[
    ("cachyos", "os_cachyos"),
    ("win_dev", "os_win_dev"),
    ("win_game", "os_win_game"),
    ("windows", "os_win"),
    ("linux", "os_linux"),
    ("arch", "os_arch"),
    ("ubuntu", "os_ubuntu"),
    ("debian", "os_debian"),
    ("fedora", "os_fedora"),
    ("mac", "os_mac"),
    ("other", "os_unknown"),
];
#[rustfmt::skip]
const REFIND_TOOLS: &[&str] = &["firmware", "reboot", "shutdown", "shell", "memtest", "about", "bootorder", "hidden_tags", "fwupdate", "install", "mok_tool", "gdisk", "gptsync", "netboot", "apple_recovery", "windows_recovery", "csr_rotate", "exit"];
const HARDWARE_LINES: &[&str] = &["uefi", "cpu", "ram", "gpu", "nvme"];
const NUMBERED_CARDS: &[&str] = &["win_dev", "win_game", "cachyos", "linux", "windows", "arch"];
const SUPPORTED_RESOLUTIONS: [(i64, i64); 5] = [
    (3840, 2160),
    (2560, 1440),
    (1920, 1080),
    (1600, 900),
    (1280, 720),
];
const TILE_XSPACING: i128 = 8;

fn spec_for(key: &str) -> Option<&'static Spec> {
    SPECS.iter().find(|spec| spec.key == key)
}

fn default_pairs() -> Vec<(Py, Py)> {
    SPECS
        .iter()
        .map(|spec| {
            let value = match spec.def {
                D::B(b) => Py::Bool(b),
                D::I(i) => Py::Int(i128::from(i)),
                D::F(x) => Py::Float(x),
                D::S(text) => s(text),
                D::L(items) if spec.kind == K::Multi => Py::Tuple(strs(
                    &spec
                        .choices
                        .iter()
                        .filter(|c| items.contains(c))
                        .collect::<Vec<_>>(),
                )),
                D::L(items) => Py::Tuple(strs(items)),
            };
            (s(spec.key), value)
        })
        .collect()
}

/// Python's `_SAFE_TEXT.fullmatch`: no quotes, braces, backslashes or control characters.
fn safe_text(text: &str) -> bool {
    text.chars()
        .all(|c| !matches!(c, '"' | '\\' | '{' | '}' | '\u{0}'..='\u{1f}' | '\u{7f}'))
}

fn is_slash(c: char) -> bool {
    matches!(c, '\\' | '/')
}

/// Python's `_EFI_PATH.fullmatch`.
fn is_efi_path(text: &str) -> bool {
    let n = text.chars().count();
    (2..=201).contains(&n)
        && text.chars().next().is_some_and(is_slash)
        && text
            .chars()
            .skip(1)
            .all(|c| c.is_ascii_alphanumeric() || matches!(c, '_' | '.' | '-' | '\\' | '/' | ' '))
}

/// Python's `_VOLUME.fullmatch`.
fn is_volume(text: &str) -> bool {
    (1..=64).contains(&text.chars().count())
        && text
            .chars()
            .all(|c| c.is_ascii_alphanumeric() || matches!(c, ' ' | '_' | '.' | '-'))
}

pub fn default_options() -> Result<Value, String> {
    Ok(Py::Dict(default_pairs()).to_value())
}

// ---------------------------------------------------------------------------------------------
// Colors, resolutions
// ---------------------------------------------------------------------------------------------

/// `parse_hex_color` for any value: Python formats it with `str()`.
fn parse_hex_color_py(value: &Py) -> R<[u8; 3]> {
    let text = py_str(value);
    let trimmed = py_strip(&text);
    let digits = trimmed.strip_prefix('#').unwrap_or(trimmed);
    if digits.len() == 6 && digits.bytes().all(|b| b.is_ascii_hexdigit()) {
        let channel = |i: usize| u8::from_str_radix(&digits[i..i + 2], 16).unwrap_or(0);
        return Ok([channel(0), channel(2), channel(4)]);
    }
    theme(format!("invalid color (expected #RRGGBB): {text}"))
}

pub fn parse_hex_color(value: String) -> Result<Value, String> {
    let [r, g, b] = parse_hex_color_py(&Py::Str(value))?;
    Ok(json!({"$tuple": [r, g, b]}))
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Resolution {
    pub width: i64,
    pub height: i64,
}

impl Resolution {
    fn to_py(self) -> Py {
        Py::Obj(
            "Resolution".into(),
            vec![
                ("width".into(), Py::Int(i128::from(self.width))),
                ("height".into(), Py::Int(i128::from(self.height))),
            ],
        )
    }
}

/// Parse and validate a 16:9 WIDTHxHEIGHT resolution.
pub fn parse_resolution_text(value: &str) -> R<Resolution> {
    static SHAPE: LazyLock<Regex> = LazyLock::new(|| re(r"^([1-9]\d{2,4})[xX]([1-9]\d{2,4})\z"));
    let Some(caps) = SHAPE.captures(py_strip(value)) else {
        return err("ValueError", "resolution must use WIDTHxHEIGHT");
    };
    let number = |text: &str| {
        text.chars().fold(0i64, |acc, c| {
            acc * 10 + digit_value(c).map_or(0, i64::from)
        })
    };
    let (width, height) = (number(&caps[1]), number(&caps[2]));
    if width * 9 != height * 16 {
        return err("ValueError", "resolution must have a 16:9 aspect ratio");
    }
    if !(640..=7680).contains(&width) {
        return err(
            "ValueError",
            "resolution must be between 640x360 and 7680x4320",
        );
    }
    Ok(Resolution { width, height })
}

pub fn parse_resolution(value: String) -> Result<Value, String> {
    Ok(parse_resolution_text(&value)?.to_py().to_value())
}

/// Largest supported theme resolution that fits a `width` x `height` panel (portrait is rotated).
pub fn snap_resolution_size(width: i64, height: i64) -> Option<Resolution> {
    if width <= 0 || height <= 0 {
        return None;
    }
    let (width, height) = if height > width {
        (height, width)
    } else {
        (width, height)
    };
    let to_res = |(w, h): (i64, i64)| Resolution {
        width: w,
        height: h,
    };
    let fitting = SUPPORTED_RESOLUTIONS
        .iter()
        .copied()
        .filter(|&(w, h)| w <= width && h <= height);
    fitting
        .reduce(|best, r| if r.0 > best.0 { r } else { best })
        .or(SUPPORTED_RESOLUTIONS.last().copied())
        .map(to_res)
}

pub fn snap_resolution(width: i64, height: i64) -> Result<Option<Value>, String> {
    Ok(snap_resolution_size(width, height).map(|r| r.to_py().to_value()))
}

// ---------------------------------------------------------------------------------------------
// Options
// ---------------------------------------------------------------------------------------------

fn nest_insert(node: &mut Py, parents: &[&str], leaf: &str, value: Py) -> R<()> {
    let Py::Dict(pairs) = node else {
        return match parents {
            [] => err(
                "TypeError",
                format!(
                    "'{}' object does not support item assignment",
                    node.type_name()
                ),
            ),
            _ => err(
                "AttributeError",
                format!(
                    "'{}' object has no attribute 'setdefault'",
                    node.type_name()
                ),
            ),
        };
    };
    let Some((part, rest)) = parents.split_first() else {
        dict_set(pairs, leaf, value);
        return Ok(());
    };
    if !pairs.iter().any(|(k, _)| k.as_str() == Some(part)) {
        pairs.push((s(part), Py::Dict(Vec::new())));
    }
    match pairs.iter_mut().find(|(k, _)| k.as_str() == Some(part)) {
        Some((_, child)) => nest_insert(child, rest, leaf, value),
        None => Ok(()), // INFALLIBLE: the key was inserted just above
    }
}

/// Turn {"hud.title": x} back into {"hud": {"title": x}}.
fn nest_pairs(flat: &Py) -> R<Py> {
    let Py::Dict(pairs) = flat else {
        return err(
            "AttributeError",
            format!("'{}' object has no attribute 'items'", flat.type_name()),
        );
    };
    let mut nested = Py::Dict(Vec::new());
    for (key, value) in pairs {
        let Py::Str(key) = key else {
            return err(
                "AttributeError",
                format!("'{}' object has no attribute 'split'", key.type_name()),
            );
        };
        let parts: Vec<&str> = key.split('.').collect();
        let (leaf, parents) = parts.split_last().map_or(("", &[][..]), |(l, p)| (*l, p));
        let stored = match value {
            Py::Tuple(items) => Py::List(items.clone()),
            other => other.clone(),
        };
        nest_insert(&mut nested, parents, leaf, stored)?;
    }
    Ok(nested)
}

pub fn nest_options(flat: Value) -> Result<Value, String> {
    Ok(nest_pairs(&Py::from_value(&flat))?.to_value())
}

fn upsert<T>(pairs: &mut Vec<(String, T)>, key: String, value: T) {
    match pairs.iter_mut().find(|(k, _)| *k == key) {
        Some(slot) => slot.1 = value,
        None => pairs.push((key, value)),
    }
}

fn flatten(raw: &Py, prefix: &str) -> R<Vec<(String, Py)>> {
    let Py::Dict(pairs) = raw else {
        return err(
            "AttributeError",
            format!("'{}' object has no attribute 'items'", raw.type_name()),
        );
    };
    let mut flat = Vec::new();
    for (key, value) in pairs {
        let full = format!("{prefix}{}", py_str(key));
        if value.is_dict() && spec_for(&full).is_none() {
            for (k, v) in flatten(value, &format!("{full}."))? {
                upsert(&mut flat, k, v);
            }
        } else {
            upsert(&mut flat, full, value.clone());
        }
    }
    Ok(flat)
}

fn check_entry(index: usize, entry: &Py, errors: &mut Vec<String>) -> R<Option<Py>> {
    let place = format!("entries[{index}]");
    let before = errors.len();
    if !entry.is_dict() {
        errors.push(format!("{place}: must be an object"));
        return Ok(None);
    }
    let field = |name: &str, default: &str| -> R<String> {
        Ok(entry.get(name)?.map_or_else(|| default.to_string(), py_str))
    };
    let label = py_strip(&field("label", "")?).to_string();
    let card = field("card", "other")?;
    let loader = py_strip(&field("loader", "")?).to_string();
    let volume = py_strip(&field("volume", "")?).to_string();
    let options = py_strip(&field("options", "")?).to_string();
    if label.is_empty() || label.chars().count() > 40 || !safe_text(&label) {
        errors.push(format!(
            "{place}.label: 1-40 characters, no quotes or braces"
        ));
    }
    if !ENTRY_CARDS.iter().any(|(name, _)| *name == card) {
        let names: Vec<&str> = ENTRY_CARDS.iter().map(|(name, _)| *name).collect();
        errors.push(format!("{place}.card: one of {}", names.join(", ")));
    }
    let doubled_slash = loader
        .chars()
        .zip(loader.chars().skip(1))
        .any(|(a, b)| is_slash(a) && is_slash(b));
    if !is_efi_path(&loader) || loader.contains("..") || doubled_slash {
        errors.push(format!(
            "{place}.loader: EFI path like \\EFI\\Microsoft\\Boot\\bootmgfw.efi"
        ));
    }
    if !volume.is_empty() && !is_volume(&volume) {
        errors.push(format!(
            "{place}.volume: partition GUID or label (letters, digits, - _ .)"
        ));
    }
    if !options.is_empty() && (options.chars().count() > 200 || !safe_text(&options)) {
        errors.push(format!(
            "{place}.options: up to 200 characters, no quotes or braces"
        ));
    }
    if errors.len() > before {
        return Ok(None);
    }
    let disabled = entry.get("disabled")?.is_some_and(Py::truthy);
    Ok(Some(dict_of(vec![
        ("label", Py::Str(label)),
        ("card", Py::Str(card)),
        ("loader", Py::Str(loader)),
        ("volume", Py::Str(volume)),
        ("options", Py::Str(options)),
        ("disabled", Py::Bool(disabled)),
    ])))
}

/// Check one option value: the value to keep, or the problem to report.
fn check_value(
    spec: &Spec,
    key: &str,
    value: &Py,
    errors: &mut Vec<String>,
) -> R<Result<Py, String>> {
    let choices_text = spec.choices.join(", ");
    let in_choices = |v: &Py| v.as_str().is_some_and(|t| spec.choices.contains(&t));
    let bad = |message: String| Ok(Err(message));
    match spec.kind {
        K::Bool => match value {
            Py::Bool(_) => Ok(Ok(value.clone())),
            _ => bad("must be true or false".into()),
        },
        K::Int | K::Float => {
            let number = match value {
                Py::Int(_) | Py::Big(_) => true,
                Py::Float(x) => x.is_finite(),
                _ => false,
            };
            if !number {
                return bad("must be a number".into());
            }
            let n = match (spec.kind, value) {
                (K::Int, Py::Float(x)) => {
                    let t = x.trunc();
                    if t.abs() < 1.7e38 {
                        N::I(t as i128)
                    } else {
                        N::F(t)
                    }
                }
                (K::Int, Py::Int(i)) => N::I(*i),
                (K::Float, Py::Big(big)) if big.to_f64().is_infinite() => {
                    return err("OverflowError", "int too large to convert to float");
                }
                (_, other) => N::F(other.num().map_or(f64::NAN, N::f)),
            };
            let limit = |x: f64| {
                if spec.kind == K::Int {
                    N::I(x as i128)
                } else {
                    N::F(x)
                }
            };
            let (lo, hi) = (spec.lo.map(limit), spec.hi.map(limit));
            if lo.is_some_and(|lo| n.lt(lo)) || hi.is_some_and(|hi| n.gt(hi)) {
                let (lo, hi) = (spec.lo.unwrap_or(0.0), spec.hi.unwrap_or(0.0));
                return bad(format!("must be between {} and {}", fmt_g(lo), fmt_g(hi)));
            }
            Ok(Ok(n.to_value()))
        }
        K::Choice => {
            if in_choices(value) {
                Ok(Ok(value.clone()))
            } else {
                bad(format!("must be one of {choices_text}"))
            }
        }
        K::Multi => {
            let mut value = value.clone();
            if key == "refind.hideui" && value.is_seq() && value.contains(&s("arrows"))? {
                value = Py::List(
                    value
                        .items()?
                        .into_iter()
                        .filter(|v| !py_eq(v, &s("arrows")))
                        .collect(),
                );
            }
            if !value.is_seq() || !value.items()?.iter().all(in_choices) {
                return bad(format!("must be a list with items from: {choices_text}"));
            }
            let kept: Vec<&str> = spec
                .choices
                .iter()
                .copied()
                .filter(|c| value.contains(&s(c)).unwrap_or(false))
                .collect();
            Ok(Ok(Py::Tuple(strs(&kept))))
        }
        K::Order => {
            let items = if value.is_seq() {
                value.items()?
            } else {
                Vec::new()
            };
            let distinct = items
                .iter()
                .enumerate()
                .all(|(i, a)| !items[..i].iter().any(|b| py_eq(a, b)));
            if !value.is_seq() || !items.iter().all(in_choices) || !distinct {
                return bad(format!(
                    "must be a list of distinct items from: {choices_text}"
                ));
            }
            Ok(Ok(Py::Tuple(items)))
        }
        K::Text => match value {
            Py::Str(text) if text.chars().count() <= spec.max_len && safe_text(text) => {
                Ok(Ok(value.clone()))
            }
            _ => bad(format!(
                "text up to {} characters, no quotes or braces",
                spec.max_len
            )),
        },
        K::Lines => {
            let items = if value.is_seq() {
                value.items()?
            } else {
                Vec::new()
            };
            let fits = |v: &Py| {
                v.as_str()
                    .is_some_and(|t| t.chars().count() <= spec.max_len && safe_text(t))
            };
            if !value.is_seq() || items.len() > 4 || !items.iter().all(fits) {
                return bad(format!("up to 4 lines of {} characters", spec.max_len));
            }
            Ok(Ok(Py::Tuple(items)))
        }
        K::Color => {
            if value.truthy()
                && let Err(message) = parse_hex_color_py(value)
            {
                return bad(message
                    .split_once(": ")
                    .map_or(message.clone(), |(_, m)| m.to_string()));
            }
            Ok(Ok(value.clone()))
        }
        K::Entries => {
            if !value.is_seq() || value.items()?.len() > 16 {
                return bad("must be a list of up to 16 entries".into());
            }
            let mut kept = Vec::new();
            for (i, entry) in value.items()?.iter().enumerate() {
                kept.extend(check_entry(i, entry, errors)?);
            }
            Ok(Ok(Py::Tuple(kept)))
        }
    }
}

type Validated = (Vec<(Py, Py)>, Vec<String>, Vec<String>);

/// Validate user options against the option table: (options, errors, warnings).
fn validate(raw: Option<&Py>) -> R<Validated> {
    let mut options = default_pairs();
    let (mut errors, mut warnings) = (Vec::new(), Vec::new());
    let raw = match raw {
        None | Some(Py::None) => return Ok((options, errors, warnings)),
        Some(raw) if !raw.is_dict() => {
            errors.push("configuration root must be a JSON object".to_string());
            return Ok((options, errors, warnings));
        }
        Some(raw) => raw,
    };
    for (key, value) in flatten(raw, "")? {
        if key.starts_with('_') || key == "version" || key == "theme" {
            continue;
        }
        let Some(spec) = spec_for(&key) else {
            warnings.push(format!("{key}: unknown option, ignored"));
            continue;
        };
        match check_value(spec, &key, &value, &mut errors)? {
            Ok(kept) => dict_set(&mut options, &key, kept),
            Err(problem) => errors.push(format!("{key}: {problem}")),
        }
    }
    Ok((options, errors, warnings))
}

pub fn validate_options(raw: Option<Value>) -> Result<Value, String> {
    let raw = raw.map(|v| Py::from_value(&v));
    let (options, errors, warnings) = validate(raw.as_ref())?;
    Ok(Py::Tuple(vec![
        Py::Dict(options),
        Py::List(strs(&errors)),
        Py::List(strs(&warnings)),
    ])
    .to_value())
}

/// `int(x)` where Python gets the value from `x or fallback`.
fn size_option(options: &Py, key: &str, fallback: impl FnOnce() -> R<i128>) -> R<i128> {
    match options.get(key)? {
        Some(v) if v.truthy() => py_int(v),
        _ => fallback(),
    }
}

/// The icon size rEFInd gets from 4K: `max(floor, round(base * scale / 8) * 8)`.
fn scaled_icon(scale: f64, base: f64, floor: i128) -> R<i128> {
    let eights = py_round(base * scale / 8.0)?;
    let size = eights
        .checked_mul(8)
        .ok_or_else(|| "OverflowError: int too large".to_string())?;
    Ok(size.max(floor))
}

fn number_of(v: &Py, what: &str) -> R<N> {
    v.num().ok_or_else(|| {
        format!(
            "TypeError: unsupported operand type(s) for {what}: '{}'",
            v.type_name()
        )
    })
}

/// Big/small icon sizes: explicit options, else scaled from 4K. The big size is a float when the
/// resolution's width is one.
fn icon_geometry_n(options: &Py, resolution: &Py) -> R<(N, i128)> {
    let scale = number_of(resolution.attr("height")?, "/")?.true_div(N::I(2160))?;
    let mut big = N::I(size_option(options, "layout.icon_size", || {
        scaled_icon(scale, 768.0, 64)
    })?);
    let visible = int_or_zero(options.get("layout.visible_tiles")?)?;
    if visible != 0 {
        // rEFInd shows width // (big + 8) - 1 tiles in the OS row (menu.c InitScroll)
        let width = number_of(resolution.attr("width")?, "//")?;
        let tile = width
            .floordiv(N::I(visible + 1))?
            .sub(N::I(TILE_XSPACING))?;
        big = n_max(N::I(64), n_min(N::I(1024), tile));
    }
    let small = size_option(options, "layout.tool_size", || {
        scaled_icon(scale, 240.0, 32)
    })?;
    Ok((big, small))
}

pub fn icon_geometry(options: Value, resolution: Value) -> Result<Value, String> {
    let (big, small) = icon_geometry_n(&Py::from_value(&options), &Py::from_value(&resolution))?;
    Ok(Py::Tuple(vec![big.to_value(), Py::Int(small)]).to_value())
}

/// Enabled tools in order of importance, cut to refind.max_tools (0 = all).
fn shown_tools_list(options: &Py) -> R<Vec<&'static str>> {
    let enabled = options.item("refind.showtools")?;
    let mut tools = Vec::new();
    for tool in REFIND_TOOLS {
        if enabled.contains(&s(tool))? {
            tools.push(*tool);
        }
    }
    let limit = options.item("refind.max_tools")?;
    if !limit.truthy() {
        return Ok(tools);
    }
    let Some(N::I(n)) = limit.num() else {
        return err(
            "TypeError",
            "slice indices must be integers or None or have an __index__ method",
        );
    };
    let len = tools.len() as i128;
    let keep = if n >= 0 { n.min(len) } else { (len + n).max(0) };
    tools.truncate(keep as usize);
    Ok(tools)
}

pub fn shown_tools(options: Value) -> Result<Value, String> {
    let tools = shown_tools_list(&Py::from_value(&options))?;
    Ok(Py::Tuple(strs(&tools)).to_value())
}

pub fn visible_tiles(options: Value, resolution: Value) -> Result<i64, String> {
    let (options, resolution) = (Py::from_value(&options), Py::from_value(&resolution));
    let (big, _) = icon_geometry_n(&options, &resolution)?;
    let width = number_of(resolution.attr("width")?, "//")?;
    let tiles = width
        .floordiv(N::I(TILE_XSPACING).add(big)?)?
        .sub(N::I(1))?;
    match n_max(N::I(1), tiles) {
        N::I(i) => {
            i64::try_from(i).map_err(|_| "OverflowError: int too large to convert".to_string())
        }
        N::F(_) => err("TypeError", "a float result cannot be returned as an int"),
    }
}

/// The icon sizes the original's module globals hold until `configure_geometry` changes them.
const STOCK_BIG_ICON_SIZE: i64 = 768;
const STOCK_SMALL_ICON_SIZE: i64 = 240;

fn render_conf(options: &Py, resolution: &Py, big_icon: i64, small_icon: i64) -> R<String> {
    let base = "themes/ghoul-cyber";
    let mut lines: Vec<String> = [
        format!("banner {base}/background.png"),
        "banner_scale fillscreen".into(),
        String::new(),
        format!("selection_big {base}/selection_big.png"),
        format!("selection_small {base}/selection_small.png"),
        String::new(),
        format!("big_icon_size {big_icon}"),
        format!("small_icon_size {small_icon}"),
        String::new(),
        format!("icons_dir {base}/icons"),
        String::new(),
    ]
    .into();
    let mut hideui = options.item("refind.hideui")?.items()?;
    if !options.item("layout.scroll_arrows")?.truthy() {
        hideui.push(s("arrows"));
    }
    if !hideui.is_empty() {
        lines.push(format!("hideui {}", Py::List(hideui).join(",")?));
    }
    for key in ["dont_scan_dirs", "dont_scan_files"] {
        let Py::Str(raw) = options.item(&format!("refind.{key}"))? else {
            return err("AttributeError", "object has no attribute 'split'");
        };
        let value = raw
            .split(',')
            .map(py_strip)
            .filter(|p| !p.is_empty())
            .collect::<Vec<_>>()
            .join(",");
        if !value.is_empty() {
            lines.push(format!("{key} {value}"));
        }
    }
    lines.push("dont_scan_firmware \"Shell\", \"EFI Internal Shell\"".into());
    let tools = shown_tools_list(options)?;
    if !tools.is_empty() {
        lines.push(format!("showtools {}", tools.join(", ")));
    }
    let scanfor = options.item("refind.scanfor")?;
    if scanfor.truthy() {
        lines.push(format!("scanfor {}", scanfor.join(",")?));
    }
    let max_tags = options.item("refind.max_tags")?;
    if max_tags.truthy() {
        lines.push(format!("max_tags {}", py_str(max_tags)));
    }
    if options.item("refind.enable_mouse")?.truthy() {
        lines.push("enable_mouse".into());
    }
    if options.item("refind.enable_touch")?.truthy() {
        lines.push("enable_touch".into());
    }
    let (width, height) = (
        py_str(resolution.attr("width")?),
        py_str(resolution.attr("height")?),
    );
    lines.push(String::new());
    lines.push(format!("resolution {width} {height}"));
    lines.push(format!(
        "timeout {}",
        py_str(options.item("refind.timeout")?)
    ));
    let selection = options.item("refind.default_selection")?;
    if selection.truthy() {
        lines.push(format!("default_selection \"{}\"", py_str(selection)));
    }
    for entry in options.item("entries")?.items()? {
        let label = py_str(entry.item("label")?);
        let card = entry.item("card")?;
        let icon = match card
            .as_str()
            .and_then(|c| ENTRY_CARDS.iter().find(|(name, _)| *name == c))
        {
            Some((_, icon)) => icon,
            None if py_unhashable(card) => return err("TypeError", "unhashable type"),
            None => return err("KeyError", py_repr(card)),
        };
        lines.push(String::new());
        lines.push(format!("menuentry \"{label}\" {{"));
        lines.push(format!("    icon /EFI/refind/{base}/icons/{icon}.png"));
        let volume = entry.item("volume")?;
        if volume.truthy() {
            lines.push(format!("    volume \"{}\"", py_str(volume)));
        }
        lines.push(format!("    loader {}", py_str(entry.item("loader")?)));
        let extra = entry.item("options")?;
        if extra.truthy() {
            lines.push(format!("    options \"{}\"", py_str(extra)));
        }
        if entry.item("disabled")?.truthy() {
            lines.push("    disabled".into());
        }
        lines.push("}".into());
    }
    Ok(lines.join("\n") + "\n")
}

pub fn render_theme_conf(options: Value, resolution: Value) -> Result<String, String> {
    render_theme_conf_with_icons(
        options,
        resolution,
        STOCK_BIG_ICON_SIZE,
        STOCK_SMALL_ICON_SIZE,
    )
}

/// `render_theme_conf` for a build whose icon geometry is known: the original reads `BIG_ICON_SIZE` and
/// `SMALL_ICON_SIZE` (module globals set by `configure_geometry`), a stateless port is told the two sizes.
pub fn render_theme_conf_with_icons(
    options: Value,
    resolution: Value,
    big_icon_size: i64,
    small_icon_size: i64,
) -> Result<String, String> {
    render_conf(
        &Py::from_value(&options),
        &Py::from_value(&resolution),
        big_icon_size,
        small_icon_size,
    )
}

/// Shorten `text` until `measure(text + "…")` fits `max_width`.
fn ellipsize_with(measure: impl Fn(&str) -> f64, text: &str, max_width: i64) -> String {
    let limit = max_width as f64;
    if measure(text) <= limit {
        return text.to_string();
    }
    let suffix = "…";
    let mut shortened = text.to_string();
    while !shortened.is_empty() && measure(&format!("{shortened}{suffix}")) > limit {
        shortened.pop();
    }
    shortened + suffix
}

pub fn ellipsize(draw: Value, text: String, font: Value, max_width: i64) -> Result<String, String> {
    // The original asks a Pillow `ImageDraw` for `textlength`; a JSON value has no such method.
    let (draw, _font) = (Py::from_value(&draw), Py::from_value(&font));
    draw.attr("textlength")?;
    Ok(ellipsize_with(
        |t| t.chars().count() as f64,
        &text,
        max_width,
    ))
}

pub fn hud_text_lines(hardware: Value, options: Value) -> Result<Vec<String>, String> {
    let (hardware, options) = (Py::from_value(&hardware), Py::from_value(&options));
    let text = |name: &str| -> R<String> { Ok(py_str(hardware.attr(name)?)) };
    let rows = [
        format!(
            "UEFI {} ] Secure Boot: {}",
            text("uefi_version")?,
            text("secure_boot")?
        ),
        format!("CPU: {}", text("cpu")?),
        format!("RAM: {}", text("ram")?),
        format!("GPU: {}", text("gpu")?),
        format!("NVMe: {} -- OK", text("nvme")?),
    ];
    let mut lines: Vec<Py> = Vec::new();
    if options.item("hud.hardware")?.truthy() {
        for (key, row) in HARDWARE_LINES.iter().zip(rows) {
            if options.item("hud.hardware_lines")?.contains(&s(key))? {
                lines.push(Py::Str(row));
            }
        }
    }
    lines.extend(options.item("hud.custom_lines")?.items()?);
    lines.truncate(9);
    lines
        .into_iter()
        .map(|l| match l {
            Py::Str(text) => Ok(text),
            other => err(
                "TypeError",
                format!("a '{}' line cannot be returned as str", other.type_name()),
            ),
        })
        .collect()
}

/// Menu entries first, then systems found on this PC, then the rest.
fn auto_order(options: &Py, detected: &[String]) -> R<Vec<String>> {
    let mut wanted = Vec::new();
    for entry in options.item("entries")?.items()? {
        if !entry.get("disabled")?.is_some_and(Py::truthy) {
            wanted.push(entry.item("card")?.clone());
        }
    }
    let mut order: Vec<String> = Vec::new();
    let candidates = wanted
        .iter()
        .filter_map(|c| c.as_str().map(str::to_string))
        .chain(detected.iter().cloned())
        .chain(NUMBERED_CARDS.iter().map(|c| c.to_string()));
    for card in candidates {
        if NUMBERED_CARDS.contains(&card.as_str()) && !order.contains(&card) {
            order.push(card);
        }
    }
    Ok(order)
}

pub fn auto_card_order(options: Value, detected: Option<Vec<String>>) -> Result<Value, String> {
    let order = auto_order(&Py::from_value(&options), &detected.unwrap_or_default())?;
    Ok(tuple_of(&order).to_value())
}

// ---------------------------------------------------------------------------------------------
// Hardware telemetry
// ---------------------------------------------------------------------------------------------

/// `re` with Python's `\s` (`@S@` stands for its class body).
fn pyre(pattern: &str) -> Regex {
    re(&pattern.replace("@S@", WS))
}

#[derive(Clone, Debug)]
pub struct HardwareInfo {
    pub cpu: String,
    pub ram: String,
    pub gpu: String,
    pub nvme: String,
    pub uefi_version: String,
    pub secure_boot: String,
}

impl HardwareInfo {
    fn detected(cpu: String, ram: String, gpu: String, nvme: String, secure_boot: String) -> Self {
        HardwareInfo {
            cpu,
            ram,
            gpu,
            nvme,
            uefi_version: "2.9".into(),
            secure_boot,
        }
    }

    fn to_py(&self) -> Py {
        let fields = [
            ("cpu", &self.cpu),
            ("ram", &self.ram),
            ("gpu", &self.gpu),
            ("nvme", &self.nvme),
            ("uefi_version", &self.uefi_version),
            ("secure_boot", &self.secure_boot),
        ];
        Py::Obj(
            "HardwareInfo".into(),
            fields
                .iter()
                .map(|(k, v)| (k.to_string(), Py::Str((*v).clone())))
                .collect(),
        )
    }
}

fn storage_size(value: &Big) -> R<String> {
    let size = value.to_f64();
    for (unit, divisor) in [("TB", 12), ("GB", 9)] {
        let divisor = 10f64.powi(divisor);
        if value.cmp(&Big::from_i128(divisor as i128)).is_ge() {
            return Ok(format!("{} {unit}", py_round_big(size / divisor)?.to_dec()));
        }
    }
    Ok(format!("{} MB", py_round_big(size / 1e6)?.to_dec()))
}

/// The largest of the sizes, if any.
fn largest(sizes: &[Big]) -> Option<&Big> {
    sizes
        .iter()
        .fold(None, |best: Option<&Big>, size| match best {
            Some(b) if size.cmp(b).is_le() => Some(b),
            _ => Some(size),
        })
}

/// `_as_list`: None is empty, a list stays, any other value is one item.
fn as_list(value: Option<&Py>) -> Vec<Py> {
    match value {
        None | Some(Py::None) => Vec::new(),
        Some(Py::List(items)) => items.clone(),
        Some(other) => vec![other.clone()],
    }
}

fn windows_cim(payload: &str) -> R<HardwareInfo> {
    let data = match json_loads(payload) {
        Ok(data) => data,
        Err(JsonError::Decode(message)) => {
            return theme(format!("invalid Windows hardware JSON: {message}"));
        }
        Err(JsonError::Recursion) => {
            return err("RecursionError", "maximum recursion depth exceeded");
        }
    };
    let memory = as_list(data.get("Memory")?);
    let mut capacity = Big::default();
    for item in &memory {
        capacity = capacity.add(&big_or_zero(item.get("Capacity")?)?);
    }
    let mut ddr = "DDR";
    for item in &memory {
        let name = match big_or_zero(item.get("SMBIOSMemoryType")?)?.to_i128() {
            Some(20) => "DDR",
            Some(21) => "DDR2",
            Some(24) => "DDR3",
            Some(26) => "DDR4",
            Some(34) => "DDR5",
            _ => continue,
        };
        ddr = name;
        break;
    }
    let mut speeds = Vec::new();
    for item in &memory {
        speeds.push(big_or_zero(item.get("Speed")?)?);
    }
    let speed = largest(&speeds).cloned().unwrap_or_default();
    let mut ram_parts = vec![if capacity.is_zero() {
        "UNKNOWN".into()
    } else {
        format!(
            "{} GB",
            py_round_big(capacity.to_f64_div_pow2(30))?.to_dec()
        )
    }];
    ram_parts.push(ddr.into());
    if !speed.is_zero() {
        ram_parts.push(format!("{} MT/s", speed.to_dec()));
    }
    let text_of =
        |item: &Py, key: &str| -> R<String> { Ok(item.get(key)?.map_or_else(String::new, py_str)) };
    let mut gpu_names: Vec<String> = Vec::new();
    for item in as_list(data.get("Gpu")?) {
        let name = py_strip(&text_of(&item, "Name")?).to_string();
        if !name.is_empty() && !gpu_names.contains(&name) {
            gpu_names.push(name);
        }
    }
    let mut nvme_sizes = Vec::new();
    for item in as_list(data.get("Disk")?) {
        let parts = [
            text_of(&item, "Model")?,
            text_of(&item, "InterfaceType")?,
            text_of(&item, "PNPDeviceID")?,
        ];
        if casefold(&parts.join(" ")).contains("nvme") {
            nvme_sizes.push(big_or_zero(item.get("Size")?)?);
        }
    }
    let secure_boot = match data.get("SecureBoot")? {
        Some(v) if py_unhashable(v) => {
            return err("TypeError", format!("unhashable type: '{}'", v.type_name()));
        }
        Some(v) if py_eq(v, &Py::Bool(true)) => "ON",
        Some(v) if py_eq(v, &Py::Bool(false)) => "OFF",
        _ => "UNKNOWN",
    };
    let cpu = data
        .get("Cpu")?
        .filter(|v| v.truthy())
        .map_or_else(|| "UNKNOWN".to_string(), py_str);
    let gpu = if gpu_names.is_empty() {
        "UNKNOWN".to_string()
    } else {
        gpu_names.join(" / ")
    };
    let nvme = largest(&nvme_sizes).map_or_else(|| Ok("UNKNOWN".to_string()), storage_size)?;
    Ok(HardwareInfo::detected(
        py_strip(&cpu).to_string(),
        ram_parts.join(" "),
        gpu,
        nvme,
        secure_boot.into(),
    ))
}

pub fn parse_windows_cim(payload: String) -> Result<Value, String> {
    Ok(windows_cim(&payload)?.to_py().to_value())
}

/// The block devices of an lsblk document, children after their parent, nine levels deep at most.
fn flatten_block_devices<'a>(devices: &'a Py, depth: usize, out: &mut Vec<&'a Py>) {
    let Py::List(items) = devices else { return };
    if depth > 16 {
        return;
    }
    for device in items.iter().filter(|d| d.is_dict()) {
        out.push(device);
        if let Ok(Some(children)) = device.get("children") {
            flatten_block_devices(children, depth + 1, out);
        }
    }
}

fn text_of(value: Option<&Py>) -> R<&str> {
    match value {
        None => Ok(""),
        Some(Py::Str(text)) => Ok(text),
        Some(other) => err(
            "TypeError",
            format!(
                "expected string or bytes-like object, got '{}'",
                other.type_name()
            ),
        ),
    }
}

fn is_caught(error: &str) -> bool {
    error.starts_with("ValueError") || error.starts_with("TypeError")
}

fn linux_telemetry(outputs: &Py, files: &Py) -> R<HardwareInfo> {
    static CPU: LazyLock<Regex> =
        LazyLock::new(|| pyre(r"(?mi)^(?:Model name|Nazwa modelu)[@S@]*:[@S@]*(.+)$"));
    static MEM: LazyLock<Regex> = LazyLock::new(|| pyre(r"(?m)^MemTotal:[@S@]*(\d+)[@S@]+kB"));
    static DMI_SIZE: LazyLock<Regex> =
        LazyLock::new(|| pyre(r"(?mi)^[@S@]*Size:[@S@]*(\d+)[@S@]*(MB|GB|GiB|MiB)"));
    static DMI_TYPE: LazyLock<Regex> = LazyLock::new(|| pyre(r"(?mi)^[@S@]*Type:[@S@]*(DDR\d*)"));
    static DMI_SPEED: LazyLock<Regex> = LazyLock::new(|| {
        pyre(r"(?mi)^[@S@]*(?:Configured Memory Speed|Speed):[@S@]*(\d+)[@S@]*MT/s")
    });
    static GPU: LazyLock<Regex> = LazyLock::new(|| re(r"(?i)\b(?:VGA|3D|Display)\b"));
    let mut cpu_match = CPU.captures(text_of(outputs.get("lscpu")?)?);
    if cpu_match.is_none() {
        cpu_match = CPU.captures(text_of(files.get("/proc/cpuinfo")?)?);
    }
    let cpu = cpu_match.map_or("UNKNOWN", |m| py_strip(m.get(1).map_or("", |g| g.as_str())));
    let mem_match = MEM.captures(text_of(files.get("/proc/meminfo")?)?);
    let dmi = text_of(outputs.get("dmidecode")?)?;
    let mut dmi_total: Option<Big> = None;
    for m in DMI_SIZE.captures_iter(dmi) {
        let factor = if m[2].to_uppercase().contains('G') {
            1024
        } else {
            1
        };
        let size = parse_int_str(&m[1])?.mul_small(factor);
        dmi_total = Some(dmi_total.map_or(size.clone(), |total| total.add(&size)));
    }
    let memory_gb = match (dmi_total, mem_match) {
        (Some(total), _) => py_round_big(total.to_f64_div_pow2(10))?,
        (None, Some(m)) => py_round_big(parse_int_str(&m[1])?.to_f64_div_pow2(20))?,
        (None, None) => Big::default(),
    };
    let mut ram_parts = vec![if memory_gb.is_zero() {
        "UNKNOWN".into()
    } else {
        format!("{} GB", memory_gb.to_dec())
    }];
    if let Some(m) = DMI_TYPE.captures(dmi) {
        ram_parts.push(m[1].to_uppercase());
    }
    if let Some(m) = DMI_SPEED.captures(dmi) {
        ram_parts.push(format!("{} MT/s", &m[1]));
    }
    let mut gpu_names: Vec<String> = Vec::new();
    let lspci = match outputs.get("lspci")? {
        None => "",
        Some(Py::Str(text)) => text,
        Some(other) => {
            return err(
                "AttributeError",
                format!(
                    "'{}' object has no attribute 'splitlines'",
                    other.type_name()
                ),
            );
        }
    };
    for line in py_splitlines(lspci).into_iter().filter(|l| GPU.is_match(l)) {
        let name = py_strip(line.split_once(": ").map_or(line, |(_, rest)| rest)).to_string();
        if !gpu_names.contains(&name) {
            gpu_names.push(name);
        }
    }
    let mut nvme_sizes: Vec<Big> = Vec::new();
    let lsblk = outputs.get("lsblk")?.cloned().unwrap_or_else(|| s("{}"));
    let parsed = match &lsblk {
        Py::Str(text) => match json_loads(text) {
            Ok(doc) => Some(doc),
            Err(JsonError::Decode(_)) => None,
            Err(JsonError::Recursion) => {
                return err("RecursionError", "maximum recursion depth exceeded");
            }
        },
        _ => None, // json.loads(non-str) is a TypeError, which the original swallows
    };
    if let Some(doc) = parsed {
        let blockdevices = doc
            .get("blockdevices")?
            .cloned()
            .unwrap_or(Py::List(Vec::new()));
        let mut devices = Vec::new();
        flatten_block_devices(&blockdevices, 0, &mut devices);
        for item in devices {
            let text =
                |key: &str| -> R<String> { Ok(item.get(key)?.map_or_else(String::new, py_str)) };
            let (name, transport) = (text("name")?, text("tran")?);
            if casefold(&text("type")?) == "disk"
                && (casefold(&name).contains("nvme") || casefold(&transport) == "nvme")
            {
                match big_or_zero(item.get("size")?) {
                    Ok(size) => nvme_sizes.push(size),
                    Err(e) if is_caught(&e) => break,
                    Err(e) => return Err(e),
                }
            }
        }
    }
    let mokutil = match outputs.get("mokutil")? {
        None => String::new(),
        Some(Py::Str(text)) => casefold(text),
        Some(other) => {
            return err(
                "AttributeError",
                format!("'{}' object has no attribute 'casefold'", other.type_name()),
            );
        }
    };
    let mut secure_boot = "UNKNOWN";
    if mokutil.contains("enabled") {
        secure_boot = "ON";
    } else if mokutil.contains("disabled") {
        secure_boot = "OFF";
    } else if let Py::Dict(pairs) = files {
        for (path, raw) in pairs {
            if path.as_str().is_some_and(|p| p.contains("SecureBoot-")) && raw.truthy() {
                let Py::Str(raw) = raw else {
                    return err("TypeError", "ord() expected string of length 1");
                };
                secure_boot = if raw.chars().last().is_some_and(|c| c != '\0') {
                    "ON"
                } else {
                    "OFF"
                };
                break;
            }
        }
    }
    let gpu = if gpu_names.is_empty() {
        "UNKNOWN".to_string()
    } else {
        gpu_names.join(" / ")
    };
    let nvme = largest(&nvme_sizes).map_or_else(|| Ok("UNKNOWN".to_string()), storage_size)?;
    Ok(HardwareInfo::detected(
        cpu.to_string(),
        ram_parts.join(" "),
        gpu,
        nvme,
        secure_boot.into(),
    ))
}

pub fn parse_linux_telemetry(outputs: Value, files: Value) -> Result<Value, String> {
    Ok(
        linux_telemetry(&Py::from_value(&outputs), &Py::from_value(&files))?
            .to_py()
            .to_value(),
    )
}

pub fn apply_hardware_overrides(info: Value, overrides: Value) -> Result<Value, String> {
    let (info, overrides) = (Py::from_value(&info), Py::from_value(&overrides));
    let choice = overrides.attr("secure_boot")?;
    let secure_boot = if py_eq(choice, &s("auto")) {
        info.attr("secure_boot")?.clone()
    } else if let Py::Str(text) = choice {
        Py::Str(text.to_uppercase())
    } else {
        return err(
            "AttributeError",
            format!("'{}' object has no attribute 'upper'", choice.type_name()),
        );
    };
    let pick = |name: &str| -> R<Py> {
        let over = overrides.attr(name)?;
        Ok(if over.truthy() {
            over.clone()
        } else {
            info.attr(name)?.clone()
        })
    };
    let (cpu, ram, gpu, nvme) = (pick("cpu")?, pick("ram")?, pick("gpu")?, pick("nvme")?);
    let uefi_version = overrides.attr("uefi_version")?.clone();
    if !matches!(&info, Py::Obj(name, _) if name == "HardwareInfo") {
        return err(
            "TypeError",
            "replace() should be called on dataclass instances",
        );
    }
    let fields = [
        ("cpu", cpu),
        ("ram", ram),
        ("gpu", gpu),
        ("nvme", nvme),
        ("uefi_version", uefi_version),
        ("secure_boot", secure_boot),
    ];
    Ok(Py::Obj(
        "HardwareInfo".into(),
        fields
            .into_iter()
            .map(|(k, v)| (k.to_string(), v))
            .collect(),
    )
    .to_value())
}

// ---------------------------------------------------------------------------------------------
// Input devices
// ---------------------------------------------------------------------------------------------

#[derive(Clone, Debug, Default, PartialEq)]
pub struct InputDevices {
    pub bluetooth: Vec<String>,
    pub wired_keyboard: bool,
}

impl InputDevices {
    fn to_py(&self) -> Py {
        Py::Obj(
            "InputDevices".into(),
            vec![
                ("bluetooth".into(), tuple_of(&self.bluetooth)),
                ("wired_keyboard".into(), Py::Bool(self.wired_keyboard)),
            ],
        )
    }
}

/// Bit `bit` of the number written in hexadecimal in `hex`.
fn hex_bit(hex: &str, bit: usize) -> bool {
    hex.chars()
        .rev()
        .nth(bit / 4)
        .and_then(|c| c.to_digit(16))
        .is_some_and(|nibble| nibble >> (bit % 4) & 1 == 1)
}

/// True if `B: KEY=` has the letter keys (media-key-only devices lack them).
fn has_letter_keys(block: &str) -> R<bool> {
    static KEYS: LazyLock<Regex> = LazyLock::new(|| re(r"(?m)^B: KEY=([0-9a-fA-F ]+)$"));
    let Some(keys) = KEYS.captures(block) else {
        return Ok(false);
    };
    let hex = keys[1].replace(' ', "");
    if hex.is_empty() {
        return err("ValueError", "invalid literal for int() with base 16: ''");
    }
    Ok((16..26).chain(30..39).all(|code| hex_bit(&hex, code)))
}

/// Read /proc/bus/input/devices (Bus=0005 is Bluetooth).
pub fn linux_input_devices(text: &str) -> R<InputDevices> {
    static SPLIT: LazyLock<Regex> = LazyLock::new(|| pyre(r"\n[@S@]*\n"));
    static PHYS: LazyLock<Regex> = LazyLock::new(|| re(r"(?m)^P: Phys=(.*?)(?:/input\d+)?$"));
    static MOUSE: LazyLock<Regex> = LazyLock::new(|| re(r"(?m)^H: Handlers=.*\bmouse\d"));
    static BUS: LazyLock<Regex> = LazyLock::new(|| re(r"(?m)^I:.*\bBus=([0-9a-fA-F]{4})"));
    static NAME: LazyLock<Regex> = LazyLock::new(|| re(r#"(?m)^N: Name="(.*)""#));
    static HANDLERS: LazyLock<Regex> = LazyLock::new(|| re(r"(?m)^H: Handlers=(.*)$"));
    static EV: LazyLock<Regex> = LazyLock::new(|| re(r"(?m)^B: EV=([0-9a-fA-F]+)"));
    static SYSFS: LazyLock<Regex> = LazyLock::new(|| re(r"(?m)^S: Sysfs=(.*)$"));
    let blocks: Vec<&str> = SPLIT
        .split(text)
        .filter(|b| !py_strip(b).is_empty())
        .collect();
    let phys_of = |block: &str| {
        PHYS.captures(block)
            .map_or("", |m| m.get(1).map_or("", |g| g.as_str()))
            .to_string()
    };
    // A USB mouse or receiver often has an extra keyboard interface on the same USB port
    let mouse_ports: Vec<String> = blocks
        .iter()
        .filter(|b| MOUSE.is_match(b))
        .map(|b| phys_of(b))
        .filter(|p| !p.is_empty())
        .collect();
    let mut found = InputDevices::default();
    for block in blocks {
        let (Some(bus), Some(handlers)) = (BUS.captures(block), HANDLERS.captures(block)) else {
            continue;
        };
        let kinds = py_split_ws(&handlers[1]);
        let mut label = NAME
            .captures(block)
            .map_or(String::new(), |m| py_strip(&m[1]).to_string());
        let mut keyboard =
            kinds.contains(&"kbd") && EV.captures(block).is_some_and(|ev| hex_bit(&ev[1], 20));
        if keyboard {
            keyboard = has_letter_keys(block)? && !label.ends_with("(AVRCP)");
        }
        let mouse = kinds.iter().any(|k| k.starts_with("mouse"));
        if !(keyboard || mouse) {
            continue;
        }
        let bus = &bus[1];
        if bus == "0005" {
            if label.is_empty() {
                label = if keyboard { "keyboard" } else { "mouse" }.into();
            }
            if !found.bluetooth.contains(&label) {
                found.bluetooth.push(label);
            }
        } else if keyboard && bus != "0006" {
            if SYSFS
                .captures(block)
                .is_some_and(|m| m[1].starts_with("/devices/virtual/"))
            {
                continue; // uinput and the like: software, not a keyboard on the desk
            }
            // a USB keyboard with a touchpad looks like a receiver's boot keyboard: read as no keyboard
            if bus == "0003" && mouse_ports.contains(&phys_of(block)) {
                continue;
            }
            found.wired_keyboard = true;
        }
    }
    Ok(found)
}

pub fn parse_linux_input_devices(text: String) -> Result<Value, String> {
    Ok(linux_input_devices(&text)?.to_py().to_value())
}

/// Read the output of the Windows input script (class|instance id|name|container id).
pub fn windows_input_devices(text: &str) -> InputDevices {
    static USB_ID: LazyLock<Regex> = LazyLock::new(|| re(r"VID_[0-9A-F]{4}&PID_[0-9A-F]{4}"));
    const BLUETOOTH_IDS: [&str; 4] = ["BTHENUM\\", "BTHLE", "{00001124-", "{00001812-"];
    const VIRTUAL_IDS: [&str; 4] = ["ROOT\\", "SWD\\", "TERMINPUT_BUS\\", "VMBUS\\"];
    const GENERIC_BOX: &str = "00000000-0000-0000-ffff-ffffffffffff";
    let mut bluetooth: Vec<String> = Vec::new();
    let mut keyboards: Vec<(String, String)> = Vec::new();
    let (mut mouse_containers, mut mouse_usb_ids): (Vec<String>, Vec<String>) =
        (Vec::new(), Vec::new());
    for line in py_splitlines(text) {
        let parts: Vec<&str> = py_strip(line).split('|').collect();
        if parts.len() < 3 {
            continue;
        }
        let kind = casefold(py_strip(parts[0]));
        let instance = py_strip(parts[1]).to_uppercase();
        let mut container = if parts.len() > 3 {
            casefold(py_strip(parts[parts.len() - 1]))
        } else {
            String::new()
        };
        if container.trim_matches(['{', '}', '0', '-']).is_empty()
            || container.trim_matches(['{', '}']) == GENERIC_BOX
        {
            container.clear(); // all-zero or "non-removable" ids are shared by unrelated devices
        }
        if kind != "keyboard" && kind != "mouse" {
            continue;
        }
        if BLUETOOTH_IDS.iter().any(|marker| instance.contains(marker)) {
            let label = format!("Bluetooth {kind}");
            if !bluetooth.contains(&label) {
                bluetooth.push(label);
            }
        } else if !VIRTUAL_IDS
            .iter()
            .any(|prefix| instance.starts_with(prefix))
        {
            if kind == "keyboard" {
                keyboards.push((instance, container));
            } else {
                mouse_containers.push(container);
                if let Some(id) = USB_ID.find(&instance) {
                    mouse_usb_ids.push(id.as_str().to_string());
                }
            }
        }
    }
    mouse_containers.retain(|c| !c.is_empty());
    // a mouse's extra keyboard collection shares its container, or is another interface of its VID/PID
    let is_mouse_interface = |instance: &str, container: &str| {
        if mouse_containers.iter().any(|c| c == container) {
            return true;
        }
        let composite = instance.contains("&MI_") || instance.contains("&COL");
        composite
            && USB_ID
                .find(instance)
                .is_some_and(|id| mouse_usb_ids.iter().any(|m| m == id.as_str()))
    };
    let wired_keyboard = keyboards
        .iter()
        .any(|(instance, container)| !is_mouse_interface(instance, container));
    InputDevices {
        bluetooth,
        wired_keyboard,
    }
}

pub fn parse_windows_input_devices(text: String) -> Result<Value, String> {
    Ok(windows_input_devices(&text).to_py().to_value())
}

fn set_item(dict: &mut Py, key: &str, value: Py) {
    if let Py::Dict(pairs) = dict {
        dict_set(pairs, key, value);
    }
}

/// Options for rEFInd that work without the Bluetooth keyboard, plus notes.
fn bluetooth_policy(options: &Py, mode: &str, devices: Option<&Py>) -> R<(Py, Vec<String>)> {
    let mut adjusted = Py::Dict(py_dict(options)?);
    let mut notes: Vec<String> = Vec::new();
    let found = match devices {
        Some(d) if d.truthy() => d.attr("bluetooth")?.clone(),
        _ => Py::Tuple(Vec::new()),
    };
    if mode == "off" {
        return Ok((adjusted, notes));
    }
    if mode == "auto" && devices.is_none() {
        notes.push(
            [
                "could not list the keyboards and mice of this PC - use --bluetooth on ",
                "(or input.bluetooth \"on\" in the configuration) if it has only ",
                "Bluetooth input",
            ]
            .concat(),
        );
    }
    if found.truthy() {
        notes.push(
            [
                "Bluetooth input found (",
                &found.join(", ")?,
                ") - it starts working only once ",
                "Windows/Linux is running, not in the boot menu",
            ]
            .concat(),
        );
    }
    let only_bluetooth = match devices {
        Some(d) if found.truthy() => !d.attr("wired_keyboard")?.truthy(),
        _ => false,
    };
    if mode != "on" && !only_bluetooth {
        if found.truthy() {
            notes.push(
                "use the built-in or a USB keyboard to pick a system in the boot menu".into(),
            );
        }
        return Ok((adjusted, notes));
    }
    if py_eq(adjusted.item("refind.timeout")?, &Py::Int(0)) {
        set_item(&mut adjusted, "refind.timeout", Py::Int(10));
    }
    if !adjusted.item("refind.default_selection")?.truthy() {
        set_item(&mut adjusted, "refind.default_selection", s("+"));
    }
    let timeout = adjusted.item("refind.timeout")?.clone();
    let immediately = number_of(&timeout, "<")?.lt(N::I(0));
    let when = if immediately {
        "immediately".to_string()
    } else {
        format!("after {} s", py_str(&timeout))
    };
    notes.push(
        [
            "boot menu set up for a Bluetooth-only PC: it starts the last used system ",
            &when,
            " without a key press. To pick another system plug in any USB keyboard ",
            "(a keyboard's USB receiver/dongle works too)",
        ]
        .concat(),
    );
    // Say it on the boot screen too: a keyboard that "does nothing" there looks broken otherwise.
    let hint = format!(
        "BT INPUT: OFFLINE PRE-BOOT // {}",
        if immediately {
            "AUTO-BOOT".to_string()
        } else {
            format!("AUTO-BOOT {}s", py_str(&timeout))
        }
    );
    let mut custom = adjusted.item("hud.custom_lines")?.items()?;
    if custom.iter().any(|c| py_eq(c, &s(&hint))) {
    } else if custom.len() < 4 {
        custom.push(Py::Str(hint));
        set_item(&mut adjusted, "hud.custom_lines", Py::Tuple(custom));
    } else {
        notes.push(
            [
                "boot-screen hint skipped: hud.custom_lines already has 4 lines ",
                &format!("(free one to show \"{hint}\")"),
            ]
            .concat(),
        );
    }
    Ok((adjusted, notes))
}

pub fn apply_bluetooth_policy(
    options: Value,
    mode: String,
    devices: Option<Value>,
) -> Result<Value, String> {
    let devices = devices
        .map(|d| Py::from_value(&d))
        .filter(|d| !matches!(d, Py::None));
    let (adjusted, notes) = bluetooth_policy(&Py::from_value(&options), &mode, devices.as_ref())?;
    Ok(Py::Tuple(vec![adjusted, Py::List(strs(&notes))]).to_value())
}

// ---------------------------------------------------------------------------------------------
// Boot entries
// ---------------------------------------------------------------------------------------------

#[derive(Clone, Debug, Default)]
pub struct BootEntry {
    pub bootnum: String,
    pub label: String,
    pub partuuid: String,
    pub loader_path: String,
}

impl BootEntry {
    fn to_py(&self) -> Py {
        let text = |t: &str| Py::Str(t.to_string());
        Py::Obj(
            "BootEntry".into(),
            vec![
                ("bootnum".into(), text(&self.bootnum)),
                ("label".into(), text(&self.label)),
                ("partuuid".into(), text(&self.partuuid)),
                ("loader_path".into(), text(&self.loader_path)),
                ("device".into(), text("")),
                ("fs_label".into(), text("")),
                ("part_label".into(), text("")),
                ("size".into(), text("")),
                ("mount_points".into(), Py::Tuple(Vec::new())),
            ],
        )
    }
}

/// Parse GPT file-loader entries from `efibootmgr -v`.
pub fn efibootmgr_entries(text: &str) -> R<Vec<BootEntry>> {
    static BOOT_LINE: LazyLock<Regex> = LazyLock::new(|| {
        pyre(concat!(
            r"(?i)^Boot(?P<num>[0-9A-Fa-f]{4})\*?[@S@]+(?P<label>.*?)[@S@]+HD\(\d+,GPT,",
            r"(?P<guid>[0-9A-Fa-f-]+),[^)]*\).*?(?:(?:/|/\\|\\)?File\()?",
            r"(?P<path>\\(?:[^@S@()]*?\.(?:efi|bin|img|elf)|[^@S@()]+))"
        ))
    });
    let entries: Vec<BootEntry> = py_splitlines(text)
        .into_iter()
        .filter_map(|line| BOOT_LINE.captures(line))
        .map(|m| {
            let path = &m["path"];
            BootEntry {
                bootnum: m["num"].to_uppercase(),
                label: py_strip(&m["label"]).to_string(),
                partuuid: m["guid"].to_lowercase(),
                loader_path: path.strip_suffix(')').unwrap_or(path).to_string(),
            }
        })
        .collect();
    if entries.is_empty() {
        return theme(
            "efibootmgr did not expose any GPT file-loader entries; confirm that Linux was booted in UEFI mode",
        );
    }
    Ok(entries)
}

pub fn parse_efibootmgr(text: String) -> Result<Vec<Value>, String> {
    Ok(efibootmgr_entries(&text)?
        .iter()
        .map(|e| e.to_py().to_value())
        .collect())
}

/// Flatten lsblk JSON and index partitions by lowercase PARTUUID.
fn lsblk_devices(text: &str) -> R<Py> {
    let payload = match json_loads(text) {
        Ok(payload) => payload,
        Err(JsonError::Decode(message)) => return theme(format!("invalid lsblk JSON: {message}")),
        Err(JsonError::Recursion) => {
            return theme("invalid lsblk JSON: maximum recursion depth exceeded");
        }
    };
    if !payload.is_dict() {
        return theme("invalid lsblk JSON: expected an object with blockdevices");
    }
    let blockdevices = payload
        .get("blockdevices")?
        .cloned()
        .unwrap_or(Py::List(Vec::new()));
    let mut found = Vec::new();
    flatten_block_devices(&blockdevices, 0, &mut found);
    let mut devices: Vec<(String, Py)> = Vec::new();
    for item in found {
        let raw = item
            .get("partuuid")?
            .filter(|v| v.truthy())
            .map_or_else(String::new, py_str);
        let partuuid = casefold(py_strip(&raw));
        if !partuuid.is_empty() {
            upsert(&mut devices, partuuid, item.clone());
        }
    }
    Ok(Py::Dict(
        devices.into_iter().map(|(k, v)| (Py::Str(k), v)).collect(),
    ))
}

pub fn parse_lsblk(text: String) -> Result<Value, String> {
    Ok(lsblk_devices(&text)?.to_value())
}

fn mount_points(item: &Py) -> R<Vec<String>> {
    let raw = item.get("mountpoints")?;
    let values: Vec<Py> = match raw {
        Some(Py::List(items)) => items.clone(),
        Some(other) if other.truthy() => vec![other.clone()],
        _ => match item.get("mountpoint")? {
            Some(single) if single.truthy() => vec![single.clone()],
            _ => Vec::new(),
        },
    };
    Ok(values.iter().filter(|v| v.truthy()).map(py_str).collect())
}

/// `str(item.get(a) or item.get(b) or "")`.
fn first_text(item: &Py, keys: &[&str]) -> R<String> {
    for key in keys {
        if let Some(v) = item.get(key)?.filter(|v| v.truthy()) {
            return Ok(py_str(v));
        }
    }
    Ok(String::new())
}

pub fn enrich_boot_entries(entries: Value, devices: Value) -> Result<Vec<Value>, String> {
    let devices = Py::from_value(&devices);
    let mut enriched = Vec::new();
    for entry in Py::from_value(&entries).items()? {
        if !devices.is_dict() {
            return err(
                "AttributeError",
                format!("'{}' object has no attribute 'get'", devices.type_name()),
            );
        }
        let partuuid = match entry.attr("partuuid")? {
            Py::Str(text) => casefold(text),
            other => {
                return err(
                    "AttributeError",
                    format!("'{}' object has no attribute 'casefold'", other.type_name()),
                );
            }
        };
        let item = devices
            .get(&partuuid)?
            .cloned()
            .unwrap_or(Py::Dict(Vec::new()));
        let device = first_text(&item, &["path", "name"])?;
        let fs_label = first_text(&item, &["label"])?;
        let part_label = first_text(&item, &["partlabel"])?;
        let size = first_text(&item, &["size"])?;
        let mounts = mount_points(&item)?;
        if !matches!(&entry, Py::Obj(name, _) if name == "BootEntry") {
            return err(
                "TypeError",
                "replace() should be called on dataclass instances",
            );
        }
        let kept =
            |name: &str| -> R<(String, Py)> { Ok((name.to_string(), entry.attr(name)?.clone())) };
        let attrs = vec![
            kept("bootnum")?,
            kept("label")?,
            kept("partuuid")?,
            kept("loader_path")?,
            ("device".into(), Py::Str(device)),
            ("fs_label".into(), Py::Str(fs_label)),
            ("part_label".into(), Py::Str(part_label)),
            ("size".into(), Py::Str(size)),
            ("mount_points".into(), tuple_of(&mounts)),
        ];
        enriched.push(Py::Obj("BootEntry".into(), attrs).to_value());
    }
    Ok(enriched)
}

/// Python 3.12's `ntpath.splitroot`: (drive, root, rest).
fn win_splitroot(path: &str) -> (String, String, String) {
    let norm: Vec<char> = path.replace('/', "\\").chars().collect();
    let orig: Vec<char> = path.chars().collect();
    let take = |a: usize, b: usize| {
        orig[a.min(orig.len())..b.min(orig.len())]
            .iter()
            .collect::<String>()
    };
    if norm.first() == Some(&'\\') {
        if norm.get(1) == Some(&'\\') {
            let head: String = norm.iter().take(8).collect();
            let start = if head.to_uppercase() == "\\\\?\\UNC\\" {
                8
            } else {
                2
            };
            let find = |from: usize| {
                norm.iter()
                    .skip(from)
                    .position(|c| *c == '\\')
                    .map(|p| p + from)
            };
            let Some(index) = find(start) else {
                return (path.to_string(), String::new(), String::new());
            };
            let Some(index2) = find(index + 1) else {
                return (path.to_string(), String::new(), String::new());
            };
            return (
                take(0, index2),
                take(index2, index2 + 1),
                take(index2 + 1, orig.len()),
            );
        }
        return (String::new(), take(0, 1), take(1, orig.len()));
    }
    if norm.get(1) == Some(&':') {
        if norm.get(2) == Some(&'\\') {
            return (take(0, 2), take(2, 3), take(3, orig.len()));
        }
        return (take(0, 2), String::new(), take(2, orig.len()));
    }
    (String::new(), String::new(), path.to_string())
}

pub fn icon_path_for_loader(loader_path: String) -> Result<String, String> {
    let unsafe_path = || theme(format!("loader path is unsafe: {}", str_repr(&loader_path)));
    if loader_path.contains('\0') {
        return unsafe_path();
    }
    let (_, _, rest) = win_splitroot(&loader_path.replace('/', "\\"));
    if rest.split('\\').any(|part| part == "..") || !loader_path.starts_with(['\\', '/']) {
        return unsafe_path();
    }
    if casefold(&loader_path).ends_with(".efi") {
        let keep = loader_path.chars().count().saturating_sub(4);
        return Ok(loader_path.chars().take(keep).collect::<String>() + ".png");
    }
    Ok(loader_path + ".png")
}

// ---------------------------------------------------------------------------------------------
// Files and listings
// ---------------------------------------------------------------------------------------------

const MANAGED_BEGIN: &str = "# BEGIN ghoul-cyber managed theme";
const MANAGED_INCLUDE: &str = "include themes/ghoul-cyber/theme.conf";
const MANAGED_END: &str = "# END ghoul-cyber managed theme";

/// Append one idempotent managed include block while preserving encoding.
pub fn update_managed_config(raw: Vec<u8>) -> Result<Vec<u8>, String> {
    static BLOCK: LazyLock<Regex> = LazyLock::new(|| {
        re(&format!(
            r"(?ms)^[ \t]*{}\r?\n.*?^[ \t]*{}[ \t]*(?:\r?\n)?",
            regex::escape(MANAGED_BEGIN),
            regex::escape(MANAGED_END)
        ))
    });
    let bom: &[u8] = if raw.starts_with(b"\xef\xbb\xbf") {
        b"\xef\xbb\xbf"
    } else {
        b""
    };
    let Ok(body) = String::from_utf8(raw[bom.len()..].to_vec()) else {
        return theme("refind.conf must be UTF-8");
    };
    let newline = if body.contains("\r\n") { "\r\n" } else { "\n" };
    let body = BLOCK.replace_all(&body, "");
    let body = body.trim_end_matches(['\r', '\n']);
    let block = [MANAGED_BEGIN, MANAGED_INCLUDE, MANAGED_END].join(newline);
    let updated = if body.is_empty() {
        format!("{block}{newline}")
    } else {
        format!("{body}{newline}{newline}{block}{newline}")
    };
    Ok([bom, updated.as_bytes()].concat())
}

fn plan_json(plan: &Py) -> R<String> {
    let theme_source = py_str(plan.attr("theme_source")?);
    let refind_dir = py_str(plan.attr("refind_dir")?);
    let uid = plan.attr("invoking_uid")?.clone();
    let gid = plan.attr("invoking_gid")?.clone();
    let mut tools = Vec::new();
    for tool in plan.attr("tools")?.items()? {
        tools.push(Py::List(tool.items()?));
    }
    let mut targets = Vec::new();
    for target in plan.attr("targets")?.items()? {
        let role = target.attr("role")?.clone();
        let source_icon = py_str(target.attr("source_icon")?);
        let device = target.attr("device")?.clone();
        let partuuid = target.attr("partuuid")?.clone();
        let loader_path = target.attr("loader_path")?.clone();
        let mount_point = match target.attr("mount_point")? {
            Py::None => Py::None,
            other => Py::Str(py_str(other)),
        };
        targets.push(dict_of(vec![
            ("role", role),
            ("source_icon", Py::Str(source_icon)),
            ("device", device),
            ("partuuid", partuuid),
            ("loader_path", loader_path),
            ("mount_point", mount_point),
        ]));
    }
    let payload = dict_of(vec![
        ("theme_source", Py::Str(theme_source)),
        ("refind_dir", Py::Str(refind_dir)),
        ("invoking_uid", uid),
        ("invoking_gid", gid),
        ("tools", Py::List(tools)),
        ("targets", Py::List(targets)),
    ]);
    let mut out = String::new();
    json_dumps(&payload, 0, &mut out)?;
    out.push('\n');
    Ok(out)
}

pub fn deployment_plan_to_json(plan: Value) -> Result<String, String> {
    plan_json(&Py::from_value(&plan))
}

static BCD_GUID: LazyLock<Regex> =
    LazyLock::new(|| re(r"\{[0-9A-Fa-f]{8}(?:-[0-9A-Fa-f]{4}){3}-[0-9A-Fa-f]{12}\}"));
const FWBOOTMGR_GUID: &str = "{a5a30fa2-3d06-4e9f-b5f4-a01df9d1fcba}";

fn bcd_blocks(listing: &str) -> Vec<&str> {
    static SPLIT: LazyLock<Regex> = LazyLock::new(|| re(r"\r?\n[ \t]*\r?\n"));
    SPLIT
        .split(listing)
        .filter(|b| !py_strip(b).is_empty())
        .collect()
}

/// GUID of the entry starting `loader` in `bcdedit /enum firmware /v`; only the GUID and the
/// path value are used, as the field names are translated.
pub fn find_firmware_entry(listing: String, loader: String) -> Result<Option<String>, String> {
    let wanted = casefold(&loader);
    for block in bcd_blocks(&listing) {
        let Some(first) = BCD_GUID.find(block) else {
            continue;
        };
        for line in py_splitlines(block) {
            let Some(value) = py_split_ws_once(line).last().copied() else {
                return err("IndexError", "list index out of range");
            };
            if casefold(py_strip(value)) == wanted {
                return Ok(Some(first.as_str().to_lowercase()));
            }
        }
    }
    Ok(None)
}

pub fn firmware_display_order(listing: String) -> Result<Vec<String>, String> {
    for block in bcd_blocks(&listing) {
        let ids: Vec<String> = BCD_GUID
            .find_iter(block)
            .map(|m| m.as_str().to_lowercase())
            .collect();
        if ids.first().is_some_and(|first| first == FWBOOTMGR_GUID) {
            return Ok(ids[1..].to_vec());
        }
    }
    Ok(Vec::new())
}

// ---------------------------------------------------------------------------------------------
// FileTransaction
// ---------------------------------------------------------------------------------------------

/// The Python exception an I/O failure raises.
fn os_error(e: &std::io::Error) -> String {
    use std::io::ErrorKind as E;
    let kind = match (e.kind(), e.raw_os_error()) {
        (E::NotFound, _) | (_, Some(2 | 3)) => "FileNotFoundError",
        (E::PermissionDenied, _) | (_, Some(5 | 32)) => "PermissionError",
        (E::AlreadyExists, _) | (_, Some(80 | 183)) => "FileExistsError",
        (E::IsADirectory, _) => "IsADirectoryError",
        (E::NotADirectory, _) | (_, Some(267)) => "NotADirectoryError",
        _ => "OSError",
    };
    format!("{kind}: {e}")
}

fn io<T>(result: std::io::Result<T>) -> R<T> {
    result.map_err(|e| os_error(&e))
}

/// `Path.exists()` and `Path.is_file()`: a missing path or parent is `false`, other errors raise.
fn stat(path: &Path) -> R<Option<std::fs::Metadata>> {
    match std::fs::metadata(path) {
        Ok(meta) => Ok(Some(meta)),
        Err(e)
            if matches!(
                e.kind(),
                std::io::ErrorKind::NotFound | std::io::ErrorKind::NotADirectory
            ) =>
        {
            Ok(None)
        }
        Err(e) if matches!(e.raw_os_error(), Some(123 | 1921)) => Ok(None),
        Err(e) => Err(os_error(&e)),
    }
}

fn is_file(path: &Path) -> R<bool> {
    Ok(stat(path)?.is_some_and(|m| m.is_file()))
}

fn parent_dir(path: &Path) -> PathBuf {
    match path.parent() {
        Some(p) if !p.as_os_str().is_empty() => p.to_path_buf(),
        _ => PathBuf::from("."),
    }
}

/// A new empty file `.<name>.<random>.tmp` next to `target` (`tempfile.mkstemp`).
fn make_temp_next_to(target: &Path) -> R<PathBuf> {
    static COUNTER: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(0);
    let name = target
        .file_name()
        .map(|n| n.to_string_lossy().into_owned())
        .unwrap_or_default();
    for _ in 0..100 {
        let nonce = COUNTER.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
        let clock = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .map_or(0, |d| d.subsec_nanos());
        let candidate = parent_dir(target).join(format!(
            ".{name}.{:x}{nonce:x}.tmp",
            u64::from(clock) ^ u64::from(std::process::id())
        ));
        match std::fs::OpenOptions::new()
            .write(true)
            .create_new(true)
            .open(&candidate)
        {
            Ok(_) => return Ok(candidate),
            Err(e) if e.kind() == std::io::ErrorKind::AlreadyExists => {}
            Err(e) => return Err(os_error(&e)),
        }
    }
    err("FileExistsError", "No usable temporary file name found")
}

/// Fill the temporary file with `fill`, then move it over `target`; the temporary file never stays.
fn replace_atomically(target: &Path, fill: impl FnOnce(&Path) -> R<()>) -> R<()> {
    io(std::fs::create_dir_all(parent_dir(target)))?;
    let temporary = make_temp_next_to(target)?;
    let outcome = fill(&temporary).and_then(|()| io(std::fs::rename(&temporary, target)));
    if stat(&temporary)?.is_some() {
        io(std::fs::remove_file(&temporary))?;
    }
    outcome
}

fn atomic_copy(source: &Path, target: &Path) -> R<()> {
    replace_atomically(target, |temporary| {
        io(std::fs::copy(source, temporary)).map(|_| ())
    })
}

/// Port of class `FileTransaction` (`build_and_deploy_theme.py:5061`): recovers file replacements
/// and creations if deployment does not commit.
pub struct FileTransaction {
    temporary: Option<PathBuf>,
    records: Vec<(PathBuf, Option<PathBuf>)>,
    finished: bool,
}

impl FileTransaction {
    /// Rust version of `FileTransaction` constructor (`build_and_deploy_theme.py:5061`).
    pub fn new() -> Result<Self, String> {
        static COUNTER: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(0);
        for _ in 0..100 {
            let nonce = COUNTER.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
            let clock = std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .map_or(0, |d| d.subsec_nanos());
            let dir = std::env::temp_dir().join(format!(
                "ghoul-cyber-rollback-{:x}{nonce:x}",
                u64::from(clock) ^ u64::from(std::process::id())
            ));
            match std::fs::create_dir(&dir) {
                Ok(()) => {
                    return Ok(FileTransaction {
                        temporary: Some(dir),
                        records: Vec::new(),
                        finished: false,
                    });
                }
                Err(e) if e.kind() == std::io::ErrorKind::AlreadyExists => {}
                Err(e) => return Err(os_error(&e)),
            }
        }
        err(
            "FileExistsError",
            "No usable temporary directory name found",
        )
    }

    fn cleanup(&mut self) {
        if let Some(dir) = self.temporary.take() {
            let _ = std::fs::remove_dir_all(dir); // best effort, like TemporaryDirectory.cleanup
        }
    }

    /// Remember the target's current state; true when it existed.
    fn capture(&mut self, target: &Path, permanent_backup: Option<&Path>) -> R<bool> {
        if stat(target)?.is_none() {
            self.records.push((target.to_path_buf(), None));
            return Ok(false);
        }
        if !is_file(target)? {
            return theme(format!(
                "deployment target is not a file: {}",
                target.display()
            ));
        }
        let Some(dir) = self.temporary.clone() else {
            return err("FileNotFoundError", "the rollback directory is gone");
        };
        let backup = dir.join(format!("{:06}", self.records.len()));
        io(std::fs::copy(target, &backup))?;
        self.records.push((target.to_path_buf(), Some(backup)));
        if let Some(permanent) = permanent_backup
            && stat(permanent)?.is_none()
        {
            io(std::fs::create_dir_all(parent_dir(permanent)))?;
            io(std::fs::copy(target, permanent))?;
        }
        Ok(true)
    }

    /// Rust version of `FileTransaction.copy_file` (`build_and_deploy_theme.py:5098`).
    pub fn copy_file(
        &mut self,
        source: std::path::PathBuf,
        target: std::path::PathBuf,
        permanent_backup: Option<std::path::PathBuf>,
    ) -> Result<(), String> {
        if !is_file(&source)? {
            return theme(format!(
                "deployment source is not a file: {}",
                source.display()
            ));
        }
        if is_file(&target)? && io(std::fs::read(&target))? == io(std::fs::read(&source))? {
            return Ok(());
        }
        self.capture(&target, permanent_backup.as_deref())?;
        atomic_copy(&source, &target)
    }

    /// Rust version of `FileTransaction.write_bytes` (`build_and_deploy_theme.py:5115`).
    pub fn write_bytes(
        &mut self,
        target: std::path::PathBuf,
        payload: Vec<u8>,
        permanent_backup: Option<std::path::PathBuf>,
    ) -> Result<(), String> {
        if is_file(&target)? && io(std::fs::read(&target))? == payload {
            return Ok(());
        }
        self.capture(&target, permanent_backup.as_deref())?;
        replace_atomically(&target, |temporary| {
            io(std::fs::write(temporary, &payload))?;
            if let Some(meta) = stat(&target)? {
                io(std::fs::set_permissions(temporary, meta.permissions()))?;
            }
            Ok(())
        })
    }

    /// Rust version of `FileTransaction.rollback` (`build_and_deploy_theme.py:5139`).
    pub fn rollback(&mut self) -> Result<(), String> {
        if self.finished {
            return Ok(());
        }
        let mut errors: Vec<String> = Vec::new();
        for (target, backup) in self.records.iter().rev() {
            let outcome = match backup {
                None => {
                    let linked =
                        std::fs::symlink_metadata(target).is_ok_and(|m| m.file_type().is_symlink());
                    match is_file(target) {
                        Ok(file) if file || linked => io(std::fs::remove_file(target)),
                        Ok(_) => Ok(()),
                        Err(e) => Err(e),
                    }
                }
                Some(backup) => atomic_copy(backup, target),
            };
            if let Err(e) = outcome {
                errors.push(format!(
                    "{}: {}",
                    target.display(),
                    e.split_once(": ").map_or(e.as_str(), |(_, m)| m)
                ));
            }
        }
        self.finished = true;
        self.cleanup();
        if errors.is_empty() {
            Ok(())
        } else {
            theme(format!("rollback was incomplete: {}", errors.join("; ")))
        }
    }

    /// Rust version of `FileTransaction.commit` (`build_and_deploy_theme.py:5157`).
    pub fn commit(&mut self) -> Result<(), String> {
        if !self.finished {
            self.finished = true;
            self.cleanup();
        }
        Ok(())
    }
}

impl Drop for FileTransaction {
    fn drop(&mut self) {
        self.cleanup();
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn defaults() -> Value {
        default_options().unwrap_or(Value::Null)
    }

    fn resolution(w: i64, h: i64) -> Value {
        Resolution {
            width: w,
            height: h,
        }
        .to_py()
        .to_value()
    }

    fn is_theme_error(result: Result<Value, String>) -> bool {
        matches!(result, Err(e) if e.starts_with("build_and_deploy_theme.ThemeError: "))
    }

    #[test]
    fn colors_and_resolutions() {
        assert_eq!(
            parse_hex_color(" #ff003C ".into()),
            Ok(json!({"$tuple": [255, 0, 60]}))
        );
        assert!(is_theme_error(parse_hex_color("#12345".into())));
        assert_eq!(
            parse_resolution("1920X1080".into()),
            Ok(resolution(1920, 1080))
        );
        assert!(
            matches!(parse_resolution("1920x1081".into()), Err(e) if e.starts_with("ValueError"))
        );
        assert!(
            matches!(parse_resolution("320x180".into()), Err(e) if e.starts_with("ValueError"))
        );
        assert_eq!(
            parse_resolution("1\u{669}\u{662}0x1080".into()),
            Ok(resolution(1920, 1080))
        );
        assert_eq!(
            snap_resolution(2560, 1600),
            Ok(Some(resolution(2560, 1440)))
        );
        assert_eq!(
            snap_resolution(1080, 1920),
            Ok(Some(resolution(1920, 1080)))
        );
        assert_eq!(snap_resolution(1024, 600), Ok(Some(resolution(1280, 720))));
        assert_eq!(snap_resolution(0, 5), Ok(None));
    }

    #[test]
    fn geometry_follows_the_resolution() {
        let (uhd, hd) = (resolution(3840, 2160), resolution(1920, 1080));
        assert_eq!(
            icon_geometry(defaults(), uhd.clone()),
            Ok(json!({"$tuple": [768, 240]}))
        );
        assert_eq!(
            icon_geometry(defaults(), hd.clone()),
            Ok(json!({"$tuple": [384, 120]}))
        );
        assert_eq!(visible_tiles(defaults(), uhd), Ok(3));
        assert!(
            matches!(icon_geometry(json!({}), json!(5)), Err(e) if e.starts_with("AttributeError"))
        );
        assert!(matches!(icon_geometry(json!(5), hd), Err(e) if e.starts_with("AttributeError")));
        assert_eq!(py_round(2.5).ok(), Some(2));
        assert_eq!(py_round(-0.5).ok(), Some(0));
    }

    #[test]
    fn options_are_validated_and_nested() {
        let ok = validate_options(Some(json!({}))).unwrap_or(Value::Null);
        assert_eq!(ok["$tuple"][1], json!([]));
        assert_eq!(ok["$tuple"][2], json!([]));
        let bad = validate_options(Some(
            json!({"refind": {"timeout": 9999}, "typo": 1, "hud": {"accent": "red"}}),
        ));
        let bad = bad.unwrap_or(Value::Null);
        assert_eq!(bad["$tuple"][0]["refind.timeout"], json!(10));
        assert_eq!(
            bad["$tuple"][1][0],
            json!("refind.timeout: must be between -1 and 600")
        );
        assert_eq!(
            bad["$tuple"][1][1],
            json!("hud.accent: invalid color (expected #RRGGBB): red")
        );
        assert_eq!(bad["$tuple"][2], json!(["typo: unknown option, ignored"]));
        assert_eq!(
            nest_options(json!({"hud.title": false, "a.b.c": {"$tuple": [1]}})),
            Ok(json!({"hud": {"title": false}, "a": {"b": {"c": [1]}}}))
        );
        assert!(
            matches!(nest_options(json!({"a": 1, "a.b": 2})), Err(e) if e.starts_with("TypeError"))
        );
        assert!(matches!(nest_options(json!([1])), Err(e) if e.starts_with("AttributeError")));
    }

    #[test]
    fn theme_conf_lists_options_and_entries() {
        let options = json!({"refind": {"timeout": 0}, "entries": [{"label": "Win", "card": "windows", "loader": "\\EFI\\x.efi"}]});
        let checked = validate_options(Some(options)).unwrap_or(Value::Null);
        let conf = render_theme_conf(checked["$tuple"][0].clone(), resolution(2560, 1440))
            .unwrap_or_default();
        assert!(conf.contains("resolution 2560 1440\ntimeout 0\n"));
        assert!(conf.contains(
            "menuentry \"Win\" {\n    icon /EFI/refind/themes/ghoul-cyber/icons/os_win.png\n"
        ));
        assert!(conf.contains("showtools firmware, reboot"));
        let tools =
            shown_tools(json!({"refind.showtools": ["exit", "shell"], "refind.max_tools": 1}));
        assert_eq!(tools, Ok(json!({"$tuple": ["shell"]})));
    }

    #[test]
    fn hardware_is_read_from_both_systems() {
        let cim = r#"{"Cpu":" Ryzen ","Memory":[{"Capacity":34359738368,"SMBIOSMemoryType":34,"Speed":6000}],
            "Gpu":[{"Name":"RTX"},{"Name":"RTX"}],"Disk":[{"Model":"NVMe X","Size":4000787030016}],"SecureBoot":false}"#;
        let info = parse_windows_cim(cim.into()).unwrap_or(Value::Null);
        let attrs = &info["attrs"];
        assert_eq!(
            (attrs["cpu"].as_str(), attrs["ram"].as_str()),
            (Some("Ryzen"), Some("32 GB DDR5 6000 MT/s"))
        );
        assert_eq!(
            (
                attrs["gpu"].as_str(),
                attrs["nvme"].as_str(),
                attrs["secure_boot"].as_str()
            ),
            (Some("RTX"), Some("4 TB"), Some("OFF"))
        );
        assert!(is_theme_error(parse_windows_cim("{".into())));
        let huge =
            r#"{"Memory":[{"Capacity":1.7976931348623157e308,"Speed":1.7976931348623157e308}]}"#;
        let attrs = parse_windows_cim(huge.into()).unwrap_or(Value::Null);
        assert!(
            attrs["attrs"]["ram"]
                .as_str()
                .is_some_and(|r| r.contains("17976931348623157") && r.ends_with(" MT/s"))
        );
        let linux = parse_linux_telemetry(
            json!({"lscpu": "Model name:  Xeon \n", "dmidecode": "Size: 16 GB\nType: DDR4\nSpeed: 3200 MT/s", "mokutil": "SecureBoot enabled"}),
            json!({}),
        )
        .unwrap_or(Value::Null);
        assert_eq!(linux["attrs"]["ram"], json!("16 GB DDR4 3200 MT/s"));
        assert_eq!(
            (
                linux["attrs"]["cpu"].as_str(),
                linux["attrs"]["secure_boot"].as_str()
            ),
            (Some("Xeon"), Some("ON"))
        );
        let overrides = json!({"$object": "HardwareOverrides", "attrs": {"cpu": null, "ram": null, "gpu": null, "nvme": null, "secure_boot": "off", "uefi_version": "2.10"}});
        let merged = apply_hardware_overrides(linux, overrides).unwrap_or(Value::Null);
        assert_eq!(
            (
                merged["attrs"]["secure_boot"].as_str(),
                merged["attrs"]["cpu"].as_str()
            ),
            (Some("OFF"), Some("Xeon"))
        );
    }

    #[test]
    fn input_devices_and_the_bluetooth_policy() {
        let keys = "B: KEY=ffffffff ffffffff ffffffff ffffffff\n";
        let linux = format!(
            "I: Bus=0005 Vendor=1\nN: Name=\"K380\"\nH: Handlers=kbd event7\nB: EV=120013\n{keys}\nI: Bus=0019\nH: Handlers=kbd\nB: EV=3\n"
        );
        let found = linux_input_devices(&linux).unwrap_or_default();
        assert_eq!(
            found,
            InputDevices {
                bluetooth: vec!["K380".into()],
                wired_keyboard: false
            }
        );
        assert!(hex_bit("100000", 20) && !hex_bit("100000", 19) && !hex_bit("1", 20));
        let windows = windows_input_devices(
            "Keyboard|BTHENUM\\DEV|n|{c}\nMouse|HID\\VID_1111&PID_2222&MI_00\\1|m|{x}\nKeyboard|HID\\VID_1111&PID_2222&MI_01\\2|k|{x}",
        );
        assert_eq!(
            windows,
            InputDevices {
                bluetooth: vec!["Bluetooth keyboard".into()],
                wired_keyboard: false
            }
        );
        let options = json!({"refind.timeout": 0, "refind.default_selection": "", "hud.custom_lines": {"$tuple": []}});
        let devices = found.to_py().to_value();
        let result =
            apply_bluetooth_policy(options, "auto".into(), Some(devices)).unwrap_or(Value::Null);
        assert_eq!(result["$tuple"][0]["refind.timeout"], json!(10));
        assert_eq!(result["$tuple"][0]["refind.default_selection"], json!("+"));
        assert_eq!(
            result["$tuple"][0]["hud.custom_lines"],
            json!({"$tuple": ["BT INPUT: OFFLINE PRE-BOOT // AUTO-BOOT 10s"]})
        );
        assert!(
            result["$tuple"][1][0]
                .as_str()
                .is_some_and(|n| n.starts_with("Bluetooth input found (K380) - "))
        );
        let silent = apply_bluetooth_policy(json!({}), "off".into(), None).unwrap_or(Value::Null);
        assert_eq!(silent, json!({"$tuple": [{}, []]}));
    }

    #[test]
    fn boot_entries_are_parsed_and_enriched() {
        let listing = "Boot0001* Windows DEV\tHD(1,GPT,11111111-1111-1111-1111-111111111111,0x800,0x32000)/\\File(\\EFI\\Microsoft\\Boot\\bootmgfw.efi)\nBoot0002 junk\n";
        let entries = parse_efibootmgr(listing.into()).unwrap_or_default();
        assert_eq!(entries.len(), 1);
        assert_eq!(
            entries[0]["attrs"]["loader_path"],
            json!("\\EFI\\Microsoft\\Boot\\bootmgfw.efi")
        );
        assert!(
            matches!(parse_efibootmgr("nothing".into()), Err(e) if e.starts_with("build_and_deploy_theme.ThemeError"))
        );
        let lsblk = r#"{"blockdevices":[{"path":"/dev/a","children":[{"path":"/dev/a1","partuuid":"11111111-1111-1111-1111-111111111111","label":"DEV","mountpoints":[null,"/boot"]}]}]}"#;
        let devices = parse_lsblk(lsblk.into()).unwrap_or(Value::Null);
        let enriched = enrich_boot_entries(Value::Array(entries), devices).unwrap_or_default();
        assert_eq!(enriched[0]["attrs"]["device"], json!("/dev/a1"));
        assert_eq!(
            enriched[0]["attrs"]["mount_points"],
            json!({"$tuple": ["/boot"]})
        );
        assert!(is_theme_error(parse_lsblk("[]".into())));
        assert!(is_theme_error(parse_lsblk("{".into())));
    }

    #[test]
    fn loaders_configs_and_plans() {
        assert_eq!(
            icon_path_for_loader("\\EFI\\boot\\x.EFI".into()),
            Ok("\\EFI\\boot\\x.png".into())
        );
        assert_eq!(
            icon_path_for_loader("/vmlinuz".into()),
            Ok("/vmlinuz.png".into())
        );
        for bad in ["EFI\\x.efi", "\\a\\..\\b", "\\a\0b"] {
            assert!(icon_path_for_loader(bad.into()).is_err(), "{bad}");
        }
        assert!(icon_path_for_loader("\\\\srv\\..\\x".into()).is_ok());
        let once = update_managed_config(b"\xef\xbb\xbftimeout 5\r\n".to_vec()).unwrap_or_default();
        assert!(once.starts_with(b"\xef\xbb\xbf"));
        assert!(once.ends_with(b"# END ghoul-cyber managed theme\r\n"));
        assert_eq!(update_managed_config(once.clone()), Ok(once));
        assert!(update_managed_config(vec![0xff]).is_err());
        let plan = json!({"$object": "DeploymentPlan", "attrs": {"theme_source": {"$path": "t"}, "refind_dir": {"$path": "r"},
            "targets": [], "invoking_uid": 7, "invoking_gid": null, "tools": {"$tuple": [{"$tuple": ["a.efi", "a"]}]}}});
        let expected = "{\n  \"invoking_gid\": null,\n  \"invoking_uid\": 7,\n  \"refind_dir\": \"r\",\n  \"targets\": [],\n  \"theme_source\": \"t\",\n  \"tools\": [\n    [\n      \"a.efi\",\n      \"a\"\n    ]\n  ]\n}\n";
        assert_eq!(deployment_plan_to_json(plan), Ok(expected.to_string()));
    }

    #[test]
    fn firmware_listings() {
        let listing = "Firmware Boot Manager\r\nid {a5a30fa2-3d06-4e9f-b5f4-a01df9d1fcba}\r\ndisplayorder {11111111-2222-3333-4444-555555555555}\r\n\r\nApp\r\nid {AAAAAAAA-2222-3333-4444-555555555555}\r\npath \\EFI\\refind\\refind_x64.efi\r\n";
        assert_eq!(
            firmware_display_order(listing.into()),
            Ok(vec!["{11111111-2222-3333-4444-555555555555}".to_string()])
        );
        let found = find_firmware_entry(listing.into(), "\\EFI\\REFIND\\refind_x64.efi".into());
        assert_eq!(
            found,
            Ok(Some("{aaaaaaaa-2222-3333-4444-555555555555}".into()))
        );
        assert_eq!(find_firmware_entry(listing.into(), "none".into()), Ok(None));
        let blank = find_firmware_entry(
            "{AAAAAAAA-2222-3333-4444-555555555555}\n\u{a0}\nx".into(),
            "q".into(),
        );
        assert!(matches!(blank, Err(e) if e.starts_with("IndexError")));
        let order = auto_card_order(
            json!({"entries": [{"card": "arch"}, {"card": "x"}]}),
            Some(vec!["linux".into()]),
        );
        assert_eq!(
            order,
            Ok(json!({"$tuple": ["arch", "linux", "win_dev", "win_game", "cachyos", "windows"]}))
        );
    }

    #[test]
    fn python_numbers_strings_and_json() {
        assert_eq!(
            Big::from_f64_trunc(1e22).to_dec(),
            "10000000000000000000000"
        );
        assert_eq!(Big::from_f64_trunc(-12.9).to_dec(), "-12");
        let big = parse_int_str("123456789012345678901234567890").unwrap_or_default();
        assert_eq!(
            big.add(&Big::from_i128(-1)).to_dec(),
            "123456789012345678901234567889"
        );
        assert_eq!(
            big.mul_small(1024).to_f64_div_pow2(10),
            1.2345678901234568e29
        );
        assert_eq!(Big::from_i128(3 << 29).to_f64_div_pow2(30), 1.5);
        assert_eq!(float_repr(1e16), "1e+16");
        assert_eq!(float_repr(1.5e-7), "1.5e-07");
        assert_eq!(
            (float_repr(100.0), float_repr(0.1), float_repr(-0.0)),
            ("100.0".into(), "0.1".into(), "-0.0".into())
        );
        assert_eq!(
            py_splitlines("a\r\nb\u{2028}c\n\nd\n"),
            vec!["a", "b", "c", "", "d"]
        );
        assert_eq!(
            py_split_ws_once("  key \t value  x "),
            vec!["key", "value  x "]
        );
        assert_eq!(py_strip("\u{1c}x\u{a0}"), "x");
        assert_eq!(casefold("Straße"), "strasse");
        assert_eq!(str_repr("it's"), "\"it's\"");
        assert_eq!(
            parse_int_str(" 1_000 ").map(|b| b.to_dec()),
            Ok("1000".to_string())
        );
        assert!(parse_int_str("1__0").is_err());
        let doc =
            json_loads(r#"{"a": [1, 2.5, "x\u00e9"], "a": null, "b": 12345678901234567890123}"#)
                .ok();
        assert_eq!(
            doc.map(|d| d.to_value()),
            Some(json!({"a": null, "b": {"$int": "12345678901234567890123"}}))
        );
        assert!(
            json_loads("[1,]").is_err()
                && json_loads("{} x").is_err()
                && json_loads("\"\t\"").is_err()
        );
        assert!(matches!(
            json_loads(&"[".repeat(3000)),
            Err(JsonError::Recursion)
        ));
        let mut out = String::new();
        let value = Py::from_value(&json!({"b": [], "a": ["é\u{7f}"]}));
        assert!(json_dumps(&value, 0, &mut out).is_ok());
        assert_eq!(
            out,
            "{\n  \"a\": [\n    \"\\u00e9\\u007f\"\n  ],\n  \"b\": []\n}"
        );
        assert_eq!(
            win_splitroot("\\\\srv\\share\\a"),
            (
                "\\\\srv\\share".to_string(),
                "\\".to_string(),
                "a".to_string()
            )
        );
        assert_eq!(
            ellipsize_with(|t| t.chars().count() as f64, "abcdef", 4),
            "abc…"
        );
    }

    #[test]
    fn a_transaction_restores_what_it_replaced() {
        let dir = std::env::temp_dir().join(format!("builder-rs-test-{}", std::process::id()));
        let (old, fresh) = (dir.join("old.txt"), dir.join("sub").join("new.txt"));
        assert!(std::fs::create_dir_all(&dir).is_ok() && std::fs::write(&old, b"old").is_ok());
        let Ok(mut transaction) = FileTransaction::new() else {
            return;
        };
        assert!(
            transaction
                .write_bytes(old.clone(), b"changed".to_vec(), None)
                .is_ok()
        );
        assert!(
            transaction
                .write_bytes(fresh.clone(), b"x".to_vec(), None)
                .is_ok()
        );
        assert_eq!(std::fs::read(&old).ok(), Some(b"changed".to_vec()));
        assert!(
            matches!(transaction.write_bytes(dir.clone(), b"x".to_vec(), None), Err(e) if e.contains("ThemeError"))
        );
        assert!(transaction.rollback().is_ok());
        assert_eq!(std::fs::read(&old).ok(), Some(b"old".to_vec()));
        assert!(!fresh.exists());
        assert!(transaction.commit().is_ok());
        let _ = std::fs::remove_dir_all(&dir);
    }
}
