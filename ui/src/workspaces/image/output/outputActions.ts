import { open, save } from "@tauri-apps/plugin-dialog";

import type { LayerExport } from "../../../bindings/LayerExport";
import type { LayerState } from "../../../bindings/LayerState";
import { ipc } from "../../../lib/ipc";
import { useUi } from "../../../state/ui";

// the file menu's saving and exporting. every one of them hands the work to a job, so the
// window never waits, and says so in a toast.

const stemOf = (title: string) => title.replace(/\.[^.]+$/, "") || "Untitled";

/** a photoshop file name always ends in .psd or .psb, whatever the dialog let through */
export function photoshopName(path: string): string {
  return /\.(psd|psb)$/i.test(path) ? path : `${path}.psd`;
}

export async function saveAsPhotoshop(doc: string, title: string): Promise<void> {
  const picked = await save({
    title: `Save ${title} as a Photoshop file`,
    defaultPath: `${stemOf(title)}.psd`,
    filters: [
      { name: "Photoshop file", extensions: ["psd"] },
      { name: "Large Photoshop file (over 2 GB or 30000 pixels)", extensions: ["psb"] },
    ],
  });
  if (!picked) return;
  await ipc.imageSavePsd(doc, photoshopName(picked));
  useUi.getState().toast({
    level: "info",
    title: "Saving the Photoshop file",
    body: "It is being saved with its layers. Text, shape and smart object layers are saved as the pixels they draw. The jobs panel shows when it is done.",
  });
}

/** asks for a folder, or null when the person cancels */
export async function pickFolder(title: string): Promise<string | null> {
  const picked = await open({ title, directory: true, multiple: false });
  return typeof picked === "string" ? picked : null;
}

/** how many layers export layers would write, for the button and a hint */
export function layerCount(
  layers: readonly LayerState[],
  how: Pick<LayerExport, "hidden" | "insideGroups">,
): number {
  let n = 0;
  for (const l of layers) {
    if (!l.visible && !how.hidden) continue;
    if (l.adjustment) continue;
    if (l.group && how.insideGroups) n += layerCount(l.children, how);
    else n += 1;
  }
  return n;
}
