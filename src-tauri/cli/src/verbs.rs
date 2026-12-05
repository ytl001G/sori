//! The commands (src/cli/verbs.js parse): every Node verb name (for the "did you mean" guess and the Node-only
//! answer) and the ported ones with their usage and flags exactly as the Node CLI shows them.
use crate::args::{bad, parse as parse_flags, Parsed, Ty};
use crate::jsx::near;
use crate::project::{Ctx, Kind};
use crate::{clips, tracks, Fail};
use serde_json::Value;

/// every file command of the Node CLI, in its order
#[rustfmt::skip]
pub const ALL: &[&str] = &[
    "info", "new", "track add", "track remove", "track move", "track sort", "track set", "import", "fx", "apply",
    "tempo", "export", "clip move", "clip delete", "clip split", "clip set", "clip trim", "clip merge",
    "range delete", "range keep", "range insert", "marker add", "marker remove", "marker set", "script info",
    "script import", "script unscript", "script line set", "script take add", "script take remove",
    "script take move", "script take set", "script star", "script fx", "script color", "script export",
    "script split", "measure", "batch",
];
#[rustfmt::skip]
const LIVE: &[&str] = &[
    "live state", "live commands", "live select", "live run", "live find", "live settings", "live history",
    "live script line", "live script star", "live script view",
];

pub type Run = fn(&mut Ctx) -> Result<Value, Fail>;
pub struct Verb {
    pub name: &'static str,
    pub usage: &'static str,
    pub flags: &'static [(&'static str, Ty)],
    pub need: &'static [&'static str],
    pub write: bool,
    pub kind: Kind,
    /// works on a script project's takes too (Node only here)
    pub takes: bool,
    /// the script command to use instead on a script project
    pub use_: Option<&'static str>,
    pub run: Run,
}

const fn verb(name: &'static str, usage: &'static str, flags: &'static [(&'static str, Ty)], run: Run) -> Verb {
    Verb { name, usage, flags, need: &[], write: true, kind: Kind::Plain, takes: false, use_: None, run }
}
const fn need(v: Verb, need: &'static [&'static str]) -> Verb {
    Verb { need, ..v }
}
const fn takes(v: Verb) -> Verb {
    Verb { takes: true, kind: Kind::Any, ..v }
}
const fn use_(v: Verb, u: &'static str) -> Verb {
    Verb { use_: Some(u), ..v }
}
const fn any(v: Verb) -> Verb {
    Verb { kind: Kind::Any, ..v }
}

const SHAPES: &[&str] = &["linear", "smooth", "fast", "slow"];
const TYPES: &[&str] = &["empty", "voice", "music", "sfx", "duplicate"];
const LT: [(&str, Ty); 2] = [("line", Ty::Str), ("take", Ty::Str)];
const LTS: [(&str, Ty); 2] = [("line", Ty::Str), ("take", Ty::List)];

pub const PORTED: &[Verb] = &[
    use_(Verb { write: false, ..verb("info", "info <project>", &[], tracks::info) }, "script info"),
    verb("new", "new <project> [--rate 44100|48000]", &[("rate", Ty::Choice(&["44100", "48000"]))], tracks::new),
    use_(
        verb(
            "track add",
            "track add <project> [--type empty|voice|music|sfx|duplicate] [--track N|NAME] [--name TEXT]",
            &[("type", Ty::Choice(TYPES)), ("track", Ty::Trk), ("name", Ty::Str)],
            tracks::add,
        ),
        "script take add",
    ),
    use_(
        need(
            verb("track remove", "track remove <project> --track N|NAME", &[("track", Ty::Trk)], tracks::remove),
            &["track"],
        ),
        "script take remove",
    ),
    use_(
        need(
            verb(
                "track move",
                "track move <project> --track N|NAME --to M",
                &[("track", Ty::Trk), ("to", Ty::Idx)],
                tracks::move_,
            ),
            &["track", "to"],
        ),
        "script take move",
    ),
    use_(
        need(
            verb(
                "track set",
                "track set <project> --track N|NAME [--name TEXT] [--volume DB] [--pan -1..1] \
        [--mute on|off] [--solo on|off] [--color RRGGBB]",
                &[
                    ("track", Ty::Trk),
                    ("name", Ty::Str),
                    ("volume", Ty::Num),
                    ("pan", Ty::Num),
                    ("mute", Ty::OnOff),
                    ("solo", Ty::OnOff),
                    ("color", Ty::Str),
                ],
                tracks::set,
            ),
            &["track"],
        ),
        "script take set",
    ),
    any(verb(
        "tempo",
        "tempo <project> [--bpm 20..300] [--beats 1..12] [--grid time|beats]",
        &[("bpm", Ty::Num), ("beats", Ty::Int), ("grid", Ty::Choice(&["time", "beats"]))],
        tracks::tempo,
    )),
    takes(need(
        verb(
            "clip move",
            "clip move <project> --track N|NAME --clip K [--to SEC] [--to-track M|NAME]",
            &[
                ("track", Ty::Trk),
                ("clip", Ty::Idx),
                ("to", Ty::Sec),
                ("to-track", Ty::Trk),
                LT[0],
                LT[1],
                ("to-take", Ty::Str),
            ],
            clips::move_,
        ),
        &["track", "clip"],
    )),
    takes(need(
        verb(
            "clip delete",
            "clip delete <project> --track N|NAME --clip K",
            &[("track", Ty::Trk), ("clip", Ty::Idx), LT[0], LT[1]],
            clips::delete,
        ),
        &["track", "clip"],
    )),
    takes(need(
        verb(
            "clip split",
            "clip split <project> --at SEC [--track N|NAME,M]",
            &[("at", Ty::Sec), ("track", Ty::Trks), LTS[0], LTS[1]],
            clips::split,
        ),
        &["at"],
    )),
    takes(need(
        verb(
            "clip set",
            "clip set <project> --track N|NAME --clip K [--volume DB] [--fade-in SEC] \
        [--fade-out SEC] [--fade-in-shape S] [--fade-out-shape S]",
            &[
                ("track", Ty::Trk),
                ("clip", Ty::Idx),
                ("volume", Ty::Num),
                ("fade-in", Ty::Sec),
                ("fade-out", Ty::Sec),
                ("fade-in-shape", Ty::Choice(SHAPES)),
                ("fade-out-shape", Ty::Choice(SHAPES)),
                LT[0],
                LT[1],
            ],
            clips::set,
        ),
        &["track", "clip"],
    )),
    takes(need(
        verb(
            "clip trim",
            "clip trim <project> --track N|NAME --clip K [--start SEC] [--end SEC]",
            &[("track", Ty::Trk), ("clip", Ty::Idx), ("start", Ty::Sec), ("end", Ty::Sec), LT[0], LT[1]],
            clips::trim,
        ),
        &["track", "clip"],
    )),
    takes(need(
        verb(
            "range delete",
            "range delete <project> --from SEC --to SEC [--track N|NAME,M]",
            &[("from", Ty::Sec), ("to", Ty::Sec), ("track", Ty::Trks), LTS[0], LTS[1]],
            clips::range_delete,
        ),
        &["from", "to"],
    )),
    takes(need(
        verb(
            "range keep",
            "range keep <project> --from SEC --to SEC [--track N|NAME,M]",
            &[("from", Ty::Sec), ("to", Ty::Sec), ("track", Ty::Trks), LTS[0], LTS[1]],
            clips::range_keep,
        ),
        &["from", "to"],
    )),
    takes(need(
        verb(
            "range insert",
            "range insert <project> --at SEC --length SEC [--track N|NAME,M]",
            &[("at", Ty::Sec), ("length", Ty::Sec), ("track", Ty::Trks), LTS[0], LTS[1]],
            clips::range_insert,
        ),
        &["at", "length"],
    )),
    any(need(
        verb(
            "marker add",
            "marker add <project> --at SEC [--name TEXT]",
            &[("at", Ty::Sec), ("name", Ty::Str)],
            clips::marker_add,
        ),
        &["at"],
    )),
    any(need(
        verb("marker remove", "marker remove <project> --marker N", &[("marker", Ty::Idx)], clips::marker_remove),
        &["marker"],
    )),
    any(need(
        verb(
            "marker set",
            "marker set <project> --marker N [--name TEXT] [--at SEC]",
            &[("marker", Ty::Idx), ("name", Ty::Str), ("at", Ty::Sec)],
            clips::marker_set,
        ),
        &["marker"],
    )),
    Verb { write: false, kind: Kind::Script, ..verb("script info", "script info <project>", &[], tracks::script_info) },
];

/// a mistyped command -> the closest name with as many words; live names are compared without "live "
fn guess(argv: &[String]) -> Option<&'static str> {
    let names: Vec<&str> = ALL.iter().chain(LIVE).copied().collect();
    let bare = |n: &'static str| n.strip_prefix("live ").unwrap_or(n);
    [3, 2, 1].into_iter().find_map(|k| {
        let of: Vec<&str> = names.iter().copied().filter(|n| bare(n).split(' ').count() == k).collect();
        let words = argv.iter().take(k).cloned().collect::<Vec<_>>().join(" ");
        let hit = near(&words, &of.iter().map(|n| bare(n)).collect::<Vec<_>>())?;
        of.into_iter().find(|n| bare(n) == hit)
    })
}

/// the Node verb argv starts with (longest name first)
pub fn verb_of(argv: &[String]) -> Option<&'static str> {
    [3, 2, 1].into_iter().find_map(|k| {
        let words = argv.iter().take(k).cloned().collect::<Vec<_>>().join(" ");
        ALL.iter().copied().find(|n| *n == words)
    })
}

pub fn unknown(argv: &[String]) -> Fail {
    let hint = guess(argv).map_or(String::new(), |g| format!("; did you mean \"{g}\"?"));
    let said = argv.iter().take(2).cloned().collect::<Vec<_>>().join(" ");
    Fail::new("UNKNOWN_COMMAND", format!("unknown command \"{said}\"{hint} Run sori --help (or sori help COMMAND)"))
}

/// argv (after the verb name) -> the flags, or a BAD_ARG error with the verb's usage
pub fn parse(v: &Verb, rest: &[String]) -> Result<Parsed, Fail> {
    let check = || {
        let p = parse_flags(rest, v.flags)?;
        if p.pos.len() != 1 {
            return Err(bad("wrong number of arguments"));
        }
        let given = |k: &str| p.o.contains_key(k) || (v.takes && k == "track" && p.o.contains_key("take"));
        if let Some(k) = v.need.iter().find(|k| !given(k)) {
            let more = if v.takes && *k == "track" { " (a script project: --line NAME --take N)" } else { "" };
            return Err(bad(format!("--{k} is required{more}")));
        }
        Ok(p)
    };
    check().map_err(|mut e: Fail| {
        let more = if v.takes { " (a script project: --line NAME, --take for --track)" } else { "" };
        e.usage = Some(format!("sori {}{more}", v.usage));
        e
    })
}
