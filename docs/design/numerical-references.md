# Numerical references for the analysis families

The tables index the public numerical operations in the N-7 families of `novaplot-analysis`. Each test name links to its Rust source. Related entry points share a row when they exercise the same calculation. The references column distinguishes certified or printed values, hand calculations, properties of synthetic data and comparisons between Novaplot paths. The numerical tests include the public operations reached through wrappers. The final table lists supporting API methods. Timing and input-error checks alone do not establish numerical accuracy.

The NIST linear regression suite reads the certificates alongside the observations in [tests/data/nist/lls](../../crates/novaplot-analysis/tests/data/nist/lls). The separate nonlinear fitting engine has its own [StRD suite](../../crates/novaplot-analysis/tests/nist_nls.rs). Both run offline.

Each closed-form case in [numerical_references.rs](../../crates/novaplot-analysis/tests/numerical_references.rs) uses relative tolerance `1e-10` for nonzero answers and absolute tolerance `1e-10` at zero. Counts, dimensions and indices are exact. Existing suites give the tolerance at each assertion. For example, the LOWESS fixture allows `5e-7` absolute error for values printed with six decimals. Its [R generator](../../crates/novaplot-analysis/tests/data/reference/smooth/generate.R) reproduces the [50 observations and fitted values](../../crates/novaplot-analysis/tests/data/reference/smooth/cars.csv) using the `cars` dataset supplied with R.

## Signal processing

| Public operation | Numerical tests | Reference and convention |
| --- | --- | --- |
| `fft`, `ifft`, `rfft`, `irfft` | [`fft_small_known_values`][src-signal-fft], [`fft_matches_direct_dft_for_odd_and_prime_lengths`][src-signal-fft], [`rfft_is_half_of_fft_and_irfft_inverts`][src-signal-fft], [`irfft_pads_truncates_and_ignores_imaginary_edges`][src-signal-fft], [`delayed_impulse_has_linear_fourier_phase`][tests-numerical_references] | Small DFT and direct complex sums, unscaled forward and 1/N inverse. A delayed impulse fixes forward and inverse phase independently of the round trip. |
| `fft_freq`, `rfft_freq`, `fft_shift`, `ifft_shift` | [`frequency_axes_match_numpy`][src-signal-fft], [`shifts_match_numpy`][src-signal-fft] | Explicit even and odd bin orders in cycles per sample interval. |
| `window`, `coherent_gain`, `incoherent_gain`, `enbw` | [`hann_periodic_8`][src-signal-windows], [`all_windows_symmetric_and_periodic_consistent`][src-signal-windows], [`simple_windows_symmetric_5`][src-signal-windows], [`parametric_windows`][src-signal-windows], [`gains`][src-signal-windows] | Tabulated window samples, sums of weights and squared weights, and equivalent noise bandwidth. Periodic and symmetric endpoints differ. |
| `spectrum`, `detrend`, `unwrap_phase` | [`pure_tone_lands_in_its_bin_with_its_amplitude`][src-signal-spectrum], [`flat_top_reads_amplitude_between_bins`][src-signal-spectrum], [`centred_spectrum_is_ascending`][src-signal-spectrum], [`detrending_and_zero_padding`][src-signal-spectrum], [`phase_of_cosine_and_sine`][src-signal-spectrum], [`parseval_for_every_power_scaling`][src-signal-spectrum], [`detrend_and_unwrap_helpers`][src-signal-spectrum] | Tone amplitude and phase, Parseval energy and explicit detrended/unwrapped sequences. |
| `periodogram`, `welch` | [`periodogram_matches_density_spectrum`][src-signal-psd], [`welch_of_white_noise_integrates_to_its_variance`][src-signal-psd], [`welch_tone_peak_and_median_bias`][src-signal-psd], [`rectangular_frames_have_known_density_and_inverse`][tests-numerical_references] | Explicit one-sided impulse bin powers and density integral equal to population variance. Also compares the periodogram with Novaplot spectrum and checks Welch peak power. |
| `snr`, `thd` | [`snr_of_two_tones`][src-signal-snr], [`tone_near_dc_and_overlapping_lobes`][src-signal-snr], [`snr_can_exclude_harmonics`][src-signal-snr], [`thd_of_two_harmonics`][src-signal-snr] | Power and distortion ratios of tones of known amplitude. |
| `czt`, `zoom_fft` | [`czt_off_unit_circle_matches_definition`][src-signal-zoom], [`czt_with_dft_parameters_is_the_fft`][src-signal-zoom], [`zoom_matches_fft_at_shared_frequencies`][src-signal-zoom], [`delayed_impulse_has_linear_fourier_phase`][tests-numerical_references] | Direct complex polynomial for CZT. The delayed impulse fixes zoom coefficients between FFT bins. Shared-bin checks also use Novaplot FFT. |
| `convolve`, `correlate`, `correlation_lags` | [`convolve_by_hand_in_all_modes`][src-signal-correlation], [`correlate_by_hand_with_lags`][src-signal-correlation], [`fft_and_direct_agree`][src-signal-correlation] | Hand sums and lags for full, same and valid modes. FFT versus direct is an additional internal comparison. |
| `xcorr`, `Xcorr::peak`, `time_delay` | [`xcorr_scalings_by_hand`][src-signal-correlation], [`parabolic_refinement`][src-signal-correlation], [`time_delay_of_shifted_noise_is_recovered`][src-signal-correlation] | Explicit normalisations, quadratic peak and imposed shift. |
| `deconvolve`, `deconvolve_fft` | [`deconvolve_divides_polynomials`][src-signal-correlation], [`fft_deconvolution_with_regularisation`][src-signal-correlation] | Known polynomial quotient and remainder, recovery of input after convolution. |
| `csd`, `coherence` | [`csd_of_a_signal_with_itself_is_its_psd`][src-signal-correlation], [`csd_phase_is_negative_for_a_lagging_signal`][src-signal-correlation], [`coherence_with_median_option_stays_in_range`][src-signal-correlation], [`coherence_of_related_and_independent_signals`][src-signal-correlation], [`cross_spectrum_of_two_impulse_pairs`][tests-numerical_references] | Two impulse pairs give complex cross density (1−i)/16 and coherence 1/2. Additional checks use Welch auto-spectra and imposed delays. |
| `stft`, `istft`, `spectrogram` | [`stft_of_short_signal_matches_definition`][tests-time_frequency], [`extensions_match_scipy`][src-signal-stft], [`istft_inverts_stft_for_hann_with_half_overlap`][tests-time_frequency], [`spectrogram_averages_to_welch`][tests-time_frequency], [`rectangular_frames_have_known_density_and_inverse`][tests-numerical_references] | Hand DFT of a periodic Hann frame. Separate rectangular frames give hand inverse coefficients and one-sided power densities. Other tests compare the inverse with Novaplot STFT and the averaged spectrogram with Welch. |
| `cwt`, `cwt_with_progress`, `Cwt::global_power`, `CwtWavelet::fourier_factor`, `CwtWavelet::is_complex` | [`fourier_factors_match_torrence_compo`][src-signal-cwt], [`wavelet_spectra_have_unit_energy`][src-signal-cwt], [`cwt_of_sine_peaks_at_its_period`][tests-time_frequency], [`cwt_significance_flags_signal_not_noise`][tests-time_frequency], [`cancel_during_scales_rows_and_solver_iterations`][tests-progress], [`global_morlet_power_of_two_fourier_components`][tests-numerical_references] | Torrence–Compo scale/period conversion, known sinusoid period, time-averaged Morlet power and white-noise significance level. Progress wrapper also checks cancellation. |
| `Daubechies::new`, `Daubechies::haar`, `filter_length`, `dwt`, `wavedec`, `dwt_max_level` | [`haar_and_db2_closed_forms`][src-signal-dwt], [`filters_are_orthonormal`][src-signal-dwt], [`db4_filters_match_published_values`][tests-time_frequency], [`dwt_coefficient_counts_and_haar_values_match_pywt`][tests-time_frequency], [`max_level_matches_pywt`][src-signal-dwt] | Analytic Haar and db2 weights, published db4 filters, Haar pair sums/differences and PyWavelets lengths. |
| `idwt`, `waverec`, `threshold`, `wavelet_denoise` | [`wavedec_waverec_reconstruct_perfectly`][tests-time_frequency], [`thresholds_match_pywt`][src-signal-dwt], [`wavelet_denoise_reduces_noise`][tests-time_frequency], [`inverse_haar_from_specified_coefficients`][tests-numerical_references] | Hand-specified two-level Haar coefficients, round-trip synthesis, explicit hard/soft thresholds and RMS against the clean signal. |
| `hilbert`, `analytic_signal` | [`small_example_matches_scipy`][src-signal-hilbert], [`hilbert_of_cosine_is_sine`][tests-time_frequency] | SciPy vector, exact quadrature sine, constant envelope and frequency. |
| `lombscargle`, `lomb_scargle`, `fap_simple`, `fap_baluev` | [`lomb_scargle_finds_frequency_of_uneven_samples`][tests-time_frequency], [`lomb_scargle_equals_fft_periodogram_on_even_samples`][tests-time_frequency], [`simple_fap_limits`][src-signal-lombscargle], [`uneven_quarter_cycles_fix_lomb_power_and_false_alarm`][tests-numerical_references] | Injected frequency, comparison with Novaplot periodogram and independent exponential false-alarm formula. Four uneven samples give exact raw and normalised powers and the N=4 Baluev probability. |
| `iirfilter`, `butter`, `cheby1`, `cheby2`, `ellip`, `bessel` | [`butter_second_order_coefficients`][src-signal-filter_design], [`butter_magnitude_matches_closed_form`][src-signal-filter_design], [`band_filters_have_half_power_at_both_edges`][src-signal-filter_design], [`elliptic_prototype_odd_and_even`][src-signal-filter_design], [`chebyshev_magnitudes_match_closed_form`][src-signal-filter_design], [`elliptic_meets_ripple_and_attenuation`][src-signal-filter_design], [`bessel_prototypes`][src-signal-filter_design] | Butterworth coefficients, analytic magnitude curves, specified ripple/attenuation and Bessel prototype poles. |
| `Zpk::to_ba`, `Zpk::to_sos`, `sos_to_ba` | [`butter_second_order_coefficients`][src-signal-filter_design], [`sos_and_ba_agree`][src-signal-filter_design], [`cascaded_biquads_multiply_their_polynomials`][tests-numerical_references] | Known second-order Butterworth numerator/denominator and explicit polynomial products. Also checks internal equivalence of polynomial and cascade responses. |
| `iirnotch`, `iirpeak`, `iircomb` | [`notch_and_peak`][src-signal-filter_design], [`comb_filters`][src-signal-filter_design] | Response at centre, passband and stopband frequencies. |
| `ellipk`, `ellipkm1`, `ellipj` | [`ellipk_reference_values`][src-signal-elliptic], [`ellipj_identities`][src-signal-elliptic], [`inverse_sn_and_degree_equation`][src-signal-elliptic] | Complete integral reference values, Jacobi identities and limiting functions. |
| `firwin`, `kaiser_beta`, `kaiser_atten`, `kaiserord` | [`three_tap_lowpass_reference`][src-signal-fir], [`band_types_have_unit_gain_and_linear_phase`][src-signal-fir], [`kaiser_formulas`][src-signal-fir] | Three-tap coefficients, gain/phase at reference frequencies and Kaiser design equations. |
| `lfilter`, `lfilter_with_state`, `lfilter_zi`, `sosfilt`, `sosfilt_with_state`, `sosfilt_zi` | [`lfilter_basic_responses`][src-signal-filtering], [`steady_state_initial_conditions`][src-signal-filtering], [`state_continues_across_blocks`][src-signal-filtering] | Impulse/step responses and equilibrium state. Block continuity compares two Novaplot runs. |
| `filtfilt`, `sosfiltfilt` | [`filtfilt_keeps_passband_sine_without_phase_shift`][src-signal-filtering], [`filtfilt_step_and_padding_rules`][src-signal-filtering], [`extension_modes`][src-signal-filtering], [`notch_removes_mains_hum`][src-signal-filtering] | Known passband sinusoid and zero phase, step symmetry and rejection of an injected line. |
| `freqz`, `freqz_at`, `sosfreqz`, `sosfreqz_at`, `magnitude_db`, `phase`, `FrequencyResponse::magnitude_db`, `FrequencyResponse::phase`, `group_delay`, `sos_group_delay` | [`two_point_average`][src-signal-freqz], [`sos_matches_product`][src-signal-freqz], [`group_delays`][src-signal-freqz] | Two-tap average transfer function, product of section responses and analytic group delay. |
| `fft_filter`, `fft_threshold` | [`ideal_filters_separate_bin_centred_tones`][src-signal-fft_filter], [`butterworth_shape_gains`][src-signal-fft_filter], [`threshold_denoising`][src-signal-fft_filter], [`detrend_and_padding_reduce_edge_effects`][src-signal-fft_filter] | Known tones survive or vanish, with gains from the Butterworth response. |

## Statistics

| Public operation | Numerical tests | Reference and convention |
| --- | --- | --- |
| `describe`, `describe_rows`, `describe_groups` | [`one_to_ten_matches_r`][tests-stats], [`textbook_sample`][tests-stats], [`stable_with_offset`][tests-stats], [`constant_samples_with_inexact_mean`][tests-stats], [`huge_values_do_not_overflow`][tests-stats], [`degenerate_samples`][tests-stats], [`many_values`][tests-stats], [`rows_and_groups`][tests-stats] | R output and exact moments of 1…10, arithmetic-sequence variance and explicit row/group means. Default SD divides by n−1. |
| `quantile_sorted`, `QuantileType::number`, `QuantileType::from_number` | [`quantile_types_match_r`][tests-stats] | R quartiles, medians and endpoints for all nine Hyndman–Fan types. R7 is the default. |
| `histogram_bin_edges`, `histogram` | [`numpy_histogram_docstring`][src-stats-frequency], [`numpy_bin_edges_docstring`][src-stats-frequency], [`scott_and_doane_widths`][src-stats-frequency], [`width_rule_and_range`][src-stats-frequency], [`width_rule_keeps_maximum_and_limits_bin_count`][src-stats-frequency] | NumPy examples and bin-width equations, explicit counts and edges. |
| `count_values`, `count_categories`, `sorted_by_count` | [`discrete_counts`][src-stats-frequency] | Exact category counts and ordering. |
| `crosstab`, `table`, `percent_of_total`, `percent_of_row`, `percent_of_column` | [`crosstab_counts_and_percentages`][src-stats-crosstab] | Explicit cell counts, margins and fractions with each denominator. |
| `chi2_contingency`, `g_test`, `cramers_v`, `fisher_exact` | [`chi2_scipy_docstring`][src-stats-crosstab], [`yates_on_2x2`][src-stats-crosstab], [`fisher_exact_examples`][src-stats-crosstab] | SciPy contingency results, hand Yates correction, and exact hypergeometric tails including R's tea example. |
| `cor_test`, `partial_cor_test`, `correlation_matrix` | [`pearson_hollander_wolfe`][src-stats-correlation], [`spearman_hollander_wolfe`][src-stats-correlation], [`kendall_hollander_wolfe`][src-stats-correlation], [`partial_matches_formula`][src-stats-correlation], [`matrix_nan_handling`][src-stats-correlation], [`partial_correlation_with_a_binary_control`][tests-numerical_references] | R correlation tests and exact small-sample ranks. Group-centred residuals give the partial correlation and two-sided Cauchy tail. Matrix entries use centred cross products under pairwise/listwise deletion. |
| `t_test_one`, `t_test_two`, `t_test_paired` | [`one_sample_t_closed_form`][src-stats-hypothesis], [`welch_t_sleep_and_mtcars`][src-stats-hypothesis], [`student_and_paired_t_sleep`][src-stats-hypothesis] | Closed-form t tails at 1 and 2 df, R Welch, pooled and paired results including directional alternatives. |
| `z_test_one`, `z_test_two`, `var_test`, `chisq_var_test` | [`z_tests`][src-stats-hypothesis], [`variance_tests`][src-stats-hypothesis] | Normal quantiles, R variance ratio and exact F(2,2) and chi-square(2) tails. |
| `levene_test`, `bartlett_test` | [`levene_and_bartlett`][src-stats-hypothesis] | R InsectSprays and hand group-variance examples. |
| `binom_test`, `prop_test_one`, `prop_test_two`, `poisson_test_one`, `poisson_test_two` | [`binomial_test`][src-stats-hypothesis], [`proportion_tests`][src-stats-hypothesis], [`poisson_tests`][src-stats-hypothesis] | R counts, exact binomial tails and confidence limits, corrected and uncorrected proportions and rate tests. |
| `wilcoxon_signed_rank`, `mann_whitney`, `sign_test` | [`signed_rank_depression_paired`][src-stats-nonparametric], [`signed_rank_small_case_ci`][src-stats-nonparametric], [`rank_sum_permeability`][src-stats-nonparametric], [`rank_sum_small_case_ci`][src-stats-nonparametric], [`sign_test_by_hand`][src-stats-nonparametric] | Published R examples, enumerated rank sums, explicit Walsh averages and binomial sign counts. |
| `kruskal_wallis`, `dunn_test`, `p_adjust`, `friedman` | [`kruskal_wallis_hollander_wolfe`][src-stats-nonparametric], [`dunn_by_hand_and_p_adjust`][src-stats-nonparametric], [`friedman_rounding_times`][src-stats-nonparametric] | Published rank data, hand-computed contrasts, adjusted p-values and R block statistic. |
| `ks_test_two`, `median_test` | [`ks_two_sample_exact_small`][src-stats-nonparametric], [`mood_median_scipy_example`][src-stats-nonparametric] | Enumerated two-sample orderings and SciPy median-test table. |
| `shapiro_wilk`, `lilliefors`, `anderson_normal` | [`shapiro_coefficients_match_table`][src-stats-normality], [`shapiro_pvalue_matches_critical_values`][src-stats-normality], [`shapiro_wilk_samples`][src-stats-normality], [`moment_tests_do_not_overflow_for_huge_values`][src-stats-normality], [`lilliefors_test`][src-stats-normality], [`anderson_normal_test`][src-stats-normality] | Shapiro–Wilk tables and n=3 extremes, hand empirical CDF distance, published critical values for fitted normal distributions. |
| `skew_test`, `kurtosis_test`, `dagostino_pearson`, `jarque_bera` | [`dagostino_scipy_docstrings`][src-stats-normality], [`jarque_bera_by_hand`][src-stats-normality] | SciPy example z-scores, combined squared z-scores and explicit central moments. |
| `grubbs`, `grubbs_iterative`, `generalized_esd`, `dixon_q`, `tukey_fences`, `modified_z_score` | [`grubbs_critical_values`][src-stats-outliers], [`grubbs_pvalue_and_sides`][src-stats-outliers], [`generalized_esd_nist`][src-stats-outliers], [`dixon_wikipedia_example`][src-stats-outliers], [`fences_and_modified_z`][src-stats-outliers] | NIST e-Handbook ESD and Grubbs critical values, a single injected outlier, Dixon gap/range, quartile fences and MAD. |
| `anova_one_way`, `anova_welch`, `anova_factorial`, `anova_repeated` | [`one_way_plant_growth`][src-stats-anova], [`welch_plant_growth`][src-stats-anova], [`two_way_tooth_growth`][src-stats-anova], [`three_way_consistency`][src-stats-anova], [`unbalanced_two_by_two_types`][src-stats-anova], [`repeated_measures_by_hand`][src-stats-anova] | R PlantGrowth and ToothGrowth, hand sums of squares for types I–III and within-subject contrasts. |
| `post_hoc`, `ptukey`, `qtukey` | [`tukey_plant_growth`][src-stats-anova], [`pairwise_t_plant_growth`][src-stats-anova], [`warpbreaks_additive_and_tukey`][src-stats-anova], [`two_groups_reduce_to_t_tests`][src-stats-anova], [`two_means_is_student_t`][src-stats-ptukey], [`matches_direct_integration`][src-stats-ptukey], [`quantile_inverts_cdf_and_matches_tables`][src-stats-ptukey] | R Tukey intervals and adjusted p-values, independent integration and printed studentized range tables. Two-group reductions and inverse-CDF round trips also use Novaplot. |
| `Distribution::pdf`, `ln_pdf`, `cdf`, `sf`, `quantile`, `mean`, `variance` | [`normal_and_lognormal`][src-stats-distributions], [`exponential_gamma_weibull_beta_uniform`][src-stats-distributions], [`sampling_distributions`][src-stats-distributions], [`t_and_f_for_large_df`][src-stats-distributions], [`f_tail_for_large_dfd_and_dfn_above_one`][src-stats-distributions], [`discrete`][src-stats-distributions] | SciPy quantiles, closed-form continuous densities, tails and moments, Poisson and binomial masses and integer quantiles. |

## Distribution fitting

| Public operation | Numerical tests | Reference and convention |
| --- | --- | --- |
| `fit_mle`, `fit_distribution`, `DistKind::n_params` | [`closed_form_fits`][src-stats-distfit], [`iterative_fits_recover_parameters`][src-stats-distfit], [`discrete_fit_report`][src-stats-distfit] | Exact MLEs including normal variance with divisor n, log likelihood, AIC and BIC. Iterative fits use likelihood equations and synthetic quantile recovery. The discrete log likelihood uses the product of Poisson masses with explicit integer factorials. |
| `ks_test`, `anderson_darling_test`, `chi_square_gof` | [`ks_against_uniform`][src-stats-distfit], [`kolmogorov_distribution`][src-stats-distfit], [`anderson_darling_distribution`][src-stats-distfit], [`chi_square_bins`][src-stats-distfit] | Uniform empirical CDF gaps, Massey and Anderson–Darling critical values and counts in equal-probability bins. |

## Survival and ROC

| Public operation | Numerical tests | Reference and convention |
| --- | --- | --- |
| `kaplan_meier`, `kaplan_meier_groups`, `survival_at`, `n_risk_at` | [`kaplan_meier_hand_example`][tests-survival_roc], [`kaplan_meier_median`][tests-survival_roc], [`kaplan_meier_median_ci_brackets_the_median`][tests-survival_roc], [`log_rank_aml`][tests-survival_roc] | Risk sets, product-limit steps, median crossing and Greenwood variance with log and log-log intervals. |
| `log_rank_test` | [`log_rank_hand_example`][tests-survival_roc], [`log_rank_three_groups`][tests-survival_roc], [`log_rank_aml`][tests-survival_roc] | Observed minus expected events, tied-event covariance and published AML example. |
| `roc`, `youden_threshold`, `youden_j` | [`roc_hand_example`][tests-survival_roc], [`auc_equals_mann_whitney_u`][tests-survival_roc], [`roc_perfect_separation`][tests-survival_roc] | Known ROC points and area, pair ordering with half credit for ties, optimal threshold and perfect separation. |
| `roc_test_delong`, `difference` | [`delong_comparison_by_hand`][tests-survival_roc] | Hand paired placements, AUC difference, variance and test statistic. |

## Statistical process control

| Public operation | Numerical tests | Reference and convention |
| --- | --- | --- |
| `d2`, `d3`, `c4`, `SpcConstants::new` | [`constants_exact_small_n`][tests-spc], [`constants_table`][tests-spc] | Small-subgroup range/SD factors in closed form and printed control-chart constants. |
| `xbar_r`, `xbar_s`, `individuals_mr`, `beyond_limits`, `z_scores` | [`xbar_r_hand_computed`][tests-spc], [`xbar_s_equal_and_unequal`][tests-spc], [`individuals_moving_range_hand_computed`][tests-spc] | Explicit subgroup means, ranges, SDs, three-sigma limits and flagged indices. |
| `p_chart`, `np_chart`, `c_chart`, `u_chart` | [`p_chart_variable_sizes`][tests-spc], [`np_c_u_charts`][tests-spc] | Binomial and Poisson centre lines, variable denominators and limits clipped at zero. |
| `run_rule`, `western_electric`, `nelson`, `capability` | [`run_rules_quiet_series`][tests-spc], [`run_rules_triggered`][tests-spc], [`capability_indices`][tests-spc] | Indices for constructed rule violations, within and overall sigma, analytic capability indices and confidence limits. |

## Time series

| Public operation | Numerical tests | Reference and convention |
| --- | --- | --- |
| `acf`, `pacf`, `box_test`, `diff`, `seasonal_diff` | [`acf_pacf_by_hand`][tests-timeseries], [`ljung_box_and_box_pierce_formula`][tests-timeseries], [`differencing`][tests-timeseries] | Hand lag products and partial correlations, portmanteau sums and exact lagged differences. |
| `arima_css`, `arima`, `arima_with_progress`, `ar`, `ma`, `sar`, `sma`, `intercept`, `ArimaFit::forecast` | [`css_objective_is_residual_sum_of_squares`][tests-timeseries], [`exact_ml_matches_r_on_lh`][tests-timeseries], [`arima_forecast_with_differencing`][tests-timeseries], [`seasonal_arima`][tests-timeseries], [`arima_recovers_ar1_and_ma1`][tests-timeseries], [`cancel_during_scales_rows_and_solver_iterations`][tests-progress] | Direct innovations and squared residuals, R ML fit of lh, AR(1) forecast mean and variance including integration and seasonal lags. |
| `roots_outside_unit_circle`, `on_boundary` | [`unit_circle_test_matches_known_roots`][src-stats-timeseries-arima] | Polynomials with specified roots check the root predicate. The analysis suite has no separate assertion for the fitted-model boundary flag. |
| `decompose`, `stl` | [`decompose_recovers_trend_and_season`][tests-timeseries], [`stl_separates_linear_trend_and_periodic_season`][tests-timeseries] | Linear trends with additive or multiplicative periodic factors, and seasonal component recovery. |
| `holt_winters`, `residuals`, `HoltWinters::forecast` | [`holt_winters_given_parameters_follow_recursion`][tests-timeseries], [`exponential_smoothing_variants`][tests-timeseries] | Independent level/trend/season updates and forecast recursion at specified coefficients. |
| `adf_test`, `kpss_test` | [`adf_statistic_is_ols_t_value`][tests-timeseries], [`kpss_level_and_trend`][tests-timeseries], [`adf_with_orthogonal_lag_and_trend`][tests-numerical_references] | An orthogonal ADF design gives t = −√20. Other tests use Novaplot multiple regression, critical-value interpolation and direct KPSS lag sums. |

## Regression

| Public operation | Numerical tests | Reference and convention |
| --- | --- | --- |
| `Design::linear`, `Design::polynomial`, `Design::multiple`, `regress` | [`all_datasets_match_certified_values`][tests-nist_lls], [`straight_line_matches_closed_form`][tests-regression], [`multiple_regression_recovers_exact_plane`][tests-regression], [`exact_fit_has_nan_statistics`][tests-regression], [`nan_rows_are_skipped`][tests-regression], [`no_intercept_uses_uncorrected_total`][tests-regression], [`integer_weights_equal_duplicated_rows`][tests-regression] | All 11 NIST StRD linear datasets, including Longley and Filip. Coefficients and standard errors require 12 log relative digits, summary statistics 7, df exact. Weighted replication also compares two Novaplot runs. |
| `bands_at` | [`polynomial_bands_match_covariance`][tests-regression], [`bands_at_the_mean_have_known_student_widths`][tests-numerical_references] | Analytic t(2) confidence and prediction half-widths at the predictor mean. Polynomial widths also compared with fitted Novaplot covariance. |
| `multiple_regression` | [`exact_linear_construction`][tests-multiple_regression], [`single_x_matches_linear_regression`][tests-multiple_regression], [`vif_of_orthogonal_regressors_is_one`][tests-multiple_regression], [`vif_of_two_regressors_is_one_over_one_minus_r2`][tests-multiple_regression] | Known slopes and VIF from correlations. Single-predictor case also compares two Novaplot fits. |
| `partial_leverage` | [`partial_leverage_slope_is_the_coefficient`][tests-multiple_regression], [`added_variable_plot_removes_group_means`][tests-numerical_references] | Subtracting group means gives both residual vectors and slope 22/10. Weighted slopes also compared with full Novaplot regression. |
| `confidence_ellipse`, `ConfidenceEllipse::new`, `points`, `contains` | [`confidence_ellipse_axes_from_covariance`][tests-multiple_regression], [`confidence_ellipse_of_regression_contains_estimate`][tests-multiple_regression] | Specified diagonal and rotated covariances, quadratic form on the boundary. |
| `york`, `deming` | [`york_pearson_reference`][tests-errors_in_variables], [`york_with_correlation_reduces_to_uncorrelated_for_r_zero`][tests-errors_in_variables], [`deming_lambda_one_is_orthogonal_regression`][tests-errors_in_variables], [`deming_exact_line_and_jackknife`][tests-errors_in_variables] | Published Pearson/York data, orthogonal-regression formula at unit variance ratio and exact line. |

## Generalized linear models

| Public operation | Numerical tests | Reference and convention |
| --- | --- | --- |
| `glm`, `Link::link`, `Link::inverse`, `Link::mu_eta` | [`gaussian_equals_ols`][tests-glm], [`logit_two_by_two_table`][tests-glm], [`poisson_with_offset_hand_computed`][tests-glm], [`dobson_poisson_r_reference`][tests-glm], [`gamma_group_means`][tests-glm], [`noise_free_binomial_links_recover_coefficients`][tests-glm], [`noise_free_poisson_recovers_coefficients`][tests-glm], [`deviance_and_residual_definitions_with_noise`][tests-glm], [`gaussian_identity_glm_matches_norris_certificate`][tests-nist_lls] | Gaussian identity-link coefficients, standard errors, deviance and estimated dispersion against the NIST Norris certificate at relative 1e-10. Also compared with Novaplot OLS. Independent checks include group odds, exposure-adjusted Poisson rates, Dobson's R glm example and Gamma group means. Noise-free binomial responses use Novaplot inverse links. |
| `predict`, `likelihood_ratio_test` | [`poisson_with_offset_hand_computed`][tests-glm], [`logit_two_by_two_table`][tests-glm] | Prediction at a specified exposure, log-rate variance, model deviances and likelihood-ratio statistic. |

## Multivariate analysis

| Public operation | Numerical tests | Reference and convention |
| --- | --- | --- |
| `pca`, `Pca::project`, `Pca::biplot` | [`pca_recovers_known_covariance`][tests-multivariate], [`pca_scores_have_diagonal_covariance`][tests-multivariate], [`pca_biplot_factorises_data`][tests-multivariate], [`rank_one_pca_projects_a_new_observation`][tests-numerical_references] | Constructed eigensystem using sample covariance (n−1), scores checked up to eigenvector sign. Biplot factors reconstruct centred observations. A rank-one covariance gives a held-out score of 3√5 and an orthogonal score of zero. |
| `kmeans` | [`kmeans_finds_separated_blobs_independent_of_order`][tests-multivariate], [`kmeans_silhouette_hand_example`][tests-multivariate] | Known membership and hand silhouette distances. |
| `hclust`, `hclust_from_distances`, `cut_k`, `cut_height` | [`hclust_hand_example_per_linkage`][tests-multivariate], [`hclust_ward_matches_hand_computation`][tests-multivariate], [`hclust_manhattan_and_correlation_distances`][tests-multivariate], [`hclust_matches_naive_algorithm`][tests-multivariate], [`hclust_from_distances_checks_input`][tests-multivariate] | Hand merge heights, known partitions, Ward size factor and independent naive clustering. Distance-input validation also checks matrix shape. |
| `lda`, `discriminant`, `predict` | [`lda_exact_boundary`][tests-multivariate], [`lda_separates_gaussian_classes`][tests-multivariate], [`lda_cross_validation_and_canonical_scores`][tests-multivariate] | Analytic equal-prior decision boundary, known class labels and canonical root with pooled n−g covariance. |
| `mahalanobis_sq`, `mahalanobis_sq_rows` | [`hand_example`][src-multivariate-distance], [`rows_sum_to_trace`][src-multivariate-distance], [`mahalanobis_of_mean_is_zero`][tests-multivariate] | Explicit quadratic form and trace identity; identity covariance gives squared Euclidean distance. |

## Smoothing

| Public operation | Numerical tests | Reference and convention |
| --- | --- | --- |
| `moving_average`, `median_filter`, `percentile_filter` | [`moving_average_edges`][tests-smooth], [`moving_average_skips_nan`][tests-smooth], [`moving_average_long_series_is_accurate`][tests-smooth], [`median_and_percentile_filters`][tests-smooth], [`sliding_percentile_filter_matches_sorting_each_window`][src-smooth-mod] | Explicit edge windows, exact ramp mean, spike removal, and an independent per-window sorting oracle. |
| `gaussian` | [`gaussian_properties`][tests-smooth] | Constant and interior linear reproduction on known grids. |
| `savgol_coeffs`, `savitzky_golay` | [`savgol_matches_scipy_example`][tests-smooth], [`savgol_coefficients`][tests-smooth], [`savgol_skips_nan`][tests-smooth], [`savgol_reproduces_polynomials`][tests-smooth] | SciPy example, known filter weights and exact polynomials including derivatives. |
| `lowess` | [`lowess_matches_r_cars`][tests-smooth], [`lowess_properties`][tests-smooth] | R cars fitted values printed to six decimals and analytic reproduction of lines. |

## Peaks and baselines

| Public operation | Numerical tests | Reference and convention |
| --- | --- | --- |
| `local_maxima`, `peak_prominences`, `peak_widths` | [`local_maxima_handle_plateaus_like_scipy`][src-peaks-find], [`prominences_reference`][src-peaks-find], [`widths_reference`][src-peaks-find], [`unbounded_prominences_match_the_scan_from_each_peak`][src-peaks-find] | Known plateau indices, SciPy prominence/width examples and direct prominence scans. |
| `find_peaks`, `measure_peaks` | [`filters_match_scipy_semantics`][src-peaks-find], [`gaussians_have_analytic_height_prominence_width_area`][src-peaks-find], [`measure_given_positions`][src-peaks-find], [`noisy_signal_on_baseline`][src-peaks-find], [`x_distances_tolerate_rounding`][src-peaks-find], [`uneven_and_descending_x`][src-peaks-find] | Expected filtered indices and Gaussian geometry in sample and physical coordinates. |
| `ricker`, `cwt`, `find_peaks_cwt` | [`ricker_reference`][src-peaks-find], [`fft_convolution_of_long_kernels_matches_direct_sums`][src-peaks-find], [`cwt_scipy_docstring_example`][src-peaks-find], [`cwt_reverses_fractional_length_wavelets`][src-peaks-find], [`cwt_finds_noisy_gaussians`][src-peaks-find] | Ricker values, direct wavelet sums and known centres in a synthetic signal. |
| `anchors_at`, `auto_anchors`, `anchor_baseline` | [`anchors_at_interpolates_and_clamps`][src-peaks-baseline], [`anchors_at_with_repeated_x`][src-peaks-baseline], [`auto_anchors_recover_linear_baseline`][src-peaks-baseline], [`user_anchors_recover_linear_baseline`][src-peaks-baseline], [`natural_spline_reference`][src-peaks-baseline] | Interpolated anchor coordinates, linear backgrounds and cubic-spline values. |
| `als`, `arpls` | [`als_reproduces_a_line_exactly_and_validates`][src-peaks-baseline], [`als_recovers_linear_baseline`][src-peaks-baseline], [`pentadiagonal_solver_matches_dense_solution`][src-peaks-baseline], [`arpls_follows_the_middle_of_the_noise_and_not_the_peaks`][src-peaks-baseline] | Affine null space of second differences and error against an imposed background. |
| `modpoly`, `rubber_band`, `subtract` | [`modpoly_recovers_quadratic_baseline`][src-peaks-baseline], [`modpoly_single_pass_is_least_squares`][src-peaks-baseline], [`rubber_band_linear_and_convex`][src-peaks-baseline], [`rubber_band_segments_follow_concave_background`][src-peaks-baseline], [`subtract_removes_baseline`][src-peaks-baseline] | Known polynomial and hull backgrounds, pointwise subtraction. |
| `integrate_range`, `integrate_peaks` | [`gaussian_area_centroid_and_fwhm`][src-peaks-integrate], [`partial_segments_descending_x_and_negative_peaks`][src-peaks-integrate], [`integrates_found_peaks`][src-peaks-integrate], [`bases_of_dips_on_positive_ground_and_peaks_below_zero`][src-peaks-integrate], [`fwhm_is_nan_when_the_peak_is_cut`][src-peaks-integrate] | Gaussian area/centroid/width, clipped linear segments and signed areas. |
| `PeakShape::start_params`, `fwhm`, `PeakStart::new`, `from_peak`, `starts_from_peaks`, `MultiPeakModel::new`, `param_index`, `peak_params`, `baseline_at` | [`shapes_and_start_values`][src-peaks-multifit], [`model_layout_and_jacobian`][src-peaks-multifit], [`shared_width_and_fixed_centre`][src-peaks-multifit] | Peak geometry, shared-parameter indices and finite-difference Jacobian. Shape conversion also uses the library profile. |
| `multi_peak_fit`, `FittedPeak::eval`, `residuals` | [`single_peak_agrees_with_library_fit`][src-peaks-multifit], [`overlapping_gaussians`][src-peaks-multifit], [`overlapping_lorentzians_with_linear_background`][src-peaks-multifit], [`voigt_pseudo_voigt_and_negative_peaks`][src-peaks-multifit], [`fitted_lorentzian_between_samples`][tests-numerical_references] | Single peak versus Novaplot fit. Multi-peak centres, heights, widths and background are known from synthetic inputs. A noise-free Lorentzian fixes the off-grid evaluation, area and FWHM. |
| `analyze`, `batch`, `columns` | [`batch_integration_over_shifted_datasets`][src-peaks-batch], [`batch_fit_and_failed_dataset`][src-peaks-batch], [`analyze_with_other_baselines_and_no_peaks`][src-peaks-batch] | Known shifts, integrated/fitted synthetic peaks and report columns, including failed datasets. |

## Calculus

| Public operation | Numerical tests | Reference and convention |
| --- | --- | --- |
| `differentiate` | [`central_differences_match_numpy_gradient`][src-calculus-differentiate], [`derivative_of_sine_is_cosine`][src-calculus-differentiate], [`second_derivative_of_a_parabola_is_exact_on_irregular_grids`][src-calculus-differentiate], [`savitzky_golay_derivative`][src-calculus-differentiate], [`missing_points_are_skipped`][src-calculus-differentiate] | NumPy gradient example and analytic derivatives, including an irregular-grid quadratic. |
| `integrate` | [`trapezoid_matches_numpy`][src-calculus-integrate], [`absolute_area_and_missing_points`][src-calculus-integrate], [`simpson_is_exact_for_x_squared_on_any_grid`][src-calculus-integrate], [`simpson_matches_scipy`][src-calculus-integrate], [`integral_of_sine`][src-calculus-integrate] | NumPy/SciPy examples and polynomial antiderivative; sine also checks quadrature error. |
| `normalize` | [`max_and_range`][src-calculus-normalize], [`z_score_matches_scipy`][src-calculus-normalize], [`area_becomes_one`][src-calculus-normalize] | Explicit ranges and SciPy z-scores. Unit area also checked through numerical integration. |
| `interpolate` | [`linear_and_nearest`][src-calculus-interpolate], [`values_near_f64_max_do_not_overflow`][src-calculus-interpolate], [`unsorted_duplicates_and_missing`][src-calculus-interpolate], [`natural_spline_reproduces_lines`][src-calculus-interpolate], [`spline_of_sine_is_accurate`][src-calculus-interpolate] | Known piecewise-linear/nearest values, affine reproduction and sampled sine. |
| `interp1d`, `Interpolant::new`, `eval`, `eval_many`, `derivative` | [`natural_spline_matches_hand_solved_system`][tests-interpolation], [`not_a_knot_and_clamped_reproduce_cubics`][tests-interpolation], [`periodic_spline_closes_smoothly`][tests-interpolation], [`akima_reference_values_lines_and_steps`][tests-interpolation], [`pchip_is_monotone_and_matches_scipy_formulas`][tests-interpolation], [`polynomial_and_steps`][tests-interpolation], [`extrapolation_modes`][tests-interpolation] | Hand-solved spline system, polynomial values/slopes, periodicity, Akima/makima and PCHIP slope formulas, exact step/extrapolation values. |
| `BSpline::fit`, `knots`, `coefficients`, `degree`, `residual`, `eval`, `derivative_at` | [`bspline_interpolates_and_smooths`][tests-interpolation], [`cubic_bspline_derivatives_at_an_interior_point`][tests-numerical_references] | FITPACK knot convention, linear segments and smoothing residual. A Bernstein segment for x³ gives exact coefficients and derivatives of orders 0–4. Other cubic derivatives also compared with the Novaplot interpolating spline. |
| `trace_interpolate`, `average_curves`, `y_from_x`, `x_from_y` | [`trace_follows_the_arc_length`][tests-interpolation], [`average_of_curves`][tests-interpolation], [`y_from_x_and_x_from_y`][tests-interpolation] | Piecewise arc length, offset lines with known mean and sample SD, explicit level crossings. |
| `area_under_curve`, `area_between_curves`, `volume_under_surface` | [`areas`][tests-interpolation], [`volume_under_surfaces`][tests-interpolation] | Trapezoid error for a parabola, clipped crossings, exact integrals of bilinear surfaces. |

## Gridding

| Public operation | Numerical tests | Reference and convention |
| --- | --- | --- |
| `Delaunay::new`, `num_points`, `is_vertex`, `triangles`, `contains`, `linear`, `natural_neighbour` | [`delaunay_is_empty_circumcircle_and_satisfies_euler`][tests-gridding], [`square_with_centre_gives_four_triangles`][src-gridding-delaunay], [`duplicates_are_inserted_once`][src-gridding-delaunay], [`regular_grid_boundary_is_inside`][src-gridding-delaunay], [`linear_and_natural_neighbour_reproduce_a_plane`][tests-gridding], [`triangulation_methods_interpolate_data_points`][tests-gridding], [`natural_neighbour_matches_a_hand_computed_value`][tests-gridding] | Empty circumcircles, Euler identity, plane reproduction and equal Voronoi weights at a square's centre. |
| `grid_xyz`, `grid_xyz_with_progress`, `Interpolator::new`, `evaluate`, `bounds`, `info`, `mask_outside_hull` | [`franke_rms_errors`][tests-gridding], [`hull_mask_applies_to_every_method`][tests-gridding], [`cleaning_drops_nan_and_averages_duplicates`][tests-gridding], [`cancel_during_scales_rows_and_solver_iterations`][tests-progress] | Analytic Franke surface for nearest, linear, natural neighbour, IDW, thin-plate spline and kriging. Known triangular mask and duplicate mean. |
| `interpolate_2d`, `evaluate_with_variance`, `idw_3d` | [`idw_reproduces_data_and_respects_radius_and_neighbours`][tests-gridding], [`idw_3d_values`][tests-gridding], [`tps_interpolates_and_reproduces_affine_functions`][tests-gridding], [`kriging_two_point_reference`][tests-gridding], [`kriging_interpolates_with_nonnegative_variance`][tests-gridding], [`large_data_sets_use_a_local_neighbourhood`][tests-gridding] | Explicit inverse-distance weights, equidistant 3D mean, affine TPS and two-point kriging weights and variance. |
| `Variogram::eval`, `empirical_variogram`, `fit_variogram` | [`variogram_models_match_closed_forms`][tests-gridding], [`variogram_fit_recovers_exact_model`][tests-gridding], [`variogram_fit_recovers_simulated_field`][tests-gridding], [`empirical_variogram_averages_distinct_pairs_per_bin`][tests-numerical_references] | Explicit pair distances and squared differences for each lag class, closed-form semivariogram models and a simulated field. Exact-model fitting uses explicit spherical fractions and exponential powers at six lags, with relative tolerance 1e-10. |

## X-ray diffraction

| Public operation | Numerical tests | Reference and convention |
| --- | --- | --- |
| `d_spacing`, `bragg_theta`, `two_theta`, `cubic_a`, `hexagonal_a`, `hexagonal_c`, `strain` | [`si_111_d_spacing`][tests-xrd], [`aln_0002_c_parameter`][tests-xrd] | NIST SRM 640 silicon spacing and AlN cell parameters, cubic/hexagonal geometry and relative strain. |
| `q_from_two_theta`, `two_theta_from_q`, `tilt` | [`q_and_impossible_angles`][tests-xrd], [`scattering_vector_at_sixty_degrees`][tests-numerical_references] | At 2θ = 60° and λ = 2 Å, q = π Å⁻¹ in both directions. Also checks angular difference and a round trip. |
| `Anode::lines`, `from_ka1`, `ka_mean`, `wavelength_from_metadata` | [`anode_lines_and_metadata`][tests-xrd] | Tabulated Cu lines and a 2:1 weighted mean, metadata examples and anode round trip. |
| `strip_kalpha2` | [`kalpha2_stripping_removes_doublet`][tests-xrd] | Synthetic doublet with independently specified line shape, Bragg splitting and intensity ratio. |
| `scherrer`, `correct_breadth`, `fwhm_at`, `integral_breadth`, `pseudo_voigt_integral_breadth` | [`scherrer_cullity_example`][tests-xrd], [`breadth_correction_and_caglioti`][tests-xrd] | Cullity & Stock crystallite size, instrumental breadth laws, Caglioti at 90°, Gaussian and Lorentzian integrals. |
| `williamson_hall`, `size_strain_plot` | [`williamson_hall_recovers_synthetic_size_and_strain`][tests-xrd], [`size_strain_plot_recovers_synthetic_size_and_strain`][tests-xrd] | Independently constructed breadths for specified domain size and strain. |
| `deg_to_arcsec`, `arcsec_to_rad`, `rocking_metrics`, `screw_density`, `edge_density` | [`rocking_curve_and_dislocation_density`][tests-xrd] | Angular conversions and hand dislocation densities in cm⁻². |
| `read_reference_csv`, `read_reference_csv_with`, `lines_at`, `identify`, `peak_row` | [`reference_list_reading_and_identification`][tests-xrd], [`peak_table_row`][tests-xrd] | Known Si line positions, intensities and matching offsets, explicit integral breadth. |
| `is_cif`, `read_cif`, `powder_pattern`, `try_powder_pattern` | [`silicon_diamond_powder_pattern`][src-xrd-cif-tests], [`standard_group_general_position_multiplicities`][src-xrd-cif-groups], [`sodium_chloride_powder_pattern`][src-xrd-cif-tests], [`wurtzite_aln_powder_pattern`][src-xrd-cif-tests], [`explicit_operations_and_displacement_conventions`][src-xrd-cif-tests], [`triclinic_metric_and_friedel_pair`][src-xrd-cif-tests] | Si, NaCl and AlN reference lines, independent structure factors, reciprocal metric and Friedel multiplicities. File recognition by `is_cif` has no numerical output. |
| `pole::correct` | [`background_constant`][src-xrd-pole], [`defocusing_by_known_curve_recovers_flat_field`][src-xrd-pole], [`cosine_squared_at_sixty_degrees_and_grazing_incidence`][src-xrd-pole], [`six_fold_symmetrisation_reduces_phi_variance`][src-xrd-pole], [`symmetry_weights_directions_equally_across_the_seam_and_preserves_missing_rows`][src-xrd-pole] | Known background and defocusing factors, angular weights at the seam and preserved missing rows. |

All N-7 references run as ordinary tests. No discrepancy required an ignored test.

## Supporting public methods

| Public methods | Coverage |
| --- | --- |
| `Window::key`, `Window::from_key` | Stable window identifiers. Numerical window samples and gains are checked in the signal table. |
| `Band::cutoffs`, `Band::passes_dc` | [`design_rejects_bad_input`][src-signal-filter_design] checks band edges and DC classification. |
| `Distribution::name`, `params`, `is_discrete`, `validate` | [`invalid_parameters`][src-stats-distributions] checks parameter domains. Parameter values and discrete report selection appear in the distribution fitting tests. |
| `TestResult::new`, `PValues::get`, `HypothesisTest::decision`, `TestOptions::alternative`, `CorOptions::alternative`, `RankTestOptions::alternative` | Tail selection and significance decisions use the p-values in the hypothesis, rank and correlation tests. The decision wrapper has no separate numerical assertion. |
| `ArimaOptions::new`, `StlOptions::new`, `HoltWintersOptions::simple`, `holt`, `seasonal` | The time-series tests pass these orders, periods and smoothing choices into fits and compare their outputs. |
| `Family::name`, `canonical_link`, `supports`, `estimates_dispersion`, `Link::name`, `GlmOptions::new`, `with_link` | GLM cases exercise supported family/link pairs and dispersion. [`invalid_input`][tests-glm] checks unsupported inputs. |
| `Design::n_rows`, `n_cols`, `has_intercept`, `column`, `value` | Design layout and access underpin the linear and GLM fits. The NIST tables certify fitted quantities. |
| `Bounds::at_least`, `between`, `contains`, `peaks::CwtOptions::new` | Peak selection tests check expected indices after applying bounds or supplying CWT widths. |
| `PeakShape::library_id`, `function`, `MultiPeakModel::n_peaks`, `param_names` | [`model_layout_and_jacobian`][src-peaks-multifit] checks the constructed parameter layout. Peak geometry and fit checks use the selected shape. |
| `Interpolant::x`, `Interpolant::y`, `GridSpec::new`, `Anode::symbol` | Knot access, rectangular grid dimensions and element labels. The calculus, gridding and diffraction tables cover the associated calculations. |

[src-calculus-differentiate]: ../../crates/novaplot-analysis/src/calculus/differentiate.rs
[src-calculus-integrate]: ../../crates/novaplot-analysis/src/calculus/integrate.rs
[src-calculus-interpolate]: ../../crates/novaplot-analysis/src/calculus/interpolate.rs
[src-calculus-normalize]: ../../crates/novaplot-analysis/src/calculus/normalize.rs
[src-gridding-delaunay]: ../../crates/novaplot-analysis/src/gridding/delaunay.rs
[src-multivariate-distance]: ../../crates/novaplot-analysis/src/multivariate/distance.rs
[src-peaks-baseline]: ../../crates/novaplot-analysis/src/peaks/baseline.rs
[src-peaks-batch]: ../../crates/novaplot-analysis/src/peaks/batch.rs
[src-peaks-find]: ../../crates/novaplot-analysis/src/peaks/find.rs
[src-peaks-integrate]: ../../crates/novaplot-analysis/src/peaks/integrate.rs
[src-peaks-multifit]: ../../crates/novaplot-analysis/src/peaks/multifit.rs
[src-signal-correlation]: ../../crates/novaplot-analysis/src/signal/correlation.rs
[src-signal-cwt]: ../../crates/novaplot-analysis/src/signal/cwt.rs
[src-signal-dwt]: ../../crates/novaplot-analysis/src/signal/dwt.rs
[src-signal-elliptic]: ../../crates/novaplot-analysis/src/signal/elliptic.rs
[src-signal-fft]: ../../crates/novaplot-analysis/src/signal/fft.rs
[src-signal-fft_filter]: ../../crates/novaplot-analysis/src/signal/fft_filter.rs
[src-signal-filter_design]: ../../crates/novaplot-analysis/src/signal/filter_design.rs
[src-signal-filtering]: ../../crates/novaplot-analysis/src/signal/filtering.rs
[src-signal-fir]: ../../crates/novaplot-analysis/src/signal/fir.rs
[src-signal-freqz]: ../../crates/novaplot-analysis/src/signal/freqz.rs
[src-signal-hilbert]: ../../crates/novaplot-analysis/src/signal/hilbert.rs
[src-signal-lombscargle]: ../../crates/novaplot-analysis/src/signal/lombscargle.rs
[src-signal-psd]: ../../crates/novaplot-analysis/src/signal/psd.rs
[src-signal-snr]: ../../crates/novaplot-analysis/src/signal/snr.rs
[src-signal-spectrum]: ../../crates/novaplot-analysis/src/signal/spectrum.rs
[src-signal-stft]: ../../crates/novaplot-analysis/src/signal/stft.rs
[src-signal-windows]: ../../crates/novaplot-analysis/src/signal/windows.rs
[src-signal-zoom]: ../../crates/novaplot-analysis/src/signal/zoom.rs
[src-smooth-mod]: ../../crates/novaplot-analysis/src/smooth/mod.rs
[src-stats-anova]: ../../crates/novaplot-analysis/src/stats/anova.rs
[src-stats-correlation]: ../../crates/novaplot-analysis/src/stats/correlation.rs
[src-stats-crosstab]: ../../crates/novaplot-analysis/src/stats/crosstab.rs
[src-stats-distfit]: ../../crates/novaplot-analysis/src/stats/distfit.rs
[src-stats-distributions]: ../../crates/novaplot-analysis/src/stats/distributions.rs
[src-stats-frequency]: ../../crates/novaplot-analysis/src/stats/frequency.rs
[src-stats-hypothesis]: ../../crates/novaplot-analysis/src/stats/hypothesis.rs
[src-stats-nonparametric]: ../../crates/novaplot-analysis/src/stats/nonparametric.rs
[src-stats-normality]: ../../crates/novaplot-analysis/src/stats/normality.rs
[src-stats-outliers]: ../../crates/novaplot-analysis/src/stats/outliers.rs
[src-stats-ptukey]: ../../crates/novaplot-analysis/src/stats/ptukey.rs
[src-stats-timeseries-arima]: ../../crates/novaplot-analysis/src/stats/timeseries/arima.rs
[src-xrd-cif-groups]: ../../crates/novaplot-analysis/src/xrd/cif/groups.rs
[src-xrd-cif-tests]: ../../crates/novaplot-analysis/src/xrd/cif/tests.rs
[src-xrd-pole]: ../../crates/novaplot-analysis/src/xrd/pole.rs
[tests-errors_in_variables]: ../../crates/novaplot-analysis/tests/errors_in_variables.rs
[tests-glm]: ../../crates/novaplot-analysis/tests/glm.rs
[tests-gridding]: ../../crates/novaplot-analysis/tests/gridding.rs
[tests-interpolation]: ../../crates/novaplot-analysis/tests/interpolation.rs
[tests-multiple_regression]: ../../crates/novaplot-analysis/tests/multiple_regression.rs
[tests-multivariate]: ../../crates/novaplot-analysis/tests/multivariate.rs
[tests-nist_lls]: ../../crates/novaplot-analysis/tests/nist_lls.rs
[tests-numerical_references]: ../../crates/novaplot-analysis/tests/numerical_references.rs
[tests-progress]: ../../crates/novaplot-analysis/tests/progress.rs
[tests-regression]: ../../crates/novaplot-analysis/tests/regression.rs
[tests-smooth]: ../../crates/novaplot-analysis/tests/smooth.rs
[tests-spc]: ../../crates/novaplot-analysis/tests/spc.rs
[tests-stats]: ../../crates/novaplot-analysis/tests/stats.rs
[tests-survival_roc]: ../../crates/novaplot-analysis/tests/survival_roc.rs
[tests-time_frequency]: ../../crates/novaplot-analysis/tests/time_frequency.rs
[tests-timeseries]: ../../crates/novaplot-analysis/tests/timeseries.rs
[tests-xrd]: ../../crates/novaplot-analysis/tests/xrd.rs
