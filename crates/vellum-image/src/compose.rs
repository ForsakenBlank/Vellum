//! turns a document into a render graph for the phase 4 engine.
//!
//! layers composite bottom to top the way photoshop does:
//!
//! - a layer is its pixels, hidden by its mask if it has one, blended onto what is below
//!   with its blend mode, opacity and fill.
//! - a clipping group is a base layer and the clipped layers right above it. each clipped
//!   layer is blended onto the base, limited to where the base has pixels, and the result
//!   is blended down with the base's blend mode and opacity. the base's fill only fades
//!   the base's own pixels.
//! - a pass through group (photoshop's default) blends its children straight into what is
//!   below; its opacity and mask fade between the result and the backdrop. any other blend
//!   mode isolates the group: children composite on their own first.
//!
//! blending happens on the document's own values, as photoshop does, and one colour node
//! at the end takes the result into the working space. that also means a render of the
//! graph without that node ([`build_raw`]) gives back exact document values, which merging
//! layers and "sample all layers" rely on.
//!
//! the graph is plain data and cheap to rebuild after every change. sources hash the tile
//! revisions they read, so the engine only redraws what changed.

use std::hash::Hasher;
use std::sync::{Arc, OnceLock};

use vellum_gpu::graph::{Graph, ImageSource, Node, NodeId};
use vellum_gpu::image::SourcePixels;
use vellum_gpu::nodes::{self, blend::mode_param};
use vellum_gpu::{BlendMode, ColorTransform, IRect, NodeRegistry, WorkingSpace};

use crate::document::{Content, ImageDocument, Layer, LayerId};
use crate::raster::{Channels, Depth, Raster, TileData, tile_of, tile_rect, tiles_under};

/// what stands in for part of a document while something is being drawn
#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub enum Part {
    Pixels(LayerId),
    Mask(LayerId),
    Selection,
    /// a smart object's filter mask
    FilterMask(LayerId),
    /// the colours a cutout draws along its edge
    EdgeColors(LayerId),
    /// the shadow a cutout keeps
    KeptShadow(LayerId),
}

/// temporary changes shown while a tool is in use, never stored in the document
#[derive(Clone, Default)]
pub struct Preview {
    /// pixels that replace a part of the document, eg a brush stroke in progress
    pub replace: Option<(Part, Raster)>,
    /// layers drawn shifted by whole pixels while they are dragged
    pub offset: Option<(Vec<LayerId>, i32, i32)>,
    /// shows one layer's mask on its own in black and white
    pub show_mask: Option<LayerId>,
    /// a free transform in progress
    pub transform: Option<TransformPreview>,
    /// liquify or puppet warp in progress: a layer drawn through a mesh
    pub mesh: Option<(LayerId, Arc<crate::warp::Mesh>)>,
    /// a filter dialog open on a layer: the filter drawn on top of it until it is applied
    pub filter: Option<FilterPreview>,
    /// text being typed with the type tool
    pub text: Option<TextPreview>,
    /// a layer style dialog open on a layer: its settings drawn in place of the stored style
    pub style: Option<StylePreview>,
    /// the remove background mode open on a layer
    pub cutout: Option<CutoutPreview>,
}

/// how the remove background mode shows the layer it works on
#[derive(
    Debug, Clone, Copy, PartialEq, Eq, Default, serde::Serialize, serde::Deserialize, ts_rs::TS,
)]
#[serde(rename_all = "camelCase")]
#[ts(export)]
pub enum CutoutView {
    /// the whole layer, with what is removed tinted red
    #[default]
    Overlay,
    /// the subject on nothing, which the viewport draws as a checkerboard
    Checkerboard,
    /// the subject on a flat colour
    Color,
    /// the layer as it was
    Original,
    /// the whole document as it is, new background included
    Result,
}

#[derive(Debug, Clone, PartialEq, serde::Serialize, serde::Deserialize, ts_rs::TS)]
#[serde(rename_all = "camelCase")]
#[ts(export)]
pub struct CutoutPreview {
    pub layer: LayerId,
    pub view: CutoutView,
    /// straight srgb, for the colour view
    pub color: [f32; 3],
}

/// a layer style shown on a layer before the dialog applies it
#[derive(Clone, Debug, PartialEq, serde::Serialize, serde::Deserialize, ts_rs::TS)]
#[serde(rename_all = "camelCase")]
#[ts(export)]
pub struct StylePreview {
    pub layer: LayerId,
    /// the style to draw, or none to draw the layer without one
    pub style: Option<crate::styles::LayerStyle>,
}

/// text being typed: drawn in place of a text layer's pixels, or as a new layer just
/// above another, until the type tool commits it
#[derive(Clone)]
pub struct TextPreview {
    /// the text layer being edited, or none for new text
    pub layer: Option<LayerId>,
    /// new text sits above this layer, or on top of everything when it is none
    pub above: Option<LayerId>,
    pub pixels: Raster,
}

/// a filter shown on a layer before it is applied
#[derive(Clone, Debug, PartialEq, serde::Serialize, serde::Deserialize, ts_rs::TS)]
#[serde(rename_all = "camelCase")]
#[ts(export)]
pub struct FilterPreview {
    pub layer: LayerId,
    /// the render node
    pub kind: String,
    #[serde(default)]
    pub params: std::collections::BTreeMap<String, vellum_gpu::ParamValue>,
    /// where a before and after split sits, 0 to 1 across the canvas: left of it shows
    /// the layer as it is, right of it with the filter. none shows the filter everywhere.
    #[serde(default)]
    pub split: Option<f32>,
    /// a smart filter on the layer that this one stands in for while its dialog is open:
    /// the stored filter is drawn with `kind` and `params` instead of drawing a new one on top
    #[serde(default)]
    pub replace: Option<u32>,
}

/// a mask that is 0 left of the split (0 to 1 across the canvas) and 1 right of it. whole
/// tiles share one buffer, so a big canvas costs a few tiles; only the tile column the
/// split falls in is written.
pub fn split_mask(canvas: IRect, split: f32) -> Raster {
    let mut mask = Raster::gray(Depth::U8, 1.0);
    let x = canvas.x + (canvas.w as f32 * split.clamp(0.0, 1.0)).round() as i32;
    let edge = IRect::new(canvas.x, canvas.y, (x - canvas.x).max(0) as u32, canvas.h);
    if edge.is_empty() {
        return mask;
    }
    let zero = Arc::new(TileData::filled(Depth::U8, Channels::Gray, 0.0));
    let tx_last = tile_of(edge.right() - 1, 0).0.0;
    for (tx, ty) in tiles_under(edge) {
        if tx < tx_last {
            mask.set_tile(tx, ty, Some(zero.clone()));
        }
    }
    // the last column holds the split itself, so it is written pixel by pixel
    let from = tile_rect(tx_last, 0).x.max(edge.x);
    mask.update(
        IRect::new(from, edge.y, (edge.right() - from).max(0) as u32, edge.h),
        |_, _, v| v[0] = 0.0,
    );
    mask
}

/// what a free transform shows before it is committed
#[derive(Clone, Debug)]
pub struct TransformPreview {
    pub spec: crate::transform::TransformSpec,
    pub plan: crate::transform::Plan,
}

/// a raster in the graph, as document values, with an optional whole pixel shift
pub struct RasterSource {
    raster: Raster,
    dx: i32,
    dy: i32,
}

impl RasterSource {
    pub fn new(raster: Raster) -> Self {
        Self {
            raster,
            dx: 0,
            dy: 0,
        }
    }

    pub fn shifted(mut self, dx: i32, dy: i32) -> Self {
        self.dx = dx;
        self.dy = dy;
        self
    }

    /// the shift at a mip level, rounded down. at a coarse level a shift that is not a
    /// multiple of the level's scale lands up to half a screen pixel off, only while
    /// dragging.
    fn shift_at(&self, level: u32) -> (i32, i32) {
        let s = 1i32 << level.min(30);
        (self.dx.div_euclid(s), self.dy.div_euclid(s))
    }
}

impl ImageSource for RasterSource {
    fn bounds(&self) -> IRect {
        self.raster.tile_extent().translate(self.dx, self.dy)
    }

    fn key(&self, region: IRect, level: u32, h: &mut dyn Hasher) {
        h.write_i32(self.dx);
        h.write_i32(self.dy);
        let r0 = region.to_level0(level).translate(-self.dx, -self.dy);
        self.raster.hash_region(r0, h);
    }

    fn read(&self, region: IRect, level: u32) -> Option<SourcePixels> {
        let (sx, sy) = self.shift_at(level);
        let mut px = self.raster.read_level(region.translate(-sx, -sy), level)?;
        px.rect = px.rect.translate(sx, sy);
        Some(px)
    }

    fn to_working(&self, _working: WorkingSpace) -> ColorTransform {
        ColorTransform::identity()
    }
}

/// every render node, for adjustments and filters named by id
pub fn registry() -> &'static NodeRegistry {
    static REGISTRY: OnceLock<NodeRegistry> = OnceLock::new();
    REGISTRY.get_or_init(NodeRegistry::with_builtins)
}

struct Builder<'a> {
    g: Graph,
    preview: &'a Preview,
    /// the selection, which floats the pixels a transform moves
    selection: Option<&'a Raster>,
    doc: &'a ImageDocument,
    /// new text from the type tool has been put into the graph
    text_placed: bool,
}

impl Builder<'_> {
    fn source(&mut self, source: RasterSource) -> NodeId {
        self.g
            .add(Node::of(nodes::ImageNode).source(Arc::new(source)))
    }

    fn shift(&self, id: LayerId) -> (i32, i32) {
        match &self.preview.offset {
            Some((ids, dx, dy)) if ids.contains(&id) => (*dx, *dy),
            _ => (0, 0),
        }
    }

    /// the transform previewed on a part, if any
    fn transforming(&self, part: &Part) -> Option<&TransformPreview> {
        self.preview
            .transform
            .as_ref()
            .filter(|t| t.plan.parts.contains(part))
    }

    fn replaced(&self, part: &Part) -> Option<&Raster> {
        match &self.preview.replace {
            Some((p, r)) if p == part => Some(r),
            _ => None,
        }
    }

    /// the layer's own pixels, or its isolated group composite
    fn content(&mut self, layer: &Layer) -> Option<NodeId> {
        let node = match &layer.content {
            Content::Pixels(raster) => {
                let raster = self
                    .replaced(&Part::Pixels(layer.id))
                    .unwrap_or(raster)
                    .clone();
                if raster.is_empty() {
                    return None;
                }
                let (dx, dy) = self.shift(layer.id);
                self.source(RasterSource::new(raster).shifted(dx, dy))
            }
            Content::Group { children, .. } => {
                let inside = self.stack(children, None);
                let Some(board) = layer.artboard else {
                    return inside;
                };
                // an artboard: its background under its contents, both cut to its box
                let node = match (board.background, inside) {
                    (Some(bg), inside) => {
                        let bg = crate::vector_ops::to_doc(self.doc)(bg);
                        let solid = self.g.add(Node::of(nodes::SolidNode).param("color", bg));
                        match inside {
                            Some(i) => {
                                Some(self.blend(Some(solid), i, BlendMode::Normal, 1.0, 1.0, None))
                            }
                            None => Some(solid),
                        }
                    }
                    (None, inside) => inside,
                };
                let node = node?;
                let mut rect = Raster::gray(crate::raster::Depth::U8, 0.0);
                rect.update(board.rect, |_, _, v| v[0] = 1.0);
                let m = self.source(RasterSource::new(rect));
                return Some(
                    self.g
                        .add(Node::of(nodes::MaskNode).input(0, node).input(1, m)),
                );
            }
            Content::Adjustment(_) => return None,
            Content::Fill(fill) => {
                let n = crate::fills::node(fill, self.doc.canvas());
                self.g.add(n)
            }
            Content::Smart(s) => self.smart(layer.id, s),
            Content::Text { pixels, .. } | Content::Shape { pixels, .. } => {
                let pixels = match &self.preview.text {
                    Some(t) if t.layer == Some(layer.id) => &t.pixels,
                    _ => pixels,
                };
                if pixels.is_empty() {
                    return None;
                }
                let (dx, dy) = self.shift(layer.id);
                self.source(RasterSource::new(pixels.clone()).shifted(dx, dy))
            }
        };
        let node = self.edge_colors(layer, node);
        let node = match &self.preview.mesh {
            Some((id, mesh)) if *id == layer.id => {
                let n = mesh.node().input(0, node);
                self.g.add(n)
            }
            _ => node,
        };
        let node = {
            let area = layer.bounds();
            self.previewed(layer.id, node, area)
        };
        if let Some(t) = self.transforming(&Part::Pixels(layer.id)).cloned() {
            let sel = match (t.plan.lift, self.selection) {
                (true, Some(s)) => Some(self.source(RasterSource::new(s.clone()))),
                _ => None,
            };
            if let Ok(moved) = crate::transform::pixels_node(&mut self.g, node, sel, &t.spec) {
                return Some(moved);
            }
        }
        Some(node)
    }

    /// a cutout's clean colours over the edge of the layer's own. they were taken from the
    /// pixels as they are, so they stay away while something is changing those.
    fn edge_colors(&mut self, layer: &Layer, node: NodeId) -> NodeId {
        let id = layer.id;
        let changing = self.replaced(&Part::Pixels(id)).is_some()
            || self.preview.mesh.as_ref().is_some_and(|(l, _)| *l == id)
            || self.preview.filter.as_ref().is_some_and(|f| f.layer == id)
            || self
                .preview
                .text
                .as_ref()
                .is_some_and(|t| t.layer == Some(id));
        let colors = layer
            .mask
            .as_ref()
            .filter(|m| m.enabled && !changing)
            .and_then(|m| m.cutout.as_deref())
            .and_then(|c| c.live_colors(layer))
            .cloned();
        let Some(colors) = colors else {
            return node;
        };
        let (dx, dy) = self.shift(id);
        let c = self.source(RasterSource::new(colors).shifted(dx, dy));
        self.blend(Some(node), c, BlendMode::Normal, 1.0, 1.0, None)
    }

    /// the shadow a cutout keeps, laid on what is below the layer
    fn kept_shadow(&mut self, layer: &Layer, backdrop: Option<NodeId>) -> Option<NodeId> {
        let Some((shadow, strength)) = layer
            .mask
            .as_ref()
            .filter(|m| m.enabled)
            .and_then(|m| m.cutout.as_deref())
            .and_then(|c| c.live_shadow())
        else {
            return backdrop;
        };
        let raster = shadow.clone();
        let linked = layer.mask.as_ref().is_some_and(|m| m.linked);
        let (dx, dy) = if linked { self.shift(layer.id) } else { (0, 0) };
        let mut m = self.source(RasterSource::new(raster).shifted(dx, dy));
        if let Some(t) = self.transforming(&Part::KeptShadow(layer.id)).cloned()
            && let Ok(moved) = crate::transform::gray_node(&mut self.g, m, 0.0, &t.spec)
        {
            m = moved;
        }
        let black = self
            .g
            .add(Node::of(nodes::SolidNode).param("color", [0.0, 0.0, 0.0, 1.0]));
        let dark = self.g.add(
            Node::of(nodes::MaskNode)
                .param("outside", 0.0)
                .input(0, black)
                .input(1, m),
        );
        let opacity = layer.opacity * strength;
        Some(self.blend(backdrop, dark, BlendMode::Normal, opacity, 1.0, None))
    }

    /// a raster in a smart object's own pixels, put where its transform says
    fn placed(
        &mut self,
        s: &crate::smart::SmartObject,
        raster: &Raster,
        (dx, dy): (i32, i32),
    ) -> NodeId {
        if s.is_identity_placement() {
            let [.., e, f] = s.transform;
            return self
                .source(RasterSource::new(raster.clone()).shifted(e as i32 + dx, f as i32 + dy));
        }
        let src = self.source(RasterSource::new(raster.clone()));
        let mut m = s.matrix();
        m[2] += dx as f32;
        m[5] += dy as f32;
        self.g.add(
            Node::of(nodes::TransformNode)
                .param("matrix", m)
                .input(0, src),
        )
    }

    /// a smart object: its pixels placed by its transform, then each smart filter, then
    /// the filter mask fading between the two
    fn smart(&mut self, id: LayerId, s: &crate::smart::SmartObject) -> NodeId {
        let (dx, dy) = self.shift(id);
        let mut node = self.placed(s, &s.source, (dx, dy));
        // a filter being edited shows even while hidden, with the dialog's settings
        let swap = self
            .preview
            .filter
            .clone()
            .filter(|p| p.layer == id && p.replace.is_some());
        let shown = |f: &crate::smart::SmartFilter| {
            f.visible || swap.as_ref().is_some_and(|p| p.replace == Some(f.id))
        };
        if (!s.filters_visible && swap.is_none()) || !s.filters.iter().any(shown) {
            return node;
        }
        let before = node;
        let area = s.bounds().translate(dx, dy);
        let canvas = self.doc.canvas();
        for f in s.filters.iter().filter(|f| shown(f)) {
            let (kind, params) = match &swap {
                Some(p) if p.replace == Some(f.id) => (&p.kind, &p.params),
                _ => (&f.kind, &f.params),
            };
            let Some(n) = crate::smart::filter_node(kind, params, area, canvas, registry()) else {
                continue;
            };
            let mut n = n.input(0, node);
            if f.kind == crate::portrait::KIND
                && let Some(depth) = &s.depth
            {
                let depth = self.placed(s, depth, (dx, dy));
                n = n.input(1, depth);
            }
            let after = self.g.add(n);
            node = crate::smart::blend_filter(&mut self.g, node, after, f);
        }
        if let Some(mask) = &s.filter_mask {
            let mask = self.replaced(&Part::FilterMask(id)).unwrap_or(mask).clone();
            let fill = mask.fill();
            let m = self.source(RasterSource::new(mask));
            node = self.g.add(
                Node::of(nodes::style::MixNode)
                    .param("masked", true)
                    .param("outside", fill)
                    .input(0, before)
                    .input(1, node)
                    .input(2, m),
            );
        }
        node
    }

    /// `node` with the filter a dialog is showing on this layer, if there is one: all over,
    /// or only right of the before and after split
    fn previewed(&mut self, layer: LayerId, node: NodeId, area: IRect) -> NodeId {
        let Some(f) = self
            .preview
            .filter
            .clone()
            .filter(|f| f.layer == layer && f.replace.is_none())
        else {
            return node;
        };
        let canvas = self.doc.canvas();
        let anchor = if area.is_empty() { canvas } else { area };
        let Some(n) = crate::smart::filter_node(&f.kind, &f.params, anchor, canvas, registry())
        else {
            return node;
        };
        let after = self.g.add(n.input(0, node));
        let Some(split) = f.split else {
            return after;
        };
        let mask = self.source(RasterSource::new(split_mask(canvas, split)));
        self.g.add(
            Node::of(nodes::style::MixNode)
                .param("masked", true)
                .param("outside", 1.0)
                .input(0, node)
                .input(1, after)
                .input(2, mask),
        )
    }

    /// lands an adjustment's result: faded by opacity and fill through the layer's mask,
    /// or blended with its mode
    fn land(&mut self, layer: &Layer, before: NodeId, after: NodeId) -> NodeId {
        let amount = (layer.opacity * layer.fill).clamp(0.0, 1.0) * 100.0;
        if layer.blend != BlendMode::Normal {
            let after = self.masked(layer, after);
            return self.blend(
                Some(before),
                after,
                layer.blend,
                layer.opacity,
                layer.fill,
                None,
            );
        }
        let mut mix = Node::of(nodes::style::MixNode)
            .param("amount", amount)
            .input(0, before)
            .input(1, after);
        if let Some(mask) = layer.mask.as_ref().filter(|m| m.enabled) {
            let raster = self
                .replaced(&Part::Mask(layer.id))
                .unwrap_or(&mask.raster)
                .clone();
            let fill = raster.fill();
            let m = self.source(RasterSource::new(raster));
            mix = mix.param("masked", true).param("outside", fill).input(2, m);
        }
        self.g.add(mix)
    }

    /// an adjustment layer applied to `backdrop`
    fn adjust(&mut self, layer: &Layer, backdrop: Option<NodeId>) -> Option<NodeId> {
        let Content::Adjustment(adj) = &layer.content else {
            return backdrop;
        };
        let back = backdrop?;
        let Some(node) = crate::adjustments::node(adj, self.doc, registry()) else {
            return backdrop;
        };
        let after = self.g.add(node.input(0, back));
        Some(self.land(layer, back, after))
    }

    /// hides parts of `node` with the layer's mask
    fn masked(&mut self, layer: &Layer, node: NodeId) -> NodeId {
        let node = match layer.vector_mask.as_ref().filter(|v| v.mask.enabled) {
            Some(v) => {
                let fill = v.raster.fill();
                let (dx, dy) = self.shift(layer.id);
                let m = self.source(RasterSource::new(v.raster.clone()).shifted(dx, dy));
                self.g.add(
                    Node::of(nodes::MaskNode)
                        .param("outside", fill)
                        .input(0, node)
                        .input(1, m),
                )
            }
            None => node,
        };
        let Some(mask) = layer.mask.as_ref().filter(|m| m.enabled) else {
            return node;
        };
        let raster = self
            .replaced(&Part::Mask(layer.id))
            .unwrap_or(&mask.raster)
            .clone();
        let fill = raster.fill();
        let (dx, dy) = if mask.linked {
            self.shift(layer.id)
        } else {
            (0, 0)
        };
        let mut m = self.source(RasterSource::new(raster).shifted(dx, dy));
        if let Some(t) = self.transforming(&Part::Mask(layer.id)).cloned()
            && let Ok(moved) = crate::transform::gray_node(&mut self.g, m, fill, &t.spec)
        {
            m = moved;
        }
        self.g.add(
            Node::of(nodes::MaskNode)
                .param("outside", fill)
                .input(0, node)
                .input(1, m),
        )
    }

    fn blend(
        &mut self,
        backdrop: Option<NodeId>,
        layer: NodeId,
        mode: BlendMode,
        opacity: f32,
        fill: f32,
        clip: Option<NodeId>,
    ) -> NodeId {
        let mut node = Node::of(nodes::BlendNode)
            .param("mode", mode_param(mode))
            .param("opacity", opacity.clamp(0.0, 1.0) * 100.0)
            .param("fill", fill.clamp(0.0, 1.0) * 100.0)
            .input(1, layer);
        if let Some(b) = backdrop {
            node = node.input(0, b);
        }
        if let Some(c) = clip {
            node = node.param("mask_channel", "alpha").input(2, c);
        }
        self.g.add(node)
    }

    /// the layer being cut out on its own, as the remove background mode shows it
    fn cutout_view(&mut self, layer: &Layer, shown: &CutoutPreview) -> NodeId {
        let node = match shown.view {
            CutoutView::Original | CutoutView::Overlay => {
                let whole = self.stack(&[crate::cutout::bare(layer)], None);
                match layer
                    .mask
                    .as_ref()
                    .filter(|_| shown.view == CutoutView::Overlay)
                {
                    Some(mask) => {
                        let raster = self
                            .replaced(&Part::Mask(layer.id))
                            .unwrap_or(&mask.raster)
                            .clone();
                        Some(self.red_over(whole, raster))
                    }
                    None => whole,
                }
            }
            CutoutView::Checkerboard | CutoutView::Color | CutoutView::Result => {
                let below = (shown.view == CutoutView::Color).then(|| {
                    let [r, g, b] = shown.color;
                    let color = crate::vector_ops::to_doc(self.doc)([r, g, b, 1.0]);
                    self.g.add(Node::of(nodes::SolidNode).param("color", color))
                });
                let alone = Layer {
                    visible: true,
                    opacity: 1.0,
                    clipped: false,
                    blend: BlendMode::Normal,
                    ..layer.clone()
                };
                self.stack(&[alone], below)
            }
        };
        node.unwrap_or_else(|| {
            let empty = Raster::new(Channels::Rgba, self.doc.depth, 0.0);
            self.source(RasterSource::new(empty))
        })
    }

    /// tints what a mask hides
    fn red_over(&mut self, below: Option<NodeId>, mask: Raster) -> NodeId {
        let red = crate::vector_ops::to_doc(self.doc)([1.0, 0.1, 0.25, 1.0]);
        let red = self.g.add(Node::of(nodes::SolidNode).param("color", red));
        let fill = mask.fill();
        let m = self.source(RasterSource::new(mask));
        let hidden = self.g.add(
            Node::of(nodes::MaskNode)
                .param("invert", true)
                .param("outside", fill)
                .input(0, red)
                .input(1, m),
        );
        // only over the layer's own pixels, not the empty canvas around it
        self.blend(below, hidden, BlendMode::Normal, 0.6, 1.0, below)
    }

    fn stack(&mut self, layers: &[Layer], backdrop: Option<NodeId>) -> Option<NodeId> {
        let mut acc = backdrop;
        let mut i = 0;
        while i < layers.len() {
            let base = &layers[i];
            let mut j = i + 1;
            while j < layers.len() && layers[j].clipped {
                j += 1;
            }
            if base.visible {
                acc = self.layer(base, &layers[i + 1..j], acc);
            }
            if let Some(t) = &self.preview.text
                && t.layer.is_none()
                && t.above
                    .is_some_and(|a| layers[i..j].iter().any(|l| l.id == a))
            {
                acc = self.new_text(acc);
            }
            i = j;
        }
        acc
    }

    /// new text from the type tool over what is below it
    fn new_text(&mut self, backdrop: Option<NodeId>) -> Option<NodeId> {
        let Some(t) = self.preview.text.as_ref().filter(|t| t.layer.is_none()) else {
            return backdrop;
        };
        self.text_placed = true;
        if t.pixels.is_empty() {
            return backdrop;
        }
        let n = self.source(RasterSource::new(t.pixels.clone()));
        Some(self.blend(backdrop, n, BlendMode::Normal, 1.0, 1.0, None))
    }

    fn layer(&mut self, base: &Layer, clips: &[Layer], backdrop: Option<NodeId>) -> Option<NodeId> {
        if matches!(base.content, Content::Adjustment(_)) {
            return self.adjust(base, backdrop);
        }
        if let Content::Group {
            children,
            pass_through: true,
            ..
        } = &base.content
            && base.artboard.is_none()
            && clips.is_empty()
            && base.blend == BlendMode::Normal
        {
            let after = self.stack(children, backdrop)?;
            let faded = base.opacity < 1.0;
            let masked = base.mask.as_ref().is_some_and(|m| m.enabled);
            if !faded && !masked {
                return Some(after);
            }
            let after = self.masked(base, after);
            return Some(self.blend(backdrop, after, BlendMode::Normal, base.opacity, 1.0, None));
        }

        let Some(content) = self.content(base) else {
            // an empty base still clips its layers to nothing
            return backdrop;
        };
        let raw = self.masked(base, content);
        let mut result = if clips.is_empty() || base.fill >= 1.0 {
            raw
        } else {
            self.g.add(
                Node::of(nodes::MaskNode)
                    .param("outside", base.fill.clamp(0.0, 1.0))
                    .input(0, raw),
            )
        };
        let base_fill = if clips.is_empty() { base.fill } else { 1.0 };
        for clip in clips.iter().filter(|c| c.visible) {
            if matches!(clip.content, Content::Adjustment(_)) {
                if let Some(r) = self.adjust(clip, Some(result)) {
                    result = r;
                }
                continue;
            }
            let Some(c) = self.content(clip) else {
                continue;
            };
            let c = self.masked(clip, c);
            result = self.blend(
                Some(result),
                c,
                clip.blend,
                clip.opacity,
                clip.fill,
                Some(raw),
            );
        }
        let backdrop = self.kept_shadow(base, backdrop);
        let shown_style = match self.preview.style.as_ref().filter(|p| p.layer == base.id) {
            Some(p) => p.style.as_ref(),
            None => base.style.as_ref(),
        };
        if let Some(style) = shown_style.filter(|s| s.shows()) {
            let built = crate::styles::build(
                &mut self.g,
                style,
                result,
                base_fill,
                base.opacity,
                backdrop,
                self.doc.canvas(),
            );
            return Some(self.blend(
                built.backdrop,
                built.body,
                base.blend,
                base.opacity,
                1.0,
                None,
            ));
        }
        Some(self.blend(backdrop, result, base.blend, base.opacity, base_fill, None))
    }
}

/// the graph that draws `doc` in the working space, and the node to render. `preview`
/// adds whatever a tool is showing without changing the document.
pub fn build(doc: &ImageDocument, preview: &Preview) -> (Graph, NodeId) {
    let (mut g, top) = build_raw(doc, preview);
    let to_working = doc.color.to_working(doc.working());
    if to_working.is_identity() {
        return (g, top);
    }
    let out = g.add(Node::of(nodes::LutNode).transform(to_working).input(0, top));
    (g, out)
}

/// like [`build`], but leaves values as the document stores them (premultiplied)
pub fn build_raw(doc: &ImageDocument, preview: &Preview) -> (Graph, NodeId) {
    let mut b = Builder {
        g: Graph::new(),
        preview,
        selection: doc.selection.as_ref(),
        doc,
        text_placed: false,
    };
    if let Some(id) = preview.show_mask
        && let Some(mask) = doc.layer(id).and_then(|l| l.mask.as_ref())
    {
        let raster = b.replaced(&Part::Mask(id)).unwrap_or(&mask.raster).clone();
        let fill = raster.fill();
        let white =
            b.g.add(Node::of(nodes::SolidNode).param("color", [fill, fill, fill, 1.0]));
        let m = b.source(RasterSource::new(raster));
        let top = b.blend(Some(white), m, BlendMode::Normal, 1.0, 1.0, None);
        return (b.g, top);
    }
    if let Some(shown) = preview
        .cutout
        .as_ref()
        .filter(|c| c.view != CutoutView::Result)
        && let Some(layer) = doc.layer(shown.layer)
    {
        let top = b.cutout_view(layer, shown);
        return (b.g, top);
    }
    let mut top = b.stack(&doc.layers, None);
    if !b.text_placed {
        top = b.new_text(top);
    }
    if doc.quick_mask {
        let selection = b
            .replaced(&Part::Selection)
            .cloned()
            .or_else(|| doc.selection.clone())
            .unwrap_or_else(|| Raster::gray(crate::raster::Depth::U8, 0.0));
        let red =
            b.g.add(Node::of(nodes::SolidNode).param("color", [1.0, 0.0, 0.0, 1.0]));
        let fill = selection.fill();
        let s = b.source(RasterSource::new(selection));
        let overlay = b.g.add(
            Node::of(nodes::MaskNode)
                .param("invert", true)
                .param("outside", fill)
                .input(0, red)
                .input(1, s),
        );
        top = Some(b.blend(top, overlay, BlendMode::Normal, 0.5, 1.0, None));
    }
    let top = top.unwrap_or_else(|| {
        b.source(RasterSource::new(Raster::new(
            Channels::Rgba,
            doc.depth,
            0.0,
        )))
    });
    (b.g, top)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_split_mask_is_zero_left_of_the_split_and_one_right_of_it() {
        let canvas = IRect::new(0, 0, 1000, 40);
        let mask = split_mask(canvas, 0.6);
        for x in [0, 255, 256, 599] {
            assert_eq!(mask.get(x, 10, 0), 0.0, "x {x}");
        }
        for x in [600, 601, 767, 999] {
            assert_eq!(mask.get(x, 10, 0), 1.0, "x {x}");
        }
        // a split at either end is all after or all before
        assert_eq!(split_mask(canvas, 0.0).get(0, 0, 0), 1.0);
        assert_eq!(split_mask(canvas, 1.0).get(999, 0, 0), 0.0);
    }

    #[test]
    fn a_big_canvas_splits_with_a_few_shared_tiles() {
        let canvas = IRect::new(0, 0, 30_000, 30_000);
        let mask = split_mask(canvas, 0.5);
        assert_eq!(mask.get(14_999, 20_000, 0), 0.0);
        assert_eq!(mask.get(15_000, 20_000, 0), 1.0);
        // whole tiles left of the split are one shared buffer
        let a = mask.tile(0, 0).unwrap();
        let b = mask.tile(10, 40).unwrap();
        assert!(Arc::ptr_eq(&a.data, &b.data));
    }

    #[test]
    fn a_style_preview_stands_in_for_the_stored_style_until_it_is_cleared() {
        use crate::raster::{Depth, Raster};
        use crate::styles::{LayerStyle, default_stroke};
        let mut doc = ImageDocument::new("t", 64, 64, Depth::U8, Some([1.0, 1.0, 1.0, 1.0]));
        let id = doc.new_id();
        let mut r = Raster::rgba(Depth::U8);
        r.update(IRect::new(16, 16, 20, 20), |_, _, p| {
            p.copy_from_slice(&[1.0, 0.0, 0.0, 1.0])
        });
        doc.layers.push(Layer::pixels(id, "red", r));
        // a black stroke just outside the square, from the preview and not the document
        let shown = |doc: &ImageDocument, preview: &Preview| {
            let (g, n) = build(doc, preview);
            let out = crate::flatten::node_to_raster(
                &g,
                n,
                IRect::new(0, 0, 64, 64),
                Depth::U8,
                doc.working(),
            )
            .expect("render");
            out.get(14, 25, 0)
        };
        assert!(
            shown(&doc, &Preview::default()) > 0.9,
            "no style, white outside"
        );
        let preview = Preview {
            style: Some(StylePreview {
                layer: id,
                style: Some(LayerStyle {
                    stroke: Some(default_stroke()),
                    ..Default::default()
                }),
            }),
            ..Default::default()
        };
        assert!(shown(&doc, &preview) < 0.1, "the previewed stroke is drawn");
        assert!(
            doc.layer(id).expect("layer").style.is_none(),
            "the document is untouched"
        );
        // a stored style can be previewed away
        doc.layer_mut(id).expect("layer").style = Some(LayerStyle {
            stroke: Some(default_stroke()),
            ..Default::default()
        });
        assert!(shown(&doc, &Preview::default()) < 0.1);
        let cleared = Preview {
            style: Some(StylePreview {
                layer: id,
                style: None,
            }),
            ..Default::default()
        };
        assert!(shown(&doc, &cleared) > 0.9);
    }
}
