import { useEffect, useMemo, useState } from "react";

import type { JobId } from "../../../bindings/JobId";
import { Button } from "../../../components/Button";
import { Dialog } from "../../../components/Dialog";
import { ipc } from "../../../lib/ipc";
import { useJobs } from "../../../state/jobs";
import { GENERIC_FAMILIES, resetPreviews, useFonts } from "./fonts";

// the fonts a picture uses that this computer does not have. each can be downloaded from
// google fonts (when it is there) or replaced with an installed font. until then the text
// keeps the look it was saved with.

export function MissingFontsDialog({
  doc,
  open,
  families,
  fail,
  onClose,
}: {
  doc: string;
  open: boolean;
  families: string[];
  fail: (err: unknown) => void;
  onClose: () => void;
}) {
  const fonts = useFonts();
  const jobs = useJobs((s) => s.jobs);
  const [replace, setReplace] = useState<Record<string, string>>({});
  const [downloads, setDownloads] = useState<Record<string, JobId>>({});
  const [done, setDone] = useState<Set<string>>(new Set());
  const { load, loadGoogle } = fonts;

  useEffect(() => {
    if (!open) return;
    void load();
    void loadGoogle();
  }, [open, load, loadGoogle]);

  const inGoogle = useMemo(
    () => new Map((fonts.google ?? []).map((g) => [g.family.toLowerCase(), g])),
    [fonts.google],
  );
  const finishedKey = Object.entries(downloads)
    .filter(([, id]) => jobs[id]?.state === "completed")
    .map(([f]) => f)
    .join("|");
  useEffect(() => {
    if (!finishedKey) return;
    resetPreviews();
    void load(true);
  }, [finishedKey, load]);
  const downloaded = new Set(finishedKey ? finishedKey.split("|") : []);

  const installed = [...GENERIC_FAMILIES, ...(fonts.families ?? []).map((f) => f.name)];
  const left = families.filter((f) => !done.has(f) && !downloaded.has(f));

  return (
    <Dialog
      open={open}
      onOpenChange={(o) => {
        if (!o) onClose();
      }}
      title="Missing fonts"
      description="This picture uses fonts this computer does not have. Their text keeps the look it was saved with until you download or replace them."
      width="34rem"
      footer={
        <Button variant="primary" tooltip="Close. The text keeps its saved look" onClick={onClose}>
          {left.length === 0 ? "Done" : "Keep as is"}
        </Button>
      }
    >
      <ul aria-label="Missing fonts" className="flex flex-col gap-2 px-5 pb-2">
        {families.map((family) => {
          const google = inGoogle.get(family.toLowerCase());
          const job = downloads[family];
          const snap = job === undefined ? undefined : jobs[job];
          const busy =
            snap !== undefined && !["completed", "failed", "cancelled"].includes(snap.state);
          const fixed = done.has(family) || downloaded.has(family);
          const pick = replace[family] ?? "sans-serif";
          return (
            <li key={family} className="flex flex-col gap-1.5 rounded-md border border-line p-2">
              <div className="flex items-center gap-2">
                <span className="min-w-0 flex-1 truncate text-sm font-medium">{family}</span>
                {fixed ? (
                  <span className="text-xs text-success">Fixed</span>
                ) : google ? (
                  <Button
                    size="sm"
                    disabled={busy}
                    tooltip={`Download ${family} from Google Fonts. It runs in the jobs panel`}
                    onClick={() => {
                      ipc
                        .imageDownloadFont(google)
                        .then((id) => {
                          setDownloads((d) => ({ ...d, [family]: id }));
                        })
                        .catch(fail);
                    }}
                  >
                    {busy
                      ? `Downloading ${String(Math.round((snap.progress ?? 0) * 100))}%`
                      : "Download"}
                  </Button>
                ) : (
                  <span className="text-2xs text-fg-subtle">
                    {fonts.google
                      ? "Not on Google Fonts"
                      : fonts.googleError
                        ? "Google Fonts is out of reach"
                        : "Checking Google Fonts…"}
                  </span>
                )}
              </div>
              {snap?.state === "failed" && (
                <p className="text-2xs text-danger">{snap.error ?? "The download failed."}</p>
              )}
              {!fixed && (
                <div className="flex items-center gap-2">
                  <span className="text-2xs text-fg-subtle">Replace with</span>
                  <select
                    aria-label={`Replace ${family} with`}
                    value={pick}
                    onChange={(e) => {
                      setReplace((r) => ({ ...r, [family]: e.target.value }));
                    }}
                    className="h-6 min-w-0 flex-1 rounded-md border border-line bg-raised px-1 text-xs text-fg"
                  >
                    {installed.map((f) => (
                      <option key={f} value={f}>
                        {f}
                      </option>
                    ))}
                  </select>
                  <Button
                    size="sm"
                    tooltip={`Use ${pick} wherever this picture uses ${family}`}
                    onClick={() => {
                      ipc
                        .imageCommand(doc, "image.text.replace_font", {
                          from: family,
                          // weight 0 keeps each layer's own weight
                          to: { family: pick, weight: 0, italic: false },
                        })
                        .then(() => {
                          setDone((d) => new Set([...d, family]));
                        })
                        .catch(fail);
                    }}
                  >
                    Replace
                  </Button>
                </div>
              )}
            </li>
          );
        })}
      </ul>
    </Dialog>
  );
}
