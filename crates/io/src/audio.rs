//! Import from a bounded, local byte stream only. Projects carry canonical PCM
//! so opening a project never starts an external decoder.
use luma_core::*;
use luma_runtime::{digest, read_limited};
use std::{
    collections::BTreeMap,
    io::{Read, Write},
    path::Path,
    process::Stdio,
    sync::Arc,
};

pub const RATE: usize = 48_000;
const MAX: usize = 60 * RATE * 4;
const TOTAL: usize = 96 << 20;
pub use luma_runtime::from_pcm;
pub fn import(path: &Path) -> Result<AudioCue> {
    let format = path
        .extension()
        .and_then(|s| s.to_str())
        .unwrap_or_default()
        .to_ascii_lowercase();
    import_bytes(read_limited(path, MAX_INPUT_BYTES)?, &format)
}

pub const MAX_INPUT_BYTES: usize = 32 << 20;

/// Decode a bounded stream supplied by an authorized caller. Only raw bytes
/// and a validated demuxer reach the decoder, never a source path or URL.
pub fn import_bytes(bytes: Vec<u8>, format: &str) -> Result<AudioCue> {
    if bytes.is_empty() || bytes.len() > MAX_INPUT_BYTES {
        return Err("Expected a nonempty sound up to 32 MiB".into());
    }
    let format = format.to_ascii_lowercase();
    if !matches!(format.as_str(), "mp3" | "ogg" | "wav") {
        return Err("Choose a WAV, MP3 or OGG file".into());
    }
    let mut child = crate::ffmpeg()?
        .args([
            "-nostdin",
            "-v",
            "error",
            "-protocol_whitelist",
            "pipe",
            "-max_alloc",
            "33554432",
            "-f",
            &format,
            "-i",
            "pipe:0",
            "-map",
            "0:a:0",
            "-vn",
            "-t",
            "60.1",
            "-ar",
            "48000",
            "-ac",
            "2",
            "-f",
            "s16le",
            "pipe:1",
        ])
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::null())
        .spawn()
        .map_err(|e| format!("Audio import requires FFmpeg. {e}"))?;
    let mut input = child.stdin.take().ok_or("Missing decoder input")?;
    let mut output = child.stdout.take().ok_or("Missing decoder output")?;
    let sender = std::thread::spawn(move || input.write_all(&bytes));
    let reader = std::thread::spawn(move || {
        let mut buf = vec![];
        (&mut output)
            .take(MAX as u64 + 1)
            .read_to_end(&mut buf)
            .map(|_| buf)
    });
    let deadline = std::time::Instant::now() + std::time::Duration::from_secs(30);
    let status = loop {
        if let Some(status) = child.try_wait().map_err(|e| e.to_string())? {
            break status;
        }
        if std::time::Instant::now() >= deadline {
            let _ = child.kill();
            let _ = child.wait();
            return Err("Audio decoder timed out".into());
        }
        std::thread::sleep(std::time::Duration::from_millis(10));
    };
    let data = reader
        .join()
        .map_err(|_| "Audio reader stopped")?
        .map_err(|e| e.to_string())?;
    if data.len() > MAX {
        return Err("Use audio clips at most 60 seconds long".into());
    }
    if !status.success() || !matches!(sender.join(), Ok(Ok(()))) {
        return Err("Audio decoder rejected the file".into());
    }
    from_pcm(data)
}
pub(crate) fn store(files: &mut BTreeMap<String, Vec<u8>>, project: &Project) -> Result<()> {
    let mut budget = TOTAL;
    let mut seen = std::collections::BTreeSet::new();
    for cue in project
        .rigs
        .iter()
        .flat_map(|r| &r.clips)
        .flat_map(|c| &c.events)
        .filter_map(|e| e.audio.as_ref())
    {
        if !seen.insert((&cue.sha256, Arc::as_ptr(&cue.pcm))) {
            continue;
        }
        budget = budget
            .checked_sub(cue.pcm.len())
            .ok_or("Project audio budget exceeded")?;
        if cue.pcm.is_empty() || digest(&cue.pcm) != cue.sha256 {
            return Err("Missing or altered cue audio".into());
        }
        files
            .entry(format!("assets/blobs/{}.pcm", cue.sha256))
            .or_insert_with(|| cue.pcm.as_ref().clone());
    }
    Ok(())
}
pub(crate) fn restore(files: &mut BTreeMap<&str, &[u8]>, p: &mut Project) -> Result<()> {
    let mut budget = TOTAL;
    let mut seen = BTreeMap::<String, AudioCue>::new();
    for a in p
        .rigs
        .iter_mut()
        .flat_map(|r| &mut r.clips)
        .flat_map(|c| &mut c.events)
        .filter_map(|e| e.audio.as_mut())
    {
        if !seen.contains_key(&a.sha256) {
            let bytes = files
                .remove(format!("assets/blobs/{}.pcm", a.sha256).as_str())
                .ok_or("Missing embedded audio")?;
            budget = budget
                .checked_sub(bytes.len())
                .ok_or("Project audio budget exceeded")?;
            if bytes.len() > MAX {
                return Err("Excessive audio size".into());
            }
            let cue = from_pcm(bytes.to_vec())?;
            if cue.sha256 != a.sha256 {
                return Err("Invalid audio checksum".into());
            }
            seen.insert(a.sha256.clone(), cue);
        }
        let cue = &seen[&a.sha256];
        a.pcm = cue.pcm.clone();
        a.peaks = cue.peaks.clone();
    }
    Ok(())
}
fn levels(cue: &AudioCue) -> [f32; 2] {
    [
        cue.gain * (1. - cue.balance.max(0.)),
        cue.gain * (1. + cue.balance.min(0.)),
    ]
}
pub fn scale(bytes: &[u8], gain: f32, balance: f32, master: f32) -> Vec<u8> {
    let gains = [gain * (1. - balance.max(0.)), gain * (1. + balance.min(0.))];
    bytes
        .as_chunks::<2>()
        .0
        .iter()
        .enumerate()
        .flat_map(|(i, v)| {
            ((i16::from_le_bytes(*v) as f32 * gains[i % 2] * master).round() as i16).to_le_bytes()
        })
        .collect()
}
/// Use the same rational tick mapping on both ends, including negative offsets
/// for a sound whose tail overlaps the start of a trimmed movie.
pub fn mix(clip: &Clip, start: i64, frames: usize) -> Result<Vec<u8>> {
    mix_events(&clip.events, start, frames)
}

/// Restrict cue starts to the authored range. Tails may continue into a
/// held endpoint, but the extra exposure must not start later cues.
pub(crate) fn mix_range(
    clip: &Clip,
    start: i64,
    end: i64,
    include_last: bool,
    frames: usize,
) -> Result<Vec<u8>> {
    let count = clip
        .events
        .partition_point(|e| e.tick < end || (e.tick == end && (include_last || start == end)));
    mix_events(&clip.events[..count], start, frames)
}

fn mix_events(events: &[Event], start: i64, frames: usize) -> Result<Vec<u8>> {
    if frames > RATE * 120 {
        return Err("Audio tracks are limited to 120 seconds per video".into());
    }
    let mut samples = vec![[0f32; 2]; frames];
    let mut budget = RATE * 120 * 16;
    for e in events {
        let Some(cue) = &e.audio else { continue };
        let offset = ((e.tick as i128 - start as i128) * RATE as i128
            + TICKS_PER_SECOND as i128 / 2)
            .div_euclid(TICKS_PER_SECOND as i128);
        if offset >= frames as i128 || offset + cue.frames as i128 <= 0 {
            continue;
        }
        if cue.pcm.len() != cue.frames as usize * 4 {
            return Err("Unresolved audio asset".into());
        }
        let skip = (-offset).max(0) as usize;
        let begin = offset.max(0) as usize;
        let n = (frames - begin).min(cue.frames as usize - skip);
        budget = budget.checked_sub(n).ok_or("Excessive cue overlap")?;
        let gains = levels(cue);
        for (dst, src) in samples[begin..begin + n]
            .iter_mut()
            .zip(&cue.pcm.as_chunks::<4>().0[skip..])
        {
            for j in 0..2 {
                dst[j] += i16::from_le_bytes([src[j * 2], src[j * 2 + 1]]) as f32 * gains[j];
            }
        }
    }
    Ok(samples
        .into_iter()
        .flatten()
        .flat_map(|v| (v.round() as i16).to_le_bytes())
        .collect())
}
