import type { ViewportContext } from "../../../components/viewport/tool";
import type { IRect } from "../../../bindings/IRect";

/**
 * the freeze mask as the window shows it: a red tint over what the freeze brush has
 * painted. the engine keeps its own copy and holds those points still; this one only
 * draws, at a lower resolution so a big picture stays cheap.
 */
export class FreezeMask {
  private readonly canvas: HTMLCanvasElement;
  private readonly scale: number;

  constructor(private readonly area: IRect) {
    this.scale = Math.min(1, 1024 / Math.max(1, area.w, area.h));
    this.canvas = document.createElement("canvas");
    this.canvas.width = Math.max(1, Math.ceil(area.w * this.scale));
    this.canvas.height = Math.max(1, Math.ceil(area.h * this.scale));
  }

  /** a dab of the freeze brush, or of the thaw brush rubbing it out */
  dab(at: readonly [number, number], size: number, density: number, thaw: boolean) {
    const g = this.canvas.getContext("2d");
    if (!g) return;
    const x = (at[0] - this.area.x) * this.scale;
    const y = (at[1] - this.area.y) * this.scale;
    const r = Math.max(0.5, (size / 2) * this.scale);
    const edge = 1 - Math.min(1, Math.max(0, density)) * 0.8;
    const grad = g.createRadialGradient(x, y, 0, x, y, r);
    grad.addColorStop(0, "rgba(255,60,80,1)");
    grad.addColorStop(Math.max(0, Math.min(0.99, 1 - edge)), "rgba(255,60,80,1)");
    grad.addColorStop(1, "rgba(255,60,80,0)");
    g.globalCompositeOperation = thaw ? "destination-out" : "source-over";
    g.fillStyle = grad;
    g.beginPath();
    g.arc(x, y, r, 0, Math.PI * 2);
    g.fill();
  }

  clear() {
    this.canvas.getContext("2d")?.clearRect(0, 0, this.canvas.width, this.canvas.height);
  }

  /** the tint over the picture */
  draw(g: CanvasRenderingContext2D, cx: ViewportContext) {
    const [x, y] = cx.toView(this.area.x, this.area.y);
    const zoom = cx.camera().zoom;
    g.save();
    g.globalAlpha = 0.45;
    g.drawImage(this.canvas, x, y, this.area.w * zoom, this.area.h * zoom);
    g.restore();
  }
}
