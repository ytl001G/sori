//! JavaScript behaviours the Node CLI's output depends on, beyond sori_core::js: String#trim and \s, Number(text),
//! args.js near(), and the key order of JS objects.
use serde_json::{Map, Value};

/// \s and String#trim: Unicode spaces, line ends and U+FEFF (Rust's whitespace adds U+0085 and lacks U+FEFF)
pub fn js_space(c: char) -> bool {
    (c.is_whitespace() && c != '\u{85}') || c == '\u{feff}'
}

pub fn js_trim(s: &str) -> &str {
    s.trim_matches(js_space)
}

/// /^\d+$/
pub fn digits(s: &str) -> bool {
    !s.is_empty() && s.bytes().all(|b| b.is_ascii_digit())
}

/// Number(text) for an already trimmed text: decimals, Infinity, 0x / 0o / 0b; NaN when it is none of those
pub fn js_number(t: &str) -> f64 {
    if t.is_empty() {
        return 0.0;
    }
    let radix = match t.get(..2) {
        Some("0x" | "0X") => 16,
        Some("0o" | "0O") => 8,
        Some("0b" | "0B") => 2,
        _ => 0,
    };
    if radix > 0 {
        let ds = &t[2..];
        let ok = !ds.is_empty() && ds.chars().all(|c| c.is_digit(radix));
        return if ok {
            ds.chars().fold(0.0, |n, c| n * f64::from(radix) + f64::from(c.to_digit(radix).unwrap_or(0)))
        } else {
            f64::NAN
        };
    }
    match t.trim_start_matches(['+', '-']) {
        "Infinity" if t.len() - 8 <= 1 => {
            if t.starts_with('-') {
                f64::NEG_INFINITY
            } else {
                f64::INFINITY
            }
        }
        // Rust also reads inf / nan / infinity, JS does not: those are not numbers here
        s if s.bytes().next().is_some_and(|b| b.is_ascii_digit() || b == b'.') => t.parse().unwrap_or(f64::NAN),
        _ => f64::NAN,
    }
}

/// the closest of `list` to a mistyped word (case aside, at most about a third of its letters off), or None;
/// lengths and edits count UTF-16 units as in JS
pub fn near<'a>(word: &str, list: &[&'a str]) -> Option<&'a str> {
    let w: Vec<u16> = word.to_lowercase().encode_utf16().collect();
    let dist = |b: &[u16]| {
        let mut p: Vec<usize> = (0..=b.len()).collect();
        for i in 1..=w.len() {
            let mut q = vec![i];
            for j in 1..=b.len() {
                q.push((p[j] + 1).min(q[j - 1] + 1).min(p[j - 1] + usize::from(w[i - 1] != b[j - 1])));
            }
            p = q;
        }
        p[b.len()]
    };
    let mut best = None;
    let mut bd = w.len().div_ceil(3).max(1) + 1;
    for x in list {
        let d = dist(&x.to_lowercase().encode_utf16().collect::<Vec<_>>());
        if d < bd {
            bd = d;
            best = Some(*x);
        }
    }
    best
}

/// an array index key ("0", "7", "42"; not "007" or "-1"): JS puts these first, in numeric order
fn index_key(k: &str) -> Option<u32> {
    let n: u32 = k.parse().ok().filter(|_| digits(k) && (k == "0" || !k.starts_with('0')))?;
    (n < u32::MAX).then_some(n)
}

/// a JS object's keys in the order JSON.stringify writes them: index keys ascending, then the rest as inserted
pub fn js_object(entries: Vec<(String, Value)>) -> Value {
    let (mut ints, rest): (Vec<_>, Vec<_>) = entries.into_iter().partition(|(k, _)| index_key(k).is_some());
    ints.sort_by_key(|(k, _)| index_key(k));
    Value::Object(ints.into_iter().chain(rest).collect::<Map<_, _>>())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn numbers_read_like_js() {
        let cases = [("0x10", 16.0), ("0b11", 3.0), ("1e3", 1000.0), ("+.5", 0.5), ("5.", 5.0), ("-0", -0.0)];
        for (t, want) in cases {
            assert_eq!(js_number(t), want, "{t}");
        }
        for t in ["inf", "nan", "-0x10", "1_0", ".", "Infinityx", "0x"] {
            assert!(js_number(t).is_nan() || !js_number(t).is_finite(), "{t}");
        }
        assert_eq!(js_number("-Infinity"), f64::NEG_INFINITY);
        assert_eq!(js_trim("\u{feff} a\u{85}"), "a\u{85}");
    }

    #[test]
    fn near_and_key_order() {
        assert_eq!(near("expor", &["export", "info"]), Some("export"));
        assert_eq!(near("zzzz", &["export"]), None);
        let o = js_object(vec![("b".into(), 1.into()), ("10".into(), 2.into()), ("2".into(), 3.into())]);
        assert_eq!(
            o.as_object().map(|o| o.keys().collect::<Vec<_>>()),
            Some(vec![&"2".to_owned(), &"10".into(), &"b".into()])
        );
    }
}
