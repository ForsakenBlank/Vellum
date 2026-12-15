import { Waves } from "lucide-react";
import { useEffect, useRef } from "react";

import type { TextWarp } from "../../../bindings/TextWarp";
import type { WarpStyle } from "../../../bindings/WarpStyle";
import { WarpPanel } from "../warp/WarpPanel";
import { NumberField } from "../adjust/NumberField";
import { WARP_STYLES } from "./textModel";
import { cancelText, commitText, setTextStyle, useTextSession } from "./textSession";

// warp text. it works on the open type tool session (opening one on the picked text layer
// if none is open), so the canvas shows the bend live and nothing reaches the document
// until ok, which is one step. the text stays text: it can still be edited and re-warped.

const NONE: TextWarp = { style: "arc", bend: 0, horizontal: 0, vertical: 0 };

function Slider({
  label,
  value,
  onChange,
}: {
  label: string;
  value: number;
  onChange: (v: number) => void;
}) {
  return (
    <label className="flex flex-col gap-1 text-xs text-fg-muted">
      <span className="flex items-center justify-between">
        {label}
        <NumberField
          label={`${label} value`}
          value={Math.round(value)}
          min={-100}
          max={100}
          onChange={(v) => {
            onChange(Math.min(100, Math.max(-100, v)));
          }}
          className="w-14"
        />
      </span>
      <input
        type="range"
        aria-label={label}
        min={-100}
        max={100}
        value={value}
        onChange={(e) => {
          onChange(Number(e.target.value));
        }}
        className="accent-(--accent)"
      />
    </label>
  );
}

export function WarpTextPanel({
  doc,
  openedSession,
  fail,
  onClose,
}: {
  doc: string;
  /** the panel opened the session itself, so cancel closes it again */
  openedSession: boolean;
  fail: (err: unknown) => void;
  onClose: () => void;
}) {
  const session = useTextSession((s) => (s.session?.doc === doc ? s.session : null));
  const before = useRef(session?.text.warp ?? null);
  const warp = session?.text.warp ?? null;
  const shown = warp ?? NONE;
  const style: WarpStyle | "none" = warp ? warp.style : "none";

  // the session went (committed or cancelled elsewhere): nothing left to warp
  const gone = session === null;
  useEffect(() => {
    if (gone) onClose();
  }, [gone, onClose]);

  const set = (patch: Partial<TextWarp>) => {
    setTextStyle({ warp: { ...shown, ...patch } });
  };
  const cancel = () => {
    if (openedSession) cancelText();
    else setTextStyle({ warp: before.current });
    onClose();
  };
  const ok = () => {
    if (openedSession) commitText().catch(fail);
    onClose();
  };

  return (
    <WarpPanel
      title="Warp text"
      label="Warp text"
      icon={Waves}
      subtitle="Bend the text. It stays editable"
      testId="warp-text"
      busy={false}
      onOk={ok}
      onCancel={cancel}
    >
      <label className="flex flex-col gap-1 text-xs text-fg-muted">
        Style
        <select
          aria-label="Warp style"
          value={style}
          onChange={(e) => {
            const v = e.target.value;
            setTextStyle({
              warp:
                v === "none"
                  ? null
                  : { ...shown, style: v as WarpStyle, bend: warp ? shown.bend : 50 },
            });
          }}
          className="h-7 rounded-md border border-line bg-raised px-1 text-xs text-fg"
        >
          <option value="none">None</option>
          {WARP_STYLES.map(([id, label]) => (
            <option key={id} value={id}>
              {label}
            </option>
          ))}
        </select>
      </label>
      <Slider
        label="Bend"
        value={shown.bend}
        onChange={(v) => {
          set({ bend: v });
        }}
      />
      <Slider
        label="Horizontal distortion"
        value={shown.horizontal}
        onChange={(v) => {
          set({ horizontal: v });
        }}
      />
      <Slider
        label="Vertical distortion"
        value={shown.vertical}
        onChange={(v) => {
          set({ vertical: v });
        }}
      />
      <p className="text-2xs text-fg-subtle">
        The bend follows the text&apos;s outlines, so it stays sharp at any size.
      </p>
    </WarpPanel>
  );
}
