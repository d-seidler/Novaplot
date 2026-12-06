//! Picking curves by their rendered geometry, including curves covered by other plots.
use super::*;

type PlotIndex = (usize, usize);

/// The scene's frontmost part and all plots at a point in drawing order, front first.
fn candidates(scene: &BuiltScene, at: Point, tol: f64) -> (Option<&ObjectPath>, Vec<PlotIndex>) {
    let ids = novaplot_render::hits_at(&scene.scene, at, tol);
    let mut plots = Vec::new();
    for &id in &ids {
        if let Some(plot) = scene.path(id).and_then(plot_at)
            && !plots.contains(&plot)
        {
            plots.push(plot);
        }
    }
    (ids.first().and_then(|id| scene.path(*id)), plots)
}

/// Drawn plots within the default page-point picking tolerance for headless clients.
pub(crate) fn plots_at_page(graph: &Graph, project: &Project, x: f64, y: f64) -> Vec<PlotIndex> {
    let scene = build_scene(graph, project, &SceneOptions::for_pixels_per_pt(1.0));
    candidates(&scene, Point::new(x, y), HIT_TOLERANCE.into()).1
}

impl Built {
    pub(super) fn click_target(&self, at: Point, tol: f64) -> Option<ObjectPath> {
        self.pick_using(at, tol, || candidates(&self.scene, at, tol).0)
    }
}

/// A press belongs to its canvas. Crossing the movement threshold cancels it for good.
#[derive(Clone, Debug, Default, PartialEq)]
pub(crate) struct Picker {
    press: Option<(Pos2, f64)>,
    consumed: bool,
    /// Last graph position used for the context command.
    pub(super) location: Option<Point>,
    /// Open the menu on the next graph frame.
    pub(crate) requested: bool,
    entries: Vec<PlotIndex>,
    revision: u64,
    pub(crate) preview: Option<PlotIndex>,
}

impl Picker {
    /// Dismiss the picker before Escape reaches graph selection or tile restoration.
    pub(crate) fn dismiss(&mut self) -> bool {
        let open = !self.entries.is_empty();
        self.entries.clear();
        self.preview = None;
        open
    }

    /// Show the picker and return whether the graph gesture belongs to it.
    #[allow(clippy::too_many_arguments)]
    pub(super) fn show(
        &mut self,
        ui: &egui::Ui,
        resp: &egui::Response,
        built: &Built,
        graph: &Graph,
        project: &Project,
        revision: u64,
        selection: Option<&ObjectPath>,
        others: &[ObjectPath],
        allow_hold: bool,
        to_pt: &dyn Fn(Pos2) -> Point,
        to_screen: &dyn Fn(Point) -> Pos2,
        tol: f64,
        events: &mut Vec<ViewEvent>,
    ) -> bool {
        if self.revision != revision {
            self.dismiss();
            self.press = None;
            self.revision = revision;
        }
        let (now, pos, press, down) = ui.input(|i| {
            (
                i.time,
                i.pointer.interact_pos(),
                i.pointer.primary_pressed(),
                i.pointer.primary_down(),
            )
        });
        let mut select = |(l, p)| {
            let path = layer_path(l).child(format!("plot:{p}"));
            let already_selected = selection == Some(&path) || others.contains(&path);
            if !(ui.input(|i| i.modifiers.shift) && already_selected) {
                events.push(ViewEvent::Select(path));
            }
        };
        let was_open = !self.entries.is_empty();
        if press {
            self.consumed = false;
            self.press = pos
                .filter(|_| allow_hold && resp.is_pointer_button_down_on() && !was_open)
                .map(|p| (p, now));
        }
        let mut open_at = None;
        if let Some((origin, start)) = self.press {
            if !down || pos.is_none_or(|p| p.distance(origin) > 4.0) {
                self.press = None;
            } else if now - start >= 0.5 {
                open_at = Some(to_pt(origin));
                self.press = None;
            } else {
                ui.ctx()
                    .request_repaint_after_secs((0.5 - (now - start)) as f32);
            }
        }
        let command = std::mem::take(&mut self.requested);
        if command {
            open_at = self.location.or_else(|| {
                let (l, p) = plot_at(selection?)?;
                let id = built.index.get(&layer_path(l).child(format!("plot:{p}")))?;
                built
                    .lines_of(*id)
                    .iter()
                    .find_map(|line| line.get(line.len() / 2).copied())
            });
        }
        if let Some(at) = open_at {
            self.location = Some(at);
            self.entries = candidates(&built.scene, at, tol).1;
            self.consumed = !self.entries.is_empty();
            if !command && let [plot] = self.entries[..] {
                select(plot);
                self.entries.clear();
            }
        }
        self.preview = None;
        let mut open = !self.entries.is_empty();
        if open && let Some(at) = self.location {
            egui::Popup::from_response(resp)
                .id(resp.id.with("overlap_picker"))
                .at_position(to_screen(at))
                .close_behavior(if self.consumed {
                    egui::PopupCloseBehavior::IgnoreClicks
                } else {
                    egui::PopupCloseBehavior::CloseOnClickOutside
                })
                .open_bool(&mut open)
                .show(|ui| {
                    egui::ScrollArea::vertical()
                        .max_height(280.0)
                        .show(ui, |ui| {
                            for &(l, p) in &self.entries {
                                let layer = &graph.layers[l];
                                let plot = layer.drawn_plot(p);
                                let name = ObjectNames::new(graph, project)
                                    .label(&layer_path(l).child(format!("plot:{p}")));
                                let source = format!(
                                    "{} · {} / {}",
                                    crate::plot_setup::layer_label(graph, l),
                                    plot.source,
                                    plot.y_column
                                );
                                let label = format!("{name}\n{source}");
                                let button = match swatch(ui, &plot, resp.id.with((revision, l, p)))
                                {
                                    Some(image) => egui::Button::image_and_text(image, label),
                                    None => egui::Button::new(label),
                                };
                                let response = ui.add(button.frame(false));
                                if response.hovered() {
                                    self.preview = Some((l, p));
                                }
                                if response.clicked() {
                                    select((l, p));
                                    ui.close();
                                }
                            }
                        });
                });
            if !open {
                self.dismiss();
            }
        }
        let taken = was_open || open || self.consumed;
        if !down {
            self.consumed = false;
        }
        taken
    }
}

fn swatch(ui: &egui::Ui, plot: &novaplot_plot::Plot, id: Id) -> Option<(egui::TextureId, Vec2)> {
    let size = egui::vec2(34.0, 20.0);
    let scale = ui.ctx().pixels_per_point();
    let id = id.with(scale.to_bits());
    let cached = ui.data(|d| d.get_temp::<TextureHandle>(id));
    let texture = cached.or_else(|| {
        let sample = novaplot_plot::scene::legend_sample(plot, size.x.into(), size.y.into());
        let img = novaplot_render::render_rgba(&sample, 72.0 * f64::from(scale), None).ok()?;
        let image = ColorImage::from_rgba_unmultiplied(
            [img.width() as usize, img.height() as usize],
            img.data(),
        );
        let texture = ui
            .ctx()
            .load_texture("curve_sample", image, TextureOptions::LINEAR);
        ui.data_mut(|d| d.insert_temp(id, texture.clone()));
        Some(texture)
    });
    texture.map(|texture| (texture.id(), size))
}
