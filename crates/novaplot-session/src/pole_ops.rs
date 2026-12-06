//! Pole figures: the "Find pole" readout of a polar map plot (command `plot.find_pole`).

use novaplot_core::props::ObjectPath;
use novaplot_plot::scene::pole_grid;
use novaplot_plot::{
    AnchorPoint, Annotation, DataSource, PlotKind, PlotRole, SceneOptions, build_scene,
    pole_centre, pole_maximum,
};
use novaplot_render::kurbo::{Point, Rect, Vec2};
use novaplot_render::{ObjectId, bounds_of};

use crate::{OpResult, Session};

/// An intensity with up to six significant digits, without trailing zeros.
fn intensity_text(v: f64) -> String {
    if v == 0.0 {
        return "0".into();
    }
    let digits = (5 - v.abs().log10().floor() as i32).clamp(0, 12) as usize;
    let s = format!("{v:.digits$}");
    if s.contains('.') {
        s.trim_end_matches('0').trim_end_matches('.').to_owned()
    } else {
        s
    }
}

impl Session {
    /// Finds the pole of polar map plot `plot` in layer `layer` of graph `graph`: the strongest
    /// grid point and the intensity-weighted mean direction on the sphere (intensities above
    /// the plot's centre threshold). Marks the maximum with a callout in the layer (one undo
    /// step) and returns χ, φ and the intensity of both as a message.
    pub fn find_pole(&mut self, graph: usize, layer: usize, plot: usize) -> OpResult {
        let p = self.plot_ref(graph, layer, plot)?;
        if p.kind != PlotKind::PolarMap {
            return Err("Select a polar map (pole figure) plot first.".into());
        }
        let unit = self.project.graphs[graph].layers[layer]
            .polar
            .angle
            .unit
            .degrees();
        let values = |sheet: &str, column: &str| {
            self.project
                .values(sheet, column)
                .filter(|v| !v.is_empty())
                .ok_or_else(|| format!("The polar map has no data in {sheet}!{column}."))
        };
        let x = values(p.sheet_of(PlotRole::X), p.column_of(PlotRole::X))?;
        let y = values(p.sheet_of(PlotRole::Y), p.column_of(PlotRole::Y))?;
        if p.z_column.is_empty() {
            return Err("The polar map has no Z (intensity) column.".into());
        }
        let z = values(&p.source, &p.z_column)?;
        let len = x.len().min(y.len());
        let grid = pole_grid(&x[..len], &y[..len], &z, unit)?;
        let (chi, phi, top) = pole_maximum(&grid).ok_or("The polar map has no intensities.")?;
        let threshold = top * p.pole.threshold.clamp(0.0, 100.0) / 100.0;
        let centre = match pole_centre(&grid, threshold) {
            Some((c, f)) => format!("centre χ = {c:.3}°, φ = {f:.2}°"),
            None => "no centre (no intensity above the threshold)".to_owned(),
        };
        let msg = format!(
            "Pole maximum χ = {chi:.3}°, φ = {phi:.2}°, I = {}; {centre}.",
            intensity_text(top)
        );
        let mut marker = Annotation::callout(
            layer,
            phi / unit,
            chi,
            &format!("Pole χ = {chi:.2}°, φ = {phi:.1}°"),
            24.0,
            -24.0,
        );
        marker.pole_marker = true;
        if let Some((dx, dy)) = self.callout_offset(graph, layer, &marker) {
            marker.end = AnchorPoint::offset(dx, dy);
        }
        self.transact("Find pole", None, |s| {
            s.project.graphs[graph].shapes.push(marker);
            Ok(msg)
        })
    }

    /// Where to put the text of callout `marker` in polar layer `layer` of graph `graph`, as an
    /// offset in points (y down) from the marked point: clear of the point, of the radial
    /// labels and inside the page, pointing away from the disc centre and the label spoke as
    /// far as that allows. `None` if the graph cannot be laid out.
    fn callout_offset(
        &self,
        graph: usize,
        layer: usize,
        marker: &Annotation,
    ) -> Option<(f64, f64)> {
        let mut g = self.project.graphs.get(graph)?.clone();
        g.shapes.push(marker.clone());
        let shape = g.shapes.len() - 1;
        let built = build_scene(&g, &self.project, &SceneOptions::default());
        let bounds = |path: &str| {
            let path = ObjectPath::parse(path);
            let n = built.ids.iter().position(|p| *p == path)?;
            bounds_of(&built.scene, ObjectId(n as u64))
        };
        let text = bounds(&format!("shape:{shape}/text"))?;
        let labels = bounds(&format!("layer:{layer}/polar/radial"));
        let map = built.layers.get(layer)?.polar.clone()?;
        let at = map.to_page(marker.start.x, marker.start.y);
        if !at.x.is_finite() || !at.y.is_finite() {
            return None;
        }
        let spoke = self.project.graphs[graph].layers[layer]
            .polar
            .radial
            .label_angle
            .filter(|v| v.is_finite())
            .unwrap_or(map.sector.0);
        let pa = map.page_angle(spoke);
        let along = Vec2::new(pa.cos(), -pa.sin());
        let outward = {
            let v = at - map.center;
            if v.hypot() > 1e-6 {
                v / v.hypot()
            } else {
                -along
            }
        };
        let page = Rect::new(0.0, 0.0, g.page.width_pt(), g.page.height_pt()).inset(-2.0);
        let (hw, hh) = (text.width() / 2.0, text.height() / 2.0);
        let mut best: Option<(bool, f64, Vec2)> = None;
        for k in 0..24 {
            let a = f64::from(k) * 15f64.to_radians();
            let u = Vec2::new(a.cos(), a.sin());
            // Far enough that the text box leaves the marked point free.
            let gap = 8.0;
            let t = ((hw + gap) / u.x.abs().max(1e-9)).min((hh + gap) / u.y.abs().max(1e-9));
            let off = u * t.max(24.0);
            let r = Rect::from_center_size(at + off, (2.0 * hw, 2.0 * hh));
            let clear = labels.is_none_or(|l| r.intersect(l.inflate(2.0, 2.0)).area() <= 0.0)
                && page.contains(Point::new(r.x0, r.y0))
                && page.contains(Point::new(r.x1, r.y1));
            let score = u.dot(outward) - 0.5 * u.dot(along).max(0.0);
            if best.is_none_or(|(c, s, _)| (clear, score) > (c, s)) {
                best = Some((clear, score, off));
            }
        }
        best.map(|(_, _, off)| (off.x, off.y))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{PlotRequest, PlotSelection, PlotTarget, Project, XAssign, empty_workbook};
    use novaplot_data::{Column, ColumnMeta, ColumnRole};
    use novaplot_plot::Coordinates;
    use novaplot_render::kurbo::{Affine, Shape};

    /// A sheet with φ (X), χ (Y) and I (Z): 11 φ scans (0–355°, 5° steps) at χ = 0 … 5° with
    /// a Gaussian pole at χ = 1.5°, φ = 120°.
    fn pole_sheet() -> crate::Workbook {
        let (mut phi, mut chi, mut int) = (Vec::new(), Vec::new(), Vec::new());
        let unit = |c: f64, p: f64| {
            let (c, p) = (c.to_radians(), p.to_radians());
            [c.sin() * p.cos(), c.sin() * p.sin(), c.cos()]
        };
        let pole = unit(1.5, 120.0);
        for j in 0..11 {
            for i in 0..72 {
                let (c, p) = (j as f64 * 0.5, i as f64 * 5.0);
                let v = unit(c, p);
                let d = (v[0] * pole[0] + v[1] * pole[1] + v[2] * pole[2])
                    .clamp(-1.0, 1.0)
                    .acos()
                    .to_degrees();
                phi.push(p);
                chi.push(c);
                int.push(100.0 * (-d * d / 0.5).exp());
            }
        }
        let col = |name: &str, role: ColumnRole, v: Vec<f64>| {
            let mut meta = ColumnMeta::named(name);
            meta.role = role;
            Column::from_f64(v).with_meta(meta)
        };
        let mut wb = empty_workbook("Pole");
        wb.columns = vec![
            col("phi", ColumnRole::X, phi),
            col("chi", ColumnRole::Y, chi),
            col("I", ColumnRole::Z, int),
        ];
        wb
    }

    #[test]
    fn corrected_pole_map_tracks_the_record() {
        use crate::operations::Inputs;
        use serde_json::json;

        let mut wb = pole_sheet();
        let maximum = wb.columns[2]
            .to_f64_vec()
            .into_iter()
            .reduce(f64::max)
            .unwrap();
        wb.columns
            .push(Column::from_f64(vec![10.; wb.rows()]).with_meta(ColumnMeta::named("Off")));
        let mut s = Session::new(Project::empty());
        s.add_workbook(wb);
        let columns = ["I", "chi", "phi"].map(String::from).to_vec();
        let inputs = Inputs {
            sheet: s.project.workbooks[0].doc.id,
            columns,
            ..Inputs::default()
        };
        let steps = s.history.undo_steps();
        let outcome = s
            .run_operation(
                "xrd.pole_correct",
                inputs,
                json!({
                    "background": "column", "background_column": "Off", "plot": true
                }),
            )
            .unwrap();
        assert_eq!(s.history.undo_steps(), steps + 1);
        let z = &s.project.workbooks[0].columns[outcome.columns[0]].meta;
        assert_eq!(z.role, ColumnRole::Z);
        assert_eq!(
            s.project.graphs[0].layers[0].plots[0].z_column,
            z.short_name
        );
        assert!(s.find_pole(0, 0, 0).unwrap().contains("I = 90;"));
        s.execute("edit.undo").unwrap(); // callout
        s.execute("edit.undo").unwrap(); // correction and graph
        assert!(s.project.graphs.is_empty() && s.project.operations.is_empty());
        assert_eq!(s.project.workbooks[0].columns.len(), 4);
        s.execute("edit.redo").unwrap();
        s.rename_column(0, 4, "OffPeak").unwrap();
        assert_eq!(
            s.project.operations[0].options["background_column"],
            "OffPeak"
        );
        s.set_cells(
            0,
            &[crate::CellEdit {
                column: 4,
                row: 3 * 72 + 24,
                text: "0".into(),
            }],
        )
        .unwrap();
        assert!(s.find_pole(0, 0, 0).unwrap().contains("I = 100;"));
        s.rerun_with(
            outcome.record,
            json!({
                "background": "constant", "background_value": maximum, "plot": true
            }),
        )
        .unwrap();
        assert_eq!(s.project.graphs.len(), 1);
        assert!(s.find_pole(0, 0, 0).unwrap().contains("I = 0;"));
    }

    #[test]
    fn find_pole_reports_and_marks_the_maximum() {
        let mut p = Project::empty();
        p.workbooks.push(pole_sheet());
        let mut s = Session::new(p);
        let sel = PlotSelection {
            sheet: 0,
            ys: vec![2],
            x: XAssign::Designated,
        };
        let request = PlotRequest::new(PlotKind::PolarMap, PlotTarget::NewGraph);
        let placed = s
            .plot_selection(std::slice::from_ref(&sel), &request)
            .unwrap();
        let g = placed.graph;
        assert_eq!(
            s.project.graphs[g].layers[0].coordinates,
            Coordinates::Polar
        );
        let msg = s.execute("plot.find_pole").unwrap();
        assert!(msg.contains("χ = 1.500°, φ = 120.00°, I = 100;"), "{msg}");
        // The centre lies within 0.1° of the true pole.
        let centre: f64 = msg
            .split("centre χ = ")
            .nth(1)
            .and_then(|s| s.split('°').next())
            .and_then(|s| s.parse().ok())
            .unwrap();
        assert!((centre - 1.5).abs() < 0.1, "{msg}");
        assert_eq!(s.project.graphs[g].shapes.len(), 1);
        s.execute("edit.undo").unwrap();
        assert!(s.project.graphs[g].shapes.is_empty());

        // A Cartesian layer with plots does not take a polar map.
        let line = s.plot_columns(0, None, &[1], PlotKind::Line).unwrap();
        let into = PlotRequest::new(
            PlotKind::PolarMap,
            PlotTarget::Layer {
                graph: line,
                layer: 0,
            },
        );
        let err = s.plot_selection(&[sel], &into).unwrap_err();
        assert!(err.contains("polar layer"), "{err}");
    }

    /// The callout text of "Find pole" stays clear of the radial labels and inside the page,
    /// also when the label spoke runs through the pole, and points away from the disc centre.
    #[test]
    fn find_pole_callout_avoids_the_radial_labels() {
        for spoke in [None, Some(120.0), Some(300.0)] {
            let mut p = Project::empty();
            p.workbooks.push(pole_sheet());
            let mut s = Session::new(p);
            let sel = PlotSelection {
                sheet: 0,
                ys: vec![2],
                x: XAssign::Designated,
            };
            let request = PlotRequest::new(PlotKind::PolarMap, PlotTarget::NewGraph);
            let g = s
                .plot_selection(std::slice::from_ref(&sel), &request)
                .unwrap()
                .graph;
            s.project.graphs[g].layers[0].polar.radial.label_angle = spoke;
            s.execute("plot.find_pole").unwrap();
            let built = build_scene(&s.project.graphs[g], &s.project, &SceneOptions::default());
            let id = |path: &str| {
                let path = ObjectPath::parse(path);
                let n = built.ids.iter().position(|q| *q == path).unwrap();
                ObjectId(n as u64)
            };
            let text = bounds_of(&built.scene, id("shape:0/text")).unwrap();
            let labels = id("layer:0/polar/radial");
            let mut boxes = Vec::new();
            for prim in &built.scene.items {
                collect_boxes(prim, Affine::IDENTITY, labels, &mut boxes);
            }
            assert!(!boxes.is_empty(), "radial labels drawn");
            for b in &boxes {
                assert!(
                    text.intersect(*b).area() <= 0.0,
                    "spoke {spoke:?}: text {text:?} overlaps label {b:?}"
                );
            }
            let page = &s.project.graphs[g].page;
            assert!(text.x0 >= 0.0 && text.y0 >= 0.0, "{text:?}");
            assert!(
                text.x1 <= page.width_pt() && text.y1 <= page.height_pt(),
                "{text:?}"
            );
            let map = built.layers[0].polar.clone().unwrap();
            let pole = map.to_page(120.0, 1.5);
            assert!(
                (text.center() - map.center).hypot() > (pole - map.center).hypot(),
                "spoke {spoke:?}: the text lies further out than the pole"
            );
        }
    }

    /// The page bounding boxes of the filled paths (glyphs, halos) drawn for `id`, each its
    /// own box; `to_page` maps the coordinates of `prim` onto the page.
    fn collect_boxes(
        prim: &novaplot_render::Primitive,
        to_page: Affine,
        id: ObjectId,
        out: &mut Vec<Rect>,
    ) {
        use novaplot_render::Primitive;
        match prim {
            Primitive::Group(g) => {
                for c in &g.children {
                    collect_boxes(c, to_page * g.transform, id, out);
                }
            }
            Primitive::FillPath(f) if f.id == Some(id) => {
                out.push(to_page.transform_rect_bbox(f.path.bounding_box()));
            }
            _ => {}
        }
    }
}
