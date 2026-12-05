//! The Rust sori against the Node CLI (src/cli/sori.js) on copies of the sori-core fixtures and damaged versions
//! of them: the same stdout and exit code for every step, the same saved project (source ids aside: JS makes new
//! ones on every load). Skipped with a note when node is missing.
mod run;
use run::{fixture, has_node, rewrite, same, Res};
use serde_json::json;

const P: &str = "p.vproj";
type Files = Vec<(&'static str, Vec<u8>)>;
fn plain() -> Res<Files> {
    Ok(vec![(P, fixture("project.vproj")?)])
}
/// an older or hand-edited file: missing colors and effects, values out of range, a name that is a number
fn messy_plain() -> Res<Files> {
    let b = rewrite(&fixture("project.vproj")?, |h| {
        let t = &mut h["tracks"];
        t[1].as_object_mut()?.remove("color");
        t[1]["name"] = json!("say \"hi\" 😀 \\ 영희");
        t[0]["fx"]["comp"]["ratio"] = json!(99);
        t[0]["fx"].as_object_mut()?.remove("eq");
        t[0]["fx"]["reverb"]["on"] = json!("yes");
        t.as_array_mut()?.push(json!({ "name": "빈 트랙", "gain": "0.5", "pan": 7 }));
        h["master"]["gainDb"] = json!("3");
        h["master"]["fx"]["limiter"]["drive"] = json!(-5);
        h["markers"].as_array_mut()?.push(json!({ "frame": 50, "name": 12345 }));
        Some(())
    })?;
    Ok(vec![(P, b)])
}
/// a script with escapes, repeated and missing numbers, a character named with digits, looks under escaped names
fn messy_script() -> Res<Files> {
    let b = rewrite(&fixture("script.vproj")?, |h| {
        let s = &mut h["script"];
        s["lines"][0]["char"] = json!("  캐릭터\\[A\\]  ");
        let chars = s["chars"].as_object_mut()?;
        let a = chars.shift_remove("캐릭터A")?;
        chars.insert("캐릭터\\[A\\]".into(), a);
        chars.remove("캐릭터B");
        chars.insert("유령".into(), json!({ "color": "#123456" }));
        let lines = s["lines"].as_array_mut()?;
        lines.push(json!({ "char": "2", "num": 5, "text": "숫자 이름" }));
        lines.push(json!({ "char": "캐릭터B", "num": 1, "text": "중복 \\(괄호\\)", "memo": "  " }));
        lines.push(json!({ "char": "캐릭터B", "num": "0", "text": "영" }));
        lines.push(json!({ "char": "", "num": "1-01", "text": "이름 없음" }));
        lines.push(json!({ "char": "10", "num": " 007 ", "text": "x".repeat(2100) }));
        s["line"] = json!(9);
        Some(())
    })?;
    Ok(vec![(P, b)])
}

#[test]
fn reading_matches() -> Res {
    if !has_node() {
        return Ok(());
    }
    let mut files = plain()?;
    files.push(("s.vproj", fixture("script.vproj")?));
    files.push(("old.vproj", fixture("legacy-v3.vproj")?));
    files.push(("thin.vproj", fixture("thin.vproj")?));
    files.push(("notes.txt", b"not a project".to_vec()));
    let steps: &[&[&str]] = &[
        &["info", P],
        &["info", "s.vproj"],
        &["script info", "s.vproj"],
        &["script", "info", "s.vproj"],
        &["script", "info", "old.vproj"],
        &["script", "info", P],
        &["info", "thin.vproj"],
        &["info", "notes.txt"],
        &["info", "missing.vproj"],
        &["info", "./sub/../p.vproj"],
        &["info"],
        &["info", P, "extra"],
        &["info", P, "--x"],
        &["trak", "add", P],
        &["expor", P],
        &["state"],
        &["clip"],
    ];
    same("reading", &files, steps)?;
    same("reading-messy", &messy_plain()?, &[&["info", P]])?;
    same("reading-script", &messy_script()?, &[&["script", "info", P]])?;
    Ok(())
}

#[test]
fn track_commands_match() -> Res {
    if !has_node() {
        return Ok(());
    }
    let steps: &[&[&str]] = &[
        &["track", "add", P, "--type", "voice", "--name", " \"따옴표\" 😀 보컬2 "],
        &["track", "add", P, "--type", "duplicate", "--track", "보컬1"],
        &["track", "add", P, "--type", "duplicate"],
        &["track", "add", P, "--track", "9"],
        &["track", "add", P, "--track", "보컬"],
        &["track", "add", P, "--track", "99999999999999999999999"],
        &["track", "add", P, "--name", "   "],
        &["track", "add", P, "--type", "musc"],
        &["track", "add", P, "--type", "music", "--track", "1"],
        &["track", "add", P, "--type", "sfx"],
        &["track", "add", P],
        &["track", "set", P, "--track", "2", "--volume", "-3", "--pan", "0.30000000000000004", "--mute", "off"],
        &["track", "set", P, "--track", "2", "--color", " f472b6 ", "--solo", "on", "--name", "x".repeat(120).leak()],
        &["track", "set", P, "--track", "3", "--volume", "-60.5", "--pan", "-7"],
        &["track", "set", P, "--track", "3", "--volume", "6.5"],
        &["track", "set", P, "--track", "3", "--volume", "0x10"],
        &["track", "set", P, "--track", "3", "--color", "zz1234"],
        &["track", "set", P, "--track", "3"],
        &["track", "set", P, "--track", "3", "--mute", "yes"],
        &["track", "set", P, "--volum", "1"],
        &["track", "set", P, "--track"],
        &["track", "set", P, "--track=1", "--pan=0.1"],
        &["track", "move", P, "--track", "1", "--to", "99"],
        &["track", "move", P, "--track", "보컬1", "--to", "1"],
        &["track", "remove", P, "--track", "2"],
        &["track", "remove", P],
        &["tempo", P, "--bpm", "120.5", "--beats", "13", "--grid", "beats"],
        &["tempo", P, "--bpm", "-0.5", "--beats", "0"],
        &["tempo", P, "--beats", "2.5"],
        &["tempo", P],
        &["info", P],
    ];
    same("tracks", &plain()?, steps)?;
    let steps: &[&[&str]] = &[&["track", "add", P], &["track", "add", P, "--type", "duplicate", "--track", "2"]];
    same("tracks-messy", &messy_plain()?, steps)?;
    same("new", &plain()?, &[&["new", "n.vproj", "--rate", "44100"], &["new", P], &["new", "m.vproj", "--rate", "1"]])?;
    Ok(())
}

#[test]
fn clip_and_range_commands_match() -> Res {
    if !has_node() {
        return Ok(());
    }
    let steps: &[&[&str]] = &[
        &["clip", "set", P, "--track", "1", "--clip", "1", "--volume", "-6", "--fade-in", "0.5", "--fade-out", "99"],
        &["clip", "set", P, "--track", "1", "--clip", "1", "--fade-in-shape", "linear", "--fade-out-shape", "fast"],
        &["clip", "set", P, "--track", "1", "--clip", "2", "--volume", "40"],
        &["clip", "set", P, "--track", "1", "--clip", "9", "--volume", "1"],
        &["clip", "set", P, "--track", "1", "--clip", "1"],
        &["clip", "move", P, "--track", "1", "--clip", "2", "--to-track", "2", "--to", "0.01"],
        &["clip", "move", P, "--track", "2", "--clip", "1", "--to", "0:00.2"],
        &["clip", "move", P, "--track", "2", "--clip", "1"],
        &["clip", "move", P, "--track", "1", "--clip", "1", "--line", "a"],
        &["clip", "trim", P, "--track", "2", "--clip", "2", "--start", "0", "--end", "0.05"],
        &["clip", "trim", P, "--track", "1", "--clip", "1", "--start", "1:00"],
        &["clip", "split", P, "--at", "0.05"],
        &["clip", "split", P, "--at", "0.03", "--track", "2,1,2"],
        &["clip", "split", P, "--at", "1000"],
        &["clip", "split", P, "--at", "1:60"],
        &["clip", "delete", P, "--track", "1", "--clip", "1"],
        &["range", "delete", P, "--from", "0.01", "--to", "0.03"],
        &["range", "delete", P, "--from", "0.03", "--to", "0.01"],
        &["range", "insert", P, "--at", "0.02", "--length", "0.1", "--track", "1"],
        &["range", "insert", P, "--at", "0.02", "--length", "0.1"],
        &["range", "insert", P, "--at", "0.02", "--length", "0"],
        &["range", "keep", P, "--from", "0.015", "--to", "0.2", "--track", "트랙 2"],
        &["info", P],
    ];
    same("clips", &plain()?, steps)?;
    same("clips-take-on-plain", &plain()?, &[&["clip", "split", P, "--at", "0.05", "--take", "1"]])?;
    Ok(())
}

#[test]
fn marker_commands_match() -> Res {
    if !has_node() {
        return Ok(());
    }
    let steps: &[&[&str]] = &[
        &["marker", "add", P, "--at", "0.1"],
        &["marker", "add", P, "--at", "0.1"],
        &["marker", "add", P, "--at", "0.0001", "--name", "  앞 \"q\" 😀  "],
        &["marker", "set", P, "--marker", "1", "--at", "1:02:03"],
        &["marker", "set", P, "--marker", "2", "--name", "새 이름"],
        &["marker", "set", P, "--marker", "2"],
        &["marker", "remove", P, "--marker", "5"],
        &["marker", "remove", P, "--marker", "1"],
        &["info", P],
    ];
    same("markers", &plain()?, steps)?;
    let steps: &[&[&str]] =
        &[&["tempo", P, "--bpm", "100"], &["marker", "add", P, "--at", "0.01", "--name", "x"], &["script", "info", P]];
    same("script-saves", &messy_script()?, steps)?;
    same("script-plain", &[(P, fixture("script.vproj")?)], &[&["marker", "add", P, "--at", "2"]])?;
    Ok(())
}
