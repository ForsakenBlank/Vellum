import { Grid3x3, Magnet, PanelTop, Settings2, SquareDashed } from "lucide-react";
import { useCallback, useEffect, useMemo, useRef, useState } from "react";

import type { CutoutPreview } from "../../bindings/CutoutPreview";
import type { DocumentInfo } from "../../bindings/DocumentInfo";
import type { FilterPreview } from "../../bindings/FilterPreview";
import type { ImageState } from "../../bindings/ImageState";
import type { LayerState } from "../../bindings/LayerState";
import type { PreviewRequest } from "../../bindings/PreviewRequest";
import type { StylePreview } from "../../bindings/StylePreview";
import { IconButton } from "../../components/Button";
import { Skeleton } from "../../components/Skeleton";
import { GpuViewport } from "../../components/viewport/GpuViewport";
import type { ViewportApi, ViewportTool } from "../../components/viewport/tool";
import { ipc } from "../../lib/ipc";
import { levelForZoom } from "../../lib/viewport/camera";
import { registerUiHandlers, runCommand } from "../../state/commands";
import { useDocuments } from "../../state/documents";
import { useJobs } from "../../state/jobs";
import { useUi } from "../../state/ui";
import { AdjustmentsPanel } from "./adjust/AdjustmentsPanel";
import { CameraRawDialog } from "./adjust/CameraRawDialog";
import { useCatalogue } from "./adjust/catalogue";
import { PropertiesPanel } from "./adjust/PropertiesPanel";
import { CutoutPanel } from "./cutout/CutoutPanel";
import { runningAi } from "./aiJobs";
import { AiStatus } from "./AiStatus";
import { TextPanel } from "./ocr/TextPanel";
import { blurOf, DEPTH_BLUR } from "./portrait/portraitModel";
import { PortraitPanel } from "./portrait/PortraitPanel";
import { SkyPanel } from "./sky/SkyPanel";
import { CutoutHints } from "./cutout/CutoutHints";
import { canCutOut } from "./cutout/cutoutModel";
import { useCutout } from "./cutout/cutoutStore";
import { FilterGallery } from "./filters/FilterGallery";
import { LiquifyDialog } from "./liquify/LiquifyDialog";
import { LayerStyleDialog } from "./style/LayerStyleDialog";
import { StylesPanel } from "./style/StylesPanel";
import { canStyle, isEmpty, normalizeStyle } from "./style/styleModel";
import { useStyleClipboard } from "./style/styleStore";
import { PuppetWarpDialog } from "./puppet/PuppetWarpDialog";
import { canWarp } from "./warp/warpLayers";
import { canFilter } from "./filters/filterList";
import {
  FILTER_MASK_BIT,
  editContents,
  placeFile,
  relink,
  updateFromFile,
  useMissingLinks,
} from "./smart/smartObjects";
import { makeSnapper, withAids } from "./aids";
import { ColorRangeDialog, ModifyDialog, type ModifyOp } from "./dialogs";
import { type Thumb, cycle, findLayer, parseThumbnails, stepHardness, stepSize } from "./geometry";
import { LayersPanel, type SmartActions, type StyleActions } from "./LayersPanel";
import { Navigator } from "./Navigator";
import { OptionsBar } from "./OptionsBar";
import { HEAL_KINDS, TONE_KINDS } from "./retouch/retouchModel";
import { removeObject, useRemover } from "./repair/remover";
import { UpscaleDialog } from "./repair/UpscaleDialog";
import { useAids, useSessions } from "./session";
import { ChannelsPanel, ColorPanel } from "./SidePanels";
import { ExportArtboardsDialog, ExportLayersDialog } from "./output/OutputDialogs";
import { saveAsPhotoshop } from "./output/outputActions";
import { SaveForWebDialog } from "./output/SaveForWebDialog";
import { CanvasSizeDialog, ExportDialog, GridDialog, ImageSizeDialog } from "./sizeDialogs";
import { brushOf, useImageTools } from "./store";
import { Toolbox } from "./Toolbox";
import { CharacterPanel } from "./text/CharacterPanel";
import { FontBrowser } from "./text/FontBrowser";
import { MissingFontsDialog } from "./text/MissingFontsDialog";
import { TextInput } from "./text/TextInput";
import { beginText, commitText, useTextSession } from "./text/textSession";
import { WarpTextPanel } from "./text/WarpTextPanel";
import { drawAnts, latest, makeTool } from "./tools";
import { makeSelection, makeVectorMask } from "./vector/pathActions";
import { syncVector, useVector } from "./vector/pathTarget";
import { PathsPanel } from "./vector/PathsPanel";
import { useViewCamera } from "./viewCamera";
import type { Snap } from "./transformMath";
import {
  beginTransform,
  cancelTransform,
  commitTransform,
  cropTool,
  startCrop,
  transformSpec,
  transformTool,
} from "./transformTool";

type Pt = [number, number];
/** the ai panels that take over the side panels */
type AiPanel = { kind: "portrait"; layer: number } | { kind: "sky" } | { kind: "text" };
type Dialogs =
  "canvas" | "image" | "upscale" | "export" | "web" | "layers" | "artboards" | "grid" | null;

/** true for a layer portrait blur can work on: a photo, or a smart object holding one */
function canBlur(layer: LayerState): boolean {
  return !layer.group && !layer.adjustment && !layer.fillLayer && !layer.text && !layer.shape;
}

/** true if any text layer could not find its font when it was last drawn */
function anyMissingFont(layers: ImageState["layers"]): boolean {
  return layers.some((l) => l.text?.missingFont === true || anyMissingFont(l.children));
}

function useImageState(doc: string): ImageState | null {
  const summary = useDocuments((s) => s.summaries[doc]);
  const [state, setState] = useState<ImageState | null>(null);
  useEffect(() => {
    let stale = false;
    ipc
      .getDocument(doc)
      .then((result) => {
        if (!stale) setState(result.state as ImageState);
      })
      .catch(() => {
        // the document closed while loading; its tab is about to go
      });
    return () => {
      stale = true;
    };
  }, [doc, summary]);
  return state;
}

export function ImageWorkspace({ doc }: { doc: DocumentInfo }) {
  const id = doc.id;
  const state = useImageState(id);
  const tools = useImageTools();
  const [ants, setAnts] = useState<Pt[][]>([]);
  const [level, setLevel] = useState(0);
  const [thumbs, setThumbs] = useState<Map<string, Thumb>>(new Map());
  const [modify, setModify] = useState<ModifyOp | null>(null);
  const [range, setRange] = useState(false);
  const [maskView, setMaskView] = useState<number | null>(null);
  const [view, setView] = useState<ViewportApi | null>(null);
  const [dialog, setDialog] = useState<Dialogs>(null);
  const [cameraRaw, setCameraRaw] = useState(false);
  // liquify or puppet warp, on a layer, and the brush or pins the open dialog hands over
  const [warp, setWarp] = useState<{ kind: "liquify" | "puppet"; layer: number } | null>(null);
  const [warpTool, setWarpTool] = useState<ViewportTool | null>(null);
  // the filter gallery, on a layer: new filter, or one smart filter being edited
  const [gallery, setGallery] = useState<{ layer: number; filter: number | null } | null>(null);
  const [filterPreview, setFilterPreview] = useState<FilterPreview | null>(null);
  // the remove background mode, on a layer, and how it shows the picture
  const [cutout, setCutout] = useState<number | null>(null);
  const [cutoutPreview, setCutoutPreview] = useState<CutoutPreview | null>(null);
  const [aiPanel, setAiPanel] = useState<AiPanel | null>(null);
  // the layer style dialog, on a layer, and what it shows on the canvas while it is open
  const [styleLayer, setStyleLayer] = useState<number | null>(null);
  const [stylePreview, setStylePreview] = useState<StylePreview | null>(null);
  // the type tool's side panels: the font browser, warp text, and missing fonts
  const [fontBrowser, setFontBrowser] = useState(false);
  const [warpText, setWarpText] = useState<{ opened: boolean } | null>(null);
  const [missingFonts, setMissingFonts] = useState<string[] | null>(null);
  const typing = useTextSession((s) => (s.session?.doc === id ? s.session : null));
  const typePreview = useMemo(
    () => (typing ? { layer: typing.layer, text: typing.text } : null),
    [typing],
  );
  const catalogue = useCatalogue();
  const missing = useMissingLinks(id, state);
  const aids = useAids();
  const transform = useSessions((s) => (s.transform?.doc === id ? s.transform : null));
  const crop = useSessions((s) => (s.crop?.doc === id ? s.crop : null));
  const transforming = transform !== null;
  const cropping = crop !== null;

  const fail = useCallback((err: unknown) => {
    useUi.getState().toast({ level: "error", title: "That did not work", body: String(err) });
  }, []);
  const stateRef = useRef(state);
  useEffect(() => {
    stateRef.current = state;
    // the path tools drop an edit the document now shows, and a path that is gone
    if (state && !state.loading) syncVector(id, state);
  }, [id, state]);
  // the path tools work on one picture at a time
  useEffect(() => {
    const v = useVector.getState();
    if (v.doc !== id) v.pick(id, null);
  }, [id]);

  // marching ants, refetched when the zoom level or anything in the document changes: the
  // state only says where the selection is, and a hole in it does not change that
  const showAnts = Boolean(state?.selection) && !state?.quickMask;
  useEffect(() => {
    if (!showAnts) return;
    let stale = false;
    ipc
      .imageOutline(id, level)
      .then((loops) => {
        if (!stale) setAnts(loops);
      })
      .catch(() => undefined);
    return () => {
      stale = true;
    };
  }, [id, level, state, showAnts]);

  // layer thumbnails, a moment after the last change so a stroke does not ask for many
  useEffect(() => {
    if (!state || state.loading) return;
    const wanted: [number, boolean][] = [];
    const walk = (list: typeof state.layers) => {
      for (const l of list) {
        if (!l.group) wanted.push([l.id, false]);
        if (l.mask) wanted.push([l.id, true]);
        if (l.smart?.filterMask) wanted.push([l.id + FILTER_MASK_BIT, true]);
        walk(l.children);
      }
    };
    walk(state.layers);
    let stale = false;
    const timer = window.setTimeout(() => {
      ipc
        .imageThumbnails(id, wanted, 64)
        .then((buf) => {
          if (!stale) setThumbs(parseThumbnails(buf));
        })
        .catch(() => undefined);
    }, 250);
    return () => {
      stale = true;
      window.clearTimeout(timer);
    };
    // every change brings a new state, so painting inside a layer's bounds redraws too
  }, [id, state]);

  // one preview request carries both the mask view and a free transform in progress
  const sendPreview = useMemo(
    () => latest((request: PreviewRequest) => ipc.imagePreview(id, request).catch(() => undefined)),
    [id],
  );
  useEffect(() => {
    sendPreview({
      offset: null,
      showMask: maskView,
      transform:
        transform && transform.target === "layer"
          ? { target: transform.target, spec: transformSpec(transform) }
          : null,
      filter: filterPreview,
      text: typePreview,
      style: stylePreview,
      cutout: cutoutPreview,
    });
    view?.redraw();
  }, [
    sendPreview,
    maskView,
    transform,
    view,
    filterPreview,
    typePreview,
    stylePreview,
    cutoutPreview,
  ]);

  // the style panel narrows the picture, so fit it again once the layout has settled, both
  // when the panel opens and when it closes: the layer being styled must not hide behind it
  const styleOpen = styleLayer !== null || cutout !== null || aiPanel !== null;
  useEffect(() => {
    const timer = window.setTimeout(() => {
      view?.fit();
    }, 80);
    return () => {
      window.clearTimeout(timer);
    };
  }, [styleOpen, view]);

  // the object remover's marks go when its job ends, also when that changed nothing
  const aiJob = useJobs((s) => runningAi(s.jobs, id)?.id);
  useEffect(() => {
    view?.redraw();
  }, [aiJob, view]);

  // the crop box follows the canvas, and leaves with the crop tool
  const cropKind = tools.cropKind;
  const width = state?.width;
  const height = state?.height;
  useEffect(() => {
    const sessions = useSessions.getState();
    if (tools.tool !== "crop" || !stateRef.current || stateRef.current.loading) {
      if (sessions.crop?.doc === id) sessions.setCrop(null);
      return;
    }
    sessions.setCrop(startCrop(id, stateRef.current, cropKind === "perspective"));
  }, [id, tools.tool, cropKind, width, height]);
  // after a crop is applied the tool is ready for the next one
  useEffect(() => {
    const s = stateRef.current;
    if (tools.tool === "crop" && !cropping && s && !s.loading) {
      useSessions.getState().setCrop(startCrop(id, s, cropKind === "perspective"));
    }
  }, [id, tools.tool, cropKind, cropping]);
  useEffect(() => {
    view?.redraw();
  }, [crop, view]);

  // picking another tool applies a free transform, like photopea, and commits text
  const toolId = tools.tool;
  useEffect(() => {
    if (useSessions.getState().transform?.doc === id) void commitTransform(fail);
    const text = useTextSession.getState().session;
    if (toolId !== "text" && text?.doc === id && text.typing) commitText().catch(fail);
  }, [toolId, id, fail]);
  // text still open when the picture's tab goes is kept, not lost
  useEffect(
    () => () => {
      if (useTextSession.getState().session?.doc === id) commitText().catch(fail);
    },
    [id, fail],
  );

  // a picture opened with fonts this computer lacks says so once
  const askedFonts = useRef(false);
  const missingFontKey = state && !state.loading ? anyMissingFont(state.layers) : false;
  useEffect(() => {
    if (!missingFontKey || askedFonts.current) return;
    askedFonts.current = true;
    ipc
      .imageMissingFonts(id)
      .then((list) => {
        if (list.length > 0) setMissingFonts(list);
      })
      .catch(() => undefined);
  }, [id, missingFontKey]);

  const run = useCallback(
    (kind: string, params: unknown = {}) => {
      ipc.imageCommand(id, kind, params).catch(fail);
    },
    [id, fail],
  );

  const openCutout = useCallback(
    (layer: number) => {
      setGallery(null);
      setCameraRaw(false);
      setWarp(null);
      setWarpText(null);
      setFontBrowser(false);
      setMaskView(null);
      setAiPanel(null);
      // a free transform in progress is applied first, like any other tool change
      void commitTransform(fail).then(() => {
        setCutout(layer);
      });
    },
    [fail],
  );

  const openAi = useCallback(
    (panel: AiPanel) => {
      setGallery(null);
      setCameraRaw(false);
      setWarp(null);
      setWarpText(null);
      setFontBrowser(false);
      setCutout(null);
      setStyleLayer(null);
      setMaskView(null);
      void commitTransform(fail).then(() => {
        setAiPanel(panel);
      });
    },
    [fail],
  );

  // a photo opened from the remove background card goes straight into the mode
  const cutoutWanted = useCutout((s) => s.wanted.includes(id));
  const opening = !state || state.loading !== null;
  useEffect(() => {
    if (!cutoutWanted || opening) return;
    useCutout.getState().answered(id);
    void runCommand("image.remove_background");
  }, [cutoutWanted, opening, id]);

  const openStyle = useCallback(
    (layer: number) => {
      setGallery(null);
      setCameraRaw(false);
      setWarp(null);
      setWarpText(null);
      setFontBrowser(false);
      // a free transform in progress is applied first, like any other tool change
      void commitTransform(fail).then(() => {
        setStyleLayer(layer);
      });
    },
    [fail],
  );

  // the image editor's commands, for shortcuts, menus and the palette
  useEffect(() => {
    const t = () => useImageTools.getState();
    const set = (patch: Parameters<ReturnType<typeof t>["set"]>[0]) => {
      t().set(patch);
    };
    const info = (title: string, body: string) => {
      useUi.getState().toast({ level: "info", title, body });
    };
    // anything that changes the canvas first drops a transform in progress
    const reshape = (kind: string, params: unknown) => {
      cancelTransform();
      run(kind, params);
    };
    const aid = useAids.getState;
    const active = () => {
      const s = stateRef.current;
      return s && s.active !== null ? findLayer(s.layers, s.active) : undefined;
    };
    const brushPatch = (patch: { size?: number; hardness?: number }) => {
      t().setBrush(patch);
    };
    const current = () => brushOf(t());
    const openWarp = (kind: "liquify" | "puppet") => {
      const layer = active();
      const name = kind === "liquify" ? "Liquify" : "Puppet warp";
      if (!layer || !canWarp(layer)) {
        info(
          "Pick a layer with pixels",
          `${name} bends one layer's pixels. Pick a picture layer first, or rasterize a text, shape or smart object layer.`,
        );
        return;
      }
      setGallery(null);
      setCameraRaw(false);
      // a free transform in progress is applied first, like any other tool change
      void commitTransform(fail).then(() => {
        setWarp({ kind, layer: layer.id });
      });
    };
    return registerUiHandlers({
      "image.tool.move": () => {
        set({ tool: "move" });
      },
      "image.tool.marquee": () => {
        set({ tool: "marquee" });
      },
      "image.tool.marquee_cycle": () => {
        set({ tool: "marquee", marquee: cycle(["rect", "ellipse"] as const, t().marquee) });
      },
      "image.tool.lasso": () => {
        set({ tool: "lasso" });
      },
      "image.tool.lasso_cycle": () => {
        set({ tool: "lasso", lasso: cycle(["free", "polygon", "magnetic"] as const, t().lasso) });
      },
      "image.tool.wand": () => {
        set({ tool: "wand" });
      },
      "image.tool.smart_select": () => {
        set({ tool: "smart" });
      },
      "image.tool.remove": () => {
        set({ tool: "remove" });
      },
      "image.tool.wand_cycle": () => {
        set({ tool: "wand", wand: cycle(["wand", "quick"] as const, t().wand) });
      },
      "image.tool.eyedropper": () => {
        set({ tool: "eyedropper" });
      },
      "image.tool.brush": () => {
        set({ tool: "brush" });
      },
      "image.tool.brush_cycle": () => {
        set({ tool: "brush", brushKind: cycle(["brush", "pencil"] as const, t().brushKind) });
      },
      "image.tool.eraser": () => {
        set({ tool: "eraser" });
      },
      "image.tool.gradient": () => {
        set({ tool: "gradient" });
      },
      "image.tool.gradient_cycle": () => {
        set({ tool: "gradient", fill: cycle(["gradient", "bucket"] as const, t().fill) });
      },
      "image.tool.hand": () => {
        set({ tool: "hand" });
      },
      "image.tool.zoom": () => {
        set({ tool: "zoom" });
      },
      "image.tool.clone": () => {
        set({ tool: "clone" });
      },
      "image.tool.heal": () => {
        set({ tool: "heal" });
      },
      "image.tool.heal_cycle": () => {
        set({ tool: "heal", healKind: cycle(HEAL_KINDS, t().healKind) });
      },
      "image.tool.dodge": () => {
        set({ tool: "tone" });
      },
      "image.tool.dodge_cycle": () => {
        set({ tool: "tone", toneKind: cycle(TONE_KINDS, t().toneKind) });
      },
      "image.tool.blur": () => {
        set({ tool: "blur" });
      },
      "image.tool.crop": () => {
        set({ tool: "crop" });
      },
      "image.tool.text": () => {
        set({ tool: "text" });
      },
      "image.tool.shape": () => {
        set({ tool: "shape" });
      },
      "image.tool.shape_cycle": () => {
        // rectangle, ellipse, polygon, line and custom shape, like photoshop's shift u
        const shape = t().shape;
        const kind = cycle(["rect", "ellipse", "polygon", "line", "custom"] as const, shape.kind);
        set({ tool: "shape", shape: { ...shape, kind } });
      },
      "image.tool.artboard": () => {
        set({ tool: "artboard" });
      },
      "image.tool.pen": () => {
        set({ tool: "pen" });
      },
      "image.tool.pen_cycle": () => {
        set({ tool: "pen", penKind: cycle(["pen", "curvature"] as const, t().penKind) });
      },
      "image.tool.path_select": () => {
        set({ tool: "pathSelect" });
      },
      "image.tool.path_select_cycle": () => {
        set({ tool: "pathSelect", pathSelect: cycle(["path", "direct"] as const, t().pathSelect) });
      },
      "image.paths": () => {
        const panel = document.getElementById("paths-panel");
        panel?.scrollIntoView({ block: "nearest" });
        panel?.querySelector<HTMLElement>("button")?.focus();
      },
      "image.path.make_selection": () => {
        const s = stateRef.current;
        if (s) makeSelection(id, s, "replace", fail);
      },
      "image.layer.add_vector_mask": () => {
        const s = stateRef.current;
        if (s) makeVectorMask(id, s, fail);
      },
      "image.font_browser": () => {
        setGallery(null);
        setCameraRaw(false);
        setWarp(null);
        setWarpText(null);
        setFontBrowser(true);
      },
      "image.text.character": () => {
        set({ tool: "text" });
        window.setTimeout(() => {
          const panel = document.getElementById("character-panel");
          panel?.scrollIntoView({ block: "nearest" });
          panel?.querySelector<HTMLElement>("input")?.focus();
        }, 0);
      },
      "image.text.warp": () => {
        const open = useTextSession.getState().session;
        const layer = active();
        if (open?.doc !== id && !layer?.text) {
          info("Pick a text layer", "Warp text bends a text layer. Pick one, or type some first.");
          return;
        }
        setGallery(null);
        setCameraRaw(false);
        setWarp(null);
        setFontBrowser(false);
        if (open?.doc === id) {
          setWarpText({ opened: false });
          return;
        }
        if (layer?.text) {
          beginText(id, layer.id, layer.text, { typing: false });
          setWarpText({ opened: true });
        }
      },
      "image.text.missing_fonts": () => {
        ipc
          .imageMissingFonts(id)
          .then((list) => {
            if (list.length === 0) {
              info("No missing fonts", "Every font this picture uses is installed.");
              return;
            }
            setMissingFonts(list);
          })
          .catch(fail);
      },
      "image.tool.crop_cycle": () => {
        set({ tool: "crop", cropKind: cycle(["crop", "perspective"] as const, t().cropKind) });
      },
      "image.transform": () => {
        if (!useSessions.getState().transform) void beginTransform(id, "layer", fail);
      },
      "image.select.transform": () => {
        if (!stateRef.current?.selection) {
          info("Nothing is selected", "Select something first, then transform the selection.");
          return;
        }
        if (!useSessions.getState().transform) void beginTransform(id, "selection", fail);
      },
      "image.canvas_size": () => {
        setDialog("canvas");
      },
      "image.image_size": () => {
        setDialog("image");
      },
      "image.upscale": () => {
        setDialog("upscale");
      },
      "image.remove_object": () => {
        const waiting = useRemover.getState().marks[id] ?? [];
        if (waiting.length > 0 || stateRef.current?.selection) {
          void removeObject(id, fail);
          return;
        }
        set({ tool: "remove" });
        info("Paint over what should go", "Or select it first, then use Remove object.");
      },
      "image.colourise": () => {
        ipc.imageColourise(id, "natural").catch(fail);
      },
      "image.colourise_bold": () => {
        ipc.imageColourise(id, "bold").catch(fail);
      },
      "image.portrait_blur": () => {
        const layer = active();
        if (!layer || !canBlur(layer)) {
          info(
            "Pick a layer with a photo",
            "Portrait blur works on one photo. Pick a picture layer or smart object first.",
          );
          return;
        }
        openAi({ kind: "portrait", layer: layer.id });
      },
      "image.replace_sky": () => {
        openAi({ kind: "sky" });
      },
      "image.read_text": () => {
        openAi({ kind: "text" });
      },
      "image.restore_faces": () => {
        ipc.imageRestoreFaces(id).catch(fail);
      },
      "image.reduce_noise": () => {
        ipc.imageReduceNoise(id).catch(fail);
      },
      "image.crop_to_selection": () => {
        const b = stateRef.current?.selectionBounds;
        if (!stateRef.current?.selection || !b || b.w === 0) {
          info("Nothing is selected", "Select the part to keep, then crop to the selection.");
          return;
        }
        reshape("image.crop", { rect: [b.x, b.y, b.w, b.h], deleteOutside: true });
      },
      "image.rotate_right": () => {
        reshape("image.canvas.orient", { op: "rotate90" });
      },
      "image.rotate_left": () => {
        reshape("image.canvas.orient", { op: "rotate270" });
      },
      "image.rotate_180": () => {
        reshape("image.canvas.orient", { op: "rotate180" });
      },
      "image.flip_canvas_h": () => {
        reshape("image.canvas.orient", { op: "flipHorizontal" });
      },
      "image.flip_canvas_v": () => {
        reshape("image.canvas.orient", { op: "flipVertical" });
      },
      "image.flip_layer_h": () => {
        reshape("image.layer.orient", { op: "flipHorizontal" });
      },
      "image.flip_layer_v": () => {
        reshape("image.layer.orient", { op: "flipVertical" });
      },
      "image.export": () => {
        setDialog("export");
      },
      "image.save_for_web": () => {
        setDialog("web");
      },
      "image.export_layers": () => {
        setDialog("layers");
      },
      "image.export_artboards": () => {
        setDialog("artboards");
      },
      "image.save_psd": () => {
        saveAsPhotoshop(id, doc.title).catch(fail);
      },
      "image.view.rulers": () => {
        aid().toggle("rulers");
      },
      "image.view.grid": () => {
        aid().toggle("grid");
      },
      "image.view.guides": () => {
        aid().toggle("guides");
      },
      "image.view.snap": () => {
        aid().toggle("snap");
      },
      "image.view.lock_guides": () => {
        aid().toggle("lockGuides");
        info(
          aid().lockGuides ? "Guides locked" : "Guides unlocked",
          aid().lockGuides
            ? "Guides stay where they are until you unlock them."
            : "Guides can be dragged again with the move tool.",
        );
      },
      "image.view.clear_guides": () => {
        if ((stateRef.current?.guides.length ?? 0) === 0) {
          info("No guides", "Drag from a ruler to add a guide. Ctrl+R shows the rulers.");
          return;
        }
        run("image.guide.clear", {});
      },
      "image.view.fit": () => view?.fit(),
      "image.view.actual_pixels": () => view?.actualPixels(),
      "image.view.zoom_in": () => view?.zoomStep(1),
      "image.view.zoom_out": () => view?.zoomStep(-1),
      "image.select.all": () => {
        run("image.select.op", { op: "all" });
      },
      "image.select.deselect": () => {
        run("image.select.op", { op: "none" });
      },
      "image.select.reselect": () => {
        run("image.select.op", { op: "reselect" });
      },
      "image.select.invert": () => {
        run("image.select.op", { op: "invert" });
      },
      "image.select.subject": () => {
        ipc.imageSelectAi(id, "subject", useCutout.getState().quality).catch(fail);
      },
      "image.select.sky": () => {
        ipc.imageSelectAi(id, "sky", useCutout.getState().quality).catch(fail);
      },
      "image.select.feather": () => {
        setModify("feather");
      },
      "image.select.expand": () => {
        setModify("expand");
      },
      "image.select.contract": () => {
        setModify("contract");
      },
      "image.select.border": () => {
        setModify("border");
      },
      "image.select.smooth": () => {
        setModify("smooth");
      },
      "image.select.color_range": () => {
        setRange(true);
      },
      "image.select.save": () => {
        run("image.select.save", {});
      },
      "image.select.load": () => {
        const first = stateRef.current?.channels[0];
        if (first) run("image.select.load", { channel: first.id });
        else
          useUi.getState().toast({
            level: "info",
            title: "No saved selections",
            body: "Save a selection first, then load it from the panel on the right.",
          });
      },
      "image.quick_mask": () => {
        run("image.quick_mask", { on: !stateRef.current?.quickMask });
      },
      "image.colors.default": () => {
        set({ foreground: [0, 0, 0], background: [1, 1, 1] });
      },
      "image.colors.swap": () => {
        set({ foreground: t().background, background: t().foreground });
      },
      "image.brush.smaller": () => {
        brushPatch({ size: stepSize(current().size, -1) });
      },
      "image.brush.bigger": () => {
        brushPatch({ size: stepSize(current().size, 1) });
      },
      "image.brush.softer": () => {
        brushPatch({ hardness: stepHardness(current().hardness, -1) });
      },
      "image.brush.harder": () => {
        brushPatch({ hardness: stepHardness(current().hardness, 1) });
      },
      "image.edit.clear": () => {
        run("image.paint.fill", { color: null });
      },
      "image.edit.fill_foreground": () => {
        run("image.paint.fill", { color: t().foreground });
      },
      "image.edit.fill_background": () => {
        run("image.paint.fill", { color: t().background });
      },
      "image.layer.new": () => {
        run("image.layer.add");
      },
      "image.layer.via_copy": () => {
        run("image.layer.via_copy", { cut: false });
      },
      "image.layer.via_cut": () => {
        run("image.layer.via_copy", { cut: true });
      },
      "image.layer.duplicate": () => {
        run("image.layer.duplicate");
      },
      "image.layer.delete": () => {
        run("image.layer.remove");
      },
      "image.layer.group": () => {
        run("image.layer.group");
      },
      "image.layer.ungroup": () => {
        run("image.layer.ungroup");
      },
      "image.layer.clip": () => {
        const l = active();
        if (l) run("image.layer.props", { id: l.id, clipped: !l.clipped });
      },
      "image.layer.merge_down": () => {
        run("image.layer.merge_down");
      },
      "image.layer.merge_visible": () => {
        run("image.layer.merge_visible", { flatten: false });
      },
      "image.layer.flatten": () => {
        run("image.layer.merge_visible", { flatten: true });
      },
      "image.layer.add_mask": () => {
        run("image.mask.add", { reveal: true });
      },
      "image.adjustments": () => {
        const panel = document.getElementById("adjustments-panel");
        panel?.scrollIntoView({ block: "nearest" });
        panel?.querySelector<HTMLElement>("button")?.focus();
      },
      "image.auto_tone": () => {
        run("image.adjustment.add", { derive: { auto: "tone" } });
      },
      "image.auto_contrast": () => {
        run("image.adjustment.add", { derive: { auto: "contrast" } });
      },
      "image.auto_color": () => {
        run("image.adjustment.add", { derive: { auto: "color" } });
      },
      "image.equalize": () => {
        run("image.adjustment.add", { derive: "equalize" });
      },
      "image.enhance": () => {
        run("image.adjustment.add", { derive: "enhance" });
      },
      "image.liquify": () => {
        openWarp("liquify");
      },
      "image.puppet_warp": () => {
        openWarp("puppet");
      },
      "image.camera_raw": () => {
        const layer = active();
        if (!layer || layer.group || layer.adjustment || layer.fillLayer) {
          info(
            "Pick a layer with pixels",
            "Camera Raw works on one layer. Pick a picture, text or shape layer first.",
          );
          return;
        }
        setGallery(null);
        setWarp(null);
        setCameraRaw(true);
      },
      "image.filter_gallery": () => {
        const layer = active();
        if (!layer || !canFilter(layer)) {
          info(
            "Pick a layer with pixels",
            "Filters work on one layer. Pick a picture, text, shape or smart object layer first.",
          );
          return;
        }
        setCameraRaw(false);
        setWarp(null);
        setGallery({ layer: layer.id, filter: null });
      },
      "image.remove_background": () => {
        const layer = active();
        if (!canCutOut(layer)) {
          info(
            "Pick a layer with a photo",
            "Remove background works on one layer. Pick a picture layer first, or merge a group.",
          );
          return;
        }
        openCutout(layer.id);
      },
      "image.layer_style": () => {
        const layer = active();
        if (!layer || !canStyle(layer)) {
          info(
            "Pick a layer with pixels",
            "Layer styles go on one layer. Pick a picture, text, shape or smart object layer first.",
          );
          return;
        }
        openStyle(layer.id);
      },
      "image.styles": () => {
        const panel = document.getElementById("styles-panel");
        panel?.scrollIntoView({ block: "nearest" });
        panel?.querySelector<HTMLElement>("button:not(:disabled)")?.focus();
      },
      "image.style.copy": () => {
        const layer = active();
        if (!layer?.style || isEmpty(normalizeStyle(layer.style))) {
          info("No style to copy", "Pick a layer that has a style, then copy it.");
          return;
        }
        useStyleClipboard.getState().copy(layer.style);
      },
      "image.style.paste": () => {
        const layer = active();
        const copied = useStyleClipboard.getState().copied;
        if (!copied) {
          info("No style copied", "Copy a layer's style first, then paste it onto another layer.");
          return;
        }
        if (!layer || !canStyle(layer)) {
          info(
            "Pick a layer with pixels",
            "Layer styles go on picture, text, shape and smart object layers.",
          );
          return;
        }
        run("image.style.set", { ids: [layer.id], style: copied, paste: true });
      },
      "image.style.clear": () => {
        const layer = active();
        if (!layer?.style) {
          info("No style to clear", "The picked layer has no layer style.");
          return;
        }
        run("image.style.set", { ids: [layer.id], style: null });
      },
      "image.smart.convert": () => {
        run("image.smart.convert");
      },
      "image.layer.rasterize": () => {
        run("image.layer.rasterize");
      },
      "image.place_embedded": () => {
        placeFile(id, false).catch(fail);
      },
      "image.place_linked": () => {
        placeFile(id, true).catch(fail);
      },
      "image.smart.edit_contents": () => {
        const layer = active();
        if (!layer?.smart) {
          info("Pick a smart object", "Edit contents works on a smart object layer.");
          return;
        }
        editContents(id, layer.id).catch(fail);
      },
      "image.smart.update": () => {
        const layer = active();
        if (layer?.smart?.linked == null) {
          info(
            "Pick a linked smart object",
            "Only a linked smart object has a file to read again.",
          );
          return;
        }
        updateFromFile(id, layer.id).catch(fail);
      },
      "image.smart.relink": () => {
        const layer = active();
        if (layer?.smart?.linked == null) {
          info(
            "Pick a linked smart object",
            "Only a linked smart object can be pointed at a file.",
          );
          return;
        }
        relink(id, layer.id).catch(fail);
      },
    });
  }, [run, view, id, fail, openStyle, openCutout, doc.title, openAi]);

  // the layers panel's style actions, on whichever layer was asked about
  const styleActions = useMemo<StyleActions>(
    () => ({
      open: openStyle,
      copy: (layer) => {
        useStyleClipboard.getState().copy(layer.style ?? normalizeStyle(null));
      },
      paste: (layer) => {
        const copied = useStyleClipboard.getState().copied;
        if (copied) run("image.style.set", { ids: [layer.id], style: copied, paste: true });
      },
      clear: (layer) => {
        run("image.style.set", { ids: [layer.id], style: null });
      },
      toggleHidden: (layer) => {
        if (layer.style) {
          run("image.style.set", {
            ids: [layer.id],
            style: { ...layer.style, hidden: !layer.style.hidden },
          });
        }
      },
    }),
    [openStyle, run],
  );

  // the style dialog belongs to one layer and gives way to the other side panel takeovers
  const styleGone =
    styleLayer !== null &&
    state !== null &&
    state.loading === null &&
    findLayer(state.layers, styleLayer) === undefined;
  const otherTakeover = gallery !== null || cameraRaw || warp !== null || fontBrowser || !!warpText;
  if (styleLayer !== null && (styleGone || otherTakeover)) setStyleLayer(null);

  // so does remove background. its steps are already on the layer, so nothing is lost.
  const cutoutGone =
    cutout !== null &&
    state !== null &&
    state.loading === null &&
    findLayer(state.layers, cutout) === undefined;
  if (cutout !== null && (cutoutGone || otherTakeover || styleLayer !== null)) setCutout(null);
  const portraitGone =
    aiPanel?.kind === "portrait" &&
    state !== null &&
    state.loading === null &&
    findLayer(state.layers, aiPanel.layer) === undefined;
  if (aiPanel !== null && (portraitGone || otherTakeover || styleLayer !== null)) setAiPanel(null);

  // what the layers panel asks for on a particular layer, whichever one is active
  const smartActions = useMemo<SmartActions>(
    () => ({
      convert: (layer) => {
        run("image.smart.convert", { id: layer });
      },
      editContents: (layer) => {
        editContents(id, layer).catch(fail);
      },
      update: (layer) => {
        updateFromFile(id, layer).catch(fail);
      },
      relink: (layer) => {
        relink(id, layer).catch(fail);
      },
      rasterize: (layer) => {
        run("image.layer.rasterize", { id: layer });
      },
      filters: (layer, filter) => {
        setCameraRaw(false);
        const found = stateRef.current && findLayer(stateRef.current.layers, layer);
        const blur = found ? blurOf(found) : undefined;
        if (blur?.id === filter && blur.kind === DEPTH_BLUR) {
          openAi({ kind: "portrait", layer });
          return;
        }
        if (filter !== null) {
          setGallery({ layer, filter });
          return;
        }
        // a new filter runs on the active layer, so make that the one asked about
        ipc
          .imageCommand(id, "image.layer.select", { id: layer, target: "pixels" })
          .then(() => {
            setGallery({ layer, filter: null });
          })
          .catch(fail);
      },
    }),
    [id, run, fail, openAi],
  );

  // the gallery belongs to one layer: it closes when that layer goes, when the smart
  // filter it was editing goes, and when another layer is picked while adding a filter
  const galleryGone =
    gallery !== null &&
    state !== null &&
    state.loading === null &&
    (() => {
      const layer = findLayer(state.layers, gallery.layer);
      return (
        !layer ||
        (gallery.filter !== null && !layer.smart?.filters.some((f) => f.id === gallery.filter))
      );
    })();
  const activeNow = state?.active ?? null;
  const activeBefore = useRef(activeNow);
  useEffect(() => {
    // only a change of the picked layer counts, not the state catching up with a pick that
    // opened the gallery
    const moved = activeBefore.current !== activeNow;
    activeBefore.current = activeNow;
    if (galleryGone || (moved && gallery?.filter === null && activeNow !== gallery.layer)) {
      setGallery(null);
    }
  }, [galleryGone, activeNow, gallery]);

  // a warp belongs to one layer: its dialog goes, without applying, if that layer goes away
  const warpGone =
    warp !== null &&
    state !== null &&
    state.loading === null &&
    findLayer(state.layers, warp.layer) === undefined;

  const closeDialog = useCallback(() => {
    setDialog(null);
  }, []);

  const pickColor = useCallback((rgb: [number, number, number], background: boolean) => {
    useImageTools.getState().set(background ? { background: rgb } : { foreground: rgb });
  }, []);

  // a plain holder rather than a ref, since tools built during render keep it
  const [lines] = useState<{ current: Snap["lines"] }>(() => ({ current: [] }));
  const tool = useMemo(() => {
    const env = {
      doc: id,
      state,
      aids,
      canDragGuides: tools.tool === "move" && !transforming,
      lines,
      fail,
    };
    // the layer being moved never snaps to itself
    const moving = tools.tool === "move" && state?.active != null ? [state.active] : [];
    const snap = makeSnapper(env, moving);
    const shown = showAnts ? ants : [];
    const base =
      (warp !== null || cutout !== null || aiPanel?.kind === "portrait") && warpTool
        ? warpTool
        : transforming
          ? transformTool({ ants: shown, snap, fail, drawAnts })
          : cropping && state
            ? cropTool({ state, snap, fail })
            : makeTool({ doc: id, state, tools, view, fail, pickColor, snap }, shown);
    return withAids(base, env);
  }, [
    id,
    state,
    tools,
    view,
    fail,
    pickColor,
    ants,
    showAnts,
    aids,
    transforming,
    cropping,
    lines,
    warp,
    cutout,
    aiPanel,
    warpTool,
  ]);

  if (!state || state.loading !== null) {
    return (
      <div className="flex h-full flex-col gap-3 p-6" aria-busy aria-label="Opening the picture">
        <p className="text-sm text-fg-muted">
          {state?.loading ? `Opening ${doc.title}…` : "Loading…"}
        </p>
        <Skeleton className="w-full flex-1 rounded-xl" />
      </div>
    );
  }

  const active = state.active === null ? undefined : findLayer(state.layers, state.active);
  return (
    <div className="flex h-full min-h-0 flex-col">
      {cutout !== null ? <CutoutHints /> : <OptionsBar doc={id} state={state} fail={fail} />}
      <div className="flex min-h-0 flex-1">
        {/* the mode has its own brushes, so the other tools step back until it closes */}
        <div inert={cutout !== null} className={`flex ${cutout !== null ? "opacity-40" : ""}`}>
          <Toolbox
            quickMask={state.quickMask}
            onQuickMask={() => {
              run("image.quick_mask", { on: !state.quickMask });
            }}
          />
        </div>
        <div className="relative flex min-w-0 flex-1 flex-col p-2">
          <TextInput doc={id} fail={fail} />
          {aiPanel === null && <AiStatus doc={id} fail={fail} />}
          <GpuViewport
            document={id}
            title={doc.title}
            tool={tool}
            onReady={setView}
            onZoom={(zoom) => {
              setLevel(levelForZoom(zoom));
            }}
            onCamera={(camera, size) => {
              useViewCamera.getState().set(id, camera, size);
            }}
          />
          <div className="flex items-center gap-0.5 pt-1">
            <IconButton
              size="sm"
              label="Rulers. Drag from one to add a guide"
              command="image.view.rulers"
              active={aids.rulers}
              icon={<PanelTop className="size-3.5" />}
              onClick={() => {
                aids.toggle("rulers");
              }}
            />
            <IconButton
              size="sm"
              label="Grid"
              command="image.view.grid"
              active={aids.grid}
              icon={<Grid3x3 className="size-3.5" />}
              onClick={() => {
                aids.toggle("grid");
              }}
            />
            <IconButton
              size="sm"
              label="Guides"
              command="image.view.guides"
              active={aids.guides}
              icon={<SquareDashed className="size-3.5" />}
              onClick={() => {
                aids.toggle("guides");
              }}
            />
            <IconButton
              size="sm"
              label="Snap to guides, the grid, the canvas and other layers"
              command="image.view.snap"
              active={aids.snap}
              icon={<Magnet className="size-3.5" />}
              onClick={() => {
                aids.toggle("snap");
              }}
            />
            <IconButton
              size="sm"
              label="Grid size and what snaps"
              icon={<Settings2 className="size-3.5" />}
              onClick={() => {
                setDialog("grid");
              }}
            />
            <p className="min-w-0 flex-1 truncate px-1 text-2xs text-fg-subtle" aria-live="polite">
              {`${String(state.width)} × ${String(state.height)} px · ${state.depth === "u8" ? "8" : state.depth === "u16" ? "16" : "32"} bit`}
              {state.profile ? ` · ${state.profile}` : ""}
              {active ? ` · ${active.name}${state.target === "mask" ? " (mask)" : ""}` : ""}
              {state.quickMask ? " · Quick mask: paint white to select, black to deselect" : ""}
              {maskView !== null
                ? " · Showing a mask on its own, Alt click it again to go back"
                : ""}
              {transforming ? " · Enter applies the transform, Esc cancels" : ""}
              {cropping ? " · Enter crops, Esc starts over" : ""}
              {typing?.typing ? " · Enter commits the text, Esc cancels" : ""}
            </p>
          </div>
        </div>
        {cutout !== null && !cutoutGone ? (
          (() => {
            const layer = findLayer(state.layers, cutout);
            if (!layer) return null;
            return (
              <CutoutPanel
                key={layer.id}
                doc={id}
                layer={layer}
                view={view}
                fail={fail}
                onTool={setWarpTool}
                onPreview={setCutoutPreview}
                onClose={() => {
                  setCutout(null);
                }}
              />
            );
          })()
        ) : aiPanel?.kind === "portrait" && !portraitGone ? (
          (() => {
            const layer = findLayer(state.layers, aiPanel.layer);
            if (!layer) return null;
            return (
              <PortraitPanel
                key={layer.id}
                doc={id}
                layer={layer}
                view={view}
                fail={fail}
                onTool={setWarpTool}
                onPreview={setFilterPreview}
                onClose={() => {
                  setAiPanel(null);
                }}
              />
            );
          })()
        ) : aiPanel?.kind === "sky" ? (
          <SkyPanel
            doc={id}
            state={state}
            fail={fail}
            onClose={() => {
              setAiPanel(null);
            }}
          />
        ) : aiPanel?.kind === "text" ? (
          <TextPanel
            doc={id}
            selected={state.selection !== null}
            fail={fail}
            onClose={() => {
              setAiPanel(null);
            }}
          />
        ) : styleLayer !== null && !styleGone && catalogue ? (
          (() => {
            const layer = findLayer(state.layers, styleLayer);
            if (!layer) return null;
            return (
              <LayerStyleDialog
                key={layer.id}
                doc={id}
                layer={layer}
                state={state}
                catalogue={catalogue}
                fail={fail}
                onPreview={setStylePreview}
                onClose={() => {
                  setStyleLayer(null);
                }}
              />
            );
          })()
        ) : warpText ? (
          <WarpTextPanel
            doc={id}
            openedSession={warpText.opened}
            fail={fail}
            onClose={() => {
              setWarpText(null);
            }}
          />
        ) : fontBrowser ? (
          <FontBrowser
            doc={id}
            state={state}
            fail={fail}
            onClose={() => {
              setFontBrowser(false);
            }}
          />
        ) : gallery && !galleryGone && catalogue && !cameraRaw ? (
          (() => {
            const layer = findLayer(state.layers, gallery.layer);
            if (!layer) return null;
            const edit = layer.smart?.filters.find((f) => f.id === gallery.filter);
            return (
              <FilterGallery
                key={`${String(layer.id)}-${String(gallery.filter)}`}
                doc={id}
                layer={layer}
                catalogue={catalogue}
                edit={edit}
                fail={fail}
                onPreview={setFilterPreview}
                onClose={() => {
                  setGallery(null);
                }}
              />
            );
          })()
        ) : warp && !warpGone ? (
          (() => {
            const layer = findLayer(state.layers, warp.layer);
            if (!layer) return null;
            const Dialog = warp.kind === "liquify" ? LiquifyDialog : PuppetWarpDialog;
            return (
              <Dialog
                key={`${warp.kind}-${String(layer.id)}`}
                doc={id}
                layer={layer}
                state={state}
                view={view}
                fail={fail}
                onTool={setWarpTool}
                onClose={() => {
                  setWarp(null);
                }}
              />
            );
          })()
        ) : cameraRaw && active && catalogue ? (
          <CameraRawDialog
            key={active.id}
            doc={id}
            layer={active}
            catalogue={catalogue}
            fail={fail}
            onPreview={setFilterPreview}
            onClose={() => {
              setCameraRaw(false);
            }}
          />
        ) : (
          <aside
            aria-label="Image panels"
            className="flex w-72 shrink-0 flex-col overflow-y-auto border-l border-line bg-panel"
          >
            <Navigator
              doc={id}
              width={state.width}
              height={state.height}
              revision={state}
              view={view}
            />
            <ColorPanel />
            <AdjustmentsPanel
              doc={id}
              catalogue={catalogue}
              fail={fail}
              onCameraRaw={() => {
                void runCommand("image.camera_raw");
              }}
            />
            {(tools.tool === "text" || active?.text || typing) && (
              <CharacterPanel doc={id} state={state} fail={fail} />
            )}
            {active?.adjustment && catalogue && (
              <PropertiesPanel
                key={active.id}
                doc={id}
                state={state}
                layer={active}
                catalogue={catalogue}
                fail={fail}
              />
            )}
            <StylesPanel doc={id} layer={active} catalogue={catalogue} fail={fail} />
            <LayersPanel
              doc={id}
              state={state}
              thumbs={thumbs}
              fail={fail}
              maskView={maskView}
              setMaskView={setMaskView}
              catalogue={catalogue}
              missing={missing}
              smart={smartActions}
              styles={styleActions}
            />
            <PathsPanel doc={id} state={state} fail={fail} />
            <ChannelsPanel doc={id} state={state} fail={fail} />
          </aside>
        )}
      </div>
      <ModifyDialog
        key={modify ?? "none"}
        doc={id}
        op={modify}
        onClose={() => {
          setModify(null);
        }}
        fail={fail}
      />
      <ColorRangeDialog
        doc={id}
        open={range}
        onClose={() => {
          setRange(false);
        }}
        fail={fail}
      />
      <CanvasSizeDialog
        key={`canvas-${String(state.width)}x${String(state.height)}`}
        doc={id}
        state={state}
        open={dialog === "canvas"}
        onClose={closeDialog}
        fail={fail}
      />
      <ImageSizeDialog
        key={`image-${String(state.width)}x${String(state.height)}`}
        doc={id}
        state={state}
        open={dialog === "image"}
        onClose={closeDialog}
        fail={fail}
      />
      <UpscaleDialog
        doc={id}
        state={state}
        open={dialog === "upscale"}
        onClose={closeDialog}
        fail={fail}
      />
      <ExportDialog
        doc={id}
        title={doc.title}
        state={state}
        open={dialog === "export"}
        onClose={closeDialog}
        fail={fail}
      />
      <SaveForWebDialog
        doc={id}
        title={doc.title}
        state={state}
        open={dialog === "web"}
        onClose={closeDialog}
        fail={fail}
      />
      <ExportLayersDialog
        doc={id}
        state={state}
        open={dialog === "layers"}
        onClose={closeDialog}
        fail={fail}
      />
      <ExportArtboardsDialog
        doc={id}
        state={state}
        open={dialog === "artboards"}
        onClose={closeDialog}
        fail={fail}
      />
      <GridDialog open={dialog === "grid"} onClose={closeDialog} />
      <MissingFontsDialog
        doc={id}
        open={missingFonts !== null}
        families={missingFonts ?? []}
        fail={fail}
        onClose={() => {
          setMissingFonts(null);
        }}
      />
    </div>
  );
}
