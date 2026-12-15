import { useEffect, useRef } from "react";

import type { IRect } from "../../../bindings/IRect";
import type { Pane, WebCamera } from "./webModel";

/** one side of save for web: the pixels the engine sent for a region of the picture, drawn
 * at the camera both sides share. dragging pans, the wheel zooms about the pointer. */
export function WebPane({
  label,
  caption,
  pixels,
  region,
  camera,
  busy,
  onPane,
  onPan,
  onZoom,
  testId,
}: {
  label: string;
  caption: string;
  pixels: Uint8ClampedArray<ArrayBuffer> | null;
  region: IRect | null;
  camera: WebCamera;
  busy: boolean;
  onPane: (size: Pane) => void;
  onPan: (dx: number, dy: number) => void;
  onZoom: (factor: number, at: [number, number]) => void;
  testId: string;
}) {
  const frame = useRef<HTMLDivElement>(null);
  const canvas = useRef<HTMLCanvasElement>(null);
  const drag = useRef<{ x: number; y: number } | null>(null);

  useEffect(() => {
    const el = frame.current;
    if (!el) return;
    const report = () => {
      const r = el.getBoundingClientRect();
      onPane({ w: r.width, h: r.height });
    };
    report();
    const observer = new ResizeObserver(report);
    observer.observe(el);
    return () => {
      observer.disconnect();
    };
  }, [onPane]);

  useEffect(() => {
    const c = canvas.current;
    if (!c || !pixels || !region || region.w === 0 || region.h === 0) return;
    c.width = region.w;
    c.height = region.h;
    c.getContext("2d")?.putImageData(new ImageData(pixels, region.w, region.h), 0, 0);
  }, [pixels, region]);

  // the wheel needs a listener that is not passive, to keep the page from scrolling
  useEffect(() => {
    const el = frame.current;
    if (!el) return;
    const wheel = (e: WheelEvent) => {
      e.preventDefault();
      const r = el.getBoundingClientRect();
      onZoom(Math.exp(-e.deltaY * 0.0015), [e.clientX - r.left, e.clientY - r.top]);
    };
    el.addEventListener("wheel", wheel, { passive: false });
    return () => {
      el.removeEventListener("wheel", wheel);
    };
  }, [onZoom]);

  const at = region
    ? `translate(${String(camera.x + region.x * camera.zoom)}px, ${String(camera.y + region.y * camera.zoom)}px) scale(${String(camera.zoom)})`
    : undefined;
  return (
    <div className="flex min-w-0 flex-1 flex-col gap-1" data-testid={testId}>
      <div className="flex items-baseline justify-between gap-2 px-0.5">
        <h3 className="text-xs font-semibold">{label}</h3>
        <p className="truncate text-2xs text-fg-muted" aria-live="polite">
          {caption}
        </p>
      </div>
      <div
        ref={frame}
        role="img"
        aria-label={`${label} preview. Drag to move, scroll to zoom.`}
        className={`checker relative min-h-0 flex-1 cursor-grab touch-none overflow-hidden rounded-md border border-line ${busy ? "opacity-60" : ""}`}
        onPointerDown={(e) => {
          drag.current = { x: e.clientX, y: e.clientY };
          e.currentTarget.setPointerCapture(e.pointerId);
        }}
        onPointerMove={(e) => {
          const d = drag.current;
          if (!d) return;
          onPan(e.clientX - d.x, e.clientY - d.y);
          drag.current = { x: e.clientX, y: e.clientY };
        }}
        onPointerUp={() => {
          drag.current = null;
        }}
        onPointerCancel={() => {
          drag.current = null;
        }}
      >
        {pixels && region && (
          <canvas
            ref={canvas}
            aria-hidden
            className="absolute top-0 left-0 origin-top-left"
            style={{
              transform: at,
              imageRendering: camera.zoom >= 2 ? "pixelated" : "auto",
            }}
          />
        )}
      </div>
    </div>
  );
}
