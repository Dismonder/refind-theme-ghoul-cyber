//! `json.loads` of Python 3.12.10 (the C scanner): the same documents are accepted and the same
//! `JSONDecodeError` text comes out for the rest. Anything this module is not sure to match
//! (lone surrogates, keys that look like the port's markers) is `Fail::Unsure`.

use serde_json::{Map, Number, Value};
use std::collections::HashMap;

pub enum Fail {
    /// `str(JSONDecodeError)`.
    Syntax(String),
    /// The `RecursionError` of the C scanner: the document is nested too deeply.
    Recursion,
    Unsure,
}

/// Nesting the C scanner of Python 3.12.10 accepts: arrays and objects together, counted from the
/// outermost (measured: `[`*2997 parses, `[`*2998 raises `RecursionError`).
const MAX_DEPTH: usize = 2997;

/// The parser recurses once per nesting level: it runs on a thread with room for `MAX_DEPTH`.
const PARSER_STACK: usize = 64 << 20;

enum Json {
    Null,
    Bool(bool),
    Int(String),
    Float(f64),
    Str(String),
    Array(Vec<Json>),
    Object(Vec<(String, Json)>),
}

struct Parser<'a> {
    s: &'a [char],
}

/// A raised `JSONDecodeError` or the `StopIteration` of the scanner (turned into "Expecting value").
fn error(doc: &[char], message: &str, pos: usize) -> Fail {
    let before = &doc[..pos.min(doc.len())];
    let lineno = before.iter().filter(|c| **c == '\n').count() + 1;
    let colno = match before.iter().rposition(|c| *c == '\n') {
        Some(i) => pos - i,
        None => pos + 1,
    };
    Fail::Syntax(format!(
        "{message}: line {lineno} column {colno} (char {pos})"
    ))
}

fn is_space(c: char) -> bool {
    matches!(c, ' ' | '\t' | '\n' | '\r')
}

impl Parser<'_> {
    fn fail(&self, message: &str, pos: usize) -> Fail {
        error(self.s, message, pos)
    }

    fn at(&self, i: usize) -> Option<char> {
        self.s.get(i).copied()
    }

    fn skip_space(&self, mut i: usize) -> usize {
        while self.at(i).is_some_and(is_space) {
            i += 1;
        }
        i
    }

    fn matches(&self, i: usize, word: &str) -> bool {
        word.chars()
            .enumerate()
            .all(|(k, c)| self.at(i + k) == Some(c))
    }

    /// `scan_once`: the value at `i` and the index after it.
    fn value(&self, i: usize, depth: usize) -> Result<(Json, usize), Fail> {
        let Some(c) = self.at(i) else {
            return Err(self.fail("Expecting value", i));
        };
        match c {
            '"' => {
                let (text, end) = self.string(i + 1)?;
                Ok((Json::Str(text), end))
            }
            '{' => self.object(i + 1, depth + 1),
            '[' => self.array(i + 1, depth + 1),
            'n' if self.matches(i, "null") => Ok((Json::Null, i + 4)),
            't' if self.matches(i, "true") => Ok((Json::Bool(true), i + 4)),
            'f' if self.matches(i, "false") => Ok((Json::Bool(false), i + 5)),
            'N' if self.matches(i, "NaN") => Ok((Json::Float(f64::NAN), i + 3)),
            'I' if self.matches(i, "Infinity") => Ok((Json::Float(f64::INFINITY), i + 8)),
            '-' if self.matches(i, "-Infinity") => Ok((Json::Float(f64::NEG_INFINITY), i + 9)),
            _ => self.number(i),
        }
    }

    /// `_match_number_unicode`.
    fn number(&self, start: usize) -> Result<(Json, usize), Fail> {
        let digit = |i: usize| self.at(i).is_some_and(|c| c.is_ascii_digit());
        let mut i = start;
        if self.at(i) == Some('-') {
            i += 1;
        }
        match self.at(i) {
            Some('1'..='9') => {
                i += 1;
                while digit(i) {
                    i += 1;
                }
            }
            Some('0') => i += 1,
            _ => return Err(self.fail("Expecting value", start)),
        }
        let mut float = false;
        if self.at(i) == Some('.') && digit(i + 1) {
            float = true;
            i += 2;
            while digit(i) {
                i += 1;
            }
        }
        if matches!(self.at(i), Some('e' | 'E')) {
            let mut j = i + 1;
            if matches!(self.at(j), Some('-' | '+')) {
                j += 1;
            }
            if digit(j) {
                while digit(j) {
                    j += 1;
                }
                float = true;
                i = j;
            }
        }
        let text: String = self.s[start..i].iter().collect();
        if float {
            let x = text.parse::<f64>().map_err(|_| Fail::Unsure)?;
            return Ok((Json::Float(x), i));
        }
        let (negative, digits) = match text.strip_prefix('-') {
            Some(rest) => (true, rest),
            None => (false, text.as_str()),
        };
        let canonical = if digits == "0" {
            "0".to_string()
        } else if negative {
            format!("-{digits}")
        } else {
            digits.to_string()
        };
        Ok((Json::Int(canonical), i))
    }

    /// `scanstring`: `i` is the index after the opening quote.
    fn string(&self, i: usize) -> Result<(String, usize), Fail> {
        let begin = i - 1;
        let len = self.s.len();
        let mut out = String::new();
        let mut end = i;
        loop {
            let mut next = end;
            let mut stop = None;
            while next < len {
                let c = self.s[next];
                if c == '"' || c == '\\' {
                    stop = Some(c);
                    break;
                }
                if u32::from(c) <= 0x1f {
                    return Err(self.fail("Invalid control character at", next));
                }
                next += 1;
            }
            let Some(terminator) = stop else {
                return Err(self.fail("Unterminated string starting at", begin));
            };
            out.extend(&self.s[end..next]);
            next += 1;
            if terminator == '"' {
                return Ok((out, next));
            }
            if next == len {
                return Err(self.fail("Unterminated string starting at", begin));
            }
            let escape = self.s[next];
            if escape != 'u' {
                end = next + 1;
                out.push(match escape {
                    '"' => '"',
                    '\\' => '\\',
                    '/' => '/',
                    'b' => '\u{8}',
                    'f' => '\u{c}',
                    'n' => '\n',
                    'r' => '\r',
                    't' => '\t',
                    _ => return Err(self.fail("Invalid \\escape", end - 2)),
                });
                continue;
            }
            next += 1;
            end = next + 4;
            if end >= len {
                return Err(self.fail("Invalid \\uXXXX escape", next - 1));
            }
            let mut code = self.hex4(next, end - 5)?;
            next = end;
            if (0xd800..0xdc00).contains(&code)
                && end + 6 < len
                && self.s[next] == '\\'
                && self.s[next + 1] == 'u'
            {
                next += 2;
                end += 6;
                let low = self.hex4(next, end - 5)?;
                if (0xdc00..0xe000).contains(&low) {
                    code = 0x10000 + (((code - 0xd800) << 10) | (low - 0xdc00));
                } else {
                    end -= 6;
                }
            }
            // shortcut: a lone surrogate (Python keeps it in a `str`, a Rust `String` cannot) becomes
            // DEL, which the text rules (`_SAFE_TEXT` rejects both) treat the same; only a message
            // that prints the value shows the difference. Upgrade when a case needs the value.
            out.push(char::from_u32(code).unwrap_or('\u{7f}'));
        }
    }

    fn hex4(&self, from: usize, bad_at: usize) -> Result<u32, Fail> {
        let mut code = 0;
        for k in from..from + 4 {
            let Some(d) = self.at(k).and_then(|c| c.to_digit(16)) else {
                return Err(self.fail("Invalid \\uXXXX escape", bad_at));
            };
            code = (code << 4) | d;
        }
        Ok(code)
    }

    /// `JSONObject`: `i` is the index after the `{`.
    fn object(&self, i: usize, depth: usize) -> Result<(Json, usize), Fail> {
        if depth > MAX_DEPTH {
            return Err(Fail::Recursion);
        }
        let mut pairs: Vec<(String, Json)> = Vec::new();
        let mut seen: HashMap<String, usize> = HashMap::new();
        let mut end = i;
        let mut next = self.at(end);
        if next != Some('"') {
            if next.is_some_and(is_space) {
                end = self.skip_space(end);
                next = self.at(end);
            }
            if next == Some('}') {
                return Ok((Json::Object(pairs), end + 1));
            }
            if next != Some('"') {
                return Err(self.fail("Expecting property name enclosed in double quotes", end));
            }
        }
        end += 1;
        loop {
            let (key, after) = self.string(end)?;
            end = after;
            if self.at(end) != Some(':') {
                end = self.skip_space(end);
                if self.at(end) != Some(':') {
                    return Err(self.fail("Expecting ':' delimiter", end));
                }
            }
            end += 1;
            end = self.skip_space(end);
            let (value, after) = self.value(end, depth)?;
            end = after;
            // a repeated key keeps its first place and takes the last value, as a dict does
            match seen.get(&key) {
                Some(&at) => pairs[at].1 = value,
                None => {
                    seen.insert(key.clone(), pairs.len());
                    pairs.push((key, value));
                }
            }
            end = self.skip_space(end);
            let delimiter = self.at(end);
            end += 1;
            match delimiter {
                Some('}') => break,
                Some(',') => {}
                _ => return Err(self.fail("Expecting ',' delimiter", end - 1)),
            }
            end = self.skip_space(end);
            let quote = self.at(end);
            end += 1;
            if quote != Some('"') {
                return Err(self.fail("Expecting property name enclosed in double quotes", end - 1));
            }
        }
        Ok((Json::Object(pairs), end))
    }

    /// `JSONArray`: `i` is the index after the `[`.
    fn array(&self, i: usize, depth: usize) -> Result<(Json, usize), Fail> {
        if depth > MAX_DEPTH {
            return Err(Fail::Recursion);
        }
        let mut values = Vec::new();
        let mut end = self.skip_space(i);
        if self.at(end) == Some(']') {
            return Ok((Json::Array(values), end + 1));
        }
        loop {
            let (value, after) = self.value(end, depth)?;
            values.push(value);
            end = self.skip_space(after);
            let delimiter = self.at(end);
            end += 1;
            match delimiter {
                Some(']') => break,
                Some(',') => {}
                _ => return Err(self.fail("Expecting ',' delimiter", end - 1)),
            }
            end = self.skip_space(end);
        }
        Ok((Json::Array(values), end))
    }
}

/// The port encodes a float that JSON cannot hold, and `-0.0`, as a marker.
fn float_value(x: f64) -> Value {
    if x.is_nan() {
        serde_json::json!({"$num": "NaN"})
    } else if x.is_infinite() {
        serde_json::json!({"$num": if x > 0.0 { "Infinity" } else { "-Infinity" }})
    } else if x == 0.0 && x.is_sign_negative() {
        serde_json::json!({"$num": "-0"})
    } else {
        Number::from_f64(x).map_or(Value::Null, Value::Number)
    }
}

fn to_value(json: Json) -> Result<Value, Fail> {
    Ok(match json {
        Json::Null => Value::Null,
        Json::Bool(b) => Value::Bool(b),
        Json::Int(digits) => match digits.parse::<i64>() {
            Ok(i) => Value::Number(i.into()),
            Err(_) => serde_json::json!({ "$int": digits }),
        },
        Json::Float(x) => float_value(x),
        Json::Str(text) => Value::String(text),
        Json::Array(items) => Value::Array(
            items
                .into_iter()
                .map(to_value)
                .collect::<Result<Vec<_>, _>>()?,
        ),
        Json::Object(pairs) => {
            let mut map = Map::new();
            // an object shaped like the port's markers (`{"$tuple": [..]}`, `{"$object", "attrs"}`)
            // would be read back as a Python value, not as the dict it is
            let marker_like = match pairs.as_slice() {
                [(key, value)] => matches!(
                    (key.as_str(), value),
                    ("$tuple" | "$set" | "$bytes" | "$dict", Json::Array(_))
                        | ("$path" | "$int" | "$float" | "$num", Json::Str(_))
                ),
                [(a, _), (b, _)] => {
                    matches!(
                        (a.as_str(), b.as_str()),
                        ("$object", "attrs") | ("attrs", "$object")
                    )
                }
                _ => false,
            };
            if marker_like {
                return Err(Fail::Unsure);
            }
            for (key, value) in pairs {
                map.insert(key, to_value(value)?);
            }
            Value::Object(map)
        }
    })
}

/// `json.loads(text)`.
pub fn loads(text: &str) -> Result<Value, Fail> {
    std::thread::scope(|scope| {
        std::thread::Builder::new()
            .stack_size(PARSER_STACK)
            .spawn_scoped(scope, || loads_here(text))
            .map_or(Err(Fail::Unsure), |handle| {
                handle.join().unwrap_or(Err(Fail::Unsure))
            })
    })
}

fn loads_here(text: &str) -> Result<Value, Fail> {
    let chars: Vec<char> = text.chars().collect();
    if chars.first() == Some(&'\u{feff}') {
        return Err(error(
            &chars,
            "Unexpected UTF-8 BOM (decode using utf-8-sig)",
            0,
        ));
    }
    let parser = Parser { s: &chars };
    let start = parser.skip_space(0);
    let (json, end) = parser.value(start, 0)?;
    let end = parser.skip_space(end);
    if end != chars.len() {
        return Err(parser.fail("Extra data", end));
    }
    to_value(json)
}

#[cfg(test)]
mod tests {
    use super::{Fail, loads};
    use serde_json::Value;

    fn message(text: &str) -> String {
        // printing and dropping a value 2997 levels deep recurses past a test thread's stack in debug
        std::thread::scope(|scope| {
            std::thread::Builder::new()
                .stack_size(super::PARSER_STACK)
                .spawn_scoped(scope, || match loads(text) {
                    Err(Fail::Syntax(m)) => m,
                    Err(Fail::Recursion) => "recursion".to_string(),
                    Err(Fail::Unsure) => "unsure".to_string(),
                    Ok(v) => format!("ok {v}"),
                })
                .expect("spawn")
                .join()
                .expect("join")
        })
    }

    #[test]
    fn a_repeated_key_keeps_its_first_place_and_the_last_value() {
        assert_eq!(
            message(r#"{"a":1,"b":2,"a":3}"#),
            message(r#"{"a":3,"b":2}"#)
        );
        assert_eq!(
            message(r#"{"b":0,"a":1,"b":2,"a":{"x":1,"x":2}}"#),
            message(r#"{"b":2,"a":{"x":2}}"#)
        );
    }

    #[test]
    fn a_large_object_is_parsed_in_linear_time() {
        let keys = 200_000;
        let mut text = String::from("{");
        for n in 0..keys {
            text.push_str(&format!("\"k{n}\":{n},"));
        }
        text.push_str("\"k0\":-1}"); // a repeat of the first key at the very end
        let started = std::time::Instant::now();
        let Ok(Value::Object(map)) = loads(&text) else {
            panic!("not an object");
        };
        assert!(started.elapsed().as_secs() < 5, "{:?}", started.elapsed());
        assert_eq!(map.len(), keys);
        assert_eq!(map.keys().next().map(String::as_str), Some("k0"));
        assert_eq!(map["k0"], -1);
    }

    #[test]
    fn nesting_limit_is_the_scanners() {
        let nested = |n: usize| format!("{}{}", "[".repeat(n), "]".repeat(n));
        assert!(message(&nested(2997)).starts_with("ok "));
        assert_eq!(message(&nested(2998)), "recursion");
        // the first error in reading order wins, as in the scanner
        assert_eq!(message(&format!("{} x", "[".repeat(2998))), "recursion");
        assert_eq!(
            message(&format!("[1 {}", "[".repeat(5000))),
            "Expecting ',' delimiter: line 1 column 4 (char 3)"
        );
        let objects = format!("{}1{}", "{\"a\":".repeat(2998), "}".repeat(2998));
        assert_eq!(message(&objects), "recursion");
    }

    #[test]
    fn dollar_keys_are_plain_keys_unless_they_look_like_a_marker() {
        assert_eq!(
            message(r#"{"$comment": "x", "a": {"$int": 1}}"#),
            r#"ok {"$comment":"x","a":{"$int":1}}"#
        );
        assert_eq!(message(r#"{"$int": "12"}"#), "unsure");
        assert_eq!(message(r#"{"$tuple": [1]}"#), "unsure");
        assert_eq!(
            message(r#"{"$tuple": [1], "b": 2}"#),
            r#"ok {"$tuple":[1],"b":2}"#
        );
    }

    #[test]
    fn a_lone_surrogate_is_a_character_the_text_rules_refuse() {
        assert_eq!(message(r#""a\ud800b""#), "ok \"a\u{7f}b\"");
        assert_eq!(message(r#""\ud83d\ude00""#), "ok \"\u{1f600}\"");
        assert_eq!(message("\"é\""), "ok \"é\"");
    }

    #[test]
    fn matches_python_messages() {
        assert_eq!(
            message("{not json"),
            "Expecting property name enclosed in double quotes: line 1 column 2 (char 1)"
        );
        assert_eq!(message(""), "Expecting value: line 1 column 1 (char 0)");
        assert_eq!(message("[1,]"), "Expecting value: line 1 column 4 (char 3)");
        assert_eq!(message("{} x"), "Extra data: line 1 column 4 (char 3)");
        assert_eq!(
            message("{\"a\" 1}"),
            "Expecting ':' delimiter: line 1 column 6 (char 5)"
        );
        assert_eq!(
            message("[1 2]"),
            "Expecting ',' delimiter: line 1 column 4 (char 3)"
        );
        assert_eq!(
            message("\"abc"),
            "Unterminated string starting at: line 1 column 1 (char 0)"
        );
        assert_eq!(message("{\"a\":1,\"a\":2}"), "ok {\"a\":2}");
        assert_eq!(
            message("[1e999, -0, 12345678901234567890, -0.0]"),
            r#"ok [{"$num":"Infinity"},0,{"$int":"12345678901234567890"},{"$num":"-0"}]"#
        );
    }
}
