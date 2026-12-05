//! Script projects (대본 녹음 모드) as the JS loader leaves them (fileio.js readScript / readChars, script.js):
//! texts unescaped, trimmed and cut, lines numbered like a fresh script, characters with their look.
use crate::fx::{clamp_chain, TRACK_KINDS};
use crate::jsx::{digits, js_object, js_trim};
use serde_json::{json, Value};
use sori_core::js::{self, slice16};
use sori_core::vproj::{Line, Script, Track};
use std::collections::{HashMap, HashSet};

/// a script copied out of a Markdown page: the backslash before ASCII punctuation goes
pub fn unescape(s: &str) -> String {
    let mut out = String::with_capacity(s.len());
    let mut it = s.chars().peekable();
    while let Some(c) = it.next() {
        match it.peek() {
            Some(&n) if c == '\\' && n.is_ascii_punctuation() => {
                out.push(n); // the escaped character is kept as it is, even a backslash
                it.next();
            }
            _ => out.push(c),
        }
    }
    out
}

/// a line number: an integer when it is 1-6 digits (005 = 5), else the text as written; None = no number
fn to_num(v: &Value) -> Option<Value> {
    let s = js::string(Some(v), "");
    let t = slice16(js_trim(&s), 20);
    match t.parse::<u64>() {
        _ if t.is_empty() => None,
        Ok(n) if digits(&t) && t.len() <= 6 => (n > 0).then(|| n.into()),
        _ => Some(t.into()),
    }
}

pub fn line_name(l: &Line) -> String {
    match &l.num {
        Value::String(s) => format!("{}-{s}", l.char),
        n => format!("{}-{:0>3}", l.char, js::string(Some(n), "")),
    }
}
pub fn star_take(l: &Line) -> Option<&Track> {
    l.star.map(|i| &l.takes[i]).filter(|t| !t.clips.is_empty())
}
pub fn is_done(l: &Line) -> bool {
    star_take(l).is_some() && l.state.as_deref() != Some("redo")
}

/// one character's numbers: those used, how far a used run reaches, the last integer
#[derive(Default)]
struct Count {
    used: HashSet<String>,
    jump: HashMap<u64, u64>,
    last: u64,
}
fn key(v: &Value) -> String {
    format!("{}{}", if v.is_string() { "s:" } else { "n:" }, js::string(Some(v), ""))
}
/// the first unused number >= n (script.js freeNum)
fn free_num(c: &mut Count, mut n: u64) -> u64 {
    let mut path = vec![];
    while c.used.contains(&format!("n:{n}")) {
        path.push(n);
        n = c.jump.get(&n).copied().unwrap_or(n + 1);
    }
    path.into_iter().for_each(|p| _ = c.jump.insert(p, n));
    n
}
/// script.js number(): a written number is kept unless repeated; the rest count on from the character's last integer
fn number(lines: &mut [Line], nums: Vec<Option<Value>>) {
    // each line's character as an index into `per` (the names stay borrowed only while they are counted)
    let mut ids: HashMap<&str, usize> = HashMap::new();
    let mut of: Vec<usize> = Vec::with_capacity(lines.len());
    for l in lines.iter() {
        let next = ids.len();
        of.push(*ids.entry(&l.char).or_insert(next));
    }
    let mut per: Vec<Count> = (0..ids.len()).map(|_| Count::default()).collect();
    let mut nums = nums;
    for (&i, n) in of.iter().zip(nums.iter_mut()) {
        let Some(v) = n else { continue };
        if !per[i].used.insert(key(v)) {
            *n = None;
        }
    }
    for ((l, n), &i) in lines.iter_mut().zip(nums).zip(&of) {
        let c = &mut per[i];
        let v = n.unwrap_or_else(|| {
            let x = free_num(c, c.last + 1);
            c.used.insert(format!("n:{x}"));
            x.into()
        });
        if let Some(x) = v.as_u64() {
            c.last = x;
        }
        l.num = v;
    }
}

/// each character with lines: its saved color (else the first track color) and effects; saved looks may sit under
/// the old escaped name
fn read_chars(saved: Option<&Value>, lines: &[Line]) -> Value {
    let mut looks: HashMap<String, &Value> = HashMap::new();
    for (k, v) in saved.and_then(Value::as_object).into_iter().flatten() {
        let n = js_trim(&unescape(k)).to_owned();
        if n == *k || !looks.contains_key(&n) {
            looks.insert(n, v);
        }
    }
    let mut out: Vec<(String, Value)> = vec![];
    for l in lines {
        if out.iter().any(|(k, _)| *k == l.char) {
            continue;
        }
        let c = looks.get(&l.char).copied().filter(|c| js::truthy(Some(c)));
        let color = c.and_then(|c| c.get("color")).and_then(Value::as_str);
        let hex = |s: &&str| s.len() == 7 && s.starts_with('#') && s[1..].bytes().all(|b| b.is_ascii_hexdigit());
        let color = color.filter(hex).unwrap_or("#38BDF8");
        out.push((
            l.char.clone(), // a copy: the name becomes a key of the new JSON object and the line keeps its own
            json!({ "color": color, "fx": clamp_chain(TRACK_KINDS, c.and_then(|c| c.get("fx"))) }),
        ));
    }
    js_object(out)
}

/// the lines' texts cleaned and numbered, the characters read: as the JS app has the script after opening it
pub fn normalize(s: &mut Script) {
    let mut nums = vec![];
    for l in &mut s.lines {
        let ch = js_trim(&unescape(&slice16(&l.char, 40))).to_owned();
        l.char = if ch.is_empty() { "?".into() } else { ch };
        l.text = unescape(&slice16(&l.text, 2000));
        l.memo = unescape(&slice16(&l.memo, 500));
        nums.push(to_num(&l.num));
        l.takes.iter_mut().for_each(|t| t.fx = Some(clamp_chain(TRACK_KINDS, t.fx.as_ref())));
    }
    number(&mut s.lines, nums);
    s.chars = Some(read_chars(s.chars.as_ref(), &s.lines));
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn unescapes_and_reads_numbers() {
        assert_eq!(unescape(r"\[웃음\] a\\b \가 \\\["), r"[웃음] a\b \가 \[");
        assert_eq!(to_num(&json!(" 005 ")), Some(json!(5)));
        assert_eq!(to_num(&json!("0")), None);
        assert_eq!(to_num(&json!("1234567")), Some(json!("1234567")));
        assert_eq!(to_num(&json!(null)), None);
        assert_eq!(to_num(&json!(7)), Some(json!(7)));
    }
}
