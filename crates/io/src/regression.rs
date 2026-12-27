//! Small, deterministic fixtures exercise the decoder past its ZIP checks.
//! All paths stay within a fresh test directory.
use super::*;
use std::{fs, path::PathBuf};

struct Temp(PathBuf);
impl Temp {
    fn new() -> Self {
        let path = std::env::temp_dir().join(format!("luma-io-checks-{}", ProjectId::new()));
        fs::create_dir(&path).unwrap();
        Self(path)
    }
    fn names(&self) -> Vec<String> {
        let mut names = fs::read_dir(&self.0)
            .unwrap()
            .map(|item| item.unwrap().file_name().into_string().unwrap())
            .collect::<Vec<_>>();
        names.sort();
        names
    }
}
impl Drop for Temp {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.0);
    }
}

fn project() -> Project {
    let mut p = luma_document::blank("Saved");
    let mut c = Clip::new("Action", FRAME * 2);
    let cue = audio::from_pcm(vec![0, 0, 1, 0, 2, 0, 3, 0]).unwrap();
    for i in 0..2 {
        c.events.push(Event {
            id: KeyId::new(),
            tick: i * FRAME,
            name: "Cue".into(),
            audio: Some(cue.clone()),
        });
    }
    p.rigs[0].clips.push(c);
    p.assets.push(Asset {
        id: AssetId::new(),
        name: "Dot".into(),
        width: 2,
        height: 1,
        pixels: vec![82, 0, 32, 255, 70, 30, 10, 127].into(),
    });
    p
}

#[test]
fn original_content_checks_cover_same_revision_audio_pixels_ids_and_backup() -> Result<()> {
    let t = Temp::new();
    let path = t.0.join("work.rigproj");
    let backup = t.0.join("work.rigproj.bak");
    let original = project();
    let hash = save_with_digest(&path, &original, 7, None)?;
    let bytes = fs::read(&path).unwrap();
    assert_eq!(hash, digest(&bytes));
    let mut next = original.clone();
    next.name = "Next".into();
    for change in 0..3 {
        let mut replacement = original.clone();
        match change {
            0 => replacement.rigs[0].clips[0].events[0].audio = Some(audio::from_pcm(vec![0; 8])?),
            1 => replacement.assets[0].pixels = vec![1; 8].into(),
            _ => replacement.rigs[0].clips[0].events[0].id = KeyId::new(),
        }
        let other = encode(&replacement, 7)?;
        fs::write(&path, &other).unwrap();
        assert!(
            save_checked_snapshot(&path, &next, 8, 7, &original)
                .unwrap_err()
                .starts_with("REVISION_CONFLICT")
        );
        assert!(
            save_with_digest(&path, &next, 8, Some((7, &hash)))
                .unwrap_err()
                .starts_with("REVISION_CONFLICT")
        );
        assert_eq!(fs::read(&path).unwrap(), other);
        assert_eq!(t.names(), ["work.rigproj"]);
        fs::write(&path, &bytes).unwrap();
        fs::write(&backup, &other).unwrap();
        assert!(save_checked_snapshot(&path, &next, 8, 7, &original).is_err());
        assert_eq!(fs::read(&path).unwrap(), bytes);
        assert_eq!(fs::read(&backup).unwrap(), other);
        fs::remove_file(&backup).unwrap();
    }
    save_checked_snapshot(&path, &next, 8, 7, &original)?;
    assert_eq!(load(&path)?, (next, 8));
    assert_eq!(fs::read(backup).unwrap(), bytes);
    assert_eq!(t.names(), ["work.rigproj", "work.rigproj.bak"]);
    Ok(())
}

#[test]
fn failed_staging_and_competing_publication_preserve_prior_files() -> Result<()> {
    let t = Temp::new();
    let current = t.0.join("existing");
    fs::write(&current, b"kept").unwrap();
    let failure = publish::staged_bytes(&current, b"replacement", true, || {
        assert_eq!(fs::read(&current).unwrap(), b"kept");
        assert_eq!(t.names().len(), 2);
        Err("injected precommit failure".into())
    });
    assert_eq!(failure, Err("injected precommit failure".into()));
    assert_eq!(fs::read(&current).unwrap(), b"kept");
    assert_eq!(t.names(), ["existing"]);
    let output = t.0.join("published");
    let fail = publish::directory(&output, |stage| {
        fs::write(stage.join("first-page.png"), b"partial").unwrap();
        Err("injected encoder failure".into())
    });
    assert_eq!(fail, Err("injected encoder failure".into()));
    assert_eq!(t.names(), ["existing"]);
    let conflict = publish::directory(&output, |stage| {
        fs::write(stage.join("page.png"), b"art").unwrap();
        fs::create_dir(&output).unwrap();
        fs::write(output.join("winner"), b"untouched").unwrap();
        Ok(())
    });
    assert!(conflict.is_err());
    assert_eq!(t.names(), ["existing", "published"]);
    assert_eq!(fs::read(output.join("winner")).unwrap(), b"untouched");
    assert!(!output.join("page.png").exists());
    Ok(())
}

fn unpack(bytes: &[u8]) -> BTreeMap<String, Vec<u8>> {
    archive::decode(bytes)
        .unwrap()
        .into_iter()
        .map(|(name, bytes)| (name.into(), bytes.to_vec()))
        .collect()
}

#[test]
fn valid_container_does_not_mask_invalid_image_audio_or_schema() -> Result<()> {
    let p = project();
    let files = unpack(&encode(&p, 9)?);
    assert_eq!(files.len(), 5);
    for suffix in [".pcm", ".png"] {
        let key = files.keys().find(|key| key.ends_with(suffix)).unwrap();
        let mut damaged = files.clone();
        damaged.get_mut(key).unwrap()[0] ^= 1;
        assert!(
            load_bytes(&archive::encode(damaged)?)
                .unwrap_err()
                .contains("checksum")
        );
        let mut missing = files.clone();
        missing.remove(key);
        assert!(
            load_bytes(&archive::encode(missing)?)
                .unwrap_err()
                .contains("Missing")
        );
    }
    let mut unknown = files.clone();
    unknown.insert("unexpected.txt".into(), vec![0]);
    assert!(
        load_bytes(&archive::encode(unknown)?)
            .unwrap_err()
            .contains("Unexpected")
    );
    for (pointer, value) in [
        ("/assets/0/width", serde_json::json!(u32::MAX)),
        ("/assets/0/height", serde_json::json!(2)),
        ("/assets/0/id", serde_json::json!(AssetId::new())),
        (
            "/rigs/0/clips/0/events/1/audio/frames",
            serde_json::json!(4),
        ),
        (
            "/rigs/0/clips/0/events/1/audio/gain",
            serde_json::json!(15.),
        ),
        (
            "/rigs/0/clips/0/events/1/audio/sha256",
            serde_json::json!("0".repeat(64)),
        ),
        ("/id", serde_json::json!(ProjectId::new())),
    ] {
        let mut changed = files.clone();
        let mut doc: serde_json::Value = serde_json::from_slice(&changed["document.json"]).unwrap();
        *doc.pointer_mut(pointer).unwrap() = value;
        let doc = serde_json::to_vec(&doc).unwrap();
        let mut m: Manifest = serde_json::from_slice(&changed["manifest.json"]).unwrap();
        m.document_sha256 = digest(&doc);
        changed.insert("document.json".into(), doc);
        changed.insert("manifest.json".into(), serde_json::to_vec(&m).unwrap());
        assert!(
            load_bytes(&archive::encode(changed)?).is_err(),
            "accepted {pointer}"
        );
    }
    Ok(())
}

#[test]
fn project_byte_mutations_and_length_limits_fail_closed() -> Result<()> {
    let bytes = encode(&project(), 5)?;
    for n in (0..bytes.len()).step_by(7) {
        let mut damaged = bytes.clone();
        damaged[n] ^= 0x80;
        assert!(load_bytes(&damaged).is_err(), "accepted byte change at {n}");
        assert!(
            load_bytes(&bytes[..n]).is_err(),
            "accepted truncation at {n}"
        );
    }
    for n in [0, 4, 8, 14, 18, 22, 26, 28] {
        let mut damaged = bytes.clone();
        damaged[n..n + 4].fill(0xff);
        assert!(load_bytes(&damaged).is_err());
    }
    let mut trailing = bytes;
    trailing.push(0);
    assert!(load_bytes(&trailing).is_err());
    assert!(archive::encode([("x".repeat(129), vec![])].into()).is_err());
    let too_many = (0..4100)
        .map(|i| (format!("asset{i}"), Vec::new()))
        .collect();
    assert!(archive::encode(too_many).is_err());
    Ok(())
}

#[test]
fn held_video_endpoint_mixes_earlier_tails_without_triggering_future_cues() -> Result<()> {
    // Five ticks span two PCM frames. The first cue lasts six PCM frames.
    let mut c = Clip::new("Trim", 50);
    for (tick, value) in [(0, 10u8), (5, 20), (10, 90)] {
        c.events.push(Event {
            id: KeyId::new(),
            tick,
            name: "Beat".into(),
            audio: Some(audio::from_pcm([value, 0, value, 0].repeat(6))?),
        });
    }
    let l = |input: Vec<u8>| {
        input
            .as_chunks::<4>()
            .0
            .iter()
            .map(|s| s[0])
            .collect::<Vec<_>>()
    };
    assert_eq!(l(audio::mix_range(&c, 0, 5, false, 2)?), [10, 10]);
    assert_eq!(
        l(audio::mix_range(&c, 0, 5, true, 6)?),
        [10, 10, 30, 30, 30, 30]
    );
    assert_eq!(
        l(audio::mix_range(&c, 5, 5, false, 6)?),
        [30, 30, 30, 30, 20, 20]
    );
    // A nonintegral frame delay rounds audio length up. No cue exactly at
    // an exclusive endpoint may leak through a rounded PCM index.
    c.events[1].tick = 3;
    assert_eq!(l(audio::mix_range(&c, 0, 3, false, 2)?), [10, 10]);
    Ok(())
}
