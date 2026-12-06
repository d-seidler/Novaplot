//! Reference tests of the X-ray diffraction numerics (`novaplot_analysis::xrd`).

use novaplot_analysis::xrd::*;

const CU_KA1: f64 = 1.540593;

fn close(a: f64, b: f64, tol: f64) -> bool {
    (a - b).abs() <= tol
}

fn rel_close(a: f64, b: f64, rel: f64) -> bool {
    (a - b).abs() <= rel * b.abs()
}

#[test]
fn si_111_d_spacing() {
    // Si (111) with Cu Kα1: 2θ = 28.443°, d = 3.1356 Å (NIST SRM 640, a = 5.43105 Å;
    // d = a/√3 = 3.13561 Å).
    let d = d_spacing(28.443, CU_KA1);
    assert!(close(d, 3.1356, 3e-4), "d = {d}");
    assert!(close(cubic_a(d, 1, 1, 1), 5.431, 1e-3));
    let tt = two_theta(3.13561, CU_KA1).unwrap();
    assert!(close(tt, 28.443, 3e-3), "2θ = {tt}");
    assert!(close(
        bragg_theta(3.13561, CU_KA1).unwrap(),
        tt / 2.0,
        1e-12
    ));
}

#[test]
fn aln_0002_c_parameter() {
    // AlN (0002) with Cu Kα1 at 2θ ≈ 36.04°: c ≈ 4.98 Å (ICDD 00-025-1133: c = 4.9792 Å).
    let d = d_spacing(36.04, CU_KA1);
    let c = hexagonal_c(d, 2);
    assert!(close(c, 4.98, 5e-3), "c = {c}");
    // AlN (10-10) at a = 3.112 Å: d = a √3 / 2, and back.
    let d100 = 3.112 * 3f64.sqrt() / 2.0;
    let a = hexagonal_a(d100, 1, 0, 0, c).unwrap();
    assert!(close(a, 3.112, 1e-9));
    // (10-12): 1/d² = 4/(3a²) + 4/c².
    let d102 = 1.0 / (4.0 / (3.0 * 3.112f64.powi(2)) + 4.0 / c.powi(2)).sqrt();
    assert!(close(hexagonal_a(d102, 1, 0, 2, c).unwrap(), 3.112, 1e-9));
    assert!(hexagonal_a(2.0, 0, 0, 2, c).is_none());
    assert!(close(strain(4.990, 4.9792), 2.169e-3, 1e-6));
}

#[test]
fn q_and_impossible_angles() {
    // q = 2π/d.
    let q = q_from_two_theta(28.443, CU_KA1);
    assert!(close(
        q,
        2.0 * std::f64::consts::PI / d_spacing(28.443, CU_KA1),
        1e-12
    ));
    assert!(close(two_theta_from_q(q, CU_KA1).unwrap(), 28.443, 1e-9));
    assert!(two_theta(0.5, CU_KA1).is_none(), "λ/2d > 1");
    assert!(two_theta_from_q(9.0, CU_KA1).is_none());
    assert!(d_spacing(0.0, CU_KA1).is_nan());
    assert!(d_spacing(200.0, CU_KA1).is_nan());
    assert!(close(tilt(17.62, 34.56), 0.34, 1e-12));
}

#[test]
fn anode_lines_and_metadata() {
    let cu = Anode::Cu.lines();
    assert_eq!(
        (cu.ka1, cu.ka2, cu.kb, cu.ka2_ratio),
        (1.540593, 1.544414, 1.392250, 0.5)
    );
    // 2:1 weighted mean: (2·1.540593 + 1.544414) / 3.
    assert!(close(cu.ka_mean(), 1.541867, 1e-6));
    for a in Anode::ALL {
        let w = a.lines();
        assert!(w.kb < w.ka1 && w.ka1 < w.ka2, "{}", a.symbol());
        assert_eq!(Anode::from_ka1(w.ka1), Some(a));
    }

    let m = |pairs: &[(&str, &str)]| -> Vec<(String, String)> {
        pairs
            .iter()
            .map(|(k, v)| (k.to_string(), v.to_string()))
            .collect()
    };
    // XRDML keys as written by novaplot-io.
    let w = wavelength_from_metadata(&m(&[
        ("format", "XRDML"),
        ("wavelength kAlpha1 (Angstrom)", "1.5405980"),
        ("wavelength kAlpha2 (Angstrom)", "1.5444260"),
        ("wavelength kBeta (Angstrom)", "1.3922500"),
        ("wavelength ratioKAlpha2KAlpha1", "0.5000"),
    ]))
    .unwrap();
    assert_eq!(
        (w.ka1, w.ka2, w.kb, w.ka2_ratio),
        (1.540598, 1.544426, 1.39225, 0.5)
    );
    // RAS keys, with unit text in the value.
    let w = wavelength_from_metadata(&m(&[
        ("wavelength alpha1", "1.54059 Å"),
        ("wavelength alpha2", "0.1544390 nm"),
    ]))
    .unwrap();
    assert_eq!(w.ka1, 1.54059);
    assert!(close(w.ka2, 1.54439, 1e-12));
    assert_eq!(w.kb, 1.392250, "Kβ filled in from the Cu table");
    // Only Kα1 of an unknown source: nothing to strip.
    let w = wavelength_from_metadata(&m(&[("wavelength alpha1", "1.0")])).unwrap();
    assert_eq!((w.ka2, w.ka2_ratio), (1.0, 0.0));
    assert!(wavelength_from_metadata(&m(&[("format", "RAS")])).is_none());
}

fn pseudo_voigt(x: f64, centre: f64, fwhm: f64, eta: f64, height: f64) -> f64 {
    let u = (x - centre) / (fwhm / 2.0);
    height * (eta / (1.0 + u * u) + (1.0 - eta) * (-std::f64::consts::LN_2 * u * u).exp())
}

fn trapezoid(x: &[f64], y: &[f64]) -> f64 {
    x.windows(2)
        .zip(y.windows(2))
        .map(|(x, y)| 0.5 * (x[1] - x[0]) * (y[0] + y[1]))
        .sum()
}

#[test]
fn kalpha2_stripping_removes_doublet() {
    // Synthetic Cu Kα1 + Kα2 doublet: pseudo-Voigts at 2θ₁ = 40° and the Kα2 position
    // 2θ₂ = 2 asin(λ₂/λ₁ sin θ₁), Kα2 half as strong.
    let w = Anode::Cu.lines();
    let (p1, fwhm, eta) = (40.0, 0.08, 0.5);
    let p2 = two_theta(d_spacing(p1, w.ka1), w.ka2).unwrap();
    // Split ≈ 2 tan θ Δλ/λ = 0.1034°.
    assert!(close(p2 - p1, 0.1034, 5e-4), "split {}", p2 - p1);
    // Steps of FWHM/16 and FWHM/8 (linear interpolation needs a few points per FWHM).
    for step in [0.005, 0.01] {
        let x: Vec<f64> = (0..)
            .map(|i| 38.0 + step * f64::from(i))
            .take_while(|&x| x <= 42.0)
            .collect();
        let k1: Vec<f64> = x
            .iter()
            .map(|&x| pseudo_voigt(x, p1, fwhm, eta, 1000.0))
            .collect();
        let k2: Vec<f64> = x
            .iter()
            .map(|&x| pseudo_voigt(x, p2, fwhm, eta, 500.0))
            .collect();
        let y: Vec<f64> = k1.iter().zip(&k2).map(|(a, b)| a + b).collect();
        let stripped = strip_kalpha2(&x, &y, &w);
        let residual: Vec<f64> = stripped
            .iter()
            .zip(&k1)
            .map(|(s, a)| (s - a).abs())
            .collect();
        let frac = trapezoid(&x, &residual) / trapezoid(&x, &k2);
        assert!(frac < 0.02, "step {step}: residual Kα2 area {frac}");

        // Descending input gives the same result.
        let xr: Vec<f64> = x.iter().rev().copied().collect();
        let yr: Vec<f64> = y.iter().rev().copied().collect();
        let mut back = strip_kalpha2(&xr, &yr, &w);
        back.reverse();
        assert!(back.iter().zip(&stripped).all(|(a, b)| close(*a, *b, 1e-9)));
    }
    // Invalid input is returned unchanged.
    assert_eq!(strip_kalpha2(&[1.0, 2.0], &[3.0], &w), vec![3.0]);
    assert_eq!(
        strip_kalpha2(&[2.0, 1.0, 3.0], &[1.0, 2.0, 3.0], &w),
        vec![1.0, 2.0, 3.0]
    );
}

#[test]
fn scherrer_cullity_example() {
    // Cullity & Stock, Elements of X-Ray Diffraction, §5-2: λ = 1.5 Å, θ = 49°, K = 0.9,
    // t = 500 Å gives B = 0.9 · 1.5 / (500 cos 49°) = 4.1155e-3 rad = 0.23580°.
    let t = scherrer(0.23580, 98.0, 1.5, 0.9);
    assert!(close(t, 50.0, 0.05), "t = {t} nm");
    assert!(scherrer(0.0, 98.0, 1.5, 0.9).is_nan());
}

#[test]
fn breadth_correction_and_caglioti() {
    assert!(close(
        correct_breadth(0.5, 0.3, Broadening::Gaussian).unwrap(),
        0.4,
        1e-12
    ));
    assert!(close(
        correct_breadth(0.5, 0.3, Broadening::Lorentzian).unwrap(),
        0.2,
        1e-12
    ));
    // Parabolic: 0.5 − 0.09/0.5 = 0.32.
    assert!(close(
        correct_breadth(0.5, 0.3, Broadening::Voigt).unwrap(),
        0.32,
        1e-12
    ));
    assert!(correct_breadth(0.3, 0.3, Broadening::Gaussian).is_err());
    assert!(correct_breadth(-1.0, 0.0, Broadening::Lorentzian).is_err());

    // At 2θ = 90°, tan θ = 1: FWHM² = U + V + W.
    let c = Caglioti {
        u: 0.01,
        v: -0.005,
        w: 0.004,
    };
    assert!(close(c.fwhm_at(90.0).unwrap(), 0.009f64.sqrt(), 1e-12));
    assert!(
        Caglioti {
            u: 0.0,
            v: -1.0,
            w: 0.0
        }
        .fwhm_at(60.0)
        .is_none()
    );

    assert_eq!(integral_breadth(10.0, 4.0), Some(2.5));
    assert_eq!(integral_breadth(10.0, 0.0), None);
    // Gaussian: β = FWHM · ½√(π/ln2) = 1.0645 FWHM; Lorentzian: β = π/2 · FWHM.
    assert!(close(
        pseudo_voigt_integral_breadth(1.0, 0.0),
        1.064467,
        1e-6
    ));
    assert!(close(
        pseudo_voigt_integral_breadth(1.0, 1.0),
        std::f64::consts::FRAC_PI_2,
        1e-12
    ));
}

const ANGLES: [f64; 6] = [30.0, 40.0, 50.0, 60.0, 70.0, 80.0];

#[test]
fn williamson_hall_recovers_synthetic_size_and_strain() {
    // β = K λ / (D cos θ) + 4 ε tan θ (radians) for D = 25 nm, ε = 0.002.
    // (No published worked example with full data is used: the synthetic case is exact.)
    let (d_nm, eps, k) = (25.0, 0.002, 0.9);
    let points: Vec<(f64, f64)> = ANGLES
        .iter()
        .map(|&tt| {
            let t = (tt / 2.0f64).to_radians();
            let b = k * CU_KA1 / (d_nm * 10.0 * t.cos()) + 4.0 * eps * t.tan();
            (tt, b.to_degrees())
        })
        .collect();
    let r = williamson_hall(&points, CU_KA1, k).unwrap();
    assert!(rel_close(r.size_nm, d_nm, 0.01), "{r:?}");
    assert!(rel_close(r.strain, eps, 0.01), "{r:?}");
    assert!(close(r.r2, 1.0, 1e-12));
    assert!(r.se_size < 1e-6 && r.se_strain < 1e-9);

    // With noise the errors are finite and the values still close.
    let noisy: Vec<(f64, f64)> = points
        .iter()
        .enumerate()
        .map(|(i, &(tt, b))| (tt, b * (1.0 + if i % 2 == 0 { 0.01 } else { -0.01 })))
        .collect();
    let r = williamson_hall(&noisy, CU_KA1, k).unwrap();
    assert!(
        rel_close(r.size_nm, d_nm, 0.1) && r.se_size > 0.0 && r.r2 < 1.0,
        "{r:?}"
    );

    assert!(williamson_hall(&points[..1], CU_KA1, k).is_err());
    assert!(williamson_hall(&[(30.0, 0.1), (30.0, 0.2)], CU_KA1, k).is_err());
    assert!(williamson_hall(&[(30.0, 0.1), (40.0, -0.2)], CU_KA1, k).is_err());
    let two = williamson_hall(&points[..2], CU_KA1, k).unwrap();
    assert!(two.se_size.is_nan());
}

#[test]
fn size_strain_plot_recovers_synthetic_size_and_strain() {
    // Lorentzian size breadth β*_L = K/D and Gaussian strain breadth β*_G = 2 ε d*
    // (reciprocal units), combined as β*² = β*_L β* + β*_G² (the model of the plot).
    let (d_nm, eps, k) = (40.0, 0.0015, 0.9);
    let points: Vec<(f64, f64)> = ANGLES
        .iter()
        .map(|&tt| {
            let t = (tt / 2.0f64).to_radians();
            let dstar = 2.0 * t.sin() / CU_KA1;
            let (bl, bg) = (k / (d_nm * 10.0), 2.0 * eps * dstar);
            let bs = (bl + (bl * bl + 4.0 * bg * bg).sqrt()) / 2.0;
            (tt, (bs * CU_KA1 / t.cos()).to_degrees())
        })
        .collect();
    let r = size_strain_plot(&points, CU_KA1, k).unwrap();
    assert!(rel_close(r.size_nm, d_nm, 0.01), "{r:?}");
    assert!(rel_close(r.strain, eps, 0.01), "{r:?}");
    assert!(size_strain_plot(&[], CU_KA1, k).is_err());
}

#[test]
fn rocking_curve_and_dislocation_density() {
    let m = rocking_metrics(0.05, 17.40, 34.56).unwrap();
    assert!(close(m.fwhm_arcsec, 180.0, 1e-9));
    assert!(close(m.tilt_deg, 0.12, 1e-12));
    assert!(rocking_metrics(0.0, 17.4, 34.56).is_err());

    // β = 300″ = 1.454441e-3 rad, b = c(GaN) = 5.185 Å = 5.185e-8 cm:
    // N = β² / (4.35 b²) = 2.115399e-6 / (4.35 · 2.688423e-15) = 1.80886e8 cm⁻².
    let beta = arcsec_to_rad(300.0);
    assert!(close(beta, 1.454441e-3, 1e-9));
    let n = screw_density(beta, rocking::GAN_B_SCREW);
    assert!(rel_close(n, 1.80886e8, 1e-4), "N = {n:e}");
    // β = 0.1° = 1.745329e-3 rad, b = a(AlN) = 3.112 Å:
    // N = 3.046174e-6 / (4.35 · 9.684544e-16) = 7.23077e8 cm⁻².
    let n = edge_density(0.1f64.to_radians(), rocking::ALN_B_EDGE);
    assert!(rel_close(n, 7.23077e8, 1e-4), "N = {n:e}");
    assert!(edge_density(1e-3, 0.0).is_nan());
}

#[test]
fn reference_list_reading_and_identification() {
    let text = "# phase = Si\n\
                # Si, NIST SRM 640\n\
                d (Å),I,h,k,l\n\
                3.1356,100,1,1,1\n\
                1.9201,55,2,2,0\n\
                1.6375,30,3,1,1\n";
    let lines = read_reference_csv(text).unwrap();
    assert_eq!(lines.len(), 3);
    assert_eq!(lines[0].hkl, Some((1, 1, 1)));
    assert_eq!(lines[1].phase, "Si");
    assert_eq!(lines[2].intensity, 30.0);

    let at = lines_at(&lines, CU_KA1);
    assert!(close(at[0].0, 28.443, 2e-3) && at[0].1 == 100.0);
    assert!(close(at[1].1, 55.0, 1e-12));
    let hits = identify(47.32, CU_KA1, &lines, 0.2);
    assert_eq!(hits.len(), 1);
    assert_eq!(hits[0].0.hkl, Some((2, 2, 0)));
    assert!(identify(60.0, CU_KA1, &lines, 0.2).is_empty());

    // 2θ column, semicolon delimiter and decimal comma, phase column.
    let text = "2θ;I/I0;phase\n36,04;100;AlN\n28,443;80;Si\n";
    let lines = read_reference_csv(text).unwrap();
    assert!(close(lines[0].d, d_spacing(36.04, CU_KA1), 1e-12));
    assert_eq!(lines[1].phase, "Si");
    assert!(lines[0].hkl.is_none());
    // Sorted by |Δ|.
    let hits = identify(32.0, CU_KA1, &lines, 5.0);
    assert_eq!(hits[0].0.phase, "Si");
    assert!(close(hits[0].1, 32.0 - 28.443, 1e-9));
    assert!(close(hits[1].1, 32.0 - 36.04, 1e-9));

    // No header: d, I, h, k, l separated by whitespace; wavelength comment for 2θ lists.
    let lines = read_reference_csv("2.4895 100 0 0 2\n1.555 20 1 0 2\n").unwrap();
    assert_eq!(lines[0].hkl, Some((0, 0, 2)));
    let lines = read_reference_csv("# lambda = 0.709317\n2theta\n13.0\n").unwrap();
    assert!(close(lines[0].d, d_spacing(13.0, 0.709317), 1e-12));

    assert!(read_reference_csv("").is_err());
    assert!(read_reference_csv("I,h\n1,2\n").is_err());
    assert!(read_reference_csv("d,I\nabc,1\n").is_err());
    assert!(read_reference_csv("d,I\n-1,1\n").is_err());
}

#[test]
fn peak_table_row() {
    let r = peak_row(28.443, 0.1, 25.0, 200.0, 0.4, CU_KA1);
    assert!(close(r.d, 3.1356, 3e-4));
    assert!(close(r.integral_breadth, 0.125, 1e-12));
    assert!(
        peak_row(28.443, 0.1, 25.0, 0.0, 0.4, CU_KA1)
            .integral_breadth
            .is_nan()
    );
}
