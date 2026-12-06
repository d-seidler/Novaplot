//! CPU painting of egui's clipped, textured triangles in premultiplied sRGBA.

use egui::epaint::{ClippedPrimitive, Primitive, Vertex};
use egui::{
    Color32, ColorImage, ImageData, Pos2, Rect, TextureFilter, TextureId, TextureOptions,
    TextureWrapMode, TexturesDelta,
};
use std::collections::HashMap;
use std::sync::Arc;

struct Texture {
    image: Arc<ColorImage>,
    options: TextureOptions,
}

impl Texture {
    fn texel(&self, x: i32, y: i32) -> Color32 {
        let address = |i: i32, size: usize| {
            let n = size as i32;
            (match self.options.wrap_mode {
                TextureWrapMode::ClampToEdge => i.clamp(0, n - 1),
                TextureWrapMode::Repeat => i.rem_euclid(n),
                TextureWrapMode::MirroredRepeat => {
                    let t = i.rem_euclid(2 * n);
                    t.min(2 * n - 1 - t)
                }
            }) as usize
        };
        self.image[(
            address(x, self.image.size[0]),
            address(y, self.image.size[1]),
        )]
    }

    fn sample(&self, uv: Pos2, filter: TextureFilter) -> Color32 {
        let x = uv.x * self.image.size[0] as f32;
        let y = uv.y * self.image.size[1] as f32;
        if filter == TextureFilter::Nearest {
            return self.texel(x.floor() as i32, y.floor() as i32);
        }
        // UVs address texel edges; linear filtering interpolates between texel centres.
        let (x, y) = (x - 0.5, y - 0.5);
        let (i, j) = (x.floor() as i32, y.floor() as i32);
        let row = |j| {
            self.texel(i, j)
                .lerp_to_gamma(self.texel(i + 1, j), x - i as f32)
        };
        row(j).lerp_to_gamma(row(j + 1), y - j as f32)
    }
}

#[derive(Default)]
pub(super) struct Textures(HashMap<TextureId, Texture>);

impl Textures {
    pub(super) fn update(&mut self, delta: &mut TexturesDelta) {
        for (id, patches) in delta.set.drain() {
            for patch in patches {
                let ImageData::Color(image) = patch.image;
                if let Some([x, y]) = patch.pos {
                    let texture = self.0.get_mut(&id).expect("patch of allocated texture");
                    texture.options = patch.options;
                    let target = Arc::make_mut(&mut texture.image);
                    for (j, row) in image.pixels.chunks_exact(image.width()).enumerate() {
                        let start = (y + j) * target.width() + x;
                        target.pixels[start..start + row.len()].copy_from_slice(row);
                    }
                } else {
                    self.0.insert(
                        id,
                        Texture {
                            image,
                            options: patch.options,
                        },
                    );
                }
            }
        }
    }

    pub(super) fn free(&mut self, delta: &mut TexturesDelta) {
        for id in delta.free.drain() {
            self.0.remove(&id);
        }
    }

    pub(super) fn paint(
        &self,
        primitives: &[ClippedPrimitive],
        size: [usize; 2],
        scale: f32,
    ) -> Result<ColorImage, String> {
        let mut target = ColorImage::filled(size, Color32::BLACK);
        for primitive in primitives {
            let Primitive::Mesh(mesh) = &primitive.primitive else {
                return Err("Cannot rasterise an egui paint callback".into());
            };
            let texture = self
                .0
                .get(&mesh.texture_id)
                .ok_or_else(|| format!("Missing screenshot texture {:?}", mesh.texture_id))?;
            // egui_glow rounds scissor edges to the nearest physical pixel.
            let scissor = |p: Pos2| egui::pos2((p.x * scale).round(), (p.y * scale).round());
            let clip = Rect::from_min_max(
                scissor(primitive.clip_rect.min),
                scissor(primitive.clip_rect.max),
            )
            .intersect(Rect::from_min_size(
                Pos2::ZERO,
                egui::vec2(size[0] as f32, size[1] as f32),
            ));
            for &[a, b, c] in mesh.indices.as_chunks::<3>().0 {
                let verts = [a, b, c].map(|i| mesh.vertices[i as usize]);
                triangle(&mut target, clip, scale, texture, verts);
            }
        }
        Ok(target)
    }
}

/// Signed distance times edge length. Opposite directions give opposite signs,
/// including on shared edges. A pixel on an edge belongs to just one triangle.
struct Edge {
    dx: f64,
    dy: f64,
    offset: f64,
    inclusive: bool,
}

impl Edge {
    fn new(a: Pos2, b: Pos2) -> Self {
        let (ax, ay) = (f64::from(a.x), f64::from(a.y));
        let (bx, by) = (f64::from(b.x), f64::from(b.y));
        Self {
            dx: ay - by,
            dy: bx - ax,
            offset: ax * by - ay * bx,
            inclusive: b.y < a.y || (b.y == a.y && b.x > a.x),
        }
    }

    fn at(&self, x: f64, y: f64) -> f64 {
        self.dx * x + self.dy * y + self.offset
    }
}

fn triangle(
    target: &mut ColorImage,
    clip: Rect,
    scale: f32,
    texture: &Texture,
    mut v: [Vertex; 3],
) {
    for vertex in &mut v {
        vertex.pos = (vertex.pos.to_vec2() * scale).to_pos2();
    }
    let area = Edge::new(v[0].pos, v[1].pos).at(v[2].pos.x.into(), v[2].pos.y.into());
    if area == 0.0 {
        return;
    }
    if area < 0.0 {
        v.swap(1, 2);
    }
    let inv_area = 1.0 / area.abs();
    let [a, b, c] = v;
    let edges = [
        Edge::new(b.pos, c.pos),
        Edge::new(c.pos, a.pos),
        Edge::new(a.pos, b.pos),
    ];
    let bounds = Rect::from_min_max(a.pos.min(b.pos).min(c.pos), a.pos.max(b.pos).max(c.pos))
        .intersect(clip);
    let same_color = a.color == b.color && a.color == c.color;
    let filter = if texture.options.minification == texture.options.magnification {
        texture.options.magnification
    } else {
        let texels = egui::vec2(texture.image.width() as f32, texture.image.height() as f32);
        let gradient = |bary_b: f64, bary_c: f64| {
            (((b.uv - a.uv) * bary_b as f32 + (c.uv - a.uv) * bary_c as f32)
                * inv_area as f32
                * texels)
                .length_sq()
        };
        if gradient(edges[1].dx, edges[2].dx).max(gradient(edges[1].dy, edges[2].dy)) > 1.0 {
            texture.options.minification
        } else {
            texture.options.magnification
        }
    };
    let flat_texel = (a.uv == b.uv && a.uv == c.uv).then(|| texture.sample(a.uv, filter));
    let flat_color = flat_texel.filter(|_| same_color).map(|t| t * a.color);
    for y in bounds.min.y.floor() as usize..bounds.max.y.ceil() as usize {
        for x in bounds.min.x.floor() as usize..bounds.max.x.ceil() as usize {
            let weights = edges
                .each_ref()
                .map(|edge| edge.at(x as f64 + 0.5, y as f64 + 0.5));
            if (0..3).any(|i| weights[i] < 0.0 || (weights[i] == 0.0 && !edges[i].inclusive)) {
                continue;
            }
            let src = flat_color.unwrap_or_else(|| {
                let [wa, wb, wc] = weights.map(|w| (w * inv_area) as f32);
                let texel = flat_texel.unwrap_or_else(|| {
                    texture.sample(a.uv + (b.uv - a.uv) * wb + (c.uv - a.uv) * wc, filter)
                });
                let tint = if same_color {
                    a.color
                } else {
                    let channel = |i: usize| {
                        (wa * f32::from(a.color[i])
                            + wb * f32::from(b.color[i])
                            + wc * f32::from(c.color[i]))
                        .round() as u8
                    };
                    Color32::from_rgba_premultiplied(channel(0), channel(1), channel(2), channel(3))
                };
                texel * tint
            });
            let dest = &mut target[(x, y)];
            *dest = if src.a() == 255 { src } else { dest.blend(src) };
        }
    }
}
