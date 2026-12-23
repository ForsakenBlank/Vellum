import { open } from "@tauri-apps/plugin-dialog";
import { useEffect, useState } from "react";

import type { ImageState } from "../../../bindings/ImageState";
import type { LayerState } from "../../../bindings/LayerState";
import { ipc } from "../../../lib/ipc";
import { windowLabel } from "../../../lib/window";
import { useDocuments } from "../../../state/documents";
import { thumbKey } from "../geometry";

// what the window does for smart objects beyond the panel: placing files, reading linked
// ones again, relinking, and opening their contents in a tab of their own.

/** the pictures a smart object can be placed from */
export const PICTURE_EXTENSIONS = ["png", "jpg", "jpeg", "webp", "gif", "bmp", "tif", "tiff"];

export async function pickPicture(title: string): Promise<string | null> {
  const picked = await open({
    multiple: false,
    title,
    filters: [{ name: "Pictures", extensions: PICTURE_EXTENSIONS }],
  });
  const first: unknown = Array.isArray(picked) ? picked[0] : picked;
  return typeof first === "string" ? first : null;
}

/** asks for a picture and places it as a smart object, embedded or linked to the file */
export async function placeFile(doc: string, linked: boolean): Promise<void> {
  const path = await pickPicture(linked ? "Place linked" : "Place embedded");
  if (path) await ipc.imagePlace(doc, path, linked);
}

/** asks for a picture and points the smart object at it */
export async function relink(doc: string, layer: number): Promise<void> {
  const path = await pickPicture("Relink to file");
  if (path) await ipc.imageCommand(doc, "image.smart.replace", { id: layer, path });
}

/** reads a linked smart object's own file again */
export function updateFromFile(doc: string, layer: number): Promise<null> {
  return ipc.imageCommand(doc, "image.smart.replace", { id: layer });
}

/** opens the smart object's pixels in a tab. saving that tab updates the smart object. */
export async function editContents(doc: string, layer: number): Promise<void> {
  const inner = await ipc.imageOpenContents(doc, layer, windowLabel);
  useDocuments.getState().activate(inner.id);
}

/** the bit set on a layer id to ask `image_thumbnails` for its smart filter mask */
export const FILTER_MASK_BIT = 2 ** 31;

export function filterMaskKey(layer: number): string {
  return thumbKey(layer + FILTER_MASK_BIT, true);
}

/** every smart object in the tree, with its place in the layer list */
export function smartLayers(layers: readonly LayerState[]): LayerState[] {
  const out: LayerState[] = [];
  for (const l of layers) {
    if (l.smart) out.push(l);
    out.push(...smartLayers(l.children));
  }
  return out;
}

/** the smart objects that follow a file */
export function linkedLayers(layers: readonly LayerState[]): LayerState[] {
  return smartLayers(layers).filter((l) => l.smart?.linked != null);
}

/** how a smart object is described in the panel's tooltip and menus */
export function smartKind(layer: LayerState, missing: ReadonlySet<number>): string {
  if (!layer.smart) return "";
  if (layer.smart.linked === null) return "Smart object, kept inside this document";
  const name = layer.smart.linked.split(/[\\/]/).pop() ?? layer.smart.linked;
  return missing.has(layer.id)
    ? `Smart object, linked to ${name}, which is missing. Use Relink to file.`
    : `Smart object, linked to ${name}`;
}

/** the linked smart objects whose file is gone, asked for again whenever the picture changes */
export function useMissingLinks(doc: string, state: ImageState | null): ReadonlySet<number> {
  const [found, setFound] = useState<{ key: string; ids: ReadonlySet<number> }>({
    key: "",
    ids: new Set(),
  });
  // coming back to the window is when someone has just put a file back
  const [focused, setFocused] = useState(0);
  useEffect(() => {
    const again = () => {
      setFocused((n) => n + 1);
    };
    window.addEventListener("focus", again);
    return () => {
      window.removeEventListener("focus", again);
    };
  }, []);
  const linked = state ? linkedLayers(state.layers) : [];
  // the paths stand for the question: nothing is asked while no layer follows a file
  const key = linked.map((l) => `${String(l.id)}:${l.smart?.linked ?? ""}`).join("|");
  useEffect(() => {
    if (!key) return;
    let stale = false;
    ipc
      .imageMissingLinks(doc)
      .then((ids) => {
        if (!stale) setFound({ key, ids: new Set(ids) });
      })
      .catch(() => undefined);
    return () => {
      stale = true;
    };
  }, [doc, key, focused]);
  return key && found.key === key ? found.ids : NONE;
}

const NONE: ReadonlySet<number> = new Set();
