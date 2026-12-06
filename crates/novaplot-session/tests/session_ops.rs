//! Randomized test of the rearranging, layer and annotation operations as the MCP server and
//! scripts call them (random, also invalid, arguments), with merged undo steps: after every
//! operation the project is consistent (`Project::check` is empty), the selection exists, and
//! undoing everything restores the start exactly.

use novaplot_core::props::{ObjectPath, Value};
use novaplot_data::{Column, ColumnMeta, ColumnRole};
use novaplot_plot::{
    AnchorPoint, Annotation, AnnotationKind, AxisSide, NewLayer, PlotKind, ReferenceAxis,
};
use novaplot_session::{AnnotationPart, Project, Session, Workbook};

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

    /// Mostly a valid index below `n`, sometimes one past the end or a huge number.
    fn index(&mut self, n: usize) -> usize {
        match self.below(12) {
            0 => n,
            1 => usize::MAX - self.below(3),
            _ => self.below(n),
        }
    }

    fn float(&mut self) -> f64 {
        match self.below(10) {
            0 => f64::NAN,
            1 => f64::INFINITY,
            2 => -1e300,
            _ => self.below(200) as f64 / 4.0 - 10.0,
        }
    }
}

fn col(short: &str, role: ColumnRole, values: Vec<f64>) -> Column {
    Column::from_f64(values).with_meta(ColumnMeta {
        short_name: short.into(),
        role,
        ..ColumnMeta::default()
    })
}

fn start() -> Session {
    let mut s = Session::new(Project::demo());
    let x: Vec<f64> = (0..12).map(f64::from).collect();
    s.add_workbook(Workbook {
        view: Default::default(),
        doc: Default::default(),
        name: "Data".into(),
        columns: vec![
            col("A", ColumnRole::X, x.clone()),
            col("B", ColumnRole::Y, x.iter().map(|v| v * v).collect()),
            col("C", ColumnRole::Y, x.iter().map(|v| v.sin()).collect()),
        ],
        metadata: Vec::new(),
        sheet: String::new(),
    });
    s.add_column(1, "", "", Some("B * 2")).unwrap();
    s.add_plots(0, 0, 1, Some(0), &[1, 3], PlotKind::Scatter)
        .unwrap();
    s.add_layer(0, NewLayer::RightY { host: 0 }).unwrap();
    s.annotate_point(0, 0, 0, 5, None).unwrap();
    s
}

fn point(r: &mut Rng, nl: usize) -> AnchorPoint {
    let (x, y) = (r.float(), r.float());
    let mut p = match r.below(4) {
        0 => AnchorPoint::page(x, y),
        1 => AnchorPoint::data(r.below(nl + 1), x, y),
        2 => AnchorPoint::layer_area(r.below(nl + 1), x, y),
        _ => AnchorPoint::offset(x, y),
    };
    if r.below(6) == 0 {
        // As a script or a file may write it: a layer number of 0 or below.
        p.layer = -(r.below(2) as i64);
    }
    p
}

fn step(s: &mut Session, r: &mut Rng) -> String {
    let nb = s.project.workbooks.len();
    let ng = s.project.graphs.len();
    let b = r.below(nb);
    let ncols = s.project.workbooks.get(b).map_or(0, |w| w.columns.len());
    let nrows = s.project.workbooks.get(b).map_or(0, Workbook::rows);
    let g = r.below(ng);
    let graph = s.project.graphs.get(g);
    let nl = graph.map_or(0, |g| g.layers.len());
    let l = r.below(nl);
    let np = graph
        .and_then(|g| g.layers.get(l))
        .map_or(0, |l| l.plots.len());
    let ns = graph.map_or(0, |g| g.shapes.len());
    let merge = ["drag", "w", "x"][r.below(3)];
    let op = r.below(32);
    let res: Result<String, String> = match op {
        0 => {
            let c0 = r.index(ncols);
            let r0 = r.index(nrows);
            let (cw, rh) = (1 + r.below(2), 1 + r.below(4));
            s.move_cells(
                b,
                c0..c0.saturating_add(cw),
                r0..r0.saturating_add(rh),
                r.index(ncols),
                r.index(nrows + 3),
                r.below(2) == 0,
            )
        }
        1 => s.move_columns(b, &[r.index(ncols)], r.index(ncols)),
        2 => s.move_layer(g, r.index(nl), r.index(nl)),
        3 => s
            .move_plot(
                g,
                l,
                r.index(np),
                r.below(ng),
                r.index(2),
                (r.below(2) == 0).then(|| r.index(3)),
                r.below(2) == 0,
            )
            .map(|p| p.to_string()),
        4 => s.move_graph(r.index(ng), r.index(ng)),
        5 => s.move_workbook(r.index(nb), r.index(nb)),
        6 => {
            let kind = [
                AnnotationKind::Line,
                AnnotationKind::Arrow,
                AnnotationKind::Callout,
                AnnotationKind::Dimension,
            ][r.below(4)];
            let a = Annotation::new(kind, point(r, nl), point(r, nl));
            s.add_annotation(g, a).map(|i| i.to_string())
        }
        7 => {
            let part = [
                AnnotationPart::Whole,
                AnnotationPart::Start,
                AnnotationPart::End,
            ][r.below(3)];
            s.move_annotation(
                g,
                r.index(ns),
                part,
                (r.float(), r.float()),
                None,
                Some(merge),
            )
            .map(|()| String::new())
        }
        8 => {
            let a = Annotation::new(AnnotationKind::Arrow, point(r, nl), point(r, nl));
            s.replace_annotation(g, r.index(ns), a, Some(merge))
                .map(|()| String::new())
        }
        9 => s
            .duplicate_annotation(g, r.index(ns))
            .map(|i| i.to_string()),
        10 => s.delete_annotation(g, r.index(ns)),
        11 => s
            .annotate_point(g, l, r.index(np), r.index(12), None)
            .map(|i| i.to_string()),
        12 => s
            .add_dimension(g, r.index(nl), (r.float(), r.float()), (1.0, 2.0))
            .map(|i| i.to_string()),
        13 => {
            let axis = [ReferenceAxis::X, ReferenceAxis::Y][r.below(2)];
            s.add_reference_line(g, r.index(nl), axis, r.float())
        }
        14 => {
            let side = [AxisSide::Bottom, AxisSide::Left, AxisSide::Right][r.below(3)];
            let range = (r.below(3) > 0).then(|| (r.float(), r.float()));
            s.add_axis_break(g, r.index(nl), side, range)
                .map(|i| i.to_string())
        }
        15 => s
            .add_tick_table_row(g, r.index(nl), AxisSide::Bottom, None, None)
            .map(|i| i.to_string()),
        16 => {
            let kind = [
                NewLayer::Inset { host: r.index(nl) },
                NewLayer::RightY { host: r.index(nl) },
                NewLayer::PanelBelow,
            ][r.below(3)];
            s.add_layer(g, kind).map(|i| i.to_string())
        }
        17 => s.stack_panels(g),
        18 => s.arrange_panels(g, r.below(4), 1 + r.below(2), true, r.below(2) == 0),
        19 => s.set_layer_x(g, l, b, r.index(ncols)),
        20 => s.add_plots(g, l, b, None, &[r.index(ncols)], PlotKind::Line),
        21 => s.remove_plot(g, l, r.index(np)),
        22 => s
            .set_property(
                g,
                &ObjectPath::parse("page"),
                "width",
                Value::Float(100.0 + r.below(50) as f64),
                Some(merge),
            )
            .map(|()| String::new()),
        23 => {
            let path = match r.below(5) {
                0 => format!("layer:{l}"),
                1 => format!("layer:{l}/plot:{}", r.index(np)),
                2 => format!("shape:{}", r.index(ns)),
                3 => format!("text:{}", r.below(2)),
                _ => String::new(),
            };
            s.select(g, ObjectPath::parse(&path)).map(|()| path)
        }
        24 => {
            let cmd = [
                "edit.delete",
                "edit.duplicate",
                "edit.copy_plot",
                "edit.paste_plot",
                "plot.add_inset",
                "graph.add_layer",
                "graph.add_right_y",
                "graph.legend",
                "plot.scatter",
                "graph.add_text",
            ][r.below(10)];
            s.execute(cmd)
        }
        25 | 26 => s.execute("edit.undo"),
        27 => s.execute("edit.redo"),
        28 => s.group("Several", |s| {
            s.move_graph(0, r.index(ng))?;
            s.add_reference_line(0, 0, ReferenceAxis::Y, r.float())
        }),
        29 => s
            .add_inset_with_plot(g, l, r.index(np))
            .map(|i| i.to_string()),
        30 => {
            let book = r.below(nb);
            s.add_column(book, "", "", Some("B + 1"))
                .map(|c| c.to_string())
        }
        _ => {
            s.activate_graph(r.below(ng));
            Ok(String::new())
        }
    };
    format!("op {op}: {res:?}")
}

#[test]
fn random_session_operations_keep_the_project_consistent() {
    let sequences = std::env::var("NOVAPLOT_FUZZ_SEQUENCES")
        .ok()
        .and_then(|n| n.parse().ok())
        .unwrap_or(600);
    let (mut ok, mut total) = (0, 0);
    for seq in 0..sequences {
        let mut r = Rng(0x51ed_270b_a3f1_c0de ^ (seq as u64 + 1).wrapping_mul(0x9e37_79b9));
        let mut s = start();
        assert!(s.project.check().is_empty(), "{:?}", s.project.check());
        s.history = Default::default();
        let initial = s.project.clone();
        let mut log = Vec::new();
        for _ in 0..40 {
            log.push(step(&mut s, &mut r));
            total += 1;
            ok += usize::from(log.last().is_some_and(|l| l.contains(": Ok(")));
            let bad = s.project.check();
            assert!(bad.is_empty(), "sequence {seq}: {bad:#?}\nafter {log:#?}");
            assert!(s.active_graph.is_none_or(|g| g < s.project.graphs.len()));
            assert!(s.active_book.is_none_or(|b| b < s.project.workbooks.len()));
            let sel_ok = s.selection.0.is_empty()
                || s.active_graph
                    .and_then(|g| s.project.graphs.get(g))
                    .is_some_and(|g| s.selection.resolve(g).is_some());
            assert!(
                sel_ok,
                "sequence {seq}: selection {} does not exist\nafter {log:#?}",
                s.selection
            );
        }
        while s.execute("edit.redo").is_ok() {}
        let end = s.project.clone();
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
    // Most operations must actually do something, or the test checks little.
    assert!(ok * 2 > total, "only {ok} of {total} operations succeeded");
}
