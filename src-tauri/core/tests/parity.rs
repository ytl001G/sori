//! Rust against the JS app's own output (tests/fixtures/gen): the same bytes for the same input, the same samples
//! from the same bytes.
mod common;
use common::*;
use sori_core::vproj;
use sori_core::{audiopack, wav};
use std::sync::Arc;

#[test]
fn audiopack_packs_and_unpacks_like_js() -> Res {
    for c in manifest()?.pack {
        let (name, n, len) = (c.name.as_str(), c.channels, c.length);
        let chs = input(name, n, len)?;
        let js = bytes(&format!("{name}.pack"))?;
        let ours = audiopack::pack(&chs);
        assert_eq!(ours[0], c.kind, "{name}: kind");
        assert!(ours == js, "{name}: packed bytes differ from the JS ({} vs {})", ours.len(), js.len());
        let dec = audiopack::unpack(&js, n, len)?;
        assert_eq!(sound_sha(&dec), c.decoded, "{name}: decoded samples");
    }
    Ok(())
}

#[test]
fn audiopack_rejects_damage() -> Res {
    let js = bytes("voice16.pack")?;
    let longer = [&js[..], &[0]].concat();
    assert!(audiopack::unpack(&longer, 1, 4200).is_err(), "trailing bytes");
    assert!(audiopack::unpack(&js, 1, 4100).is_err(), "a stated length shorter than the stream");
    assert!(audiopack::unpack(&[16, 255], 1, 1000).is_err());
    assert!(audiopack::unpack(&[9], 1, 1).is_err());
    assert!(audiopack::unpack(&[], 1, 1).is_err());
    // raw float32 (kind 0): channels one after another; no frames at all
    let raw: Vec<u8> =
        [0u8].into_iter().chain([0.5f32, -1.0, 0.25, 2.0].iter().flat_map(|v| v.to_le_bytes())).collect();
    assert_eq!(audiopack::unpack(&raw, 2, 2)?, [vec![0.5, -1.0], vec![0.25, 2.0]]);
    assert_eq!(audiopack::unpack(&[0], 2, 0)?, [Vec::<f32>::new(), vec![]]);
    for i in 1..js.len() {
        let mut bad = js.to_vec(); // a copy per case: each one damages another byte of the same file
        bad[i] ^= 0x5a;
        let _ = audiopack::unpack(&bad, 1, 4200); // any answer, never a panic
    }
    Ok(())
}

#[test]
fn wav_encodes_like_js_and_reads_back() -> Res {
    for c in manifest()?.wav {
        let (n, len, rate, bits) = (c.channels, c.length, c.rate, c.bits);
        let chs = input(&c.input, n, len)?;
        let js = bytes(&c.file)?;
        assert!(wav::encode_wav(&chs, rate, bits) == js, "{bits}-bit WAV bytes differ from the JS");
        let back = wav::read_wav(&js)?;
        assert_eq!((back.sample_rate, back.ch.len(), back.ch[0].len()), (rate, n, len));
        let step = if bits == 16 { 2.5 / 32767.0 } else { 2.0 / 8388607.0 }; // dither, rounding, scale
        for (x, y) in chs.iter().flatten().zip(back.ch.iter().flatten()) {
            let want = if x.is_nan() { 0.0 } else { x.clamp(-1.0, 1.0) };
            assert!((want - y).abs() <= step, "{bits}-bit: {x} read as {y}");
        }
    }
    Ok(())
}

#[test]
fn wav_reads_float32() -> Res {
    let samples = [0.5f32, -0.25, 1.5, 0.0];
    let mut b =
        b"RIFF\0\0\0\0WAVEfmt \x10\0\0\0\x03\0\x02\0\x80\xbb\0\0\0\0\0\0\x08\0\x20\0LIST\x03\0\0\0abc\0".to_vec();
    b.extend_from_slice(b"data\x10\0\0\0");
    samples.iter().for_each(|v| b.extend_from_slice(&v.to_le_bytes()));
    let w = wav::read_wav(&b)?;
    assert_eq!((w.sample_rate, w.ch), (48000, vec![vec![0.5, 1.5], vec![-0.25, 0.0]]));
    assert!(wav::read_wav(b"RIFF").is_err());
    Ok(())
}

#[test]
fn vproj_opened_and_saved_again_is_the_same_file() -> Res {
    for (file, key) in [("project.vproj", "project"), ("script.vproj", "script")] {
        let js = bytes(file)?;
        let p = vproj::load(&js, None)?;
        assert!(p.damaged.is_empty(), "{file}");
        let shas: Vec<String> = sources(&p).iter().map(|s| sound_sha(s.ch())).collect();
        assert_eq!(Some(&shas), manifest()?.vproj.get(key), "{file}: decoded samples");
        assert!(vproj::save_project(&p)? == js, "{file}: saved again, the bytes differ");
        assert!(vproj::save_project(&repacked(&p, ""))? == js, "{file}: packed by Rust, the bytes differ");
        let out = std::env::temp_dir().join(format!("sori-parity-{}-{file}", std::process::id()));
        vproj::save(&out, &p)?;
        assert!(std::fs::read(&out)? == js, "{file}: saved to disk (streamed), the bytes differ");
        std::fs::remove_file(&out)?;
    }
    Ok(())
}

#[test]
fn vproj_reads_the_project_as_saved() -> Res {
    let p = vproj::load(&bytes("project.vproj")?, None)?;
    assert_eq!((p.sample_rate, p.bpm, p.beats, p.grid), (44100, 96.5, 3, vproj::Grid::Beats));
    assert_eq!(
        p.markers.iter().map(|m| (m.frame, m.name.as_str())).collect::<Vec<_>>(),
        [(100, "시작"), (2400, "후렴 \"따옴표\" \\ 줄\n바꿈\t탭\u{1}\u{7f} \u{1F600}")]
    );
    let [t1, t2] = &p.tracks[..] else { return Err("project.vproj: not 2 tracks".into()) };
    assert_eq!((t1.name.as_str(), t1.gain, t1.pan, t2.mute), ("보컬1", 0.8, 0.1 + 0.2 - 0.5, true));
    let c = &t1.clips[0];
    assert_eq!((c.fade_in, c.fade_out, c.fade_in_shape.as_deref(), t1.clips[1].gain), (100, 240, Some("smooth"), 1e-7));
    assert!(Arc::ptr_eq(&t1.clips[1].src, &t2.clips[0].src), "a shared source stays shared");
    let s = vproj::load(&bytes("script.vproj")?, None)?.script.ok_or("no script in script.vproj")?;
    assert_eq!((s.line, s.lines.len(), s.lines[0].star, s.lines[0].redo), (1, 3, Some(1), true));
    Ok(())
}

#[test]
fn vproj_backup_takes_its_sound_from_the_pool() -> Res {
    let js = bytes("thin.vproj")?;
    let p = vproj::load(&js, Some(&pool))?;
    assert!(p.damaged.is_empty());
    let (thin, blobs) = vproj::save_thin(&p)?;
    assert!(thin == js, "the backup file differs");
    for b in blobs {
        assert_eq!(pool(&b.hash).as_deref(), Some(&b.blob[..]), "pool blob {}", b.hash);
    }
    let err = vproj::load(&js, None).err().map(|e| e.to_string()).unwrap_or_default();
    assert!(err.contains("백업에서 열기"), "{err}");
    let missing = vproj::load(&js, Some(&|_: &str| None))?;
    let labels = ["캐릭터A-001 테이크 1", "캐릭터A-001 테이크 2", "캐릭터B-001 테이크 1", "캐릭터A-1-01 테이크 1"];
    assert_eq!(missing.damaged, labels);
    Ok(())
}

#[test]
fn vproj_v3_file_opens_and_saves_as_v4() -> Res {
    let p = vproj::load(&bytes("legacy-v3.vproj")?, None)?;
    assert!(vproj::save_project(&p)? == bytes("script.vproj")?, "an old file saved again: the JS v4 bytes");
    Ok(())
}

#[test]
fn vproj_damaged_source_opens_as_silence() -> Res {
    let mut b = bytes("project.vproj")?;
    let start = (12 + u32::from_le_bytes(b[8..12].try_into()?) as usize).div_ceil(4) * 4;
    b[start + 9] ^= 4; // inside the first blob (s1, used by 보컬1 only)
    let p = vproj::load(&b, None)?;
    assert_eq!(p.damaged, ["보컬1"]);
    assert!(p.tracks[0].clips[0].src.ch()[0].iter().all(|&v| v == 0.0));
    assert!(vproj::load(&vproj::save_project(&p)?, None)?.damaged.is_empty(), "saved again: silence, fine");
    Ok(())
}

/// project.vproj with its JSON head changed by `f` (the sound bytes kept)
fn rewrite(f: impl Fn(&mut serde_json::Value)) -> Res<Vec<u8>> {
    let b = bytes("project.vproj")?;
    let jlen = u32::from_le_bytes(b[8..12].try_into()?) as usize;
    let mut meta: serde_json::Value = serde_json::from_slice(&b[12..12 + jlen])?;
    f(&mut meta);
    let json = serde_json::to_vec(&meta)?;
    let mut out = b[..8].to_vec();
    out.extend_from_slice(&(json.len() as u32).to_le_bytes());
    out.extend_from_slice(&json);
    out.resize((12 + json.len()).div_ceil(4) * 4, 0);
    out.extend_from_slice(&b[(12 + jlen).div_ceil(4) * 4..]);
    Ok(out)
}

#[test]
fn vproj_refuses_huge_numbers_in_the_head_without_a_panic() -> Res {
    use serde_json::json;
    assert!(vproj::load(&rewrite(|_| {})?, None).is_ok(), "the rewrite itself keeps the file whole");
    let big = || json!(9007199254740991i64); // 2^53 - 1
    let clip = |k: &str| format!("/tracks/0/clips/0/{k}");
    let cases = [
        vec![(clip("offset"), json!(9e18)), (clip("length"), json!(9e18))], // a sum past i64
        vec![(clip("offset"), big()), (clip("length"), big())],
        vec![("/sources/0/length".into(), json!(1e15))], // damaged: silence this long does not fit in memory
        vec![("/sources/0/size".into(), big()), ("/sources/1/size".into(), big())],
        vec![("/sources/1/byteOffset".into(), json!(-1))],
    ];
    for edits in cases {
        // a copy per run: the closure may run again (Fn), so it cannot give its values away
        let b =
            rewrite(|m| edits.iter().for_each(|(at, v)| m.pointer_mut(at).into_iter().for_each(|x| *x = v.clone())))?;
        assert!(b != bytes("project.vproj")?, "{edits:?}: nothing was changed");
        assert!(vproj::load(&b, None).is_err(), "{edits:?}");
    }
    Ok(())
}

#[test]
fn vproj_rejects_garbage() -> Res {
    let err = |b: &[u8]| vproj::load(b, None).err().map(|e| e.to_string()).unwrap_or_default();
    assert!(err(&[0; 20]).contains("Sori 프로젝트가 아니에요"));
    let mut b = bytes("project.vproj")?;
    assert!(err(&b[..b.len() - 8]).contains("손상"));
    b[4] = 9;
    assert!(err(&b).contains("새 버전"));
    Ok(())
}
