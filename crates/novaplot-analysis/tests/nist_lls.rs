//! NIST StRD linear least-squares reference tests.
//!
//! Every dataset in `tests/data/nist/lls` is fitted and compared with the certified values by
//! the log relative error (LRE, number of agreeing significant digits; absolute error where
//! the certified value is 0). Acceptance: coefficients and their standard deviations to 9
//! digits (Filip, Wampler4 and Wampler5: 7), R², residual SD and the ANOVA F to 7.
//! The double-double QR actually reaches the full 15 printed digits on every dataset,
//! so the tests require more than the acceptance minimum (see `MIN_LRE`).

use std::path::PathBuf;

use novaplot_analysis::regression::glm::{Family, GlmOptions, glm};
use novaplot_analysis::regression::{Design, Regression, RegressionOptions, regress};

/// Digits demanded from every certified value (NIST prints 15).
const MIN_LRE: f64 = 12.0;

/// A parsed NIST StRD linear dataset.
struct Dataset {
    certified: Vec<f64>,
    certified_sd: Vec<f64>,
    residual_sd: f64,
    r_squared: f64,
    /// Regression row of the ANOVA table: df, SS, MS, F.
    anova_model: (usize, f64, f64, f64),
    /// Residual row: df, SS, MS.
    anova_error: (usize, f64, f64),
    y: Vec<f64>,
    /// Predictor columns.
    x: Vec<Vec<f64>>,
}

fn parse(name: &str) -> Dataset {
    let path = PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .join("tests/data/nist/lls")
        .join(format!("{name}.dat"));
    let text = std::fs::read_to_string(&path).unwrap_or_else(|e| panic!("{path:?}: {e}"));
    let num = |t: &str| -> f64 { t.parse().unwrap_or_else(|e| panic!("{name}: {t:?}: {e}")) };
    let mut ds = Dataset {
        certified: Vec::new(),
        certified_sd: Vec::new(),
        residual_sd: f64::NAN,
        r_squared: f64::NAN,
        anova_model: (0, f64::NAN, f64::NAN, f64::NAN),
        anova_error: (0, f64::NAN, f64::NAN),
        y: Vec::new(),
        x: Vec::new(),
    };
    let mut in_data = false;
    for line in text.lines() {
        let tok: Vec<&str> = line.split_whitespace().collect();
        if tok.is_empty() {
            continue;
        }
        if in_data {
            let v: Vec<f64> = tok.iter().map(|t| num(t)).collect();
            if ds.x.is_empty() {
                ds.x = vec![Vec::new(); v.len() - 1];
            }
            ds.y.push(v[0]);
            for (c, xv) in ds.x.iter_mut().zip(&v[1..]) {
                c.push(*xv);
            }
        } else if tok[0] == "Data:" {
            // The data table header names the columns ("Data:  y  x"); the other "Data:" line
            // describes the dataset ("Data:  1 Response").
            in_data = tok.get(1) == Some(&"y");
        } else if tok.len() == 3
            && tok[0].starts_with('B')
            && tok[0][1..].chars().all(|c| c.is_ascii_digit())
        {
            ds.certified.push(num(tok[1]));
            ds.certified_sd.push(num(tok[2]));
        } else if tok.len() == 3 && tok[0] == "Standard" && tok[1] == "Deviation" {
            ds.residual_sd = num(tok[2]);
        } else if tok.len() == 2 && tok[0] == "R-Squared" {
            ds.r_squared = num(tok[1]);
        } else if tok.len() == 5 && tok[0] == "Regression" {
            ds.anova_model = (
                tok[1].parse().unwrap(),
                num(tok[2]),
                num(tok[3]),
                num(tok[4]),
            );
        } else if tok.len() == 4 && tok[0] == "Residual" {
            ds.anova_error = (tok[1].parse().unwrap(), num(tok[2]), num(tok[3]));
        }
    }
    assert!(
        !ds.y.is_empty()
            && !ds.certified.is_empty()
            && ds.residual_sd.is_finite()
            && ds.r_squared.is_finite()
            && ds.anova_model.1.is_finite()
            && ds.anova_error.1.is_finite(),
        "{name}: incomplete parse"
    );
    ds
}

/// Log relative error: agreeing significant digits (absolute error for a certified 0),
/// capped at 15.
fn lre(est: f64, cert: f64) -> f64 {
    if est == cert {
        return 15.0;
    }
    let err = if cert == 0.0 {
        est.abs()
    } else {
        ((est - cert) / cert).abs()
    };
    (-err.log10()).min(15.0)
}

#[derive(Clone, Copy)]
enum Model {
    Polynomial(usize),
    NoIntercept,
    Multiple,
}

#[test]
fn gaussian_identity_glm_matches_norris_certificate() {
    // Gaussian identity-link deviance is residual SS, dispersion is SS/(n-p).
    // Compare IRLS directly to Norris.dat, allowing 1e-10 relative error.
    let ds = parse("Norris");
    let fit = glm(
        &Design::linear(&ds.x[0], true),
        &ds.y,
        &GlmOptions::new(Family::Gaussian),
    )
    .unwrap();
    assert!(fit.converged);
    assert_eq!(fit.df_residual, ds.anova_error.0);
    assert_eq!(fit.coefficients.len(), ds.certified.len());
    assert_eq!(fit.std_errors.len(), ds.certified_sd.len());
    for (got, certified) in fit
        .coefficients
        .iter()
        .zip(&ds.certified)
        .chain(fit.std_errors.iter().zip(&ds.certified_sd))
        .chain([
            (&fit.deviance, &ds.anova_error.1),
            (&fit.dispersion, &ds.anova_error.2),
        ])
    {
        assert!(
            lre(*got, *certified) >= 10.0,
            "Norris: got {got}, certified {certified}"
        );
    }
}

/// Fits `name` and checks every certified value. `coef_min` is the digits demanded from the
/// coefficients and standard deviations.
fn check(name: &str, model: Model, coef_min: f64) -> Regression {
    let ds = parse(name);
    let design = match model {
        Model::Polynomial(order) => Design::polynomial(&ds.x[0], order, true),
        Model::NoIntercept => Design::linear(&ds.x[0], false),
        Model::Multiple => {
            let cols: Vec<&[f64]> = ds.x.iter().map(|c| c.as_slice()).collect();
            Design::multiple(&cols, true)
        }
    };
    let reg = regress(&design, &ds.y, &RegressionOptions::default())
        .unwrap_or_else(|e| panic!("{name}: {e}"));
    assert_eq!(reg.coefficients.len(), ds.certified.len(), "{name}");
    assert_eq!(reg.n_used, ds.y.len(), "{name}");

    let mut worst_coef = 15.0_f64;
    let mut worst_sd = 15.0_f64;
    for j in 0..ds.certified.len() {
        let lc = lre(reg.coefficients[j], ds.certified[j]);
        let ls = lre(reg.std_errors[j], ds.certified_sd[j]);
        worst_coef = worst_coef.min(lc);
        worst_sd = worst_sd.min(ls);
        assert!(
            lc >= coef_min,
            "{name}: B{j} = {:e}, certified {:e} (LRE {lc:.1})",
            reg.coefficients[j],
            ds.certified[j]
        );
        assert!(
            ls >= coef_min,
            "{name}: sd(B{j}) = {:e}, certified {:e} (LRE {ls:.1})",
            reg.std_errors[j],
            ds.certified_sd[j]
        );
    }
    let stats = [
        ("residual SD", reg.residual_std_dev, ds.residual_sd),
        ("R²", reg.r_squared, ds.r_squared),
        ("model SS", reg.anova.model.ss, ds.anova_model.1),
        ("model MS", reg.anova.model.ms, ds.anova_model.2),
        ("residual SS", reg.anova.error.ss, ds.anova_error.1),
        ("residual MS", reg.anova.error.ms, ds.anova_error.2),
    ];
    let mut worst_stat = 15.0_f64;
    for (what, est, cert) in stats {
        let l = lre(est, cert);
        worst_stat = worst_stat.min(l);
        assert!(
            l >= 7.0,
            "{name}: {what} = {est:e}, certified {cert:e} (LRE {l:.1})"
        );
    }
    let f_cert = ds.anova_model.3;
    if f_cert.is_infinite() {
        assert!(
            reg.anova.f_value > 1e20,
            "{name}: F = {}",
            reg.anova.f_value
        );
        assert_eq!(reg.anova.p_value, 0.0, "{name}");
    } else {
        let l = lre(reg.anova.f_value, f_cert);
        worst_stat = worst_stat.min(l);
        assert!(
            l >= 7.0,
            "{name}: F = {}, certified {f_cert} (LRE {l:.1})",
            reg.anova.f_value
        );
    }
    assert_eq!(reg.anova.model.df, ds.anova_model.0, "{name}");
    assert_eq!(reg.anova.error.df, ds.anova_error.0, "{name}");
    eprintln!(
        "{name}: LRE coefficients {worst_coef:.1}, std devs {worst_sd:.1}, statistics {worst_stat:.1}"
    );
    reg
}

/// Every dataset in `tests/data/nist/lls` with its model; a failure message names the dataset.
#[test]
fn all_datasets_match_certified_values() {
    let datasets = [
        ("Norris", Model::Polynomial(1)),
        ("Pontius", Model::Polynomial(2)),
        ("NoInt1", Model::NoIntercept),
        ("NoInt2", Model::NoIntercept),
        ("Filip", Model::Polynomial(10)),
        ("Longley", Model::Multiple),
        ("Wampler1", Model::Polynomial(5)),
        ("Wampler2", Model::Polynomial(5)),
        ("Wampler3", Model::Polynomial(5)),
        ("Wampler4", Model::Polynomial(5)),
        ("Wampler5", Model::Polynomial(5)),
    ];
    for (name, model) in datasets {
        let reg = check(name, model, MIN_LRE);
        match name {
            "Norris" => assert!(reg.pearson_r.unwrap() > 0.999),
            "NoInt1" => assert!(!reg.anova.corrected_total),
            _ => {}
        }
    }
}
