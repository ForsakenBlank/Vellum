//! picks objects in a photo with the real model, times what hovering and clicking cost,
//! and writes what each click selects.
//!
//! `cargo run --release -p vellum-image --example pick_objects -- <onnxruntime library>
//! <model folder> <photo> <output folder> <times bigger> [x,y in shares of the photo ...]`

#![allow(clippy::print_stdout)]

use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::time::Instant;

use vellum_ai::Runtime;
use vellum_ai::objects::{Click, Embedding};
use vellum_ai::provider::Device;
use vellum_image::cutout;
use vellum_image::document::{ImageDocument, Layer};
use vellum_image::objects::{self, FoundObject};
use vellum_image::raster::{Depth, Raster};

/// how many points a hover is timed over
const HOVERS: usize = 60;

fn ms(start: Instant) -> f64 {
    start.elapsed().as_secs_f64() * 1000.0
}

fn report(what: &str, mut times: Vec<f64>) {
    times.sort_by(f64::total_cmp);
    let at = |share: f64| times[((times.len() - 1) as f64 * share).round() as usize];
    println!(
        "{what}: median {:.0} ms, p95 {:.0} ms, worst {:.0} ms",
        at(0.5),
        at(0.95),
        at(1.0)
    );
}

fn main() -> Result<(), String> {
    let args: Vec<String> = std::env::args().skip(1).collect();
    let [library, model, photo, out, times, clicks @ ..] = args.as_slice() else {
        return Err(
            "give an onnxruntime library, a model folder, a photo, an output folder and a size"
                .into(),
        );
    };
    let out = PathBuf::from(out);
    std::fs::create_dir_all(&out).map_err(|e| e.to_string())?;
    let mut img = image::open(photo).map_err(|e| e.to_string())?.to_rgba8();
    let times: u32 = times.parse().map_err(|_| "the size is not a number")?;
    if times > 1 {
        let (w, h) = (img.width() * times, img.height() * times);
        img = image::imageops::resize(&img, w, h, image::imageops::FilterType::CatmullRom);
    }
    let (w, h) = img.dimensions();
    println!("{w} by {h}");
    let mut doc = ImageDocument::empty("photo", w, h, Depth::U8);
    let id = doc.new_id();
    doc.layers.push(Layer::pixels(
        id,
        "Photo",
        Raster::from_rgba8(w, h, img.as_raw(), Depth::U8),
    ));
    let layer = &doc.layers[0];
    let (stamp, rect) = (cutout::content_stamp(layer), layer.bounds());

    let runtime = Runtime::load(&[PathBuf::from(library)]);
    let open = |name: &str| {
        runtime
            .session(&Path::new(model).join(name), Device::Cpu)
            .map_err(|e| e.to_string())
    };
    let start = Instant::now();
    let seen = {
        let pic = cutout::pixels_in(&doc, layer, rect)?;
        let mut encoder = open("vision_encoder.onnx")?;
        println!(
            "reading the layer and opening the encoder: {:.0} ms",
            ms(start)
        );
        let start = Instant::now();
        let draw = |w: u32, h: u32| cutout::draw_at(&pic, w, h);
        let seen = Embedding::make(&mut encoder, Device::Cpu, &draw, &|| false)
            .map_err(|e| e.to_string())?;
        println!("encoder: {:.0} ms", ms(start));
        seen
    };
    let start = Instant::now();
    let mut decoder = open("prompt_encoder_mask_decoder.onnx")?;
    println!("opening the decoder: {:.0} ms", ms(start));
    let mut pick = |at: [f32; 2]| {
        seen.pick(&mut decoder, &[Click::keep(at)])
            .map_err(|e| e.to_string())
    };
    let start = Instant::now();
    pick([0.5, 0.5])?;
    println!("first pick: {:.0} ms", ms(start));

    let (mut model_ms, mut hover_ms, mut points) = (Vec::new(), Vec::new(), 0);
    for i in 0..HOVERS {
        // spread evenly without lining up
        let at = [
            (i as f32 * 0.618_034).fract(),
            (i as f32 + 0.5) / HOVERS as f32,
        ];
        let start = Instant::now();
        let mask = pick(at)?;
        model_ms.push(ms(start));
        if let Some(mask) = mask {
            let loops = objects::outline(&mask, rect);
            points = points.max(loops.iter().map(Vec::len).sum::<usize>());
        }
        hover_ms.push(ms(start));
    }
    report("hover, the decoder alone", model_ms);
    report("hover, with the outline", hover_ms);
    println!("the longest outline had {points} points");

    let mut click_ms = Vec::new();
    for (n, click) in clicks.iter().enumerate() {
        let (x, y) = click.split_once(',').ok_or("a click is x,y")?;
        let at = [x, y].map(|v| v.parse::<f32>().unwrap_or(0.5));
        let start = Instant::now();
        let Some(mask) = pick(at)? else {
            println!("nothing at {click}");
            continue;
        };
        let score = mask.score;
        let found = FoundObject {
            mask: Arc::new(mask),
            stamp,
            rect,
        };
        let cover = objects::cover(&doc, layer, &found)?;
        click_ms.push(ms(start));
        println!(
            "{click}: score {score:.2}, {} by {}",
            cover.rect.w, cover.rect.h
        );
        let mut shown = img.clone();
        for (x, y, p) in shown.enumerate_pixels_mut() {
            let v = cover.get(x as i32, y as i32);
            for (c, back) in [40.0, 110.0, 220.0].into_iter().enumerate() {
                p.0[c] = (f32::from(p.0[c]) * v + back * (1.0 - v)) as u8;
            }
        }
        shown
            .save(out.join(format!("{n}.png")))
            .map_err(|e| e.to_string())?;
    }
    if !click_ms.is_empty() {
        report("click, up to the fitted mask", click_ms);
    }
    Ok(())
}
