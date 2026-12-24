import {
  ArrowLeftRight,
  MousePointerClick,
  Brush,
  Eraser,
  Hand,
  Lasso,
  Move,
  PaintBucket,
  Pencil,
  Pipette,
  Circle,
  Square,
  SquareDashedMousePointer,
  Wand2,
  BrushCleaning,
  ZoomIn,
  Blend,
  Bandage,
  Crop,
  Droplet,
  Droplets,
  Fingerprint,
  Flame,
  Frame,
  Grid2x2,
  Scan,
  ScanEye,
  Sparkles,
  Stamp,
  Sun,
  Triangle,
  Magnet,
  Spline,
  VenetianMask,
  Type,
  Hexagon,
  Star,
  Slash,
  Heart,
  RectangleHorizontal,
  PenTool,
  PenLine,
  MousePointer2,
  MousePointer,
  type LucideIcon,
} from "lucide-react";

import { IconButton } from "../../components/Button";
import { Tooltip } from "../../components/Tooltip";
import { toHex } from "./geometry";
import {
  type BlurKind,
  type HealKind,
  type ToneKind,
  type ToolId,
  type ToolState,
  useImageTools,
} from "./store";

interface Entry {
  tool: ToolId;
  command: string;
  label: string;
  icon: (t: ToolState) => LucideIcon;
}

const HEAL_ICONS: Record<HealKind, LucideIcon> = {
  spot: Sparkles,
  heal: Bandage,
  patch: Grid2x2,
  move: Scan,
  redEye: ScanEye,
};
const TONE_ICONS: Record<ToneKind, LucideIcon> = { dodge: Sun, burn: Flame, sponge: Droplets };
const BLUR_ICONS: Record<BlurKind, LucideIcon> = {
  blur: Droplet,
  sharpen: Triangle,
  smudge: Fingerprint,
};

const SHAPE_ICONS: Record<ToolState["shape"]["kind"], LucideIcon> = {
  rect: RectangleHorizontal,
  ellipse: Circle,
  polygon: Hexagon,
  line: Slash,
  custom: Heart,
};

const entries: Entry[] = [
  { tool: "move", command: "image.tool.move", label: "Move tool", icon: () => Move },
  {
    tool: "marquee",
    command: "image.tool.marquee",
    label: "Marquee: drag to select. Shift adds, Alt takes away",
    icon: (t) => (t.marquee === "ellipse" ? Circle : Square),
  },
  {
    tool: "lasso",
    command: "image.tool.lasso",
    label: "Lasso: draw around something to select it",
    icon: (t) => (t.lasso === "magnetic" ? Magnet : t.lasso === "polygon" ? Spline : Lasso),
  },
  {
    tool: "wand",
    command: "image.tool.wand",
    label: "Magic wand and quick selection",
    icon: (t) => (t.wand === "quick" ? SquareDashedMousePointer : Wand2),
  },
  {
    tool: "smart",
    command: "image.tool.smart_select",
    label: "Smart select: point at an object and click to select it. Alt click takes away",
    icon: () => MousePointerClick,
  },
  {
    tool: "crop",
    command: "image.tool.crop",
    label: "Crop: drag the edges, turn outside the box to straighten. Enter crops",
    icon: () => Crop,
  },
  {
    tool: "eyedropper",
    command: "image.tool.eyedropper",
    label: "Eyedropper: pick a colour. Alt picks the background colour",
    icon: () => Pipette,
  },
  {
    tool: "brush",
    command: "image.tool.brush",
    label: "Brush and pencil",
    icon: (t) => (t.brushKind === "pencil" ? Pencil : Brush),
  },
  { tool: "eraser", command: "image.tool.eraser", label: "Eraser", icon: () => Eraser },
  {
    tool: "clone",
    command: "image.tool.clone",
    label: "Clone stamp: Alt click to pick where to copy from, then paint",
    icon: () => Stamp,
  },
  {
    tool: "heal",
    command: "image.tool.heal",
    label:
      "Healing tools: spot healing, healing brush, patch, content-aware move and red eye. Shift J switches",
    icon: (t) => HEAL_ICONS[t.healKind],
  },
  {
    tool: "remove",
    command: "image.tool.remove",
    label: "Object remover: paint over something and it disappears",
    icon: () => BrushCleaning,
  },
  {
    tool: "tone",
    command: "image.tool.dodge",
    label: "Dodge, burn and sponge. Shift O switches",
    icon: (t) => TONE_ICONS[t.toneKind],
  },
  {
    tool: "blur",
    command: "image.tool.blur",
    label: "Blur, sharpen and smudge",
    icon: (t) => BLUR_ICONS[t.blurKind],
  },
  {
    tool: "gradient",
    command: "image.tool.gradient",
    label: "Gradient and paint bucket",
    icon: (t) => (t.fill === "bucket" ? PaintBucket : Blend),
  },
  {
    tool: "text",
    command: "image.tool.text",
    label: "Type: click for a line, drag for a paragraph box, click a path to type along it",
    icon: () => Type,
  },
  {
    tool: "pathSelect",
    command: "image.tool.path_select",
    label: "Path selection and direct selection: move paths, anchors and handles. Shift A switches",
    icon: (t) => (t.pathSelect === "direct" ? MousePointer : MousePointer2),
  },
  {
    tool: "pen",
    command: "image.tool.pen",
    label: "Pen and curvature pen: click for corners, drag for curves. Shift P switches",
    icon: (t) => (t.penKind === "curvature" ? PenLine : PenTool),
  },
  {
    tool: "shape",
    command: "image.tool.shape",
    label: "Shapes: rectangle, ellipse, polygon and star, line and custom shapes. Shift U switches",
    icon: (t) => (t.shape.kind === "polygon" && t.shape.star ? Star : SHAPE_ICONS[t.shape.kind]),
  },
  {
    tool: "artboard",
    command: "image.tool.artboard",
    label: "Artboard: drag to make a box that clips its layers and exports on its own",
    icon: () => Frame,
  },
  {
    tool: "hand",
    command: "image.tool.hand",
    label: "Hand: drag to move around. Hold Space with any tool",
    icon: () => Hand,
  },
  {
    tool: "zoom",
    command: "image.tool.zoom",
    label: "Zoom: click to zoom in, Alt click to zoom out",
    icon: () => ZoomIn,
  },
];

export function Toolbox({
  quickMask,
  onQuickMask,
}: {
  quickMask: boolean;
  onQuickMask: () => void;
}) {
  const t = useImageTools();
  return (
    <nav
      aria-label="Tools"
      className="flex min-h-0 w-11 shrink-0 flex-col items-center gap-0.5 border-r border-line bg-panel py-2"
    >
      {/* the tools scroll on a short window, so the colours below always stay in reach */}
      <div className="flex min-h-0 flex-1 flex-col items-center gap-0.5 overflow-y-auto [scrollbar-width:none]">
        {entries.map((e) => {
          const Icon = e.icon(t);
          return (
            <IconButton
              key={e.tool}
              label={e.label}
              command={e.command}
              side="right"
              active={t.tool === e.tool}
              icon={<Icon className="size-4" />}
              onClick={() => {
                t.set({ tool: e.tool });
              }}
            />
          );
        })}
      </div>
      <div className="relative mb-1 size-9 shrink-0">
        <Tooltip text="Background colour" side="right">
          <span
            className="absolute right-0 bottom-0 size-6 rounded-sm border border-line-strong shadow-1"
            style={{ background: toHex(t.background) }}
          />
        </Tooltip>
        <Tooltip text="Foreground colour" side="right">
          <span
            className="absolute top-0 left-0 size-6 rounded-sm border border-line-strong shadow-1"
            style={{ background: toHex(t.foreground) }}
          />
        </Tooltip>
      </div>
      <IconButton
        size="sm"
        side="right"
        label="Swap colours"
        command="image.colors.swap"
        icon={<ArrowLeftRight className="size-3.5" />}
        onClick={() => {
          t.set({ foreground: t.background, background: t.foreground });
        }}
      />
      <IconButton
        side="right"
        label={quickMask ? "Leave quick mask" : "Quick mask: paint the selection"}
        command="image.quick_mask"
        active={quickMask}
        icon={<VenetianMask className="size-4" />}
        onClick={onQuickMask}
      />
    </nav>
  );
}
