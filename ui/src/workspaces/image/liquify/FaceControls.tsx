import { ScanFace } from "lucide-react";

import { Button } from "../../../components/Button";
import { ProgressBar } from "../../../components/ProgressBar";
import { Section, Slide } from "../style/StyleControls";
import { FACE_GROUPS, percentOf } from "./faceModel";
import type { Faces } from "./useFaces";

/** face aware liquify: find the faces, then move their features with sliders */
export function FaceControls({ faces, ready }: { faces: Faces; ready: boolean }) {
  const { phase } = faces;
  return (
    <div className="flex flex-col gap-3 border-t border-line pt-3">
      <h3 className="text-xs font-semibold">Face aware</h3>
      {(phase.kind === "idle" || phase.kind === "failed") && (
        <>
          {phase.kind === "failed" && (
            <p role="alert" className="text-2xs text-danger">
              {phase.error}
            </p>
          )}
          <Button
            size="sm"
            tooltip="Find the faces in this layer, on this computer, to get sliders for them"
            icon={<ScanFace className="size-3.5" />}
            disabled={!ready}
            onClick={faces.find}
          >
            {phase.kind === "failed" ? "Try again" : "Find faces"}
          </Button>
        </>
      )}
      {phase.kind === "looking" && (
        <div role="status" className="flex flex-col gap-1.5 text-2xs text-fg-muted">
          <span>{phase.message}</span>
          <ProgressBar value={phase.progress} label="Finding faces" />
          <Button size="sm" tooltip="Stop looking for faces" onClick={faces.stop}>
            Stop
          </Button>
        </div>
      )}
      {phase.kind === "found" && (
        <>
          {phase.boxes.length > 1 && (
            <div
              role="radiogroup"
              aria-label="Face, counted from the left"
              className="flex flex-wrap gap-1"
            >
              {phase.boxes.map((box, i) => (
                <Button
                  key={box.join()}
                  size="sm"
                  role="radio"
                  aria-checked={faces.chosen === i}
                  variant={faces.chosen === i ? "primary" : "secondary"}
                  tooltip={`Move the sliders for face ${String(i + 1)} from the left`}
                  onClick={() => {
                    faces.choose(i);
                  }}
                >
                  Face {i + 1}
                </Button>
              ))}
            </div>
          )}
          {FACE_GROUPS.map((group) => (
            <Section key={group.title} title={group.title}>
              {group.sliders.map((s) => (
                <Slide
                  key={s.key}
                  label={s.label}
                  value={percentOf(faces.shapes, faces.chosen, s.key)}
                  min={-100}
                  max={100}
                  onChange={(v) => {
                    faces.move(s.key, v);
                  }}
                />
              ))}
            </Section>
          ))}
        </>
      )}
    </div>
  );
}
