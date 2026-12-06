//! Help content, generated from the command registry, the plot model schemas and the changelog.
//!
//! The same content is rendered in the app (Help tab, F1) and written to `docs/HELP.md`. A test
//! fails when `docs/HELP.md` is out of date, so the help grows with every release:
//! `NOVAPLOT_UPDATE_HELP=1 cargo test -p novaplot-gui help` regenerates it.

use crate::icons::*;
use egui::{RichText, Ui};
use novaplot_core::props::PropSpec;

use crate::commands::{Menu, MenuItem, Status, shortcuts_text};
use crate::guide_view::{self, GuideEvent, GuideState};

/// One help section.
#[derive(Debug, Clone)]
pub struct Section {
    /// Section title.
    pub title: String,
    /// Intro paragraph.
    pub intro: String,
    /// Entries.
    pub entries: Vec<Entry>,
}

/// One help entry (a command, an object property, an interaction…).
#[derive(Debug, Clone)]
pub struct Entry {
    /// Name.
    pub title: String,
    /// Keyboard shortcut or script key (shown in a code style).
    pub key: String,
    /// Explanation.
    pub body: String,
    /// `Some` if the feature is not available yet.
    pub planned: Option<String>,
}

impl Entry {
    fn new(title: impl Into<String>, key: impl Into<String>, body: impl Into<String>) -> Self {
        Self {
            title: title.into(),
            key: key.into(),
            body: body.into(),
            planned: None,
        }
    }
}

const CHANGELOG: &str = include_str!("../../../CHANGELOG.md");

/// Builds all help sections.
pub fn sections() -> Vec<Section> {
    let mut out = vec![Section {
        title: "Getting started".into(),
        intro: "Novaplot shows your project on the left, the open documents in the middle and the \
                inspector on the right. Select any part of a graph, either by clicking it on the page \
                or in the object tree of the inspector. Then change any of its properties in the \
                inspector; the graph updates immediately. Every change can be undone. Hover over any \
                button, field or graph part to see what it does. Press Ctrl/⌘+K to search all \
                commands and graph parts by name."
            .into(),
        entries: vec![
            Entry::new("Project panel", "Ctrl/⌘+B", "Lists workbooks and graphs. Click to open."),
            Entry::new("Inspector", "Ctrl/⌘+Alt/Option+B", "Object tree of the active graph and all properties of the selection, grouped and searchable."),
            Entry::new("Messages", "Ctrl/⌘+J", "Log of what Novaplot did, including errors."),
            Entry::new("AI access (MCP)", "--mcp-attach / --mcp", "AI assistants can operate Novaplot through the Model Context Protocol: every command, every graph part and property, workbook data and screenshots. Their actions are logged in Messages and can be undone. Setup: Help → AI access (MCP)."),
            Entry::new("Planned features", "", "Menu entries for features that are not available yet are shown greyed out. Their tooltip says on which roadmap phase they arrive."),
        ],
    }];

    out.push(Section {
        title: "Command line".into(),
        intro: "Run these commands in a terminal to work with Novaplot without opening a window.".into(),
        entries: vec![
            Entry::new("Render graphs", "novaplot render PROJECT", "Export PDF, SVG, EPS, EMF or PNG. Select a graph by name or zero-based index, or export all graphs to a folder."),
            Entry::new("Export a sheet", "novaplot export-sheet PROJECT", "Choose a workbook or a workbook/sheet and export to CSV, XLSX, Parquet or JSON."),
            Entry::new("Convert data", "novaplot convert DATA -o FILE", "Import with remembered or automatic settings and export the first sheet."),
            Entry::new("Inspect a project", "novaplot info PROJECT", "List workbooks, sheets, columns, graphs, layers and plots in text or with --json."),
            Entry::new("Recalculate a project", "novaplot recalc PROJECT", "Recalculate all formulas and recorded analyses and save. Use -o to save to another file."),
            Entry::new("Command usage", "novaplot help COMMAND", "Show the options and arguments for a command. Use --help for the list of commands and --version for the version."),
        ],
    });

    out.push(Section {
        title: "Working on the graph".into(),
        intro: "Direct manipulation on the page. All of it is undoable.".into(),
        entries: vec![
            Entry::new("Select a part", "Click", "Selects the part under the pointer: plot, axis, tick labels, axis title, grid, legend, title, text, layer or page."),
            Entry::new("Actions for a part", "Right-click", "Selects the part under the pointer and shows what you can do with it: properties, copy/paste format, plot type, rescale, delete, …"),
            Entry::new("Format a part", "Double-click", "Double-click any part (axis, tick labels, grid line, plot, legend, title, text, page) to edit it in a popup next to the pointer. For texts the text field is ready for typing. Escape or a click outside closes it. A layer's popup is under right-click › Format…."),
            Entry::new("Show the full data", "Double-click the empty plot area", "Sets the axes of the layer back to automatic ranges, like Rescale (Ctrl/⌘+R)."),
            Entry::new("Select the parent", "Esc", "Goes up one level, e.g. tick labels → axis → layer → graph."),
            Entry::new("Move texts and legends", "Drag", "Drag a title, text or legend to move it."),
            Entry::new("Nudge the selection", "Arrow keys, Shift + arrow keys", "Moves the selected text, legend, annotation or layer by 1 pt (Shift: 10 pt); presses on the same part are one undo step. With the cursors on, the arrows move the cursor."),
            Entry::new("Hide or show a plot", "Click its sample in the legend", "Hidden plots stay in the legend on screen, greyed, so a click shows them again; exports leave them out."),
            Entry::new("Rename a plot", "Double-click its name in the legend", "Type over the name; Enter or a click elsewhere keeps it, Esc cancels."),
            Entry::new("Pan the data", "Drag in the plot area", "Shifts the axis ranges of the layer."),
            Entry::new("Move a layer", "Shift + drag in the plot area", "Moves the whole layer (panel or inset) on the page, also when you grab a plot or the grid; layers on the same area (double-Y) move with it. Texts, legends and annotations move as with a plain drag. In a drawing tool Shift keeps 15° steps instead."),
            Entry::new("Resize a layer", "Drag a corner of the selected layer", "Changes width and height of the plot area; Shift keeps the aspect ratio."),
            Entry::new("Zoom the data", "Ctrl/⌘ + mouse wheel", "Over the plot area both axes zoom; over an axis only that axis zooms. Ctrl/⌘+R returns to automatic ranges. With View › Wheel zooms data the plain wheel zooms the data."),
            Entry::new("Zoom the view", "Pinch", "Enlarges the page on screen without changing the figure (Ctrl/⌘ + wheel with View › Wheel zooms data)."),
            Entry::new("Pan the view", "Mouse wheel, two-finger scroll, right-, middle- or Space+drag", "Moves the page on screen."),
        ],
    });

    out.push(Section {
        title: "Working in worksheets".into(),
        intro: "Worksheets work like a spreadsheet. The rows Long Name, Units, Comments and F(x)= \
                (the column formula) above the data are edited the same way as data cells. Every \
                change can be undone, and formulas that use a changed column update immediately."
            .into(),
        entries: vec![
            Entry::new("Select", "Click, Shift+click, Ctrl/⌘+click", "Select a cell, extend to a range, or add another range."),
            Entry::new("Select columns and rows", "Click a column header or row number", "Selects the whole column or row. Ctrl/⌘+A selects all data."),
            Entry::new("Move", "Arrows, Tab, Enter, Page Up/Down, Home/End", "Ctrl/⌘ + arrow jumps to the first or last row or column."),
            Entry::new("Edit", "Type, F2 or double-click", "Typing replaces the cell, F2 and double-click edit the current value. Enter or Tab confirms and moves on, Esc cancels. Numbers may use a decimal comma."),
            Entry::new("Add rows", "Type in the row marked *", "The empty row below the data appends values."),
            Entry::new("Clear", "Delete / Backspace", "Clears the selected cells."),
            Entry::new("Copy, cut, paste", "Ctrl/⌘+C, X, V", "Works with Excel, LibreOffice Calc, Google Sheets and other spreadsheet and plotting programs in both directions. Pasting a table with a header row into the first data row puts the header into Long Name (and Units); decimal commas are recognised; wider blocks add columns. One copied value pasted into a larger selection fills it."),
            Entry::new("Insert and delete rows", "Right-click a row number", "Inserts empty rows above the selection or deletes the selected rows in all columns."),
            Entry::new("Move rows", "Drag the number of a selected row", "An insertion line marks where the selected rows will go. Esc or dropping outside the sheet cancels. Clear any filter that hides rows first."),
            Entry::new("Rename a column", "Double-click the column header", "Formulas and plots that use the column follow the new name."),
            Entry::new("Column actions", "Right-click a column header", "Set column values (formula), rename, fill with row numbers or random numbers, set as X/Y/error/label, plot the selected columns, add or delete columns, recalculate."),
            Entry::new("Cell actions", "Right-click a cell", "Edit, clear, set column values, plot the selected columns."),
            Entry::new("Documents", "Right-click in the project panel", "Open, rename (or double-click), duplicate, plot, export or delete workbooks and graphs."),
        ],
    });

    out.push(Section {
        title: "Drag and drop".into(),
        intro: "Drag columns, workbooks, graphs, plots and cells to where they should go. While \
                you drag, a label next to the pointer says what is dragged and what releasing \
                does, and the target is highlighted. Every drop is one undo step; Esc cancels. \
                Hold Alt/Option while releasing to copy instead of move."
            .into(),
        entries: vec![
            Entry::new("Plot columns in a graph", "Drag column headers onto a graph", "Dropped onto a layer, the columns are plotted there against the X column; dropped onto the page outside the layers, they go into layer 1. Click a header (Shift/Ctrl/⌘ for more) to drag several columns."),
            Entry::new("Change the X column", "Drag a column header onto the bottom axis", "All plots of that workbook in the layer use the column as X."),
            Entry::new("New graph from columns", "Drag column headers onto \"Graphs\"", "Drop onto the Graphs heading or the empty space of the project panel to plot the columns in a new graph."),
            Entry::new("Plot a workbook", "Drag a workbook from the project panel", "Onto a graph (canvas or its entry in the project panel): plots every Y column in that layer. Onto \"Graphs\": a new graph."),
            Entry::new("Reorder the legend", "Select a plot, drag its legend entry", "Drop between other entries (a line marks the place). Dragging the legend elsewhere still moves it."),
            Entry::new("Move a plot to another layer or graph", "Select a plot, drag its curve or legend entry", "Drop onto another layer, another graph's canvas or its entry in the project panel. The plot keeps its style; Alt/Option copies it."),
            Entry::new("Reorder columns", "Drag column headers between other headers", "A line marks where they go. Formulas and plots keep working (they use the short names)."),
            Entry::new("Reorder workbooks and graphs", "Drag them in the project panel", "A line marks where the document goes; open tabs keep showing the same documents."),
            Entry::new("Move cells", "Drag the border of a selected cell block", "Drop the block anywhere in the same worksheet; the cells left behind become empty. Alt/Option copies. Formula columns cannot receive cells."),
        ],
    });

    out.push(Section {
        title: "Writing notes".into(),
        intro: "Click a block to edit its Markdown. Escape or a click outside saves the edit as one undo step. Presentation view renders the note and keeps its links active.".into(),
        entries: vec![
            Entry::new("Blocks", "", "Use ## Heading, - item, 1. item, - [ ] task or > quotation. Indent nested items with spaces. Three backticks fence a code block. A row of --- cells below the header starts a pipe table."),
            Entry::new("Inline formatting", "", "Use **bold**, *italic*, ~~strikethrough~~ and backticks for code. Use $x^2$ inside a line or $$x^2$$ for a display equation. A backslash escapes a literal dollar sign, bracket or brace."),
            Entry::new("Appearance", "", "Write [result]{color=#c0392b bg=#fff3a0 size=1.4} for colour, highlight and a relative size. Put {align=center} or {align=right} on the line after a paragraph, heading or list item to align its wrapped lines."),
            Entry::new("Links", "Ctrl/⌘+K", "Type [[ to choose a document, or drag its project row or frame title onto the text. [[Book/Sheet|results]] displays results and opens the sheet. Use [website](https://example.org) for a web link."),
        ],
    });

    for menu in Menu::ALL {
        // In the order of the menu; a command with two places is listed under its main one.
        let entries = menu
            .items()
            .into_iter()
            .flat_map(|item| match item {
                MenuItem::Command(c) => vec![c],
                MenuItem::Submenu(_, cmds) => cmds,
                MenuItem::Separator => vec![],
            })
            .filter(|c| c.menu() == menu)
            .map(|c| Entry {
                title: c.label.trim_end_matches('…').to_owned(),
                key: shortcuts_text(c),
                body: {
                    let mut body = c.description.to_owned();
                    for arg in c.arguments {
                        body.push_str(&format!(" Argument `{}`: {}", arg.name, arg.help));
                    }
                    body
                },
                planned: match c.status {
                    Status::Ready => None,
                    Status::Planned(when) => Some(when.to_owned()),
                },
            })
            .collect();
        out.push(Section {
            title: format!("Commands: {}", menu.label()),
            intro: String::new(),
            entries,
        });
    }

    let mut formula_entries = vec![
        Entry::new(
            "Columns",
            "A, col(A), col(\"Long name\")",
            "A column of the same workbook by short name, or by long name in quotes.",
        ),
        Entry::new(
            "Other workbooks",
            "[Book2]Sheet1!col(B)",
            "A column of another workbook.",
        ),
        Entry::new(
            "Row number",
            "i",
            "1 for the first row, 2 for the second, …",
        ),
        Entry::new("Constants", "pi, e, 1e-3", "Numbers can use exponents."),
        Entry::new(
            "Operators",
            "+ - * / ^  < <= > >= == !=  && || !",
            "^ is power and binds tighter than a leading minus (-2^2 = -4). Comparisons give true/false, which count as 1/0 in arithmetic. Dates are seconds since 1970: date ± seconds gives a date, date − date gives seconds, and comparing dates gives true/false; other arithmetic with a date (*, sin, …) gives a plain number.",
        ),
        Entry::new(
            "Missing values",
            "NaN",
            "Empty cells are NaN. They stay NaN through arithmetic, comparisons with them are false, and statistics functions skip them.",
        ),
    ];
    formula_entries.extend(
        novaplot_expr::builtins()
            .iter()
            .map(|b| Entry::new(b.name, b.signature, b.doc)),
    );
    out.push(Section {
        title: "Column formulas".into(),
        intro: "Column → Set column values (Ctrl/⌘+Shift+F), or double-click a column header, computes \
                a column from a formula such as `sin(2*pi*A) * 1e3`. The column is recalculated \
                automatically when a column it uses changes, also across workbooks and through \
                chains of formulas. A formula cannot use its own result, directly or indirectly. \
                Removing the formula keeps the current values."
            .into(),
        entries: formula_entries,
    });

    out.push(Section {
        title: "Graph structure".into(),
        intro: "A graph is a tree of parts. Each part has the properties listed in the next \
                sections. In scripts, a part is addressed by its path, e.g. \
                `layer:0/axes/bottom/labels/font`."
            .into(),
        entries: vec![
            Entry::new("Graph", "", "page, title, layer:N, text:N"),
            Entry::new("Layer", "layer:N", "background, axes, legend, plot:N"),
            Entry::new("Axes", "layer:N/axes", "bottom, left, top, right"),
            Entry::new(
                "Axis",
                "…/axes/bottom",
                "line, major_ticks, minor_ticks, labels (font), title (font), grid (major, minor)",
            ),
            Entry::new("Plot", "layer:N/plot:N", "line, symbol, fill"),
            Entry::new("Legend", "layer:N/legend", "frame, background, font"),
        ],
    });

    for schema in novaplot_session::schema::all() {
        let list = |fields: &[novaplot_core::props::Essential]| {
            fields
                .iter()
                .map(|e| match e.parts().0 {
                    ".." => e.label.unwrap_or(e.path),
                    _ => e.path,
                })
                .collect::<Vec<_>>()
                .join(", ")
        };
        let mut entries = vec![Entry::new("Essentials", "", list(schema.essentials))];
        for variant in schema.variants {
            entries.push(Entry::new(
                "Essentials",
                variant.choices.join(" / "),
                list(variant.essentials),
            ));
        }
        entries.extend(schema.ordered_props().into_iter().map(prop_entry));
        out.push(Section {
            title: format!("Part: {}", schema.name),
            intro: join(schema.description, schema.details),
            entries,
        });
    }

    out.push(Section {
        title: "What's new".into(),
        intro: CHANGELOG
            .lines()
            .skip_while(|l| !l.starts_with("## "))
            .collect::<Vec<_>>()
            .join("\n"),
        entries: Vec::new(),
    });
    out
}

fn prop_entry(p: &PropSpec) -> Entry {
    Entry::new(
        p.label,
        p.key,
        format!(
            "{} ({}; section {})",
            join(p.help, p.details),
            p.kind.type_name(),
            p.section.map_or(p.group, |s| s.label())
        ),
    )
}

/// The short text and its details as one paragraph.
fn join(short: &str, details: &str) -> String {
    if details.is_empty() {
        short.to_owned()
    } else {
        format!("{short} {details}")
    }
}

/// The full help as Markdown (the content of `docs/HELP.md`).
pub fn markdown() -> String {
    let mut md = String::new();
    md.push_str("# Novaplot help\n\n");
    md.push_str("<!-- Generated by `NOVAPLOT_UPDATE_HELP=1 cargo test -p novaplot-gui help`. Do not edit by hand. -->\n\n");
    md.push_str(&format!("Version {}\n\n", env!("CARGO_PKG_VERSION")));
    for s in sections() {
        md.push_str(&format!("## {}\n\n", s.title));
        if !s.intro.is_empty() {
            md.push_str(&s.intro);
            md.push_str("\n\n");
        }
        if s.entries.is_empty() {
            continue;
        }
        md.push_str("| | Key | Description |\n|---|---|---|\n");
        // A `|` (also in code, e.g. the operator `||`) or a line break would end the cell.
        let cell = |s: &str| s.replace('|', "\\|").replace('\n', " ");
        for e in &s.entries {
            let key = if e.key.is_empty() {
                String::new()
            } else if e.key.contains('`') {
                // A key with a backtick (Ctrl/⌘+`) needs a longer fence and spaces.
                format!("`` {} ``", cell(&e.key))
            } else {
                format!("`{}`", cell(&e.key))
            };
            let planned = e
                .planned
                .as_ref()
                .map(|p| format!(" *Planned: {p}.*"))
                .unwrap_or_default();
            md.push_str(&format!(
                "| **{}** | {} | {}{} |\n",
                cell(&e.title),
                key,
                cell(&e.body),
                planned
            ));
        }
        md.push('\n');
    }
    md
}

/// What the help tab shows.
#[derive(Debug, Default, Clone, Copy, PartialEq, Eq)]
pub enum HelpMode {
    /// Commands, shortcuts, properties and what is new.
    #[default]
    Reference,
    /// The analysis guide.
    Guide,
}

/// In-app help page state.
#[derive(Debug, Default)]
pub struct HelpState {
    /// Search text.
    pub query: String,
    /// Section to scroll to and open next frame.
    pub jump_to: Option<String>,
    /// Reference or guide.
    pub mode: HelpMode,
    /// The guide view.
    pub guide: GuideState,
}

/// Shows the help page; returns what the user asked for in the guide.
pub fn show(ui: &mut Ui, state: &mut HelpState) -> Option<GuideEvent> {
    ui.horizontal(|ui| {
        ui.heading("Novaplot help");
        ui.label(RichText::new(format!("version {}", env!("CARGO_PKG_VERSION"))).weak());
        ui.add_space(16.0);
        ui.selectable_value(&mut state.mode, HelpMode::Reference, "Reference");
        ui.selectable_value(&mut state.mode, HelpMode::Guide, "Analysis guide");
    });
    if state.mode == HelpMode::Guide {
        ui.separator();
        return guide_view::show(ui, &mut state.guide);
    }
    ui.add(
        egui::TextEdit::singleline(&mut state.query)
            .hint_text(format!(
                "{IC_SEARCH} Search help: commands, shortcuts, properties, guide pages…"
            ))
            .desired_width(f32::INFINITY),
    );
    ui.separator();
    let q = state.query.to_lowercase();
    let jump = state.jump_to.take();
    let mut open_page = None;
    egui::ScrollArea::vertical()
        .auto_shrink([false, false])
        .show(ui, |ui| {
            if !q.is_empty() {
                let hits: Vec<(usize, String)> = state
                    .guide
                    .pages()
                    .iter()
                    .enumerate()
                    .filter(|(_, p)| p.matches(&q))
                    .map(|(i, p)| (i, format!("{} › {}", p.chapter, p.title)))
                    .collect();
                if !hits.is_empty() {
                    egui::CollapsingHeader::new(
                        RichText::new(format!("Analysis guide ({} pages)", hits.len())).strong(),
                    )
                    .open(Some(true))
                    .show(ui, |ui| {
                        for (i, title) in hits {
                            if ui.link(title).clicked() {
                                open_page = Some(i);
                            }
                        }
                    });
                }
            }
            for s in sections() {
                let hit = |e: &Entry| {
                    q.is_empty()
                        || e.title.to_lowercase().contains(&q)
                        || e.key.to_lowercase().contains(&q)
                        || e.body.to_lowercase().contains(&q)
                };
                let entries: Vec<&Entry> = s.entries.iter().filter(|e| hit(e)).collect();
                let section_hit =
                    s.title.to_lowercase().contains(&q) || s.intro.to_lowercase().contains(&q);
                if !q.is_empty() && entries.is_empty() && !section_hit {
                    continue;
                }
                let jump_here = jump.as_deref().is_some_and(|j| s.title.starts_with(j));
                let open = if !q.is_empty() || jump_here {
                    Some(true)
                } else {
                    None
                };
                let r = egui::CollapsingHeader::new(RichText::new(&s.title).strong())
                    .default_open(s.title == "Getting started")
                    .open(open)
                    .show(ui, |ui| {
                        if !s.intro.is_empty() {
                            ui.label(&s.intro);
                            ui.add_space(4.0);
                        }
                        egui::Grid::new(("help", &s.title))
                            .num_columns(3)
                            .striped(true)
                            .spacing([12.0, 4.0])
                            .show(ui, |ui| {
                                for e in entries {
                                    let title = RichText::new(&e.title).strong();
                                    ui.label(if e.planned.is_some() {
                                        title.weak()
                                    } else {
                                        title
                                    });
                                    ui.label(RichText::new(&e.key).monospace());
                                    ui.horizontal_wrapped(|ui| {
                                        ui.set_max_width(520.0);
                                        ui.label(&e.body);
                                        if let Some(p) = &e.planned {
                                            ui.label(
                                                RichText::new(format!("Planned: {p}"))
                                                    .italics()
                                                    .weak(),
                                            );
                                        }
                                    });
                                    ui.end_row();
                                }
                            });
                    });
                if jump_here {
                    r.header_response.scroll_to_me(Some(egui::Align::TOP));
                }
            }
        });
    if let Some(i) = open_page {
        state.guide.select(i);
        state.mode = HelpMode::Guide;
    }
    None
}

#[cfg(test)]
mod tests {
    use super::*;

    /// `docs/HELP.md` must match the generated help. Regenerate with
    /// `NOVAPLOT_UPDATE_HELP=1 cargo test -p novaplot-gui help`.
    #[test]
    fn help_doc_is_current() {
        let path = concat!(env!("CARGO_MANIFEST_DIR"), "/../../docs/HELP.md");
        let generated = markdown();
        if std::env::var_os("NOVAPLOT_UPDATE_HELP").is_some() {
            std::fs::write(path, &generated).unwrap();
            return;
        }
        let current = std::fs::read_to_string(path).unwrap_or_default();
        assert!(
            current == generated,
            "docs/HELP.md is out of date. Run: NOVAPLOT_UPDATE_HELP=1 cargo test -p novaplot-gui help"
        );
    }

    /// The operators entry explains the date arithmetic rules of `novaplot_expr::infer_type`.
    #[test]
    fn help_operators_explain_date_arithmetic() {
        let md = markdown();
        let line = md
            .lines()
            .find(|l| l.contains("**Operators**"))
            .expect("operators entry");
        for rule in ["date ± seconds gives a date", "date − date gives seconds"] {
            assert!(line.contains(rule), "{line}");
        }
    }

    /// Regression: the key of the formula operators (`&& || !`) split its table row into
    /// more columns. Every row of a help table has exactly three cells.
    #[test]
    fn help_tables_keep_three_columns() {
        for line in markdown().lines().filter(|l| l.starts_with("| **")) {
            let cells = line.replace("\\|", "").matches('|').count();
            assert_eq!(cells, 4, "{line}");
        }
    }

    #[test]
    fn help_covers_every_command_and_property() {
        let md = markdown();
        for c in crate::commands::COMMANDS {
            assert!(md.contains(c.description), "{} missing", c.id);
        }
        for s in novaplot_session::schema::all() {
            for p in s.props {
                assert!(
                    md.contains(&format!("`{}`", p.key)),
                    "{}.{} missing",
                    s.name,
                    p.key
                );
            }
        }
    }
}
