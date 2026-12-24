// batch remove background: pick what goes behind the subjects and what to save, then
// every photo in the list is cut out in turn. any result can be opened in the editor to
// fix its mask.

import { ImagePlus } from "lucide-react";

import type { CutoutBackground } from "../../bindings/CutoutBackground";
import type { CutoutQuality } from "../../bindings/CutoutQuality";
import type { DocumentInfo } from "../../bindings/DocumentInfo";
import type { ExportFormat } from "../../bindings/ExportFormat";
import { Button } from "../../components/Button";
import { ProgressBar } from "../../components/ProgressBar";
import { batchProgress, batchRunLabel, batchSummary } from "../../lib/batch";
import { fileName } from "../../lib/routing";
import { latestPerFile } from "../../lib/tools";
import { startBackground } from "../image/cutout/cutoutModel";
import { pickPicture } from "../image/smart/smartObjects";
import { ColorField } from "../image/style/StyleControls";
import { FilesColumn } from "./Files";
import { Advanced, Note, Section, Segmented, Slider } from "./parts";
import { fail, useSession } from "./session";

const BACKGROUNDS: { value: CutoutBackground["type"]; label: string; tooltip: string }[] = [
  { value: "transparent", label: "Transparent", tooltip: "Keep only the subject" },
  { value: "color", label: "Colour", tooltip: "Put a flat colour behind each subject" },
  { value: "blur", label: "Blur", tooltip: "Keep each photo's own background, out of focus" },
  { value: "picture", label: "Picture", tooltip: "Put one picture behind every subject" },
];

const FORMATS: { value: ExportFormat; label: string; tooltip: string }[] = [
  { value: "png", label: "PNG", tooltip: "Lossless, keeps transparency" },
  { value: "webp", label: "WebP", tooltip: "Small, keeps transparency" },
  { value: "avif", label: "AVIF", tooltip: "Smallest. Has no transparency yet" },
  { value: "jpeg", label: "JPG", tooltip: "For shops and sites that want JPG. No transparency" },
];

const MODELS: { value: CutoutQuality; label: string; tooltip: string }[] = [
  { value: "best", label: "Best edges", tooltip: "The cleanest hair and fur. Slower" },
  { value: "fast", label: "Faster", tooltip: "A smaller model, with softer hair" },
];

export function RemoveBackground({ doc }: { doc: DocumentInfo }) {
  const session = useSession(doc, "remove_background");
  const { options, set, seal } = session;
  const background = options.background;
  const progress = batchProgress(doc.inputs, latestPerFile(session.jobs));
  const summary = batchSummary(progress);
  const seeThrough = options.format === "png" || options.format === "webp";

  const pickFile = () => {
    pickPicture("Pick the new background")
      .then((path) => {
        if (path) set({ background: { type: "picture", path } });
      })
      .catch(fail("The picture was not picked"));
  };

  return (
    <div className="grid min-h-0 flex-1 grid-rows-[1fr_auto] lg:grid-cols-[minmax(0,1fr)_24rem] lg:grid-rows-1">
      <div className="flex min-h-0 flex-col gap-6 overflow-y-auto p-5">
        <Section title="Background">
          <Segmented<CutoutBackground["type"]>
            label="Background"
            value={background.type}
            choices={BACKGROUNDS}
            onChange={(kind) => {
              if (kind === "picture") pickFile();
              else if (kind !== background.type) set({ background: startBackground(kind) });
            }}
          />
          {background.type === "color" && (
            <ColorField
              label="Colour"
              value={background.color}
              onChange={(color) => {
                set({ background: { type: "color", color } });
              }}
            />
          )}
          {background.type === "blur" && (
            <Slider
              label="Blur"
              value={Math.round(background.amount * 100)}
              min={1}
              max={100}
              onChange={(amount) => {
                set({ background: { type: "blur", amount: amount / 100 } });
              }}
              onCommit={seal}
            />
          )}
          {background.type === "picture" && (
            <div className="flex items-center gap-3">
              <span className="min-w-0 truncate text-xs text-fg-muted" title={background.path}>
                {fileName(background.path)}
              </span>
              <Button
                size="sm"
                tooltip="Pick a different picture"
                icon={<ImagePlus className="size-3.5" />}
                onClick={pickFile}
              >
                Change
              </Button>
            </div>
          )}
        </Section>

        <Section title="Save as">
          <Segmented<ExportFormat>
            label="Format"
            value={options.format}
            choices={FORMATS}
            onChange={(format) => {
              set({ format });
            }}
          />
          {!seeThrough && background.type === "transparent" && (
            <Note tone="warning">
              {options.format === "jpeg" ? "JPG" : "AVIF"} files made here have no transparency, so
              the removed parts turn white. Pick PNG or WebP to keep them see through.
            </Note>
          )}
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

        <Advanced>
          <Segmented<CutoutQuality>
            label="Model"
            value={options.model}
            choices={MODELS}
            onChange={(model) => {
              set({ model });
            }}
          />
        </Advanced>

        <Note>
          Runs on this computer, one photo at a time. Results are saved next to the originals, which
          are never changed. Open any result to fix its mask; saving there updates the result.
        </Note>
      </div>
      <FilesColumn
        doc={doc}
        jobs={session.jobs}
        onAdd={() => void session.addFiles()}
        onRemove={session.removeFile}
        runLabel={batchRunLabel(doc.inputs.length)}
        runTooltip="Cut out every photo in the list"
        onRun={() => void session.run()}
        canRun={!session.running && (background.type !== "picture" || background.path !== "")}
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
