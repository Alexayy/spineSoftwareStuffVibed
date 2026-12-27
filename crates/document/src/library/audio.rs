//! A v2 manifest precedes canonical PCM blocks in first-reference order.
//! The document model has no codec or digest dependency. The I/O boundary
//! supplies its canonical PCM verifier and never sees a path from the bundle.
use super::*;
use std::sync::Arc;

pub(super) const VERSION: u32 = 2;
const MAGIC: &[u8; 8] = b"LUMACLP\x02";
pub(super) type Verifier = fn(Vec<u8>) -> Result<AudioCue>;

pub(super) fn unavailable(_: Vec<u8>) -> Result<AudioCue> {
    Err("Use a PCM verifier to transfer embedded audio in rigclip v2".into())
}

fn verify(cue: &AudioCue, bytes: &[u8], verifier: Verifier) -> Result<AudioCue> {
    let verified = verifier(bytes.to_vec())?;
    if verified.sha256 != cue.sha256 || verified.frames != cue.frames {
        return Err("Rigclip audio checksum or frame count mismatch".into());
    }
    Ok(verified)
}

pub(super) fn pack(bundle: &Bundle, verifier: Verifier) -> Result<Vec<u8>> {
    let manifest = encode(bundle)?;
    let mut bytes = Vec::new();
    bytes.extend(MAGIC);
    bytes.extend((manifest.len() as u32).to_le_bytes());
    bytes.extend(manifest);
    let mut seen = BTreeMap::new();
    for cue in bundle.clip.events.iter().filter_map(|e| e.audio.as_ref()) {
        if let Some(&prior) = seen.get(cue.sha256.as_str()) {
            if !Arc::ptr_eq(prior, &cue.pcm) && prior != &cue.pcm {
                return Err("Conflicting rigclip audio samples".into());
            }
            continue;
        }
        if bytes.len() + cue.pcm.len() > MAX_BYTES {
            return Err(
                "Motion file with audio exceeds 2 MiB. Transfer the project instead".into(),
            );
        }
        verify(cue, &cue.pcm, verifier)?;
        bytes.extend_from_slice(&cue.pcm);
        seen.insert(cue.sha256.as_str(), &cue.pcm);
    }
    Ok(bytes)
}

pub(super) fn unpack(bytes: &[u8], verifier: Verifier) -> Result<Bundle> {
    if bytes.len() > MAX_BYTES {
        return Err("Motion file exceeds 2 MiB".into());
    }
    let (mut bundle, mut payload, version): (Bundle, &[u8], _) =
        if let Some(rest) = bytes.strip_prefix(MAGIC) {
            let (length, rest) = rest
                .split_first_chunk::<4>()
                .ok_or("Missing rigclip manifest length")?;
            let (manifest, payload) = rest
                .split_at_checked(u32::from_le_bytes(*length) as usize)
                .ok_or("Truncated rigclip manifest")?;
            (decode(manifest)?, payload, VERSION)
        } else {
            (decode(bytes)?, &[], super::VERSION)
        };
    if bundle.format != CLIP
        || bundle.version != version
        || bundle.ticks_per_second != TICKS_PER_SECOND
    {
        return Err("Unsupported rigclip format, version or timebase".into());
    }
    validate(&bundle.bones, &bundle.clip)?;
    let mut seen = BTreeMap::<String, AudioCue>::new();
    for cue in bundle
        .clip
        .events
        .iter_mut()
        .filter_map(|e| e.audio.as_mut())
    {
        if version != VERSION {
            return Err("Rigclip v1 cannot resolve audio".into());
        }
        let verified = match seen.entry(cue.sha256.clone()) {
            std::collections::btree_map::Entry::Occupied(entry) => entry.into_mut(),
            std::collections::btree_map::Entry::Vacant(entry) => {
                // Model validation bounds frames to 60 seconds.
                let (pcm, rest) = payload
                    .split_at_checked(cue.frames as usize * 4)
                    .ok_or("Truncated rigclip audio")?;
                payload = rest;
                entry.insert(verify(cue, pcm, verifier)?)
            }
        };
        if verified.frames != cue.frames {
            return Err("Conflicting rigclip audio frame counts".into());
        }
        cue.pcm = Arc::clone(&verified.pcm);
        cue.peaks = Arc::clone(&verified.peaks);
    }
    if !payload.is_empty() || (version == VERSION && seen.is_empty()) {
        return Err("Unexpected or unreferenced rigclip audio".into());
    }
    Ok(bundle)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{Document, blank};
    use luma_io::audio::from_pcm;

    fn fixture() -> Rig {
        let mut rig = blank("Cues").rigs.remove(0);
        let mut clip = Clip::new("Steps", TICKS_PER_SECOND);
        let a = from_pcm(vec![1, 2, 3, 4, 5, 6, 7, 8]).unwrap();
        let b = from_pcm(vec![9, 10, 11, 12]).unwrap();
        for (i, mut cue) in [a.clone(), b, a].into_iter().enumerate() {
            cue.balance = i as f32 - 1.;
            cue.gain = 0.25 + i as f32;
            clip.events.push(Event {
                audio: Some(cue),
                id: KeyId::new(),
                name: format!("Step {i}"),
                tick: i as i64 * 100,
            });
        }
        rig.clips.push(clip);
        rig
    }

    #[test]
    fn audio_clips_round_trip_repeated_samples_and_keep_silent_files_v1() -> Result<()> {
        let mut rig = fixture();
        let id = rig.clips[0].id;
        let bytes = export_clip_with_audio(&rig, id, from_pcm)?;
        assert_eq!(bytes, export_clip_with_audio(&rig, id, from_pcm)?);
        assert!(bytes.starts_with(MAGIC));
        let header = u32::from_le_bytes(bytes[8..12].try_into().unwrap()) as usize + 12;
        assert_eq!(&bytes[header..], &[1, 2, 3, 4, 5, 6, 7, 8, 9, 10, 11, 12]);
        let dest = blank("Target");
        let cmd = import_clip_with_audio(&dest.rigs[0], &bytes, "Transferred".into(), from_pcm)?;
        let mut doc = Document::new(dest.clone(), 7)?;
        let draft = doc.apply(7, std::slice::from_ref(&cmd), true)?;
        assert_eq!(doc.project(), &dest);
        doc.apply(7, &[cmd], false)?;
        assert_eq!(doc.project(), &draft);
        let events = &doc.project().rigs[0].clips[0].events;
        assert_eq!(events.len(), 3);
        for (expected, actual) in rig.clips[0].events.iter().zip(events) {
            assert_ne!(actual.id, expected.id);
            assert_eq!(actual.tick, expected.tick);
            assert_eq!(actual.name, expected.name);
            assert_eq!(actual.audio, expected.audio);
        }
        let a = events[0].audio.as_ref().unwrap();
        let b = events[2].audio.as_ref().unwrap();
        assert!(Arc::ptr_eq(&a.pcm, &b.pcm) && Arc::ptr_eq(&a.peaks, &b.peaks));
        doc.undo(8)?;
        assert_eq!(doc.project(), &dest);
        for e in &mut rig.clips[0].events {
            e.audio = None;
        }
        let silent = export_clip_with_audio(&rig, id, from_pcm)?;
        assert_eq!(silent, export_clip(&rig, id)?);
        assert_eq!(decode::<Bundle>(&silent)?.version, 1);
        import_clip_with_audio(&rig, &silent, "Silent".into(), from_pcm)?;
        Ok(())
    }

    #[test]
    fn reject_tampered_truncated_oversize_and_metadata_only_audio_clips() -> Result<()> {
        let mut rig = fixture();
        let id = rig.clips[0].id;
        let bytes = export_clip_with_audio(&rig, id, from_pcm)?;
        let rejected = |data: &[u8]| {
            assert!(import_clip_with_audio(&rig, data, "Test".into(), from_pcm).is_err());
        };
        assert!(import_clip(&rig, &bytes, "No verifier".into()).is_err());
        assert!(export_clip(&rig, id).is_err());
        for len in [0, 7, 8, 11, 12, bytes.len() - 1] {
            rejected(&bytes[..len]);
        }
        for i in [7, 8, bytes.len() - 1] {
            let mut bad = bytes.clone();
            bad[i] ^= 0xff;
            rejected(&bad);
        }
        let mut trailing = bytes.clone();
        trailing.push(0);
        rejected(&trailing);
        let mut b = unpack(&bytes, from_pcm)?;
        rejected(&encode(&b)?);
        b.version = 1;
        rejected(&encode(&b)?);
        b.version = VERSION;
        b.clip.events[2].audio.as_mut().unwrap().frames = 1;
        let manifest = encode(&b)?;
        let mut forged = MAGIC.to_vec();
        forged.extend((manifest.len() as u32).to_le_bytes());
        forged.extend(manifest);
        forged.extend(&bytes[bytes.len() - 12..]);
        rejected(&forged);
        rejected(&vec![0; MAX_BYTES + 1]);
        let cue = rig.clips[0].events[0].audio.as_mut().unwrap();
        cue.sha256 = "a".repeat(64);
        assert!(export_clip_with_audio(&rig, id, from_pcm).is_err());
        rig.clips[0].events[0].audio = Some(from_pcm(vec![0; MAX_BYTES])?);
        assert!(
            export_clip_with_audio(&rig, id, from_pcm)
                .unwrap_err()
                .contains("2 MiB")
        );
        Ok(())
    }
}
