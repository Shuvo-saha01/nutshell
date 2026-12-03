//! Audio/video transcoding with FFmpeg, with real progress reporting.

use std::ffi::OsString;
use std::path::Path;
use std::time::Duration;

use crate::conversion::process::{self, Spec};
use crate::conversion::{ConvertError, ConvertOptions, Ctx, Level, Produced};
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
    let args: Vec<OsString> = codec_args(from, to).into_iter().map(OsString::from).collect();
    encode(ctx, input, to, args, total, format!("Encoding {}", to.to_uppercase())).await
}

/// Run FFmpeg with `codec` arguments into `out.<to>` in the work dir,
/// reporting progress against the source's duration.
async fn encode(ctx: &Ctx, input: &Path, to: &str, codec: Vec<OsString>, total: Option<f64>, label: String) -> Result<Vec<Produced>, ConvertError> {
    let out = ctx.work.join(format!("out.{to}"));
    let mut args: Vec<OsString> = ["-hide_banner", "-nostdin", "-nostats", "-loglevel", "error", "-progress", "pipe:1", "-i"]
        .iter()
        .map(OsString::from)
        .collect();
    args.push(input.as_os_str().to_owned());
    args.extend(["-map_metadata", "0", "-threads", "0"].iter().map(OsString::from));
    args.extend(codec);
    args.push("-n".into());
    args.push(out.as_os_str().to_owned());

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

/// Scale filter limiting the video's short side to `max` pixels (portrait
/// videos included), never enlarging, with even dimensions for H.264/VP9.
pub fn size_filter(max: Option<u32>) -> String {
    match max {
        None => "scale=trunc(iw/2)*2:trunc(ih/2)*2".into(),
        Some(m) => format!(
            "scale=w='if(gte(iw,ih),-2,min({m},trunc(iw/2)*2))':h='if(gte(iw,ih),min({m},trunc(ih/2)*2),-2)'"
        ),
    }
}

/// Encoder arguments for making a video smaller in its own container.
pub fn compress_args(container: &str, level: Level, max_side: Option<u32>) -> Vec<String> {
    let i = match level {
        Level::Light => 0,
        Level::Balanced => 1,
        Level::Strong => 2,
    };
    let s = |v: &str| v.to_string();
    let mut a = vec![s("-vf"), size_filter(max_side)];
    match container {
        "webm" => {
            let crf = ["33", "38", "43"][i];
            a.extend(["-c:v", "libvpx-vp9", "-crf", crf, "-b:v", "0", "-row-mt", "1", "-deadline", "good", "-cpu-used", "4"].map(s));
            a.extend(["-pix_fmt", "yuv420p", "-c:a", "libopus", "-b:a", ["112k", "96k", "64k"][i]].map(s));
        }
        "avi" => {
            a.extend(["-c:v", "mpeg4", "-q:v", ["4", "6", "9"][i], "-c:a", "libmp3lame", "-b:a", ["160k", "128k", "96k"][i]].map(s));
        }
        _ => {
            let crf = ["23", "27", "31"][i];
            a.extend(["-c:v", "libx264", "-preset", "medium", "-crf", crf, "-pix_fmt", "yuv420p"].map(s));
            a.extend(["-c:a", "aac", "-b:a", ["128k", "112k", "96k"][i]].map(s));
            if container != "mkv" {
                a.extend(["-movflags", "+faststart"].map(s));
            }
        }
    }
    a
}

pub async fn compress(ctx: &Ctx, input: &Path, container: &str, opts: &ConvertOptions) -> Result<Vec<Produced>, ConvertError> {
    ctx.report(None, "Analysing video");
    let total = duration(ctx, input).await?;
    let max_side = opts.video_size.as_deref().and_then(|v| v.parse::<u32>().ok()).filter(|&v| v >= 144);
    if let Some(target) = opts.target_size {
        return compress_to_size(ctx, input, container, target, max_side, total).await;
    }
    let args = compress_args(container, opts.level(), max_side).into_iter().map(OsString::from).collect();
    let produced = encode(ctx, input, container, args, total, "Compressing video".into()).await?;
    let (before, after) = (std::fs::metadata(input)?.len(), std::fs::metadata(&produced[0].path)?.len());
    if after >= before {
        return Err(ConvertError::NotSmaller(
            "This video is already compact; Nutshell couldn't make it smaller. Try a smaller size or the Strong level.".into(),
        ));
    }
    Ok(produced)
}

/// Lowest video bit rate (kbit/s) still worth producing.
const MIN_VIDEO_KBPS: f64 = 40.0;

/// (video, audio) bit rates in kbit/s that fill `target` bytes over `secs`
/// seconds, or `Err(smallest reachable size)`.
pub fn target_bitrates(target: u64, secs: f64, audio: bool) -> Result<(u32, u32), u64> {
    // leave room for the container
    let total = target as f64 * 8.0 / 1000.0 / secs * 0.95;
    let sound: u32 = match total {
        _ if !audio => 0,
        t if t >= 1500.0 => 128,
        t if t >= 600.0 => 96,
        t if t >= 250.0 => 64,
        _ => 32,
    };
    let video = total - sound as f64;
    if video < MIN_VIDEO_KBPS {
        return Err(((MIN_VIDEO_KBPS + if audio { 32.0 } else { 0.0 }) / 0.95 * secs * 1000.0 / 8.0).ceil() as u64);
    }
    Ok((video as u32, sound))
}

/// Encoder arguments for a target bit rate (without the pass number).
fn bitrate_args(container: &str, video: u32, audio: u32, max_side: Option<u32>) -> Vec<String> {
    let s = |v: &str| v.to_string();
    let mut a = vec![s("-vf"), size_filter(max_side)];
    match container {
        "webm" => {
            a.extend(["-c:v", "libvpx-vp9", "-row-mt", "1", "-deadline", "good", "-cpu-used", "4"].map(s));
            a.extend(["-pix_fmt", "yuv420p", "-c:a", "libopus"].map(s));
        }
        "avi" => a.extend(["-c:v", "mpeg4", "-c:a", "libmp3lame"].map(s)),
        _ => {
            a.extend(["-c:v", "libx264", "-preset", "medium", "-pix_fmt", "yuv420p", "-c:a", "aac"].map(s));
            if container != "mkv" {
                a.extend(["-movflags", "+faststart"].map(s));
            }
        }
    }
    a.extend([s("-b:v"), format!("{video}k")]);
    if audio > 0 {
        a.extend([s("-b:a"), format!("{audio}k")]);
    }
    a
}

/// Two-pass encode aimed at `target` bytes; retried once lower if the encoder
/// overshoots.
async fn compress_to_size(
    ctx: &Ctx,
    input: &Path,
    container: &str,
    target: u64,
    max_side: Option<u32>,
    total: Option<f64>,
) -> Result<Vec<Produced>, ConvertError> {
    crate::conversion::check_above_target(input, target)?;
    let secs = total
        .filter(|s| *s > 0.0)
        .ok_or_else(|| ConvertError::InvalidInput("This video's length is unknown, so a target size can't be worked out.".into()))?;
    let audio = has_audio(ctx, input).await;
    let (mut video, sound) =
        target_bitrates(target, secs, audio).map_err(|smallest| crate::conversion::target_unreachable(target, smallest))?;
    let log = ctx.work.join("pass");
    let mut size = 0;
    for _ in 0..2 {
        let codec = bitrate_args(container, video, sound, max_side);
        ctx.report(None, "Compressing video: first pass");
        first_pass(ctx, input, &codec, &log).await?;
        let mut args: Vec<OsString> = codec.into_iter().map(OsString::from).collect();
        args.extend(["-pass".into(), "2".into(), "-passlogfile".into(), log.as_os_str().to_owned()]);
        let produced = encode(ctx, input, container, args, total, "Compressing video".into()).await?;
        size = std::fs::metadata(&produced[0].path)?.len();
        if size <= target {
            return Ok(produced);
        }
        std::fs::remove_file(&produced[0].path)?;
        video = (video as f64 * target as f64 / size as f64 * 0.92) as u32;
        if (video as f64) < MIN_VIDEO_KBPS {
            break;
        }
    }
    Err(crate::conversion::target_unreachable(target, size))
}

/// Analyse the video for the second pass; produces only the log file.
async fn first_pass(ctx: &Ctx, input: &Path, codec: &[String], log: &Path) -> Result<(), ConvertError> {
    let mut args: Vec<OsString> = ["-hide_banner", "-nostdin", "-nostats", "-loglevel", "error", "-y", "-i"].map(OsString::from).to_vec();
    args.push(input.as_os_str().to_owned());
    args.extend(codec.iter().map(OsString::from));
    args.extend(["-pass", "1", "-passlogfile"].map(OsString::from));
    args.push(log.as_os_str().to_owned());
    args.extend(["-an", "-f", "null", "-"].map(OsString::from));
    let res = process::run(Spec::new("ffmpeg").args(args).timeout(Duration::from_secs(6 * 3600)), &ctx.cancel, |_| {}).await?;
    if !res.status.success() {
        return Err(ConvertError::engine(
            "FFmpeg couldn't convert this file. It may be damaged or use an unsupported codec.",
            process::tail(&res.stderr),
        ));
    }
    Ok(())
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
    fn compression_presets() {
        let a = compress_args("mp4", Level::Balanced, Some(720));
        assert!(a.contains(&"libx264".to_string()) && a.contains(&"27".to_string()));
        assert!(a[1].contains("min(720"));
        let w = compress_args("webm", Level::Strong, None);
        assert!(w.contains(&"libvpx-vp9".to_string()) && w.contains(&"43".to_string()));
        assert!(!compress_args("mkv", Level::Light, None).contains(&"+faststart".to_string()));
    }

    #[test]
    fn target_bit_rates_fill_the_size() {
        // 10 MB over 60 s ≈ 1266 kbit/s in all
        assert_eq!(target_bitrates(10_000_000, 60.0, true), Ok((1170, 96)));
        assert_eq!(target_bitrates(10_000_000, 60.0, false), Ok((1266, 0)));
        let smallest = target_bitrates(100_000, 600.0, true).unwrap_err();
        assert!(target_bitrates(smallest, 600.0, true).is_ok());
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
