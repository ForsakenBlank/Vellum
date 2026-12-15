import { Sparkles } from "lucide-react";
import { useEffect, useMemo, useState } from "react";

import type { LayerState } from "../../../bindings/LayerState";
import type { NodeCatalogue } from "../../../bindings/NodeCatalogue";
import type { StylePreview } from "../../../bindings/StylePreview";
import { Button } from "../../../components/Button";
import { ipc } from "../../../lib/ipc";
import type { ImageState } from "../../../bindings/ImageState";
import { WarpPanel } from "../warp/WarpPanel";
import { EffectSettings } from "./EffectSettings";
import { Check } from "./StyleControls";
import {
  EFFECTS,
  type EffectKey,
  isEmpty,
  isOn,
  normalizeStyle,
  sameStyle,
  setOn,
} from "./styleModel";
import { deleteStyle, saveStyle, stylesList } from "./styleStore";

/** the layer style dialog. like camera raw it takes over the side panels, so the picture
 * stays on screen and shows every change live. nothing reaches the document until ok,
 * which is one undoable step, and cancel leaves the layer as it was. */
export function LayerStyleDialog({
  doc,
  layer,
  state,
  catalogue,
  fail,
  onPreview,
  onClose,
}: {
  doc: string;
  layer: LayerState;
  state: ImageState;
  catalogue: NodeCatalogue;
  fail: (err: unknown) => void;
  onPreview: (preview: StylePreview | null) => void;
  onClose: () => void;
}) {
  const initial = useMemo(() => normalizeStyle(layer.style), [layer.style]);
  const [style, setStyle] = useState(initial);
  const [picked, setPicked] = useState<EffectKey>(
    () => EFFECTS.find((e) => isOn(initial, e.key))?.key ?? "dropShadow",
  );
  const [live, setLive] = useState(true);
  const [name, setName] = useState("");
  const [, bump] = useState(0);
  const patterns = catalogue.patterns;
  const saved = stylesList(catalogue.styles);

  useEffect(() => {
    onPreview(live ? { layer: layer.id, style: isEmpty(style) ? null : style } : null);
  }, [layer.id, style, live, onPreview]);
  useEffect(
    () => () => {
      onPreview(null);
    },
    [onPreview],
  );

  const ok = () => {
    if (sameStyle(style, initial)) {
      onClose();
      return;
    }
    ipc
      .imageCommand(doc, "image.style.set", {
        ids: [layer.id],
        style: isEmpty(style) ? null : style,
      })
      .then(onClose)
      .catch(fail);
  };

  return (
    <WarpPanel
      title="Layer style"
      label="Layer style"
      icon={Sparkles}
      subtitle={`on ${layer.name}`}
      testId="layer-style"
      width="w-[34rem]"
      okTooltip="Apply the style as one step you can undo"
      busy={false}
      onOk={ok}
      onCancel={onClose}
    >
      <div className="flex min-h-0 gap-3">
        <div className="flex w-44 shrink-0 flex-col gap-2">
          <ul aria-label="Effects" className="flex flex-col gap-0.5">
            {EFFECTS.map((e) => {
              const on = isOn(style, e.key);
              return (
                <li
                  key={e.key}
                  className={`flex items-center gap-1.5 rounded-md px-1.5 py-1 ${picked === e.key ? "bg-accent-soft" : "hover:bg-elevated"}`}
                >
                  <input
                    type="checkbox"
                    aria-label={e.label}
                    checked={on}
                    onChange={(ev) => {
                      setStyle((s) => setOn(s, e.key, ev.target.checked, patterns));
                      if (ev.target.checked) setPicked(e.key);
                    }}
                    className="accent-(--accent)"
                  />
                  <button
                    type="button"
                    aria-label={`Settings for ${e.label}`}
                    aria-current={picked === e.key}
                    onClick={() => {
                      setPicked(e.key);
                      if (!on) setStyle((s) => setOn(s, e.key, true, patterns));
                    }}
                    className="min-w-0 flex-1 truncate text-left text-xs"
                  >
                    {e.label}
                  </button>
                </li>
              );
            })}
          </ul>
          <Check
            label="Preview"
            checked={live}
            onChange={(v) => {
              setLive(v);
            }}
          />
          <label className="flex flex-col gap-1 text-2xs text-fg-subtle">
            Start from a style
            <select
              aria-label="Start from a style"
              value=""
              onChange={(e) => {
                const found = saved.find((p) => p.name === e.target.value);
                if (found) setStyle(normalizeStyle(structuredClone(found.style)));
              }}
              className="h-6 rounded-md border border-line bg-raised px-1 text-xs text-fg"
            >
              <option value="">Pick one…</option>
              {saved.map((p) => (
                <option key={p.name} value={p.name}>
                  {p.name}
                </option>
              ))}
            </select>
          </label>
          <div className="flex flex-col gap-1">
            <input
              value={name}
              placeholder="Name this style"
              aria-label="Style name"
              onChange={(e) => {
                setName(e.target.value);
              }}
              className="h-6 rounded-md border border-line bg-raised px-1.5 text-xs"
            />
            <Button
              size="sm"
              tooltip="Keep these settings in the styles panel, to use on other layers"
              disabled={name.trim() === "" || isEmpty(style)}
              onClick={() => {
                if (!saveStyle(name, style, catalogue.styles)) {
                  fail("That name belongs to a style that came with Vellum. Pick another name.");
                  return;
                }
                setName("");
                bump((n) => n + 1);
              }}
            >
              Save as a style
            </Button>
            {saved.some((p) => !p.builtIn) && (
              <select
                aria-label="Delete a saved style"
                value=""
                onChange={(e) => {
                  if (e.target.value) {
                    deleteStyle(e.target.value);
                    bump((n) => n + 1);
                  }
                }}
                className="h-6 rounded-md border border-line bg-raised px-1 text-xs text-fg"
              >
                <option value="">Delete a saved style…</option>
                {saved
                  .filter((p) => !p.builtIn)
                  .map((p) => (
                    <option key={p.name} value={p.name}>
                      {p.name}
                    </option>
                  ))}
              </select>
            )}
          </div>
          <Button
            size="sm"
            variant="ghost"
            tooltip="Put every effect back to how the layer started"
            disabled={sameStyle(style, initial)}
            onClick={() => {
              setStyle(initial);
            }}
          >
            Reset
          </Button>
        </div>
        <div className="flex min-w-0 flex-1 flex-col gap-3" data-testid="effect-settings">
          {isOn(style, picked) ? (
            <EffectSettings
              style={style}
              effect={picked}
              patterns={patterns}
              layer={layer.bounds}
              canvas={{ width: state.width, height: state.height }}
              onChange={setStyle}
            />
          ) : (
            <p className="py-4 text-xs text-fg-muted">
              Tick an effect on the left to add it to this layer.
            </p>
          )}
        </div>
      </div>
    </WarpPanel>
  );
}
