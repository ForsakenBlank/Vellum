import { invoke, isTauri } from "@tauri-apps/api/core";

import type { AiTarget } from "../bindings/AiTarget";
import type { Colouriser } from "../bindings/Colouriser";
import type { OcrLanguage } from "../bindings/OcrLanguage";
import type { RemoveMark } from "../bindings/RemoveMark";
import type { UpscaleModel } from "../bindings/UpscaleModel";
import type { FaceShape } from "../bindings/FaceShape";
import type { FontFamily } from "../bindings/FontFamily";
import type { FontPreview } from "../bindings/FontPreview";
import type { GoogleFont } from "../bindings/GoogleFont";
import type { TextLayer } from "../bindings/TextLayer";
import type { TextLayout } from "../bindings/TextLayout";
import type { CutoutBrush } from "../bindings/CutoutBrush";
import type { CutoutQuality } from "../bindings/CutoutQuality";
import type { CutoutSettings } from "../bindings/CutoutSettings";
import type { AnimEstimate } from "../bindings/AnimEstimate";
import type { AnimOptions } from "../bindings/AnimOptions";
import type { AppInfo } from "../bindings/AppInfo";
import type { AppSettings } from "../bindings/AppSettings";
import type { BrushSettings } from "../bindings/BrushSettings";
import type { LiquifyBrush } from "../bindings/LiquifyBrush";
import type { Pin } from "../bindings/Pin";
import type { AutosaveStatus } from "../bindings/AutosaveStatus";
import type { CacheStats } from "../bindings/CacheStats";
import type { Combine } from "../bindings/Combine";
import type { CommandInfo } from "../bindings/CommandInfo";
import type { CommandOutcome } from "../bindings/CommandOutcome";
import type { ConvertTarget } from "../bindings/ConvertTarget";
import type { DocumentInfo } from "../bindings/DocumentInfo";
import type { ExportOptions } from "../bindings/ExportOptions";
import type { LayerExport } from "../bindings/LayerExport";
import type { WebOptions } from "../bindings/WebOptions";
import type { WebPreview } from "../bindings/WebPreview";
import type { IRect } from "../bindings/IRect";
import type { DocumentState } from "../bindings/DocumentState";
import type { EngineStatus } from "../bindings/EngineStatus";
import type { ModelsOverview } from "../bindings/ModelsOverview";
import type { RuntimeStatus } from "../bindings/RuntimeStatus";
import type { GifFramesView } from "../bindings/GifFramesView";
import type { Histogram } from "../bindings/Histogram";
import type { HistoryView } from "../bindings/HistoryView";
import type { JobId } from "../bindings/JobId";
import type { JobPriority } from "../bindings/JobPriority";
import type { JobResource } from "../bindings/JobResource";
import type { JobsOverview } from "../bindings/JobsOverview";
import type { Keymap } from "../bindings/Keymap";
import type { MediaAsset } from "../bindings/MediaAsset";
import type { MediaCapabilities } from "../bindings/MediaCapabilities";
import type { MediaInfo } from "../bindings/MediaInfo";
import type { LutTable } from "../bindings/LutTable";
import type { NewImage } from "../bindings/NewImage";
import type { NodeCatalogue } from "../bindings/NodeCatalogue";
import type { PreviewRequest } from "../bindings/PreviewRequest";
import type { TransformRequest } from "../bindings/TransformRequest";
import type { TransformTarget } from "../bindings/TransformTarget";
import type { StrokePoint } from "../bindings/StrokePoint";
import type { NodeId } from "../bindings/NodeId";
import type { NotificationsChanged } from "../bindings/NotificationsChanged";
import type { OpenFilesResult } from "../bindings/OpenFilesResult";
import type { RecentFiles } from "../bindings/RecentFiles";
import type { RecoveryOffer } from "../bindings/RecoveryOffer";
import type { RenamePattern } from "../bindings/RenamePattern";
import type { RenamePlan } from "../bindings/RenamePlan";
import type { SizeOptions } from "../bindings/SizeOptions";
import type { SizePlan } from "../bindings/SizePlan";
import type { SnapshotId } from "../bindings/SnapshotId";
import type { ThumbnailRequest } from "../bindings/ThumbnailRequest";
import type { TileId } from "../bindings/TileId";
import type { ViewInfo } from "../bindings/ViewInfo";
import type { ViewState } from "../bindings/ViewState";
import type { WaveformOverview } from "../bindings/WaveformOverview";

/** every field optional, all the way down, for settings patches. arrays are replaced whole. */
export type DeepPartial<T> = {
  [K in keyof T]?: T[K] extends unknown[] ? T[K] : T[K] extends object ? DeepPartial<T[K]> : T[K];
};

/** false in a plain browser or in tests, where there is no rust side to talk to */
export const inDesktopApp = isTauri();

// thin typed wrappers around the rust commands in apps/desktop/src/ipc.rs
export const ipc = {
  appInfo: () => invoke<AppInfo>("app_info"),

  getSettings: () => invoke<AppSettings>("get_settings"),
  updateSettings: (patch: DeepPartial<AppSettings>) =>
    invoke<AppSettings>("update_settings", { patch }),
  resetSettings: () => invoke<AppSettings>("reset_settings"),

  listCommands: () => invoke<CommandInfo[]>("list_commands"),
  runCommand: (kind: string, document: string | null, params: unknown = {}) =>
    invoke<CommandOutcome>("run_command", { record: { kind, params }, document }),
  getKeymap: () => invoke<Keymap>("get_keymap"),

  listDocuments: () => invoke<DocumentInfo[]>("list_documents"),
  openFiles: (paths: string[], tool: string | null, window: string) =>
    invoke<OpenFilesResult>("open_files", { paths, tool, window }),
  closeDocument: (id: string) => invoke<null>("close_document", { id }),
  moveDocument: (id: string, window: string, index: number | null) =>
    invoke<null>("move_document", { id, window, index }),
  tearOffDocument: (id: string) => invoke<string>("tear_off_document", { id }),
  documentCommand: (id: string, kind: string, params: unknown) =>
    invoke<null>("document_command", { id, record: { kind, params } }),
  sealDocument: (id: string) => invoke<null>("seal_document", { id }),
  getDocument: (id: string) => invoke<DocumentState>("get_document", { id }),
  documentHistory: (id: string) => invoke<HistoryView>("document_history", { id }),
  checkoutHistory: (id: string, node: NodeId) => invoke<null>("checkout_history", { id, node }),
  createSnapshot: (id: string, name: string) => invoke<SnapshotId>("create_snapshot", { id, name }),

  listRecent: () => invoke<RecentFiles>("list_recent"),
  pinRecent: (path: string, pinned: boolean) => invoke<null>("pin_recent", { path, pinned }),
  removeRecent: (path: string) => invoke<null>("remove_recent", { path }),

  recoveryOffer: () => invoke<RecoveryOffer | null>("recovery_offer"),
  restoreSession: () => invoke<DocumentInfo[]>("restore_session"),
  discardRecovery: () => invoke<null>("discard_recovery"),
  autosaveStatus: () => invoke<AutosaveStatus>("autosave_status"),

  listNotifications: () => invoke<NotificationsChanged>("list_notifications"),
  dismissNotification: (id: number) => invoke<null>("dismiss_notification", { id }),
  openResult: (path: string, reveal: boolean) => invoke<null>("open_result", { path, reveal }),

  listJobs: () => invoke<JobsOverview>("list_jobs"),
  cancelJob: (id: JobId) => invoke<null>("cancel_job", { id }),
  pauseJob: (id: JobId) => invoke<null>("pause_job", { id }),
  resumeJob: (id: JobId) => invoke<null>("resume_job", { id }),
  retryJob: (id: JobId) => invoke<null>("retry_job", { id }),
  removeJob: (id: JobId) => invoke<null>("remove_job", { id }),
  clearFinishedJobs: () => invoke<null>("clear_finished_jobs"),
  setJobPriority: (id: JobId, priority: JobPriority) =>
    invoke<null>("set_job_priority", { id, priority }),
  moveJob: (id: JobId, before: JobId | null) => invoke<null>("move_job", { id, before }),
  startSampleJob: (seconds: number, resource: JobResource, failFirst: boolean) =>
    invoke<JobId>("start_sample_job", { seconds, resource, failFirst }),

  mediaCapabilities: () => invoke<MediaCapabilities>("media_capabilities"),
  probeMedia: (path: string) => invoke<MediaInfo>("probe_media", { path }),
  mediaThumbnail: (path: string) => invoke<MediaAsset>("media_thumbnail", { path }),
  mediaFilmstrip: (path: string, count: number, height: number) =>
    invoke<MediaAsset>("media_filmstrip", { path, count, height }),
  mediaWaveform: (path: string) => invoke<MediaAsset>("media_waveform", { path }),
  waveformOverview: (path: string, columns: number) =>
    invoke<WaveformOverview | null>("waveform_overview", { path, columns }),
  stripMetadata: (path: string) => invoke<JobId>("strip_metadata", { path }),
  mediaCacheStats: () => invoke<CacheStats>("media_cache_stats"),
  cleanMediaCache: () => invoke<CacheStats>("clean_media_cache"),

  runQuickTool: (document: string) => invoke<JobId[]>("run_quick_tool", { document }),
  sizePlan: (path: string, options: SizeOptions) =>
    invoke<SizePlan>("size_plan", { path, options }),
  animEstimate: (path: string, options: AnimOptions) =>
    invoke<AnimEstimate>("anim_estimate", { path, options }),
  gifFrames: (path: string) => invoke<GifFramesView>("gif_frames", { path }),
  convertTargets: (path: string) => invoke<ConvertTarget[]>("convert_targets", { path }),
  renamePlan: (document: string, pattern: RenamePattern) =>
    invoke<RenamePlan>("rename_plan", { document, pattern }),
  mediaFrame: (path: string, seconds: number, height: number) =>
    invoke<string>("media_frame", { path, seconds, height }),
  previewFile: (path: string) => invoke<null>("preview_file", { path }),
  copyFiles: (paths: string[]) => invoke<null>("copy_files", { paths }),

  // the gpu viewport, apps/desktop/src/render.rs
  openView: (document: string) => invoke<ViewInfo>("open_view", { document }),
  viewFrame: (document: string, view: ViewState, evicted: TileId[], reset: boolean) =>
    invoke<ArrayBuffer>("view_frame", { document, view, evicted, reset }),
  closeView: (document: string) => invoke<null>("close_view", { document }),
  renderStatus: () => invoke<EngineStatus>("render_status"),

  // ai runtime and models, apps/desktop/src/ai.rs
  aiStatus: () => invoke<RuntimeStatus>("ai_status"),
  aiModels: () => invoke<ModelsOverview>("ai_models"),
  aiDownloadModel: (id: string) => invoke<JobId>("ai_download_model", { id }),
  aiDeleteModel: (name: string) => invoke<number>("ai_delete_model", { name }),

  // the image editor, apps/desktop/src/image.rs
  imageNew: (spec: NewImage, window: string) => invoke<DocumentInfo>("image_new", { spec, window }),
  imageCommand: (document: string, kind: string, params: unknown = {}) =>
    invoke<null>("image_command", { document, record: { kind, params } }),
  imageStrokeBegin: (document: string, settings: BrushSettings) =>
    invoke<null>("image_stroke_begin", { document, settings }),
  imageStroke: (document: string, points: StrokePoint[]) =>
    invoke<null>("image_stroke", { document, points }),
  imageStrokeEnd: (document: string) => invoke<null>("image_stroke_end", { document }),
  imageStrokeCancel: (document: string) => invoke<null>("image_stroke_cancel", { document }),
  /** finds the layer's subject and masks the rest, as a job */
  imageRemoveBackground: (document: string, layer: number | null, quality: CutoutQuality) =>
    invoke<JobId>("image_remove_background", { document, layer, quality }),
  /** selects the subject or the sky of the picture, as a job */
  imageSelectAi: (document: string, target: AiTarget, quality: CutoutQuality) =>
    invoke<JobId>("image_select_ai", { document, target, quality }),
  /** removes what the marks cover, or the selection when there are none, as a job */
  imageRemoveObject: (document: string, marks: RemoveMark[]) =>
    invoke<JobId>("image_remove_object", { document, marks }),
  imageRestoreFaces: (document: string) => invoke<JobId>("image_restore_faces", { document }),
  imageReduceNoise: (document: string) => invoke<JobId>("image_reduce_noise", { document }),
  /** colours a black and white picture on a new layer, as a job */
  imageColourise: (document: string, which: Colouriser) =>
    invoke<JobId>("image_colourise", { document, which }),
  /** adds a portrait blur smart filter, working out the depth first, as a job */
  imagePortraitBlur: (document: string, layer: number | null) =>
    invoke<JobId>("image_portrait_blur", { document, layer }),
  /** puts a picture in place of the selected sky, as a job */
  imageReplaceSky: (document: string, path: string) =>
    invoke<JobId>("image_replace_sky", { document, path }),
  /** reads the text of the picture or the selection; the job's result holds it */
  imageReadText: (document: string, language: OcrLanguage) =>
    invoke<JobId>("image_read_text", { document, language }),
  /** makes the picture two or four times bigger, as a job */
  imageUpscale: (document: string, by: number, model: UpscaleModel) =>
    invoke<JobId>("image_upscale", { document, by, model }),
  /** the layers behind a batch result, opened to fix its mask */
  imageBatchFix: (job: number, window: string) =>
    invoke<DocumentInfo>("image_batch_fix", { job, window }),
  imageCutoutSet: (document: string, layer: number, settings: CutoutSettings) =>
    invoke<null>("image_cutout_set", { document, layer, settings }),
  /** a stroke of the keep or erase brush. `imageStroke` and `imageStrokeEnd` carry it on. */
  imageCutoutStrokeBegin: (document: string, layer: number, brush: CutoutBrush) =>
    invoke<null>("image_cutout_stroke_begin", { document, layer, brush }),
  /** gets a layer ready for clicks on objects: the job looking at it, none when it is */
  imageObjectsLook: (document: string, layer: number) =>
    invoke<JobId | null>("image_objects_look", { document, layer }),
  /** the object under the pointer, empty if there is none, null if the layer has to be
   * looked at first */
  imageObjectOutline: (document: string, layer: number, at: [number, number]) =>
    invoke<[number, number][][] | null>("image_object_outline", { document, layer, at }),
  imageObjectSelect: (document: string, layer: number, at: [number, number], mode: Combine) =>
    invoke<null>("image_object_select", { document, layer, at, mode }),
  imageCutoutObject: (document: string, layer: number, at: [number, number], keep: boolean) =>
    invoke<null>("image_cutout_object", { document, layer, at, keep }),
  imagePreview: (document: string, request: PreviewRequest) =>
    invoke<null>("image_preview", { document, request }),
  imageOutline: (document: string, level: number) =>
    invoke<[number, number][][]>("image_outline", { document, level }),
  imageMagneticBegin: (document: string, sampleAll: boolean, contrast: number) =>
    invoke<null>("image_magnetic_begin", { document, sampleAll, contrast }),
  imageMagnetic: (document: string, from: [number, number], to: [number, number], width: number) =>
    invoke<[number, number][]>("image_magnetic", { document, from, to, width }),
  imageMagneticEnd: (document: string) => invoke<null>("image_magnetic_end", { document }),
  imagePickColor: (document: string, x: number, y: number, size: number, all: boolean) =>
    invoke<[number, number, number, number]>("image_pick_color", { document, x, y, size, all }),
  imageThumbnails: (document: string, layers: [number, boolean][], size: number) =>
    invoke<ArrayBuffer>("image_thumbnails", { document, layers, size }),
  imageSaveAs: (document: string, path: string) =>
    invoke<JobId>("image_save_as", { document, path }),
  imageTransformBox: (document: string, target: TransformTarget) =>
    invoke<[number, number, number, number]>("image_transform_box", { document, target }),
  imageTransform: (document: string, request: TransformRequest) =>
    invoke<null>("image_transform", { document, request }),
  imageExport: (document: string, path: string, options: ExportOptions) =>
    invoke<JobId>("image_export", { document, path, options }),
  // phase 6: what the adjustment, filter and style panels list
  imageCatalogue: () => invoke<NodeCatalogue>("image_catalogue"),
  imageHistogram: (document: string, layer: number | null) =>
    invoke<Histogram>("image_histogram", { document, layer }),
  imageLook: (name: string) => invoke<LutTable>("image_look", { name }),
  // phase 6c: the filter gallery and smart objects
  imageFilterThumbnails: (document: string, filters: ThumbnailRequest[], size: number) =>
    invoke<ArrayBuffer>("image_filter_thumbnails", { document, filters, size }),
  imagePlace: (document: string, path: string, linked: boolean) =>
    invoke<JobId>("image_place", { document, path, linked }),
  imageMissingLinks: (document: string) => invoke<number[]>("image_missing_links", { document }),
  imageOpenContents: (document: string, layer: number, window: string) =>
    invoke<DocumentInfo>("image_open_contents", { document, layer, window }),
  // phase 6d: liquify and puppet warp share one live mesh, shown through the gpu session
  imageWarpBegin: (document: string, layer: number | null, density: number | null) =>
    invoke<number>("image_warp_begin", { document, layer, density }),
  /** finds the faces in the layer liquify is open on, as a job */
  imageFindFaces: (document: string) => invoke<JobId>("image_find_faces", { document }),
  /** reshapes the faces found, one set of sliders for each */
  imageFaceShape: (document: string, shapes: FaceShape[]) =>
    invoke<null>("image_face_shape", { document, shapes }),
  imageLiquify: (document: string, brush: LiquifyBrush, points: [number, number][]) =>
    invoke<null>("image_liquify", { document, brush, points }),
  imagePuppet: (document: string, pins: Pin[], rigidity: number | null) =>
    invoke<null>("image_puppet", { document, pins, rigidity }),
  imageWarpEnd: (document: string, keep: boolean, title: string) =>
    invoke<null>("image_warp_end", { document, keep, title }),
  // phase 6g: photoshop files, layers and artboards to files, save for web
  imageSavePsd: (document: string, path: string) =>
    invoke<JobId>("image_save_psd", { document, path }),
  imageExportLayers: (document: string, folder: string, options: LayerExport) =>
    invoke<JobId>("image_export_layers", { document, folder, options }),
  imageExportArtboards: (document: string, folder: string, options: ExportOptions) =>
    invoke<JobId>("image_export_artboards", { document, folder, options }),
  imageWebPreview: (document: string, options: WebOptions, view: IRect) =>
    invoke<WebPreview>("image_web_preview", { document, options, view }),
  /** the same as one binary blob, which `parseWebFrame` takes apart */
  imageWebFrame: (document: string, options: WebOptions, view: IRect) =>
    invoke<ArrayBuffer>("image_web_frame", { document, options, view }),
  imageSaveWeb: (document: string, path: string, options: WebOptions) =>
    invoke<JobId>("image_save_web", { document, path, options }),
  imageTextLayout: (text: TextLayer) => invoke<TextLayout>("image_text_layout", { text }),
  imageFonts: () => invoke<FontFamily[]>("image_fonts"),
  imageFontPreviews: (families: string[], text: string, size: number) =>
    invoke<FontPreview[]>("image_font_previews", { families, text, size }),
  imageGoogleFonts: () => invoke<GoogleFont[]>("image_google_fonts"),
  imageDownloadFont: (font: GoogleFont) => invoke<JobId>("image_download_font", { font }),
  imageMissingFonts: (document: string) => invoke<string[]>("image_missing_fonts", { document }),
};
