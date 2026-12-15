import type { IRect } from "../../../bindings/IRect";
import type { WebOptions } from "../../../bindings/WebOptions";
import type { ExportDraft } from "./exportSettings";

// save for web's maths: taking apart what the engine sends, working out how much of a big
// picture to ask for, and the shared zoom and pan of the two panes. no react in here.

/** what the engine sends beside the pixels */
export interface WebMeta {
  bytes: number;
  millis: number;
  changes: string[];
  /** the picture's size after scaling */
  width: number;
  height: number;
  /** the part sent, in scaled pixels */
  view: IRect;
}

export interface WebFrame {
  meta: WebMeta;
  /** straight srgb rgba8 over `meta.view`: the encoded file read back, and the picture */
  optimized: Uint8ClampedArray<ArrayBuffer>;
  original: Uint8ClampedArray<ArrayBuffer>;
}

/** takes apart the blob `WebPreview::pack` makes: a little endian length, that many bytes
 * of json, then the two pictures' pixels */
export function parseWebFrame(buffer: ArrayBuffer): WebFrame {
  const damaged = () => new Error("The preview came back damaged. Try changing a setting.");
  if (buffer.byteLength < 4) throw damaged();
  const metaLength = new DataView(buffer).getUint32(0, true);
  if (4 + metaLength > buffer.byteLength) throw damaged();
  const meta = JSON.parse(
    new TextDecoder().decode(new Uint8Array(buffer, 4, metaLength)),
  ) as WebMeta;
  const size = meta.view.w * meta.view.h * 4;
  const start = 4 + metaLength;
  if (start + 2 * size !== buffer.byteLength) throw damaged();
  return {
    meta,
    optimized: new Uint8ClampedArray(buffer, start, size),
    original: new Uint8ClampedArray(buffer, start + size, size),
  };
}

/** the most pixels one preview asks for: both sides come over as raw pixels */
export const MAX_PIXELS = 4_000_000;
export const MAX_SIDE = 2048;

/** the picture's size once scaled, rounded the way the engine rounds it */
export function scaledSize(width: number, height: number, percent: number) {
  const k = Math.min(1, Math.max(0.01, percent / 100));
  return { w: Math.max(1, Math.round(width * k)), h: Math.max(1, Math.round(height * k)) };
}

/** the part of the scaled picture to ask for: all of it when it is small enough, and
 * otherwise a box around the point being looked at */
export function previewRegion(size: { w: number; h: number }, around: [number, number]): IRect {
  if (size.w * size.h <= MAX_PIXELS) return { x: 0, y: 0, w: size.w, h: size.h };
  const w = Math.min(size.w, MAX_SIDE);
  const h = Math.min(size.h, MAX_SIDE);
  const x = Math.min(Math.max(0, Math.round(around[0] - w / 2)), size.w - w);
  const y = Math.min(Math.max(0, Math.round(around[1] - h / 2)), size.h - h);
  return { x, y, w, h };
}

export function rectContains(outer: IRect, inner: IRect): boolean {
  return (
    inner.x >= outer.x &&
    inner.y >= outer.y &&
    inner.x + inner.w <= outer.x + outer.w &&
    inner.y + inner.h <= outer.y + outer.h
  );
}

/** where the picture sits in a pane: its top left in pane pixels, and the zoom */
export interface WebCamera {
  zoom: number;
  x: number;
  y: number;
}

export interface Pane {
  w: number;
  h: number;
}

/** the zoom that fits the picture in the pane, never past 100 percent */
export function fitZoom(size: { w: number; h: number }, pane: Pane): number {
  if (size.w <= 0 || size.h <= 0 || pane.w <= 0 || pane.h <= 0) return 1;
  return Math.min(1, pane.w / size.w, pane.h / size.h);
}

/** how far out a picture can zoom: far enough to see everything of a small one, and no
 * further than the preview's pixel limit allows for a big one */
export function minZoom(size: { w: number; h: number }, pane: Pane): number {
  const fit = fitZoom(size, pane);
  if (size.w * size.h <= MAX_PIXELS) return Math.min(fit, 0.1);
  return Math.max(fit, Math.max(pane.w, pane.h) / MAX_SIDE);
}

export const MAX_ZOOM = 16;

/** keeps the picture on screen: centred when it is smaller than the pane, and otherwise
 * never pulled so far that its edge leaves the pane */
export function clampCamera(cam: WebCamera, size: { w: number; h: number }, pane: Pane): WebCamera {
  const sw = size.w * cam.zoom;
  const sh = size.h * cam.zoom;
  const x = sw <= pane.w ? (pane.w - sw) / 2 : Math.min(0, Math.max(pane.w - sw, cam.x));
  const y = sh <= pane.h ? (pane.h - sh) / 2 : Math.min(0, Math.max(pane.h - sh, cam.y));
  return { zoom: cam.zoom, x, y };
}

export function fitCamera(size: { w: number; h: number }, pane: Pane): WebCamera {
  return clampCamera({ zoom: fitZoom(size, pane), x: 0, y: 0 }, size, pane);
}

/** zooms by a factor with the picture point under `at` (pane pixels) staying under it */
export function zoomAt(
  cam: WebCamera,
  factor: number,
  at: [number, number],
  size: { w: number; h: number },
  pane: Pane,
): WebCamera {
  const zoom = Math.min(MAX_ZOOM, Math.max(minZoom(size, pane), cam.zoom * factor));
  const k = zoom / cam.zoom;
  return clampCamera(
    { zoom, x: at[0] - (at[0] - cam.x) * k, y: at[1] - (at[1] - cam.y) * k },
    size,
    pane,
  );
}

/** the zoom as an exact level about the middle of the pane */
export function zoomTo(
  cam: WebCamera,
  zoom: number,
  size: { w: number; h: number },
  pane: Pane,
): WebCamera {
  return zoomAt(cam, zoom / cam.zoom, [pane.w / 2, pane.h / 2], size, pane);
}

export function pan(
  cam: WebCamera,
  dx: number,
  dy: number,
  size: { w: number; h: number },
  pane: Pane,
): WebCamera {
  return clampCamera({ ...cam, x: cam.x + dx, y: cam.y + dy }, size, pane);
}

/** the picture point in the middle of the pane */
export function centreOf(cam: WebCamera, pane: Pane): [number, number] {
  return [(pane.w / 2 - cam.x) / cam.zoom, (pane.h / 2 - cam.y) / cam.zoom];
}

/** the part of the picture the pane shows, in picture pixels, rounded outwards */
export function visibleRect(cam: WebCamera, size: { w: number; h: number }, pane: Pane): IRect {
  const x0 = Math.max(0, Math.floor(-cam.x / cam.zoom));
  const y0 = Math.max(0, Math.floor(-cam.y / cam.zoom));
  const x1 = Math.min(size.w, Math.ceil((pane.w - cam.x) / cam.zoom));
  const y1 = Math.min(size.h, Math.ceil((pane.h - cam.y) / cam.zoom));
  return { x: x0, y: y0, w: Math.max(0, x1 - x0), h: Math.max(0, y1 - y0) };
}

/** the settings the dialog holds as the engine's web options */
export function webOptionsOf(draft: ExportDraft, scale: number): WebOptions {
  const o = draft.options;
  return {
    format: o.format,
    quality: o.quality,
    scale,
    background: o.background,
    target: draft.fit ? { amount: draft.amount, unit: draft.unit } : null,
    embedProfile: o.embedProfile,
  };
}

/** "184 KB", "1.2 MB": decimal units, like the export to a size tool and most file managers */
export function formatBytes(bytes: number): string {
  if (bytes < 1000) return `${String(bytes)} B`;
  if (bytes < 1_000_000) return `${(bytes / 1000).toFixed(bytes < 10_000 ? 1 : 0)} KB`;
  return `${(bytes / 1_000_000).toFixed(bytes < 10_000_000 ? 2 : 1)} MB`;
}

/** "120 ms", "2.4 s" */
export function formatMillis(ms: number): string {
  return ms < 1000 ? `${String(Math.round(ms))} ms` : `${(ms / 1000).toFixed(1)} s`;
}
