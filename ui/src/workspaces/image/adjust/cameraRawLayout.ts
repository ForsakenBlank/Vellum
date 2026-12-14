// how the camera raw node's parameters are grouped into sections. the controls
// themselves come from the node catalogue; this only says which belong together, and
// anything the engine adds later falls into a last section by itself.

export const BANDS = [
  "red",
  "orange",
  "yellow",
  "green",
  "aqua",
  "blue",
  "purple",
  "magenta",
] as const;

export const GRADING = ["shadows", "midtones", "highlights", "global"] as const;

export type Band = (typeof BANDS)[number];
export type Zone = (typeof GRADING)[number];

export const bandId = (band: Band, channel: "hue" | "saturation" | "luminance") =>
  `${band}_${channel}`;

/** the ids a colour grading wheel uses */
export const zoneIds = (zone: Zone) =>
  zone === "global"
    ? { hue: "global_hue", saturation: "global_sat", luminance: "global_lum" }
    : { hue: `${zone}_hue`, saturation: `${zone}_sat`, luminance: `${zone}_lum` };

export interface CameraSection {
  id: string;
  title: string;
  /** plain sliders for these ids */
  ids: readonly string[];
  /** a section drawn by its own component */
  custom?: "mixer" | "grading";
}

export const CAMERA_RAW_SECTIONS: readonly CameraSection[] = [
  { id: "white-balance", title: "White balance", ids: ["temperature", "tint"] },
  {
    id: "tone",
    title: "Tone",
    ids: ["exposure", "contrast", "highlights", "shadows", "whites", "blacks"],
  },
  {
    id: "presence",
    title: "Presence",
    ids: ["texture", "clarity", "dehaze", "vibrance", "saturation"],
  },
  { id: "mixer", title: "Color mixer", ids: [], custom: "mixer" },
  { id: "grading", title: "Color grading", ids: ["blending", "balance"], custom: "grading" },
  {
    id: "detail",
    title: "Detail",
    ids: ["sharpen_amount", "sharpen_radius", "sharpen_masking", "noise_luminance", "noise_color"],
  },
  {
    id: "optics",
    title: "Lens corrections",
    ids: ["distortion", "chromatic_aberration", "vignetting"],
  },
  {
    id: "effects",
    title: "Effects",
    ids: [
      "vignette_amount",
      "vignette_midpoint",
      "vignette_roundness",
      "vignette_feather",
      "grain_amount",
      "grain_size",
      "grain_roughness",
    ],
  },
];

/** every id the sections draw themselves, so the leftover section leaves them out */
export function claimedIds(): Set<string> {
  const claimed = new Set<string>();
  for (const s of CAMERA_RAW_SECTIONS) s.ids.forEach((id) => claimed.add(id));
  for (const band of BANDS)
    for (const c of ["hue", "saturation", "luminance"] as const) claimed.add(bandId(band, c));
  for (const zone of GRADING) Object.values(zoneIds(zone)).forEach((id) => claimed.add(id));
  return claimed;
}
