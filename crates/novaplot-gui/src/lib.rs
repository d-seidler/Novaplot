//! egui desktop application.
//!
//! - [`commands`]: every user action with label, tooltip, shortcut and status. Menus, toolbar,
//!   hotkeys, command palette and help are generated from it.
//! - [`inspector`]: object tree and property editor generated from the plot model's schemas.
//! - [`graph_view`]: interactive graph canvas with click-to-select for every part.
//! - [`cursor`]: data reader and cursors A/B with a read-out (view state).
//! - [`annotate`]: drawing tools for annotations (snapping, Shift constraints, new shapes).
//! - [`fit_view`]: docked workbench for single, global and surface fits.
//! - [`op_forms`]: own option forms of operations in the operation pane (interpolation,
//!   reshaping, the second signal of correlation and convolution, the analyses of the
//!   Statistics menu in [`op_forms::stats`]).
//! - [`import_dialog`]: import wizard for delimited text with a live preview.
//! - [`export_dialog`]: graph export (formats, size, DPI), batch export, Send to
//!   PowerPoint/Word and sheet export.
//! - [`availability`]: when a command can run and why not (shared by the window and MCP).
//! - [`prefs_view`]: the preferences page.
//! - [`notices`]: error banner of dialogs and the toast over the document.
//! - [`format_popup`]: compact format popup for a graph part, opened by double-click.
//! - [`mini_toolbar`]: floating bar with the most used properties of the selected part.
//! - [`history_panel`]: the undo history as a list; a click jumps to that state.
//! - [`mcp`]: Model Context Protocol server giving AI clients full access.
//! - [`mcp_bridge`]: `--mcp-attach` bridge (works without the app, opens it on demand).
//! - [`mcp_register`]: registers the bridge with installed AI clients.
//! - [`dnd`]: drag and drop of columns, workbooks, graphs, plots and cells.
//! - [`help`]: help page generated from commands, schemas and the changelog (also written to
//!   `docs/HELP.md`).
//! - [`guide_view`]: the analysis guide in the help tab, with live figures and "Open example".

pub mod annotate;
pub mod app;
pub mod availability;
pub mod canvas_inspector;
mod command_form;
pub mod commands;
pub mod context_menu;
pub mod cursor;
pub mod dialog_keys;
pub mod dnd;
pub mod export_dialog;
pub mod find_dialog;
pub mod fit_panels;
pub mod fit_view;
pub mod format_popup;
pub mod formula_dialog;
pub mod gestures;
pub mod graph_view;
pub mod guide_view;
pub mod help;
pub mod history_panel;
pub mod icons;
pub mod import_dialog;
pub mod import_mat;
pub mod import_ras;
pub mod inspector;
pub mod inspector_menu;
pub mod mcp;
pub mod mcp_bridge;
pub mod mcp_register;
pub mod mini_toolbar;
pub mod notices;
pub mod op_forms;
pub mod op_host;
#[cfg(test)]
mod perf;
pub mod plot_setup;
pub mod prefs_view;
pub mod recovery;
pub mod report_dialog;
mod report_send;
pub mod results_panel;
pub mod sheet_inspector;
pub mod start_view;
pub mod style_menu;
pub mod symbol_picker;
pub mod system_open;
pub mod text_edit;
pub mod theme;
pub mod update_check;
pub mod value_fields;
pub mod workbook_view;

pub use app::NovaplotApp;
pub use app::push_os_open;
pub use novaplot_session::Project;

/// Opens the main window (importing `files`, if any) and runs until it is closed.
pub fn run(files: Vec<std::path::PathBuf>) -> eframe::Result {
    recovery::migrate_data_dir().map_err(|e| eframe::Error::AppCreation(Box::new(e)))?;
    let options = eframe::NativeOptions {
        viewport: egui::ViewportBuilder::default()
            .with_title("Novaplot")
            .with_inner_size([1400.0, 860.0])
            .with_min_inner_size([800.0, 500.0])
            .with_icon(NovaplotApp::app_icon().unwrap_or_default()),
        ..Default::default()
    };
    eframe::run_native(
        "Novaplot",
        options,
        Box::new(|cc| Ok(Box::new(NovaplotApp::new(cc, files)))),
    )
}
