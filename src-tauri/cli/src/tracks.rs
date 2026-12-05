//! File commands on the whole project and its tracks (src/cli/tracks.js): info, new, track add / remove / move /
//! set, tempo; and script info (src/cli/lines.js).
use crate::args::bad;
use crate::fx::{clamp_fx, preset_value};
use crate::project::{flag, make_track, name, need, num, text, track, Ctx};
use crate::summary::{describe, describe_script, master_info, track_info};
use crate::{Code, Fail};
use serde_json::{json, Value};
use sori_core::js;
use sori_core::vproj::Grid;

pub fn info(c: &mut Ctx) -> Result<Value, Fail> {
    Ok(describe(&c.p))
}

pub fn script_info(c: &mut Ctx) -> Result<Value, Fail> {
    let mut v = serde_json::Map::new();
    v.insert("sampleRate".into(), c.p.sample_rate.into());
    v.insert("master".into(), master_info(&c.p));
    if let Value::Object(script) = describe_script(&c.p) {
        v.extend(script);
    }
    Ok(Value::Object(v))
}

pub fn new(c: &mut Ctx) -> Result<Value, Fail> {
    if c.file.exists() {
        return Err(Fail::new(Code::Exists, format!("{} already exists", c.file.display())));
    }
    c.p.sample_rate = text(c, "rate").and_then(|r| r.parse().ok()).unwrap_or(48000);
    Ok(json!({ "project": c.file.display().to_string(), "sampleRate": c.p.sample_rate }))
}

/// an effect turned on with a preset's values, or with some fields set (recipes.js fxOn)
fn fx_on(kind: &str, values: &[(&str, f64)]) -> Value {
    let mut v = clamp_fx(kind, None);
    v["on"] = true.into();
    values.iter().for_each(|(k, x)| v[*k] = (*x).into());
    clamp_fx(kind, Some(&v))
}
fn preset_on(kind: &str, preset: &str) -> Value {
    let v = clamp_fx(kind, None);
    let keys = v.as_object().into_iter().flat_map(|m| m.keys()).filter(|k| *k != "on");
    let values: Vec<(&str, f64)> = keys.map(|k| (k.as_str(), preset_value(kind, preset, k))).collect();
    fx_on(kind, &values)
}

/// a typed track: same recipes as the app's addVoiceTrack / addMusicTrack / addSfxTrack
fn typed(c: &mut Ctx, kind: &str) -> sori_core::vproj::Track {
    let (n, db) = match kind {
        "voice" => ("목소리", 0.0),
        "music" => ("배경음악", -12.0),
        _ => ("효과음", -6.0),
    };
    let mut t = make_track(c, Some(n.into()));
    t.gain = crate::pow::gain(db);
    match (t.fx.as_mut(), kind) {
        (Some(fx), "voice") => {
            fx["eq"] = preset_on("eq", "목소리 또렷하게");
            fx["comp"] = preset_on("comp", "목소리 고르게");
        }
        (Some(fx), "music") => fx["eq"] = fx_on("eq", &[("mid", -3.0), ("midFreq", 2500.0)]),
        _ => {}
    }
    t
}

pub fn add(c: &mut Ctx) -> Result<Value, Fail> {
    let kind = text(c, "type");
    let at = num(c, "track").map(|n| track(c, n)).transpose()?;
    let mut t = match (kind.as_deref().unwrap_or("empty"), at) {
        ("duplicate", None) => return Err(bad("duplicate needs --track N (the track to copy)")),
        ("duplicate", Some(i)) => {
            let fresh = make_track(c, None);
            let from = &c.p.tracks[i];
            // a copy: a duplicated track is a second track with its own name, clips and effects
            sori_core::vproj::Track { color: fresh.color, name: format!("{} 복제", from.name), ..from.clone() }
        }
        ("empty", _) => make_track(c, None),
        (k, _) => typed(c, k),
    };
    if let Some(n) = text(c, "name") {
        t.name = name(&n)?;
    }
    let to = at.map_or(c.p.tracks.len(), |i| i + 1);
    c.p.tracks.insert(to, t);
    Ok(json!({ "track": track_info(&c.p, to) }))
}

pub fn remove(c: &mut Ctx) -> Result<Value, Fail> {
    let n = need(c, "track")?;
    let t = c.p.tracks.remove(track(c, n)?);
    Ok(json!({ "removed": { "index": n, "name": t.name } }))
}

pub fn move_(c: &mut Ctx) -> Result<Value, Fail> {
    let i = track(c, need(c, "track")?)?;
    let t = c.p.tracks.remove(i);
    let to = (need(c, "to")?.min(c.p.tracks.len() as f64 + 1.0) - 1.0) as usize;
    c.p.tracks.insert(to, t);
    Ok(json!({ "track": track_info(&c.p, to) }))
}

/// the track header and mixer: name, volume (-60 dB = silent, max +6), pan; and the color, mute, solo
pub fn set(c: &mut Ctx) -> Result<Value, Fail> {
    let i = track(c, need(c, "track")?)?;
    let name = text(c, "name").map(|n| name(&n)).transpose()?;
    let volume = num(c, "volume").map(|v| if v <= -60.0 { 0.0 } else { crate::pow::gain(v.min(6.0)) });
    let pan = num(c, "pan").map(|p| p.clamp(-1.0, 1.0));
    let color = text(c, "color").map(|v| hex_color(&v)).transpose()?;
    let (mute, solo) = (flag(c, "mute"), flag(c, "solo"));
    if [name.is_none(), volume.is_none(), pan.is_none(), color.is_none(), mute.is_none(), solo.is_none()]
        .iter()
        .all(|x| *x)
    {
        return Err(bad("nothing to change: give --name, --volume, --pan, --mute, --solo or --color"));
    }
    let t = &mut c.p.tracks[i];
    if let Some(n) = name {
        t.name = n;
    }
    t.gain = volume.unwrap_or(t.gain);
    t.pan = pan.unwrap_or(t.pan);
    if color.is_some() {
        t.color = color;
    }
    t.mute = mute.unwrap_or(t.mute);
    t.solo = solo.unwrap_or(t.solo);
    Ok(json!({ "track": track_info(&c.p, i) }))
}

/// '#' optional (unquoted, a shell reads #F472B6 as a comment); 6 digits, stored upper case
fn hex_color(v: &str) -> Result<String, Fail> {
    let s = crate::jsx::js_trim(v);
    let h = s.strip_prefix('#').unwrap_or(s);
    if h.len() != 6 || !h.bytes().all(|b| b.is_ascii_hexdigit()) {
        return Err(bad("--color needs a hex color like F472B6 or \"#F472B6\""));
    }
    Ok(format!("#{}", h.to_ascii_uppercase()))
}

pub fn tempo(c: &mut Ctx) -> Result<Value, Fail> {
    let (bpm, beats, grid) = (num(c, "bpm"), num(c, "beats"), text(c, "grid"));
    if bpm.is_none() && beats.is_none() && grid.is_none() {
        return Err(bad("give --bpm, --beats or --grid"));
    }
    if let Some(b) = bpm {
        c.p.bpm = js::round(b).clamp(20.0, 300.0);
    }
    if let Some(b) = beats {
        c.p.beats = b.clamp(1.0, 12.0) as u32;
    }
    if let Some(g) = grid {
        c.p.grid = Grid::named(&g).ok_or_else(|| bad("--grid is time or beats"))?;
    }
    Ok(json!({ "bpm": c.p.bpm, "beats": c.p.beats, "grid": c.p.grid }))
}
