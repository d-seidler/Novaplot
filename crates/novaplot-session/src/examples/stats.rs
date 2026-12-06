//! The statistics examples of the analysis guide (part 2): descriptive statistics and
//! distributions, hypothesis tests, ANOVA, nonparametric tests and correlation.
//!
//! Same structure as the examples in the parent module: a dataset generated with a fixed
//! seed ([`dataset`]), graphs of the data with the test result marked, and result tables
//! with the statistic, degrees of freedom, p-value, confidence interval, effect size and a
//! one-line reading.

use novaplot_analysis::stats::{AnovaOptions, BinRule as StatBins};
use novaplot_analysis::stats::{
    CorMethod, CorOptions, DescribeOptions, DistFitOptions, DistKind, DixonLevel, GrubbsSide,
    HistogramOptions, HypothesisTest, LeveneCenter, NanPolicy, PAdjust, PostHocOptions,
    QuantileType, RankTestOptions, StatsError, TestOptions, anderson_normal, anova_factorial,
    anova_one_way, anova_repeated, anova_welch, bartlett_test, binom_test, chi2_contingency,
    chisq_var_test, cor_test, correlation_matrix, cramers_v, crosstab, dagostino_pearson, describe,
    dixon_q, dunn_test, fit_distribution, friedman, generalized_esd, grubbs, histogram,
    jarque_bera, kruskal_wallis, ks_test_two, levene_test, lilliefors, mann_whitney,
    modified_z_score, partial_cor_test, poisson_test_one, poisson_test_two, post_hoc,
    prop_test_one, prop_test_two, shapiro_wilk, sign_test, t_test_one, t_test_paired, t_test_two,
    tukey_fences, var_test, wilcoxon_signed_rank, z_test_one, z_test_two,
};
use novaplot_plot::{
    AnchorPoint, AnnotationKind, AnnotationText, BinRule, ColorMap, Font, HistCurve, HistNorm,
    LabelPosition,
};

use super::*;
use crate::{Cells, ReportColumn, StatInput, StatOptions, StatReport, StatTest, TestSpec};

/// The introduction of a statistics chapter (`None` for other chapters).
pub(super) fn chapter_intro(chapter: &str) -> Option<&'static str> {
    Some(match chapter {
        "Descriptive statistics and distributions" => {
            "Before testing anything, look at the data: its centre and spread, the shape of its \
             distribution, values that do not fit, and how categories are distributed. The tools \
             in this chapter describe a sample; the following chapters compare samples."
        }
        "Hypothesis tests" => {
            "A hypothesis test asks whether an observed difference is larger than chance alone \
             would produce. It gives a test statistic, a p-value (the probability of a result at \
             least this extreme if there were no real difference) and a confidence interval for \
             the size of the effect. A small p-value (usually below 0.05) means the difference \
             is unlikely to be chance; the interval and the effect size say whether it matters."
        }
        "ANOVA" => {
            "The analysis of variance compares the means of more than two groups at once. It \
             splits the total scatter into the part explained by the groups (factors) and the \
             residual scatter within the groups; the F test says whether the factors explain \
             more than chance. A post-hoc test then says which groups differ."
        }
        "Nonparametric tests" => {
            "Rank tests compare groups without assuming normal distributions: they replace the \
             values by their ranks, so they are robust against skewed data and outliers. Use \
             them for small samples, ordinal scores (ratings), or clearly non-normal data."
        }
        "Correlation" => {
            "A correlation coefficient measures how closely two variables move together, from −1 \
             (exactly opposite) through 0 (no relation) to +1 (exactly together). Pearson's r \
             measures a straight-line relation; Spearman's ρ and Kendall's τ any monotonic one. \
             Correlation does not prove cause: a third variable can drive both."
        }
        "Multivariate analysis" => {
            "These methods look at many variables at once: PCA condenses them into a few \
             components, cluster analysis finds groups without knowing them in advance."
        }
        "ROC and survival analysis" => {
            "The ROC curve measures how well a score separates two classes; survival analysis \
             estimates the time to an event when some observations are censored."
        }
        "Quality control" => {
            "Statistical process control watches a running process. A control chart plots a \
             statistic per sample (subgroup mean, range, proportion defective) with a centre \
             line and control limits three sigma away; points beyond the limits or unusual runs \
             (the Western Electric or Nelson rules) signal a special cause worth looking for. \
             Capability indices compare the spread of a stable process with its specification."
        }
        _ => return None,
    })
}

const STATS_COMING: &str = "a Statistics menu with a dialog for this tool. The functions are in \
                            the analysis library (`novaplot_analysis::stats`); their results agree \
                            with R and SciPy.";

/// The statistics examples, in guide order.
pub(super) fn examples() -> Vec<Example> {
    let ex = |id, title, category, summary, book| Example {
        id,
        title,
        category,
        summary,
        in_menu: None,
        what: "",
        when: "",
        data: "",
        steps: &[],
        coming: STATS_COMING,
        book,
    };
    let d = "Descriptive statistics and distributions";
    let h = "Hypothesis tests";
    let a = "ANOVA";
    let n = "Nonparametric tests";
    let c = "Correlation";
    let m = "Multivariate analysis";
    let r = "ROC and survival analysis";
    let q = "Quality control";
    let mut all = vec![
        Example {
            in_menu: Some("analysis.stats_columns"),
            coming: "",
            what: "Descriptive statistics summarise a sample in a few numbers: the size, the centre (mean, median), the spread (standard deviation, interquartile range, range), the shape (skewness, kurtosis) and the confidence interval of the mean. The box plot shows the same at a glance: the box spans the quartiles, the line is the median, the diamond the mean.",
            when: "As the first step of every analysis, to check the data (wrong units, typing errors, missing values) and to report the groups in a table.",
            data: "Dry weight of 20 plants per group after six weeks: a control group and two fertilisers, normally distributed with means 4.2, 4.9 and 5.6 g and standard deviations 0.60, 0.70 and 0.65 g.",
            steps: &[
                "Select the columns `Control`, `Fertiliser A` and `Fertiliser B` (click the first header, Shift+click the last).",
                "Choose **Analysis → Statistics on columns**.",
                "The report sheet `DescStats1` opens with one row per column: N, missing values, mean, SD, SE, quartiles, sum, skewness, kurtosis and the 95 % confidence interval of the mean.",
                "For the box plot, select the columns and choose a box chart in the plot gallery.",
            ],
            ..ex(
                "descriptive-statistics",
                "Descriptive statistics",
                d,
                "Mean, SD, quartiles and more for each column.",
                "Plants",
            )
        },
        Example {
            what: "A frequency count sorts the values into bins of equal width and counts how many fall into each; the histogram draws the counts as bars. Relative and cumulative frequencies give the share of values in each bin and up to it. The normal curve with the sample mean and SD shows whether the shape is bell-like.",
            when: "To see the shape of a distribution (symmetric, skewed, two peaks), to check a process against its tolerance, or to prepare a distribution fit.",
            data: "The diameter of 200 machined shafts, normally distributed with mean 25.000 mm and standard deviation 0.020 mm, measured to 1 µm.",
            ..ex(
                "frequency-histogram",
                "Frequency counts and histogram",
                d,
                "Bin counts, relative and cumulative frequencies.",
                "Shafts",
            )
        },
        Example {
            what: "A distribution fit finds the parameters of a probability distribution (normal, log-normal, Weibull, gamma, …) that make the observed data most likely (maximum likelihood). Goodness-of-fit tests (Kolmogorov–Smirnov, Anderson–Darling) check whether the data could come from the fitted distribution, and the information criteria AIC and BIC compare distributions: the smallest value fits best.",
            when: "To model lifetimes, wind speeds, particle sizes or waiting times, to compute probabilities of extreme values, or to choose the right test for the data.",
            data: "150 hourly mean wind speeds at a site, drawn from a Weibull distribution with shape k = 2.1 and scale λ = 7.5 m/s (the usual model for wind).",
            ..ex(
                "distribution-fit",
                "Distribution fit",
                d,
                "Maximum-likelihood fit with AIC, BIC and goodness of fit.",
                "Wind",
            )
        },
        Example {
            what: "Normality tests check whether a sample could come from a normal distribution. **Shapiro–Wilk** is the most powerful general test; **Lilliefors** (Kolmogorov–Smirnov with estimated parameters) and **Anderson–Darling** compare the distribution functions; **D'Agostino–Pearson** and **Jarque–Bera** test skewness and kurtosis. A small p-value means \"not normal\". The QQ plot shows the same: normal data lie on the straight line.",
            when: "Before a t-test or an ANOVA, which assume normally distributed data (or residuals). With large samples even tiny deviations become significant, so look at the QQ plot too.",
            data: "Two samples of 50 values: body temperatures, normally distributed with mean 36.8 °C and SD 0.35 °C, and reaction times, log-normally distributed (right-skewed) with median 350 ms and log-SD 0.35.",
            ..ex(
                "normality-tests",
                "Normality tests",
                d,
                "Shapiro–Wilk, Anderson–Darling and others with QQ plots.",
                "Normality",
            )
        },
        Example {
            what: "Outlier tests flag values that lie unusually far from the rest. **Grubbs' test** checks the value farthest from the mean against the standard deviation; **Dixon's Q** compares the gap to the nearest value with the range (small samples); the generalized **ESD** test finds several outliers; **Tukey's fences** (1.5 IQR beyond the quartiles) and the **modified z-score** (based on the median) are robust rules.",
            when: "To find typing errors, failed measurements or contaminated samples. Check a flagged value for a cause before removing it; never remove values only to get a nicer result.",
            data: "20 repeated measurements of the lead concentration of a water sample, normally distributed with mean 12.0 µg/L and SD 0.35 µg/L. Measurement 14 is a gross error of 14.6 µg/L (a contaminated vial).",
            ..ex(
                "outlier-tests",
                "Outlier tests",
                d,
                "Grubbs, Dixon, ESD, Tukey fences and modified z-score.",
                "Lead",
            )
        },
        Example {
            what: "A cross tabulation (contingency table) counts how often each combination of two categorical variables occurs. The χ² test of independence compares these counts with the counts expected if the variables were unrelated; Cramér's V (0 to 1) measures the strength of the association.",
            when: "For survey answers, defect types by machine, treatment outcomes by group: any question whether the distribution of one category depends on another.",
            data: "A survey of 240 commuters: age group (1 = 18–34, 2 = 35–54, 3 = 55 and older) and main mode of transport (1 = car, 2 = bicycle, 3 = public transport). Younger people cycle more: the generating probabilities for car, bicycle and public transport are 35/30/35 %, 55/15/30 % and 60/8/32 % in the three age groups.",
            ..ex(
                "cross-tabulation",
                "Cross tabulation and χ² test",
                d,
                "Contingency table, χ² test of independence and Cramér's V.",
                "Commute",
            )
        },
        Example {
            what: "The t-tests compare means. The **one-sample** test compares a mean with a fixed value, the **two-sample** test compares two independent groups (Welch's version does not assume equal variances and is the safe default; Student's version does), and the **paired** test compares two measurements on the same subjects, using the differences. Cohen's d gives the size of the difference in standard deviations (0.2 small, 0.5 medium, 0.8 large).",
            when: "To compare the mean of normally distributed measurements between two conditions or with a target. Use the paired test whenever the same subjects are measured twice.",
            data: "Reaction times in a driving simulator of 24 rested and 24 sleep-deprived drivers (normal, means 268 and 301 ms, SDs 32 and 38 ms), and the systolic blood pressure of 15 patients before and after four weeks of a diet (before: mean 142 mmHg, SD 12; after: 6 mmHg lower on average, with an individual scatter of 6 mmHg).",
            ..ex(
                "t-tests",
                "t-tests",
                h,
                "One-sample, two-sample (Welch, Student) and paired t-tests.",
                "Reaction",
            )
        },
        Example {
            what: "The z-tests compare means like the t-tests, but with a standard deviation that is known in advance (e.g. from the specification or a long history of the process) instead of estimated from the sample. They use the normal distribution instead of Student's t.",
            when: "In quality control, when the process scatter is known and stable, e.g. a filling machine with a certified precision.",
            data: "The filling volume of 30 bottles from each of two filling machines with a known standard deviation of 1.5 mL; machine 1 fills 500.6 mL on average, machine 2 499.7 mL. The nominal volume is 500 mL.",
            ..ex(
                "z-tests",
                "z-tests",
                h,
                "Mean against a target or two means, with known σ.",
                "Filling",
            )
        },
        Example {
            what: "Variance tests compare the spread of measurements. The **F test** compares two variances by their ratio, the **χ² test** compares one variance with a specified value, and **Levene's** (Brown–Forsythe) and **Bartlett's** tests compare several groups. Bartlett's test is exact for normal data but sensitive to non-normality; Levene's test with the median is robust.",
            when: "To compare the precision of instruments or methods, and to check the equal-variance assumption of Student's t-test and the classic ANOVA.",
            data: "15 readings each of three thermometers in a bath at 25.00 °C: thermometers A and B scatter with SD 0.10 and 0.12 °C, thermometer C with 0.22 °C. The specification requires an SD of at most 0.12 °C.",
            ..ex(
                "variance-tests",
                "Variance tests",
                h,
                "F, χ², Levene and Bartlett tests of spread.",
                "Thermometers",
            )
        },
        Example {
            what: "Proportion tests compare a share of successes (germinated seeds, defective parts, cured patients) with a claimed value or between two groups. The **exact binomial test** is exact for any sample size; the **χ² proportion test** uses the normal approximation (with continuity correction) and also compares two proportions.",
            when: "For yes/no outcomes: germination rates, defect rates, response rates, election polls.",
            data: "Two seed lots, sown on 10 trays of 50 seeds each. Lot A germinates with probability 0.76, lot B with 0.86. The supplier of lot A claims a germination rate of 80 %.",
            ..ex(
                "proportion-tests",
                "Proportion and binomial tests",
                h,
                "Exact binomial test, one and two proportions.",
                "Germination",
            )
        },
        Example {
            what: "The Poisson tests compare event rates: counts of rare, independent events per unit of time, area or volume (defects, accidents, radioactive decays). The **exact Poisson test** compares one rate with a target; the two-sample version compares the rates of two sources by their ratio.",
            when: "When the data are counts of events over an exposure (days, hours, square metres), especially small counts where a normal approximation fails.",
            data: "The number of defects found per day on two production lines over 30 days, Poisson distributed with 2.6 defects per day (line 1) and 1.7 per day (line 2). The target is at most 2 defects per day.",
            ..ex(
                "poisson-rate",
                "Poisson rate tests",
                h,
                "Event rate against a target and rate ratio of two sources.",
                "Defects",
            )
        },
        Example {
            what: "The one-way ANOVA tests whether the means of several groups are all equal. The F value compares the scatter between the group means with the scatter within the groups. **Welch's ANOVA** does not assume equal variances. When the ANOVA is significant, **Tukey's HSD** post-hoc test compares all pairs of groups and keeps the overall error rate at 5 %. η² is the share of the total variance explained by the groups.",
            when: "To compare three or more groups (treatments, materials, machines). Do not run many t-tests instead: with six pairs the chance of a false positive rises to about 26 %.",
            data: "Dry weight of 12 plants per treatment with four fertiliser treatments: control, nitrogen, phosphate and a combined NPK fertiliser, normally distributed with means 4.1, 4.9, 4.4 and 5.5 g and SDs of about 0.6 g.",
            ..ex(
                "one-way-anova",
                "One-way ANOVA with Tukey post-hoc test",
                a,
                "Several group means, Welch's ANOVA and Tukey's HSD.",
                "Fertiliser",
            )
        },
        Example {
            what: "The two-way ANOVA tests two factors at once and their **interaction**: whether the effect of one factor depends on the level of the other. The sums of squares are of Type III. The interaction plot shows the cell means; parallel lines mean no interaction.",
            when: "For experiments with two factors, e.g. fertiliser and irrigation, temperature and catalyst, drug and dose.",
            data: "Yield of 8 plots per combination of three fertilisers (A, B, C) and two irrigation levels (low, high), normally distributed with SD 0.45 kg. Cell means (low/high water): A 3.8/4.4, B 4.0/5.6, C 4.6/5.2 kg; fertiliser B profits most from water.",
            ..ex(
                "two-way-anova",
                "Two-way ANOVA with interaction",
                a,
                "Two factors and their interaction.",
                "Irrigation",
            )
        },
        Example {
            what: "The repeated-measures ANOVA compares conditions that were all measured on the same subjects. Removing the differences between subjects makes the test much more sensitive than a one-way ANOVA. Mauchly's test checks sphericity (equal variances of the differences); if it fails, the Greenhouse–Geisser or Huynh–Feldt corrected p-value is used.",
            when: "When every subject is measured under every condition or at every time point: learning curves, crossover trials, repeated tests.",
            data: "Number of words recalled from a list of 20 by 12 participants, each tested in silence, with background music and with traffic noise. Each person has an individual level (SD 2.5 words), the condition means are 14.0, 13.2 and 11.4 words, plus a scatter of 1.1 words; values are rounded to whole words.",
            ..ex(
                "repeated-measures-anova",
                "Repeated-measures ANOVA",
                a,
                "Conditions measured on the same subjects, with sphericity checks.",
                "Memory",
            )
        },
        Example {
            what: "The **Mann–Whitney U test** (Wilcoxon rank-sum test) compares two independent groups by the ranks of their values; the **Wilcoxon signed-rank test** compares paired measurements by the ranks of their differences, and the **sign test** only counts the signs. The estimate is the Hodges–Lehmann shift (median of the pairwise differences); the rank-biserial correlation is the effect size.",
            when: "Instead of the t-tests when the data are skewed, have outliers, or are ordinal scores.",
            data: "Recovery time in days of 14 patients with treatment A and 16 with treatment B, log-normally distributed (right-skewed) with medians 10.5 and 6.5 days and log-SD 0.45; and the tremor amplitude of 12 patients before and after a medication, log-normal with median 2.0 mm, reduced by a factor of exp(−0.25 ± 0.2).",
            ..ex(
                "wilcoxon-mann-whitney",
                "Wilcoxon and Mann–Whitney tests",
                n,
                "Rank tests for two groups and for paired data.",
                "Recovery",
            )
        },
        Example {
            what: "The **Kruskal–Wallis test** is the rank version of the one-way ANOVA: it tests whether several groups come from the same distribution. **Dunn's test** then compares all pairs of groups by their mean ranks, with p-values adjusted for the number of comparisons (Holm).",
            when: "To compare three or more groups with skewed data, such as lifetimes, concentrations or reaction times.",
            data: "Time to failure in a salt-spray test of 10 panels per coating (three coatings), log-normally distributed with medians 120, 150 and 260 h and log-SD 0.6, rounded to whole hours.",
            ..ex(
                "kruskal-dunn",
                "Kruskal–Wallis and Dunn's test",
                n,
                "Several groups by ranks, with pairwise comparisons.",
                "Coatings",
            )
        },
        Example {
            what: "The **Friedman test** is the rank version of the repeated-measures ANOVA: each subject (block) ranks the conditions, and the test checks whether some conditions get consistently better ranks. Kendall's W (0 to 1) measures how much the subjects agree.",
            when: "For ratings or rankings by the same judges, and repeated measurements that are not normal.",
            data: "Ten judges score four recipes on a scale from 1 to 10. Each judge has a personal level (SD 1), the recipe means are 6.0, 6.4, 7.6 and 5.2 points, plus a scatter of 1 point; scores are whole numbers.",
            ..ex(
                "friedman",
                "Friedman test",
                n,
                "Ranks within subjects for repeated ratings.",
                "Tasting",
            )
        },
        Example {
            what: "The two-sample **Kolmogorov–Smirnov test** compares the whole distributions of two samples: its statistic D is the largest vertical distance between their empirical distribution functions (ECDFs). Unlike the t-test or the Mann–Whitney test it also detects differences in spread or shape.",
            when: "When two samples may have the same centre but a different spread or shape, e.g. particle sizes, delays, or a simulation against measurements.",
            data: "Particle sizes of a powder from two mills: 80 particles from mill 1, normal with mean 50 µm and SD 5 µm, and 70 particles from mill 2, mean 50.5 µm and SD 9.5 µm: about the same centre, but mill 2 is much less uniform.",
            ..ex(
                "ks-two-sample",
                "Kolmogorov–Smirnov two-sample test",
                n,
                "Compare whole distributions by their ECDFs.",
                "Grains",
            )
        },
        Example {
            what: "**Pearson's r** measures the strength of a straight-line relation; it is tested with a t statistic and has a confidence interval (Fisher z). **Spearman's ρ** is Pearson's r of the ranks and **Kendall's τ** counts concordant pairs; both measure any monotonic relation and are robust against outliers. r² is the share of the variance of one variable explained by the other.",
            when: "To quantify how closely two measured variables are related, before or instead of a regression.",
            data: "Body height and weight of 40 adults: height normal with mean 172 cm and SD 9 cm, weight `−95 kg + 0.95 kg/cm · height` plus a normal scatter with SD 7 kg.",
            ..ex(
                "correlation-tests",
                "Pearson, Spearman and Kendall correlation",
                c,
                "Correlation coefficients with tests and intervals.",
                "Body",
            )
        },
        Example {
            what: "The partial correlation measures the relation between two variables after removing the linear effect of one or more control variables. It is the correlation of the residuals of both variables regressed on the controls. A strong correlation that vanishes when a third variable is controlled is called spurious.",
            when: "When a third variable may drive both variables, e.g. temperature, age, time or size.",
            data: "40 summer days at a beach: the air temperature (normal, mean 25 °C, SD 3.5 °C) drives both the ice cream sales `150 + 14·(T − 25 °C)` cones and the sunburn cases `12 + 1.0·(T − 25 °C)`, each with independent normal scatter (SD 18 cones and 1.5 cases), rounded to whole numbers.",
            ..ex(
                "partial-correlation",
                "Partial correlation",
                c,
                "Correlation with the effect of a third variable removed.",
                "Beach",
            )
        },
        Example {
            what: "A correlation matrix shows the correlation of every pair of several variables at once, here as a heatmap: blue for negative, red for positive correlation, white for none. Asterisks mark the p-values of the individual tests (* below 0.05, ** below 0.01, *** below 0.001).",
            when: "To get an overview of many variables, to find related or redundant measurements, or to choose variables for a regression.",
            data: "Daily weather of 60 days: temperature (mean 18 °C, SD 6 °C), solar radiation rising with temperature (`450 + 25·(T − 18) W/m²` + SD 80), relative humidity falling with temperature (`70 − 1.8·(T − 18) %` + SD 6), air pressure (mean 1013 hPa, SD 6) and wind speed falling with pressure (`4 − 0.25·(p − 1013) m/s` + SD 1.2).",
            ..ex(
                "correlation-matrix",
                "Correlation matrix",
                c,
                "All pairwise correlations as a heatmap.",
                "Weather",
            )
        },
        Example {
            what: "PCA replaces correlated variables by uncorrelated principal components, ordered by the variance they explain (the eigenvalues). The loadings say how much each variable contributes to a component; the scores are the observations in the new coordinates. In the biplot, variables whose arrows point the same way are correlated.",
            when: "To reduce many correlated measurements to a few factors, to find the main directions of variation, or to spot groups and outliers.",
            data: "50 adults with hidden size s and girth g (standard normal): height 172 + 8s, arm span 173 + 8.5s, leg length 82 + 4.5s, waist 85 + 3s + 8g (cm), weight 72 + 6s + 9g (kg), plus normal noise (SD 1.5, 2, 1.2, 2, 3).",
            ..ex(
                "pca",
                "Principal component analysis",
                m,
                "Eigenvalues, loadings, scree plot and biplot.",
                "Body",
            )
        },
        Example {
            what: "k-means splits the observations into k groups, each observation in the group with the nearest centre (centroid), so that the scatter within the groups is smallest. It tries several random starts and keeps the best. The silhouette width (−1 to 1) says how well the clusters are separated.",
            when: "To find natural groups without known labels: cell populations, customer segments, operating states of a machine.",
            data: "Forward and side scatter of 75 white blood cells, 25 per type, normal around (40, 15), (70, 40) and (60, 80) with SDs of 5–8 units. `Cell type` holds the true type (1–3).",
            ..ex(
                "k-means",
                "k-means cluster analysis",
                m,
                "Clusters, centroids and a scatter plot coloured by cluster.",
                "Cytometry",
            )
        },
        Example {
            what: "A ROC curve plots, for every threshold of a score, the true positive rate (sensitivity) against the false positive rate (1 − specificity). The area under it (AUC) is the chance that a positive case scores higher than a negative one: 0.5 is guessing, 1 perfect. DeLong's test compares two scores on the same cases.",
            when: "To evaluate a diagnostic test or classifier, choose a threshold (Youden's J), or pick the better of two markers.",
            data: "Two markers in 60 patients, 30 sick (`Disease` = 1): marker A normal with mean 20 (SD 5) in healthy and 28 (SD 6) in sick patients, marker B 50 and 56 (SD 10).",
            ..ex(
                "roc-curve",
                "ROC curve and AUC",
                r,
                "AUC with DeLong standard error, and the comparison of two scores.",
                "Markers",
            )
        },
        Example {
            what: "The Kaplan–Meier curve is the probability of no event yet at each time, from data where some observations end without an event (censored, + marks). The median survival is where it crosses 0.5. The log-rank test compares groups over the whole time; Peto–Peto weights early differences more.",
            when: "For times to an event with censoring: relapse in clinical studies, failure in reliability tests.",
            data: "R's `survival::aml`: weeks to relapse of 23 leukaemia patients, 11 with maintenance chemotherapy (`Maintenance` = 1); `Relapse` 0 means censored.",
            ..ex(
                "kaplan-meier",
                "Kaplan–Meier survival analysis",
                r,
                "Survival curves with censoring, median survival and the log-rank test.",
                "Leukaemia",
            )
        },
        Example {
            what: "The X̄–R chart watches a process measured in small subgroups (here 5 parts per hour). The upper panel shows the subgroup means against their grand mean with limits ± A2·R̄, the lower panel the subgroup ranges (the short-term spread) with limits D3·R̄ and D4·R̄. The sigma of the process is estimated as R̄/d2. Red points break a run rule. The X̄–S chart uses the subgroup standard deviations instead of the ranges and allows subgroups of different size.",
            when: "For measured values taken in rational subgroups (consecutive parts from one machine): to see when the process mean shifts or its spread grows, and to estimate its sigma for the capability analysis.",
            data: "Shaft diameters, 25 subgroups of 5 parts: `d = 25.000 mm + 0.010 mm · z` (z standard normal, fixed seed) for subgroups 1–17, and `25.012 mm + 0.010 mm · z` from subgroup 18 on: the mean shifts by 1.2 σ, 2.7 standard errors of a subgroup mean. `Subgroup` holds the subgroup number of each part.",
            ..ex(
                "xbar-r-chart",
                "X̄–R control chart",
                q,
                "Subgroup means and ranges with control limits and run rules.",
                "Shafts",
            )
        },
        Example {
            what: "The individuals and moving-range (I-MR) chart is the control chart for one value per sample. The upper panel shows the values with limits x̄ ± 2.66·MR̄, the lower one the moving ranges of two consecutive values (limit 3.27·MR̄). The sigma is estimated as MR̄/1.128.",
            when: "When each sample gives a single value: batch processes, daily lab results, slow processes where subgroups make no sense.",
            data: "Viscosity of 40 batches: `η = 1200 mPa·s + 15 mPa·s · z` for batches 1–30, and 30 mPa·s higher (2 σ) for batches 31–40.",
            ..ex(
                "imr-chart",
                "I-MR control chart (individuals)",
                q,
                "Individual values and moving ranges with control limits.",
                "Batches",
            )
        },
        Example {
            what: "The p chart plots the proportion of defective items per sample against the average proportion p̄ = Σd / Σn. Its limits p̄ ± 3·√(p̄(1 − p̄)/n) depend on the sample size, so they step from sample to sample when the sizes vary. The np chart plots the number defective for a constant sample size; the c and u charts plot defects (several per item possible) per sample or per unit.",
            when: "For pass/fail inspection results: the share of rejected parts per shift or day.",
            data: "30 days of final inspection: `Inspected` n = 180 + floor(41·u) parts (u uniform), each defective with probability 0.04, from day 22 to 26 with probability 0.09.",
            ..ex(
                "p-chart",
                "p control chart (proportion defective)",
                q,
                "Proportion defective with per-sample limits.",
                "Inspection",
            )
        },
        Example {
            what: "Capability indices compare the specification width with the process spread. Cp = (USL − LSL)/6σ is the potential if the process were centred; Cpk = min(USL − x̄, x̄ − LSL)/3σ also accounts for the off-centre mean. Cp and Cpk use the within-subgroup sigma (short term, R̄/d2), Pp and Ppk the overall standard deviation (long term); Cpm penalises the distance from the target. The histogram shows the data with both normal curves and the specification limits.",
            when: "For a stable process (check the control chart first) with a tolerance: to state how many parts will be out of specification, and as the usual acceptance figure (Cpk ≥ 1.33).",
            data: "Lengths of 100 parts in 20 subgroups of 5: `L = 50.010 mm + 0.025 mm · z`; specification 50.00 ± 0.10 mm (LSL 49.90, USL 50.10).",
            ..ex(
                "process-capability",
                "Process capability (Cp, Cpk, Pp, Ppk)",
                q,
                "Capability indices with confidence intervals and expected ppm.",
                "Lengths",
            )
        },
    ];
    for e in &mut all {
        if let Some((_, cmd, steps)) = MENU.iter().find(|m| m.0 == e.id) {
            e.in_menu = Some(cmd);
            e.steps = steps;
            e.coming = "";
        }
    }
    all
}

/// The examples in the Statistics menu: (example id, command id, How-to steps).
const MENU: &[(&str, &str, &[&str])] = &[
    (
        "normality-tests",
        "statistics.distribution",
        &[
            "Select the columns `Body temperature` and `Reaction time`.",
            "Choose **Statistics → Normality, outliers, cross tab…** and the test **Normality tests**.",
            "Press **Run**: the report sheet `Normality1` lists Shapiro–Wilk, Lilliefors, Anderson–Darling, D'Agostino–Pearson and Jarque–Bera for each column with a one-line conclusion.",
            "For the QQ plot, select a column and choose the QQ plot in the plot gallery.",
        ],
    ),
    (
        "outlier-tests",
        "statistics.distribution",
        &[
            "Select the column `Lead`.",
            "Choose **Statistics → Normality, outliers, cross tab…** and the test **Outlier tests**.",
            "Press **Run**: the report sheet `Outliers1` lists Grubbs, Dixon's Q, the generalized ESD test, Tukey's fences and the modified z-score with the rows they flag.",
        ],
    ),
    (
        "cross-tabulation",
        "statistics.distribution",
        &[
            "Select the columns `Age group` (rows) and `Mode of transport` (columns).",
            "Choose **Statistics → Normality, outliers, cross tab…** and **Cross tabulation and χ² test**.",
            "Press **Run**: the report sheet `CrossTab1` holds the table of counts with totals, the χ² test of independence and Cramér's V.",
        ],
    ),
    (
        "t-tests",
        "statistics.hypothesis",
        &[
            "Select the columns `Rested` and `Sleep-deprived`.",
            "Choose **Statistics → Hypothesis tests…** and **Two-sample t-test**; leave *Equal variances* off for Welch's test.",
            "Press **Run**: the report sheet `TTest1` holds t, df, p, the 95 % interval of the difference, Cohen's d and the group summaries.",
            "For the paired test select `Before diet` and `After diet` and choose **Paired t-test**. With the data in one column and a group column, choose *Indexed* and pick the value and group columns instead.",
        ],
    ),
    (
        "z-tests",
        "statistics.hypothesis",
        &[
            "Select the columns `Machine 1` and `Machine 2`.",
            "Choose **Statistics → Hypothesis tests…** and **Two-sample z-test**, and enter the known σ = 1.5 mL for both samples.",
            "Press **Run**: the report sheet `ZTest1` holds z, p and the interval of the difference. For one machine against 500 mL choose **One-sample z-test** with μ0 = 500.",
        ],
    ),
    (
        "variance-tests",
        "statistics.hypothesis",
        &[
            "Select the three thermometer columns.",
            "Choose **Statistics → Hypothesis tests…** and **Levene's test (Brown–Forsythe)** (or **Bartlett's test**).",
            "Press **Run**: the report sheet `VarTest1` holds the statistic and p-value. For two thermometers choose **F test of two variances**, for one against the specification **χ² test of one variance** with σ0² = 0.0144.",
        ],
    ),
    (
        "proportion-tests",
        "statistics.hypothesis",
        &[
            "Select the column `Lot A germinated` (seeds germinated per tray).",
            "Choose **Statistics → Hypothesis tests…** and **Exact binomial test**; set *Trials per row* to 50 and p0 to 0.8.",
            "Press **Run**: the report sheet `PropTest1` holds the observed proportion, its exact interval and the p-value. For both lots select both columns and choose **Two-proportion test**.",
        ],
    ),
    (
        "poisson-rate",
        "statistics.hypothesis",
        &[
            "Select the columns `Line 1 defects` and `Line 2 defects` (defects per day).",
            "Choose **Statistics → Hypothesis tests…** and **Poisson rate ratio test** (*Exposure per row* 1 day).",
            "Press **Run**: the report sheet `PoissonTest1` holds the rate ratio, its interval and the p-value. For one line against 2 defects per day choose **Poisson rate test** with rate 2.",
        ],
    ),
    (
        "one-way-anova",
        "statistics.anova",
        &[
            "Select the four treatment columns (or choose *Indexed* for a value column with a group column).",
            "Choose **Statistics → ANOVA…**, the test **One-way ANOVA** and the post-hoc test **Tukey**.",
            "Press **Run**: the report sheet `ANOVA1` holds the ANOVA table, the group summaries, Welch's ANOVA, η² and Tukey's pairwise comparisons.",
        ],
    ),
    (
        "two-way-anova",
        "statistics.anova",
        &[
            "The two-way ANOVA needs indexed data: the example adds the sheet `Long` with the yields in one column and the factors `Fertiliser` and `Water` in two text columns.",
            "Choose **Statistics → ANOVA…**, the test **Two-way ANOVA**, *Indexed*, the value column `Yield` and the factor columns `Fertiliser` and `Water`.",
            "Press **Run**: the report sheet `ANOVA1` holds the Type III ANOVA table with the interaction.",
        ],
    ),
    (
        "repeated-measures-anova",
        "statistics.anova",
        &[
            "Select the columns `Silence`, `Music` and `Noise` (one row per participant).",
            "Choose **Statistics → ANOVA…** and **Repeated-measures ANOVA**.",
            "Press **Run**: the report sheet `RMANOVA1` holds the ANOVA table with the Greenhouse–Geisser and Huynh–Feldt p-values, Mauchly's test and the condition means.",
        ],
    ),
    (
        "wilcoxon-mann-whitney",
        "statistics.nonparametric",
        &[
            "Select the columns `Treatment A` and `Treatment B`.",
            "Choose **Statistics → Nonparametric tests…** and **Mann–Whitney U test**.",
            "Press **Run**: the report sheet `MannWhitney1` holds W, p and the Hodges–Lehmann shift with its interval. For the tremor data select `Tremor before` and `Tremor after` and choose **Wilcoxon signed-rank test** (or **Sign test**).",
        ],
    ),
    (
        "kruskal-dunn",
        "statistics.nonparametric",
        &[
            "Select the three coating columns.",
            "Choose **Statistics → Nonparametric tests…**, **Kruskal–Wallis test** and the p-value adjustment **Holm**.",
            "Press **Run**: the report sheet `KruskalWallis1` holds H and p, Dunn's pairwise comparisons and the mean ranks.",
        ],
    ),
    (
        "friedman",
        "statistics.nonparametric",
        &[
            "Select the columns `Recipe A` … `Recipe D` (one row per judge).",
            "Choose **Statistics → Nonparametric tests…** and **Friedman test**.",
            "Press **Run**: the report sheet `Friedman1` holds the Friedman χ² and its p-value.",
        ],
    ),
    (
        "ks-two-sample",
        "statistics.nonparametric",
        &[
            "Select the columns `Mill 1` and `Mill 2`.",
            "Choose **Statistics → Nonparametric tests…** and **Kolmogorov–Smirnov two-sample test**.",
            "Press **Run**: the report sheet `KSTest1` holds D and its p-value.",
        ],
    ),
    (
        "correlation-tests",
        "statistics.correlation",
        &[
            "Select the columns `Height` and `Weight`.",
            "Choose **Statistics → Correlation…**, the test **Correlation (pairs and matrix)** and the coefficient **Pearson** (or Spearman, Kendall).",
            "Press **Run**: the report sheet `Correlation1` holds the coefficient, its test and confidence interval.",
        ],
    ),
    (
        "partial-correlation",
        "statistics.correlation",
        &[
            "Select `Ice cream sales`, then `Sunburn cases`, then the control variable `Temperature` (in this order).",
            "Choose **Statistics → Correlation…** and **Partial correlation**.",
            "Press **Run**: the report sheet `PartialCor1` holds the partial correlation and its test.",
        ],
    ),
    (
        "correlation-matrix",
        "statistics.correlation",
        &[
            "Select all five weather columns.",
            "Choose **Statistics → Correlation…** and **Correlation (pairs and matrix)**.",
            "Press **Run**: the report sheet `Correlation1` holds the test of every pair, the correlation matrix and the matrix of p-values. Plot the matrix as a heatmap for the figure.",
        ],
    ),
    (
        "pca",
        "statistics.multivariate",
        &[
            "Select the five measurement columns.",
            "Choose **Statistics → Multivariate analysis…** and **Principal component analysis (PCA)** with the matrix **Correlation**.",
            "Press **Run**: report `PCA1` (eigenvalues, loadings), scores `PCAScores1`, scree plot and biplot.",
        ],
    ),
    (
        "k-means",
        "statistics.multivariate",
        &[
            "Select `Forward scatter` and `Side scatter`.",
            "Choose **Statistics → Multivariate analysis…** and **k-means cluster analysis** with k = 3.",
            "Press **Run**: report `KMeans1`, a new `Cluster` column and a scatter plot by cluster. **Hierarchical cluster analysis** draws a dendrogram instead.",
        ],
    ),
    (
        "roc-curve",
        "statistics.survival",
        &[
            "Select `Marker A`, `Marker B`, then `Disease`.",
            "Choose **Statistics → ROC curves and survival…** and **Compare two ROC curves (DeLong)**.",
            "Press **Run**: report `ROC1` (AUC, SE, Youden threshold, DeLong's test) and the ROC graph.",
        ],
    ),
    (
        "kaplan-meier",
        "statistics.survival",
        &[
            "Select `Weeks`, `Relapse` and `Maintenance`, in this order.",
            "Choose **Statistics → ROC curves and survival…** and **Kaplan–Meier survival**.",
            "Press **Run**: report `Survival1` (medians, survival table, log-rank and Peto–Peto tests) and the step curves.",
        ],
    ),
    (
        "xbar-r-chart",
        "statistics.control_chart",
        &[
            "Select the column `Diameter`.",
            "Choose **Statistics → Quality → Control chart…**, the chart **Xbar–R chart**, the subgroup size 5, *Phase-I points* 17 (the limits come from the stable start) and the run rules **Western Electric**.",
            "Press **Run**: report `ControlChart1` (centre, limits, sigma, the violations with point and rule), data sheet `ControlChartData1` and the graph with the X̄ panel above the R panel. **Xbar–S chart** uses the subgroup standard deviations instead.",
            "With the data in one column per subgroup, select those columns instead; with a subgroup id column, choose *Indexed* and pick `Diameter` and `Subgroup`.",
        ],
    ),
    (
        "imr-chart",
        "statistics.control_chart",
        &[
            "Select the column `Viscosity`.",
            "Choose **Statistics → Quality → Control chart…** and **I-MR chart (individuals)**.",
            "To take the limits from the stable start only, set *Phase-I points* to 30. Press **Run**: report, data sheet and the I and MR panels.",
        ],
    ),
    (
        "p-chart",
        "statistics.control_chart",
        &[
            "Select the column `Defective`, then `Inspected`.",
            "Choose **Statistics → Quality → Control chart…** and **p chart (proportion defective)**.",
            "Press **Run**: report `ControlChart1` and the chart with step limits that follow the sample sizes.",
        ],
    ),
    (
        "process-capability",
        "statistics.capability",
        &[
            "Select the column `Length`.",
            "Choose **Statistics → Quality → Process capability…**, subgroup size 5, LSL 49.9 and USL 50.1 (leave the target empty for the middle).",
            "Press **Run**: report `Capability1` (Cp, Cpk with confidence intervals, Pp, Ppk, Cpm, within and overall sigma, observed and expected ppm) and the histogram with both normal curves.",
        ],
    ),
];

/// Runs `test` like the Statistics menu does, on `input` of sheet `book` with the options
/// `set` (what the How-to steps of the page describe).
fn menu_test(
    s: &mut Session,
    book: usize,
    test: StatTest,
    input: StatInput,
    set: &[(&str, &str)],
) -> OpResult<()> {
    let mut options = StatOptions::default();
    for (k, v) in set {
        options.set(k, v)?;
    }
    s.run_test(&TestSpec {
        book,
        test,
        input,
        options,
    })?;
    Ok(())
}

// ---------------------------------------------------------------------------------------------
// Datasets

/// `n` normal deviates with mean `m` and SD `s`.
fn normals(rng: &mut Rng, n: usize, m: f64, s: f64) -> Vec<f64> {
    (0..n).map(|_| m + s * rng.normal()).collect()
}

/// `n` log-normal deviates with median `median` and log-SD `s`.
fn lognormals(rng: &mut Rng, n: usize, median: f64, s: f64) -> Vec<f64> {
    (0..n).map(|_| median * (s * rng.normal()).exp()).collect()
}

/// A Poisson deviate with mean `lambda` (Knuth's multiplication method).
fn poisson(rng: &mut Rng, lambda: f64) -> f64 {
    let limit = (-lambda).exp();
    let (mut k, mut p) = (0.0, 1.0);
    loop {
        p *= rng.uniform();
        if p <= limit {
            return k;
        }
        k += 1.0;
    }
}

/// The numbers `1, 2, …, n`.
fn count(n: usize) -> Vec<f64> {
    (1..=n).map(|i| i as f64).collect()
}

/// The dataset of statistics example `id`.
pub(super) fn dataset(id: &str, rng: &mut Rng) -> Option<Vec<DataCol>> {
    use ColumnRole::{X, Y};
    Some(match id {
        "descriptive-statistics" => vec![
            DataCol::new("Control", "g", Y, 2, normals(rng, 20, 4.2, 0.6)),
            DataCol::new("Fertiliser A", "g", Y, 2, normals(rng, 20, 4.9, 0.7)),
            DataCol::new("Fertiliser B", "g", Y, 2, normals(rng, 20, 5.6, 0.65)),
        ],
        "frequency-histogram" => vec![
            DataCol::new("Shaft", "", X, 0, count(200)),
            DataCol::new("Diameter", "mm", Y, 3, normals(rng, 200, 25.0, 0.02)),
        ],
        "distribution-fit" => {
            let v = (0..150)
                .map(|_| 7.5 * (-(1.0 - rng.uniform()).ln()).powf(1.0 / 2.1))
                .collect();
            vec![
                DataCol::new("Hour", "", X, 0, count(150)),
                DataCol::new("Wind speed", "m/s", Y, 2, v),
            ]
        }
        "normality-tests" => vec![
            DataCol::new("Body temperature", "°C", Y, 2, normals(rng, 50, 36.8, 0.35)),
            DataCol::new(
                "Reaction time",
                "ms",
                Y,
                0,
                lognormals(rng, 50, 350.0, 0.35),
            ),
        ],
        "outlier-tests" => {
            let mut v = normals(rng, 20, 12.0, 0.35);
            v[13] = 14.6;
            vec![
                DataCol::new("Measurement", "", X, 0, count(20)),
                DataCol::new("Lead", "µg/L", Y, 2, v),
            ]
        }
        "cross-tabulation" => {
            let probs = [[0.35, 0.30], [0.55, 0.15], [0.60, 0.08]];
            let (mut age, mut mode) = (Vec::new(), Vec::new());
            for _ in 0..240 {
                let a = ((3.0 * rng.uniform()) as usize).min(2);
                let u = rng.uniform();
                let [car, bike] = probs[a];
                let m = if u < car {
                    1.0
                } else if u < car + bike {
                    2.0
                } else {
                    3.0
                };
                age.push(a as f64 + 1.0);
                mode.push(m);
            }
            vec![
                DataCol::new("Respondent", "", X, 0, count(240)),
                DataCol::new("Age group", "", Y, 0, age),
                DataCol::new("Mode of transport", "", Y, 0, mode),
            ]
        }
        "t-tests" => {
            let rested = normals(rng, 24, 268.0, 32.0);
            let tired = normals(rng, 24, 301.0, 38.0);
            let before = normals(rng, 15, 142.0, 12.0);
            let after = before
                .iter()
                .map(|b| b - 6.0 + 6.0 * rng.normal())
                .collect();
            vec![
                DataCol::new("Rested", "ms", Y, 0, rested),
                DataCol::new("Sleep-deprived", "ms", Y, 0, tired),
                DataCol::new("Patient", "", X, 0, count(15)),
                DataCol::new("Before diet", "mmHg", Y, 0, before),
                DataCol::new("After diet", "mmHg", Y, 0, after),
            ]
        }
        "z-tests" => vec![
            DataCol::new("Machine 1", "mL", Y, 1, normals(rng, 30, 500.6, 1.5)),
            DataCol::new("Machine 2", "mL", Y, 1, normals(rng, 30, 499.7, 1.5)),
        ],
        "variance-tests" => vec![
            DataCol::new("Thermometer A", "°C", Y, 3, normals(rng, 15, 25.0, 0.10)),
            DataCol::new("Thermometer B", "°C", Y, 3, normals(rng, 15, 25.0, 0.12)),
            DataCol::new("Thermometer C", "°C", Y, 3, normals(rng, 15, 25.0, 0.22)),
        ],
        "proportion-tests" => {
            let mut lot = |p: f64| -> Vec<f64> {
                (0..10)
                    .map(|_| (0..50).filter(|_| rng.uniform() < p).count() as f64)
                    .collect()
            };
            let a = lot(0.76);
            let b = lot(0.86);
            vec![
                DataCol::new("Tray", "", X, 0, count(10)),
                DataCol::new("Lot A germinated", "of 50", Y, 0, a),
                DataCol::new("Lot B germinated", "of 50", Y, 0, b),
            ]
        }
        "poisson-rate" => {
            let l1 = (0..30).map(|_| poisson(rng, 2.6)).collect();
            let l2 = (0..30).map(|_| poisson(rng, 1.7)).collect();
            vec![
                DataCol::new("Day", "", X, 0, count(30)),
                DataCol::new("Line 1 defects", "", Y, 0, l1),
                DataCol::new("Line 2 defects", "", Y, 0, l2),
            ]
        }
        "one-way-anova" => vec![
            DataCol::new("Control", "g", Y, 2, normals(rng, 12, 4.1, 0.55)),
            DataCol::new("Nitrogen", "g", Y, 2, normals(rng, 12, 4.9, 0.6)),
            DataCol::new("Phosphate", "g", Y, 2, normals(rng, 12, 4.4, 0.6)),
            DataCol::new("NPK", "g", Y, 2, normals(rng, 12, 5.5, 0.65)),
        ],
        "two-way-anova" => IRRIGATION
            .iter()
            .map(|&(name, m)| DataCol::new(name, "kg", Y, 2, normals(rng, 8, m, 0.45)))
            .collect(),
        "repeated-measures-anova" => {
            let level = normals(rng, 12, 0.0, 2.5);
            let mut cols = vec![DataCol::new("Participant", "", X, 0, count(12))];
            for (name, m) in [("Silence", 14.0), ("Music", 13.2), ("Noise", 11.4)] {
                let v = level
                    .iter()
                    .map(|l| (m + l + 1.1 * rng.normal()).clamp(0.0, 20.0))
                    .collect();
                cols.push(DataCol::new(name, "words", Y, 0, v));
            }
            cols
        }
        "wilcoxon-mann-whitney" => {
            let a = lognormals(rng, 14, 10.5, 0.45);
            let b = lognormals(rng, 16, 6.5, 0.45);
            let before = lognormals(rng, 12, 2.0, 0.4);
            let after = before
                .iter()
                .map(|v| v * (-0.25 + 0.2 * rng.normal()).exp())
                .collect();
            vec![
                DataCol::new("Treatment B", "days", Y, 1, b),
                DataCol::new("Treatment A", "days", Y, 1, a),
                DataCol::new("Patient", "", X, 0, count(12)),
                DataCol::new("Tremor before", "mm", Y, 2, before),
                DataCol::new("Tremor after", "mm", Y, 2, after),
            ]
        }
        "kruskal-dunn" => [
            ("Coating 1", 120.0),
            ("Coating 2", 150.0),
            ("Coating 3", 260.0),
        ]
        .into_iter()
        .map(|(name, m)| DataCol::new(name, "h", Y, 0, lognormals(rng, 10, m, 0.6)))
        .collect(),
        "friedman" => {
            let level = normals(rng, 10, 0.0, 1.0);
            let mut cols = vec![DataCol::new("Judge", "", X, 0, count(10))];
            for (name, m) in [
                ("Recipe A", 6.0),
                ("Recipe B", 6.4),
                ("Recipe C", 7.6),
                ("Recipe D", 5.2),
            ] {
                let v = level
                    .iter()
                    .map(|l| (m + l + rng.normal()).round().clamp(1.0, 10.0))
                    .collect();
                cols.push(DataCol::new(name, "points", Y, 0, v));
            }
            cols
        }
        "ks-two-sample" => vec![
            DataCol::new("Mill 1", "µm", Y, 1, normals(rng, 80, 50.0, 5.0)),
            DataCol::new("Mill 2", "µm", Y, 1, normals(rng, 70, 50.5, 9.5)),
        ],
        "correlation-tests" => {
            let h = normals(rng, 40, 172.0, 9.0);
            let w = h
                .iter()
                .map(|h| -95.0 + 0.95 * h + 7.0 * rng.normal())
                .collect();
            vec![
                DataCol::new("Height", "cm", X, 1, h),
                DataCol::new("Weight", "kg", Y, 1, w),
            ]
        }
        "partial-correlation" => {
            let t = normals(rng, 40, 25.0, 3.5);
            let sales = t
                .iter()
                .map(|t| 150.0 + 14.0 * (t - 25.0) + 18.0 * rng.normal())
                .collect();
            let burn = t
                .iter()
                .map(|t| 12.0 + 1.0 * (t - 25.0) + 1.5 * rng.normal())
                .collect();
            vec![
                DataCol::new("Temperature", "°C", X, 1, t),
                DataCol::new("Ice cream sales", "cones", Y, 0, sales),
                DataCol::new("Sunburn cases", "", Y, 0, burn),
            ]
        }
        "correlation-matrix" => {
            let t = normals(rng, 60, 18.0, 6.0);
            let solar = t
                .iter()
                .map(|t| 450.0 + 25.0 * (t - 18.0) + 80.0 * rng.normal())
                .collect();
            let hum = t
                .iter()
                .map(|t| 70.0 - 1.8 * (t - 18.0) + 6.0 * rng.normal())
                .collect();
            let p = normals(rng, 60, 1013.0, 6.0);
            let wind = p
                .iter()
                .map(|p| (4.0 - 0.25 * (p - 1013.0) + 1.2 * rng.normal()).max(0.2))
                .collect();
            vec![
                DataCol::new("Temperature", "°C", Y, 1, t),
                DataCol::new("Solar radiation", "W/m²", Y, 0, solar),
                DataCol::new("Humidity", "%", Y, 0, hum),
                DataCol::new("Pressure", "hPa", Y, 1, p),
                DataCol::new("Wind speed", "m/s", Y, 1, wind),
            ]
        }
        "pca" => {
            let size = normals(rng, 50, 0.0, 1.0);
            let girth = normals(rng, 50, 0.0, 1.0);
            [
                ("Height", "cm", 172.0, 8.0, 0.0, 1.5),
                ("Arm span", "cm", 173.0, 8.5, 0.0, 2.0),
                ("Leg length", "cm", 82.0, 4.5, 0.0, 1.2),
                ("Waist", "cm", 85.0, 3.0, 8.0, 2.0),
                ("Weight", "kg", 72.0, 6.0, 9.0, 3.0),
            ]
            .into_iter()
            .map(|(name, units, m, a, b, e)| {
                let v = size
                    .iter()
                    .zip(&girth)
                    .map(|(s, g)| m + a * s + b * g + e * rng.normal())
                    .collect();
                DataCol::new(name, units, Y, 1, v)
            })
            .collect()
        }
        "k-means" => {
            let types = [
                (40.0, 15.0, 5.0, 5.0),
                (70.0, 40.0, 6.0, 6.0),
                (60.0, 80.0, 6.0, 8.0),
            ];
            let (mut fsc, mut ssc, mut kind) = (Vec::new(), Vec::new(), Vec::new());
            for i in 0..75 {
                let (mx, my, sx, sy) = types[i % 3];
                fsc.push(mx + sx * rng.normal());
                ssc.push(my + sy * rng.normal());
                kind.push((i % 3 + 1) as f64);
            }
            vec![
                DataCol::new("Forward scatter", "a.u.", Y, 1, fsc),
                DataCol::new("Side scatter", "a.u.", Y, 1, ssc),
                DataCol::new("Cell type", "", Y, 0, kind),
            ]
        }
        "roc-curve" => {
            let (mut a, mut b, mut sick) = (Vec::new(), Vec::new(), Vec::new());
            for i in 0..60 {
                let s = i % 2 == 0;
                a.push(if s {
                    28.0 + 6.0 * rng.normal()
                } else {
                    20.0 + 5.0 * rng.normal()
                });
                b.push(if s { 56.0 } else { 50.0 } + 10.0 * rng.normal());
                sick.push(f64::from(u8::from(s)));
            }
            vec![
                DataCol::new("Marker A", "ng/mL", Y, 1, a),
                DataCol::new("Marker B", "U/L", Y, 1, b),
                DataCol::new("Disease", "", Y, 0, sick),
            ]
        }
        "kaplan-meier" => {
            // R survival::aml: maintained group first.
            let weeks = [
                9.0, 13.0, 13.0, 18.0, 23.0, 28.0, 31.0, 34.0, 45.0, 48.0, 161.0, 5.0, 5.0, 8.0,
                8.0, 12.0, 16.0, 23.0, 27.0, 30.0, 33.0, 43.0, 45.0,
            ];
            let relapse = [
                1.0, 1.0, 0.0, 1.0, 1.0, 0.0, 1.0, 1.0, 0.0, 1.0, 0.0, 1.0, 1.0, 1.0, 1.0, 1.0,
                0.0, 1.0, 1.0, 1.0, 1.0, 1.0, 1.0,
            ];
            let maintained = (0..23).map(|i| f64::from(u8::from(i < 11))).collect();
            vec![
                DataCol::new("Weeks", "weeks", Y, 0, weeks.to_vec()),
                DataCol::new("Relapse", "", Y, 0, relapse.to_vec()),
                DataCol::new("Maintenance", "", Y, 0, maintained),
            ]
        }
        "xbar-r-chart" => {
            let d = (0..125)
                .map(|i| if i < 85 { 25.0 } else { 25.012 } + 0.010 * rng.normal())
                .collect();
            vec![
                DataCol::new(
                    "Subgroup",
                    "",
                    X,
                    0,
                    (0..125).map(|i| (i / 5 + 1) as f64).collect(),
                ),
                DataCol::new("Diameter", "mm", Y, 4, d),
            ]
        }
        "imr-chart" => {
            let v = (0..40)
                .map(|i| if i < 30 { 1200.0 } else { 1230.0 } + 15.0 * rng.normal())
                .collect();
            vec![
                DataCol::new("Batch", "", X, 0, count(40)),
                DataCol::new("Viscosity", "mPa·s", Y, 1, v),
            ]
        }
        "p-chart" => {
            let (mut d, mut n) = (Vec::new(), Vec::new());
            for day in 0..30 {
                let size = 180.0 + (41.0 * rng.uniform()).floor();
                let p = if (21..26).contains(&day) { 0.09 } else { 0.04 };
                let bad = (0..size as usize).filter(|_| rng.uniform() < p).count();
                d.push(bad as f64);
                n.push(size);
            }
            vec![
                DataCol::new("Day", "", X, 0, count(30)),
                DataCol::new("Defective", "", Y, 0, d),
                DataCol::new("Inspected", "", Y, 0, n),
            ]
        }
        "process-capability" => vec![
            DataCol::new("Part", "", X, 0, count(100)),
            DataCol::new("Length", "mm", Y, 3, normals(rng, 100, 50.01, 0.025)),
        ],
        _ => return None,
    })
}

/// Cells of the two-way example: (column name, mean yield in kg).
const IRRIGATION: [(&str, f64); 6] = [
    ("A, low water", 3.8),
    ("A, high water", 4.4),
    ("B, low water", 4.0),
    ("B, high water", 5.6),
    ("C, low water", 4.6),
    ("C, high water", 5.2),
];

// ---------------------------------------------------------------------------------------------
// Result formatting

fn se(e: StatsError) -> String {
    format!("Statistics failed: {e}")
}

/// A number for a table; non-finite values are shown as "–" or "±∞" and not recorded.
fn num(r: &mut Res, v: f64, digits: usize) -> String {
    if v.is_finite() {
        r.n(v, digits)
    } else if v.is_nan() {
        "–".into()
    } else if v > 0.0 {
        "∞".into()
    } else {
        "−∞".into()
    }
}

/// Whole numbers (counts, degrees of freedom) without decimals, others with `digits`
/// significant digits.
fn whole(r: &mut Res, v: f64, digits: usize) -> String {
    if v.is_finite() && v.fract() == 0.0 && v.abs() < 1e6 {
        r.d(v, 0)
    } else {
        num(r, v, digits)
    }
}

/// A p-value with two significant digits.
fn pval(r: &mut Res, p: f64) -> String {
    num(r, p, 2)
}

/// Significance stars of `p`.
fn stars(p: f64) -> &'static str {
    if p < 0.001 {
        "***"
    } else if p < 0.01 {
        "**"
    } else if p < 0.05 {
        "*"
    } else {
        "n.s."
    }
}

/// "`yes` (p = …)" if `p` < 0.05, else "`no` (p = …)".
fn reading(p: f64, yes: &str, no: &str) -> String {
    let text = if p < 0.05 { yes } else { no };
    format!("{text} (p = {}).", sig(p, 2))
}

/// The degrees of freedom of a test: "–", one value or "d1, d2".
fn df_text(r: &mut Res, df: &[f64]) -> String {
    let mut one = |d: f64| whole(r, d, 4);
    match df {
        [] => "–".into(),
        [d] => one(*d),
        [a, b, ..] => format!("{}, {}", one(*a), one(*b)),
    }
}

/// "lo … hi" of a confidence interval.
fn ci_text(r: &mut Res, ci: Option<(f64, f64)>, digits: usize) -> String {
    match ci {
        Some((lo, hi)) => format!("{} … {}", num(r, lo, digits), num(r, hi, digits)),
        None => "–".into(),
    }
}

const TEST_HEADER: [&str; 7] = [
    "Test",
    "Statistic",
    "df",
    "p-value",
    "Estimate",
    "95 % CI",
    "Effect size",
];

/// A row of [`TEST_HEADER`]: the test name, `symbol = statistic`, df, p, estimate, interval
/// and the effect size `(name, value)`.
fn test_row(
    r: &mut Res,
    name: &str,
    symbol: &str,
    t: &HypothesisTest,
    effect: Option<(&str, f64)>,
) -> Vec<String> {
    let effect = effect.or(t.effect_size.map(|d| ("d", d)));
    vec![
        name.into(),
        format!("{symbol} = {}", whole(r, t.statistic, 4)),
        df_text(r, &t.df),
        pval(r, t.p_value),
        num(r, t.estimate, 4),
        ci_text(r, t.conf_int, 4),
        match effect {
            Some((n, v)) => format!("{n} = {}", num(r, v, 2)),
            None => "–".into(),
        },
    ]
}

/// The table of plain-language readings: (test, reading).
pub(super) fn readings(r: &mut Res, rows: Vec<(&str, String)>) {
    let rows = rows
        .into_iter()
        .map(|(t, m)| vec![t.to_owned(), m])
        .collect();
    r.table("What it means", &["Test", "Reading"], rows);
}

// ---------------------------------------------------------------------------------------------
// Graph building

/// Colour of group `k`.
fn color(k: usize) -> Color {
    PALETTE[k % PALETTE.len()]
}

/// A plot of kind `kind` of column `col` of `src` as group `name`, in colour `k`.
fn group_plot(src: &str, col: &str, k: usize, name: &str, kind: PlotKind) -> Plot {
    let c = color(k);
    let mut p = Plot::new(src, "", col, k).with_kind(kind);
    p.name = name.into();
    p.line = LineStyle::solid(c, 1.0);
    p.fill = FillStyle::solid(c.with_alpha(55));
    p.symbol.fill = c.with_alpha(170);
    p.symbol.edge = c;
    p.symbol.edge_width = 0.0;
    p.symbol.size = 3.5;
    p.stat.show_mean = true;
    p
}

/// A graph of box plots (or violins) with the values as jittered points on top, one group
/// per column `(short name, group name)` of `src`.
fn groups_figure(name: &str, y: &str, src: &str, cols: &[(&str, &str)], kind: PlotKind) -> Graph {
    let mut g = figure(name, "", y);
    let l = &mut g.layers[0];
    for (k, (col, label)) in cols.iter().enumerate() {
        let mut b = group_plot(src, col, k, label, kind);
        b.stat.outliers = false;
        l.plots.push(b);
        let mut p = group_plot(src, col, k, label, PlotKind::Strip);
        p.stat.jitter = 30.0;
        p.in_legend = false;
        l.plots.push(p);
    }
    l.legend.visible = false;
    g
}

/// A significance bracket from group `a` to group `b` (1-based positions) at height `y`.
fn bracket(a: f64, b: f64, y: f64, text: &str) -> Annotation {
    let mut s = Annotation::new(
        AnnotationKind::Bracket,
        AnchorPoint::data(0, a, y),
        AnchorPoint::data(0, b, y),
    );
    s.label = AnnotationText::new(text);
    s.label.font = Font::sized(8.0);
    s.label.background.visible = false;
    s.line.width = 0.75;
    s.bracket_size = 4.0;
    s
}

/// "*** p = 0.0012" for a bracket.
fn mark(p: f64) -> String {
    format!("{} p = {}", stars(p), sig(p, 2))
}

/// Brackets for the significant pairs `(a, b, p)` (positions 1-based), stacked above `top`
/// in steps of `step`; returns the height above the last bracket.
fn brackets(g: &mut Graph, pairs: &[(usize, usize, f64)], top: f64, step: f64) -> f64 {
    let mut y = top;
    for &(a, b, p) in pairs.iter().filter(|(_, _, p)| *p < 0.05) {
        y += step;
        g.shapes
            .push(bracket(a as f64 + 1.0, b as f64 + 1.0, y, &mark(p)));
    }
    // Room for the label of the top bracket.
    y + 1.7 * step
}

/// Sets the Y range of layer 0 of `g` to `lo … hi`.
fn y_range(g: &mut Graph, lo: f64, hi: f64) {
    g.layers[0].axes.left.min = Some(lo);
    g.layers[0].axes.left.max = Some(hi);
}

/// Finite values of a column.
fn finite(v: Vec<f64>) -> Vec<f64> {
    v.into_iter().filter(|v| v.is_finite()).collect()
}

/// Smallest and largest value of several samples.
fn extent(data: &[Vec<f64>]) -> (f64, f64) {
    data.iter()
        .flatten()
        .fold((f64::INFINITY, f64::NEG_INFINITY), |(lo, hi), &v| {
            (lo.min(v), hi.max(v))
        })
}

/// Long format of groups: (values, group label of each value).
fn long<'a>(names: &[&'a str], data: &[Vec<f64>]) -> (Vec<f64>, Vec<&'a str>) {
    let mut values = Vec::new();
    let mut groups = Vec::new();
    for (name, d) in names.iter().zip(data) {
        values.extend_from_slice(d);
        groups.extend(std::iter::repeat_n(*name, d.len()));
    }
    (values, groups)
}

/// Adds a sheet with `cols` and a text column `labels` (role X) after them. Returns the sheet
/// name and the short name of the text column.
fn label_sheet(
    s: &mut Session,
    c: &Ctx,
    sheet: &str,
    (long, labels): (&str, Vec<String>),
    cols: Vec<DataCol>,
) -> OpResult<(String, String)> {
    let n = cols.len();
    let (i, name) = c.sheet(s, sheet, cols);
    let short = novaplot_io::csv::short_name(n);
    let meta = ColumnMeta {
        short_name: short.clone(),
        long_name: long.into(),
        role: ColumnRole::X,
        ..ColumnMeta::default()
    };
    s.transact("Add label column", None, |s| {
        s.project.workbooks[i]
            .columns
            .push(Column::from_text(labels).with_meta(meta));
        Ok(())
    })?;
    Ok((name, short))
}

/// Line-and-symbol profiles: one thin grey line per subject over the conditions and the mean
/// in bold, from a sheet with one row per condition. `data[k]` are the values of condition
/// `k`, one per subject.
fn profiles(
    s: &mut Session,
    c: &Ctx,
    sheet: &str,
    conditions: &[&str],
    data: &[Vec<f64>],
    (name, y): (&str, &str),
) -> OpResult<Graph> {
    let subjects = data[0].len();
    let mut cols: Vec<DataCol> = (0..subjects)
        .map(|j| {
            DataCol::exact(
                &format!("Subject {}", j + 1),
                "",
                ColumnRole::Y,
                data.iter().map(|d| d[j]).collect(),
            )
        })
        .collect();
    let means = data
        .iter()
        .map(|d| d.iter().sum::<f64>() / d.len() as f64)
        .collect();
    cols.push(DataCol::exact("Mean", "", ColumnRole::Y, means));
    let labels = conditions.iter().map(|s| (*s).to_owned()).collect();
    let (src, x) = label_sheet(s, c, sheet, ("Condition", labels), cols)?;
    let mut g = figure(name, "", y);
    let l = &mut g.layers[0];
    for j in 0..subjects {
        let col = novaplot_io::csv::short_name(j);
        let mut p = line(
            &src,
            &x,
            &col,
            GREY.with_alpha(150),
            0.75,
            "Individual subjects",
        )
        .with_kind(PlotKind::LineSymbol);
        p.symbol.size = 3.0;
        p.symbol.edge_width = 0.0;
        p.in_legend = j == 0;
        l.plots.push(p);
    }
    let mut m = line(
        &src,
        &x,
        &novaplot_io::csv::short_name(subjects),
        ORANGE,
        2.25,
        "Mean",
    )
    .with_kind(PlotKind::LineSymbol);
    m.symbol.size = 6.0;
    m.symbol.shape = SymbolShape::Diamond;
    l.plots.push(m);
    l.legend.position = LegendPosition::TopRight;
    // Room above the lines for the legend.
    let (lo, hi) = extent(data);
    y_range(&mut g, lo - 0.05 * (hi - lo), hi + 0.3 * (hi - lo));
    Ok(g)
}

// ---------------------------------------------------------------------------------------------
// The examples

/// Builds statistics example `id`; `None` if it is not one.
pub(super) fn build(s: &mut Session, c: &mut Ctx, id: &str) -> Option<OpResult<()>> {
    Some(match id {
        "descriptive-statistics" => descriptive(s, c),
        "frequency-histogram" => frequency(s, c),
        "distribution-fit" => distribution_fit(s, c),
        "normality-tests" => normality(s, c),
        "outlier-tests" => outliers(s, c),
        "cross-tabulation" => cross_tabulation(s, c),
        "t-tests" => t_tests(s, c),
        "z-tests" => z_tests(s, c),
        "variance-tests" => variance_tests(s, c),
        "proportion-tests" => proportion_tests(s, c),
        "poisson-rate" => poisson_rate(s, c),
        "one-way-anova" => one_way_anova(s, c),
        "two-way-anova" => two_way_anova(s, c),
        "repeated-measures-anova" => repeated_anova(s, c),
        "wilcoxon-mann-whitney" => rank_two(s, c),
        "kruskal-dunn" => kruskal(s, c),
        "friedman" => friedman_example(s, c),
        "ks-two-sample" => ks_two(s, c),
        "correlation-tests" => correlation_tests(s, c),
        "partial-correlation" => partial_correlation(s, c),
        "correlation-matrix" => matrix(s, c),
        "pca" | "k-means" | "roc-curve" | "kaplan-meier" => model_example(s, c, id),
        "xbar-r-chart" | "imr-chart" | "p-chart" | "process-capability" => {
            quality_example(s, c, id)
        }
        _ => return None,
    })
}

/// Table `title` of `report` with the columns `cols` (all if empty), numbers with four
/// significant digits.
pub(super) fn report_table(
    r: &mut Res,
    report: &StatReport,
    title: &str,
    cols: &[&str],
) -> OpResult<()> {
    let t = report
        .table(title)
        .ok_or_else(|| format!("The report has no table '{title}'."))?;
    let picked: Vec<&ReportColumn> = if cols.is_empty() {
        t.columns.iter().collect()
    } else {
        cols.iter()
            .filter_map(|n| t.columns.iter().find(|c| c.name == *n))
            .collect()
    };
    let len = |c: &ReportColumn| match &c.cells {
        Cells::Text(v) => v.len(),
        Cells::Numbers(v) => v.len(),
    };
    let n = picked.iter().map(|c| len(c)).max().unwrap_or(0);
    let rows = (0..n)
        .map(|i| {
            picked
                .iter()
                .map(|c| match &c.cells {
                    Cells::Text(v) => v.get(i).cloned().unwrap_or_default(),
                    Cells::Numbers(v) => v.get(i).map_or(String::new(), |&x| num(r, x, 4)),
                })
                .collect()
        })
        .collect();
    let header: Vec<&str> = picked.iter().map(|c| c.name.as_str()).collect();
    r.table(title, &header, rows);
    Ok(())
}

/// The multivariate, ROC and survival examples: the menu analysis on the columns its How-to
/// steps select, its report tables, and its graphs as the figures.
fn model_example(s: &mut Session, c: &mut Ctx, id: &str) -> OpResult<()> {
    /// Report tables to show: (title, columns; all if empty).
    type Tables = &'static [(&'static str, &'static [&'static str])];
    let (test, tables, captions): (StatTest, Tables, &[&str]) = match id {
        "pca" => (
            StatTest::Pca,
            &[
                (
                    "Eigenvalues",
                    &["Component", "Eigenvalue", "Cumulative (%)"],
                ),
                ("Loadings (eigenvectors)", &["Variable", "PC1", "PC2"]),
            ],
            &[
                "Scree plot: two large eigenvalues (size and girth), the rest is noise.",
                "Biplot: people as points, variables as arrows. The lengths point along PC1 (size), waist and weight towards PC2 (girth).",
            ],
        ),
        "k-means" => (
            StatTest::KMeans,
            &[(
                "Clusters and centroids",
                &["Cluster", "Size", "Forward scatter", "Side scatter"],
            )],
            &["The cells by k-means cluster with the centroids (crosses): the three cell types."],
        ),
        "roc-curve" => (
            StatTest::RocCompare,
            &[
                (
                    "Area under the curve",
                    &["Score", "AUC", "SE", "Youden threshold"],
                ),
                ("DeLong test", &["AUC difference", "z", "p-value"]),
            ],
            &["ROC curves with AUC ± SE; the diagonal is guessing."],
        ),
        _ => (
            StatTest::KaplanMeier,
            &[
                ("Summary", &["Group", "N", "Events", "Median"]),
                ("Tests of equal survival", &["Test", "χ²", "p-value"]),
            ],
            &["Time to relapse with (1) and without (0) maintenance; + marks censored patients."],
        ),
    };
    let (_, cols) = test.example().expect("the analysis has an example");
    let spec = TestSpec {
        book: c.book,
        test,
        input: StatInput::Columns(cols.to_vec()),
        options: StatOptions::default(),
    };
    let report = s.compute_test(&spec)?;
    let g0 = s.project.graphs.len();
    s.run_test(&spec)?;
    for (title, cols) in tables {
        report_table(&mut c.r, &report, title, cols)?;
    }
    readings(&mut c.r, vec![("Conclusion", report.conclusion.clone())]);
    // The last graphs of the tool are the figures (one per caption).
    let first = s
        .project
        .graphs
        .len()
        .saturating_sub(captions.len())
        .max(g0);
    for (g, caption) in (first..s.project.graphs.len()).zip(captions) {
        c.graphs.push(g);
        c.captions.push((*caption).to_owned());
    }
    Ok(())
}

/// The quality control examples: the chart or capability analysis of the How-to steps, its
/// report tables, and its graph as the figure.
fn quality_example(s: &mut Session, c: &mut Ctx, id: &str) -> OpResult<()> {
    /// Report tables to show: (title, columns; all if empty).
    type Tables = &'static [(&'static str, &'static [&'static str])];
    const CHART: Tables = &[
        (
            "Control limits",
            &["Chart", "Centre", "LCL", "UCL", "Signals"],
        ),
        ("Violations", &[]),
    ];
    let (test, set, tables, caption): (StatTest, &[(&str, &str)], Tables, &str) = match id {
        "xbar-r-chart" => (
            StatTest::XbarR,
            &[
                ("subgroup_size", "5"),
                ("phase_one", "17"),
                ("rules", "western_electric"),
            ],
            CHART,
            "X̄–R chart with limits from subgroups 1–17: the subgroup means (top) shift up after subgroup 17 and break the Western Electric run rules (red); the ranges (bottom) stay in control.",
        ),
        "imr-chart" => (
            StatTest::IndividualsMr,
            &[("rules", "western_electric")],
            CHART,
            "I-MR chart: the last ten batches run high and break the run rules (red).",
        ),
        "p-chart" => (
            StatTest::PChart,
            &[("rules", "western_electric")],
            CHART,
            "p chart: the limits step with the number inspected; days 22–26 stand out.",
        ),
        _ => (
            StatTest::Capability,
            &[("subgroup_size", "5"), ("lsl", "49.9"), ("usl", "50.1")],
            &[("Capability indices", &[]), ("Performance (ppm)", &[])],
            "Histogram of the lengths with the normal curves of the within (solid) and overall (dashed) sigma and the specification limits.",
        ),
    };
    let (_, cols) = test.example().expect("the analysis has an example");
    let mut options = StatOptions::default();
    for (k, v) in set {
        options.set(k, v)?;
    }
    let spec = TestSpec {
        book: c.book,
        test,
        input: StatInput::Columns(cols.to_vec()),
        options,
    };
    let report = s.compute_test(&spec)?;
    s.run_test(&spec)?;
    for (title, cols) in tables {
        report_table(&mut c.r, &report, title, cols)?;
    }
    readings(&mut c.r, vec![("Conclusion", report.conclusion.clone())]);
    c.graphs.push(s.project.graphs.len() - 1);
    c.captions.push(caption.to_owned());
    Ok(())
}

fn descriptive(s: &mut Session, c: &mut Ctx) -> OpResult<()> {
    s.column_statistics(c.book, &[0, 1, 2])?;
    let names = ["Control", "Fertiliser A", "Fertiliser B"];
    let ds: Vec<_> = (0..3)
        .map(|k| describe(&c.values(s, k), &DescribeOptions::default()))
        .collect();
    let mut rows = Vec::new();
    type Stat = fn(&novaplot_analysis::stats::Describe) -> f64;
    let stats: [(&str, Stat, usize); 12] = [
        ("Mean (g)", |d| d.mean, 4),
        ("Standard deviation (g)", |d| d.sd, 3),
        ("Standard error (g)", |d| d.se, 3),
        ("Median (g)", |d| d.median, 4),
        ("First quartile Q1 (g)", |d| d.q1, 4),
        ("Third quartile Q3 (g)", |d| d.q3, 4),
        ("Minimum (g)", |d| d.min, 4),
        ("Maximum (g)", |d| d.max, 4),
        ("Skewness", |d| d.skewness, 2),
        ("Excess kurtosis", |d| d.kurtosis, 2),
        ("Lower 95 % limit of the mean (g)", |d| d.ci_low, 4),
        ("Upper 95 % limit of the mean (g)", |d| d.ci_high, 4),
    ];
    rows.push(
        std::iter::once("N".to_owned())
            .chain(ds.iter().map(|d| c.r.i(d.n)))
            .collect(),
    );
    for (label, f, digits) in stats {
        let mut row = vec![label.to_owned()];
        for d in &ds {
            row.push(c.r.n(f(d), digits));
        }
        rows.push(row);
    }
    c.r.table(
        "Descriptive statistics (report sheet `DescStats1`)",
        &["Statistic", names[0], names[1], names[2]],
        rows,
    );
    let mut g = groups_figure(
        "Plant weights",
        "Dry weight (g)",
        &c.src,
        &[("A", names[0]), ("B", names[1]), ("C", names[2])],
        PlotKind::Box,
    );
    for (k, d) in ds.iter().enumerate() {
        g.shapes.push(callout(
            0,
            k as f64 + 1.0,
            d.mean,
            &format!("x̄ = {} g", fixed(d.mean, 2)),
            32.0,
            -26.0,
        ));
    }
    c.graph(
        s,
        g,
        "Dry weight of the plants per group: box from Q1 to Q3 with the median line, whiskers to the last value within 1.5 IQR, the mean as a diamond, and all values as points.",
    );
    Ok(())
}

fn frequency(s: &mut Session, c: &mut Ctx) -> OpResult<()> {
    let v = c.values(s, 1);
    let start = 24.94;
    let edges: Vec<f64> = (0..=12).map(|i| start + 0.01 * i as f64).collect();
    let h = histogram(
        &v,
        &HistogramOptions {
            bins: StatBins::Edges(edges),
            range: None,
        },
    )
    .map_err(se)?;
    let mut rows = Vec::new();
    for i in 0..h.counts.len() {
        rows.push(vec![
            format!("{} … {}", fixed(h.edges[i], 2), fixed(h.edges[i + 1], 2)),
            c.r.d(h.centers[i], 3),
            c.r.i(h.counts[i]),
            c.r.d(100.0 * h.relative[i], 1),
            c.r.i(h.cumulative[i]),
            c.r.d(100.0 * h.cumulative_relative[i], 1),
        ]);
    }
    c.r.table(
        "Frequency table (bins of 0.01 mm)",
        &[
            "Bin (mm)",
            "Centre (mm)",
            "Count",
            "Relative (%)",
            "Cumulative",
            "Cumulative (%)",
        ],
        rows,
    );
    let d = describe(&v, &DescribeOptions::default());
    let rows = vec![
        vec!["Values counted".into(), c.r.i(h.n)],
        vec!["Values outside the bins".into(), c.r.i(h.outside)],
        vec!["Mean (mm)".into(), c.r.d(d.mean, 4)],
        vec!["Standard deviation (mm)".into(), c.r.d(d.sd, 4)],
        vec![
            "Within the tolerance 25.00 ± 0.04 mm (%)".into(),
            c.r.d(
                100.0 * v.iter().filter(|x| (*x - 25.0).abs() <= 0.04).count() as f64
                    / v.len() as f64,
                1,
            ),
        ],
    ];
    c.r.table("Summary", &["Quantity", "Value"], rows);
    let mut g = figure("Shaft diameters", "Diameter (mm)", "Count");
    let l = &mut g.layers[0];
    let mut p = group_plot(&c.src, "B", 0, "Diameter", PlotKind::Histogram);
    p.x_column = "A".into();
    p.stat.bins = BinRule::Width;
    p.stat.bin_width = 0.01;
    p.stat.bin_start = Some(start);
    p.stat.curve = HistCurve::Normal;
    l.plots.push(p);
    l.legend.visible = false;
    l.references.push(band(
        ReferenceAxis::X,
        24.96,
        25.04,
        "tolerance ± 0.04 mm",
        GREEN,
    ));
    c.graph(
        s,
        g,
        "Histogram of the 200 shaft diameters in bins of 0.01 mm with the normal curve of the sample mean and SD; the shaded band is the tolerance 25.00 ± 0.04 mm.",
    );
    Ok(())
}

fn distribution_fit(s: &mut Session, c: &mut Ctx) -> OpResult<()> {
    let v = c.values(s, 1);
    let kinds = [
        ("Weibull", DistKind::Weibull),
        ("Gamma", DistKind::Gamma),
        ("Log-normal", DistKind::LogNormal),
        ("Normal", DistKind::Normal),
    ];
    let mut fits = Vec::new();
    for (name, kind) in kinds {
        fits.push((
            name,
            fit_distribution(&v, kind, &DistFitOptions::default()).map_err(se)?,
        ));
    }
    let mut rows = Vec::new();
    for (name, f) in &fits {
        let params = f
            .distribution
            .params()
            .iter()
            .map(|(p, x)| format!("{p} = {}", num(&mut c.r, *x, 4)))
            .collect::<Vec<_>>()
            .join(", ");
        let ks = f.ks.map_or(f64::NAN, |t| t.p_value);
        let ad = f.anderson_darling.map_or(f64::NAN, |t| t.p_value);
        rows.push(vec![
            (*name).into(),
            params,
            c.r.d(f.log_likelihood, 2),
            c.r.d(f.aic, 2),
            c.r.d(f.bic, 2),
            pval(&mut c.r, ks),
            pval(&mut c.r, ad),
        ]);
    }
    c.r.table(
        "Maximum-likelihood fits (smallest AIC and BIC fit best)",
        &[
            "Distribution",
            "Parameters",
            "ln L",
            "AIC",
            "BIC",
            "KS p",
            "AD p",
        ],
        rows,
    );
    let best = fits
        .iter()
        .min_by(|a, b| a.1.aic.total_cmp(&b.1.aic))
        .map_or("", |f| f.0);
    readings(
        &mut c.r,
        vec![(
            "Model choice",
            format!(
                "The {best} distribution has the smallest AIC; the true model is Weibull with k = 2.1 and λ = 7.5 m/s."
            ),
        )],
    );
    let x = grid(0.0, 0.1, 200);
    let mut cols = vec![DataCol::exact(
        "Wind speed",
        "m/s",
        ColumnRole::X,
        x.clone(),
    )];
    for (name, f) in fits.iter().take(3) {
        cols.push(DataCol::exact(
            &format!("{name} density"),
            "s/m",
            ColumnRole::Y,
            x.iter().map(|&x| f.distribution.pdf(x)).collect(),
        ));
    }
    let (_, sheet) = c.sheet(s, "Densities", cols);
    let mut g = figure(
        "Wind speed distribution",
        "Wind speed (m/s)",
        "Density (s/m)",
    );
    let l = &mut g.layers[0];
    let mut p = group_plot(&c.src, "B", 5, "Measured wind speeds", PlotKind::Histogram);
    p.x_column = "A".into();
    p.stat.bins = BinRule::Width;
    p.stat.bin_width = 1.0;
    p.stat.bin_start = Some(0.0);
    p.stat.normalize = HistNorm::Density;
    l.plots.push(p);
    for (k, (name, col, color)) in [
        ("Weibull fit", "B", ORANGE),
        ("Gamma fit", "C", GREEN),
        ("Log-normal fit", "D", PINK),
    ]
    .into_iter()
    .enumerate()
    {
        let mut p = line(
            &sheet,
            "A",
            col,
            color,
            if k == 0 { 2.0 } else { 1.25 },
            name,
        );
        if k > 0 {
            p.line.dash = Dash::Dash;
        }
        l.plots.push(p);
    }
    l.legend.position = LegendPosition::TopRight;
    c.graph(
        s,
        g,
        "Histogram of the wind speeds as a probability density with the fitted Weibull, gamma and log-normal densities.",
    );
    Ok(())
}

fn normality(s: &mut Session, c: &mut Ctx) -> OpResult<()> {
    let cols = StatInput::Columns(vec![0, 1]);
    menu_test(s, c.book, StatTest::Normality, cols, &[])?;
    let cols = [finite(c.values(s, 0)), finite(c.values(s, 1))];
    let mut rows = Vec::new();
    type Test = fn(&[f64]) -> Result<(f64, f64), StatsError>;
    let tests: [(&str, &str, Test); 5] = [
        ("Shapiro–Wilk", "W", |x| {
            shapiro_wilk(x, 0.05).map(|t| (t.statistic, t.p_value))
        }),
        ("Lilliefors (Kolmogorov–Smirnov)", "D", |x| {
            lilliefors(x, 0.05).map(|t| (t.statistic, t.p_value))
        }),
        ("Anderson–Darling", "A²", |x| {
            anderson_normal(x, 0.05).map(|t| (t.test.statistic, t.test.p_value))
        }),
        ("D'Agostino–Pearson", "K²", |x| {
            dagostino_pearson(x, 0.05).map(|t| (t.statistic, t.p_value))
        }),
        ("Jarque–Bera", "JB", |x| {
            jarque_bera(x, 0.05).map(|t| (t.statistic, t.p_value))
        }),
    ];
    let mut sw = [f64::NAN; 2];
    for (name, sym, f) in tests {
        let mut row = vec![name.to_owned()];
        for (k, x) in cols.iter().enumerate() {
            let (stat, p) = f(x).map_err(se)?;
            row.push(format!("{sym} = {}", num(&mut c.r, stat, 4)));
            row.push(pval(&mut c.r, p));
            if name == "Shapiro–Wilk" {
                sw[k] = p;
            }
        }
        rows.push(row);
    }
    c.r.table(
        "Normality tests (a small p-value means \"not normal\")",
        &[
            "Test",
            "Temperature: statistic",
            "p-value",
            "Reaction time: statistic",
            "p-value",
        ],
        rows,
    );
    readings(
        &mut c.r,
        vec![
            (
                "Body temperature",
                reading(sw[0], "Not normal", "Consistent with a normal distribution"),
            ),
            (
                "Reaction time",
                reading(
                    sw[1],
                    "Not normal: the reaction times are skewed to the right",
                    "Consistent with a normal distribution",
                ),
            ),
        ],
    );
    for (k, (col, name, unit, caption)) in [
        (
            "A",
            "Body temperature",
            "°C",
            "Normal QQ plot of the body temperatures: the points follow the reference line through the quartiles, as normal data do.",
        ),
        (
            "B",
            "Reaction time",
            "ms",
            "Normal QQ plot of the reaction times: the points bend away from the line at both ends, the signature of a right-skewed distribution.",
        ),
    ]
    .into_iter()
    .enumerate()
    {
        let mut g = figure(
            &format!("QQ {name}"),
            "Theoretical quantiles",
            &format!("{name} ({unit})"),
        );
        let mut p = group_plot(&c.src, col, k, name, PlotKind::Qq);
        p.symbol.size = 4.5;
        p.stat.overlay = LineStyle::solid(GREY, 1.25);
        g.layers[0].plots.push(p);
        g.layers[0].legend.visible = false;
        // Points at the data near the lower quartile; the text sits in the empty upper left.
        let d = describe(&cols[k], &DescribeOptions::default());
        g.shapes.push(callout(
            0,
            -0.67,
            d.q1,
            &format!("Shapiro–Wilk p = {}", sig(sw[k], 2)),
            -20.0,
            -110.0,
        ));
        c.graph(s, g, caption);
    }
    Ok(())
}

fn outliers(s: &mut Session, c: &mut Ctx) -> OpResult<()> {
    menu_test(
        s,
        c.book,
        StatTest::Outliers,
        StatInput::Columns(vec![1]),
        &[],
    )?;
    let v = c.values(s, 1);
    let g = grubbs(&v, GrubbsSide::TwoSided, 0.05).map_err(se)?;
    let dq = dixon_q(&v, DixonLevel::P95).map_err(se)?;
    let esd = generalized_esd(&v, 3, 0.05).map_err(se)?;
    let tf = tukey_fences(&v, 1.5, QuantileType::R7).map_err(se)?;
    let mz = modified_z_score(&v, 3.5).map_err(se)?;
    let no = |idx: &[usize]| -> String {
        if idx.is_empty() {
            "none".into()
        } else {
            idx.iter()
                .map(|i| format!("no. {}", i + 1))
                .collect::<Vec<_>>()
                .join(", ")
        }
    };
    let mz_max = mz.scores.iter().fold(0.0f64, |m, s| m.max(s.abs()));
    let rows = vec![
        vec![
            "Grubbs (two-sided, α = 0.05)".into(),
            format!("G = {}", c.r.n(g.test.statistic, 4)),
            c.r.n(g.critical, 4),
            pval(&mut c.r, g.test.p_value),
            if g.test.reject {
                format!("no. {}", g.index + 1)
            } else {
                "none".into()
            },
        ],
        vec![
            "Dixon's Q (95 %)".into(),
            format!("Q = {}", c.r.n(dq.q_high.max(dq.q_low), 4)),
            c.r.n(dq.critical, 4),
            "–".into(),
            no(&dq.outlier.into_iter().collect::<Vec<_>>()),
        ],
        vec![
            "Generalized ESD (up to 3)".into(),
            format!(
                "R₁ = {}",
                esd.steps.first().map_or("–".into(), |st| c.r.n(st.r, 4))
            ),
            esd.steps
                .first()
                .map_or("–".into(), |st| c.r.n(st.critical, 4)),
            "–".into(),
            no(&esd.outliers),
        ],
        vec![
            "Tukey's fences (1.5 IQR)".into(),
            format!("IQR = {}", c.r.n(tf.iqr, 3)),
            format!("{} … {}", c.r.n(tf.lower, 4), c.r.n(tf.upper, 4)),
            "–".into(),
            no(&tf.outliers),
        ],
        vec![
            "Modified z-score (|M| > 3.5)".into(),
            format!("max |M| = {}", c.r.n(mz_max, 3)),
            c.r.n(3.5, 2),
            "–".into(),
            no(&mz.outliers),
        ],
    ];
    c.r.table(
        "Outlier tests",
        &[
            "Test",
            "Statistic",
            "Critical value / limits",
            "p-value",
            "Outliers",
        ],
        rows,
    );
    readings(
        &mut c.r,
        vec![(
            "Grubbs",
            reading(
                g.test.p_value,
                &format!(
                    "Measurement {} ({} µg/L) is an outlier",
                    g.index + 1,
                    fixed(g.value, 2)
                ),
                "No outlier",
            ),
        )],
    );
    let mean = v.iter().sum::<f64>() / v.len() as f64;
    let mut gr = figure("Lead measurements", "Measurement no.", "Lead (µg/L)");
    let l = &mut gr.layers[0];
    l.plots
        .push(scatter(&c.src, "A", "B", BLUE, 5.0, "Measurements"));
    l.legend.visible = false;
    l.references
        .push(reference(ReferenceAxis::Y, mean, "mean", GREY));
    for (y, label) in [(tf.lower, "lower fence"), (tf.upper, "upper fence")] {
        let mut r = reference(ReferenceAxis::Y, y, label, ORANGE);
        r.line.dash = Dash::Dash;
        l.references.push(r);
    }
    gr.shapes.push(callout(
        0,
        (g.index + 1) as f64,
        g.value,
        &format!(
            "Grubbs G = {}, p = {}",
            fixed(g.test.statistic, 2),
            sig(g.test.p_value, 2)
        ),
        50.0,
        15.0,
    ));
    c.graph(
        s,
        gr,
        "The 20 lead measurements with their mean and Tukey's fences (dashed); measurement 14 lies far above the upper fence and is flagged by all tests.",
    );
    Ok(())
}

fn cross_tabulation(s: &mut Session, c: &mut Ctx) -> OpResult<()> {
    let cols = StatInput::Columns(vec![1, 2]);
    menu_test(s, c.book, StatTest::CrossTab, cols, &[])?;
    let age = c.values(s, 1);
    let mode = c.values(s, 2);
    let key = |v: &[f64]| v.iter().map(|x| *x as i64).collect::<Vec<_>>();
    let ct = crosstab(&key(&age), &key(&mode)).map_err(se)?;
    let ages = ["18–34", "35–54", "55+"];
    let modes = ["Car", "Bicycle", "Public transport"];
    let test = chi2_contingency(&ct.table(), false, 0.05).map_err(se)?;
    let v = cramers_v(&ct.table()).map_err(se)?;
    let pct = ct.percent_of_row();
    let mut rows = Vec::new();
    for (i, a) in ages.iter().enumerate() {
        let mut row = vec![(*a).to_owned()];
        for (&n, &p) in ct.counts[i].iter().zip(&pct[i]) {
            row.push(format!("{} ({} %)", c.r.i(n), c.r.d(p, 0)));
        }
        row.push(c.r.i(ct.row_totals[i]));
        rows.push(row);
    }
    let mut total = vec!["Total".to_owned()];
    for &t in ct.col_totals.iter().take(3) {
        total.push(c.r.i(t));
    }
    total.push(c.r.i(ct.total));
    rows.push(total);
    c.r.table(
        "Counts by age group and mode of transport (percent of the row)",
        &["Age group", modes[0], modes[1], modes[2], "Total"],
        rows,
    );
    let rows = vec![vec![
        "χ² test of independence".into(),
        format!("χ² = {}", c.r.n(test.test.statistic, 4)),
        whole(&mut c.r, test.df, 2),
        pval(&mut c.r, test.test.p_value),
        format!("V = {}", c.r.d(v, 3)),
    ]];
    c.r.table(
        "Test of independence",
        &["Test", "Statistic", "df", "p-value", "Cramér's V"],
        rows,
    );
    readings(
        &mut c.r,
        vec![(
            "χ² test",
            reading(
                test.test.p_value,
                "The choice of transport depends on the age group",
                "No evidence that the choice of transport depends on age",
            ),
        )],
    );
    let cols = (0..3)
        .map(|j| {
            DataCol::exact(
                modes[j],
                "people",
                ColumnRole::Y,
                (0..3).map(|i| ct.counts[i][j] as f64).collect(),
            )
        })
        .collect();
    let labels = ages.iter().map(|a| (*a).to_owned()).collect();
    let (sheet, x) = label_sheet(s, c, "Counts", ("Age group", labels), cols)?;
    let mut g = figure("Commute modes", "Age group", "People");
    let l = &mut g.layers[0];
    for (k, name) in modes.iter().enumerate() {
        let col = novaplot_io::csv::short_name(k);
        let mut p = line(&sheet, &x, &col, color(k), 0.75, name).with_kind(PlotKind::Column);
        p.fill = FillStyle::solid(color(k).with_alpha(200));
        l.plots.push(p);
    }
    l.legend.position = LegendPosition::TopLeft;
    // The middle (bicycle) bar of a group stands at the group's position.
    g.shapes.push(callout(
        0,
        1.0,
        ct.counts[0][1] as f64,
        &format!(
            "most cyclists; χ² = {}, p = {}",
            fixed(test.test.statistic, 1),
            sig(test.test.p_value, 2)
        ),
        110.0,
        -45.0,
    ));
    c.graph(
        s,
        g,
        "Number of commuters per mode of transport in each age group: the share of cyclists falls with age.",
    );
    Ok(())
}

fn t_tests(s: &mut Session, c: &mut Ctx) -> OpResult<()> {
    let cols = StatInput::Columns(vec![0, 1]);
    menu_test(s, c.book, StatTest::TTestTwo, cols, &[])?;
    let rested = finite(c.values(s, 0));
    let tired = finite(c.values(s, 1));
    let before = finite(c.values(s, 3));
    let after = finite(c.values(s, 4));
    let o = TestOptions::default();
    let one = t_test_one(&rested, 250.0, &o).map_err(se)?;
    let welch = t_test_two(&tired, &rested, 0.0, false, &o).map_err(se)?;
    let student = t_test_two(&tired, &rested, 0.0, true, &o).map_err(se)?;
    let paired = t_test_paired(&after, &before, 0.0, &o).map_err(se)?;
    let rows = vec![
        test_row(
            &mut c.r,
            "One-sample: rested against 250 ms",
            "t",
            &one,
            None,
        ),
        test_row(
            &mut c.r,
            "Welch two-sample: deprived − rested",
            "t",
            &welch,
            None,
        ),
        test_row(
            &mut c.r,
            "Student two-sample: deprived − rested",
            "t",
            &student,
            None,
        ),
        test_row(&mut c.r, "Paired: after − before diet", "t", &paired, None),
    ];
    c.r.table("t-tests (estimates in ms and mmHg)", &TEST_HEADER, rows);
    readings(
        &mut c.r,
        vec![
            (
                "One-sample",
                reading(
                    one.p_value,
                    "The mean reaction time of rested drivers differs from 250 ms",
                    "No evidence that rested drivers differ from 250 ms",
                ),
            ),
            (
                "Welch",
                reading(
                    welch.p_value,
                    &format!(
                        "Sleep-deprived drivers react {} ms slower on average",
                        fixed(welch.estimate, 0)
                    ),
                    "No evidence of a difference in reaction time",
                ),
            ),
            (
                "Paired",
                reading(
                    paired.p_value,
                    &format!(
                        "The diet lowers the blood pressure by {} mmHg on average",
                        fixed(-paired.estimate, 1)
                    ),
                    "No evidence that the diet changes the blood pressure",
                ),
            ),
        ],
    );
    let mut g = groups_figure(
        "Reaction times",
        "Reaction time (ms)",
        &c.src,
        &[("A", "Rested"), ("B", "Sleep-deprived")],
        PlotKind::Box,
    );
    let (lo, hi) = extent(&[rested, tired]);
    let top = brackets(&mut g, &[(0, 1, welch.p_value)], hi, 0.08 * (hi - lo));
    y_range(&mut g, lo - 0.05 * (hi - lo), top);
    c.graph(
        s,
        g,
        "Reaction times of rested and sleep-deprived drivers; the bracket gives the result of Welch's t-test.",
    );
    let g2 = profiles(
        s,
        c,
        "Pairs",
        &["Before diet", "After diet"],
        &[before, after],
        ("Blood pressure", "Systolic blood pressure (mmHg)"),
    )?;
    c.graph(
        s,
        g2,
        "Blood pressure of each patient before and after the diet (grey lines) and the mean (orange): most lines fall, which the paired t-test detects although the patients differ a lot.",
    );
    Ok(())
}

fn z_tests(s: &mut Session, c: &mut Ctx) -> OpResult<()> {
    let cols = StatInput::Columns(vec![0, 1]);
    menu_test(s, c.book, StatTest::ZTestTwo, cols, &[("sigma", "1.5")])?;
    let m1 = finite(c.values(s, 0));
    let m2 = finite(c.values(s, 1));
    let o = TestOptions::default();
    let one = z_test_one(&m1, 1.5, 500.0, &o).map_err(se)?;
    let two = z_test_two(&m1, &m2, 1.5, 1.5, 0.0, &o).map_err(se)?;
    let effect1 = (one.estimate - 500.0) / 1.5;
    let effect2 = two.estimate / 1.5;
    let rows = vec![
        test_row(
            &mut c.r,
            "One-sample: machine 1 against 500 mL",
            "z",
            &one,
            Some(("d", effect1)),
        ),
        test_row(
            &mut c.r,
            "Two-sample: machine 1 − machine 2",
            "z",
            &two,
            Some(("d", effect2)),
        ),
    ];
    c.r.table(
        "z-tests with σ = 1.5 mL (estimates in mL)",
        &TEST_HEADER,
        rows,
    );
    readings(
        &mut c.r,
        vec![
            (
                "One-sample",
                reading(
                    one.p_value,
                    "Machine 1 overfills: its mean differs from 500 mL",
                    "No evidence that machine 1 is off target",
                ),
            ),
            (
                "Two-sample",
                reading(
                    two.p_value,
                    "The machines fill different volumes",
                    "No evidence that the machines differ",
                ),
            ),
        ],
    );
    let mut g = groups_figure(
        "Filling volumes",
        "Volume (mL)",
        &c.src,
        &[("A", "Machine 1"), ("B", "Machine 2")],
        PlotKind::Box,
    );
    g.layers[0]
        .references
        .push(reference(ReferenceAxis::Y, 500.0, "nominal 500 mL", GREY));
    let (lo, hi) = extent(&[m1, m2]);
    let top = brackets(&mut g, &[(0, 1, two.p_value)], hi, 0.08 * (hi - lo));
    y_range(&mut g, lo - 0.05 * (hi - lo), top);
    c.graph(
        s,
        g,
        "Filling volumes of the two machines with the nominal volume; the bracket gives the result of the two-sample z-test.",
    );
    Ok(())
}

fn variance_tests(s: &mut Session, c: &mut Ctx) -> OpResult<()> {
    let cols = StatInput::Columns(vec![0, 1, 2]);
    menu_test(s, c.book, StatTest::Levene, cols, &[])?;
    let data: Vec<Vec<f64>> = (0..3).map(|k| finite(c.values(s, k))).collect();
    let o = TestOptions::default();
    let f = var_test(&data[2], &data[0], 1.0, &o).map_err(se)?;
    let chi = chisq_var_test(&data[2], 0.12 * 0.12, &o).map_err(se)?;
    let refs: Vec<&[f64]> = data.iter().map(Vec::as_slice).collect();
    let lev = levene_test(&refs, LeveneCenter::Median).map_err(se)?;
    let bart = bartlett_test(&refs).map_err(se)?;
    let rows = vec![
        test_row(&mut c.r, "F test: variance C / variance A", "F", &f, None),
        test_row(
            &mut c.r,
            "χ² test: variance C against 0.12² °C²",
            "χ²",
            &chi,
            None,
        ),
        test_row(
            &mut c.r,
            "Levene (Brown–Forsythe), A, B, C",
            "F",
            &lev,
            None,
        ),
        test_row(&mut c.r, "Bartlett, A, B, C", "K²", &bart, None),
    ];
    c.r.table(
        "Variance tests (estimates: variance ratio, variance in °C²)",
        &TEST_HEADER,
        rows,
    );
    readings(
        &mut c.r,
        vec![
            (
                "F test",
                reading(
                    f.p_value,
                    &format!(
                        "Thermometer C scatters more than A (its variance is {} times larger)",
                        fixed(f.estimate, 1)
                    ),
                    "No evidence that C scatters more than A",
                ),
            ),
            (
                "χ² test",
                reading(
                    chi.p_value,
                    "Thermometer C misses the specification of 0.12 °C",
                    "No evidence that C misses the specification",
                ),
            ),
            (
                "Levene",
                reading(
                    lev.p_value,
                    "The three thermometers differ in precision",
                    "No evidence that the precision differs",
                ),
            ),
        ],
    );
    let mut g = groups_figure(
        "Thermometers",
        "Reading (°C)",
        &c.src,
        &[
            ("A", "Thermometer A"),
            ("B", "Thermometer B"),
            ("C", "Thermometer C"),
        ],
        PlotKind::Box,
    );
    g.layers[0]
        .references
        .push(reference(ReferenceAxis::Y, 25.0, "bath 25.00 °C", GREY));
    for (k, d) in data.iter().enumerate() {
        let sd = describe(d, &DescribeOptions::default()).sd;
        g.shapes.push(callout(
            0,
            k as f64 + 1.0,
            d.iter().cloned().fold(f64::NEG_INFINITY, f64::max),
            &format!("s = {} °C", fixed(sd, 3)),
            0.0,
            -18.0,
        ));
    }
    let (lo, hi) = extent(&data);
    y_range(&mut g, lo - 0.1 * (hi - lo), hi + 0.3 * (hi - lo));
    c.graph(
        s,
        g,
        "Readings of the three thermometers in the same bath with their standard deviations: thermometer C scatters about twice as much.",
    );
    Ok(())
}

fn proportion_tests(s: &mut Session, c: &mut Ctx) -> OpResult<()> {
    let set = [("exposure", "50"), ("null_value", "0.8")];
    menu_test(
        s,
        c.book,
        StatTest::Binomial,
        StatInput::Columns(vec![1]),
        &set,
    )?;
    let a = c.values(s, 1);
    let b = c.values(s, 2);
    let xa = a.iter().sum::<f64>() as u64;
    let xb = b.iter().sum::<f64>() as u64;
    let n = 50 * a.len() as u64;
    let o = TestOptions::default();
    let exact = binom_test(xa, n, 0.8, &o).map_err(se)?;
    let one = prop_test_one(xa, n, 0.8, true, &o).map_err(se)?;
    let two = prop_test_two([xa, xb], [n, n], true, &o).map_err(se)?;
    // Cohen's h for the difference of two proportions.
    let h = |p1: f64, p2: f64| 2.0 * p1.sqrt().asin() - 2.0 * p2.sqrt().asin();
    let (pa, pb) = (xa as f64 / n as f64, xb as f64 / n as f64);
    let rows = vec![
        test_row(
            &mut c.r,
            "Exact binomial: lot A against 0.80",
            "x",
            &exact,
            Some(("h", h(pa, 0.8))),
        ),
        test_row(
            &mut c.r,
            "χ² proportion: lot A against 0.80",
            "χ²",
            &one,
            Some(("h", h(pa, 0.8))),
        ),
        test_row(
            &mut c.r,
            "χ² two proportions: A − B",
            "χ²",
            &two,
            Some(("h", h(pa, pb))),
        ),
    ];
    c.r.table(
        &format!("Proportion tests (lot A: {xa} of {n}, lot B: {xb} of {n} germinated)"),
        &TEST_HEADER,
        rows,
    );
    c.r.values.extend([xa as f64, xb as f64, n as f64]);
    readings(
        &mut c.r,
        vec![
            (
                "Exact binomial",
                reading(
                    exact.p_value,
                    &format!(
                        "Lot A germinates less than the claimed 80 % ({} %)",
                        fixed(100.0 * pa, 1)
                    ),
                    "Lot A is consistent with the claimed 80 %",
                ),
            ),
            (
                "Two proportions",
                reading(
                    two.p_value,
                    "The lots differ in germination rate",
                    "No evidence that the lots differ",
                ),
            ),
        ],
    );
    let mut g = figure("Germination", "Tray", "Germinated seeds (of 50)");
    let l = &mut g.layers[0];
    for (k, (col, name)) in [("B", "Lot A"), ("C", "Lot B")].into_iter().enumerate() {
        let mut p = line(&c.src, "A", col, color(k), 0.75, name).with_kind(PlotKind::Column);
        p.fill = FillStyle::solid(color(k).with_alpha(200));
        l.plots.push(p);
    }
    l.references
        .push(reference(ReferenceAxis::Y, 40.0, "claimed 80 %", GREY));
    l.axes.left.min = Some(0.0);
    l.axes.left.max = Some(55.0);
    l.legend.position = LegendPosition::BottomRight;
    c.graph(
        s,
        g,
        "Germinated seeds per tray of 50 for both lots, with the claimed rate of 80 % (40 seeds).",
    );
    Ok(())
}

fn poisson_rate(s: &mut Session, c: &mut Ctx) -> OpResult<()> {
    let cols = StatInput::Columns(vec![1, 2]);
    menu_test(s, c.book, StatTest::PoissonTwo, cols, &[])?;
    let l1 = c.values(s, 1);
    let l2 = c.values(s, 2);
    let (x1, x2) = (l1.iter().sum::<f64>() as u64, l2.iter().sum::<f64>() as u64);
    let days = l1.len() as f64;
    let o = TestOptions::default();
    let one = poisson_test_one(x1, days, 2.0, &o).map_err(se)?;
    let two = poisson_test_two([x1, x2], [days, days], 1.0, &o).map_err(se)?;
    let rows = vec![
        test_row(
            &mut c.r,
            "Exact Poisson: line 1 against 2 per day",
            "x",
            &one,
            None,
        ),
        test_row(&mut c.r, "Rate ratio: line 1 / line 2", "x₁", &two, None),
    ];
    c.r.table(
        &format!("Poisson tests (line 1: {x1} defects, line 2: {x2} defects in {days} days; estimates: rate per day, rate ratio)"),
        &TEST_HEADER,
        rows,
    );
    c.r.values.extend([x1 as f64, x2 as f64, days]);
    readings(
        &mut c.r,
        vec![
            (
                "Exact Poisson",
                reading(
                    one.p_value,
                    &format!(
                        "Line 1 exceeds the target of 2 defects per day ({} per day)",
                        fixed(one.estimate, 2)
                    ),
                    "No evidence that line 1 exceeds the target",
                ),
            ),
            (
                "Rate ratio",
                reading(
                    two.p_value,
                    &format!(
                        "Line 1 has {} times the defect rate of line 2",
                        fixed(two.estimate, 2)
                    ),
                    "No evidence that the lines differ",
                ),
            ),
        ],
    );
    let mut g = figure("Defects per day", "Day", "Defects");
    let l = &mut g.layers[0];
    for (k, (col, name)) in [("B", "Line 1"), ("C", "Line 2")].into_iter().enumerate() {
        let mut p = line(&c.src, "A", col, color(k), 0.5, name).with_kind(PlotKind::Column);
        p.fill = FillStyle::solid(color(k).with_alpha(200));
        p.column_width = 90.0;
        l.plots.push(p);
    }
    for (rate, label, color) in [
        (x1 as f64 / days, "mean line 1", BLUE),
        (x2 as f64 / days, "mean line 2", ORANGE),
    ] {
        let mut r = reference(ReferenceAxis::Y, rate, label, color);
        r.line.dash = Dash::Solid;
        l.references.push(r);
    }
    let mut target = reference(ReferenceAxis::Y, 2.0, "", GREY);
    target.line.dash = Dash::Dash;
    l.references.push(target);
    l.legend.position = LegendPosition::TopLeft;
    l.axes.left.max = Some(8.5);
    c.graph(
        s,
        g,
        "Defects found per day on both lines with their mean rates (solid lines) and the target of 2 defects per day (dashed grey).",
    );
    Ok(())
}

/// The ANOVA table rows of `terms` (an effect line has F and p, the residual line not).
fn anova_rows(r: &mut Res, terms: &[&novaplot_analysis::stats::AnovaTerm]) -> Vec<Vec<String>> {
    terms
        .iter()
        .map(|t| {
            let effect = t.f_value.is_finite();
            vec![
                t.source.clone(),
                whole(r, t.df, 4),
                num(r, t.ss, 4),
                num(r, t.ms, 4),
                if effect {
                    num(r, t.f_value, 4)
                } else {
                    String::new()
                },
                if effect {
                    pval(r, t.p_value)
                } else {
                    String::new()
                },
            ]
        })
        .collect()
}

const ANOVA_HEADER: [&str; 6] = [
    "Source",
    "DF",
    "Sum of squares",
    "Mean square",
    "F",
    "p-value",
];

fn one_way_anova(s: &mut Session, c: &mut Ctx) -> OpResult<()> {
    let cols = StatInput::Columns(vec![0, 1, 2, 3]);
    menu_test(s, c.book, StatTest::AnovaOneWay, cols, &[])?;
    let names = ["Control", "Nitrogen", "Phosphate", "NPK"];
    let data: Vec<Vec<f64>> = (0..4).map(|k| finite(c.values(s, k))).collect();
    let (y, groups) = long(&names, &data);
    let a = anova_one_way(&y, &groups).map_err(se)?;
    let w = anova_welch(&y, &groups).map_err(se)?;
    let refs: Vec<&[f64]> = data.iter().map(Vec::as_slice).collect();
    let lev = levene_test(&refs, LeveneCenter::Median).map_err(se)?;
    let ph = post_hoc(&y, &groups, &PostHocOptions::default()).map_err(se)?;
    let term = &a.table.terms[0];
    let eta2 = term.ss / (term.ss + a.table.residuals.ss);
    let mut rows = anova_rows(&mut c.r, &[term, &a.table.residuals]);
    rows[0][0] = "Fertiliser".into();
    rows.push(vec![
        "Total".into(),
        whole(&mut c.r, term.df + a.table.residuals.df, 4),
        num(&mut c.r, term.ss + a.table.residuals.ss, 4),
        String::new(),
        String::new(),
        String::new(),
    ]);
    let title = format!("One-way ANOVA (η² = {})", c.r.d(eta2, 3));
    c.r.table(&title, &ANOVA_HEADER, rows);
    let rows = vec![
        test_row(&mut c.r, "Welch's ANOVA", "F", &w, None),
        test_row(&mut c.r, "Levene (Brown–Forsythe)", "F", &lev, None),
    ];
    c.r.table("Unequal variances", &TEST_HEADER, rows);
    let pos = |level: &str| names.iter().position(|n| *n == level).unwrap_or(0);
    let mut rows = Vec::new();
    let mut pairs = Vec::new();
    for p in &ph.comparisons {
        rows.push(vec![
            format!("{} − {}", p.level, p.versus),
            c.r.n(p.diff, 3),
            format!("{} … {}", c.r.n(p.conf_low, 3), c.r.n(p.conf_high, 3)),
            pval(&mut c.r, p.p_value),
            stars(p.p_value).into(),
        ]);
        let (i, j) = (pos(&p.versus), pos(&p.level));
        pairs.push((i.min(j), i.max(j), p.p_value));
    }
    c.r.table(
        "Tukey's HSD: all pairs (difference in g)",
        &[
            "Pair",
            "Difference",
            "95 % simultaneous CI",
            "Adjusted p",
            "Significance",
        ],
        rows,
    );
    let sig_pairs = pairs.iter().filter(|p| p.2 < 0.05).count();
    readings(
        &mut c.r,
        vec![
            (
                "ANOVA",
                reading(
                    term.p_value,
                    "The fertilisers differ in their mean dry weight",
                    "No evidence that the fertilisers differ",
                ),
            ),
            (
                "Tukey",
                format!("{sig_pairs} of the 6 pairs differ significantly at the 5 % level."),
            ),
        ],
    );
    let mut g = groups_figure(
        "Fertiliser trial",
        "Dry weight (g)",
        &c.src,
        &[
            ("A", names[0]),
            ("B", names[1]),
            ("C", names[2]),
            ("D", names[3]),
        ],
        PlotKind::Box,
    );
    // Brackets of the significant pairs, shortest first.
    pairs.sort_by(|a, b| (a.1 - a.0).cmp(&(b.1 - b.0)).then(a.0.cmp(&b.0)));
    let (lo, hi) = extent(&data);
    let top = brackets(&mut g, &pairs, hi, 0.09 * (hi - lo));
    y_range(&mut g, lo - 0.05 * (hi - lo), top);
    c.graph(
        s,
        g,
        "Dry weight per fertiliser; the brackets mark the pairs that differ in Tukey's HSD test (* p below 0.05, ** below 0.01, *** below 0.001).",
    );
    Ok(())
}

fn two_way_anova(s: &mut Session, c: &mut Ctx) -> OpResult<()> {
    let data: Vec<Vec<f64>> = (0..6).map(|k| finite(c.values(s, k))).collect();
    let (mut y, mut fert, mut water) = (Vec::new(), Vec::new(), Vec::new());
    for (k, d) in data.iter().enumerate() {
        for &v in d {
            y.push(v);
            fert.push(["A", "B", "C"][k / 2]);
            water.push(["high", "low"][1 - k % 2]);
        }
    }
    // The menu's two-way ANOVA takes indexed data: yields with two factor columns.
    let yields = DataCol::exact("Yield", "kg", ColumnRole::Y, y.clone());
    let (long, _) = c.sheet(s, "Long", vec![yields]);
    s.transact("Add factor columns", None, |s| {
        for (k, (name, labels)) in [("Fertiliser", &fert), ("Water", &water)]
            .into_iter()
            .enumerate()
        {
            let cells = labels.iter().map(|l| (*l).to_owned()).collect::<Vec<_>>();
            let meta = ColumnMeta {
                short_name: novaplot_io::csv::short_name(k + 1),
                long_name: name.into(),
                role: ColumnRole::X,
                ..ColumnMeta::default()
            };
            s.project.workbooks[long]
                .columns
                .push(Column::from_text(cells).with_meta(meta));
        }
        Ok(())
    })?;
    let input = StatInput::Indexed {
        values: 0,
        groups: vec![1, 2],
    };
    menu_test(s, long, StatTest::AnovaTwoWay, input, &[])?;
    let t = anova_factorial(
        &y,
        &[("Fertiliser", &fert), ("Water", &water)],
        &AnovaOptions::default(),
    )
    .map_err(se)?;
    let mut terms: Vec<&novaplot_analysis::stats::AnovaTerm> = t.terms.iter().collect();
    terms.push(&t.residuals);
    let mut rows = anova_rows(&mut c.r, &terms);
    for row in &mut rows {
        row[0] = row[0].replace(':', " × ");
    }
    c.r.table(
        "Two-way ANOVA (Type III sums of squares)",
        &ANOVA_HEADER,
        rows,
    );
    let means: Vec<f64> = data
        .iter()
        .map(|d| d.iter().sum::<f64>() / d.len() as f64)
        .collect();
    let rows = (0..3)
        .map(|f| {
            vec![
                ["A", "B", "C"][f].to_owned(),
                c.r.d(means[2 * f], 2),
                c.r.d(means[2 * f + 1], 2),
                c.r.d(means[2 * f + 1] - means[2 * f], 2),
            ]
        })
        .collect();
    c.r.table(
        "Cell means (kg)",
        &["Fertiliser", "Low water", "High water", "Gain from water"],
        rows,
    );
    let p_of = |name: &str| {
        t.terms
            .iter()
            .find(|x| x.source == name)
            .map_or(f64::NAN, |x| x.p_value)
    };
    readings(
        &mut c.r,
        vec![
            (
                "Fertiliser",
                reading(
                    p_of("Fertiliser"),
                    "The fertilisers differ in yield",
                    "No evidence of a fertiliser effect",
                ),
            ),
            (
                "Water",
                reading(
                    p_of("Water"),
                    "More water increases the yield",
                    "No evidence of a water effect",
                ),
            ),
            (
                "Interaction",
                reading(
                    p_of("Fertiliser:Water"),
                    "The gain from water depends on the fertiliser",
                    "No evidence that the gain from water depends on the fertiliser",
                ),
            ),
        ],
    );
    let cols: Vec<(String, String)> = IRRIGATION
        .iter()
        .enumerate()
        .map(|(k, (name, _))| (novaplot_io::csv::short_name(k), (*name).to_owned()))
        .collect();
    let refs: Vec<(&str, &str)> = cols.iter().map(|(a, b)| (a.as_str(), b.as_str())).collect();
    let mut g = groups_figure("Yield", "Yield (kg)", &c.src, &refs, PlotKind::Box);
    for (k, p) in g.layers[0].plots.iter_mut().enumerate() {
        // Low water light, high water dark, one hue per fertiliser.
        let base = color(k / 4);
        let col = if (k / 2) % 2 == 0 {
            base.with_alpha(110)
        } else {
            base
        };
        p.line.color = base;
        p.fill = FillStyle::solid(col.with_alpha(if (k / 2) % 2 == 0 { 30 } else { 90 }));
        p.symbol.fill = col;
        p.symbol.edge = base;
    }
    c.graph(
        s,
        g,
        "Yield of the six combinations of fertiliser and irrigation (light: low water, dark: high water).",
    );
    let mcols = vec![
        DataCol::exact(
            "Low water",
            "kg",
            ColumnRole::Y,
            (0..3).map(|f| means[2 * f]).collect(),
        ),
        DataCol::exact(
            "High water",
            "kg",
            ColumnRole::Y,
            (0..3).map(|f| means[2 * f + 1]).collect(),
        ),
    ];
    let labels = ["A", "B", "C"].iter().map(|s| (*s).to_owned()).collect();
    let (sheet, x) = label_sheet(s, c, "Cell means", ("Fertiliser", labels), mcols)?;
    let mut g2 = figure("Interaction plot", "Fertiliser", "Mean yield (kg)");
    let l = &mut g2.layers[0];
    for (k, (col, name)) in [("A", "Low water"), ("B", "High water")]
        .into_iter()
        .enumerate()
    {
        let mut p = line(&sheet, &x, col, color(k), 1.75, name).with_kind(PlotKind::LineSymbol);
        p.symbol.size = 6.0;
        l.plots.push(p);
    }
    l.legend.position = LegendPosition::TopLeft;
    g2.shapes.push(callout(
        0,
        2.0,
        means[3],
        &format!("interaction p = {}", sig(p_of("Fertiliser:Water"), 2)),
        50.0,
        45.0,
    ));
    c.graph(
        s,
        g2,
        "Interaction plot of the cell means: the lines are not parallel, because fertiliser B gains much more from water than A and C.",
    );
    Ok(())
}

fn repeated_anova(s: &mut Session, c: &mut Ctx) -> OpResult<()> {
    let cols = StatInput::Columns(vec![1, 2, 3]);
    menu_test(s, c.book, StatTest::AnovaRepeated, cols, &[])?;
    let names = ["Silence", "Music", "Noise"];
    let data: Vec<Vec<f64>> = (1..4).map(|k| c.values(s, k)).collect();
    let n = data[0].len();
    let (mut y, mut subj, mut cond) = (Vec::new(), Vec::new(), Vec::new());
    for (k, d) in data.iter().enumerate() {
        for (j, &v) in d.iter().enumerate() {
            y.push(v);
            subj.push(j);
            // Prefixed so the conditions keep their order.
            cond.push(format!("{} {}", k + 1, names[k]));
        }
    }
    let rm = anova_repeated(&y, &subj, &cond).map_err(se)?;
    let mut rows = anova_rows(&mut c.r, &[&rm.effect, &rm.subjects, &rm.residuals]);
    rows[0][0] = "Condition".into();
    rows[1][0] = "Participants".into();
    rows[1][4] = String::new();
    rows[1][5] = String::new();
    rows[2][0] = "Error (condition × participant)".into();
    let eta2 = rm.effect.ss / (rm.effect.ss + rm.residuals.ss);
    let title = format!(
        "Repeated-measures ANOVA, {n} participants (partial η² = {})",
        c.r.d(eta2, 3)
    );
    c.r.table(&title, &ANOVA_HEADER, rows);
    let mut rows = Vec::new();
    if let Some(m) = rm.mauchly {
        rows.push(vec![
            "Mauchly's W".into(),
            c.r.n(m.w, 4),
            pval(&mut c.r, m.p_value),
        ]);
    }
    rows.push(vec![
        "Greenhouse–Geisser ε".into(),
        c.r.n(rm.gg_epsilon, 4),
        pval(&mut c.r, rm.p_gg),
    ]);
    rows.push(vec![
        "Huynh–Feldt ε".into(),
        c.r.n(rm.hf_epsilon, 4),
        pval(&mut c.r, rm.p_hf),
    ]);
    c.r.table(
        "Sphericity (p-value of Mauchly's test, corrected p-values of the condition effect)",
        &["Quantity", "Value", "p-value"],
        rows,
    );
    let rows = rm
        .conditions
        .iter()
        .map(|g| vec![g.level[2..].to_owned(), c.r.d(g.mean, 2), c.r.d(g.sd, 2)])
        .collect();
    c.r.table(
        "Condition means (words)",
        &["Condition", "Mean", "SD"],
        rows,
    );
    readings(
        &mut c.r,
        vec![(
            "Condition",
            reading(
                rm.effect.p_value,
                "The background condition affects how many words are recalled",
                "No evidence that the background matters",
            ),
        )],
    );
    let mut g = profiles(
        s,
        c,
        "Profiles",
        &names,
        &data,
        ("Word recall", "Words recalled (of 20)"),
    )?;
    g.shapes.push(callout(
        0,
        3.0,
        rm.conditions[2].mean,
        &format!(
            "F = {}, p = {}",
            fixed(rm.effect.f_value, 1),
            sig(rm.effect.p_value, 2)
        ),
        -70.0,
        30.0,
    ));
    c.graph(
        s,
        g,
        "Words recalled by each participant in the three conditions (grey) and the mean (orange): the levels of the participants differ a lot, but almost everyone recalls fewer words with noise.",
    );
    Ok(())
}

fn rank_two(s: &mut Session, c: &mut Ctx) -> OpResult<()> {
    let cols = StatInput::Columns(vec![1, 0]);
    menu_test(s, c.book, StatTest::MannWhitney, cols, &[])?;
    let b = finite(c.values(s, 0));
    let a = finite(c.values(s, 1));
    let before = finite(c.values(s, 3));
    let after = finite(c.values(s, 4));
    let o = RankTestOptions::default();
    let mw = mann_whitney(&a, &b, &o).map_err(se)?;
    let wx = wilcoxon_signed_rank(&after, Some(&before), &o).map_err(se)?;
    let sg = sign_test(&after, Some(&before), &o).map_err(se)?;
    let (na, nb) = (a.len() as f64, b.len() as f64);
    let rb_mw = 2.0 * mw.statistic / (na * nb) - 1.0;
    let s_total = (before.len() * (before.len() + 1)) as f64 / 2.0;
    let rb_wx = 2.0 * wx.statistic / s_total - 1.0;
    let rows = vec![
        test_row(
            &mut c.r,
            "Mann–Whitney: A − B",
            "W",
            &mw,
            Some(("r", rb_mw)),
        ),
        test_row(
            &mut c.r,
            "Wilcoxon signed-rank: after − before",
            "V",
            &wx,
            Some(("r", rb_wx)),
        ),
        test_row(&mut c.r, "Sign test: after − before", "S", &sg, None),
    ];
    c.r.table(
        "Rank tests (estimates: shift in days and mm; r = rank-biserial correlation)",
        &TEST_HEADER,
        rows,
    );
    readings(
        &mut c.r,
        vec![
            (
                "Mann–Whitney",
                reading(
                    mw.p_value,
                    "Recovery takes longer with treatment A",
                    "No evidence that the treatments differ",
                ),
            ),
            (
                "Wilcoxon",
                reading(
                    wx.p_value,
                    "The medication reduces the tremor",
                    "No evidence that the medication changes the tremor",
                ),
            ),
        ],
    );
    let mut g = groups_figure(
        "Recovery times",
        "Recovery time (days)",
        &c.src,
        &[("B", "Treatment A"), ("A", "Treatment B")],
        PlotKind::Box,
    );
    let (lo, hi) = extent(&[a, b]);
    let top = brackets(&mut g, &[(0, 1, mw.p_value)], hi, 0.08 * (hi - lo));
    y_range(&mut g, 0.0, top);
    c.graph(
        s,
        g,
        "Recovery times with treatments A and B: right-skewed with a few long recoveries, a case for the Mann–Whitney test (bracket).",
    );
    let g2 = profiles(
        s,
        c,
        "Pairs",
        &["Before", "After"],
        &[before, after],
        ("Tremor", "Tremor amplitude (mm)"),
    )?;
    c.graph(
        s,
        g2,
        "Tremor amplitude of each patient before and after the medication (grey) and the mean (orange).",
    );
    Ok(())
}

fn kruskal(s: &mut Session, c: &mut Ctx) -> OpResult<()> {
    let cols = StatInput::Columns(vec![0, 1, 2]);
    menu_test(s, c.book, StatTest::KruskalWallis, cols, &[])?;
    let names = ["Coating 1", "Coating 2", "Coating 3"];
    let data: Vec<Vec<f64>> = (0..3).map(|k| finite(c.values(s, k))).collect();
    let refs: Vec<&[f64]> = data.iter().map(Vec::as_slice).collect();
    let kw = kruskal_wallis(&refs).map_err(se)?;
    let dunn = dunn_test(&refs, PAdjust::Holm).map_err(se)?;
    let n: usize = data.iter().map(Vec::len).sum();
    let eps2 = kw.statistic / (n as f64 - 1.0);
    let rows = vec![test_row(
        &mut c.r,
        "Kruskal–Wallis",
        "H",
        &kw,
        Some(("ε²", eps2)),
    )];
    c.r.table("Kruskal–Wallis rank sum test", &TEST_HEADER, rows);
    let mut rows = Vec::new();
    let mut pairs = Vec::new();
    for d in &dunn.comparisons {
        rows.push(vec![
            format!("{} − {}", names[d.group], names[d.versus]),
            c.r.n(d.diff, 3),
            c.r.n(d.z, 3),
            pval(&mut c.r, d.p_unadjusted),
            pval(&mut c.r, d.p_value),
            stars(d.p_value).into(),
        ]);
        pairs.push((d.versus, d.group, d.p_value));
    }
    c.r.table(
        "Dunn's test (Holm-adjusted)",
        &[
            "Pair",
            "Mean rank difference",
            "z",
            "p",
            "Adjusted p",
            "Significance",
        ],
        rows,
    );
    let rows = names
        .iter()
        .zip(&dunn.mean_ranks)
        .zip(&data)
        .map(|((name, r), d)| {
            vec![
                (*name).to_owned(),
                c.r.d(*r, 2),
                c.r.n(describe(d, &DescribeOptions::default()).median, 4),
            ]
        })
        .collect();
    c.r.table("Mean ranks", &["Coating", "Mean rank", "Median (h)"], rows);
    readings(
        &mut c.r,
        vec![(
            "Kruskal–Wallis",
            reading(
                kw.p_value,
                "The coatings differ in their time to failure",
                "No evidence that the coatings differ",
            ),
        )],
    );
    let mut g = groups_figure(
        "Coatings",
        "Time to failure (h)",
        &c.src,
        &[("A", names[0]), ("B", names[1]), ("C", names[2])],
        PlotKind::Violin,
    );
    for p in g.layers[0].plots.iter_mut() {
        p.stat.cut = true;
    }
    pairs.sort_by(|a, b| (a.1 - a.0).cmp(&(b.1 - b.0)).then(a.0.cmp(&b.0)));
    let (_, hi) = extent(&data);
    let top = brackets(&mut g, &pairs, hi, 0.09 * hi);
    y_range(&mut g, 0.0, top);
    c.graph(
        s,
        g,
        "Time to failure per coating as violins (density of the values) with the values as points; brackets mark the pairs that differ in Dunn's test.",
    );
    Ok(())
}

/// Midranks of `v` (1-based, ties get the mean rank).
fn midranks(v: &[f64]) -> Vec<f64> {
    let mut order: Vec<usize> = (0..v.len()).collect();
    order.sort_by(|&a, &b| v[a].total_cmp(&v[b]));
    let mut ranks = vec![0.0; v.len()];
    let mut i = 0;
    while i < order.len() {
        let mut j = i;
        while j + 1 < order.len() && v[order[j + 1]] == v[order[i]] {
            j += 1;
        }
        let r = (i + j) as f64 / 2.0 + 1.0;
        for &k in &order[i..=j] {
            ranks[k] = r;
        }
        i = j + 1;
    }
    ranks
}

fn friedman_example(s: &mut Session, c: &mut Ctx) -> OpResult<()> {
    let cols = StatInput::Columns(vec![1, 2, 3, 4]);
    menu_test(s, c.book, StatTest::Friedman, cols, &[])?;
    let names = ["Recipe A", "Recipe B", "Recipe C", "Recipe D"];
    let data: Vec<Vec<f64>> = (1..5).map(|k| c.values(s, k)).collect();
    let judges = data[0].len();
    let blocks: Vec<Vec<f64>> = (0..judges)
        .map(|j| data.iter().map(|d| d[j]).collect())
        .collect();
    let refs: Vec<&[f64]> = blocks.iter().map(Vec::as_slice).collect();
    let fr = friedman(&refs).map_err(se)?;
    let k = names.len() as f64;
    let w = fr.statistic / (judges as f64 * (k - 1.0));
    let rows = vec![test_row(&mut c.r, "Friedman", "Q", &fr, Some(("W", w)))];
    c.r.table(
        "Friedman rank sum test (W = Kendall's W)",
        &TEST_HEADER,
        rows,
    );
    let mut mean_rank = vec![0.0; names.len()];
    for b in &blocks {
        for (m, r) in mean_rank.iter_mut().zip(midranks(b)) {
            *m += r / judges as f64;
        }
    }
    let rows = names
        .iter()
        .zip(&mean_rank)
        .zip(&data)
        .map(|((name, r), d)| {
            vec![
                (*name).to_owned(),
                c.r.d(*r, 2),
                c.r.d(d.iter().sum::<f64>() / d.len() as f64, 2),
            ]
        })
        .collect();
    c.r.table(
        "Mean rank within the judges and mean score",
        &["Recipe", "Mean rank", "Mean score"],
        rows,
    );
    readings(
        &mut c.r,
        vec![(
            "Friedman",
            reading(
                fr.p_value,
                "The judges consistently prefer some recipes",
                "No consistent preference",
            ),
        )],
    );
    let mut g = groups_figure(
        "Recipe scores",
        "Score (points)",
        &c.src,
        &[
            ("B", names[0]),
            ("C", names[1]),
            ("D", names[2]),
            ("E", names[3]),
        ],
        PlotKind::Box,
    );
    y_range(&mut g, 0.0, 11.5);
    g.shapes.push(callout(
        0,
        3.0,
        10.0,
        &format!(
            "Friedman Q = {}, p = {}",
            fixed(fr.statistic, 1),
            sig(fr.p_value, 2)
        ),
        -60.0,
        -8.0,
    ));
    c.graph(
        s,
        g,
        "Scores of the four recipes by the ten judges (whole points, so the points overlap): recipe C scores best, recipe D worst.",
    );
    Ok(())
}

fn ks_two(s: &mut Session, c: &mut Ctx) -> OpResult<()> {
    menu_test(
        s,
        c.book,
        StatTest::KsTwo,
        StatInput::Columns(vec![0, 1]),
        &[],
    )?;
    let m1 = finite(c.values(s, 0));
    let m2 = finite(c.values(s, 1));
    let o = RankTestOptions::default();
    let ks = ks_test_two(&m1, &m2, &o).map_err(se)?;
    let mw = mann_whitney(&m1, &m2, &o).map_err(se)?;
    let welch = t_test_two(&m1, &m2, 0.0, false, &TestOptions::default()).map_err(se)?;
    let rows = vec![
        test_row(&mut c.r, "Kolmogorov–Smirnov", "D", &ks, None),
        test_row(&mut c.r, "Mann–Whitney (for comparison)", "W", &mw, None),
        test_row(&mut c.r, "Welch t-test (for comparison)", "t", &welch, None),
    ];
    c.r.table(
        "Two-sample tests: mill 1 against mill 2",
        &TEST_HEADER,
        rows,
    );
    readings(
        &mut c.r,
        vec![
            (
                "Kolmogorov–Smirnov",
                reading(
                    ks.p_value,
                    "The size distributions differ",
                    "No evidence that the distributions differ",
                ),
            ),
            (
                "Welch",
                reading(
                    welch.p_value,
                    "The means differ",
                    "The means do not differ: only the KS test sees the different spread",
                ),
            ),
        ],
    );
    // Where the ECDFs are farthest apart.
    let ecdf = |v: &[f64], x: f64| v.iter().filter(|&&y| y <= x).count() as f64 / v.len() as f64;
    let at = m1
        .iter()
        .chain(&m2)
        .copied()
        .max_by(|&a, &b| {
            (ecdf(&m1, a) - ecdf(&m2, a))
                .abs()
                .total_cmp(&(ecdf(&m1, b) - ecdf(&m2, b)).abs())
        })
        .unwrap_or(50.0);
    c.r.values.push(at);
    let mut g = figure(
        "Particle sizes",
        "Particle size (µm)",
        "Cumulative probability",
    );
    let l = &mut g.layers[0];
    for (k, (col, name)) in [("A", "Mill 1"), ("B", "Mill 2")].into_iter().enumerate() {
        let mut p = group_plot(&c.src, col, k, name, PlotKind::Ecdf);
        p.line.width = 1.75;
        l.plots.push(p);
    }
    l.legend.position = LegendPosition::TopLeft;
    g.shapes.push(Annotation::dimension(
        0,
        (at, ecdf(&m1, at)),
        (at, ecdf(&m2, at)),
    ));
    if let Some(d) = g.shapes.last_mut() {
        d.label.text = format!("D = {}", fixed(ks.statistic, 3));
        d.line.width = 0.75;
        d.head_size = 5.0;
    }
    c.graph(
        s,
        g,
        "Empirical distribution functions of the particle sizes of both mills; the dimension line marks the largest distance D, the statistic of the Kolmogorov–Smirnov test.",
    );
    Ok(())
}

fn correlation_tests(s: &mut Session, c: &mut Ctx) -> OpResult<()> {
    let cols = StatInput::Columns(vec![0, 1]);
    menu_test(s, c.book, StatTest::Correlation, cols, &[])?;
    let (h, w) = (c.values(s, 0), c.values(s, 1));
    let o = CorOptions::default();
    let p = cor_test(&h, &w, CorMethod::Pearson, &o).map_err(se)?;
    let sp = cor_test(&h, &w, CorMethod::Spearman, &o).map_err(se)?;
    let k = cor_test(&h, &w, CorMethod::Kendall, &o).map_err(se)?;
    let rows = vec![
        test_row(
            &mut c.r,
            "Pearson's r",
            "t",
            &p,
            Some(("r²", p.estimate * p.estimate)),
        ),
        test_row(&mut c.r, "Spearman's ρ", "S", &sp, None),
        test_row(&mut c.r, "Kendall's τ", "z", &k, None),
    ];
    c.r.table(
        "Correlation of height and weight (estimate: coefficient)",
        &TEST_HEADER,
        rows,
    );
    readings(
        &mut c.r,
        vec![(
            "Pearson",
            reading(
                p.p_value,
                &format!(
                    "Taller people are heavier; height explains {} % of the variance of the weight",
                    fixed(100.0 * p.estimate * p.estimate, 0)
                ),
                "No evidence of a relation",
            ),
        )],
    );
    let reg = regress(&Design::linear(&h, true), &w, &RegressionOptions::default())
        .map_err(|e| format!("Regression failed: {e}"))?;
    let gx = grid(150.0, 0.5, 90);
    let cols = band_columns(&reg, &Design::linear(&gx, true), gx, "kg");
    let (_, fit) = c.sheet(s, "Fit", cols);
    let mut g = figure("Height and weight", "Height (cm)", "Weight (kg)");
    g.layers[0]
        .plots
        .push(scatter(&c.src, "A", "B", BLUE, 4.5, "Adults"));
    band_plots(&mut g, &fit);
    g.layers[0].legend.position = LegendPosition::TopLeft;
    g.shapes.push(callout(
        0,
        185.0,
        reg.coefficients[0] + 185.0 * reg.coefficients[1],
        &format!("r = {}, p = {}", fixed(p.estimate, 3), sig(p.p_value, 2)),
        25.0,
        40.0,
    ));
    c.graph(
        s,
        g,
        "Weight against height with the regression line and its 95 % confidence and prediction bands.",
    );
    Ok(())
}

/// Residuals of `y` after a straight-line regression on `x`.
fn residuals(x: &[f64], y: &[f64]) -> OpResult<Vec<f64>> {
    Ok(
        regress(&Design::linear(x, true), y, &RegressionOptions::default())
            .map_err(|e| format!("Regression failed: {e}"))?
            .residuals,
    )
}

fn partial_correlation(s: &mut Session, c: &mut Ctx) -> OpResult<()> {
    let cols = StatInput::Columns(vec![1, 2, 0]);
    menu_test(s, c.book, StatTest::PartialCorrelation, cols, &[])?;
    let (t, ice, sun) = (c.values(s, 0), c.values(s, 1), c.values(s, 2));
    let o = CorOptions::default();
    let raw = cor_test(&ice, &sun, CorMethod::Pearson, &o).map_err(se)?;
    let part = partial_cor_test(&ice, &sun, &[&t], CorMethod::Pearson, &o).map_err(se)?;
    let ti = cor_test(&t, &ice, CorMethod::Pearson, &o).map_err(se)?;
    let ts = cor_test(&t, &sun, CorMethod::Pearson, &o).map_err(se)?;
    let rows = vec![
        test_row(&mut c.r, "Ice cream and sunburn", "t", &raw, None),
        test_row(
            &mut c.r,
            "Ice cream and sunburn, temperature removed",
            "t",
            &part,
            None,
        ),
        test_row(&mut c.r, "Temperature and ice cream", "t", &ti, None),
        test_row(&mut c.r, "Temperature and sunburn", "t", &ts, None),
    ];
    c.r.table(
        "Pearson and partial correlations (estimate: r)",
        &TEST_HEADER,
        rows,
    );
    readings(
        &mut c.r,
        vec![
            (
                "Ice cream and sunburn",
                reading(raw.p_value, "Strongly correlated", "Not correlated"),
            ),
            (
                "Partial",
                reading(
                    part.p_value,
                    "Still correlated when temperature is controlled",
                    "No correlation left once temperature is controlled: the relation is spurious",
                ),
            ),
        ],
    );
    let mut g = figure(
        "Ice cream and sunburn",
        "Ice cream sales (cones)",
        "Sunburn cases",
    );
    g.layers[0]
        .plots
        .push(scatter(&c.src, "B", "C", ORANGE, 5.0, "Days"));
    g.layers[0].legend.visible = false;
    g.shapes.push(callout(
        0,
        ice.iter().cloned().fold(f64::NEG_INFINITY, f64::max),
        sun[argmax(&ice)],
        &format!("r = {}", fixed(raw.estimate, 2)),
        -50.0,
        30.0,
    ));
    c.graph(
        s,
        g,
        "Sunburn cases against ice cream sales: a strong correlation, although neither causes the other.",
    );
    let ri = residuals(&t, &ice)?;
    let rs = residuals(&t, &sun)?;
    let col = c.append(
        s,
        vec![
            DataCol::exact("Ice cream residual", "cones", ColumnRole::Y, ri),
            DataCol::exact("Sunburn residual", "", ColumnRole::Y, rs),
        ],
    )?;
    let next = novaplot_io::csv::short_name(4);
    let mut g2 = figure(
        "Residuals",
        "Ice cream sales, temperature removed (cones)",
        "Sunburn cases, temperature removed",
    );
    g2.layers[0]
        .plots
        .push(scatter(&c.src, &col, &next, GREEN, 5.0, "Residuals"));
    g2.layers[0].legend.visible = false;
    for axis in [ReferenceAxis::X, ReferenceAxis::Y] {
        g2.layers[0].references.push(reference(axis, 0.0, "", GREY));
    }
    g2.shapes.push(callout(
        0,
        0.0,
        0.0,
        &format!("partial r = {}", fixed(part.estimate, 2)),
        60.0,
        -40.0,
    ));
    let left = if part.p_value < 0.05 {
        "only a weak relation is left"
    } else {
        "no relation is left"
    };
    c.graph(
        s,
        g2,
        &format!("The same data after removing the effect of temperature from both variables (residuals of a regression on temperature): {left}; the partial correlation is their correlation."),
    );
    Ok(())
}

fn matrix(s: &mut Session, c: &mut Ctx) -> OpResult<()> {
    let cols = StatInput::Columns((0..5).collect());
    menu_test(s, c.book, StatTest::Correlation, cols, &[])?;
    let names = [
        "Temperature",
        "Solar radiation",
        "Humidity",
        "Pressure",
        "Wind speed",
    ];
    let data: Vec<Vec<f64>> = (0..5).map(|k| c.values(s, k)).collect();
    let refs: Vec<&[f64]> = data.iter().map(Vec::as_slice).collect();
    let m = correlation_matrix(&refs, CorMethod::Pearson, NanPolicy::Pairwise);
    let k = names.len();
    let mut rows = Vec::new();
    for (i, name) in names.iter().enumerate() {
        let mut row = vec![(*name).to_owned()];
        for j in 0..k {
            row.push(if i == j {
                "1".into()
            } else {
                let p = m.p_value[i][j];
                let st = if p < 0.05 { stars(p) } else { "" };
                format!("{}{st}", c.r.d(m.r[i][j], 2))
            });
        }
        rows.push(row);
    }
    let mut header = vec!["Variable"];
    header.extend(["Temp.", "Solar", "Humidity", "Pressure", "Wind"]);
    c.r.table(
        "Pearson correlation matrix (* p below 0.05, ** below 0.01, *** below 0.001)",
        &header,
        rows,
    );
    let strongest = (0..k)
        .flat_map(|i| (i + 1..k).map(move |j| (i, j)))
        .max_by(|a, b| m.r[a.0][a.1].abs().total_cmp(&m.r[b.0][b.1].abs()))
        .unwrap_or((0, 1));
    let (i, j) = strongest;
    readings(
        &mut c.r,
        vec![(
            "Strongest pair",
            reading(
                m.p_value[i][j],
                &format!(
                    "{} and {} are most closely related (r = {})",
                    names[i],
                    names[j].to_lowercase(),
                    fixed(m.r[i][j], 2)
                ),
                "No significant pair",
            ),
        )],
    );
    let (mut xs, mut ys, mut zs, mut labels) = (Vec::new(), Vec::new(), Vec::new(), Vec::new());
    for (i, name) in names.iter().enumerate() {
        for (j, &r) in m.r[i].iter().enumerate().take(k) {
            xs.push((j + 1) as f64);
            ys.push((k - i) as f64);
            zs.push(r);
            labels.push(if i == j {
                name.replace(' ', "\n")
            } else {
                fixed(r, 2)
            });
        }
    }
    let cols = vec![
        DataCol::exact("Column", "", ColumnRole::X, xs),
        DataCol::exact("Row", "", ColumnRole::Y, ys),
        DataCol::exact("r", "", ColumnRole::Z, zs),
    ];
    let (sheet, label) = label_sheet(s, c, "Matrix", ("Label", labels), cols)?;
    let mut g = figure("Correlation matrix", "", "");
    g.page.width = 160.0;
    g.page.height = 110.0;
    let l = &mut g.layers[0];
    (l.left, l.top, l.width, l.height) = (4.0, 4.0, 80.0, 92.0);
    let mut heat = Plot::new(&sheet, "A", "B", 0).with_kind(PlotKind::Heatmap);
    heat.z_column = "C".into();
    heat.name = "Pearson r".into();
    heat.modifiers.colormap = ColorMap::Coolwarm;
    heat.modifiers.color_min = Some(-1.0);
    heat.modifiers.color_max = Some(1.0);
    l.plots.push(heat);
    let mut text = scatter(&sheet, "A", "B", BLACK, 0.0, "labels");
    text.symbol.size = 0.0;
    text.in_legend = false;
    text.labels.visible = true;
    text.labels.column = label;
    text.labels.position = LabelPosition::Center;
    text.labels.offset = 0.0;
    text.labels.font = Font::sized(8.0);
    l.plots.push(text);
    l.legend.visible = false;
    for axis in [&mut l.axes.bottom, &mut l.axes.left] {
        axis.labels.visible = false;
        axis.title.visible = false;
    }
    c.graph(
        s,
        g,
        "Correlation matrix of the weather variables as a heatmap with the coefficients written in the cells; the diagonal names the variables.",
    );
    Ok(())
}
