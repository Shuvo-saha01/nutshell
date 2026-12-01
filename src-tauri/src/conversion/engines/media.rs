//! Audio/video transcoding with FFmpeg, with real progress reporting.

use std::ffi::OsString;
use std::path::Path;
use std::time::Duration;

use crate::conversion::process::{self, Spec};
use crate::conversion::{ConvertError, Ctx, Produced};
use crate::formats;

/// Encoder arguments for each output container.
pub fn codec_args(from: &str, to: &str) -> Vec<&'static str> {
    // H.264/yuv420p needs even dimensions; GIFs and odd-sized sources often aren't.
    const EVEN: &str = "scale=trunc(iw/2)*2:trunc(ih/2)*2";
    let mut a: Vec<&'static str> = Vec::new();
    if formats::is_audio(to) {
        a.push("-vn");
    }
    let video: &[&'static str] = match to {
        "mp4" | "mov" | "mkv" => &["-vf", EVEN, "-c:v", "libx264", "-preset", "medium", "-crf", "21", "-pix_fmt", "yuv420p"],
        "webm" => &[
            "-vf", EVEN, "-c:v", "libvpx-vp9", "-crf", "32", "-b:v", "0", "-row-mt", "1",
            "-deadline", "good", "-cpu-used", "4", "-pix_fmt", "yuv420p",
        ],
        "avi" => &["-c:v", "mpeg4", "-q:v", "3"],
        "gif" => &[
            "-vf",
            "fps=12,scale='min(720,iw)':-2:flags=lanczos,split[s0][s1];[s0]palettegen=stats_mode=diff[p];[s1][p]paletteuse=dither=bayer:bayer_scale=4",
            "-loop", "0",
        ],
        _ => &[],
    };
    a.extend_from_slice(video);
    let audio: &[&'static str] = match to {
        "mp4" | "mov" | "mkv" | "m4a" => &["-c:a", "aac", "-b:a", "192k"],
        "webm" | "opus" => &["-c:a", "libopus", "-b:a", "128k"],
        "avi" => &["-c:a", "libmp3lame", "-b:a", "192k"],
        "mp3" => &["-c:a", "libmp3lame", "-q:a", "2"],
        "wav" => &["-c:a", "pcm_s16le"],
        "flac" => &["-c:a", "flac", "-compression_level", "8"],
        "ogg" => &["-c:a", "libvorbis", "-q:a", "6"],
        _ => &[],
    };
    // GIF has no sound, either as a source or a target.
    if from == "gif" || to == "gif" {
        a.push("-an");
    } else {
        a.extend_from_slice(audio);
    }
    if matches!(to, "mp4" | "mov" | "m4a") {
        a.extend(["-movflags", "+faststart"]);
    }
    a
}

pub async fn duration(ctx: &Ctx, input: &Path) -> Result<Option<f64>, ConvertError> {
    let mut text = String::new();
    let out = process::run(
        Spec::new("ffprobe")
            .args(["-v", "error", "-show_entries", "format=duration:stream=codec_type", "-of", "default=nw=1"])
            .arg(input)
            .timeout(Duration::from_secs(60)),
        &ctx.cancel,
        |l| {
            text.push_str(l);
            text.push('\n');
        },
    )
    .await?;
    if !out.status.success() {
        return Err(ConvertError::engine(
            "This media file appears to be damaged or uses an unsupported codec.",
            process::tail(&out.stderr),
        ));
    }
    Ok(text.lines().find_map(|l| l.strip_prefix("duration=")).and_then(|v| v.trim().parse().ok()))
}

async fn has_audio(ctx: &Ctx, input: &Path) -> bool {
    let mut found = false;
    let _ = process::run(
        Spec::new("ffprobe")
            .args(["-v", "error", "-select_streams", "a", "-show_entries", "stream=index", "-of", "csv=p=0"])
            .arg(input)
            .timeout(Duration::from_secs(60)),
        &ctx.cancel,
        |l| found |= !l.trim().is_empty(),
    )
    .await;
    found
}

pub async fn convert(ctx: &Ctx, input: &Path, from: &str, to: &str) -> Result<Vec<Produced>, ConvertError> {
    ctx.report(None, "Analysing media");
    let total = duration(ctx, input).await?;
    if formats::is_audio(to) && !has_audio(ctx, input).await {
        return Err(ConvertError::InvalidInput("This file has no audio track to extract.".into()));
    }
    let out = ctx.work.join(format!("out.{to}"));
    let mut args: Vec<OsString> = ["-hide_banner", "-nostdin", "-nostats", "-loglevel", "error", "-progress", "pipe:1", "-i"]
        .iter()
        .map(OsString::from)
        .collect();
    args.push(input.as_os_str().to_owned());
    args.extend(["-map_metadata", "0", "-threads", "0"].iter().map(OsString::from));
    args.extend(codec_args(from, to).into_iter().map(OsString::from));
    args.push("-n".into());
    args.push(out.as_os_str().to_owned());

    let label = format!("Encoding {}", to.to_uppercase());
    ctx.report(Some(0.0), label.clone());
    let progress = ctx.progress.clone();
    let res = process::run(
        Spec::new("ffmpeg").args(args).timeout(Duration::from_secs(6 * 3600)),
        &ctx.cancel,
        |line| {
            if let (Some(total), Some(us)) = (total, line.strip_prefix("out_time_us=")) {
                if let Ok(us) = us.trim().parse::<f64>() {
                    let f = ((us / 1e6) / total).clamp(0.0, 1.0) as f32 * 0.97;
                    progress(crate::conversion::Progress { fraction: Some(f), stage: label.clone() });
                }
            }
        },
    )
    .await?;
    if !res.status.success() || !out.exists() {
        return Err(ConvertError::engine(
            "FFmpeg couldn't convert this file. It may be damaged or use an unsupported codec.",
            process::tail(&res.stderr),
        ));
    }
    Ok(Produced::single(out))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn audio_targets_drop_video() {
        assert_eq!(codec_args("mp4", "mp3")[0], "-vn");
        assert!(!codec_args("mp4", "mp4").contains(&"-vn"));
    }

    #[test]
    fn gif_source_has_no_audio_codec() {
        let a = codec_args("gif", "mp4");
        assert!(!a.contains(&"aac"));
        assert!(!a.contains(&"-c:a"));
        assert!(a.contains(&"-an"));
        assert!(a.contains(&"libx264"));
    }
}
