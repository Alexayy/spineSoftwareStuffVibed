use luma_core::*;
use luma_io::{ExportProfile, Media, audio};
use std::{
    fs,
    path::PathBuf,
    process::Command,
    sync::{Arc, atomic::AtomicBool},
};
struct Work(PathBuf);
impl Work {
    fn new() -> Self {
        let p = std::env::temp_dir().join(ProjectId::new().to_string());
        fs::create_dir(&p).unwrap();
        Self(p)
    }
}
impl Drop for Work {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.0);
    }
}
fn fixture() -> Project {
    let mut p = luma_document::demo();
    let c = &mut p.rigs[0].clips[0];
    let mut pcm = vec![0; 4800 * 4];
    pcm[0..2].copy_from_slice(&30000_i16.to_le_bytes());
    pcm[2..4].copy_from_slice(&(-30000_i16).to_le_bytes());
    pcm[4..6].copy_from_slice(&2000_i16.to_le_bytes());
    let mut a = audio::from_pcm(pcm).unwrap();
    a.gain = 0.5;
    a.balance = -1.;
    c.events = [FRAME, FRAME, FRAME, FRAME * 2]
        .into_iter()
        .map(|tick| Event {
            id: KeyId::new(),
            tick,
            name: "marker".into(),
            audio: Some(a.clone()),
        })
        .collect();
    p
}
#[test]
fn project_audio_is_deduplicated_hashed_and_sample_accurate() -> Result<()> {
    let tmp = Work::new();
    let path = tmp.0.join("cues.rigproj");
    let mut p = fixture();
    luma_io::save(&path, &p, 4, false)?;
    let (loaded, revision) = luma_io::load(&path)?;
    assert_eq!(revision, 4);
    assert_eq!(p, loaded);
    let c = &loaded.rigs[0].clips[0];
    let a = c.events[0].audio.as_ref().unwrap();
    let b = c.events[3].audio.as_ref().unwrap();
    assert!(Arc::ptr_eq(&a.pcm, &b.pcm));
    assert_eq!(a.peaks[0], 30000);
    let bytes = audio::mix(c, 0, 4800)?;
    assert!(bytes[..1600 * 4].iter().all(|v| *v == 0));
    assert_eq!(bytes[6400..6404], [255, 127, 0, 0]);
    let trim = audio::mix(c, FRAME + 3, 100)?;
    assert_eq!(trim[0..2], 3000_i16.to_le_bytes());
    assert!(audio::mix(c, 0, usize::MAX).is_err());
    assert!(audio::from_pcm(vec![0; 3]).is_err());
    let event = &mut p.rigs[0].clips[0].events[0];
    event.audio.as_mut().unwrap().sha256 = "0".repeat(64);
    assert!(luma_io::save(&path, &p, 5, true).is_err());
    assert_eq!(luma_io::load(&path)?.1, 4);
    Ok(())
}
#[test]
#[ignore = "requires /usr/bin/ffmpeg with WAV, MP3, Vorbis and PNG codecs"]
fn codec_import_and_sample_exact_video_trim() -> Result<()> {
    let tmp = Work::new();
    let p = fixture();
    let c = &p.rigs[0].clips[0];
    let source = tmp.0.join("test.pcm");
    fs::write(&source, &*c.events[0].audio.as_ref().unwrap().pcm).unwrap();
    for ext in ["wav", "ogg", "mp3"] {
        let path = tmp.0.join(format!("test.{ext}"));
        assert!(
            Command::new("/usr/bin/ffmpeg")
                .args([
                    "-loglevel",
                    "error",
                    "-f",
                    "s16le",
                    "-ar",
                    "48000",
                    "-ac",
                    "2",
                    "-i"
                ])
                .arg(&source)
                .arg(&path)
                .status()
                .unwrap()
                .success()
        );
        let cue = audio::import(&path)?;
        assert!(cue.frames > 4000 && cue.frames < 6500);
        assert!(cue.peaks[0] > 1000);
    }
    for media in [Media::Avi, Media::Mov] {
        let mut profile = ExportProfile::images(media, 6, 64);
        let ext = if media == Media::Avi { "avi" } else { "mov" };
        let dest = tmp.0.join(ext);
        profile.audio = true;
        profile.clip = Some(c.id);
        profile.start_tick = FRAME;
        profile.end_tick = Some(7 * FRAME);
        luma_io::export_profile(&dest, &p, &profile, &AtomicBool::new(false))?;
        assert!(!dest.join("mix.pcm").exists());
        let decoded = Command::new("/usr/bin/ffmpeg")
            .args(["-loglevel", "error", "-i"])
            .arg(dest.join(format!("animation.{ext}")))
            .args(["-map", "0:a:0", "-f", "s16le", "pipe:1"])
            .output()
            .unwrap();
        assert!(decoded.status.success());
        let expected = audio::mix(c, FRAME, 9600)?;
        assert_eq!(decoded.stdout.len(), expected.len());
        assert!(decoded.stdout == expected, "wrong video audio in {ext}");
    }
    Ok(())
}

#[test]
fn runtime_cues_are_resolvable_and_pcm_publication_is_opt_in() -> Result<()> {
    let tmp = Work::new();
    let p = fixture();
    let hash = &p.rigs[0].clips[0].events[0].audio.as_ref().unwrap().sha256;
    let mut profile = ExportProfile::runtime(None);
    for audio in [true, false] {
        profile.audio = audio;
        let path = tmp.0.join(format!("audio-{audio}"));
        luma_io::export_profile(&path, &p, &profile, &AtomicBool::new(false))?;
        let loaded = luma_runtime::load_binary(&path)?;
        let cue = loaded.rigs[0].clips[0].events[0].audio.as_ref().unwrap();
        assert_eq!(&cue.sha256, hash);
        assert_eq!(cue.pcm.is_empty(), !audio);
        let file = path.join(format!("{hash}.pcm"));
        assert_eq!(file.is_file(), audio);
        if audio {
            assert_eq!(loaded, p);
            fs::write(file, vec![0; cue.pcm.len()]).unwrap();
            assert!(luma_runtime::load(&path).is_err());
        }
    }
    Ok(())
}
