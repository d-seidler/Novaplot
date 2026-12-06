//! Painter's algorithm for 3D layers: faces, line segments and symbols are collected with a
//! depth key, sorted from back to front and drawn; neighbours in the drawing order with the
//! same style are merged into one path, so large surfaces stay a manageable number of
//! primitives.

use std::collections::HashMap;

use novaplot_render::kurbo::{BezPath, Cap, Point};
use novaplot_render::{ObjectId, Primitive};

use super::super::{push_fill, push_line};
use crate::style::{LineStyle, Symbol};

/// A shape on the page.
#[derive(Debug, Clone, Copy)]
pub(super) enum Shape {
    /// A filled polygon of `n` (3 or 4) corners; bit k of `edges` strokes the side from corner
    /// k to corner k + 1 with the style's edge line.
    Face { pts: [Point; 4], n: u8, edges: u8 },
    /// A line segment.
    Segment(Point, Point),
    /// A symbol at a point.
    Mark(Point),
}

/// How the shapes of one style are drawn.
#[derive(Debug, Clone)]
pub(super) enum Style {
    /// Faces filled with a colour, with optional edges.
    Face {
        fill: novaplot_core::Color,
        edge: Option<LineStyle>,
    },
    /// Segments stroked with a line style.
    Line(LineStyle),
    /// Symbols.
    Symbol(Symbol),
}

/// One shape with its sort key (larger = farther, drawn first) and style.
#[derive(Debug, Clone, Copy)]
pub(super) struct Item {
    pub key: f64,
    pub style: u32,
    pub shape: Shape,
}

/// Key identifying a style: plot index, style kind and colour.
pub(super) type StyleKey = (usize, u8, [u8; 4]);

/// Collects shapes and draws them in depth order.
#[derive(Default)]
pub(super) struct Painter {
    styles: Vec<(Style, ObjectId)>,
    index: HashMap<StyleKey, u32>,
    pub items: Vec<Item>,
}

impl Painter {
    /// The index of the style with `key`, made by `make` on first use.
    pub fn style(&mut self, key: StyleKey, make: impl FnOnce() -> (Style, ObjectId)) -> u32 {
        if let Some(&i) = self.index.get(&key) {
            return i;
        }
        let i = self.styles.len() as u32;
        self.styles.push(make());
        self.index.insert(key, i);
        i
    }

    /// Adds a shape.
    pub fn push(&mut self, key: f64, style: u32, shape: Shape) {
        if key.is_finite() {
            self.items.push(Item { key, style, shape });
        }
    }

    /// Sorts the items from back to front (stable, so equal keys keep their order).
    pub fn sort(&mut self) {
        self.items.sort_by(|a, b| b.key.total_cmp(&a.key));
    }

    /// Sorts the items and draws them; runs of one style become one fill and one stroke.
    pub fn finish(mut self, out: &mut Vec<Primitive>) {
        self.sort();
        let mut start = 0;
        while start < self.items.len() {
            let style = self.items[start].style;
            let end = self.items[start..]
                .iter()
                .position(|it| it.style != style)
                .map_or(self.items.len(), |k| start + k);
            self.draw_run(out, &self.items[start..end]);
            start = end;
        }
    }

    fn draw_run(&self, out: &mut Vec<Primitive>, run: &[Item]) {
        let (style, id) = &self.styles[run[0].style as usize];
        match style {
            Style::Face { fill, edge } => {
                let mut area = BezPath::new();
                let mut lines = BezPath::new();
                for it in run {
                    if let Shape::Face { pts, n, edges } = it.shape {
                        let n = usize::from(n.clamp(3, 4));
                        area.move_to(pts[0]);
                        for p in &pts[1..n] {
                            area.line_to(*p);
                        }
                        area.close_path();
                        for k in 0..n {
                            if edges & (1 << k) != 0 {
                                lines.move_to(pts[k]);
                                lines.line_to(pts[(k + 1) % n]);
                            }
                        }
                    }
                }
                push_fill(out, area, *fill, *id);
                if let Some(edge) = edge {
                    push_line(out, lines, edge, Cap::Butt, *id);
                }
            }
            Style::Line(line) => {
                let mut path = BezPath::new();
                for it in run {
                    if let Shape::Segment(a, b) = it.shape {
                        path.move_to(a);
                        path.line_to(b);
                    }
                }
                push_line(out, path, line, Cap::Butt, *id);
            }
            Style::Symbol(symbol) => {
                let pts = run.iter().filter_map(|it| match it.shape {
                    Shape::Mark(p) => Some(p),
                    _ => None,
                });
                super::super::plots::draw_symbols(out, pts, symbol, *id);
            }
        }
    }
}
