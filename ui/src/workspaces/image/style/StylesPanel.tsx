import { Sparkles, Trash2 } from "lucide-react";
import { useState } from "react";

import type { LayerState } from "../../../bindings/LayerState";
import type { NodeCatalogue } from "../../../bindings/NodeCatalogue";
import { Button, IconButton } from "../../../components/Button";
import { ipc } from "../../../lib/ipc";
import { activeEffects, canStyle, isEmpty, normalizeStyle } from "./styleModel";
import { deleteStyle, saveStyle, stylesList } from "./styleStore";

/** the styles panel: click a style to give it to the active layer. styles saved here come
 * from a layer's own style, and can be deleted again. */
export function StylesPanel({
  doc,
  layer,
  catalogue,
  fail,
}: {
  doc: string;
  layer: LayerState | undefined;
  catalogue: NodeCatalogue | null;
  fail: (err: unknown) => void;
}) {
  const [name, setName] = useState("");
  const [, bump] = useState(0);
  const builtIn = catalogue?.styles ?? [];
  const list = stylesList(builtIn);
  const styleable = layer !== undefined && canStyle(layer);
  const own = normalizeStyle(layer?.style);

  return (
    <section
      id="styles-panel"
      aria-label="Styles"
      className="flex flex-col gap-1.5 border-b border-line px-2.5 py-2"
    >
      <h3 className="flex items-center gap-1.5 text-xs font-semibold text-fg-muted">
        <Sparkles className="size-3.5" />
        Styles
      </h3>
      <ul className="flex flex-col gap-0.5" aria-label="Style presets">
        {list.map((p) => (
          <li key={`${p.builtIn ? "b" : "s"}-${p.name}`} className="flex items-center gap-1">
            <button
              type="button"
              disabled={!styleable}
              title={
                styleable
                  ? `${activeEffects(p.style).join(", ")}. Click to give it to ${layer.name}.`
                  : "Pick a layer with pixels first."
              }
              onClick={() => {
                if (!layer) return;
                ipc
                  .imageCommand(doc, "image.style.set", { ids: [layer.id], style: p.style })
                  .catch(fail);
              }}
              className="min-w-0 flex-1 truncate rounded-md px-2 py-1 text-left text-xs enabled:hover:bg-elevated disabled:opacity-50"
            >
              {p.name}
            </button>
            {!p.builtIn && (
              <IconButton
                size="sm"
                label={`Delete the style ${p.name}`}
                icon={<Trash2 className="size-3.5" />}
                onClick={() => {
                  deleteStyle(p.name);
                  bump((n) => n + 1);
                }}
              />
            )}
          </li>
        ))}
      </ul>
      <div className="flex items-center gap-1">
        <input
          value={name}
          placeholder="Name for this layer's style"
          aria-label="Name for the new style"
          onChange={(e) => {
            setName(e.target.value);
          }}
          className="h-6 min-w-0 flex-1 rounded-md border border-line bg-raised px-1.5 text-xs"
        />
        <Button
          size="sm"
          tooltip="Save the active layer's style here, to use on other layers"
          disabled={name.trim() === "" || !layer || isEmpty(own)}
          onClick={() => {
            if (!saveStyle(name, own, builtIn)) {
              fail("That name belongs to a style that came with Vellum. Pick another name.");
              return;
            }
            setName("");
            bump((n) => n + 1);
          }}
        >
          Save
        </Button>
      </div>
    </section>
  );
}
