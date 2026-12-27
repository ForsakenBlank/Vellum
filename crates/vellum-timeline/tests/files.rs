//! projects on disk and in the running app: saving, opening, crash recovery.
#![allow(clippy::unwrap_used)] // a failure while setting up is a failed test

mod support;

use std::path::Path;
use std::time::Duration;

use serde_json::{Value, json};
use support::{Bench, file, frames};
use vellum_core::app::{AppPaths, AppServices, SaveOutcome};
use vellum_core::bundle::{Bundle, BundleWriter};
use vellum_core::command::CommandRecord;
use vellum_core::documents::{DocumentManager, DocumentMeta, DocumentModel};
use vellum_core::events::EventBus;
use vellum_core::files::Workspace;
use vellum_core::history::HistoryLimits;
use vellum_core::recovery::Recovery;
use vellum_timeline::service::TimelineService;
use vellum_timeline::*;

/// a project with one of everything in it
fn full() -> Project {
    let mut b = Bench::new();
    let (one, _) = b.shot_with_sound(0, 50, 100);
    let (two, _) = b.shot_with_sound(100, 50, 100);
    b.ok(
        "transition.add",
        json!({ "kind": "transition.dissolve", "from": one, "to": two, "before": frames(10), "after": frames(7) }),
    );
    b.ok(
        "effect.add",
        json!({ "clips": [one], "kind": "effect.gaussian_blur" }),
    );
    b.ok("effect.add", json!({ "clips": [one], "kind": "plugin.unknown", "params": { "x": { "type": "choice", "value": "y" } } }));
    let owner = json!({ "type": "clip", "clip": one });
    for (t, v) in [(-5, 0.25), (50, 99.9)] {
        b.ok(
            "keyframe.set",
            json!({ "owner": owner, "param": "opacity", "time": frames(t), "value": { "type": "float", "value": v },
                    "easing": { "type": "bezier", "x1": 0.42, "y1": -0.1, "x2": 0.58, "y2": 1.3 } }),
        );
    }
    b.ok(
        "clip.set_speed",
        json!({ "clips": [two], "rate": { "num": 7, "den": 3 }, "reverse": true }),
    );
    let v2 = b.v(1).id;
    b.ok(
        "clip.add",
        json!({ "clips": [{ "track": v2, "start": 0, "source": { "type": "adjustment" } }] }),
    );
    b.ok(
        "track.set",
        json!({ "track": v2, "name": "Grade", "locked": true }),
    );
    let seq = b.seq().id;
    b.ok(
        "marker.add",
        json!({ "sequence": seq, "time": frames(3), "name": "a", "note": "b", "color": "pink" }),
    );
    b.ok("clip.nest", json!({ "clips": [two] }));
    b.project
}

#[test]
fn a_saved_project_comes_back_the_same() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("edit.vellum");
    let mut project = full();
    format::save(&project, &path).unwrap();
    // the file's name is the title
    project.title.clear();
    assert_eq!(format::open(&path).unwrap(), project);
    // and as a folder, which is what unzipping gives
    let folder = dir.path().join("edit");
    std::fs::create_dir(&folder).unwrap();
    let manifest = Bundle::open(&path).unwrap().read("manifest.json").unwrap();
    std::fs::write(folder.join("manifest.json"), manifest).unwrap();
    assert_eq!(format::open(&folder).unwrap(), project);
}

#[test]
fn autosave_state_restores_a_project() {
    let project = full();
    let state = project.to_state().unwrap();
    assert_eq!(state["kind"], "timeline");
    assert_eq!(Project::from_state(state).unwrap(), project);
}

#[test]
fn projects_vellum_cannot_work_on_are_refused_in_words() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("edit.vellum");
    let state = full().to_state().unwrap();
    let opened = |change: fn(&mut Value)| {
        let mut state = state.clone();
        change(&mut state);
        let mut w = BundleWriter::create(&path).unwrap();
        w.add_manifest(&state).unwrap();
        w.finish().unwrap();
        format::open(&path)
            .map(|_| ())
            .unwrap_or_else(|e| panic!("{e}"));
    };
    opened(|_| {});
    // fields from a later version that do not matter are passed over
    opened(|s| s["project"]["sequences"][0]["mood"] = json!("dark"));
    for (change, says) in [
        (
            (|s| s["format"] = json!(2)) as fn(&mut Value),
            "newer version of Vellum",
        ),
        (|s| s["kind"] = json!("image"), "a Vellum image project"),
        (
            |s| s["project"]["nextId"] = json!(3),
            "This project is damaged.",
        ),
        (
            |s| s["project"]["sequences"][0]["video"][0]["clips"][0]["duration"] = json!(1),
            "not on a frame edge",
        ),
        (
            |s| s["project"]["sequences"][0]["settings"]["frameRate"]["den"] = json!(0),
            "not a frame rate",
        ),
        (
            |s| s["project"]["sequences"][0]["video"][0]["clips"][0]["start"] = json!(0.5),
            "could not be opened",
        ),
    ] {
        let mut state = state.clone();
        change(&mut state);
        let mut w = BundleWriter::create(&path).unwrap();
        w.add_manifest(&state).unwrap();
        w.finish().unwrap();
        let err = format::open(&path).unwrap_err();
        assert!(err.contains(says), "\"{err}\" does not say \"{says}\"");
    }
    std::fs::write(&path, b"junk").unwrap();
    assert!(
        format::open(&path)
            .unwrap_err()
            .contains("could not be opened")
    );
}

#[test]
fn media_that_moved_with_the_project_is_found() {
    let dir = tempfile::tempdir().unwrap();
    let (old, new) = (dir.path().join("old"), dir.path().join("new"));
    for folder in [old.join("media"), old.join("project")] {
        std::fs::create_dir_all(folder).unwrap();
    }
    let shot = old.join("media").join("shot.mp4");
    std::fs::write(&shot, b"").unwrap();
    let mut b = Bench::empty();
    let files = [
        file(shot.to_str().unwrap(), Some(frames(10)), true, 0),
        file("/nowhere/lost.mp4", Some(frames(10)), true, 0),
    ];
    b.ok("media.add", json!({ "files": files }));
    let path = |root: &Path| root.join("project").join("edit.vellum");
    format::save(&b.project, &path(&old)).unwrap();
    std::fs::rename(&old, &new).unwrap();
    let project = format::open(&path(&new)).unwrap();
    let found = new.join("media").join("shot.mp4");
    assert_eq!(project.media[0].file.path, found.to_str().unwrap());
    // what cannot be found keeps its path, to be relinked
    assert_eq!(project.media[1].file.path, "/nowhere/lost.mp4");
}

fn start(dir: &Path) -> (AppServices, TimelineService) {
    let app = AppServices::start(AppPaths {
        config_dir: dir.join("config"),
        data_dir: dir.join("data"),
    })
    .unwrap();
    let service = TimelineService::start(&app);
    (app, service)
}

fn wait_until(what: &str, mut check: impl FnMut() -> bool) {
    for _ in 0..500 {
        if check() {
            return;
        }
        std::thread::sleep(Duration::from_millis(10));
    }
    panic!("{what} never happened");
}

fn run(app: &AppServices, id: &str, kind: &str, params: Value) {
    app.documents
        .execute(id, &CommandRecord::new(kind, params))
        .unwrap();
}

#[test]
fn a_project_is_made_saved_and_opened_in_the_app() {
    let dir = tempfile::tempdir().unwrap();
    let (app, service) = start(dir.path());
    let doc = service.new_project("main").unwrap();
    assert_eq!(
        (doc.title.as_str(), doc.workspace),
        ("Untitled project 1", Workspace::Video)
    );
    run(&app, &doc.id, "timeline.sequence.add", json!({}));
    let dirty = |id: &str| app.documents.info(id).unwrap().dirty;
    assert!(dirty(&doc.id));

    // without a file it asks where to go, and takes its name from there
    let save = app.saver("timeline").unwrap();
    assert_eq!(save(&doc.id), Ok(SaveOutcome::NeedsPath));
    let path = dir.path().join("My edit.vellum");
    service
        .save_as(&doc.id, &dir.path().join("My edit.mp4"))
        .unwrap();
    wait_until("the save", || !dirty(&doc.id));
    assert!(path.exists());
    let info = app.documents.info(&doc.id).unwrap();
    assert_eq!(info.title, "My edit");
    assert_eq!(info.path.as_deref(), path.to_str());

    run(
        &app,
        &doc.id,
        "timeline.sequence.add",
        json!({ "name": "Second" }),
    );
    assert_eq!(save(&doc.id), Ok(SaveOutcome::Started));
    wait_until("the second save", || !dirty(&doc.id));
    let kept = app.documents.read(&doc.id, Project::clone).unwrap();
    app.documents.close(&doc.id).unwrap();

    // opened like any other file, it finds its way to the timeline, not the image editor
    let opened = app.open_files(&[path], None, "main");
    assert!(opened.skipped.is_empty(), "{:?}", opened.skipped);
    let id = &opened.opened[0].id;
    assert_eq!(opened.opened[0].doc_type, "timeline");
    assert_eq!(opened.opened[0].workspace, Workspace::Video);
    let read = || app.documents.read(id, Project::clone).unwrap();
    wait_until("opening", || read().loading.is_none());
    assert_eq!(read().sequences, kept.sequences);
    assert_eq!(app.documents.info(id).unwrap().title, "My edit.vellum");
    assert!(!dirty(id));
    app.shutdown();
}

#[test]
fn a_project_that_is_still_opening_cannot_be_edited_or_saved() {
    let dir = tempfile::tempdir().unwrap();
    let (app, service) = start(dir.path());
    let doc = service.new_project("main").unwrap();
    let project = Project {
        loading: Some("/x.vellum".into()),
        ..Project::new("")
    };
    app.documents.replace(&doc.id, project).unwrap();
    let add = CommandRecord::new("timeline.sequence.add", json!({}));
    let err = app
        .documents
        .execute(&doc.id, &add)
        .unwrap_err()
        .to_string();
    assert!(err.contains("still opening"), "{err}");
    assert!(
        service
            .save_as(&doc.id, &dir.path().join("a.vellum"))
            .is_err()
    );
    app.shutdown();
}

#[test]
fn a_file_that_cannot_be_read_closes_its_tab_and_says_why() {
    let dir = tempfile::tempdir().unwrap();
    let (app, service) = start(dir.path());
    let path = dir.path().join("bad.vellum");
    let mut w = BundleWriter::create(&path).unwrap();
    w.add_manifest(&json!({ "kind": "timeline", "format": 99, "project": {} }))
        .unwrap();
    w.finish().unwrap();
    let doc = service.open_file(&path, "main").unwrap();
    wait_until("the tab closing", || !app.documents.is_open(&doc.id));
    wait_until("a notification", || {
        app.notifications.list().items.iter().any(|n| {
            n.body
                .as_deref()
                .is_some_and(|b| b.contains("newer version"))
        })
    });
    app.shutdown();
}

#[test]
fn a_crash_loses_nothing() {
    let dir = tempfile::tempdir().unwrap();
    let documents = || {
        let documents = DocumentManager::new(EventBus::new(), HistoryLimits::default());
        documents.register_type::<Project>();
        documents
    };
    let kept = full();
    {
        let before = documents();
        let meta = DocumentMeta::for_tool("test", Vec::new());
        let id = before.open(kept.clone(), meta).unwrap().id;
        let add = CommandRecord::new("timeline.sequence.add", json!({}));
        before.execute(&id, &add).unwrap();
        before.undo(&id).unwrap();
        before.mark_saved(&id).unwrap();
        before.redo(&id).unwrap();
        let recovery = Recovery::start(dir.path()).unwrap();
        recovery.autosave(&before).unwrap();
        // no goodbye: the lock on the session goes with it, as in a crash
    }
    let recovery = Recovery::start(dir.path()).unwrap();
    assert_eq!(recovery.offer().unwrap().documents.len(), 1);
    let after = documents();
    let restored = recovery.restore(&after);
    assert!(restored[0].dirty);
    let project = after.read(&restored[0].id, Project::clone).unwrap();
    assert_eq!(project.sequences.len(), kept.sequences.len() + 1);
    assert_eq!(project.sequences[..kept.sequences.len()], kept.sequences);
}
