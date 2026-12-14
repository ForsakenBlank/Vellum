import { NumberField } from "./NumberField";
import { wheelFromPoint, wheelPoint } from "./wheelMath";

/** a colour grading wheel: angle is hue, distance from the middle is saturation */
export function ColorWheel({
  label,
  hue,
  saturation,
  size,
  onChange,
}: {
  label: string;
  hue: number;
  saturation: number;
  size: number;
  onChange: (hue: number, saturation: number) => void;
}) {
  const radius = size / 2;
  const [x, y] = wheelPoint(hue, saturation, radius);
  const pick = (e: React.PointerEvent<HTMLDivElement>) => {
    const r = e.currentTarget.getBoundingClientRect();
    const w = wheelFromPoint(
      e.clientX - (r.left + r.width / 2),
      e.clientY - (r.top + r.height / 2),
      r.width / 2,
    );
    onChange(w.hue, w.saturation);
  };
  return (
    <div className="flex flex-col items-center gap-1">
      <div
        role="group"
        aria-label={`${label} colour wheel`}
        className="relative cursor-crosshair touch-none rounded-full border border-line-strong"
        style={{
          width: size,
          height: size,
          background:
            "radial-gradient(circle, #808080 0%, transparent 70%), conic-gradient(#f00, #ff0, #0f0, #0ff, #00f, #f0f, #f00)",
        }}
        onPointerDown={(e) => {
          e.currentTarget.setPointerCapture(e.pointerId);
          pick(e);
        }}
        onPointerMove={(e) => {
          if (e.buttons & 1) pick(e);
        }}
        onDoubleClick={() => {
          onChange(hue, 0);
        }}
      >
        <span
          aria-hidden
          className="pointer-events-none absolute size-3 rounded-full border-2 border-white shadow-1"
          style={{ left: radius + x - 6, top: radius + y - 6 }}
        />
      </div>
      <div className="flex items-center gap-1">
        <NumberField
          label={`${label} hue`}
          value={hue}
          shown={`${String(Math.round(hue))}°`}
          className="w-12"
          onChange={(v) => {
            onChange(((Math.round(v) % 360) + 360) % 360, saturation);
          }}
        />
        <NumberField
          label={`${label} saturation`}
          value={saturation}
          shown={`${String(Math.round(saturation))}%`}
          className="w-12"
          onChange={(v) => {
            onChange(hue, Math.min(100, Math.max(0, Math.round(v))));
          }}
        />
      </div>
    </div>
  );
}
