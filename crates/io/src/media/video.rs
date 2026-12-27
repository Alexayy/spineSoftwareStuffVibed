//! No shell, script, network source or caller-controlled process arguments.
//! Feed raw RGBA to the system encoder and use a fresh file in the private stage.
use super::*;
use std::process::Stdio;

pub(super) fn encode(seq: &Sequence<'_>, stage: &Path, media: Media) -> Result<()> {
    let name = if media == Media::Mov {
        "animation.mov"
    } else {
        "animation.avi"
    };
    let (num, den) = seq.period;
    if num > i32::MAX as u64 || den > i32::MAX as u64 || den > num * 240 || num > den * 60 {
        return Err(
            "Video requires a frame rate from 1/60 to 240 fps with 32-bit rational timing".into(),
        );
    }
    let mut command = crate::ffmpeg()?;
    command.current_dir(stage).args([
        "-nostdin",
        "-n",
        "-hide_banner",
        "-loglevel",
        "error",
        "-protocol_whitelist",
        "pipe",
        "-f",
        "rawvideo",
        "-pixel_format",
        "rgba",
        "-video_size",
        &format!("{}x{}", seq.camera.width, seq.camera.height),
        "-framerate",
        &format!("{den}/{num}"),
        "-i",
        "pipe:0",
    ]);
    let audio_path = stage.join("mix.pcm");
    if seq.profile.audio {
        let len = (num as u128 * seq.ticks.len() as u128 * crate::audio::RATE as u128)
            .div_ceil(den as u128);
        let clip = seq.rig.clip(seq.clip)?;
        let pcm = crate::audio::mix_range(
            clip,
            seq.profile.start_tick,
            seq.profile.end_tick.unwrap_or(clip.duration),
            seq.profile.include_last,
            usize::try_from(len).map_err(|_| "Audio size overflow")?,
        )?;
        fs::File::create_new(&audio_path)
            .and_then(|mut f| f.write_all(&pcm))
            .map_err(error)?;
        command.args([
            "-protocol_whitelist",
            "file",
            "-f",
            "s16le",
            "-ac",
            "2",
            "-ar",
            "48000",
            "-i",
            "mix.pcm",
            "-map",
            "0:v:0",
            "-map",
            "1:a:0",
            "-c:a",
            "pcm_s16le",
        ]);
    } else {
        command.args(["-map", "0:v:0", "-an"]);
    }
    let mut child = command
        .args([
            "-c:v",
            "png",
            "-pix_fmt",
            "rgba",
            "-threads",
            "2",
            "-fflags",
            "+bitexact",
            name,
        ])
        .stdin(Stdio::piped())
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .spawn()
        .map_err(|e| format!("FFmpeg unavailable: {e}"))?;
    let mut send = || -> Result<()> {
        let mut writer = child.stdin.take().ok_or("Video input unavailable")?;
        for i in 0..seq.ticks.len() {
            writer
                .write_all(&seq.frame(i)?)
                .map_err(|e| format!("FFmpeg rejected RGBA video: {e}"))?;
        }
        drop(writer);
        Ok(())
    };
    let transfer = send();
    if transfer.is_err() {
        let _ = child.kill();
    }
    let status = child.wait().map_err(error)?;
    transfer?;
    if seq.profile.audio {
        fs::remove_file(audio_path).map_err(error)?;
    }
    if !status.success() || !stage.join(name).is_file() {
        return Err(format!("FFmpeg PNG video encoder failed ({status})"));
    }
    Ok(())
}
