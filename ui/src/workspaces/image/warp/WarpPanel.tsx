import type { LucideIcon } from "lucide-react";
import { X } from "lucide-react";
import type { ReactNode } from "react";

import { Button, IconButton } from "../../../components/Button";

/**
 * the frame liquify and puppet warp share. like camera raw it takes over the side panels,
 * so the picture stays on screen and shows the warp as it is made. nothing reaches the
 * document until ok, which is one undoable step; cancel leaves it as it was.
 */
export function WarpPanel({
  title,
  label,
  icon: Icon,
  subtitle,
  testId,
  children,
  busy,
  onOk,
  onCancel,
  onKeyDown,
  width = "w-80",
  okTooltip = "Apply the warp as one step you can undo",
  okLabel = "OK",
  cancelTooltip = "Leave the picture as it was. Esc",
}: {
  title: string;
  label: string;
  icon: LucideIcon;
  subtitle: string;
  testId: string;
  children: ReactNode;
  busy: boolean;
  onOk: () => void;
  onCancel: () => void;
  onKeyDown?: (event: React.KeyboardEvent<HTMLDivElement>) => void;
  /** a tailwind width, for panels with more to show */
  width?: string;
  okTooltip?: string;
  okLabel?: string;
  cancelTooltip?: string;
}) {
  return (
    <div
      role="dialog"
      aria-label={label}
      aria-modal="false"
      data-testid={testId}
      className={`flex h-full min-h-0 ${width} shrink-0 flex-col border-l border-line bg-panel`}
      onKeyDown={(e) => {
        if (e.key === "Escape") {
          onCancel();
          return;
        }
        onKeyDown?.(e);
      }}
    >
      <header className="flex items-center gap-2 border-b border-line px-3 py-2">
        <Icon className="size-4 text-accent-text" />
        <div className="min-w-0 flex-1">
          <h2 className="text-sm font-semibold">{title}</h2>
          <p className="truncate text-2xs text-fg-muted">{subtitle}</p>
        </div>
        <IconButton
          size="sm"
          label="Close without changing the picture"
          icon={<X className="size-4" />}
          onClick={onCancel}
        />
      </header>
      <div className="flex min-h-0 flex-1 flex-col gap-3 overflow-y-auto p-3">{children}</div>
      <footer className="flex gap-2 border-t border-line p-3">
        <Button variant="secondary" tooltip={cancelTooltip} className="flex-1" onClick={onCancel}>
          Cancel
        </Button>
        <Button
          variant="primary"
          tooltip={okTooltip}
          className="flex-1"
          disabled={busy}
          onClick={onOk}
        >
          {okLabel}
        </Button>
      </footer>
    </div>
  );
}
