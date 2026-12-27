//! turning what the media core knows about a file into what the timeline needs.

use vellum_media::probe::{MediaInfo, MediaKind};

use crate::model::{MediaAudio, MediaFile, MediaVideo};
use crate::time::{FrameRate, Rounding, SampleRate, Time};

impl MediaFile {
    /// a probed file, or why it cannot go on a timeline
    pub fn from_info(info: &MediaInfo) -> Result<Self, String> {
        let audio = info
            .audio
            .iter()
            .map(|a| MediaAudio {
                // streams keep their place in the list, so one that does not say its rate
                // gets the usual one instead of being left out
                sample_rate: a
                    .sample_rate
                    .and_then(|hz| SampleRate::new(hz).ok())
                    .unwrap_or(SampleRate::HZ_48000),
                channels: a.channels.max(1),
            })
            .collect();
        let still = matches!(info.kind, MediaKind::Image | MediaKind::Vector);
        let shown = info.video.is_some() || still || info.kind == MediaKind::Animation;
        let rate = info
            .video
            .as_ref()
            .and_then(|v| v.frame_rate_text.as_deref())
            .and_then(|text| FrameRate::parse(text).ok());
        let variable = info.video.as_ref().is_some_and(|v| v.variable_frame_rate);
        let video = match (info.width, info.height) {
            (Some(width), Some(height)) if shown => Some(MediaVideo {
                width,
                height,
                frame_rate: rate.filter(|_| !still),
                variable_frame_rate: variable,
            }),
            _ => None,
        };
        let known = info
            .duration_secs
            .and_then(Time::from_secs_f64)
            .filter(|t| t.is_positive());
        let duration = if still {
            None
        } else {
            let frames = info.video.as_ref().and_then(|v| v.frame_count);
            match (rate, frames.and_then(|n| i64::try_from(n).ok())) {
                // the picture's own length, which the container's hides when the sound runs
                // on a little. fewer frames show when an edit list trims some away.
                (Some(rate), Some(count)) if count > 0 && !variable => {
                    let shown = known.map(|t| rate.frame_at(t, Rounding::Nearest).max(1));
                    Some(rate.time_of(count.min(shown.unwrap_or(count))))
                }
                _ => known,
            }
        };
        let file = Self {
            path: info.path.clone(),
            duration,
            video,
            audio,
        };
        if file.video.is_none() && file.audio.is_empty() {
            return Err(format!("{} has no picture and no sound.", info.name));
        }
        // a one frame gif is a picture
        let picture = info.kind == MediaKind::Animation && file.audio.is_empty();
        if file.duration.is_none() && !still && !picture {
            return Err(format!("Vellum cannot tell how long {} is.", info.name));
        }
        Ok(file)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn probed(json: serde_json::Value) -> MediaInfo {
        let mut info: MediaInfo = serde_json::from_value(serde_json::json!({
            "path": "/m/shot.mp4", "name": "shot.mp4", "kind": "video", "format": "MP4",
            "sizeBytes": 1, "modifiedMs": null, "width": null, "height": null,
            "durationSecs": null, "bitRate": null, "video": null, "audio": [],
            "subtitles": [], "image": null, "chapters": 0, "tags": [], "hasLocation": false,
        }))
        .unwrap();
        vellum_media::probe::fill_from_ffprobe(&json, &mut info);
        info
    }

    fn ntsc(frames: &str, duration: &str) -> MediaInfo {
        probed(serde_json::json!({
            "format": { "format_name": "mov,mp4", "duration": duration },
            "streams": [
                { "codec_type": "video", "codec_name": "h264", "width": 1920, "height": 1080,
                  "avg_frame_rate": "30000/1001", "r_frame_rate": "30000/1001",
                  "nb_frames": frames },
                { "codec_type": "audio", "codec_name": "aac", "sample_rate": "44100",
                  "channels": 2 },
            ],
        }))
    }

    #[test]
    fn a_video_lasts_as_long_as_its_frames() {
        // the sound runs a little longer than the picture, as aac does
        let file = MediaFile::from_info(&ntsc("300", "10.031020")).unwrap();
        assert_eq!(file.duration, Some(FrameRate::FPS_29_97.time_of(300)));
        let video = file.video.unwrap();
        assert_eq!(video.frame_rate, Some(FrameRate::FPS_29_97));
        assert_eq!((video.width, video.height), (1920, 1080));
        assert_eq!(file.audio[0].sample_rate, SampleRate::HZ_44100);
        // an edit list hides some of the frames
        let file = MediaFile::from_info(&ntsc("300", "9.009000")).unwrap();
        assert_eq!(file.duration, Some(FrameRate::FPS_29_97.time_of(270)));
    }

    #[test]
    fn stills_have_no_length_and_unreadable_files_are_refused() {
        let mut info = ntsc("300", "10");
        info.kind = MediaKind::Image;
        info.video = None;
        info.audio.clear();
        info.duration_secs = None;
        let file = MediaFile::from_info(&info).unwrap();
        assert!(file.is_still());
        assert_eq!(file.video.unwrap().frame_rate, None);
        info.kind = MediaKind::Video;
        assert!(MediaFile::from_info(&info).is_err());
        let mut endless = ntsc("300", "10");
        endless.duration_secs = None;
        endless.video = None;
        endless.width = None;
        assert!(MediaFile::from_info(&endless).is_err());
    }
}
