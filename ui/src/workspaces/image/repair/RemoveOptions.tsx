import { Button } from "../../../components/Button";
import { Check, Num } from "../optionControls";
import { useImageTools } from "../store";
import { removeObject, useRemover } from "./remover";

/** the options bar for the object remover */
export function RemoveOptions({
  doc,
  selected,
  fail,
}: {
  doc: string;
  /** something is selected, so that can be removed without painting */
  selected: boolean;
  fail: (err: unknown) => void;
}) {
  const t = useImageTools();
  const painted = useRemover((s) => (s.marks[doc] ?? []).length > 0);
  return (
    <>
      <Num
        label="Size"
        tip="Brush size. [ and ] change it"
        value={t.retouchBrush.size}
        min={1}
        max={2000}
        unit="px"
        onChange={(v) => {
          t.setBrush({ size: v });
        }}
      />
      <Check
        label="Remove after each stroke"
        tip="Off lets you paint over several places first, then remove them together"
        checked={t.removeAtOnce}
        onChange={(v) => {
          t.set({ removeAtOnce: v });
        }}
      />
      {(painted || !t.removeAtOnce) && (
        <>
          <Button
            size="sm"
            variant="primary"
            tooltip="Remove what you painted over (Enter)"
            disabled={!painted}
            onClick={() => void removeObject(doc, fail)}
          >
            Remove
          </Button>
          <Button
            size="sm"
            tooltip="Take the paint off again (Esc)"
            disabled={!painted}
            onClick={() => {
              useRemover.getState().clear(doc);
            }}
          >
            Clear
          </Button>
        </>
      )}
      {selected && !painted && (
        <Button
          size="sm"
          tooltip="Remove what is selected, without painting"
          onClick={() => void removeObject(doc, fail)}
        >
          Remove selection
        </Button>
      )}
      <span className="text-2xs text-fg-subtle">
        Paint over something, its shadow too. The result goes on a new layer
      </span>
    </>
  );
}
