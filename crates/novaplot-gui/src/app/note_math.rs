//! Equations in notes use the same outlined glyphs as graph text.

use egui::{Color32, Id, Response, Ui};
use novaplot_render::{FillPath, Scene};

pub(super) fn equation(ui: &mut Ui, body: &str, source: &str, size: f32, ink: Color32) -> Response {
    let style = novaplot_text::TextStyle {
        size: f64::from(size),
        ..Default::default()
    };
    let slot = ui.next_auto_id().with("note equation");
    let key = Id::new((body, size.to_bits()));
    type Parsed = Result<std::sync::Arc<novaplot_text::TextLayout>, String>;
    let parsed = ui
        .ctx()
        .data(|d| d.get_temp::<(Id, Parsed)>(slot))
        .filter(|(k, _)| *k == key)
        .map(|(_, result)| result)
        .unwrap_or_else(|| {
            let result = novaplot_text::try_layout(&format!("${body}$"), &style)
                .map(std::sync::Arc::new)
                .map_err(|e| e.to_string());
            ui.ctx()
                .data_mut(|d| d.insert_temp(slot, (key, result.clone())));
            result
        });
    let error = |ui: &mut Ui, message: String| {
        let tokens = crate::theme::tokens(ui.ctx());
        ui.colored_label(tokens.error, source)
            .on_hover_text(message)
    };
    let layout = match parsed {
        Ok(l) => l,
        Err(e) => return error(ui, e),
    };
    let dims = egui::vec2(
        layout.metrics.width.ceil().max(1.0) as f32,
        layout.metrics.height.ceil().max(1.0) as f32,
    );
    let (rect, response) = ui.allocate_exact_size(dims, egui::Sense::click());
    if ui.is_rect_visible(rect) {
        let density = ui
            .ctx()
            .pixels_per_point()
            .clamp(1.0, 4.0)
            .min(4096.0 / dims.x.max(dims.y));
        let key = key.with(density.to_bits());
        let texture = ui
            .ctx()
            .data(|d| d.get_temp::<(Id, egui::TextureHandle)>(slot))
            .filter(|(k, _)| *k == key)
            .map(|(_, texture)| texture)
            .or_else(|| {
                let mut scene = Scene::new(dims.x.into(), dims.y.into());
                let white = novaplot_render::peniko::Color::from_rgb8(255, 255, 255);
                for run in &layout.runs {
                    scene.push(FillPath::new(run.path.clone(), white));
                }
                let image =
                    novaplot_render::render_rgba(&scene, 72.0 * f64::from(density), None).ok()?;
                let tex = ui.ctx().load_texture(
                    "note equation",
                    egui::ColorImage::from_rgba_unmultiplied(
                        [image.width() as usize, image.height() as usize],
                        image.data(),
                    ),
                    Default::default(),
                );
                ui.ctx()
                    .data_mut(|d| d.insert_temp(slot, (key, tex.clone())));
                Some(tex)
            });
        if let Some(texture) = texture {
            ui.painter().image(
                texture.id(),
                rect,
                egui::Rect::from_min_max(egui::Pos2::ZERO, egui::pos2(1.0, 1.0)),
                ink,
            );
        }
    }
    response
}
