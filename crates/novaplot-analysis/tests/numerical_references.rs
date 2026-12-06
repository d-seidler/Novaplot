//! Closed-form reference cases for operations otherwise checked against related analyses.

use std::f64::consts::{PI, TAU};

use novaplot_analysis::calculus::BSpline;
use novaplot_analysis::gridding::empirical_variogram;
use novaplot_analysis::multivariate::{PcaMatrix, PcaOptions, pca};
use novaplot_analysis::regression::{
    Design, RegressionOptions, bands_at, partial_leverage, regress,
};
use novaplot_analysis::signal::{
    Complex64, Daubechies, Detrend, DwtMode, IstftOptions, LombScargleOptions, PeriodogramOptions,
    SpectrogramOptions, WelchOptions, Window, coherence, csd, ifft, istft, lomb_scargle,
    lombscargle, periodogram, rfft, sos_to_ba, spectrogram, waverec, zoom_fft,
};
use novaplot_analysis::stats::timeseries::{AdfLags, adf_test};
use novaplot_analysis::stats::{CorMethod, CorOptions, partial_cor_test};
use novaplot_analysis::xrd::{q_from_two_theta, two_theta_from_q};

// Each closed form uses relative tolerance 1e-10, or absolute 1e-10 for an exact zero.
fn check(got: f64, expected: f64) {
    let tol = if expected == 0.0 {
        1e-10
    } else {
        1e-10 * expected.abs()
    };
    assert!(
        (got - expected).abs() <= tol,
        "got {got}, expected {expected} ± {tol}"
    );
}

fn check_slice(got: &[f64], expected: &[f64]) {
    assert_eq!(got.len(), expected.len());
    for (&g, &e) in got.iter().zip(expected) {
        check(g, e);
    }
}

#[test]
fn delayed_impulse_has_linear_fourier_phase() {
    // At sample 1, an impulse of height 2 gives X(f) = 2 exp(-2πif/fs).
    let x = [0.0, 2.0, 0.0, 0.0];
    let bins = [(2.0, 0.0), (0.0, -2.0), (-2.0, 0.0), (0.0, 2.0)];
    let spectrum = bins.map(|(re, im)| Complex64::new(re, im));
    let half = rfft(&x);
    assert_eq!(half.len(), 3);
    for (got, (re, im)) in half.iter().zip(bins) {
        check(got.re, re);
        check(got.im, im);
    }
    let inverse = ifft(&spectrum);
    assert_eq!(inverse.len(), x.len());
    for (got, expected) in inverse.iter().zip(x) {
        check(got.re, expected);
        check(got.im, 0.0);
    }

    // All three frequencies lie between the 2-Hz FFT bins of this record.
    let zoom = zoom_fft(&x, 0.125, 0.5, 2.5, 3, true).unwrap();
    check_slice(&zoom.frequency, &[0.5, 1.5, 2.5]);
    assert_eq!(zoom.coefficients.len(), 3);
    for (got, f) in zoom.coefficients.iter().zip([0.5, 1.5, 2.5]) {
        let (sin, cos) = (-TAU * f / 8.0).sin_cos();
        check(got.re, 2.0 * cos);
        check(got.im, 2.0 * sin);
    }
}

#[test]
fn rectangular_frames_have_known_density_and_inverse() {
    let x = [0.0, 2.0, 0.0, 0.0, 1.0, 1.0, 1.0, 1.0];
    let fs = 8.0;
    // One-sided density = |X|²/(fs*N), doubled only at interior bins.
    let impulse = [0.125, 0.25, 0.125];
    let dc = [0.5, 0.0, 0.0];
    let opts = SpectrogramOptions {
        window: Window::Rectangular,
        segment_length: Some(4),
        overlap: Some(0),
        detrend: Detrend::None,
        ..Default::default()
    };
    let s = spectrogram(&x, fs, &opts).unwrap();
    check_slice(&s.time, &[0.25, 0.75]);
    check_slice(&s.frequency, &[0.0, 2.0, 4.0]);
    assert_eq!(s.power.len(), 2);
    check_slice(&s.power[0], &impulse);
    check_slice(&s.power[1], &dc);
    let p = periodogram(
        &x[..4],
        fs,
        &PeriodogramOptions {
            detrend: Detrend::None,
            ..Default::default()
        },
    )
    .unwrap();
    check_slice(&p.power, &impulse);

    // Spectrum-scaled STFT coefficients are X/N. Supply both frames by hand.
    let c = Complex64::new;
    let frames = vec![
        vec![c(0.5, 0.0), c(0.0, -0.5), c(-0.5, 0.0)],
        vec![c(1.0, 0.0), c(0.0, 0.0), c(0.0, 0.0)],
    ];
    let inverse = istft(
        &frames,
        fs,
        &IstftOptions {
            window: Window::Rectangular,
            segment_length: Some(4),
            overlap: Some(0),
            boundary: false,
            ..Default::default()
        },
    )
    .unwrap();
    check_slice(&inverse.values, &x);
}

#[test]
fn inverse_haar_from_specified_coefficients() {
    // cA2=5 and cD2=-2 give pair averages 3/√2 and 7/√2.
    // At level one each pair has (left - right)/√2 = -1/√2.
    let coeffs = [
        vec![5.0],
        vec![-2.0],
        vec![-std::f64::consts::FRAC_1_SQRT_2; 2],
    ];
    let x = waverec(&coeffs, &Daubechies::haar(), DwtMode::Symmetric).unwrap();
    check_slice(&x, &[1.0, 2.0, 3.0, 4.0]);
}

#[test]
fn uneven_quarter_cycles_fix_lomb_power_and_false_alarm() {
    let times = [0.0, 1.0, 4.0, 7.0];
    let y = [1.0, 3.0, -1.0, -3.0];
    // At f=1/4, cos=(1,0,1,0), sin=(0,1,0,-1). Their squared norms are 2,
    // and their projections against y are 0 and 6. Raw power = (6²/2)/2.
    let raw = lombscargle(&times, &y, &[PI / 2.0], &LombScargleOptions::default()).unwrap();
    check_slice(&raw, &[9.0]);
    let ls = lomb_scargle(&times, &y, &[0.25]).unwrap();
    check_slice(&ls.power, &[18.0 / 20.0]);
    check_slice(&ls.power_psd, &[9.0 / (20.0 / 3.0)]);
    // Baluev (2008), N=4, z=3/4: single-frequency tail 1/2. With Γ(3/2)=√π/2,
    // τ simplifies to π fmax √(Var(t) z), using population Var(t)=30/4.
    let tau = PI * 0.25 * (7.5_f64 * 0.75).sqrt();
    check(ls.fap_baluev(0.75, 0.25), 1.0 - 0.5 * (-tau).exp());
}

#[test]
fn bands_at_the_mean_have_known_student_widths() {
    // Residuals (1,-1,-1,1) are orthogonal to the intercept and x.
    // SSE=4 on 2 df, h(mean)=1/4. The central 50% t(2) interval has t*=√(2/3).
    let fit = regress(
        &Design::linear(&[-3.0, -1.0, 1.0, 3.0], true),
        &[-2.0, -2.0, 0.0, 4.0],
        &RegressionOptions::default(),
    )
    .unwrap();
    let (conf, pred) = bands_at(&fit, &Design::linear(&[0.0], true), 0.5);
    check_slice(&conf, &[(1.0_f64 / 3.0).sqrt()]);
    check_slice(&pred, &[(5.0_f64 / 3.0).sqrt()]);
}

#[test]
fn added_variable_plot_removes_group_means() {
    let groups = [0.0, 0.0, 1.0, 1.0];
    let x = [1.0, 3.0, 4.0, 8.0];
    let y = [4.0, 10.0, 1.0, 9.0];
    // Projecting on an intercept and a binary group subtracts each group mean.
    let plot =
        partial_leverage(&[&groups, &x], &y, 1, true, &RegressionOptions::default()).unwrap();
    check_slice(&plot.x, &[-1.0, 1.0, -2.0, 2.0]);
    check_slice(&plot.y, &[-3.0, 3.0, -4.0, 4.0]);
    check(plot.slope, 22.0 / 10.0);
}

#[test]
fn rank_one_pca_projects_a_new_observation() {
    // After centring at (2,7), rows are -(1,2), zero, +(1,2). Sample covariance
    // has eigenvalues 5 and 0, and the leading loading is +(1,2)/√5.
    let fit = pca(
        &[&[1.0, 2.0, 3.0], &[5.0, 7.0, 9.0]],
        &PcaOptions {
            matrix: PcaMatrix::Covariance,
        },
    )
    .unwrap();
    check_slice(&fit.eigenvalues, &[5.0, 0.0]);
    check_slice(&fit.project(&[5.0, 13.0]), &[3.0 * 5.0_f64.sqrt(), 0.0]);
}

#[test]
fn empirical_variogram_averages_distinct_pairs_per_bin() {
    // Distances 1, 2, 3 have half squared differences 2, 18, 32.
    // With width 2 the bins are [0,2) and [2,4] and report mean distances.
    let v = empirical_variogram(&[0.0, 1.0, 3.0], &[0.0; 3], &[0.0, 2.0, 8.0], 2, Some(4.0));
    assert_eq!(v.counts, [1, 2]);
    check_slice(&v.lags, &[1.0, 2.5]);
    check_slice(&v.gamma, &[2.0, 25.0]);
}

#[test]
fn adf_with_orthogonal_lag_and_trend() {
    // With no lagged differences the lag column (1,-1,0,-1,1) is orthogonal
    // to both 1 and centred time (-2,-1,0,1,2). Its slope is -6/4.
    // SSE = 11 - 1/5 - 36/4 - 9/10 = 9/10 with 5-3=2 residual df.
    let fit = adf_test(&[1.0, -1.0, 0.0, -1.0, 1.0, 0.0], AdfLags::Fixed(0)).unwrap();
    check(fit.statistic, -20.0_f64.sqrt());
}

#[test]
fn cross_spectrum_of_two_impulse_pairs() {
    // At bin 1 the two X transforms are (1,1) and the Y transforms (1,-i).
    // Folded density uses 2/(fs*N)=1/8 and averages the two cross products.
    let x = [1., 0., 0., 0., 1., 0., 0., 0.];
    let y = [1., 0., 0., 0., 0., 1., 0., 0.];
    let opts = WelchOptions {
        window: Window::Rectangular,
        segment_length: Some(4),
        overlap: Some(0),
        detrend: Detrend::None,
        ..Default::default()
    };
    let cross = csd(&x, &y, 4.0, &opts).unwrap();
    check(cross.value[1].re, 1.0 / 16.0);
    check(cross.value[1].im, -1.0 / 16.0);
    // Both autospectra at bin 1 are 1/8. DC is perfectly coherent,
    // and at Nyquist the two real cross products cancel.
    check_slice(
        &coherence(&x, &y, 4.0, &opts).unwrap().coherence,
        &[1.0, 0.5, 0.0],
    );
}

#[test]
fn cascaded_biquads_multiply_their_polynomials() {
    // (1-z²)(2+z+3z²) and (1-z/2)(1+z/2), z the unit delay.
    let (b, a) = sos_to_ba(&[[1., 0., -1., 1., -0.5, 0.], [2., 1., 3., 1., 0.5, 0.]]);
    check_slice(&b, &[2., 1., 1., -1., -3.]);
    check_slice(&a, &[1., 0., -0.25, 0., 0.]);
}

#[test]
fn partial_correlation_with_a_binary_control() {
    // Removing the two group means gives (-1,1,-2,2) and (-3,3,-4,4).
    // Their centred cross product is 22 and sums of squares are 10 and 50.
    let test = partial_cor_test(
        &[1., 3., 4., 8.],
        &[4., 10., 1., 9.],
        &[&[0., 0., 1., 1.]],
        CorMethod::Pearson,
        &CorOptions::default(),
    )
    .unwrap();
    check(test.estimate, 22.0 / 500.0_f64.sqrt());
    check(test.statistic, 5.5);
    // n-2-controls = 1 df, so the two-sided tail is the Cauchy tail.
    check(test.p_value, 2.0 * (1.0_f64 / 5.5).atan() / PI);
}

#[test]
fn cubic_bspline_derivatives_at_an_interior_point() {
    // Four samples of x³ on [0,1] define a single cubic Bernstein segment.
    let x = [0.0_f64, 0.25, 0.75, 1.0];
    let spline = BSpline::fit(&x, &x.map(|v| v.powi(3)), 3, 0.0).unwrap();
    check_slice(spline.coefficients(), &[0.0, 0.0, 0.0, 1.0]);
    for (order, expected) in [0.125, 0.75, 3.0, 6.0, 0.0].into_iter().enumerate() {
        check(spline.derivative_at(0.5, order), expected);
    }
}

#[test]
fn scattering_vector_at_sixty_degrees() {
    // At 2θ=60°, sin θ=1/2. For λ=2 Å, q=4π sin θ/λ=π Å⁻¹.
    check(q_from_two_theta(60.0, 2.0), PI);
    check(two_theta_from_q(PI, 2.0).unwrap(), 60.0);
}

#[test]
fn global_morlet_power_of_two_fourier_components() {
    use novaplot_analysis::signal::{CwtOptions, cwt};

    let y: Vec<_> = (0..8)
        .map(|t| {
            let a = PI * f64::from(t) / 4.0;
            2.0 * a.cos() + (2.0 * a).cos()
        })
        .collect();
    let scale = 12.0 / PI;
    let wave = cwt(
        &y,
        1.0,
        &CwtOptions {
            smallest_scale: Some(scale),
            scale_spacing: 1.0,
            scale_count: Some(1),
            pad: false,
            ..Default::default()
        },
    )
    .unwrap();
    // Torrence & Compo (1998), Table 1: squared Morlet gain is
    // 2√π s exp(-(sω-6)²) for dt=1 and positive ω. The positive-frequency
    // amplitudes are 1 and 1/2. Averaging over a full period cancels their cross term.
    let gain = 2.0 * PI.sqrt() * scale;
    check_slice(
        &wave.global_power(),
        &[
            gain * ((-9.0_f64).exp() + 0.25),
            2.0 * gain * (1.0 + 0.25 * (-36.0_f64).exp()),
        ],
    );
}

#[test]
fn fitted_lorentzian_between_samples() {
    use novaplot_analysis::peaks::{MultiFitOptions, PeakShape, PeakStart, multi_peak_fit};

    // y = 4/(1+(x-1)²) has centre 1, height 4, FWHM 2 and area 4π.
    let x: Vec<_> = (-6..=8).map(f64::from).collect();
    let y: Vec<_> = x.iter().map(|t| 4.0 / (1.0 + (t - 1.0).powi(2))).collect();
    let start = PeakStart::new(PeakShape::Lorentz, 0.8, 3.7, 2.2);
    let fit = multi_peak_fit(&x, &y, &[start], &MultiFitOptions::default()).unwrap();
    let peak = &fit.peaks[0];
    check(peak.area.value, 4.0 * PI);
    check(peak.fwhm.value, 2.0);
    check(peak.eval(1.5), 16.0 / 5.0);
    check(peak.eval(-0.5), 16.0 / 13.0);
}
