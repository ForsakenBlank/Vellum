import { Check, RotateCcw, Save, Trash2, Wand2 } from "lucide-react";
import { useMemo, useState } from "react";

import type { ImageState } from "../../../bindings/ImageState";
import type { LayerState } from "../../../bindings/LayerState";
import type { NodeCatalogue } from "../../../bindings/NodeCatalogue";
import { Button, IconButton } from "../../../components/Button";
import { ipc } from "../../../lib/ipc";
import { type CurveChannel, CurveEditor } from "./CurveEditor";
import { CameraRawSections } from "./CameraRawSections";
import {
  type Control,
  type Params,
  buildControls,
  choiceOf,
  currentValue,
  editorFor,
} from "./controls";
import { ControlList } from "./ControlList";
import { identityCurve } from "./curveMath";
import { channelCounts, useHistogram } from "./histogram";
import { LevelsEditor } from "./LevelsEditor";
import { levelsFromParams, levelsPatch } from "./levelsParams";
import { deletePreset, presetsFor, savePreset } from "./presets";
import { useLiveParams } from "./useLiveParams";

const CHANNEL_COLORS: Record<string, string> = {
  rgb: "#d8d8d8",
  red: "#ff5a52",
  green: "#52d273",
  blue: "#5a8cff",
};

const select = "h-(--row-sm) min-w-0 flex-1 rounded-md border border-line bg-raised px-1.5 text-xs";

function allLayers(layers: readonly LayerState[]): LayerState[] {
  return layers.flatMap((l) => [l, ...allLayers(l.children)]);
}

function Presets({
  kind,
  catalogue,
  params,
  onPick,
}: {
  kind: string;
  catalogue: NodeCatalogue;
  params: Params;
  onPick: (params: Params) => void;
}) {
  const [revision, setRevision] = useState(0);
  const [naming, setNaming] = useState(false);
  const [name, setName] = useState("");
  const [picked, setPicked] = useState("");
  // read again after a save or delete, which change storage and not state
  const list = useMemo(
    () => presetsFor(kind, catalogue.presets, localStorage),
    // eslint-disable-next-line react-hooks/exhaustive-deps
    [kind, catalogue.presets, revision],
  );
  const current = list.find((p) => p.name === picked);
  const save = () => {
    if (savePreset(kind, name, params, catalogue.presets)) {
      setPicked(name.trim());
      setNaming(false);
      setName("");
      setRevision((r) => r + 1);
    }
  };
  return (
    <div className="flex flex-col gap-1" data-testid="presets">
      <div className="flex items-center gap-1">
        <select
          aria-label="Preset"
          value={current ? picked : ""}
          onChange={(e) => {
            const found = list.find((p) => p.name === e.target.value);
            setPicked(e.target.value);
            if (found) onPick(found.params);
          }}
          className={select}
        >
          <option value="">{list.length === 0 ? "No presets yet" : "Preset"}</option>
          {list.map((p) => (
            <option key={`${String(p.builtIn)}-${p.name}`} value={p.name}>
              {p.name}
              {p.builtIn ? "" : " (mine)"}
            </option>
          ))}
        </select>
        <IconButton
          size="sm"
          label="Save these settings as a preset"
          icon={<Save className="size-3.5" />}
          onClick={() => {
            setNaming((n) => !n);
          }}
        />
        <IconButton
          size="sm"
          label="Delete this preset"
          disabled={!current || current.builtIn}
          icon={<Trash2 className="size-3.5" />}
          onClick={() => {
            deletePreset(kind, picked);
            setPicked("");
            setRevision((r) => r + 1);
          }}
        />
      </div>
      {naming && (
        <form
          className="flex items-center gap-1"
          onSubmit={(e) => {
            e.preventDefault();
            save();
          }}
        >
          <input
            autoFocus
            aria-label="Preset name"
            placeholder="Name this preset"
            value={name}
            onChange={(e) => {
              setName(e.target.value);
            }}
            className="h-(--row-sm) min-w-0 flex-1 rounded-md border border-line bg-raised px-1.5 text-xs"
          />
          <IconButton
            size="sm"
            label="Save the preset"
            disabled={
              name.trim() === "" ||
              catalogue.presets.some((p) => p.kind === kind && p.name === name.trim())
            }
            icon={<Check className="size-3.5" />}
            onClick={save}
          />
        </form>
      )}
    </div>
  );
}

const AUTO_BUTTONS: { label: string; derive: unknown; tip: string }[] = [
  {
    label: "Auto tone",
    derive: { auto: "tone" },
    tip: "Stretch each channel to use the full range",
  },
  {
    label: "Auto contrast",
    derive: { auto: "contrast" },
    tip: "Stretch the tones without changing the colours",
  },
  {
    label: "Auto colour",
    derive: { auto: "color" },
    tip: "Fix the tones and take out a colour cast",
  },
  { label: "Equalize", derive: "equalize", tip: "Spread the tones out evenly" },
];

export function PropertiesPanel({
  doc,
  state,
  layer,
  catalogue,
  fail,
}: {
  doc: string;
  state: ImageState;
  layer: LayerState;
  catalogue: NodeCatalogue;
  fail: (err: unknown) => void;
}) {
  const adj = layer.adjustment;
  const { values, change } = useLiveParams(adj?.params ?? {}, (patch) =>
    ipc.imageCommand(doc, "image.adjustment.set", { id: layer.id, params: patch }).catch(fail),
  );
  const histogram = useHistogram(doc, state, layer.id);
  if (!adj) return null;
  const info = catalogue.nodes.find((n) => n.id === adj.kind);
  const title =
    catalogue.adjustments.find(([id]) => id === adj.kind)?.[1] ?? info?.title ?? "Adjustment";
  const controls = info ? buildControls(info) : [];
  const editor = editorFor(adj.kind);
  const command = (kind: string, params: unknown) => {
    ipc.imageCommand(doc, kind, params).catch(fail);
  };
  const channelControl = controls.find((c) => c.id === "channel");
  const channel = channelControl
    ? (choiceOf(currentValue(channelControl, values)) ?? "rgb")
    : "rgb";
  const rest: Control[] =
    editor === "curves"
      ? controls.filter((c) => c.kind.type !== "curve")
      : editor === "levels"
        ? []
        : controls;
  const curves: CurveChannel[] = controls
    .filter((c) => c.kind.type === "curve")
    .map((c) => {
      const v = currentValue(c, values);
      return {
        id: c.id,
        label: c.id === "rgb" ? "RGB" : c.label,
        color: CHANNEL_COLORS[c.id] ?? "#d8d8d8",
        points: v.type === "curve" ? v.value : identityCurve(),
      };
    });
  const others = allLayers(state.layers).filter((l) => l.id !== layer.id && !l.adjustment);

  return (
    <section
      aria-label="Properties"
      className="flex flex-col gap-2.5 border-b border-line p-2.5"
      data-testid="properties"
    >
      <div className="flex items-center gap-1">
        <h3 className="min-w-0 flex-1 truncate text-xs font-medium text-fg-muted">
          Properties: {title}
        </h3>
        <IconButton
          size="sm"
          label="Put every setting back to how it started"
          icon={<RotateCcw className="size-3.5" />}
          onClick={() => {
            command("image.adjustment.set", { id: layer.id, params: {}, replace: true });
          }}
        />
      </div>
      <Presets
        key={adj.kind}
        kind={adj.kind}
        catalogue={catalogue}
        params={values}
        onPick={(params) => {
          command("image.adjustment.set", { id: layer.id, params, replace: true });
        }}
      />
      {adj.kind === "effect.curves" && (
        <div className="flex flex-wrap gap-1">
          {AUTO_BUTTONS.map((b) => (
            <Button
              key={b.label}
              size="sm"
              tooltip={`${b.tip}, working from the layers below`}
              icon={<Wand2 className="size-3" />}
              onClick={() => {
                command("image.adjustment.auto", { id: layer.id, derive: b.derive });
              }}
            >
              {b.label}
            </Button>
          ))}
        </div>
      )}
      {adj.kind === "effect.camera_raw" && (
        <Button
          size="sm"
          tooltip="Work out settings that suit the layers below"
          icon={<Wand2 className="size-3" />}
          onClick={() => {
            command("image.adjustment.auto", { id: layer.id, derive: "enhance" });
          }}
        >
          Enhance
        </Button>
      )}
      {adj.kind === "color.lut" && (
        <label className="flex items-center gap-1.5 text-xs">
          Look
          <select
            aria-label="Look"
            value={adj.lut?.name ?? ""}
            onChange={(e) => {
              ipc
                .imageLook(e.target.value)
                .then((lut) =>
                  ipc.imageCommand(doc, "image.adjustment.set", { id: layer.id, params: {}, lut }),
                )
                .catch(fail);
            }}
            className={select}
          >
            {adj.lut && !catalogue.looks.includes(adj.lut.name) && (
              <option value={adj.lut.name}>{adj.lut.name}</option>
            )}
            {catalogue.looks.map((l) => (
              <option key={l} value={l}>
                {l}
              </option>
            ))}
          </select>
        </label>
      )}
      {adj.kind === "effect.match_color" && (
        <label className="flex items-center gap-1.5 text-xs">
          Copy the colours of
          <select
            aria-label="Layer to match"
            value=""
            onChange={(e) => {
              if (e.target.value) {
                command("image.adjustment.match_from", {
                  id: layer.id,
                  source: Number(e.target.value),
                });
              }
            }}
            className={select}
          >
            <option value="">Pick a layer</option>
            {others.map((l) => (
              <option key={l.id} value={l.id}>
                {l.name}
              </option>
            ))}
          </select>
        </label>
      )}
      {editor === "curves" && (
        <CurveEditor
          curves={curves}
          histograms={Object.fromEntries(curves.map((c) => [c.id, channelCounts(histogram, c.id)]))}
          onChange={(id, points) => {
            change({ [id]: { type: "curve", value: points } });
          }}
        />
      )}
      {editor === "levels" && (
        <>
          {channelControl && (
            <ControlList controls={[channelControl]} params={values} onPatch={change} />
          )}
          <LevelsEditor
            levels={levelsFromParams(values)}
            histogram={channelCounts(histogram, channel)}
            channelLabel={channel === "rgb" ? "RGB" : channel}
            color={CHANNEL_COLORS[channel] ?? "#d8d8d8"}
            onChange={(next) => {
              const patch = levelsPatch(levelsFromParams(values), next);
              if (Object.keys(patch).length > 0) change(patch);
            }}
          />
        </>
      )}
      {adj.kind === "effect.camera_raw" && info ? (
        <CameraRawSections info={info} params={values} onPatch={change} />
      ) : (
        rest.length > 0 && <ControlList controls={rest} params={values} onPatch={change} />
      )}
    </section>
  );
}
