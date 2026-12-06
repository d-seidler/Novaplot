//! Analysis of variance and post-hoc comparisons (STA-04, STA-11), following R.
//!
//! | Function | R |
//! |---|---|
//! | [`anova_one_way`] | `aov(y ~ g)`, `oneway.test(var.equal = TRUE)` |
//! | [`anova_welch`] | `oneway.test(y ~ g)` |
//! | [`anova_factorial`] | `aov(y ~ a * b * c)` (Type I), `car::Anova(type = 2 / 3)` |
//! | [`anova_repeated`] | `aov(y ~ cond + Error(subject/cond))`, `car::Anova(idata=, idesign=)` |
//! | [`post_hoc`] | `TukeyHSD`, `pairwise.t.test`, `DescTools::PostHocTest`, `rstatix::games_howell_test` |
//!
//! # Input
//!
//! Responses come as one slice, factors as parallel slices of group labels (any `Ord +
//! Display` type: text labels, integer codes). Rows with a non-finite response are dropped;
//! the levels of a factor are its distinct labels in ascending order (R's default factor
//! order for text), levels without any remaining response are dropped.
//!
//! # Sums of squares
//!
//! [`anova_factorial`] fits the full factorial model (or only the main effects, see
//! [`AnovaOptions::interactions`]) with sum-to-zero contrasts (R `contr.sum`) by orthogonal
//! projections (modified Gram–Schmidt, twice), so unbalanced and even empty cells work
//! (aliased columns are dropped and the degrees of freedom reduced). For a term `T`:
//!
//! - **Type I** (sequential, R `aov`/`anova`): `SS(T | terms before T)`.
//! - **Type II** (`car::Anova(type = 2)`): `SS(T | all terms not containing T)`.
//! - **Type III** (`car::Anova(type = 3)` with `contr.sum`):
//!   `SS(T | all other terms)`.
//!
//! All three agree for balanced data.

use std::collections::BTreeMap;
use std::fmt::Display;

use statrs::distribution::{ChiSquared, ContinuousCDF};

use super::ptukey::{ptukey, qtukey};
use super::{
    Alternative, HypothesisTest, NeumaierSum, PValues, SampleSummary, StatsError, central_moments,
    check_alpha,
};
use crate::fit::{f_sf, student_t_quantile, student_t_sf};

/// Which sums of squares [`anova_factorial`] computes (see the module docs).
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum SsType {
    /// Sequential sums of squares in term order (R `aov`).
    I,
    /// Each term adjusted for all terms that do not contain it (`car::Anova(type = 2)`).
    II,
    /// Each term adjusted for all other terms, with sum-to-zero contrasts
    /// (`car::Anova(type = 3)` with `contr.sum`). The default.
    #[default]
    III,
}

/// One effect (or the residual) line of an ANOVA table.
#[derive(Clone, Debug, PartialEq)]
pub struct AnovaTerm {
    /// Name of the source: a factor name, an interaction like `"a:b"`, `"Residuals"`, or
    /// `"Subject"` in [`RepeatedMeasuresAnova::subjects`].
    pub source: String,
    /// Degrees of freedom.
    pub df: f64,
    /// Sum of squares.
    pub ss: f64,
    /// Mean square `ss / df` (NaN for df = 0).
    pub ms: f64,
    /// F statistic `ms / ms(residuals)` (NaN for the residual line or df = 0).
    pub f_value: f64,
    /// Upper-tail p-value of the F statistic (NaN where F is).
    pub p_value: f64,
}

impl AnovaTerm {
    fn new(source: impl Into<String>, ss: f64, df: f64, ms_error: f64, df_error: f64) -> Self {
        let ms = if df > 0.0 { ss / df } else { f64::NAN };
        let f_value = ms / ms_error;
        Self {
            source: source.into(),
            df,
            ss,
            ms,
            f_value,
            p_value: f_sf(f_value, df, df_error),
        }
    }

    fn residual(source: &str, ss: f64, df: f64) -> Self {
        Self {
            source: source.into(),
            df,
            ss,
            ms: ss / df,
            f_value: f64::NAN,
            p_value: f64::NAN,
        }
    }
}

/// An ANOVA table: effect lines and the residual line.
#[derive(Clone, Debug, PartialEq)]
pub struct AnovaTable {
    /// Type of the sums of squares of [`AnovaTable::terms`].
    pub ss_type: SsType,
    /// One line per model term: main effects in factor order, then two-way interactions,
    /// then three-way (R's term order).
    pub terms: Vec<AnovaTerm>,
    /// Residual (within-cell error) line.
    pub residuals: AnovaTerm,
    /// Number of observations used.
    pub n: usize,
    /// Number of dropped observations (non-finite response).
    pub missing: usize,
}

/// Size, mean and SD of one group (factor level).
#[derive(Clone, Debug, PartialEq)]
pub struct GroupSummary {
    /// Level label.
    pub level: String,
    /// Number of observations.
    pub n: usize,
    /// Group mean.
    pub mean: f64,
    /// Sample standard deviation (`n − 1` denominator; NaN for one value).
    pub sd: f64,
}

/// Result of [`anova_one_way`].
#[derive(Clone, Debug, PartialEq)]
pub struct OneWayAnova {
    /// The ANOVA table with one term named `"group"`.
    pub table: AnovaTable,
    /// Summaries of the groups in level order.
    pub groups: Vec<GroupSummary>,
}

/// Model options of [`anova_factorial`].
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct AnovaOptions {
    /// Type of the sums of squares. Default Type III.
    pub ss_type: SsType,
    /// Include all interactions (`a * b * c`, default) or only the main effects
    /// (`a + b + c`).
    pub interactions: bool,
}

impl Default for AnovaOptions {
    fn default() -> Self {
        Self {
            ss_type: SsType::III,
            interactions: true,
        }
    }
}

/// Responses grouped by the levels of one factor.
struct Grouped {
    levels: Vec<String>,
    data: Vec<Vec<f64>>,
    missing: usize,
}

/// Groups the finite `values` by `groups`; needs 2 non-empty groups.
fn group<K: Ord + Display>(values: &[f64], groups: &[K]) -> Result<Grouped, StatsError> {
    if values.len() != groups.len() {
        return Err(StatsError::LengthMismatch {
            a: values.len(),
            b: groups.len(),
        });
    }
    let mut map: BTreeMap<&K, Vec<f64>> = BTreeMap::new();
    let mut missing = 0;
    for (&v, k) in values.iter().zip(groups) {
        if v.is_finite() {
            map.entry(k).or_default().push(v);
        } else {
            missing += 1;
        }
    }
    if map.len() < 2 {
        return Err(StatsError::InvalidParameter(format!(
            "need at least 2 groups, got {}",
            map.len()
        )));
    }
    let (levels, data) = map.into_iter().map(|(k, v)| (k.to_string(), v)).unzip();
    Ok(Grouped {
        levels,
        data,
        missing,
    })
}

fn summarize(level: &str, x: &[f64]) -> GroupSummary {
    let mo = central_moments(x);
    GroupSummary {
        level: level.to_string(),
        n: x.len(),
        mean: mo.mean,
        sd: if x.len() > 1 {
            mo.sd_sample(x.len())
        } else {
            f64::NAN
        },
    }
}

/// Between-group and within-group sums of squares of grouped data.
fn one_way_ss(groups: &[GroupSummary], data: &[Vec<f64>]) -> (f64, f64) {
    let total: usize = groups.iter().map(|g| g.n).sum();
    let mut grand = NeumaierSum::default();
    groups
        .iter()
        .for_each(|g| grand.add(g.n as f64 * g.mean / total as f64));
    let grand = grand.total();
    let mut between = NeumaierSum::default();
    let mut within = NeumaierSum::default();
    for (g, x) in groups.iter().zip(data) {
        between.add(g.n as f64 * (g.mean - grand) * (g.mean - grand));
        x.iter()
            .for_each(|v| within.add((v - g.mean) * (v - g.mean)));
    }
    (between.total(), within.total())
}

/// Classic one-way ANOVA (equal variances), like R `summary(aov(values ~ groups))`.
///
/// `SS_between = Σ nᵢ (ȳᵢ − ȳ)²` with `k − 1` and `SS_within = Σ (y − ȳᵢ)²` with `N − k`
/// degrees of freedom, `F = MS_between / MS_within`. Needs 2 groups and more values than
/// groups.
pub fn anova_one_way<K: Ord + Display>(
    values: &[f64],
    groups: &[K],
) -> Result<OneWayAnova, StatsError> {
    let g = group(values, groups)?;
    let summaries: Vec<GroupSummary> = g
        .levels
        .iter()
        .zip(&g.data)
        .map(|(l, x)| summarize(l, x))
        .collect();
    let k = summaries.len();
    let n: usize = summaries.iter().map(|s| s.n).sum();
    if n <= k {
        return Err(StatsError::TooFewValues {
            needed: k + 1,
            got: n,
        });
    }
    let (between, within) = one_way_ss(&summaries, &g.data);
    if between == 0.0 && within == 0.0 {
        return Err(StatsError::ConstantData);
    }
    let df_error = (n - k) as f64;
    let residuals = AnovaTerm::residual("Residuals", within, df_error);
    let term = AnovaTerm::new("group", between, (k - 1) as f64, residuals.ms, df_error);
    Ok(OneWayAnova {
        table: AnovaTable {
            ss_type: SsType::I,
            terms: vec![term],
            residuals,
            n,
            missing: g.missing,
        },
        groups: summaries,
    })
}

/// Welch's one-way ANOVA (unequal variances), like R `oneway.test(values ~ groups)`.
///
/// With weights `wᵢ = nᵢ/sᵢ²`, `W = Σwᵢ`, `ȳ_w = Σwᵢȳᵢ/W` and
/// `λ = Σ (1 − wᵢ/W)²/(nᵢ − 1) / (k² − 1)`:
/// `F = Σwᵢ(ȳᵢ − ȳ_w)²/(k − 1) / (1 + 2(k − 2)λ)` with `k − 1` and `1/(3λ)` degrees of
/// freedom. Needs 2 groups of at least 2 values, none of them constant. The result has the
/// upper-tail p-value as `two_sided` (the one-sided p-values are NaN) and no estimate.
pub fn anova_welch<K: Ord + Display>(
    values: &[f64],
    groups: &[K],
) -> Result<HypothesisTest, StatsError> {
    let g = group(values, groups)?;
    let mut samples = Vec::with_capacity(g.data.len());
    for x in &g.data {
        if x.len() < 2 {
            return Err(StatsError::TooFewValues {
                needed: 2,
                got: x.len(),
            });
        }
        let s = summarize("", x);
        if s.sd == 0.0 {
            return Err(StatsError::ConstantData);
        }
        samples.push(SampleSummary {
            n: s.n,
            missing: 0,
            mean: s.mean,
            sd: s.sd,
        });
    }
    let k = samples.len() as f64;
    let w: Vec<f64> = samples.iter().map(|s| s.n as f64 / (s.sd * s.sd)).collect();
    let sw: f64 = w.iter().sum();
    let mean_w = w.iter().zip(&samples).map(|(w, s)| w * s.mean).sum::<f64>() / sw;
    let num = w
        .iter()
        .zip(&samples)
        .map(|(w, s)| w * (s.mean - mean_w) * (s.mean - mean_w))
        .sum::<f64>()
        / (k - 1.0);
    let lambda = w
        .iter()
        .zip(&samples)
        .map(|(w, s)| (1.0 - w / sw) * (1.0 - w / sw) / (s.n as f64 - 1.0))
        .sum::<f64>()
        / (k * k - 1.0);
    let f = num / (1.0 + 2.0 * (k - 2.0) * lambda);
    let (d1, d2) = (k - 1.0, 1.0 / (3.0 * lambda));
    let p = f_sf(f, d1, d2);
    let nan = f64::NAN;
    Ok(HypothesisTest {
        method: "One-way analysis of means (not assuming equal variances)",
        statistic: f,
        df: vec![d1, d2],
        p_values: PValues {
            two_sided: p,
            less: nan,
            greater: nan,
        },
        alternative: Alternative::TwoSided,
        p_value: p,
        null_value: nan,
        estimate: nan,
        conf_level: 0.95,
        conf_int: None,
        effect_size: None,
        samples,
        counts: Vec::new(),
    })
}

/// Incrementally built orthonormal basis (modified Gram–Schmidt, applied twice).
#[derive(Default)]
struct Basis {
    q: Vec<Vec<f64>>,
}

fn dot(a: &[f64], b: &[f64]) -> f64 {
    a.iter().zip(b).map(|(x, y)| x * y).sum()
}

impl Basis {
    /// Removes the components along the basis from `v` (twice is enough).
    fn project_out(&self, v: &mut [f64]) {
        for _ in 0..2 {
            for q in &self.q {
                let d = dot(q, v);
                v.iter_mut().zip(q).for_each(|(x, qi)| *x -= d * qi);
            }
        }
    }

    /// Adds `v` unless it lies (numerically) in the span; returns whether it was added.
    fn add(&mut self, mut v: Vec<f64>) -> bool {
        let norm0 = dot(&v, &v).sqrt();
        if norm0 == 0.0 {
            return false;
        }
        self.project_out(&mut v);
        let norm = dot(&v, &v).sqrt();
        if norm <= 1e-9 * norm0 {
            return false;
        }
        v.iter_mut().for_each(|x| *x /= norm);
        self.q.push(v);
        true
    }
}

/// Factorial design: response and level codes per factor.
struct Design {
    y: Vec<f64>,
    codes: Vec<Vec<usize>>,
    nlev: Vec<usize>,
}

impl Design {
    /// Sum-to-zero contrast columns of a term (products of the factors' `contr.sum`
    /// columns); the empty term is the intercept.
    fn columns(&self, term: &[usize]) -> Vec<Vec<f64>> {
        let mut cols = vec![vec![1.0; self.y.len()]];
        for &f in term {
            let last = self.nlev[f] - 1;
            let mut next = Vec::with_capacity(cols.len() * last);
            for c in &cols {
                for l in 0..last {
                    next.push(
                        c.iter()
                            .zip(&self.codes[f])
                            .map(|(&v, &code)| {
                                if code == l {
                                    v
                                } else if code == last {
                                    -v
                                } else {
                                    0.0
                                }
                            })
                            .collect(),
                    );
                }
            }
            cols = next;
        }
        cols
    }

    fn basis(&self, terms: &[&[usize]]) -> Basis {
        let mut b = Basis::default();
        b.add(vec![1.0; self.y.len()]);
        for t in terms {
            for c in self.columns(t) {
                b.add(c);
            }
        }
        b
    }

    /// Extra sum of squares and degrees of freedom of `added` over the model `base`
    /// (both plus the intercept).
    fn extra_ss(&self, base: &[&[usize]], added: &[usize]) -> (f64, usize) {
        let mut b = self.basis(base);
        let mut r = self.y.clone();
        b.project_out(&mut r);
        let k0 = b.q.len();
        for c in self.columns(added) {
            b.add(c);
        }
        let ss = b.q[k0..].iter().map(|q| dot(q, &r).powi(2)).sum();
        (ss, b.q.len() - k0)
    }
}

/// Multi-way ANOVA of `values` with the factors `factors` (name and one label per value),
/// like R `aov(y ~ a * b * c)` (Type I) or `car::Anova(type = 2 | 3)` with `contr.sum`.
///
/// Terms are the main effects in factor order and, if [`AnovaOptions::interactions`], all
/// interactions ordered by size (`a, b, c, a:b, a:c, b:c, a:b:c`). Works for unbalanced
/// data; terms that are aliased (e.g. by empty cells) get fewer degrees of freedom. Usually
/// one to three factors. Needs one factor, 2 levels per factor and residual degrees of
/// freedom.
pub fn anova_factorial<K: Ord + Display>(
    values: &[f64],
    factors: &[(&str, &[K])],
    opts: &AnovaOptions,
) -> Result<AnovaTable, StatsError> {
    if factors.is_empty() {
        return Err(StatsError::InvalidParameter(
            "need at least one factor".into(),
        ));
    }
    for (_, f) in factors {
        if f.len() != values.len() {
            return Err(StatsError::LengthMismatch {
                a: values.len(),
                b: f.len(),
            });
        }
    }
    let keep: Vec<usize> = (0..values.len())
        .filter(|&i| values[i].is_finite())
        .collect();
    let mut codes = Vec::with_capacity(factors.len());
    let mut nlev = Vec::with_capacity(factors.len());
    for (name, f) in factors {
        let mut map: BTreeMap<&K, usize> = keep.iter().map(|&i| (&f[i], 0)).collect();
        if map.len() < 2 {
            return Err(StatsError::InvalidParameter(format!(
                "factor {name} needs at least 2 levels, got {}",
                map.len()
            )));
        }
        map.values_mut().enumerate().for_each(|(i, c)| *c = i);
        codes.push(keep.iter().map(|&i| map[&f[i]]).collect());
        nlev.push(map.len());
    }
    let design = Design {
        y: keep.iter().map(|&i| values[i]).collect(),
        codes,
        nlev,
    };
    let n = keep.len();

    // Terms: all non-empty subsets of the factors, by size, then lexicographically.
    let nf = factors.len();
    let mut terms: Vec<Vec<usize>> = Vec::new();
    let max_order = if opts.interactions { nf } else { 1 };
    for order in 1..=max_order {
        let mut subsets: Vec<Vec<usize>> = (1u32..1 << nf)
            .filter(|m| m.count_ones() as usize == order)
            .map(|m| (0..nf).filter(|&f| m & (1 << f) != 0).collect())
            .collect();
        subsets.sort();
        terms.extend(subsets);
    }

    let all: Vec<&[usize]> = terms.iter().map(Vec::as_slice).collect();
    let full = design.basis(&all);
    let mut r = design.y.clone();
    full.project_out(&mut r);
    let rss = dot(&r, &r);
    let rank = full.q.len();
    if n <= rank {
        return Err(StatsError::TooFewValues {
            needed: rank + 1,
            got: n,
        });
    }
    let df_error = (n - rank) as f64;
    let residuals = AnovaTerm::residual("Residuals", rss, df_error);

    let contains = |big: &[usize], small: &[usize]| small.iter().all(|f| big.contains(f));
    let rows = terms
        .iter()
        .enumerate()
        .map(|(t, term)| {
            let base: Vec<&[usize]> = match opts.ss_type {
                SsType::I => all[..t].to_vec(),
                SsType::II => all.iter().copied().filter(|u| !contains(u, term)).collect(),
                SsType::III => all
                    .iter()
                    .enumerate()
                    .filter(|&(u, _)| u != t)
                    .map(|(_, u)| *u)
                    .collect(),
            };
            let (ss, df) = design.extra_ss(&base, term);
            let name: Vec<&str> = term.iter().map(|&f| factors[f].0).collect();
            AnovaTerm::new(name.join(":"), ss, df as f64, residuals.ms, df_error)
        })
        .collect();
    Ok(AnovaTable {
        ss_type: opts.ss_type,
        terms: rows,
        residuals,
        n,
        missing: values.len() - n,
    })
}

/// Mauchly's test of sphericity (R `mauchly.test`).
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Sphericity {
    /// Mauchly's `W = det(S) / (tr(S)/p)ᵖ` of the covariance `S` of `p = k − 1`
    /// orthonormal contrasts.
    pub w: f64,
    /// χ² statistic `−(n − 1) ρ ln W` with `ρ = 1 − (2p² + p + 2)/(6p(n − 1))`.
    pub statistic: f64,
    /// Degrees of freedom `p(p + 1)/2 − 1`.
    pub df: f64,
    /// p-value with the second-order correction of Anderson (2003, §10.7) as in R.
    pub p_value: f64,
}

/// Result of [`anova_repeated`].
#[derive(Clone, Debug, PartialEq)]
pub struct RepeatedMeasuresAnova {
    /// Summaries of the conditions (within-subject levels) over the complete subjects.
    pub conditions: Vec<GroupSummary>,
    /// Number of complete subjects used.
    pub n_subjects: usize,
    /// Number of subjects dropped because a condition was missing (or not finite).
    pub dropped_subjects: usize,
    /// Condition effect, tested against [`RepeatedMeasuresAnova::residuals`] (sphericity
    /// assumed).
    pub effect: AnovaTerm,
    /// Between-subject line (no F test).
    pub subjects: AnovaTerm,
    /// Error line: condition × subject interaction.
    pub residuals: AnovaTerm,
    /// Mauchly's test; `None` for two conditions or fewer subjects than conditions.
    pub mauchly: Option<Sphericity>,
    /// Greenhouse–Geisser epsilon `tr(S)² / (p·tr(S²))` (between `1/p` and 1).
    pub gg_epsilon: f64,
    /// Huynh–Feldt epsilon `(n·p·ε_GG − 2) / (p(n − 1 − p·ε_GG))` as `car` reports it
    /// (not capped; the p-value uses `min(1, ε)`).
    pub hf_epsilon: f64,
    /// p-value with both degrees of freedom multiplied by `ε_GG`.
    pub p_gg: f64,
    /// p-value with both degrees of freedom multiplied by `min(1, ε_HF)`.
    pub p_hf: f64,
}

/// Determinant of a small square matrix (Gaussian elimination with partial pivoting).
fn det(mut a: Vec<Vec<f64>>) -> f64 {
    let n = a.len();
    let mut d = 1.0;
    for c in 0..n {
        let p = (c..n)
            .max_by(|&i, &j| a[i][c].abs().total_cmp(&a[j][c].abs()))
            .unwrap_or(c);
        if a[p][c] == 0.0 {
            return 0.0;
        }
        if p != c {
            a.swap(p, c);
            d = -d;
        }
        d *= a[c][c];
        let (top, rest) = a.split_at_mut(c + 1);
        let pivot = &top[c];
        for row in rest {
            let f = row[c] / pivot[c];
            row.iter_mut()
                .zip(pivot)
                .skip(c)
                .for_each(|(x, p)| *x -= f * p);
        }
    }
    d
}

/// One-way repeated-measures ANOVA, like R `aov(y ~ cond + Error(subject/cond))` with the
/// sphericity diagnostics of `car::Anova` / `summary(..., multivariate = FALSE)`.
///
/// Data in long format: `values[i]` is subject `subjects[i]` under condition
/// `conditions[i]`. Subjects without a finite value for every condition are dropped; a
/// subject with two values for one condition is an error. With `n` subjects and `k`
/// conditions: `SS_cond = n Σ(ȳ·ⱼ − ȳ)²` with `k − 1`, `SS_subj = k Σ(ȳᵢ· − ȳ)²` with
/// `n − 1` and `SS_err = Σ(yᵢⱼ − ȳᵢ· − ȳ·ⱼ + ȳ)²` with `(n − 1)(k − 1)` degrees of freedom.
/// The corrections use the sums of squares and products `S` of the normalized Helmert
/// contrasts. Needs 2 complete subjects and 2 conditions.
pub fn anova_repeated<S: Ord, K: Ord + Display>(
    values: &[f64],
    subjects: &[S],
    conditions: &[K],
) -> Result<RepeatedMeasuresAnova, StatsError> {
    for len in [subjects.len(), conditions.len()] {
        if len != values.len() {
            return Err(StatsError::LengthMismatch {
                a: values.len(),
                b: len,
            });
        }
    }
    let mut levels: BTreeMap<&K, usize> = conditions.iter().map(|c| (c, 0)).collect();
    levels.values_mut().enumerate().for_each(|(i, c)| *c = i);
    let k = levels.len();
    if k < 2 {
        return Err(StatsError::InvalidParameter(format!(
            "need at least 2 conditions, got {k}"
        )));
    }
    let mut cells: BTreeMap<&S, Vec<Option<f64>>> = BTreeMap::new();
    for ((&v, s), c) in values.iter().zip(subjects).zip(conditions) {
        let row = cells.entry(s).or_insert_with(|| vec![None; k]);
        let slot = &mut row[levels[c]];
        if slot.is_some() {
            return Err(StatsError::InvalidParameter(format!(
                "subject has two values for condition {c}"
            )));
        }
        *slot = Some(v);
    }
    let total_subjects = cells.len();
    let y: Vec<Vec<f64>> = cells
        .into_values()
        .filter_map(|row| {
            row.into_iter()
                .map(|v| v.filter(|v| v.is_finite()))
                .collect::<Option<Vec<f64>>>()
        })
        .collect();
    let n = y.len();
    if n < 2 {
        return Err(StatsError::TooFewValues { needed: 2, got: n });
    }
    let (nf, kf) = (n as f64, k as f64);
    let col: Vec<Vec<f64>> = (0..k).map(|j| y.iter().map(|r| r[j]).collect()).collect();
    let cond: Vec<GroupSummary> = levels
        .keys()
        .zip(&col)
        .map(|(l, x)| summarize(&l.to_string(), x))
        .collect();
    let grand = cond.iter().map(|c| c.mean).sum::<f64>() / kf;
    let subj_means: Vec<f64> = y.iter().map(|r| r.iter().sum::<f64>() / kf).collect();
    let ss_cond = nf * cond.iter().map(|c| (c.mean - grand).powi(2)).sum::<f64>();
    let ss_subj = kf * subj_means.iter().map(|m| (m - grand).powi(2)).sum::<f64>();
    let mut ss_err = NeumaierSum::default();
    for (r, sm) in y.iter().zip(&subj_means) {
        for (v, c) in r.iter().zip(&cond) {
            ss_err.add((v - sm - c.mean + grand).powi(2));
        }
    }
    let ss_err = ss_err.total();
    if ss_cond == 0.0 && ss_err == 0.0 {
        return Err(StatsError::ConstantData);
    }
    let p = k - 1;
    let pf = p as f64;
    let df_err = pf * (nf - 1.0);
    let residuals = AnovaTerm::residual("Residuals", ss_err, df_err);
    let effect = AnovaTerm::new("condition", ss_cond, pf, residuals.ms, df_err);
    let subjects = AnovaTerm::residual("Subject", ss_subj, nf - 1.0);

    // Normalized Helmert contrasts: c_j ∝ (1, …, 1, −j, 0, …) with j ones.
    let z: Vec<Vec<f64>> = (1..=p)
        .map(|j| {
            let norm = ((j * (j + 1)) as f64).sqrt();
            y.iter()
                .map(|r| (r[..j].iter().sum::<f64>() - j as f64 * r[j]) / norm)
                .collect()
        })
        .collect();
    let zc: Vec<Vec<f64>> = z
        .iter()
        .map(|c| {
            let m = c.iter().sum::<f64>() / nf;
            c.iter().map(|v| v - m).collect()
        })
        .collect();
    let s: Vec<Vec<f64>> = zc
        .iter()
        .map(|a| zc.iter().map(|b| dot(a, b)).collect())
        .collect();
    let tr: f64 = (0..p).map(|i| s[i][i]).sum();
    let tr2: f64 = s.iter().flatten().map(|v| v * v).sum();
    let gg = tr * tr / (pf * tr2);
    let hf = (nf * pf * gg - 2.0) / (pf * (nf - 1.0 - pf * gg));
    let f = effect.f_value;
    let p_gg = f_sf(f, pf * gg, df_err * gg);
    let hf_c = hf.min(1.0);
    let p_hf = f_sf(f, pf * hf_c, df_err * hf_c);

    let ndf = nf - 1.0;
    let mauchly = (p >= 2 && ndf >= pf).then(|| {
        let w = det(s.clone()) / (tr / pf).powf(pf);
        let rho = 1.0 - (2.0 * pf * pf + pf + 2.0) / (6.0 * pf * ndf);
        let w2 = (pf + 2.0)
            * (pf - 1.0)
            * (pf - 2.0)
            * (2.0 * pf.powi(3) + 6.0 * pf * pf + 3.0 * pf + 2.0)
            / (288.0 * (ndf * pf * rho).powi(2));
        let stat = -ndf * rho * w.ln();
        let df = pf * (pf + 1.0) / 2.0 - 1.0;
        let sf = |d: f64| ChiSquared::new(d).map_or(f64::NAN, |c| c.sf(stat));
        let (p1, p2) = (sf(df), sf(df + 4.0));
        Sphericity {
            w,
            statistic: stat,
            df,
            p_value: p1 + w2 * (p2 - p1),
        }
    });

    Ok(RepeatedMeasuresAnova {
        conditions: cond,
        n_subjects: n,
        dropped_subjects: total_subjects - n,
        effect,
        subjects,
        residuals,
        mauchly,
        gg_epsilon: gg,
        hf_epsilon: hf,
        p_gg,
        p_hf,
    })
}

/// Multiple-comparison procedure of [`post_hoc`].
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum PostHocMethod {
    /// Tukey's honestly significant difference; Tukey–Kramer for unequal group sizes
    /// (R `TukeyHSD`).
    #[default]
    Tukey,
    /// Pooled-SD t-tests with Bonferroni adjustment (R `pairwise.t.test(p.adjust =
    /// "bonferroni")`); intervals at level `1 − α/m`.
    Bonferroni,
    /// Pooled-SD t-tests with Holm's step-down adjustment (`pairwise.t.test` default). No
    /// simultaneous intervals (NaN).
    Holm,
    /// Scheffé's method: `t²/(k − 1)` against `F(k − 1, df)`.
    Scheffe,
    /// Pooled-SD t-tests with Šidák adjustment `1 − (1 − p)ᵐ`.
    Sidak,
    /// Fisher's least significant difference: unadjusted pooled-SD t-tests.
    FisherLsd,
    /// Games–Howell: Welch standard errors and degrees of freedom per pair with the
    /// studentized range (no equal-variance assumption; the error term is ignored).
    GamesHowell,
}

/// Options of [`post_hoc`].
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct PostHocOptions {
    /// The procedure. Default Tukey.
    pub method: PostHocMethod,
    /// Family-wise confidence level of the intervals. Default 0.95.
    pub conf_level: f64,
    /// Error mean square and its degrees of freedom from a larger model (e.g. the residual
    /// line of [`anova_factorial`]), like `TukeyHSD` on a multi-factor `aov`. `None`
    /// (default) pools the group variances (one-way model).
    pub error: Option<(f64, f64)>,
}

impl Default for PostHocOptions {
    fn default() -> Self {
        Self {
            method: PostHocMethod::Tukey,
            conf_level: 0.95,
            error: None,
        }
    }
}

/// One pairwise comparison of [`post_hoc`].
#[derive(Clone, Debug, PartialEq)]
pub struct PairwiseComparison {
    /// The later level of the pair.
    pub level: String,
    /// The earlier level it is compared with.
    pub versus: String,
    /// `mean(level) − mean(versus)` (R prints the pair as `level-versus`).
    pub diff: f64,
    /// Standard error of the difference.
    pub se: f64,
    /// `t = diff / se` (the studentized range statistic of Tukey and Games–Howell is
    /// `√2·|t|`).
    pub statistic: f64,
    /// Degrees of freedom (error df, or Welch df for Games–Howell).
    pub df: f64,
    /// Adjusted p-value.
    pub p_value: f64,
    /// Lower limit of the simultaneous confidence interval (NaN for Holm).
    pub conf_low: f64,
    /// Upper limit of the simultaneous confidence interval (NaN for Holm).
    pub conf_high: f64,
}

/// Result of [`post_hoc`].
#[derive(Clone, Debug, PartialEq)]
pub struct PostHoc {
    /// The procedure used.
    pub method: PostHocMethod,
    /// Family-wise confidence level of the intervals.
    pub conf_level: f64,
    /// Error mean square used (NaN for Games–Howell).
    pub mse: f64,
    /// Error degrees of freedom used (NaN for Games–Howell).
    pub df_error: f64,
    /// Summaries of the groups in level order.
    pub groups: Vec<GroupSummary>,
    /// All `k(k − 1)/2` pairs: for levels `a < b < c` the order is `b-a, c-a, c-b`.
    pub comparisons: Vec<PairwiseComparison>,
}

/// Quantile of the F distribution (bisection on [`f_sf`]).
fn f_quantile(p: f64, d1: f64, d2: f64) -> f64 {
    let target = 1.0 - p;
    let mut hi = 1.0;
    while f_sf(hi, d1, d2) > target && hi < 1e300 {
        hi *= 2.0;
    }
    let mut lo = 0.0;
    for _ in 0..200 {
        let mid = 0.5 * (lo + hi);
        if f_sf(mid, d1, d2) > target {
            lo = mid;
        } else {
            hi = mid;
        }
        if hi - lo <= 1e-15 * hi {
            break;
        }
    }
    0.5 * (lo + hi)
}

/// Holm's step-down adjustment of the p-values `p` in place, like R
/// `p.adjust(p, "holm")`: `pmin(1, cummax((m − i + 1) p_(i)))` in ascending order of p.
pub(crate) fn p_adjust_holm(p: &mut [f64]) {
    let m = p.len() as f64;
    let mut order: Vec<usize> = (0..p.len()).collect();
    order.sort_by(|&x, &y| p[x].total_cmp(&p[y]));
    let mut running: f64 = 0.0;
    for (rank, &idx) in order.iter().enumerate() {
        running = running.max((m - rank as f64) * p[idx]);
        p[idx] = running.min(1.0);
    }
}

/// Pairwise comparisons of all group means with a multiple-comparison procedure (see
/// [`PostHocMethod`]), like R `TukeyHSD(aov(values ~ groups))` or `pairwise.t.test`.
///
/// The pooled methods use `se = √(MSE (1/nᵢ + 1/nⱼ))` with the error mean square of the
/// one-way model (or [`PostHocOptions::error`]). Needs 2 groups, error degrees of freedom
/// and, for Games–Howell, 2 values per group.
pub fn post_hoc<K: Ord + Display>(
    values: &[f64],
    groups: &[K],
    opts: &PostHocOptions,
) -> Result<PostHoc, StatsError> {
    check_alpha(opts.conf_level).map_err(|_| {
        StatsError::InvalidParameter(format!(
            "confidence level must be in (0, 1), got {}",
            opts.conf_level
        ))
    })?;
    let g = group(values, groups)?;
    let summaries: Vec<GroupSummary> = g
        .levels
        .iter()
        .zip(&g.data)
        .map(|(l, x)| summarize(l, x))
        .collect();
    let k = summaries.len();
    let kf = k as f64;
    let n: usize = summaries.iter().map(|s| s.n).sum();
    let method = opts.method;
    let games_howell = method == PostHocMethod::GamesHowell;
    let (mse, df_error) = if games_howell {
        if let Some(s) = summaries.iter().find(|s| s.n < 2) {
            return Err(StatsError::TooFewValues {
                needed: 2,
                got: s.n,
            });
        }
        (f64::NAN, f64::NAN)
    } else if let Some((mse, df)) = opts.error {
        if !(mse >= 0.0 && df > 0.0) {
            return Err(StatsError::InvalidParameter(format!(
                "error mean square must be ≥ 0 and its df > 0, got {mse} and {df}"
            )));
        }
        (mse, df)
    } else {
        if n <= k {
            return Err(StatsError::TooFewValues {
                needed: k + 1,
                got: n,
            });
        }
        let (_, within) = one_way_ss(&summaries, &g.data);
        let df = (n - k) as f64;
        (within / df, df)
    };

    let conf = opts.conf_level;
    let alpha = 1.0 - conf;
    let m = (k * (k - 1) / 2) as f64;
    let mut out = Vec::with_capacity(k * (k - 1) / 2);
    for i in 0..k {
        for j in i + 1..k {
            let (a, b) = (&summaries[i], &summaries[j]);
            let (na, nb) = (a.n as f64, b.n as f64);
            let diff = b.mean - a.mean;
            let (se, df) = if games_howell {
                let (va, vb) = (a.sd * a.sd / na, b.sd * b.sd / nb);
                let df = (va + vb).powi(2) / (va * va / (na - 1.0) + vb * vb / (nb - 1.0));
                ((va + vb).sqrt(), df)
            } else {
                ((mse * (1.0 / na + 1.0 / nb)).sqrt(), df_error)
            };
            let t = diff / se;
            let p_raw = (2.0 * student_t_sf(t.abs(), df)).min(1.0);
            let (p, half) = match method {
                PostHocMethod::Tukey | PostHocMethod::GamesHowell => (
                    1.0 - ptukey(std::f64::consts::SQRT_2 * t.abs(), kf, df),
                    qtukey(conf, kf, df) / std::f64::consts::SQRT_2 * se,
                ),
                PostHocMethod::Bonferroni => (
                    (m * p_raw).min(1.0),
                    student_t_quantile(1.0 - alpha / (2.0 * m), df) * se,
                ),
                PostHocMethod::Holm => (p_raw, f64::NAN),
                PostHocMethod::Scheffe => (
                    f_sf(t * t / (kf - 1.0), kf - 1.0, df),
                    ((kf - 1.0) * f_quantile(conf, kf - 1.0, df)).sqrt() * se,
                ),
                PostHocMethod::Sidak => {
                    let per = -(conf.ln() / m).exp_m1();
                    (
                        -(m * (-p_raw).ln_1p()).exp_m1(),
                        student_t_quantile(1.0 - per / 2.0, df) * se,
                    )
                }
                PostHocMethod::FisherLsd => (p_raw, student_t_quantile(1.0 - alpha / 2.0, df) * se),
            };
            out.push(PairwiseComparison {
                level: b.level.clone(),
                versus: a.level.clone(),
                diff,
                se,
                statistic: t,
                df,
                p_value: p,
                conf_low: diff - half,
                conf_high: diff + half,
            });
        }
    }
    if method == PostHocMethod::Holm {
        let mut p: Vec<f64> = out.iter().map(|c| c.p_value).collect();
        p_adjust_holm(&mut p);
        for (c, p) in out.iter_mut().zip(p) {
            c.p_value = p;
        }
    }
    Ok(PostHoc {
        method,
        conf_level: conf,
        mse,
        df_error,
        groups: summaries,
        comparisons: out,
    })
}

#[cfg(test)]
mod tests {
    use super::super::{TestOptions, assert_close, t_test_two};
    use super::*;

    /// Checks `got` against a value as R prints it: equal after rounding to the printed
    /// digits (half a unit in the last printed place).
    fn printed(got: f64, want: &str) {
        let (mantissa, exp) = match want.split_once('e') {
            Some((m, e)) => (m, e.parse::<i32>().unwrap()),
            None => (want, 0),
        };
        let decimals = mantissa.split_once('.').map_or(0, |(_, d)| d.len()) as i32;
        let tol = 0.5 * 10f64.powi(exp - decimals) * (1.0 + 1e-9);
        let value: f64 = want.parse().unwrap();
        assert!(
            (got - value).abs() <= tol,
            "got {got}, R prints {want} (tol {tol})"
        );
    }

    /// R `PlantGrowth` (weight by group, 10 each).
    fn plant_growth() -> (Vec<f64>, Vec<&'static str>) {
        let ctrl = [4.17, 5.58, 5.18, 6.11, 4.50, 4.61, 5.17, 4.53, 5.33, 5.14];
        let trt1 = [4.81, 4.17, 4.41, 3.59, 5.87, 3.83, 6.03, 4.89, 4.32, 4.69];
        let trt2 = [6.31, 5.12, 5.54, 5.50, 5.37, 5.29, 4.92, 6.15, 5.80, 5.26];
        let y = [ctrl, trt1, trt2].concat();
        let g = ["ctrl", "trt1", "trt2"]
            .iter()
            .flat_map(|&l| [l; 10])
            .collect();
        (y, g)
    }

    /// R `ToothGrowth`: len by supp and dose (as factor), 10 per cell.
    fn tooth_growth() -> (Vec<f64>, Vec<&'static str>, Vec<&'static str>) {
        let cells: [(&str, &str, [f64; 10]); 6] = [
            (
                "VC",
                "0.5",
                [4.2, 11.5, 7.3, 5.8, 6.4, 10.0, 11.2, 11.2, 5.2, 7.0],
            ),
            (
                "VC",
                "1",
                [16.5, 16.5, 15.2, 17.3, 22.5, 17.3, 13.6, 14.5, 18.8, 15.5],
            ),
            (
                "VC",
                "2",
                [23.6, 18.5, 33.9, 25.5, 26.4, 32.5, 26.7, 21.5, 23.3, 29.5],
            ),
            (
                "OJ",
                "0.5",
                [15.2, 21.5, 17.6, 9.7, 14.5, 10.0, 8.2, 9.4, 16.5, 9.7],
            ),
            (
                "OJ",
                "1",
                [19.7, 23.3, 23.6, 26.4, 20.0, 25.2, 25.8, 21.2, 14.5, 27.3],
            ),
            (
                "OJ",
                "2",
                [25.5, 26.4, 22.4, 24.5, 24.8, 30.9, 26.4, 27.3, 29.4, 23.0],
            ),
        ];
        let mut y = Vec::new();
        let (mut supp, mut dose) = (Vec::new(), Vec::new());
        for (s, d, v) in cells {
            y.extend(v);
            supp.extend([s; 10]);
            dose.extend([d; 10]);
        }
        (y, supp, dose)
    }

    /// R `warpbreaks`: breaks by wool and tension, 9 per cell.
    fn warpbreaks() -> (Vec<f64>, Vec<&'static str>, Vec<&'static str>) {
        let cells: [(&str, &str, [f64; 9]); 6] = [
            ("A", "L", [26., 30., 54., 25., 70., 52., 51., 26., 67.]),
            ("A", "M", [18., 21., 29., 17., 12., 18., 35., 30., 36.]),
            ("A", "H", [36., 21., 24., 18., 10., 43., 28., 15., 26.]),
            ("B", "L", [27., 14., 29., 19., 29., 31., 41., 20., 44.]),
            ("B", "M", [42., 26., 19., 16., 39., 28., 21., 39., 29.]),
            ("B", "H", [20., 21., 24., 17., 13., 15., 15., 16., 28.]),
        ];
        let mut y = Vec::new();
        let (mut wool, mut tension) = (Vec::new(), Vec::new());
        for (w, t, v) in cells {
            y.extend(v);
            wool.extend([w; 9]);
            tension.extend([t; 9]);
        }
        (y, wool, tension)
    }

    #[test]
    fn one_way_plant_growth() {
        // R: summary(aov(weight ~ group, data = PlantGrowth))
        //             Df Sum Sq Mean Sq F value Pr(>F)
        // group        2  3.766  1.8832   4.846 0.0159 *
        // Residuals   27 10.492  0.3886
        let (y, g) = plant_growth();
        let r = anova_one_way(&y, &g).unwrap();
        let t = &r.table.terms[0];
        assert_eq!((t.df, r.table.residuals.df), (2.0, 27.0));
        printed(t.ss, "3.766");
        printed(t.ms, "1.8832");
        printed(t.f_value, "4.846");
        printed(t.p_value, "0.0159");
        printed(r.table.residuals.ss, "10.492");
        printed(r.table.residuals.ms, "0.3886");
        // Group means (by hand from the data): 5.032, 4.661, 5.526.
        assert_close(r.groups[0].mean, 5.032, 1e-13);
        assert_close(r.groups[1].mean, 4.661, 1e-13);
        assert_close(r.groups[2].mean, 5.526, 1e-13);
        // Exact: SS_between = 10 Σ (ȳᵢ − 5.073)² = 10 (0.041² + 0.412² + 0.453²) = 3.76634.
        assert_close(t.ss, 3.76634, 1e-12);

        // The factorial engine with one factor gives the same table (every type).
        for ss_type in [SsType::I, SsType::II, SsType::III] {
            let opts = AnovaOptions {
                ss_type,
                interactions: true,
            };
            let f = anova_factorial(&y, &[("group", &g)], &opts).unwrap();
            assert_close(f.terms[0].ss, t.ss, 1e-12);
            assert_close(f.residuals.ss, r.table.residuals.ss, 1e-12);
            assert_close(f.terms[0].p_value, t.p_value, 1e-10);
        }

        // NaN responses are dropped.
        let mut y2 = y.clone();
        y2.push(f64::NAN);
        let mut g2 = g.clone();
        g2.push("ctrl");
        let r2 = anova_one_way(&y2, &g2).unwrap();
        assert_eq!((r2.table.n, r2.table.missing), (30, 1));
        assert_close(r2.table.terms[0].f_value, t.f_value, 1e-14);
    }

    #[test]
    fn welch_plant_growth() {
        // R: oneway.test(weight ~ group, data = PlantGrowth)
        //   F = 5.181, num df = 2.000, denom df = 17.128, p-value = 0.01739
        let (y, g) = plant_growth();
        let r = anova_welch(&y, &g).unwrap();
        printed(r.statistic, "5.181");
        printed(r.df[0], "2.000");
        printed(r.df[1], "17.128");
        printed(r.p_value, "0.01739");
        assert_eq!(r.samples.len(), 3);
    }

    #[test]
    fn tukey_plant_growth() {
        // R: TukeyHSD(aov(weight ~ group, data = PlantGrowth))
        //             diff        lwr       upr     p adj
        // trt1-ctrl -0.371 -1.0622161 0.3202161 0.3908711
        // trt2-ctrl  0.494 -0.1972161 1.1852161 0.1979960
        // trt2-trt1  0.865  0.1737839 1.5562161 0.0120064
        let (y, g) = plant_growth();
        let r = post_hoc(&y, &g, &PostHocOptions::default()).unwrap();
        let want = [
            (
                "trt1",
                "ctrl",
                "-0.371",
                "-1.0622161",
                "0.3202161",
                "0.3908711",
            ),
            (
                "trt2",
                "ctrl",
                "0.494",
                "-0.1972161",
                "1.1852161",
                "0.1979960",
            ),
            (
                "trt2",
                "trt1",
                "0.865",
                "0.1737839",
                "1.5562161",
                "0.0120064",
            ),
        ];
        for (c, (l, v, d, lo, hi, p)) in r.comparisons.iter().zip(want) {
            assert_eq!((c.level.as_str(), c.versus.as_str()), (l, v));
            printed(c.diff, d);
            printed(c.conf_low, lo);
            printed(c.conf_high, hi);
            printed(c.p_value, p);
        }
        assert_eq!(r.df_error, 27.0);
    }

    #[test]
    fn pairwise_t_plant_growth() {
        // R: pairwise.t.test(PlantGrowth$weight, PlantGrowth$group, p.adjust = "bonferroni")
        //      ctrl  trt1
        // trt1 0.583 -
        // trt2 0.263 0.013
        // and p.adjust = "holm":
        // trt1 0.194 -
        // trt2 0.175 0.013
        let (y, g) = plant_growth();
        let run = |method| {
            let opts = PostHocOptions {
                method,
                ..PostHocOptions::default()
            };
            post_hoc(&y, &g, &opts).unwrap().comparisons
        };
        let bonf = run(PostHocMethod::Bonferroni);
        for (c, p) in bonf.iter().zip(["0.583", "0.263", "0.013"]) {
            printed(c.p_value, p);
        }
        let holm = run(PostHocMethod::Holm);
        for (c, p) in holm.iter().zip(["0.194", "0.175", "0.013"]) {
            printed(c.p_value, p);
        }
        assert!(holm[0].conf_low.is_nan());

        // By hand from the unadjusted (LSD) p-values pᵢ, m = 3 pairs:
        // Šidák 1 − (1 − p)³; Bonferroni min(1, 3p); Scheffé F = t²/2 on (2, 27) df.
        let lsd = run(PostHocMethod::FisherLsd);
        let sidak = run(PostHocMethod::Sidak);
        let scheffe = run(PostHocMethod::Scheffe);
        for i in 0..3 {
            let p = lsd[i].p_value;
            assert_close(sidak[i].p_value, 1.0 - (1.0 - p).powi(3), 1e-12);
            assert_close(bonf[i].p_value, (3.0 * p).min(1.0), 1e-12);
            let t = lsd[i].statistic;
            assert_close(scheffe[i].p_value, f_sf(t * t / 2.0, 2.0, 27.0), 1e-12);
            // Exact: se = √(MSE · 2/10) with MSE = 10.49209/27.
            assert_close(lsd[i].se, (10.49209f64 / 27.0 * 0.2).sqrt(), 1e-6);
            // Scheffé interval half-width √(2 F₀.₉₅(2, 27)) · se: F at the limit has p 0.05.
            let h = scheffe[i].conf_high - scheffe[i].diff;
            assert_close(
                f_sf((h / scheffe[i].se).powi(2) / 2.0, 2.0, 27.0),
                0.05,
                1e-10,
            );
        }
    }

    #[test]
    fn two_groups_reduce_to_t_tests() {
        // With two groups the studentized range is √2·|t| (exact), so Tukey is the pooled
        // t-test and Games–Howell the Welch t-test, intervals included.
        let (y, g) = plant_growth();
        let (a, b) = (&y[..10], &y[10..20]);
        let opts = |method| PostHocOptions {
            method,
            ..PostHocOptions::default()
        };
        let welch = t_test_two(b, a, 0.0, false, &TestOptions::default()).unwrap();
        let pooled = t_test_two(b, a, 0.0, true, &TestOptions::default()).unwrap();
        let gh = post_hoc(&y[..20], &g[..20], &opts(PostHocMethod::GamesHowell)).unwrap();
        let tk = post_hoc(&y[..20], &g[..20], &opts(PostHocMethod::Tukey)).unwrap();
        let (gh, tk) = (&gh.comparisons[0], &tk.comparisons[0]);
        assert_close(gh.p_value, welch.p_value, 1e-8);
        assert_close(gh.df, welch.df[0], 1e-12);
        assert_close(gh.conf_low, welch.conf_int.unwrap().0, 1e-8);
        assert_close(tk.p_value, pooled.p_value, 1e-8);
        assert_close(tk.conf_high, pooled.conf_int.unwrap().1, 1e-8);
    }

    #[test]
    fn two_way_tooth_growth() {
        // R: summary(aov(len ~ supp * factor(dose), data = ToothGrowth))
        //             Df Sum Sq Mean Sq F value   Pr(>F)
        // supp         1  205.4   205.4  15.572 0.000231 ***
        // dose         2 2426.4  1213.2  92.000  < 2e-16 ***
        // supp:dose    2  108.3    54.2   4.107 0.021860 *
        // Residuals   54  712.1    13.2
        let (y, supp, dose) = tooth_growth();
        let factors: [(&str, &[&str]); 2] = [("supp", &supp), ("dose", &dose)];
        let mut tables = Vec::new();
        for ss_type in [SsType::I, SsType::II, SsType::III] {
            let opts = AnovaOptions {
                ss_type,
                interactions: true,
            };
            let r = anova_factorial(&y, &factors, &opts).unwrap();
            let names: Vec<&str> = r.terms.iter().map(|t| t.source.as_str()).collect();
            assert_eq!(names, ["supp", "dose", "supp:dose"]);
            let [s, d, sd] = [&r.terms[0], &r.terms[1], &r.terms[2]];
            assert_eq!((s.df, d.df, sd.df, r.residuals.df), (1.0, 2.0, 2.0, 54.0));
            printed(s.ss, "205.4");
            printed(d.ss, "2426.4");
            printed(sd.ss, "108.3");
            printed(r.residuals.ss, "712.1");
            printed(d.ms, "1213.2");
            printed(sd.ms, "54.2");
            printed(r.residuals.ms, "13.2");
            printed(s.f_value, "15.572");
            printed(d.f_value, "92.000");
            printed(sd.f_value, "4.107");
            printed(s.p_value, "0.000231");
            printed(sd.p_value, "0.021860");
            assert!(d.p_value < 2e-16);
            tables.push(r);
        }
        // Balanced: the three types agree.
        for t in 0..3 {
            assert_close(tables[1].terms[t].ss, tables[0].terms[t].ss, 1e-10);
            assert_close(tables[2].terms[t].ss, tables[0].terms[t].ss, 1e-10);
        }
        // Exact by hand: SS_supp = 60/4 · (ȳ_OJ − ȳ_VC)² = 15 · (20.66333 − 16.96333)² =
        // 15 · 3.7² = 205.35.
        assert_close(tables[0].terms[0].ss, 205.35, 1e-11);
    }

    #[test]
    fn warpbreaks_additive_and_tukey() {
        // R example of ?TukeyHSD:
        // summary(fm1 <- aov(breaks ~ wool + tension, data = warpbreaks))
        //             Df Sum Sq Mean Sq F value  Pr(>F)
        // wool         1    451   450.7   3.339 0.07361 .
        // tension      2   2034  1017.1   7.537 0.00138 **
        // Residuals   50   6748   135.0
        // TukeyHSD(fm1, "tension", ordered = TRUE)
        //          diff       lwr      upr     p adj
        // M-H  4.722222 -4.6311985 14.07564 0.4474210
        // L-H 14.722222  5.3688015 24.07564 0.0011218
        // L-M 10.000000  0.6465793 19.35342 0.0336262
        let (y, wool, tension) = warpbreaks();
        let opts = AnovaOptions {
            ss_type: SsType::I,
            interactions: false,
        };
        let r = anova_factorial(&y, &[("wool", &wool), ("tension", &tension)], &opts).unwrap();
        assert_eq!(r.terms.len(), 2);
        let [w, t] = [&r.terms[0], &r.terms[1]];
        assert_eq!((w.df, t.df, r.residuals.df), (1.0, 2.0, 50.0));
        printed(w.ss, "451");
        printed(t.ss, "2034");
        printed(r.residuals.ss, "6748");
        printed(w.ms, "450.7");
        printed(t.ms, "1017.1");
        printed(r.residuals.ms, "135.0");
        printed(w.f_value, "3.339");
        printed(t.f_value, "7.537");
        printed(w.p_value, "0.07361");
        printed(t.p_value, "0.00138");

        let ph = post_hoc(
            &y,
            &tension,
            &PostHocOptions {
                error: Some((r.residuals.ms, r.residuals.df)),
                ..PostHocOptions::default()
            },
        )
        .unwrap();
        // Levels sort as H, L, M, so the pairs are L-H, M-H, M-L (= −(L-M)).
        let c = &ph.comparisons;
        assert_eq!((c[2].level.as_str(), c[2].versus.as_str()), ("M", "L"));
        printed(c[0].diff, "14.722222");
        printed(c[0].conf_low, "5.3688015");
        printed(c[0].conf_high, "24.07564");
        printed(c[0].p_value, "0.0011218");
        printed(c[1].diff, "4.722222");
        printed(c[1].conf_low, "-4.6311985");
        printed(c[1].conf_high, "14.07564");
        printed(c[1].p_value, "0.4474210");
        printed(-c[2].diff, "10.000000");
        printed(-c[2].conf_high, "0.6465793");
        printed(-c[2].conf_low, "19.35342");
        printed(c[2].p_value, "0.0336262");
    }

    #[test]
    fn unbalanced_two_by_two_types() {
        // Unbalanced 2×2, cell means m₁₁ = 2 (1, 3), m₁₂ = 5 (4, 6, 5), m₂₁ = 4 (2, 4, 6, 4),
        // m₂₂ = 9 (8, 10). Within-cell SS = 2 + 2 + 8 + 2 = 14 on 11 − 4 = 7 df.
        //
        // Type III (by hand): single-df contrasts L = Σ cᵢⱼ mᵢⱼ, SS = L² / Σ cᵢⱼ²/nᵢⱼ with
        // Σ 1/nᵢⱼ = 1/2 + 1/3 + 1/4 + 1/2 = 19/12:
        //   A: L = 2 + 5 − 4 − 9 = −6 → 432/19; B: L = 2 − 5 + 4 − 9 = −8 → 768/19;
        //   A:B: L = 2 − 5 − 4 + 9 = 2 → 48/19 (also Type I and II, last term).
        // Type II (by hand): A adjusted for B is the stratified difference: per level of B
        //   d = m₁ⱼ − m₂ⱼ, w = 1/(1/n₁ⱼ + 1/n₂ⱼ), SS = (Σ w d)² / Σ w:
        //   A: d = (−2, −4), w = (4/3, 6/5) → (112/15)² / (38/15) = 6272/285;
        //   B: d = (−3, −5), w = (6/5, 4/3) → (154/15)² / (38/15) = 11858/285.
        // Type I: A first: n₁n₂/N (ȳ₁ − ȳ₂)² = 30/11 · (19/5 − 17/3)² = 1568/165; then
        //   B | A = Type II B = 11858/285.
        // Check: 1568/165 + 11858/285 + 48/19 + 14 = 744/11 = total SS.
        let y = [1., 3., 4., 6., 5., 2., 4., 6., 4., 8., 10.];
        let a = ["1", "1", "1", "1", "1", "2", "2", "2", "2", "2", "2"];
        let b = ["1", "1", "2", "2", "2", "1", "1", "1", "1", "2", "2"];
        let factors: [(&str, &[&str]); 2] = [("A", &a), ("B", &b)];
        let run = |ss_type| {
            let opts = AnovaOptions {
                ss_type,
                interactions: true,
            };
            let r = anova_factorial(&y, &factors, &opts).unwrap();
            assert_close(r.residuals.ss, 14.0, 1e-12);
            assert_eq!(r.residuals.df, 7.0);
            r.terms.iter().map(|t| t.ss).collect::<Vec<_>>()
        };
        let want = [
            (SsType::I, [1568.0 / 165.0, 11858.0 / 285.0, 48.0 / 19.0]),
            (SsType::II, [6272.0 / 285.0, 11858.0 / 285.0, 48.0 / 19.0]),
            (SsType::III, [432.0 / 19.0, 768.0 / 19.0, 48.0 / 19.0]),
        ];
        for (ss_type, w) in want {
            for (got, want) in run(ss_type).iter().zip(w) {
                assert_close(*got, want, 1e-12);
            }
        }
        // F and p of Type III A: F = (432/19)/(14/7) on (1, 7) df.
        let opts = AnovaOptions::default();
        let r = anova_factorial(&y, &factors, &opts).unwrap();
        assert_close(r.terms[0].f_value, 432.0 / 19.0 / 2.0, 1e-12);
        assert_close(r.terms[0].p_value, f_sf(216.0 / 19.0, 1.0, 7.0), 1e-12);
    }

    #[test]
    fn three_way_consistency() {
        // Balanced 2×3×2 with 2 replicates (deterministic pseudo-random data): the types
        // agree and the terms plus residuals add up to the total SS. Unbalanced (drop some
        // values): Type I sums to the model SS, Type III does not depend on factor order.
        let mut y = Vec::new();
        let (mut fa, mut fb, mut fc) = (Vec::new(), Vec::new(), Vec::new());
        let mut s = 12345u64;
        for i in 0..2 {
            for j in 0..3 {
                for k in 0..2 {
                    for _ in 0..2 {
                        s = s
                            .wrapping_mul(6364136223846793005)
                            .wrapping_add(1442695040888963407);
                        let noise = (s >> 11) as f64 / (1u64 << 53) as f64;
                        y.push(i as f64 + 0.5 * j as f64 * k as f64 + noise);
                        fa.push(i);
                        fb.push(j);
                        fc.push(k);
                    }
                }
            }
        }
        let total = |y: &[f64]| {
            let x: Vec<f64> = y.iter().copied().filter(|v| v.is_finite()).collect();
            let m = x.iter().sum::<f64>() / x.len() as f64;
            x.iter().map(|v| (v - m).powi(2)).sum::<f64>()
        };
        let run = |y: &[f64], f: [(&str, &[i32]); 3], ss_type| {
            let opts = AnovaOptions {
                ss_type,
                interactions: true,
            };
            anova_factorial(y, &f, &opts).unwrap()
        };
        let f = [("a", &fa[..]), ("b", &fb[..]), ("c", &fc[..])];
        let t1 = run(&y, f, SsType::I);
        let t3 = run(&y, f, SsType::III);
        let names: Vec<&str> = t1.terms.iter().map(|t| t.source.as_str()).collect();
        assert_eq!(names, ["a", "b", "c", "a:b", "a:c", "b:c", "a:b:c"]);
        let dfs: Vec<f64> = t1.terms.iter().map(|t| t.df).collect();
        assert_eq!(dfs, [1.0, 2.0, 1.0, 2.0, 1.0, 2.0, 2.0]);
        assert_eq!(t1.residuals.df, 12.0);
        let sum: f64 = t1.terms.iter().map(|t| t.ss).sum::<f64>() + t1.residuals.ss;
        assert_close(sum, total(&y), 1e-12);
        for (a, b) in t1.terms.iter().zip(&t3.terms) {
            assert_close(a.ss, b.ss, 1e-10);
        }

        let mut yu = y.clone();
        yu[0] = f64::NAN;
        yu[7] = f64::NAN;
        yu[13] = f64::NAN;
        let u1 = run(&yu, f, SsType::I);
        assert_eq!((u1.n, u1.missing, u1.residuals.df), (21, 3, 9.0));
        let sum: f64 = u1.terms.iter().map(|t| t.ss).sum::<f64>() + u1.residuals.ss;
        assert_close(sum, total(&yu), 1e-12);
        let u3 = run(&yu, f, SsType::III);
        let u3r = run(&yu, [f[2], f[0], f[1]], SsType::III);
        // Term "a" is index 0 in u3 and 1 in u3r ("c", "a", "b", …).
        assert_close(u3.terms[0].ss, u3r.terms[1].ss, 1e-10);
        assert_close(u3.terms[6].ss, u3r.terms[6].ss, 1e-10);
        assert!((u3.terms[0].ss - u1.terms[0].ss).abs() > 1e-6);
    }

    #[test]
    fn repeated_measures_by_hand() {
        // 4 subjects × 3 conditions:
        //   s1: 1 3 4   s2: 2 2 5   s3: 3 5 9   s4: 2 6 6
        // Condition means 2, 4, 6, grand mean 4, subject means 8/3, 3, 17/3, 14/3.
        // SS_cond = 4 · (4 + 0 + 4) = 32 (2 df), SS_subj = 3 · 54/9 = 18 (3 df), SS_total =
        // 58, SS_err = 8 (6 df). F = 16 / (4/3) = 12, p = (1 + 2·12/6)^(−3) = 1/125 (F(2, ν)
        // has the survival function (1 + 2f/ν)^(−ν/2)).
        // SSP matrix of the conditions: [[2, 2, 5], [2, 10, 7], [5, 7, 14]]; with the
        // orthonormal contrasts (1, −1, 0)/√2 and (1, 1, −2)/√6 it becomes
        // S = [[4, −2/√3], [−2/√3, 4]]: tr S = 8, tr S² = 104/3, det S = 44/3.
        // ε_GG = 8² / (2 · 104/3) = 12/13; ε_HF = (4·2·12/13 − 2) / (2 (3 − 24/13)) = 7/3.
        // Mauchly W = (44/3) / (8/2)² = 11/12; ρ = 1 − 12/36 = 2/3, χ² = −3·(2/3)·ln W =
        // 2 ln(12/11) on 2 df, p = exp(−χ²/2) = 11/12 (second-order term is 0 for p = 2).
        let rows = [[1., 3., 4.], [2., 2., 5.], [3., 5., 9.], [2., 6., 6.]];
        let mut y = Vec::new();
        let (mut subj, mut cond) = (Vec::new(), Vec::new());
        for (i, r) in rows.iter().enumerate() {
            for (j, &v) in r.iter().enumerate() {
                y.push(v);
                subj.push(i);
                cond.push(["c1", "c2", "c3"][j]);
            }
        }
        // An incomplete fifth subject is dropped.
        y.extend([7.0, f64::NAN, 1.0]);
        subj.extend([4, 4, 4]);
        cond.extend(["c1", "c2", "c3"]);
        let r = anova_repeated(&y, &subj, &cond).unwrap();
        assert_eq!((r.n_subjects, r.dropped_subjects), (4, 1));
        assert_close(r.effect.ss, 32.0, 1e-13);
        assert_close(r.subjects.ss, 18.0, 1e-13);
        assert_close(r.residuals.ss, 8.0, 1e-13);
        assert_eq!(
            (r.effect.df, r.subjects.df, r.residuals.df),
            (2.0, 3.0, 6.0)
        );
        assert_close(r.effect.f_value, 12.0, 1e-13);
        assert_close(r.effect.p_value, 1.0 / 125.0, 1e-10);
        assert_close(r.gg_epsilon, 12.0 / 13.0, 1e-13);
        assert_close(r.hf_epsilon, 7.0 / 3.0, 1e-12);
        assert_close(r.p_gg, f_sf(12.0, 24.0 / 13.0, 72.0 / 13.0), 1e-12);
        assert_close(r.p_hf, r.effect.p_value, 1e-14);
        let m = r.mauchly.unwrap();
        assert_close(m.w, 11.0 / 12.0, 1e-13);
        assert_close(m.statistic, 2.0 * (12.0f64 / 11.0).ln(), 1e-12);
        assert_eq!(m.df, 2.0);
        assert_close(m.p_value, 11.0 / 12.0, 1e-10);
        assert_close(r.conditions[2].mean, 6.0, 1e-14);
    }

    #[test]
    fn rejects_bad_input() {
        let y = [1.0, 2.0, 3.0];
        assert!(matches!(
            anova_one_way(&y, &["a", "a"]),
            Err(StatsError::LengthMismatch { .. })
        ));
        assert!(anova_one_way(&y, &["a", "a", "a"]).is_err());
        assert!(anova_one_way(&y, &["a", "b", "c"]).is_err());
        assert!(anova_welch(&[1.0, 2.0, 3.0, 4.0], &["a", "a", "b", "b"]).is_ok());
        assert!(anova_welch(&[1.0, 1.0, 3.0, 4.0], &["a", "a", "b", "b"]).is_err());
        assert!(anova_repeated(&y, &[1, 1, 1], &["x", "x", "y"]).is_err());
        let opts = PostHocOptions {
            conf_level: 1.5,
            ..PostHocOptions::default()
        };
        assert!(post_hoc(&y, &["a", "b", "b"], &opts).is_err());
    }
}
