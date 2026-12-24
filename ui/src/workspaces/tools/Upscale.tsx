// upscale: pick how much bigger and what to save, then every photo in the list is redrawn
// in turn by the model.

import type { DocumentInfo } from "../../bindings/DocumentInfo";
import type { ExportFormat } from "../../bindings/ExportFormat";
import type { UpscaleModel } from "../../bindings/UpscaleModel";
import { ProgressBar } from "../../components/ProgressBar";
import { batchProgress, batchSummary, upscaleRunLabel } from "../../lib/batch";
import { latestPerFile } from "../../lib/tools";
import { MODELS, SIZES, patience } from "../image/repair/upscaleModel";
import { useOnProcessor } from "../image/repair/useOnProcessor";
import { FilesColumn } from "./Files";
import { Note, Section, Segmented, Slider } from "./parts";
import { useSession } from "./session";

const FORMATS: { value: ExportFormat | "same"; label: string; tooltip: string }[] = [
  {
    value: "same",
    label: "Same",
    tooltip: "Each file's own format, or PNG if it cannot be written",
  },
  { value: "png", label: "PNG", tooltip: "Lossless, keeps transparency. Big files" },
  { value: "jpeg", label: "JPG", tooltip: "Opens everywhere. No transparency" },
  { value: "webp", label: "WebP", tooltip: "Small, keeps transparency" },
  { value: "avif", label: "AVIF", tooltip: "Smallest. Has no transparency yet" },
];

export function Upscale({ doc }: { doc: DocumentInfo }) {
  const session = useSession(doc, "upscale");
  const { options, set, seal } = session;
  const progress = batchProgress(doc.inputs, latestPerFile(session.jobs));
  const summary = batchSummary(progress);
  const wait = patience(options.model, useOnProcessor());

  return (
    <div className="grid min-h-0 flex-1 grid-rows-[1fr_auto] lg:grid-cols-[minmax(0,1fr)_24rem] lg:grid-rows-1">
      <div className="flex min-h-0 flex-col gap-6 overflow-y-auto p-5">
        <Section title="How much bigger">
          <Segmented<"2" | "4">
            label="How much bigger"
            value={options.by === 4 ? "4" : "2"}
            choices={SIZES}
            onChange={(by) => {
              set({ by: Number(by) });
            }}
          />
        </Section>
        <Section title="Model">
          <Segmented<UpscaleModel>
            label="Model"
            value={options.model}
            choices={MODELS}
            onChange={(model) => {
              set({ model });
            }}
          />
          {wait && <Note tone="warning">{wait}</Note>}
        </Section>
        <Section title="Save as">
          <Segmented<ExportFormat | "same">
            label="Format"
            value={options.format ?? "same"}
            choices={FORMATS}
            onChange={(format) => {
              set({ format: format === "same" ? null : format });
            }}
          />
          {options.format !== "png" && (
            <Slider
              label="Quality"
              value={options.quality}
              min={1}
              max={100}
              onChange={(quality) => {
                set({ quality });
              }}
              onCommit={seal}
            />
          )}
        </Section>
        <Note>
          Runs on this computer, one photo at a time. Results are saved next to the originals, which
          are never changed. To upscale a picture with its layers, open it and use Image, Upscale.
        </Note>
      </div>
      <FilesColumn
        doc={doc}
        jobs={session.jobs}
        onAdd={() => void session.addFiles()}
        onRemove={session.removeFile}
        runLabel={upscaleRunLabel(doc.inputs.length)}
        runTooltip="Upscale every photo in the list"
        onRun={() => void session.run()}
        canRun={!session.running}
        footer={
          summary && (
            <div className="flex flex-col gap-1">
              <ProgressBar value={progress.overall} label="Progress of the batch" />
              <span role="status" className="text-2xs text-fg-subtle tabular">
                {summary}
              </span>
            </div>
          )
        }
      />
    </div>
  );
}
