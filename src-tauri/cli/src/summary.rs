//! Project -> the JSON of `sori info` and `sori script info` (src/core/summary.js): times in seconds (0.1 ms) next
//! to exact frames; tracks, clips and markers numbered from 1 in array order.
use crate::fx::{chain_info, MASTER_KINDS, TRACK_KINDS};
use crate::script::{is_done, line_name, star_take};
use serde_json::{json, Map, Value};
use sori_core::js;
use sori_core::vproj::{Clip, Marker, Project, Track};

/// what a missing master or character table reads as (the loader fills both in)
static NULL: Value = Value::Null;

pub fn r4(x: f64) -> f64 {
    js::round(x * 1e4) / 1e4
}
/// clip and track volume in dB; null = silent
pub fn db(g: f64) -> Value {
    if g > 0.0 {
        r4(20.0 * g.log10()).into()
    } else {
        Value::Null
    }
}
pub fn clip_end(c: &Clip) -> u64 {
    c.start + c.length
}
pub fn project_end<'a>(tracks: impl IntoIterator<Item = &'a Track>) -> u64 {
    tracks.into_iter().flat_map(|t| &t.clips).map(clip_end).max().unwrap_or(0)
}

/// a clip as sori info shows it, without its index
fn clip_body(sr: f64, c: &Clip) -> Map<String, Value> {
    let s = |f: u64| r4(f as f64 / sr);
    let shape = |x: &Option<String>| x.as_deref().unwrap_or("linear").to_owned();
    let v = json!({
        "name": c.name, "start": s(c.start), "end": s(clip_end(c)), "length": s(c.length),
        "startFrame": c.start, "lengthFrames": c.length, "volumeDb": db(c.gain),
        "fadeIn": s(c.fade_in), "fadeOut": s(c.fade_out),
        "fadeInShape": shape(&c.fade_in_shape), "fadeOutShape": shape(&c.fade_out_shape),
        "channels": c.src.channels(),
    });
    match v {
        Value::Object(m) => m,
        _ => Map::new(),
    }
}
fn clips_info(sr: f64, t: &Track) -> Value {
    let one = |(k, c)| {
        let mut m = Map::from_iter([("index".to_owned(), json!(k + 1))]);
        m.extend(clip_body(sr, c));
        Value::Object(m)
    };
    t.clips.iter().enumerate().map(one).collect()
}

/// track i (from 0) as sori info shows it
pub fn track_info(p: &Project, i: usize) -> Value {
    let (t, sr) = (&p.tracks[i], f64::from(p.sample_rate));
    json!({
        "index": i + 1, "name": t.name, "color": t.color, "volumeDb": db(t.gain), "gain": t.gain, "pan": t.pan,
        "mute": t.mute, "solo": t.solo, "length": r4(project_end([t]) as f64 / sr),
        "fx": chain_info(TRACK_KINDS, t.fx.as_ref().unwrap_or(&Value::Null)), "clips": clips_info(sr, t),
    })
}

/// the clip at track ti, clip ci (from 0) as sori info shows it, with its track and clip number
pub fn clip_where(p: &Project, ti: usize, ci: usize) -> Value {
    let mut m = Map::from_iter([("track".to_owned(), json!(ti + 1)), ("clip".to_owned(), json!(ci + 1))]);
    m.extend(clip_body(f64::from(p.sample_rate), &p.tracks[ti].clips[ci]));
    Value::Object(m)
}

pub fn master_info(p: &Project) -> Value {
    let m = p.master.as_ref().unwrap_or(&NULL); // normalized on load
    json!({ "gainDb": m["gainDb"], "fx": chain_info(MASTER_KINDS, &m["fx"]) })
}

pub fn describe(p: &Project) -> Value {
    let sr = f64::from(p.sample_rate);
    let end = project_end(&p.tracks);
    let marker = |(i, m): (usize, &Marker)| {
        let at = r4(m.frame as f64 / sr);
        json!({ "index": i + 1, "name": m.name, "at": at, "frame": m.frame })
    };
    json!({
        "sampleRate": p.sample_rate, "length": r4(end as f64 / sr), "lengthFrames": end,
        "bpm": p.bpm, "beats": p.beats, "grid": p.grid, "master": master_info(p),
        "markers": p.markers.iter().enumerate().map(marker).collect::<Vec<_>>(),
        "tracks": (0..p.tracks.len()).map(|i| track_info(p, i)).collect::<Vec<_>>(),
    })
}

/// a script project: lines in list order with their takes by name; characters with lines in script order
pub fn describe_script(p: &Project) -> Value {
    let Some(sc) = p.script.as_ref() else {
        return Value::Null;
    };
    let sr = f64::from(p.sample_rate);
    let lines = &sc.lines;
    let mut names: Vec<&str> = vec![];
    for l in lines {
        if !names.contains(&l.char.as_str()) {
            names.push(&l.char);
        }
    }
    let chars = sc.chars.as_ref().unwrap_or(&NULL); // normalized on load
    let character = |name: &&str| {
        let of = || lines.iter().filter(|l| l.char == *name);
        json!({ "name": name, "color": chars[*name]["color"], "done": of().filter(|l| is_done(l)).count(),
            "lines": of().count(), "fx": chain_info(TRACK_KINDS, &chars[*name]["fx"]) })
    };
    let take = |l: &sori_core::vproj::Line, (k, t): (usize, &Track)| {
        json!({ "name": t.name, "length": r4(project_end([t]) as f64 / sr), "star": l.star == Some(k),
            "volumeDb": db(t.gain), "pan": t.pan, "clips": clips_info(sr, t) })
    };
    let line = |l: &sori_core::vproj::Line| {
        let star = star_take(l).map(|t| t.name.as_str()).filter(|n| !n.is_empty());
        json!({ "name": line_name(l), "char": l.char, "num": l.num, "text": l.text, "memo": l.memo,
            "state": l.redo.then_some("redo"), "done": is_done(l), "star": star,
            "takes": l.takes.iter().enumerate().map(|x| take(l, x)).collect::<Vec<_>>() })
    };
    json!({
        "current": lines.get(sc.line).map(line_name),
        "progress": { "done": lines.iter().filter(|l| is_done(l)).count(), "lines": lines.len() },
        "characters": names.iter().map(character).collect::<Vec<_>>(),
        "lines": lines.iter().map(line).collect::<Vec<_>>(),
    })
}
