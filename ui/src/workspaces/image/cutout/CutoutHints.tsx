import { Kbd } from "../../../components/Kbd";

const HINTS: [string[], string][] = [
  [["X"], "swap keep and erase"],
  [["Alt"], "swap for one stroke or click"],
  [["C"], "brush or click objects"],
  [["[", "]"], "brush size"],
  [["F"], "next view"],
  [["Space"], "move around"],
];

/** takes the place of the tool options while the remove background mode is open */
export function CutoutHints() {
  return (
    <div
      role="note"
      aria-label="Remove background keys"
      className="flex min-h-9 shrink-0 flex-wrap items-center gap-x-5 gap-y-1 border-b border-line bg-panel px-3 py-1 text-xs text-fg-muted"
    >
      <span className="text-fg">
        Paint on the photo, or click objects in it, to choose what stays.
      </span>
      {HINTS.map(([keys, what]) => (
        <span key={what} className="flex items-center gap-1.5">
          {keys.map((k) => (
            <Kbd key={k} chord={k} />
          ))}
          {what}
        </span>
      ))}
    </div>
  );
}
