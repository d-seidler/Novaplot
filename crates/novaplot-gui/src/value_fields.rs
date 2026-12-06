//! Value fields of the inspector that do more than a plain egui widget: the colour field with
//! its popup (hex code, colours of the graph, recent colours, palette, picker; QOL-90) and
//! length fields that take units (QOL-89).
//!
//! What the fields need besides the property (the length unit and recent colours of the
//! preferences, the colours used in the active graph) is kept in the egui context: the window
//! puts it there with [`set_prefs`], the inspector with [`set_graph`], and the window takes a
//! picked colour back with [`take_picked`] to remember it in the preferences.

use egui::{Color32, Id, Response, RichText, Sense, Ui};
use novaplot_core::Color;
use novaplot_core::props::{Inspect, ObjectPath, PropKind, Value};
use novaplot_session::prefs::{LengthUnit, Preferences, parse_length};

/// Most colours listed under "In this graph".
const GRAPH_COLORS_MAX: usize = 24;

/// What the fields know besides the property.
#[derive(Debug, Clone, Default)]
struct Env {
    unit: LengthUnit,
    recent: Vec<Color>,
    graph: Vec<Color>,
}

fn env_id() -> Id {
    Id::new("value_fields_env")
}

fn picked_id() -> Id {
    Id::new("value_fields_picked")
}

fn env(ctx: &egui::Context) -> Env {
    ctx.data(|d| d.get_temp::<Env>(env_id()))
        .unwrap_or_default()
}

/// Gives the fields the length unit and the recent colours of `prefs`.
pub fn set_prefs(ctx: &egui::Context, prefs: &Preferences) {
    let (unit, recent) = (prefs.length_unit, prefs.recent_colors());
    ctx.data_mut(|d| {
        let e = d.get_temp_mut_or_default::<Env>(env_id());
        e.unit = unit;
        e.recent = recent;
    });
}

/// The unit in which length fields show and read numbers (preference "Length unit").
pub fn length_unit(ctx: &egui::Context) -> LengthUnit {
    env(ctx).unit
}

/// Gives the colour popup the colours used in `graph`. Cheap while no popup is open.
pub fn set_graph(ctx: &egui::Context, graph: &dyn Inspect) {
    let colors = if egui::Popup::is_any_open(ctx) {
        let mut list = Vec::new();
        used_colors(graph, &mut list);
        list
    } else {
        Vec::new()
    };
    ctx.data_mut(|d| d.get_temp_mut_or_default::<Env>(env_id()).graph = colors);
}

/// The distinct visible colours of `obj` and its parts, in tree order.
pub fn used_colors(obj: &dyn Inspect, out: &mut Vec<Color>) {
    for spec in obj.props() {
        if matches!(spec.kind, PropKind::Color)
            && let Some(Value::Color(c)) = obj.get(spec.key)
            && c.a > 0
            && !out.contains(&c)
            && out.len() < GRAPH_COLORS_MAX
        {
            out.push(c);
        }
    }
    for (_, child) in obj.children() {
        used_colors(child, out);
    }
}

/// The colour last picked in a colour field, once the pointer is released (a drag in the
/// picker is one pick). The window adds it to the recent colours.
pub fn take_picked(ctx: &egui::Context) -> Option<Color> {
    if ctx.input(|i| i.pointer.any_down()) {
        return None;
    }
    ctx.data_mut(|d| d.remove_temp::<Color>(picked_id()))
}

/// Reads a colour code as typed or pasted: `#1f77b4`, `1f77b4`, `#abc`, `#1f77b480`.
pub fn parse_color(text: &str) -> Result<Color, String> {
    let t = text.trim();
    let t = t.strip_prefix('#').unwrap_or(t);
    format!("#{t}").parse().map_err(|_| {
        format!(
            "'{}' is not a colour code; type #rgb, #rrggbb or #rrggbbaa",
            text.trim()
        )
    })
}

fn to32(c: Color) -> Color32 {
    Color32::from_rgba_unmultiplied(c.r, c.g, c.b, c.a)
}

fn from32(c: Color32) -> Color {
    let [r, g, b, a] = c.to_srgba_unmultiplied();
    Color::rgba(r, g, b, a)
}

/// A drag field for a length in points, shown in the chosen length unit. Typing accepts a
/// unit (`8 cm`, `3.5in`, `12 mm`, `10 pt`, `2 pc`); a bare number is in the chosen unit.
pub fn length_drag(ui: &mut Ui, pt: &mut f64, min: f64, max: f64, step: f64) -> Response {
    let unit = length_unit(ui.ctx());
    let k = unit.points();
    let mut v = *pt / k;
    let mut d = egui::DragValue::new(&mut v)
        .speed(step / k)
        .max_decimals(if unit == LengthUnit::Pt { 6 } else { 4 })
        .custom_parser(move |s| parse_length(s, unit).ok().map(|p| p / k))
        .update_while_editing(false)
        .suffix(format!(" {}", unit.symbol()));
    if min.is_finite() || max.is_finite() {
        d = d.range(min / k..=max / k);
    }
    let r = ui.add(d);
    if r.changed() {
        *pt = v * k;
    }
    r
}

/// The colour field of property `key`: a swatch with the hex code. A click opens a popup with
/// a hex field, the colours of the graph, recent colours, the palette and the picker. Returns
/// the new colour if one was chosen.
pub fn color_field(ui: &mut Ui, key: &str, color: Color, tip: &str) -> Option<Color> {
    graph_color_field(ui, None, key, color, tip)
}

/// The colour field with its inspected path, so a swatch can preview the same edit as a click.
pub(crate) fn graph_color_field(
    ui: &mut Ui,
    path: Option<&ObjectPath>,
    key: &str,
    color: Color,
    tip: &str,
) -> Option<Color> {
    let popup_id = ui.make_persistent_id(("color_field", key));
    let mut out = None;
    let resp = ui
        .horizontal(|ui| {
            let size = egui::vec2(ui.spacing().interact_size.x, ui.spacing().interact_size.y);
            let (rect, swatch) = ui.allocate_exact_size(size, Sense::click());
            if ui.is_rect_visible(rect) {
                egui::widgets::color_picker::show_color_at(ui.painter(), to32(color), rect);
                let stroke = ui.style().interact(&swatch).fg_stroke;
                ui.painter()
                    .rect_stroke(rect, 2.0, stroke, egui::StrokeKind::Inside);
            }
            let hex = ui.add(
                egui::Label::new(RichText::new(color.to_string()).monospace().small())
                    .sense(Sense::click()),
            );
            swatch | hex
        })
        .inner
        .on_hover_text(format!(
            "{tip}\nCurrent: {color}. Click to choose a colour."
        ));

    egui::Popup::menu(&resp)
        .id(popup_id)
        .close_behavior(egui::PopupCloseBehavior::CloseOnClickOutside)
        .show(|ui| {
            ui.set_min_width(230.0);
            hex_row(ui, popup_id, color, &mut out);
            let e = env(ui.ctx());
            let hover = |r: &Response, c| {
                if let Some(path) = path {
                    crate::graph_view::preview::offer(r, || {
                        novaplot_session::preview::GraphPreview::Colour(
                            path.clone(),
                            key.to_owned(),
                            c,
                        )
                    });
                }
            };
            swatches(ui, "In this graph", &e.graph, &mut out, &hover);
            swatches(ui, "Recent", &e.recent, &mut out, &hover);
            swatches(ui, "Palette", &novaplot_plot::PALETTE, &mut out, &hover);
            ui.separator();
            ui.spacing_mut().slider_width = 230.0;
            let mut c32 = to32(out.unwrap_or(color));
            if egui::widgets::color_picker::color_picker_color32(
                ui,
                &mut c32,
                egui::widgets::color_picker::Alpha::OnlyBlend,
            ) {
                out = Some(from32(c32));
            }
        });
    let out = out.filter(|c| *c != color);
    if let Some(c) = out {
        ui.data_mut(|d| d.insert_temp(picked_id(), c));
    }
    out
}

/// The hex code field of the colour popup: applied with Enter (or when it loses focus).
fn hex_row(ui: &mut Ui, popup_id: Id, color: Color, out: &mut Option<Color>) {
    let text_id = popup_id.with("hex");
    let err_id = popup_id.with("hex_error");
    // The text with the colour it was started from: a colour chosen another way replaces it.
    let mut text = match ui.data(|d| d.get_temp::<(Color, String)>(text_id)) {
        Some((from, text)) if from == color => text,
        _ => {
            ui.data_mut(|d| d.remove_temp::<String>(err_id));
            color.to_string()
        }
    };
    ui.horizontal(|ui| {
        ui.label("Hex");
        let r = ui
            .add(
                egui::TextEdit::singleline(&mut text)
                    .id(text_id)
                    .desired_width(120.0)
                    .font(egui::TextStyle::Monospace)
                    .hint_text("#1f77b4"),
            )
            .on_hover_text(
                "Type or paste a colour code: #rgb, #rrggbb or #rrggbbaa (the # may be left out). Enter applies it.",
            );
        if r.lost_focus() {
            match parse_color(&text) {
                Ok(c) => {
                    *out = Some(c);
                    ui.data_mut(|d| d.remove_temp::<String>(err_id));
                }
                Err(e) => {
                    ui.data_mut(|d| d.insert_temp(err_id, e));
                }
            }
        }
    });
    let from = out.unwrap_or(color);
    let text = if out.is_some() {
        from.to_string()
    } else {
        text
    };
    ui.data_mut(|d| d.insert_temp(text_id, (from, text)));
    if let Some(e) = ui.data(|d| d.get_temp::<String>(err_id)) {
        ui.colored_label(ui.visuals().error_fg_color, RichText::new(e).small());
    }
}

/// A titled row of clickable colour swatches (nothing if `colors` is empty).
fn swatches(
    ui: &mut Ui,
    title: &str,
    colors: &[Color],
    out: &mut Option<Color>,
    hover: &impl Fn(&Response, Color),
) {
    if colors.is_empty() {
        return;
    }
    ui.label(RichText::new(title).small().strong());
    ui.horizontal_wrapped(|ui| {
        ui.spacing_mut().item_spacing = egui::vec2(3.0, 3.0);
        for &c in colors {
            let (rect, r) = ui.allocate_exact_size(egui::vec2(18.0, 18.0), Sense::click());
            if ui.is_rect_visible(rect) {
                egui::widgets::color_picker::show_color_at(ui.painter(), to32(c), rect);
                let stroke = if r.hovered() {
                    ui.visuals().widgets.hovered.fg_stroke
                } else {
                    ui.visuals().widgets.noninteractive.bg_stroke
                };
                ui.painter()
                    .rect_stroke(rect, 2.0, stroke, egui::StrokeKind::Inside);
            }
            hover(&r, c);
            if r.on_hover_text(c.to_string()).clicked() {
                *out = Some(c);
            }
        }
    });
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn colour_codes_with_or_without_hash() {
        let blue = Color::rgb(0x1f, 0x77, 0xb4);
        assert_eq!(parse_color("#1f77b4"), Ok(blue));
        assert_eq!(parse_color(" 1F77B4 "), Ok(blue));
        assert_eq!(parse_color("abc"), Ok(Color::rgb(0xaa, 0xbb, 0xcc)));
        assert_eq!(
            parse_color("#1f77b480"),
            Ok(Color::rgba(0x1f, 0x77, 0xb4, 0x80))
        );
        for bad in ["", "#12", "1f77b", "red", "##abc"] {
            assert!(parse_color(bad).unwrap_err().contains("not a colour code"));
        }
    }

    #[test]
    fn colours_used_in_the_demo_graph() {
        let g = &novaplot_session::Project::demo().graphs[0];
        let mut list = Vec::new();
        used_colors(g, &mut list);
        assert!(!list.is_empty());
        assert!(list.iter().all(|c| c.a > 0));
        let distinct: std::collections::HashSet<_> = list.iter().collect();
        assert_eq!(distinct.len(), list.len());
    }
}
