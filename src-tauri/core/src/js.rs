//! The few JavaScript behaviours the formats depend on: Math.round, Number#toString in JSON.stringify, and the
//! loose coercions fileio.js applies to values read from a file (`+x`, `String(x)`, `!!x`, `.slice(0, n)`).
use serde::Serialize;
use serde_json::Value;
use std::io;

/// Math.round: the nearest integer, halves toward +infinity (f64::round goes away from zero).
pub fn round(v: f64) -> f64 {
    let f = v.floor();
    if v - f >= 0.5 {
        f + 1.0
    } else {
        f
    }
}

/// Number#toString for a finite number, as JSON.stringify writes it; NaN and infinities are `null` there.
pub fn number(x: f64) -> String {
    if !x.is_finite() {
        return "null".into();
    }
    if x == 0.0 {
        return "0".into(); // -0 too
    }
    let a = x.abs();
    if (1e-6..1e21).contains(&a) {
        return format!("{x}"); // shortest round-trip digits, never an exponent
    }
    let e = format!("{x:e}"); // e.g. 1.5e-7, 1e21
    match e.split_once('e') {
        Some((m, exp)) if !exp.starts_with('-') => format!("{m}e+{exp}"),
        _ => e,
    }
}

/// serde_json's writer with JS number text (serde_json writes 1.0 and 1.5e-6 where JS writes 1 and 0.0000015).
struct JsFormatter;

impl serde_json::ser::Formatter for JsFormatter {
    fn write_f64<W: ?Sized + io::Write>(&mut self, w: &mut W, v: f64) -> io::Result<()> {
        w.write_all(number(v).as_bytes())
    }
    fn write_f32<W: ?Sized + io::Write>(&mut self, w: &mut W, v: f32) -> io::Result<()> {
        w.write_all(number(f64::from(v)).as_bytes())
    }
}

/// JSON.stringify(value) for the shapes this crate writes.
pub fn stringify<T: Serialize>(value: &T) -> std::io::Result<Vec<u8>> {
    let mut out = Vec::new();
    let mut ser = serde_json::Serializer::with_formatter(&mut out, JsFormatter);
    value.serialize(&mut ser).map_err(std::io::Error::other)?;
    Ok(out)
}

/// `!!x`
pub fn truthy(v: Option<&Value>) -> bool {
    match v {
        None | Some(Value::Null) => false,
        Some(Value::Bool(b)) => *b,
        Some(Value::Number(n)) => n.as_f64().is_some_and(|f| f != 0.0 && !f.is_nan()),
        Some(Value::String(s)) => !s.is_empty(),
        Some(_) => true,
    }
}

/// `+x` (objects and arrays: NaN; shortcut: JS turns [] and [5] into numbers, never seen in a saved file)
fn plus(v: Option<&Value>) -> f64 {
    match v {
        Some(Value::Null) => 0.0,
        Some(Value::Bool(b)) => f64::from(u8::from(*b)),
        Some(Value::Number(n)) => n.as_f64().unwrap_or(f64::NAN),
        Some(Value::String(s)) if s.trim().is_empty() => 0.0,
        Some(Value::String(s)) => s.trim().parse().unwrap_or(f64::NAN),
        _ => f64::NAN,
    }
}

/// fileio's num(): `+x` clamped to [lo, hi], `def` when not a finite number
pub fn num(v: Option<&Value>, lo: f64, hi: f64, def: f64) -> f64 {
    let x = plus(v);
    if x.is_finite() {
        x.clamp(lo, hi)
    } else {
        def
    }
}

/// Number.isInteger(x) within ±(2^53 - 1), as an i64: sums and products of a few of them cannot overflow
/// (JS accepts larger integers, which no real file holds as frames or byte counts)
pub fn int(v: Option<&Value>) -> Option<i64> {
    const SAFE: i64 = (1 << 53) - 1;
    let n = v?.as_number()?;
    let i = match n.as_i64() {
        Some(i) => i,
        None => n.as_f64().filter(|f| f.fract() == 0.0 && f.abs() <= SAFE as f64)? as i64,
    };
    (-SAFE..=SAFE).contains(&i).then_some(i)
}

/// `String(x ?? def)`
pub fn string(v: Option<&Value>, def: &str) -> String {
    match v {
        None | Some(Value::Null) => def.into(),
        Some(Value::String(s)) => s.to_owned(),
        Some(Value::Number(n)) => n.as_f64().map_or_else(|| n.to_string(), number),
        Some(Value::Bool(b)) => b.to_string(),
        Some(Value::Array(_)) | Some(Value::Object(_)) => "[object Object]".into(), // shortcut: arrays join in JS
    }
}

/// `s.slice(0, n)`: n UTF-16 units; a pair it would cut in half is left out (Rust strings cannot hold half a pair)
pub fn slice16(s: &str, n: usize) -> String {
    let mut used = 0;
    s.chars()
        .take_while(|c| {
            used += c.len_utf16();
            used <= n
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn numbers_print_like_js() {
        let cases = [
            (1.0, "1"),
            (-0.0, "0"),
            (0.1 + 0.2, "0.30000000000000004"),
            (1e-7, "1e-7"),
            (1.5e-6, "0.0000015"),
            (1e21, "1e+21"),
            (123456789012345680000.0, "123456789012345680000"),
            (-2.5e-9, "-2.5e-9"),
        ];
        for (x, want) in cases {
            assert_eq!(number(x), want);
        }
        assert_eq!([round(-2.5), round(2.5), round(-0.4), round(0.49999999999999994)], [-2.0, 3.0, 0.0, 0.0]);
    }

    #[test]
    fn slices_count_utf16_units() {
        assert_eq!(slice16("가나다", 2), "가나");
        assert_eq!(slice16("a\u{1F600}b", 2), "a");
    }
}
