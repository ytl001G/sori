//! File commands on clips, time ranges and markers (src/cli/clips.js): clip move / delete / split / set / trim,
//! range delete / keep / insert, marker add / remove / set.
use crate::args::{bad, Val};
use crate::edit::{clamp_fades, insert_gap, keep_range, remap_frame, ripple_delete, sort_clips, split_at, trim_clip};
use crate::project::{clip_of, clips, frames, name, num, secs, text, track, Ctx};
use crate::summary::{clip_end, clip_where, project_end};
use crate::Fail;
use serde_json::{json, Value};
use sori_core::vproj::{Clip, Marker};

/// --track N --clip K -> (track, clip) from 0
fn the_clip(c: &Ctx) -> Result<(usize, usize), Fail> {
    let n = num(c, "track").unwrap();
    let ti = track(c, n)?;
    Ok((ti, clip_of(c, ti, n, num(c, "clip").unwrap())?))
}

pub fn move_(c: &mut Ctx) -> Result<Value, Fail> {
    let (ti, ci) = the_clip(c)?;
    let (to, to_track) = (num(c, "to"), num(c, "to-track"));
    if to.is_none() && to_track.is_none() {
        return Err(bad("give --to SEC and/or --to-track M"));
    }
    let dest = to_track.map_or(Ok(ti), |n| track(c, n))?;
    let mut x = clips(c, ti).remove(ci);
    x.start = to.map_or(x.start, |s| frames(c, s));
    let mut list = std::mem::take(clips(c, dest));
    list.push(x);
    let last = list.len() - 1;
    let (list, at) = sort_clips(list, last);
    *clips(c, dest) = list;
    Ok(json!({ "clip": clip_where(&c.p, dest, at) }))
}

pub fn delete(c: &mut Ctx) -> Result<Value, Fail> {
    let (ti, ci) = the_clip(c)?;
    let x = clips(c, ti).remove(ci);
    Ok(json!({ "removed": { "track": num(c, "track"), "clip": num(c, "clip"), "name": x.name } }))
}

/// the chosen tracks (each once, in the order given), or every track
fn targets(c: &Ctx) -> Result<Vec<usize>, Fail> {
    let Some(Val::Nums(ns)) = c.o.get("track") else { return Ok((0..c.p.tracks.len()).collect()) };
    let mut out = vec![];
    for n in ns {
        let i = track(c, *n)?;
        if !out.contains(&i) {
            out.push(i);
        }
    }
    Ok(out)
}
fn nos(ts: &[usize]) -> Vec<usize> {
    ts.iter().map(|i| i + 1).collect()
}

pub fn split(c: &mut Ctx) -> Result<Value, Fail> {
    let f = frames(c, num(c, "at").unwrap());
    let under = |cs: &[Clip]| cs.iter().any(|x| x.start < f && clip_end(x) > f);
    let hit: Vec<usize> = targets(c)?.into_iter().filter(|&i| under(&c.p.tracks[i].clips)).collect();
    if hit.is_empty() {
        return Err(Fail::new("NOTHING_TO_DO", "no clip at that time on the chosen tracks"));
    }
    for &i in &hit {
        *clips(c, i) = split_at(&c.p.tracks[i].clips, f);
    }
    Ok(json!({ "split": nos(&hit), "at": secs(c, f) }))
}

pub fn set(c: &mut Ctx) -> Result<Value, Fail> {
    let (ti, ci) = the_clip(c)?;
    let mut x = c.p.tracks[ti].clips[ci].clone();
    let volume = num(c, "volume").map(|v| crate::pow::gain(v.clamp(-24.0, 12.0)));
    let fade_in = num(c, "fade-in").map(|s| frames(c, s));
    let fade_out = num(c, "fade-out").map(|s| frames(c, s));
    let (si, so) = (text(c, "fade-in-shape"), text(c, "fade-out-shape"));
    if volume.is_none() && fade_in.is_none() && fade_out.is_none() && si.is_none() && so.is_none() {
        return Err(bad(
            "nothing to change: give --volume, --fade-in, --fade-out or a --fade-in-shape / --fade-out-shape",
        ));
    }
    x.gain = volume.unwrap_or(x.gain);
    x.fade_in = fade_in.unwrap_or(x.fade_in);
    x.fade_out = fade_out.unwrap_or(x.fade_out);
    x.fade_in_shape = si.or(x.fade_in_shape);
    x.fade_out_shape = so.or(x.fade_out_shape);
    clips(c, ti)[ci] = clamp_fades(x);
    Ok(json!({ "clip": clip_where(&c.p, ti, ci) }))
}

pub fn trim(c: &mut Ctx) -> Result<Value, Fail> {
    let (ti, ci) = the_clip(c)?;
    let (start, end) = (num(c, "start"), num(c, "end"));
    if start.is_none() && end.is_none() {
        return Err(bad("give --start SEC and/or --end SEC"));
    }
    let mut n = c.p.tracks[ti].clips[ci].clone();
    if let Some(s) = start {
        n = trim_clip(&n, true, frames(c, s));
    }
    if let Some(e) = end {
        n = trim_clip(&n, false, frames(c, e));
    }
    let mut list = std::mem::take(clips(c, ti));
    list[ci] = n;
    let (list, at) = sort_clips(list, ci);
    *clips(c, ti) = list;
    Ok(json!({ "clip": clip_where(&c.p, ti, at) }))
}

/// [from, to) in frames; --to must be after --from
fn span(c: &Ctx) -> Result<(u64, u64), Fail> {
    let a = frames(c, num(c, "from").unwrap_or(0.0));
    let b = num(c, "to").map_or_else(|| project_end(&c.p.tracks), |t| frames(c, t));
    if b <= a {
        return Err(bad("--to must be after --from"));
    }
    Ok((a, b))
}
/// the same edit on each chosen track
fn on_range(c: &mut Ctx, edit: impl Fn(&[Clip]) -> Vec<Clip>) -> Result<Vec<usize>, Fail> {
    let ts = targets(c)?;
    for &i in &ts {
        *clips(c, i) = edit(&c.p.tracks[i].clips);
    }
    Ok(ts)
}
/// markers follow ripple edits only when the edit covers every track
fn ripple_markers(c: &mut Ctx, ts: &[usize], a: u64, b: u64, new_len: u64) {
    if c.p.tracks.is_empty() || (0..c.p.tracks.len()).any(|i| !ts.contains(&i)) {
        return;
    }
    c.p.markers.iter_mut().for_each(|m| m.frame = remap_frame(m.frame, a, b, new_len));
}

pub fn range_delete(c: &mut Ctx) -> Result<Value, Fail> {
    let (a, b) = span(c)?;
    let ts = on_range(c, |cs| ripple_delete(cs, a, b))?;
    ripple_markers(c, &ts, a, b, 0);
    Ok(json!({ "deleted": { "from": secs(c, a), "to": secs(c, b), "tracks": nos(&ts) } }))
}

pub fn range_keep(c: &mut Ctx) -> Result<Value, Fail> {
    let (a, b) = span(c)?;
    let ts = on_range(c, |cs| keep_range(cs, a, b))?;
    Ok(json!({ "kept": { "from": secs(c, a), "to": secs(c, b), "tracks": nos(&ts) } }))
}

pub fn range_insert(c: &mut Ctx) -> Result<Value, Fail> {
    let (at, len) = (frames(c, num(c, "at").unwrap()), frames(c, num(c, "length").unwrap()));
    if len < 1 {
        return Err(bad("--length must be more than 0"));
    }
    let ts = on_range(c, |cs| insert_gap(cs, at, len))?;
    ripple_markers(c, &ts, at, at, len);
    Ok(json!({ "inserted": { "at": secs(c, at), "length": secs(c, len), "tracks": nos(&ts) } }))
}

fn marker_at(c: &Ctx, n: f64) -> Result<usize, Fail> {
    let len = c.p.markers.len();
    let message = || format!("marker {} does not exist; the project has {len}", sori_core::js::number(n));
    (n >= 1.0 && n <= len as f64).then(|| n as usize - 1).ok_or_else(|| Fail::new("NO_MARKER", message()))
}
/// the markers sorted by frame again (stable); where marker `at` went, as sori info numbers it
fn resort(c: &mut Ctx, at: usize) -> Value {
    let mut tagged: Vec<(usize, Marker)> = std::mem::take(&mut c.p.markers).into_iter().enumerate().collect();
    tagged.sort_by_key(|(_, m)| m.frame);
    let i = tagged.iter().position(|(k, _)| *k == at).unwrap();
    c.p.markers = tagged.into_iter().map(|(_, m)| m).collect();
    let m = &c.p.markers[i];
    json!({ "marker": { "index": i + 1, "name": m.name, "at": secs(c, m.frame) } })
}

pub fn marker_add(c: &mut Ctx) -> Result<Value, Fail> {
    let f = frames(c, num(c, "at").unwrap());
    if c.p.markers.iter().any(|m| m.frame == f) {
        return Err(Fail::new("EXISTS", "there is already a marker at that time"));
    }
    let mut n = c.p.markers.len() + 1;
    while c.p.markers.iter().any(|m| m.name == format!("마커 {n}")) {
        n += 1;
    }
    let name = text(c, "name").map_or(Ok(format!("마커 {n}")), |s| name(&s))?;
    c.p.markers.push(Marker { frame: f, name });
    Ok(resort(c, c.p.markers.len() - 1))
}

pub fn marker_remove(c: &mut Ctx) -> Result<Value, Fail> {
    let n = num(c, "marker").unwrap();
    let m = c.p.markers.remove(marker_at(c, n)?);
    Ok(json!({ "removed": { "index": n, "name": m.name } }))
}

pub fn marker_set(c: &mut Ctx) -> Result<Value, Fail> {
    let i = marker_at(c, num(c, "marker").unwrap())?;
    let (nm, at) = (text(c, "name"), num(c, "at"));
    if nm.is_none() && at.is_none() {
        return Err(bad("give --name TEXT and/or --at SEC"));
    }
    if let Some(s) = nm {
        c.p.markers[i].name = name(&s)?;
    }
    if let Some(a) = at {
        c.p.markers[i].frame = frames(c, a);
    }
    Ok(resort(c, i))
}
