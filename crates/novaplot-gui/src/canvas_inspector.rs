//! The inspector of the canvas (ARCHITECTURE.md §5.8): while a window is in canvas mode, the
//! canvas is one object. The inspector shows what is on it and the presentation order of its
//! graphs (WS-9), which is set here: a number per graph, Up/Down, or the automatic reading
//! order. Detailed editing happens in detail mode (a maximised frame or a document window),
//! where the graph and sheet inspectors are shown.

use egui::{RichText, Ui};
use novaplot_core::props::Value;
use novaplot_session::{DocId, Project};

use crate::icons::{IC_GRAPH, IC_NOTE, IC_SORT_DOWN, IC_SORT_UP, IC_WORKBOOK};

/// Width of the number field of a graph's presentation order.
const ORDER_FIELD_WIDTH: f32 = 36.0;

/// What the user did in the canvas inspector.
#[derive(Debug, Clone, PartialEq)]
pub enum CanvasEvent {
    /// Set the property `presentation_order` of graph `0` to `1` (`Value::Auto`: automatic).
    SetOrder(usize, Value),
    /// Number the graphs of the folder in this order (graph indices), as one undo step.
    Reorder(Vec<usize>),
    /// Clear the numbers of all graphs of the folder (the automatic reading order).
    Automatic,
    /// Select the frame of document `0` alone and bring it to the front; with `1` (Shift
    /// held) add it to the selected frames or take it out.
    Select(DocId, bool),
    /// Maximise the frame of document `0` (detail mode).
    Maximize(DocId),
}

/// The name of `folder` as the canvas inspector shows it: its last level, or the project's
/// name for the top level.
fn folder_name<'a>(project: &'a Project, folder: &'a str) -> &'a str {
    match folder.rsplit('/').next() {
        Some(last) if !last.is_empty() => last,
        _ => &project.name,
    }
}

/// "1 graph", "2 graphs".
fn count(n: usize, what: &str) -> String {
    if n == 1 {
        format!("1 {what}")
    } else {
        format!("{n} {what}s")
    }
}

/// Which rows the canvas inspector highlights.
#[derive(Debug, Clone, Copy)]
pub struct Marks<'a> {
    /// The frames selected on the canvas: the selection highlight.
    pub selected: &'a [DocId],
    /// The documents related to the selection (the workbooks a selected graph plots), with
    /// the line their tooltip gets: the related fill.
    pub related: &'a [(DocId, String)],
}

/// Shows the canvas of `folder` in the inspector: its contents and the presentation order of
/// its graphs, with the rows of `marks` highlighted.
pub fn show(ui: &mut Ui, project: &Project, folder: &str, marks: Marks) -> Vec<CanvasEvent> {
    let mut events = Vec::new();
    let order = project.presentation_order(folder);
    let books: Vec<usize> = (0..project.workbooks.len())
        .filter(|&b| {
            let doc = &project.workbooks[b].doc;
            doc.folder == folder && project.frame_owner(doc.id) == Some(doc.id)
        })
        .collect();
    let notes: Vec<usize> = (0..project.notes.len())
        .filter(|&n| project.notes[n].doc.folder == folder)
        .collect();
    ui.label(RichText::new(format!("Canvas: {}", folder_name(project, folder))).strong())
        .on_hover_text("The canvas arranges the documents of this folder. To edit a graph in detail, double-click it (maximise) or move it to a window of its own.");
    ui.label(
        RichText::new(format!(
            "{}, {}, {}",
            count(order.len(), "graph"),
            count(books.len(), "workbook"),
            count(notes.len(), "note")
        ))
        .weak(),
    );
    ui.separator();
    ui.label(RichText::new("Presentation order").strong())
        .on_hover_text("The order of the graphs in the presentation of this folder and in Export all. A number puts a graph at that place; graphs without one follow in the reading order of their frames (top to bottom, then left to right).");
    egui::ScrollArea::vertical()
        .id_salt("canvas_inspector")
        .auto_shrink([false, true])
        .show(ui, |ui| {
            for (k, &g) in order.iter().enumerate() {
                let graph = &project.graphs[g];
                ui.horizontal(|ui| {
                    ui.label(RichText::new(format!("{}.", k + 1)).weak())
                        .on_hover_text("Its place in the presentation.");
                    order_field(ui, g, graph.presentation_order, &mut events);
                    let up = ui
                        .add_enabled(k > 0, egui::Button::new(IC_SORT_UP).small())
                        .on_hover_text("Move it one place up (numbers all graphs of the folder).");
                    let down = ui
                        .add_enabled(k + 1 < order.len(), egui::Button::new(IC_SORT_DOWN).small())
                        .on_hover_text("Move it one place down (numbers all graphs of the folder).");
                    if up.clicked() || down.clicked() {
                        let mut moved = order.clone();
                        moved.swap(k, if up.clicked() { k - 1 } else { k + 1 });
                        events.push(CanvasEvent::Reorder(moved));
                    }
                    doc_row(ui, graph.doc.id, &format!("{IC_GRAPH} {}", graph.name), marks, &mut events);
                });
            }
            if order.is_empty() {
                ui.label(RichText::new("No graph in this folder.").weak());
            }
            if ui
                .add_enabled(
                    order.iter().any(|&g| project.graphs[g].presentation_order.is_some()),
                    egui::Button::new("Automatic order"),
                )
                .on_hover_text("Clear the numbers of all graphs of this folder: they follow the reading order of their frames.")
                .clicked()
            {
                events.push(CanvasEvent::Automatic);
            }
            if !books.is_empty() || !notes.is_empty() {
                ui.separator();
                ui.label(RichText::new("Workbooks and notes").strong());
            }
            for &b in &books {
                let wb = &project.workbooks[b];
                let text = format!("{IC_WORKBOOK} {}", wb.book_name());
                doc_row(ui, wb.doc.id, &text, marks, &mut events);
            }
            for &n in &notes {
                let note = &project.notes[n];
                let text = format!("{IC_NOTE} {}", note.name);
                doc_row(ui, note.doc.id, &text, marks, &mut events);
            }
        });
    events
}

/// The number field of graph `g`'s own presentation order (`current`): empty means automatic.
/// The typed text applies when the field loses the focus (Enter, Tab or a click elsewhere).
fn order_field(ui: &mut Ui, g: usize, current: Option<u32>, events: &mut Vec<CanvasEvent>) {
    let id = ui.id().with(("presentation_order", g));
    let shown = current.map(|n| n.to_string()).unwrap_or_default();
    let mut text = ui.data(|d| d.get_temp::<String>(id)).unwrap_or(shown);
    let r = ui
        .add(
            egui::TextEdit::singleline(&mut text)
                .id(id.with("field"))
                .hint_text("auto")
                .desired_width(ORDER_FIELD_WIDTH),
        )
        .on_hover_text("Its own number in the presentation (1 first). Empty: automatic, in the reading order of the frames.");
    if r.has_focus() {
        ui.data_mut(|d| d.insert_temp(id, text.clone()));
    }
    if r.lost_focus() {
        ui.data_mut(|d| d.remove::<String>(id));
        let t = text.trim();
        let value = if t.is_empty() || t.eq_ignore_ascii_case("auto") {
            Some(None)
        } else {
            t.parse::<u32>().ok().filter(|n| *n >= 1).map(Some)
        };
        if let Some(value) = value
            && value != current
        {
            let value = value.map_or(Value::Auto, |n| Value::Float(f64::from(n)));
            events.push(CanvasEvent::SetOrder(g, value));
        }
    }
}

/// A selectable label (`selected`) with the related fill behind it
/// ([`crate::theme::Tokens::related_row_fill`]) while it is `related` to the selection and not
/// selected. Rows of the canvas inspector and the project panel use it.
pub(crate) fn related_label(
    ui: &mut Ui,
    selected: bool,
    related: bool,
    text: impl Into<egui::WidgetText>,
) -> egui::Response {
    let behind = ui.painter().add(egui::Shape::Noop);
    let r = ui.selectable_label(selected, text);
    if let Some(fill) = crate::theme::tokens(ui.ctx()).related_row_fill(selected, related) {
        let radius = ui.visuals().widgets.hovered.corner_radius;
        ui.painter().set(
            behind,
            egui::epaint::RectShape::filled(r.rect, radius, fill),
        );
    }
    r
}

/// The name of document `id` as a row: highlighted when its frame is selected, with the
/// related fill and its tooltip line when it is in `related`; a click selects the frame
/// (Shift-click adds it to the selection or takes it out), a double-click maximises it.
fn doc_row(ui: &mut Ui, id: DocId, text: &str, marks: Marks, events: &mut Vec<CanvasEvent>) {
    let selected = marks.selected.contains(&id);
    let line = marks
        .related
        .iter()
        .find(|(d, _)| *d == id)
        .map(|(_, line)| line.as_str());
    let tip = "Click to select its frame and bring it to the front, Shift-click to add it to the selection or take it out, double-click to edit it (maximise).";
    let r = related_label(ui, selected, line.is_some(), text).on_hover_text(match line {
        Some(line) => format!("{tip}\n{line}"),
        None => tip.to_owned(),
    });
    if r.double_clicked() {
        events.push(CanvasEvent::Maximize(id));
    } else if r.clicked() {
        let toggle = ui.input(|i| i.modifiers.shift);
        events.push(CanvasEvent::Select(id, toggle));
    }
}
