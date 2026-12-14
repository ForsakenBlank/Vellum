import { useEffect } from "react";
import { create } from "zustand";

import type { NodeCatalogue } from "../../../bindings/NodeCatalogue";
import type { NodeInfo } from "../../../bindings/NodeInfo";
import { ipc } from "../../../lib/ipc";

// the node catalogue never changes while the app runs, so it is asked for once and
// shared by every panel and dialog that builds controls from it.

interface Store {
  catalogue: NodeCatalogue | null;
  loading: boolean;
  load: () => void;
}

export const useCatalogueStore = create<Store>()((set, get) => ({
  catalogue: null,
  loading: false,
  load: () => {
    if (get().catalogue || get().loading) return;
    set({ loading: true });
    ipc
      .imageCatalogue()
      .then((catalogue) => {
        set({ catalogue, loading: false });
      })
      .catch(() => {
        set({ loading: false });
      });
  },
}));

/** the catalogue, or null while it loads */
export function useCatalogue(): NodeCatalogue | null {
  const catalogue = useCatalogueStore((s) => s.catalogue);
  const load = useCatalogueStore((s) => s.load);
  useEffect(() => {
    load();
  }, [load]);
  return catalogue;
}

export function nodeInfo(catalogue: NodeCatalogue | null, id: string): NodeInfo | undefined {
  return catalogue?.nodes.find((n) => n.id === id);
}
