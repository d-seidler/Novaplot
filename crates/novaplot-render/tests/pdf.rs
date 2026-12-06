//! PDF backend tests: output parses, has one page of the scene size and is deterministic.
#![cfg(feature = "pdf")]

use novaplot_render::kurbo::{Affine, BezPath, Cap, Join, Rect, Shape, Stroke};
use novaplot_render::peniko::{Color, Fill};
use novaplot_render::{
    FillPath, Group, Image, RgbaImage, Scene, StrokePath, demo_scene, render_pdf,
};

/// Loads `pdf`, checks it has exactly one page and returns that page's MediaBox.
fn media_box(pdf: &[u8]) -> [f32; 4] {
    let doc = lopdf::Document::load_mem(pdf).expect("PDF parses");
    let pages = doc.get_pages();
    assert_eq!(pages.len(), 1, "page count");
    let page = doc.get_dictionary(pages[&1]).unwrap();
    let mb = page.get(b"MediaBox").unwrap().as_array().unwrap();
    let v: Vec<f32> = mb.iter().map(|o| o.as_float().unwrap()).collect();
    v.try_into().unwrap()
}

#[test]
fn demo_has_one_page_with_scene_size() {
    let pdf = render_pdf(&demo_scene()).unwrap();
    assert!(pdf.starts_with(b"%PDF-"));
    assert_eq!(media_box(&pdf), [0.0, 0.0, 432.0, 288.0]);
    let doc = lopdf::Document::load_mem(&pdf).unwrap();
    let info = doc
        .trailer
        .get(b"Info")
        .and_then(|o| o.as_reference())
        .unwrap();
    let info = doc.get_dictionary(info).unwrap();
    assert_eq!(
        info.get(b"Producer").unwrap().as_str().unwrap(),
        b"Novaplot"
    );
    assert!(info.get(b"CreationDate").is_err(), "no creation date");
}

#[test]
fn output_is_deterministic() {
    let scene = demo_scene();
    assert_eq!(render_pdf(&scene).unwrap(), render_pdf(&scene).unwrap());
}

#[test]
fn empty_scene_works() {
    let pdf = render_pdf(&Scene::new(100.0, 50.5)).unwrap();
    assert_eq!(media_box(&pdf), [0.0, 0.0, 100.0, 50.5]);
}

#[test]
fn invalid_page_size_is_rejected() {
    assert!(render_pdf(&Scene::new(0.0, 10.0)).is_err());
    assert!(render_pdf(&Scene::new(f64::NAN, 10.0)).is_err());
}

#[test]
fn image_and_all_primitive_kinds_work() {
    let mut px = Vec::new();
    for i in 0..4u8 {
        px.extend_from_slice(&[i * 60, 255 - i * 60, 128, 64 + i * 60]);
    }
    let img = RgbaImage::new(2, 2, px).unwrap();
    let mut scene = Scene::new(200.0, 100.0);
    scene.background = Some(Color::WHITE);
    let mut g = Group::new()
        .with_transform(Affine::translate((10.0, 10.0)) * Affine::rotate(0.1))
        .with_clip(Rect::new(0.0, 0.0, 80.0, 60.0).to_path(0.1));
    g.push(Image::new(img, Rect::new(0.0, 0.0, 80.0, 60.0)));
    g.push(
        FillPath::new(
            Rect::new(20.0, 20.0, 50.0, 50.0).to_path(0.1),
            Color::from_rgba8(255, 0, 0, 128),
        )
        .with_fill_rule(Fill::EvenOdd),
    );
    scene.push(g);
    let style = Stroke::new(2.0)
        .with_dashes(1.0, [4.0, 2.0])
        .with_caps(Cap::Round)
        .with_join(Join::Bevel)
        .with_miter_limit(3.0);
    scene.push(StrokePath::new(
        Rect::new(100.0, 10.0, 190.0, 90.0).to_path(0.1),
        style,
        Color::from_rgb8(0, 0, 255),
    ));
    // Degenerate inputs are skipped rather than failing.
    scene.push(Image::new(
        RgbaImage::new(1, 1, vec![0; 4]).unwrap(),
        Rect::new(5.0, 5.0, 5.0, 9.0),
    ));
    scene.push(Group::new().with_clip(BezPath::new()));

    let pdf = render_pdf(&scene).unwrap();
    assert_eq!(media_box(&pdf), [0.0, 0.0, 200.0, 100.0]);
    let doc = lopdf::Document::load_mem(&pdf).unwrap();
    let has_smask_image = doc.objects.values().any(|o| {
        o.as_stream().is_ok_and(|s| {
            s.dict.get(b"Subtype").and_then(|t| t.as_name()).ok() == Some(b"Image")
                && s.dict.has(b"SMask")
        })
    });
    assert!(has_smask_image, "RGBA image with soft mask");
}
