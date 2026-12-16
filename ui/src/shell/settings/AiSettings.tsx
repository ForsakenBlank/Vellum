import { open } from "@tauri-apps/plugin-dialog";
import { Download, FolderOpen, Trash2 } from "lucide-react";
import { useEffect, useState } from "react";

import type { AiProvider } from "../../bindings/AiProvider";
import type { Device } from "../../bindings/Device";
import type { ModelEntry } from "../../bindings/ModelEntry";
import type { ModelsOverview } from "../../bindings/ModelsOverview";
import type { RuntimeStatus } from "../../bindings/RuntimeStatus";
import { Button } from "../../components/Button";
import { Tooltip } from "../../components/Tooltip";
import { onRustEvent } from "../../lib/events";
import { formatBytes } from "../../lib/format";
import { inDesktopApp, ipc } from "../../lib/ipc";
import { useJobs } from "../../state/jobs";
import { useSettings } from "../../state/settings";
import { askConfirm, useUi } from "../../state/ui";

const deviceNames: Record<Device, string> = {
  cuda: "CUDA",
  directMl: "DirectML",
  coreMl: "Core ML",
  cpu: "Processor",
};

/** the ai runtime status, read again whenever the device setting changes */
function useRuntimeStatus(): RuntimeStatus | null {
  const provider = useSettings((s) => s.settings?.ai.provider);
  const [status, setStatus] = useState<RuntimeStatus | null>(null);
  useEffect(() => {
    if (!inDesktopApp) return;
    let stale = false;
    void ipc.aiStatus().then((s) => {
      if (!stale) setStatus(s);
    });
    return () => {
      stale = true;
    };
  }, [provider]);
  return status;
}

/** which device runs ai models: automatic, or one this computer has */
export function AiDevice({ id }: { id: string }) {
  const provider = useSettings((s) => s.settings?.ai.provider ?? "auto");
  const update = useSettings((s) => s.update);
  const status = useRuntimeStatus();
  if (!inDesktopApp) return <span className="text-xs text-fg-subtle">Desktop app only</span>;
  const devices: Device[] = status?.devices ?? ["cpu"];
  // keep the saved choice visible even when this computer does not offer it
  const options: AiProvider[] = ["auto", ...devices];
  if (!options.includes(provider)) options.push(provider);
  // the active device is what automatic picked only while automatic is chosen
  const auto =
    status && provider === "auto" ? `Automatic (${deviceNames[status.active]})` : "Automatic";
  return (
    <span className="flex flex-col items-end gap-1">
      <div
        id={id}
        role="radiogroup"
        aria-label="Run AI models on"
        className="flex rounded-md border border-line-strong bg-canvas/50 p-0.5"
      >
        {options.map((option) => (
          <button
            key={option}
            type="button"
            role="radio"
            aria-checked={provider === option}
            onClick={() => {
              void update({ ai: { provider: option } });
            }}
            className={`h-6 rounded-sm px-2.5 text-xs transition-colors duration-(--motion-fast) ${
              provider === option ? "bg-elevated text-fg shadow-1" : "text-fg-muted hover:text-fg"
            }`}
          >
            {option === "auto" ? auto : deviceNames[option]}
          </button>
        ))}
      </div>
      {status?.loaded && status.note && (
        <span className="max-w-80 text-right text-xs text-warning">{status.note}</span>
      )}
    </span>
  );
}

/** the onnx runtime library in use, and a way to pick another one */
export function AiRuntime() {
  const status = useRuntimeStatus();
  const path = useSettings((s) => s.settings?.ai.runtimePath ?? null);
  const update = useSettings((s) => s.update);
  if (!inDesktopApp) return <span className="text-xs text-fg-subtle">Desktop app only</span>;
  const changed = status?.loaded === true && path !== null && status.library !== path;
  return (
    <span className="flex max-w-96 flex-col items-end gap-1">
      <span className="flex items-center gap-2">
        {!status ? (
          <span className="text-xs text-fg-subtle">Checking...</span>
        ) : status.loaded ? (
          <Tooltip text={status.library ?? ""}>
            <span className="font-mono text-xs text-fg-muted">
              ONNX Runtime {status.version ?? ""}
            </span>
          </Tooltip>
        ) : (
          <Tooltip text={status.note ?? ""}>
            <span className="text-xs text-danger">Not found</span>
          </Tooltip>
        )}
        <Button
          size="sm"
          tooltip="Pick the ONNX Runtime library file to use. Takes effect after a restart."
          icon={<FolderOpen className="size-3.5" />}
          onClick={() => {
            void open({
              title: "ONNX Runtime library",
              filters: [{ name: "Libraries", extensions: ["dll", "so", "dylib"] }],
            }).then((picked) => {
              if (typeof picked === "string") void update({ ai: { runtimePath: picked } });
            });
          }}
        >
          Choose
        </Button>
        {path !== null && (
          <Button
            size="sm"
            variant="ghost"
            tooltip="Let Vellum find ONNX Runtime itself. Takes effect after a restart."
            onClick={() => {
              void update({ ai: { runtimePath: null } });
            }}
          >
            Reset
          </Button>
        )}
      </span>
      {changed && (
        <span className="text-xs text-warning">Restart Vellum to use the library you picked.</span>
      )}
    </span>
  );
}

/** every model vellum knows: size, licence, and download or delete */
export function AiModels() {
  const [overview, setOverview] = useState<ModelsOverview | null>(null);
  const [error, setError] = useState<string | null>(null);
  useEffect(() => {
    if (!inDesktopApp) return;
    let stale = false;
    const unlisten = onRustEvent("ai:models", (next) => {
      if (!stale) setOverview(next);
    });
    ipc
      .aiModels()
      .then((next) => {
        if (!stale) setOverview(next);
      })
      .catch((err: unknown) => {
        if (!stale) setError(String(err));
      });
    return () => {
      stale = true;
      void unlisten.then((stop) => {
        stop();
      });
    };
  }, []);

  if (!inDesktopApp) return <span className="text-xs text-fg-subtle">Desktop app only</span>;
  if (error) return <p className="text-xs text-danger">The models could not be listed: {error}</p>;
  if (!overview) return <span className="text-xs text-fg-subtle">Loading...</span>;
  return (
    <div className="flex flex-col gap-2">
      <p className="text-xs text-fg-muted">
        {formatBytes(overview.diskBytes)} used in{" "}
        <span className="font-mono select-text">{overview.folder}</span>. Models download the first
        time a tool needs them.
      </p>
      <ul
        aria-label="AI models"
        className="flex flex-col divide-y divide-line rounded-md border border-line"
      >
        {overview.models.map((model) => (
          <ModelRow key={model.id} model={model} />
        ))}
        {overview.unknown.map((folder) => (
          <li key={folder.name} className="flex items-center gap-3 px-3 py-2">
            <div className="flex min-w-0 flex-1 flex-col">
              <span className="truncate text-sm">{folder.name}</span>
              <span className="text-xs text-fg-muted">No longer used by Vellum</span>
            </div>
            <span className="text-xs text-fg-muted tabular">{formatBytes(folder.diskBytes)}</span>
            <DeleteButton name={folder.name} label={folder.name} />
          </li>
        ))}
      </ul>
    </div>
  );
}

function ModelRow({ model }: { model: ModelEntry }) {
  const job = useJobs((s) =>
    model.state.state === "downloading" ? s.jobs[model.state.job] : undefined,
  );
  const downloading = model.state.state === "downloading";
  const installed = model.state.state === "installed";
  const sizeText = installed
    ? formatBytes(model.diskBytes)
    : downloading && job?.progress != null
      ? `${String(Math.round(job.progress * 100))}% of ${formatBytes(model.downloadBytes)}`
      : formatBytes(model.downloadBytes);
  return (
    <li className="flex items-center gap-3 px-3 py-2" aria-label={model.name}>
      <div className="flex min-w-0 flex-1 flex-col gap-0.5">
        <span className="flex items-center gap-2 text-sm">
          <span className="truncate">{model.name}</span>
          <Tooltip text={`Licence: ${model.licenceUrl}`}>
            <span className="rounded-sm bg-canvas/60 px-1 font-mono text-[10px] text-fg-subtle">
              {model.licence}
            </span>
          </Tooltip>
        </span>
        <span className="text-xs text-fg-muted">{model.purpose}</span>
      </div>
      <span className="w-36 text-right text-xs text-fg-muted tabular">
        {installed ? sizeText : downloading ? sizeText : `${sizeText} download`}
      </span>
      {downloading ? (
        <Button
          size="sm"
          tooltip="Stop the download. What arrived is kept, so it carries on next time."
          onClick={() => {
            if (model.state.state === "downloading") void ipc.cancelJob(model.state.job);
          }}
        >
          Stop
        </Button>
      ) : installed ? (
        <DeleteButton name={model.id} label={model.name} />
      ) : (
        <span className="flex items-center gap-1">
          <Button
            size="sm"
            tooltip={`Download ${model.name} now instead of the first time a tool needs it`}
            icon={<Download className="size-3.5" />}
            onClick={() => {
              ipc.aiDownloadModel(model.id).catch((err: unknown) => {
                useUi.getState().toast({
                  level: "error",
                  title: `${model.name} could not be downloaded`,
                  body: String(err),
                });
              });
            }}
          >
            {model.state.state === "partial" ? "Resume" : "Download"}
          </Button>
          {model.state.state === "partial" && <DeleteButton name={model.id} label={model.name} />}
        </span>
      )}
    </li>
  );
}

function DeleteButton({ name, label }: { name: string; label: string }) {
  const [busy, setBusy] = useState(false);
  return (
    <Button
      size="sm"
      variant="ghost"
      tooltip={`Delete ${label} to free space. Tools that need it download it again.`}
      aria-label={`Delete ${label}`}
      icon={<Trash2 className="size-3.5" />}
      disabled={busy}
      onClick={() => {
        void (async () => {
          const answer = await askConfirm({
            title: `Delete ${label}?`,
            body: "The model is removed from this computer. Tools that need it will download it again.",
            confirmLabel: "Delete",
            danger: true,
          });
          if (answer !== "confirm") return;
          setBusy(true);
          try {
            const freed = await ipc.aiDeleteModel(name);
            useUi.getState().toast({
              level: "success",
              title: `Deleted ${label}`,
              body: `${formatBytes(freed)} freed.`,
            });
          } catch (err: unknown) {
            useUi.getState().toast({
              level: "error",
              title: `${label} could not be deleted`,
              body: `${String(err)} Close any tool using it and try again.`,
            });
          } finally {
            setBusy(false);
          }
        })();
      }}
    />
  );
}
