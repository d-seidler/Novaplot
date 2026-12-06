//! Multivariate, ROC and survival analyses of the Statistics menu (WP-702): principal
//! components, k-means and hierarchical clustering, linear discriminant analysis, ROC curves
//! with DeLong's test, and Kaplan–Meier curves with the log-rank and Peto–Peto tests.
//!
//! [`compute`] turns the library result into the [`StatReport`] that
//! [`Session::run_test`] writes as the report sheet, and an [`Extra`]: what else the analysis
//! adds in the same undo step — a data sheet for its graphs (`PCAScores1`, `Dendrogram1`,
//! `ROCCurve1`, `SurvivalCurve1`), a cluster column at the end of the source sheet, and its
//! graphs. Graphs draw from these sheets, so they follow later edits like any other plot.
//!
//! # Input (raw columns, in order)
//!
//! - PCA, k-means, hierarchical clustering: the variables; rows with a missing value are
//!   left out.
//! - LDA: the variables, then the class column (text or numbers).
//! - ROC: one or more score columns (higher = positive), then the class label column.
//! - Kaplan–Meier: time, event (non-zero = event, 0 = censored), optionally a group column.

use novaplot_analysis::multivariate::{
    HclustOptions, KMeansOptions, LdaOptions, PcaMatrix, PcaOptions, hclust, kmeans, lda, pca,
};
use novaplot_analysis::stats::{
    KaplanMeier, KmOptions, Roc, RocOptions, SurvivalWeight, kaplan_meier, kaplan_meier_groups,
    log_rank_test, roc, roc_test_delong,
};
use novaplot_core::Color;
use novaplot_data::{Column, ColumnMeta, ColumnRole};
use novaplot_plot::{
    AnchorPoint, Annotation, AnnotationKind, AnnotationText, Dash, Graph, LabelPosition,
    LegendPosition, LineStyle, NewLayer, Plot, PlotKind, ReferenceLine, SymbolShape,
};

use crate::signal_ops::data_column;
use crate::stat_tests::{
    DISTANCES, LINKAGES, Level, ReportTable, StatOptions, StatReport, StatTest, common_unit,
    factor, fmt, labels, level_order, name_of, numeric, p_text, se, verdict,
};
use crate::{GroupBy, OpResult, PlotRequest, PlotSelection, PlotTarget, Session, Workbook};

/// A report with what the analysis adds besides the report sheet.
pub(crate) struct Model {
    /// The report (the report sheet).
    pub report: StatReport,
    /// Data sheet, cluster column and graphs.
    pub extra: Extra,
}

impl Model {
    /// A model that only writes its report.
    pub(crate) fn report_only(report: StatReport) -> Self {
        Self {
            report,
            extra: Extra::default(),
        }
    }
}

/// Which sheet a planned plot reads.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Src {
    /// The report sheet.
    Report,
    /// The data sheet of the analysis.
    Data,
}

/// A graph to add: plots with the sheet they read, axis titles, ranges, reference lines and
/// drawn shapes, and panels stacked below it.
#[derive(Default)]
pub(crate) struct GraphPlan {
    pub title: String,
    pub x_title: String,
    pub y_title: String,
    pub plots: Vec<(Src, Plot)>,
    pub shapes: Vec<Annotation>,
    pub references: Vec<ReferenceLine>,
    pub x_range: Option<(f64, f64)>,
    pub y_range: Option<(f64, f64)>,
    pub legend: Option<LegendPosition>,
    /// Panels below the first one, sharing its X axis (their title, shapes and legend
    /// position are not used).
    pub panels: Vec<GraphPlan>,
}

/// A column added at the end of the source sheet (cluster numbers).
pub(crate) struct ClusterColumn {
    long: String,
    comment: String,
    values: Vec<f64>,
}

impl ClusterColumn {
    /// The column (a group column) with short name `short`.
    pub(crate) fn into_column(self, short: &str) -> Column {
        Column::from_f64(self.values).with_meta(ColumnMeta {
            short_name: short.to_owned(),
            long_name: self.long,
            comments: self.comment,
            role: ColumnRole::Group,
            ..ColumnMeta::default()
        })
    }
}

/// A scatter of two source columns grouped by the new cluster column, with overlays.
pub(crate) struct GroupedScatter {
    x: usize,
    y: usize,
    x_title: String,
    y_title: String,
    overlay: Vec<(Src, Plot)>,
}

/// What an analysis adds besides its report sheet.
#[derive(Default)]
pub(crate) struct Extra {
    pub data: Option<(&'static str, Vec<Column>)>,
    pub cluster: Option<ClusterColumn>,
    pub grouped: Option<GroupedScatter>,
    pub graphs: Vec<GraphPlan>,
}

/// Runs analysis `test` (multivariate, ROC or survival) on columns `cols` of `wb`.
pub(crate) fn compute(
    wb: &Workbook,
    test: StatTest,
    cols: &[usize],
    o: &StatOptions,
) -> OpResult<Model> {
    if cols.is_empty() {
        return Err("Select the data columns first.".into());
    }
    match test {
        StatTest::Pca => pca_model(wb, cols, o),
        StatTest::KMeans => kmeans_model(wb, cols, o),
        StatTest::HierarchicalCluster => hclust_model(wb, cols, o),
        StatTest::Lda => lda_model(wb, cols),
        StatTest::Roc | StatTest::RocCompare => roc_model(wb, test, cols, o),
        StatTest::KaplanMeier => survival_model(wb, cols, o),
        other => Err(format!("{} is not a multivariate analysis.", other.label())),
    }
}

impl Session {
    /// Adds the graphs of an analysis whose report and data sheets are `report_name` and
    /// `data_name`: the scatter of source sheet `book` grouped by its cluster column `cluster`
    /// (if both are given) and the planned graphs.
    pub(crate) fn add_model_graphs(
        &mut self,
        book: usize,
        report_name: &str,
        data_name: &str,
        cluster: Option<&str>,
        grouped: Option<GroupedScatter>,
        graphs: Vec<GraphPlan>,
    ) -> OpResult<()> {
        let resolve = |src: Src| match src {
            Src::Report => report_name.to_owned(),
            Src::Data => data_name.to_owned(),
        };
        if let (Some(short), Some(gs)) = (cluster, grouped) {
            let placed = self.plot_grouped(
                &[PlotSelection::with_x(book, Some(gs.x), &[gs.y])],
                &PlotRequest::new(PlotKind::Scatter, PlotTarget::NewGraph),
                &GroupBy::column(short),
            )?;
            let g = placed.graph;
            self.transact("Style graph", None, |s| {
                let l = &mut s.project.graphs[g].layers[0];
                l.axes.bottom.title.text = gs.x_title;
                l.axes.left.title.text = gs.y_title;
                for (src, mut p) in gs.overlay {
                    p.source = resolve(src);
                    l.plots.push(p);
                }
                Ok(())
            })?;
        }
        self.add_planned_graphs(report_name, data_name, graphs);
        Ok(())
    }

    /// Adds the planned graphs of an analysis, reading report sheet `report_name` and data
    /// sheet `data_name`.
    pub(crate) fn add_planned_graphs(
        &mut self,
        report_name: &str,
        data_name: &str,
        graphs: Vec<GraphPlan>,
    ) {
        let resolve = |src: Src| match src {
            Src::Report => report_name.to_owned(),
            Src::Data => data_name.to_owned(),
        };
        for plan in graphs {
            let mut g = Graph {
                name: self.project.unique_graph_name(),
                ..Graph::default()
            };
            // Hidden like the titles of other new graphs; the inspector switches it on.
            g.title.text = plan.title;
            g.title.visible = false;
            let l = &mut g.layers[0];
            l.axes.bottom.title.text = plan.x_title;
            l.axes.left.title.text = plan.y_title;
            if let Some((lo, hi)) = plan.x_range {
                (l.axes.bottom.min, l.axes.bottom.max) = (Some(lo), Some(hi));
            }
            if let Some((lo, hi)) = plan.y_range {
                (l.axes.left.min, l.axes.left.max) = (Some(lo), Some(hi));
            }
            match plan.legend {
                Some(p) => l.legend.position = p,
                None => l.legend.visible = false,
            }
            for (src, mut p) in plan.plots {
                p.source = resolve(src);
                l.plots.push(p);
            }
            l.references = plan.references;
            for panel in plan.panels {
                let li = g
                    .add_layer(NewLayer::PanelBelow)
                    .expect("a panel can be added");
                let l = &mut g.layers[li];
                l.axes.bottom.title.text = panel.x_title;
                l.axes.left.title.text = panel.y_title;
                if let Some((lo, hi)) = panel.y_range {
                    (l.axes.left.min, l.axes.left.max) = (Some(lo), Some(hi));
                }
                for (src, mut p) in panel.plots {
                    p.source = resolve(src);
                    l.plots.push(p);
                }
                l.references = panel.references;
            }
            g.shapes = plan.shapes;
            self.add_graph(g);
        }
    }
}

// ---------------------------------------------------------------------------------------------
// Helpers

/// The numbers of columns `cols` (padded with NaN to equal length) and their names.
fn variables(wb: &Workbook, cols: &[usize]) -> OpResult<(Vec<String>, Vec<Vec<f64>>)> {
    let mut data = cols
        .iter()
        .map(|&c| numeric(wb, c))
        .collect::<OpResult<Vec<_>>>()?;
    let n = data.iter().map(Vec::len).max().unwrap_or(0);
    for d in &mut data {
        d.resize(n, f64::NAN);
    }
    Ok((cols.iter().map(|&c| name_of(wb, c)).collect(), data))
}

fn refs(data: &[Vec<f64>]) -> Vec<&[f64]> {
    data.iter().map(Vec::as_slice).collect()
}

/// Short name of column `index` of table `table` in the report sheet (the tables are
/// written side by side, see [`crate::stat_tests::tables_to_columns`]).
fn report_short(report: &StatReport, table: &str, index: usize) -> String {
    let mut i = 0;
    for t in &report.tables {
        if t.title == table {
            return novaplot_io::csv::short_name(i + index);
        }
        i += t.columns.len();
    }
    unreachable!("the report has table {table}")
}

/// A plot of `y` against `x` in palette colour `k`, named `name`.
fn plot(x: &str, y: &str, k: usize, name: &str, kind: PlotKind) -> Plot {
    let mut p = Plot::new("", x, y, k).with_kind(kind);
    p.name = name.into();
    p
}

/// A percentage in worksheet number format.
fn pct(v: f64) -> String {
    fmt(100.0 * v)
}

fn column_names(n: usize, name: &str) -> Vec<String> {
    (1..=n).map(|k| format!("{name}{k}")).collect()
}

// ---------------------------------------------------------------------------------------------
// PCA

const EIGEN: &str = "Eigenvalues";
const LOADINGS: &str = "Loadings (eigenvectors)";

fn pca_model(wb: &Workbook, cols: &[usize], o: &StatOptions) -> OpResult<Model> {
    if cols.len() < 2 {
        return Err(format!(
            "The PCA needs two or more columns (variables), got {}.",
            cols.len()
        ));
    }
    let (names, data) = variables(wb, cols)?;
    let r = pca(
        &refs(&data),
        &PcaOptions {
            matrix: o.pca_matrix,
        },
    )
    .map_err(se)?;
    let p = names.len();
    let pcs = column_names(p, "PC");
    let mut ev = ReportTable::new(EIGEN);
    ev.text("Component", pcs.clone())
        .num("Number", (1..=p).map(|k| k as f64))
        .num("Eigenvalue", r.eigenvalues.clone())
        .num("SD", r.sdev.clone())
        .num("Variance (%)", r.explained.iter().map(|v| 100.0 * v))
        .num("Cumulative (%)", r.cumulative.iter().map(|v| 100.0 * v));
    let mut ld = ReportTable::new(LOADINGS);
    ld.text("Variable", names.clone());
    for (k, pc) in pcs.iter().enumerate() {
        ld.num(pc, r.loadings[k].clone());
    }
    let k80 = r
        .cumulative
        .iter()
        .position(|&c| c >= 0.8 - 1e-12)
        .map_or(p, |k| k + 1);
    let what = match o.pca_matrix {
        PcaMatrix::Correlation => "variance of the standardised variables",
        PcaMatrix::Covariance => "total variance",
    };
    let conclusion = format!(
        "PC1 explains {} % and PC1 and PC2 together {} % of the {what}; {k80} component(s) \
         explain at least 80 % ({} observations).",
        pct(r.explained[0]),
        pct(r.cumulative[1]),
        r.n
    );
    let mut scores = vec![data_column(
        0,
        "Row",
        "",
        ColumnRole::X,
        "row of the source sheet",
        r.rows.iter().map(|&i| (i + 1) as f64).collect(),
    )];
    for (k, pc) in pcs.iter().enumerate() {
        scores.push(data_column(
            k + 1,
            pc,
            if o.pca_matrix == PcaMatrix::Covariance {
                common_unit(wb, cols)
            } else {
                ""
            },
            ColumnRole::Y,
            "component score",
            r.scores[k].clone(),
        ));
    }
    let report = StatReport {
        test: StatTest::Pca,
        tables: vec![ev, ld],
        conclusion,
    };

    let mut scree = plot(
        &report_short(&report, EIGEN, 1),
        &report_short(&report, EIGEN, 2),
        0,
        "Eigenvalue",
        PlotKind::LineSymbol,
    );
    scree.symbol.size = 6.0;
    let scree = GraphPlan {
        title: "Scree plot".into(),
        x_title: "Component".into(),
        y_title: "Eigenvalue".into(),
        plots: vec![(Src::Report, scree)],
        ..GraphPlan::default()
    };

    // Biplot: raw scores and the loadings stretched to 90 % of the score range, per axis
    // (PC2 usually spreads less than PC1, so one factor for both let steep arrows leave the
    // plot). Each variable's name sits just beyond its arrow tip, nudged apart where names
    // would collide; the axis ranges include points, tips and names.
    let b = r.biplot(0, 1, 0.0);
    let reach = |k: usize| b.points.iter().map(|q| q[k].abs()).fold(0.0, f64::max);
    let longest = |k: usize| b.arrows.iter().map(|a| a[k].abs()).fold(0.0, f64::max);
    let fit = |k: usize| {
        let (r, l) = (reach(k), longest(k));
        if r > 0.0 && l > 0.0 {
            r / l
        } else {
            f64::INFINITY
        }
    };
    let stretch = match 0.9 * fit(0).min(fit(1)) {
        s if s.is_finite() && s > 0.0 => s,
        _ => 1.0,
    };
    let mut points = plot(
        &novaplot_io::csv::short_name(1),
        &novaplot_io::csv::short_name(2),
        0,
        "Scores",
        PlotKind::Scatter,
    );
    points.symbol.size = 4.0;
    let tips: Vec<[f64; 2]> = b
        .arrows
        .iter()
        .map(|a| [stretch * a[0], stretch * a[1]])
        .collect();
    let (span_x, span_y) = (2.0 * reach(0).max(1e-12), 2.0 * reach(1).max(1e-12));
    let labels = biplot_labels(&tips, &names, span_x, span_y);
    let orange = Color::rgb(0xd5, 0x5e, 0x00);
    let mut shapes: Vec<Annotation> = tips
        .iter()
        .map(|t| {
            let mut s = Annotation::new(
                AnnotationKind::Arrow,
                AnchorPoint::data(0, 0.0, 0.0),
                AnchorPoint::data(0, t[0], t[1]),
            );
            s.line = LineStyle::solid(orange, 1.25);
            s.head_size = 6.0;
            s
        })
        .collect();
    for ((name, t), l) in names.iter().zip(&tips).zip(&labels) {
        let mut c = Annotation::new(
            AnnotationKind::Callout,
            AnchorPoint::data(0, t[0], t[1]),
            AnchorPoint::data(0, l[0], l[1]),
        );
        c.label = AnnotationText::new(name);
        c.line = LineStyle::solid(orange.with_alpha(110), 0.5);
        c.heads = novaplot_plot::ArrowHeads::None;
        shapes.push(c);
    }
    let range = |k: usize| {
        let all = b
            .points
            .iter()
            .map(|q| q[k])
            .chain(tips.iter().map(|t| t[k]))
            .chain(labels.iter().map(|l| l[k]));
        let (lo, hi) = all.fold((0.0_f64, 0.0_f64), |(lo, hi), v| (lo.min(v), hi.max(v)));
        let pad = 0.08 * (hi - lo).max(1e-12);
        (lo - pad, hi + pad)
    };
    let biplot = GraphPlan {
        title: format!("Biplot (loadings × {})", fmt(stretch)),
        x_title: format!("PC1 ({} %)", pct(r.explained[0])),
        y_title: format!("PC2 ({} %)", pct(r.explained[1])),
        plots: vec![(Src::Data, points)],
        shapes,
        x_range: Some(range(0)),
        y_range: Some(range(1)),
        ..GraphPlan::default()
    };
    Ok(Model {
        report,
        extra: Extra {
            data: Some(("PCAScores", scores)),
            graphs: vec![scree, biplot],
            ..Extra::default()
        },
    })
}

// ---------------------------------------------------------------------------------------------
// Clustering

pub(crate) const CLUSTERS: &str = "Clusters and centroids";

/// Cluster numbers (1-based) of the sheet rows `rows`, NaN in the other rows.
fn cluster_values(len: usize, rows: &[usize], labels: &[usize]) -> Vec<f64> {
    let mut v = vec![f64::NAN; len];
    for (&r, &l) in rows.iter().zip(labels) {
        v[r] = (l + 1) as f64;
    }
    v
}

/// The name of `v` in a list of option names.
fn id_of<T: PartialEq>(list: &[(&'static str, T)], v: T) -> &'static str {
    list.iter().find(|(_, x)| *x == v).map_or("", |(n, _)| n)
}

fn sizes_text(sizes: &[usize]) -> String {
    sizes
        .iter()
        .map(usize::to_string)
        .collect::<Vec<_>>()
        .join(", ")
}

fn kmeans_model(wb: &Workbook, cols: &[usize], o: &StatOptions) -> OpResult<Model> {
    let (names, data) = variables(wb, cols)?;
    let opts = KMeansOptions {
        k: o.clusters,
        restarts: o.restarts,
        seed: o.seed,
        ..KMeansOptions::default()
    };
    let r = kmeans(&refs(&data), &opts).map_err(se)?;
    let k = r.centers.len();
    let mut t = ReportTable::new(CLUSTERS);
    t.text("Cluster", (1..=k).map(|c| c.to_string()))
        .num("Size", r.sizes.iter().map(|&n| n as f64))
        .num("Within SS", r.within_ss.clone());
    for (j, n) in names.iter().enumerate() {
        t.num(n, r.centers.iter().map(|c| c[j]));
    }
    let explained = r.between_ss / r.total_ss;
    let rows = [
        ("Between SS / total SS (%)", 100.0 * explained),
        ("Total within SS", r.total_within_ss),
        ("Between SS", r.between_ss),
        ("Total SS", r.total_ss),
        ("Mean silhouette width", r.mean_silhouette),
        ("Observations", r.rows.len() as f64),
        ("Iterations", r.iterations as f64),
        ("Converged (1 = yes)", f64::from(u8::from(r.converged))),
    ];
    let mut fit = ReportTable::new("Fit");
    fit.text("Quantity", rows.iter().map(|r| r.0.to_owned()))
        .num("Value", rows.iter().map(|r| r.1));
    let conclusion = format!(
        "{k} clusters of sizes {}; they explain {} % of the total sum of squares (mean \
         silhouette width {}).",
        sizes_text(&r.sizes),
        pct(explained),
        fmt(r.mean_silhouette)
    );
    let report = StatReport {
        test: StatTest::KMeans,
        tables: vec![t, fit],
        conclusion,
    };
    let len = data.first().map_or(0, Vec::len);
    let cluster = ClusterColumn {
        long: "Cluster".into(),
        comment: format!("k-means, k = {k}, of {}", names.join(", ")),
        values: cluster_values(len, &r.rows, &r.labels),
    };
    let grouped = (cols.len() >= 2).then(|| {
        let mut c = plot(
            &report_short(&report, CLUSTERS, 3),
            &report_short(&report, CLUSTERS, 4),
            0,
            "Centroids",
            PlotKind::Scatter,
        );
        c.symbol.shape = SymbolShape::Cross;
        c.symbol.size = 11.0;
        c.symbol.edge = Color::BLACK;
        c.symbol.fill = Color::BLACK;
        c.symbol.edge_width = 2.0;
        GroupedScatter {
            x: cols[0],
            y: cols[1],
            x_title: names[0].clone(),
            y_title: names[1].clone(),
            overlay: vec![(Src::Report, c)],
        }
    });
    Ok(Model {
        report,
        extra: Extra {
            cluster: Some(cluster),
            grouped,
            ..Extra::default()
        },
    })
}

fn hclust_model(wb: &Workbook, cols: &[usize], o: &StatOptions) -> OpResult<Model> {
    let (names, data) = variables(wb, cols)?;
    let opts = HclustOptions {
        linkage: o.linkage,
        distance: o.distance,
    };
    let h = hclust(&refs(&data), &opts).map_err(se)?;
    let n = h.n;
    let k = o.clusters.min(n);
    let labels = h.cut_k(k).map_err(se)?;
    let node = |c: usize| {
        if c < n {
            format!("row {}", h.rows[c] + 1)
        } else {
            format!("step {}", c - n + 1)
        }
    };
    let mut merges = ReportTable::new("Merges");
    merges
        .num("Step", (1..n).map(|i| i as f64))
        .text("Joins", h.merges.iter().map(|m| node(m.left)))
        .text("With", h.merges.iter().map(|m| node(m.right)))
        .num("Height", h.merges.iter().map(|m| m.height))
        .num("Size", h.merges.iter().map(|m| m.size as f64));
    let mut sizes = vec![0usize; k];
    for &l in &labels {
        sizes[l] += 1;
    }
    let mut clusters = ReportTable::new("Clusters");
    clusters
        .text("Cluster", (1..=k).map(|c| c.to_string()))
        .num("Size", sizes.iter().map(|&s| s as f64));
    let (linkage, distance) = (id_of(&LINKAGES, o.linkage), id_of(&DISTANCES, o.distance));
    let conclusion = format!(
        "{n} observations joined in {} steps ({linkage} linkage, {distance} distance); cut \
         into {k} clusters of sizes {}.",
        n - 1,
        sizes_text(&sizes)
    );
    let report = StatReport {
        test: StatTest::HierarchicalCluster,
        tables: vec![merges, clusters],
        conclusion,
    };

    // Dendrogram: leaves at 1, 2, … in drawing order; each merge is a ⊓ from the two
    // children up to its height, the lines separated by empty rows.
    let mut pos = vec![0.0; 2 * n - 1];
    let mut height = vec![0.0; 2 * n - 1];
    for (i, &leaf) in h.order.iter().enumerate() {
        pos[leaf] = (i + 1) as f64;
    }
    let (mut x, mut y) = (Vec::new(), Vec::new());
    for (i, m) in h.merges.iter().enumerate() {
        let (a, b) = (m.left, m.right);
        x.extend([pos[a], pos[a], pos[b], pos[b], f64::NAN]);
        y.extend([height[a], m.height, m.height, height[b], f64::NAN]);
        pos[n + i] = (pos[a] + pos[b]) / 2.0;
        height[n + i] = m.height;
    }
    let comment = format!("{linkage} linkage, {distance} distance");
    let rows: Vec<String> = h
        .order
        .iter()
        .map(|&leaf| (h.rows[leaf] + 1).to_string())
        .collect();
    let height_unit = if o.distance == novaplot_analysis::multivariate::Distance::Correlation {
        ""
    } else {
        common_unit(wb, cols)
    };
    let columns = vec![
        data_column(0, "Position", "", ColumnRole::X, &comment, x),
        data_column(1, "Height", height_unit, ColumnRole::Y, &comment, y),
        data_column(
            2,
            "Leaf position",
            "",
            ColumnRole::X,
            "leaves in drawing order",
            (1..=n).map(|i| i as f64).collect(),
        ),
        data_column(
            3,
            "Leaf height",
            height_unit,
            ColumnRole::Y,
            "",
            vec![0.0; n],
        ),
        Column::from_text(rows).with_meta(ColumnMeta {
            short_name: novaplot_io::csv::short_name(4),
            long_name: "Row".into(),
            comments: "row of the source sheet".into(),
            role: ColumnRole::Label,
            ..ColumnMeta::default()
        }),
    ];
    let mut tree = plot("A", "B", 0, "Dendrogram", PlotKind::Line);
    tree.line = LineStyle::solid(Color::rgb(0x30, 0x30, 0x30), 1.0);
    let mut leaves = plot("C", "D", 0, "Rows", PlotKind::Scatter);
    leaves.symbol.size = 3.0;
    leaves.labels.visible = n <= 60;
    leaves.labels.column = "E".into();
    leaves.labels.position = LabelPosition::Below;
    let dendrogram = GraphPlan {
        title: format!("Dendrogram ({comment})"),
        x_title: "Observation (row)".into(),
        y_title: "Height".into(),
        plots: vec![(Src::Data, tree), (Src::Data, leaves)],
        ..GraphPlan::default()
    };
    let len = data.first().map_or(0, Vec::len);
    let cluster = ClusterColumn {
        long: "Cluster".into(),
        comment: format!("hierarchical, {comment}, k = {k}, of {}", names.join(", ")),
        values: cluster_values(len, &h.rows, &labels),
    };
    Ok(Model {
        report,
        extra: Extra {
            data: Some(("Dendrogram", columns)),
            cluster: Some(cluster),
            graphs: vec![dendrogram],
            ..Extra::default()
        },
    })
}

// ---------------------------------------------------------------------------------------------
// Discriminant analysis

/// A classification table: actual classes in rows, predicted in columns.
fn class_table(title: &str, classes: &[String], table: &[Vec<usize>]) -> ReportTable {
    let mut t = ReportTable::new(title);
    t.text("Actual", classes.iter().cloned());
    for (k, c) in classes.iter().enumerate() {
        t.num(
            &format!("Predicted {c}"),
            table.iter().map(|row| row[k] as f64),
        );
    }
    t.num(
        "Correct (%)",
        table
            .iter()
            .enumerate()
            .map(|(i, row)| 100.0 * row[i] as f64 / row.iter().sum::<usize>().max(1) as f64),
    );
    t
}

fn lda_model(wb: &Workbook, cols: &[usize]) -> OpResult<Model> {
    let Some((&class, vars)) = cols.split_last().filter(|(_, v)| !v.is_empty()) else {
        return Err("The LDA needs one or more variable columns and then the class column.".into());
    };
    let (names, data) = variables(wb, vars)?;
    let (class_name, levels) = factor(wb, class)?;
    let mut x: Vec<Vec<f64>> = vec![Vec::new(); data.len()];
    let mut groups: Vec<Level> = Vec::new();
    for (i, l) in levels.iter().enumerate() {
        if let Some(l) = l {
            for (j, d) in data.iter().enumerate() {
                x[j].push(d.get(i).copied().unwrap_or(f64::NAN));
            }
            groups.push(l.clone());
        }
    }
    if groups.is_empty() {
        return Err(format!("The class column {class_name} has no labels."));
    }
    let r = lda(&refs(&x), &groups, &LdaOptions::default()).map_err(se)?;
    let classes: Vec<String> = r.classes.iter().map(|l| l.1.clone()).collect();
    let mut coef = ReportTable::new("Classification functions");
    coef.text(
        "Term",
        names
            .iter()
            .cloned()
            .chain(std::iter::once("Constant".into())),
    );
    for (k, c) in classes.iter().enumerate() {
        coef.num(
            c,
            r.coefficients[k]
                .iter()
                .copied()
                .chain(std::iter::once(r.constants[k])),
        );
    }
    let n = r.rows.len();
    let correct: usize = (0..classes.len()).map(|k| r.table[k][k]).sum();
    let rows = [
        ("Observations", n as f64),
        ("Classes", classes.len() as f64),
        ("Error rate (%)", 100.0 * r.error_rate),
        ("Leave-one-out error rate (%)", 100.0 * r.cv_error_rate),
    ];
    let mut summary = ReportTable::new("Summary");
    summary
        .text("Quantity", rows.iter().map(|r| r.0.to_owned()))
        .num("Value", rows.iter().map(|r| r.1));
    let conclusion = format!(
        "{correct} of {n} observations ({} %) are classified into their {class_name} class \
         correctly; leave-one-out cross-validation: {} % correct.",
        pct(1.0 - r.error_rate),
        pct(1.0 - r.cv_error_rate)
    );
    Ok(Model::report_only(StatReport {
        test: StatTest::Lda,
        tables: vec![
            class_table("Classification", &classes, &r.table),
            class_table("Leave-one-out classification", &classes, &r.cv_table),
            coef,
            summary,
        ],
        conclusion,
    }))
}

// ---------------------------------------------------------------------------------------------
// ROC

const AUC: &str = "Area under the curve";

fn roc_model(wb: &Workbook, test: StatTest, cols: &[usize], o: &StatOptions) -> OpResult<Model> {
    let compare = test == StatTest::RocCompare;
    let Some((&label_col, scores)) = cols.split_last().filter(|(_, s)| !s.is_empty()) else {
        return Err("A ROC curve needs a score column and then the class label column.".into());
    };
    if compare && scores.len() != 2 {
        return Err(format!(
            "The comparison needs two score columns and then the label column, got {} column(s).",
            cols.len()
        ));
    }
    let labels = labels(wb, label_col)?;
    let order = level_order(&labels);
    let label_name = name_of(wb, label_col);
    let positive = if o.positive.is_empty() {
        match order.as_slice() {
            [_, p] => p.clone(),
            _ => {
                return Err(format!(
                    "The label column {label_name} must hold exactly two classes (it has {}: \
                     {}); set the positive class.",
                    order.len(),
                    order.join(", ")
                ));
            }
        }
    } else if order.contains(&o.positive) {
        o.positive.clone()
    } else {
        return Err(format!(
            "The label column {label_name} has no class '{}'; its classes are {}.",
            o.positive,
            order.join(", ")
        ));
    };
    let (names, data) = variables(wb, scores)?;
    let mut sc: Vec<Vec<f64>> = vec![Vec::new(); data.len()];
    let mut y = Vec::new();
    for (i, l) in labels.iter().enumerate() {
        if let Some(l) = l {
            for (j, d) in data.iter().enumerate() {
                sc[j].push(d.get(i).copied().unwrap_or(f64::NAN));
            }
            y.push(*l == positive);
        }
    }
    let opts = RocOptions {
        conf_level: o.conf_level,
        alpha: o.alpha,
    };
    let curves = sc
        .iter()
        .map(|s| roc(s, &y, &opts).map_err(se))
        .collect::<OpResult<Vec<Roc>>>()?;
    let mut t = ReportTable::new(AUC);
    t.text("Score", names.iter().cloned())
        .num("AUC", curves.iter().map(|c| c.auc))
        .num("SE", curves.iter().map(|c| c.auc_se))
        .num("CI lower", curves.iter().map(|c| c.auc_ci.0))
        .num("CI upper", curves.iter().map(|c| c.auc_ci.1))
        .num("Positives", curves.iter().map(|c| c.n_pos as f64))
        .num("Negatives", curves.iter().map(|c| c.n_neg as f64))
        .num("Youden threshold", curves.iter().map(Roc::youden_threshold))
        .num("Sensitivity", curves.iter().map(|c| c.tpr[c.youden_index]))
        .num(
            "Specificity",
            curves.iter().map(|c| 1.0 - c.fpr[c.youden_index]),
        );
    let level = pct(o.conf_level);
    let aucs = names
        .iter()
        .zip(&curves)
        .map(|(n, c)| {
            format!(
                "AUC of {n} = {} ± {} ({level} % CI {} – {})",
                fmt(c.auc),
                fmt(c.auc_se),
                fmt(c.auc_ci.0),
                fmt(c.auc_ci.1)
            )
        })
        .collect::<Vec<_>>()
        .join("; ");
    let mut tables = vec![t];
    let conclusion = if compare {
        let c = roc_test_delong(&sc[0], &sc[1], &y, &opts).map_err(se)?;
        let mut d = ReportTable::new("DeLong test");
        d.text("Comparison", [format!("{} − {}", names[0], names[1])])
            .num("AUC difference", [c.difference()])
            .num("SE", [c.se])
            .num("z", [c.test.statistic])
            .num("p-value", [c.test.p_value])
            .num("CI lower", [c.ci.0])
            .num("CI upper", [c.ci.1]);
        tables.push(d);
        format!(
            "{} {aucs}.",
            verdict(
                o.alpha,
                c.test.p_value,
                &format!("the AUCs of {} and {} differ", names[0], names[1])
            )
        )
    } else {
        format!("{aucs} (positive class {label_name} = {positive}).")
    };
    let mut columns = Vec::new();
    let mut plots = Vec::new();
    for (s, (name, c)) in names.iter().zip(&curves).enumerate() {
        let i = 3 * s;
        let thresholds = c
            .thresholds
            .iter()
            .map(|&t| if t.is_finite() { t } else { f64::NAN })
            .collect();
        let comment = format!("ROC of {name}");
        columns.push(data_column(
            i,
            &format!("Threshold {name}"),
            &wb.columns[scores[s]].meta.units,
            ColumnRole::Y,
            &comment,
            thresholds,
        ));
        columns.push(data_column(
            i + 1,
            &format!("FPR {name}"),
            "",
            ColumnRole::X,
            &comment,
            c.fpr.clone(),
        ));
        columns.push(data_column(
            i + 2,
            &format!("TPR {name}"),
            "",
            ColumnRole::Y,
            &comment,
            c.tpr.clone(),
        ));
        let mut p = plot(
            &novaplot_io::csv::short_name(i + 1),
            &novaplot_io::csv::short_name(i + 2),
            s,
            &format!("{name}: AUC = {} ± {}", fmt(c.auc), fmt(c.auc_se)),
            PlotKind::Line,
        );
        p.line.width = 1.75;
        plots.push((Src::Data, p));
    }
    let mut chance = Annotation::new(
        AnnotationKind::Line,
        AnchorPoint::data(0, 0.0, 0.0),
        AnchorPoint::data(0, 1.0, 1.0),
    );
    chance.line = LineStyle::solid(Color::rgb(0x80, 0x80, 0x80), 1.0);
    chance.line.dash = Dash::Dash;
    let graph = GraphPlan {
        title: "ROC curve".into(),
        x_title: "False positive rate (1 − specificity)".into(),
        y_title: "True positive rate (sensitivity)".into(),
        plots,
        shapes: vec![chance],
        x_range: Some((0.0, 1.0)),
        y_range: Some((0.0, 1.0)),
        legend: Some(LegendPosition::BottomRight),
        ..GraphPlan::default()
    };
    Ok(Model {
        report: StatReport {
            test,
            tables,
            conclusion,
        },
        extra: Extra {
            data: Some(("ROCCurve", columns)),
            graphs: vec![graph],
            ..Extra::default()
        },
    })
}

// ---------------------------------------------------------------------------------------------
// Survival

/// The step curve of `v` (one value per time of `km`, the value before the first time is 1):
/// a vertical step at every event time, flat to the last time.
fn steps(km: &KaplanMeier, v: &[f64]) -> (Vec<f64>, Vec<f64>) {
    let start = km.time.first().map_or(0.0, |&t| t.min(0.0));
    let (mut x, mut y) = (vec![start], vec![1.0]);
    let mut prev = 1.0;
    for (k, &t) in km.time.iter().enumerate() {
        if km.n_event[k] > 0 {
            x.extend([t, t]);
            y.extend([prev, v[k]]);
            prev = v[k];
        }
    }
    if let Some(&last) = km.time.last()
        && x.last().is_some_and(|&x| last > x)
    {
        x.push(last);
        y.push(prev);
    }
    (x, y)
}

/// "12.5" or "not reached".
fn median_text(m: f64) -> String {
    if m.is_finite() {
        fmt(m)
    } else {
        "not reached".into()
    }
}

fn survival_model(wb: &Workbook, cols: &[usize], o: &StatOptions) -> OpResult<Model> {
    if !(2..=3).contains(&cols.len()) {
        return Err(format!(
            "Kaplan–Meier needs a time column, an event column (1 = event, 0 = censored) and \
             optionally a group column, got {} column(s).",
            cols.len()
        ));
    }
    let time_name = name_of(wb, cols[0]);
    let t = numeric(wb, cols[0])?;
    let e = numeric(wb, cols[1])?;
    let grouping = cols.get(2).map(|&g| factor(wb, g)).transpose()?;
    let n = t.len().max(e.len());
    let (mut times, mut events, mut groups) = (Vec::new(), Vec::new(), Vec::new());
    for i in 0..n {
        let ti = t.get(i).copied().unwrap_or(f64::NAN);
        let ei = e.get(i).copied().unwrap_or(f64::NAN);
        if !(ti.is_finite() && ei.is_finite()) {
            continue;
        }
        if let Some((_, levels)) = &grouping {
            match levels.get(i) {
                Some(Some(l)) => groups.push(l.clone()),
                _ => continue,
            }
        }
        times.push(ti);
        events.push(ei != 0.0);
    }
    if times.is_empty() {
        return Err("No row has both a time and an event value.".into());
    }
    let kmo = KmOptions {
        conf_level: o.conf_level,
        ..KmOptions::default()
    };
    let curves: Vec<(String, KaplanMeier)> = match &grouping {
        None => vec![(
            "All".into(),
            kaplan_meier(&times, &events, &kmo).map_err(se)?,
        )],
        Some(_) => kaplan_meier_groups(&times, &events, &groups, &kmo)
            .map_err(se)?
            .into_iter()
            .map(|(l, km)| (l.1, km))
            .collect(),
    };
    let level = pct(o.conf_level);
    let mut summary = ReportTable::new("Summary");
    summary
        .text("Group", curves.iter().map(|c| c.0.clone()))
        .num("N", curves.iter().map(|c| c.1.n as f64))
        .num("Events", curves.iter().map(|c| c.1.events as f64))
        .num(
            "Censored",
            curves.iter().map(|c| (c.1.n - c.1.events) as f64),
        )
        .num("Median", curves.iter().map(|c| c.1.median))
        .num("Median CI lower", curves.iter().map(|c| c.1.median_ci.0))
        .num("Median CI upper", curves.iter().map(|c| c.1.median_ci.1));
    let all = |f: &dyn Fn(&KaplanMeier) -> Vec<f64>| -> Vec<f64> {
        curves.iter().flat_map(|c| f(&c.1)).collect()
    };
    let counts = |v: &[usize]| v.iter().map(|&x| x as f64).collect::<Vec<_>>();
    let mut table = ReportTable::new("Survival table");
    table
        .text(
            "Group",
            curves
                .iter()
                .flat_map(|(g, km)| std::iter::repeat_n(g.clone(), km.time.len())),
        )
        .num("Time", all(&|km| km.time.clone()))
        .num("At risk", all(&|km| counts(&km.n_risk)))
        .num("Events", all(&|km| counts(&km.n_event)))
        .num("Censored", all(&|km| counts(&km.n_censor)))
        .num("Survival", all(&|km| km.survival.clone()))
        .num("SE", all(&|km| km.std_err.clone()))
        .num("CI lower", all(&|km| km.lower.clone()))
        .num("CI upper", all(&|km| km.upper.clone()));
    let mut tables = vec![summary, table];
    let medians = curves
        .iter()
        .map(|(g, km)| format!("{g} {}", median_text(km.median)))
        .collect::<Vec<_>>()
        .join(", ");
    let conclusion = if let Some((group_name, _)) = &grouping {
        if curves.len() < 2 {
            return Err(format!(
                "The group column {group_name} has only one group; leave it out for a single \
                 curve."
            ));
        }
        let lr = log_rank_test(&times, &events, &groups, SurvivalWeight::LogRank, o.alpha)
            .map_err(se)?;
        let pp = log_rank_test(&times, &events, &groups, SurvivalWeight::PetoPeto, o.alpha)
            .map_err(se)?;
        let mut tests = ReportTable::new("Tests of equal survival");
        tests
            .text(
                "Test",
                [
                    "Log-rank (Mantel–Cox)".into(),
                    "Peto–Peto (Wilcoxon)".into(),
                ],
            )
            .num("χ²", [lr.test.statistic, pp.test.statistic])
            .num("df", [lr.df as f64, pp.df as f64])
            .num("p-value", [lr.test.p_value, pp.test.p_value]);
        let mut oe = ReportTable::new("Observed and expected events (log-rank)");
        oe.text("Group", lr.groups.iter().map(|l| l.1.clone()))
            .num("N", lr.n.iter().map(|&n| n as f64))
            .num("Observed", lr.observed.clone())
            .num("Expected", lr.expected.clone())
            .num(
                "O/E",
                lr.observed.iter().zip(&lr.expected).map(|(o, e)| o / e),
            );
        tables.push(tests);
        tables.push(oe);
        format!(
            "{} Median survival: {medians}. Peto–Peto p = {}.",
            verdict(
                o.alpha,
                lr.test.p_value,
                &format!("survival differs between the {group_name} groups (log-rank test)")
            ),
            p_text(pp.test.p_value)
        )
    } else {
        let km = &curves[0].1;
        format!(
            "Median survival {} ({level} % CI {} – {}); {} events among {} observations.",
            median_text(km.median),
            median_text(km.median_ci.0),
            median_text(km.median_ci.1),
            km.events,
            km.n
        )
    };

    let mut columns = Vec::new();
    let mut plots = Vec::new();
    let add = |name: String, role, v: Vec<f64>, columns: &mut Vec<Column>| {
        let i = columns.len();
        let unit = if role == ColumnRole::X {
            wb.columns[cols[0]].meta.units.as_str()
        } else {
            ""
        };
        columns.push(data_column(i, &name, unit, role, "Kaplan–Meier", v));
        novaplot_io::csv::short_name(i)
    };
    for (k, (g, km)) in curves.iter().enumerate() {
        let suffix = if grouping.is_some() {
            format!(" {g}")
        } else {
            String::new()
        };
        let (x, y) = steps(km, &km.survival);
        let xs = add(format!("Time{suffix}"), ColumnRole::X, x, &mut columns);
        let ys = add(format!("Survival{suffix}"), ColumnRole::Y, y, &mut columns);
        let censored: Vec<usize> = (0..km.time.len()).filter(|&j| km.n_censor[j] > 0).collect();
        let cx = add(
            format!("Censored time{suffix}"),
            ColumnRole::X,
            censored.iter().map(|&j| km.time[j]).collect(),
            &mut columns,
        );
        let cy = add(
            format!("Censored survival{suffix}"),
            ColumnRole::Y,
            censored.iter().map(|&j| km.survival[j]).collect(),
            &mut columns,
        );
        let name = match &grouping {
            Some((group_name, _)) => format!("{group_name} = {g}"),
            None => "Kaplan–Meier".into(),
        };
        let mut curve = plot(
            &xs,
            &ys,
            k,
            &format!("{name} (median {})", median_text(km.median)),
            PlotKind::Line,
        );
        curve.line.width = 1.75;
        plots.push((Src::Data, curve));
        let mut marks = plot(&cx, &cy, k, "Censored", PlotKind::Scatter);
        marks.symbol.shape = SymbolShape::Plus;
        marks.symbol.size = 8.0;
        marks.symbol.edge_width = 1.25;
        marks.in_legend = false;
        plots.push((Src::Data, marks));
        if o.ci_band {
            for (what, v) in [("lower", &km.lower), ("upper", &km.upper)] {
                let (_, b) = steps(km, v);
                let bs = add(format!("CI {what}{suffix}"), ColumnRole::Y, b, &mut columns);
                let mut p = plot(&xs, &bs, k, &format!("{level} % CI"), PlotKind::Line);
                p.line.dash = Dash::Dash;
                p.line.width = 0.75;
                p.in_legend = false;
                plots.push((Src::Data, p));
            }
        }
    }
    let start = times.iter().copied().fold(0.0, f64::min);
    let graph = GraphPlan {
        title: "Kaplan–Meier survival".into(),
        x_title: time_name,
        y_title: "Survival probability".into(),
        plots,
        x_range: (start == 0.0).then(|| (0.0, times.iter().copied().fold(0.0, f64::max))),
        y_range: Some((0.0, 1.05)),
        legend: Some(LegendPosition::TopRight),
        ..GraphPlan::default()
    };
    Ok(Model {
        report: StatReport {
            test: StatTest::KaplanMeier,
            tables,
            conclusion,
        },
        extra: Extra {
            data: Some(("SurvivalCurve", columns)),
            graphs: vec![graph],
            ..Extra::default()
        },
    })
}

/// Positions of the biplot names: just beyond each arrow tip (`tips`), on the side away from
/// the origin; a name that would overlap one placed before (boxes of about a sixth of
/// `span_x` by a fifteenth of `span_y`) moves down or up until it is free.
fn biplot_labels(tips: &[[f64; 2]], names: &[String], span_x: f64, span_y: f64) -> Vec<[f64; 2]> {
    let (w, h) = (span_x / 6.0, span_y / 18.0);
    let mut placed: Vec<[f64; 2]> = Vec::new();
    for (t, name) in tips.iter().zip(names) {
        let len = t[0].hypot(t[1]).max(1e-12);
        let push = 0.04 * span_x.min(span_y);
        let mut p = [t[0] + push * t[0] / len, t[1] + push * t[1] / len];
        let wide = w * (name.chars().count() as f64 / 8.0).clamp(0.5, 2.0);
        let clash = |p: &[f64; 2], placed: &[[f64; 2]]| {
            placed
                .iter()
                .any(|q| (p[0] - q[0]).abs() < wide && (p[1] - q[1]).abs() < h)
        };
        let dir = if t[1] >= 0.0 { 1.0 } else { -1.0 };
        let mut step = 0;
        while clash(&p, &placed) && step < 12 {
            p[1] += dir * h;
            step += 1;
        }
        placed.push(p);
    }
    placed
}

#[cfg(test)]
mod tests {
    use novaplot_analysis::multivariate::{Linkage, PcaMatrix};
    use novaplot_analysis::stats::{RocOptions, kaplan_meier};

    use super::*;
    use crate::{Project, StatInput, TestSpec};

    enum Data<'a> {
        Num(&'a str, Vec<f64>),
        Text(&'a str, Vec<&'a str>),
    }

    fn session(cols: Vec<Data>) -> (Session, usize) {
        let columns = cols
            .into_iter()
            .enumerate()
            .map(|(i, d)| {
                let (col, long) = match d {
                    Data::Num(n, v) => (Column::from_f64(v), n),
                    Data::Text(n, v) => (Column::from_text(v), n),
                };
                col.with_meta(ColumnMeta {
                    short_name: novaplot_io::csv::short_name(i),
                    long_name: long.into(),
                    ..ColumnMeta::default()
                })
            })
            .collect();
        let mut s = Session::new(Project::empty());
        let mut wb = crate::empty_workbook("Data");
        wb.columns = columns;
        let b = s.add_workbook(wb);
        (s, b)
    }

    /// Runs `test` on `cols` of sheet `book` with the options `set` and checks that it is one
    /// undo step that undo removes completely and redo restores. Returns the report sheet and
    /// the new graphs.
    fn run(
        s: &mut Session,
        book: usize,
        test: StatTest,
        cols: &[usize],
        set: &[(&str, &str)],
    ) -> (usize, Vec<usize>) {
        let mut options = StatOptions::default();
        for (k, v) in set {
            options.set(k, v).unwrap();
        }
        let spec = TestSpec {
            book,
            test,
            input: StatInput::Columns(cols.to_vec()),
            options,
        };
        let before = s.project.clone();
        let steps = s.history.undo_steps();
        let g0 = s.project.graphs.len();
        let report = s.compute_test(&spec).unwrap();
        let sheet = s
            .run_test(&spec)
            .unwrap_or_else(|e| panic!("{test:?}: {e}"));
        assert_eq!(s.history.undo_steps(), steps + 1, "{test:?}: one undo step");
        let wb = &s.project.workbooks[sheet];
        assert!(wb.sheet_name().starts_with(test.sheet_prefix()));
        assert!(
            wb.metadata
                .iter()
                .any(|(k, v)| k == "conclusion" && *v == report.conclusion)
        );
        let after = s.project.clone();
        s.execute("edit.undo").unwrap();
        assert!(s.project == before, "{test:?}: undo restores the project");
        s.execute("edit.redo").unwrap();
        assert!(s.project == after, "{test:?}: redo");
        (sheet, (g0..s.project.graphs.len()).collect())
    }

    /// The numbers of column `name` of table `table` in sheet `sheet`, without the padding.
    fn numbers(s: &Session, sheet: usize, table: &str, name: &str) -> Vec<f64> {
        let mut v = s.project.workbooks[sheet]
            .columns
            .iter()
            .find(|c| c.meta.comments == table && c.meta.long_name == name)
            .unwrap_or_else(|| panic!("no column {table} / {name}"))
            .to_f64_vec();
        while v.last().is_some_and(|x| x.is_nan()) {
            v.pop();
        }
        v
    }

    fn sheet_named(s: &Session, name: &str) -> usize {
        s.project
            .workbooks
            .iter()
            .position(|w| w.sheet_name() == name)
            .unwrap_or_else(|| panic!("no sheet {name}"))
    }

    fn close(a: &[f64], b: &[f64]) {
        assert_eq!(a.len(), b.len(), "{a:?} vs {b:?}");
        for (x, y) in a.iter().zip(b) {
            assert!(
                (x - y).abs() <= 1e-12 * (1.0 + y.abs()) || (x.is_nan() && y.is_nan()),
                "{a:?} vs {b:?}"
            );
        }
    }

    /// Two latent factors behind four variables (deterministic).
    fn four_variables() -> Vec<Vec<f64>> {
        let n = 30;
        let f = |i: usize, k: f64| (i as f64 * k).sin() * 3.0 + (i as f64 * 0.37).cos();
        let a: Vec<f64> = (0..n).map(|i| f(i, 0.71)).collect();
        let b: Vec<f64> = (0..n).map(|i| f(i, 1.93)).collect();
        vec![
            a.iter()
                .enumerate()
                .map(|(i, a)| a + 0.1 * f(i, 3.1))
                .collect(),
            a.iter()
                .enumerate()
                .map(|(i, a)| 2.0 * a - 0.2 * f(i, 2.3))
                .collect(),
            b.clone(),
            b.iter().zip(&a).map(|(b, a)| b - 0.5 * a).collect(),
        ]
    }

    #[test]
    fn pca_report_scores_scree_and_biplot() {
        let vars = four_variables();
        let names = ["V1", "V2", "V3", "V4"];
        let (mut s, b) = session(
            names
                .iter()
                .zip(&vars)
                .map(|(n, v)| Data::Num(n, v.clone()))
                .collect(),
        );
        let (sheet, graphs) = run(
            &mut s,
            b,
            StatTest::Pca,
            &[0, 1, 2, 3],
            &[("matrix", "covariance")],
        );
        let refs: Vec<&[f64]> = vars.iter().map(Vec::as_slice).collect();
        let r = pca(
            &refs,
            &PcaOptions {
                matrix: PcaMatrix::Covariance,
            },
        )
        .unwrap();
        close(&numbers(&s, sheet, EIGEN, "Eigenvalue"), &r.eigenvalues);
        close(&numbers(&s, sheet, LOADINGS, "PC2"), &r.loadings[1]);
        let scores = sheet_named(&s, "PCAScores1");
        close(
            &s.project.workbooks[scores].columns[1].to_f64_vec(),
            &r.scores[0],
        );
        assert_eq!(graphs.len(), 2, "scree plot and biplot");
        let biplot = &s.project.graphs[graphs[1]];
        assert_eq!(
            biplot.shapes.len(),
            8,
            "one arrow and one name per variable"
        );
        // Every arrow tip and name lies inside the axis ranges.
        let axes = &biplot.layers[0].axes;
        let (x0, x1) = (axes.bottom.min.unwrap(), axes.bottom.max.unwrap());
        let (y0, y1) = (axes.left.min.unwrap(), axes.left.max.unwrap());
        for a in &biplot.shapes {
            let e = &a.end;
            assert!(
                x0 < e.x && e.x < x1 && y0 < e.y && e.y < y1,
                "{e:?} outside"
            );
        }
        assert_eq!(
            biplot.layers[0].plots[0].source,
            s.project.workbooks[scores].name
        );
        // The scree plot reads the eigenvalues of the report.
        let scree = &s.project.graphs[graphs[0]].layers[0].plots[0];
        let y = s.project.workbooks[sheet].column(&scree.y_column).unwrap();
        assert_eq!(y.meta.long_name, "Eigenvalue");
        // One variable is not enough.
        let mut o = StatOptions::default();
        o.set("matrix", "correlation").unwrap();
        let spec = TestSpec {
            book: b,
            test: StatTest::Pca,
            input: StatInput::Columns(vec![0]),
            options: o,
        };
        assert!(s.run_test(&spec).unwrap_err().contains("two or more"));
    }

    #[test]
    fn kmeans_adds_cluster_column_and_grouped_scatter() {
        // Two tight groups around (0, 0) and (10, 10), and a row with a gap.
        let x = vec![0.0, 0.5, -0.3, 0.2, 10.0, 10.4, 9.7, 10.1, f64::NAN];
        let y = vec![0.1, -0.4, 0.3, 0.0, 9.8, 10.3, 10.1, 9.9, 1.0];
        let (mut s, b) = session(vec![Data::Num("X", x.clone()), Data::Num("Y", y.clone())]);
        let (sheet, graphs) = run(
            &mut s,
            b,
            StatTest::KMeans,
            &[0, 1],
            &[("k", "2"), ("seed", "3")],
        );
        let opts = KMeansOptions {
            k: 2,
            seed: 3,
            ..KMeansOptions::default()
        };
        let r = kmeans(&[&x, &y], &opts).unwrap();
        close(
            &numbers(&s, sheet, CLUSTERS, "Size"),
            &r.sizes.iter().map(|&n| n as f64).collect::<Vec<_>>(),
        );
        close(
            &numbers(&s, sheet, CLUSTERS, "X"),
            &r.centers.iter().map(|c| c[0]).collect::<Vec<_>>(),
        );
        let data = &s.project.workbooks[b];
        let cluster = data.columns.last().unwrap();
        assert_eq!(cluster.meta.long_name, "Cluster");
        let v = cluster.to_f64_vec();
        assert!(v[8].is_nan(), "the incomplete row has no cluster");
        assert_eq!(v[0], v[3]);
        assert_ne!(v[0], v[4]);
        assert_eq!(graphs.len(), 1);
        let plots = &s.project.graphs[graphs[0]].layers[0].plots;
        assert_eq!(plots.len(), 3, "one scatter per cluster and the centroids");
        assert_eq!(plots[2].name, "Centroids");
        assert_eq!(s.project.groupings.len(), 1);
    }

    #[test]
    fn hierarchical_merges_dendrogram_and_cut() {
        let x = vec![1.0, 1.2, 5.0, 5.3, 9.0, 9.1];
        let (mut s, b) = session(vec![Data::Num("X", x.clone())]);
        let (sheet, graphs) = run(
            &mut s,
            b,
            StatTest::HierarchicalCluster,
            &[0],
            &[("linkage", "average"), ("k", "3")],
        );
        let h = hclust(
            &[&x],
            &HclustOptions {
                linkage: Linkage::Average,
                ..HclustOptions::default()
            },
        )
        .unwrap();
        close(
            &numbers(&s, sheet, "Merges", "Height"),
            &h.merges.iter().map(|m| m.height).collect::<Vec<_>>(),
        );
        close(&numbers(&s, sheet, "Clusters", "Size"), &[2.0, 2.0, 2.0]);
        let cluster = s.project.workbooks[b].columns.last().unwrap().to_f64_vec();
        assert_eq!(cluster, vec![1.0, 1.0, 2.0, 2.0, 3.0, 3.0]);
        let tree = sheet_named(&s, "Dendrogram1");
        // Five values (four points and a gap) per merge.
        assert_eq!(s.project.workbooks[tree].columns[0].len(), 5 * 5);
        assert_eq!(graphs.len(), 1);
    }

    #[test]
    fn lda_classification_and_functions() {
        let x = vec![1.0, 1.5, 2.0, 1.2, 4.0, 4.5, 5.0, 4.2, 2.9];
        let y = vec![2.0, 1.0, 1.8, 1.3, 4.1, 5.0, 4.4, 4.8, 3.2];
        let class = vec!["a", "a", "a", "a", "b", "b", "b", "b", "a"];
        let (mut s, b) = session(vec![
            Data::Num("X", x.clone()),
            Data::Num("Y", y.clone()),
            Data::Text("Class", class.clone()),
        ]);
        let (sheet, graphs) = run(&mut s, b, StatTest::Lda, &[0, 1, 2], &[]);
        assert!(graphs.is_empty());
        let r = lda(&[&x, &y], &class, &LdaOptions::default()).unwrap();
        close(
            &numbers(&s, sheet, "Classification", "Predicted a"),
            &r.table.iter().map(|row| row[0] as f64).collect::<Vec<_>>(),
        );
        close(
            &numbers(&s, sheet, "Classification functions", "b"),
            &[r.coefficients[1][0], r.coefficients[1][1], r.constants[1]],
        );
    }

    #[test]
    fn roc_auc_curve_and_delong() {
        // Positives score 0.9, 0.8, 0.7, 0.6; negatives 0.65, 0.5, 0.4, 0.3: 15 of 16 pairs
        // are ordered, AUC = 15/16 (Mann–Whitney U / (n₁ n₀)).
        let s1 = vec![0.9, 0.65, 0.8, 0.5, 0.7, 0.4, 0.6, 0.3];
        let s2 = vec![0.6, 0.7, 0.5, 0.2, 0.9, 0.1, 0.4, 0.3];
        let label = vec![
            "sick", "healthy", "sick", "healthy", "sick", "healthy", "sick", "healthy",
        ];
        let (mut s, b) = session(vec![
            Data::Num("Marker 1", s1.clone()),
            Data::Num("Marker 2", s2.clone()),
            Data::Text("Status", label.clone()),
        ]);
        let set = [("positive", "sick")];
        let (sheet, graphs) = run(&mut s, b, StatTest::Roc, &[0, 2], &set);
        close(&numbers(&s, sheet, AUC, "AUC"), &[15.0 / 16.0]);
        let y: Vec<bool> = label.iter().map(|l| *l == "sick").collect();
        let r = roc(&s1, &y, &RocOptions::default()).unwrap();
        close(&numbers(&s, sheet, AUC, "SE"), &[r.auc_se]);
        let curve = sheet_named(&s, "ROCCurve1");
        close(&s.project.workbooks[curve].columns[2].to_f64_vec(), &r.tpr);
        let g = &s.project.graphs[graphs[0]];
        assert_eq!(g.shapes.len(), 1, "the chance diagonal");
        assert!(g.layers[0].plots[0].name.contains("AUC = 0.9375"));

        let (sheet, _) = run(&mut s, b, StatTest::RocCompare, &[0, 1, 2], &set);
        let c = roc_test_delong(&s1, &s2, &y, &RocOptions::default()).unwrap();
        close(
            &numbers(&s, sheet, "DeLong test", "p-value"),
            &[c.test.p_value],
        );
        close(&numbers(&s, sheet, AUC, "AUC"), &[c.auc1, c.auc2]);

        // Without `positive`, the text labels pick the second one seen ("healthy").
        let (sheet, _) = run(&mut s, b, StatTest::Roc, &[0, 2], &[]);
        close(&numbers(&s, sheet, AUC, "AUC"), &[1.0 / 16.0]);
        let mut o = StatOptions::default();
        o.set("positive", "dead").unwrap();
        let spec = TestSpec {
            book: b,
            test: StatTest::Roc,
            input: StatInput::Columns(vec![0, 2]),
            options: o,
        };
        assert!(s.run_test(&spec).unwrap_err().contains("no class 'dead'"));
    }

    /// R `survival::aml` (acute myelogenous leukaemia): weeks to relapse, status (1 =
    /// relapse) and maintenance chemotherapy.
    fn aml() -> (Vec<f64>, Vec<f64>, Vec<&'static str>) {
        let m = [
            9.0, 13.0, 13.0, 18.0, 23.0, 28.0, 31.0, 34.0, 45.0, 48.0, 161.0,
        ];
        let ms = [1.0, 1.0, 0.0, 1.0, 1.0, 0.0, 1.0, 1.0, 0.0, 1.0, 0.0];
        let n = [
            5.0, 5.0, 8.0, 8.0, 12.0, 16.0, 23.0, 27.0, 30.0, 33.0, 43.0, 45.0,
        ];
        let ns = [1.0, 1.0, 1.0, 1.0, 1.0, 0.0, 1.0, 1.0, 1.0, 1.0, 1.0, 1.0];
        let group = [vec!["Maintained"; 11], vec!["Nonmaintained"; 12]].concat();
        (
            [m.as_slice(), &n].concat(),
            [ms.as_slice(), &ns].concat(),
            group,
        )
    }

    #[test]
    fn kaplan_meier_matches_r_survival() {
        let (t, e, g) = aml();
        let (mut s, b) = session(vec![
            Data::Num("Weeks", t.clone()),
            Data::Num("Relapse", e.clone()),
            Data::Text("Maintenance", g.clone()),
        ]);
        let (sheet, graphs) = run(&mut s, b, StatTest::KaplanMeier, &[0, 1, 2], &[]);
        // R: survfit(Surv(time, status) ~ x, data = aml): medians 31 and 23 weeks.
        close(&numbers(&s, sheet, "Summary", "Median"), &[31.0, 23.0]);
        close(&numbers(&s, sheet, "Summary", "Events"), &[7.0, 11.0]);
        // R: survdiff(Surv(time, status) ~ x, data = aml): expected 10.69 and 7.31,
        // Chisq = 3.4 on 1 df, p = 0.0653.
        let expected = numbers(
            &s,
            sheet,
            "Observed and expected events (log-rank)",
            "Expected",
        );
        assert!((expected[0] - 10.69).abs() < 0.01 && (expected[1] - 7.31).abs() < 0.01);
        let chi2 = numbers(&s, sheet, "Tests of equal survival", "χ²");
        assert!((chi2[0] - 3.396).abs() < 0.001, "{chi2:?}");
        let p = numbers(&s, sheet, "Tests of equal survival", "p-value");
        assert!((p[0] - 0.0653).abs() < 0.0005, "{p:?}");
        // The survival column equals the library's per group.
        let events: Vec<bool> = e.iter().map(|&x| x != 0.0).collect();
        let km = kaplan_meier(&t[..11], &events[..11], &KmOptions::default()).unwrap();
        let survival = numbers(&s, sheet, "Survival table", "Survival");
        close(&survival[..km.survival.len()], &km.survival);
        // Step curve with censor marks, one curve and one set of marks per group.
        assert_eq!(graphs.len(), 1);
        let plots = &s.project.graphs[graphs[0]].layers[0].plots;
        assert_eq!(plots.len(), 4);
        assert!(plots[0].name.contains("median 31"), "{}", plots[0].name);
        assert_eq!(plots[1].symbol.shape, SymbolShape::Plus);
        let curve = sheet_named(&s, "SurvivalCurve1");
        let wb = &s.project.workbooks[curve];
        // Maintained: censored at 13, 28, 45, 161.
        assert_eq!(
            wb.column(&plots[1].x_column).unwrap().to_f64_vec(),
            vec![13.0, 28.0, 45.0, 161.0]
        );
        let x = wb.column(&plots[0].x_column).unwrap().to_f64_vec();
        let y = wb.column(&plots[0].y_column).unwrap().to_f64_vec();
        assert_eq!((x[0], y[0]), (0.0, 1.0));
        assert_eq!((x[1], y[1], x[2]), (9.0, 1.0, 9.0));
        assert!((y[2] - 10.0 / 11.0).abs() < 1e-12);
        assert_eq!(*x.last().unwrap(), 161.0);

        // One curve without groups, with the confidence band.
        let (sheet, graphs) = run(
            &mut s,
            b,
            StatTest::KaplanMeier,
            &[0, 1],
            &[("ci_band", "true")],
        );
        let conclusion = &s.project.workbooks[sheet].metadata[3].1;
        assert!(conclusion.starts_with("Median survival 27"), "{conclusion}");
        assert_eq!(s.project.graphs[graphs[0]].layers[0].plots.len(), 4);
    }
}
