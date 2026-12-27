//! how long edits take on a big project: 10,000 clips on ten tracks, each with an effect
//! and two keyframes. run with `cargo run --release -p vellum-timeline --example bench_edits`.
#![allow(clippy::unwrap_used, clippy::print_stdout)] // a benchmark, not part of the app

use std::time::Instant;

use serde_json::json;
use vellum_core::command::CommandRecord;
use vellum_core::documents::DocumentModel;
use vellum_core::history::{History, HistoryLimits};
use vellum_timeline::commands::registry;
use vellum_timeline::*;

const TRACKS: usize = 10;
const EACH: i64 = 1000;

fn median(name: &str, times: usize, mut f: impl FnMut(usize)) {
    let mut took: Vec<f64> = (0..times)
        .map(|i| {
            let started = Instant::now();
            f(i);
            started.elapsed().as_secs_f64() * 1000.0
        })
        .collect();
    took.sort_by(f64::total_cmp);
    println!("{name:<34} {:>8.3} ms", took[times / 2]);
}

fn main() {
    let registry = registry();
    let mut history = History::new(HistoryLimits::default());
    let mut project = Project::new("bench");
    let mut run = |project: &mut Project, kind: &str, params| {
        let record = CommandRecord::new(kind, params);
        history
            .execute(registry.instantiate(&record).unwrap(), project)
            .unwrap();
    };
    let frame = |n: i64| FrameRate::FPS_30.time_of(n);
    let file = json!({ "path": "/m/shot.mp4", "duration": Time::from_secs(3600),
        "video": { "width": 1920, "height": 1080, "frameRate": FrameRate::FPS_30 } });
    run(
        &mut project,
        "timeline.media.add",
        json!({ "files": [file] }),
    );
    run(
        &mut project,
        "timeline.sequence.add",
        json!({ "videoTracks": TRACKS }),
    );
    let media = project.media[0].id;
    let tracks: Vec<TrackId> = project.sequences[0].video.iter().map(|t| t.id).collect();
    for track in &tracks {
        let clips: Vec<_> = (0..EACH)
            .map(|i| {
                json!({ "track": track, "start": frame(i * 50), "sourceIn": frame(i * 60),
                    "duration": frame(50), "source": { "type": "media", "media": media } })
            })
            .collect();
        run(&mut project, "timeline.clip.add", json!({ "clips": clips }));
    }
    let clips: Vec<ClipId> = project.clips().map(|f| f.clip.id).collect();
    run(
        &mut project,
        "timeline.effect.add",
        json!({ "clips": clips, "kind": "effect.gaussian_blur" }),
    );
    for n in [0, 40] {
        // one at a time is how the window would do it, but slow to set up
        for sequence in &mut project.sequences {
            for track in &mut std::sync::Arc::make_mut(sequence).video {
                for clip in &mut std::sync::Arc::make_mut(track).clips {
                    std::sync::Arc::make_mut(clip)
                        .params
                        .entry("opacity".into())
                        .or_insert_with(|| Animated::fixed(100.0.into()))
                        .set_key(Keyframe::new(frame(n), 50.0.into(), Easing::EASE_IN_OUT));
                }
            }
        }
    }
    println!("{} clips on {TRACKS} tracks", clips.len());
    let middle = clips[clips.len() / 2];
    median("trim one clip", 200, |i| {
        let to = project.clip(middle).unwrap().clip.end() - frame((i % 2) as i64);
        let trim = json!({ "clip": middle, "edge": "end", "to": to });
        run(&mut project, "timeline.clip.trim", trim);
    });
    median("move one clip to another track", 100, |i| {
        let by = if i % 2 == 0 { 1 } else { -1 };
        let step = json!({ "clips": [middle], "by": 0, "videoTracks": by });
        run(&mut project, "timeline.clip.move", step);
    });
    let owner = json!({ "type": "clip", "clip": middle });
    median("drag a slider", 200, |i| {
        let value = json!({ "type": "float", "value": i as f32 });
        let set = json!({ "owner": owner, "param": "rotation", "value": value });
        run(&mut project, "timeline.param.set", set);
    });
    median("check every rule", 100, |_| project.check().unwrap());
    median("copy the project", 1000, |_| drop(project.clone()));
    median("state as json, for autosave", 10, |_| {
        project.to_state().unwrap();
    });
    let path = std::env::temp_dir().join(format!("vellum-bench-{}.vellum", std::process::id()));
    median("save", 10, |_| format::save(&project, &path).unwrap());
    println!(
        "{:.1} MB",
        std::fs::metadata(&path).unwrap().len() as f64 / 1e6
    );
    median("open", 10, |_| {
        format::open(&path).unwrap();
    });
    std::fs::remove_file(&path).unwrap();
}
