# Vellum architecture

This file explains how Vellum is put together and why. It is written for whoever works on the next phase, human or AI. Read `PLAN.md` first for the what; this file is the how.

Every section ends with the alternatives that were considered and why they lost, so a later phase can tell a deliberate choice from an accident before changing it.

## 1. The big picture

```
 ui/ (React, TypeScript)
   zustand stores  <──── tauri events ("job:changed", "documents:changed", ...)
   ipc.ts wrappers ────> tauri commands (invoke)
         │
 apps/desktop/ (thin tauri shell)
   AppState { AppServices, window counter }
   TauriSink: forwards every bus event to every window
         │
 crates/vellum-core/          AppServices: commands, documents, history, events,
                              settings, recent files, notifications, autosave, jobs
         ▲
 crates/vellum-media/         MediaService: ffmpeg, image decoders, probe, seek,
                              previews, metadata, the sqlite media cache (section 22)
         ▲
 crates/vellum-export/        QuickTools: export to size, video to gif, gif tools,
                              the converter (section 23)

 crates/vellum-gpu/           Engine and ViewHub: the render graph on the gpu or the
                              cpu, colour management, display tiles (section 24).
                              depends on no other vellum crate
         ▲
 crates/vellum-image/         ImageService: image documents, layers, selections,
                              painting, the .vellum format (section 25)
         ▲
 crates/vellum-ai/            AiService: onnx runtime, the model registry and
                              downloads, tiling and memory fallback (section 26)

 crates/vellum-timeline/      TimelineService: projects, sequences, clips, keyframes and
                              every edit to them (section 32)

 crates/vellum-audio, -capture, -vector, -automation   (stubs until their phase)
```

Rules that keep this healthy:

- **Dependencies point one way.** `vellum-core` depends on no other Vellum crate. Feature crates depend on core (and on each other only where the plan says so, for example timeline on media and gpu). Only `apps/desktop` knows about Tauri.
- **Logic lives in crates, not in the shell.** `apps/desktop` parses IPC arguments, calls into the core and maps errors to strings. Anything worth testing belongs in a crate so the CLI (phase 16) and tests can use it without a window.
- **The UI is a view.** Rust owns the state of settings, jobs, documents, recent files and notifications. The UI renders what Rust reports and asks Rust to change things. It never keeps its own copy of the truth that could drift. The only state the UI keeps is per window and throwaway: which tab is active, whether the palette is open, toasts, and the palette's recent commands.

## 2. Repo and tooling

- **Cargo workspace** at the root, edition 2024, resolver 3, `rust-version = 1.90` (the minimum Tauri 2.12 needs). Shared dependency versions live in `[workspace.dependencies]` so crates cannot drift apart.
- **Shared lints** in `[workspace.lints]`. `clippy::unwrap_used` is a warning, which CI turns into an error, so `unwrap()` outside tests fails the build. `clippy.toml` allows it in tests. An intentional unwrap needs an `#[allow]` with a comment saying why it cannot fail.
- **pnpm workspace** with one package for now (`ui/`, published as `@vellum/ui`). The Tauri CLI lives at the root, so `pnpm tauri dev` works from the repo root.
- **TypeScript is pinned to 6.0.x.** TypeScript 7 is out, but `typescript-eslint` only supports up to 6.0, and strict type-aware linting is worth more than the newer compiler. Revisit when `typescript-eslint` supports 7.
- **`.gitattributes` forces LF line endings** everywhere, so Prettier and rustfmt give the same answer on Windows CI as on Linux.
- **Prettier ignores Markdown.** `PLAN.md` and these docs are formatted by hand, and letting Prettier rewrap tables in the plan would make every phase's diff noisy.

## 3. Commands

File: `crates/vellum-core/src/command.rs`.

Every user action that changes a document is a `Command<T>`, where `T` is the thing it changes (an image document, a timeline, the app itself).

```rust
pub trait Command<T>: Any + Send {
    fn kind(&self) -> &'static str;          // stable id, eg "image.layer.set_opacity"
    fn name(&self) -> String;                // "Set layer opacity", for the history panel
    fn apply(&mut self, target: &mut T) -> Result<(), CommandError>;
    fn revert(&mut self, target: &mut T) -> Result<(), CommandError>;
    fn merge(&mut self, next: &dyn Command<T>) -> bool { false }
    fn params(&self) -> Result<serde_json::Value, CommandError>;
    fn undoable(&self) -> bool { true }
    fn memory_cost(&self) -> usize { size_of_val(self) }
}
```

Decisions:

- **`apply` and `revert`, not `do` and `undo`.** `do` is a Rust keyword, and `revert` reads better next to `History::undo`.
- **Commands carry their own undo state** (the old value, the replaced pixels) in fields marked `#[serde(skip)]`. `apply` captures it, `revert` uses it. This is the classic command pattern rather than snapshotting the whole document per step, because documents in this app are huge (a 50 megapixel image, a two hour timeline) and most edits touch a tiny part of them.
- **Serialisation is the user's intent, not the undo state.** `params()` returns only what is needed to rebuild the command from scratch, so a recorded macro replayed on another file captures fresh undo state there. A `CommandRecord { kind, params }` is the one wire format for UI dispatch, macros, the CLI and plugins.
- **An explicit `CommandRegistry<T>`** maps `kind` strings to factories. `register::<C>(info)` stores a monomorphised `fn(Value) -> Box<dyn Command<T>>`. The registry also holds `CommandInfo` (title, category, description), which is what the phase 1 command palette lists. Instantiating checks that the built command reports the kind it was registered under, which catches copy and paste mistakes.
- **Merging uses a downcast.** `merge(&mut self, next)` gets the next command (already applied) and folds it in if it is the same kind of edit, which is how a slider drag becomes one undo step. `command::downcast::<T, C>(next)` does the type check using trait upcasting to `&dyn Any` (stable since Rust 1.86).
- **Non-undoable commands** (`undoable() == false`) run and are recorded in macros but never land on the undo stack. "Export" and "start background removal" are commands too, so macros can replay them, but undo should not try to un-export a file.
- **Error contract:** `apply` must leave the target unchanged if it returns an error. History relies on this to stay consistent.

Alternatives considered:

- *Snapshot (memento) undo.* Simple and always correct, but costs a full document copy per step. It stays available as an implementation detail for individual commands (a filter can store the tile it replaced), without forcing it on every slider tweak.
- *`typetag` or `inventory` for automatic registration.* Less boilerplate, but they rely on linker tricks that are fragile across platforms and cannot register plugin commands at runtime. An explicit registry is a few lines per command and easy to inspect.
- *Type-erased target (`&mut dyn Any`).* Would allow one global history across document types, but loses compile-time checking for every command. One history per document is what users expect anyway.

## 4. Undo history

File: `crates/vellum-core/src/history.rs`.

`History<T>` is a **tree**. The root is the oldest state we can return to. Every other node holds the command that leads to it from its parent. Undoing and then doing something new starts a new branch instead of deleting the old one, which is the "branching history" from `PLAN.md` section 7.

- **Redo follows the most recently visited branch.** Each node remembers which child redo should take (`redo_child`), updated on undo, redo and checkout. This matches what people expect from Ctrl+Y.
- **`checkout(node)`** moves to any node on any branch by undoing up to the common ancestor and redoing down. The history panel will call this when the user clicks an entry on another branch.
- **Named snapshots are pointers to nodes**, so they are free to create. `restore_snapshot` is a `checkout`. Snapshots **pin** their node: pruning never removes it, so a snapshot can hold history beyond the limits until the user deletes it. Later phases can attach cached document states to snapshots if replaying a long path gets slow.
- **Limits:** `max_steps` (depth from root to the current state) and `max_bytes` (sum of `memory_cost`). When over, the root moves forward along the path to the current state and branches hanging off the old root are dropped. The defaults (500 steps, 1 GB) come from settings.
- **Merging rules.** A command merges into the current step only if: the current step was added less than `merge_window` (1.5 s) ago, nothing has been undone or redone since, the history was not `seal()`ed (the UI seals on pointer up), the current step has no children, and it is not the saved step or a snapshot. These keep merging from silently changing a step the user can see as a distinct point.
- **Dirty tracking:** `mark_saved()` remembers the current node, `is_dirty()` compares. Undoing back to the saved point makes the document clean again. If the saved node is pruned the document counts as dirty, which is the safe answer.
- **Macro recording** lives in the history because only the history knows about merges and undo. While recording, every executed command adds a `CommandRecord`; a merge updates the last record instead of adding one (so a drag records as one step); undo removes the undone step's record; non-undoable commands are recorded too. The result is a macro that matches what the user ended up doing, not every keystroke.
- `HistorySummary` (can undo, can redo, names, dirty) is sent to the UI in a `history:changed` event. `HistoryView` is the whole tree for the history panel.

Alternatives considered:

- *Linear undo stack.* Simpler, but loses work whenever someone undoes and changes something, which the plan explicitly rules out.
- *Snapshots as full copies.* Robust against pruning, but expensive for big documents. Pinning gives the same guarantee for free until memory is actually tight.
- *Dropping snapshots when pruning.* Keeps memory strictly bounded, but silently deleting something the user named felt worse than using more memory. The settings page can show history memory use later.

## 5. Event bus

File: `crates/vellum-core/src/events.rs`.

```rust
pub trait Event: Serialize + Clone + Send + Sync + 'static {
    const NAME: &'static str; // "job:changed"
}
```

- **One trait, many event types**, each defined next to the code that emits it (`JobEvent` in jobs, `HistoryChanged` in history). A single big enum in core would force core to know about every crate's events.
- **Rust subscribers get typed channels.** `bus.subscribe::<JobEvent>()` returns a `Subscription<JobEvent>`. Channels rather than callbacks mean an emitter can never deadlock on a subscriber that takes a lock, and a slow subscriber cannot block the emitter. Dropped subscriptions are cleaned up on the next emit.
- **Sinks get JSON.** The desktop app adds a `TauriSink` that forwards every event to the webview with `app.emit(name, payload)`. Events are serialised once per emit, and only if a sink exists.
- **The UI can send events too, but only whitelisted ones.** `bus.accept_from_ui::<UiReady>()` registers a type; `dispatch_from_ui(name, json)` deserialises into it, so a bad payload is rejected at the boundary. These go to Rust subscribers only, never back out to sinks, so nothing echoes. User actions do not use this path; they are commands.
- **Names use colons** (`job:changed`) because Tauri only allows letters, digits, `-`, `/`, `:` and `_` in event names.
- **Types are generated, names are checked.** Payload types are exported to `ui/src/bindings/` by `ts-rs` whenever `cargo test` runs. The name to type map lives in `ui/src/lib/events.ts`; a Rust test (`vellum-core/src/ui.rs`) fails if any event name is missing from it. CI deletes the bindings before running tests and fails if the regenerated files differ from what is committed.

Alternatives considered:

- *`tauri-specta`.* Generates typed command and event bindings straight from Tauri, but it (and `specta` under it) is still a 2.0 release candidate, and it would tie the core crates to Tauri. `ts-rs` works on plain types in any crate.
- *Callback subscribers.* Lower latency, but reentrancy and lock ordering get hard fast, and the latency of a channel hop is nothing next to a frame.
- *Bounded channels.* Would cap memory if a subscriber stops reading, but would mean either blocking emitters or dropping events. Subscribers are expected to drain or drop their subscription; revisit if one ever misbehaves.

## 6. Settings

File: `crates/vellum-core/src/settings.rs`.

The settings file is one JSON object with a `version` field next to the settings:

```json
{ "version": 1, "appearance": { "theme": "dark", "uiScale": 1.0 }, "jobs": { "maxCpuJobs": 2 } }
```

- **Generic store, typed schema.** `SettingsStore<S: SettingsSchema>` handles loading, migrating, saving and events. `AppSettings` is the app's schema. Other files that need the same treatment (shortcut presets, workspace layouts) can reuse the store with their own schema.
- **Most changes need no migration.** Every struct uses `#[serde(default)]`, so new fields get their default and removed fields are ignored. A migration is only needed when a field is renamed, moved or changes meaning. Migrations run on the raw JSON map before deserialising (`Migration { from, run }`), one step per version, so old files can be upgraded any number of versions in one load. A test checks every version step has a migration.
- **`sanitize()`** clamps or resets out-of-range values after every load and every update (UI scale, accent colour format, job limits, history limits).
- **Never lose the user's file:**
  - every write goes to `settings.json.tmp`, is flushed with `sync_all`, then renamed over the real file, so a crash mid-write cannot leave half a file;
  - a migrated file is backed up as `settings.json.v{old}.bak` before it is rewritten;
  - a file from a newer Vellum is read as well as possible and backed up before being rewritten, so going back to the newer version loses nothing;
  - a file that cannot be parsed or migrated is moved to `settings.json.corrupt-{timestamp}` and defaults are used. Startup never fails because of settings.
- **The UI sends JSON merge patches** (RFC 7396), for example `{ "appearance": { "theme": "light" } }`. The store applies the patch, validates by deserialising into the real type, sanitises, saves, then emits `settings:changed` with the full result. The UI store simply adopts what Rust sends back.
- **Updates are all or nothing.** If saving fails, the in-memory settings do not change.
- No-op updates do not write or emit.
- **Phase 1 additions need no migration.** `appearance.compact`, `shortcuts` (preset plus overrides) and `layout` (the current dock layout, the name it came from, saved layouts) are new fields with defaults, so `VERSION` stays 1 and a phase 0 file loads as is (tested). The default accent changed to the darkroom amber; files that already store an accent keep theirs.
- **What lives where.** Shortcuts and layouts are small and change rarely, so they stay in `settings.json`. Recent files change on every open and can grow, so they use the same store type in their own `recent.json` (`recent.rs`), with their own `recent:changed` event.

Alternatives considered:

- *SQLite for settings.* Already planned for caches and the library, but a JSON file is easy to read, diff, back up and fix by hand, which matters more for settings.
- *Lenient per-field parsing* (keep good fields when one has the wrong type). Nicer recovery, but a lot of code for a rare case. The whole file is backed up instead, so nothing is lost.

## 7. Job queue

Files: `crates/vellum-core/src/jobs/` (`mod.rs` types, `queue.rs` scheduler, `eta.rs` time estimates).

A job is a function plus a spec:

```rust
let id = queue.submit(
    JobSpec::cpu("Export holiday.mp4 to 10 MB").with_priority(JobPriority::High),
    move |ctx: &JobContext| {
        for frame in 0..frames {
            ctx.checkpoint()?;                    // pause and cancel take effect here
            ctx.set_progress_steps(frame, frames);
            encode(frame)?;
        }
        Ok(json!({ "path": out_path }))           // shown as "open when done"
    },
);
```

### Resources and limits

Each job needs one slot of a `JobResource`: `Cpu` (encoding, decoding, image maths), `Gpu` (renders, AI inference) or `Io` (downloads, big copies). Every resource has its own limit, so a long GPU upscale never stops a quick CPU conversion from starting. Defaults are 2 CPU, 1 GPU and 4 IO jobs: encoders and AI runtimes already use many threads each, and two GPU jobs would mostly fight over VRAM. Limits come from settings and follow them live.

`Io` is not in the plan's wording (which says GPU vs CPU), but phase 7 model downloads and phase 2 cache work would otherwise either block real CPU work or bypass the queue.

### Scheduling

- One `Mutex<State>` plus one `Condvar`. There is no scheduler thread: every change calls `pump()`, which starts as many waiting jobs as the limits allow.
- **One OS thread per running job.** Media jobs run for seconds to hours, so thread start-up cost is irrelevant, and a blocking FFmpeg or ONNX call cannot starve other jobs the way it would in a fixed pool or an async runtime.
- **Order:** waiting jobs are a list in start order. New jobs go after everything of the same or higher priority (`Low`, `Normal`, `High`, `Urgent`). The user can drag a job anywhere (`move_before`), and that order wins. Changing a priority moves the job to the end of its new band. A blocked GPU job at the head does not hold back CPU jobs behind it.

### Pause, cancel and retry

- **Cooperative.** `ctx.checkpoint()` returns `Err(Cancelled)` once cancel is requested (pass it on with `?`) and blocks while paused. A job that never checks just runs to the end, so long-running code must call it in its loops. Checking is two atomic loads, so calling it per frame is fine.
- **A paused job gives its slot back** and other jobs can run. When resumed, it queues for a slot ahead of other jobs of its priority and continues from the exact point it stopped, with all its local state intact.
- States reflect reality: `Pausing` and `Cancelling` mean the request is in but the job has not reached a checkpoint yet.
- **Automatic retries:** `JobError::failed` is retryable, `JobError::fatal` is not (a missing input file will not appear by trying again). Retryable failures retry up to `max_retries` times with doubling delays (capped at 5 minutes). The job keeps its place in line while it waits. Pausing a job that then fails parks it as `Paused` instead of retrying behind the user's back.
- **Manual retry** runs a failed or cancelled job again from the start. Tasks are `FnMut` rather than `FnOnce` for exactly this reason.
- **Panics are caught** with `catch_unwind` and turn into a failed job with the panic message. A crashing job never takes the app down, and its slot is always released.
- On app exit the shell cancels every job so nothing is left half written.

### Progress, ETA and events

- `set_progress` takes 0 to 1 and is cheap enough to call per frame. Progress-only updates reach the UI at most every 100 ms per job; state changes are always sent at once.
- ETA uses an exponential moving average of progress per second (weight 0.3, samples at least 200 ms apart, no estimate in the first second), measured on running time only, so pauses do not distort it. If progress goes backwards (a second encoding pass) the measurement restarts.
- Events are `JobEvent::Updated { job }` with a full `JobSnapshot`, `Removed { id }` and `Order { waiting }`. Full snapshots rather than diffs mean the UI cannot get into a wrong state by missing one event.
- **Events are sent after the lock is released,** so a slow listener cannot stall the queue. The price is that events from different threads can arrive out of order, so every event carries a `revision` from one global counter and the UI ignores anything older than what it has. The UI also remembers the revision a job was removed at, so a late update cannot bring it back.
- **Startup:** the UI subscribes first, then fetches `JobsOverview { jobs, waiting, revision }` (taken under one lock) and merges it, keeping any event that arrived meanwhile with a higher revision. Nothing is lost in the gap.

Alternatives considered:

- *Tokio or another async runtime.* Most heavy work here is blocking native code (FFmpeg, ONNX, image codecs), which would need `spawn_blocking` anyway. Threads keep the model simple and debuggable.
- *A fixed thread pool (rayon).* Rayon is right for data parallelism inside a job, not for scheduling long jobs, and one blocking job would occupy a pool thread indefinitely.
- *Preemptive pause* (suspending threads or processes). Not portable for threads, and unsafe while holding locks or GPU resources. Phase 2 may still pause an FFmpeg child process with OS signals inside a job, behind the same `checkpoint` API.
- *Diff events instead of snapshots.* Smaller, but a missed or reordered diff corrupts the UI state. Snapshots are a few hundred bytes.

## 8. Desktop shell

Directory: `apps/desktop/` (crate `vellum-desktop`, binary `vellum`).

- `AppState` holds the `AppServices` from `vellum-core` (section 12), the `MediaService` from `vellum-media` (section 22), the `QuickTools` from `vellum-export` (section 23), the `Renderer` around `vellum-gpu`'s engine (section 24, `src/render.rs`) and a counter for window labels. It is created in Tauri's `setup` hook and managed by Tauri. Everything that used to live here in phase 0 (job limit following, logging the ready event) moved into `AppServices` so it is tested.
- `TauriSink` forwards bus events to every window.
- IPC commands (`src/ipc.rs`) stay thin: parse, call into the core, map errors to strings with `IpcError`. The list covers settings, app commands (`list_commands`, `run_command`, `get_keymap`), documents and their history, recent files, recovery, notifications, job results and the job queue, the media commands from phase 2 (`media_capabilities`, `probe_media`, `media_thumbnail`, `media_filmstrip`, `media_waveform`, `waveform_overview`, `strip_metadata`, `media_cache_stats`, `clean_media_cache`), the quick tool commands from phase 3 in `src/tools.rs` (`run_quick_tool`, `size_plan`, `anim_estimate`, `gif_frames`, `convert_targets`, `media_frame`, `preview_file`, `copy_files`), the render commands from phase 4 in `src/render.rs` (`open_view`, `view_frame`, which answers with a binary `tauri::ipc::Response` rather than json, `close_view`, `render_status`), and `start_sample_job`, which is kept so the queue can still be tried by hand. Media commands that touch the disk are `async` and run on a blocking thread, so a slow disk or an ffprobe call never freezes the window.
- **Plugins:** `tauri-plugin-dialog` for the open file dialog and `tauri-plugin-opener` for opening job results. The opener is only called from Rust, from `open_result`, which refuses any path that is not the result of a job in the queue. The webview has no opener permission of its own, so it cannot be used to open arbitrary files.
- **Thumbnails** use the asset protocol. Its scope starts empty; Rust allows each file one at a time as it is opened or listed in recent files (`allow_asset`), plus the media cache folder, which holds nothing but Vellum's own previews.
- **Windows:** the first window is `main`. `tear_off_document` builds a new window labelled `doc-1`, `doc-2` and so on, loading the same UI, and moves the document there. The capability file covers `main` and `doc-*`. When a document window is destroyed its documents move back to `main`, and closing `main` quits the app.
- On exit the shell calls `AppServices::shutdown`: stop autosave, cancel jobs, write the last autosave.
- Errors reach the UI as plain strings via `IpcError`.
- The content security policy only allows the app's own scripts and the IPC and asset protocols.
- **The crate has no tests, on purpose.** `tauri-build` embeds the Windows app manifest only into the main binary, and a test binary that links Tauri can then fail to start on Windows. Everything worth testing lives in `vellum-core` or the other crates. The lib and bin targets set `test = false` so `cargo test --workspace` does not try to run them.
- Logging uses `tracing`. Set `VELLUM_LOG=debug` (or any `tracing` filter) to change it.

## 9. UI

Directory: `ui/` (Vite, React 19, TypeScript strict with `noUncheckedIndexedAccess` and `exactOptionalPropertyTypes`).

- `src/lib/ipc.ts` wraps every Rust command with its generated types. `src/lib/events.ts` maps event names to payload types and gives `onRustEvent` and `sendUiEvent`.
- `src/connect.ts` runs once per window at start-up: subscribe to every event and to file drops, then load settings, jobs, commands, the keymap, documents, recent files, notifications and the autosave status, then ask for a recovery offer (main window only), then send `ui:ready`.
- State lives in small zustand stores (`src/state/`). Anything with tricky logic is a pure function next to its store (`applyJobEvent`, `nextActive` for tabs) so it is unit tested without React.
- Pure logic lives in `src/lib/` and is tested there: keyboard chords (`keys.ts`), fuzzy search (`fuzzy.ts`), drop routing (`routing.ts`), the dock layout reducer (`dock.ts`) and accent colour contrast (`color.ts`).
- `src/shell/` is the app frame (section 18). `src/workspaces/` holds the workspace and quick tool catalogues and the placeholder views that later phases replace.
- Radix UI primitives (tooltip, dialog, menubar, context menu, dropdown, popover, switch) with Tailwind 4 and lucide icons. Inter is bundled with `@fontsource-variable/inter`, so the type looks the same on every OS and the CSP needs no outside fonts.
- `components/Button.tsx` requires a `tooltip` prop, and `IconButton` requires a `label` that doubles as its tooltip and accessible name. Both take a `command` prop that shows that command's current shortcut, read live from the keymap, so tooltips follow the user's shortcut changes.
- Outside the desktop app (a plain browser) the UI says so instead of failing.
- ESLint uses `typescript-eslint`'s `strictTypeChecked` preset plus the React hooks rules. Generated bindings and the e2e fixture are excluded from ESLint and Prettier.

## 10. Testing and CI

- `cargo test --workspace` covers the media core against real files from phase 2 (section 22), and commands, history, the event bus, settings (including migrations, corruption and failed writes), the job queue, and from phase 1 the document manager, file routing, shortcuts and presets, recent files, notifications, autosave and recovery (crashes, clean exits, live sessions in another window, broken folders, unknown document types), the app command registry and `AppServices` start-up and shutdown.
- Vitest with Testing Library covers the stores and pure logic listed in section 9, the shell, the jobs panel and the palette's item list.
- **Playwright** (`ui/e2e/`, `pnpm e2e`) covers drop routing, the command palette and crash recovery end to end (section 21).
- Rust tests also write generated files the UI reads: the TypeScript bindings, `ui/src/bindings/fileKinds.json` and `ui/e2e/fixtures/backend.json`. A file is only rewritten when its contents change.
- The render engine is tested on both of its backends (section 24). Its gpu tests need an adapter: CI installs Mesa's software Vulkan (lavapipe) on Linux and sets `VELLUM_REQUIRE_GPU` so they cannot be skipped there.
- CI (`.github/workflows/ci.yml`) runs on Windows, macOS and Linux: `cargo fmt --check`, `cargo clippy --workspace --all-targets -D warnings`, `cargo test --workspace`, ESLint, Prettier, `tsc`, Vitest and a production build of the UI. The Linux job also installs the Tauri system packages and checks the generated files are committed and current. A separate Linux job installs Chromium and runs Playwright, keeping the report when something fails.

## 11. Known limits and notes for later phases

- **Placeholder documents.** Workspaces without an editor yet open a `PlaceholderDocument` with a title and notes, so undo, redo, autosave and recovery can be tried for real. Save only marks it saved because there is no file format to write. Real document types register with `DocumentManager::register_type`, and take over opening their files with `AppServices::set_opener` and saving with `set_saver` (phase 5 did this for images, section 25).
- **Document state.** `DocumentModel::to_state` returns JSON. Big documents also return `state_files`: binary files autosave writes next to the JSON, after the documents lock is released and only when a file's stamp changed (phase 5, section 25).
- **One lock for all documents.** `DocumentManager` holds one mutex. Most image commands take milliseconds, but merging layers, feathering or a "sample all layers" wand on a big picture can take a few hundred, and every other document waits meanwhile. Documents should get their own locks before filters arrive in phase 6, or the slow ones should become jobs.
- **Autosave runs on its own thread, not as a job.** It writes a few small files and must not fill the jobs panel every minute. When document states get big it should become a hidden IO job so it shares the IO limit.
- **Torn off windows keep no layout.** They show tabs and the document, no rail or docks. Window titles are set when the window opens and do not follow a rename yet.
- **Drag and drop between windows** is done by dragging a tab out of a window (new window) or from the tab menu (move to the main window). Dragging a tab straight into another existing window needs native drag support and is left for later.
- **Commands in a workspace context** (like `image.brush`) are supported by the keymap and the shortcut handler, but no workspace registers any yet.
- **macOS uses Command for Ctrl.** Chords store `Ctrl`, and on macOS the Command key counts as Ctrl. The real Control key on a Mac also counts as Ctrl for now.
- **Pause is cooperative.** Every long loop in a job must call `ctx.checkpoint()`. FFmpeg runs as a child process whose output is read on the job thread (section 22), so cancel kills it at the next read, and pause stops reading, which stalls FFmpeg once its output pipe fills. For an encode that only writes a progress line every half second that takes a minute or two, so a paused encode keeps going for a while before it really stops. Suspending the process (SIGSTOP, `NtSuspendProcess`) would be instant but needs platform code; worth doing if it bothers anyone.
- **Snapshots pin history.** A user who keeps an early snapshot keeps every step after it. If that becomes a memory problem, store a full document state in the snapshot and unpin it.
- **Event subscriptions are unbounded channels.** Fine for the current subscribers; anything that subscribes and stops reading leaks memory. The settings and notification followers live as long as the process by design.
- **The window has only been run on Linux,** under a virtual X display (Xvfb, with openbox as the window manager for the close tests) in a headless container. Phase 5's second half was checked there by hand too (section 25, Testing). Dropping files from a real file manager was not possible there, so the drop path was tested through the same Tauri events in Playwright. It has not been opened on Windows or macOS yet.

## 12. App services

File: `crates/vellum-core/src/app.rs`.

`AppServices::start(paths)` opens everything a running Vellum needs and returns one cheap to clone handle: the event bus, settings, recent files, the job queue, the document manager, the notification centre, recovery and the app command registry. `shutdown()` stops autosave, cancels jobs and writes the last autosave.

- **Start-up never fails on a bad file.** Only an unusable settings folder stops start-up. Unreadable settings are reset and reported as a notification; a recovery folder that cannot be created turns autosave off and says so.
- **Background threads hold only what they need.** The settings follower (job limits, history limits, and a new `keymap:changed` when shortcuts change) holds the job queue, the documents and the bus. The autosave thread holds an `Autosaver` with the recovery handle, and is stopped and joined on shutdown, so dropping the services really releases the recovery lock. An earlier draft let the threads hold a full clone of the services, which kept the lock alive forever.
- **Opening files** lives here (`open_files`), not in the shell: one document per supported file in the workspace that fits it, or one quick tool session for all of them; files already open are not opened twice; unsupported files come back with a reason in plain words; every opened file goes to the top of the recent list.

Alternatives considered:

- *Keep wiring in the desktop crate.* It worked in phase 0 with three services. With eight, the wiring is real logic (what follows what, what happens on a bad file) and it could not be tested there.

## 13. Documents

File: `crates/vellum-core/src/documents.rs`.

`DocumentManager` owns every open document. Each one is a `DocumentModel` (title, state for autosave, its own `CommandRegistry`) wrapped together with its own `History`, behind an object safe `OpenDocument` trait so documents of different types live in one list.

- **One history per document**, as section 3 planned. Undo in one tab never touches another. History limits from settings reach every open document.
- **Rust owns the tab list.** `documents:changed` sends every open document in tab order with its window, title and dirty flag. Moving a tab (reorder, tear off, back to main) is a Rust call, so every window agrees. Which tab is active is per window and stays in the UI.
- **Events are emitted while the lock is held**, unlike the job queue. Document changes come from IPC calls that are already serial, so holding the lock keeps events in the same order as the changes without revision numbers. It is safe because sinks and subscribers never call back into the manager.
- **Every change emits `history:changed`** for the document it touched and `documents:changed` with the full list. The edit menu, the undo and redo buttons, the tab dirty dot and the history panel all follow those.
- **Undo and redo are app commands** (`edit.undo`, `edit.redo`) that take the active document from the UI, so the menu, shortcuts and palette all reach the same code.
- A revision counter goes up on every change so autosave can skip writing when nothing changed.
- `History::mark_unsaved` was added so a document restored after a crash counts as unsaved until the user saves it.

Alternatives considered:

- *Tabs owned by the UI.* Simpler for one window, but with torn off windows two webviews would each own part of the list and moving a tab would need them to agree. One list in Rust avoids that.
- *Separate locks per document.* Better for long edits, unnecessary for now (section 11).

## 14. Autosave and crash recovery

File: `crates/vellum-core/src/recovery.rs`.

Every running Vellum owns a session folder under `recovery/` in the app data folder, holding a `lock` file, `manifest.json` (the open documents, when they were saved, whether Vellum exited cleanly) and one state file per document.

- **An OS file lock tells a live session from a dead one.** Each session holds an exclusive `File::lock` (stable since Rust 1.89) on its `lock` file. On start-up any folder whose lock can be taken belongs to a session that is gone. Two Vellum windows running at once never offer each other's work, which a pid file cannot promise across platforms. Folders are claimed with `create_dir`, which fails if the folder exists, so two sessions started in the same millisecond never share one, and a session never waits for its own lock (`try_lock`). Phase 3 found the old naming could deadlock under load.
- **Autosave writes atomically** (temp file, flush, rename, the same helper as settings) every N seconds from settings, and only if the document revision changed. State files of closed documents are removed.
- **Binary state files** (phase 5) go in a `doc-3.files/` folder beside the document's JSON. Each has a stamp that changes when its contents do; autosave remembers what it wrote and skips unchanged files, so painting one layer of a twenty layer picture rewrites one file. The files are written from cheap snapshots (shared tiles) after the documents lock is released, each to a temporary name first. Restoring passes the folder back to the document type's loader.
- **Nothing is deleted until the user decides.** Old sessions found at start-up are held, locked, until the prompt is answered. Restore opens every document (unsaved ones marked unsaved) and only then deletes the folder; a document that cannot be loaded (an unknown type from a newer Vellum) keeps its folder. Discard deletes them.
- **Crash or quit.** A clean exit writes a last autosave with `cleanExit: true` and deletes the folder only if nothing is unsaved. So the next launch can say either "Vellum did not close properly" or "Vellum was closed with unsaved changes". Like VS Code's hot exit, quitting with unsaved work never loses it, but here the user is asked rather than surprised.
- Torn off windows do not come back; their documents return in the main window.
- `autosave:changed` drives the "Autosaved 2 min ago" note in the status bar, and failures show there with the reason.

Alternatives considered:

- *A single recovery file.* The next session would overwrite the crashed session's data before the user answered the prompt. Per session folders avoid that by construction.
- *Restore silently on a clean exit.* Less clicking, but a user who quit on purpose may not want old tabs back. One prompt with honest wording is calmer than a surprise.

## 15. App commands and UI actions

File: `crates/vellum-core/src/actions.rs`.

Every menu item, shortcut, palette entry and toolbar button runs an app command from one `CommandRegistry<AppContext>`, as section 11 asked for phase 1. `list_commands` sends their `CommandInfo` to the UI for the palette, menus, tooltips and the shortcut editor.

- **Two flavours, one path.** *Rust actions* change something Rust owns (theme, compact mode, zoom, undo, redo, save, clear finished jobs, clear recent files, notifications). *UI actions* only make sense in a window (open the palette, switch workspace, tear off a tab, toggle a panel); running one returns its record in `CommandOutcome.uiActions` and the window performs it. Both go through `run_command`, so a macro recorder (phase 16) sees every step the user took.
- A small `app_commands!` macro declares each command's struct, palette entry and body in one place. Every command is `undoable() == false`; undo belongs to documents.
- `CommandOutcome.message` carries quiet feedback such as "Nothing to undo", shown as a toast.
- Tests check every kind used in a shortcut preset is registered, and that every description is a full sentence without an em dash.

Alternatives considered:

- *UI actions only in TypeScript.* Faster by one IPC round trip (well under a millisecond), but then macros, the CLI and plugins could not see them, and the palette would list commands from two places.
- *One generic `UiAction { kind }` command.* The registry checks a built command reports the kind it was registered under, which a single struct cannot do for many kinds without leaking strings. The macro keeps the explicit, inspectable list.

## 16. Shortcuts

File: `crates/vellum-core/src/shortcuts.rs`.

- **Canonical chords.** Every chord is stored as `Ctrl+Alt+Shift+Meta+Key`, so comparing chords is string equality. `normalize_chord` accepts aliases (`cmd`, `option`, `esc`, `ArrowUp`) from files and users.
- **Physical keys.** The UI builds chords from `KeyboardEvent.code`, named after the US layout, so `Ctrl+Z` stays in the same place on an AZERTY keyboard, as in Photoshop and Resolve.
- **Presets are changes on top of Vellum's own map.** Photoshop (Ctrl+K opens settings, Tab hides panels, export on Ctrl+Alt+Shift+W), Premiere (export on Ctrl+M, workspaces on Alt+Shift+number), Resolve (pages on Shift+2 to Shift+8, export on Shift+8) and Audacity (redo on Ctrl+Y, preferences on Ctrl+P). A chord a preset hands to one command is taken from whatever had it, and a test checks no preset has conflicts.
- **The user's overrides sit on top of the preset** in `AppSettings.shortcuts`, so switching preset keeps personal changes. An empty list unbinds a command.
- **Contexts.** A command whose kind starts with a workspace name (`image.brush`) only fires in that workspace; everything else is global. Two commands clash if they share a chord in the same context. A workspace's own command may take a global command's chord: inside that workspace it wins, which the window always did and phase 5 made the rule, so the image editor can follow Photoshop (Ctrl+E merges down there and exports to a size everywhere else). Presets only take a chord away from commands in the same context. Rust computes the conflict list for the editor's warning; the editor checks a new chord instantly with the same rule in TypeScript before saving.
- **Typing wins.** In a text field, plain keys and editing chords (Ctrl+Z, Ctrl+A, Ctrl+C) stay with the field; app shortcuts like Ctrl+K and Ctrl+S still fire.

## 17. File routing

File: `crates/vellum-core/src/files.rs`.

`FILE_KINDS` maps extensions to a `FileKind` (image, camera raw, GIF, video, audio, vector, PDF, project) and each kind to the workspace that opens it. A Rust test writes the same table to `ui/src/bindings/fileKinds.json`, so the drop overlay in the window and `open_files` (and later the CLI) always agree. GIFs open in the video workspace because the GIF tools work on frames over time; PDFs open with vector tools; `.vellum` projects open in the workspace of the crate that claimed the kind in their manifest (`AppServices::set_project_opener`, section 32), and in the image editor otherwise.

The quick tools (`ui/src/workspaces/quickTools.ts`) list the kinds they accept, and `planDrop` in `ui/src/lib/routing.ts` turns files plus a target (the window, or one tool card) into what will happen: open in a workspace, open a tool, or a refusal with a reason. The overlay shows that plan while dragging; dropping performs the same plan.

## 18. The shell and design system

Directories: `ui/src/styles/`, `ui/src/shell/`.

**Visual direction: "darkroom".** Graphite surfaces stepping up from the window background, warm off white text, and a safelight amber accent the user can change. The light theme is warm paper with ink text; high contrast is pure black with white text and solid lines. A soft film grain sits behind empty canvases and the home drop zone.

**Tokens** live in `styles/tokens.css` as CSS variables and reach Tailwind through `@theme inline`, so `bg-panel` or `text-fg-muted` follow the theme with no JavaScript: five surface levels, three text levels, lines, accent with a computed readable ink (`--accent-fg`, picked by WCAG contrast in `lib/color.ts`), semantic colours, a type scale in rem (so the UI scale setting scales everything), a 4 px spacing grid, radii, elevations, motion durations under 150 ms for panels, and z layers. Token names avoid Tailwind's own namespaces (`--fs-*` rather than `--text-*`) so the two never fight. `data-theme`, `data-density="compact"` and `data-reduced-motion` on `<html>` switch them; reduced motion also follows the OS setting.

**Layout.** A title bar (logo, menu bar, document tabs, palette button, notification bell), a rail of workspaces, the dock frame around the centre, and a status bar (where you are, autosave, jobs, layout, zoom). The home screen and empty workspaces are views in the centre.

- **Docks** (`lib/dock.ts`, `shell/Dock.tsx`): left, right and bottom docks hold groups of panels shown as tabs. Panels drag by their tab onto another group's tab strip or a dock edge; docks and groups resize by their edges. The layout is a plain value saved in `AppSettings.layout` on pointer up, with built in presets (Default, Editing, Focus) and user saved layouts. Dragging uses pointer events, not HTML drag and drop, because Tauri's file drop handling turns HTML drag and drop off on Windows.
- **Tabs** reorder by dragging and tear off by dragging out of the window or from their context menu; middle click closes. Closing a tab with unsaved changes asks first.
- **File drops** come from Tauri's drag and drop events, which carry real paths and the pointer position. The position is hit tested against `data-drop-tool` cards so a drop on a quick tool opens that tool.
- **Command palette** (`shell/palette/`): fuzzy search over commands, settings, recent files and presets (shortcut presets and layouts), with recent commands first. Titles match fuzzily; keywords (descriptions, categories) need the actual word, because fuzzy matching across long descriptions found nonsense.
- **Settings window** with sections, a search over every setting and every shortcut, and the shortcut editor. Changes are JSON merge patches; removing a shortcut override sends `null`, since merge patches cannot remove a key any other way.
- **Notification centre and toasts.** New notifications pop up as toasts in the main window only, so torn off windows do not repeat them. Errors stay until dismissed.
- **Empty states, skeletons and tooltips.** Every panel and list says what it is for when empty, lists that load show skeletons, and every control has a tooltip that shows its live shortcut.

Alternatives considered:

- *A native menu bar.* Platform menus would look different on each OS and need their own enabled state wiring. The in-app menu bar is driven by the same command list and keymap as everything else; macOS keeps Tauri's default app menu for standard items.
- *A settings window as its own OS window.* It would need its own copy of the stores and focus handling. A large modal reads the same stores and closes with Escape.
- *HTML drag and drop for tabs and panels.* See the docks bullet above.

## 19. Notifications

File: `crates/vellum-core/src/notifications.rs`.

The `NotificationCenter` keeps the last 100 notifications for the session and sends the whole list on every change (`notifications:changed`), like jobs send full snapshots. It follows job events itself: a job that finishes gets a success notification with "Open" when its result has a `path`, a failure gets one with "Retry". Cancelled jobs stay quiet because the user asked for that. It remembers each job's last state so a repeated update does not notify twice, and a retried job can notify again. Start-up problems (settings reset, autosave off) arrive the same way.

## 20. Jobs panel

File: `ui/src/shell/panels/JobsPanel.tsx`.

Built on the phase 0 queue: pause, resume, cancel, retry and remove; waiting jobs reorder by dragging their handle or with "Start sooner" and "Start later" (both call `move_job`); finished jobs with a result path offer "Open" and "Show in folder"; and running jobs have an "Open when done" switch. That switch is a per window wish kept in the UI, not saved, because it only matters while the window watches the job.

## 21. End to end tests

Directory: `ui/e2e/`.

Playwright cannot drive the WebKit webview Tauri uses on Linux, so the e2e tests run the real UI in Chromium against a fake backend (`fakeBackend.ts`). It installs the same globals `@tauri-apps/api` talks to (`window.__TAURI_INTERNALS__`, the event plugin and window metadata) and answers the IPC commands the UI uses.

- **Real data, not copies.** The fake reads `e2e/fixtures/backend.json` (the registered commands, the keymap of every preset and the default settings) and `fileKinds.json`, both written by Rust tests. If a command or default changes in Rust, the e2e tests see it.
- **Drops use Tauri's event names** (`tauri://drag-enter` and so on) with physical pixel positions, so the drop code path is the one the desktop app runs.
- **A reload is a restart.** The fake keeps its state in `localStorage`; reloading without calling its `cleanExit()` leaves the session behind as a crash would, and the next load offers to restore it.
- The tests cover drop routing (workspaces, several files, tool cards, refusals, files already open), the palette (shortcut, keyboard navigation, every registered command, recent files, settings, shortcut presets) and crash recovery (restore, discard, quit with unsaved work, clean quit, undo and redo from the shortcut and the edit menu).

The Rust side of the same features (recovery folders, locks, routing, document history) is tested in `vellum-core`, and the whole app was also run on a virtual display to check it end to end, as noted in section 11.

Alternatives considered:

- *`tauri-driver` with WebDriver.* Drives the real app, but only on Linux and Windows, needs a built binary per run, and cannot fake a crash or a file drop from outside. It is worth adding for smoke tests in phase 18.
- *Tauri's `mockIPC` helper.* It mocks invoke well but events and window metadata less so, and it runs inside the bundle rather than before it loads. A small init script is clearer and lets the tests reload the page.

## 22. Media core

Crate: `crates/vellum-media`. Phase 2.

Everything that reads a media file goes through here: decoding images, probing any file into one `MediaInfo`, seeking to exact video frames, making thumbnails, filmstrips and waveforms, stripping metadata, and encoding. `MediaService` (`service.rs`) wraps it for the app: it runs previews as background jobs, keeps results in the media cache, and tells the UI when they are ready.

```
 MediaService ── probe (cached) ──────────── probe.rs ── ffprobe, or picture.rs + exif
      │       ── thumbnail / filmstrip ───── thumbs.rs ── picture.rs, seek::grab
      │       ── waveform ────────────────── waveform.rs ── ffmpeg to pcm, folded into peaks
      │       ── frame index (cached) ────── seek.rs ── ffprobe packet times
      │       ── strip metadata (a job) ──── metadata.rs ── own jpeg/png/webp writer, ffmpeg -c copy
      ▼
 MediaCache (cache.rs): index.sqlite + files/, keyed by path, size and modified time
 ffmpeg/: locate, run (process.rs), hardware check (hw.rs), encode with fallback (encode.rs)
```

### FFmpeg as a program, not a library

The plan says `ffmpeg-next`. Vellum runs the `ffmpeg` and `ffprobe` programs instead, and talks to them through arguments, pipes and `-progress` output.

- **Builds and CI stay simple.** `ffmpeg-next` needs FFmpeg's development headers and libraries at build time on every OS, at exactly the version the bindings expect, which is painful on Windows and macOS runners and for anyone cloning the repo. A program is found at run time; the build needs nothing.
- **Crashes stay outside.** A bad file that crashes a decoder kills one child process and fails one job with its error, instead of taking the app down. The workspace also denies `unsafe`, and a lot of `ffmpeg-next` use ends up close to raw FFI.
- **Licensing is cleaner.** Shipping an LGPL FFmpeg as a separate program is the textbook way to stay within the LGPL. It also lets a user point Vellum at their own full build (with x264, say) through `VELLUM_FFMPEG_DIR` without Vellum distributing it.
- **The cost is per call start-up**, about 20 to 40 ms per process, and passing frames through pipes. That is nothing next to an encode, a probe or a thumbnail. It is too slow for smooth playback and scrubbing, where phase 8 needs a decoder that stays open. That decoder can still be a long running FFmpeg process streaming raw frames, or a linked decoder behind the same `FrameIndex` API; the seek code is written so that choice stays open.

Finding FFmpeg: `VELLUM_FFMPEG_DIR`, then the folder of the Vellum program (where the installer will put it in phase 18), then `PATH`. Without it the app still starts, images still open, and a notification says what is missing.

**Running it** (`ffmpeg/process.rs`): stdout is read on the job thread, so `checkpoint()` runs between reads and cancel kills the process at once. stderr is drained on a helper thread (so a chatty process cannot deadlock on a full pipe) and its last lines become the error message. A `Running` that is dropped kills its process, so a panicking job never leaves FFmpeg behind. On Windows the child gets `CREATE_NO_WINDOW` so no console flashes up.

**Hardware encoders** (`ffmpeg/hw.rs`): FFmpeg lists every encoder it was built with, whether or not the machine has the hardware (Ubuntu's FFmpeg lists NVENC on a laptop with no NVIDIA card). So every hardware encoder that could exist on this OS gets a tiny test encode at start-up, in parallel, on a background thread, and only working ones are offered. Software encoders are trusted from the list. The result reaches the UI as `media:capabilities`.

**Encoding** (`ffmpeg/encode.rs`) is the base phase 3 builds on: a request (trim, video and audio plans, scale, fps, quality or bitrate, strip metadata) becomes arguments; each encoder's idea of "quality" is mapped from the x264 CRF scale; progress comes from `-progress pipe:1`. Output goes to `name.vellum-part.ext` and is renamed only on success, so a failed or cancelled encode never leaves half a file under the real name. If a hardware encoder fails, the same request runs again in software and the outcome says so.

### Images

`picture.rs` is one API (`decode`, `dimensions`) over every still format:

- PNG, JPEG, WebP, GIF, TIFF, BMP, ICO, TGA, QOI, HDR and EXR through the `image` crate, including every frame of animated GIF, APNG and WebP. EXIF orientation is applied, so portrait photos come out upright and report upright sizes.
- **Camera raw through `rawler`** (pure Rust, from dnglab) rather than libraw: nothing native to build or ship. Previews use the JPEG the camera embedded when it is big enough, which is instant and looks like the camera's own preview; a full decode demosaics and colour corrects.
- **SVG through `resvg`**, rendered at any requested size (capped at 16384 px per edge), with system fonts loaded once.
- **PSD** shows the flattened image Photoshop stores beside the layers. Layers are phase 6.
- **AVIF, HEIC and JPEG XL through FFmpeg**, so no `libheif`, `libavif` or `libjxl` to build. FFmpeg before 7.1 shows a tiled HEIC (most iPhone photos) as one stream per tile; that is detected and refused with a message asking for a newer FFmpeg rather than showing one tile.
- **If the Rust decoder fails** (YCbCr TIFF, CMYK JPEG and other rare variants), FFmpeg gets a try before the error reaches the user.

**Big images without big memory.** The plan suggests libvips. Instead, previews of big files are made while decoding: JPEGs are decoded at 1/2, 1/4 or 1/8 size straight from the DCT data (`jpeg-decoder`), and PNGs are read row by row and averaged into the small result, so a 200 megapixel scan never exists in memory at full size just to make a thumbnail. Full decodes are capped at 4 GB. True tiled editing of huge images belongs to the phase 5 canvas, which needs tiles anyway.

### Probing

`probe.rs` fills one `MediaInfo`: kind, format, size, upright dimensions, duration, bit rate, video (codec, profile, bit depth, frame rate, variable frame rate, frame count, rotation, colour, HDR), audio and subtitle streams, image colour layout, chapters, every metadata tag grouped by where it came from, and whether there is a GPS location.

- Images are probed by Vellum's own decoders plus `kamadak-exif`; everything else by `ffprobe -print_format json`. Parsing is a pure function over the JSON (`fill_from_ffprobe`), tested on canned output as well as real files.
- **Variable frame rate** is flagged when the average and base rates disagree, or when the gaps between the first 300 frames vary (some phones write a constant rate in the header and vary the timing anyway). Millisecond rounding in Matroska is allowed for.
- **HDR**: PQ with mastering metadata is HDR10, HLG and Dolby Vision are recognised from the transfer and side data, and HEVC's HDR10 metadata is read from the first frame when the container does not carry it.
- **Rotation** is reported as clockwise quarter turns, and width and height are the displayed ones.
- Album art (`attached_pic`) does not turn an MP3 into a video.
- Results are cached (kind `probe`), so the info panel opens instantly the second time.

### Frame accurate seeking

`seek.rs` builds a `FrameIndex`, the presentation time of every frame, from packet headers (`ffprobe -show_entries packet`, no decoding, so it is quick even for long files), dropping packets an MP4 edit list discards. With it, frame *n* is an exact timestamp even in variable frame rate video, where frame number times frame duration drifts. To land on frame *n*, Vellum seeks to halfway between frames *n-1* and *n*, relative to the file's start time, and lets FFmpeg's accurate seek decode forward from the previous keyframe, so rounding either way cannot pick a neighbour. The index is cached.

Tests check every frame of a lossless clip whose frames are grey at 8 times their number, and the real timestamps of a clip that switches from 30 to 60 fps halfway.

Fast seeks (thumbnails, filmstrips) skip the exact decode and also pass `-skip_frame nokey`, so FFmpeg decodes keyframes only and returns the first keyframe after the seek point. For 4K HEVC that is about 1.5 times faster than a plain fast seek when the seek lands between keyframes, and about 100 ms slower when it lands exactly on one. Near the end of a file there may be no keyframe after the seek point and nothing comes back, so that case falls back to a plain fast seek.

### Previews

- **Thumbnails** (384 px on the long edge, never upscaled): images through the decoders above, videos a frame a tenth of the way in (further in if that frame is nearly black, which skips fades and title cards), audio its cover art if it has any. Saved as PNG when there is transparency, JPEG otherwise.
- **Filmstrips**: frames spread evenly across a video in one image, with their times in the cache entry's metadata. One FFmpeg per frame, four at a time.
- **Waveforms**: the whole file decoded to 16 bit PCM and folded into min and max per 512 samples per channel as it streams past, stored in a small binary file (`VWAV`). `waveform_overview` squeezes it to any number of columns for drawing. 512 samples is about 10 ms, fine enough for the phase 11 audio editor to zoom a long way before it needs the samples themselves.

**Benchmark** (`cargo run --release -p vellum-media --example bench_thumbnail`, a 20 second 3840x2160 HEVC clip with a keyframe every 2 seconds, FFmpeg 6.1 software decoding on 4 cores in a cloud container):

| | median |
|---|---|
| probe | about 120 ms |
| thumbnail | 230 to 350 ms |
| filmstrip, 8 frames | about 1.1 s (3.8 s before running frames in parallel and skipping non-keyframes) |

Hardware decoding was not used, to keep previews predictable on every machine; it is the obvious next step if real libraries feel slow.

### Background jobs and the service

Previews must be jobs (limits, cancel, crash safety, shutdown) but nobody wants 50 "Thumbnail for..." rows in the jobs panel after opening the home screen. So `JobSpec::background()` was added to the core: a background job is hidden from the jobs panel (the UI store ignores it), never notifies, and leaves the queue as soon as it finishes. It reports its own result, here as a `media:asset` event.

`MediaService::thumbnail(path)` (and `filmstrip`, `waveform`) never blocks. It answers at once with `ready` (the cached file), `pending` (a job is making it, an event follows) or `failed` (with the reason). A second request while a job runs does not start another. Failures are remembered per version of the file, so a broken file is not retried every time the home screen draws; changing the file gives it a fresh try. A job that crashed cannot leave a request stuck as pending, because pending entries are checked against the queue. The UI store merges replies and events so a late "pending" reply never hides a finished preview.

"Strip metadata" is a normal visible IO job, so it gets the jobs panel row and the "Open" notification for free.

The service follows settings live: the cache limit (`media.cacheLimitMb`, default 2 GB) and whether hardware encoders may be used (`media.hardwareAcceleration`). Both are new fields with defaults, so the settings version stays 1.

### The media cache

`cache.rs`: an SQLite index (`index.sqlite`, WAL, bundled SQLite so nothing is needed on the system) and the files it points at under `files/`, in the app cache folder.

- **Keyed by path, size and modified time.** Editing a file outside Vellum makes its previews stale; they are deleted and made again on next use. Paths are canonicalised so a symlink or relative path shares entries.
- **Least recently used goes first** once the total passes the limit, checked after every write. Reads only update their "last used" time once a minute to save writes.
- **Ids never repeat** (`AUTOINCREMENT`), so a regenerated preview always gets a new file name and the webview cannot show a stale copy it cached under the old one.
- **Disposable by design.** A damaged or newer index is thrown away and started again; if even that fails, an in-memory index keeps the session working. Nothing here can stop Vellum starting. "Clean" in settings removes everything.
- Every cache key has a recipe number, bumped when a preview recipe changes, so old previews are made again rather than shown wrong.

### Strip metadata

Writes `name (no metadata).ext` (or `name (no metadata 2).ext`, never overwriting) next to the original, which is never touched.

- **JPEG, PNG and WebP are rewritten block by block**, so the picture data is copied byte for byte with no quality loss. EXIF, XMP, IPTC, comments, text chunks and timestamps go. Colour profiles stay, because they change how the picture looks, not who took it. The orientation stays too, rewritten as a one-tag EXIF block, so a portrait photo does not come out sideways.
- **Video and audio** are stream copied by FFmpeg with every container and stream tag, chapters, handler names and encoder strings dropped. The display rotation is kept (tested).
- Other image formats are refused with a message saying which formats work. Re-encoding to strip them would lose quality without the user asking for that.

### Test media

No media files are committed. `testmedia.rs` makes about 30 small files on demand: FFmpeg's test sources for every image, video and audio format (including a variable frame rate clip, a lossless clip with numbered frames, HDR10 with mastering metadata, animated GIF, APNG and WebP), plus hand-written ones FFmpeg cannot produce: a JPEG with EXIF orientation and GPS, an MP4 with a rotation matrix, a linear DNG written with rawler's DNG writer, a flat PSD and an SVG. Tests make them once into `target/tmp/test-media`; `scripts/make-test-media.sh` writes them anywhere for poking at by hand. A file this FFmpeg cannot make is skipped with the reason; CI sets `VELLUM_REQUIRE_FFMPEG` everywhere and `VELLUM_REQUIRE_ALL_TEST_MEDIA` on Linux so a broken install cannot pass quietly.

**Not covered by generated files:** real camera raws from each vendor (rawler's own suite covers those), HEIC (FFmpeg cannot write it; the tile check is unit tested), and real hardware encoders (the CI runners have no GPUs; the argument building for each API is unit tested).

- Save for web: the engine's encoder notes (`WebPreview.changes`, for example the quality an export to a size settled on) are shown as the engine wrote them. The shipped e2e backend draws a plain picture, so the pixels of the two panes are checked in the real app and in the rust tests, not in Playwright.

- **The real app was run again for step 6g** (a debug build on Xvfb with openbox and the engine on lavapipe, `VELLUM_GPU=software`): a layered PSD, an adjustment, text, a shape, a layer style, an artboard, the filter gallery and liquify, save for web with a size target (the saved file matched the preview byte for byte), save as PSD read by ImageMagick, and the saved PSD reopened. It found the short window toolbox overflow and the PSD file mode, both fixed.
- **The phase 6 review drove the debug build through WebDriver** (`tauri-driver` with WebKitGTK's `WebKitWebDriver`, on Xvfb with openbox and lavapipe), clicking the real menus and tools and reading `get_document` and `document_history` for the results, with GTK file dialogs answered by `xdotool`: a smart object with a Gaussian blur smart filter, hidden and shown again; edit contents with clone stamp, healing brush and dodge strokes, then a crash, restore and Ctrl+S into the parent; a drop shadow copied, pasted, cleared and undone from the Layer menu; an artboard exported; layers exported; a PSB and a 16 bit PSD saved, read by ImageMagick, reopened, and shown in the Info panel. It found the brush seed overflow, the lost contents link after a restore, trimmed layer exports past the canvas, artboards lost in PSD files and the garbled 16 bit PSD preview, all fixed.

### Alternatives considered

- *`ffmpeg-next` (linked FFmpeg).* See above: build pain on three OSes, crashes in process, unsafe FFI. Still the likely choice for the phase 8 playback decoder if a long running FFmpeg process is not fast enough.
- *libvips for big images.* Fast and memory efficient, but a large native dependency for each OS. Scaled decoding covers previews; editing huge images needs the phase 5 tile engine either way.
- *libraw.* The reference for camera raw, but native and GPL/CDDL licensed. rawler is pure Rust, permissively licensed and supports most current cameras.
- *libheif and libavif.* Better HEIC support than FFmpeg 6.1 (tiled images), but two more native libraries. A newer FFmpeg handles tiles, and phase 18 ships one.
- *One FFmpeg pass for filmstrips* (`select` across the whole file). One process instead of eight, but it has to read the whole file; for a two hour video that is far slower than eight seeks.
- *Hiding thumbnails outside the job queue.* Simpler, but they would escape the CPU limit, cancel on exit and panic handling. A flag on the job was a few lines.

## 23. Quick tools

Crate: `crates/vellum-export`. Phase 3.

The four quick tools that work today: Export to X MB (`size/`), Video to GIF and the other loop formats (`anim/`), GIF tools (`anim/frames.rs`, `anim/lossy.rs`) and the converter (`convert.rs`). Each is a plain function over files that reports through a `Control`, like the media core, so tests and the phase 16 CLI call them directly. `service.rs` (`QuickTools`) runs them for the app.

```
 quick tool document (core, quick_tool.rs): title, inputs, options as json
      │ run_quick_tool
      ▼
 QuickTools::run ── one job per file, owned by the document, about that file
      │                (a slideshow is one job for all the pictures)
      ├── size::fit ──── video.rs (two pass) / image.rs (search) / gif.rs (ladder) / audio.rs
      ├── anim::render ── one ffmpeg filter graph, then lossy.rs for gifs
      ├── frames.rs ───── frame editor and splitter, written by vellum itself
      ├── convert ─────── remux, encode, frames, stills, icons, slideshows
      └── parts ───────── join many files into one, cut one into parts
 job result = ToolResult { path, bytes, changes, notes, ... }
```

### Sessions are documents

A quick tool session is a `QuickToolDocument` in core (`quick_tool.rs`): its title, its files and its options as JSON. Core does not know what each tool's options mean; the export crate reads them into typed structs with `#[serde(default)]`, so a session saved by an older Vellum still opens. Every change is a command (`tool.set_options`, `tool.add_inputs`, `tool.remove_inputs`, `tool.rename_files`), so options undo, autosave and come back after a crash like any edit, as section 5 of the plan asks. Slider drags merge into one step when they touch the same option.

`tool.set_options` merges objects key by key but stores `null` as a value. A JSON merge patch (what settings use) would delete the key instead, and for tool options null means something: "keep the source width", "use the size from settings". Deleting it would quietly bring the default back.

The view keeps its own copy of a change only until Rust's state catches up, so sliders never lag (`ui/src/workspaces/tools/session.ts`).

Jobs gained two optional fields: `owner` (the document that started the job) and `subject` (the file it works on). The view lists its own runs by owner and shows progress next to each file by subject, all from the job queue, so a reloaded window loses nothing.

Defaults for every tool's options are written by a Rust test to `ui/src/bindings/toolDefaults.json`, like `fileKinds.json`, so the UI fills gaps from the real defaults instead of a copy.

### Export to X MB

`size/budget.rs` is pure maths and has the most tests: target bytes after the margin, a share kept for the container, the audio bitrate (stepping down and to mono on long clips), and the picture. The picture plan walks a list of candidate sizes and frame rates from best to worst and takes the first with enough bits per pixel per frame (0.045 for H.264, scaled for newer codecs). Best quality drops 60 fps to 30 first, then shrinks to 360p, then slows to 24, 20 and 15 fps, then shrinks further. Below 360p or 15 fps it still fits but says it will look soft. The plan's changes are plain sentences the UI shows before and after.

Video uses two pass encoding with a software encoder, because hardware encoders cannot land on a size reliably. `vellum-media`'s encoder gained `Passes::Two` and `Passes::Second`: if the result is over, only the second pass runs again at a corrected bitrate, reusing the first pass's statistics. Statistics files are named relative to their folder, which becomes FFmpeg's working folder, because x265 takes the name inside a colon separated list that a Windows drive letter would break. SVT-AV1 and OpenH264 have no two pass mode from the command line and use one pass plus the correction loop.

Images search quality by bisection (JPEG in process, WebP and AVIF through FFmpeg), and scale down by about the square root of how far over the lowest quality was, then search again. PNGs are optimised losslessly first (oxipng), then reduced to a 256 colour palette, then scaled. MP3 below 32 kbps only exists at lower sample rates, which LAME will not pick by itself, so those are set explicitly.

GIFs have no bitrate. `size/gif.rs` builds a ladder of ever smaller settings (lossy, fewer colours, narrower, fewer frames) and binary searches it with real renders, at most six for eighteen steps. The same search is the "fit to X MB" box in Video to GIF and GIF tools. After a GIF, the same clip is encoded as an MP4, and if that is clearly smaller the result says so.

A file that already fits and has no trim or other change is left alone and reported as such.

**Tests** encode deliberately noisy files at several targets and strategies, with every codec, and check every result on disk is under its limit and opens as the right kind of file.

### Video to GIF

`anim::render` builds one FFmpeg filter graph: input seek, speed (`setpts`), `fps`, crop, Lanczos scale, caption, reverse or boomerang (`reverse`, dropping the frame at the turn), then for GIFs `palettegen` with `stats_mode=diff` and `paletteuse` with `diff_mode=rectangle`, which only redraws what moved. WebP, APNG, AVIF and MP4 use their own encoders on the same graph. Reverse keeps every frame in memory, so long clips are refused with the length that would fit.

**Captions** are drawn by resvg into a transparent picture FFmpeg lays over the frames, not by FFmpeg's `drawtext`, which needs a build with freetype that an LGPL build may lack. The font, Inter Black, is bundled (`assets/`, OFL licence), so captions look the same everywhere. Classic captions are white capitals with a black outline; the bar style pads the picture with white bars.

**Lossy GIFs** (`lossy.rs`): pixels within a colour distance of what the viewer already sees are left transparent, so long runs of one index compress far better. It compares against the displayed frame, not the source's previous frame, so error cannot build up. Frames with nothing new fold into the previous frame's delay. At level 0 it only skips identical pixels, which is lossless and is what the frame editor uses.

The live **size estimate** renders a sample of up to 1.5 seconds from the middle of the selection with the real settings and scales it. In the real app it landed within a few percent.

### GIF tools

The frame editor and splitter decode with vellum-media and write GIFs with the `gif` crate rather than FFmpeg, so every delay is exactly what the user typed. Frames from a GIF almost always share 255 colours or fewer, which then go in exactly; otherwise a palette is learned from samples of every frame (NeuQuant). See-through GIFs keep their transparency. The editor's frame list is an option of the session, so deleting, duplicating, moving and retiming frames all undo. Thumbnails come from one cached sheet image.

### Converter

`targets_for(kind)` lists what each kind of file can become; the UI offers what every file in the batch has in common. When nothing changes but the container and the streams suit the new one, they are copied (`can_remux`, mirrored in TypeScript for the "instant" hint), which is how MKV to MP4 takes a second. Pictures go through the media decoders, so camera raw, HEIC, PSD and SVG at any size all convert. Icons hold every size asked for, padded square. Pictures converted to a video become one slideshow job.

The converter has four actions (`ConvertAction`): convert, join, cut into parts and rename.

**Join** (`parts::merge`) is one job for the whole list. When every file has the same codecs, picture size, pixel format and sound layout and they suit the container, FFmpeg's concat reader glues them together without decoding (`can_join_by_copy`), so joining clips from one camera is instant. Otherwise one filter graph fits every clip into the first clip's shape (scaled, letterboxed, same frame rate), adds a silent track for clips that have none, and concatenates. Picking a sound format joins only the sound, which also works for videos.

**Cut into parts** (`parts::split`) uses FFmpeg's segment writer. By default the streams are copied, which is instant, and each cut lands on the next keyframe. "Exact cuts" re-encodes with a forced keyframe at every cut. AAC starts its sound a few milliseconds early, which pushed each cut just past its keyframe and merged the first two parts; half a frame of `segment_time_delta`, as the FFmpeg docs suggest for forced keyframes, fixes it.

**Batch rename** (`vellum-core/src/batch_rename.rs`) is not a job. Rust turns a pattern (`{name}`, `{n}`, `{date}`, `{folder}`, `{ext}`, find and replace, letter case) into a preview, flagging names that are taken or used twice in the batch, compared ignoring case for Windows and macOS. Running it executes `tool.rename_files`, a document command, so Ctrl+Z puts the old names back. The command only renames files in the session's list and only within their folder, so it cannot be used to move other files. Every file goes to a temporary name first, so files can swap names and case only renames work on every file system; if any step fails, all names are put back. Recovery restores documents from their saved state rather than replaying commands, so restoring a session never renames anything again.

### Results, previews and the clipboard

Results never overwrite anything (`naming.rs`): `clip (10 MB).mp4`, then `clip (10 MB 2).mp4`. Names are reserved in process until the job ends, so two jobs of a batch writing into one folder cannot pick the same name. Settings can send every result to one folder.

`preview_file` and `copy_files` only accept files a quick tool was given or a job made, like `open_result`. "Copy as file" uses `clipboard-rs`, which puts files on the clipboard the way a file manager does (CF_HDROP on Windows, file URLs on macOS and X11), so they paste into chat apps. On Linux the URLs are percent encoded by Vellum, since the crate does not. Checked under X11: the clipboard offers `text/uri-list` and GNOME's copied files format. Wayland without XWayland is not supported by the crate.

### Platform presets

`ExportSettings` holds the starting size (10 MB, as the plan asks), MB or MiB, the margin (3 percent), an output folder and the presets. The presets were checked in November 2026: Discord free 20 MiB (raised from 10 MB in August 2026, per Discord's own FAQ), Nitro Basic 50 MiB, Nitro 1000 MB (the FAQ says "up to 1 GB"), email 18 MB (Gmail allows 25 MB but encoding grows attachments by a third), WhatsApp 16 MB, Telegram 2000 MB, X 512 MB for video. Where a source was vague the smaller reading won. They are new fields with defaults, so the settings version stays 1.

### Alternatives considered

- *gifski for GIFs, as the plan says.* It makes slightly nicer GIFs, but it is AGPL, which would force all of Vellum to be open source. FFmpeg's palette filters are LGPL and close in quality.
- *libimagequant (pngquant) for palettes.* GPL. quantette (k-means in Oklab, MIT) and color_quant for pictures with transparency instead.
- *gifsicle's lossy LZW.* GPL too, and a separate program. The transparency approach above is Vellum's own.
- *FFmpeg `drawtext` for captions.* Needs freetype and fontconfig in the FFmpeg build and draws differently on each OS.
- *Options in the UI only.* Simpler, but then they would not undo, autosave or recover, and a macro could not replay them.
- *An exact size estimate for GIFs.* Only a full render knows; the sample is fast and close enough to steer by.
- *Batch rename as a job that writes renamed copies.* Safer in one way, but nobody wants copies when they ask for a rename. A command gives real undo instead.
- *Exact cuts by default.* Re-encoding is slow and loses a little quality; most people splitting a long recording for upload care more about speed than about each part being exactly 60 seconds.

## 24. Render engine

Crate: `crates/vellum-gpu`. Phase 4.

The image editor, the video timeline, the colour page and motion graphics all render through this crate. A workspace describes what it wants as a graph of nodes; the engine renders any rectangle of any node at any zoom level, on the graphics card or on the processor, and caches results by content so that unchanged work is never repeated.

```
 workspace (image layers, timeline clips, grade nodes)
      │ builds a Graph: plain data, cheap to rebuild
      ▼
 Engine::render_image / render_rgba8 ── one request: node, rectangle, mip level, precision, working space
      │ Planner: bounds per node, region per input, content key per node and region
      │ walk: cache hit, or run the node's gpu kernel or its cpu twin
      ├── GpuWalk ── GpuExec: compute dispatches into one command buffer (gpu.rs, shaders/prelude.wgsl)
      └── CpuWalk ── rayon over rows (nodes/*.rs)
      ▼
 Lru caches, one per device, with byte budgets (cache.rs)

 window: Viewport (view.rs) picks tiles for the camera, sends only changed ones
      └── ViewHub (hub.rs) ── apps/desktop/src/render.rs ── ipc ── GpuViewport (webgl2)
```

### Getting pixels into the window

The plan asked for the best way to show wgpu frames in a Tauri window. Vellum streams display tiles to the webview and draws them there with WebGL2. Rust never draws to the window directly.

- **Rust renders 256 pixel tiles** at the mip level the zoom needs (`level_for_zoom`: the smallest picture that still has a pixel per screen pixel), plus a one pixel gutter so the window can filter across tile edges without seams. Each tile ends as premultiplied rgba8 in the display's encoding, dithered by half a step so gradients do not band.
- **The window keeps tiles as WebGL textures** (`ui/src/lib/viewport/`) and draws them with its own camera on every animation frame: a checkerboard backdrop, the tiles from coarsest to finest, and a pixel grid from 800 percent. Pan, zoom and rotate change only the camera, so they run at the display's refresh rate whatever the picture costs to render. Measured in Chromium: 56 to 57 frames a second (the headless frame loop's ceiling) while panning, zooming and turning every frame, at about 0.1 ms of processor time per draw (`ui/e2e/viewport.spec.ts`).
- **Rust only sends what changed.** The viewport remembers the cache key of every tile the window holds and sends a tile again only when its key changes. An overview level that fits the whole document in a few tiles is always kept current, so zooming out never shows a blank screen. When the graph changes, tiles the window holds for other zoom levels are checked and dropped if stale. The window reports tiles it evicted from its own budget (256 MB of textures) so Rust sends them again when needed.
- **One request at a time.** The window asks for missing tiles with `view_frame` whenever the view changed or tiles are pending; the next request waits for the last reply, which is natural back pressure. Each request renders for at most 12 ms (always at least one batch) and returns a binary frame (`view::pack`, read by `lib/viewport/frame.ts`), so a busy render shows up as tiles arriving a little later, never as a stuck view.

Why this and not the alternatives:

- *A native surface under a transparent webview* is the fastest path, with no copies at all. But the picture and everything drawn over it (selection outlines, transform handles, guides and rulers from phase 5) would composite on two separate schedules, so overlays lag the picture by a frame while panning and the hole drifts while docks resize. WebKitGTK on Linux does not reliably show a native surface through a transparent webview, and input reaches the webview anyway. Overlays drawn in the same page with the same camera maths can never drift.
- *A shared texture* would be ideal, but none of the three webviews Tauri uses can import a native gpu texture through any api Tauri exposes.
- *Streaming whole frames* costs the full screen in bandwidth on every pan (8 MB a frame at 1080p) and makes every camera move wait for a round trip.
- *WebGPU in the webview* is not in every webview Tauri runs on, would still be a separate device from Rust's (so nothing could be shared), and drawing textured quads needs nothing newer than WebGL2.

Video playback (phase 8) needs every frame at full rate, where tile streaming does not fit: 60 frames a second of 1080p is about 500 MB a second through ipc. The `Viewport` keeps the engine side independent of how pixels reach the screen, so phase 8 can add a native surface presenter for the playback viewer, where nothing is drawn over the picture during playback, and keep tiles for scrubbing and for every workspace with overlays.

### The graph

File: `graph.rs`.

- A `Graph` is a list of `Node`s. Each node has a kind (a `NodeKind` implementation shared by every node of that kind), parameter values, input links, an optional attachment (the pixels of a source, or a colour transform too big for parameters, like an icc lut) and a bypass flag.
- **Typed parameters** (`params.rs`): every kind declares a static list of `ParamSpec`s (float with range, unit and step, int, bool, choice, colour, point, matrix, gradient), each marked animatable or not. The ui can build controls from the list alone (`NodeInfo` is exported to TypeScript), values are sanitised against their spec (clamped, unknown choices replaced by the default), and keyframes stay outside the graph: phase 8 and 12 evaluate curves at a time and build the graph with plain values, so the engine never needs to know about time.
- **Bounds and regions.** Every kind reports where it can produce pixels given its inputs' bounds (a layer: its rectangle; a solid colour: everywhere; a blur: its input grown by the blur) and which part of each input it needs for an output region (`input_region`). Every request is clipped to the node's bounds, so empty areas cost nothing and an empty layer under a tile is never touched. A node can also return one of its inputs untouched (`Out::Input`), which is how an empty layer, a zero strength effect or a bypassed node avoid copying.
- **Content keys.** A node's cache key for a region hashes its kind, its effective parameter values, the region, the level, the precision, the working space and its inputs' keys for the regions it reads. Sources add what identifies their pixels: a `TiledImage` hashes the revisions of the tiles under the region. So keys change exactly when the pixels would: painting one tile only invalidates renders that touch that tile, changing a parameter only misses for that node and everything downstream, and rebuilding an identical graph hits the cache. There is no explicit invalidation to get wrong.
- **Caches.** Results of every node are kept in a least recently used cache per device (`cache.rs`) with a byte budget from settings (1 GB each by default). Empty results are cached too, so blank areas are not recomputed. A request bigger than 268 megapixels for one node is refused (`TooLarge`); bigger outputs go through `render_tiled`.

### Two backends, one result

Every node has a wgsl kernel and a cpu twin of the same maths, in the same file. The engine picks the gpu when there is one and falls back to the cpu per request when there is not, when the device is lost, when the gpu runs out of memory or when a region is bigger than the gpu's largest texture.

- **Every kernel is a compute shader with the same bindings** (output storage texture, a uniform block with rectangles, level, working space encoding and 32 vec4s of parameters, four inputs, a float buffer, a 3d lut). The prelude (`shaders/prelude.wgsl`) declares them and supplies edge aware loads, transfer functions, colour transforms, premultiply helpers and every blend mode; a kernel only writes `fn kernel(p: vec2<i32>) -> vec4<f32>`. One bind group layout per output format, pipelines built on first use and cached per kernel and format. Compute rather than render pipelines because blend modes need the backdrop, which fixed function blending cannot provide, and storage textures in all three formats are core WebGPU.
- **Precision.** Intermediate results are rgba8 (quick previews and proxies), rgba16 float (the default) or rgba32 float (16 and 32 bit documents, grading), chosen per request. The cpu always computes in f32. 16 bit sources are widened to f32 on upload because core WebGPU has no 16 bit normalised format.
- The tests render every node and every blend mode on both backends and compare them (`tests/engine.rs`, `tests/golden.rs`), in linear and srgb working spaces and at two mip levels. Nearest neighbour sampling is allowed a few pixels of difference where a sample lands exactly on a pixel edge; everything else must agree to 2/1000.

### Colour

File: `color.rs`.

- **Working space.** A `WorkingSpace` is a set of primaries plus how values are stored. Linear storage is physically correct and is what video, grading, compositing and 32 bit documents use. Photoshop blends 8 and 16 bit documents on gamma encoded values, so to match its results the image editor will pick srgb storage for those (phase 5). Every node works in whatever the working space is; effects that need linear light convert with `to_linear` in wgsl.
- **Transforms are short step lists**: decode, 3x3 matrix, encode, 3d lut, clamp. The same list runs in Rust and in wgsl (`color_steps` in the prelude reads it from the parameter block), which is what keeps the two backends identical. Matrices come from the primaries' chromaticities with Bradford adaptation when white points differ; tests check them against the published sRGB to XYZ, sRGB to ACEScg and P3 to sRGB matrices.
- **Spaces:** sRGB, Rec.709, Rec.2020 (also with PQ and HLG), Display P3, Adobe RGB, ACEScg, ACEScct and ACES2065-1. PQ and HLG are scaled so hdr reference white (203 nits, ITU-R BT.2408) is linear 1.0, the same as sdr white.
- **ICC profiles** go through moxcms (pure Rust) and become a 33 point 3d lut, with linear Rec.2020 as the hand off so wide gamut colours survive. Image sources use the profile embedded in the file: vellum-media now reads it from PNG, JPEG, WebP and TIFF. The display uses a profile file chosen in Settings, Graphics and display; with none, colours show as srgb. Display transforms take part in tile keys, so changing the profile redraws everything.
- **Premultiplied alpha** everywhere inside the graph. Sources declare straight, premultiplied or opaque pixels and the ingest kernel converts; colour maths unpremultiplies first and premultiplies after; display tiles are premultiplied and blended with `ONE, ONE_MINUS_SRC_ALPHA`.

### Blend modes

Files: `blend.rs` (the cpu reference), `shaders/prelude.wgsl`, `nodes/blend.rs`.

All 27 of Photoshop's modes, Normal to Luminosity, plus opacity, fill and a mask input, composited with the W3C source over formula that Photoshop's layer model follows. Where Adobe's published formulas and Photoshop differ, Vellum follows Photoshop: Soft Light lightens with a square root, Hard Mix thresholds the sum of the two colours, Darker and Lighter Color compare the sum of the channels, Dissolve picks pixels with a hash of their level 0 position (so the pattern does not swim while zooming). Hue, Saturation, Color and Luminosity use Adobe's SetLum, SetSat and ClipColor with 0.3, 0.59 and 0.11 weights. In gamma encoded working spaces results are clamped to [0, 1] like an 8 bit document; in linear spaces values above one are kept so highlights survive.

Tested three ways: hand worked values for every separable mode, golden images (`tests/golden/blend/`, one 16 bit png per mode plus `all.png`, a contact sheet to look at), and the gpu against the cpu in both kinds of working space. `VELLUM_UPDATE_GOLDEN=1` rewrites the references after a deliberate change.

### Big images

File: `tiles.rs`.

- `TiledImage` stores pixels in 256 pixel tiles in the source's own format (8, 16 or 32 bit), each with a revision. Mip levels are built on first use from the level below, alpha weighted so transparent pixels do not darken edges, in parallel, and rebuilt when a tile under them changes. Opening an 8000x6000 photo takes about 20 ms to tile and under half a second to the first fitted screen on four cores.
- `ProceduralSource` computes any size from coordinates without memory, for tests and benchmarks.
- `render_tiled` renders an output of any size one tile at a time into a sink, so a 30000x30000 export stays within the cache budgets (tested, along with seams between tiles matching a single render).
- A region wider than the gpu's largest texture (8192 or 16384 on most cards) falls back to the cpu for that request.

### Threading

- The `Engine` is `Send + Sync`; one lock serialises graph walks. wgpu's device and queue are thread safe, so work that does not walk a graph (uploads) needs no lock.
- The desktop app opens the engine on its own thread at start-up, so opening the gpu (100 ms to a second) never delays the window. Ipc calls that render run on blocking threads; the webview never waits for them.
- **How phase 8 should feed video.** Decode threads should write frames straight into a small ring of gpu textures with `queue.write_texture` on their own threads, and expose the ring through an `ImageSource` whose key is the frame number, so the playback scheduler only takes the engine lock to composite. The audio clock picks which frame to show. Scrubbing can use the tile viewport at proxy resolution; playback wants the native presenter described above.
- Error scopes are pushed and popped on the rendering thread around each walk; that is safe because walks are serialised.

### When the gpu goes away

- The engine asks for a high performance adapter. Software rasterisers (WARP, lavapipe) are refused in the app because Vellum's own cpu path is more predictable; `VELLUM_GPU=software` allows them. With no usable adapter Vellum renders on the cpu and Settings says why in plain words.
- wgpu's lost device callback sets a flag. The next render drops the context and the gpu cache, reopens the device straight away and, if that fails, retries with a backoff from 1 to 30 seconds while rendering on the cpu. Uncaptured errors are logged instead of panicking.
- Each gpu walk runs inside validation and out of memory error scopes. Running out of memory clears the gpu cache and tries once more, then uses the cpu; a validation error (a bug) uses the cpu and logs it. A test destroys the device in the middle of a session and checks the next render comes out right and on the gpu again.
- "Draw with the graphics card" in Settings turns the gpu off and on live.

### Adding an effect

One file in `crates/vellum-gpu/src/nodes/` and one line in `register_builtins` in `nodes/mod.rs`:

1. a `static NodeInfo` with the id (`effect.name`), title, description, inputs and `ParamSpec`s;
2. a `Kernel` whose wgsl body defines `kernel(p)`, reading inputs with `load0` (transparent outside) or `load0_clamped`, and parameters with `param(i)`;
3. a `NodeKind` impl: `cpu` with the same maths over a `CpuImage`, `gpu` packing the parameters and calling `gx.dispatch`, and `bounds` and `input_region` if the effect reaches beyond the pixel it writes;
4. a scene in `every_node_agrees_between_cpu_and_gpu` in `tests/engine.rs`.

`levels.rs` is the simplest to copy. `gaussian_blur.rs` shows a spatial effect with two passes and edge modes, and `sharpen.rs` shows one node chaining another's passes. Gaussian blur, levels, hue and saturation, and sharpen (unsharp mask) are the four examples the plan asked for; solid, gradient (linear, radial, angle, reflected, diamond), blend, mask, transform (nearest, bilinear, bicubic, perspective, supersampled when shrinking), colour convert, lut and output complete the set.

### Benchmarks

`cargo run --release -p vellum-gpu --example bench_render`, in the same 4 core cloud container as phase 2. **It has no graphics card**: the gpu rows ran on Mesa's lavapipe, a software Vulkan driver on the same four cores, so they show the overhead of the gpu path, not the speed of a real card. The numbers worth comparing on real hardware are the cpu rows and the shape of the pan.

A 3840x2160 frame through ten nodes (picture, levels, hue and saturation, blur, sharpen, transform, gradient, soft light blend, into ACEScct and out to sRGB), rgba16 float, ending as rgba8 in memory. Cold re-uploads the picture and caches nothing; warm moves a slider on the first effect each frame, so every effect reruns:

| backend | cold | warm, median | warm, best |
|---|---|---|---|
| gpu (lavapipe, software) | 1575 ms | 1195 ms | 1083 ms |
| cpu (4 threads) | 1027 ms | 1071 ms | 1031 ms |

Panning a 1920x1080 view across a 20000x20000 picture (a procedural source through levels), 40 screen pixels a frame for 240 frames, each frame asking for whatever is missing with no time limit. The window itself keeps drawing at the display rate throughout; these are the times for tiles to arrive:

| run | first screen | per frame, mean | per frame, p95 | new tiles per frame | still frame |
|---|---|---|---|---|---|
| gpu (lavapipe), 100% | 295 ms (79 tiles) | 8.1 ms | 40.1 ms | 2.0 | 0.06 ms |
| gpu (lavapipe), 25% | 193 ms (51 tiles) | 3.2 ms | 29.9 ms | 0.8 | 0.01 ms |
| cpu, 100% | 242 ms (79 tiles) | 6.7 ms | 33.8 ms | 2.0 | 0.06 ms |
| cpu, 25% | 148 ms (51 tiles) | 2.4 ms | 22.9 ms | 0.8 | 0.01 ms |

The p95 frames are the ones that cross a tile row and a tile column at once; in the app the 12 ms budget spreads those over a few requests. A still frame (nothing missing) costs under 0.1 ms, so checking what the window has is not worth caching.

Opening an 8000x6000 photo: 18 ms (cpu) to 38 ms (gpu) to copy into tiles and 461 to 465 ms to the first fitted screen, which builds every mip level.

The display side, measured in Chromium against the e2e backend: 56 to 57 frames a second while panning, zooming and turning on every frame, 0.1 ms of processor time per draw.

**Still to measure:** the gpu rows on a real graphics card. Run the same command on a machine with one; the 4K frame should drop to a few milliseconds.

### Testing

- `cargo test -p vellum-gpu`: unit tests for rectangles, colour maths (published matrices, transfer round trips, known values for sRGB, ACEScct, PQ and HLG, icc against the analytic transform), blend formulas, parameters, caches, tiles and the viewport; integration tests for every node on both backends, caching and invalidation, bypass, device loss, the texture size fallback, 30000x30000 tiled renders, cancelling, display tiles, icc sources and cycles; golden images for every blend mode; the viewport's tile choice and the hub.
- gpu tests run wherever wgpu finds an adapter, software ones included. CI installs lavapipe on Linux and sets `VELLUM_REQUIRE_GPU` there so a missing driver fails instead of skipping; Windows has WARP and macOS has Metal.
- Vitest covers the camera maths (checked against the Rust cases), the frame format and the tile cache. Playwright (`e2e/viewport.spec.ts`) runs the real WebGL viewport against a fake backend that sends the same binary frames, and checks the frame rate.
- The real app was run on Linux under Xvfb with lavapipe: a 4000x3000 PNG opened through File, Open, rendered on Vulkan, crossed ipc as binary frames and was drawn by WebKitGTK's WebGL2, then zoomed and turned with the mouse wheel.

### Alternatives considered

- *A software rasteriser as the only fallback* instead of a cpu twin per node. Less code, but lavapipe is not installed by default on Linux, and macOS has no software Metal, so machines without a usable gpu would have nothing.
- *lcms2 for icc.* The reference implementation, but a C library to build on every OS. moxcms is pure Rust and already used by the `image` crate.
- *Caching only sources.* Simpler, but a slider on the top layer would then recomposite every layer below it. Caching every node with a byte budget keeps everything under the slider.
- *Invalidating with dirty flags.* Every edit would have to know what it affects downstream, at every zoom level. Content keys make stale results impossible to hit.
- *Render pipelines with fixed function blending.* Fewer passes for Normal, but most blend modes need to read the backdrop, which only a compute pass (or a framebuffer fetch that WebGPU does not have) can do.

- *Previewing a layer style by writing it and undoing on cancel*, or drawing it in the window. Steps merge only for the same settings, so OK would be several steps, and the window cannot draw blurs, bevels and gradients as the engine does. `StylePreview` lets the engine draw the dialog's style in place of the stored one.
- *Save for web as two JSON pictures.* Pixels as number arrays are many times the size of the bytes. One binary blob that the window slices (`parseWebFrame`) keeps a 4 megapixel preview to about 32 MB of memory with no parsing cost.
- *Saving for web with the ordinary export command.* `ExportOptions` has no scale and the preview must equal the file, so `image_save_web` runs the same code as the preview.

### Known limits

- The gpu path has only been measured on software Vulkan here; see the benchmarks.
- The display profile is a file the user picks. Reading the monitor's profile from the OS needs platform code (ColorSync, `GetICMProfile`, colord) and is left for later.
- In Photoshop, Fill acts differently from Opacity for eight modes (Color Burn, Linear Burn, Color Dodge, Linear Dodge, Vivid Light, Linear Light, Hard Mix, Difference). Here fill multiplies with opacity for every mode, which matches Photoshop everywhere except those eight at less than full fill. Phase 5 should check those against Photoshop's own output.
- vellum-media still decodes pictures to 8 bit rgba, so 16 bit and float files show at 8 bits for now. The engine already takes 16 bit and float sources; phase 5's layers will use them.
- Until phase 5 the image workspace only views pictures. A view stays open in Rust while its document is open, so coming back to a tab is instant.

## 25. Image editor core

Crate: `crates/vellum-image`, window: `ui/src/workspaces/image/`. Phase 5: documents, layers, compositing, selections, painting, undo and the native file (first half), then transforms, crop, canvas and image size, layered PSD import, export, and rulers, guides, smart guides, the grid and the navigator (second half).

```
 ImageService (service.rs) ── opener, saver, live strokes and previews, viewport updates
      │
 ImageDocument (document.rs) ── layers bottom to top, masks, the selection, saved selections
      │  every change is a Cmd<Edit> (commands.rs), undone by keeping the state before and after
      ├── raster.rs ─── sparse 256 pixel tiles, copy on write, revisions, mip levels
      ├── selection.rs ─ coverage, combine, distance field, wand, colour range, quick, magnetic
      ├── paint.rs ──── brush engine, bucket, gradients, eyedropper
      ├── compose.rs ── the document as a vellum-gpu graph, plus what a tool previews
      ├── flatten.rs ── renders layers back to pixels on the cpu (merging, sampling, thumbnails)
      ├── transform.rs  free transform, warp, transform selection: one TransformNode, previewed and committed
      ├── canvas.rs ─── flips, quarter turns, canvas size, image size, crop, guides
      ├── psd.rs ────── layered psd and psb reader
      ├── export.rs ─── png, jpeg, webp, avif, export to a size, embedded profiles
      └── format.rs ─── manifest json, raster files, autosave state files, .vellum zip
```

### Rasters

Every layer, layer mask, the selection and saved selections are a `Raster`: a map of 256 pixel tiles in document coordinates. Tiles never written do not exist and read as the raster's fill value (transparent for colour, the mask's default for masks, nothing for selections), so an empty layer costs nothing, a select all on a 30000 pixel canvas is a handful of tiles sharing one buffer, and a layer can reach past the canvas without losing pixels.

- **Copy on write.** Tile data sits behind an `Arc` and `Arc::make_mut` copies a tile only when it is written while a snapshot still holds it. Cloning a whole raster is a few pointer copies. Everything below leans on this.
- **Revisions.** Each write gives the tile a new revision from one global counter, and a revision is never reused for other pixels. A raster's render key hashes the revisions of the tiles under a region, the same idea as phase 4's `TiledImage`. Undo puts old tiles back with their old revisions, which is safe because those revisions still mean those pixels, so an undo hits the engine's caches and redraws instantly.
- **Depth.** Colour is straight alpha at 8, 16 or 32 bits per channel, the document's depth. Masks use the document's depth too. Selections are 8 bit, as in Photoshop's 8 bit mode.
- **Mips** are built per tile on demand from the level below (alpha weighted for colour) and cached by the revisions they were built from, shared between snapshots of the same raster.
- **Pixels live in document coordinates.** Moving a layer moves its pixels (`OffsetLayers`): whole-tile moves just rename tiles, other moves rewrite the layer once when the drag ends. While dragging, the graph shows the layer shifted instead. Permanent offsets were the alternative; they would have to be remembered by every tool, selection and mask forever, for a saving of one copy per move.

### Documents and compositing

`ImageDocument` holds the canvas size, depth, colour profile, layers (bottom to top, the order they composite), the active layer and whether tools change its pixels or its mask, the selection and the previous one (for reselect), saved selections and quick mask. Layers have a name, visibility, opacity, fill, blend mode, locks (transparent pixels, pixels, position, all), a colour label, a clipping flag, an optional mask (enabled, linked) and either pixels or children. Groups pass through by default, as in Photoshop.

`compose::build` turns that into a phase 4 graph:

- a layer is its pixels, masked by its mask (`MaskNode`, with the mask's fill as the value outside it), blended down with mode, opacity and fill (`BlendNode`);
- a clipping group is a base and the clipped layers right above it. Each clipped layer blends onto the base limited by the base's alpha (the blend node's mask input, alpha channel), and the whole group then blends down with the base's mode and opacity. The base's fill only fades the base's own pixels, so a base at fill 0 still clips. A hidden or empty base hides its clipped layers;
- a group with any mode other than pass through composites its children on their own first. A pass through group blends its children straight onto the backdrop; its opacity and mask then fade between the backdrop and that result. This is exact over opaque backdrops and an approximation over see through ones;
- quick mask adds a red overlay at half opacity over unselected areas.

**Blending happens on the document's own values.** Sources pass their values through untouched and one `LutNode` at the end converts from the document's profile to the working space, only when the profile is not plain sRGB. That is what Photoshop does (blend modes behave the same in an Adobe RGB document as in an sRGB one) and it means a render without that last node (`build_raw`) gives back exact document values, which merging and "sample all layers" use. 8 and 16 bit documents render in the sRGB working space with clamping, 32 bit documents in linear light without it, again like Photoshop; 16 and 32 bit documents render at f32 precision.

### Commands and undo

Every change is a `Cmd<E>` over an `Edit` (about thirty: layers, masks, selections, painting, quick mask, saved selections). An edit's parameters are the user's intent, so macros replay them on other files; `run` does the work. The wrapper keeps the document as it was before and after the first run. Because rasters share tiles, both copies cost a few pointer copies, and undo and redo are exact for every command without each one writing its own undo code. The history's memory budget counts only tile data a step did not share with the step before.

- Failed edits put the document back, so the history's error contract holds.
- Slider drags (opacity, fill) merge into one step: the first step's "before" with the last one's "after".
- Picking the active layer is not a history step, like in Photoshop (`undoable() == false`).
- Restoring a kept state leaves the title alone: renaming is the shared `document.rename` command, and an older state must not undo a rename.
- Commands are refused while the picture is still loading.

The alternative was classic command undo (each command storing exactly what it replaced). With copy on write tiles the snapshot is just as small, and it cannot get a command's undo subtly wrong.

### Live tools

What a tool shows while in use is not in the document. `ImageService` keeps a `Preview` per document (a stroke's pixels standing in for its layer, layers shifted during a move drag, a mask shown on its own) and rebuilds the graph with it. Only finished work reaches the history.

A brush stroke is the main case. `begin` snapshots the part being painted (layer pixels, the mask, or the selection in quick mask), `stroke` paints more dabs into the stroke's own raster and shows it, and `end` executes one `PaintStroke` command carrying the points and settings (for macros) and the painted pixels. If the part still has the pixels the stroke started from, the painted result is used as is; otherwise (or when a macro replays it) the stroke is painted again from its points, which gives the same result.

### Selections

A selection is a grey raster: 1 selected, 0 not. Shapes (rectangles and ellipses with exact anti aliased coverage, lasso polygons filled by the non zero rule with four sub rows and exact horizontal coverage per pixel) are coverage functions written straight into tiles. Combining uses screen for add, multiply by the inverse for subtract and multiply for intersect, which are union, difference and intersection on hard edges and behave sensibly on soft ones.

- **Expand, contract, border and smooth** go through one signed distance field (Felzenszwalb and Huttenlocher's linear time distance transform, with partly selected pixels placing the edge inside them). Growing by r is then a threshold at r, so corners grow round like Photoshop's and anti aliased edges stay smooth. Smooth blurs, then pulls the edge back to about one pixel of anti aliasing.
- **Feather** is a gaussian with a standard deviation of half the radius.
- **Magic wand:** largest channel difference on premultiplied colour (so all see through pixels count as one colour), tolerance 0 to 255, scanline flood fill when contiguous, one pixel of softening for anti alias.
- **Colour range:** fully selected within half the fuzziness, fading to nothing at the fuzziness.
- **Quick selection:** the pixels under the brush seed a region and give its colour spread; the region grows into neighbours close to that colour and close to the pixel they come from, stopping at strong edges and a few brush widths from the stroke. It is a heuristic, not Photoshop's graph cut, and Phase 7's smart select is the better tool for hard cases.
- **Magnetic lasso:** sobel edges once per drag, then Dijkstra from the last anchor to the strongest edge within the width of the pointer, in a window around both, with steps that are cheap along strong edges. The window drops anchors as the path grows.
- Neighbourhood operations work on a dense buffer over the area they touch and refuse areas over 400 megapixels with a message, rather than running out of memory.

**Marching ants** are the selection's 50 percent outline traced along pixel edges (corners only), from the mip level that suits the zoom, so the number of points follows screen pixels. The window draws them on its overlay canvas with the viewport's camera, so they are crisp lines at any zoom and never lag the picture.

### The brush engine

Photoshop's model: dabs every `spacing` of the size along the path, each adding `flow` to a coverage mask for the stroke (going over a spot builds up), with `opacity` capping what the stroke can reach. The stroke is composited onto the pixels it started from, never onto itself, so the cap holds however often the brush passes. Hardness is a smooth falloff from the hard core to the edge with a pixel of anti aliasing; the pencil is a hard circle with none. Pressure can drive size (down to a minimum), opacity and flow; tilt flattens and turns the tip. Smoothing is a pulled string: the brush hangs behind the pointer and moves only when the string is tight, then catches up when the pen lifts. Scatter throws dabs across and along the line with a seeded generator, so a replayed stroke looks the same. Texture multiplies dabs by a tileable grain in document space. Painting respects the selection, locked see through pixels (paint keeps the original alpha, the eraser paints the background colour) and paints masks and the quick mask as grey.

The paint bucket uses the wand's area. Gradients come in all five kinds (linear, radial, angle, reflected, diamond) with any stops, reverse, dither for 8 bit documents, opacity and blend mode, inside the selection. The eyedropper averages premultiplied colour over 1 to 101 pixels, from the layer or from every layer.

### Files

**Autosave and recovery** use the new state files (section 14): one binary file per raster, rewritten only when its stamp (raster identity plus tile revisions) changes, and a JSON manifest that is also what the window reads to draw the layers panel. A raster file is a small header and each tile deflated after PNG's sub filter, compressed in parallel.

**The native `.vellum` file** (written and read by `vellum-core/src/bundle.rs` since step 8a) is a zip with the same layout: `manifest.json`, `pixels/*.bin`, the colour profile and a thumbnail. Entries are stored, not compressed again. `PLAN.md` describes projects as folders; a single file is what people expect from Save (it can be picked in an open dialog, which on Windows and Linux cannot pick a folder as a file, and attached to an email), and unzipping one gives exactly the folder, which Vellum also opens. Saving writes to a temporary name and renames, so a failed save never damages the old file. Saving is a job.

**Opening** goes through `AppServices::set_opener`: the tab appears at once with the document marked as loading, and a background job decodes the file and swaps the finished document in with `DocumentManager::replace`, which starts its history afresh. Pictures open as one "Background" layer at 8 bits (vellum-media decodes to 8 bit for now); PSD and PSB files open with their layers (see Photoshop files below). `file.save` goes through `set_saver`: a `.vellum` document saves to its file, anything else asks where to save (`file.save_as`).

### The window

`GpuViewport` gained an optional tool layer: a tool gets pointer events (the space bar and middle button always pan) and draws on an overlay canvas with the same camera, so outlines, brush cursors and drag previews sit exactly on the picture. It also listens for `image:changed`, which the service sends after every change, to ask for new tiles or start over when the canvas size changed. Brush input uses coalesced pointer events with pen pressure and tilt, sent in batches with one request in flight.

`ui/src/workspaces/image/` holds the workspace: the toolbox, the options bar, the layers panel (visibility, thumbnails, masks, clipping, labels, locks, blend mode, opacity, fill, search, drag to reorder or into groups), colour, saved selections and dialogs. Tool options are per window and kept in local storage, like the palette's recent commands. Every `image.*` app command is a ui action handled by the workspace, so shortcuts, menus, the palette and macros all reach them. The defaults follow Photoshop (V, M, L, W, I, B, E, G, H, Z, Q, D, X, [ and ], Ctrl+J, Ctrl+G, Ctrl+E, Ctrl+D, Ctrl+Shift+I and so on).

### Transforms

A free transform is a box in the document (`source`) and where its four corners land, which covers scale, rotate, skew, distort and perspective with one projective map, or a warp: a bicubic bezier patch of sixteen control points. Both become one phase 4 `TransformNode` (`TransformSpec::node`). The node gained a mesh mode for warps: the patch is cut into a 33 by 33 mesh, `mesh_grid` turns it around into a grid over the output saying where each point reads from (triangles mapped exactly, two rings extrapolated past the edge so it cuts cleanly), and the kernel interpolates that grid, so a warp costs the same per pixel as a matrix on both backends. The grid travels as the node's new `Attachment::Data`, whose hash is part of the node's cache key.

- **Preview and commit share the graph.** While transforming, the window sends the spec in `PreviewRequest.transform`; the service plans which parts move (`transform::plan`) and `compose` puts the node into the document's graph in place of those parts. Enter renders the same small graph on the processor (`transform::prepare`) and stores the result, so what was previewed is what lands. The goldens check the gpu preview against the cpu commit.
- **The pixels are worked out before the document is locked**, the same pattern as a brush stroke: `commit_transform` prepares the new rasters from a snapshot and executes a `Transform` command carrying them, which uses them if nothing changed meanwhile and repaints from its parameters otherwise (or in a macro).
- **With a selection only the selected pixels move**: the layer is split by the selection with two `MaskNode`s, the lifted part transforms, and lands over the rest, which keeps a hole. The selection moves with it. A group transforms every layer in it; a layer mask that is being edited transforms on its own.
- Masks and selections resample bilinearly (bicubic overshoot means nothing in a mask) and keep their fill value wherever nothing lands.
- Flips and quarter turns, of the canvas or a layer, are exact whole pixel maps (`canvas::Ortho`), never resampled.
- The window keeps the session in a small store (`session.ts`) and draws the handles, the warp grid and the selection carried along on the overlay with the same maths in TypeScript (`transformMath.ts`, tested against the rust cases). Numeric fields describe the box as centre, size, angle and skew while it is still a parallelogram.

### Canvas, image size and crop

Canvas size and plain crops shift every raster by whole pixels (layers, masks, the selection, saved selections and guides). A crop deletes what falls outside by default, like Photoshop; with that off, the pixels stay beyond the canvas and come back with canvas size, which rasters allow for free. Image size, straightened crops and perspective crops map every raster through the transform node. A perspective crop maps its quad straight onto the result (`TransformSpec::source_quad`), so the canvas's far corners never have to cross the horizon. Straightening fits the turned box inside the picture so no see through corners show.

### Photoshop files

`psd.rs` reads PSD and PSB itself, because the `psd` crate has no layer masks, fill opacity or 16 and 32 bit layers. It streams the file through a buffered reader and holds one layer's channels at a time, so a big PSB is never in memory whole. It keeps layers and groups (from the section divider records, bottom to top), blend modes, opacity, fill (`iOpa`), visibility, clipping, locks (`lspf` and the transparency flag), colour labels (`lclr`), unicode names, layer masks with their default colour and disabled flag, guides (resource 1032), the resolution and the colour profile. 16 and 32 bit layers come from the `Lr16` and `Lr32` blocks. Channels may be raw, packbits, zip, or zip with Photoshop's prediction (row deltas, and for 32 bit values byte planes first). Text, shape and smart object layers keep their stored pixels and say what they were in `origin`. CMYK, Lab, bitmap and indexed files fall back to the flattened picture.

The tests use a writer that lives only in the tests (`tests/common/psd_writer.rs`), written from Adobe's specification rather than from the reader, to make files in every depth and compression, PSD and PSB, and check the layer tree, every setting and the composite against golden images.

### Export

`export.rs` renders the visible layers a tile at a time, then encodes. PNG stays 16 bit for 16 and 32 bit documents (32 bit is linear, so it goes out sRGB encoded). JPEG and AVIF go over a background colour. WebP and AVIF go through FFmpeg like the quick tools. "Fit under a size" calls phase 3's `size::image::squeeze`, made public for this, so the image editor and Export to X MB share one quality search and scaling ladder. The colour profile is written into PNG (`iCCP`), JPEG (`APP2` segments) and WebP (a `VP8X` header and an `ICCP` chunk); FFmpeg cannot put one in an AVIF, so AVIF is converted to sRGB instead. Export is a job whose result is a quick tool result, so the jobs panel opens it.

### Photoshop saving

`psd_write.rs` writes PSD, or PSB when the file name ends in `.psb` (Photoshop needs it past 30000 pixels a side, and a PSD that big is refused with a message), through the `image_save_psd` job. Layers keep their names, groups (pass through and open or closed), masks, clipping, blend modes, opacity, fill, visibility, colour labels and locks, and 16 and 32 bit documents keep their depth (`Lr16` and `Lr32` blocks). Photoshop's own descriptors for type, shapes, smart objects, layer styles and most adjustments are large and undocumented, so each of those is written as pixels that look the same:

| In Vellum | In the file |
| --- | --- |
| text, shape, fill and smart object layers | the pixels they draw |
| layer styles | drawn into the layer's pixels |
| adjustment layers other than invert, posterize, threshold and levels | what they make of the layers below, as a pixel layer named "... (applied)" |
| vector masks | merged into the layer mask |
| artboards | plain groups; the artboard's box and background are not kept |

Editable type, styles and shapes therefore do not round trip through a PSD; the `.vellum` file keeps them. The window says this in the toast after saving.

### Layer styles in the window

The dialog (`style/LayerStyleDialog.tsx`) takes over the side column like Camera Raw (`warp/WarpPanel.tsx`), so the picture stays on screen. It edits a copy of the layer's `LayerStyle`; nothing reaches the document until OK, which sends one `image.style.set` (merged with the previous step only when it is the same layer and kind, so a repeated edit is a single undo). While open, every change goes through `PreviewRequest.style` (`compose::StylePreview`, a layer id and the style to draw in place of the stored one, or none to draw it without a style), the same idea as the filter and text previews. Each preview request replaces all earlier preview fields, so every tool that sends one sends `style: null`. An effect that is switched off stays in the style with `blend.enabled` false, so settings survive a tick off and on. Gradient overlays span the whole canvas in the engine, not the layer, so the dialog has an "Align with layer" button that rewrites the gradient endpoints to the layer's bounds (`styleModel.alignGradient`).

Style presets saved by the user live in the window's local storage (`style/styleStore.ts`) beside the built in ones from the catalogue; the copied style for copy and paste is a window store too. Group and adjustment layers cannot be styled (`canStyle`), matching the engine, which rejects them.

### Artboards

An artboard is a group layer with `artboard: Some({ rect, background })` set by `image.artboard.set`. The artboard tool (Shift V) draws, resizes and moves them on the overlay with the maths in `artboard/artboardMath.ts`; the engine draws the background and clips the group's children to the rectangle. Export artboards writes one file per artboard through `image_export_artboards`.

### Save for web

The dialog (`output/SaveForWebDialog.tsx`) shows the picture as it is and as the file will look. The window asks the engine for `image_web_frame`, which encodes the picture with the chosen settings, decodes the file again, and returns one binary blob (`WebPreview::pack`: a little endian length, JSON with the real byte count, the encode time in milliseconds, the encoder's notes and the region sent, then the optimised pixels, then the original pixels, both straight sRGB rgba8). Raw pixels over JSON would be several times heavier, so it travels as a `tauri::ipc::Response`. A picture of 4 megapixels or less after scaling is sent whole; a bigger one is sent as a region of at most 2048 pixels a side around the point being looked at, and the window asks again when the view leaves it. The size and time shown are therefore those of the whole file, since the engine always encodes all of it and sends only the part in view.

Requests are debounced by a quarter second and guarded by a ticket so an old answer never replaces a new one. Both panes draw at one camera (`webModel.ts`), so a drag or the wheel moves them together. "Fit under a size" reuses `vellum_export::size::image::squeeze` through `WebOptions.target`, so the picture the right pane shows is the one the search settled on, scaled back up to the document size for the comparison. The Save button runs `image_save_web`, a job using the same `web_document` and `web_export_options` helpers as the preview, so the file written is the file shown.

### Rulers, guides and snapping

Guides are part of the document (`ImageDocument.guides`, saved in the manifest), so adding, moving and deleting one are commands that undo; whether they show, lock or snap is per window, like the tool options. Rulers, guides, the grid and the pink smart guide lines are drawn by one wrapper around whatever tool is active (`aids.ts`), on the viewport's overlay with its camera, so they never lag the picture. Presses on a ruler drag out a guide; with the move tool a guide can be dragged, and dropping it back on a ruler deletes it. A shared snapper lines up the move tool, marquees, free transform and crop with guides, the grid, the canvas edges and middle, and other layers' edges and middles, within six screen pixels; Ctrl turns it off for one drag. Rulers show while the view is straight (a turned view has no sensible ruler).

### Brush latency

`cargo run --release -p vellum-image --example bench_brush`: a 3840x2160 document with three layers under the one painted, a 60 pixel brush dragged across it in 240 batches of four pointer samples, the view 1920x1080 and still. Times are from samples arriving to every changed display tile being rendered, in the same 4 core container as phase 2 and 4, without a graphics card.

Painting itself is about a millisecond; the rest is redrawing display tiles. In the first half every raster tile had one revision, so a dab anywhere in a 256 pixel tile changed the key of every display tile touching it, up to nine of them, because display tiles carry a one pixel gutter that overlaps their neighbours. Tiles now also keep a revision per 64 pixel block (`Tile::blocks`): a write gives only the blocks it touched a new revision, and `hash_region` hashes only the blocks under the region asked for, so a dab in the middle of a tile changes one display tile's key. Undo still puts whole tiles back with their old revisions, blocks included, so it keeps hitting the caches.

Before and after, measured back to back on the same machine (the gpu rows ran on llvmpipe, Mesa's software OpenGL driver used through Vulkan, so they show the overhead of the gpu path, not a real card):

| backend | zoom | display tiles sent | total, median | total, p95 |
|---|---|---|---|---|
| cpu | fit (about 50%) | 1732, now 978 | 13.7 ms, now 8.4 ms | 26.2 ms, now 22.4 ms |
| cpu | 100% | 2657, now 1274 | 21.6 ms, now 10.7 ms | 46.5 ms, now 34.9 ms |
| gpu (software) | fit | 1732, now 978 | 20.8 ms, now 11.5 ms | 61.8 ms, now 41.4 ms |
| gpu (software) | 100% | 2657, now 1274 | 36.4 ms, now 13.9 ms | 76.0 ms, now 49.4 ms |

The p95 frames are the ones where the brush crosses into new display tiles. The gpu rows still need a run on a real graphics card.

### Testing

- Unit tests in every module: raster reads, writes, sharing, mips and bounds; selection areas against geometry (rectangles exact, ellipses within 0.2 percent, a triangle's area, a square grown by r gains four sides and four quarter circles), combine modes, wand, colour range, outlines, the live wire; the brush (opacity caps, flow builds up, pressure widens, the eraser and the selection); gradients and the eyedropper; every command undone and redone back to the same pixels; slider merging, failed commands, locks, grouping and moving; raster files at every depth, `.vellum` round trips and restoring from state files; the service opening a PNG in the background, a live stroke becoming one undo step, and save as.
- Golden images (`tests/golden/image/`, `crates/vellum-image/tests/golden.rs`): seven compositing scenes (blend modes with opacity and fill, a layer mask, a clipping group with base fill, pass through and isolated groups, hidden and empty clipping bases, a 32 bit linear document) as 16 bit pngs, checked on the gpu too when one is present, and fifteen selection results (anti aliased and hard rectangles, an ellipse, a star filled by the non zero rule, add, subtract and intersect, feather, expand, contract, border, smooth, invert, contiguous and global wand, colour range, quick selection) as 8 bit masks. `VELLUM_UPDATE_GOLDEN=1` rewrites them; look at them before committing.
- Second half: free transform with and without a selection, masks keeping their fill, the corner and warp maths, flips and quarter turns landing exactly, guides following turns, canvas size anchors and fill, crops that shift, clip and straighten, image size scaling everything, guides added, moved and removed; the transform node's mesh mode against a shifted mesh and against the gpu (`tests/engine.rs`); per block revisions keeping untouched keys; the PSD reader's packbits and prediction; export of 16 bit PNG with a profile, JPEG over a background with a profile, a WebP gaining its extended header, export to a size landing under it, and every format as a job through the service with real FFmpeg.
- Golden images for the second half: eight transforms (bicubic and nearest turns, a bilinear shrink, skew, perspective, warp, flip, selected pixels moved) whose gpu preview must match the cpu commit, eight resamples (nearest, bilinear and bicubic, up and down) plus straightened and perspective crops, and PSD import composites at 8, 16 and 32 bits, which every compression and PSB must reproduce (`tests/psd.rs`, `tests/golden/image/{transform,resample,psd}/`).
- Core: state files written once and restored. Vitest: marquee boxes, modifier rules, brush steps, colour conversion, layer rows and search, the thumbnail format, and the transform maths (the corner map against the rust cases, handles, numeric fields, straightening, fitting a turned crop, snapping, ruler steps).
- **The real app was run** on Linux under Xvfb with openbox, built in release, with the window loaded from the Vite dev server: a JPEG opened through File, Open; a brush stroke, undo and redo; a marquee; Ctrl+T on the selected pixels, scaled, turned and committed; a warp previewed and cancelled; a turned and resized crop; rulers and two guides dragged out of them; save as `.vellum`, close, reopen (pixels, size and guides back); export to a 50 KB JPEG; image size; a quarter turn from the palette with the grid on; an ImageMagick written 16 bit layered PSD opened with its layers. What that found is fixed and listed in the changelog.

### Alternatives considered

- *Image documents as JSON with base64 pixels*, as the placeholder design allowed. Hundreds of megabytes of text per autosave.
- *Mutating the document during a stroke* and recording the stroke afterwards. A stroke cut short by an undo would leave the history and the pixels disagreeing; keeping the stroke as a preview avoids that by construction.
- *A dense mask per selection.* Simple, but a select all on a big canvas would cost gigabytes. Neighbourhood operations still use dense buffers, sized to the area they touch.
- *Marching ants rendered by rust into tiles.* They would lag the picture while panning and blur when zoomed. Vector outlines in the overlay stay crisp.
- *The `psd` crate* for layered PSD import: it has no layer masks, fill opacity or 16 and 32 bit layers, so Vellum reads PSD itself.
- *Warps rendered by a separate node* that rasterises triangles. It would preview fine but could not share the transform node's sampling, supersampling and caching, and the preview and commit would have needed two code paths. An inverse grid read by the same kernel keeps one.
- *Previewing a transform by rendering it in rust into a temporary raster* each time a handle moves. Simple, but every move would redo the whole layer on the cpu; a node in the graph is redrawn only for the display tiles that show it.
- *Embedding a profile in AVIF* by writing the `colr` box ourselves. Possible, but it means editing an ISOBMFF file FFmpeg wrote; converting to sRGB is honest and safe until an AVIF encoder library is used directly.
- *Revisions per pixel row or per 16 pixel block.* Finer blocks would cut display redraws a little more, but every key would hash many more numbers, and 64 pixels already brings a dab in the middle of a tile down to one display tile.
- *Previewing an edited smart filter by writing it to the document and undoing on cancel.* Slider steps only merge while the same settings change, so ok would be several steps and cancel several undos. `FilterPreview.replace` names the stored smart filter the preview stands in for, so the graph draws the dialog's settings in its place and the history is untouched until ok.
- *Smart object contents as a file on disk.* Edit contents opens the pixels as an ordinary document with a link to the layer (`ImageService::open_contents`), and the service's `save` for that document merges its layers and runs `ReplaceContents` on the parent, so Ctrl+S, the close prompt and macros all update the parent with no temporary file to lose.
- *Liquify and puppet warp as modal dialogs, or each tool owning its own mesh.* They share one live mesh in the engine (`warp_begin`, `image_liquify` or `image_puppet`, `warp_end`) and one window frame (`warp/WarpPanel.tsx`), so the picture stays on screen like Camera Raw and ok is the only step in the history. The window runs every call through one promise chain (`warp/warpSession.ts`), so a brush move cannot overtake the begin before it. Puppet warp's mesh overlay and pin placement use a twin of the engine's moving least squares in `warp/meshMath.ts`, tested against the same cases, so a pin put on an already bent layer starts from the spot it came from and nothing jumps.
- *Freeze mask kept in the window.* The engine must hold frozen points still, so the mask is a weight per mesh point (`Mesh::frozen`, not saved) that every brush multiplies by, painted by two more `LiquifyTool` values. The window keeps a low resolution copy only to tint it. Restore all opens the session again, so it clears the mask too.
- *Clone overlay with the source pixels.* Drawn as an outline, a tint and a line to the brush, since the window cannot read a patch of the picture back. A region read over ipc would let it show the pixels.
- *Typing straight into the text layer.* Each key would be a `SetText` command, and steps only merge inside a short window, so a sentence would be many steps and Esc would need undos. The open text travels in the preview request instead (`PreviewRequest.text`) and is drawn in place of the layer, and Enter sends one command.
- *Caret maths from the browser's own text layout.* The browser does not have the document's fonts, shaping, warp or path, so its carets would not sit on the picture. The engine answers `image_text_layout` with a bottom and top point for every caret position, and the window's `text/caretMath.ts` works only on those. A hidden textarea at the caret still takes the keys, so typing, deleting, copy, paste and input methods are the browser's.
- *Work paths kept in the window.* Undo would not reach them and the type tool could not see them. The work path is a saved path with `work` set, so every pen edit is a command (quick edits merge into one step like slider drags), it saves with the document, and text on a path finds it in `state.paths`. The window picks a new path's id so its next edits find it before the document catches up.
- *One edit path per kind of path.* The pen and selection tools edit a plain `VectorPath` from `vector/pathTarget.ts`, which knows whether it came from a saved path, a vector mask or a shape layer and writes it back with the right command. While a command is on its way the edited path is shown from there (`pending`, compared with a tolerance since paths come back through 32 bit floats), so nothing jumps back. A shape layer's items keep their live geometry when untouched, moved as a whole or given another operation; only a reshaped item becomes a path.
- *Drag state inside the tool objects.* The workspace builds a new tool each time the document changes, and pen and corner drags change the document, so the vector tools keep their drag in their module.
- *Camera Raw as a scrim dialog.* It would hide the picture it edits. It is a docked panel in place of the side column, so the live preview and the split view stay visible.
- *User adjustment presets in the document or in rust storage.* They belong to the person, not the file, and need no engine change, so the window keeps them in local storage next to the built in ones.

### Known limits

- Pictures open at 8 bits per channel; 16 and 32 bit documents can be made new or come from PSD files.
- Long commands hold the one documents lock (section 11). Free transform prepares its pixels before taking it; image size, straightened crops and perspective crops still compute inside it.
- A save marks the step current when it finishes as saved, even if the user painted while it ran.
- Pass through groups with opacity or a mask are exact over opaque backdrops only.
- A layer mask being edited transforms on its own and ignores the selection; Photoshop would move only the selected part of the mask.
- Rulers hide while the view is turned.
- PSD: CMYK, Lab, bitmap and indexed files open flattened; adjustment layers, layer styles, vector masks and smart object contents are not read (their stored pixels are). Linked masks are assumed, since the flag Photoshop writes for that is unclear in the specification. The file Info panel's preview of a PSD comes from the media core, which reads the flattened picture of grey and RGB files at every depth itself (`picture/psd.rs`) and leaves other colour modes to the `psd` crate.
- AVIF exports are converted to sRGB rather than carrying the profile.
- The gpu path of the preview and the brush benchmarks were measured only on software Vulkan.
- Edit contents on a linked smart object updates this document's copy only. Update from file reads the file again and replaces it. A contents tab keeps no history link to its parent: closing the parent first makes saving the tab fail with a message. The link itself survives a crash and restore: every image document has a `uid` kept in its autosave state, and a contents document records its parent's uid and layer (`ImageDocument::contents_of`); opening a `.vellum` file gives a new uid and no link.
- Smart filter thumbnails in the gallery are of the active layer alone, not of its masks, styles or the layers around it. Filters with several points (field blur's end point) show their numbers but have no on canvas handles yet.
- The filter gallery has no per filter commands, so filters are reached through the gallery and its search.
- Liquify has no face aware sliders yet (step 7 adds them), and no mesh save and load. Puppet warp's pins are not kept after ok, so a second puppet warp starts from the warped pixels.
- Levels edits one channel set per layer (the `channel` parameter picks rgb, red, green or blue), so per channel levels needs one layer per channel.
- Colour lookup layers offer the built in looks only; loading a `.cube` file from disk is not in the window yet.
- Adjustment presets saved by the user live in the window's local storage and do not travel with the project.
- A text layer has one style: font, size, colour and features apply to all of its characters. Kerning is metrics or none; there is no optical kerning or manual pair kerning.
- Path booleans are live path operations; there is no command that merges a shape's items into one outline. The custom shapes are the engine's six; shape libraries cannot be loaded. Stroke path paints with the brush settings, with no tool choice or simulated pressure. The curvature pen sets handles only while its subpath is being drawn.
- Moving a path or anchors redraws the layer's pixels when the drag ends, not during it. PSD files keep shape and vector mask pixels, not their paths. Artboards go into a PSD as groups with the artboard's box as the group mask and its background as the bottom layer, so the file looks right everywhere, but they come back as plain groups.
- Text on a path follows the first subpath of a saved path or a path shape. Font previews in the browser are drawn by the engine one batch at a time, so a long scroll fills in as it goes.
- Layer styles: a gradient overlay is drawn across the canvas, not the layer, so it needs "Align with layer"; group and adjustment layers cannot be styled; user style presets live in the window's local storage. Saving a PSD draws the style into the pixels, so it cannot be edited again after reopening the PSD.
- Save for web: a picture over 4 megapixels is previewed in a 2048 pixel region, so zooming far out shows only that part; the file size is always the whole file's. Optimised pixels are shown as decoded, so a colour profile that was not embedded shows as sRGB.
- Step 6g once saw the window under a software WebKitGTK leave the picture canvas stale after a shape was added, until something else repainted. The phase 6 review could not make it happen again: seven shapes in a row, each checked on the X screen itself a second later, all showed. The frame loop asks for tiles and draws again on every `image:changed`, so if it comes back the cause is likely the webview's presentation of the WebGL canvas, not the engine. Step 7c saw the picture lag one change behind with `WEBKIT_DISABLE_COMPOSITING_MODE=1` set, and not without it, which fits.
- Export layers to files with trim cuts at the canvas edge, like Photoshop. Healing from a source point off the picture reads see through pixels and leaves dark marks.

## 26. AI runtime and models

Crate: `crates/vellum-ai`. Step 7a. The later phase 7 steps build their tools on it.

```
 AiService (service.rs) ── status ────────────── runtime.rs ── onnx runtime, loaded once per process
      │               ── ensure / download ──── download.rs ── https, resume, sha256 as it streams
      │               ── overview / delete ──── store.rs ── {data}/ai/models/{id}/, verified.json
      │               ── run_with_fallback ──── fallback.rs ── whole, tiles, then the processor
      ▼
 registry.rs: every model, pinned url, size, sha256, licence, task
 tiles.rs: tile plans and seamless stitching; tensor.rs: interleaved and planar pixels
 provider.rs: which device (CUDA, DirectML, Core ML, processor) runs models
```

### Onnx runtime as a library found at run time

The `ort` crate is built with `load-dynamic`, the same choice section 22 made for FFmpeg: the build needs no ONNX Runtime, and a missing or broken library turns the AI tools off with a message in Settings, AI, instead of stopping the app.

- **Where it looks**, first match wins (`runtime::candidate_paths`): the file picked in settings (`ai.runtimePath`), `ORT_DYLIB_PATH`, next to the app, `../lib` and `../Frameworks` beside it (Linux packages, Mac bundles), `{data}/ai/runtime/`, then the system search path. Step 18a ships the right build per platform: DirectML on Windows, CoreML on macOS, and CUDA as an extra download.
- **Once per process.** A library cannot be unloaded, so the first successful load is kept for good. A new path in settings takes effect after a restart, and the settings page says so.
- **`ort` is pinned to 2.0.0-rc.13**, the last release that builds on the workspace's Rust 1.90. rc.14 and later need 1.92. It needs ONNX Runtime 1.17 or newer; the tests used 1.32.

### Picking a device

`provider::choose` is a pure function of the setting, the platform and the devices this ONNX Runtime build offers. Automatic prefers CUDA, then DirectML on Windows; Core ML on macOS; CUDA on Linux; and always falls back to the processor. A device the settings ask for but the computer lacks is replaced by the best one, with a note saying so.

ONNX Runtime lists a device when it was built with it, not when it works (a CUDA build lists CUDA on a laptop with no NVIDIA card). So sessions on a graphics card are made with `error_on_failure`: a card that cannot start fails loudly, the fallback moves to the processor, and `Runtime::mark_broken` makes later models skip that card until restart.

### Models

- **The registry is code.** Each `ModelSpec` has an id (its folder name), a name and purpose in plain words, a `Task` so tools ask for "the background remover" rather than a name, one default per task, its files, its licence and its source page. A model can have several files, because some keep their weights beside the graph (SAM 2's `.onnx_data`) and those files must sit together under their original names.
- **URLs pin a commit**, never `main`, so a file cannot change under its checksum. Sizes and hashes were read from the host's listing when the entry was added. Tests check every entry: https, pinned, a size, a 64 digit sha256, a plain file name, and a licence on the allowed list (MIT, Apache-2.0, BSD). `THIRD_PARTY_LICENSES.md` has the reasoning and the models that were left out.
- **Download on first use.** A tool calls `ensure(id)`: the file to open, or the job that is downloading it. Inside its own job a tool calls `wait_for_model`, which waits for the download and passes a cancel on. Downloads are `Io` jobs, so they never hold up processor or graphics card work, and asking twice gives the same job.
- **Verified, resumable downloads.** Bytes go to `name.part` and are hashed as they arrive. A cancelled or broken download keeps its part file; the next try hashes what is there and asks the server for the rest with a `Range` header, starting over if the server ignores it. The finished file must match both the size and the sha256, or it is deleted. A dropped connection is retried three times by the job queue; a wrong checksum is not, since the same URL would send the same bytes.
- **Installed means verified.** `verified.json` is written once every file passed, listing names, sizes and hashes. A model is installed when that matches the registry and every file still has its size. The full hash runs once, after download, because hashing a gigabyte at every start would be slow. Changing a registry entry's hash makes the old copy stale, so it downloads again.
- **The settings page** (Settings, AI) lists every registry model with its download size or size on disk, its licence, and Download, Resume, Stop or Delete, plus any folder no registry entry owns (from an older Vellum) so its space can be freed. It follows `ai:models` events.

### Big images and running out of memory

- **Tiles** (`tiles.rs`) are all the same size, so models with a fixed input (LaMa takes 512 by 512) can use them as they are; the last tile on each axis moves back to end at the edge. Each tile's weight ramps from 0 to 1 over the overlap on the sides that meet another tile and stays 1 on the image's edges. The stitcher adds weighted outputs and divides by the total weight, so uneven overlaps and scaled outputs (an upscaler's 4x) line up without seams. Overlap must be under half a tile.
- **Fallback** (`fallback.rs`) is a list of attempts: the whole image on the chosen device, then tiles halving from a start size, then the same on the processor. Models that need the whole picture use `Tiling::Never` and go straight from the card to the processor. Running out of memory (spotted from each execution provider's wording, since ONNX Runtime has no error code for it) moves to the next attempt; a card that cannot start skips to the processor; anything else, or a cancel, stops. `AiService::run_with_fallback` picks the device, runs the plan, and when it had to fall back, sends a notification saying what happened in plain words. The same sentence comes back for the job's message.

### Testing

Unit tests cover the device choice, the registry rules, checksums, the store, every download path (resume, a server that ignores ranges, a dropped line, wrong size, wrong hash, cancel), the tiling maths (coverage, weights summing to one, identity and 2x stitching, seams) and the fallback order and messages. `tests/runtime.rs` runs a 188 byte model (`y = 2x + 1`) through a real ONNX Runtime, whole and tiled, and checks that a CUDA request on a processor only build falls back; it runs when `ORT_DYLIB_PATH` names a library, such as the one in the `onnxruntime` Python wheel, and passes with a note otherwise.

### Alternatives considered

- *Linking ONNX Runtime at build time (`ort`'s `download-binaries`).* Simplest for a developer, but the build then downloads from pyke's servers, one binary per target, and a library that fails to load takes the app down at start. It also fixes one execution provider set per build, while Windows wants DirectML and CUDA as options.
- *Hashing every model at start.* Safest, but seconds of disk reading for a few gigabytes of models on every launch. A size check plus the marker catches truncation and registry changes. A file damaged in place without changing size is not caught; if a model then fails to load, delete it in Settings, AI and it downloads again.
- *A session cache in the service.* Each tool knows best whether to keep its session (SAM 2's decoder runs on every hover, upscaling runs once), so 7a leaves that to the tools. Deleting a model whose session is open fails on Windows; the settings page then says to close the tool and try again.

### Known limits

- No real graphics card was available while building this, so CUDA, DirectML and Core ML sessions were not run; the processor path and the "card cannot start" path were, with ONNX Runtime 1.32.
- A download cannot be interrupted while a read is blocked; cancel takes effect at the next chunk, and a stalled connection fails after 60 seconds.
- Four models come from a mirror that states no licence of its own (see `THIRD_PARTY_LICENSES.md`, Hosting). They should move to a host Vellum controls before release.

## 27. Background remover

Crates: `vellum-ai` (`background.rs`), `vellum-image` (`matte.rs`, `cutout.rs`, `service/cutout.rs`). Window: `ui/src/workspaces/image/cutout/`. Step 7b.

```
 remove_background (a job) ── SubjectFinder ── BiRefNet at 1024 by 1024 ── Matte
                                                                            │
 Cutout, kept on the layer mask                                             ▼
   found ── refine (edge, hair) ── times (1 - touched), plus kept ── the layer mask
   colors, shadow: worked out from the mask and the picture, drawn with the layer
   background: the id of an ordinary layer below; an added shadow is a layer style
```

### A mask that remembers how it was made

The result is an ordinary layer mask, so every tool that knows masks works on it. `LayerMask.cutout` holds what is needed to work it out again: the mask the model found, the settings, and what the brushes did.

- **Brush strokes fold into two rasters.** A keep or erase stroke of coverage `c` changes `touched` to `touched + (1 - touched) c` and `kept` towards 1 or 0 by `c`. The mask is `refined * (1 - touched) + kept`, which is exactly what painting the strokes one after another gives, whatever `refined` is. So a slider can redo the edge under any number of strokes without replaying them.
- **Stamps say whether it still fits.** `made` is the stamp (raster id and tile revisions) of the mask the cutout made. If something else painted the mask since, `Cutout::of` starts afresh from the mask as it is now, with the sliders at rest, so nothing is lost. `taken` is the stamp of the pixels the edge colours came from; when the pixels change, the colours are dropped rather than showing as a rim of the old picture. Commands that move a layer or the whole canvas move the cutout's rasters too and mark it as fitting again (`in_step`, `settle`, `Edit::MOVES_CANVAS`). A free transform moves the colours and shadow, but the found mask starts afresh.
- **Edge colours are drawn, not written into the layer.** They are a small raster over the edge pixels only, put on top of the layer's own pixels in `compose` before the mask. Deleting or switching off the mask brings the untouched photo back. The kept shadow is a grey raster drawn as black under the layer.
- Files and autosave store all of it (`CutoutState`). A PSD gets the same look in plain pixels.

### The maths (`matte.rs`)

- **Edge and hair:** a guided filter with a colour guide. The mask from the model is about a thousand pixels wide, so on a big photo its edge is blurry by several pixels; the filter fits it to the photo's own edges. The hair setting widens how far it looks. The fit is worked out on a grid of averaged cells (at most 1.5 million) and applied at full size.
- **Clean colours:** blur fusion (Forte's fast foreground estimation): the subject's and background's nearby colours are averaged, weighted by how sure each pixel is, and the pixel's own detail is added back.
- **Kept shadow:** the lit background is estimated with a wide average that learns to skip dark spots. What is darker than the background's usual ups and downs, about the same hue, near the subject and joined to it counts as shadow. It is a heuristic: a dark object touching the subject can be taken for one.
- **Blurred background:** the subject is filled in from around it first, so it does not glow out from behind itself.
- **Only near the edge.** Blocks of 128 pixels with no edge near them are skipped (`Near`). On a 23 megapixel photo a slider step takes about 0.4 seconds on 4 cores, and 0.05 to 0.1 seconds at one megapixel.

### Commands and the job

`image.cutout.remove`, `.start` (by hand), `.set`, `.stroke` and `.clear_paint` are normal undoable edits; a drag of one slider is one step. `Cmd::ahead` runs a slow edit on a copy of the document and puts the result in place if the document is still the same, or runs it again if not. The job refuses to put a mask on a layer that changed while the model worked.

`SubjectFinder` is a trait, so tests use a finder that needs no model. `AiService` implements it: it waits for the model, showing the download as the job's progress, runs it with the usual fallbacks, and stops a run already in progress within a moment of a cancel (`RunOptions::terminate`).

### The mode in the window

`PreviewRequest.cutout` picks a view, drawn by the engine, so strokes show in all of them at once. The panel shows changes straight away and sends only the newest settings (`settingsQueue.ts`). Every change is already a step on the document, so Done only closes the panel. Cancel checks out the history step the mode opened on, and its toast can go back.

A photo opened from the home card opens as a normal image document; `cutoutStore.wanted` tells its workspace to open the mode once the picture has loaded.

### Alternatives considered

- *Replacing the layer's pixels with clean colours.* Simpler to draw, but deleting the mask would then show smudged edges, and the promise is that pixels are never changed.
- *Edge colours or the shadow as layers of their own.* Easy to see, but dragging the subject would leave them behind.
- *Keeping every stroke and replaying them after each slider move.* Slower with each stroke, for the same result.

### Known limits

- Tried with ONNX Runtime 1.32 on the processor only. BiRefNet needs several gigabytes of memory while it runs.
- Large layers use a lot of memory while the mode is open. A layer over 200 megapixels is refused.
- The blurred background and kept shadow are worked out when they are picked, not again after each brush stroke.
- A recorded Remove background cannot replay on its own, because commands do not run models.

## 28. Click to select

Crates: `vellum-ai` (`objects.rs`, `vision.rs`), `vellum-image` (`objects.rs`, `cutout.rs`, `service/objects.rs`). Window: `ui/src/workspaces/image/objects/`, and the touch up part of `cutout/`. Step 7c.

```
 look_at_layer (a job, once per layer) ── ObjectPicker::look ── SAM 2 encoder ── Embedding
                                                                                    │ kept, the last 4
 pointer moves ── object_outline ── LookedAt::pick ── SAM 2 decoder ── small mask ──┤
                        │                                                           │
                        └── contours ── lines the window draws                      ▼
 click ── select_object / cut_object ── cover: the mask fitted to the picture ── selection or cutout
```

### Looking once, answering often

- **Two halves.** The encoder sees the layer squeezed to 1024 by 1024 and leaves about 17 MB. The decoder turns that and some clicks into a mask of 256 by 256. The encoder's session is closed after each look; the decoder's stays open in `AiService`, and deleting the model closes it.
- **The cache belongs to pixels.** Looks are found by the stamp of the layer's content (`cutout::content_stamp`), so selecting, masking and changing opacity keep them, painting makes a new one, and undo finds the old one again. The last four are kept. Asking twice gives the same job, and a look at pixels that are gone is cancelled.
- **The decoder always runs on the processor.** It is quick there, and sending the embedding to a graphics card for each move of the pointer would eat what the card saves. The encoder uses the chosen device, with the usual fallback.
- **The first pick happens inside the job,** so opening the decoder is not felt on the first hover.

### From clicks to a mask

- **Prompt.** Clicks are shares of the layer, 0 to 1. Those off the picture are dropped, and with none left on an object nothing is asked.
- **Which mask.** One click can mean a part, a thing or a group, so the model answers with three masks and a score for each. The best scored mask that respects every click wins. Specks under 2 percent of the object go, then pinholes of that size are filled, unless a click asked for that piece.
- **The outline** is traced from the small mask by marching squares, which puts it between cells by their values, so it is smooth at any zoom without stretching the mask.
- **The fit** (`cover`) works only on the part of the layer the object is in: the logits are stretched and cut to nearly in or out, so doubts do not leave a half selected ghost, then `matte::refine` fits the edge to the picture's own.
- **Merging.** `image.select.object` meets the selection with `Combine`, like the wand. `image.cutout.object` folds into `touched` and `kept` exactly like a brush stroke (section 27), so clicks, strokes and sliders mix in any order.

What a hover shows is what a click picks: both ask with the one point under the pointer. Earlier clicks are not sent along, because then the same spot would pick different things depending on what came before, and undo would have to change it back.

### In the window

`useLook` keeps the active layer ready while the tool or mode is open. After a stop or a failed job it waits for the person, or every change would restart a download they stopped. `objectPointer` asks one question at a time and always about the newest place, so a slow computer shows fewer outlines rather than late ones. In smart select a plain click adds, Shift always adds and Alt always subtracts; the options bar can make a plain click replace, subtract or intersect.

A job whose result says `quiet` sends no notification when it finishes. Looking at a layer is one, since it repeats after each change to the pixels.

### Hover latency

`cargo run --release -p vellum-image --example pick_objects`, 4 cores of a Xeon at 2.3 GHz, ONNX Runtime 1.32 on the processor, 60 points spread over each photo. The machine is a shared cloud one whose speed drifts, so these are the ranges over six runs of each photo:

| | 512x512 photo | 4800x3200 photo |
|---|---|---|
| encoder, once per layer | 1.0 to 1.6 s | 1.0 to 1.7 s |
| hover, decoder and outline, median | 19 to 31 ms | 20 to 31 ms |
| hover, worst | 21 to 34 ms | 21 to 35 ms |
| click, up to the fitted mask, median | 33 to 69 ms | 101 to 133 ms |
| click, worst | 54 to 74 ms | 257 to 314 ms |

The model alone, called straight from Python, took 23 to 29 ms on the same machine in its slow spells, so choosing, tidying and tracing the mask add next to nothing. The size of the photo does not matter to a hover either, because the model always sees the same size. Sending the outline to the window and drawing it are not in these numbers; the longest had about 4000 points. With every core busy with a build, the decoder took 65 to 100 ms.

### Alternatives considered

- *SAM 2.1 small or base.* Better on hard edges, but larger downloads and slower to look, and the fit to the picture's edges makes up much of the difference. The registry can take a second model later.
- *Sending the mask as an image for the preview.* Simpler, but it has to be stretched and tinted in the window and has no crisp edge.
- *Drawing the preview in the engine,* like the cutout views. It would redraw tiles on every move of the pointer.

### Known limits

- Only the processor was tried; no graphics card was available.
- One layer at a time: smart select does not sample all layers.
- The model sees the layer at 1024 by 1024, so small things in a very big photo can be missed or merged.
- A recorded object click cannot replay on its own, because commands do not run models.

## 29. Batch cutouts, select subject and sky, face aware liquify

Step 7d. Three tools on the models 7a to 7c set up.

### Batch remove background

`vellum-image/src/service/batch.rs`, window `ui/src/workspaces/tools/RemoveBackground.tsx`.

It is a quick tool session like the others (options and files in a `QuickToolDocument`, one job per file, the shared files column), but it lives in the image crate, because cutting out needs the document model and `vellum-export` is below it. `run_quick_tool` sends it there.

A job does exactly what the editor would (`RemoveBackground`, then `SetCutout` for a new background) on a document that is never opened, exports it, and saves the document as a project in `{data}/batch/`. **Fix mask** opens that project as an unsaved tab, so the mask, its brushes and its sliders all still work. Saving the tab writes the result again in the batch's format and quality. Jobs do not outlive the app, so neither do these projects: the folder is cleared at start. They are full copies of the photos, which is why they are not kept longer.

Jobs go in the graphics card queue even on the processor, because it runs one at a time and BiRefNet needs gigabytes of memory. The jobs panel therefore labels them GPU.

### Select subject and select sky

`vellum-image/src/ai_select.rs`, `sky.rs`, `service/select.rs`. Both look at the picture as it shows (every visible layer), and land as `image.select.ai`, which refuses if the picture changed while the model worked.

Subject is the background remover's matte, fitted to the picture's edges.

No model in the registry knows what a sky is. `sky.rs` grows a region down from the top through smooth cells of sky colours on a 256 pixel copy, points SAM 2 at the deepest spots inside it and away from the rest, keeps SAM's mask if it is mostly sky coloured and agrees with the region, and adds same coloured cells level with the sky to catch gaps between branches. A region full of holes (a crowd out of focus) is rejected, and so is a pale one that reaches little of the top edge unless there is clear blue (an indoor wall).

*Rejected: a semantic segmentation model.* It would know a sky from a wall, but the small ones with a sky class are trained on ADE20K, whose terms are for research, and it would be another download for one menu item.

### Face aware liquify

`vellum-ai/src/faces.rs` (YuNet for boxes, 2DFAN-4 for 68 points), `vellum-image/src/face.rs` (the warp), `service/face.rs`, window `ui/src/workspaces/image/liquify/`.

Each slider is one or two soft edged ovals that grow, shift or turn, placed by the face's points along its own axes. Their weight `(1 - d²)²` is flat at the centre and the rim, and the strengths are picked so that all sliders at full together never fold the picture (a test checks the whole face).

The brush mesh and the slider offsets are kept apart (`Live.warp` and `Live.face`) and added for the preview and on OK, so moving a slider back to zero is exact, brushes and sliders mix in any order, and the freeze mask covers both. The result commits as the same `image.warp.mesh` step as any liquify, so replaying it needs no model. Faces are remembered by the stamp of the layer's pixels, so Restore all and reopening do not run the models again.

### Known limits

- A pale indoor wall across the top, or a grey overcast sky broken by buildings, can be judged wrongly.
- The brush measures its radius on the mesh before the face sliders, so with a strong slider it sits a few pixels off what is shown.
- Saving a fixed batch result overwrites that result file, also if something else replaced it since.
- After a crash, a restored fix tab saves like any new picture and no longer updates the batch result.

## 30. Object remover, upscale, restore faces and reduce noise

Step 7e. Crates: `vellum-ai` (`repair.rs`, `tiles.rs`), `vellum-image` (`removal.rs`, `restore.rs`, `repair.rs`, `upscale.rs`, `service/repair.rs`, `service/upscale.rs`). Window: `ui/src/workspaces/image/repair/` and `ui/src/workspaces/tools/Upscale.tsx`.

```
 marks or selection ── Hole ── windows ── LaMa, one 512 window after another ──┐
 FaceFinder (7d) ── each face turned upright ── GFPGAN ── oval, own light ─────┼── AddRepair: a new layer
 picture ── tiles ── Real-ESRGAN General, 4x, averaged back to 1x ─────────────┘
 every pixel layer ── tiles ── Real-ESRGAN, 4x or averaged to 2x ── rows ── Upscale: the whole document
```

`PhotoRepair` is the trait the image crate asks (`hole_filler`, `face_restorer`, `enlarge`); `AiService` implements it and tests use one without models.

### Repairs are layers

Remove object, Restore faces and Reduce noise never change the photo. Each adds a layer (`image.repair.add`) that can be faded, masked, deleted or undone.

- **What a repair sees** is the active layer and everything under it, as one picture (`repair::under`). So a second removal sees the first one, and a title above the photo is not drawn into the fill.
- **Where it lands** is right above that layer, or above the layers clipped to it, since a layer put between would take the clipping over.
- **A change under it while the model worked** makes the job refuse, like the other AI tools. A change above does not matter. Two removals can run at once for the same reason: both land above the same photo.
- A selection limits Reduce noise and picks which faces to restore.
- Reduce noise lands at 80 percent opacity, because the model is strong and a little of the photo's grain looks better than none.

### The object remover (`removal.rs`)

LaMa takes 512 by 512 pixels and nothing else, so the work is choosing what to show it.

- **The hole** is what was marked plus 4 to 24 pixels around it, because a brush seldom reaches the very edge of a thing and what is left would be drawn on. The fill is solid over the marks and fades out in that rim.
- **Windows.** Marks near each other form a group. A group that fits in half a window is filled at full size. A bigger one is seen shrunk, with as much around it as it is wide. A long thin one (a wire, a crack) is walked along at full size, as long as no window is more than 35 percent hole; each window fills only its middle, and the next one builds on it.
- Past the edge of the picture the model sees a mirror image.
- The model takes about 7 seconds to open and 3 to 4 to run, so `AiService` keeps it open for three minutes after the last stroke (about 0.9 GB), then closes it.

*Rejected: always shrinking the whole hole into one window.* Simple, but a wire across a 12 megapixel photo becomes six pixels wide and its fill a blurry stripe.

### Upscaling in tiles

- **Never the whole picture.** `Tiling::Always` starts at tiles of 256 pixels. The 4x answer to a 12 megapixel photo needs tens of gigabytes in one go, and on Linux the system may kill the app rather than refuse the memory. 256 is also the quickest size per pixel on a processor.
- **Overlap of 24 pixels, faded.** What the models draw near a tile's edge differs from what they would draw with more to see, by about 0.005 at the edge itself and a third of that 24 pixels in. Two neighbouring tiles' weights add up to one, so the edge itself counts for next to nothing. A test runs the real model tiled and whole: they differ by 0.0005 on average, an eighth of one step of an 8 bit channel, and by under five steps at the worst pixel. On a real 4x upscale of 12 megapixels, neighbouring pixels differ no more at tile borders than anywhere else.
- **Rows leave as they are done.** The stitcher holds one tile's height of output and hands finished rows to a sink, so the answer is only in memory as the layer's own tiles.
- **2x is the 4x answer averaged**, and Reduce noise is the 4x answer averaged back to the photo's size. The registry has no 2x model, and the averaging keeps the cleaning up.
- **The document grows as a whole.** The model redraws every pixel layer; masks, text, shapes, guides and smart objects go through Image size in the same step. Smart objects are therefore scaled the plain way until they are rasterized.
- **See through layers:** the model knows no transparency, so hidden pixels take the colours beside them and the alpha is scaled the plain way. In 32 bit documents what is brighter than white is scaled the plain way too and added back.

`Cmd::ahead` now also keeps cutouts in step for edits that move the canvas, which Upscale is the first to need.

### Restoring faces (`restore.rs`)

7d's `FaceFinder` gives 68 points; five of them (eyes, nose, corners of the mouth) fix the turn, scale and place that bring a face to where GFPGAN expects it. What comes back is laid over an oval around brows, cheeks and chin, without the hair and background it only guesses at. GFPGAN changes the light a little, which would show as a patch, so wide soft tones come from the photo and detail from the model.

### How long it takes

`cargo run --release -p vellum-image --example repair_photo`, on a 12 megapixel photo (4000 by 3000), 4 shared cores of a cloud Xeon, ONNX Runtime 1.29 on the processor, models already downloaded, session opening included. No graphics card was available, so there are no numbers for one.

| | time |
|---|---|
| Remove a small object, first stroke (opens the model) | 11 to 14 s |
| Remove a small object, the next stroke | 4 s |
| Remove something 600 pixels long, first stroke | 17 s |
| Remove a person 1500 pixels tall, first stroke | 12 s |
| Remove a wire across the whole photo, first stroke | 49 s |
| Restore one face, finding it included | 3 s |
| Reduce noise | 124 to 135 s |
| Upscale 2x, Faster | 141 s |
| Upscale 4x, Faster | 136 s |
| Upscale 4x, Best detail | 1832 s (30 and a half minutes) |

2x and 4x take the same time, since the model always makes 4x. The machine is a shared cloud one, so a run can be a tenth faster or slower.

### Known limits

- Only the processor was tried. CUDA, DirectML and Core ML were not.
- LaMa's fill of a big hole is made at 512 pixels and enlarged, so it is softer than the photo around it.
- GFPGAN draws 512 pixels per face. A face bigger than that in the photo gets softer, not sharper; lower the layer's opacity or skip it.
- YuNet looks at the whole picture at 640 pixels, so very small faces in a big group photo are missed. Crop to them first.
- On a picture with nothing behind it, a repair makes half see through edges a little more solid, because it is a layer on top.
- A recorded repair or upscale cannot replay on its own, because commands do not run models.

## 31. Colourise, portrait blur, sky replacement and reading text

Step 7f. Crates: `vellum-ai` (`colour.rs`, `lab.rs`, `depth.rs`, `ocr.rs`), `vellum-gpu` (`nodes/depth_blur.rs`), `vellum-image` (`colourise.rs`, `portrait.rs`, `sky_replace.rs`, `service/`). Window: `ui/src/workspaces/image/{portrait,sky,ocr}/`.

```
 picture ── grey 512 square ── DDColor or DeOldify ── a and b ── the photo's own lightness ── AddRepair: a Color layer
 smart object pixels ── Depth Anything ── fit to edges ── kept on the object ── effect.depth_blur, a smart filter
 select sky (7d), fixed as a quick mask ── picture ── curves layer + group (sky mask) holding a smart object
 picture or selection ── PP-OCR finder ── boxes ── each line straightened ── PP-OCR reader ── text in the job result
```

### Colourise

A fourth `Repair` (section 30), so it sees the active layer and what is under it and lands on a new layer. Only the model's colour is used: the answer is Lab a and b on a small square, stretched back and joined with each pixel's own lightness, and the layer's blend mode is Color, so later tone edits under it still show. A selection limits where the colour goes, while the model still sees the whole picture.

### Portrait blur

- **A smart filter.** `image.smart.depth_blur` turns a pixel layer into a smart object if needed and adds `effect.depth_blur` in one step. The depth map is grey, in the smart object's own pixels (`SmartObject.depth`), saved with the file, and placed by the same transform as the pixels, so moving or scaling the object keeps them lined up. Replacing the contents with a different size drops it, and the panel makes a new one.
- **Not in the filter gallery,** because it means nothing without a depth map.
- **Where the focus starts.** Otsu splits the depths into near and far. The focus is the middle of the near group and the sharp range is wide enough to take in nearly all of it. Starting on the nearest pixels instead left the heads of seated people soft.
- **Blur weights.** A sample counts only if it would reach the pixel. What is behind or level reaches no further than the pixel's own blur, so a sharp subject gets no halo. What is in front reaches as far as its own blur and lies over the pixel by the share of the disc it covers, so a blurred foreground has a soft edge. 24 points look for such things, then 80 make the blur. Colour and depth are read from the same pixel, or the subject's colour leaks across the edge.
- **Focus by clicking** is `image.smart.depth_focus`: it reads the depth under the point and stores it as a parameter, so rendering needs no lookup and the step undoes like any other.

*Rejected: blurring the pixels once into a new layer.* Simpler, but the focus and amount could then never change.

### Sky replacement

`image.sky.replace` takes whatever is selected, so the sky can be found by Select sky and then fixed by hand before anything is made. It adds, above the active layer, a curves layer at 60 percent and a group masked to the sky holding the new sky as a smart object. The mask is on the group so the sky can be moved inside it while the edge stays put. The curves only need to suit the ground, because the group covers the old sky. Matching is ours (`sky_replace::gains`): per channel, the new sky's share of its own brightness over the old one's, kept within 1.4 either way, times the change in brightness raised to 0.35, as a middle point on each curve. The command reads the picture file itself when replayed, so it can be part of a macro, unlike the steps that run a model.

### Reading text

PP-OCRv5. The finder sees the picture at 1600 pixels at most. 2048 read the same words from a 12 megapixel page, took half as long again and needed 1.2 GB more memory. Its patches become boxes (smallest turned rectangle, grown by area over outline), each line is straightened to 48 pixels high and read, and lines at about the same height are joined into one row. With a selection, only the area around it is read and only lines centred in it are kept, which also gives the reader a closer look. Nothing in the document changes.

### How long it takes

`cargo run --release -p vellum-image --example smart_photo`, 12 megapixel photos, 4 shared cores of a cloud Xeon at 2.1 GHz, ONNX Runtime 1.29 on the processor, models already downloaded, session opening included. No graphics card was available, so there are no numbers for one.

| | time |
|---|---|
| Colourise, DDColor | 6 to 9 s |
| Colourise, bolder (DeOldify) | 3 to 4 s |
| Portrait blur, depth and adding the filter | 2 s |
| Drawing the blur at full size (48 pixel radius), as an export does | 9 to 10 s |
| Replace sky: finding it (Select sky) | 2.4 s |
| Replace sky: swapping and matching | 0.5 s |
| Read text, a page of seven lines | 9 s |

The process peaked at 3.1 GB for the two colourisers in turn, 0.7 GB for portrait blur, 1.3 GB for the sky and 2.2 GB for reading text.

### Memory in the running app

Found while trying every phase 7 tool in one sitting: Remove background and Select subject with BiRefNet peak between 9 and 11 GB of resident memory, and the app settles at about 2.5 GB afterwards (it does not keep growing over repeated runs). With seven documents and quick tools open on a 15 GB machine, a batch then had the system kill the app; crash recovery brought every document back, portrait blur and new sky included. The model alone peaks at 9.1 GB in Python (7.4 for Lite); turning off ONNX Runtime's memory arena only brings it to 7.8 and costs a fifth more time, so it was left on. Picking Lite or refusing to start when memory is short is a choice for later.

### Known limits

- Only the processor was tried. CUDA, DirectML and Core ML were not.
- The colourisers choose colour at 512 (DeOldify 256) pixels, so colour can bleed a little over a fine edge.
- Depth is a guess from one picture: glass, mirrors and thin wires can land at the wrong distance. The blur's radius does not follow Image size, like other smart filters.
- The sharp range is around one depth, so two subjects at very different distances cannot both be sharp.
- Select sky can take only part of a sky with a strong colour gradient (7d), which is what painting the mask is for.
- Matching moves colour and brightness only, not the direction of the light or reflections in water.
- The reader takes left to right Latin text. Handwriting and curved text read poorly, and very small print in a big photo needs a selection around it.

## 32. Timeline model

Crate: `crates/vellum-timeline`. Step 8a. The data model, every edit to it, and saving; no playback and no window yet.

```
 Project ── media: files, by path
         └─ sequences ── settings: size, frame rate, sample rate, colour
                      ├─ video tracks, bottom to top ─┐
                      ├─ audio tracks                 ├─ clips, in order, never overlapping
                      └─ markers                      └─ transitions, over the cuts
 Clip ── start, duration      where it sits on the sequence
      ├─ head                 what its own clock reads there
      ├─ source, origin       a file, a sequence or nothing (adjustment layer), and where the clock reads zero
      ├─ speed                a fraction, and backwards or not
      ├─ params               position, opacity, volume ... each fixed or keyframed
      └─ effects              render nodes with params of their own

 time.rs, timecode.rs   exact time          commands/   every change, as a vellum-core command
 keyframe.rs            animated values     check.rs    the rules, run after every command
 model.rs, params.rs    the tree above      format.rs   .vellum files      service.rs   the app
```

### Time

**A position is a whole number of ticks, 705,600,000 to the second.** The plan asked for rational time. This is rational time with one denominator for everything, chosen so that every frame edge and every sample is a whole number of ticks: 24, 25, 30, 48, 50, 60, 90, 100, 120, 144 and 240 frames a second, all of them slowed by 1000/1001 where that exists, and 8 to 192 kHz. (The unit is known: Facebook published it as the "flick" for this purpose.) Adding, subtracting and comparing are plain integer operations that never round.

Why not a numerator and a denominator per value:

- Denominators grow. Mixing a 29.97 sequence, 44.1 kHz sound and a clip stretched by 977/1201 multiplies them, and after a few such edits a 64 bit fraction overflows. Then you either round after all, at a moment nobody chose, or fail an edit.
- The window has to do the same maths for snapping, dragging and hit testing. JavaScript has no fractions and only 53 exact bits, and comparing two fractions multiplies them. Ticks are ordinary numbers there, exact up to 147 days. `MAX_TIME` is 100 days so nothing gets near.
- Ticks sort, hash and compare without thinking, in Rust, in JSON and in SQL.

True fractions are kept where they belong: `FrameRate` (30000/1001), and `Ratio` for speeds.

**Rounding happens in few places, always by the same rules** (the list is at the top of `time.rs`): the frame on screen is the one that started last (floor); an edit snaps to the nearest frame, half way going later; a clip is as many whole frames as fit in its source (floor); a range holds the samples whose instant lies in it (ceil at both ends). The last one is why sound needs no grid of its own: at 29.97 a frame is 1601.6 samples at 48 kHz, so cuts fall between samples, and this rule still hands every sample to exactly one clip.

**Odd rates.** Files come at any rate (phones and screen recorders write things like 2983/100). Their frame times are worked out from the frame number each time and rounded to the nearest tick, so they are off by half a tick at most, never drift, and convert back to the same frame. A *sequence* may only have a rate that divides the tick, so that all its frames are equally long and moving a clip can never change its length. `FrameRate::nearest_exact` picks the rate for a sequence made from an odd file.

**Drop frame timecode** is only a way to write a frame number (`timecode.rs`). Nothing is stored in it. Labels that drop frame leaves out are accepted when typed and mean the next real one.

### A clip has a clock of its own

`start` and `duration` place a clip on the sequence. `head` is what the clip's own clock (its *content time*) reads at `start`. The clock runs at the sequence's pace. Keyframes are on it, and `origin` is the moment of the source where it reads zero, so the source at content time `u` is `origin + u x speed`, or minus when it plays backwards.

The point is that **trimming and splitting only touch `start`, `duration` and `head`**. The obvious model stores the in point and moves it by `trimmed x speed`, which is not a whole number of ticks at 137 percent. Rounding it shifts the rest of the clip by part of a tick, and where the exact position is a frame edge that shows the wrong frame, once per split. Storing it as a fraction brings the growing denominators back. With the clock, both halves of a split evaluate the same expression as before the split, so they show the same frames and the same keyframed values, bit for bit, and trimming away and back restores the clip exactly. Keyframes need no rewriting either.

- **Source frames are always the right ones.** `source_time` rounds down to a tick (or to just before it when playing backwards, since the moment then belongs to the frame that ends there). Frame edges are whole ticks, so that never crosses one. A test compares it with the exact fractions a few ticks either side of every edge.
- **Keyframes stay on the clip's time, not the source's.** They do not stretch when the speed changes, they work on a freeze frame and on things without a source, and a fade at the start of a clip stays there when the clip is slipped. Data that belongs to source frames, such as tracking in 9g, should be stored against `source_time` instead.
- **Changing the speed** (`Clip::retime`) keeps the part of the source that is used, winds the clock back to zero and shifts the keyframes to match. It is the only operation that has to.
- **Speed zero is a freeze frame**, not a special kind of clip.
- **Speed ramps (9c)** should be another field on `Speed`. `source_time`, `source_span`, `content_limits` and `retime` are the only functions that know how speed works.

### Tracks, transitions, links, nesting

- **Clips on a track never overlap.** A transition does not overlap them either: it sits over the cut and says how much of it lies before and after. The outgoing clip plays on past its end and the incoming one starts early, using source the cut hides. This keeps "what is at this time" a binary search, and removing a transition gives back the plain cut. It needs spare source on both sides; a command that asks for more gets a shorter one, and is refused with an explanation when there is none.
- **Transitions are settled after every edit** in one place (`Project::settle`): one whose clips no longer touch goes, one with too little left is shortened. No command has to think about them, except that splitting a clip hands its outgoing transition to the second half.
- **Linked clips share a `LinkId`.** Commands take the linked ones along unless `alone` is set (Alt in the window). A split links the pieces after the cut to each other, so both halves of a shot keep their own sound.
- **Everything goes over what is there.** Adding and moving clear their range first (`carve`), as Premiere's overwrite does. Insert and ripple are 9a's and can be built from `carve`, `lift` and moves. A command that would touch a locked track, also through a link, is refused rather than done by half.
- **A nested sequence is a clip source**, live. It has a beginning but no end: it can get shorter while another sequence uses it, and shows nothing past its last clip. A sequence can never contain itself, at any depth.
- **The frame rate of a sequence is fixed once there are clips on its video tracks.** Changing it would move every cut to the nearest new frame, and shots away from their sound. Nesting the sequence in a new one with the other rate converts it without touching a cut, and the message says so. Size, colour and sample rate can change at any time.
- **Colour:** a sequence has a working space (linear by default, as section 24 decided for video) and an output space (Rec.709 by default). Input transforms per clip come in 10d.

### Parameters and keyframes

`Animated<V>` is a value that is fixed or follows keyframes, for any type that can be mixed (`Animatable`). Clips, effects and transitions hold `Animated<ParamValue>`, the render engine's own parameter type, so `values_at(params, content_time)` gives exactly what a node takes and the engine still never hears about time (section 24). Phase 12 can animate its own types, such as shape paths, by implementing one function.

- **Only changed parameters are stored.** Ranges, defaults and names come from the `ParamSpec`s: the render node's for effects and transitions, `VIDEO_PARAMS` and `AUDIO_PARAMS` for what every clip has. The panel in 9b can build itself from them. An effect this version does not know (a plugin, a newer Vellum) keeps its settings and is skipped.
- **The easing belongs to the segment after a keyframe**: linear, hold, or a cubic bezier on progress, like CSS. The handles' times are kept within the segment, so time never runs backwards; their values may overshoot. Easing progress rather than values is what lets one curve serve a number, a colour or a position. The price is that a segment between two equal values cannot bulge; add a keyframe in between.
- Values with nothing between them (switches, choices, gradients with a different number of stops) hold until the next keyframe.
- `ParamOwner` addresses anything with parameters by its own id. Tracks and sequences can join it when the mixer (11d) and the timeline grade (10a) need them.

### Commands and undo

About 35 commands under `timeline.*` (`commands/`). As in the image editor, an `Edit` holds what the user wanted and one wrapper does the rest: it keeps the project before and after, runs the edit, settles transitions, **checks every rule**, and puts the project back if anything failed. So no command can leave a project that breaks a rule, whatever parameters a macro or a plugin sends, and none of them has undo code.

- **Snapshots are cheap because everything is shared.** Sequences, tracks and single clips sit behind `Arc`s. Changing one clip copies that clip and the list it is in. Playback (8b) should take a `Project::clone` through `DocumentManager::read` and work from that without holding the documents lock, and 8c can tell what an edit changed with `Arc::ptr_eq`.
- **Ids come from one counter for the whole project**, are never reused, and replaying the same commands gives the same ids.
- **Only sliders merge** (`timeline.param.set`, `timeline.keyframe.set`). Moving and trimming do not: a move clears what it lands on, so running a drag as fifty commands would eat every clip it passed. The window should draw a drag itself and send one command when it ends. `trim_room` tells it how far an edge can go.

Measured with `cargo run --release -p vellum-timeline --example bench_edits`, 10,000 clips on ten tracks, each with an effect and two keyframes, in the usual 4 core container:

| | median |
|---|---|
| Trim one clip | 2.4 ms |
| Move a clip to another track | 3.0 ms |
| Drag a slider, per command | 3.0 ms |
| of which checking every rule | 1.4 ms |
| Copy the project | under 1 µs |
| State as JSON, for autosave and the window | 116 ms |
| Save | 63 ms (21 MB) |
| Open | 56 ms |

### Files

- **The container is shared now.** `vellum-core/src/bundle.rs` reads and writes `.vellum` zips and unzipped folders for every kind of project; the image editor's own code for that moved there with the same layout. Kinds of project are told apart by `kind` in the manifest. A crate claims its kind with `AppServices::set_project_opener`, and opening reads only as far as that field to choose.
- **A timeline project is only a manifest** (`kind`, `format`, `project`). Media stays where it is, named by its full path and, in files, by its way from the project's folder, so a project that moves together with its media finds it again. What is missing keeps its path for relinking.
- **`format` goes up only when an older Vellum would misread a file.** New fields need a serde default and nothing else. A newer format is refused with a message, a file that breaks a rule is refused with the rule.
- **Edits made during a save stay unsaved.** `DocumentManager::begin_save` closes the current history step and returns it with the copy to write; `finish_save` marks that step as the saved one. The image editor still marks whatever is current when its save ends, so an edit made in that moment counts as saved; it should move to these.

### Testing

- Time: published frame lengths and drop frame labels, round trips for every rate at random positions and one tick either side, samples shared out exactly over random cuts at every pair of rates, ffprobe's rounded seconds landing on the right frame.
- The clip clock against exact fractions; limits exactly as wide as the source.
- Every command through a real history from its JSON record, with what it refuses.
- Every rule with a project that breaks it.
- Sixty runs of 150 random commands each: after every one the rules hold (checked twice, once by a separate check written with whole number fractions), a refusal leaves the project untouched, and undo, redo and jumps restore every state exactly.
- The tests were tried against ten deliberate mistakes in the code, and all are caught.

### Alternatives considered

- *Frame numbers as positions*, as Resolve does. Simple, but sound could only be cut on frames, and nesting or mixing rates needs a second system.
- *Premiere's tick* (254,016,000,000 a second). It covers more rates, but runs out of exact JavaScript numbers after ten hours.
- *Floating point seconds.* 29.97 cannot be written exactly, and equal positions stop being equal after a few edits.
- *Clips that overlap where a transition is*, as Final Cut's early versions did. Every lookup, trim and collision then has two answers.
- *Undo by inverse commands.* Less memory for tiny edits, but a wrong inverse is a silent corruption, and carving, links and transitions make them hard to get right.
- *Checking only what changed.* Not needed at the sizes measured, and a check that is told what to look at can be told wrong.

### Known limits

- Nothing in the window makes or shows a timeline yet. `TimelineService` is wired into the app, so projects autosave, recover, save and open, but a timeline document shows the placeholder view, whose notes box does not work on it, until 8b.
- The window reads a document as one JSON value (`get_document`) after each change. With thousands of clips that is megabytes; 8e should send only what changed. Autosave makes the same value while it holds the documents lock, about a tenth of a second at 10,000 clips; writing the project as a state file (section 14) from a clone would take that out of the lock.
- A media item has one length. A file whose sound outlasts its picture is as long as its picture.
- `ffprobe`'s times come rounded to a microsecond. 8b's frame index should read time stamps as whole numbers in the file's own time base (`Time::from_base`) and find frames with them.
- Left for the steps that need them, as fields with defaults: bins (8d), in and out points (8d, 8f), sync lock and track targeting (9a), track effects and mixer settings (11d).
