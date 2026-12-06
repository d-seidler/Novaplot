use super::*;
use egui::epaint::{ClippedPrimitive, ImageDelta, Mesh, Primitive, Vertex};
use egui::{Color32, TextureId, TextureOptions, TexturesDelta, pos2};

fn texture(id: TextureId, image: ColorImage, options: TextureOptions) -> Textures {
    let mut textures = Textures::default();
    let mut delta = TexturesDelta::default();
    delta.push(id, ImageDelta::full(image, options));
    textures.update(&mut delta);
    textures
}

fn draw(textures: &Textures, mesh: Mesh, clip: Rect) -> ColorImage {
    let primitive = ClippedPrimitive {
        clip_rect: clip,
        primitive: Primitive::Mesh(mesh),
    };
    textures.paint(&[primitive], [4, 4], 1.0).unwrap()
}

fn quad(id: TextureId, tint: Color32) -> Mesh {
    let mut mesh = Mesh::with_texture(id);
    mesh.add_rect_with_uv(
        Rect::from_min_max(Pos2::ZERO, pos2(4.0, 4.0)),
        Rect::from_min_max(Pos2::ZERO, pos2(1.0, 1.0)),
        tint,
    );
    mesh
}

fn white() -> Textures {
    texture(
        TextureId::default(),
        ColorImage::filled([1, 1], Color32::WHITE),
        TextureOptions::LINEAR,
    )
}

#[test]
fn triangle_interpolates_vertex_colours_in_gamma_space() {
    let mut mesh = Mesh::default();
    mesh.vertices.extend([
        Vertex::untextured(Pos2::ZERO, Color32::RED),
        Vertex::untextured(pos2(4.0, 0.0), Color32::GREEN),
        Vertex::untextured(pos2(0.0, 4.0), Color32::BLUE),
    ]);
    mesh.indices.extend([2, 1, 0]);
    let image = draw(&white(), mesh, Rect::EVERYTHING);
    assert_eq!(image[(0, 0)], Color32::from_rgb(191, 32, 32));
    assert_eq!(image[(3, 3)], Color32::BLACK);
}

#[test]
fn textured_quad_uses_patch_tint_and_linear_filter() {
    let id = TextureId::User(3);
    let mut textures = texture(
        id,
        ColorImage::new([2, 1], vec![Color32::RED, Color32::BLACK]),
        TextureOptions::NEAREST,
    );
    let mut delta = TexturesDelta::default();
    delta.push(
        id,
        ImageDelta::partial(
            [1, 0],
            ColorImage::filled([1, 1], Color32::WHITE),
            TextureOptions::LINEAR,
        ),
    );
    textures.update(&mut delta);
    let image = draw(
        &textures,
        quad(id, Color32::from_rgb(128, 255, 255)),
        Rect::EVERYTHING,
    );
    for row in image.pixels.as_chunks::<4>().0 {
        assert_eq!(
            *row,
            [0, 64, 191, 255].map(|v| Color32::from_rgb(128, v, v))
        );
    }
}

#[test]
fn scissor_only_paints_pixels_inside_clip() {
    let clip = Rect::from_min_max(pos2(1.4, 1.0), pos2(3.0, 2.4));
    let image = draw(&white(), quad(TextureId::default(), Color32::RED), clip);
    for y in 0..4 {
        for x in 0..4 {
            assert_eq!(
                image[(x, y)],
                if y == 1 && (1..3).contains(&x) {
                    Color32::RED
                } else {
                    Color32::BLACK
                }
            );
        }
    }
}

#[test]
fn premultiplied_blending_covers_shared_edge_once() {
    let id = TextureId::default();
    let mut mesh = quad(id, Color32::BLUE);
    mesh.append(quad(id, Color32::from_rgba_premultiplied(128, 0, 0, 128)));
    let image = draw(&white(), mesh, Rect::EVERYTHING);
    assert!(
        image
            .pixels
            .iter()
            .all(|&p| p == Color32::from_rgb(128, 0, 127))
    );
}

#[test]
fn demo_png_contains_the_menu_and_plotted_page() {
    let mut app = NovaplotApp::demo_window(Context::default());
    app.autosave.enabled = false;
    let image = app.render_screenshot(1.0, Theme::Light).unwrap();
    let png = encode_png(&image).unwrap();
    let mut reader = png::Decoder::new(std::io::Cursor::new(png))
        .read_info()
        .unwrap();
    let mut bytes = vec![0; reader.output_buffer_size().unwrap()];
    let info = reader.next_frame(&mut bytes).unwrap();
    assert_eq!(
        [info.width, info.height],
        DEFAULT_WINDOW_SIZE.map(|n| n as u32)
    );
    assert_eq!(info.color_type, png::ColorType::Rgba);
    let at = |x: usize, y: usize| {
        let i = (y * info.width as usize + x) * 4;
        &bytes[i..i + 4]
    };
    assert_eq!(
        at(900, 5),
        crate::theme::Tokens::of(false, Default::default())
            .panel
            .to_array()
    );
    let page = (580..940).flat_map(|x| (330..590).map(move |y| at(x, y)));
    assert!(page.clone().filter(|&p| p == [255; 4]).count() > 10_000);
    assert!(
        page.filter(|p| p[2] > 100 && p[2].saturating_sub(p[0]) > 80)
            .count()
            > 100
    );
}
