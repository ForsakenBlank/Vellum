use vellum_core::command::Command;
use vellum_gpu::IRect;

use super::*;
use crate::ai_select::seen_in;
use crate::commands::Cmd;
use crate::document::Layer;

/// stripes all over, with the left half near and the right half far
fn doc() -> ImageDocument {
    let mut d = ImageDocument::empty("test", 64, 64, Depth::U8);
    let mut r = Raster::rgba(Depth::U8);
    let pixels: Vec<f32> = (0..64 * 64)
        .flat_map(|i| {
            let v = f32::from(u8::from(i % 64 / 2 % 2 == 0));
            [v, v, v, 1.0]
        })
        .collect();
    r.write(IRect::of_size(64, 64), &pixels);
    let id = d.new_id();
    d.layers.push(Layer::pixels(id, "photo", r));
    d.active = Some(id);
    d
}

fn found(d: &ImageDocument) -> DepthFound {
    let id = d.active.unwrap();
    let mut depth = Raster::gray(Depth::U8, 0.0);
    let values: Vec<f32> = (0..64 * 64)
        .map(|i| if i % 64 < 32 { 1.0 } else { 0.2 })
        .collect();
    depth.write(IRect::of_size(64, 64), &values);
    DepthFound {
        raster: depth,
        stamp: source_stamp(d, id),
    }
}

fn add(d: &ImageDocument) -> AddDepthBlur {
    let mut params = BTreeMap::new();
    params.insert("radius".into(), ParamValue::Float(8.0));
    params.insert("focus".into(), ParamValue::Float(100.0));
    AddDepthBlur {
        id: None,
        params,
        depth: Some(found(d)),
    }
}

/// how much a row of stripes still swings between black and white around `x`
fn swing(d: &ImageDocument, x: i32) -> f32 {
    let row = seen_in(d, IRect::new(x - 2, 32, 4, 1)).unwrap();
    let values: Vec<f32> = (x - 2..x + 2).map(|x| row.get(x, 32)[0]).collect();
    let high = values.iter().copied().fold(0.0, f32::max);
    let low = values.iter().copied().fold(1.0, f32::min);
    high - low
}

#[test]
fn a_blur_keeps_the_near_half_sharp_and_undoes_in_one_step() {
    let mut d = doc();
    let mut cmd = Cmd::new(add(&d));
    cmd.apply(&mut d).unwrap();
    let object = d.layers[0].smart().unwrap();
    assert_eq!(object.filters.len(), 1);
    assert_eq!(object.filters[0].kind, KIND);
    assert!(object.depth.is_some());
    assert!(swing(&d, 12) > 0.9, "near: {}", swing(&d, 12));
    assert!(swing(&d, 52) < 0.3, "far: {}", swing(&d, 52));
    cmd.revert(&mut d).unwrap();
    assert!(d.layers[0].smart().is_none());
    assert!(swing(&d, 52) > 0.9);
}

#[test]
fn clicking_moves_the_focus_to_what_is_there() {
    let mut d = doc();
    add(&d).run(&mut d).unwrap();
    let mut focus = FocusDepthBlur {
        id: None,
        filter: 1,
        x: 50.0,
        y: 30.0,
    };
    focus.run(&mut d).unwrap();
    let object = d.layers[0].smart().unwrap();
    let ParamValue::Float(at) = object.filters[0].params["focus"] else {
        panic!("a number")
    };
    assert!((at - 20.0).abs() < 1.0, "{at}");
    // now the far half is the sharp one
    assert!(swing(&d, 52) > 0.9 && swing(&d, 12) < 0.3);
    focus.x = 400.0;
    assert!(focus.run(&mut d).unwrap_err().contains("picture"));
}

#[test]
fn the_depth_follows_the_object_when_it_is_moved() {
    let mut d = doc();
    add(&d).run(&mut d).unwrap();
    let object = d.layers[0].smart_mut().unwrap();
    object.then([2.0, 0.0, 0.0, 2.0, 10.0, 0.0]);
    // x = 2u + 10, so 80 is u = 35, in the far half
    assert!((depth_at(object, 80.0, 40.0).unwrap() - 0.2).abs() < 0.01);
    assert!((depth_at(object, 40.0, 40.0).unwrap() - 1.0).abs() < 0.01);
    assert!(depth_at(object, 5.0, 40.0).is_none());
}

#[test]
fn changed_pixels_and_a_missing_model_are_refused() {
    let mut d = doc();
    let mut edit = add(&d);
    d.layers[0]
        .raster_mut()
        .unwrap()
        .write(IRect::of_size(1, 1), &[1.0, 0.0, 0.0, 1.0]);
    assert!(edit.run(&mut d).unwrap_err().contains("changed"));
    edit.depth = None;
    let mut d = doc();
    assert!(edit.run(&mut d).unwrap_err().contains("menu"));
}

#[test]
fn the_depth_is_saved_with_the_file() {
    let mut d = doc();
    add(&d).run(&mut d).unwrap();
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("portrait.vellum");
    crate::format::save(&d, &path, None).unwrap();
    let back = crate::format::open(&path).unwrap();
    let object = back.layers[0].smart().unwrap();
    assert_eq!(object.filters[0].kind, KIND);
    assert!(object.depth.is_some());
    assert!((depth_at(object, 50.0, 30.0).unwrap() - 0.2).abs() < 0.01);
}
