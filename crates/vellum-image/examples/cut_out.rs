//! cuts the subject out of a photo with a real model and writes what each view shows, for
//! looking at the result and timing it.
//!
//! `cargo run --release -p vellum-image --example cut_out -- <onnxruntime library>
//! <model.onnx> <photo> <output folder> [times bigger]`

#![allow(clippy::print_stdout)]

use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::time::Instant;

use vellum_ai::Runtime;
use vellum_ai::background::find_with;
use vellum_ai::provider::Device;
use vellum_image::commands::Edit;
use vellum_image::compose::{CutoutPreview, CutoutView, Preview, build};
use vellum_image::cutout::{
    self, CutoutBackground, CutoutSettings, CutoutShadow, Found, RemoveBackground, SetCutout,
};
use vellum_image::document::{ImageDocument, Layer, LayerId};
use vellum_image::raster::{Depth, Raster};

fn timed<T>(what: &str, work: impl FnOnce() -> T) -> T {
    let start = Instant::now();
    let out = work();
    println!("{what}: {:.0} ms", start.elapsed().as_secs_f64() * 1000.0);
    out
}

fn write(doc: &ImageDocument, preview: &Preview, path: &Path) -> Result<(), String> {
    let (g, n) = build(doc, preview);
    let r = vellum_image::flatten::node_to_raster(&g, n, doc.canvas(), Depth::U8, doc.working())?;
    let px: Vec<u8> = r
        .read(doc.canvas())
        .iter()
        .map(|v| (v * 255.0).round() as u8)
        .collect();
    image::RgbaImage::from_raw(doc.width, doc.height, px)
        .ok_or("the picture has the wrong size")?
        .save(path)
        .map_err(|e| e.to_string())
}

fn main() -> Result<(), String> {
    let args: Vec<String> = std::env::args().skip(1).collect();
    let [library, model, photo, out, rest @ ..] = args.as_slice() else {
        return Err("give an onnxruntime library, a model, a photo and an output folder".into());
    };
    let out = PathBuf::from(out);
    std::fs::create_dir_all(&out).map_err(|e| e.to_string())?;
    let times: u32 = rest.first().and_then(|v| v.parse().ok()).unwrap_or(1);
    let mut img = image::open(photo).map_err(|e| e.to_string())?.to_rgba8();
    if times > 1 {
        let (w, h) = (img.width() * times, img.height() * times);
        img = image::imageops::resize(&img, w, h, image::imageops::FilterType::CatmullRom);
    }
    let (w, h) = img.dimensions();
    println!("{w} by {h}");
    let mut doc = ImageDocument::empty("photo", w, h, Depth::U8);
    let id: LayerId = doc.new_id();
    doc.layers.push(Layer::pixels(
        id,
        "Photo",
        Raster::from_rgba8(w, h, img.as_raw(), Depth::U8),
    ));
    doc.active = Some(id);

    let runtime = Runtime::load(&[PathBuf::from(library)]);
    let pic = timed("reading the layer", || cutout::picture(&doc, id))?;
    let matte = timed("the model", || {
        find_with(
            &runtime,
            Path::new(model),
            Device::Cpu,
            &|w, h| cutout::draw_at(&pic, w, h),
            &|| false,
        )
    })
    .map_err(|e| e.to_string())?;
    let stamp = cutout::content_stamp(&doc.layers[0]);
    let mut remove = RemoveBackground {
        id: Some(id),
        found: Some(Found {
            matte: Arc::new(matte),
            stamp,
        }),
        ..Default::default()
    };
    timed("fitting the edge", || remove.run(&mut doc))?;
    let view = |view, color| Preview {
        cutout: Some(CutoutPreview {
            layer: id,
            view,
            color,
        }),
        ..Default::default()
    };
    write(
        &doc,
        &view(CutoutView::Overlay, [1.0; 3]),
        &out.join("overlay.png"),
    )?;
    let set = |doc: &mut ImageDocument, name: &str, settings: CutoutSettings| {
        timed(name, || SetCutout::new(id, settings, None).run(doc))
    };
    let base = CutoutSettings::default();
    for (name, settings) in [
        ("default", base.clone()),
        (
            "no_hair",
            CutoutSettings {
                hair: 0.0,
                ..base.clone()
            },
        ),
        (
            "all_hair",
            CutoutSettings {
                hair: 1.0,
                ..base.clone()
            },
        ),
        (
            "tinted_edge",
            CutoutSettings {
                decontaminate: 0.0,
                ..base.clone()
            },
        ),
        (
            "soft",
            CutoutSettings {
                edge: 0.5,
                ..base.clone()
            },
        ),
    ] {
        set(&mut doc, name, settings)?;
        let shown = view(CutoutView::Color, [0.95, 0.95, 0.9]);
        write(&doc, &shown, &out.join(format!("{name}.png")))?;
    }
    for (name, settings) in [
        (
            "blurred",
            CutoutSettings {
                background: CutoutBackground::Blur { amount: 0.5 },
                ..base.clone()
            },
        ),
        (
            "kept_shadow",
            CutoutSettings {
                shadow: CutoutShadow::Keep { strength: 1.0 },
                background: CutoutBackground::Color {
                    color: [0.6, 0.8, 0.95, 1.0],
                },
                ..base.clone()
            },
        ),
        (
            "drop_shadow",
            CutoutSettings {
                shadow: CutoutShadow::Drop {
                    opacity: 0.5,
                    angle: 120.0,
                    distance: h as f32 * 0.02,
                    size: h as f32 * 0.03,
                },
                background: CutoutBackground::Color {
                    color: [0.6, 0.8, 0.95, 1.0],
                },
                ..base
            },
        ),
    ] {
        set(&mut doc, name, settings)?;
        write(&doc, &Preview::default(), &out.join(format!("{name}.png")))?;
    }
    Ok(())
}
