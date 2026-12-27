import { Copy, ScanText, X } from "lucide-react";
import { useCallback, useEffect, useRef, useState } from "react";

import type { OcrLanguage } from "../../../bindings/OcrLanguage";
import { Button, IconButton } from "../../../components/Button";
import { ipc } from "../../../lib/ipc";
import { useUi } from "../../../state/ui";
import { AiProgress } from "../AiProgress";
import { useAiJob } from "../useAiJob";
import { readOf } from "./textModel";

const KEY = "vellum.ocr.language";

function savedLanguage(): OcrLanguage {
  try {
    return localStorage.getItem(KEY) === "latin" ? "latin" : "english";
  } catch {
    return "english";
  }
}

/** reads the text in the picture or the selection, and shows it ready to copy */
export function TextPanel({
  doc,
  selected,
  fail,
  onClose,
}: {
  doc: string;
  /** something is selected, so only that is read */
  selected: boolean;
  fail: (err: unknown) => void;
  onClose: () => void;
}) {
  const [language, setLanguage] = useState<OcrLanguage>(savedLanguage);
  const { job, working, error, start, stop } = useAiJob(doc, "Read text", fail);
  const found = readOf(job);
  // what the person has typed over the result
  const [edited, setEdited] = useState<{ of: number; text: string } | null>(null);
  const text = edited && edited.of === job?.id ? edited.text : (found?.text ?? "");

  const read = useCallback(
    (with_: OcrLanguage) => {
      start(() => ipc.imageReadText(doc, with_));
    },
    [doc, start],
  );
  const begun = useRef(false);
  useEffect(() => {
    if (begun.current) return;
    begun.current = true;
    read(language);
  }, [read, language]);

  const copy = () => {
    navigator.clipboard
      .writeText(text)
      .then(() => {
        useUi.getState().toast({ level: "info", title: "Text copied" });
      })
      .catch(fail);
  };

  return (
    <div
      role="dialog"
      aria-label="Text in the picture"
      aria-modal="false"
      data-testid="text-panel"
      className="flex h-full min-h-0 w-80 shrink-0 flex-col border-l border-line bg-panel"
      onKeyDown={(e) => {
        if (e.key === "Escape") onClose();
      }}
    >
      <header className="flex items-center gap-2 border-b border-line px-3 py-2">
        <ScanText className="size-4 text-accent-text" />
        <div className="min-w-0 flex-1">
          <h2 className="text-sm font-semibold">Text in the picture</h2>
          <p className="truncate text-2xs text-fg-muted">
            {selected ? "Reads inside the selection" : "Reads the whole picture"}
          </p>
        </div>
        <IconButton size="sm" label="Close" icon={<X className="size-4" />} onClick={onClose} />
      </header>
      <div className="flex min-h-0 flex-1 flex-col gap-3 p-3">
        <label className="flex items-center justify-between gap-2 text-xs">
          <span className="shrink-0">Language</span>
          <select
            aria-label="Language of the text"
            value={language}
            disabled={working}
            onChange={(e) => {
              const next = e.target.value === "latin" ? "latin" : "english";
              setLanguage(next);
              try {
                localStorage.setItem(KEY, next);
              } catch {
                // only a convenience
              }
              read(next);
            }}
            className="h-6 min-w-0 flex-1 rounded-md border border-line bg-raised px-1.5 text-xs"
          >
            <option value="english">English</option>
            <option value="latin">French, German, Spanish and others</option>
          </select>
        </label>
        {job && working && <AiProgress job={job} label="Reading the text" onStop={stop} />}
        {!working && error && (
          <p role="alert" className="text-2xs text-danger">
            {error}
          </p>
        )}
        {found && !working && found.text === "" && (
          <p className="text-2xs text-fg-muted">
            No text was found. Select the area with the words and read it again, which gives the
            reader a closer look.
          </p>
        )}
        <textarea
          aria-label="Text found"
          value={text}
          onChange={(e) => {
            if (job) setEdited({ of: job.id, text: e.target.value });
          }}
          spellCheck={false}
          className="min-h-0 flex-1 resize-none rounded-md border border-line bg-raised p-2 font-mono text-xs select-text"
        />
      </div>
      <footer className="flex gap-2 border-t border-line p-3">
        <Button
          variant="secondary"
          className="flex-1"
          tooltip="Read again, for example after selecting an area"
          disabled={working}
          onClick={() => {
            read(language);
          }}
        >
          Read again
        </Button>
        <Button
          variant="primary"
          className="flex-1"
          tooltip="Copy all of the text"
          icon={<Copy className="size-3.5" />}
          disabled={text === ""}
          onClick={copy}
        >
          Copy text
        </Button>
      </footer>
    </div>
  );
}
