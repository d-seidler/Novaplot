//! Randomized consistency test of the session: random sequences of operations must never
//! panic, never leave references that point nowhere (except formulas, which report their
//! error by design), undo completely to the start and redo completely to the end, and survive
//! a save → load round trip.

use novaplot_core::props::ObjectPath;
use novaplot_data::{Column, ColumnMeta, ColumnRole};
use novaplot_plot::{AxisSide, NewLayer, PlotKind, PlotRole};
use novaplot_session::{
    FitRequest, PlotRequest, PlotSelection, PlotTarget, Project, Session, Workbook, XAssign, file,
};

/// xorshift64*: a tiny deterministic generator.
struct Rng(u64);

impl Rng {
    fn next(&mut self) -> u64 {
        self.0 ^= self.0 >> 12;
        self.0 ^= self.0 << 25;
        self.0 ^= self.0 >> 27;
        self.0.wrapping_mul(0x2545_f491_4f6c_dd1d)
    }

    /// A number in `0..n` (0 if `n` is 0).
    fn below(&mut self, n: usize) -> usize {
        if n == 0 {
            0
        } else {
            (self.next() % n as u64) as usize
        }
    }

    fn pick<'a, T>(&mut self, items: &'a [T]) -> &'a T {
        &items[self.below(items.len())]
    }
}

fn col(short: &str, role: ColumnRole, values: Vec<f64>) -> Column {
    Column::from_f64(values).with_meta(ColumnMeta {
        short_name: short.into(),
        role,
        ..ColumnMeta::default()
    })
}

/// The demo project plus a second workbook with two sheets, error and label columns, a
/// formula across workbooks, a cross-book plot with error bars, an inset, a tick-label row
/// and an annotation bound to data.
fn start() -> Session {
    let mut s = Session::new(Project::demo());
    let x: Vec<f64> = (0..12).map(f64::from).collect();
    let y: Vec<f64> = x.iter().map(|v| v * v - 3.0).collect();
    let e: Vec<f64> = x.iter().map(|v| 0.1 + v / 10.0).collect();
    s.add_workbook(Workbook {
        view: Default::default(),
        doc: Default::default(),
        name: "Data".into(),
        columns: vec![
            col("A", ColumnRole::X, x.clone()),
            col("B", ColumnRole::Y, y),
            col("C", ColumnRole::YErr, e),
            col("D", ColumnRole::Y, x.iter().map(|v| v.sin()).collect()),
        ],
        metadata: Vec::new(),
        sheet: String::new(),
    });
    s.add_workbook(Workbook {
        view: Default::default(),
        doc: Default::default(),
        name: "[Data]Raw".into(),
        columns: vec![
            col("A", ColumnRole::X, x.iter().map(|v| v * 0.5).collect()),
            col("B", ColumnRole::Y, x.iter().map(|v| v.cos()).collect()),
        ],
        metadata: Vec::new(),
        sheet: String::new(),
    });
    s.set_formula(1, "D", Some("A * 3 + C")).unwrap();
    s.add_column(2, "twice", "", Some("[Data]col(A) * 2"))
        .unwrap();
    s.plot_selection(
        &[PlotSelection {
            sheet: 1,
            ys: vec![1],
            x: XAssign::Column {
                sheet: 0,
                column: 0,
            },
        }],
        &PlotRequest::new(
            PlotKind::LineSymbol,
            PlotTarget::Layer { graph: 0, layer: 0 },
        ),
    )
    .unwrap();
    s.set_plot_data(0, 0, 3, PlotRole::YError, 1, "C").unwrap();
    s.add_layer(0, NewLayer::Inset { host: 0 }).unwrap();
    s.add_tick_table_row(0, 0, AxisSide::Bottom, Some("Data"), Some("B"))
        .unwrap();
    s.annotate_point(0, 0, 0, 10, None).unwrap();
    s.add_dimension(0, 1, (1.0, 1.0), (2.0, 3.0)).unwrap();
    s
}

const NAMES: &[&str] = &["Data", "Book1", "X", "Raw", "Sheet1", "Alpha"];

/// Applies one random operation. Errors are fine (the operation was not possible); panics
/// are not.
fn step(s: &mut Session, r: &mut Rng) -> String {
    let nb = s.project.workbooks.len();
    let ng = s.project.graphs.len();
    let b = r.below(nb);
    let ncols = s.project.workbooks.get(b).map_or(0, |w| w.columns.len());
    let c = r.below(ncols);
    let g = r.below(ng);
    let nl = s.project.graphs.get(g).map_or(0, |g| g.layers.len());
    let l = r.below(nl);
    let np = s
        .project
        .graphs
        .get(g)
        .and_then(|g| g.layers.get(l))
        .map_or(0, |l| l.plots.len());
    let p = r.below(np);
    let op = r.below(37);
    let res: Result<String, String> = match op {
        0 => Ok(s
            .add_workbook(novaplot_session::empty_workbook(""))
            .to_string()),
        1 => s.add_sheet(b, None).map(|i| i.to_string()),
        2 => s.rename_sheet(b, r.pick(NAMES)),
        3 => s.delete_sheet(b),
        4 => s.rename_workbook(b, r.pick(NAMES)),
        5 if r.below(3) == 0 => s.delete_workbook(b),
        6 => s.move_workbook(b, r.below(nb)),
        7 => {
            let f = *r.pick(&[
                None,
                Some("A * 2"),
                Some("[Data]col(B) + 1"),
                Some("Raw!col(A)"),
            ]);
            s.add_column(b, "", "", f)
        }
        8 if r.below(2) == 0 => s.delete_columns(b, &[c]),
        9 => s.move_columns(b, &[c], r.below(ncols)),
        10 => {
            let role = *r.pick(&[
                ColumnRole::X,
                ColumnRole::Y,
                ColumnRole::YErr,
                ColumnRole::Label,
            ]);
            s.set_column_role(b, &[c], role)
        }
        11 => s.sort_rows(b, c, r.below(2) == 0),
        12 => {
            let short = s
                .project
                .workbooks
                .get(b)
                .and_then(|w| w.columns.get(c))
                .map(|c| c.meta.short_name.clone())
                .unwrap_or_default();
            let f = *r.pick(&[
                None,
                Some("A + 1"),
                Some("[Book1]col(C)"),
                Some("Raw!col(B)"),
            ]);
            s.set_formula(b, &short, f)
        }
        13 => {
            let other = r.below(nb);
            let ocols = s
                .project
                .workbooks
                .get(other)
                .map_or(0, |w| w.columns.len());
            let target = if ng > 0 && r.below(2) == 0 {
                PlotTarget::Layer { graph: g, layer: l }
            } else {
                *r.pick(&[PlotTarget::NewGraph, PlotTarget::NewDoubleY])
            };
            s.plot_selection(
                &[PlotSelection {
                    sheet: b,
                    ys: vec![c, r.below(ncols)],
                    x: XAssign::Column {
                        sheet: other,
                        column: r.below(ocols),
                    },
                }],
                &PlotRequest::new(
                    *r.pick(&[PlotKind::Line, PlotKind::Scatter, PlotKind::Histogram]),
                    target,
                ),
            )
            .map(|p| p.message)
        }
        14 => {
            let short = s
                .project
                .workbooks
                .get(b)
                .and_then(|w| w.columns.get(c))
                .map(|c| c.meta.short_name.clone())
                .unwrap_or_default();
            let role = *r.pick(&PlotRole::ALL);
            s.set_plot_data(g, l, p, role, b, &short)
        }
        15 => {
            let kind = *r.pick(&[
                NewLayer::Inset { host: l },
                NewLayer::RightY { host: l },
                NewLayer::PanelBelow,
            ]);
            s.add_layer(g, kind).map(|i| i.to_string())
        }
        16 => s
            .select(g, ObjectPath::parse(&format!("layer:{l}")))
            .and_then(|()| s.execute("edit.delete")),
        17 => s.move_layer(g, l, r.below(nl)),
        18 => s
            .move_plot(g, l, p, r.below(ng), r.below(4), None, r.below(2) == 0)
            .map(|p| p.to_string()),
        19 => s
            .annotate_point(g, l, p, r.below(20), None)
            .map(|i| i.to_string()),
        20 => {
            let n = s.project.graphs.get(g).map_or(0, |g| g.shapes.len());
            s.delete_annotation(g, r.below(n))
        }
        21 => s.mask_rows(b, 0..r.below(5), r.below(2) == 0),
        22 if r.below(3) == 0 => {
            let req = FitRequest {
                function: "Line".into(),
                ..FitRequest::default()
            };
            s.fit_plot(g, l, p, &req)
                .map(|o| format!("{o:?}").len().to_string())
        }
        23 => s
            .add_tick_table_row(g, l, AxisSide::Bottom, None, None)
            .map(|i| i.to_string()),
        24 => s.arrange_panels(g, 1 + r.below(2), 1 + r.below(2), true, r.below(2) == 0),
        25 if r.below(3) == 0 => s.delete_graph(g),
        26 => s.rename_graph(g, r.pick(&["Graph1", "G", "Overview"])),
        27 => s.move_graph(g, r.below(ng)),
        28 => s
            .select(g, ObjectPath::parse(&format!("layer:{l}/plot:{p}")))
            .and_then(|()| s.execute(r.pick(&["edit.delete", "edit.duplicate", "plot.add_inset"]))),
        29 => s.execute("edit.undo"),
        30 => s.execute("edit.redo"),
        31 => s.duplicate_workbook(b).map(|i| i.to_string()),
        32 => s.duplicate_graph(g).map(|i| i.to_string()),
        33 => s.copy_plot(g, l, p),
        34 => s.paste_plot(g, l, None).map(|p| p.to_string()),
        35 => s
            .select(g, ObjectPath::parse(&format!("layer:{l}")))
            .and_then(|()| s.execute("edit.duplicate")),
        _ => s.remove_plot(g, l, p),
    };
    format!("op {op}: {res:?}")
}

/// The problems of `p` that are not allowed: everything except formulas whose input is gone
/// (they report their error when recalculated, by design).
fn bad_refs(p: &Project) -> Vec<String> {
    p.check()
        .into_iter()
        .filter(|d| !d.location.contains(" formula `"))
        .map(|d| d.to_string())
        .collect()
}

#[test]
fn group_is_one_step_also_with_a_full_history() {
    let mut s = Session::new(Project::demo());
    let page = ObjectPath::parse("page");
    for i in 0..600 {
        s.set_property(0, &page, "width", (100.0 + f64::from(i)).into(), None)
            .unwrap();
    }
    let before = s.project.clone();
    s.group("Two changes", |s| {
        s.rename_graph(0, "A")?;
        s.rename_workbook(0, "B")
    })
    .unwrap();
    assert_eq!(s.history.undo_label(), Some("Two changes"));
    s.execute("edit.undo").unwrap();
    assert!(s.project == before, "undo of the group is incomplete");
}

/// Where two projects differ (for failure messages).
fn difference(a: &Project, b: &Project) -> String {
    fn json_diff(
        path: String,
        a: &serde_json::Value,
        b: &serde_json::Value,
        out: &mut Vec<String>,
    ) {
        use serde_json::Value::{Array, Object};
        match (a, b) {
            (Object(x), Object(y)) => {
                for (k, v) in x {
                    match y.get(k) {
                        Some(w) => json_diff(format!("{path}.{k}"), v, w, out),
                        None => out.push(format!("{path}.{k} missing")),
                    }
                }
            }
            (Array(x), Array(y)) if x.len() == y.len() => {
                for (i, (v, w)) in x.iter().zip(y).enumerate() {
                    json_diff(format!("{path}[{i}]"), v, w, out);
                }
            }
            _ if a != b => out.push(format!("{path}: {a} vs {b}")),
            _ => {}
        }
    }
    let mut out = Vec::new();
    if a.name != b.name {
        out.push(format!("name {} vs {}", a.name, b.name));
    }
    for (i, (x, y)) in a.workbooks.iter().zip(&b.workbooks).enumerate() {
        if x != y {
            out.push(format!("workbook {i} {}", x.name));
            for (c, d) in x.columns.iter().zip(&y.columns) {
                if c != d {
                    out.push(format!("  column {:?}\n  vs     {:?}", c, d));
                }
            }
        }
    }
    for (i, (x, y)) in a.graphs.iter().zip(&b.graphs).enumerate() {
        if x != y {
            let (x, y) = (
                serde_json::to_value(x).unwrap(),
                serde_json::to_value(y).unwrap(),
            );
            json_diff(format!("graph {i}"), &x, &y, &mut out);
        }
    }
    out.join("\n")
}

#[test]
fn random_operations_undo_redo_and_stay_consistent() {
    // `NOVAPLOT_FUZZ_SEQUENCES=5000` runs a longer search.
    let sequences = std::env::var("NOVAPLOT_FUZZ_SEQUENCES")
        .ok()
        .and_then(|n| n.parse().ok())
        .unwrap_or(300);
    let steps = 30;
    for seq in 0..sequences {
        let mut r = Rng(0x9e37_79b9_7f4a_7c15 ^ (seq as u64 + 1).wrapping_mul(0x1234_5678_9abc));
        let mut s = start();
        assert_eq!(bad_refs(&s.project), Vec::<String>::new(), "start project");
        s.history = Default::default();
        let initial = s.project.clone();
        let mut log = Vec::new();
        for _ in 0..steps {
            log.push(step(&mut s, &mut r));
            let bad = bad_refs(&s.project);
            assert!(
                bad.is_empty(),
                "sequence {seq}: dangling references {bad:#?}\nafter {log:#?}"
            );
            assert!(s.active_graph.is_none_or(|g| g < s.project.graphs.len()));
            assert!(s.active_book.is_none_or(|b| b < s.project.workbooks.len()));
        }
        let last = s.project.clone();
        if seq % 10 == 0 {
            let back = file::from_bytes(&file::to_bytes(&last).unwrap()).unwrap();
            assert!(
                back == last,
                "sequence {seq}: save/load changed the project: {}\n{log:#?}",
                difference(&last, &back)
            );
        }
        // The newest state (the sequence may have ended with undos).
        while s.execute("edit.redo").is_ok() {}
        let end = s.project.clone();
        assert_eq!(
            bad_refs(&end),
            Vec::<String>::new(),
            "sequence {seq}: {log:#?}"
        );
        if seq % 10 == 5 {
            let back = file::from_bytes(&file::to_bytes(&end).unwrap()).unwrap();
            assert!(
                back == end,
                "sequence {seq}: save/load changed the project\n{log:#?}"
            );
        }
        while s.execute("edit.undo").is_ok() {}
        assert!(
            s.project == initial,
            "sequence {seq}: undo all does not restore the start\n{log:#?}"
        );
        while s.execute("edit.redo").is_ok() {}
        assert!(
            s.project == end,
            "sequence {seq}: redo all does not restore the end\n{log:#?}"
        );
    }
}
