//! The start screen (QOL-15): shown when Novaplot starts without a file. Recent projects with a
//! thumbnail of their first graph, a new project, a project from a template, data to import,
//! the example datasets of the analysis guide, the guide itself and the demo project.
//!
//! Thumbnails are cached as PNG files in `thumbnails/` of Novaplot's data folder (never in the
//! project); a thumbnail older than its project file is made again. Templates are project
//! files in `templates/` of the data folder.

use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::time::SystemTime;

use egui::{Sense, Ui, vec2};

use crate::commands::{Cmd, spec};
use crate::icons::{IC_DOCUMENT, IC_GRAPH, IC_WORKBOOK};

/// Width of a thumbnail in pixels.
pub const THUMB_PX: u32 = 240;

/// Size of a recent project card on the start screen, in points.
const CARD: egui::Vec2 = vec2(180.0, 150.0);

/// Height of the picture on a card, in points.
const PICTURE_H: f32 = 108.0;

/// Folder of the templates in the data folder.
const TEMPLATES: &str = "templates";

/// Folder of the cached thumbnails in the data folder.
const THUMBNAILS: &str = "thumbnails";

/// Something the user chose on the start screen.
#[derive(Debug, Clone, PartialEq)]
pub enum StartEvent {
    /// Run a command (Open, Import data, Analysis guide).
    Run(Cmd),
    /// Start an empty project.
    NewProject,
    /// Open a recent project file.
    OpenRecent(PathBuf),
    /// Start an untitled project from a template file.
    Template(PathBuf),
    /// Open an example dataset of the analysis guide (by example id).
    OpenExample(String),
    /// Open the demo project.
    Demo,
    /// Turn the start screen at launch on or off (the preference `show_start_screen`).
    ShowAtStart(bool),
}

/// State of the start screen: where the data folder is and the thumbnails made so far.
#[derive(Default)]
pub struct StartState {
    /// Novaplot's data folder (templates, thumbnail cache); `None`: no templates, thumbnails
    /// are made but not cached (tests, screenshot runs).
    pub data_dir: Option<PathBuf>,
    /// Thumbnail per recent project, with the modification time of the file it shows.
    thumbs: HashMap<PathBuf, (Option<SystemTime>, Option<egui::TextureHandle>)>,
}

impl std::fmt::Debug for StartState {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("StartState")
            .field("data_dir", &self.data_dir)
            .field("thumbs", &self.thumbs.len())
            .finish()
    }
}

/// A thumbnail picture: size in pixels and straight-alpha RGBA8 pixels.
#[derive(Debug, Clone, PartialEq)]
pub struct Thumb {
    /// Width and height in pixels.
    pub size: [usize; 2],
    /// The pixels, row by row.
    pub rgba: Vec<u8>,
}

/// The templates folder in data folder `data_dir`.
pub fn templates_dir(data_dir: &Path) -> PathBuf {
    data_dir.join(TEMPLATES)
}

/// The templates in data folder `data_dir` (project files in its `templates` folder), sorted
/// by name.
pub fn templates(data_dir: &Path) -> Vec<PathBuf> {
    let mut list: Vec<PathBuf> = std::fs::read_dir(templates_dir(data_dir))
        .map(|dir| {
            dir.filter_map(|e| e.ok().map(|e| e.path()))
                .filter(|p| novaplot_session::file::is_project_path(p))
                .collect()
        })
        .unwrap_or_default();
    list.sort();
    list
}

/// Saves `project` as a template named `name` (default: after the project) into the
/// templates folder of `data_dir` (a template of the same name is replaced). The project and
/// its file stay as they are. Returns the template file.
pub fn save_template(
    project: &novaplot_session::Project,
    name: Option<&str>,
    data_dir: &Path,
) -> Result<PathBuf, String> {
    let name: String = name
        .unwrap_or(&project.name)
        .trim()
        .chars()
        .map(|c| if "/\\:*?\"<>|".contains(c) { '-' } else { c })
        .collect();
    let name = if name.is_empty() {
        "Template".into()
    } else {
        name
    };
    let dir = templates_dir(data_dir);
    std::fs::create_dir_all(&dir).map_err(|e| {
        format!(
            "Could not create the templates folder {}: {e}",
            dir.display()
        )
    })?;
    let path = dir.join(format!("{name}.{}", novaplot_session::file::EXTENSION));
    novaplot_session::file::save(project, &path)
        .map_err(|e| format!("Could not save the template {}: {e}", path.display()))?;
    Ok(path)
}

/// The cache file of the thumbnail of `project` in data folder `data_dir`.
pub fn thumbnail_file(data_dir: &Path, project: &Path) -> PathBuf {
    // FNV-1a of the path: stable across runs and Rust versions.
    let hash = project
        .to_string_lossy()
        .bytes()
        .fold(0xcbf2_9ce4_8422_2325_u64, |h, b| {
            (h ^ u64::from(b)).wrapping_mul(0x0100_0000_01b3)
        });
    data_dir.join(THUMBNAILS).join(format!("{hash:016x}.png"))
}

/// The thumbnail of project file `project`: its first graph, [`THUMB_PX`] wide. `None` if the
/// project has no graph. With `data_dir`, the picture is taken from the cache there if it is
/// not older than the project file, else made and written to the cache.
pub fn thumbnail(project: &Path, data_dir: Option<&Path>) -> Result<Option<Thumb>, String> {
    let cache = data_dir.map(|d| thumbnail_file(d, project));
    let modified = |p: &Path| std::fs::metadata(p).and_then(|m| m.modified()).ok();
    if let Some(c) = &cache
        && let (Some(made), Some(changed)) = (modified(c), modified(project))
        && made >= changed
        && let Ok(bytes) = std::fs::read(c)
        && let Some(t) = decode_png(&bytes)
    {
        return Ok(Some(t));
    }
    let p = novaplot_session::file::load(project)
        .map_err(|e| format!("Could not open {}: {e}", project.display()))?;
    let Some(graph) = p.graphs.first() else {
        return Ok(None);
    };
    let scene =
        novaplot_plot::build_scene(graph, &p, &novaplot_plot::SceneOptions::default()).scene;
    if scene.width_pt <= 0.0 || scene.height_pt <= 0.0 {
        return Ok(None);
    }
    let dpi = f64::from(THUMB_PX) / scene.width_pt * 72.0;
    let white = Some(novaplot_render::peniko::Color::WHITE);
    let png = novaplot_render::render_png(&scene, dpi, white).map_err(|e| format!("{e:?}"))?;
    if let Some(c) = &cache {
        // Without a cache the thumbnail is made again next time; that is all.
        if let Some(dir) = c.parent() {
            let _ = std::fs::create_dir_all(dir);
        }
        let _ = std::fs::write(c, &png);
    }
    Ok(decode_png(&png))
}

/// Straight RGBA8 pixels of an 8-bit RGBA PNG.
fn decode_png(bytes: &[u8]) -> Option<Thumb> {
    let decoder = png::Decoder::new(std::io::Cursor::new(bytes));
    let mut reader = decoder.read_info().ok()?;
    let mut rgba = vec![0; reader.output_buffer_size()?];
    let info = reader.next_frame(&mut rgba).ok()?;
    if info.color_type != png::ColorType::Rgba || info.bit_depth != png::BitDepth::Eight {
        return None;
    }
    rgba.truncate(info.buffer_size());
    Some(Thumb {
        size: [info.width as usize, info.height as usize],
        rgba,
    })
}

impl StartState {
    /// The thumbnail texture of `path`, made when the file changed; at most one is made per
    /// frame (`budget`), the others on the next frames.
    fn texture(
        &mut self,
        ctx: &egui::Context,
        path: &Path,
        budget: &mut bool,
    ) -> Option<egui::TextureHandle> {
        let changed = std::fs::metadata(path).and_then(|m| m.modified()).ok();
        if let Some((when, tex)) = self.thumbs.get(path)
            && *when == changed
        {
            return tex.clone();
        }
        if !*budget {
            ctx.request_repaint();
            return None;
        }
        *budget = false;
        let tex = thumbnail(path, self.data_dir.as_deref())
            .ok()
            .flatten()
            .map(|t| {
                let image = egui::ColorImage::from_rgba_unmultiplied(t.size, &t.rgba);
                ctx.load_texture(
                    format!("start:{}", path.display()),
                    image,
                    egui::TextureOptions::LINEAR,
                )
            });
        self.thumbs
            .insert(path.to_path_buf(), (changed, tex.clone()));
        tex
    }
}

/// A button for command `cmd` with its icon, label and description as tooltip.
fn command_button(ui: &mut Ui, cmd: Cmd) -> bool {
    let s = spec(cmd);
    ui.button(format!("{} {}", s.icon.glyph(), s.label))
        .on_hover_text(s.description)
        .clicked()
}

/// Shows the start screen; returns what the user chose. `recent` are the recent project files
/// that exist, newest first; `show_at_start` is the preference.
pub fn show(
    ui: &mut Ui,
    state: &mut StartState,
    recent: &[PathBuf],
    show_at_start: bool,
) -> Option<StartEvent> {
    let mut event = None;
    let tokens = crate::theme::tokens(ui.ctx());
    egui::ScrollArea::vertical()
        .auto_shrink([false, false])
        .show(ui, |ui| {
            egui::Frame::new().inner_margin(24.0).show(ui, |ui| {
                ui.horizontal(|ui| {
                    ui.heading("Welcome to Novaplot");
                    ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                        let mut on = show_at_start;
                        if ui
                            .checkbox(&mut on, "Show at start")
                            .on_hover_text(
                                "Show this start screen when Novaplot starts without a file (Preferences › Show start screen). Off: Novaplot starts in the demo project.",
                            )
                            .changed()
                        {
                            event = Some(StartEvent::ShowAtStart(on));
                        }
                    });
                });
                ui.add_space(12.0);

                ui.strong("Start");
                ui.horizontal_wrapped(|ui| {
                    if command_button(ui, Cmd::NewProject) {
                        event = Some(StartEvent::NewProject);
                    }
                    for cmd in [Cmd::OpenProject, Cmd::ImportData, Cmd::Guide] {
                        if command_button(ui, cmd) {
                            event = Some(StartEvent::Run(cmd));
                        }
                    }
                    if ui
                        .button(format!("{IC_GRAPH} Demo project"))
                        .on_hover_text("Open the demo project: a workbook with sample data and a graph of it.")
                        .clicked()
                    {
                        event = Some(StartEvent::Demo);
                    }
                });
                ui.add_space(16.0);

                ui.strong("Recent projects");
                if recent.is_empty() {
                    ui.label(
                        egui::RichText::new("No recent projects yet. Projects you open or save appear here.")
                            .color(tokens.muted),
                    );
                } else {
                    let mut budget = true;
                    ui.horizontal_wrapped(|ui| {
                        for path in recent {
                            let tex = state.texture(ui.ctx(), path, &mut budget);
                            if recent_card(ui, path, tex.as_ref(), &tokens) {
                                event = Some(StartEvent::OpenRecent(path.clone()));
                            }
                        }
                    });
                }
                ui.add_space(16.0);

                ui.strong("New from template");
                let templates = state.data_dir.as_deref().map(templates).unwrap_or_default();
                if templates.is_empty() {
                    ui.label(
                        egui::RichText::new(format!(
                            "No templates yet. Save a project as a template with File › {}.",
                            spec(Cmd::SaveAsTemplate).label
                        ))
                        .color(tokens.muted),
                    );
                } else {
                    ui.horizontal_wrapped(|ui| {
                        for t in &templates {
                            let name = t.file_stem().map_or_else(String::new, |s| s.to_string_lossy().into_owned());
                            if ui
                                .button(format!("{IC_DOCUMENT} {name}"))
                                .on_hover_text(format!("Start an untitled project from the template {}.", t.display()))
                                .clicked()
                            {
                                event = Some(StartEvent::Template(t.clone()));
                            }
                        }
                    });
                }
                ui.add_space(16.0);

                ui.strong("Example datasets");
                ui.label(
                    egui::RichText::new("Each opens a dataset with its graph and the analysis of its guide page.")
                        .color(tokens.muted),
                );
                let all = novaplot_session::examples::examples();
                for chapter in novaplot_session::examples::CHAPTERS {
                    let list: Vec<_> = all.iter().filter(|e| e.category == *chapter).collect();
                    if list.is_empty() {
                        continue;
                    }
                    ui.add_space(4.0);
                    ui.label(egui::RichText::new(*chapter).color(tokens.muted));
                    ui.horizontal_wrapped(|ui| {
                        for ex in list {
                            if ui
                                .button(format!("{IC_WORKBOOK} {}", ex.title))
                                .on_hover_text(ex.summary)
                                .clicked()
                            {
                                event = Some(StartEvent::OpenExample(ex.id.to_owned()));
                            }
                        }
                    });
                }
            });
        });
    event
}

/// A card of a recent project: its thumbnail (or an icon), its name and folder. Returns
/// whether it was clicked.
fn recent_card(
    ui: &mut Ui,
    path: &Path,
    tex: Option<&egui::TextureHandle>,
    tokens: &crate::theme::Tokens,
) -> bool {
    let (rect, response) = ui.allocate_exact_size(CARD, Sense::click());
    let response = response.on_hover_text(path.display().to_string());
    if ui.is_rect_visible(rect) {
        let painter = ui.painter();
        let border = if response.hovered() {
            tokens.accent
        } else {
            tokens.border
        };
        painter.rect(
            rect,
            4.0,
            tokens.raised,
            egui::Stroke::new(1.0, border),
            egui::StrokeKind::Inside,
        );
        let picture =
            egui::Rect::from_min_size(rect.min, vec2(rect.width(), PICTURE_H)).shrink(6.0);
        match tex {
            Some(t) => {
                let [w, h] = t.size().map(|v| v as f32);
                let scale = (picture.width() / w).min(picture.height() / h);
                let at = egui::Rect::from_center_size(picture.center(), vec2(w, h) * scale);
                egui::Image::new((t.id(), at.size())).paint_at(ui, at);
            }
            None => {
                painter.text(
                    picture.center(),
                    egui::Align2::CENTER_CENTER,
                    IC_GRAPH,
                    egui::FontId::proportional(32.0),
                    tokens.muted,
                );
            }
        }
        let name = path
            .file_stem()
            .map_or_else(String::new, |s| s.to_string_lossy().into_owned());
        let folder = path
            .parent()
            .and_then(|p| p.file_name())
            .map_or_else(String::new, |s| s.to_string_lossy().into_owned());
        let width = rect.width() - 12.0;
        let text = |s: String, font: egui::FontId, color| {
            let max = (width / 6.5) as usize;
            let s = if s.chars().count() > max {
                s.chars().take(max.saturating_sub(1)).chain(['…']).collect()
            } else {
                s
            };
            painter.layout_no_wrap(s, font, color)
        };
        let title = text(name, egui::FontId::proportional(13.0), tokens.text);
        let sub = text(folder, egui::FontId::proportional(11.0), tokens.muted);
        let x = rect.min.x + 6.0;
        let y = rect.min.y + PICTURE_H + 4.0;
        painter.galley(egui::pos2(x, y), title, tokens.text);
        painter.galley(egui::pos2(x, y + 18.0), sub, tokens.muted);
    }
    response.clicked()
}
