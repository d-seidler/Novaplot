//! Statistical tests on worksheet columns with report sheets (WP-318): hypothesis tests,
//! ANOVA, nonparametric tests, correlation, normality and outlier tests, cross tabulation.
//!
//! [`Session::run_test`] runs one [`StatTest`] described by a [`TestSpec`] and adds a report
//! sheet (`TTest1`, `ANOVA1`, …) to the source workbook as one undo step. The report holds the
//! result tables side by side (each table's title is in the comments of its columns) and a
//! one-line plain-language conclusion; [`Session::compute_test`] returns the same report
//! without changing the project.
//!
//! # Input
//!
//! [`StatInput::Columns`] is the "raw" layout: each column is one sample (group,
//! condition). [`StatInput::Indexed`] is the "indexed" layout: one column of values and one
//! or more group columns (text or numbers); the groups are the distinct labels in the order
//! of first appearance (numeric labels in ascending order). Both layouts give the same
//! result. Masked cells count as missing values.

use std::fmt;

use novaplot_analysis::multivariate::{Distance, Linkage, PcaMatrix};
use novaplot_analysis::stats::timeseries::{ArimaMethod, KpssNull};
use novaplot_analysis::stats::{
    Alternative, AnovaOptions, CorMethod, CorOptions, DixonLevel, GrubbsSide, HypothesisTest,
    LeveneCenter, NanPolicy, PAdjust, PostHocMethod, PostHocOptions, QuantileType, RankTestOptions,
    SsType, StatsError, TestOptions, anderson_normal, anova_factorial, anova_one_way,
    anova_repeated, anova_welch, bartlett_test, binom_test, chi2_contingency, chisq_var_test,
    cor_test, correlation_matrix, cramers_v, crosstab, dagostino_pearson, dixon_q, dunn_test,
    fisher_exact, friedman, generalized_esd, grubbs, jarque_bera, kruskal_wallis, ks_test_two,
    levene_test, lilliefors, mann_whitney, median_test, modified_z_score, partial_cor_test,
    poisson_test_one, poisson_test_two, post_hoc, prop_test_one, prop_test_two, shapiro_wilk,
    sign_test, t_test_one, t_test_paired, t_test_two, tukey_fences, var_test, wilcoxon_signed_rank,
    z_test_one, z_test_two,
};
use novaplot_data::{Column, Value};

pub(crate) use report::common_unit;
pub(crate) use report::report_number as fmt;
pub(crate) use report::tables_to_columns;
pub use report::{Cells, ReportColumn, ReportTable, StatReport};
mod report;
use crate::{OpResult, Session, Workbook};

/// A group of statistical tests: one menu entry and dialog each.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum StatFamily {
    /// Parametric tests on means, variances, proportions and rates.
    Hypothesis,
    /// Analysis of variance.
    Anova,
    /// Rank and other distribution-free tests.
    Nonparametric,
    /// Correlation coefficients with tests.
    Correlation,
    /// Normality and outlier tests, cross tabulation.
    Distribution,
    /// Principal components, cluster and discriminant analysis.
    Multivariate,
    /// ROC curves and survival analysis.
    Survival,
    /// Control charts (statistical process control).
    ControlCharts,
    /// Process capability indices.
    Capability,
    /// Time series: autocorrelation, ARIMA, exponential smoothing, decomposition, unit roots.
    TimeSeries,
}

impl StatFamily {
    /// All families in menu order.
    pub const ALL: [StatFamily; 10] = [
        StatFamily::Hypothesis,
        StatFamily::Anova,
        StatFamily::Nonparametric,
        StatFamily::Correlation,
        StatFamily::Distribution,
        StatFamily::Multivariate,
        StatFamily::Survival,
        StatFamily::ControlCharts,
        StatFamily::Capability,
        StatFamily::TimeSeries,
    ];

    /// Title of the family's dialog.
    pub fn label(self) -> &'static str {
        match self {
            StatFamily::Hypothesis => "Hypothesis tests",
            StatFamily::Anova => "ANOVA",
            StatFamily::Nonparametric => "Nonparametric tests",
            StatFamily::Correlation => "Correlation",
            StatFamily::Distribution => "Normality, outliers and cross tabulation",
            StatFamily::Multivariate => "Multivariate analysis",
            StatFamily::Survival => "ROC curves and survival",
            StatFamily::ControlCharts => "Control chart",
            StatFamily::Capability => "Process capability",
            StatFamily::TimeSeries => "Time series",
        }
    }

    /// The tests of the family, in menu order.
    pub fn tests(self) -> Vec<StatTest> {
        StatTest::ALL
            .iter()
            .copied()
            .filter(|t| t.family() == self)
            .collect()
    }
}

/// What data a test takes (see [`StatTest::input`]).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum InputKind {
    /// One sample.
    One,
    /// Two independent samples.
    Two,
    /// Two paired samples (same rows, or the same order within the two groups).
    Paired,
    /// One sample, or two paired samples.
    OneOrPaired,
    /// Two or more independent samples.
    Groups,
    /// Repeated measures: raw columns are conditions with one row per subject; indexed data
    /// has a subject and a condition column.
    Repeated,
    /// Indexed data with two factor columns.
    TwoFactors,
    /// Two or more raw columns (variables).
    Variables,
    /// Raw columns: X, Y and one or more control variables.
    Partial,
    /// Each column (or group) on its own.
    EachSample,
    /// Two raw columns of category labels.
    Categories,
    /// Raw columns: the variables, then the class (group) column last.
    Classified,
    /// Raw columns: one or more score columns, then the class label column last.
    Scores,
    /// Raw columns: time, event (1 = event, 0 = censored) and an optional group column.
    Survival,
    /// Subgroups: one column cut into subgroups of the subgroup size, one column per
    /// subgroup, or indexed data (a value column and a subgroup id column).
    Subgroups,
    /// One raw column of individual values, in time order.
    Individuals,
    /// Raw columns: the counts (defectives or defects), then the sample sizes (optional for
    /// the np and c charts).
    Counts,
}

impl InputKind {
    /// Whether the input is only raw columns (no indexed layout).
    pub fn columns_only(self) -> bool {
        matches!(
            self,
            InputKind::Variables
                | InputKind::Partial
                | InputKind::Categories
                | InputKind::Classified
                | InputKind::Scores
                | InputKind::Survival
                | InputKind::Individuals
                | InputKind::Counts
        )
    }
}

/// One statistical test or analysis that [`Session::run_test`] runs.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum StatTest {
    /// One-sample t-test of the mean against μ0.
    TTestOne,
    /// Two-sample t-test (Welch, or Student with equal variances).
    TTestTwo,
    /// Paired t-test.
    TTestPaired,
    /// One-sample z-test with known σ.
    ZTestOne,
    /// Two-sample z-test with known σ.
    ZTestTwo,
    /// F test of the ratio of two variances.
    FTest,
    /// χ² test of one variance against σ0².
    ChiSquareVariance,
    /// Levene's (Brown–Forsythe) test of equal variances.
    Levene,
    /// Bartlett's test of equal variances.
    Bartlett,
    /// Exact binomial test of a proportion.
    Binomial,
    /// χ² test of one proportion.
    ProportionOne,
    /// χ² test of two proportions.
    ProportionTwo,
    /// Exact Poisson test of one rate.
    PoissonOne,
    /// Exact test of the ratio of two Poisson rates.
    PoissonTwo,
    /// One-way ANOVA with Welch's ANOVA and a post-hoc test.
    AnovaOneWay,
    /// Two-way ANOVA with interaction.
    AnovaTwoWay,
    /// Repeated-measures ANOVA with sphericity corrections.
    AnovaRepeated,
    /// Wilcoxon signed-rank test (one sample or paired).
    WilcoxonSignedRank,
    /// Mann–Whitney U test (Wilcoxon rank-sum).
    MannWhitney,
    /// Kruskal–Wallis test with Dunn's post-hoc test.
    KruskalWallis,
    /// Friedman rank test.
    Friedman,
    /// Two-sample Kolmogorov–Smirnov test.
    KsTwo,
    /// Sign test (one sample or paired).
    SignTest,
    /// Mood's median test.
    MedianTest,
    /// Pearson, Spearman or Kendall correlation of every pair, with the matrix.
    Correlation,
    /// Partial correlation of X and Y controlling for further variables.
    PartialCorrelation,
    /// Normality tests (Shapiro–Wilk, Lilliefors, Anderson–Darling, D'Agostino, Jarque–Bera).
    Normality,
    /// Outlier tests (Grubbs, Dixon, generalized ESD, Tukey fences, modified z-score).
    Outliers,
    /// Cross tabulation with the χ² test of independence.
    CrossTab,
    /// Principal component analysis with scree plot and biplot.
    Pca,
    /// k-means cluster analysis with a cluster column and a scatter plot by cluster.
    KMeans,
    /// Agglomerative hierarchical cluster analysis with a dendrogram.
    HierarchicalCluster,
    /// Linear discriminant analysis: classification table and functions.
    Lda,
    /// ROC curve of one or more scores with AUC (DeLong standard error).
    Roc,
    /// Comparison of the AUCs of two scores on the same cases (DeLong's test).
    RocCompare,
    /// Kaplan–Meier survival curves with log-rank and Peto–Peto tests.
    KaplanMeier,
    /// X̄–R control chart (subgroup means and ranges).
    XbarR,
    /// X̄–S control chart (subgroup means and standard deviations).
    XbarS,
    /// Individuals and moving-range (I-MR) control chart.
    IndividualsMr,
    /// p chart of the proportion defective.
    PChart,
    /// np chart of the number defective.
    NpChart,
    /// c chart of the number of defects.
    CChart,
    /// u chart of the defects per unit.
    UChart,
    /// Process capability indices (Cp, Cpk, Pp, Ppk, Cpm) with a histogram.
    Capability,
    /// ACF and PACF with the Ljung–Box test and a stem graph.
    Autocorrelation,
    /// ARIMA(p,d,q)(P,D,Q)ₛ model with forecast and prediction band.
    Arima,
    /// Exponential smoothing (simple, Holt, damped, Holt–Winters) with forecast.
    ExpSmoothing,
    /// Classical or STL decomposition into trend, seasonal and remainder.
    Decomposition,
    /// Augmented Dickey–Fuller and KPSS unit-root tests.
    UnitRoot,
}

impl StatTest {
    /// All tests, in menu order.
    pub const ALL: [StatTest; 49] = [
        StatTest::TTestOne,
        StatTest::TTestTwo,
        StatTest::TTestPaired,
        StatTest::ZTestOne,
        StatTest::ZTestTwo,
        StatTest::FTest,
        StatTest::ChiSquareVariance,
        StatTest::Levene,
        StatTest::Bartlett,
        StatTest::Binomial,
        StatTest::ProportionOne,
        StatTest::ProportionTwo,
        StatTest::PoissonOne,
        StatTest::PoissonTwo,
        StatTest::AnovaOneWay,
        StatTest::AnovaTwoWay,
        StatTest::AnovaRepeated,
        StatTest::WilcoxonSignedRank,
        StatTest::MannWhitney,
        StatTest::KruskalWallis,
        StatTest::Friedman,
        StatTest::KsTwo,
        StatTest::SignTest,
        StatTest::MedianTest,
        StatTest::Correlation,
        StatTest::PartialCorrelation,
        StatTest::Normality,
        StatTest::Outliers,
        StatTest::CrossTab,
        StatTest::Pca,
        StatTest::KMeans,
        StatTest::HierarchicalCluster,
        StatTest::Lda,
        StatTest::Roc,
        StatTest::RocCompare,
        StatTest::KaplanMeier,
        StatTest::XbarR,
        StatTest::XbarS,
        StatTest::IndividualsMr,
        StatTest::PChart,
        StatTest::NpChart,
        StatTest::CChart,
        StatTest::UChart,
        StatTest::Capability,
        StatTest::Autocorrelation,
        StatTest::Arima,
        StatTest::ExpSmoothing,
        StatTest::Decomposition,
        StatTest::UnitRoot,
    ];

    /// Stable identifier for scripts and AI clients (`"t_test_two"`).
    pub fn id(self) -> &'static str {
        self.info().0
    }

    /// Name shown in the dialog.
    pub fn label(self) -> &'static str {
        self.info().1
    }

    /// Prefix of the report sheet name (`TTest` → `TTest1`).
    pub fn sheet_prefix(self) -> &'static str {
        self.info().2
    }

    /// The test with identifier `id`.
    pub fn from_id(id: &str) -> Option<StatTest> {
        Self::ALL.iter().copied().find(|t| t.id() == id)
    }

    fn info(self) -> (&'static str, &'static str, &'static str) {
        use StatTest::*;
        match self {
            TTestOne => ("t_test_one", "One-sample t-test", "TTest"),
            TTestTwo => ("t_test_two", "Two-sample t-test", "TTest"),
            TTestPaired => ("t_test_paired", "Paired t-test", "TTest"),
            ZTestOne => ("z_test_one", "One-sample z-test", "ZTest"),
            ZTestTwo => ("z_test_two", "Two-sample z-test", "ZTest"),
            FTest => ("f_test", "F test of two variances", "VarTest"),
            ChiSquareVariance => ("chi2_variance", "χ² test of one variance", "VarTest"),
            Levene => ("levene", "Levene's test (Brown–Forsythe)", "VarTest"),
            Bartlett => ("bartlett", "Bartlett's test", "VarTest"),
            Binomial => ("binomial", "Exact binomial test", "PropTest"),
            ProportionOne => ("proportion_one", "One-proportion test", "PropTest"),
            ProportionTwo => ("proportion_two", "Two-proportion test", "PropTest"),
            PoissonOne => ("poisson_one", "Poisson rate test", "PoissonTest"),
            PoissonTwo => ("poisson_two", "Poisson rate ratio test", "PoissonTest"),
            AnovaOneWay => ("anova_one_way", "One-way ANOVA", "ANOVA"),
            AnovaTwoWay => ("anova_two_way", "Two-way ANOVA", "ANOVA"),
            AnovaRepeated => ("anova_repeated", "Repeated-measures ANOVA", "RMANOVA"),
            WilcoxonSignedRank => (
                "wilcoxon_signed_rank",
                "Wilcoxon signed-rank test",
                "Wilcoxon",
            ),
            MannWhitney => ("mann_whitney", "Mann–Whitney U test", "MannWhitney"),
            KruskalWallis => ("kruskal_wallis", "Kruskal–Wallis test", "KruskalWallis"),
            Friedman => ("friedman", "Friedman test", "Friedman"),
            KsTwo => (
                "ks_two_sample",
                "Kolmogorov–Smirnov two-sample test",
                "KSTest",
            ),
            SignTest => ("sign_test", "Sign test", "SignTest"),
            MedianTest => ("median_test", "Mood's median test", "MedianTest"),
            Correlation => (
                "correlation",
                "Correlation (pairs and matrix)",
                "Correlation",
            ),
            PartialCorrelation => ("partial_correlation", "Partial correlation", "PartialCor"),
            Normality => ("normality", "Normality tests", "Normality"),
            Outliers => ("outliers", "Outlier tests", "Outliers"),
            CrossTab => ("cross_tab", "Cross tabulation and χ² test", "CrossTab"),
            Pca => ("pca", "Principal component analysis (PCA)", "PCA"),
            KMeans => ("kmeans", "k-means cluster analysis", "KMeans"),
            HierarchicalCluster => (
                "hierarchical_cluster",
                "Hierarchical cluster analysis",
                "HCluster",
            ),
            Lda => ("lda", "Linear discriminant analysis (LDA)", "LDA"),
            Roc => ("roc", "ROC curve", "ROC"),
            RocCompare => ("roc_compare", "Compare two ROC curves (DeLong)", "ROC"),
            KaplanMeier => ("kaplan_meier", "Kaplan–Meier survival", "Survival"),
            XbarR => ("xbar_r", "Xbar–R chart", "ControlChart"),
            XbarS => ("xbar_s", "Xbar–S chart", "ControlChart"),
            IndividualsMr => ("i_mr", "I-MR chart (individuals)", "ControlChart"),
            PChart => ("p_chart", "p chart (proportion defective)", "ControlChart"),
            NpChart => ("np_chart", "np chart (number defective)", "ControlChart"),
            CChart => ("c_chart", "c chart (defects)", "ControlChart"),
            UChart => ("u_chart", "u chart (defects per unit)", "ControlChart"),
            Capability => ("capability", "Process capability", "Capability"),
            Autocorrelation => ("acf", "Autocorrelation (ACF, PACF)", "Autocorrelation"),
            Arima => ("arima", "ARIMA model and forecast", "ARIMA"),
            ExpSmoothing => ("exp_smoothing", "Exponential smoothing", "Smoothing"),
            Decomposition => ("decomposition", "Seasonal decomposition", "Decomposition"),
            UnitRoot => ("unit_root", "Unit-root tests (ADF, KPSS)", "UnitRoot"),
        }
    }

    /// The guide example whose dataset suits the analysis, with the columns to select (in
    /// order), for analyses that need a particular data layout.
    pub fn example(self) -> Option<(&'static str, &'static [usize])> {
        use StatTest::*;
        Some(match self {
            Pca => ("pca", &[0, 1, 2, 3, 4]),
            KMeans | HierarchicalCluster => ("k-means", &[0, 1]),
            Lda => ("k-means", &[0, 1, 2]),
            Roc => ("roc-curve", &[0, 2]),
            RocCompare => ("roc-curve", &[0, 1, 2]),
            KaplanMeier => ("kaplan-meier", &[0, 1, 2]),
            XbarR | XbarS => ("xbar-r-chart", &[1]),
            IndividualsMr => ("imr-chart", &[1]),
            PChart => ("p-chart", &[1, 2]),
            Capability => ("process-capability", &[1]),
            Autocorrelation => ("autocorrelation", &[1]),
            Arima | UnitRoot => ("arima-forecast", &[1]),
            ExpSmoothing => ("holt-winters", &[1]),
            Decomposition => ("stl-decomposition", &[1]),
            _ => return None,
        })
    }

    /// Whether the analysis also makes graphs (and possibly data sheets or a cluster column),
    /// not only the report sheet.
    pub fn makes_graphs(self) -> bool {
        matches!(
            self.family(),
            StatFamily::Multivariate
                | StatFamily::Survival
                | StatFamily::ControlCharts
                | StatFamily::Capability
                | StatFamily::TimeSeries
        ) && !matches!(self, StatTest::Lda | StatTest::UnitRoot)
    }

    /// The family (menu entry) of the test.
    pub fn family(self) -> StatFamily {
        use StatTest::*;
        match self {
            TTestOne | TTestTwo | TTestPaired | ZTestOne | ZTestTwo | FTest | ChiSquareVariance
            | Levene | Bartlett | Binomial | ProportionOne | ProportionTwo | PoissonOne
            | PoissonTwo => StatFamily::Hypothesis,
            AnovaOneWay | AnovaTwoWay | AnovaRepeated => StatFamily::Anova,
            WilcoxonSignedRank | MannWhitney | KruskalWallis | Friedman | KsTwo | SignTest
            | MedianTest => StatFamily::Nonparametric,
            Correlation | PartialCorrelation => StatFamily::Correlation,
            Normality | Outliers | CrossTab => StatFamily::Distribution,
            Pca | KMeans | HierarchicalCluster | Lda => StatFamily::Multivariate,
            Roc | RocCompare | KaplanMeier => StatFamily::Survival,
            XbarR | XbarS | IndividualsMr | PChart | NpChart | CChart | UChart => {
                StatFamily::ControlCharts
            }
            Capability => StatFamily::Capability,
            Autocorrelation | Arima | ExpSmoothing | Decomposition | UnitRoot => {
                StatFamily::TimeSeries
            }
        }
    }

    /// What data the test takes.
    pub fn input(self) -> InputKind {
        use StatTest::*;
        match self {
            TTestOne | ZTestOne | ChiSquareVariance | Binomial | ProportionOne | PoissonOne => {
                InputKind::One
            }
            TTestTwo | ZTestTwo | FTest | ProportionTwo | PoissonTwo | MannWhitney | KsTwo => {
                InputKind::Two
            }
            TTestPaired => InputKind::Paired,
            WilcoxonSignedRank | SignTest => InputKind::OneOrPaired,
            Levene | Bartlett | AnovaOneWay | KruskalWallis | MedianTest => InputKind::Groups,
            AnovaRepeated | Friedman => InputKind::Repeated,
            AnovaTwoWay => InputKind::TwoFactors,
            Correlation | Pca | KMeans | HierarchicalCluster => InputKind::Variables,
            PartialCorrelation => InputKind::Partial,
            Normality | Outliers => InputKind::EachSample,
            CrossTab => InputKind::Categories,
            Lda => InputKind::Classified,
            Roc | RocCompare => InputKind::Scores,
            KaplanMeier => InputKind::Survival,
            XbarR | XbarS | Capability => InputKind::Subgroups,
            IndividualsMr | Autocorrelation | Arima | ExpSmoothing | Decomposition | UnitRoot => {
                InputKind::Individuals
            }
            PChart | NpChart | CChart | UChart => InputKind::Counts,
        }
    }

    /// Keys of the [`StatOptions`] the test uses (see [`StatOptions::set`]).
    pub fn options(self) -> &'static [&'static str] {
        use StatTest::*;
        match self {
            TTestOne | TTestPaired => &["alternative", "conf_level", "alpha", "null_value"],
            TTestTwo => &[
                "alternative",
                "conf_level",
                "alpha",
                "null_value",
                "var_equal",
            ],
            ZTestOne => &["alternative", "conf_level", "alpha", "null_value", "sigma"],
            ZTestTwo => &[
                "alternative",
                "conf_level",
                "alpha",
                "null_value",
                "sigma",
                "sigma2",
            ],
            FTest | ChiSquareVariance | PoissonTwo => {
                &["alternative", "conf_level", "alpha", "null_value"]
            }
            Levene => &["alpha", "levene_center"],
            Bartlett | MedianTest | Normality => &["alpha"],
            Binomial | PoissonOne => &[
                "alternative",
                "conf_level",
                "alpha",
                "null_value",
                "exposure",
            ],
            ProportionOne => &[
                "alternative",
                "conf_level",
                "alpha",
                "null_value",
                "exposure",
                "correct",
            ],
            ProportionTwo => &["alternative", "conf_level", "alpha", "exposure", "correct"],
            AnovaOneWay => &["alpha", "conf_level", "post_hoc"],
            AnovaTwoWay => &["alpha", "interactions", "ss_type"],
            AnovaRepeated | Friedman => &["alpha"],
            WilcoxonSignedRank | MannWhitney | SignTest => &[
                "alternative",
                "conf_level",
                "alpha",
                "null_value",
                "correct",
            ],
            KsTwo => &["alternative", "alpha"],
            KruskalWallis => &["alpha", "p_adjust"],
            Correlation | PartialCorrelation => &["method", "alternative", "conf_level", "alpha"],
            Outliers => &["alpha", "max_outliers"],
            CrossTab => &["alpha", "correct"],
            Pca => &["matrix"],
            KMeans => &["k", "seed", "restarts"],
            HierarchicalCluster => &["linkage", "distance", "k"],
            Lda => &[],
            Roc => &["positive", "conf_level"],
            RocCompare => &["positive", "conf_level", "alpha"],
            KaplanMeier => &["conf_level", "alpha", "ci_band"],
            XbarR | XbarS => &["subgroup_size", "phase_one", "mean", "sigma", "rules"],
            IndividualsMr => &["phase_one", "mean", "sigma", "rules"],
            PChart | CChart | UChart => &["phase_one", "mean", "rules"],
            NpChart => &["subgroup_size", "phase_one", "mean", "rules"],
            Capability => &["subgroup_size", "lsl", "usl", "target", "conf_level"],
            Autocorrelation => &["max_lag", "conf_level", "alpha"],
            Arima => &[
                "p",
                "d",
                "q",
                "seasonal_p",
                "seasonal_d",
                "seasonal_q",
                "period",
                "estimation",
                "horizon",
                "conf_level",
                "alpha",
            ],
            ExpSmoothing => &["model", "period", "horizon", "conf_level"],
            Decomposition => &["decomposition", "period"],
            UnitRoot => &["kpss_null", "alpha"],
        }
    }
}

impl fmt::Display for StatTest {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(self.label())
    }
}

/// Where the data of a test come from (column indices of the source sheet).
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum StatInput {
    /// Raw layout: each column is one sample, condition or variable.
    Columns(Vec<usize>),
    /// Indexed layout: a value column and the group column(s): one for group tests, two
    /// for the two-way ANOVA (factor A, factor B) and the repeated measures (subject,
    /// condition).
    Indexed {
        /// Column of the measured values.
        values: usize,
        /// Group (factor) columns.
        groups: Vec<usize>,
    },
}

/// Options of a test; each test uses the ones listed by [`StatTest::options`].
#[derive(Debug, Clone, PartialEq)]
pub struct StatOptions {
    /// Alternative hypothesis (`alternative`: `two_sided`, `less`, `greater`).
    pub alternative: Alternative,
    /// Confidence level of the intervals (`conf_level`), default 0.95.
    pub conf_level: f64,
    /// Significance level of the conclusion (`alpha`), default 0.05.
    pub alpha: f64,
    /// Value under the null hypothesis (`null_value`): the mean μ0 (one-sample and paired
    /// tests, Wilcoxon, sign test), the difference of means (two-sample tests), the variance
    /// ratio (F test), the variance σ0² (χ² test), the proportion p0, the rate (Poisson) or
    /// the rate ratio. `None` uses the usual default (0, 1 for ratios, 0.5 for proportions).
    pub null_value: Option<f64>,
    /// Known standard deviation of the (first) sample for the z-tests (`sigma`).
    pub sigma: Option<f64>,
    /// Known standard deviation of the second sample (`sigma2`), default `sigma`.
    pub sigma2: Option<f64>,
    /// Student's t-test with pooled variance instead of Welch's (`var_equal`).
    pub var_equal: bool,
    /// Post-hoc test after the one-way ANOVA (`post_hoc`: `tukey`, `bonferroni`, `holm`,
    /// `scheffe`, `sidak`, `fisher_lsd`, `games_howell`, `none`). Default Tukey.
    pub post_hoc: Option<PostHocMethod>,
    /// p-value adjustment of Dunn's test (`p_adjust`: `holm`, `bonferroni`, `bh`, `none`).
    pub p_adjust: PAdjust,
    /// Centre of Levene's test (`levene_center`: `median`, `mean`).
    pub levene_center: LeveneCenter,
    /// Correlation coefficient (`method`: `pearson`, `spearman`, `kendall`).
    pub cor_method: CorMethod,
    /// Trials per row (proportion tests) or exposure time per row (Poisson tests)
    /// (`exposure`), default 1: the values are the successes or events of each row.
    pub exposure: f64,
    /// Continuity correction (`correct`), default on.
    pub correct: bool,
    /// Two-way ANOVA with the interaction term (`interactions`), default on.
    pub interactions: bool,
    /// Type of the sums of squares of the two-way ANOVA (`ss_type`: 1, 2, 3), default III.
    pub ss_type: SsType,
    /// Largest number of outliers the generalized ESD test looks for (`max_outliers`).
    pub max_outliers: usize,
    /// Matrix the PCA decomposes (`matrix`: `correlation`, `covariance`), default
    /// correlation.
    pub pca_matrix: PcaMatrix,
    /// Number of clusters of the k-means and of the cut of the hierarchical clustering (`k`),
    /// default 3.
    pub clusters: usize,
    /// Seed of the random k-means++ starts (`seed`), default 1.
    pub seed: u64,
    /// Number of k-means starts; the best one is kept (`restarts`), default 10.
    pub restarts: usize,
    /// Cluster distance of the hierarchical clustering (`linkage`: `ward`, `single`,
    /// `complete`, `average`), default Ward.
    pub linkage: Linkage,
    /// Distance between observations (`distance`: `euclidean`, `manhattan`, `correlation`),
    /// default Euclidean.
    pub distance: Distance,
    /// Label of the positive class of a ROC curve (`positive`). Empty: the larger of two
    /// numeric labels, else the second label in order of appearance.
    pub positive: String,
    /// Draw the pointwise confidence band of the Kaplan–Meier curves (`ci_band`), default off.
    pub ci_band: bool,
    /// Subgroup size (`subgroup_size`), default 5: a single data column is cut into
    /// consecutive subgroups of this size (X̄–R, X̄–S, capability; 1 = individuals with the
    /// moving-range sigma), and the constant sample size of the np chart without a size
    /// column.
    pub subgroup_size: usize,
    /// Number of leading subgroups (points) the control limits are estimated from
    /// (`phase_one`, phase I); 0 = all.
    pub phase_one: usize,
    /// Known process mean of a control chart (`mean`); with `sigma` it replaces the
    /// estimate. For the p, np, c and u charts the known proportion defective (p, np) or
    /// defects per unit (c, u).
    pub process_mean: Option<f64>,
    /// Run rules of a control chart (`rules`: `none`, `western_electric`, `nelson`), default
    /// Western Electric.
    pub rules: crate::RunRules,
    /// Lower specification limit of the capability analysis (`lsl`).
    pub lsl: Option<f64>,
    /// Upper specification limit of the capability analysis (`usl`).
    pub usl: Option<f64>,
    /// Target of the capability analysis (`target`), default the middle of the limits.
    pub target: Option<f64>,
    /// Largest lag of the autocorrelation (`max_lag`; empty or 0: 10·log₁₀ n).
    pub max_lag: Option<usize>,
    /// ARIMA order (`p`, `d`, `q`), default (1, 1, 1).
    pub order: [usize; 3],
    /// Seasonal ARIMA order (`seasonal_p`, `seasonal_d`, `seasonal_q`), default none.
    pub seasonal: [usize; 3],
    /// Seasonal period (`period`) of the seasonal ARIMA, Holt–Winters and the
    /// decomposition, default 12.
    pub period: usize,
    /// ARIMA estimation (`estimation`: `css_ml`, `ml`, `css`), default CSS then ML.
    pub estimation: ArimaMethod,
    /// Forecast horizon in steps (`horizon`), default 12.
    pub horizon: usize,
    /// Exponential smoothing model (`model`: `simple`, `holt`, `damped`, `additive`,
    /// `multiplicative`), default Holt–Winters additive.
    pub smoothing: crate::SmoothingModel,
    /// Decomposition method (`decomposition`: `stl`, `additive`, `multiplicative`), default
    /// STL.
    pub decomposition: crate::DecompositionMethod,
    /// Null hypothesis of the KPSS test (`kpss_null`: `level`, `trend`), default level.
    pub kpss_null: KpssNull,
}

impl Default for StatOptions {
    fn default() -> Self {
        Self {
            alternative: Alternative::TwoSided,
            conf_level: 0.95,
            alpha: 0.05,
            null_value: None,
            sigma: None,
            sigma2: None,
            var_equal: false,
            post_hoc: Some(PostHocMethod::Tukey),
            p_adjust: PAdjust::Holm,
            levene_center: LeveneCenter::Median,
            cor_method: CorMethod::Pearson,
            exposure: 1.0,
            correct: true,
            interactions: true,
            ss_type: SsType::III,
            max_outliers: 3,
            pca_matrix: PcaMatrix::Correlation,
            clusters: 3,
            seed: 1,
            restarts: 10,
            linkage: Linkage::Ward,
            distance: Distance::Euclidean,
            positive: String::new(),
            ci_band: false,
            subgroup_size: 5,
            phase_one: 0,
            process_mean: None,
            rules: crate::RunRules::WesternElectric,
            lsl: None,
            usl: None,
            target: None,
            max_lag: None,
            order: [1, 1, 1],
            seasonal: [0, 0, 0],
            period: 12,
            estimation: ArimaMethod::CssMl,
            horizon: 12,
            smoothing: crate::SmoothingModel::Additive,
            decomposition: crate::DecompositionMethod::Stl,
            kpss_null: KpssNull::Level,
        }
    }
}

/// Names of the linkages for [`StatOptions::set`], in dialog order.
pub const LINKAGES: [(&str, Linkage); 4] = [
    ("ward", Linkage::Ward),
    ("average", Linkage::Average),
    ("complete", Linkage::Complete),
    ("single", Linkage::Single),
];

/// Names of the observation distances for [`StatOptions::set`], in dialog order.
pub const DISTANCES: [(&str, Distance); 3] = [
    ("euclidean", Distance::Euclidean),
    ("manhattan", Distance::Manhattan),
    ("correlation", Distance::Correlation),
];

/// Names of the post-hoc methods for [`StatOptions::set`], in dialog order.
pub const POST_HOC_METHODS: [(&str, PostHocMethod); 7] = [
    ("tukey", PostHocMethod::Tukey),
    ("bonferroni", PostHocMethod::Bonferroni),
    ("holm", PostHocMethod::Holm),
    ("scheffe", PostHocMethod::Scheffe),
    ("sidak", PostHocMethod::Sidak),
    ("fisher_lsd", PostHocMethod::FisherLsd),
    ("games_howell", PostHocMethod::GamesHowell),
];

impl StatOptions {
    /// Sets option `key` (the names of the field docs) from text, as AI clients and scripts
    /// pass it: numbers, `true`/`false` and the listed names.
    pub fn set(&mut self, key: &str, value: &str) -> OpResult<()> {
        let v = value.trim();
        let number = || {
            v.parse::<f64>()
                .ok()
                .filter(|x| x.is_finite())
                .ok_or_else(|| format!("'{key}' must be a number, got '{value}'."))
        };
        let flag = || match v {
            "true" | "1" | "yes" => Ok(true),
            "false" | "0" | "no" => Ok(false),
            _ => Err(format!("'{key}' must be true or false, got '{value}'.")),
        };
        let unknown = |choices: &str| format!("'{key}' must be one of {choices}, got '{value}'.");
        match key {
            "alternative" => {
                self.alternative = match v {
                    "two_sided" | "two-sided" => Alternative::TwoSided,
                    "less" => Alternative::Less,
                    "greater" => Alternative::Greater,
                    _ => return Err(unknown("two_sided, less, greater")),
                }
            }
            "conf_level" | "alpha" => {
                let x = number()?;
                if !(x > 0.0 && x < 1.0) {
                    return Err(format!("'{key}' must lie between 0 and 1, got {x}."));
                }
                if key == "alpha" {
                    self.alpha = x;
                } else {
                    self.conf_level = x;
                }
            }
            "null_value" => self.null_value = Some(number()?),
            "sigma" | "sigma2" => {
                let x = number()?;
                if x <= 0.0 {
                    return Err(format!("'{key}' must be positive, got {x}."));
                }
                if key == "sigma" {
                    self.sigma = Some(x);
                } else {
                    self.sigma2 = Some(x);
                }
            }
            "var_equal" => self.var_equal = flag()?,
            "correct" => self.correct = flag()?,
            "interactions" => self.interactions = flag()?,
            "post_hoc" => {
                self.post_hoc = if v == "none" {
                    None
                } else {
                    Some(
                        POST_HOC_METHODS
                            .iter()
                            .find(|(n, _)| *n == v)
                            .map(|(_, m)| *m)
                            .ok_or_else(|| {
                                unknown("tukey, bonferroni, holm, scheffe, sidak, fisher_lsd, games_howell, none")
                            })?,
                    )
                }
            }
            "p_adjust" => {
                self.p_adjust = match v {
                    "holm" => PAdjust::Holm,
                    "bonferroni" => PAdjust::Bonferroni,
                    "bh" | "fdr" => PAdjust::BenjaminiHochberg,
                    "none" => PAdjust::None,
                    _ => return Err(unknown("holm, bonferroni, bh, none")),
                }
            }
            "levene_center" => {
                self.levene_center = match v {
                    "median" => LeveneCenter::Median,
                    "mean" => LeveneCenter::Mean,
                    _ => return Err(unknown("median, mean")),
                }
            }
            "method" => {
                self.cor_method = match v {
                    "pearson" => CorMethod::Pearson,
                    "spearman" => CorMethod::Spearman,
                    "kendall" => CorMethod::Kendall,
                    _ => return Err(unknown("pearson, spearman, kendall")),
                }
            }
            "exposure" => {
                let x = number()?;
                if x <= 0.0 {
                    return Err(format!("'exposure' must be positive, got {x}."));
                }
                self.exposure = x;
            }
            "ss_type" => {
                self.ss_type = match v {
                    "1" | "I" => SsType::I,
                    "2" | "II" => SsType::II,
                    "3" | "III" => SsType::III,
                    _ => return Err(unknown("1, 2, 3")),
                }
            }
            "max_outliers" => {
                self.max_outliers =
                    v.parse::<usize>().ok().filter(|&k| k >= 1).ok_or_else(|| {
                        format!("'max_outliers' must be an integer ≥ 1, got '{value}'.")
                    })?
            }
            "matrix" => {
                self.pca_matrix = match v {
                    "correlation" => PcaMatrix::Correlation,
                    "covariance" => PcaMatrix::Covariance,
                    _ => return Err(unknown("correlation, covariance")),
                }
            }
            "k" | "restarts" => {
                let n = v
                    .parse::<usize>()
                    .ok()
                    .filter(|&k| k >= 1)
                    .ok_or_else(|| format!("'{key}' must be an integer ≥ 1, got '{value}'."))?;
                if key == "k" {
                    self.clusters = n;
                } else {
                    self.restarts = n;
                }
            }
            "seed" => {
                self.seed = v
                    .parse::<u64>()
                    .map_err(|_| format!("'seed' must be a whole number ≥ 0, got '{value}'."))?
            }
            "linkage" => {
                self.linkage = LINKAGES
                    .iter()
                    .find(|(n, _)| *n == v)
                    .map(|(_, l)| *l)
                    .ok_or_else(|| unknown("ward, average, complete, single"))?
            }
            "distance" => {
                self.distance = DISTANCES
                    .iter()
                    .find(|(n, _)| *n == v)
                    .map(|(_, d)| *d)
                    .ok_or_else(|| unknown("euclidean, manhattan, correlation"))?
            }
            "positive" => self.positive = v.to_owned(),
            "ci_band" => self.ci_band = flag()?,
            "subgroup_size" => {
                self.subgroup_size = v
                    .parse::<usize>()
                    .ok()
                    .filter(|&k| (1..=100).contains(&k))
                    .ok_or_else(|| {
                        format!(
                            "'subgroup_size' must be a whole number from 1 to 100, got '{value}'."
                        )
                    })?
            }
            "phase_one" => {
                self.phase_one = v.parse::<usize>().map_err(|_| {
                    format!("'phase_one' must be a whole number ≥ 0 (0 = all), got '{value}'.")
                })?
            }
            "mean" | "lsl" | "usl" | "target" => {
                let x = if v.is_empty() { None } else { Some(number()?) };
                match key {
                    "mean" => self.process_mean = x,
                    "lsl" => self.lsl = x,
                    "usl" => self.usl = x,
                    _ => self.target = x,
                }
            }
            "rules" => {
                self.rules = crate::RUN_RULES
                    .iter()
                    .find(|(n, _)| *n == v)
                    .map(|(_, r)| *r)
                    .ok_or_else(|| unknown("none, western_electric, nelson"))?
            }
            "max_lag" => {
                self.max_lag = if v.is_empty() {
                    None
                } else {
                    Some(v.parse::<usize>().map_err(|_| {
                        format!(
                            "'max_lag' must be a whole number ≥ 0 (0 = automatic), got '{value}'."
                        )
                    })?)
                    .filter(|&k| k > 0)
                }
            }
            "p" | "d" | "q" | "seasonal_p" | "seasonal_d" | "seasonal_q" => {
                let k = v
                    .parse::<usize>()
                    .ok()
                    .filter(|&k| k <= 10)
                    .ok_or_else(|| {
                        format!("'{key}' must be a whole number from 0 to 10, got '{value}'.")
                    })?;
                match key {
                    "p" => self.order[0] = k,
                    "d" => self.order[1] = k,
                    "q" => self.order[2] = k,
                    "seasonal_p" => self.seasonal[0] = k,
                    "seasonal_d" => self.seasonal[1] = k,
                    _ => self.seasonal[2] = k,
                }
            }
            "period" | "horizon" => {
                let k = v
                    .parse::<usize>()
                    .ok()
                    .filter(|&k| (1..=10_000).contains(&k))
                    .ok_or_else(|| {
                        format!("'{key}' must be a whole number from 1 to 10000, got '{value}'.")
                    })?;
                if key == "period" {
                    self.period = k;
                } else {
                    self.horizon = k;
                }
            }
            "estimation" => {
                self.estimation = crate::ARIMA_METHODS
                    .iter()
                    .find(|(n, _)| *n == v)
                    .map(|(_, m)| *m)
                    .ok_or_else(|| unknown("css_ml, ml, css"))?
            }
            "model" => {
                self.smoothing = crate::SMOOTHING_MODELS
                    .iter()
                    .find(|(n, _)| *n == v)
                    .map(|(_, m)| *m)
                    .ok_or_else(|| unknown("simple, holt, damped, additive, multiplicative"))?
            }
            "decomposition" => {
                self.decomposition = crate::DECOMPOSITIONS
                    .iter()
                    .find(|(n, _)| *n == v)
                    .map(|(_, m)| *m)
                    .ok_or_else(|| unknown("stl, additive, multiplicative"))?
            }
            "kpss_null" => {
                self.kpss_null = match v {
                    "level" => KpssNull::Level,
                    "trend" => KpssNull::Trend,
                    _ => return Err(unknown("level, trend")),
                }
            }
            _ => return Err(format!("Unknown statistics option '{key}'.")),
        }
        Ok(())
    }

    fn test_options(&self) -> TestOptions {
        TestOptions {
            alternative: self.alternative,
            conf_level: self.conf_level,
        }
    }

    fn rank_options(&self, mu: f64) -> RankTestOptions {
        RankTestOptions {
            alternative: self.alternative,
            conf_level: self.conf_level,
            mu,
            exact: None,
            correct: self.correct,
        }
    }

    fn cor_options(&self) -> CorOptions {
        CorOptions {
            alternative: self.alternative,
            conf_level: self.conf_level,
            ..CorOptions::default()
        }
    }
}

/// A test to run: which test on which data of which sheet, with which options.
#[derive(Debug, Clone, PartialEq)]
pub struct TestSpec {
    /// Index of the source sheet.
    pub book: usize,
    /// The test.
    pub test: StatTest,
    /// The data.
    pub input: StatInput,
    /// The options.
    pub options: StatOptions,
}

// ---------------------------------------------------------------------------------------------
// Reading the data

/// A factor level: ordered by position, shown by name.
#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord)]
pub(crate) struct Level(pub(crate) usize, pub(crate) String);

impl fmt::Display for Level {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(&self.1)
    }
}

/// Samples with their names and the sheet row of every value.
struct Groups {
    names: Vec<String>,
    data: Vec<Vec<f64>>,
    rows: Vec<Vec<usize>>,
}

impl Groups {
    fn refs(&self) -> Vec<&[f64]> {
        self.data.iter().map(Vec::as_slice).collect()
    }

    /// Long format: all values with the level of their group.
    fn long(&self) -> (Vec<f64>, Vec<Level>) {
        let mut values = Vec::new();
        let mut levels = Vec::new();
        for (k, d) in self.data.iter().enumerate() {
            values.extend_from_slice(d);
            levels.extend(std::iter::repeat_n(
                Level(k, self.names[k].clone()),
                d.len(),
            ));
        }
        (values, levels)
    }

    fn exactly(&self, n: usize, test: StatTest) -> OpResult<()> {
        if self.data.len() == n {
            return Ok(());
        }
        let what = if n == 1 {
            "one sample (one column)".to_owned()
        } else {
            format!("{n} samples (columns or groups)")
        };
        Err(format!(
            "The {} needs {what}, got {}.",
            test.label(),
            self.data.len()
        ))
    }
}

fn column(wb: &Workbook, c: usize) -> OpResult<&Column> {
    wb.columns
        .get(c)
        .ok_or_else(|| format!("Worksheet {} has no column {}.", wb.name, c + 1))
}

/// The numbers of column `c` (masked cells NaN); fails for a column without any number.
pub(crate) fn numeric(wb: &Workbook, c: usize) -> OpResult<Vec<f64>> {
    let col = column(wb, c)?;
    let v = col.analysis_values();
    if !v.iter().any(|x| x.is_finite()) {
        return Err(format!(
            "Column {} ({}) has no numbers: it holds text or is empty. Choose a numeric column{}.",
            col.meta.short_name,
            col.meta.display_name(),
            if col.is_empty() {
                ""
            } else {
                ", or use it as the group column of indexed data"
            }
        ));
    }
    Ok(v)
}

/// The label of every row of column `c` (`None` for missing and masked cells).
pub(crate) fn labels(wb: &Workbook, c: usize) -> OpResult<Vec<Option<String>>> {
    let col = column(wb, c)?;
    Ok((0..col.len())
        .map(|i| {
            if col.is_masked(i) {
                return None;
            }
            match col.get(i).ok()? {
                Value::Missing => None,
                Value::F64(v) if v.is_nan() => None,
                // These labels are also group keys and can be saved as the positive ROC class.
                Value::F64(v) => Some(crate::fitting::fmt(v)),
                Value::I64(v) => Some(v.to_string()),
                Value::Text(s) | Value::Category(s) => {
                    let s = s.trim();
                    (!s.is_empty()).then(|| s.to_owned())
                }
                other => Some(format!("{other:?}")),
            }
        })
        .collect())
}

/// The distinct labels in order of first appearance, or in ascending order if all are
/// numbers.
pub(crate) fn level_order(labels: &[Option<String>]) -> Vec<String> {
    let mut order: Vec<String> = Vec::new();
    for l in labels.iter().flatten() {
        if !order.contains(l) {
            order.push(l.clone());
        }
    }
    let nums: Option<Vec<f64>> = order.iter().map(|l| l.parse::<f64>().ok()).collect();
    if let Some(nums) = nums {
        let mut pairs: Vec<(f64, String)> = nums.into_iter().zip(order).collect();
        pairs.sort_by(|a, b| a.0.total_cmp(&b.0));
        order = pairs.into_iter().map(|(_, l)| l).collect();
    }
    order
}

/// A factor column as levels (`None` for rows without a label) and its name.
pub(crate) fn factor(wb: &Workbook, c: usize) -> OpResult<(String, Vec<Option<Level>>)> {
    let labels = labels(wb, c)?;
    let order = level_order(&labels);
    let levels = labels
        .into_iter()
        .map(|l| {
            l.map(|l| {
                let k = order.iter().position(|o| *o == l).unwrap_or(0);
                Level(k, l)
            })
        })
        .collect();
    let name = column(wb, c)?.meta.display_name().to_owned();
    Ok((name, levels))
}

pub(crate) fn name_of(wb: &Workbook, c: usize) -> String {
    wb.columns
        .get(c)
        .map_or(String::new(), |c| c.meta.display_name().to_owned())
}

/// The samples of `input`: one per column, or one per group of the group column.
fn groups(wb: &Workbook, input: &StatInput) -> OpResult<Groups> {
    match input {
        StatInput::Columns(cols) => {
            if cols.is_empty() {
                return Err("Select the data columns first.".into());
            }
            let mut g = Groups {
                names: Vec::new(),
                data: Vec::new(),
                rows: Vec::new(),
            };
            for &c in cols {
                let v = numeric(wb, c)?;
                g.rows.push((0..v.len()).collect());
                g.data.push(v);
                g.names.push(name_of(wb, c));
            }
            Ok(g)
        }
        StatInput::Indexed { values, groups } => {
            let [gc] = groups.as_slice() else {
                return Err(format!(
                    "Indexed data for this test needs one group column, got {}.",
                    groups.len()
                ));
            };
            if gc == values {
                return Err("The value column and the group column must differ.".into());
            }
            let v = numeric(wb, *values)?;
            let (_, levels) = factor(wb, *gc)?;
            let k = levels.iter().flatten().map(|l| l.0 + 1).max().unwrap_or(0);
            let mut g = Groups {
                names: vec![String::new(); k],
                data: vec![Vec::new(); k],
                rows: vec![Vec::new(); k],
            };
            for (i, l) in levels.iter().enumerate() {
                if let Some(l) = l {
                    g.names[l.0].clone_from(&l.1);
                    g.data[l.0].push(v.get(i).copied().unwrap_or(f64::NAN));
                    g.rows[l.0].push(i);
                }
            }
            Ok(g)
        }
    }
}

/// Repeated-measures data in long format: values, subjects and conditions.
fn repeated(wb: &Workbook, input: &StatInput) -> OpResult<(Vec<f64>, Vec<Level>, Vec<Level>)> {
    match input {
        StatInput::Columns(_) => {
            let g = groups(wb, input)?;
            if g.data.len() < 2 {
                return Err(format!(
                    "Repeated measures need two or more condition columns, got {}.",
                    g.data.len()
                ));
            }
            let rows = g.data.iter().map(Vec::len).max().unwrap_or(0);
            let (mut v, mut subj, mut cond) = (Vec::new(), Vec::new(), Vec::new());
            for i in 0..rows {
                for (k, d) in g.data.iter().enumerate() {
                    v.push(d.get(i).copied().unwrap_or(f64::NAN));
                    subj.push(Level(i, (i + 1).to_string()));
                    cond.push(Level(k, g.names[k].clone()));
                }
            }
            Ok((v, subj, cond))
        }
        StatInput::Indexed { values, groups } => {
            let [sc, cc] = groups.as_slice() else {
                return Err(
                    "Indexed repeated measures need two group columns: subject and condition."
                        .into(),
                );
            };
            let v = numeric(wb, *values)?;
            let (_, s) = factor(wb, *sc)?;
            let (_, c) = factor(wb, *cc)?;
            let (mut vs, mut subj, mut cond) = (Vec::new(), Vec::new(), Vec::new());
            for (i, (s, c)) in s.into_iter().zip(c).enumerate() {
                if let (Some(s), Some(c)) = (s, c) {
                    vs.push(v.get(i).copied().unwrap_or(f64::NAN));
                    subj.push(s);
                    cond.push(c);
                }
            }
            Ok((vs, subj, cond))
        }
    }
}

// ---------------------------------------------------------------------------------------------
// Report helpers

pub(crate) fn se(e: StatsError) -> String {
    format!("The test failed: {e}.")
}

pub(crate) fn p_text(p: f64) -> String {
    fmt(p)
}

/// "differs from", "is less than" or "is greater than".
fn rel(a: Alternative) -> &'static str {
    match a {
        Alternative::TwoSided => "differs from",
        Alternative::Less => "is less than",
        Alternative::Greater => "is greater than",
    }
}

/// The conclusion for the claim `claim` (the alternative hypothesis in words).
pub(crate) fn verdict(alpha: f64, p: f64, claim: &str) -> String {
    if p.is_nan() {
        format!("The test gives no p-value, so it cannot decide whether {claim}.")
    } else if p < alpha {
        format!(
            "Significant at α = {}: {claim} (p = {}).",
            fmt(alpha),
            p_text(p)
        )
    } else {
        format!(
            "Not significant at α = {}: the data give no evidence that {claim} (p = {}).",
            fmt(alpha),
            p_text(p)
        )
    }
}

/// The table of hypothesis test results, one row per `(name, test)`.
fn test_table(title: &str, rows: &[(String, &HypothesisTest)]) -> ReportTable {
    let two_df = rows.iter().any(|(_, t)| t.df.len() > 1);
    let effect = rows.iter().any(|(_, t)| t.effect_size.is_some());
    let interval = rows.iter().any(|(_, t)| t.conf_int.is_some());
    let mut t = ReportTable::new(title);
    t.text("Test", rows.iter().map(|(n, _)| n.clone()));
    t.num("Statistic", rows.iter().map(|(_, h)| h.statistic));
    let df = |k: usize| {
        rows.iter()
            .map(move |(_, h)| h.df.get(k).copied().unwrap_or(f64::NAN))
    };
    t.num(if two_df { "df1" } else { "df" }, df(0));
    if two_df {
        t.num("df2", df(1));
    }
    t.num("p-value", rows.iter().map(|(_, h)| h.p_value));
    if interval {
        t.num("Null value", rows.iter().map(|(_, h)| h.null_value));
        t.num("Estimate", rows.iter().map(|(_, h)| h.estimate));
        t.num(
            "Lower CL",
            rows.iter()
                .map(|(_, h)| h.conf_int.map_or(f64::NAN, |c| c.0)),
        );
        t.num(
            "Upper CL",
            rows.iter()
                .map(|(_, h)| h.conf_int.map_or(f64::NAN, |c| c.1)),
        );
    }
    if effect {
        t.num(
            "Effect size",
            rows.iter().map(|(_, h)| h.effect_size.unwrap_or(f64::NAN)),
        );
    }
    t
}

/// N, missing, mean and SD of the samples of a test.
fn samples_table(names: &[String], t: &HypothesisTest) -> Option<ReportTable> {
    if t.samples.is_empty() {
        return None;
    }
    let mut tab = ReportTable::new("Samples");
    tab.text(
        "Sample",
        (0..t.samples.len()).map(|k| names.get(k).cloned().unwrap_or_default()),
    );
    tab.num("N", t.samples.iter().map(|s| s.n as f64));
    tab.num("Missing", t.samples.iter().map(|s| s.missing as f64));
    tab.num("Mean", t.samples.iter().map(|s| s.mean));
    tab.num("SD", t.samples.iter().map(|s| s.sd));
    Some(tab)
}

/// The report of a single hypothesis test.
fn single(
    test: StatTest,
    names: &[String],
    h: &HypothesisTest,
    alpha: f64,
    claim: &str,
) -> StatReport {
    let mut tables = vec![test_table("Test", &[(h.method.to_owned(), h)])];
    if let Some(s) = samples_table(names, h) {
        tables.push(s);
    }
    if !h.counts.is_empty() {
        let mut c = ReportTable::new("Counts");
        c.text(
            "Sample",
            (0..h.counts.len()).map(|k| names.get(k).cloned().unwrap_or_default()),
        );
        c.num("Count", h.counts.iter().map(|s| s.count as f64));
        c.num("Size", h.counts.iter().map(|s| s.size));
        c.num("Estimate", h.counts.iter().map(|s| s.estimate));
        tables.push(c);
    }
    StatReport {
        test,
        tables,
        conclusion: verdict(alpha, h.p_value, claim),
    }
}

/// Successes (sum of the values, whole numbers ≥ 0) and the number of rows with a value.
fn counts(x: &[f64], name: &str) -> OpResult<(u64, usize)> {
    let v: Vec<f64> = x.iter().copied().filter(|v| v.is_finite()).collect();
    if v.iter().any(|&c| c < 0.0 || c.fract() != 0.0) {
        return Err(format!(
            "{name} must hold counts (whole numbers ≥ 0) of successes or events."
        ));
    }
    Ok((v.iter().sum::<f64>() as u64, v.len()))
}

/// Trials of a proportion test: rows × trials per row, a whole number.
fn trials(rows: usize, exposure: f64) -> OpResult<u64> {
    let n = rows as f64 * exposure;
    if n.fract() != 0.0 {
        return Err(format!(
            "Trials per row × rows must be a whole number, got {}.",
            fmt(n)
        ));
    }
    Ok(n as u64)
}

fn anova_rows(t: &mut ReportTable, terms: &[&novaplot_analysis::stats::AnovaTerm]) {
    t.text("Source", terms.iter().map(|x| x.source.clone()));
    t.num("df", terms.iter().map(|x| x.df));
    t.num("Sum of squares", terms.iter().map(|x| x.ss));
    t.num("Mean square", terms.iter().map(|x| x.ms));
    t.num("F", terms.iter().map(|x| x.f_value));
    t.num("p-value", terms.iter().map(|x| x.p_value));
}

fn group_table(groups: &[novaplot_analysis::stats::GroupSummary]) -> ReportTable {
    let mut t = ReportTable::new("Groups");
    t.text("Group", groups.iter().map(|g| g.level.clone()));
    t.num("N", groups.iter().map(|g| g.n as f64));
    t.num("Mean", groups.iter().map(|g| g.mean));
    t.num("SD", groups.iter().map(|g| g.sd));
    t
}

/// "row 14 (14.6)", … for the outliers at input positions `idx` of sample `k`.
fn outlier_text(g: &Groups, k: usize, idx: &[usize]) -> String {
    if idx.is_empty() {
        return "none".into();
    }
    idx.iter()
        .map(|&i| format!("row {} ({})", g.rows[k][i] + 1, fmt(g.data[k][i])))
        .collect::<Vec<_>>()
        .join(", ")
}

// ---------------------------------------------------------------------------------------------
// Running the tests

impl Session {
    /// Runs the test of `spec` and returns its report, without changing the project.
    pub fn compute_test(&self, spec: &TestSpec) -> OpResult<StatReport> {
        Ok(self.compute_model(spec)?.report)
    }

    /// The report of `spec` with the extra results the multivariate, ROC and survival
    /// analyses add to the project.
    fn compute_model(&self, spec: &TestSpec) -> OpResult<crate::stat_models::Model> {
        let wb = self.workbook(spec.book)?;
        let o = &spec.options;
        let test = spec.test;
        check_layout(test, &spec.input)?;
        if matches!(
            test.family(),
            StatFamily::ControlCharts | StatFamily::Capability
        ) {
            return crate::quality::compute(&counted_sheet(wb), test, &spec.input, o);
        }
        if test.family() == StatFamily::TimeSeries {
            return crate::timeseries_ops::compute(wb, test, &spec.input, None, o);
        }
        test_model(&counted_sheet(wb), test, &spec.input, o)
    }

    /// Runs the test of `spec` and adds its report as a new sheet (`TTest1`, `ANOVA1`, …)
    /// to the workbook of the source sheet, as one undo step, and makes it active. Returns
    /// the index of the new sheet. Fails (adding nothing) when the input does not suit the
    /// test.
    ///
    /// The multivariate, ROC and survival analyses ([`StatTest::makes_graphs`]) also add,
    /// in the same undo step, their data sheets (PCA scores, dendrogram, ROC and survival
    /// curves), a cluster column at the end of the source sheet (k-means, hierarchical
    /// clustering) and their graphs (scree plot and biplot, scatter by cluster, dendrogram,
    /// ROC curves, Kaplan–Meier curves).
    ///
    /// Every analysis runs through its operation (`stats.<test>`, `timeseries.<kind>`,
    /// `quality.<chart>`): the report and data sheets (and the cluster column) are recorded
    /// and follow later edits of the data, and only the rows that count take part (not
    /// masked, not left out by the row filter); the graphs are added afterwards.
    pub fn run_test(&mut self, spec: &TestSpec) -> OpResult<usize> {
        let model = self.compute_model(spec)?;
        if spec.test.family() == StatFamily::TimeSeries {
            return self.run_time_series(spec, model.extra.graphs);
        }
        if crate::operations::quality_op_id(spec.test).is_some() {
            return self.run_quality(spec, model.extra.graphs);
        }
        self.run_recorded_test(spec, model.extra)
    }
}

/// The input of a report sheet in words (its `input` information): `A, B` or `values A,
/// groups B`.
pub(crate) fn input_text(wb: &Workbook, input: &StatInput) -> String {
    let short = |c: usize| {
        wb.columns
            .get(c)
            .map_or(String::new(), |c| c.meta.short_name.clone())
    };
    let list = |cols: &[usize]| {
        cols.iter()
            .map(|&c| short(c))
            .collect::<Vec<_>>()
            .join(", ")
    };
    match input {
        StatInput::Columns(cols) => list(cols),
        StatInput::Indexed { values, groups } => {
            format!("values {}, groups {}", short(*values), list(groups))
        }
    }
}

/// Refuses indexed data for a test that takes raw columns only.
fn check_layout(test: StatTest, input: &StatInput) -> OpResult<()> {
    if matches!(input, StatInput::Indexed { .. }) && test.input().columns_only() {
        return Err(format!(
            "The {} takes columns (one per variable), not indexed data.",
            test.label()
        ));
    }
    Ok(())
}

/// `wb` with only the rows that count, as [`Workbook::counted_values`] reads them: the rows
/// the row filter leaves out are masked in a copy (masked cells are missing values for every
/// test). Borrowed when the sheet has no filter.
pub(crate) fn counted_sheet(wb: &Workbook) -> std::borrow::Cow<'_, Workbook> {
    let Some(keep) = wb.kept_rows() else {
        return std::borrow::Cow::Borrowed(wb);
    };
    let mut copy = wb.clone();
    for column in &mut copy.columns {
        let n = column.len().min(keep.len());
        let mut r = 0;
        // Mask runs of rows at once.
        while r < n {
            if keep[r] {
                r += 1;
                continue;
            }
            let start = r;
            while r < n && !keep[r] {
                r += 1;
            }
            column.set_masked_range(start..r, true);
        }
    }
    std::borrow::Cow::Owned(copy)
}

/// The report of test `test` (a hypothesis, ANOVA, nonparametric, correlation or
/// distribution test, or a multivariate, ROC or survival analysis) on `input` of `wb`, with
/// the extras of the analyses that add more than a report. Reads `wb` as it is: callers pass
/// [`counted_sheet`].
pub(crate) fn test_model(
    wb: &Workbook,
    test: StatTest,
    input: &StatInput,
    o: &StatOptions,
) -> OpResult<crate::stat_models::Model> {
    check_layout(test, input)?;
    let alpha = o.alpha;
    if matches!(
        test.family(),
        StatFamily::Multivariate | StatFamily::Survival
    ) {
        let StatInput::Columns(cols) = input else {
            unreachable!("indexed input refused above")
        };
        return crate::stat_models::compute(wb, test, cols, o);
    }
    use StatTest::*;
    let report = match test {
        AnovaTwoWay => two_way(wb, input, o)?,
        AnovaRepeated | Friedman => {
            let (v, subj, cond) = repeated(wb, input)?;
            if test == AnovaRepeated {
                repeated_anova(&v, &subj, &cond, alpha)?
            } else {
                friedman_report(&v, &subj, &cond, alpha)?
            }
        }
        Correlation | PartialCorrelation => {
            let StatInput::Columns(cols) = input else {
                unreachable!("indexed input refused above")
            };
            correlation(wb, test, cols, o)?
        }
        CrossTab => {
            let StatInput::Columns(cols) = input else {
                unreachable!("indexed input refused above")
            };
            cross_tab(wb, cols, o)?
        }
        _ if matches!(
            test.family(),
            StatFamily::Hypothesis
                | StatFamily::Anova
                | StatFamily::Nonparametric
                | StatFamily::Distribution
        ) =>
        {
            let g = groups(wb, input)?;
            sample_test(test, &g, o)?
        }
        other => return Err(format!("{} is not a statistical test.", other.label())),
    };
    Ok(crate::stat_models::Model::report_only(report))
}

/// Tests on independent samples (one per column or group).
fn sample_test(test: StatTest, g: &Groups, o: &StatOptions) -> OpResult<StatReport> {
    use StatTest::*;
    let alpha = o.alpha;
    let opts = o.test_options();
    let names = &g.names;
    let a = |k: usize| names.get(k).cloned().unwrap_or_default();
    let alt = rel(o.alternative);
    match test {
        TTestOne | ZTestOne | ChiSquareVariance | WilcoxonSignedRank | SignTest
            if g.data.len() == 1 =>
        {
            let x = &g.data[0];
            let (h, claim) = match test {
                TTestOne => {
                    let mu = o.null_value.unwrap_or(0.0);
                    (
                        t_test_one(x, mu, &opts),
                        format!("the mean of {} {alt} {}", a(0), fmt(mu)),
                    )
                }
                ZTestOne => {
                    let mu = o.null_value.unwrap_or(0.0);
                    let sigma = o
                        .sigma
                        .ok_or("The z-test needs the known standard deviation σ (option sigma).")?;
                    (
                        z_test_one(x, sigma, mu, &opts),
                        format!("the mean of {} {alt} {}", a(0), fmt(mu)),
                    )
                }
                ChiSquareVariance => {
                    let s2 = o.null_value.unwrap_or(1.0);
                    (
                        chisq_var_test(x, s2, &opts),
                        format!("the variance of {} {alt} {}", a(0), fmt(s2)),
                    )
                }
                WilcoxonSignedRank => {
                    let mu = o.null_value.unwrap_or(0.0);
                    (
                        wilcoxon_signed_rank(x, None, &o.rank_options(mu)),
                        format!("the median of {} {alt} {}", a(0), fmt(mu)),
                    )
                }
                _ => {
                    let mu = o.null_value.unwrap_or(0.0);
                    (
                        sign_test(x, None, &o.rank_options(mu)),
                        format!("the median of {} {alt} {}", a(0), fmt(mu)),
                    )
                }
            };
            Ok(single(test, names, &h.map_err(se)?, alpha, &claim))
        }
        TTestOne | ZTestOne | ChiSquareVariance | Binomial | ProportionOne | PoissonOne => {
            g.exactly(1, test)?;
            let (x, rows) = counts(&g.data[0], &a(0))?;
            let (h, claim) = match test {
                Binomial | ProportionOne => {
                    let n = trials(rows, o.exposure)?;
                    let p = o.null_value.unwrap_or(0.5);
                    let h = if test == Binomial {
                        binom_test(x, n, p, &opts)
                    } else {
                        prop_test_one(x, n, p, o.correct, &opts)
                    };
                    (h, format!("the proportion of {} {alt} {}", a(0), fmt(p)))
                }
                _ => {
                    let r = o.null_value.unwrap_or(1.0);
                    let t = rows as f64 * o.exposure;
                    (
                        poisson_test_one(x, t, r, &opts),
                        format!("the event rate of {} {alt} {}", a(0), fmt(r)),
                    )
                }
            };
            Ok(single(test, names, &h.map_err(se)?, alpha, &claim))
        }
        TTestTwo | ZTestTwo | FTest | MannWhitney | KsTwo | ProportionTwo | PoissonTwo => {
            g.exactly(2, test)?;
            let (x, y) = (&g.data[0], &g.data[1]);
            let mu = o.null_value.unwrap_or(0.0);
            let (h, claim) = match test {
                TTestTwo => (
                    t_test_two(x, y, mu, o.var_equal, &opts),
                    format!("the mean of {} {alt} that of {}", a(0), a(1)),
                ),
                ZTestTwo => {
                    let sx = o.sigma.ok_or(
                        "The z-test needs the known standard deviations σ (options sigma, sigma2).",
                    )?;
                    let sy = o.sigma2.unwrap_or(sx);
                    (
                        z_test_two(x, y, sx, sy, mu, &opts),
                        format!("the mean of {} {alt} that of {}", a(0), a(1)),
                    )
                }
                FTest => {
                    let ratio = o.null_value.unwrap_or(1.0);
                    (
                        var_test(x, y, ratio, &opts),
                        format!("the variance of {} {alt} that of {}", a(0), a(1)),
                    )
                }
                MannWhitney => (
                    mann_whitney(x, y, &o.rank_options(mu)),
                    format!("{} is shifted against {} ({alt})", a(0), a(1)),
                ),
                KsTwo => (
                    ks_test_two(x, y, &o.rank_options(0.0)),
                    format!("the distributions of {} and {} differ", a(0), a(1)),
                ),
                ProportionTwo => {
                    let (x1, r1) = counts(x, &a(0))?;
                    let (x2, r2) = counts(y, &a(1))?;
                    let n = [trials(r1, o.exposure)?, trials(r2, o.exposure)?];
                    (
                        prop_test_two([x1, x2], n, o.correct, &opts),
                        format!("the proportion of {} {alt} that of {}", a(0), a(1)),
                    )
                }
                _ => {
                    let (x1, r1) = counts(x, &a(0))?;
                    let (x2, r2) = counts(y, &a(1))?;
                    let r = o.null_value.unwrap_or(1.0);
                    let t = [r1 as f64 * o.exposure, r2 as f64 * o.exposure];
                    (
                        poisson_test_two([x1, x2], t, r, &opts),
                        format!("the event rate of {} {alt} that of {}", a(0), a(1)),
                    )
                }
            };
            Ok(single(test, names, &h.map_err(se)?, alpha, &claim))
        }
        TTestPaired | WilcoxonSignedRank | SignTest => {
            g.exactly(2, test)?;
            let (mut x, mut y) = (g.data[0].clone(), g.data[1].clone());
            if x.len() != y.len() {
                if !g.rows[0].iter().copied().eq(0..x.len()) {
                    return Err(format!(
                        "Paired data need the same number of values in both groups, got {} and {}.",
                        x.len(),
                        y.len()
                    ));
                }
                let n = x.len().max(y.len());
                x.resize(n, f64::NAN);
                y.resize(n, f64::NAN);
            }
            let mu = o.null_value.unwrap_or(0.0);
            let claim = format!(
                "the differences {} − {} are shifted from {} ({alt})",
                a(0),
                a(1),
                fmt(mu)
            );
            let h = match test {
                TTestPaired => t_test_paired(&x, &y, mu, &opts),
                WilcoxonSignedRank => wilcoxon_signed_rank(&x, Some(&y), &o.rank_options(mu)),
                _ => sign_test(&x, Some(&y), &o.rank_options(mu)),
            };
            Ok(single(test, names, &h.map_err(se)?, alpha, &claim))
        }
        Levene | Bartlett | KruskalWallis | MedianTest => {
            if g.data.len() < 2 {
                return Err(format!(
                    "The {} needs two or more groups, got {}.",
                    test.label(),
                    g.data.len()
                ));
            }
            let refs = g.refs();
            let (h, claim) = match test {
                Levene => (
                    levene_test(&refs, o.levene_center),
                    "the variances of the groups differ",
                ),
                Bartlett => (bartlett_test(&refs), "the variances of the groups differ"),
                KruskalWallis => (kruskal_wallis(&refs), "the groups differ in location"),
                _ => (median_test(&refs), "the medians of the groups differ"),
            };
            let h = h.map_err(se)?;
            let mut r = single(test, names, &h, alpha, claim);
            if test == KruskalWallis {
                let d = dunn_test(&refs, o.p_adjust).map_err(se)?;
                let mut t = ReportTable::new("Dunn's test");
                t.text(
                    "Comparison",
                    d.comparisons
                        .iter()
                        .map(|c| format!("{} − {}", a(c.group), a(c.versus))),
                );
                t.num("Mean rank difference", d.comparisons.iter().map(|c| c.diff));
                t.num("z", d.comparisons.iter().map(|c| c.z));
                t.num(
                    "p (unadjusted)",
                    d.comparisons.iter().map(|c| c.p_unadjusted),
                );
                t.num("p (adjusted)", d.comparisons.iter().map(|c| c.p_value));
                r.tables.push(t);
                let mut m = ReportTable::new("Mean ranks");
                m.text("Group", names.iter().cloned());
                m.num("Mean rank", d.mean_ranks.iter().copied());
                r.tables.push(m);
            }
            Ok(r)
        }
        AnovaOneWay => one_way(g, o),
        Normality => normality(g, alpha),
        Outliers => outliers(g, o),
        _ => unreachable!("{test:?} is handled by compute_test"),
    }
}

fn one_way(g: &Groups, o: &StatOptions) -> OpResult<StatReport> {
    let alpha = o.alpha;
    let (values, levels) = g.long();
    let a = anova_one_way(&values, &levels).map_err(se)?;
    let mut t = ReportTable::new("ANOVA");
    anova_rows(&mut t, &[&a.table.terms[0], &a.table.residuals]);
    let p = a.table.terms[0].p_value;
    let total_ss = a.table.terms[0].ss + a.table.residuals.ss;
    let eta = a.table.terms[0].ss / total_ss;
    let mut tables = vec![t, group_table(&a.groups)];
    let w = anova_welch(&values, &levels).map_err(se)?;
    tables.push(test_table("Welch's ANOVA", &[(w.method.to_owned(), &w)]));
    let mut fx = ReportTable::new("Effect size");
    fx.text("Measure", ["η²".to_owned()]);
    fx.num("Value", [eta]);
    tables.push(fx);
    if let Some(method) = o.post_hoc {
        let ph = post_hoc(
            &values,
            &levels,
            &PostHocOptions {
                method,
                conf_level: o.conf_level,
                error: None,
            },
        )
        .map_err(se)?;
        let mut t = ReportTable::new(format!("Post-hoc test ({method:?})"));
        let c = &ph.comparisons;
        t.text(
            "Comparison",
            c.iter().map(|c| format!("{} − {}", c.level, c.versus)),
        );
        t.num("Difference", c.iter().map(|c| c.diff));
        t.num("SE", c.iter().map(|c| c.se));
        t.num("t", c.iter().map(|c| c.statistic));
        t.num("df", c.iter().map(|c| c.df));
        t.num("p (adjusted)", c.iter().map(|c| c.p_value));
        t.num("Lower CL", c.iter().map(|c| c.conf_low));
        t.num("Upper CL", c.iter().map(|c| c.conf_high));
        tables.push(t);
    }
    let mut conclusion = verdict(alpha, p, "the group means differ");
    if p < alpha
        && let Some(t) = tables.iter().find(|t| t.title.starts_with("Post-hoc"))
    {
        let pairs: Vec<String> = t
            .texts("Comparison")
            .unwrap_or_default()
            .iter()
            .zip(t.numbers("p (adjusted)").unwrap_or_default())
            .filter(|(_, p)| **p < alpha)
            .map(|(c, _)| c.clone())
            .collect();
        if !pairs.is_empty() {
            conclusion.push_str(&format!(" Pairs that differ: {}.", pairs.join("; ")));
        }
    }
    Ok(StatReport {
        test: StatTest::AnovaOneWay,
        tables,
        conclusion,
    })
}

fn two_way(wb: &Workbook, input: &StatInput, o: &StatOptions) -> OpResult<StatReport> {
    let StatInput::Indexed { values, groups } = input else {
        return Err(
            "The two-way ANOVA needs indexed data: a value column and two factor columns.".into(),
        );
    };
    let [fa, fb] = groups.as_slice() else {
        return Err(format!(
            "The two-way ANOVA needs two factor columns, got {}.",
            groups.len()
        ));
    };
    let v = numeric(wb, *values)?;
    let (na, la) = factor(wb, *fa)?;
    let (nb, lb) = factor(wb, *fb)?;
    let (mut vs, mut xa, mut xb) = (Vec::new(), Vec::new(), Vec::new());
    for (i, (a, b)) in la.into_iter().zip(lb).enumerate() {
        if let (Some(a), Some(b)) = (a, b) {
            vs.push(v.get(i).copied().unwrap_or(f64::NAN));
            xa.push(a);
            xb.push(b);
        }
    }
    let table = anova_factorial(
        &vs,
        &[(na.as_str(), xa.as_slice()), (nb.as_str(), xb.as_slice())],
        &AnovaOptions {
            ss_type: o.ss_type,
            interactions: o.interactions,
        },
    )
    .map_err(se)?;
    let mut t = ReportTable::new(format!("ANOVA (Type {:?} sums of squares)", table.ss_type));
    let mut terms: Vec<_> = table.terms.iter().collect();
    terms.push(&table.residuals);
    anova_rows(&mut t, &terms);
    let parts: Vec<String> = table
        .terms
        .iter()
        .map(|x| {
            let what = if x.source.contains(':') {
                format!("the interaction {}", x.source.replace(':', " × "))
            } else {
                x.source.clone()
            };
            if x.p_value < o.alpha {
                format!(
                    "{what} has a significant effect (p = {})",
                    p_text(x.p_value)
                )
            } else {
                format!(
                    "{what} has no significant effect (p = {})",
                    p_text(x.p_value)
                )
            }
        })
        .collect();
    Ok(StatReport {
        test: StatTest::AnovaTwoWay,
        tables: vec![t],
        conclusion: format!("At α = {}: {}.", fmt(o.alpha), parts.join("; ")),
    })
}

fn repeated_anova(v: &[f64], subj: &[Level], cond: &[Level], alpha: f64) -> OpResult<StatReport> {
    let r = anova_repeated(v, subj, cond).map_err(se)?;
    let mut t = ReportTable::new("ANOVA");
    anova_rows(&mut t, &[&r.effect, &r.subjects, &r.residuals]);
    t.num("p (Greenhouse–Geisser)", [r.p_gg, f64::NAN, f64::NAN]);
    t.num("p (Huynh–Feldt)", [r.p_hf, f64::NAN, f64::NAN]);
    let mut s = ReportTable::new("Sphericity");
    s.text(
        "Measure",
        [
            "Mauchly's W",
            "χ²",
            "df",
            "p-value",
            "Greenhouse–Geisser ε",
            "Huynh–Feldt ε",
        ]
        .map(String::from),
    );
    let m = r.mauchly.as_ref();
    s.num(
        "Value",
        [
            m.map_or(f64::NAN, |m| m.w),
            m.map_or(f64::NAN, |m| m.statistic),
            m.map_or(f64::NAN, |m| m.df),
            m.map_or(f64::NAN, |m| m.p_value),
            r.gg_epsilon,
            r.hf_epsilon,
        ],
    );
    let mut g = group_table(&r.conditions);
    g.title = "Conditions".into();
    // With sphericity violated the Greenhouse–Geisser p-value is the one to read.
    let violated = m.is_some_and(|m| m.p_value < alpha);
    let p = if violated { r.p_gg } else { r.effect.p_value };
    let mut conclusion = verdict(alpha, p, "the condition means differ");
    if violated {
        conclusion.push_str(
            " Sphericity is violated, so the Greenhouse–Geisser corrected p-value is used.",
        );
    }
    if r.dropped_subjects > 0 {
        conclusion.push_str(&format!(
            " {} subject(s) with missing values were left out.",
            r.dropped_subjects
        ));
    }
    Ok(StatReport {
        test: StatTest::AnovaRepeated,
        tables: vec![t, s, g],
        conclusion,
    })
}

fn friedman_report(v: &[f64], subj: &[Level], cond: &[Level], alpha: f64) -> OpResult<StatReport> {
    let k = cond.iter().map(|c| c.0 + 1).max().unwrap_or(0);
    let mut names = vec![String::new(); k];
    let mut subjects: Vec<&Level> = Vec::new();
    let mut blocks: Vec<Vec<f64>> = Vec::new();
    for ((x, s), c) in v.iter().zip(subj).zip(cond) {
        let row = match subjects.iter().position(|t| *t == s) {
            Some(r) => r,
            None => {
                subjects.push(s);
                blocks.push(vec![f64::NAN; k]);
                blocks.len() - 1
            }
        };
        blocks[row][c.0] = *x;
        names[c.0].clone_from(&c.1);
    }
    let refs: Vec<&[f64]> = blocks.iter().map(Vec::as_slice).collect();
    let h = friedman(&refs).map_err(se)?;
    Ok(single(
        StatTest::Friedman,
        &names,
        &h,
        alpha,
        "the conditions differ",
    ))
}

fn correlation(
    wb: &Workbook,
    test: StatTest,
    cols: &[usize],
    o: &StatOptions,
) -> OpResult<StatReport> {
    let data = cols
        .iter()
        .map(|&c| numeric(wb, c))
        .collect::<OpResult<Vec<_>>>()?;
    let names: Vec<String> = cols.iter().map(|&c| name_of(wb, c)).collect();
    let need = if test == StatTest::PartialCorrelation {
        3
    } else {
        2
    };
    if data.len() < need {
        return Err(format!(
            "The {} needs at least {need} columns, got {}.",
            test.label(),
            data.len()
        ));
    }
    let method = o.cor_method;
    let copts = o.cor_options();
    // Equal lengths: rows a column does not reach are missing.
    let rows = data.iter().map(Vec::len).max().unwrap_or(0);
    let data: Vec<Vec<f64>> = data
        .into_iter()
        .map(|mut v| {
            v.resize(rows, f64::NAN);
            v
        })
        .collect();
    let symbol = match method {
        CorMethod::Pearson => "r",
        CorMethod::Spearman => "ρ",
        CorMethod::Kendall => "τ",
    };
    if test == StatTest::PartialCorrelation {
        let controls: Vec<&[f64]> = data[2..].iter().map(Vec::as_slice).collect();
        let h = partial_cor_test(&data[0], &data[1], &controls, method, &copts).map_err(se)?;
        let claim = format!(
            "{} and {} are correlated after removing {} ({symbol} = {})",
            names[0],
            names[1],
            names[2..].join(", "),
            fmt(h.estimate)
        );
        let mut r = single(test, &names, &h, o.alpha, &claim);
        r.tables.truncate(1);
        return Ok(r);
    }
    let mut pairs = Vec::new();
    for i in 0..data.len() {
        for j in i + 1..data.len() {
            let h = cor_test(&data[i], &data[j], method, &copts).map_err(se)?;
            pairs.push((format!("{} – {}", names[i], names[j]), h));
        }
    }
    let rows_ref: Vec<(String, &HypothesisTest)> =
        pairs.iter().map(|(n, h)| (n.clone(), h)).collect();
    let mut tables = vec![test_table("Pairs", &rows_ref)];
    if let Some(t) = tables.first_mut() {
        t.columns[0].name = "Pair".into();
    }
    let refs: Vec<&[f64]> = data.iter().map(Vec::as_slice).collect();
    let m = correlation_matrix(&refs, method, NanPolicy::Pairwise);
    if data.len() > 2 {
        let mut t = ReportTable::new(format!("Correlation matrix ({symbol})"));
        t.text("Variable", names.iter().cloned());
        for (j, n) in names.iter().enumerate() {
            t.num(n, m.r.iter().map(|row| row[j]));
        }
        tables.push(t);
        let mut t = ReportTable::new("p-values");
        t.text("Variable", names.iter().cloned());
        for (j, n) in names.iter().enumerate() {
            t.num(n, m.p_value.iter().map(|row| row[j]));
        }
        tables.push(t);
    }
    let conclusion = if let [(name, h)] = pairs.as_slice() {
        verdict(
            o.alpha,
            h.p_value,
            &format!(
                "{} are correlated ({symbol} = {})",
                name.replace(" – ", " and "),
                fmt(h.estimate)
            ),
        )
    } else {
        let sig: Vec<&str> = pairs
            .iter()
            .filter(|(_, h)| h.p_value < o.alpha)
            .map(|(n, _)| n.as_str())
            .collect();
        format!(
            "{} of {} pairs are significantly correlated at α = {}{}",
            sig.len(),
            pairs.len(),
            fmt(o.alpha),
            if sig.is_empty() {
                ".".to_owned()
            } else {
                format!(": {}.", sig.join("; "))
            }
        )
    };
    Ok(StatReport {
        test,
        tables,
        conclusion,
    })
}

fn normality(g: &Groups, alpha: f64) -> OpResult<StatReport> {
    let mut sample = Vec::new();
    let mut name = Vec::new();
    let mut stat = Vec::new();
    let mut p = Vec::new();
    let mut decision = Vec::new();
    let mut parts = Vec::new();
    for (k, x) in g.data.iter().enumerate() {
        let tests = [
            (
                "Shapiro–Wilk",
                shapiro_wilk(x, alpha).map(|t| (t.statistic, t.p_value)),
            ),
            (
                "Lilliefors (Kolmogorov–Smirnov)",
                lilliefors(x, alpha).map(|t| (t.statistic, t.p_value)),
            ),
            (
                "Anderson–Darling",
                anderson_normal(x, alpha).map(|t| (t.test.statistic, t.test.p_value)),
            ),
            (
                "D'Agostino–Pearson",
                dagostino_pearson(x, alpha).map(|t| (t.statistic, t.p_value)),
            ),
            (
                "Jarque–Bera",
                jarque_bera(x, alpha).map(|t| (t.statistic, t.p_value)),
            ),
        ];
        let mut first = None;
        for (n, r) in tests {
            sample.push(g.names[k].clone());
            name.push(n.to_owned());
            match r {
                Ok((s, pv)) => {
                    stat.push(s);
                    p.push(pv);
                    decision.push(if pv < alpha { "not normal" } else { "normal" }.to_owned());
                    first.get_or_insert((n, pv));
                }
                Err(e) => {
                    stat.push(f64::NAN);
                    p.push(f64::NAN);
                    decision.push(format!("not computed: {e}"));
                }
            }
        }
        match first {
            Some((n, pv)) if pv < alpha => parts.push(format!(
                "{} is not normally distributed ({n} p = {})",
                g.names[k],
                p_text(pv)
            )),
            Some((n, pv)) => parts.push(format!(
                "{} is consistent with a normal distribution ({n} p = {})",
                g.names[k],
                p_text(pv)
            )),
            None => {
                return Err(format!(
                    "No normality test works for {}: too few values.",
                    g.names[k]
                ));
            }
        }
    }
    let mut t = ReportTable::new("Normality tests");
    t.text("Sample", sample)
        .text("Test", name)
        .num("Statistic", stat)
        .num("p-value", p)
        .text("Decision", decision);
    Ok(StatReport {
        test: StatTest::Normality,
        tables: vec![t],
        conclusion: format!("At α = {}: {}.", fmt(alpha), parts.join("; ")),
    })
}

fn outliers(g: &Groups, o: &StatOptions) -> OpResult<StatReport> {
    let alpha = o.alpha;
    let mut t = ReportTable::new("Outlier tests");
    let (mut sample, mut test, mut stat, mut crit, mut p, mut found) =
        (vec![], vec![], vec![], vec![], vec![], vec![]);
    let mut parts = Vec::new();
    for (k, x) in g.data.iter().enumerate() {
        let n = x.iter().filter(|v| v.is_finite()).count();
        let mut row = |name: &str, s: f64, c: f64, pv: f64, idx: &[usize]| {
            sample.push(g.names[k].clone());
            test.push(name.to_owned());
            stat.push(s);
            crit.push(c);
            p.push(pv);
            found.push(outlier_text(g, k, idx));
        };
        let gr = grubbs(x, GrubbsSide::TwoSided, alpha).map_err(se)?;
        let gi = if gr.test.reject {
            vec![gr.index]
        } else {
            vec![]
        };
        row(
            "Grubbs",
            gr.test.statistic,
            gr.critical,
            gr.test.p_value,
            &gi,
        );
        if (3..=30).contains(&n) {
            let level = if alpha >= 0.1 {
                DixonLevel::P90
            } else if alpha <= 0.01 {
                DixonLevel::P99
            } else {
                DixonLevel::P95
            };
            let d = dixon_q(x, level).map_err(se)?;
            row(
                "Dixon's Q",
                d.q_low.max(d.q_high),
                d.critical,
                f64::NAN,
                d.outlier.as_slice(),
            );
        }
        if n >= 3 {
            let esd = generalized_esd(x, o.max_outliers.min(n - 2).max(1), alpha).map_err(se)?;
            let r = esd.steps.first().map_or(f64::NAN, |s| s.r);
            let l = esd.steps.first().map_or(f64::NAN, |s| s.critical);
            row("Generalized ESD", r, l, f64::NAN, &esd.outliers);
        }
        let tf = tukey_fences(x, 1.5, QuantileType::R7).map_err(se)?;
        row(
            "Tukey fences (1.5 IQR)",
            tf.iqr,
            f64::NAN,
            f64::NAN,
            &tf.outliers,
        );
        let mz = modified_z_score(x, 3.5).map_err(se)?;
        let top = mz.scores.iter().fold(0.0f64, |m, v| m.max(v.abs()));
        row("Modified z-score (> 3.5)", top, 3.5, f64::NAN, &mz.outliers);
        parts.push(if gr.test.reject {
            format!(
                "Grubbs' test flags row {} ({}) of {} as an outlier (p = {})",
                g.rows[k][gr.index] + 1,
                fmt(gr.value),
                g.names[k],
                p_text(gr.test.p_value)
            )
        } else {
            format!(
                "Grubbs' test finds no outlier in {} (p = {})",
                g.names[k],
                p_text(gr.test.p_value)
            )
        });
    }
    t.text("Sample", sample)
        .text("Test", test)
        .num("Statistic", stat)
        .num("Critical value", crit)
        .num("p-value", p)
        .text("Outliers", found);
    Ok(StatReport {
        test: StatTest::Outliers,
        tables: vec![t],
        conclusion: format!("At α = {}: {}.", fmt(alpha), parts.join("; ")),
    })
}

fn cross_tab(wb: &Workbook, cols: &[usize], o: &StatOptions) -> OpResult<StatReport> {
    let [ca, cb] = cols else {
        return Err(format!(
            "Cross tabulation needs two columns of categories (rows, columns), got {}.",
            cols.len()
        ));
    };
    let (na, la) = factor(wb, *ca)?;
    let (nb, lb) = factor(wb, *cb)?;
    let (a, b): (Vec<Level>, Vec<Level>) = la
        .into_iter()
        .zip(lb)
        .filter_map(|(a, b)| Some((a?, b?)))
        .unzip();
    let ct = crosstab(&a, &b).map_err(se)?;
    let observed: Vec<Vec<f64>> = ct
        .counts
        .iter()
        .map(|r| r.iter().map(|&c| c as f64).collect())
        .collect();
    let mut counts = ReportTable::new(format!("Counts ({na} × {nb})"));
    counts.text(
        &na,
        ct.rows
            .iter()
            .map(|r| r.1.clone())
            .chain(std::iter::once("Total".to_owned())),
    );
    for (j, c) in ct.cols.iter().enumerate() {
        counts.num(
            &c.1,
            ct.counts
                .iter()
                .map(|r| r[j] as f64)
                .chain(std::iter::once(ct.col_totals[j] as f64)),
        );
    }
    counts.num(
        "Total",
        ct.row_totals
            .iter()
            .map(|&t| t as f64)
            .chain(std::iter::once(ct.total as f64)),
    );
    let chi = chi2_contingency(&observed, o.correct, o.alpha).map_err(se)?;
    let v = cramers_v(&observed).map_err(se)?;
    let mut names = vec![if chi.corrected {
        "Pearson χ² (Yates corrected)".to_owned()
    } else {
        "Pearson χ²".to_owned()
    }];
    let mut stat = vec![chi.test.statistic];
    let mut df = vec![chi.df];
    let mut p = vec![chi.test.p_value];
    if let [r0, r1] = ct.counts.as_slice()
        && let ([a, b], [c, d]) = (r0.as_slice(), r1.as_slice())
    {
        let table = [[*a as u64, *b as u64], [*c as u64, *d as u64]];
        let f = fisher_exact(table, Alternative::TwoSided, o.alpha).map_err(se)?;
        names.push("Fisher's exact test (odds ratio)".into());
        stat.push(f.odds_ratio);
        df.push(f64::NAN);
        p.push(f.test.p_value);
    }
    let mut t = ReportTable::new("Test of independence");
    t.text("Test", names)
        .num("Statistic", stat)
        .num("df", df)
        .num("p-value", p);
    let mut e = ReportTable::new("Effect size");
    e.text("Measure", ["Cramér's V".to_owned()])
        .num("Value", [v]);
    let claim = format!("{na} and {nb} are associated (Cramér's V = {})", fmt(v));
    Ok(StatReport {
        test: StatTest::CrossTab,
        tables: vec![counts, t, e],
        conclusion: verdict(o.alpha, chi.test.p_value, &claim),
    })
}

#[cfg(test)]
mod tests;
