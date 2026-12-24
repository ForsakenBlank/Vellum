// a stand in for the rust side, so the real ui can run in a plain browser under playwright.
//
// it installs the globals @tauri-apps/api talks to (window.__TAURI_INTERNALS__) and answers
// the same ipc commands as apps/desktop/src/ipc.rs, using real data rust generated
// (e2e/fixtures/backend.json and src/bindings/fileKinds.json). its state lives in
// localStorage, so reloading the page is a restart: without a clean exit first, the next
// load finds the autosaved session and offers to restore it, like after a crash.
//
// the function is turned into a string and run inside the page, so it must not use
// anything from outside its own body.

export interface FakeOptions {
  fixture: unknown;
  /** the image editor's node catalogue, written by a rust test */
  catalogue: unknown;
  fileKinds: unknown;
  windowLabel: string;
}

export function installFakeBackend({ fixture, catalogue, fileKinds, windowLabel }: FakeOptions) {
  type Json = Record<string, unknown>;
  interface Step {
    title: string;
    notes: string;
    name: string;
    kind: string;
    /** quick tool sessions keep their files and options in each step */
    inputs?: string[];
    options?: Json;
  }
  interface Doc {
    id: string;
    path: string | null;
    kind: string | null;
    workspace: string;
    tool: string | null;
    inputs: string[];
    window: string;
    steps: Step[];
    at: number;
    saved: number;
    sealed: boolean;
    /** the picture of an image document, in the shape of rust's ImageState */
    image?: Json;
    /** set on an "edit contents" document: the smart object saving it updates */
    contentsOf?: { doc: string; layer: number };
  }
  interface Session {
    cleanExit: boolean;
    savedAtMs: number;
    documents: Doc[];
  }
  interface State {
    settings: Json;
    recent: Json[];
    session: Session;
    nextDoc: number;
  }

  const data = fixture as {
    commands: Json[];
    keymaps: Record<string, { bindings: Record<string, string[]>; conflicts: unknown[] }>;
    settings: Json;
  };
  const kinds = fileKinds as { kind: string; workspace: string; extensions: string[] }[];
  const KEY = "vellum.fake";
  const runnable = new Set([
    "export_to_size",
    "video_to_gif",
    "gif_tools",
    "convert",
    "remove_background",
    "upscale",
  ]);
  const rustCommands = new Set([
    "edit.undo",
    "edit.redo",
    "file.save",
    "view.theme.dark",
    "view.theme.light",
    "view.theme.high_contrast",
    "view.compact.toggle",
    "view.reduced_motion.toggle",
    "view.zoom.in",
    "view.zoom.out",
    "view.zoom.reset",
    "jobs.clear_finished",
    "recent.clear",
    "notifications.mark_read",
    "notifications.clear",
  ]);

  const load = (): State | null => {
    try {
      const raw = localStorage.getItem(KEY);
      return raw ? (JSON.parse(raw) as State) : null;
    } catch {
      return null;
    }
  };
  const previous = load();
  // whatever the last page load left behind is what a crash or quit would leave
  const leftover = previous && previous.session.documents.length > 0 ? previous.session : null;
  const state: State = {
    settings: previous?.settings ?? structuredClone(data.settings),
    recent: previous?.recent ?? [],
    session: { cleanExit: false, savedAtMs: Date.now(), documents: [] },
    nextDoc: previous?.nextDoc ?? 1,
  };
  let pending: Session | null = leftover;
  const persist = () => {
    const stored: State = { ...state, session: pending ?? state.session };
    // the old session stays stored until the user decides, like the recovery folders
    if (pending && state.session.documents.length > 0) stored.session = state.session;
    localStorage.setItem(KEY, JSON.stringify(stored));
  };
  persist();

  // callbacks and event listeners, the way tauri's ipc keeps them
  const callbacks = new Map<number, (value: unknown) => void>();
  const listeners = new Map<string, { id: number; handler: number }[]>();
  let nextCallback = 1;
  let nextListener = 1;

  const emit = (event: string, payload: unknown) => {
    for (const { id, handler } of listeners.get(event) ?? []) {
      callbacks.get(handler)?.({ event, id, payload });
    }
  };

  const mergePatch = (target: unknown, patch: unknown): unknown => {
    if (typeof patch !== "object" || patch === null || Array.isArray(patch)) return patch;
    const out: Json =
      typeof target === "object" && target !== null && !Array.isArray(target)
        ? { ...(target as Json) }
        : {};
    for (const [key, value] of Object.entries(patch as Json)) {
      if (value === null) Reflect.deleteProperty(out, key);
      else out[key] = mergePatch(out[key], value);
    }
    return out;
  };

  // tool options keep null as a value, unlike settings patches
  const mergeOptions = (target: unknown, patch: unknown): unknown => {
    if (typeof patch !== "object" || patch === null || Array.isArray(patch)) return patch;
    if (typeof target !== "object" || target === null || Array.isArray(target)) return patch;
    const out: Json = { ...(target as Json) };
    for (const [key, value] of Object.entries(patch as Json)) {
      out[key] = key in out ? mergeOptions(out[key], value) : value;
    }
    return out;
  };

  // jobs the fake runs: they start, report progress, then finish with a tool result
  const jobs = new Map<number, Json>();
  let nextJob = 1;
  let revision = 1;
  const jobUpdate = (job: Json) => {
    job.revision = revision++;
    jobs.set(job.id as number, job);
    emit("job:changed", { type: "updated", job: structuredClone(job) });
  };
  const fakeResult = (doc: Doc, path: string) => {
    const options = current(doc).options ?? {};
    const name = fileName(path);
    const stem = name.includes(".") ? name.slice(0, name.lastIndexOf(".")) : name;
    const dir = path.slice(0, path.length - name.length);
    const ext = name.split(".").pop() ?? "";
    switch (doc.tool) {
      case "export_to_size": {
        const target = (options.target as { amount: number; unit: string } | null) ?? {
          amount: 10,
          unit: "MB",
        };
        return {
          path: `${dir}${stem} (${String(target.amount)} ${target.unit}).${ext}`,
          bytes: 9_412_000,
          sourceBytes: 48_200_000,
          targetBytes: 9_700_000,
          changes: ["Scaled down from 1920×1080 to 1280×720 so it stays sharp at this size."],
          notes: [],
        };
      }
      case "video_to_gif":
        return {
          path: `${dir}${stem}.gif`,
          bytes: 3_100_000,
          sourceBytes: 48_200_000,
          targetBytes: null,
          changes: [],
          notes: [
            "As an MP4 this would be about 0.6 MB instead of 3.1 MB, at full size and frame rate. Discord and most chats play MP4s just like GIFs.",
          ],
        };
      case "remove_background":
        return {
          path: `${dir}${stem} (cutout).png`,
          bytes: 640_000,
          sourceBytes: 2_000_000,
          targetBytes: null,
          changes: [],
          notes: [],
          editable: `/data/batch/${stem}.vellum`,
        };
      case "upscale":
        return {
          path: `${dir}${stem} (2x).${ext}`,
          bytes: 5_200_000,
          sourceBytes: 2_000_000,
          targetBytes: null,
          changes: ["8000 by 6000 pixels"],
          notes: [],
        };
      default:
        return {
          path: `${dir}${stem} (2).${ext}`,
          bytes: 1_000_000,
          sourceBytes: 2_000_000,
          targetBytes: null,
          changes: [],
          notes: [],
        };
    }
  };
  const runTool = (doc: Doc) => {
    const all = current(doc).inputs ?? [];
    if (all.length === 0)
      throw new Error("Add a file first. Drop one on the window or use Add files.");
    // joining makes one job for the whole list, like rust
    const joins = doc.tool === "convert" && current(doc).options?.action === "merge";
    const inputs = joins ? all.slice(0, 1) : all;
    return inputs.map((path) => {
      const id = nextJob++;
      const job: Json = {
        id,
        title: `${toolTitle(doc.tool ?? "")} ${fileName(path)}`,
        resource: "cpu",
        priority: "normal",
        state: "running",
        progress: 0.4,
        message: "Encoding (pass 2 of 2)",
        etaSecs: 3,
        elapsedSecs: 1,
        attempt: 0,
        maxRetries: 0,
        background: false,
        owner: doc.id,
        subject: path,
        error: null,
        result: null,
        createdAtMs: Date.now(),
        revision: 0,
      };
      jobUpdate(job);
      // finishes when the test says so, so it can look at the running state first
      fake.pendingJobs.push(() => {
        jobUpdate({
          ...job,
          state: "completed",
          progress: 1,
          message: null,
          etaSecs: null,
          result: { source: path, alreadyFits: false, folder: false, ...fakeResult(doc, path) },
        });
      });
      return id;
    });
  };

  const look = () => state.settings.appearance as Json;
  const shortcuts = () =>
    state.settings.shortcuts as { preset: string; overrides: Record<string, string[]> };
  const keymap = () => {
    const base = data.keymaps[shortcuts().preset] ?? data.keymaps.vellum;
    const bindings: Record<string, string[]> = { ...(base?.bindings ?? {}) };
    for (const [kind, chords] of Object.entries(shortcuts().overrides)) {
      if (chords.length > 0) bindings[kind] = chords;
      else Reflect.deleteProperty(bindings, kind);
    }
    return { preset: shortcuts().preset, bindings, conflicts: [] };
  };

  const setSettings = (next: unknown) => {
    const before = JSON.stringify(state.settings.shortcuts);
    state.settings = next as Json;
    persist();
    emit("settings:changed", { settings: state.settings });
    if (JSON.stringify(state.settings.shortcuts) !== before) emit("keymap:changed", keymap());
  };

  const docs = () => state.session.documents;
  const findDoc = (id: unknown) => {
    const doc = docs().find((d) => d.id === id);
    if (!doc) throw new Error("that document is no longer open");
    return doc;
  };
  const current = (doc: Doc) => doc.steps[doc.at] as Step;
  const fileName = (path: string) => path.split(/[\\/]/).pop() ?? path;
  const kindOf = (path: string) => {
    const name = fileName(path);
    const ext = name.includes(".") ? (name.split(".").pop() ?? "").toLowerCase() : "";
    return kinds.find((k) => k.extensions.includes(ext));
  };
  const info = (doc: Doc) => ({
    id: doc.id,
    title: current(doc).title || (doc.path ? fileName(doc.path) : "Untitled"),
    path: doc.path,
    kind: doc.kind,
    workspace: doc.workspace,
    tool: doc.tool,
    inputs: doc.tool ? (current(doc).inputs ?? doc.inputs) : doc.inputs,
    window: doc.window,
    dirty: doc.at !== doc.saved,
    docType: doc.image
      ? "image"
      : doc.tool && runnable.has(doc.tool)
        ? "quick_tool"
        : "placeholder",
  });
  const summary = (doc: Doc) => ({
    canUndo: doc.at > 0,
    canRedo: doc.at < doc.steps.length - 1,
    undoName: doc.at > 0 ? current(doc).name : null,
    redoName: doc.steps[doc.at + 1]?.name ?? null,
    dirty: doc.at !== doc.saved,
  });
  const changed = (doc?: Doc) => {
    state.session.savedAtMs = Date.now();
    persist();
    emit("autosave:changed", { savedAtMs: Date.now(), error: null });
    if (doc) emit("history:changed", { document: doc.id, summary: summary(doc) });
    emit("documents:changed", { documents: docs().map(info) });
  };

  const newDoc = (fields: Partial<Doc>, title: string, notes = "", dirty = false): Doc => {
    const doc: Doc = {
      id: `doc-${state.nextDoc++}`,
      path: null,
      kind: null,
      workspace: "quick-tools",
      tool: null,
      inputs: [],
      window: "main",
      steps: [{ title, notes, name: "Start", kind: "", inputs: fields.inputs ?? [], options: {} }],
      at: 0,
      saved: dirty ? -1 : 0,
      sealed: true,
      ...fields,
    };
    docs().push(doc);
    return doc;
  };

  const toolTitle = (tool: string) =>
    (data.commands.find((c) => c.kind === `tool.${tool}`)?.title as string | undefined) ?? tool;

  const remember = (paths: string[]) => {
    for (const path of paths.filter((p) => kindOf(p))) {
      const pinned = state.recent.some((f) => f.path === path && f.pinned === true);
      state.recent = [
        {
          path,
          name: fileName(path),
          kind: kindOf(path)?.kind ?? null,
          openedAtMs: Date.now(),
          sizeBytes: 1234,
          pinned,
        },
        ...state.recent.filter((f) => f.path !== path),
      ];
    }
    persist();
    emit("recent:changed", { settings: { files: state.recent } });
  };

  const openFiles = (paths: string[], tool: string | null, window: string) => {
    const opened: unknown[] = [];
    const skipped: unknown[] = [];
    if (tool) {
      const title =
        paths.length === 1 ? `${toolTitle(tool)}: ${fileName(paths[0] ?? "")}` : toolTitle(tool);
      const kind = paths.map(kindOf).find(Boolean)?.kind ?? null;
      opened.push(info(newDoc({ tool, inputs: paths, window, kind }, title)));
    } else {
      for (const path of paths) {
        const row = kindOf(path);
        if (!row) {
          const name = fileName(path);
          const ext = name.includes(".")
            ? `.${name.split(".").pop() ?? ""} files`
            : "files without an extension";
          skipped.push({ path, reason: `Vellum cannot open ${ext} yet.` });
          continue;
        }
        const existing = docs().find((d) => d.path === path && !d.tool);
        if (existing) {
          opened.push(info(existing));
          continue;
        }
        if (fake.openPictures && row.workspace === "image") {
          opened.push(info(makeImageDoc(fileName(path), window, { path, kind: row.kind })));
          continue;
        }
        opened.push(
          info(newDoc({ path, kind: row.kind, workspace: row.workspace, window }, fileName(path))),
        );
      }
    }
    changed();
    remember(paths);
    return { opened, skipped };
  };

  const execute = (doc: Doc, record: Json) => {
    const params = record.params as Json;
    const now = current(doc);
    if (record.kind === "document.rename") {
      const title = String(params.title).trim();
      if (!title) throw new Error("a document needs a name");
      doc.steps = doc.steps.slice(0, doc.at + 1);
      doc.steps.push({ ...now, title, name: `Rename to "${title}"`, kind: "document.rename" });
      doc.at++;
      doc.sealed = false;
    } else if (record.kind === "document.edit_notes") {
      const notes = String(params.notes);
      const merge =
        !doc.sealed &&
        now.kind === "document.edit_notes" &&
        doc.at === doc.steps.length - 1 &&
        doc.at !== doc.saved;
      if (merge) {
        doc.steps[doc.at] = { ...now, notes };
      } else {
        doc.steps = doc.steps.slice(0, doc.at + 1);
        doc.steps.push({ ...now, notes, name: "Edit notes", kind: "document.edit_notes" });
        doc.at++;
      }
      doc.sealed = false;
    } else if (record.kind === "tool.set_options") {
      const patch = params.patch as Json;
      const keys = JSON.stringify(Object.keys(patch).sort());
      const merge =
        !doc.sealed &&
        now.kind === `tool.set_options:${keys}` &&
        doc.at === doc.steps.length - 1 &&
        doc.at !== doc.saved;
      const options = mergeOptions(now.options ?? {}, patch) as Json;
      const name =
        Object.keys(patch).length === 1
          ? `Change ${Object.keys(patch)[0] ?? ""}`
          : "Change options";
      if (merge) {
        doc.steps[doc.at] = { ...now, options };
      } else {
        doc.steps = doc.steps.slice(0, doc.at + 1);
        doc.steps.push({ ...now, options, name, kind: `tool.set_options:${keys}` });
        doc.at++;
      }
      doc.sealed = false;
    } else if (record.kind === "tool.rename_files") {
      const renames = params.renames as { from: string; to: string }[];
      const inputs = (now.inputs ?? []).map((p) => renames.find((r) => r.from === p)?.to ?? p);
      doc.steps = doc.steps.slice(0, doc.at + 1);
      doc.steps.push({
        ...now,
        inputs,
        name: renames.length === 1 ? "Rename a file" : `Rename ${String(renames.length)} files`,
        kind: record.kind,
      });
      doc.at++;
      doc.sealed = true;
    } else if (record.kind === "tool.add_inputs" || record.kind === "tool.remove_inputs") {
      const paths = params.paths as string[];
      const before = now.inputs ?? [];
      const adding = record.kind === "tool.add_inputs";
      const inputs = adding
        ? [...before, ...paths.filter((p) => !before.includes(p))]
        : before.filter((p) => !paths.includes(p));
      if (inputs.length === before.length) throw new Error("nothing changed");
      const count = Math.abs(inputs.length - before.length);
      doc.steps = doc.steps.slice(0, doc.at + 1);
      doc.steps.push({
        ...now,
        inputs,
        name: `${adding ? "Add" : "Remove"} ${count === 1 ? "a file" : `${String(count)} files`}`,
        kind: record.kind,
      });
      doc.at++;
      doc.sealed = true;
    } else {
      throw new Error(`no command is registered as \`${String(record.kind)}\``);
    }
    changed(doc);
  };

  // undo and redo bring back the picture as it was at that step
  const restoreImage = (doc: Doc) => {
    const kept = current(doc).options?.image;
    if (doc.image && kept) doc.image = structuredClone(kept) as Json;
  };

  const zoomSteps = [0.75, 0.85, 0.9, 1, 1.1, 1.25, 1.5, 1.75, 2];

  const runCommand = (record: Json, document: string | null) => {
    const kind = String(record.kind);
    if (!data.commands.some((c) => c.kind === kind))
      throw new Error(`no command is registered as \`${kind}\``);
    if (!rustCommands.has(kind)) return { uiActions: [record], message: null };
    const doc = docs().find((d) => d.id === document);
    const patchLook = (fields: Json) => {
      setSettings(mergePatch(state.settings, { appearance: fields }));
    };
    switch (kind) {
      case "edit.undo":
        if (!doc || doc.at === 0) return { uiActions: [], message: "Nothing to undo" };
        doc.at--;
        doc.sealed = true;
        restoreImage(doc);
        changed(doc);
        break;
      case "edit.redo":
        if (!doc || doc.at >= doc.steps.length - 1)
          return { uiActions: [], message: "Nothing to redo" };
        doc.at++;
        doc.sealed = true;
        restoreImage(doc);
        changed(doc);
        break;
      case "file.save":
        if (!doc) return { uiActions: [], message: "Open a document to save it" };
        if (doc.contentsOf) {
          const parent = docs().find((d) => d.id === doc.contentsOf?.doc);
          if (!parent) throw new Error("The document these contents came from is closed.");
          imageHandlers()["image_command"]?.({
            document: parent.id,
            record: { kind: "image.smart.replace", params: { id: doc.contentsOf.layer } },
          });
        }
        doc.saved = doc.at;
        doc.sealed = true;
        changed(doc);
        break;
      case "view.theme.dark":
        patchLook({ theme: "dark" });
        break;
      case "view.theme.light":
        patchLook({ theme: "light" });
        break;
      case "view.theme.high_contrast":
        patchLook({ theme: "high-contrast" });
        break;
      case "view.compact.toggle":
        patchLook({ compact: look().compact !== true });
        break;
      case "view.reduced_motion.toggle":
        patchLook({ reducedMotion: look().reducedMotion !== true });
        break;
      case "view.zoom.in":
      case "view.zoom.out":
      case "view.zoom.reset": {
        const scale = Number(look().uiScale);
        const next =
          kind === "view.zoom.reset"
            ? 1
            : kind === "view.zoom.in"
              ? (zoomSteps.find((s) => s > scale + 0.001) ?? scale)
              : ([...zoomSteps].reverse().find((s) => s < scale - 0.001) ?? scale);
        patchLook({ uiScale: next });
        break;
      }
      case "recent.clear":
        state.recent = state.recent.filter((f) => f.pinned === true);
        persist();
        emit("recent:changed", { settings: { files: state.recent } });
        break;
      default:
        break;
    }
    return { uiActions: [], message: null };
  };

  const recoveryOffer = () =>
    pending
      ? {
          reason: pending.cleanExit ? "unsavedAtExit" : "crash",
          savedAtMs: pending.savedAtMs,
          documents: pending.documents.map((d) => ({
            title: info(d).title,
            path: d.path,
            workspace: d.workspace,
            dirty: d.at !== d.saved,
          })),
        }
      : null;

  // what rust reports for a phone video, so the info panel can be tested without ffmpeg
  const sampleVideo = (path: string) => ({
    path,
    name: path.split("/").pop() ?? path,
    kind: "video",
    format: "MP4 / QuickTime",
    sizeBytes: 48_200_000,
    modifiedMs: 1_763_000_000_000,
    width: 1080,
    height: 1920,
    durationSecs: 21.4,
    bitRate: 18_000_000,
    video: {
      codec: "hevc",
      codecName: "H.265 / HEVC (High Efficiency Video Coding)",
      profile: "Main 10",
      pixelFormat: "yuv420p10le",
      bitDepth: 10,
      codedWidth: 1920,
      codedHeight: 1080,
      frameRate: 30000 / 1001,
      frameRateText: "30000/1001",
      variableFrameRate: true,
      frameCount: 641,
      bitRate: 17_700_000,
      rotation: 90,
      color: { space: "bt2020nc", primaries: "bt2020", transfer: "arib-std-b67", range: "tv" },
      hdr: { format: "hlg", masteringDisplay: null, maxCll: null, maxFall: null },
    },
    audio: [
      {
        codec: "aac",
        codecName: "AAC (Advanced Audio Coding)",
        channels: 2,
        channelLayout: "stereo",
        sampleRate: 48000,
        bitRate: 192_000,
        language: null,
        title: null,
      },
    ],
    subtitles: [],
    image: null,
    chapters: 0,
    tags: [
      { group: "File", key: "com.apple.quicktime.make", value: "Apple" },
      {
        group: "File",
        key: "com.apple.quicktime.location.ISO6709",
        value: "+51.5072-000.1276+011.000/",
      },
      { group: "Video", key: "handler_name", value: "Core Media Video" },
    ],
    hasLocation: true,
  });

  const noPreview = (args: Json, kind: string) => ({
    source: String(args.path),
    kind,
    state: { state: "ready", file: null, meta: null },
  });

  // a stand in for crates/vellum-gpu/src/view.rs: the same tile choice and binary frames,
  // with a procedural picture instead of a render graph
  const VIEW_W = 6000;
  const VIEW_H = 4000;
  const TILE = 256;
  interface FakeView {
    centerX: number;
    centerY: number;
    zoom: number;
    rotation: number;
    flipX: boolean;
    width: number;
    height: number;
  }
  const views = new Map<string, Set<string>>();
  const atLevel = (n: number, level: number) => Math.ceil(n / 2 ** level);
  const viewLevel = (zoom: number) =>
    zoom >= 1 || zoom <= 0 ? 0 : Math.min(24, Math.floor(Math.log2(1 / zoom)));
  const overview = () => {
    let level = 0;
    while (Math.max(atLevel(VIEW_W, level), atLevel(VIEW_H, level)) > 1024) level++;
    return level;
  };
  const visible = (v: FakeView) => {
    const r = (v.rotation * Math.PI) / 180;
    const [s, c] = [Math.sin(r), Math.cos(r)];
    const pts = [
      [0, 0],
      [v.width, 0],
      [0, v.height],
      [v.width, v.height],
    ].map(([sx = 0, sy = 0]) => {
      const px = sx - v.width / 2;
      const py = sy - v.height / 2;
      return [
        v.centerX + ((px * c + py * s) / v.zoom) * (v.flipX ? -1 : 1),
        v.centerY + (-px * s + py * c) / v.zoom,
      ];
    });
    const xs = pts.map((p) => p[0] ?? 0);
    const ys = pts.map((p) => p[1] ?? 0);
    return [Math.min(...xs), Math.min(...ys), Math.max(...xs), Math.max(...ys)];
  };
  const tilesIn = (box: number[], level: number) => {
    const [x0 = 0, y0 = 0, x1 = 0, y1 = 0] = box.map((v) => v / 2 ** level);
    const out: [number, number, number][] = [];
    const cols = Math.ceil(atLevel(VIEW_W, level) / TILE);
    const rows = Math.ceil(atLevel(VIEW_H, level) / TILE);
    for (
      let row = Math.max(0, Math.floor(y0 / TILE));
      row <= Math.min(rows - 1, Math.floor(y1 / TILE));
      row++
    ) {
      for (
        let col = Math.max(0, Math.floor(x0 / TILE));
        col <= Math.min(cols - 1, Math.floor(x1 / TILE));
        col++
      ) {
        out.push([level, col, row]);
      }
    }
    return out;
  };
  // how the remove background mode shows a document, and whether its layer has a mask. the
  // subject the pretend model finds is an ellipse in the middle.
  const cutoutShown = new Map<string, { layer: number; view: string }>();
  const cutoutLook = (id: string) => {
    const shown = cutoutShown.get(id);
    const layers = (docs().find((d) => d.id === id)?.image as { layers: Json[] } | undefined)
      ?.layers;
    const masked = layers?.some((l) => l.mask !== null) === true;
    return masked ? (shown?.view ?? "result") : null;
  };
  const redraw = (id: string) => {
    views.get(id)?.clear();
    emit("image:changed", { document: id, width: VIEW_W, height: VIEW_H });
  };
  const tilePixels = (level: number, col: number, row: number, look: string | null) => {
    const lw = atLevel(VIEW_W, level);
    const lh = atLevel(VIEW_H, level);
    const x0 = Math.max(0, col * TILE - 1);
    const y0 = Math.max(0, row * TILE - 1);
    const x1 = Math.min(lw, col * TILE + TILE + 1);
    const y1 = Math.min(lh, row * TILE + TILE + 1);
    const w = x1 - x0;
    const h = y1 - y0;
    const px = new Uint8Array(w * h * 4);
    const s = 2 ** level;
    for (let y = 0; y < h; y++) {
      for (let x = 0; x < w; x++) {
        const dx = (x0 + x) * s;
        const dy = (y0 + y) * s;
        const ring = Math.sin(Math.hypot(dx - VIEW_W / 2, dy - VIEW_H / 2) * 0.02) * 0.5 + 0.5;
        const line = dx % 500 < s * 2 || dy % 500 < s * 2 ? 1 : 0;
        const i = (y * w + x) * 4;
        px[i] = line ? 255 : Math.round((dx / VIEW_W) * 255);
        px[i + 1] = line ? 255 : Math.round(ring * 200);
        px[i + 2] = line ? 255 : Math.round((dy / VIEW_H) * 255);
        px[i + 3] = 255;
        if (look === null || look === "original") continue;
        const inside = Math.hypot((dx - VIEW_W / 2) / 1100, (dy - VIEW_H / 2) / 1500) < 1;
        if (inside) continue;
        if (look === "overlay") {
          px[i] = Math.round((px[i] ?? 0) * 0.4 + 153);
          px[i + 1] = Math.round((px[i + 1] ?? 0) * 0.4 + 15);
          px[i + 2] = Math.round((px[i + 2] ?? 0) * 0.4 + 38);
        } else if (look === "color") {
          px.set([26, 166, 89, 255], i);
        } else px.fill(0, i, i + 4);
      }
    }
    return { x: x0, y: y0, w, h, px };
  };
  const viewFrame = (args: Json) => {
    const id = String(args.document);
    const sent = views.get(id);
    if (!sent) throw new Error("that picture is not open");
    if (args.reset) sent.clear();
    for (const t of args.evicted as { level: number; col: number; row: number }[]) {
      sent.delete(`${String(t.level)}/${String(t.col)}/${String(t.row)}`);
    }
    const v = args.view as FakeView;
    const look = cutoutLook(id);
    const over = overview();
    const level = Math.min(viewLevel(v.zoom), over);
    const wanted = tilesIn([0, 0, VIEW_W, VIEW_H], over);
    if (level !== over) {
      const [bx0 = 0, by0 = 0, bx1 = 0, by1 = 0] = visible(v);
      const pad = TILE * 2 ** level;
      wanted.push(...tilesIn([bx0 - pad, by0 - pad, bx1 + pad, by1 + pad], level));
    }
    const missing = wanted.filter(
      ([l, c, r]) => !sent.has(`${String(l)}/${String(c)}/${String(r)}`),
    );
    const now = missing.slice(0, 24);
    const tiles = now.map(([l, c, r]) => ({ id: [l, c, r], ...tilePixels(l, c, r, look) }));
    const size = 20 + tiles.reduce((n, t) => n + 28 + t.px.byteLength, 0);
    const buffer = new ArrayBuffer(size);
    const view = new DataView(buffer);
    [86, 84, 76, 49].forEach((b, i) => {
      view.setUint8(i, b);
    });
    view.setUint32(4, tiles.length, true);
    view.setUint32(8, 0, true);
    view.setUint32(12, missing.length - now.length, true);
    view.setUint32(16, level, true);
    let at = 20;
    for (const t of tiles) {
      const [l = 0, c = 0, r = 0] = t.id;
      sent.add(`${String(l)}/${String(c)}/${String(r)}`);
      for (const [k, value] of [l, c, r, t.x, t.y, t.w, t.h].entries()) {
        view.setInt32(at + k * 4, value, true);
      }
      at += 28;
      new Uint8Array(buffer, at, t.px.byteLength).set(t.px);
      at += t.px.byteLength;
    }
    return buffer;
  };

  // where a shape layer draws, from its anchors and boxes; near enough for the window
  type FakeShape = { items: { geometry: Json }[] };
  const shapeBounds = (shape: FakeShape) => {
    const pts: number[][] = [];
    const walk = (v: unknown) => {
      if (Array.isArray(v) && v.length === 2 && v.every((n) => typeof n === "number")) {
        pts.push(v);
      } else if (Array.isArray(v)) v.forEach(walk);
      else if (v && typeof v === "object") {
        const g = v as Json;
        if (typeof g.x === "number" && typeof g.w === "number") {
          pts.push([g.x, g.y as number], [g.x + g.w, (g.y as number) + (g.h as number)]);
        }
        if (typeof g.cx === "number" && typeof g.radius === "number") {
          const r = g.radius;
          pts.push([g.cx - r, (g.cy as number) - r], [g.cx + r, (g.cy as number) + r]);
        }
        Object.values(g).forEach(walk);
      }
    };
    walk(shape.items.map((i) => i.geometry));
    if (pts.length === 0) return { x: 0, y: 0, w: 0, h: 0 };
    const xs = pts.map((p) => p[0] ?? 0);
    const ys = pts.map((p) => p[1] ?? 0);
    const x = Math.floor(Math.min(...xs));
    const y = Math.floor(Math.min(...ys));
    return { x, y, w: Math.ceil(Math.max(...xs)) - x, h: Math.ceil(Math.max(...ys)) - y };
  };

  // a small image editor: one white layer, adjustment layers that can be added and
  // changed, and the same history steps rust would make. enough to drive the panels.
  const imageLayer = (id: number, name: string, extra: Json = {}): Json => ({
    id,
    name,
    visible: true,
    opacity: 1,
    fill: 1,
    blend: "normal",
    passThrough: false,
    locks: { transparency: false, pixels: false, position: false, all: false },
    label: "none",
    clipped: false,
    origin: null,
    group: false,
    expanded: true,
    children: [],
    pixels: null,
    mask: null,
    bounds: { x: 0, y: 0, w: VIEW_W, h: VIEW_H },
    adjustment: null,
    fillLayer: null,
    smart: null,
    text: null,
    shape: null,
    vectorMask: null,
    style: null,
    artboard: null,
    ...extra,
  });
  /** a job the test finishes, after which `change` lands on the picture as one step */
  const aiJob = (
    args: Json,
    title: string,
    change: (image: { layers: Json[]; nextId: number; width: number; height: number }) => void,
  ) => {
    const doc = findDoc(args.document);
    const id = nextJob++;
    const job: Json = {
      id,
      title,
      resource: "cpu",
      priority: "normal",
      state: "running",
      progress: 0.25,
      message: "Part 3 of 12",
      etaSecs: null,
      elapsedSecs: 1,
      attempt: 0,
      maxRetries: 0,
      background: false,
      owner: doc.id,
      subject: null,
      error: null,
      result: null,
      revision: 0,
    };
    jobUpdate(job);
    fake.pendingJobs.push(() => {
      if (jobs.get(id)?.state !== "running") return;
      const image = structuredClone(doc.image) as Parameters<typeof change>[0];
      change(image);
      imageStep(doc, title, "image.repair.add", image);
      redraw(doc.id);
      jobUpdate({ ...job, state: "completed", progress: 1, message: null });
    });
    return id;
  };
  const imageStep = (doc: Doc, name: string, kind: string, state: Json, slider = false) => {
    const now = current(doc);
    const merge =
      !doc.sealed &&
      (kind === "image.adjustment.set" ||
        (kind === "image.cutout.set" && slider) ||
        kind === "image.text.set" ||
        (kind === "image.smart.filter.set" && slider)) &&
      now.kind === kind &&
      doc.at === doc.steps.length - 1;
    doc.image = state;
    if (merge) {
      doc.steps[doc.at] = { ...now, name };
    } else {
      doc.steps = doc.steps.slice(0, doc.at + 1);
      doc.steps.push({ ...now, name, kind, options: { image: structuredClone(state) } });
      doc.at++;
    }
    doc.sealed = false;
    changed(doc);
  };
  const makeImageDoc = (title: string, window: string, extra: Partial<Doc> = {}): Doc => {
    const doc = newDoc({ workspace: "image", window, ...extra }, title);
    doc.image = {
      kind: "image",
      format: 1,
      title,
      width: VIEW_W,
      height: VIEW_H,
      depth: "u8",
      resolution: 72,
      profile: null,
      profileFile: null,
      layers: [imageLayer(1, "Background")],
      active: 1,
      target: "pixels",
      selection: null,
      selectionBounds: null,
      lastSelection: null,
      channels: [],
      quickMask: false,
      guides: [],
      paths: [],
      nextId: 2,
      loading: null,
    };
    doc.steps[0] = { ...current(doc), options: { image: structuredClone(doc.image) } };
    changed(doc);
    return doc;
  };
  const fakeCutout = (hair: number, decontaminate: number): Json => {
    const file = (name: string) => ({ file: `pixels/${name}.bin`, fill: 0 });
    return {
      raster: file("mask-1"),
      enabled: true,
      linked: true,
      cutout: {
        settings: {
          edge: 0,
          hair,
          decontaminate,
          background: { type: "transparent" },
          shadow: { type: "remove" },
        },
        scale: 1,
        found: file("cutout-found-1"),
        touched: file("cutout-touched-1"),
        kept: file("cutout-kept-1"),
        colors: null,
        shadow: null,
        background: null,
        painted: false,
      },
    };
  };
  const smartState = (extra: Json = {}): Json => ({
    source: { file: "pixels/smart.bin", fill: 0 },
    width: VIEW_W,
    height: VIEW_H,
    transform: [1, 0, 0, 1, 0, 0],
    linked: null,
    filters: [],
    filtersVisible: true,
    filterMask: null,
    nextFilter: 1,
    ...extra,
  });
  type FilterRow = { id: number; entry: string; kind: string; params: Json; visible: boolean };
  const galleryEntry = (id: unknown) =>
    (
      catalogue as { filters: { id: string; title: string; kind: string; params: Json }[] }
    ).filters.find((f) => f.id === id);
  // text, laid out as if every font were monospaced: each character 0.6 of the size wide,
  // carets from a fifth of the size below the baseline to 0.8 above it. enough to drive
  // the type tool's caret, selection and clicks.
  type FakeText = {
    text: string;
    size: number;
    leading: number | null;
    align: string;
    frame: {
      type: string;
      x?: number;
      y?: number;
      path?: { subpaths: { nodes: { at: number[] }[] }[] };
      offset?: number;
    };
  };
  const textLayout = (t: FakeText) => {
    const w = t.size * 0.6;
    const lead = t.leading ?? t.size * 1.2;
    let x0 = t.frame.x ?? 0;
    let y0 = t.frame.y ?? 0;
    if (t.frame.type === "box") y0 += t.size * 0.8;
    if (t.frame.type === "path") {
      const first = t.frame.path?.subpaths[0]?.nodes[0]?.at ?? [0, 0];
      x0 = (first[0] ?? 0) + (t.frame.offset ?? 0);
      y0 = first[1] ?? 0;
    }
    let start = 0;
    const lines = t.text.split("\n").map((para, n) => {
      const width = para.length * w;
      const left = t.align === "center" ? x0 - width / 2 : t.align === "right" ? x0 - width : x0;
      const base = y0 + n * lead;
      const line = {
        start,
        end: start + para.length,
        carets: Array.from({ length: para.length + 1 }, (_, k) => [
          left + k * w,
          base + t.size * 0.2,
          left + k * w,
          base - t.size * 0.8,
        ]),
      };
      start += para.length + 1;
      return line;
    });
    return { lines, missingFont: false };
  };
  const textBounds = (t: FakeText) => {
    const l = textLayout(t);
    const xs = l.lines.flatMap((line) => line.carets.flatMap((c) => [c[0] ?? 0, c[2] ?? 0]));
    const ys = l.lines.flatMap((line) => line.carets.flatMap((c) => [c[1] ?? 0, c[3] ?? 0]));
    const x = Math.floor(Math.min(...xs));
    const y = Math.floor(Math.min(...ys));
    return { x, y, w: Math.ceil(Math.max(...xs)) - x, h: Math.ceil(Math.max(...ys)) - y };
  };
  const textName = (t: FakeText) => t.text.split("\n")[0]?.trim().slice(0, 30) || "Text";
  const fontFamilies = () => [
    {
      name: "Inter",
      styles: [
        { weight: 400, italic: false, name: "Regular" },
        { weight: 700, italic: false, name: "Bold" },
      ],
      axes: [{ tag: "wght", name: "Weight", min: 100, default: 400, max: 900 }],
      features: ["calt", "liga", "smcp", "ss01", "tnum"],
      downloaded: false,
    },
    {
      name: "DejaVu Serif",
      styles: [{ weight: 400, italic: false, name: "Regular" }],
      axes: [],
      features: ["liga"],
      downloaded: false,
    },
    ...fake.downloadedFonts.map((name) => ({
      name,
      styles: [{ weight: 400, italic: false, name: "Regular" }],
      axes: [],
      features: [],
      downloaded: true,
    })),
  ];

  const imageHandlers = (): Record<string, (args: Json) => unknown> => ({
    image_text_layout: (args) => textLayout(args.text as FakeText),
    image_fonts: () => fontFamilies(),
    image_font_previews: (args) =>
      (args.families as string[]).map((family) => ({
        family,
        width: 4,
        height: 2,
        pixels: Array.from({ length: 32 }, () => 255),
      })),
    image_google_fonts: () => [
      { family: "Lobster", category: "Display", variants: ["400"] },
      { family: "Roboto Slab", category: "Serif", variants: ["400", "700"] },
    ],
    image_download_font: (args) => {
      const font = args.font as { family: string };
      fake.downloadedFonts.push(font.family);
      fake.imageCommands.push({ kind: "image_download_font", params: font });
      return 1;
    },
    image_missing_fonts: () => fake.missingFonts,
    // a stand in for the model: the job waits for the test, then a mask lands on the layer
    image_remove_background: (args) => {
      const doc = findDoc(args.document);
      const layers = () => (doc.image as { layers: Json[] }).layers;
      const layer = layers().find((l) => l.id === args.layer) ?? layers()[0];
      if (!layer) throw new Error("Pick the layer with the photo first.");
      const id = nextJob++;
      const job: Json = {
        id,
        title: "Remove background",
        resource: "cpu",
        priority: "normal",
        state: "running",
        progress: 0.35,
        message: "Downloading BiRefNet, only this once",
        etaSecs: null,
        elapsedSecs: 1,
        attempt: 0,
        maxRetries: 0,
        background: false,
        owner: doc.id,
        subject: String(layer.name),
        error: null,
        result: null,
        createdAtMs: Date.now(),
        revision: 0,
      };
      jobUpdate(job);
      fake.cutouts.push({ layer: layer.id, quality: args.quality });
      fake.pendingJobs.push(() => {
        if (jobs.get(id)?.state !== "running") return;
        if (fake.noSubject) {
          jobUpdate({
            ...job,
            state: "failed",
            progress: null,
            message: null,
            error:
              "No clear subject was found in this picture. You can still cut it out by hand with the keep and erase brushes.",
          });
          return;
        }
        const image = structuredClone(doc.image) as { layers: Json[] };
        const target = image.layers.find((l) => l.id === layer.id);
        if (target) target.mask = fakeCutout(0.4, 1);
        imageStep(doc, "Remove background", "image.cutout.remove", image);
        redraw(doc.id);
        jobUpdate({ ...job, state: "completed", progress: 1, message: null });
      });
      return id;
    },
    image_cutout_set: (args) => {
      const doc = findDoc(args.document);
      const image = structuredClone(doc.image) as { layers: Json[]; nextId: number };
      const at = image.layers.findIndex((l) => l.id === args.layer);
      const layer = image.layers[at];
      const cutout = (layer?.mask as { cutout: Json } | null)?.cutout;
      if (!layer || !cutout) throw new Error("Remove the layer's background first.");
      const was = cutout.settings as Json;
      const next = args.settings as Json;
      const moved = Object.keys(next).filter(
        (k) => JSON.stringify(next[k]) !== JSON.stringify(was[k]),
      );
      const names: Record<string, string> = {
        edge: "Edge softness",
        hair: "Hair and fur",
        decontaminate: "Clean edge colours",
        background: "New background",
        shadow: "Subject shadow",
      };
      cutout.settings = next;
      // one layer below holds the new background, like rust's
      const type = (next.background as Json).type;
      const below = image.layers.findIndex((l) => l.id === cutout.background);
      if (type === "transparent") {
        if (below >= 0) image.layers.splice(below, 1);
        cutout.background = null;
      } else if (below < 0) {
        cutout.background = image.nextId++;
        image.layers.splice(at, 0, imageLayer(cutout.background as number, "New background"));
      }
      // picking another kind of background or shadow is a step of its own, as in rust
      const key = moved[0] ?? "";
      const kind = (v: unknown) => (v as Json | null)?.type;
      const same = current(doc).name === names[key] && kind(was[key]) === kind(next[key]);
      imageStep(doc, names[moved[0] ?? ""] ?? "Cutout settings", "image.cutout.set", image, same);
      fake.imageCommands.push({ kind: "image.cutout.set", params: next });
      return null;
    },
    // a stand in for click to select: the job waits for the test, then every spot of the
    // layer holds a square object 800 pixels wide
    image_objects_look: (args) => {
      const doc = findDoc(args.document);
      const about = `${doc.id}:${String(args.layer)}`;
      if (fake.looked.includes(about)) return null;
      const running = fake.looking[about];
      if (running !== undefined && jobs.get(running)?.state === "running") return running;
      if (fake.noAi) throw new Error("The AI tools are off, so objects cannot be found.");
      const id = nextJob++;
      fake.looking[about] = id;
      const job: Json = {
        id,
        title: "Find objects",
        resource: "cpu",
        priority: "normal",
        state: "running",
        progress: 0.5,
        message: "Downloading Segment Anything 2.1 (tiny), only this once",
        etaSecs: null,
        elapsedSecs: 1,
        attempt: 0,
        maxRetries: 0,
        background: false,
        owner: doc.id,
        subject: "Background",
        error: null,
        result: null,
        createdAtMs: Date.now(),
        revision: 0,
      };
      jobUpdate(job);
      fake.pendingJobs.push(() => {
        if (jobs.get(id)?.state !== "running") return;
        fake.looked.push(about);
        jobUpdate({ ...job, state: "completed", progress: 1, message: null });
      });
      return id;
    },
    image_object_outline: (args) => {
      const about = `${findDoc(args.document).id}:${String(args.layer)}`;
      if (!fake.looked.includes(about)) return null;
      const [x, y] = args.at as [number, number];
      fake.hovers.push([x, y]);
      return [
        [
          [x - 400, y - 400],
          [x + 400, y - 400],
          [x + 400, y + 400],
          [x - 400, y + 400],
        ],
      ];
    },
    // select subject and sky run as a job the test finishes, then a selection appears
    image_select_ai: (args) => {
      const doc = findDoc(args.document);
      const title = args.target === "sky" ? "Select sky" : "Select subject";
      const id = nextJob++;
      const job: Json = {
        id,
        title,
        resource: "cpu",
        priority: "normal",
        state: "running",
        progress: null,
        message: "Reading the picture",
        etaSecs: null,
        elapsedSecs: 1,
        attempt: 0,
        maxRetries: 0,
        background: false,
        owner: doc.id,
        subject: null,
        error: null,
        result: null,
        revision: 0,
      };
      jobUpdate(job);
      fake.pendingJobs.push(() => {
        if (jobs.get(id)?.state !== "running") return;
        const image = structuredClone(doc.image) as Json;
        image.selection = { file: "selection.bin", fill: 0 };
        image.selectionBounds = { x: 10, y: 10, w: 100, h: 100 };
        imageStep(doc, title, "image.select.ai", image);
        redraw(doc.id);
        jobUpdate({ ...job, state: "completed", progress: 1, message: null });
      });
      return id;
    },
    // the photo repair tools: a job the test finishes, then a new layer or a bigger picture
    image_remove_object: (args) => {
      fake.removed.push(args.marks as Json[]);
      return aiJob(args, "Remove object", (image) => {
        image.layers.push(imageLayer(image.nextId++, "Removed object 1"));
      });
    },
    image_restore_faces: (args) =>
      aiJob(args, "Restore faces", (image) => {
        image.layers.push(imageLayer(image.nextId++, "Restored faces 1"));
      }),
    image_reduce_noise: (args) =>
      aiJob(args, "Reduce noise", (image) => {
        image.layers.push(imageLayer(image.nextId++, "Reduced noise 1"));
      }),
    image_upscale: (args) =>
      aiJob(args, "Upscale", (image) => {
        image.width *= args.by as number;
        image.height *= args.by as number;
      }),
    image_object_select: (args) => {
      const doc = findDoc(args.document);
      const [x, y] = args.at as [number, number];
      fake.objectClicks.push({ at: [x, y], mode: args.mode });
      const image = structuredClone(doc.image) as Json;
      image.selection = { file: "selection.bin", fill: 0 };
      image.selectionBounds = { x: Math.round(x) - 400, y: Math.round(y) - 400, w: 800, h: 800 };
      imageStep(doc, "Smart select", "image.select.object", image);
      return null;
    },
    image_cutout_object: (args) => {
      const doc = findDoc(args.document);
      fake.objectClicks.push({ at: args.at, keep: args.keep });
      const image = structuredClone(doc.image) as { layers: Json[] };
      const mask = image.layers.find((l) => l.id === args.layer)?.mask as { cutout: Json };
      mask.cutout.painted = true;
      const name = args.keep ? "Keep object" : "Remove object";
      imageStep(doc, name, "image.cutout.object", image);
      return null;
    },
    image_cutout_stroke_begin: (args) => {
      fake.strokes.push({
        settings: { ...(args.brush as Json), cutout: args.layer },
        points: [],
        ended: false,
        cancelled: false,
      });
      return null;
    },
    image_new: (args) => {
      const spec = args.spec as { title: string | null };
      const title = spec.title?.trim() || "Untitled";
      return info(makeImageDoc(title, String(args.window)));
    },
    image_catalogue: () => catalogue,
    image_histogram: () => {
      const bell = (centre: number, spread: number) =>
        Array.from({ length: 256 }, (_, i) =>
          Math.round(1000 * Math.exp(-(((i - centre) / spread) ** 2))),
        );
      return {
        luminosity: bell(110, 50),
        red: bell(140, 45),
        green: bell(110, 55),
        blue: bell(80, 40),
      };
    },
    image_preview: (args) => {
      fake.imagePreviews.push(args.request);
      const id = String(args.document);
      const shown = (args.request as { cutout: { layer: number; view: string } | null }).cutout;
      const before = cutoutShown.get(id);
      if (shown) cutoutShown.set(id, shown);
      else cutoutShown.delete(id);
      if (shown || before) redraw(id);
      return null;
    },
    image_thumbnails: () => new ArrayBuffer(0),
    // brush strokes are recorded, not painted: tests look at what the window sent
    image_stroke_begin: (args) => {
      fake.strokes.push({ settings: args.settings, points: [], ended: false, cancelled: false });
      return null;
    },
    image_stroke: (args) => {
      fake.strokes.at(-1)?.points.push(...(args.points as unknown[]));
      return null;
    },
    image_stroke_end: (args) => {
      const last = fake.strokes.at(-1);
      if (last) last.ended = true;
      const brush = last?.settings as { cutout?: number; keep?: boolean } | undefined;
      if (brush?.cutout !== undefined) {
        const doc = findDoc(args.document);
        const image = structuredClone(doc.image) as { layers: Json[] };
        const mask = image.layers.find((l) => l.id === brush.cutout)?.mask as { cutout: Json };
        mask.cutout.painted = true;
        const name = brush.keep ? "Keep brush" : "Erase brush";
        imageStep(doc, name, "image.cutout.stroke", image);
      }
      return null;
    },
    image_stroke_cancel: () => {
      const last = fake.strokes.at(-1);
      if (last) last.cancelled = true;
      return null;
    },
    // liquify and puppet warp: what the window asked the engine for, in order
    image_warp_begin: (args) => {
      const doc = findDoc(args.document);
      const image = doc.image as { active: number };
      fake.warps.push({ call: "begin", layer: args.layer, density: args.density });
      return args.layer ?? image.active;
    },
    image_find_faces: (args) => {
      const doc = findDoc(args.document);
      const id = nextJob++;
      const job: Json = {
        id,
        title: "Find faces",
        resource: "cpu",
        priority: "normal",
        state: "running",
        progress: null,
        message: "Looking for faces",
        etaSecs: null,
        elapsedSecs: 1,
        attempt: 0,
        maxRetries: 0,
        background: false,
        owner: doc.id,
        subject: null,
        error: null,
        result: null,
        revision: 0,
      };
      jobUpdate(job);
      fake.pendingJobs.push(() => {
        if (jobs.get(id)?.state !== "running") return;
        const faces = [
          [100, 100, 200, 240],
          [500, 120, 180, 220],
        ];
        jobUpdate({ ...job, state: "completed", progress: 1, message: null, result: { faces } });
      });
      return id;
    },
    image_face_shape: (args) => {
      fake.warps.push({ call: "faces", shapes: args.shapes });
      return null;
    },
    image_liquify: (args) => {
      fake.warps.push({ call: "liquify", brush: args.brush, points: args.points });
      return null;
    },
    image_puppet: (args) => {
      fake.warps.push({ call: "puppet", pins: args.pins, rigidity: args.rigidity });
      return null;
    },
    image_warp_end: (args) => {
      const doc = findDoc(args.document);
      fake.warps.push({ call: "end", keep: args.keep, title: args.title });
      if (args.keep) {
        const image = structuredClone(doc.image ?? {});
        imageStep(doc, String(args.title), "image.warp.mesh", image);
      }
      return null;
    },
    image_filter_thumbnails: (args) => {
      // a flat 8 by 8 swatch for each filter, a different grey for each
      const filters = args.filters as { entry: string }[];
      const buffer = new ArrayBuffer(filters.length * (8 + 8 * 8 * 4));
      const view = new DataView(buffer);
      filters.forEach((_, i) => {
        const at = i * (8 + 8 * 8 * 4);
        view.setUint32(at, 8, true);
        view.setUint32(at + 4, 8, true);
        new Uint8Array(buffer, at + 8, 8 * 8 * 4).fill(60 + ((i * 17) % 160));
      });
      fake.thumbnailAsks.push(filters.map((f) => f.entry));
      return buffer;
    },
    image_missing_links: (args) => {
      const doc = findDoc(args.document);
      const layers = ((doc.image as { layers: Json[] } | undefined)?.layers ?? []) as {
        id: number;
        smart: { linked: string | null } | null;
      }[];
      return layers
        .filter((l) => l.smart?.linked && fake.missingFiles.includes(l.smart.linked))
        .map((l) => l.id);
    },
    image_place: (args) => {
      const doc = findDoc(args.document);
      const image = structuredClone(doc.image ?? {}) as {
        layers: Json[];
        active: number;
        nextId: number;
      };
      const path = String(args.path);
      const name = (path.split("/").pop() ?? path).replace(/\.[^.]+$/, "");
      const layer = imageLayer(image.nextId++, name, {
        smart: smartState({ linked: args.linked ? path : null }),
      });
      image.layers.push(layer);
      image.active = layer.id as number;
      imageStep(doc, "Place", "image.smart.place", image);
      fake.imageCommands.push({ kind: "image_place", params: { path, linked: args.linked } });
      return 1;
    },
    image_open_contents: (args) => {
      const parent = findDoc(args.document);
      const layers = (parent.image as { layers: { id: number; name: string }[] }).layers;
      const layer = layers.find((l) => l.id === args.layer);
      if (!layer) throw new Error("That layer is gone.");
      const known = docs().find(
        (d) => d.contentsOf?.doc === parent.id && d.contentsOf.layer === layer.id,
      );
      if (known) return info(known);
      const inner = makeImageDoc(`${layer.name} contents`, String(args.window), {
        contentsOf: { doc: parent.id, layer: layer.id },
      });
      fake.imageCommands.push({
        kind: "image_open_contents",
        params: { document: parent.id, layer: layer.id },
      });
      return info(inner);
    },
    image_command: (args) => {
      const doc = findDoc(args.document);
      const record = args.record as { kind: string; params: Json };
      const image = structuredClone(doc.image ?? {}) as {
        layers: Json[];
        active: number;
        nextId: number;
      };
      const params = record.params;
      const titles = (catalogue as { adjustments: [string, string][] }).adjustments;
      if (record.kind === "image.cutout.start" || record.kind === "image.cutout.clear_paint") {
        const layer = image.layers.find((l) => l.id === params.id);
        if (!layer) throw new Error("That layer is gone.");
        const starting = record.kind === "image.cutout.start";
        if (starting) layer.mask = fakeCutout(0, 0);
        else (layer.mask as { cutout: Json }).cutout.painted = false;
        imageStep(doc, starting ? "Cut out by hand" : "Clear touch ups", record.kind, image);
      } else if (record.kind === "image.adjustment.add") {
        const kind = typeof params.kind === "string" ? params.kind : "effect.curves";
        const title = titles.find(([id]) => id === kind)?.[1] ?? "Adjustment";
        const count = image.layers.filter((l) => String(l.name).startsWith(title)).length + 1;
        const above = image.layers.findIndex((l) => l.id === image.active);
        const layer = imageLayer(image.nextId++, `${title} ${String(count)}`, {
          adjustment: { kind, params: params.params ?? {}, lut: null },
        });
        image.layers.splice(above + 1, 0, layer);
        image.active = layer.id as number;
        imageStep(doc, `New ${title} layer`, record.kind, image);
      } else if (record.kind === "image.adjustment.set") {
        const layer = image.layers.find((l) => l.id === params.id);
        const adjustment = layer?.adjustment as { params: Json } | null | undefined;
        if (!adjustment) throw new Error("That is not an adjustment layer.");
        adjustment.params = params.replace
          ? (params.params as Json)
          : { ...adjustment.params, ...(params.params as Json) };
        imageStep(doc, "Change adjustment", record.kind, image);
      } else if (record.kind === "image.layer.select") {
        image.active = params.id as number;
        (image as unknown as { target: string }).target =
          typeof params.target === "string" ? params.target : "pixels";
        doc.image = image;
        changed(doc);
      } else if (record.kind === "image.layer.props") {
        const layer = image.layers.find((l) => l.id === params.id);
        if (!layer) throw new Error("That layer is gone.");
        Object.assign(layer, { ...params, id: layer.id });
        imageStep(doc, "Change layer", record.kind, image);
      } else if (record.kind === "image.smart.convert") {
        const layer = image.layers.find((l) => l.id === (params.id ?? image.active));
        if (!layer) throw new Error("Pick a layer first.");
        if (layer.smart) throw new Error(`${String(layer.name)} is already a smart object.`);
        layer.smart = smartState();
        imageStep(doc, "Convert to smart object", record.kind, image);
      } else if (record.kind === "image.layer.rasterize") {
        const layer = image.layers.find((l) => l.id === (params.id ?? image.active));
        if (!layer) throw new Error("Pick a layer first.");
        layer.smart = null;
        imageStep(doc, "Rasterize layer", record.kind, image);
      } else if (record.kind === "image.filter.apply" || record.kind === "image.smart.filter.add") {
        const layer = image.layers.find((l) => l.id === (params.id ?? image.active));
        const entry = galleryEntry(params.entry);
        if (!layer || !entry) throw new Error("Vellum has no filter called that.");
        const title = entry.title;
        const object = layer.smart as { filters: FilterRow[]; nextFilter: number } | null;
        if (!object) {
          if (record.kind === "image.smart.filter.add") {
            throw new Error(`${String(layer.name)} is not a smart object. Convert it first.`);
          }
          imageStep(doc, title, record.kind, image);
        } else {
          object.filters.push({
            id: object.nextFilter++,
            entry: entry.id,
            kind: entry.kind,
            params: { ...entry.params, ...(params.params as Json) },
            visible: true,
            opacity: 1,
            blend: "normal",
          } as FilterRow);
          (layer.smart as Json).filterMask ??= { file: "pixels/filter-mask.bin", fill: 1 };
          imageStep(doc, title, record.kind, image);
        }
      } else if (record.kind === "image.smart.filter.set") {
        const layer = image.layers.find((l) => l.id === (params.id ?? image.active));
        const object = layer?.smart as
          (Json & { filters: (FilterRow & Json)[]; filtersVisible: boolean }) | null | undefined;
        if (!object) throw new Error("That layer is not a smart object.");
        if (typeof params.allVisible === "boolean") object.filtersVisible = params.allVisible;
        const at = object.filters.findIndex((f) => f.id === params.filter);
        if (params.filter && at < 0) throw new Error("That filter is gone.");
        let name = "Change smart filter";
        if (at >= 0) {
          const f = object.filters[at] as FilterRow & Json;
          if (params.remove) {
            object.filters.splice(at, 1);
            if (object.filters.length === 0) object.filterMask = null;
            name = "Remove smart filter";
          } else {
            f.params = { ...f.params, ...(params.params as Json | undefined) };
            for (const key of ["visible", "opacity", "blend"]) {
              if (params[key] !== undefined) f[key] = params[key];
            }
            if (typeof params.index === "number") {
              object.filters.splice(at, 1);
              object.filters.splice(Math.min(params.index, object.filters.length), 0, f);
            }
          }
        }
        imageStep(doc, name, record.kind, image, params.opacity !== undefined);
      } else if (record.kind === "image.smart.filter_mask") {
        image.active = (params.id ?? image.active) as number;
        (image as unknown as { target: string }).target = "filterMask";
        doc.image = image;
        changed(doc);
      } else if (record.kind === "image.smart.replace") {
        const layer = image.layers.find((l) => l.id === (params.id ?? image.active));
        const object = layer?.smart as { linked: string | null } | null | undefined;
        if (!object) throw new Error("That layer is not a smart object.");
        if (typeof params.path === "string" && object.linked) object.linked = params.path;
        imageStep(doc, "Replace contents", record.kind, image);
      } else if (record.kind === "image.text.add") {
        const text = params.text as FakeText;
        const above = image.layers.findIndex((l) => l.id === image.active);
        const layer = imageLayer(image.nextId++, textName(text), {
          text,
          bounds: textBounds(text),
        });
        image.layers.splice(above + 1, 0, layer);
        image.active = layer.id as number;
        imageStep(doc, "New text", record.kind, image);
      } else if (record.kind === "image.text.set") {
        const layer = image.layers.find((l) => l.id === (params.id ?? image.active));
        if (!layer?.text) throw new Error("That is not a text layer.");
        const text = params.text as FakeText;
        if (layer.name === textName(layer.text as FakeText)) layer.name = textName(text);
        layer.text = text;
        layer.bounds = textBounds(text);
        imageStep(doc, "Edit text", record.kind, image);
      } else if (record.kind === "image.text.replace_font") {
        for (const l of image.layers) {
          const t = l.text as { font: { family: string } } | null;
          if (t && t.font.family.toLowerCase() === String(params.from).toLowerCase()) {
            t.font.family = (params.to as { family: string }).family;
          }
        }
        fake.missingFonts = fake.missingFonts.filter((f) => f !== params.from);
        imageStep(doc, "Replace font", record.kind, image);
      } else if (record.kind === "image.layer.remove") {
        const ids = (params.ids as number[] | undefined) ?? [image.active];
        image.layers = image.layers.filter((l) => !ids.includes(l.id as number));
        image.active = (image.layers.at(-1)?.id as number | undefined) ?? 0;
        imageStep(doc, "Delete layer", record.kind, image);
      } else if (record.kind === "image.path.save") {
        // the work path, saved paths and ids the window picks, like vector_ops.rs
        const paths = (image as unknown as { paths: Json[] }).paths;
        const work = params.work === true;
        const asked = typeof params.id === "number" && params.id > 0 ? params.id : null;
        const found = paths.find((p) => p.id === asked);
        if (found) {
          found.path = params.path;
          if (typeof params.name === "string") found.name = params.name;
          else if (found.work && !work) found.name = `Path ${String(found.id)}`;
          found.work = work;
        } else {
          const id = asked ?? Math.max(0, ...paths.map((p) => p.id as number)) + 1;
          const kept = work ? paths.filter((p) => !p.work) : paths;
          kept.push({
            id,
            name:
              typeof params.name === "string"
                ? params.name
                : work
                  ? "Work Path"
                  : `Path ${String(id)}`,
            path: params.path,
            work,
          });
          (image as unknown as { paths: Json[] }).paths = kept;
        }
        imageStep(doc, work ? "Work path" : "Save path", record.kind, image);
      } else if (record.kind === "image.path.remove") {
        const holder = image as unknown as { paths: Json[] };
        holder.paths = holder.paths.filter((p) => p.id !== params.id);
        imageStep(doc, "Delete path", record.kind, image);
      } else if (record.kind === "image.shape.add") {
        const shape = params.shape as FakeShape;
        if (shape.items.length === 0) throw new Error("Draw a shape first.");
        const above = image.layers.findIndex((l) => l.id === image.active);
        const id = image.nextId++;
        const name = typeof params.name === "string" ? params.name : `Shape ${String(id)}`;
        const layer = imageLayer(id, name, { shape, bounds: shapeBounds(shape) });
        image.layers.splice(above + 1, 0, layer);
        image.active = id;
        imageStep(doc, "New shape", record.kind, image);
      } else if (record.kind === "image.shape.set") {
        const layer = image.layers.find((l) => l.id === (params.id ?? image.active));
        if (!layer?.shape) throw new Error("That is not a shape layer.");
        layer.shape = params.shape;
        layer.bounds = shapeBounds(params.shape as FakeShape);
        imageStep(doc, "Edit shape", record.kind, image);
      } else if (record.kind === "image.style.set") {
        const ids = (params.ids as number[] | undefined) ?? [image.active];
        for (const layer of image.layers.filter((l) => ids.includes(l.id as number))) {
          if (layer.adjustment) throw new Error("An adjustment layer cannot have a layer style.");
          layer.style = params.style ?? null;
        }
        imageStep(doc, params.paste ? "Paste layer style" : "Layer style", record.kind, image);
      } else if (record.kind === "image.artboard.set") {
        const art = params.artboard as { rect: Json; background: unknown } | null;
        if (params.id === null || params.id === undefined) {
          if (!art) throw new Error("Draw an artboard first.");
          const id = image.nextId++;
          const name = typeof params.name === "string" ? params.name : `Artboard ${String(id)}`;
          image.layers.push(imageLayer(id, name, { group: true, artboard: art, bounds: art.rect }));
          image.active = id;
        } else {
          const layer = image.layers.find((l) => l.id === params.id);
          if (!layer) throw new Error("That artboard is gone.");
          layer.artboard = art;
          if (art) layer.bounds = art.rect;
        }
        imageStep(doc, "Artboard", record.kind, image);
      } else if (record.kind === "image.vector_mask.set") {
        const layer = image.layers.find((l) => l.id === (params.id ?? image.active));
        if (!layer) throw new Error("Pick a layer first.");
        layer.vectorMask = params.mask ?? null;
        imageStep(doc, "Vector mask", record.kind, image);
      } else if (
        record.kind === "image.path.select" ||
        record.kind === "image.path.fill" ||
        record.kind === "image.path.stroke"
      ) {
        const names: Record<string, string> = {
          "image.path.select": "Make selection",
          "image.path.fill": "Fill path",
          "image.path.stroke": "Stroke path",
        };
        imageStep(doc, names[record.kind] ?? "Path", record.kind, image);
      } else if (
        record.kind === "image.retouch.patch" ||
        record.kind === "image.retouch.move" ||
        record.kind === "image.retouch.red_eye" ||
        record.kind === "image.select.shape"
      ) {
        // the pixels are not drawn here; the step is enough for the history and the tests
        const names: Record<string, string> = {
          "image.retouch.patch": "Patch",
          "image.retouch.move": "Content-aware move",
          "image.retouch.red_eye": "Red eye",
          "image.select.shape": "Select",
        };
        imageStep(doc, names[record.kind] ?? "Retouch", record.kind, image);
      } else {
        throw new Error(`the e2e backend does not do ${record.kind}`);
      }
      fake.imageCommands.push({ kind: record.kind, params });
      return null;
    },
  });

  let nextOutputJob = 9000;
  const output = (kind: string, args: Json) => {
    fake.outputs.push({ kind, ...args });
    return nextOutputJob++;
  };
  // two models, one on disk and one not, in the shape of rust's ModelsOverview
  const aiModels: Json[] = [
    {
      id: "birefnet-lite",
      name: "BiRefNet Lite",
      purpose: "Removes backgrounds.",
      task: "removeBackground",
      licence: "MIT",
      licenceUrl: "https://github.com/ZhengPeng7/BiRefNet/blob/main/LICENSE",
      source: "",
      downloadBytes: 224005088,
      diskBytes: 224005088,
      state: { state: "installed" },
    },
    {
      id: "lama",
      name: "LaMa",
      purpose: "Fills in what you paint over.",
      task: "removeObject",
      licence: "Apache-2.0",
      licenceUrl: "https://github.com/advimman/lama/blob/main/LICENSE",
      source: "",
      downloadBytes: 208044816,
      diskBytes: 0,
      state: { state: "notInstalled" },
    },
  ];
  const aiOverview = () => ({
    models: structuredClone(aiModels),
    unknown: [],
    folder: "/fake/ai/models",
    diskBytes: aiModels.reduce((sum, m) => sum + Number(m.diskBytes), 0),
  });

  const handlers: Record<string, (args: Json) => unknown> = {
    app_info: () => ({ version: "0.1.0", settingsPath: "/fake/settings.json", os: "linux" }),
    get_settings: () => state.settings,
    update_settings: (args) => {
      setSettings(mergePatch(state.settings, args.patch));
      return state.settings;
    },
    reset_settings: () => {
      setSettings(structuredClone(data.settings));
      return state.settings;
    },
    list_commands: () => data.commands,
    run_command: (args) =>
      runCommand(args.record as Json, (args.document as string | null) ?? null),
    get_keymap: () => keymap(),
    list_documents: () => docs().map(info),
    open_files: (args) =>
      openFiles(args.paths as string[], (args.tool as string | null) ?? null, String(args.window)),
    close_document: (args) => {
      findDoc(args.id);
      state.session.documents = docs().filter((d) => d.id !== args.id);
      changed();
      return null;
    },
    move_document: (args) => {
      const doc = findDoc(args.id);
      state.session.documents = docs().filter((d) => d !== doc);
      doc.window = String(args.window);
      const index = typeof args.index === "number" ? args.index : docs().length;
      docs().splice(index, 0, doc);
      changed();
      return null;
    },
    tear_off_document: () => {
      throw new Error("tear off needs the desktop app");
    },
    document_command: (args) => {
      execute(findDoc(args.id), args.record as Json);
      return null;
    },
    seal_document: (args) => {
      findDoc(args.id).sealed = true;
      return null;
    },
    get_document: (args) => {
      const doc = findDoc(args.id);
      const step = current(doc);
      if (doc.image) return { info: info(doc), state: doc.image };
      if (doc.tool) {
        return {
          info: info(doc),
          state: { title: step.title, inputs: step.inputs ?? [], options: step.options ?? {} },
        };
      }
      return { info: info(doc), state: { title: step.title, notes: step.notes } };
    },
    document_history: (args) => {
      const doc = findDoc(args.id);
      return {
        root: 0,
        current: doc.at,
        entries: doc.steps.map((step, i) => ({
          id: i,
          parent: i === 0 ? null : i - 1,
          name: step.name,
          kind: step.kind,
          onCurrentPath: i <= doc.at,
        })),
        snapshots: [],
      };
    },
    checkout_history: (args) => {
      const doc = findDoc(args.id);
      doc.at = Number(args.node);
      restoreImage(doc);
      changed(doc);
      return null;
    },
    create_snapshot: () => 1,
    list_recent: () => ({ files: state.recent }),
    pin_recent: (args) => {
      state.recent = state.recent.map((f) =>
        f.path === args.path ? { ...f, pinned: args.pinned } : f,
      );
      persist();
      emit("recent:changed", { settings: { files: state.recent } });
      return null;
    },
    remove_recent: (args) => {
      state.recent = state.recent.filter((f) => f.path !== args.path);
      persist();
      emit("recent:changed", { settings: { files: state.recent } });
      return null;
    },
    recovery_offer: () => recoveryOffer(),
    restore_session: () => {
      const restored = (pending?.documents ?? []).map((d) => {
        const step = current(d);
        return info(
          newDoc(
            { path: d.path, kind: d.kind, workspace: d.workspace, tool: d.tool, inputs: d.inputs },
            step.title,
            step.notes,
            d.at !== d.saved,
          ),
        );
      });
      pending = null;
      changed();
      return restored;
    },
    discard_recovery: () => {
      pending = null;
      persist();
      return null;
    },
    autosave_status: () => ({ savedAtMs: null, error: null }),
    list_notifications: () => ({ items: [], unread: 0 }),
    dismiss_notification: () => null,
    open_result: () => null,
    list_jobs: () => ({ jobs: [...jobs.values()], waiting: [], revision }),
    retry_job: () => null,
    cancel_job: (args) => {
      const job = jobs.get(Number(args.id));
      if (job?.state === "running") jobUpdate({ ...job, state: "cancelled", progress: null });
      return null;
    },
    run_quick_tool: (args) => runTool(findDoc(args.document)),
    image_batch_fix: (args) => {
      const source = String(jobs.get(Number(args.job))?.subject);
      const doc = makeImageDoc(fileName(source), String(args.window), { kind: "image" });
      changed();
      return info(doc);
    },
    size_plan: (args) => ({
      kind: "video",
      goalBytes: 9_700_000,
      sourceBytes: 48_200_000,
      alreadyFits: false,
      summary: `1280×720, 1180 kbps picture, 128 kbps sound. (${
        ((args.options as Json).strategy as string | undefined) ?? ""
      })`,
      video: null,
      problem: null,
    }),
    anim_estimate: (args) => ({
      bytes: 2_400_000,
      width: ((args.options as Json).width as number | null) ?? 1080,
      height: 270,
      seconds: 3,
      frames: 45,
    }),
    gif_frames: () => ({
      info: { width: 200, height: 100, delaysMs: [100, 100, 100, 50], loops: 0 },
      sheet: "/cache/sheet.png",
      columns: 4,
      frameWidth: 144,
      frameHeight: 72,
    }),
    convert_targets: () => ["mp4", "webm", "mkv", "mov", "gif"],
    // a small copy of batch_rename::plan: {name} and {n} only, and "taken" is always taken
    rename_plan: (args) => {
      const pattern = args.pattern as { pattern: string; start: number; digits: number };
      const inputs = current(findDoc(args.document)).inputs ?? [];
      const unknown = /\{(?!name\}|n\}|date\}|folder\}|ext\})([^}]*)\}/.exec(pattern.pattern);
      if (unknown) {
        return {
          rows: inputs.map((p) => ({ from: p, to: p, problem: null })),
          error: `{${unknown[1] ?? ""}} is not a tag. Use {name}, {n}, {date}, {folder} or {ext}.`,
        };
      }
      return {
        rows: inputs.map((from, i) => {
          const slash = from.lastIndexOf("/");
          const dir = from.slice(0, slash + 1);
          const file = from.slice(slash + 1);
          const dot = file.lastIndexOf(".");
          const stem = dot > 0 ? file.slice(0, dot) : file;
          const ext = dot > 0 ? file.slice(dot) : "";
          const n = String(pattern.start + i).padStart(pattern.digits, "0");
          const name = pattern.pattern.replaceAll("{name}", stem).replaceAll("{n}", n);
          return {
            from,
            to: `${dir}${name}${ext}`,
            problem: name === "taken" ? `A file called ${name}${ext} is already there.` : null,
          };
        }),
        error: null,
      };
    },
    media_frame: (args) => `/cache/frame-${String(args.seconds)}.jpg`,
    preview_file: () => null,
    copy_files: (args) => {
      fake.copied = args.paths as string[];
      return null;
    },
    ui_event: () => null,
    // the browser has no ffmpeg or files to read, so media answers "nothing to show"
    media_capabilities: () => ({ ffmpeg: null, hardware: null }),
    probe_media: (args) => {
      const path = String(args.path);
      if (!path.endsWith(".mp4")) throw new Error("the e2e backend can only read mp4 files");
      return sampleVideo(path);
    },
    strip_metadata: () => 900,
    ...imageHandlers(),
    open_view: (args) => {
      const doc = findDoc(args.document);
      if (doc.image) {
        views.set(String(args.document), new Set());
        return { width: VIEW_W, height: VIEW_H, profile: null };
      }
      if (!doc.path || !/\.(png|jpe?g|webp|tiff?)$/i.test(doc.path)) {
        throw new Error("the e2e backend can only show png, jpeg, webp and tiff pictures");
      }
      views.set(String(args.document), new Set());
      return { width: VIEW_W, height: VIEW_H, profile: "Display P3" };
    },
    view_frame: viewFrame,
    close_view: (args) => {
      views.delete(String(args.document));
      return null;
    },
    render_status: () => ({
      backend: "gpu",
      adapter: "Fake adapter",
      software: false,
      note: null,
      gpuCacheBytes: 0,
      cpuCacheBytes: 0,
      recoveries: 0,
    }),
    media_thumbnail: (args) => noPreview(args, "thumbnail"),
    media_filmstrip: (args) => noPreview(args, "filmstrip"),
    media_waveform: (args) => noPreview(args, "waveform"),
    waveform_overview: () => null,
    ai_status: () => ({
      loaded: true,
      library: "/fake/libonnxruntime.so",
      version: "1.22.0",
      devices: ["cuda", "cpu"],
      active: state.settings.ai && (state.settings.ai as Json).provider === "cpu" ? "cpu" : "cuda",
      note: null,
    }),
    ai_models: () => aiOverview(),
    ai_download_model: (args) => {
      const model = aiModels.find((m) => m.id === args.id);
      if (!model) throw new Error(`There is no AI model called "${String(args.id)}".`);
      model.state = { state: "installed" };
      model.diskBytes = model.downloadBytes;
      emit("ai:models", aiOverview());
      return 0;
    },
    ai_delete_model: (args) => {
      const model = aiModels.find((m) => m.id === args.name);
      const freed = model?.diskBytes ?? 0;
      if (model) {
        model.state = { state: "notInstalled" };
        model.diskBytes = 0;
      }
      emit("ai:models", aiOverview());
      return freed;
    },
    media_cache_stats: () => ({ bytes: 0, entries: 0, limitBytes: 2048 * 1024 * 1024, path: "" }),
    clean_media_cache: () => ({ bytes: 0, entries: 0, limitBytes: 2048 * 1024 * 1024, path: "" }),
    "plugin:event|listen": (args) => {
      const id = nextListener++;
      const event = String(args.event);
      listeners.set(event, [
        ...(listeners.get(event) ?? []),
        { id, handler: Number(args.handler) },
      ]);
      return id;
    },
    "plugin:event|unlisten": (args) => {
      const event = String(args.event);
      listeners.set(
        event,
        (listeners.get(event) ?? []).filter((l) => l.id !== args.eventId),
      );
      return null;
    },
    "plugin:dialog|open": () => fake.nextDialog.shift() ?? null,
    "plugin:dialog|save": () => fake.nextSave.shift() ?? null,
    // photoshop files, layers and artboards to files and save for web run as jobs; the fake
    // only records what it was asked to write
    image_save_psd: (args) => output("psd", args),
    image_export_layers: (args) => output("layers", args),
    image_export_artboards: (args) => output("artboards", args),
    image_save_web: (args) => output("web", args),
    // the same binary blob as vellum-image's WebPreview::pack, over a plain picture: the
    // original is a grey ramp and the optimised side is slightly tinted, so panes differ
    image_web_frame: (args) => {
      const options = args.options as {
        format: string;
        quality: number;
        scale: number;
        target: { amount: number; unit: string } | null;
      };
      const view = args.view as { x: number; y: number; w: number; h: number };
      fake.webFrames.push({ options, view });
      const width = Math.max(1, Math.round((VIEW_W * options.scale) / 100));
      const height = Math.max(1, Math.round((VIEW_H * options.scale) / 100));
      const per = options.format === "png" ? 0.5 : options.format === "webp" ? 0.03 : 0.06;
      let bytes = Math.round(width * height * 4 * per * (0.2 + options.quality / 125));
      if (options.target) {
        const unit = options.target.unit === "MiB" ? 1_048_576 : 1_000_000;
        bytes = Math.min(bytes, Math.round(options.target.amount * unit));
      }
      const meta = {
        bytes,
        millis: 42,
        changes: [`Quality ${String(options.quality)} out of 100.`],
        width,
        height,
        view,
      };
      const json = new TextEncoder().encode(JSON.stringify(meta));
      const pixels = view.w * view.h;
      const out = new ArrayBuffer(4 + json.length + pixels * 8);
      new DataView(out).setUint32(0, json.length, true);
      new Uint8Array(out, 4, json.length).set(json);
      const bytesView = new Uint8Array(out);
      const start = 4 + json.length;
      for (let i = 0; i < pixels; i++) {
        const g = 40 + ((i % view.w) * 160) / view.w;
        bytesView.set([g, g, g, 255], start + i * 4);
        bytesView.set([g + 20, g, g - 10, 255], start + (pixels + i) * 4);
      }
      return out;
    },
  };

  const fake = {
    /** paths the next file dialogs return */
    nextDialog: [] as (string[] | null)[],
    /** paths the next save dialogs return */
    nextSave: [] as (string | null)[],
    /** every save for web preview the window asked for */
    webFrames: [] as { options: unknown; view: unknown }[],
    /** opens picture files in the image editor, as the app does, rather than as plain tabs */
    openPictures: false,
    /** the layers remove background was asked to find a subject in */
    cutouts: [] as { layer: unknown; quality: unknown }[],
    /** makes the next searches find nothing */
    noSubject: false,
    /** the layers click to select is ready for, as "document:layer", and jobs looking */
    looked: [] as string[],
    looking: {} as Record<string, number>,
    /** where the window asked what is under the pointer */
    hovers: [] as [number, number][],
    /** the objects clicked, with how smart select or the cutout was to use them */
    objectClicks: [] as Record<string, unknown>[],
    /** the marks of each remove object call */
    removed: [] as Record<string, unknown>[][],
    /** makes looking at a layer fail, as without onnx runtime */
    noAi: false,
    /** the saves and exports the window started: photoshop, layers, artboards, web */
    outputs: [] as Record<string, unknown>[],
    /** jobs waiting for the test to finish them */
    pendingJobs: [] as (() => void)[],
    finishJobs: () => {
      for (const done of fake.pendingJobs.splice(0)) done();
    },
    /** every preview request the window sent */
    imagePreviews: [] as unknown[],
    /** the gallery entries each filter thumbnail request asked for */
    thumbnailAsks: [] as string[][],
    /** linked files that "do not exist", so their smart objects show as missing */
    missingFiles: [] as string[],
    /** every image command the window sent, for tests to look at */
    imageCommands: [] as { kind: string; params: unknown }[],
    /** every brush stroke the window started, with the settings it began with */
    strokes: [] as { settings: unknown; points: unknown[]; ended: boolean; cancelled: boolean }[],
    /** google fonts the type tool downloaded */
    downloadedFonts: [] as string[],
    /** font families the open picture asks for that "are not installed" */
    missingFonts: [] as string[],
    /** the liquify and puppet warp calls, in order */
    warps: [] as Record<string, unknown>[],
    /** what the last "copy as file" put on the clipboard */
    copied: [] as string[],
    emit,
    /** what a clean quit does: the session stays only if something is unsaved */
    cleanExit: () => {
      const dirty = docs().some((d) => d.at !== d.saved);
      state.session.cleanExit = true;
      if (!dirty) state.session.documents = [];
      pending = null;
      persist();
    },
    /** sends the drag and drop events tauri sends, positions in css pixels */
    drag: (phase: "enter" | "over" | "drop" | "leave", paths: string[], x: number, y: number) => {
      const scale = window.devicePixelRatio || 1;
      const position = { x: x * scale, y: y * scale };
      const payload =
        phase === "leave" ? null : phase === "over" ? { position } : { paths, position };
      emit(`tauri://drag-${phase}`, payload);
    },
  };

  const target = window as unknown as Json;
  target.isTauri = true;
  target.__fake = fake;
  target.__TAURI_EVENT_PLUGIN_INTERNALS__ = {
    unregisterListener: (event: string, id: number) => {
      listeners.set(
        event,
        (listeners.get(event) ?? []).filter((l) => l.id !== id),
      );
    },
  };
  target.__TAURI_INTERNALS__ = {
    metadata: {
      currentWindow: { label: windowLabel },
      currentWebview: { windowLabel, label: windowLabel },
    },
    transformCallback: (callback: (value: unknown) => void, once = false) => {
      const id = nextCallback++;
      callbacks.set(id, (value) => {
        if (once) callbacks.delete(id);
        callback(value);
      });
      return id;
    },
    unregisterCallback: (id: number) => callbacks.delete(id),
    convertFileSrc: (path: string) => `data:,${encodeURIComponent(path)}`,
    invoke: (cmd: string, args: Json = {}) => {
      const handler = handlers[cmd];
      if (!handler) return Promise.reject(new Error(`the fake backend has no ${cmd}`));
      try {
        return Promise.resolve(structuredClone(handler(args)));
      } catch (err) {
        // tauri rejects with the plain string rust sent, so the fake does too
        // eslint-disable-next-line @typescript-eslint/prefer-promise-reject-errors
        return Promise.reject(err instanceof Error ? err.message : String(err));
      }
    },
  };
}
