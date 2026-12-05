//! Effect settings as the JS loader leaves them (src/core/fxparams.js): every field present and inside its range,
//! `on` first, and the name of the built-in preset they match (sori info).
use serde_json::{Map, Value};
use sori_core::js;

/// (key, min, max, default, keep: describes the recording, presets leave it)
type Field = (&'static str, f64, f64, f64, bool);
const fn f(key: &'static str, min: f64, max: f64, value: f64) -> Field {
    (key, min, max, value, false)
}

const EQ: &[Field] = &[
    f("lowcut", 0.0, 1000.0, 0.0),
    f("low", -15.0, 15.0, 0.0),
    f("lowFreq", 40.0, 500.0, 120.0),
    f("mid", -15.0, 15.0, 0.0),
    f("midFreq", 200.0, 5000.0, 1000.0),
    f("midQ", 0.3, 8.0, 0.9),
    f("high", -15.0, 15.0, 0.0),
    f("highFreq", 2000.0, 16000.0, 8000.0),
    f("highcut", 2000.0, 20000.0, 20000.0),
];
const COMP: &[Field] = &[
    f("threshold", -60.0, 0.0, -18.0),
    f("ratio", 1.0, 20.0, 4.0),
    f("attack", 0.1, 200.0, 10.0),
    f("release", 10.0, 1000.0, 120.0),
    f("makeup", 0.0, 24.0, 0.0),
];
const REVERB: &[Field] = &[
    f("size", 0.0, 100.0, 60.0),
    f("decay", 0.0, 100.0, 60.0),
    f("wet", 0.0, 100.0, 30.0),
    f("bright", 0.0, 100.0, 50.0),
];
const ECHO: &[Field] = &[f("delayMs", 20.0, 2000.0, 300.0), f("feedback", 0.0, 90.0, 40.0), f("wet", 0.0, 100.0, 50.0)];
const LIMITER: &[Field] = &[f("ceiling", -6.0, 0.0, -1.0), f("drive", 0.0, 12.0, 0.0)];
const HUM: &[Field] = &[("freq", 50.0, 60.0, 60.0, true), f("count", 1.0, 5.0, 3.0)];
const DEESS: &[Field] = &[f("amount", 0.0, 20.0, 6.0), f("freq", 3000.0, 10000.0, 5000.0)];
const MASTER_GAIN: Field = f("gainDb", -24.0, 12.0, 0.0);

pub const TRACK_KINDS: &[&str] = &["hum", "eq", "comp", "deess", "reverb", "echo"];
pub const MASTER_KINDS: &[&str] = &["eq", "comp", "reverb", "echo", "limiter"];

fn fields(kind: &str) -> &'static [Field] {
    match kind {
        "eq" => EQ,
        "comp" => COMP,
        "reverb" => REVERB,
        "echo" => ECHO,
        "limiter" => LIMITER,
        "hum" => HUM,
        "deess" => DEESS,
        _ => unreachable!("no effect {kind}"),
    }
}

type Preset = (&'static str, &'static [(&'static str, f64)]);
const EQ_P: &[Preset] = &[
    ("목소리 또렷하게", &[("lowcut", 80.0), ("low", -2.0), ("mid", 2.0), ("midFreq", 3000.0), ("high", 3.0)]),
    ("웅웅거림 줄이기", &[("lowcut", 120.0), ("low", -4.0), ("mid", -3.0), ("midFreq", 300.0), ("high", 0.0)]),
    (
        "라디오 느낌",
        &[("lowcut", 400.0), ("low", -6.0), ("mid", 6.0), ("midFreq", 1500.0), ("high", -6.0), ("highcut", 4000.0)],
    ),
    (
        "따뜻하게",
        &[("lowcut", 40.0), ("low", 4.0), ("mid", -1.0), ("midFreq", 2500.0), ("high", -3.0), ("highcut", 16000.0)],
    ),
    ("밝게", &[("lowcut", 60.0), ("low", -1.0), ("mid", 1.0), ("midFreq", 4000.0), ("high", 5.0)]),
];
type C5 = [(&'static str, f64); 5];
const fn comp(t: f64, r: f64, a: f64, rel: f64, m: f64) -> C5 {
    [("threshold", t), ("ratio", r), ("attack", a), ("release", rel), ("makeup", m)]
}
const COMP_P: &[Preset] = &[
    ("목소리 고르게", &comp(-20.0, 3.0, 5.0, 100.0, 4.0)),
    ("팟캐스트", &comp(-24.0, 4.0, 3.0, 80.0, 6.0)),
    ("부드럽게", &comp(-14.0, 2.0, 20.0, 200.0, 2.0)),
    ("강하게", &comp(-30.0, 8.0, 1.0, 60.0, 10.0)),
    ("음악 전체", &comp(-12.0, 2.0, 30.0, 250.0, 2.0)),
];
type R4 = [(&'static str, f64); 4];
const fn rev(s: f64, d: f64, w: f64, b: f64) -> R4 {
    [("size", s), ("decay", d), ("wet", w), ("bright", b)]
}
const REVERB_P: &[Preset] = &[
    ("작은 방", &rev(20.0, 20.0, 15.0, 60.0)),
    ("은은하게", &rev(50.0, 40.0, 12.0, 50.0)),
    ("목욕탕", &rev(40.0, 55.0, 35.0, 75.0)),
    ("홀", &rev(75.0, 70.0, 28.0, 45.0)),
    ("성당", &rev(100.0, 95.0, 40.0, 35.0)),
];
const ECHO_P: &[Preset] = &[
    ("짧은 슬랩백", &[("delayMs", 90.0), ("feedback", 0.0), ("wet", 35.0)]),
    ("메아리", &[("delayMs", 350.0), ("feedback", 35.0), ("wet", 40.0)]),
    ("산울림", &[("delayMs", 700.0), ("feedback", 55.0), ("wet", 45.0)]),
    ("120BPM 박자", &[("delayMs", 500.0), ("feedback", 40.0), ("wet", 35.0)]),
];
const LIMITER_P: &[Preset] = &[
    ("기본", &[("ceiling", -1.0)]),
    ("크게", &[("ceiling", -1.0), ("drive", 4.0)]),
    ("유튜브 크게", &[("drive", 8.0)]),
];
const HUM_P: &[Preset] = &[("약하게", &[("count", 1.0)]), ("보통", &[("count", 3.0)]), ("강하게", &[("count", 5.0)])];
const DEESS_P: &[Preset] =
    &[("약하게", &[("amount", 3.0)]), ("보통", &[("amount", 6.0)]), ("강하게", &[("amount", 10.0)])];

fn presets(kind: &str) -> &'static [Preset] {
    match kind {
        "eq" => EQ_P,
        "comp" => COMP_P,
        "reverb" => REVERB_P,
        "echo" => ECHO_P,
        "limiter" => LIMITER_P,
        "hum" => HUM_P,
        "deess" => DEESS_P,
        _ => &[],
    }
}

/// a preset's value of a field: what it lists, else the default (presets sound the same whatever was set before)
pub fn preset_value(kind: &str, name: &str, key: &str) -> f64 {
    let listed = presets(kind).iter().find(|p| p.0 == name).and_then(|p| p.1.iter().find(|(k, _)| *k == key));
    let default = || fields(kind).iter().find(|x| x.0 == key).map_or(f64::NAN, |x| x.3);
    listed.map_or_else(default, |(_, v)| *v)
}

/// one effect's settings: { on, ...params } with every param present and inside its range (clampFx)
pub fn clamp_fx(kind: &str, o: Option<&Value>) -> Value {
    let mut r = Map::new();
    r.insert("on".into(), js::truthy(o.and_then(|o| o.get("on"))).into());
    for &(key, min, max, value, _) in fields(kind) {
        r.insert(key.into(), js::num(o.and_then(|o| o.get(key)), min, max, value).into());
    }
    Value::Object(r)
}

pub fn clamp_chain(kinds: &[&str], o: Option<&Value>) -> Value {
    Value::Object(kinds.iter().map(|k| ((*k).to_owned(), clamp_fx(k, o.and_then(|o| o.get(*k))))).collect())
}

pub fn clamp_master(m: Option<&Value>) -> Value {
    let (key, min, max, value, _) = MASTER_GAIN;
    let gain = js::num(m.and_then(|m| m.get(key)), min, max, value);
    serde_json::json!({ "gainDb": gain, "fx": clamp_chain(MASTER_KINDS, m.and_then(|m| m.get("fx"))) })
}

/// name of the preset whose values all match, or null
fn match_preset(kind: &str, v: &Value) -> Value {
    let val = |k: &str| v.get(k).and_then(Value::as_f64).unwrap_or(f64::NAN);
    let keys = || fields(kind).iter().filter(|x| !x.4);
    let same = |p: &&Preset| keys().all(|x| (val(x.0) - preset_value(kind, p.0, x.0)).abs() < 1e-9);
    presets(kind).iter().find(same).map_or(Value::Null, |p| p.0.into())
}

/// an effect chain as sori info shows it: each effect's settings and its preset
pub fn chain_info(kinds: &[&str], c: &Value) -> Value {
    let one = |k: &str| {
        // a copy: the answer is a new JSON object beside the project's own settings, which stay as they are
        let mut v = c[k].as_object().cloned().unwrap_or_default();
        v.insert("preset".into(), match_preset(k, &c[k]));
        Value::Object(v)
    };
    Value::Object(kinds.iter().map(|k| ((*k).to_owned(), one(k))).collect())
}
