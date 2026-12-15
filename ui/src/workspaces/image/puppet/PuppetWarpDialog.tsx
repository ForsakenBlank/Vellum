import { Pin as PinIcon } from "lucide-react";
import { useEffect, useMemo, useState } from "react";

import type { ImageState } from "../../../bindings/ImageState";
import type { LayerState } from "../../../bindings/LayerState";
import type { Pin } from "../../../bindings/Pin";
import { Button } from "../../../components/Button";
import type { ViewportApi, ViewportTool } from "../../../components/viewport/tool";
import { ipc } from "../../../lib/ipc";
import { Check, Num, Pick } from "../optionControls";
import { latest } from "../toolKit";
import { WarpPanel } from "../warp/WarpPanel";
import { DENSITIES, type DensityId, densityFactor, warpArea } from "../warp/meshMath";
import { useLive } from "../warp/useLive";
import { useWarpSession } from "../warp/warpSession";
import { puppetTool } from "./puppetTool";

/**
 * puppet warp: pins on the layer, and a mesh drawn over it that bends around them. the
 * engine bends the picture on the gpu as a pin is dragged; ok commits it as one step.
 */
export function PuppetWarpDialog({
  doc,
  layer,
  state,
  view,
  fail,
  onTool,
  onClose,
}: {
  doc: string;
  layer: LayerState;
  state: ImageState;
  view: ViewportApi | null;
  fail: (err: unknown) => void;
  onTool: (tool: ViewportTool | null) => void;
  onClose: () => void;
}) {
  const session = useWarpSession(doc, layer.id, fail);
  const { enqueue } = session;
  const [pins, setPinsState] = useState<Pin[]>([]);
  const [picked, setPicked] = useState<number | null>(null);
  const [rigidity, setRigidity] = useState(1);
  const [density, setDensity] = useState<DensityId>("normal");
  const [showMesh, setShowMesh] = useState(true);
  // the tool reads these on every pointer move, so they live in refs as well as state
  const live = useLive<{
    pins: Pin[];
    picked: number | null;
    rigidity: number;
    density: DensityId;
    showMesh: boolean;
  }>({ pins: [], picked: null, rigidity: 1, density: "normal", showMesh: true });
  useEffect(() => {
    live.set({ ...live.get(), showMesh });
    view?.redraw();
  }, [live, pins, picked, rigidity, density, showMesh, view]);

  const area = useMemo(
    () => warpArea(layer.bounds, { width: state.width, height: state.height }),
    [layer.bounds, state.width, state.height],
  );

  const send = useMemo(
    () =>
      latest((next: { pins: Pin[]; rigidity: number }) =>
        enqueue(() => ipc.imagePuppet(doc, next.pins, next.rigidity)).catch(fail),
      ),
    [doc, enqueue, fail],
  );
  const edit = useMemo(
    () => (next: Pin[], at: number | null) => {
      live.set({ ...live.get(), pins: next, picked: at });
      setPinsState(next);
      setPicked(at);
      send({ pins: next, rigidity: live.get().rigidity });
    },
    [send, live],
  );

  const tool = useMemo(
    () =>
      puppetTool({
        pins: () => live.get().pins,
        edit,
        picked: () => live.get().picked,
        rigidity: () => live.get().rigidity,
        density: () => densityFactor(live.get().density),
        showMesh: () => live.get().showMesh,
        area,
      }),
    [edit, area, live],
  );
  useEffect(() => {
    onTool(tool);
    return () => {
      onTool(null);
    };
  }, [tool, onTool]);

  const changeRigidity = (value: number) => {
    setRigidity(value);
    live.set({ ...live.get(), rigidity: value });
    send({ pins: live.get().pins, rigidity: value });
  };
  const changeDensity = (id: DensityId) => {
    setDensity(id);
    live.set({ ...live.get(), density: id });
    // the mesh is made when the session opens, so a new density opens it again
    void session
      .end(false, "")
      .then(() => session.begin(densityFactor(id)))
      .then(() => {
        send({ pins: live.get().pins, rigidity: live.get().rigidity });
      });
  };

  const ok = () => {
    session
      .end(true, "Puppet warp")
      .then(onClose)
      .catch((err: unknown) => {
        fail(err);
      });
  };
  const cancel = () => {
    void session
      .end(false, "")
      .catch(() => undefined)
      .then(onClose);
  };

  return (
    <WarpPanel
      title="Puppet warp"
      label="Puppet warp"
      icon={PinIcon}
      subtitle={`on ${layer.name}`}
      testId="puppet-warp"
      busy={!session.ready}
      onOk={ok}
      onCancel={cancel}
      onKeyDown={(e) => {
        if ((e.target as HTMLElement).matches("input, select, textarea")) return;
        if ((e.key === "Delete" || e.key === "Backspace") && picked !== null) {
          edit(
            pins.filter((_, i) => i !== picked),
            null,
          );
        }
      }}
    >
      <div className="flex flex-col gap-1.5">
        <Num
          label="Rigidity"
          tip="High keeps the layer stiff like a puppet. Low lets it stretch like rubber"
          value={Math.round(rigidity * 100)}
          min={0}
          max={100}
          unit="%"
          onChange={(v) => {
            changeRigidity(v / 100);
          }}
        />
        <Pick<DensityId>
          label="Mesh density"
          value={density}
          options={DENSITIES.map((d): [DensityId, string] => [d.id, d.label.split(" ")[0] ?? d.id])}
          onChange={changeDensity}
        />
        <Check
          label="Show mesh"
          tip="Draw the mesh over the layer"
          checked={showMesh}
          onChange={setShowMesh}
        />
      </div>
      <div className="flex items-center gap-2">
        <p className="flex-1 text-xs text-fg-muted" aria-live="polite">
          {pins.length === 0
            ? "No pins yet"
            : pins.length === 1
              ? "1 pin"
              : `${String(pins.length)} pins`}
        </p>
        <Button
          size="sm"
          tooltip="Take every pin off and put the layer back"
          disabled={pins.length === 0}
          onClick={() => {
            edit([], null);
          }}
        >
          Remove all pins
        </Button>
      </div>
      <p className="text-2xs text-fg-subtle">
        Click the picture to add a pin. Drag a pin to bend the layer around it. Alt click a pin to
        remove it, or press Delete to remove the one you picked last. One pin moves the whole layer,
        so add a second to hold the rest in place.
      </p>
    </WarpPanel>
  );
}
