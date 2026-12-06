//! Dragging a colour scale uses the gradient rectangle from the shared figure layout.
use super::*;

#[derive(Clone, Debug)]
pub(super) struct BarDrag {
    pub path: ObjectPath,
    pub strip: kurbo::Rect,
    origin: Point,
    vertical: bool,
    pub grip: Option<Grip>,
}

impl BarDrag {
    pub(super) fn new(graph: &Graph, built: &Built, path: &ObjectPath) -> Option<Self> {
        let id = built.index.get(path)?;
        let &(strip, origin) = built.scene.color_bars.get(id)?;
        let (li, pi) = plot_at(path)?;
        let vertical = graph.layers[li].plots[pi].modifiers.color_bar.vertical();
        Some(Self {
            path: path.clone(),
            strip,
            origin,
            vertical,
            grip: None,
        })
    }

    pub(super) fn edits(&self, total: Vec2, k: f32, gesture: u64, events: &mut Vec<ViewEvent>) {
        let (dx, dy) = (f64::from(total.x / k), f64::from(total.y / k));
        let mut r = self.strip;
        let resize =
            |lo: &mut f64, hi: &mut f64, edge: Option<bool>, delta: f64, max: f64| match edge {
                Some(true) => *hi = *lo + (*hi - *lo + delta).clamp(2.0, max),
                Some(false) => *lo = *hi - (*hi - *lo - delta).clamp(2.0, max),
                None => {}
            };
        if let Some((x, y)) = self.grip {
            resize(
                &mut r.x0,
                &mut r.x1,
                x,
                dx,
                if self.vertical { 60.0 } else { f64::MAX },
            );
            resize(
                &mut r.y0,
                &mut r.y1,
                y,
                dy,
                if self.vertical { f64::MAX } else { 60.0 },
            );
        } else {
            r = r + kurbo::Vec2::new(dx, dy);
        }
        let (width, length) = if self.vertical {
            (r.width(), r.height())
        } else {
            (r.height(), r.width())
        };
        for (key, value) in [
            ("position", Value::Choice("free".into())),
            ("horizontal", Value::Bool(!self.vertical)),
            ("offset_x", Value::Float(r.x0 - self.origin.x)),
            ("offset_y", Value::Float(r.y0 - self.origin.y)),
            ("width", Value::Float(width)),
            ("length", Value::Float(length)),
        ] {
            events.push(ViewEvent::Set {
                path: self.path.clone(),
                key,
                value,
                merge: format!("colour-bar:{}:{gesture}", self.path),
                label: if self.grip.is_some() {
                    "Resize colour bar"
                } else {
                    "Move colour bar"
                },
            });
        }
    }
}
