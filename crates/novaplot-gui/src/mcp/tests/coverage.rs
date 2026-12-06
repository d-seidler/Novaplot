//! Coverage: every command of the registry is reachable by AI clients, or is named here with
//! the reason it is not. A new command without MCP access fails `every_command_is_covered`.

use super::*;

/// How an AI client gets the effect of each command that does not run headless (not in
/// `MODEL_COMMANDS`): the name of the tool with the same effect, "attached" (it runs only
/// through `run_command` with the Novaplot window, `novaplot --mcp-attach`, because its effect
/// is window state), or "n/a: <reason>" (no use for an AI client; docs/design/mcp-coverage.md
/// §5).
const WINDOW_COMMANDS: &[(&str, &str)] = &[
    // Headless clients apply localized source edits through set_note_text.
    ("note.bold", "set_note_text"),
    ("note.italic", "set_note_text"),
    ("note.strike", "set_note_text"),
    ("note.code", "set_note_text"),
    ("note.heading_1", "set_note_text"),
    ("note.heading_2", "set_note_text"),
    ("note.heading_3", "set_note_text"),
    ("note.paragraph", "set_note_text"),
    ("note.bullets", "set_note_text"),
    ("note.numbers", "set_note_text"),
    ("note.checklist", "set_note_text"),
    ("note.quote", "set_note_text"),
    ("note.code_block", "set_note_text"),
    ("note.rule", "set_note_text"),
    ("note.inline_equation", "set_note_text"),
    ("note.display_equation", "set_note_text"),
    ("note.link", "set_note_text"),
    ("note.color", "set_note_text"),
    ("note.smaller", "set_note_text"),
    ("note.larger", "set_note_text"),
    ("note.size", "set_note_text"),
    ("note.highlight", "set_note_text"),
    ("note.clear", "set_note_text"),
    ("note.align_left", "set_note_text"),
    ("note.align_center", "set_note_text"),
    ("note.align_right", "set_note_text"),
    // File
    ("file.open", "open_project"),
    ("file.open_new_window", "n/a: one project per MCP server"),
    ("file.save", "save_project"),
    ("file.save_as", "save_project"),
    ("file.start", "list_examples"),
    ("file.new_from_template", "templates"),
    ("file.save_template", "templates"),
    ("file.import", "import_file"),
    ("file.import_again", "import_file"),
    ("file.export", "export_graph"),
    ("file.export_all", "export_all_graphs"),
    ("file.send_pptx", "send_to_office"),
    ("file.send_docx", "send_to_office"),
    ("file.export_data", "export_sheet"),
    ("file.quit", "n/a: quitting is the user's decision"),
    ("file.new_note", "create_note"),
    ("file.new_folder", "folders"),
    // Edit
    ("edit.move_to_folder", "document"),
    (
        "edit.copy_graph",
        "n/a: writes the user's clipboard; export_graph writes files",
    ),
    ("edit.copy_object", "copy_objects"),
    ("edit.paste_object", "copy_objects"),
    (
        "edit.copy_html",
        "n/a: writes the user's clipboard; get_workbook_data reads the table",
    ),
    ("edit.preferences", "set_preferences"),
    ("edit.select_curve_here", "get_object_tree"),
    // View: panels, tabs, zoom
    ("view.palette", "list_commands"),
    ("view.format", "set_properties"),
    ("view.properties", "get_properties"),
    ("view.project_panel", "n/a: screen layout of the user"),
    ("view.inspector", "n/a: screen layout of the user"),
    ("view.history_panel", "get_history"),
    (
        "view.results_panel",
        "n/a: each tool reply carries its results",
    ),
    ("view.console", "get_messages"),
    ("view.split", "attached"),
    ("view.mini_toolbar_reset", "attached"),
    ("view.mini_toolbar_dock", "set_preferences"),
    ("view.reset_layout", "n/a: screen layout of the user"),
    ("view.zoom_fit", "attached"),
    ("view.zoom_in", "attached"),
    ("view.zoom_out", "attached"),
    ("view.wheel_zooms_data", "set_preferences"),
    ("view.presentation", "window"),
    ("view.present_new_window", "window"),
    ("view.theme", "set_preferences"),
    (
        "view.data_reader",
        "n/a: pointer tool; get_workbook_data reads the values",
    ),
    (
        "view.cursors",
        "n/a: pointer tool; get_workbook_data reads the values",
    ),
    ("view.select_points", "select_rows"),
    ("view.close_tab", "n/a: tool pages of the user"),
    ("view.close_other_tabs", "n/a: tool pages of the user"),
    ("view.maximize_frame", "attached"),
    ("view.next_tab", "n/a: tool pages of the user"),
    ("view.back", "attached"),
    ("view.forward", "attached"),
    ("view.previous_tab", "n/a: tool pages of the user"),
    ("view.rename_tab", "document"),
    ("view.duplicate_tab", "document"),
    ("view.zoom_to_fit_all", "attached"),
    ("view.zoom_to_selection", "attached"),
    ("view.zoom_100", "attached"),
    ("view.minimap", "set_preferences"),
    // Canvas frames and windows
    ("view.cascade", "arrange_frames"),
    ("view.tile_horizontal", "arrange_frames"),
    ("view.tile_vertical", "arrange_frames"),
    ("view.arrange_by_type", "arrange_frames"),
    ("view.show_all_in_folder", "arrange_frames"),
    ("view.open_beside", "attached"),
    ("view.show_on_canvas", "attached"),
    ("view.maximise_in_folder", "attached"),
    ("view.align_frames_left", "arrange_frames"),
    ("view.align_frames_top", "arrange_frames"),
    ("view.distribute_frames_horizontally", "arrange_frames"),
    ("view.distribute_frames_vertically", "arrange_frames"),
    ("window.new", "window"),
    ("window.move_to_new", "window"),
    ("window.dock_back", "window"),
    ("window.minimize", "n/a: screen layout of the user"),
    ("window.next", "window"),
    ("window.close", "window"),
    // Documents and folders
    ("view.show_in_folder", "document"),
    ("view.remove_from_folder", "document"),
    ("view.unlink", "document"),
    ("view.go_to_home_folder", "window"),
    ("view.show_dependents", "get_properties"),
    ("graph.clone_with_data", "clone_with_data"),
    ("book.clone_with_data", "clone_with_data"),
    ("book.replace_source", "reload_workbook"),
    ("view.show_sources_here", "document"),
    ("plot.go_to_data", "get_properties"),
    ("column.show_plots", "get_properties"),
    ("view.focus_layer", "attached"),
    ("view.next_panel", "attached"),
    ("view.previous_panel", "attached"),
    ("view.show_whole_page", "attached"),
    ("view.emphasis", "attached"),
    // Worksheet
    ("column.set_values", "set_column_formula"),
    ("column.rename", "set_column_info"),
    ("column.delete", "delete_columns"),
    ("column.mask", "mask_cells"),
    ("column.unmask", "mask_cells"),
    (
        "rows.copy",
        "n/a: writes the user's clipboard; get_workbook_data reads the rows",
    ),
    ("rows.new_sheet", "select_rows"),
    // The clipboard part is n/a; clearing the cells is set_cells with null values.
    ("column.cut", "set_cells"),
    (
        "column.copy",
        "n/a: writes the user's clipboard; get_workbook_data reads the columns",
    ),
    (
        "column.copy_with_headers",
        "n/a: writes the user's clipboard; get_workbook_data reads the columns",
    ),
    (
        "column.copy_header_short_name",
        "n/a: writes the user's clipboard; get_overview lists the headers",
    ),
    (
        "column.copy_header_long_name",
        "n/a: writes the user's clipboard; get_overview lists the headers",
    ),
    (
        "column.copy_header_units",
        "n/a: writes the user's clipboard; get_overview lists the headers",
    ),
    (
        "column.copy_header_comments",
        "n/a: writes the user's clipboard; get_overview lists the headers",
    ),
    ("column.paste", "set_cells"),
    ("column.paste_values", "set_cells"),
    ("column.find", "get_workbook_data"),
    ("column.replace", "replace_cells"),
    (
        "column.go_to_row",
        "n/a: navigation; get_workbook_data reads any row",
    ),
    ("cell.edit", "set_cells"),
    ("cell.clear", "set_cells"),
    // Fill down is continue_cells with a one-row block.
    ("column.fill_down", "continue_cells"),
    ("column.fill_row_numbers", "fill_columns"),
    ("column.fill_linear", "fill_columns"),
    ("column.fill_uniform", "fill_columns"),
    ("column.fill_normal", "fill_columns"),
    ("column.role_x", "set_column_role"),
    ("column.role_y", "set_column_role"),
    ("column.role_z", "set_column_role"),
    ("column.role_x_err", "set_column_role"),
    ("column.role_y_err", "set_column_role"),
    ("column.role_label", "set_column_role"),
    ("column.role_group", "set_column_role"),
    ("column.role_ignore", "set_column_role"),
    // Rows: insert_rows / delete_rows; whole columns: insert_columns / delete_columns.
    ("column.insert_cells", "insert_columns"),
    ("column.delete_cells", "delete_rows"),
    ("column.select_rows", "select_rows"),
    ("column.select_columns", "select"),
    ("worksheet.sort_ascending", "sort_rows"),
    ("worksheet.sort_descending", "sort_rows"),
    ("worksheet.filter", "filter_rows"),
    ("worksheet.clear_filters", "filter_rows"),
    ("worksheet.stack", "reshape_sheet"),
    ("worksheet.unstack", "reshape_sheet"),
    ("worksheet.transpose", "reshape_sheet"),
    ("worksheet.pivot", "reshape_sheet"),
    ("worksheet.merge", "reshape_sheet"),
    ("worksheet.reduce_rows", "reshape_sheet"),
    ("worksheet.remove_duplicates", "reshape_sheet"),
    ("column.number_format", "set_properties"),
    ("column.set_digits", "set_properties"),
    ("column.convert_units", "convert_units"),
    ("column.hide", "set_properties"),
    ("column.show_all", "set_properties"),
    ("sheet.freeze_panes", "set_properties"),
    ("sheet.freeze_header_rows_only", "set_properties"),
    ("sheet.unfreeze_panes", "set_properties"),
    // Graph
    ("graph.add_plot", "add_plot"),
    (
        "annotate.select",
        "n/a: pointer tool mode; select picks parts by path",
    ),
    (
        "annotate.text",
        "n/a: pointer tool mode; add_annotation places it by coordinates",
    ),
    (
        "annotate.arrow",
        "n/a: pointer tool mode; add_annotation places it by coordinates",
    ),
    (
        "annotate.line",
        "n/a: pointer tool mode; add_annotation places it by coordinates",
    ),
    (
        "annotate.rectangle",
        "n/a: pointer tool mode; add_annotation places it by coordinates",
    ),
    (
        "annotate.ellipse",
        "n/a: pointer tool mode; add_annotation places it by coordinates",
    ),
    (
        "annotate.bracket",
        "n/a: pointer tool mode; add_annotation places it by coordinates",
    ),
    (
        "annotate.dimension",
        "n/a: pointer tool mode; add_dimension places it by coordinates",
    ),
    (
        "annotate.zoom",
        "n/a: pointer tool mode; set_properties sets axis ranges",
    ),
    (
        "annotate.pan",
        "n/a: pointer tool mode; set_properties sets axis ranges",
    ),
    ("plot.setup", "set_plot_data"),
    ("plot.smart", "create_graph"),
    ("plot.sheet_line", "create_graph"),
    ("plot.sheet_scatter", "create_graph"),
    ("plot.sheet_line_symbol", "create_graph"),
    ("plot.sheet_column", "create_graph"),
    ("plot.sheet_area", "create_graph"),
    ("plot.sheet_histogram", "create_graph"),
    ("plot.sheet_box", "create_graph"),
    ("plot.sheet_violin", "create_graph"),
    ("plot.sheet_strip", "create_graph"),
    ("plot.sheet_qq", "create_graph"),
    ("plot.sheet_ecdf", "create_graph"),
    ("plot.sheet_double_y", "create_graph"),
    ("plot.layer_contents", "add_columns_to_layer"),
    // Analysis
    ("analysis.fit", "fit_plot"),
    ("analysis.stats_columns", "column_statistics"),
    ("analysis.curve_statistics", "run_operation"),
    ("analysis.smooth", "smooth_column"),
    ("analysis.fit_workbench", "fit_workbench"),
    ("analysis.fit_evaluate", "evaluate_fit"),
    ("analysis.fit_copy_mcp", "attached"),
    ("analysis.change_parameters", "rerun_operation"),
    ("analysis.grid_xyz", "grid_xyz"),
    ("analysis.differentiate", "differentiate_column"),
    ("analysis.integrate", "integrate_column"),
    ("analysis.normalize", "normalize_column"),
    ("analysis.interpolate", "interpolate_columns"),
    ("statistics.hypothesis", "run_statistics"),
    ("statistics.anova", "run_statistics"),
    ("statistics.nonparametric", "run_statistics"),
    ("statistics.correlation", "run_statistics"),
    ("statistics.distribution", "run_statistics"),
    ("statistics.multivariate", "run_statistics"),
    ("statistics.survival", "run_statistics"),
    ("statistics.control_chart", "run_statistics"),
    ("statistics.capability", "run_statistics"),
    ("statistics.autocorrelation", "run_statistics"),
    ("statistics.arima", "run_statistics"),
    ("statistics.exp_smoothing", "run_statistics"),
    ("statistics.decomposition", "run_statistics"),
    ("statistics.unit_root", "run_statistics"),
    ("signal.fft", "run_signal"),
    ("signal.psd", "run_signal"),
    ("signal.filter", "run_signal"),
    ("signal.correlate", "run_signal"),
    ("signal.convolve", "run_signal"),
    ("signal.snr", "run_signal"),
    ("signal.spectrogram", "run_signal"),
    ("signal.cwt", "run_signal"),
    ("signal.wavelet_denoise", "run_signal"),
    ("signal.hilbert", "run_signal"),
    ("signal.lomb_scargle", "run_signal"),
    ("peaks.baseline", "run_peaks"),
    ("peaks.find", "run_peaks"),
    ("peaks.integrate", "run_peaks"),
    ("peaks.fit", "run_peaks"),
    ("xrd.peak_table", "run_operation"),
    ("xrd.strip_ka2", "run_operation"),
    ("xrd.size_strain", "run_operation"),
    ("xrd.lattice", "run_operation"),
    ("xrd.rocking", "run_operation"),
    ("xrd.reference_lines", "run_operation"),
    ("xrd.series", "run_operation"),
    ("xrd.pole_correct", "run_operation"),
    // The axis's show_as and wavelength properties.
    ("xrd.d_axis", "set_properties"),
    // Help
    ("help.contents", "get_help"),
    ("help.guide", "get_help"),
    (
        "help.save_guide_pdf",
        "n/a: documentation output for people; get_help serves the text",
    ),
    ("help.shortcuts", "get_preferences"),
    ("help.ai_access", "n/a: setup page for the user"),
    (
        "help.report",
        "n/a: reports are the user's own words and screenshot",
    ),
    (
        "help.check_updates",
        "n/a: a network request stays the user's decision",
    ),
    ("help.about", "n/a: the version is in the initialize reply"),
];

/// Tools the MCP coverage work added (docs/design/mcp-coverage.md §3): all are listed.
const NEW_TOOLS: &[&str] = &[
    "folders",
    "arrange_frames",
    "fit_workbench",
    "import_filters",
    "copy_objects",
    "get_messages",
    "templates",
    // Audit 2026-12-04.
    "insert_columns",
    "continue_cells",
];

/// Every command is a model command (runs headless), or has an entry in [`WINDOW_COMMANDS`]
/// that names an existing tool, "attached" or a reason; entries are not stale.
#[test]
fn every_command_is_covered() {
    let tools: Vec<String> = tool_list(true)
        .iter()
        .filter_map(|t| t["name"].as_str().map(str::to_owned))
        .collect();
    let mut missing = Vec::new();
    for c in COMMANDS {
        let entry = WINDOW_COMMANDS.iter().find(|(id, _)| *id == c.id);
        if MODEL_COMMANDS.contains(&c.id) {
            assert!(
                entry.is_none(),
                "{} runs headless: remove it from WINDOW_COMMANDS",
                c.id
            );
            continue;
        }
        match entry {
            None => missing.push(format!("    (\"{}\", \"\"),", c.id)),
            Some((id, how)) => assert!(
                *how == "attached"
                    || how.strip_prefix("n/a: ").is_some_and(|r| !r.is_empty())
                    || tools.iter().any(|t| t == how),
                "{id}: '{how}' is neither a tool, \"attached\" nor \"n/a: <reason>\""
            ),
        }
    }
    assert!(
        missing.is_empty(),
        "Commands without MCP access: run them headless (MODEL_COMMANDS) or add them to WINDOW_COMMANDS with the tool that has the same effect, \"attached\" or \"n/a: <reason>\":\n{}",
        missing.join("\n")
    );
    for (id, _) in WINDOW_COMMANDS {
        assert!(
            COMMANDS.iter().any(|c| c.id == *id),
            "WINDOW_COMMANDS names {id}, which is no command"
        );
    }
    for t in NEW_TOOLS {
        assert!(tools.iter().any(|n| n == t), "tools/list lacks {t}");
    }
}

/// Headless, no ready model command is refused for lack of the window and every other ready
/// command says it needs the window (list_commands, the same check run_command makes).
#[test]
fn headless_clients_see_which_commands_need_the_window() {
    let mut h = Headless(Session::new(Project::demo()));
    let (e, text) = tool(&mut h, "list_commands", json!({}));
    assert!(!e, "{text}");
    let list: Json = serde_json::from_str(&text).unwrap();
    let list = list.as_array().unwrap();
    assert_eq!(list.len(), COMMANDS.len());
    for c in list {
        let id = c["id"].as_str().unwrap();
        let model = MODEL_COMMANDS.contains(&id);
        assert_eq!(c["needs_window"], json!(!model), "{id}");
        if c["available"] != json!(true) {
            continue; // planned: says so instead
        }
        let reason = c["disabled_reason"].as_str().unwrap_or("");
        assert_eq!(
            reason.contains("needs the Novaplot window"),
            !model,
            "{id}: {reason}"
        );
    }
}
