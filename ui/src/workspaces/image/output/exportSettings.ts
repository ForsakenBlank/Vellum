import { useState } from "react";

import type { ExportFormat } from "../../../bindings/ExportFormat";
import type { ExportOptions } from "../../../bindings/ExportOptions";
import type { SizeUnit } from "../../../bindings/SizeUnit";
import { useSettings } from "../../../state/settings";

// what the export dialogs remember and how a draft becomes the engine's options

export const FORMATS: [ExportFormat, string, string][] = [
  ["png", "PNG", "Lossless, keeps see through pixels. 16 bit pictures stay 16 bit."],
  ["jpeg", "JPEG", "Small photos that open anywhere. No see through pixels."],
  ["webp", "WebP", "Smaller than JPEG, keeps see through pixels."],
  ["avif", "AVIF", "The smallest, for the web. Saved in sRGB."],
];

export const EXT: Record<ExportFormat, string> = {
  png: "png",
  jpeg: "jpg",
  webp: "webp",
  avif: "avif",
};

const EXPORT_KEY = "vellum.imageExport";

export function lastExport(): ExportOptions {
  const base: ExportOptions = {
    format: "png",
    quality: 90,
    target: null,
    background: [1, 1, 1],
    embedProfile: true,
  };
  try {
    const raw: unknown = JSON.parse(localStorage.getItem(EXPORT_KEY) ?? "null");
    if (raw && typeof raw === "object") return { ...base, ...(raw as Partial<ExportOptions>) };
  } catch {
    // only a convenience
  }
  return base;
}

export function rememberExport(options: ExportOptions) {
  try {
    localStorage.setItem(EXPORT_KEY, JSON.stringify(options));
  } catch {
    // only a convenience
  }
}

/** the export settings as the dialog holds them: the target size is on or off */
export interface ExportDraft {
  options: ExportOptions;
  fit: boolean;
  amount: number;
  unit: SizeUnit;
}

export function useExportDraft() {
  const settings = useSettings((s) => s.settings?.export);
  return useState<ExportDraft>(() => {
    const options = lastExport();
    return {
      options,
      fit: options.target !== null,
      amount: options.target?.amount ?? settings?.targetAmount ?? 10,
      unit: options.target?.unit ?? settings?.unit ?? "MB",
    };
  });
}

/** what to send to the engine */
export function finalOptions(d: ExportDraft): ExportOptions {
  return { ...d.options, target: d.fit ? { amount: d.amount, unit: d.unit } : null };
}
