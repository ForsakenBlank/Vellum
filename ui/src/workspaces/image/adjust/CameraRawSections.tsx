import { ChevronDown, ChevronRight } from "lucide-react";
import { useState } from "react";

import type { NodeInfo } from "../../../bindings/NodeInfo";
import {
  BANDS,
  CAMERA_RAW_SECTIONS,
  GRADING,
  type Zone,
  bandId,
  claimedIds,
  zoneIds,
} from "./cameraRawLayout";
import { ColorWheel } from "./ColorWheel";
import {
  type Control,
  type Params,
  buildControls,
  currentValue,
  numberOf,
  sectionsFor,
} from "./controls";
import { ControlList, ControlRow } from "./ControlList";

const BAND_COLORS: Record<(typeof BANDS)[number], string> = {
  red: "#e5483f",
  orange: "#f08a2c",
  yellow: "#e8cf3a",
  green: "#4cb35a",
  aqua: "#3fc1c1",
  blue: "#4a7de0",
  purple: "#8b5cd6",
  magenta: "#d34ca8",
};

const ZONE_TITLES: Record<Zone, string> = {
  shadows: "Shadows",
  midtones: "Midtones",
  highlights: "Highlights",
  global: "Global",
};

function Mixer({
  byId,
  params,
  onPatch,
}: {
  byId: Map<string, Control>;
  params: Params;
  onPatch: (patch: Params) => void;
}) {
  const [channel, setChannel] = useState<"hue" | "saturation" | "luminance">("hue");
  return (
    <div className="flex flex-col gap-2">
      <div role="radiogroup" aria-label="Colour mixer channel" className="flex gap-1">
        {(["hue", "saturation", "luminance"] as const).map((c) => (
          <button
            key={c}
            type="button"
            role="radio"
            aria-checked={c === channel}
            onClick={() => {
              setChannel(c);
            }}
            className={`h-6 flex-1 rounded-md border text-xs capitalize ${
              c === channel
                ? "border-accent bg-accent-soft text-accent-text"
                : "border-line text-fg-muted hover:bg-elevated"
            }`}
          >
            {c}
          </button>
        ))}
      </div>
      {BANDS.map((band) => {
        const control = byId.get(bandId(band, channel));
        if (!control) return null;
        return (
          <div key={band} className="flex items-start gap-1.5">
            <span
              aria-hidden
              className="mt-1.5 size-2.5 shrink-0 rounded-full"
              style={{ background: BAND_COLORS[band] }}
            />
            <div className="min-w-0 flex-1">
              <ControlRow control={control} params={params} onPatch={onPatch} />
            </div>
          </div>
        );
      })}
    </div>
  );
}

function Grading({
  byId,
  params,
  onPatch,
  wide,
}: {
  byId: Map<string, Control>;
  params: Params;
  onPatch: (patch: Params) => void;
  wide: boolean;
}) {
  const [zone, setZone] = useState<Zone>("shadows");
  const shown = wide ? GRADING : [zone];
  return (
    <div className="flex flex-col gap-2">
      {!wide && (
        <div role="radiogroup" aria-label="Colour grading range" className="flex gap-1">
          {GRADING.map((z) => (
            <button
              key={z}
              type="button"
              role="radio"
              aria-checked={z === zone}
              onClick={() => {
                setZone(z);
              }}
              className={`h-6 flex-1 rounded-md border text-2xs ${
                z === zone
                  ? "border-accent bg-accent-soft text-accent-text"
                  : "border-line text-fg-muted hover:bg-elevated"
              }`}
            >
              {ZONE_TITLES[z]}
            </button>
          ))}
        </div>
      )}
      <div className={wide ? "grid grid-cols-2 gap-3" : "flex flex-col gap-2"}>
        {shown.map((z) => {
          const ids = zoneIds(z);
          const hue = byId.get(ids.hue);
          const sat = byId.get(ids.saturation);
          const lum = byId.get(ids.luminance);
          if (!hue || !sat) return null;
          return (
            <div key={z} className="flex flex-col items-center gap-1.5">
              <span className="text-xs font-medium">{ZONE_TITLES[z]}</span>
              <ColorWheel
                label={ZONE_TITLES[z]}
                hue={numberOf(currentValue(hue, params)) ?? 0}
                saturation={numberOf(currentValue(sat, params)) ?? 0}
                size={wide ? 96 : 120}
                onChange={(h, s) => {
                  onPatch({
                    [ids.hue]: { type: "float", value: h },
                    [ids.saturation]: { type: "float", value: s },
                  });
                }}
              />
              {lum && (
                <div className="w-full">
                  <ControlRow control={lum} params={params} onPatch={onPatch} />
                </div>
              )}
            </div>
          );
        })}
      </div>
      {(["blending", "balance"] as const).map((id) => {
        const c = byId.get(id);
        return c ? <ControlRow key={id} control={c} params={params} onPatch={onPatch} /> : null;
      })}
    </div>
  );
}

/** every camera raw section as a stack of folding panels. the sliders come from the node
 * catalogue; only the grouping and the mixer and wheels are drawn here. */
export function CameraRawSections({
  info,
  params,
  onPatch,
  wide = false,
}: {
  info: NodeInfo;
  params: Params;
  onPatch: (patch: Params) => void;
  /** the dialog has room for all four grading wheels side by side */
  wide?: boolean;
}) {
  const controls = buildControls(info);
  const byId = new Map(controls.map((c) => [c.id, c]));
  const [open, setOpen] = useState<Record<string, boolean>>({ "white-balance": true, tone: true });
  const claimed = claimedIds();
  const leftover = controls.filter((c) => !claimed.has(c.id));
  const toggle = (id: string) => {
    setOpen((o) => ({ ...o, [id]: !o[id] }));
  };
  const sections = [
    ...CAMERA_RAW_SECTIONS.map((s) => ({
      id: s.id,
      title: s.title,
      custom: s.custom,
      controls: sectionsFor(controls, [{ title: s.title, ids: s.ids }], "")[0]?.controls ?? [],
    })),
    ...(leftover.length > 0
      ? [{ id: "more", title: "More", custom: undefined, controls: leftover }]
      : []),
  ];
  return (
    <div className="flex flex-col">
      {sections.map((s) => {
        if (s.controls.length === 0 && !s.custom) return null;
        const isOpen = open[s.id] === true;
        return (
          <section key={s.id} aria-label={s.title} className="border-b border-line last:border-0">
            <button
              type="button"
              aria-expanded={isOpen}
              onClick={() => {
                toggle(s.id);
              }}
              className="flex h-7 w-full items-center gap-1 text-xs font-medium hover:text-fg"
            >
              {isOpen ? (
                <ChevronDown className="size-3.5" />
              ) : (
                <ChevronRight className="size-3.5" />
              )}
              {s.title}
            </button>
            {isOpen && (
              <div className="flex flex-col gap-2 pt-1 pb-3">
                {s.custom === "mixer" && <Mixer byId={byId} params={params} onPatch={onPatch} />}
                {s.custom === "grading" && (
                  <Grading byId={byId} params={params} onPatch={onPatch} wide={wide} />
                )}
                {!s.custom && (
                  <ControlList controls={s.controls} params={params} onPatch={onPatch} />
                )}
              </div>
            )}
          </section>
        );
      })}
    </div>
  );
}
