//! The clip edits the file commands use (src/core/edit.js): pure ops on a track's clips, integer frames. Clips are
//! immutable (a source never changes): an edit makes new clip values over the same sources.
use crate::summary::clip_end;
use sori_core::js;
use sori_core::vproj::Clip;

/// stable sort by start (Array#sort); also where clip `at` went
pub fn sort_clips(clips: Vec<Clip>, at: usize) -> (Vec<Clip>, usize) {
    let mut tagged: Vec<(usize, Clip)> = clips.into_iter().enumerate().collect();
    tagged.sort_by_key(|(_, c)| c.start);
    let to = tagged.iter().position(|(i, _)| *i == at).unwrap_or(0);
    (tagged.into_iter().map(|(_, c)| c).collect(), to)
}

/// DAW rule: the left part keeps the fade-in, the right part keeps the fade-out (each with its shape only)
fn split_clip(c: Clip, f: u64) -> Vec<Clip> {
    if f <= c.start || f >= clip_end(&c) {
        return vec![c];
    }
    let k = f - c.start;
    let right = Clip {
        start: f,
        offset: c.offset + k,
        length: c.length - k,
        fade_in: 0,
        fade_out: c.fade_out.min(c.length - k),
        fade_in_shape: None,
        ..c.clone() // two clips from one: the second needs its own name and source handle
    };
    let left = Clip { length: k, fade_in: c.fade_in.min(k), fade_out: 0, fade_out_shape: None, ..c };
    vec![left, right]
}

pub fn split_at(clips: Vec<Clip>, f: u64) -> Vec<Clip> {
    clips.into_iter().flat_map(|c| split_clip(c, f)).collect()
}
fn inside(c: &Clip, a: u64, b: u64) -> bool {
    c.start >= a && clip_end(c) <= b
}
/// clips starting at f or later move by d (never before 0: d < 0 only pulls clips from b back to a)
fn shift_from(clips: Vec<Clip>, f: u64, d: i64) -> Vec<Clip> {
    let move_ = |c: Clip| if c.start >= f { Clip { start: c.start.saturating_add_signed(d), ..c } } else { c };
    clips.into_iter().map(move_).collect()
}

pub fn ripple_delete(clips: Vec<Clip>, a: u64, b: u64) -> Vec<Clip> {
    let s = split_at(split_at(clips, a), b).into_iter().filter(|c| !inside(c, a, b)).collect();
    shift_from(s, b, a as i64 - b as i64)
}
pub fn insert_gap(clips: Vec<Clip>, f: u64, len: u64) -> Vec<Clip> {
    shift_from(split_at(clips, f), f, len as i64)
}
pub fn keep_range(clips: Vec<Clip>, a: u64, b: u64) -> Vec<Clip> {
    split_at(split_at(clips, a), b).into_iter().filter(|c| inside(c, a, b)).collect()
}

/// move a clip edge to timeline frame f, within its source
pub fn trim_clip(c: Clip, left: bool, f: u64) -> Clip {
    let (start, end, offset) = (c.start as i64, clip_end(&c) as i64, c.offset as i64);
    let f = f as i64;
    if left {
        let ns = (start - offset).max(f.min(end - 1)).max(0);
        let n = Clip { start: ns as u64, offset: (offset + ns - start) as u64, length: (end - ns) as u64, ..c };
        return clamp_fades(n);
    }
    let ne = (start + c.src.frames() as i64 - offset).min(f.max(start + 1));
    clamp_fades(Clip { length: (ne - start) as u64, ..c })
}

/// fades stay inside the clip and never cross each other; linear (or unknown) shapes are dropped
pub fn clamp_fades(c: Clip) -> Clip {
    let fi = c.fade_in.min(c.length);
    let curved = |s: Option<String>| s.filter(|s| matches!(s.as_str(), "smooth" | "fast" | "slow"));
    Clip {
        fade_in: fi,
        fade_out: c.fade_out.min(c.length - fi),
        fade_in_shape: curved(c.fade_in_shape),
        fade_out_shape: curved(c.fade_out_shape),
        ..c
    }
}

/// a marker frame through an edit that turned [a, b) into [a, a + new_len)
pub fn remap_frame(f: u64, a: u64, b: u64, new_len: u64) -> u64 {
    if f < a {
        return f;
    }
    if f >= b {
        return f + new_len - (b - a);
    }
    a + js::round((f - a) as f64 * new_len as f64 / (b - a) as f64) as u64
}
