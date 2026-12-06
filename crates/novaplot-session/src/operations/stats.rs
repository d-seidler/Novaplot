//! Statistical tests and models as operations (`stats.<test>`, QOL-08a): the hypothesis tests,
//! ANOVA, nonparametric, correlation, normality, outlier and cross-tabulation tests, and the
//! multivariate, ROC and survival analyses of the Statistics menu, one operation per test.
//!
//! Each makes its report sheet (`TTest1`, `ANOVA1`, …) and, for the analyses that have one, a
//! data sheet for its graphs (`PCAScores1`, `ROCCurve1`, …); k-means and the hierarchical
//! clustering also make a cluster column. Only the rows that count take part (not masked, not
//! left out by the row filter). Graphs are not part of the operation: [`Session::run_test`]
//! adds them after the operation ran, reading the sheets by name, so they follow the results
//! when the record runs again.
//!
//! The options of the tests of one family share one options type; the option names are those
//! of [`StatOptions::set`], which reads and checks them. Indexed data (a value column and its
//! group columns) is given as the input columns, values first, with the option `indexed`.

use novaplot_analysis::multivariate::PcaMatrix;
use novaplot_analysis::stats::{Alternative, CorMethod, LeveneCenter, PAdjust, SsType};
use novaplot_core::props::{PropKind, TypeSchema};
use serde::{Deserialize, Serialize};
use serde_json::{Value as Json, json};

use super::{Inputs, Operation, Output, read_options, schema_of};
use crate::stat_models::Extra;
use crate::stat_tests::{
    DISTANCES, LINKAGES, POST_HOC_METHODS, StatFamily, StatInput, StatOptions, StatTest, TestSpec,
    counted_sheet, input_text, test_model,
};
use crate::{OpResult, Project, Session, empty_workbook, sheet_address};

/// Alternative hypothesis of a test.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum AlternativeKind {
    /// The parameter differs from the null value.
    TwoSided,
    /// The parameter is less than the null value.
    Less,
    /// The parameter is greater than the null value.
    Greater,
}

novaplot_core::choice_enum!(AlternativeKind {
    TwoSided => ("two_sided", "Two-sided (≠)"),
    Less => ("less", "Less (<)"),
    Greater => ("greater", "Greater (>)"),
});

/// Post-hoc test after the one-way ANOVA.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum PostHocKind {
    /// Tukey's HSD.
    Tukey,
    /// Bonferroni-adjusted t-tests.
    Bonferroni,
    /// Holm-adjusted t-tests.
    Holm,
    /// Scheffé's test.
    Scheffe,
    /// Šidák-adjusted t-tests.
    Sidak,
    /// Fisher's least significant difference.
    FisherLsd,
    /// Games–Howell (unequal variances).
    GamesHowell,
    /// No post-hoc test.
    None,
}

novaplot_core::choice_enum!(PostHocKind {
    Tukey => ("tukey", "Tukey HSD"),
    Bonferroni => ("bonferroni", "Bonferroni"),
    Holm => ("holm", "Holm"),
    Scheffe => ("scheffe", "Scheffé"),
    Sidak => ("sidak", "Šidák"),
    FisherLsd => ("fisher_lsd", "Fisher LSD"),
    GamesHowell => ("games_howell", "Games–Howell"),
    None => ("none", "None"),
});

/// p-value adjustment of Dunn's test.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum PAdjustKind {
    /// Holm.
    Holm,
    /// Bonferroni.
    Bonferroni,
    /// Benjamini–Hochberg (false discovery rate).
    Bh,
    /// No adjustment.
    None,
}

novaplot_core::choice_enum!(PAdjustKind {
    Holm => ("holm", "Holm"),
    Bonferroni => ("bonferroni", "Bonferroni"),
    Bh => ("bh", "Benjamini–Hochberg"),
    None => ("none", "None"),
});

/// Centre of Levene's test.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum LeveneCenterKind {
    /// Median (Brown–Forsythe).
    Median,
    /// Mean (Levene's original test).
    Mean,
}

novaplot_core::choice_enum!(LeveneCenterKind {
    Median => ("median", "Median (Brown–Forsythe)"),
    Mean => ("mean", "Mean"),
});

/// Correlation coefficient.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum CorrelationKind {
    /// Pearson's r.
    Pearson,
    /// Spearman's ρ (ranks).
    Spearman,
    /// Kendall's τ.
    Kendall,
}

novaplot_core::choice_enum!(CorrelationKind {
    Pearson => ("pearson", "Pearson"),
    Spearman => ("spearman", "Spearman"),
    Kendall => ("kendall", "Kendall"),
});

/// Type of the sums of squares of the two-way ANOVA.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum SsKind {
    /// Sequential (type I).
    #[serde(rename = "1")]
    I,
    /// Each term after the others except its interactions (type II).
    #[serde(rename = "2")]
    II,
    /// Each term after all others (type III).
    #[serde(rename = "3")]
    III,
}

novaplot_core::choice_enum!(SsKind {
    I => ("1", "Type I (sequential)"),
    II => ("2", "Type II"),
    III => ("3", "Type III"),
});

/// Matrix the PCA decomposes.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum PcaMatrixKind {
    /// Correlation matrix (standardized variables).
    Correlation,
    /// Covariance matrix.
    Covariance,
}

novaplot_core::choice_enum!(PcaMatrixKind {
    Correlation => ("correlation", "Correlation"),
    Covariance => ("covariance", "Covariance"),
});

/// Cluster distance of the hierarchical clustering.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum LinkageKind {
    /// Ward's minimum variance.
    Ward,
    /// Average distance (UPGMA).
    Average,
    /// Largest distance.
    Complete,
    /// Smallest distance.
    Single,
}

novaplot_core::choice_enum!(LinkageKind {
    Ward => ("ward", "Ward"),
    Average => ("average", "Average"),
    Complete => ("complete", "Complete"),
    Single => ("single", "Single"),
});

/// Distance between observations of the hierarchical clustering.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum DistanceKind {
    /// Euclidean distance.
    Euclidean,
    /// Sum of absolute differences.
    Manhattan,
    /// 1 − correlation.
    Correlation,
}

novaplot_core::choice_enum!(DistanceKind {
    Euclidean => ("euclidean", "Euclidean"),
    Manhattan => ("manhattan", "Manhattan"),
    Correlation => ("correlation", "Correlation (1 − r)"),
});

/// Options of the hypothesis tests (t, z, variance, proportion and rate tests).
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct HypothesisOptions {
    /// The input is indexed: the first column holds the values, the second the groups.
    pub indexed: bool,
    /// Alternative hypothesis.
    pub alternative: AlternativeKind,
    /// Confidence level of the intervals.
    pub conf_level: f64,
    /// Significance level of the conclusion.
    pub alpha: f64,
    /// Value under the null hypothesis; `None`: 0, 1 for ratios, 0.5 for proportions.
    pub null_value: Option<f64>,
    /// Known standard deviation of the (first) sample (z-tests).
    pub sigma: Option<f64>,
    /// Known standard deviation of the second sample (z-test); `None`: `sigma`.
    pub sigma2: Option<f64>,
    /// Student's t-test with pooled variance instead of Welch's.
    pub var_equal: bool,
    /// Centre of Levene's test.
    pub levene_center: LeveneCenterKind,
    /// Trials (proportion tests) or exposure time (Poisson tests) per row.
    pub exposure: f64,
    /// Continuity correction.
    pub correct: bool,
}

novaplot_core::inspectable!(HypothesisOptions, "Hypothesis test", "Options of the parametric tests on means, variances, proportions and rates.", {
    essentials ["alternative", "null_value", "conf_level", "alpha", "indexed"]
    props {
        indexed: "Indexed data", "The input is indexed data: the first input column holds the values, the second the groups. Off: each input column is one sample.", section = Data;
        alternative: "Alternative", "Alternative hypothesis: the parameter differs from, is less than or is greater than the null value.", section = Data;
        conf_level: "Confidence level", "Level of the confidence intervals, between 0 and 1.", section = Data;
        alpha: "α", "Significance level of the conclusion, between 0 and 1.", section = Data;
        null_value: "Null value", "Value under the null hypothesis: the mean, the difference of means, the variance ratio, the variance, the proportion or the rate (ratio). Auto: 0, 1 for ratios, 0.5 for proportions.", section = Data;
        sigma: "σ (known)", "Known standard deviation of the (first) sample, for the z-tests.", section = Advanced;
        sigma2: "σ₂ (known)", "Known standard deviation of the second sample of the two-sample z-test; auto: σ.", section = Advanced;
        var_equal: "Equal variances", "Student's t-test with the pooled variance instead of Welch's test.", section = Advanced;
        levene_center: "Centre", "Centre of Levene's test: the median (Brown–Forsythe) or the mean.", section = Advanced;
        exposure: "Trials / exposure per row", "Trials per row (proportion tests) or exposure time per row (Poisson tests); the values are the successes or events of each row.", section = Advanced;
        correct: "Continuity correction", "Continuity correction of the χ² proportion tests: moves each count by ½ towards the expected value, which makes the test more conservative for small samples.", section = Advanced;
    }
    children {}
    lists {}
});

/// Options of the ANOVA.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct AnovaTestOptions {
    /// The input is indexed: values, then the group (factor, subject and condition) columns.
    pub indexed: bool,
    /// Significance level of the conclusion.
    pub alpha: f64,
    /// Confidence level of the post-hoc intervals.
    pub conf_level: f64,
    /// Post-hoc test after the one-way ANOVA.
    pub post_hoc: PostHocKind,
    /// Two-way ANOVA with the interaction term.
    pub interactions: bool,
    /// Type of the sums of squares of the two-way ANOVA.
    pub ss_type: SsKind,
}

novaplot_core::inspectable!(AnovaTestOptions, "ANOVA", "Options of the one-way, two-way and repeated-measures analysis of variance.", {
    essentials ["indexed", "alpha", "post_hoc", "interactions"]
    props {
        indexed: "Indexed data", "The input is indexed data: the first input column holds the values, the others the groups (two factors for the two-way ANOVA, subject and condition for repeated measures). Off: each input column is one group or condition.", section = Data;
        alpha: "α", "Significance level of the conclusion, between 0 and 1.", section = Data;
        conf_level: "Confidence level", "Level of the post-hoc confidence intervals, between 0 and 1.", section = Advanced;
        post_hoc: "Post-hoc test", "Pairwise comparison of the group means after the one-way ANOVA, with p-values adjusted for the number of pairs. Tukey HSD suits equal variances; Games–Howell does not assume them; Bonferroni, Holm, Šidák and Scheffé are more conservative, Fisher LSD does not adjust; None leaves the comparison out.", section = Data;
        interactions: "Interaction", "The two-way ANOVA includes the interaction of the two factors.", section = Data;
        ss_type: "Sums of squares", "Type of the sums of squares of the two-way ANOVA (differs for unbalanced data).", section = Advanced;
    }
    children {}
    lists {}
});

/// Options of the nonparametric tests.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct NonparametricOptions {
    /// The input is indexed: values, then the group column(s).
    pub indexed: bool,
    /// Alternative hypothesis.
    pub alternative: AlternativeKind,
    /// Confidence level of the intervals.
    pub conf_level: f64,
    /// Significance level of the conclusion.
    pub alpha: f64,
    /// Location under the null hypothesis; `None`: 0.
    pub null_value: Option<f64>,
    /// Continuity correction of the normal approximations.
    pub correct: bool,
    /// p-value adjustment of Dunn's test after the Kruskal–Wallis test.
    pub p_adjust: PAdjustKind,
}

novaplot_core::inspectable!(NonparametricOptions, "Nonparametric test", "Options of the rank and other distribution-free tests.", {
    essentials ["alternative", "null_value", "conf_level", "alpha", "indexed"]
    props {
        indexed: "Indexed data", "The input is indexed data: the first input column holds the values, the others the groups (subject and condition for the Friedman test). Off: each input column is one sample.", section = Data;
        alternative: "Alternative", "Alternative hypothesis: the location differs from, is less than or is greater than the null value.", section = Data;
        conf_level: "Confidence level", "Level of the confidence intervals, between 0 and 1.", section = Data;
        alpha: "α", "Significance level of the conclusion, between 0 and 1.", section = Data;
        null_value: "Null value", "Location (median or shift) under the null hypothesis; auto: 0.", section = Data;
        correct: "Continuity correction", "Continuity correction of the normal approximations: shifts the statistic by ½ towards zero, so the p-value is closer to the exact one for small samples.", section = Advanced;
        p_adjust: "p adjustment", "Adjustment of the p-values of Dunn's pairwise test after the Kruskal–Wallis test.", section = Advanced;
    }
    children {}
    lists {}
});

/// Options of the correlation tests.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct CorrelationOptions {
    /// Correlation coefficient.
    pub method: CorrelationKind,
    /// Alternative hypothesis.
    pub alternative: AlternativeKind,
    /// Confidence level of the intervals.
    pub conf_level: f64,
    /// Significance level of the conclusion.
    pub alpha: f64,
}

novaplot_core::inspectable!(CorrelationOptions, "Correlation", "Options of the correlation and partial correlation tests.", {
    essentials ["method", "alternative", "conf_level", "alpha"]
    props {
        method: "Coefficient", "Correlation coefficient: Pearson's r, Spearman's ρ or Kendall's τ.", section = Data;
        alternative: "Alternative", "Alternative hypothesis: the correlation differs from, is less than or is greater than 0.", section = Data;
        conf_level: "Confidence level", "Level of the confidence intervals, between 0 and 1.", section = Data;
        alpha: "α", "Significance level of the conclusion, between 0 and 1.", section = Data;
    }
    children {}
    lists {}
});

/// Options of the normality and outlier tests and the cross tabulation.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct DistributionOptions {
    /// The input is indexed: values, then the group column.
    pub indexed: bool,
    /// Significance level of the conclusion.
    pub alpha: f64,
    /// Largest number of outliers the generalized ESD test looks for.
    pub max_outliers: i64,
    /// Continuity correction of the χ² test of a 2×2 table.
    pub correct: bool,
}

novaplot_core::inspectable!(DistributionOptions, "Distribution test", "Options of the normality and outlier tests and the cross tabulation.", {
    essentials ["indexed", "alpha", "max_outliers", "correct"]
    props {
        indexed: "Indexed data", "The input is indexed data: the first input column holds the values, the second the groups. Off: each input column is one sample.", section = Data;
        alpha: "α", "Significance level of the conclusion, between 0 and 1.", section = Data;
        max_outliers: "Largest number of outliers", "Largest number of outliers the generalized ESD test looks for.", kind = PropKind::Int { min: 1, max: 1000 }, section = Data;
        correct: "Continuity correction", "Yates' continuity correction of the χ² test of a 2×2 table.", section = Data;
    }
    children {}
    lists {}
});

/// Options of the multivariate analyses.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct MultivariateOptions {
    /// Matrix the PCA decomposes.
    pub matrix: PcaMatrixKind,
    /// Number of clusters.
    pub k: i64,
    /// Seed of the random k-means++ starts.
    pub seed: i64,
    /// Number of k-means starts (the best is kept).
    pub restarts: i64,
    /// Cluster distance of the hierarchical clustering.
    pub linkage: LinkageKind,
    /// Distance between observations of the hierarchical clustering.
    pub distance: DistanceKind,
}

novaplot_core::inspectable!(MultivariateOptions, "Multivariate analysis", "Options of the principal component, cluster and discriminant analyses.", {
    essentials ["matrix", "k", "linkage", "distance"]
    props {
        matrix: "Matrix", "Matrix the PCA decomposes: correlation (standardized variables) or covariance.", section = Data;
        k: "Clusters", "Number of clusters of the k-means and of the cut of the hierarchical clustering.", kind = PropKind::Int { min: 1, max: 10_000 }, section = Data;
        seed: "Seed", "Seed of the random k-means++ starts; the same seed gives the same clusters.", kind = PropKind::Int { min: 0, max: i64::MAX }, section = Advanced;
        restarts: "Starts", "Number of k-means starts; the best one is kept.", kind = PropKind::Int { min: 1, max: 10_000 }, section = Advanced;
        linkage: "Linkage", "Distance between two clusters of the hierarchical clustering: Ward (smallest increase of variance, compact clusters), average (mean of all pairs), complete (farthest pair) or single (nearest pair).", section = Data;
        distance: "Distance", "Distance between observations of the hierarchical clustering.", section = Data;
    }
    children {}
    lists {}
});

/// Options of the ROC and survival analyses.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct SurvivalOptions {
    /// Label of the positive class of a ROC curve; empty: automatic.
    pub positive: String,
    /// Confidence level of the intervals.
    pub conf_level: f64,
    /// Significance level of the conclusion.
    pub alpha: f64,
    /// Draw the confidence band of the Kaplan–Meier curves.
    pub ci_band: bool,
}

novaplot_core::inspectable!(SurvivalOptions, "ROC and survival", "Options of the ROC curves and the Kaplan–Meier survival analysis.", {
    essentials ["positive", "conf_level", "alpha", "ci_band"]
    props {
        positive: "Positive class", "Label of the positive class of a ROC curve. Empty: the larger of two numeric labels, else the second label in order of appearance.", section = Data;
        conf_level: "Confidence level", "Level of the confidence intervals, between 0 and 1.", section = Data;
        alpha: "α", "Significance level of the conclusion, between 0 and 1.", section = Data;
        ci_band: "Confidence band", "Draw the pointwise confidence band of the Kaplan–Meier curves.", section = Data;
    }
    children {}
    lists {}
});

/// All option values of `o` under the names of [`StatOptions::set`], enums by name.
fn all_options(o: &StatOptions, indexed: bool) -> serde_json::Map<String, Json> {
    let post_hoc = o.post_hoc.map_or("none", |m| {
        POST_HOC_METHODS
            .iter()
            .find(|(_, x)| *x == m)
            .map_or("tukey", |(n, _)| *n)
    });
    let linkage = LINKAGES
        .iter()
        .find(|(_, l)| *l == o.linkage)
        .map_or("ward", |(n, _)| *n);
    let distance = DISTANCES
        .iter()
        .find(|(_, d)| *d == o.distance)
        .map_or("euclidean", |(n, _)| *n);
    let Json::Object(map) = json!({
        "indexed": indexed,
        "alternative": match o.alternative {
            Alternative::TwoSided => "two_sided",
            Alternative::Less => "less",
            Alternative::Greater => "greater",
        },
        "conf_level": o.conf_level,
        "alpha": o.alpha,
        "null_value": o.null_value,
        "sigma": o.sigma,
        "sigma2": o.sigma2,
        "var_equal": o.var_equal,
        "levene_center": match o.levene_center {
            LeveneCenter::Median => "median",
            LeveneCenter::Mean => "mean",
        },
        "exposure": o.exposure,
        "correct": o.correct,
        "post_hoc": post_hoc,
        "interactions": o.interactions,
        "ss_type": match o.ss_type {
            SsType::I => "1",
            SsType::II => "2",
            SsType::III => "3",
        },
        "p_adjust": match o.p_adjust {
            PAdjust::Holm => "holm",
            PAdjust::Bonferroni => "bonferroni",
            PAdjust::BenjaminiHochberg => "bh",
            PAdjust::None => "none",
        },
        "method": match o.cor_method {
            CorMethod::Pearson => "pearson",
            CorMethod::Spearman => "spearman",
            CorMethod::Kendall => "kendall",
        },
        "max_outliers": o.max_outliers,
        "matrix": match o.pca_matrix {
            PcaMatrix::Correlation => "correlation",
            PcaMatrix::Covariance => "covariance",
        },
        "k": o.clusters,
        "seed": i64::try_from(o.seed).unwrap_or(i64::MAX),
        "restarts": o.restarts,
        "linkage": linkage,
        "distance": distance,
        "positive": o.positive,
        "ci_band": o.ci_band,
    }) else {
        unreachable!("an object")
    };
    map
}

/// The options type `T` with the default options of the dialog.
fn defaults<T: for<'de> Deserialize<'de>>() -> T {
    serde_json::from_value(Json::Object(all_options(&StatOptions::default(), false)))
        .expect("the defaults suit every options type")
}

macro_rules! dialog_defaults {
    ($($ty:ty),+) => {
        $(impl Default for $ty {
            fn default() -> Self {
                defaults()
            }
        })+
    };
}

dialog_defaults!(
    HypothesisOptions,
    AnovaTestOptions,
    NonparametricOptions,
    CorrelationOptions,
    DistributionOptions,
    MultivariateOptions,
    SurvivalOptions
);

/// Operation id of statistical test `test` (`stats.t_test_two`), `None` for the analyses that
/// are no `stats.<test>` operation (time series, control charts, capability).
pub fn stat_test_op_id(test: StatTest) -> Option<&'static str> {
    use StatTest::*;
    Some(match test {
        TTestOne => "stats.t_test_one",
        TTestTwo => "stats.t_test_two",
        TTestPaired => "stats.t_test_paired",
        ZTestOne => "stats.z_test_one",
        ZTestTwo => "stats.z_test_two",
        FTest => "stats.f_test",
        ChiSquareVariance => "stats.chi2_variance",
        Levene => "stats.levene",
        Bartlett => "stats.bartlett",
        Binomial => "stats.binomial",
        ProportionOne => "stats.proportion_one",
        ProportionTwo => "stats.proportion_two",
        PoissonOne => "stats.poisson_one",
        PoissonTwo => "stats.poisson_two",
        AnovaOneWay => "stats.anova_one_way",
        AnovaTwoWay => "stats.anova_two_way",
        AnovaRepeated => "stats.anova_repeated",
        WilcoxonSignedRank => "stats.wilcoxon_signed_rank",
        MannWhitney => "stats.mann_whitney",
        KruskalWallis => "stats.kruskal_wallis",
        Friedman => "stats.friedman",
        KsTwo => "stats.ks_two_sample",
        SignTest => "stats.sign_test",
        MedianTest => "stats.median_test",
        Correlation => "stats.correlation",
        PartialCorrelation => "stats.partial_correlation",
        Normality => "stats.normality",
        Outliers => "stats.outliers",
        CrossTab => "stats.cross_tab",
        Pca => "stats.pca",
        KMeans => "stats.kmeans",
        HierarchicalCluster => "stats.hierarchical_cluster",
        Lda => "stats.lda",
        Roc => "stats.roc",
        RocCompare => "stats.roc_compare",
        KaplanMeier => "stats.kaplan_meier",
        _ => return None,
    })
}

/// The test options of `options` (an options type of this file as JSON), read and checked by
/// [`StatOptions::set`], and whether the input is indexed.
fn stat_options(options: &Json) -> OpResult<(StatOptions, bool)> {
    let mut o = StatOptions::default();
    let mut indexed = false;
    let Json::Object(map) = options else {
        return Err(format!("Options must be an object, got {options}."));
    };
    for (key, value) in map {
        match (key.as_str(), value) {
            ("indexed", v) => indexed = v.as_bool().unwrap_or(false),
            // `None`: the default of the test.
            (_, Json::Null) => {}
            (_, Json::String(s)) => o.set(key, s)?,
            (_, v) => o.set(key, &v.to_string())?,
        }
    }
    Ok((o, indexed))
}

/// `options` read into `T` and then into test options.
fn read<T: Default + Serialize + for<'de> Deserialize<'de>>(
    options: &Json,
) -> OpResult<(StatOptions, bool)> {
    let options = read_options::<T>(options)?;
    stat_options(&serde_json::to_value(options).map_err(|e| e.to_string())?)
}

/// The options of `all` that the options type of `family` has.
fn family_options(family: StatFamily, all: &serde_json::Map<String, Json>) -> Json {
    let keys: Vec<String> = match family_defaults(family) {
        Json::Object(m) => m.keys().cloned().collect(),
        _ => Vec::new(),
    };
    Json::Object(
        all.iter()
            .filter(|(k, _)| keys.contains(k))
            .map(|(k, v)| (k.clone(), v.clone()))
            .collect(),
    )
}

/// The default options of the tests of `family` (those of the dialog), as JSON.
fn family_defaults(family: StatFamily) -> Json {
    let v = match family {
        StatFamily::Hypothesis => serde_json::to_value(HypothesisOptions::default()),
        StatFamily::Anova => serde_json::to_value(AnovaTestOptions::default()),
        StatFamily::Nonparametric => serde_json::to_value(NonparametricOptions::default()),
        StatFamily::Correlation => serde_json::to_value(CorrelationOptions::default()),
        StatFamily::Distribution => serde_json::to_value(DistributionOptions::default()),
        StatFamily::Multivariate => serde_json::to_value(MultivariateOptions::default()),
        _ => serde_json::to_value(SurvivalOptions::default()),
    };
    v.expect("options serialize")
}

/// One statistical test or model (`stats.<test>`): report sheet, data sheet and cluster column
/// of the test on the input columns.
pub struct StatTestOp(pub StatTest);

impl Operation for StatTestOp {
    fn id(&self) -> &'static str {
        stat_test_op_id(self.0).expect("a stats operation")
    }
    fn label(&self) -> &'static str {
        self.0.label()
    }
    fn description(&self) -> &'static str {
        match self.0.family() {
            StatFamily::Hypothesis => {
                "Parametric test on means, variances, proportions or rates of the input columns (or values and groups with 'indexed'): a report sheet with the test, the samples and a conclusion."
            }
            StatFamily::Anova => {
                "Analysis of variance of the input columns (or values and factors with 'indexed'): a report sheet with the ANOVA table, groups, post-hoc tests and a conclusion."
            }
            StatFamily::Nonparametric => {
                "Rank or other distribution-free test of the input columns (or values and groups with 'indexed'): a report sheet with the test and a conclusion."
            }
            StatFamily::Correlation => {
                "Correlation of the input columns with tests and intervals: a report sheet with the pairs, the matrix and a conclusion."
            }
            StatFamily::Distribution => {
                "Normality or outlier tests of each input column, or the cross tabulation of two label columns: a report sheet with the tests and a conclusion."
            }
            StatFamily::Multivariate => {
                "Multivariate analysis of the input columns (variables; LDA: then the class column): a report sheet, a data sheet for its graphs and, for clusterings, a cluster column."
            }
            _ => {
                "ROC curves (scores, then the class column) or Kaplan–Meier survival (time, event, optional group): a report sheet and a data sheet with the curves."
            }
        }
    }
    fn default_options(&self) -> Json {
        family_defaults(self.0.family())
    }
    fn options_schema(&self) -> TypeSchema {
        match self.0.family() {
            StatFamily::Hypothesis => schema_of::<HypothesisOptions>(),
            StatFamily::Anova => schema_of::<AnovaTestOptions>(),
            StatFamily::Nonparametric => schema_of::<NonparametricOptions>(),
            StatFamily::Correlation => schema_of::<CorrelationOptions>(),
            StatFamily::Distribution => schema_of::<DistributionOptions>(),
            StatFamily::Multivariate => schema_of::<MultivariateOptions>(),
            _ => schema_of::<SurvivalOptions>(),
        }
    }
    fn option_relevant(&self, _options: &Json, key: &str) -> bool {
        if key == "indexed" {
            return !self.0.input().columns_only();
        }
        self.0.options().contains(&key)
    }
    fn compute(&self, project: &Project, inputs: &Inputs, options: &Json) -> OpResult<Output> {
        let (o, indexed) = read_family(self.0.family(), options)?;
        compute(project, inputs, self.0, self.id(), &o, indexed)
    }
}

/// `options` read by the options type of `family` into test options, and whether the input
/// is indexed.
fn read_family(family: StatFamily, options: &Json) -> OpResult<(StatOptions, bool)> {
    match family {
        StatFamily::Hypothesis => read::<HypothesisOptions>(options),
        StatFamily::Anova => read::<AnovaTestOptions>(options),
        StatFamily::Nonparametric => read::<NonparametricOptions>(options),
        StatFamily::Correlation => read::<CorrelationOptions>(options),
        StatFamily::Distribution => read::<DistributionOptions>(options),
        StatFamily::Multivariate => read::<MultivariateOptions>(options),
        _ => read::<SurvivalOptions>(options),
    }
}

/// Operation id of analysis `test` of the Statistics menu: its test operation
/// (`stats.<test>`), time series operation (`timeseries.<kind>`) or quality operation
/// (`quality.<chart>`).
pub fn analysis_op_id(test: StatTest) -> Option<&'static str> {
    stat_test_op_id(test)
        .or(match test {
            StatTest::Autocorrelation => Some("timeseries.autocorrelation"),
            StatTest::Arima => Some("timeseries.arima"),
            StatTest::ExpSmoothing => Some("timeseries.smoothing"),
            StatTest::Decomposition => Some("timeseries.decomposition"),
            StatTest::UnitRoot => Some("timeseries.unit_root"),
            _ => None,
        })
        .or_else(|| super::quality_op_id(test))
}

/// The analysis that operation `op` runs (the inverse of [`analysis_op_id`]); `None` for
/// operations that are no statistical test, time series or quality analysis.
pub fn analysis_of_op(op: &str) -> Option<StatTest> {
    StatTest::ALL
        .into_iter()
        .find(|&t| analysis_op_id(t) == Some(op))
}

impl Session {
    /// The test that operation `op` (see [`analysis_of_op`]) runs on `inputs` with `options`
    /// (as the operation reads them; `indexed`: the first input column holds the values, the
    /// others the groups), for [`Session::run_test`], which also adds its graphs. Fails for
    /// another operation, unknown columns or options the operation refuses.
    pub fn test_spec_of(&self, op: &str, inputs: &Inputs, options: &Json) -> OpResult<TestSpec> {
        let test = analysis_of_op(op).ok_or_else(|| {
            format!("'{op}' is not a statistical test, time series or quality analysis.")
        })?;
        let (o, indexed) = match test.family() {
            StatFamily::TimeSeries => (super::timeseries::stat_options(options)?, false),
            StatFamily::ControlCharts | StatFamily::Capability => {
                super::quality::read_stat_options(test, options)?
            }
            family => read_family(family, options)?,
        };
        let book = self
            .project
            .sheet_pos(inputs.sheet)
            .ok_or("The input sheet no longer exists.")?;
        let wb = &self.project.workbooks[book];
        let cols = inputs
            .columns
            .iter()
            .map(|c| {
                wb.columns
                    .iter()
                    .position(|k| k.meta.short_name == *c)
                    .ok_or_else(|| format!("Worksheet {} has no column {c}.", wb.name))
            })
            .collect::<OpResult<Vec<_>>>()?;
        let input = match cols.split_first() {
            Some((&values, groups)) if indexed => StatInput::Indexed {
                values,
                groups: groups.to_vec(),
            },
            _ => StatInput::Columns(cols),
        };
        Ok(TestSpec {
            book,
            test,
            input,
            options: o,
        })
    }
}

/// Report sheet, data sheet and cluster column of `test` on `inputs` with `o`.
fn compute(
    project: &Project,
    inputs: &Inputs,
    test: StatTest,
    id: &str,
    o: &StatOptions,
    indexed: bool,
) -> OpResult<Output> {
    let (wb, cols, _) = inputs.resolve(project)?;
    let input = match cols.split_first() {
        Some((&values, groups)) if indexed => StatInput::Indexed {
            values,
            groups: groups.to_vec(),
        },
        _ => StatInput::Columns(cols.clone()),
    };
    let model = test_model(&counted_sheet(wb), test, &input, o)?;
    let report = model.report;
    let pos = project
        .sheet_pos(inputs.sheet)
        .expect("the sheet was resolved");
    let taken: Vec<String> = project
        .sheets_of(pos)
        .iter()
        .map(|&i| project.workbooks[i].sheet_name().to_owned())
        .collect();
    let free = |prefix: &str| {
        (1..)
            .map(|k| format!("{prefix}{k}"))
            .find(|s| !taken.contains(s))
            .expect("a free name")
    };
    let book = wb.book_name();
    let report_name = sheet_address(book, &free(test.sheet_prefix()));
    let mut sheet = empty_workbook(&report_name);
    sheet.columns = report.sheet_columns(wb, &input, o);
    sheet.metadata = vec![
        ("source".into(), wb.name.clone()),
        ("analysis".into(), test.label().into()),
        ("input".into(), input_text(wb, &input)),
        ("conclusion".into(), report.conclusion.clone()),
    ];
    let mut sheets = vec![sheet];
    let Extra { data, cluster, .. } = model.extra;
    if let Some((prefix, columns)) = data {
        // Run again, the data sheet keeps naming the report of the latest record of this
        // test on these inputs (`run_test` corrects it for a new run).
        let source = project
            .operations
            .iter()
            .rev()
            .filter(|r| r.op == id && r.inputs == *inputs)
            .find_map(|r| project.sheet(*r.output_sheets.first()?))
            .map_or(report_name, |w| w.name.clone());
        let mut data = empty_workbook(&sheet_address(book, &free(prefix)));
        data.columns = columns;
        data.metadata = vec![("source".into(), source)];
        sheets.push(data);
    }
    Ok(Output {
        columns: cluster.map(|c| c.into_column("")).into_iter().collect(),
        sheets,
        message: format!("{}: {}", test.label(), report.conclusion),
        warnings: Vec::new(),
    })
}

/// The operation of test `test` with its options from `o` (`indexed`: the input is indexed).
fn operation_of(test: StatTest, o: &StatOptions, indexed: bool) -> OpResult<(&'static str, Json)> {
    let id = stat_test_op_id(test)
        .ok_or_else(|| format!("{} is not a statistical test.", test.label()))?;
    let options = family_options(test.family(), &all_options(o, indexed));
    // Options are stored as JSON, which has no NaN or infinity (they become null).
    for key in ["alpha", "conf_level", "exposure"] {
        if options.get(key).is_some_and(Json::is_null) {
            let v = match key {
                "alpha" => o.alpha,
                "conf_level" => o.conf_level,
                _ => o.exposure,
            };
            return Err(format!("'{key}' must be a number, got '{v}'."));
        }
    }
    Ok((id, options))
}

impl Session {
    /// The tests and models part of [`Session::run_test`]: runs the test of `spec` through its
    /// operation (report and data sheet, cluster column; recorded), moves the cluster column
    /// to the end of the source sheet and adds the graphs of `extra` (computed by the caller;
    /// not recorded), in one undo step. Returns the index of the report sheet.
    pub(crate) fn run_recorded_test(&mut self, spec: &TestSpec, extra: Extra) -> OpResult<usize> {
        let wb = self.workbook(spec.book)?;
        let (cols, indexed) = match &spec.input {
            StatInput::Columns(cols) => (cols.clone(), false),
            StatInput::Indexed { values, groups } => (
                std::iter::once(*values)
                    .chain(groups.iter().copied())
                    .collect(),
                true,
            ),
        };
        let columns = cols
            .iter()
            .map(|&c| {
                wb.columns
                    .get(c)
                    .map(|c| c.meta.short_name.clone())
                    .ok_or_else(|| format!("Worksheet {} has no column {}.", wb.name, c + 1))
            })
            .collect::<OpResult<Vec<_>>>()?;
        let inputs = Inputs {
            sheet: wb.doc.id,
            columns,
            x: None,
            range: None,
        };
        let (op, options) = operation_of(spec.test, &spec.options, indexed)?;
        let label = spec.test.label();
        let book = spec.book;
        self.group(label, |s| {
            let out = s.run_operation(op, inputs, options)?;
            let report = out.sheets[0];
            let report_name = s.project.workbooks[report].name.clone();
            let data_name = match out.sheets.get(1) {
                Some(&d) => {
                    let source = ("source".to_owned(), report_name.clone());
                    if s.project.workbooks[d].metadata.first() != Some(&source) {
                        s.transact(label, None, |s| {
                            s.project.workbooks[d].metadata = vec![source];
                            Ok(())
                        })?;
                    }
                    s.project.workbooks[d].name.clone()
                }
                None => String::new(),
            };
            // The cluster column goes to the end of the source sheet, as before.
            let cluster = match out.columns.first() {
                Some(&c) => {
                    let sheet = out.sheet;
                    s.transact(label, None, |s| {
                        let columns = &mut s.project.workbooks[sheet].columns;
                        let column = columns.remove(c);
                        let short = column.meta.short_name.clone();
                        columns.push(column);
                        Ok(Some(short))
                    })?
                }
                None => None,
            };
            s.add_model_graphs(
                book,
                &report_name,
                &data_name,
                cluster.as_deref(),
                extra.grouped,
                extra.graphs,
            )?;
            s.active_book = Some(report);
            Ok(report)
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::operations::operation;

    /// The operation of every analysis of the Statistics menu, and back; the test an
    /// operation pane runs is the one the dialog ran.
    #[test]
    fn operation_inputs_and_options_make_the_test() {
        for test in StatTest::ALL {
            let id = analysis_op_id(test).unwrap_or_else(|| panic!("{test:?}"));
            assert_eq!(analysis_of_op(id), Some(test));
            assert!(operation(id).is_ok(), "{id} is registered");
        }
        assert_eq!(analysis_of_op("stats.describe"), None);

        let mut s = Session::new(Project::demo());
        let wb = &s.project.workbooks[0];
        let short = |c: usize| wb.columns[c].meta.short_name.clone();
        let inputs = Inputs {
            sheet: wb.doc.id,
            columns: vec![short(1), short(2)],
            x: None,
            range: None,
        };
        let op = "stats.t_test_two";
        let mut options = operation(op).unwrap().default_options();
        options["var_equal"] = json!(true);
        let spec = s.test_spec_of(op, &inputs, &options).unwrap();
        assert_eq!(spec.test, StatTest::TTestTwo);
        assert_eq!(spec.input, StatInput::Columns(vec![1, 2]));
        assert!(spec.options.var_equal);
        let report = s.run_test(&spec).unwrap();
        assert_eq!(s.project.operations[0].op, op);
        assert_eq!(s.project.operations[0].options["var_equal"], true);
        assert_eq!(s.project.workbooks[report].sheet_name(), "TTest1");

        // Indexed data: values first, then the group column.
        let op = "stats.anova_one_way";
        let mut options = operation(op).unwrap().default_options();
        options["indexed"] = json!(true);
        let spec = s.test_spec_of(op, &inputs, &options).unwrap();
        assert_eq!(
            spec.input,
            StatInput::Indexed {
                values: 1,
                groups: vec![2]
            }
        );
        options["alpha"] = json!("x");
        assert!(s.test_spec_of(op, &inputs, &options).is_err());
        assert!(s.test_spec_of("smooth", &inputs, &options).is_err());

        let op = "timeseries.arima";
        let options = operation(op).unwrap().default_options();
        let spec = s.test_spec_of(op, &inputs, &options).unwrap();
        assert_eq!(spec.test, StatTest::Arima);
    }
}
