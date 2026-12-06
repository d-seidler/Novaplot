# Inspector settings

The inventory records the sections in the original property editor, with script keys in display order. Child and list segments follow their owner's fields. The Essentials column gives the new order. A slash reaches a property on an existing child. Editing it uses the same path and undo history as editing the child directly.

Essentials stays open above the scrolling settings. Remaining fields follow Appearance, Data, Layout and Advanced, in declaration order within each section. Advanced starts folded. Search matches names, keys and help and temporarily expands matching sections. Section choices belong to window preferences. The field supplies its unit, and the label and editor carry the property's tooltip.

## Figure and annotations

| Object | Previous sections and fields | Essentials |
|---|---|---|
| Annotation (`Annotation`) | **General** visible, kind, z_order, clip<br>**Arrow** heads, head_style, head_size, bracket_size<br>**Parts** start, end, text, line, fill | kind, text/text, line/color, line/width, fill/color, visible |
| Annotation text (`AnnotationText`) | **General** text<br>**Parts** font, background, frame | text, font/size, font/color, font/bold, font/italic |
| Graph (`Graph`) | **General** name, presentation_order<br>**Parts** page, title, layer:N, text:N, shape:N | name, page/width, page/height, title/text |
| Layer (`Layer`) | **General** name, clip, isometric, coordinates<br>**Position** left, top, width, height<br>**Columns** bar_layout, bar_gap<br>**Links** y_side, link_area, link_x, link_y<br>**Parts** background, axes, polar, ternary, radar, smith, waterfall, three_d, legend, plot:N, ref:N | left, top, width, height, axes/top/visible, axes/bottom/grid/major/visible, coordinates |
| Legend (`Legend`) | **General** visible<br>**Position** position, offset_x, offset_y<br>**Layout** padding, sample_length<br>**Parts** frame, background, font | visible, position, font/size, font/color, font/bold, font/italic, background/color |
| Page (`Page`) | **General** width, height<br>**Parts** background | width, height, background/color |
| Point (`AnchorPoint`) | **General** coords, layer, x, y | coords, layer, x, y |
| Reference line (`ReferenceLine`) | **General** visible, axis, value, to, label<br>**Parts** line, fill, font | axis, value, to, label, line/color |
| Text (`TextLabel`) | **General** visible, text<br>**Position** x, y, rotation<br>**Parts** font | text, font/size, font/color, font/bold, font/italic |

## Coordinate systems

| Object | Previous sections and fields | Essentials |
|---|---|---|
| 3D axes (`ThreeDAxes`) | **Camera** azimuth, elevation, perspective, distance, zoom<br>**Box** depth_ratio, height_ratio, front_edges<br>**Ticks** tick_length, label_offset<br>**Parts** walls, frame, x, y, z | azimuth, elevation, zoom, perspective |
| 3D axis (`ThreeDAxis`) | **General** title<br>**Scale** min, max<br>**Ticks** ticks, minor_count<br>**Labels** labels_visible<br>**Parts** line, grid, font, title_font | min, max, title, ticks, labels_visible |
| Angle axis (`AngleAxis`) | **General** unit, start, direction<br>**Sector** sector_start, sector_end<br>**Ticks** major_increment, minor_count<br>**Labels** labels_visible, label_offset<br>**Parts** line, grid, major_ticks, minor_ticks, font, title | unit, start, direction, major_increment, title/text |
| Axes (`Axes`) | **Parts** bottom, left, top, right | bottom/visible, left/visible, top/visible, right/visible |
| Axis (`Axis`) | **General** visible, offset, color_from_plot<br>**Scale** scale, custom_forward, custom_inverse, linear_threshold, min, max, reverse, display_unit, show_as, wavelength, margin<br>**Ticks** major_increment, minor_count<br>**Parts** line, major_ticks, minor_ticks, labels, title, grid, break:N | min, max, scale, title/text, major_increment, minor_count, display_unit |
| Axis break (`AxisBreak`) | **General** visible, from, to, position, gap<br>**Marks** marks, mark_size | visible, from, to, gap |
| Axis title (`AxisTitle`) | **General** visible, text, follow_data, offset<br>**Parts** font | text, visible, font/size, font/color, font/bold, font/italic, follow_data |
| Grid (`Grid`) | **Parts** major, minor | major/visible, major/color, minor/visible, minor/color |
| Polar axes (`PolarAxes`) | **Parts** angle, radial | angle/unit, angle/start, radial/min, radial/max |
| Radar axes (`RadarAxes`) | **General** start, direction<br>**Scale** min, max, major_increment, polygon_grid<br>**Labels** labels_visible, label_offset, values_visible<br>**Parts** spokes, grid, font, value_font | min, max, major_increment, start, direction, labels_visible |
| Radial axis (`RadialAxis`) | **General** scale, min, max, inner_radius<br>**Ticks** major_increment, minor_count<br>**Labels** labels_visible, label_angle<br>**Parts** line, grid, major_ticks, minor_ticks, font, title | min, max, scale, major_increment, title/text |
| Smith chart (`SmithAxes`) | **General** data, reference<br>**Grid** values, labels_visible<br>**Parts** grid, frame, font | data, reference, values, labels_visible |
| Table row (`TickTableRow`) | **General** visible, book, column, title, digits<br>**Parts** font | visible, book, column, title |
| Ternary axes (`TernaryAxes`) | **General** total<br>**Ticks** divisions, minor_count, tick_length, label_offset<br>**Parts** x, y, z | total, divisions, minor_count |
| Ternary axis (`TernaryAxis`) | **General** title<br>**Labels** labels_visible<br>**Parts** line, grid, font, title_font | title, labels_visible, grid/major/visible |
| Tick labels (`TickLabels`) | **General** visible<br>**Format** format, decimals, prefix, suffix<br>**Position** rotation, offset<br>**Parts** font, row:N | visible, format, decimals, rotation, font/size |
| Tick marks (`Ticks`) | **General** visible, direction, length, width, color | visible, direction, length, color |
| Waterfall (`Waterfall`) | **General** enabled<br>**Offsets** unit, x_offset, y_offset, first_in_front<br>**Fill** fill_from_curve<br>**Colour** color_curves, colormap, reverse<br>**Parts** fill | enabled, x_offset, y_offset, fill_from_curve, color_curves |

## Plots and styles

| Object | Previous sections and fields | Essentials |
|---|---|---|
| 2D bins (`Bins2dStyle`) | **General** bins_x, bins_y, min_count<br>**Parts** edge | bins_x, bins_y, min_count |
| 3D (`SurfaceStyle`) | **General** color_by_z, shading<br>**Parts** mesh | color_by_z, shading, mesh/visible |
| Charts (`ChartStyle`) | **Pareto** sort_descending<br>**Bland–Altman** percent_difference, agreement_z, line_labels<br>**Forest** ratio, summary_row<br>**Raincloud** horizontal<br>**Marginal** marginal, marginal_size, marginal_bins<br>**2D KDE** kde_factor, kde_grid<br>**Parts** cumulative_line, mean_line, agreement_line, label_font, null_line | sort_descending, agreement_z, marginal, kde_factor |
| Colour bar (`ColorBar`) | **General** visible, position, title, width, ticks<br>**Parts** frame, font | visible, position, title, width, ticks |
| Contour (`ContourStyle`) | **Levels** levels, level_count, level_list<br>**Lines** lines, line_color<br>**Fill** fill<br>**Labels** labels, label_digits<br>**Heatmap** smoothing<br>**Parts** line, label_font | levels, level_count, lines, fill, labels |
| Data labels (`DataLabels`) | **General** visible, source, column, digits, position, offset<br>**Parts** font | visible, source, column, position, font/size |
| Drop lines (`DropLines`) | **Parts** vertical, horizontal | vertical/visible, horizontal/visible, vertical/color |
| Error bars (`ErrorBars`) | **General** visible, style, cap<br>**Data** source, y_column, y_minus_column, x_column<br>**Parts** line, fill | visible, y_column, x_column, style, cap |
| Fill (`FillStyle`) | **General** visible, color | color, visible |
| Font (`Font`) | **General** family, size, color, bold, italic, markup | family, size, color, bold, italic |
| Image (`ImageStyle`) | **General** source, smoothing, rgb_max<br>**File** file, x_min, x_max, y_min, y_max | source, smoothing, file |
| Line (`LineStyle`) | **General** visible, color, width, dash | color, width, dash, visible |
| Modifiers (`Modifiers`) | **Colour** color_column, colormap, levels, reverse, color_min, color_max<br>**Size** size_column, size_min, size_max<br>**Parts** color_bar | colormap, color_min, color_max, color_bar/visible, color_column, size_column |
| Pie (`PieStyle`) | **Slices** start, direction, hole, explode, explode_distance, other_threshold, other_label<br>**Labels** show_names, show_percent, show_values, label_position, label_offset, percent_decimals, value_digits<br>**Parts** edge, leader, font | start, direction, hole, explode, show_names, show_percent |
| Plot (`Plot`) | **General** name, follow_data, visible, kind, in_legend<br>**Data** source, x_source, x_column, y_column, z_column, open_column, high_column, low_column, u_column, v_column<br>**Columns** column_width<br>**Parts** line, symbol, fill, errors, drop_lines, labels, stat, modifiers, contour, pie, windrose, stock, image, vector, surface, bins2d, stem, chart, pole | line/color, line/width, line/dash, kind, name |
| Pole figure (`PoleStyle`) | **General** projection, chi_max, contours, threshold | projection, chi_max, contours, threshold |
| Statistics (`StatStyle`) | **Histogram** bins, bin_count, bin_width, bin_start, normalize, curve<br>**Box** whiskers, notch, outliers, show_mean, box_width<br>**Violin** bandwidth, bandwidth_adjust, inner, cut<br>**Ridgeline** ridge_overlap<br>**Strip** jitter, seed<br>**QQ / ECDF** reference_line, steps<br>**Parts** overlay, mean_symbol | bins, bin_count, whiskers, bandwidth, jitter |
| Stems (`StemStyle`) | **General** baseline<br>**Parts** guide | baseline, guide/visible, guide/color |
| Stock (`StockStyle`) | **General** rising, falling, hollow_rising, width, line_width | rising, falling, width, hollow_rising |
| Symbol (`Symbol`) | **General** visible, shape, size, fill, edge, edge_width | shape, size, fill, edge |
| Vectors (`VectorStyle`) | **General** mode<br>**Arrows** anchor, length_scale, head_size, line_width<br>**Colour** color, color_by_magnitude<br>**Streamlines** spacing, arrow_spacing | mode, length_scale, head_size, color, color_by_magnitude |
| Wind rose (`WindRoseStyle`) | **Bins** sectors, speed_bins, scale<br>**Bars** width, colormap<br>**Orientation** start, direction<br>**Labels** compass_labels, ring_labels<br>**Parts** edge, grid, frame, font | sectors, speed_bins, scale, colormap |

## Worksheet

| Object | Previous sections and fields | Essentials |
|---|---|---|
| Column (`ColumnMeta`) | **General** long_name, units, comments, role<br>**Parts** display | long_name, units, role, comments |
| Column display (`ColumnDisplay`) | **General** notation, digits, thousands, width, hidden | notation, digits, width, hidden |
| Sheet view (`SheetView`) | **General** freeze_headers_only, frozen_rows, frozen_columns | frozen_rows, frozen_columns, freeze_headers_only |

## Preferences and fitting

| Object | Previous sections and fields | Essentials |
|---|---|---|
| Exclusion rule (`ExclusionRule`) | **General** enabled, kind, threshold | enabled, kind, threshold |
| Fit comparison (`FitComparison`) | **General** name<br>**Parts** rule:N | name |
| Preferences (`Preferences`) | **Appearance** theme, accent, density, ui_scale, colored_icons, toolbar_labels, canvas_surround<br>**General** show_all_parts, length_unit, recent_colors, auto_register, updates, show_start_screen, explorer_columns, suggest_user_functions, currency_rates<br>**Graphs** wheel_zooms_data, fit_on_graph, fit_outlier_threshold, mini_toolbar, mini_toolbar_place, plain_drag, snap_graph_parts, recent_plot_types, graph_font, graph_font_size<br>**Notes** note_font_size<br>**Files** autosave_minutes, open_project_in, export_format, export_dpi<br>**Workspace** new_windows_maximized, frame_width, frame_height, show_minimap, snap_frames<br>**Interaction** guess_column_roles, hover_previews, plot_advice, next_step_hints, dismissed_hints<br>**Highlighting** link_hover, hover_delay_ms, selection_relatives, plot_links, dim_strength, keep_maximise_selection, attention_flash, reduced_motion, selection_color, related_color, emphasis_dims | theme, accent, density, ui_scale, length_unit, autosave_minutes |
| Solver (`FitControls`) | **General** max_iterations, ftol, xtol, gtol | max_iterations, ftol, xtol, gtol |

## Analysis options

| Object | Previous sections and fields | Essentials |
|---|---|---|
| ANOVA (`AnovaTestOptions`) | **General** indexed, alpha, conf_level, post_hoc, interactions, ss_type | indexed, alpha, post_hoc, interactions |
| ARIMA (`ArimaOptions`) | **General** p, d, q, seasonal_p, seasonal_d, seasonal_q, period, estimation, horizon, conf_level, alpha | p, d, q, period, horizon |
| Autocorrelation (`AutocorrelationOptions`) | **General** max_lag, conf_level, alpha | max_lag, conf_level, alpha |
| Control chart (`ControlChartOptions`) | **General** indexed, subgroup_size, phase_one, mean, sigma, rules | indexed, subgroup_size, phase_one, rules |
| Correlation (`CorrelationOptions`) | **General** method, alternative, conf_level, alpha | method, alternative, conf_level, alpha |
| Curve fit (`FitOptions`) | **General** function, mode, z_column, grid, contour, weighting, x_min, x_max, curve_plot, residuals, smoothing, center_scale, robust, band, band_level, band_simultaneous<br>**Parts** solver, comparison | function, mode, weighting, x_min, x_max, curve_plot, residuals |
| Differentiation (`DifferentiateOptions`) | **General** method, order, window, polynomial_order | method, order, window, polynomial_order |
| Distribution test (`DistributionOptions`) | **General** indexed, alpha, max_outliers, correct | indexed, alpha, max_outliers, correct |
| Evaluate fit (`EvaluationOptions`) | **General** kind, from, band | kind, from, band |
| Exponential smoothing (`ExpSmoothingOptions`) | **General** model, period, horizon, conf_level | model, period, horizon, conf_level |
| Filter (`FilterOptions`) | **General** kind, band, cutoff, cutoff2, order, design, zero_phase, taps, window | kind, band, cutoff, cutoff2, order |
| Grid XYZ data (`GridOptions`) | **General** method, nx, ny, x_min, x_max, y_min, y_max, mask_outside_hull, plot | method, nx, ny, mask_outside_hull, plot |
| Hilbert transform (`HilbertOptions`) | **General** plot | plot |
| Hypothesis test (`HypothesisOptions`) | **General** indexed, alternative, conf_level, alpha, null_value, sigma, sigma2, var_equal, levene_center, exposure, correct | alternative, null_value, conf_level, alpha, indexed |
| Integration (`IntegrateOptions`) | **General** method | method |
| Interpolation (`InterpolateOptions`) | **General** method, extrapolate | method, extrapolate |
| Kα2 stripping (`StripKa2Options`) | **General** wavelength, ratio | wavelength, ratio |
| Lattice parameters (`LatticeOptions`) | **General** hkl, first_l, hkl_list, material, a_ref, c_ref | hkl, hkl_list, material |
| Lomb–Scargle periodogram (`PeriodogramOptions`) | **General** f_min, f_max, n_freq, plot | f_min, f_max, n_freq, plot |
| Multivariate analysis (`MultivariateOptions`) | **General** matrix, k, seed, restarts, linkage, distance | matrix, k, linkage, distance |
| Nonparametric test (`NonparametricOptions`) | **General** indexed, alternative, conf_level, alpha, null_value, correct, p_adjust | alternative, null_value, conf_level, alpha, indexed |
| Normalization (`NormalizeOptions`) | **General** method, value | method, value |
| Peaks (`PeaksOptions`) | **General** baseline, lambda, p, poly_order, segments, anchors, anchor_window, prominence, height, min_width, distance, negative, limits, shape, background, plot | baseline, prominence, height, distance, shape |
| Pole figure corrections (`PoleOptions`) | **General** background, background_value, background_column, defocusing, curve_column, exponent, symmetry_fold, phi_radians, plot | background, defocusing, symmetry_fold, plot |
| Process capability (`CapabilityOptions`) | **General** indexed, subgroup_size, lsl, usl, target, conf_level | subgroup_size, lsl, usl, target |
| Reference lines (`ReferenceOptions`) | **General** file, text, wavelength, min_intensity, plot | file, text, wavelength, min_intensity, plot |
| Reshape (`ReshapeOptions`) | **General** kind, id_columns, variable, value, header, row_key, col_key, aggregate, right, left_key, right_key, join, reduce, rows, x, width, key_columns, keep | kind, id_columns, variable, value |
| ROC and survival (`SurvivalOptions`) | **General** positive, conf_level, alpha, ci_band | positive, conf_level, alpha, ci_band |
| Rocking curve (`RockingOptions`) | **General** two_theta, reflection, material, burgers | two_theta, reflection, material, burgers |
| Sample series (`SeriesOptions`) | **General** sources, sample_key, c, strain, size, fwhm, rocking_fwhm, tilt, area | sources, sample_key, c, strain |
| Seasonal decomposition (`DecompositionOptions`) | **General** decomposition, period | decomposition, period |
| Signal analysis (`SignalAnalysisOptions`) | **General** window, detrend, segment, scale, max_lag, remove_mean, mode, harmonics, overlap, scaling, db, wavelet, period_min, period_max, significance, wavelet_order, level, threshold, f_min, f_max, n_freq, plot | window, detrend, segment, scale |
| Size and strain (`SizeStrainOptions`) | **General** wavelength, k, breadth, instrument, u, v, w, standard, broadening | wavelength, k, breadth, instrument |
| Smoothing (`SmoothOptions`) | **General** method, window, order, fraction, sigma | method, window, order, fraction, sigma |
| Spectrogram (`StftOptions`) | **General** window, segment, overlap, scaling, db | window, segment, overlap, scaling, db |
| Statistics (`DescribeOptions`) | No adjustable parameters | No adjustable parameters |
| Unit-root tests (`UnitRootOptions`) | **General** kpss_null, alpha | kpss_null, alpha |
| Wavelet denoise (`DenoiseOptions`) | **General** wavelet_order, level, threshold, plot | wavelet_order, level, threshold, plot |
| Wavelet transform (`WaveletTransformOptions`) | **General** wavelet, period_min, period_max, significance | wavelet, period_min, period_max, significance |
| XRD peak table (`PeakTableOptions`) | **General** wavelength, method, strip_ka2, windows, prominence, window, reference_file, reference_text, tolerance | wavelength, method, prominence, window |

## Plot families

The plot and its Style tree node share the same first rows. Data offers error bars and data labels. Appearance offers drop lines. Previously Style showed the type chooser, column width where applicable, the grids of relevant parts in declaration order, then optional part buttons. The table gives paths relative to the plot.

| Plot type keys | Essentials |
|---|---|
| line | line/color, line/width, line/dash, kind, name |
| scatter, scatter3d | symbol/shape, symbol/size, symbol/fill, modifiers/color_column, kind, name |
| strip | symbol/shape, symbol/size, symbol/fill, stat/jitter, kind, name |
| qq | symbol/shape, symbol/size, symbol/fill, stat/reference_line, kind, name |
| line_symbol | line/color, line/width, line/dash, symbol/shape, kind, name |
| column | fill/color, column_width, kind, name |
| pareto | fill/color, column_width, chart/sort_descending, chart/cumulative_line/color, kind, name |
| area, radar | fill/color, line/color, line/width, kind, name |
| dot | symbol/shape, symbol/size, stem/guide/color, kind, name |
| lollipop | symbol/shape, symbol/size, stem/baseline, line/color, kind, name |
| histogram | stat/bins, stat/bin_count, stat/normalize, fill/color, kind, name |
| box | stat/whiskers, stat/notch, stat/outliers, fill/color, kind, name |
| violin | stat/bandwidth, stat/inner, fill/color, kind, name |
| raincloud | stat/bandwidth, stat/jitter, chart/horizontal, fill/color, kind, name |
| ridgeline | stat/bandwidth, stat/ridge_overlap, fill/color, kind, name |
| ecdf | stat/steps, line/color, line/width, kind, name |
| histogram2d, hexbin | modifiers/colormap, modifiers/color_min, modifiers/color_max, modifiers/color_bar/visible, bins2d/bins_x, bins2d/bins_y, kind, name |
| heatmap, contour | modifiers/colormap, modifiers/color_min, modifiers/color_max, modifiers/color_bar/visible, contour/levels, kind, name |
| kde2d | modifiers/colormap, modifiers/color_min, modifiers/color_max, modifiers/color_bar/visible, chart/kde_factor, kind, name |
| polar_map | modifiers/colormap, modifiers/color_min, modifiers/color_max, modifiers/color_bar/visible, pole/projection, kind, name |
| parallel | line/color, line/width, modifiers/color_column, kind, name |
| pie | pie/start, pie/direction, pie/show_names, pie/show_percent, kind, name |
| donut | pie/start, pie/hole, pie/show_names, pie/show_percent, kind, name |
| wind_rose | windrose/sectors, windrose/speed_bins, windrose/colormap, kind, name |
| ohlc, candlestick | stock/rising, stock/falling, stock/width, kind, name |
| image | image/source, image/smoothing, modifiers/colormap, modifiers/color_bar/visible, kind, name |
| vector, streamline | vector/mode, vector/length_scale, vector/color, vector/color_by_magnitude, kind, name |
| surface, wireframe, bars3d | surface/color_by_z, modifiers/colormap, surface/mesh/visible, surface/shading, kind, name |
| bland_altman | chart/percent_difference, chart/agreement_z, symbol/shape, kind, name |
| forest | low_column, high_column, modifiers/size_column, chart/ratio, kind, name |

## Documents and containers

Workbook detail follows the sheet cursor. Column metadata, column display and sheet view supply the editable settings. Note detail previously fell through to the active graph. Its essentials are the note name and Markdown content. Canvas frames previously offered the document list and presentation order. The selected frames now pin left, top, width and height above that list. With an empty selection the front frame supplies the fields. Insets use the layer schema. Axes, grid and drop-line containers expose child fields directly. Descriptive statistics has no configurable parameter.

## Remaining settings by section

Empty sections are omitted from the inspector. Plot variants promote the matching family paths from the part sections above. Objects with all fields pinned have no additional field rows.

| Object | Appearance | Data | Layout | Advanced |
|---|---|---|---|---|
| Ternary axes | tick_length, label_offset | — | — | — |
| Column display | thousands | — | — | — |
| Font | markup | — | — | — |
| Symbol | visible, edge_width | — | — | — |
| Waterfall | colormap, reverse | — | unit, first_in_front | — |
| Peaks | — | — | — | lambda, p, poly_order, segments, anchors, anchor_window, min_width, negative, limits, background, plot |
| Vectors | anchor, line_width, spacing, arrow_spacing | — | — | — |
| Filter | — | — | — | design, zero_phase, taps, window |
| Curve fit | — | — | — | z_column, grid, contour, smoothing, center_scale, robust, band, band_level, band_simultaneous |
| Signal analysis | — | — | — | max_lag, remove_mean, mode, harmonics, overlap, scaling, db, wavelet, period_min, period_max, significance, wavelet_order, level, threshold, f_min, f_max, n_freq, plot |
| Contour | line_color, smoothing | level_list | — | label_digits |
| Error bars | — | source, y_minus_column | — | — |
| Data labels | digits | — | offset | — |
| Modifiers | levels, reverse | size_min, size_max | — | — |
| Plot | visible, in_legend, column_width | follow_data, source, x_source, x_column, y_column, z_column, open_column, high_column, low_column, u_column, v_column | — | — |
| Legend | — | — | offset_x, offset_y, padding, sample_length | — |
| Reference line | visible | — | — | — |
| Layer | name | y_side | bar_layout, bar_gap | clip, isometric, link_area, link_x, link_y |
| Text | visible | — | x, y, rotation | — |
| Graph | — | — | presentation_order | — |
| Hypothesis test | — | — | — | sigma, sigma2, var_equal, levene_center, exposure, correct |
| ANOVA | — | — | — | conf_level, ss_type |
| Nonparametric test | — | — | — | correct, p_adjust |
| Multivariate analysis | — | — | — | seed, restarts |
| Radar axes | label_offset, values_visible | polygon_grid | — | — |
| Reshape | — | — | — | header, row_key, col_key, aggregate, right, left_key, right_key, join, reduce, rows, x, width, key_columns, keep |
| Grid XYZ data | — | — | — | x_min, x_max, y_min, y_max |
| Pie | explode_distance, other_threshold, other_label, show_values, label_position, label_offset, percent_decimals, value_digits | — | — | — |
| Pole figure corrections | — | — | — | background_value, background_column, curve_column, exponent, phi_radians |
| XRD peak table | — | — | — | strip_ka2, windows, reference_file, reference_text, tolerance |
| Size and strain | — | — | — | u, v, w, standard, broadening |
| Lattice parameters | — | — | — | first_l, a_ref, c_ref |
| Sample series | — | — | — | size, fwhm, rocking_fwhm, tilt, area |
| Control chart | — | — | — | mean, sigma |
| Process capability | — | — | — | indexed, conf_level |
| Stock | line_width | — | — | — |
| Preferences | colored_icons, show_all_parts, show_start_screen, wheel_zooms_data, fit_on_graph, mini_toolbar, plain_drag, snap_graph_parts, graph_font, graph_font_size, note_font_size, suggest_user_functions, link_hover, hover_delay_ms, plot_links, dim_strength, attention_flash, reduced_motion, selection_color, related_color, hover_previews, plot_advice, next_step_hints | export_format, export_dpi, guess_column_roles | toolbar_labels, canvas_surround, mini_toolbar_place, open_project_in, explorer_columns, new_windows_maximized, frame_width, frame_height, show_minimap, snap_frames | recent_colors, auto_register, updates, fit_outlier_threshold, recent_plot_types, currency_rates, selection_relatives, keep_maximise_selection, emphasis_dims, dismissed_hints |
| ARIMA | — | — | — | seasonal_p, seasonal_d, seasonal_q, estimation, conf_level, alpha |
| Statistics | bin_width, bin_start, normalize, curve, bandwidth_adjust, inner, ridge_overlap, reference_line, steps | — | notch, outliers, show_mean, box_width | cut, seed |
| 3D axis | minor_count | — | — | — |
| 3D axes | tick_length, label_offset | — | depth_ratio, height_ratio | distance, front_edges |
| Wind rose | width, compass_labels, ring_labels | — | start, direction | — |
| Charts | percent_difference, line_labels, ratio, summary_row, horizontal, marginal_size, marginal_bins, kde_grid | — | — | — |
| Image | rgb_max, x_min, x_max, y_min, y_max | — | — | — |
| Annotation | z_order, clip, heads, head_style, head_size, bracket_size | — | — | — |
| Tick marks | width | — | — | — |
| Table row | digits | — | — | — |
| Tick labels | — | — | offset | prefix, suffix |
| Axis title | — | — | offset | — |
| Axis break | marks, mark_size | — | position | — |
| Axis | visible, color_from_plot | reverse | offset | custom_forward, custom_inverse, linear_threshold, show_as, wavelength, margin |
| Angle axis | minor_count, labels_visible, label_offset | — | sector_start, sector_end | — |
| Radial axis | inner_radius, minor_count, labels_visible, label_angle | — | — | — |
