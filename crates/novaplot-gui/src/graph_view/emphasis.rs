//! Selection and emphasis share one cached raster. Move original plot primitives within their
//! layer before compositing, so translucent fills, symbol edges and dashes keep their style.

use super::*;
use kurbo::Shape as _;
use novaplot_render::{FillPath, Group, Primitive};

pub(super) const VEIL_OPACITY: f32 = 0.7;

/// The plots (layer, plot) among `paths`: every selected path inside a plot counts for it.
pub(super) fn selected_plots<'a>(
    paths: impl IntoIterator<Item = &'a ObjectPath>,
) -> Vec<(usize, usize)> {
    let mut out: Vec<(usize, usize)> = paths
        .into_iter()
        .filter(|p| !p.0.iter().any(|s| s == "color_bar"))
        .filter_map(plot_at)
        .collect();
    out.sort_unstable();
    out.dedup();
    out
}

/// Which plot primitives move to the front of their layer.
#[derive(Clone, PartialEq)]
pub(super) struct Foreground {
    pub plots: Vec<(usize, usize)>,
    pub rows: Vec<(usize, usize, Vec<usize>)>,
    pub preview: Option<(usize, usize)>,
    pub veil: Option<Color32>,
    pub related: Vec<(usize, usize)>,
    pub related_stroke: Stroke,
}

impl Foreground {
    fn rank(&self, path: Option<&ObjectPath>) -> usize {
        let Some((path, plot)) = path.and_then(|p| Some((p, plot_at(p)?))) else {
            return 0;
        };
        if path.0.iter().any(|s| s == "color_bar") {
            return 0;
        }
        if self.preview == Some(plot) {
            2
        } else if self.plots.contains(&plot) || path.0.last().is_some_and(|s| s == "front_rows") {
            1
        } else {
            0
        }
    }

    fn dims(&self, li: usize) -> bool {
        self.plots.iter().any(|p| p.0 == li) || self.rows.iter().any(|p| p.0 == li)
    }
}

/// Partition a group without losing its transforms, clipping or inherited part IDs.
fn partition(
    item: Primitive,
    inherited: Option<ObjectId>,
    built: &BuiltScene,
    fg: &Foreground,
    parts: &mut [Vec<Primitive>; 3],
) -> bool {
    let id = item.id().or(inherited);
    let path = id.and_then(|id| built.path(id));
    if let Primitive::Group(mut group) = item {
        let mut children = Default::default();
        let mut has_plot = false;
        for child in std::mem::take(&mut group.children) {
            has_plot |= partition(child, id, built, fg, &mut children);
        }
        for (out, children) in parts.iter_mut().zip(children) {
            if !children.is_empty() {
                out.push(
                    Group {
                        children,
                        ..group.clone()
                    }
                    .into(),
                );
            }
        }
        has_plot
    } else {
        let rank = fg.rank(path);
        let hint = path
            .filter(|p| rank == 0 && is_plot(p))
            .and_then(plot_at)
            .filter(|p| fg.related.contains(p))
            .and(match &item {
                Primitive::FillPath(f) => Some(&f.path),
                Primitive::StrokePath(s) => Some(&s.path),
                _ => None,
            })
            .map(|path| {
                let [r, g, b, a] = fg.related_stroke.color.to_srgba_unmultiplied();
                novaplot_render::StrokePath::new(
                    path.clone(),
                    kurbo::Stroke::new(f64::from(fg.related_stroke.width)),
                    novaplot_render::peniko::Color::from_rgba8(r, g, b, a),
                )
            });
        parts[rank].push(item);
        if let Some(hint) = hint {
            parts[rank].push(hint.into());
        }
        path.is_some_and(|p| !p.0.iter().any(|s| s == "color_bar") && plot_at(p).is_some())
    }
}

/// Assemble the page in its original drawing order, raising plots only within their layer.
/// A temporary picker preview can also expose a curve under an overlay layer.
pub(super) fn foreground_scene(built: &BuiltScene, fg: &Foreground) -> Scene {
    let mut scene = built.scene.clone();
    let mut source = std::mem::take(&mut scene.items).into_iter();
    let mut cursor = 0;
    let mut preview = Vec::new();
    let mut preview_at = 0;
    for (li, range) in built.layer_items.iter().enumerate() {
        scene
            .items
            .extend(source.by_ref().take(range.start - cursor));
        let mut parts = Default::default();
        let mut front_at = 0;
        for item in source.by_ref().take(range.len()) {
            if partition(item, None, built, fg, &mut parts) {
                front_at = parts[0].len();
            }
        }
        let [mut back, front, top] = parts;
        let after = back.split_off(front_at);
        scene.items.append(&mut back);
        if let Some(color) = fg.veil.filter(|_| fg.dims(li)) {
            let [r, g, b, a] = color.to_srgba_unmultiplied();
            scene.push(FillPath::new(
                built.layers[li].rect.to_path(0.1),
                novaplot_render::peniko::Color::from_rgba8(r, g, b, a),
            ));
        }
        // Reunite the pieces of the clipped data group before rasterising. Compositing
        // them as separate clip layers would round the antialiased edge pixels twice.
        let mut front = front.into_iter().peekable();
        if let Some(Primitive::Group(back)) = scene.items.last_mut()
            && let Some(Primitive::Group(next)) = front.peek_mut()
            && back.transform == next.transform
            && back.id == next.id
            && back.clip == next.clip
        {
            back.children.append(&mut next.children);
            front.next();
        }
        scene.items.extend(front);
        preview.extend(top);
        preview_at = scene.items.len();
        scene.items.extend(after);
        cursor = range.end;
    }
    scene.items.splice(preview_at..preview_at, preview);
    scene.items.extend(source);
    scene
}

#[cfg(test)]
pub(super) fn plots_scene(built: &Built, plots: &[(usize, usize)]) -> Scene {
    let mut scene = built.scene.scene.clone();
    let fg = Foreground {
        plots: plots.to_vec(),
        rows: Vec::new(),
        preview: None,
        veil: None,
        related: Vec::new(),
        related_stroke: Stroke::NONE,
    };
    let mut parts = Default::default();
    for item in std::mem::take(&mut scene.items) {
        partition(item, None, &built.scene, &fg, &mut parts);
    }
    scene.items = std::mem::take(&mut parts[1]);
    scene
}

#[derive(Clone)]
struct Cache {
    built: std::sync::Weak<Built>,
    region: kurbo::Rect,
    scale: f64,
    foreground: Foreground,
    texture: TextureHandle,
}

/// Rasterise once per selection, scene and region, shared by ordinary selection and emphasis.
pub(super) fn redraw_plots(
    ui: &egui::Ui,
    id: Id,
    raster: &Raster,
    graph: &Graph,
    project: &Project,
    foreground: Foreground,
) -> Option<TextureHandle> {
    let built = &raster.built;
    if let Some(cache) = ui.data(|d| d.get_temp::<Cache>(id))
        && cache.built.as_ptr() == Arc::as_ptr(built)
        && cache.region == raster.region
        && cache.scale == raster.px_per_pt
        && cache.foreground == foreground
    {
        return Some(cache.texture);
    }
    let split;
    let source = if foreground.rows.is_empty() {
        &built.scene
    } else {
        split = build_scene(
            graph,
            project,
            &SceneOptions {
                front_rows: foreground
                    .rows
                    .iter()
                    .map(|(l, p, rows)| {
                        let source = &graph.layers[*l].plots[*p].source;
                        let indices = match project.source_rows(source) {
                            Some((_, Some(source_rows))) => source_rows
                                .iter()
                                .enumerate()
                                .filter_map(|(i, row)| rows.binary_search(row).is_ok().then_some(i))
                                .collect(),
                            _ => rows.clone(),
                        };
                        (*l, *p, indices)
                    })
                    .collect(),
                ..built.options.clone()
            },
        );
        &split
    };
    let scene = foreground_scene(source, &foreground);
    let image = rasterize(&scene, raster.region, raster.px_per_pt)?;
    let texture = ui.ctx().load_texture(
        "graph_selection",
        ColorImage::from_rgba_unmultiplied(
            [image.width() as usize, image.height() as usize],
            image.data(),
        ),
        TextureOptions::LINEAR,
    );
    ui.data_mut(|d| {
        d.insert_temp(
            id,
            Cache {
                built: Arc::downgrade(built),
                region: raster.region,
                scale: raster.px_per_pt,
                foreground,
                texture: texture.clone(),
            },
        )
    });
    Some(texture)
}
