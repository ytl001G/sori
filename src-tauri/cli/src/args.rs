//! Command-line flags against a typed spec (src/core/args.js parse/conv): the same values, the same error messages.
//! A trust boundary: every value from the command line is checked here.
use crate::jsx::{digits, js_number, js_trim, near};
use crate::{Code, Fail};
use std::collections::HashMap;

/// a flag's type, as in args.js (those the ported verbs use): str, num, sec (0..24 h or m:ss), int, idx (from 1),
/// trk (a track number or name), trks (1,보컬), list (a,b; checked, not used here), onoff, or one of the choices
#[derive(Clone, Copy)]
pub enum Ty {
    Str,
    Num,
    Sec,
    Int,
    Idx,
    Trk,
    Trks,
    List,
    OnOff,
    Choice(&'static [&'static str]),
}

/// --track N or NAME (a name made only of digits reads as a number)
#[derive(Clone, Debug)]
pub enum TrackRef {
    No(f64),
    Name(String),
}

#[derive(Clone, Debug)]
pub enum Val {
    Bool(bool),
    Str(String),
    Num(f64),
    Nums(Vec<f64>),
    Trk(TrackRef),
    Trks(Vec<TrackRef>),
    List,
}

pub fn bad(message: impl Into<String>) -> Fail {
    Fail::new(Code::BadArg, message)
}

fn idx(k: &str, v: &str) -> Result<f64, Fail> {
    let x = js_number(v);
    if !digits(v) || x < 1.0 {
        return Err(bad(format!("--{k} needs a number from 1")));
    }
    Ok(x)
}

fn num(k: &str, v: &str) -> Result<f64, Fail> {
    let t = js_trim(v);
    let x = js_number(t);
    if t.is_empty() || !x.is_finite() {
        return Err(bad(format!("--{k} needs a number")));
    }
    Ok(x)
}

pub const MAX_SEC: f64 = 24.0 * 3600.0;

/// /^\s*(?:(\d+):)?(\d+):(\d{1,2}(?:\.\d*)?)\s*$/ -> (hours, minutes, seconds as written)
fn clock(v: &str) -> Option<(Option<&str>, &str, &str)> {
    let parts: Vec<&str> = js_trim(v).split(':').collect();
    let (h, m, s) = match parts[..] {
        [m, s] => (None, m, s),
        [h, m, s] => (Some(h), m, s),
        _ => return None,
    };
    let (whole, frac) = s.split_once('.').unwrap_or((s, ""));
    let sec_ok = (1..=2).contains(&whole.len()) && digits(whole) && frac.bytes().all(|b| b.is_ascii_digit());
    (h.is_none_or(digits) && digits(m) && sec_ok).then_some((h, m, s))
}

/// a time: seconds (83.5) or as the app shows it, m:ss (1:23.5) or h:mm:ss (1:02:03)
fn sec(k: &str, v: &str) -> Result<f64, Fail> {
    let m = clock(v);
    if let Some((h, mm, s)) = m {
        if js_number(s) >= 60.0 || (h.is_some() && js_number(mm) >= 60.0) {
            return Err(bad(format!("--{k}: minutes and seconds go up to 59 (1:23.5, 1:02:03)")));
        }
    }
    let x = match m {
        Some((h, mm, s)) => (js_number(h.unwrap_or("0")) * 60.0 + js_number(mm)) * 60.0 + js_number(s),
        None => js_number(js_trim(v)),
    };
    if js_trim(v).is_empty() || !x.is_finite() || x < 0.0 || x > MAX_SEC {
        return Err(bad(format!("--{k} needs a time: seconds (83.5) or m:ss (1:23.5), >= 0, at most 24 h")));
    }
    Ok(x)
}

fn trk(k: &str, v: &str) -> Result<TrackRef, Fail> {
    let s = js_trim(v);
    if digits(s) {
        return idx(k, s).map(TrackRef::No);
    }
    if s.is_empty() {
        return Err(bad(format!("--{k} needs a track number or name")));
    }
    Ok(TrackRef::Name(s.to_owned()))
}

fn conv(k: &str, ty: Ty, v: &str) -> Result<Val, Fail> {
    Ok(match ty {
        Ty::Choice(cs) => match cs.iter().find(|c| **c == v) {
            Some(c) => Val::Str((*c).to_owned()),
            None => return Err(bad(format!("--{k} must be one of: {}", cs.join(", ")))),
        },
        Ty::Str => Val::Str(v.to_owned()),
        Ty::Num => Val::Num(num(k, v)?),
        Ty::Sec => Val::Num(sec(k, v)?),
        Ty::Int => match num(k, v)? {
            x if x.fract() == 0.0 => Val::Num(x),
            _ => return Err(bad(format!("--{k} needs a whole number"))),
        },
        Ty::Idx => Val::Num(idx(k, v)?),
        Ty::Trk => Val::Trk(trk(k, v)?),
        // shortcut: a comma separates the tracks, so a name with a comma is given by its number here
        Ty::Trks => Val::Trks(v.split(',').map(|x| trk(k, x)).collect::<Result<_, _>>()?),
        Ty::List => {
            if v.split(',').any(|x| js_trim(x).is_empty()) {
                return Err(bad(format!("--{k} needs a comma separated list")));
            }
            Val::List
        }
        Ty::OnOff if v == "on" || v == "off" => Val::Bool(v == "on"),
        Ty::OnOff => return Err(bad(format!("--{k} must be on or off"))),
    })
}

/// the parsed command line: positionals, their token indexes, flag values
pub struct Parsed<'a> {
    pub pos: Vec<&'a str>,
    pub at: Vec<usize>,
    pub o: HashMap<String, Val>,
}

/// tokens -> positionals and flag values; a flag not in the spec is an error (no verb ported here is `open` or has
/// a bool flag)
pub fn parse<'a>(tokens: &'a [String], spec: &[(&str, Ty)]) -> Result<Parsed<'a>, Fail> {
    let mut p = Parsed { pos: vec![], at: vec![], o: HashMap::new() };
    let mut i = 0;
    while i < tokens.len() {
        let tk = &tokens[i];
        i += 1;
        if !tk.starts_with("--") || tk.encode_utf16().count() < 3 {
            p.pos.push(tk);
            p.at.push(i - 1);
            continue;
        }
        let (k, mut v) = match tk[2..].split_once('=') {
            Some((k, v)) => (k, Some(v)),
            None => (&tk[2..], None),
        };
        let Some(&(_, ty)) = spec.iter().find(|(n, _)| *n == k) else {
            let keys: Vec<&str> = spec.iter().map(|(n, _)| *n).collect();
            let hint = near(k, &keys).map_or(String::new(), |n| format!("; did you mean --{n}?"));
            return Err(bad(format!("unknown option --{k}{hint}")));
        };
        if v.is_none() {
            match tokens.get(i) {
                Some(x) if !x.starts_with("--") => v = Some(x.as_str()),
                _ => return Err(bad(format!("--{k} needs a value"))),
            }
            i += 1;
        }
        let val = conv(k, ty, v.unwrap_or_default())?;
        p.o.insert(k.to_owned(), val);
    }
    Ok(p)
}

/// a track given by its name -> its number (from 1); a number passes as it is (checked where it is used)
pub fn track_no(names: &[&str], r: &TrackRef, k: &str) -> Result<f64, Fail> {
    let name = match r {
        TrackRef::No(n) => return Ok(*n),
        TrackRef::Name(s) => s,
    };
    let hits: Vec<usize> = names.iter().enumerate().filter(|(_, n)| **n == name).map(|(i, _)| i + 1).collect();
    match hits[..] {
        [one] => return Ok(one as f64),
        [] => {}
        _ => {
            let list = hits.iter().map(usize::to_string).collect::<Vec<_>>().join(", ");
            return Err(bad(format!("{} tracks are named \"{name}\" ({list}): give --{k} its number", hits.len())));
        }
    }
    let close = near(name, names).map_or(String::new(), |c| format!("; did you mean \"{c}\"?"));
    let shown = names.iter().take(20).copied().collect::<Vec<_>>().join(", ");
    let shown = if shown.is_empty() { "none".into() } else { shown };
    let more = if names.len() > 20 { ", …" } else { "" };
    let message = format!("no track named \"{name}\"{close} (tracks: {shown}{more})");
    Err(Fail::new(Code::NoTrack, message))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn times_read_like_js() {
        assert_eq!(sec("at", " 1:02:03 ").ok(), Some(3723.0));
        assert_eq!(sec("at", "1:23.5").ok(), Some(83.5));
        assert_eq!(sec("at", "0x10").ok(), Some(16.0));
        assert!(sec("at", "1:60").is_err_and(|e| e.message.contains("up to 59")));
        assert!(sec("at", "1:2:3:4").is_err());
        assert!(sec("at", "").is_err());
        assert!(sec("at", "86400.1").is_err());
    }
}
