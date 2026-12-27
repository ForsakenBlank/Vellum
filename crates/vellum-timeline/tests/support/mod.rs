//! a project driven the way the app drives it: command records through a real history.
#![allow(dead_code)] // each test file uses its own part of this
#![allow(clippy::unwrap_used)]

use std::sync::Arc;

use serde_json::{Value, json};
use vellum_core::command::{CommandRecord, CommandRegistry};
use vellum_core::history::{ExecuteOutcome, History, HistoryLimits};
use vellum_timeline::commands::registry;
use vellum_timeline::*;

pub struct Bench {
    pub project: Project,
    pub history: History<Project>,
    registry: CommandRegistry<Project>,
}

pub fn frames(n: i64) -> Time {
    FrameRate::FPS_30.time_of(n)
}

pub fn file(path: &str, duration: Option<Time>, picture: bool, sounds: usize) -> MediaFile {
    MediaFile {
        path: path.into(),
        duration,
        video: picture.then(|| MediaVideo {
            width: 1920,
            height: 1080,
            frame_rate: duration.map(|_| FrameRate::FPS_30),
            variable_frame_rate: false,
        }),
        audio: vec![
            MediaAudio {
                sample_rate: SampleRate::HZ_48000,
                channels: 2,
            };
            sounds
        ],
    }
}

impl Bench {
    pub fn empty() -> Self {
        Self {
            project: Project::new("test"),
            history: History::new(HistoryLimits::default()),
            registry: registry(),
        }
    }

    /// a 300 frame shot with sound, a photo, a song and an empty 30 fps sequence with two
    /// tracks of each kind
    pub fn new() -> Self {
        let mut b = Self::empty();
        let files = [
            file("/m/shot.mp4", Some(frames(300)), true, 1),
            file("/m/photo.jpg", None, true, 0),
            file("/m/song.wav", Some(Time::from_secs(60)), false, 1),
        ];
        b.ok("timeline.media.add", json!({ "files": files }));
        b.ok("timeline.sequence.add", json!({}));
        b
    }

    pub fn run(&mut self, kind: &str, params: Value) -> Result<ExecuteOutcome, String> {
        let record = CommandRecord::new(
            format!("timeline.{}", kind.trim_start_matches("timeline.")),
            params,
        );
        let command = self
            .registry
            .instantiate(&record)
            .unwrap_or_else(|e| panic!("{record:?}: {e}"));
        self.history
            .execute(command, &mut self.project)
            .map_err(|e| e.to_string())
    }

    pub fn ok(&mut self, kind: &str, params: Value) {
        if let Err(err) = self.run(kind, params.clone()) {
            panic!("{kind} {params}: {err}");
        }
        assert_eq!(self.project.check(), Ok(()));
    }

    /// runs a command that has to fail, and checks it left nothing behind
    pub fn refused(&mut self, kind: &str, params: Value) -> String {
        let before = self.project.clone();
        let err = self.run(kind, params).expect_err("it was accepted");
        assert_eq!(self.project, before);
        err
    }

    pub fn undo(&mut self) -> bool {
        self.history.undo(&mut self.project).unwrap()
    }

    pub fn redo(&mut self) -> bool {
        self.history.redo(&mut self.project).unwrap()
    }

    pub fn media(&self, i: usize) -> MediaId {
        self.project.media[i].id
    }

    pub fn seq(&self) -> &Arc<Sequence> {
        &self.project.sequences[0]
    }

    pub fn v(&self, i: usize) -> &Arc<Track> {
        &self.seq().video[i]
    }

    pub fn a(&self, i: usize) -> &Arc<Track> {
        &self.seq().audio[i]
    }

    /// part of the shot on V1, from `source_in` for `length` frames
    pub fn shot(&mut self, at: i64, source_in: i64, length: i64) -> ClipId {
        let (track, media) = (self.v(0).id, self.media(0));
        self.ok(
            "clip.add",
            json!({ "clips": [{
                "track": track, "start": frames(at), "sourceIn": frames(source_in),
                "duration": frames(length), "source": { "type": "media", "media": media },
            }]}),
        );
        self.v(0).clip_at(frames(at)).unwrap().id
    }

    /// the shot and its sound, linked, on V1 and A1
    pub fn shot_with_sound(&mut self, at: i64, source_in: i64, length: i64) -> (ClipId, ClipId) {
        let (v, a, media) = (self.v(0).id, self.a(0).id, self.media(0));
        let clip = |track| {
            json!({
                "track": track, "start": frames(at), "sourceIn": frames(source_in),
                "duration": frames(length), "source": { "type": "media", "media": media },
            })
        };
        self.ok(
            "clip.add",
            json!({ "linked": true, "clips": [clip(v), clip(a)] }),
        );
        let on = |t: &Track| t.clip_at(frames(at)).unwrap().id;
        (on(self.v(0)), on(self.a(0)))
    }

    pub fn clip(&self, id: ClipId) -> &Clip {
        self.project.clip(id).unwrap().clip
    }

    /// (start, length) of every clip on a track, in frames
    pub fn layout(track: &Track) -> Vec<(i64, i64)> {
        let at = |t: Time| {
            assert!(FrameRate::FPS_30.is_on_grid(t), "{t} is between frames");
            FrameRate::FPS_30.frame_at(t, Rounding::Floor)
        };
        track
            .clips
            .iter()
            .map(|c| (at(c.start), at(c.duration)))
            .collect()
    }
}

/// what a clip shows at every frame it is on: the source frame and one animated value
pub fn shown(clip: &Clip, param: &str) -> Vec<(i64, i64, Option<vellum_gpu::ParamValue>)> {
    let fps = FrameRate::FPS_30;
    let first = fps.frame_at(clip.start, Rounding::Floor);
    let last = fps.frame_at(clip.end(), Rounding::Floor);
    (first..last)
        .map(|n| {
            let u = clip.content_time(fps.time_of(n));
            let source = fps.frame_at(clip.source_time(u), Rounding::Floor);
            (n, source, clip.params.get(param).map(|p| p.at(u)))
        })
        .collect()
}
