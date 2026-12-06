//! Cross tabulation and tests on contingency tables (STA-10): χ² test of independence
//! (with Yates' correction for 2×2), G-test, Fisher's exact test for 2×2 tables and
//! Cramér's V.
//!
//! The tests take an observed table as rows of counts (`&[Vec<f64>]`, so weighted or
//! already aggregated tables work); [`CrossTab::table`] gives that form for a
//! [`crosstab`] of two categorical columns.

use std::collections::BTreeMap;

use statrs::distribution::{ChiSquared, ContinuousCDF};
use statrs::function::factorial::ln_binomial;

use super::{StatsError, TestResult, check_alpha};

/// Contingency table of two categorical variables, as returned by [`crosstab`].
#[derive(Clone, Debug, PartialEq)]
pub struct CrossTab<R, C> {
    /// Distinct values of the first variable (table rows), ascending.
    pub rows: Vec<R>,
    /// Distinct values of the second variable (table columns), ascending.
    pub cols: Vec<C>,
    /// `counts[i][j]`: number of pairs with `rows[i]` and `cols[j]`.
    pub counts: Vec<Vec<usize>>,
    /// Row sums.
    pub row_totals: Vec<usize>,
    /// Column sums.
    pub col_totals: Vec<usize>,
    /// Number of pairs.
    pub total: usize,
}

impl<R, C> CrossTab<R, C> {
    /// The counts as `f64` rows, the input of [`chi2_contingency`] and friends.
    pub fn table(&self) -> Vec<Vec<f64>> {
        self.counts
            .iter()
            .map(|r| r.iter().map(|&c| c as f64).collect())
            .collect()
    }

    fn percent(&self, div: impl Fn(usize, usize) -> usize) -> Vec<Vec<f64>> {
        self.counts
            .iter()
            .enumerate()
            .map(|(i, r)| {
                r.iter()
                    .enumerate()
                    .map(|(j, &c)| 100.0 * c as f64 / div(i, j) as f64)
                    .collect()
            })
            .collect()
    }

    /// Each cell in percent of the grand total.
    pub fn percent_of_total(&self) -> Vec<Vec<f64>> {
        self.percent(|_, _| self.total)
    }

    /// Each cell in percent of its row total (rows sum to 100).
    pub fn percent_of_row(&self) -> Vec<Vec<f64>> {
        self.percent(|i, _| self.row_totals[i])
    }

    /// Each cell in percent of its column total (columns sum to 100).
    pub fn percent_of_column(&self) -> Vec<Vec<f64>> {
        self.percent(|_, j| self.col_totals[j])
    }
}

/// Cross tabulation of the pairs `(a[i], b[i])`, like `pandas.crosstab(a, b, margins=True)`.
/// Categories are sorted ascending. Fails if the inputs differ in length.
pub fn crosstab<R: Ord + Clone, C: Ord + Clone>(
    a: &[R],
    b: &[C],
) -> Result<CrossTab<R, C>, StatsError> {
    if a.len() != b.len() {
        return Err(StatsError::LengthMismatch {
            a: a.len(),
            b: b.len(),
        });
    }
    let mut ri: BTreeMap<&R, usize> = a.iter().map(|k| (k, 0)).collect();
    for (i, v) in ri.values_mut().enumerate() {
        *v = i;
    }
    let mut ci: BTreeMap<&C, usize> = b.iter().map(|k| (k, 0)).collect();
    for (i, v) in ci.values_mut().enumerate() {
        *v = i;
    }
    let mut counts = vec![vec![0usize; ci.len()]; ri.len()];
    for (x, y) in a.iter().zip(b) {
        counts[ri[x]][ci[y]] += 1;
    }
    let row_totals = counts.iter().map(|r| r.iter().sum()).collect();
    let col_totals = (0..ci.len())
        .map(|j| counts.iter().map(|r| r[j]).sum())
        .collect();
    Ok(CrossTab {
        rows: ri.into_keys().cloned().collect(),
        cols: ci.into_keys().cloned().collect(),
        counts,
        row_totals,
        col_totals,
        total: a.len(),
    })
}

/// Result of [`chi2_contingency`] and [`g_test`].
#[derive(Clone, Debug, PartialEq)]
pub struct ContingencyTest {
    /// Statistic (χ² or G), p-value and decision ("variables are dependent").
    pub test: TestResult,
    /// Degrees of freedom `(rows − 1)(cols − 1)`.
    pub df: f64,
    /// Expected counts under independence, `row total · column total / N`.
    pub expected: Vec<Vec<f64>>,
    /// Whether Yates' continuity correction was applied (2×2 tables with correction on).
    pub corrected: bool,
}

/// Checks the table shape and values; returns row totals, column totals and N.
fn margins(observed: &[Vec<f64>]) -> Result<(Vec<f64>, Vec<f64>, f64), StatsError> {
    let r = observed.len();
    let c = observed.first().map_or(0, Vec::len);
    if r < 2 || c < 2 {
        return Err(StatsError::InvalidParameter(format!(
            "contingency table must have at least 2 rows and 2 columns, got {r}×{c}"
        )));
    }
    if let Some(row) = observed.iter().find(|row| row.len() != c) {
        return Err(StatsError::LengthMismatch { a: c, b: row.len() });
    }
    if observed
        .iter()
        .flatten()
        .any(|v| !(v.is_finite() && *v >= 0.0))
    {
        return Err(StatsError::InvalidParameter(
            "contingency table counts must be finite and ≥ 0".into(),
        ));
    }
    let rows: Vec<f64> = observed.iter().map(|r| r.iter().sum()).collect();
    let cols: Vec<f64> = (0..c)
        .map(|j| observed.iter().map(|r| r[j]).sum())
        .collect();
    if rows.iter().chain(&cols).any(|&t| t == 0.0) {
        return Err(StatsError::InvalidParameter(
            "contingency table has an empty row or column (expected count 0)".into(),
        ));
    }
    let n = rows.iter().sum();
    Ok((rows, cols, n))
}

/// Shared part of the χ² and G tests.
fn contingency(
    observed: &[Vec<f64>],
    correction: bool,
    alpha: f64,
    cell: impl Fn(f64, f64) -> f64,
) -> Result<ContingencyTest, StatsError> {
    check_alpha(alpha)?;
    let (rows, cols, n) = margins(observed)?;
    let expected: Vec<Vec<f64>> = rows
        .iter()
        .map(|r| cols.iter().map(|c| r * c / n).collect())
        .collect();
    let df = ((rows.len() - 1) * (cols.len() - 1)) as f64;
    let corrected = correction && df == 1.0;
    let mut stat = 0.0;
    for (orow, erow) in observed.iter().zip(&expected) {
        for (&o, &e) in orow.iter().zip(erow) {
            // Yates: move each observed count up to 0.5 towards its expectation (scipy).
            let o = if corrected {
                o + (e - o).signum() * (e - o).abs().min(0.5)
            } else {
                o
            };
            stat += cell(o, e);
        }
    }
    let p = ChiSquared::new(df).map_or(f64::NAN, |d| d.sf(stat));
    Ok(ContingencyTest {
        test: TestResult::new(stat, p, alpha),
        df,
        expected,
        corrected,
    })
}

/// Pearson's χ² test of independence, like `scipy.stats.chi2_contingency(observed,
/// correction)`: `χ² = Σ (O − E)² / E` with `(r − 1)(c − 1)` degrees of freedom. With
/// `correction` a 2×2 table gets Yates' continuity correction.
///
/// Fails for tables smaller than 2×2, ragged rows, negative counts or an empty row or column.
pub fn chi2_contingency(
    observed: &[Vec<f64>],
    correction: bool,
    alpha: f64,
) -> Result<ContingencyTest, StatsError> {
    contingency(observed, correction, alpha, |o, e| (o - e) * (o - e) / e)
}

/// G-test (log-likelihood ratio) of independence, `G = 2 Σ O ln(O / E)`, like
/// `scipy.stats.chi2_contingency(observed, correction, lambda_="log-likelihood")`.
pub fn g_test(
    observed: &[Vec<f64>],
    correction: bool,
    alpha: f64,
) -> Result<ContingencyTest, StatsError> {
    contingency(observed, correction, alpha, |o, e| {
        if o > 0.0 { 2.0 * o * (o / e).ln() } else { 0.0 }
    })
}

/// Cramér's V, `√(χ² / (N (min(r, c) − 1)))` with the uncorrected χ², in `[0, 1]`, like
/// `scipy.stats.contingency.association(observed, method="cramer")`.
pub fn cramers_v(observed: &[Vec<f64>]) -> Result<f64, StatsError> {
    let chi2 = chi2_contingency(observed, false, 0.05)?;
    let (_, _, n) = margins(observed)?;
    let k = observed.len().min(observed[0].len()) as f64;
    Ok((chi2.test.statistic / (n * (k - 1.0))).sqrt())
}

/// Alternative hypothesis of [`fisher_exact`].
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Alternative {
    /// The odds ratio differs from 1.
    #[default]
    TwoSided,
    /// The odds ratio is below 1.
    Less,
    /// The odds ratio is above 1.
    Greater,
}

/// Result of [`fisher_exact`].
#[derive(Clone, Debug, PartialEq)]
pub struct FisherExact {
    /// Sample odds ratio `a·d / (b·c)` (+∞ if `b·c = 0`, NaN with an empty margin); also
    /// the `statistic` of [`FisherExact::test`].
    pub odds_ratio: f64,
    /// Odds ratio, exact p-value and decision.
    pub test: TestResult,
}

/// Fisher's exact test on the 2×2 table `[[a, b], [c, d]]`, like
/// `scipy.stats.fisher_exact(table, alternative)`.
///
/// Conditional on the margins, `a` is hypergeometric. The two-sided p-value sums the
/// probabilities of all tables no more likely than the observed one (relative tolerance
/// 10⁻⁷, as scipy and R).
pub fn fisher_exact(
    table: [[u64; 2]; 2],
    alternative: Alternative,
    alpha: f64,
) -> Result<FisherExact, StatsError> {
    check_alpha(alpha)?;
    let [[a, b], [c, d]] = table;
    let (r1, c1) = (a + b, a + c);
    let n = a + b + c + d;
    if r1 == 0 || c1 == 0 || r1 == n || c1 == n {
        return Ok(FisherExact {
            odds_ratio: f64::NAN,
            test: TestResult::new(f64::NAN, 1.0, alpha),
        });
    }
    let odds_ratio = if b > 0 && c > 0 {
        (a as f64 * d as f64) / (b as f64 * c as f64)
    } else {
        f64::INFINITY
    };
    let lo = (r1 + c1).saturating_sub(n);
    let hi = r1.min(c1);
    let ln_total = ln_binomial(n, c1);
    let pmf = |x: u64| (ln_binomial(r1, x) + ln_binomial(n - r1, c1 - x) - ln_total).exp();
    let p = match alternative {
        Alternative::Less => (lo..=a).map(pmf).sum::<f64>(),
        Alternative::Greater => (a..=hi).map(pmf).sum::<f64>(),
        Alternative::TwoSided => {
            let limit = pmf(a) * (1.0 + 1e-7);
            (lo..=hi).map(pmf).filter(|&p| p <= limit).sum::<f64>()
        }
    };
    Ok(FisherExact {
        odds_ratio,
        test: TestResult::new(odds_ratio, p.min(1.0), alpha),
    })
}

#[cfg(test)]
mod tests {
    use super::super::assert_close;
    use super::*;

    #[test]
    fn crosstab_counts_and_percentages() {
        let a = ["x", "y", "x", "x"];
        let b = [1, 2, 2, 1];
        let t = crosstab(&a, &b).unwrap();
        assert_eq!(t.rows, vec!["x", "y"]);
        assert_eq!(t.cols, vec![1, 2]);
        assert_eq!(t.counts, vec![vec![2, 1], vec![0, 1]]);
        assert_eq!(
            (t.row_totals.clone(), t.col_totals.clone()),
            (vec![3, 1], vec![2, 2])
        );
        assert_eq!(t.total, 4);
        assert_eq!(t.percent_of_total()[0], vec![50.0, 25.0]);
        assert_close(t.percent_of_row()[0][0], 200.0 / 3.0, 1e-14);
        assert_eq!(t.percent_of_column()[1], vec![0.0, 50.0]);
        assert_eq!(t.table(), vec![vec![2.0, 1.0], vec![0.0, 1.0]]);
        assert!(crosstab(&a, &b[..3]).is_err());
    }

    #[test]
    fn chi2_scipy_docstring() {
        // scipy.stats.chi2_contingency([[10, 10, 20], [20, 20, 20]])
        //   = (2.7777777777777777, 0.24935220877729619, 2, [[12, 12, 16], [18, 18, 24]])
        let obs = vec![vec![10.0, 10.0, 20.0], vec![20.0, 20.0, 20.0]];
        let r = chi2_contingency(&obs, true, 0.05).unwrap();
        assert_close(r.test.statistic, 2.7777777777777777, 1e-14);
        assert_close(r.test.p_value, 0.249_352_208_777_296_2, 1e-13);
        assert_eq!(r.df, 2.0);
        assert_eq!(
            r.expected,
            vec![vec![12.0, 12.0, 16.0], vec![18.0, 18.0, 24.0]]
        );
        assert!(!r.corrected && !r.test.reject);
        // …, lambda_="log-likelihood") = (2.7688587616781319, 0.25046668010954165, 2, …)
        let g = g_test(&obs, true, 0.05).unwrap();
        assert_close(g.test.statistic, 2.768_858_761_678_132, 1e-13);
        assert_close(g.test.p_value, 0.25046668010954165, 1e-12);
        // Cramér's V = √(χ² / (N · 1)).
        assert_close(
            cramers_v(&obs).unwrap(),
            (2.7777777777777777f64 / 100.0).sqrt(),
            1e-14,
        );
    }

    #[test]
    fn yates_on_2x2() {
        // [[10, 20], [30, 40]]: E = [[12, 18], [28, 42]], |O − E| = 2 → 1.5 with Yates.
        let obs = vec![vec![10.0, 20.0], vec![30.0, 40.0]];
        let s = 1.0 / 12.0 + 1.0 / 18.0 + 1.0 / 28.0 + 1.0 / 42.0;
        let r = chi2_contingency(&obs, true, 0.05).unwrap();
        assert!(r.corrected);
        assert_close(r.test.statistic, 2.25 * s, 1e-14);
        let r = chi2_contingency(&obs, false, 0.05).unwrap();
        assert_close(r.test.statistic, 4.0 * s, 1e-14);
        // χ²(1) p-value = erfc(√(χ²/2)).
        let p = statrs::function::erf::erfc((r.test.statistic / 2.0).sqrt());
        assert_close(r.test.p_value, p, 1e-9);
    }

    #[test]
    fn table_errors() {
        assert!(chi2_contingency(&[vec![1.0, 2.0]], false, 0.05).is_err());
        assert!(chi2_contingency(&[vec![1.0, 2.0], vec![3.0]], false, 0.05).is_err());
        assert!(chi2_contingency(&[vec![1.0, -2.0], vec![3.0, 1.0]], false, 0.05).is_err());
        assert!(chi2_contingency(&[vec![0.0, 0.0], vec![3.0, 1.0]], false, 0.05).is_err());
        assert!(cramers_v(&[vec![1.0, 2.0]]).is_err());
    }

    #[test]
    fn fisher_exact_examples() {
        // scipy.stats.fisher_exact([[6, 2], [1, 4]]) = (12.0, 0.10256410256410256)
        let r = fisher_exact([[6, 2], [1, 4]], Alternative::TwoSided, 0.05).unwrap();
        assert_eq!(r.odds_ratio, 12.0);
        assert_close(r.test.p_value, 176.0 / 1716.0, 1e-12);
        // R fisher.test, tea tasting [[3, 1], [1, 3]]: p = 0.4857 (34/70), greater 17/70.
        let t = [[3, 1], [1, 3]];
        let p = |alt| fisher_exact(t, alt, 0.05).unwrap().test.p_value;
        assert_close(p(Alternative::TwoSided), 34.0 / 70.0, 1e-12);
        assert_close(p(Alternative::Greater), 17.0 / 70.0, 1e-12);
        assert_close(p(Alternative::Less), 69.0 / 70.0, 1e-12);
        // Zero cells and empty margins.
        let r = fisher_exact([[5, 0], [0, 5]], Alternative::TwoSided, 0.05).unwrap();
        assert_eq!(r.odds_ratio, f64::INFINITY);
        assert_close(r.test.p_value, 2.0 / 252.0, 1e-12);
        let r = fisher_exact([[0, 0], [2, 3]], Alternative::TwoSided, 0.05).unwrap();
        assert!(r.odds_ratio.is_nan());
        assert_eq!(r.test.p_value, 1.0);
    }
}
