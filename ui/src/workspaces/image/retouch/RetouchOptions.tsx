import type { ReactNode } from "react";

import type { RetouchSettings } from "../../../bindings/RetouchSettings";
import type { ToneRange } from "../../../bindings/ToneRange";
import { Check, Num, Pick } from "../optionControls";
import { type MoveMode, type PatchMode, useImageTools } from "../store";
import { useCloneSource } from "./cloneSource";
import { RETOUCH_HINTS, retouchKind } from "./retouchModel";

// the options bar for clone stamp, the healing group, dodge and burn, and blur, sharpen
// and smudge. like photoshop's, a group's tools are switched from the bar as well as by
// pressing the shortcut again with shift.

const RANGES: [ToneRange, string][] = [
  ["shadows", "Shadows"],
  ["midtones", "Midtones"],
  ["highlights", "Highlights"],
];
const PATCH_MODES: [PatchMode, string][] = [
  ["source", "Source"],
  ["destination", "Destination"],
];
const MOVE_MODES: [MoveMode, string][] = [
  ["move", "Move"],
  ["extend", "Extend"],
];

export function RetouchOptions({ doc }: { doc: string }): ReactNode {
  const t = useImageTools();
  const kind = retouchKind(t);
  const b = t.retouchBrush;
  const unalign = useCloneSource((s) => s.unalign);
  if (!kind) return null;
  const patch = (change: Partial<RetouchSettings>) => {
    t.setBrush({ retouch: { ...b.retouch, ...change } });
  };

  const group =
    t.tool === "heal" ? (
      <Pick
        label="Healing tool"
        value={t.healKind}
        options={[
          ["spot", "Spot"],
          ["heal", "Healing"],
          ["patch", "Patch"],
          ["move", "Move"],
          ["redEye", "Red eye"],
        ]}
        onChange={(v) => {
          t.set({ healKind: v });
        }}
      />
    ) : t.tool === "tone" ? (
      <Pick
        label="Toning tool"
        value={t.toneKind}
        options={[
          ["dodge", "Dodge"],
          ["burn", "Burn"],
          ["sponge", "Sponge"],
        ]}
        onChange={(v) => {
          t.set({ toneKind: v });
        }}
      />
    ) : t.tool === "blur" ? (
      <Pick
        label="Blur tool"
        value={t.blurKind}
        options={[
          ["blur", "Blur"],
          ["sharpen", "Sharpen"],
          ["smudge", "Smudge"],
        ]}
        onChange={(v) => {
          t.set({ blurKind: v });
        }}
      />
    ) : null;

  const size = (
    <>
      <Num
        label="Size"
        tip="Brush size. [ and ] change it"
        value={b.size}
        min={1}
        max={2000}
        unit="px"
        onChange={(v) => {
          t.setBrush({ size: v });
        }}
      />
      <Num
        label="Hardness"
        tip="Soft or hard edge. Shift [ and Shift ] change it"
        value={Math.round(b.hardness * 100)}
        min={0}
        max={100}
        unit="%"
        onChange={(v) => {
          t.setBrush({ hardness: v / 100 });
        }}
      />
    </>
  );

  let body: ReactNode = null;
  switch (kind) {
    case "clone":
    case "heal":
      body = (
        <>
          {size}
          {kind === "clone" && (
            <Num
              label="Opacity"
              tip="The most one stroke can cover"
              value={Math.round(b.opacity * 100)}
              min={1}
              max={100}
              unit="%"
              onChange={(v) => {
                t.setBrush({ opacity: v / 100 });
              }}
            />
          )}
          <Check
            label="Aligned"
            tip="Keep copying from the same distance away after you let go. Off starts from the source point again each stroke"
            checked={t.aligned}
            onChange={(v) => {
              t.set({ aligned: v });
              unalign(doc);
            }}
          />
          <Check
            label="Sample all layers"
            tip="Copy from what you see, not only the current layer"
            checked={b.retouch.sampleAll}
            onChange={(v) => {
              patch({ sampleAll: v });
            }}
          />
          <Check
            label="Show overlay"
            tip="Show where the brush copies from, with a line back to the brush"
            checked={t.cloneOverlay}
            onChange={(v) => {
              t.set({ cloneOverlay: v });
            }}
          />
        </>
      );
      break;
    case "spot":
      body = (
        <>
          {size}
          <Check
            label="Sample all layers"
            tip="Look at what you see, not only the current layer"
            checked={b.retouch.sampleAll}
            onChange={(v) => {
              patch({ sampleAll: v });
            }}
          />
        </>
      );
      break;
    case "patch":
      body = (
        <Pick
          label="Patch mode"
          value={t.patchMode}
          options={PATCH_MODES}
          onChange={(v) => {
            t.set({ patchMode: v });
          }}
        />
      );
      break;
    case "move":
      body = (
        <Pick
          label="Move mode"
          value={t.moveMode}
          options={MOVE_MODES}
          onChange={(v) => {
            t.set({ moveMode: v });
          }}
        />
      );
      break;
    case "redEye":
      body = (
        <>
          <Num
            label="Pupil size"
            tip="How much of the red area counts as pupil"
            value={Math.round(t.pupil * 100)}
            min={0}
            max={100}
            unit="%"
            onChange={(v) => {
              t.set({ pupil: v / 100 });
            }}
          />
          <Num
            label="Darken"
            tip="How dark the pupil becomes"
            value={Math.round(t.darken * 100)}
            min={0}
            max={100}
            unit="%"
            onChange={(v) => {
              t.set({ darken: v / 100 });
            }}
          />
        </>
      );
      break;
    case "dodge":
    case "burn":
      body = (
        <>
          {size}
          <Pick
            label="Range"
            value={b.retouch.range}
            options={RANGES}
            onChange={(v) => {
              patch({ range: v });
            }}
          />
          <Num
            label="Exposure"
            tip="How strongly each stroke lightens or darkens"
            value={Math.round(b.retouch.exposure * 100)}
            min={1}
            max={100}
            unit="%"
            onChange={(v) => {
              patch({ exposure: v / 100 });
            }}
          />
        </>
      );
      break;
    case "sponge":
      body = (
        <>
          {size}
          <Pick
            label="Sponge mode"
            value={b.retouch.desaturate ? "desaturate" : "saturate"}
            options={[
              ["saturate", "Saturate"],
              ["desaturate", "Desaturate"],
            ]}
            onChange={(v) => {
              patch({ desaturate: v === "desaturate" });
            }}
          />
          <Num
            label="Flow"
            tip="How strongly each stroke changes the colour"
            value={Math.round(b.flow * 100)}
            min={1}
            max={100}
            unit="%"
            onChange={(v) => {
              t.setBrush({ flow: v / 100 });
            }}
          />
        </>
      );
      break;
    case "blur":
    case "sharpen":
    case "smudge":
      body = (
        <>
          {size}
          <Num
            label="Strength"
            tip="How strongly each stroke works"
            value={Math.round(b.retouch.strength * 100)}
            min={1}
            max={100}
            unit="%"
            onChange={(v) => {
              patch({ strength: v / 100 });
            }}
          />
          {kind === "smudge" && (
            <Check
              label="Finger painting"
              tip="Start each stroke with the foreground colour on your finger"
              checked={b.retouch.fingerPainting}
              onChange={(v) => {
                patch({ fingerPainting: v });
              }}
            />
          )}
        </>
      );
      break;
  }
  return (
    <>
      {group}
      {body}
      <span className="text-2xs text-fg-subtle">{RETOUCH_HINTS[kind]}</span>
    </>
  );
}
