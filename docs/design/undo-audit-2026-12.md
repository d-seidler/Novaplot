# Undo and redo interaction audit, December 2026

A project step restores the saved manifest, including stable document IDs, frames in each folder, masks, sheet display settings and analysis records. Column values live in separate Arrow entries. The round-trip fixtures compare those values as well. A count of 1 in the tables applies to a successful edit that changes the project. Choosing a tool, opening its dialog, previewing parameters, cancelling and copying to the clipboard normally count as 0. File replacement starts a new session history. Undo, Redo and a jump in the history panel replay existing entries.

## Commands

Menu items, toolbar buttons, shortcuts, palette entries and context-menu items dispatch the same command IDs. “Project on commit” counts the Apply, Enter or drop that accepts the edit. The test column identifies an entry-point fixture or a fixture for the shared model operation. MCP in this column identifies the equivalent protocol route. Registry-only evidence checks availability. A project comparison in the GUI command and MCP test helpers replays edits made by their existing fixtures in an independent session. The canvas gesture tests also replay through the window.

| Command ID | Kind | Steps before | Steps after | Test or shared operation fixture |
| --- | --- | --- | --- | --- |
| `file.new` | Project | 1 | 1 | undo_commands::model_commands_round_trip |
| `file.open` | File / session | 0 | 0 | project_file::save_and_load_files |
| `file.open_new_window` | File / session | 0 | 0 | window::commands_enabled_without_documents_do_not_need_one |
| `file.save` | File / session | 0 | 0 | undo_commands::saved_session_keeps_history_and_reopening_starts_a_new_one |
| `file.save_as` | File / session | 0 | 0 | undo_commands::saved_session_keeps_history_and_reopening_starts_a_new_one |
| `file.start` | File / session | 0 | 0 | start_screen::demo_and_guide_buttons |
| `file.new_from_template` | File / session | 0 | 0 | start_screen::save_as_template_and_start_from_it |
| `file.save_template` | File / session | 0 | 0 | start_screen::save_as_template_and_start_from_it |
| `file.import` | Project on commit | 1 | 1 | MCP import_file → date_cells::date_cells_are_readable |
| `file.import_again` | Project on commit | 1 | 1 | MCP import_file → date_cells::date_cells_are_readable |
| `file.export` | File / session | 0 | 0 | preferences_more::export_dialog_starts_with_the_preferred_format_and_dpi |
| `file.export_all` | File / session | 0 | 0 | explorer_selection::selected_documents_duplicate_move_and_delete_together |
| `file.send_pptx` | File / session | 0 | 0 | registry / every_command_is_covered |
| `file.send_docx` | File / session | 0 | 0 | registry / every_command_is_covered |
| `file.export_data` | File / session | 0 | 0 | toolbar_labels::toolbar_has_import_export_and_fit |
| `file.quit` | File / session | 0 | 0 | window::commands_enabled_without_documents_do_not_need_one |
| `edit.undo` | History | Replay | Replay | unit_conversion::convert_minutes_to_seconds_in_the_number_format_popup |
| `edit.redo` | History | Replay | Replay | reload::reload_reads_new_values_and_updates_formulas_and_operations |
| `edit.delete` | Project | 1 | 1 | undo_commands::model_commands_round_trip |
| `edit.duplicate` | Project | 1 | 1 | undo_commands::model_commands_round_trip |
| `edit.move_to_folder` | Project on commit | 1 | 1 | project::ai_moves_a_document_selection_in_one_step |
| `edit.copy_format` | View | 0 | 0 | selection::objects_of_another_type_are_skipped_and_format_is_pasted_to_all |
| `edit.paste_format` | Project | 1 | 1 | selection::objects_of_another_type_are_skipped_and_format_is_pasted_to_all |
| `edit.copy_plot` | View | 0 | 0 | registry / every_command_is_covered |
| `edit.paste_plot` | Project | 1 | 1 | undo_commands::model_commands_round_trip |
| `edit.copy_graph` | View | 0 | 0 | toolbar_labels::toolbar_has_import_export_and_fit |
| `edit.copy_object` | View | 0 | 0 | selection::copy_paste_and_duplicate_act_on_all_selected_objects |
| `edit.paste_object` | Project | 1 | 1 | MCP copy_objects → context::copy_objects_between_graphs_is_one_undo_step |
| `edit.copy_html` | View | 0 | 0 | registry / every_command_is_covered |
| `edit.preferences` | View | 0 | 0 | sheet_freeze_first::preference_appears_on_preferences_page |
| `edit.select_parent` | View | 0 | 0 | selection::toggling_adds_removes_and_promotes |
| `edit.select_curve_here` | View | 0 | 0 | context_menu_opens_the_overlap_picker |
| `edit.select_same_kind` | View | 0 | 0 | selection::select_similar_kind_matches_plot_kinds_and_axis_titles_across_layers |
| `edit.select_same_style` | View | 0 | 0 | selection::select_similar_style_and_data_use_different_plot_matches |
| `edit.select_same_data` | View | 0 | 0 | selection::select_similar_style_and_data_use_different_plot_matches |
| `view.palette` | View | 0 | 0 | window::tiny_windows_do_not_panic |
| `view.format` | View | 0 | 0 | registry / every_command_is_covered |
| `view.properties` | View | 0 | 0 | registry / every_command_is_covered |
| `view.project_panel` | View | 0 | 0 | panels_in_windows::canvas_window_shows_its_own_inspector_and_explorer |
| `view.inspector` | View | 0 | 0 | registry / every_command_is_covered |
| `view.history_panel` | View | 0 | 0 | registry / every_command_is_covered |
| `view.results_panel` | View | 0 | 0 | graph_analysis::the_results_panel_shows_the_peak_table_and_copies_it |
| `view.console` | View | 0 | 0 | registry / every_command_is_covered |
| `view.split` | View | 0 | 0 | panels_in_windows::split_view_shows_two_folders_and_follows_the_clicked_page |
| `view.mini_toolbar_dock` | View | 0 | 0 | mini_toolbar_place::dock_above_graph_then_switch_off |
| `view.mini_toolbar_reset` | View | 0 | 0 | mini_toolbar_place::drag_remember_and_reset_curve_position |
| `view.reset_layout` | View | 0 | 0 | window_layout::reset_layout_restores_the_default |
| `view.zoom_fit` | View | 0 | 0 | sheet_gestures::zoom_commands_and_ctrl_wheel_change_the_sheet_text_size |
| `view.zoom_in` | View | 0 | 0 | sheet_gestures::zoom_commands_and_ctrl_wheel_change_the_sheet_text_size |
| `view.zoom_out` | View | 0 | 0 | sheet_gestures::zoom_commands_and_ctrl_wheel_change_the_sheet_text_size |
| `view.wheel_zooms_data` | View | 0 | 0 | prefs::commands_and_switches_write_the_preferences |
| `view.presentation` | View | 0 | 0 | registry / every_command_is_covered |
| `view.present_new_window` | View | 0 | 0 | present_window::present_in_new_window_is_borderless_fullscreen_and_main_stays_editable |
| `view.theme` | View | 0 | 0 | prefs::commands_and_switches_write_the_preferences |
| `view.data_reader` | View | 0 | 0 | linked_selection::the_data_reader_drags_a_point_box |
| `view.cursors` | View | 0 | 0 | present_window::presentation_keys_step_when_focused_and_esc_closes_window |
| `view.select_points` | View | 0 | 0 | linked_selection::a_box_around_points_selects_their_rows_and_their_menu_masks_them |
| `view.close_tab` | Project / tool page | 1 / 0 | 1 / 0 | tile_history::closing_the_stacked_tile_brings_the_earlier_ones_back |
| `view.close_other_tabs` | Project | 1 | 1 | tabs::title_bar_menu_closes_others_and_duplicates |
| `view.back` | View | 0 | 0 | navigation::raising_a_frame_and_opening_another_window_do_not_copy_or_add_places |
| `view.forward` | View | 0 | 0 | navigation::raising_a_frame_and_opening_another_window_do_not_copy_or_add_places |
| `view.next_tab` | View | 0 | 0 | step_frames::a_maximised_frame_steps_through_the_folder_like_slides |
| `view.previous_tab` | View | 0 | 0 | registry / every_command_is_covered |
| `view.rename_tab` | Project on commit | 1 | 1 | project_panel_edit::f2_renames_the_selected_entry_in_place |
| `view.duplicate_tab` | Project | 1 | 1 | tabs::title_bar_menu_closes_others_and_duplicates |
| `view.zoom_to_fit_all` | View | 0 | 0 | canvas_workspace::canvas_zooms_pans_and_fits |
| `view.zoom_to_selection` | View | 0 | 0 | canvas_overview::zoom_to_selection_fits_the_selected_frames_or_the_front_one |
| `view.zoom_100` | View | 0 | 0 | canvas_gestures::ctrl_wheel_and_pinch_over_a_graph_zoom_the_canvas |
| `view.minimap` | View | 0 | 0 | canvas_overview::the_minimap_is_switched_off_by_its_command |
| `view.cascade` | Project | 0 | 1 | undo_canvas::arrange_commands_round_trip |
| `graph.swap_panels` | Project | 1 | 1 | panel_swap::shift_drag_swaps_cells_and_a_drop_in_the_margin_moves_freely |
| `view.emphasis` | View | 0 | 0 | emphasis::e_emphasises_the_selected_plot_and_escape_ends_it |
| `view.maximise_in_folder` | View | 0 | 0 | panel_clicks::the_commands_act_on_the_selected_entry |
| `view.maximize_frame` | View | 0 | 0 | canvas_context_menus::maximize_frame_command_toggles |
| `view.show_on_canvas` | View | 0 | 0 | panel_clicks::a_double_click_shows_a_graph_of_another_folder_centred |
| `view.tile_horizontal` | Project | 0 | 1 | undo_canvas::arrange_commands_round_trip |
| `view.tile_vertical` | Project | 0 | 1 | undo_canvas::arrange_commands_round_trip |
| `view.arrange_by_type` | Project | 0 | 1 | undo_canvas::arrange_commands_round_trip |
| `view.show_all_in_folder` | Project | 1 | 1 | frames::close_is_one_undo_step_and_show_all_brings_frames_back |
| `view.open_beside` | View | 0 | 0 | canvas_tiles::open_beside_adds_the_selected_document_as_a_tile |
| `view.align_frames_left` | Project | 0 | 1 | undo_canvas::arrange_commands_round_trip |
| `view.align_frames_top` | Project | 0 | 1 | undo_canvas::arrange_commands_round_trip |
| `view.distribute_frames_horizontally` | Project | 0 | 1 | undo_canvas::arrange_commands_round_trip |
| `view.distribute_frames_vertically` | Project | 0 | 1 | undo_canvas::arrange_commands_round_trip |
| `window.new` | View | 0 | 0 | navigation::raising_a_frame_and_opening_another_window_do_not_copy_or_add_places |
| `window.move_to_new` | View | 0 | 0 | multi_window::document_window_shows_one_document_without_frame_commands |
| `window.dock_back` | View | 0 | 0 | tear_out::placeholder_focuses_the_window_and_docks_it_back |
| `window.minimize` | View | 0 | 0 | registry / every_command_is_covered |
| `window.next` | View | 0 | 0 | multi_window::close_and_next_window |
| `window.close` | View | 0 | 0 | multi_window::canvas_window_edits_the_shared_project |
| `view.show_in_folder` | Project | 1 | 1 | project::ai_shows_documents_in_other_folders |
| `view.remove_from_folder` | Project | 1 | 1 | project::ai_shows_documents_in_other_folders |
| `view.unlink` | Project | 1 | 1 | project::ai_unlinks_and_deletes_references |
| `view.go_to_home_folder` | View | 0 | 0 | references::commands_of_linked_copies |
| `view.show_dependents` | View | 0 | 0 | dependents::show_dependents_lists_users_across_folders |
| `view.show_sources_here` | Project | 1 | 1 | MCP document → context::show_sources_places_references_without_a_shown_folder |
| `plot.go_to_data` | View | 0 | 0 | explorer_selection::plot_row_go_to_data_selects_its_source_columns |
| `column.show_plots` | View | 0 | 0 | explorer_selection::column_search_menu_targets_the_matching_column |
| `view.focus_layer` | View | 0 | 0 | navigation::arrows_revisit_panels_and_a_new_jump_discards_forward |
| `view.next_panel` | View | 0 | 0 | focus_layer::focus_steps_through_panels_and_escape_restores_the_view |
| `view.previous_panel` | View | 0 | 0 | registry / every_command_is_covered |
| `view.show_whole_page` | View | 0 | 0 | focus_layer::whole_page_ends_the_focus_and_one_layer_has_no_panel |
| `column.set_values` | Project on commit | 1 | 1 | MCP set_column_formula → sheets::ai_can_use_column_formulas |
| `column.rename` | Project on commit | 1 | 1 | MCP set_column_info → worksheet_gestures::set_column_info_is_one_undo_step |
| `column.add` | Project | 1 | 1 | undo_commands::model_commands_round_trip |
| `column.delete` | Project | 1 | 1 | MCP delete_columns → sheets::column_roles_documents_and_project_check |
| `sheet.add` | Project | 1 | 1 | undo_commands::model_commands_round_trip |
| `sheet.duplicate` | Project | 1 | 1 | undo_commands::model_commands_round_trip |
| `sheet.copy` | View | 0 | 0 | registry / every_command_is_covered |
| `sheet.paste` | Project | 1 | 1 | undo_commands::model_commands_round_trip |
| `column.recalculate` | Project | 1 | 1 | formulas::statistics_broadcast_and_recalculate_command |
| `column.mask` | Project | 1 | 1 | MCP mask_cells → sheets::ai_can_mask_and_replace |
| `column.unmask` | Project | 1 | 1 | MCP mask_cells → sheets::ai_can_mask_and_replace |
| `rows.mask` | Project | 1 | 1 | undo_commands::model_commands_round_trip |
| `rows.unmask` | Project | 1 | 1 | undo_commands::model_commands_round_trip |
| `rows.copy` | View | 0 | 0 | linked_selection::a_box_around_points_selects_their_rows_and_their_menu_masks_them |
| `rows.new_sheet` | Project | 1 | 1 | MCP select_rows → worksheet_gestures::select_rows_new_sheet_copies_the_rows |
| `column.cut` | Project | 1 | 1 | MCP set_cells → sheets::ai_can_edit_cells_and_headers |
| `column.copy` | View | 0 | 0 | registry / every_command_is_covered |
| `column.copy_with_headers` | View | 0 | 0 | registry / every_command_is_covered |
| `column.copy_header_short_name` | View | 0 | 0 | registry / every_command_is_covered |
| `column.copy_header_long_name` | View | 0 | 0 | registry / every_command_is_covered |
| `column.copy_header_units` | View | 0 | 0 | registry / every_command_is_covered |
| `column.copy_header_comments` | View | 0 | 0 | registry / every_command_is_covered |
| `column.paste` | Project | 1 | 1 | MCP set_cells → sheets::ai_can_edit_cells_and_headers |
| `column.paste_values` | Project | 1 | 1 | MCP set_cells → sheets::ai_can_edit_cells_and_headers |
| `column.find` | View | 0 | 0 | window_layout::dialog_positions_survive_a_restart |
| `column.replace` | Project on commit | 1 | 1 | MCP replace_cells → sheets::ai_can_mask_and_replace |
| `column.go_to_row` | View | 0 | 0 | window::tiny_windows_do_not_panic |
| `cell.edit` | Project on commit | 1 | 1 | worksheet::undo_with_an_open_cell_editor_undoes_that_edit |
| `cell.clear` | Project | 1 | 1 | MCP set_cells → sheets::ai_can_edit_cells_and_headers |
| `column.fill_down` | Project | 1 | 1 | worksheet::worksheet_keys_fill_insert_delete_and_select |
| `column.fill_row_numbers` | Project | 1 | 1 | MCP fill_columns → graphs::ai_can_add_reference_lines_move_layers_and_fill_columns |
| `column.fill_linear` | Project | 1 | 1 | MCP fill_columns → graphs::ai_can_add_reference_lines_move_layers_and_fill_columns |
| `column.fill_uniform` | Project | 1 | 1 | MCP fill_columns → graphs::ai_can_add_reference_lines_move_layers_and_fill_columns |
| `column.fill_normal` | Project | 1 | 1 | MCP fill_columns → graphs::ai_can_add_reference_lines_move_layers_and_fill_columns |
| `column.role_x` | Project | 1 | 1 | undo_worksheet::worksheet_plots_and_roles_round_trip |
| `column.role_y` | Project | 1 | 1 | undo_worksheet::worksheet_plots_and_roles_round_trip |
| `column.role_z` | Project | 1 | 1 | undo_worksheet::worksheet_plots_and_roles_round_trip |
| `column.role_x_err` | Project | 1 | 1 | undo_worksheet::worksheet_plots_and_roles_round_trip |
| `column.role_y_err` | Project | 1 | 1 | undo_worksheet::worksheet_plots_and_roles_round_trip |
| `column.role_label` | Project | 1 | 1 | undo_worksheet::worksheet_plots_and_roles_round_trip |
| `column.role_group` | Project | 1 | 1 | undo_worksheet::worksheet_plots_and_roles_round_trip |
| `column.role_ignore` | Project | 1 | 1 | undo_worksheet::worksheet_plots_and_roles_round_trip |
| `column.insert_cells` | Project | 1 | 1 | worksheet_gestures::insert_columns_appends_by_default_and_is_one_undo_step |
| `column.delete_cells` | Project | 1 | 1 | MCP delete_rows → sheets::ai_can_insert_and_delete_rows |
| `column.select_rows` | View | 0 | 0 | registry / every_command_is_covered |
| `column.select_columns` | View | 0 | 0 | registry / every_command_is_covered |
| `worksheet.sort_ascending` | Project | 1 | 1 | MCP sort_rows → sheets::column_roles_documents_and_project_check |
| `worksheet.sort_descending` | Project | 1 | 1 | MCP sort_rows → sheets::column_roles_documents_and_project_check |
| `worksheet.filter` | Project on commit | 1 | 1 | MCP filter_rows → sheet_display::ai_can_filter_rows |
| `worksheet.clear_filters` | Project | 1 | 1 | MCP filter_rows → sheet_display::ai_can_filter_rows |
| `worksheet.stack` | Project on commit | 1 | 1 | MCP reshape_sheet → sheets::reshape_sheet_runs_every_operation |
| `worksheet.unstack` | Project on commit | 1 | 1 | MCP reshape_sheet → sheets::reshape_sheet_runs_every_operation |
| `worksheet.transpose` | Project on commit | 1 | 1 | MCP reshape_sheet → sheets::reshape_sheet_runs_every_operation |
| `worksheet.pivot` | Project on commit | 1 | 1 | MCP reshape_sheet → sheets::reshape_sheet_runs_every_operation |
| `worksheet.merge` | Project on commit | 1 | 1 | MCP reshape_sheet → sheets::reshape_sheet_runs_every_operation |
| `worksheet.reduce_rows` | Project on commit | 1 | 1 | MCP reshape_sheet → sheets::reshape_sheet_runs_every_operation |
| `worksheet.remove_duplicates` | Project on commit | 1 | 1 | MCP reshape_sheet → sheets::reshape_sheet_runs_every_operation |
| `column.number_format` | Project on commit | 1 | 1 | sheet_display::ai_can_read_and_set_the_display_of_a_column (sheet properties) |
| `column.set_digits` | Project on commit | 1 | 1 | sheet_display::display_digits_commands_each_keep_their_own_undo_step |
| `column.convert_units` | Project on commit | 1 | 1 | MCP convert_units → units::ai_converts_units_and_elapsed_time |
| `column.hide` | Project | 1 | 1 | sheet_display::ai_can_read_and_set_the_display_of_a_column (sheet properties) |
| `column.show_all` | Project | 1 | 1 | sheet_display::ai_can_read_and_set_the_display_of_a_column (sheet properties) |
| `sheet.freeze_panes` | Project | 1 | 1 | sheet_display::ai_can_read_and_set_the_display_of_a_column (sheet properties) |
| `sheet.freeze_header_rows_only` | Project | 1 | 1 | sheet_display::freeze_header_rows_only_scrolls_data |
| `sheet.unfreeze_panes` | Project | 1 | 1 | sheet_display::ai_can_read_and_set_the_display_of_a_column (sheet properties) |
| `graph.new` | Project | 1 | 1 | undo_commands::model_commands_round_trip |
| `graph.clone_with_data` | Project | 1 | 1 | MCP clone_with_data → clone_data::clone_with_data_clones_a_graph_or_a_sheet |
| `book.clone_with_data` | Project | 1 | 1 | MCP clone_with_data → clone_data::clone_with_data_clones_a_graph_or_a_sheet |
| `book.reload` | Project | 1 | 1 | reload::reload_reads_new_values_and_updates_formulas_and_operations |
| `book.replace_source` | Project | 1 | 1 | MCP reload_workbook → reload::reload_workbook_reloads_replaces_and_watches |
| `book.watch_source` | Project | 1 | 1 | reload::watched_file_is_reloaded_when_it_changes |
| `graph.new_workbook` | Project | 1 | 1 | undo_commands::model_commands_round_trip |
| `file.new_note` | Project | 1 | 1 | MCP create_note → project::ai_creates_and_edits_notes |
| `note.bold` | Editor draft | 0 until commit | 1 per edit | note_editor::format_selection_and_commit |
| `note.italic` | Editor draft | 0 until commit | 1 per edit | note_editor::format_selection_and_commit |
| `note.strike` | Editor draft | 0 until commit | 1 per edit | note_editor::format_selection_and_commit |
| `note.code` | Editor draft | 0 until commit | 1 per edit | note_editor::format_selection_and_commit |
| `note.heading_1` | Editor draft | 0 until commit | 1 per edit | note_editor::format_selection_and_commit |
| `note.heading_2` | Editor draft | 0 until commit | 1 per edit | note_editor::format_selection_and_commit |
| `note.heading_3` | Editor draft | 0 until commit | 1 per edit | note_editor::format_selection_and_commit |
| `note.paragraph` | Editor draft | 0 until commit | 1 per edit | note_editor::format_selection_and_commit |
| `note.bullets` | Editor draft | 0 until commit | 1 per edit | note_editor::format_selection_and_commit |
| `note.numbers` | Editor draft | 0 until commit | 1 per edit | note_editor::format_selection_and_commit |
| `note.checklist` | Editor draft | 0 until commit | 1 per edit | note_editor::format_selection_and_commit |
| `note.quote` | Editor draft | 0 until commit | 1 per edit | note_editor::format_selection_and_commit |
| `note.code_block` | Editor draft | 0 until commit | 1 per edit | note_editor::format_selection_and_commit |
| `note.rule` | Editor draft | 0 until commit | 1 per edit | note_editor::format_selection_and_commit |
| `note.inline_equation` | Editor draft | 0 until commit | 1 per edit | note_editor::format_selection_and_commit |
| `note.display_equation` | Editor draft | 0 until commit | 1 per edit | note_editor::format_selection_and_commit |
| `note.link` | Editor draft | 0 until commit | 1 per edit | note_editor::format_selection_and_commit |
| `note.color` | Editor draft | 0 until commit | 1 per edit | note_editor::format_selection_and_commit |
| `note.smaller` | Editor draft | 0 until commit | 1 per edit | note_editor::format_selection_and_commit |
| `note.larger` | Editor draft | 0 until commit | 1 per edit | note_editor::format_selection_and_commit |
| `note.size` | Editor draft | 0 until commit | 1 per edit | note_editor::format_selection_and_commit |
| `note.highlight` | Editor draft | 0 until commit | 1 per edit | note_editor::format_selection_and_commit |
| `note.clear` | Editor draft | 0 until commit | 1 per edit | note_editor::format_selection_and_commit |
| `note.align_left` | Editor draft | 0 until commit | 1 per edit | note_editor::format_selection_and_commit |
| `note.align_center` | Editor draft | 0 until commit | 1 per edit | note_editor::format_selection_and_commit |
| `note.align_right` | Editor draft | 0 until commit | 1 per edit | note_editor::format_selection_and_commit |
| `file.new_folder` | Project on commit | 1 | 1 | MCP folders → folders::new_rename_move_delete_each_one_undo_step |
| `graph.add_plot` | Project on commit | 1 | 1 | MCP add_plot → graphs::ai_can_create_an_empty_graph |
| `graph.add_layer` | Project | 1 | 1 | undo_commands::model_commands_round_trip |
| `plot.add_inset` | Project | 1 | 1 | undo_commands::model_commands_round_trip |
| `plot.find_pole` | Project | 1 | 1 | guide::menu_tools_leave_their_result |
| `graph.add_right_y` | Project | 1 | 1 | undo_commands::model_commands_round_trip |
| `graph.add_panel` | Project | 1 | 1 | undo_commands::model_commands_round_trip |
| `graph.stack_panels` | Project | 1 | 1 | undo_commands::model_commands_round_trip |
| `graph.fit_layers` | Project | 1 | 1 | undo_commands::model_commands_round_trip |
| `format.apply_style` | Project on commit | 1 | 1 | MCP apply_style → styles::ai_can_apply_and_keep_styles |
| `format.apply_style_all` | Project on commit | 1 | 1 | MCP apply_style → styles::ai_can_apply_and_keep_styles |
| `format.save_style` | Project on commit | 1 | 1 | MCP apply_style → styles::ai_can_apply_and_keep_styles |
| `format.delete_style` | Project on commit | 1 | 1 | MCP apply_style → styles::ai_can_apply_and_keep_styles |
| `format.scale_fonts` | Project on commit | 1 | 1 | MCP apply_style → styles::ai_can_apply_and_keep_styles |
| `format.scale_lines` | Project on commit | 1 | 1 | MCP apply_style → styles::ai_can_apply_and_keep_styles |
| `format.save_default_style` | View | 0 | 0 | styles::saved_default_style_reaches_new_graphs |
| `format.clear_default_style` | View | 0 | 0 | styles::saved_default_style_reaches_new_graphs |
| `format.follow_data` | Project | 1 | 1 | smart_labels::follow_the_data_restores_both_selected_labels |
| `graph.panels_2x1` | Project | 1 | 1 | undo_commands::model_commands_round_trip |
| `graph.panels_1x2` | Project | 1 | 1 | undo_commands::model_commands_round_trip |
| `graph.panels_2x2` | Project | 1 | 1 | undo_commands::model_commands_round_trip |
| `graph.panels_3x1` | Project | 1 | 1 | undo_commands::model_commands_round_trip |
| `axis.add_break` | Project | 1 | 1 | undo_commands::model_commands_round_trip |
| `axis.add_tick_row` | Project | 1 | 1 | undo_commands::model_commands_round_trip |
| `graph.add_text` | Project | 1 | 1 | undo_commands::model_commands_round_trip |
| `color_bar.auto` | Project | 1 | 1 | colour_bar::colour_scale_commands_edit_all_selected_bars_as_one_step |
| `color_bar.hide` | Project | 1 | 1 | colour_bar::colour_scale_commands_edit_all_selected_bars_as_one_step |
| `color_bar.log` | Project | 1 | 1 | colour_bar::colour_scale_commands_edit_all_selected_bars_as_one_step |
| `color_bar.reverse` | Project | 1 | 1 | colour_bar::colour_scale_commands_edit_all_selected_bars_as_one_step |
| `color_bar.ticks` | Project | 1 | 1 | colour_bar::colour_scale_commands_edit_all_selected_bars_as_one_step |
| `graph.legend` | Project | 1 | 1 | undo_commands::model_commands_round_trip |
| `graph.grid` | Project | 1 | 1 | undo_commands::model_commands_round_trip |
| `graph.rescale` | Project | 1 | 1 | undo_commands::model_commands_round_trip |
| `annotate.select` | View | 0 | 0 | presentation::presentation_refuses_drawing_tools |
| `annotate.text` | View | 0 | 0 | presentation::presentation_refuses_drawing_tools |
| `annotate.arrow` | View | 0 | 0 | presentation::presentation_refuses_drawing_tools |
| `annotate.line` | View | 0 | 0 | registry / every_command_is_covered |
| `annotate.rectangle` | View | 0 | 0 | presentation::presentation_refuses_drawing_tools |
| `annotate.ellipse` | View | 0 | 0 | registry / toolbar::draw_button_lists_the_tools_and_remembers_the_last_one |
| `annotate.bracket` | View | 0 | 0 | registry / every_command_is_covered |
| `annotate.dimension` | View | 0 | 0 | presentation::presentation_refuses_drawing_tools |
| `annotate.zoom` | View | 0 | 0 | presentation::presentation_tools_cursors_zoom_and_read_only_clicks |
| `graph.bring_to_front` | Project | 1 | 1 | undo_commands::selected_graph_parts_round_trip |
| `graph.send_to_back` | Project | 1 | 1 | undo_commands::selected_graph_parts_round_trip |
| `graph.bring_forward` | Project | 1 | 1 | undo_commands::selected_graph_parts_round_trip |
| `graph.send_backward` | Project | 1 | 1 | undo_commands::selected_graph_parts_round_trip |
| `graph.group` | Project | 1 | 1 | undo_commands::selected_graph_parts_round_trip |
| `graph.ungroup` | Project | 1 | 1 | undo_commands::selected_graph_parts_round_trip |
| `graph.align_left` | Project | 1 | 1 | undo_commands::selected_graph_parts_round_trip |
| `graph.align_center` | Project | 1 | 1 | undo_commands::selected_graph_parts_round_trip |
| `graph.align_right` | Project | 1 | 1 | undo_commands::selected_graph_parts_round_trip |
| `graph.align_top` | Project | 1 | 1 | undo_commands::selected_graph_parts_round_trip |
| `graph.align_middle` | Project | 1 | 1 | undo_commands::selected_graph_parts_round_trip |
| `graph.align_bottom` | Project | 1 | 1 | undo_commands::selected_graph_parts_round_trip |
| `graph.distribute_horizontally` | Project | 1 | 1 | undo_commands::selected_graph_parts_round_trip |
| `graph.distribute_vertically` | Project | 1 | 1 | undo_commands::selected_graph_parts_round_trip |
| `annotate.pan` | View | 0 | 0 | axis_drag::the_tools_choose_what_a_plain_drag_does |
| `plot.line` | Project | 1 | 1 | undo_commands::model_commands_round_trip |
| `plot.scatter` | Project | 1 | 1 | undo_commands::model_commands_round_trip |
| `plot.line_symbol` | Project | 1 | 1 | undo_commands::model_commands_round_trip |
| `plot.column` | Project | 1 | 1 | undo_commands::model_commands_round_trip |
| `plot.area` | Project | 1 | 1 | undo_commands::model_commands_round_trip |
| `plot.setup` | Project on commit | 1 | 1 | MCP set_plot_data → graphs::ai_plots_data_from_several_workbooks |
| `plot.smart` | Project | 1 | 1 | quick_plot::quick_plot_shortcut_draws_a_grid_as_heatmap_and_says_why |
| `plot.sheet_line` | Project | 1 | 1 | undo_worksheet::worksheet_plots_and_roles_round_trip |
| `plot.sheet_scatter` | Project | 1 | 1 | undo_worksheet::worksheet_plots_and_roles_round_trip |
| `plot.sheet_line_symbol` | Project | 1 | 1 | undo_worksheet::worksheet_plots_and_roles_round_trip |
| `plot.sheet_column` | Project | 1 | 1 | undo_worksheet::worksheet_plots_and_roles_round_trip |
| `plot.sheet_area` | Project | 1 | 1 | undo_worksheet::worksheet_plots_and_roles_round_trip |
| `plot.sheet_histogram` | Project | 1 | 1 | undo_worksheet::worksheet_plots_and_roles_round_trip |
| `plot.sheet_box` | Project | 1 | 1 | undo_worksheet::worksheet_plots_and_roles_round_trip |
| `plot.sheet_violin` | Project | 1 | 1 | undo_worksheet::worksheet_plots_and_roles_round_trip |
| `plot.sheet_strip` | Project | 1 | 1 | undo_worksheet::worksheet_plots_and_roles_round_trip |
| `plot.sheet_qq` | Project | 1 | 1 | undo_worksheet::worksheet_plots_and_roles_round_trip |
| `plot.sheet_ecdf` | Project | 1 | 1 | undo_worksheet::worksheet_plots_and_roles_round_trip |
| `plot.sheet_double_y` | Project | 1 | 1 | undo_worksheet::worksheet_plots_and_roles_round_trip |
| `plot.layer_contents` | Project on commit | 1 | 1 | MCP add_columns_to_layer → graphs::ai_can_rearrange_plots_columns_and_cells |
| `analysis.fit` | Project on commit | 1 | 1 | analysis::ai_can_fit_a_plot |
| `analysis.stats_columns` | Project | 1 | 1 | analysis::ai_can_compute_statistics_and_smooth |
| `analysis.curve_statistics` | Project on commit | 1 | 1 | MCP run_operation → graph_analysis::ai_runs_an_operation_on_an_x_range |
| `analysis.smooth` | Project on commit | 1 | 1 | MCP smooth_column → analysis::ai_can_compute_statistics_and_smooth |
| `analysis.fit_workbench` | View | 0 | 0 | fit_workbench::two_models_are_tried_in_the_tab_and_one_is_kept |
| `analysis.fit_evaluate` | Project on Run | 1 | 1 | fit_evaluate::workbench_evaluate_creates_a_linked_sheet |
| `analysis.fit_copy_mcp` | Clipboard | 0 | 0 | fit_evaluate::copied_row_arguments_can_replay_the_fit |
| `analysis.fit_copy_text` | View | 0 | 0 | fit_results::copy_commands_use_the_selection |
| `analysis.fit_copy_tsv` | View | 0 | 0 | fit_results::copy_commands_use_the_selection |
| `analysis.fit_copy_latex` | View | 0 | 0 | fit_results::copy_commands_use_the_selection |
| `analysis.fit_result_box` | Project | 1 | 1 | fit_results::result_box_is_one_undo_step_next_to_the_curve |
| `analysis.fit_layer` | Project on commit | 1 | 1 | fit_results::fit_layer_writes_one_row_per_plot |
| `analysis.fit_refit` | View | 0 | 0 | fit_results::refit_opens_the_workbench_with_the_fits_request |
| `analysis.change_parameters` | Project on commit | 1 | 1 | op_pane::change_parameters_replaces_the_result_in_place |
| `analysis.grid_xyz` | Project on commit | 1 | 1 | MCP grid_xyz → analysis::grid_xyz_writes_a_sheet_and_plots_it |
| `analysis.differentiate` | Project on commit | 1 | 1 | MCP differentiate_column → analysis::ai_can_do_column_math |
| `analysis.integrate` | Project on commit | 1 | 1 | MCP integrate_column → analysis::ai_can_do_column_math |
| `analysis.normalize` | Project on commit | 1 | 1 | MCP normalize_column → analysis::ai_can_do_column_math |
| `analysis.interpolate` | Project on commit | 1 | 1 | MCP interpolate_columns → analysis::ai_can_do_column_math |
| `statistics.hypothesis` | Project on commit | 1 | 1 | analysis::ai_can_run_statistics |
| `statistics.anova` | Project on commit | 1 | 1 | analysis::ai_can_run_statistics |
| `statistics.nonparametric` | Project on commit | 1 | 1 | analysis::ai_can_run_statistics |
| `statistics.correlation` | Project on commit | 1 | 1 | analysis::ai_can_run_statistics |
| `statistics.distribution` | Project on commit | 1 | 1 | analysis::ai_can_run_statistics |
| `statistics.multivariate` | Project on commit | 1 | 1 | analysis::ai_can_run_multivariate_roc_and_survival |
| `statistics.survival` | Project on commit | 1 | 1 | analysis::ai_can_run_multivariate_roc_and_survival |
| `statistics.control_chart` | Project on commit | 1 | 1 | analysis::ai_can_run_control_charts_and_capability |
| `statistics.capability` | Project on commit | 1 | 1 | analysis::ai_can_run_control_charts_and_capability |
| `statistics.autocorrelation` | Project on commit | 1 | 1 | analysis::ai_can_run_time_series_and_time_frequency_tools |
| `statistics.arima` | Project on commit | 1 | 1 | analysis::ai_can_run_time_series_and_time_frequency_tools |
| `statistics.exp_smoothing` | Project on commit | 1 | 1 | analysis::ai_can_run_time_series_and_time_frequency_tools |
| `statistics.decomposition` | Project on commit | 1 | 1 | analysis::ai_can_run_time_series_and_time_frequency_tools |
| `statistics.unit_root` | Project on commit | 1 | 1 | analysis::ai_can_run_time_series_and_time_frequency_tools |
| `signal.fft` | Project on commit | 1 | 1 | analysis::ai_can_run_signal_and_peaks |
| `signal.psd` | Project on commit | 1 | 1 | analysis::ai_can_run_signal_and_peaks |
| `signal.filter` | Project on commit | 1 | 1 | analysis::ai_can_run_signal_and_peaks |
| `signal.correlate` | Project on commit | 1 | 1 | analysis::ai_can_run_signal_and_peaks |
| `signal.convolve` | Project on commit | 1 | 1 | analysis::ai_can_run_signal_and_peaks |
| `signal.snr` | Project on commit | 1 | 1 | analysis::ai_can_run_signal_and_peaks |
| `signal.spectrogram` | Project on commit | 1 | 1 | analysis::ai_can_run_time_series_and_time_frequency_tools |
| `signal.cwt` | Project on commit | 1 | 1 | analysis::ai_can_run_time_series_and_time_frequency_tools |
| `signal.wavelet_denoise` | Project on commit | 1 | 1 | analysis::ai_can_run_time_series_and_time_frequency_tools |
| `signal.hilbert` | Project on commit | 1 | 1 | analysis::ai_can_run_time_series_and_time_frequency_tools |
| `signal.lomb_scargle` | Project on commit | 1 | 1 | analysis::ai_can_run_time_series_and_time_frequency_tools |
| `peaks.baseline` | Project on commit | 1 | 1 | analysis::ai_can_run_signal_and_peaks |
| `peaks.find` | Project on commit | 1 | 1 | analysis::ai_can_run_signal_and_peaks |
| `peaks.integrate` | Project on commit | 1 | 1 | analysis::ai_can_run_signal_and_peaks |
| `peaks.fit` | Project on commit | 1 | 1 | analysis::ai_can_run_signal_and_peaks |
| `xrd.peak_table` | Project on commit | 1 | 1 | diffraction::run_operation_peak_table_on_an_imported_scan (shared operation pane) |
| `xrd.strip_ka2` | Project on commit | 1 | 1 | diffraction::run_operation_peak_table_on_an_imported_scan (shared operation pane) |
| `xrd.size_strain` | Project on commit | 1 | 1 | diffraction::run_operation_peak_table_on_an_imported_scan (shared operation pane) |
| `xrd.lattice` | Project on commit | 1 | 1 | diffraction::run_operation_peak_table_on_an_imported_scan (shared operation pane) |
| `xrd.rocking` | Project on commit | 1 | 1 | diffraction::run_operation_peak_table_on_an_imported_scan (shared operation pane) |
| `xrd.reference_lines` | Project on commit | 1 | 1 | diffraction::run_operation_peak_table_on_an_imported_scan (shared operation pane) |
| `xrd.series` | Project on commit | 1 | 1 | diffraction::run_operation_peak_table_on_an_imported_scan (shared operation pane) |
| `xrd.pole_correct` | Project on commit | 1 | 1 | pole_corrections::correct_pole_sheet_from_the_operation_pane (column and optional graph) |
| `xrd.d_axis` | Project on commit | 1 | 1 | diffraction::run_operation_peak_table_on_an_imported_scan |
| `help.contents` | View | 0 | 0 | registry / every_command_is_covered |
| `help.guide` | View | 0 | 0 | registry / every_command_is_covered |
| `help.save_guide_pdf` | View | 0 | 0 | window::commands_enabled_without_documents_do_not_need_one |
| `help.shortcuts` | View | 0 | 0 | registry / every_command_is_covered |
| `help.ai_access` | View | 0 | 0 | registry / every_command_is_covered |
| `help.report` | View | 0 | 0 | registry / every_command_is_covered |
| `help.check_updates` | View | 0 | 0 | update_check::check_for_updates_reads_the_manifest_and_reports_up_to_date |
| `help.about` | View | 0 | 0 | registry / every_command_is_covered |

## Gestures, panes and dialogs

| Interaction | Kind | Steps before | Steps after | Fixture |
| --- | --- | --- | --- | --- |
| Drag a single frame by its title | Project | 0 | 1 | undo_canvas::drag_and_resize_round_trip |
| Drag a frame corner or edge | Project | 0 | 1 | undo_canvas::drag_and_resize_round_trip |
| Drag selected frames together | Project | 0 | 1 | canvas_arrange::dragging_one_selected_title_bar_moves_all_selected_frames |
| Snap a frame or group on release | Project | 0 | 1 | canvas_snap, canvas_arrange |
| Minimise an open frame | View | 0 | 0 | canvas_workspace::minimise_keeps_the_title_bar_and_open_restores |
| Restore a minimised frame | View | 0 | 0 | canvas_workspace::minimise_keeps_the_title_bar_and_open_restores |
| Maximise selected tiles | View | 0 | 0 | canvas_gestures::maximise_acts_on_the_clicked_frame_or_the_selected_ones |
| Restore maximised tiles | View | 0 | 0 | canvas_gestures::maximise_acts_on_the_clicked_frame_or_the_selected_ones |
| Close one frame with × | Project | 1 | 1 | frame_undo |
| Close selected frames | Project | 1 | 1 | frame_undo |
| Reopen a closed frame | Project | 1 | 1 | frames::closing_a_frame_is_undoable |
| Raise or focus an open frame | View | 0 | 0 | step_frames, navigation |
| Step to next or previous open frame | View | 0 | 0 | step_frames, navigation |
| Rubber-band select frames | View | 0 | 0 | canvas_arrange |
| Shift-click to toggle a frame selection | View | 0 | 0 | canvas_arrange |
| Pan, pinch or zoom the workspace or overview | View | 0 | 0 | canvas_gestures, canvas_overview |
| Double-click empty canvas to create a workbook | Project | 1 | 1 | canvas_workspace::double_click_on_the_empty_canvas_makes_a_workbook |
| Drag document between folders | Project | 1 | 1 | explorer_folder_drag, references |
| Accept the import dialog for one or several files | Project | 1 | 1 | import_files, import_to_graph |
| Drop files that import immediately without a dialog | Project | 1 per file | 1 per file | jobs::import_runs_as_a_job |
| Drop columns onto empty canvas | Project | 1 | 1 | canvas_drops::header_to_empty_canvas_places_new_graph_at_pointer |
| Drop columns on graph background | Project | 1 | 1 | axis_drops, canvas_drops |
| Drop columns on bottom, left or right axis | Project | 1 | 1 | axis_drops, canvas_drops |
| Drop columns on curve | Project | 1 | 1 | axis_drops, canvas_drops |
| Drop columns on legend | Project | 1 | 1 | axis_drops, canvas_drops |
| Drop a workbook on a graph frame title | Project | 1 | 1 | canvas_drops::overview_graph_frame_accepts_a_workbook_on_its_title |
| Move a plot into another graph or layer | Project | 1 | 1 | canvas_drops::curve_drag_between_normal_frames_copies_with_alt_and_moves_without_it |
| Alt-drop to copy a plot into another graph or layer | Project | 1 | 1 | canvas_drops::curve_drag_between_normal_frames_copies_with_alt_and_moves_without_it |
| Drag a graph part | Project | merged | merged | graph_view::tests, axis_drag |
| Resize a layer by its handles | Project | merged | merged | graph_view::tests, axis_drag |
| Drag legend | Project | merged | merged | graph_view::tests::dragging_pans_the_layer_and_moves_the_legend |
| Drag the middle of an axis | Project | 1 | 1 | axis_drag |
| Drag the end of an axis | Project | 1 | 1 | axis_drag |
| Type an axis limit | Project | 1 | 1 | axis_drag |
| Pan data with the graph tool | Project | 1 | 1 | axis_drag, graph_view::tests |
| Wheel to change axis limits | Project | 1 | 1 | axis_drag, graph_view::tests |
| Zoom to a box in data coordinates | Project | 1 | 1 | axis_drag, graph_view::tests |
| Pan or zoom the page camera | View | 0 | 0 | maximised_graph_zoom |
| Draw annotation | Project | 1 | 1 | annotations, graph_view::tests |
| Drag an annotation endpoint | Project | merged | merged | graph_view::tests::dragging_moves_and_reshapes_the_selected_annotation |
| Move an annotation by its body | Project | merged | merged | graph_view::tests::dragging_moves_and_reshapes_the_selected_annotation |
| Resize an annotation by its handle | Project | merged | merged | graph_view::tests::dragging_moves_and_reshapes_the_selected_annotation |
| Format selected graph parts with the mini toolbar | Project | 1 | 1 | mini_toolbar::edits_all_selected_parts_at_once |
| Toggle the top and right axes with the mini toolbar | Project | 1 | 1 | mini_toolbar::frame_button_toggles_top_and_right_axes |
| Apply axis settings to both axes in the format popup | Project | 1 | 1 | graph::each_apply_to_both_axes_click_is_one_undo_step |
| Drag and snap graph text or move freely with Alt | Project | merged | merged | graph_snap |
| Double-click graph text and commit | Project | 1 | 1 | text_format, smart_labels |
| Double-click a plot name and commit | Project | 1 | 1 | text_format, smart_labels |
| Click graph part, box-select parts, select linked rows | View | 0 | 0 | select_box, linked_selection |
| Hover, switch pointer tool, drag data reader or cursors | View | 0 | 0 | graph_view::tests |
| Add reference line from cursor | Project | 1 | 1 | graph_analysis |
| Drag panels to swap grid slots | Unimplemented | — | — | ROADMAP SI-10 |
| Edit worksheet cell | Project | 1 | 1 | worksheet::undo_with_an_open_cell_editor_undoes_that_edit |
| Paste rectangular worksheet values | Project | 1 | 1 | worksheet_followups, cells |
| Paste worksheet headers | Project | 1 | 1 | worksheet_followups, cells |
| Continue series with fill handle | Project | 1 | 1 | workbook_view::tests::dragging_the_fill_handle_continues_the_selection |
| Drag rows by their headers | Project | 1 | 1 | sheet_row_move |
| Drag column headers to reorder | Project | 1 | 1 | worksheet_gestures |
| Drag selected cell block | Project | 1 | 1 | cells, worksheet_gestures |
| Resize a column | Project | 1 | 1 | sheet_display::dragged_width_is_stored |
| Hide columns | Project | 1 | 1 | sheet_display::hide_and_show_columns |
| Click a marker to show hidden columns | Project | 1 | 1 | sheet_display::hide_and_show_columns |
| Rename a column | Project | 1 | 1 | sheet_inspector, sheets |
| Edit column long name | Project | 1 | 1 | sheet_inspector, sheets |
| Edit column units | Project | 1 | 1 | sheet_inspector, sheets |
| Edit column comments | Project | 1 | 1 | sheet_inspector, sheets |
| Take back imported role guesses with the notification button | Project | 1 | 1 | role_guesses::imported_guesses_show_a_toast_whose_button_takes_them_back |
| Type formula in cell | Project | 1 | 1 | worksheet::formula_typed_into_a_cell_sets_the_column_or_shows_the_error |
| Select worksheet cells, rows or columns, scroll and zoom text | View | 0 | 0 | sheet_gestures |
| Edit inspector field or slider on selected parts | Project | merged | merged | selection, value_fields |
| Reset property to built-in | Project | 1 | 1 | inspector_menu::reset_to_built_in_value_is_one_undo_step |
| Paste property value | Project | 1 | 1 | inspector_menu::copy_value_and_paste_it_on_another_plot |
| Apply property to all plots | Project | 1 | 1 | inspector_menu::apply_to_all_plots_of_the_layer |
| Copy property value | View / clipboard | 0 | 0 | inspector_menu |
| Copy property path | View / clipboard | 0 | 0 | inspector_menu |
| Explorer inline rename | Project | 1 | 1 | project_panel_edit::f2_renames_the_selected_entry_in_place |
| Explorer eye toggle | Project | 1 | 1 | project_panel_edit::eye_icons_hide_and_show_plots_without_selecting_them |
| Explorer document selection, search and navigation | View | 0 | 0 | explorer_selection, explorer_search |
| Move selected documents together | Project | 1 | 1 | explorer_selection, document_selection |
| Duplicate selected documents together | Project | 1 | 1 | explorer_selection, document_selection |
| Delete selected documents together | Project | 1 | 1 | explorer_selection, document_selection |
| Create folder | Project | 1 | 1 | folders, explorer_folder_drag |
| Rename folder | Project | 1 | 1 | folders, explorer_folder_drag |
| Move folder | Project | 1 | 1 | folders, explorer_folder_drag |
| Delete folder | Project | 1 | 1 | folders, explorer_folder_drag |
| Add a folder reference | Project | 1 | 1 | references |
| Remove a folder reference | Project | 1 | 1 | references |
| Unlink a folder copy | Project | 1 | 1 | references |
| Edit a note and commit by losing focus | Project | 1 | 1 | notes::a_click_edits_the_note_and_a_click_outside_commits_one_undo_step |
| Follow a note link | View / reopen | 0 / 1 | 0 / 1 | notes::a_link_opens_its_document |
| Apply Plot Setup | Project | 1 | 1 | plot_setup_ready, assign |
| Apply Layer Contents | Project | 1 | 1 | plot_setup_ready, assign |
| Analysis Apply including changing recorded parameters | Project | 1 | 1 | op_pane, record_deps |
| Apply statistics pane | Project | 1 | 1 | stats_pane, signal_pane, peaks_pane, math_pane |
| Apply signal pane | Project | 1 | 1 | stats_pane, signal_pane, peaks_pane, math_pane |
| Apply peaks pane | Project | 1 | 1 | stats_pane, signal_pane, peaks_pane, math_pane |
| Apply column maths pane | Project | 1 | 1 | stats_pane, signal_pane, peaks_pane, math_pane |
| Background job finishes and applies its result | Project | 1 | 1 | jobs::tests::results_are_applied_as_one_step |
| Cancel job or discard stale result | View / job | 0 | 0 | jobs::tests::cancelled_and_stale_jobs_change_nothing |
| Fit dialog Apply, including background fit | Project | 1 | 1 | fit_outputs, analysis_progress |
| Try fit, compare or change parameter bounds in workbench | View | 0 | 0 | fit_workbench |
| Drag a fit handle or range marker, or change point exclusions | Workbench | 0 | 1 per changed gesture | fit_on_graph |
| Keep fit in workbench | Project | 1 | 1 | fit_workbench::two_models_are_tried_in_the_tab_and_one_is_kept |
| Evaluate fit pane | Project on Run | 1 | 1 | fit_evaluate::workbench_evaluate_creates_a_linked_sheet |
| Refit with other settings | View, then Project on Keep | 0 then 1 | 0 then 1 | fit_record, fit_workbench |
| Accept worksheet reshape | Project | 1 | 1 | reshape_pane |
| Accept worksheet pivot | Project | 1 | 1 | reshape_pane |
| Accept worksheet merge | Project | 1 | 1 | reshape_pane |
| Accept worksheet replacement | Project | 1 | 1 | reshape_pane |
| Accept gridding and optional plot | Project | 1 | 1 | grid_pane |
| Apply style to one graph | Project | 1 | 1 | graph_styles |
| Choose a preset directly from the Styles menu | Project | 1 | 1 | graph_styles::preset_from_the_styles_menu |
| Edit a graph's presentation number in the canvas inspector | Project | 1 | 1 | canvas_mode::inspector_sets_the_presentation_order |
| Step a graph up or down in presentation order | Project | 1 | 1 | canvas_mode::inspector_sets_the_presentation_order |
| Clear presentation numbers and return to reading order | Project | 1 | 1 | canvas_mode::inspector_sets_the_presentation_order |
| Apply style to all graphs | Project | 1 | 1 | graph_styles |
| Save a named style in the project | Project | 1 | 1 | graph_styles |
| Delete a named project style | Project | 1 | 1 | graph_styles |
| Change preferences, user default style or shortcut | Preferences | 0 | 0 | prefs, preferences_more |
| Save, export, send to Office, save template | File | 0 | 0 | files, templates |
| Open saved project or create from template | Session replacement | fresh history | fresh history | project_file, templates |

## MCP tools

The count is for one tool call. A non-atomic batch explicitly requests a sequence of independent calls. Workbench setup, fit suggestions and trial fits leave the project alone. An attached window can reopen a hidden document while setting command context. A local file operation can affect the file name or session without adding an edit.

| Tool | Kind | Steps before | Steps after | Protocol fixture |
| --- | --- | --- | --- | --- |
| `get_overview` | Read | 0 | 0 | z_plots::z_column_given_as_y_becomes_z |
| `list_windows` | Read | 0 | 0 | folders::windows_follow_a_renamed_and_a_deleted_folder |
| `get_messages` | Read | 0 | 0 | context::context_rows_and_doc_without_window |
| `window` | View / reopen | 0 / 1 | 0 / 1 | context::context_rows_and_doc_without_window |
| `move_frame` | View / project | 0 geometry, 1 close/show | 1 edit, 0 navigation | undo_tools::frame_call_validates_before_placing_or_moving_any_frame |
| `create_note` | Project | 1 | 1 | project::ai_creates_and_edits_notes |
| `set_note_text` | Project | 1 | 1 | project::ai_creates_and_edits_notes |
| `folders` | Project | 1 | 1 | folders::new_rename_move_delete_each_one_undo_step |
| `arrange_frames` | Project | 0 arrange, 1 close/show | 1 | frames::tile_fills_the_area_without_overlap |
| `templates` | File / session | 0 | 0 | templates::save_list_and_start_from_a_template |
| `list_commands` | View / reopen | 0 / 1 | 0 / 1 | context::run_command_context_selects_parts_first |
| `run_batch` | Batch | 1 atomic, otherwise per edit | 1 atomic, otherwise per edit | protocol::batches_run_in_order_and_atomic_ones_roll_back |
| `run_command` | Dispatch | Command plus any reopened frames | 1 for an edit including its context, replay for Undo/Redo | window_context::run_command_with_context_columns_sets_their_role |
| `get_history` | Read | 0 | 0 | protocol::get_history_and_undo_to |
| `undo_to` | History | Replay | Replay | protocol::get_history_and_undo_to |
| `get_object_tree` | Read | 0 | 0 | graphs::page_position_lists_overlapping_layers_without_selecting |
| `get_properties` | Read | 0 | 0 | graphs::ai_can_build_and_style_a_graph |
| `set_properties` | Project | 1 per worksheet path | 1 | sheet_display::ai_can_read_and_set_the_display_of_a_column |
| `select` | View / reopen | 0 / 1 | 0 / 1 | context::select_workbook_chooses_the_sheet_of_column_add |
| `get_preferences` | Read | 0 | 0 | mini_toolbar::ai_can_switch_the_mini_toolbar_off |
| `set_preferences` | View | 0 | 0 | mini_toolbar::ai_can_switch_the_mini_toolbar_off |
| `get_schema` | Read | 0 | 0 | inventory_matches_the_registry_and_tool_schema |
| `get_workbook_data` | Read | 0 | 0 | date_cells::date_cells_are_readable |
| `create_workbook` | Project | 1 | 1 | z_plots::a_z_plot_without_z_is_reported |
| `set_column_formula` | Project | 1 | 1 | sheets::ai_can_use_column_formulas |
| `set_cells` | Project | 1 | 1 | sheets::ai_can_edit_cells_and_headers |
| `mask_cells` | Project | 1 | 1 | sheets::ai_can_mask_and_replace |
| `filter_rows` | Project | 1 | 1 | sheet_display::ai_can_filter_rows |
| `select_rows` | View / project | 0 / 1 | 0 / 1 | worksheet_gestures::select_rows_new_sheet_copies_the_rows |
| `move_rows` | Project | 1 | 1 | sheets::ai_can_move_rows |
| `insert_rows` | Project | 1 | 1 | sheets::ai_can_insert_and_delete_rows |
| `delete_rows` | Project | 1 | 1 | sheets::ai_can_insert_and_delete_rows |
| `insert_columns` | Project | 1 | 1 | worksheet_gestures::insert_columns_appends_by_default_and_is_one_undo_step |
| `continue_cells` | Project | 1 | 1 | worksheet_gestures::continue_cells_fills_down_and_right |
| `replace_cells` | Project | 1 | 1 | sheets::ai_can_mask_and_replace |
| `set_column_info` | Project | 1 | 1 | worksheet_gestures::set_column_info_is_one_undo_step |
| `convert_units` | Project | 1 | 1 | units::ai_converts_units_and_elapsed_time |
| `export_graph` | File / session | 0 | 0 | files::file_tools_refuse_relative_paths_and_silent_overwrites |
| `export_all_graphs` | File / session | 0 | 0 | files::export_tools_write_vector_formats_batches_office_and_data |
| `send_to_office` | File / session | 0 | 0 | files::export_tools_write_vector_formats_batches_office_and_data |
| `export_sheet` | File / session | 0 | 0 | files::export_tools_write_vector_formats_batches_office_and_data |
| `save_project` | File / session | 0 | 0 | files::ai_can_save_and_open_projects |
| `open_project` | File / session | 0 | 0 | files::ai_can_list_read_and_close_reports |
| `import_file` | Project | 1 | 1 | date_cells::date_cells_are_readable |
| `reload_workbook` | Project | 1 | 1 | reload::reload_workbook_reloads_replaces_and_watches |
| `preview_import` | Read | 0 | 0 | date_cells::date_cells_are_readable |
| `import_filters` | View | 0 | 0 | import_filters::filters_are_saved_listed_used_and_deleted |
| `create_graph` | Project | 1 | 1 | frames::create_graph_places_plots_at_canvas_origin_in_one_step |
| `set_plot_data` | Project | 1 | 1 | graphs::ai_plots_data_from_several_workbooks |
| `describe_designations` | Read | 0 | 0 | graphs::ai_plots_data_from_several_workbooks |
| `advise_plot` | Read | 0 | 0 | graphs::ai_gets_plot_advice_and_plots_with_kind_auto |
| `add_layer` | Project | 1 | 1 | graphs::ai_can_add_reference_lines_move_layers_and_fill_columns |
| `stack_panels` | Project | 1 | 1 | graphs::ai_can_build_double_y_panels_and_insets |
| `apply_style` | Project | 2 for combined scaling | 1 | graph_styles::ai_lists_deletes_and_scales_styles |
| `list_styles` | Read | 0 | 0 | graph_styles::ai_lists_deletes_and_scales_styles |
| `arrange_panels` | Project | 1 | 1 | graphs::ai_can_label_the_panels_of_a_grid |
| `swap_panels` | Project | 1 | 1 | graphs::ai_can_swap_grid_cells_without_reordering_layers |
| `move_layer` | Project | 1 | 1 | graphs::ai_can_add_reference_lines_move_layers_and_fill_columns |
| `add_axis_break` | Project | 1 | 1 | graphs::ai_can_arrange_panels_and_add_breaks_and_tick_rows |
| `add_tick_table_row` | Project | 1 | 1 | graphs::ai_can_arrange_panels_and_add_breaks_and_tick_rows |
| `add_reference_line` | Project | 1 | 1 | graphs::ai_can_add_reference_lines_move_layers_and_fill_columns |
| `add_annotation` | Project | 1 | 1 | context::run_command_context_selects_parts_first |
| `annotate_point` | Project | 1 | 1 | graphs::ai_can_annotate_graphs |
| `add_dimension` | Project | 1 | 1 | graphs::ai_can_annotate_graphs |
| `move_annotation` | Project | 1 | 1 | graphs::ai_can_move_and_edit_annotations |
| `replace_annotation` | Project | 1 | 1 | graphs::ai_can_move_and_edit_annotations |
| `add_plot` | Project | 1 | 1 | graphs::ai_can_create_an_empty_graph |
| `add_columns_to_layer` | Project | 1 | 1 | graphs::ai_can_rearrange_plots_columns_and_cells |
| `set_layer_x` | Project | 1 | 1 | graphs::ai_can_rearrange_plots_columns_and_cells |
| `move_plot` | Project | 1 | 1 | graphs::ai_can_rearrange_plots_columns_and_cells |
| `copy_objects` | Project / clipboard | 1 paste, 0 copy | 1 paste, 0 copy | context::copy_objects_between_graphs_is_one_undo_step |
| `move_columns` | Project | 1 | 1 | graphs::ai_can_rearrange_plots_columns_and_cells |
| `set_column_role` | Project | 1 | 1 | sheets::column_roles_documents_and_project_check |
| `delete_columns` | Project | 1 | 1 | sheets::column_roles_documents_and_project_check |
| `sort_rows` | Project | 1 | 1 | sheets::column_roles_documents_and_project_check |
| `fill_columns` | Project | 1 | 1 | graphs::ai_can_add_reference_lines_move_layers_and_fill_columns |
| `document` | Project | 1 | 1 | context::show_sources_places_references_without_a_shown_folder |
| `check_project` | Read | 0 | 0 | sheets::column_roles_documents_and_project_check |
| `add_sheet` | Project | 1 | 1 | graphs::ai_can_rearrange_plots_columns_and_cells |
| `rename_sheet` | Project | 1 | 1 | graphs::ai_can_rearrange_plots_columns_and_cells |
| `delete_sheet` | Project | 1 | 1 | graphs::ai_can_rearrange_plots_columns_and_cells |
| `duplicate_sheet` | Project | 1 | 1 | graphs::ai_can_rearrange_plots_columns_and_cells |
| `clone_with_data` | Project | 1 | 1 | clone_data::clone_with_data_clones_a_graph_or_a_sheet |
| `move_sheet` | Project | 1 | 1 | graphs::ai_can_rearrange_plots_columns_and_cells |
| `move_cells` | Project | 1 | 1 | graphs::ai_can_rearrange_plots_columns_and_cells |
| `list_fit_functions` | Read | 0 | 0 | fit_suggest::list_fit_functions_is_the_workbench_model_list |
| `define_fit_function` | Project | 1 | 1 | analysis::ai_can_define_and_fit_a_user_function |
| `fit_plot` | Project / preview | 1 keep, 0 try/suggest | 1 keep, 0 try/suggest | analysis::ai_tries_two_fits_and_keeps_the_better |
| `fit_workbench` | View / Workbench / Project | 1 keep, 0 preview and settings | 1 keep, 1 per changed handle or exclusion, 0 other settings and previews | fit_workbench::table_of_fits_is_read_and_changed, fit_types::workbench_keeps_a_smoothing_spline, fit_on_graph::drag_handle_and_toggle_points_edit_the_workbench |
| `evaluate_fit` | Project | 1 | 1 | fit_evaluate::evaluation_uses_the_workbench_row_and_follows_refits |
| `column_statistics` | Project | 1 | 1 | analysis::ai_can_compute_statistics_and_smooth |
| `run_statistics` | Project | 1 | 1 | analysis::ai_can_run_statistics |
| `run_signal` | Project | 1 | 1 | analysis::ai_can_run_signal_and_peaks |
| `run_peaks` | Project | 1 | 1 | peak_baselines::arpls_baseline_keeps_peak_heights |
| `reshape_sheet` | Project | 1 | 1 | sheets::reshape_sheet_runs_every_operation |
| `grid_xyz` | Project | 1 | 1 | analysis::grid_xyz_writes_a_sheet_and_plots_it |
| `list_operations` | Read | 0 | 0 | diffraction::run_operation_peak_table_on_an_imported_scan |
| `preview_operation` | Read | 0 | 0 | graph_analysis::ai_runs_an_operation_on_an_x_range |
| `run_operation` | Project | 1 | 1 | graph_analysis::ai_runs_an_operation_on_an_x_range |
| `rerun_operation` | Project | 1 | 1 | analysis::ai_runs_and_reruns_operations |
| `smooth_column` | Project | 1 | 1 | analysis::ai_can_compute_statistics_and_smooth |
| `differentiate_column` | Project | 1 | 1 | analysis::ai_can_do_column_math |
| `integrate_column` | Project | 1 | 1 | analysis::ai_can_do_column_math |
| `normalize_column` | Project | 1 | 1 | analysis::ai_can_do_column_math |
| `interpolate_columns` | Project | 1 | 1 | analysis::ai_can_do_column_math |
| `get_help` | Read | 0 | 0 | inventory_matches_the_registry_and_tool_schema |
| `list_examples` | Read | 0 | 0 | files::examples_list_and_open |
| `open_example` | Project | 1 | 1 | files::examples_list_and_open |
| `list_reports` | Read | 0 | 0 | report_create::ai_creates_a_report_and_reads_it_back |
| `read_report` | Read | 0 | 0 | report_create::ai_creates_a_report_and_reads_it_back |
| `create_report` | File / session | 0 | 0 | report_create::ai_creates_a_report_and_reads_it_back |
| `send_report` | External effect | 0 | 0 | report_send::disabled_sender_returns_an_error_with_the_saved_report |
| `set_report_status` | File / session | 0 | 0 | files::ai_can_list_read_and_close_reports |
| `screenshot` | Read | 0 | 0 | windows::window_argument_routes_shown_folder_commands_and_screenshots |

## Findings for the history design

- Canvas geometry previously bypassed history and undo copied current frame rectangles over restored snapshots. A single drag now commits on release. Group drags, arrangements and MCP rectangle/state/raise combinations take a snapshot before placement or mutation. Invalid coordinates and states are parsed before editing.
- Worksheet MCP property changes previously recorded a step for each distinct object path. One call can set column formats and sheet properties together. Their shared group restores every edited path on failure.
- Ordinary selection, hover, graph page camera, canvas zoom/pan, focus, worksheet scroll and fit previews are view state. Raising, minimising and maximising an open frame are navigation too, although the project file stores frame state and z order. Replaying a project edit also restores the navigation state in its snapshot. A data-axis pan edits stored limits. Opening an unplaced folder materialises default frame rectangles without a history entry.
- History keeps up to 500 snapshots and estimates a 1 GiB limit for retained column chunks. Sorting or replacing a million-row numeric column can retain about 8 MB of payload before masks, metadata and allocator overhead. Sorting a multi-column sheet or replacing a fit's report and curves can retain whole sets of columns. Graphs, notes and other non-column allocations are outside the chunk estimate. See the shared-chunk and repeated-sort tests in `novaplot-session/tests/file_io.rs`.
- Merge keys coalesce adjacent edits within 1.2 seconds. The GUI starts a fresh merge on a primary press and extends it while the pointer is held, so pausing in a graph or inspector drag preserves the step. Graph drags now pass their action label through to the session. Frame dragging buffers rectangles until release. Selection and row selection are session fields. A step keeps the active graph and graph part selection along with the project.
- Scaling fonts and lines together through MCP previously produced two steps. The combined call now commits under “Scale fonts and line widths”.
- A failed group used to roll back the project after its first member had already discarded redo. Nested groups now request their checkpoint from the enclosing group. Only the successful outer edit records a step. See `undo_commands::rejected_group_preserves_the_existing_redo_branch`.
- Restoring a deleted hidden document used to reopen it during GUI tab synchronisation. The GUI retains its restored closed state and its redo entry. See `undo_canvas::undo_restores_a_deleted_hidden_graph_without_reopening_it`.
- An attached MCP command can open its target worksheet before changing a selected column. The command groups this visibility change with the edit. Context-only calls can still record a Show frame step. File replacement and history replay keep their session semantics.
- The background tests exercise successful application, cancellation and stale results. Simultaneous completions routed to different GUI folders lack a manifest round-trip fixture.
- Multi-file drops that bypass the import dialog submit an independent, cancellable job for each file. A single drop can therefore create several history entries. Changing the batch boundary would also change when individual successful files become available and how cancellation works.
- Undo clears the merge key. A subsequent project edit discards redo. Saving keeps the in-memory history. Opening a file loads only the project and starts with empty stacks.
- The inventory guard compares command IDs and tool names in both directions. The protocol and command fixtures check the count and replay when an invocation edits the model. An operation fixture demonstrates the shared implementation; it does not exercise every menu placement, OS dialog or combination of arguments. Gesture suites cited above include focused field or event assertions as well as end-to-end replay tests.
