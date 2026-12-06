//! Whether the workspace canvas holds the scroll and zoom gestures of this pass
//! (ARCHITECTURE.md §5.8). egui keeps the zoom delta of a pinch or Ctrl/⌘+wheel private, so
//! the canvas cannot use it up as it does the scroll delta; it sets this flag around the
//! contents of its frames instead, and the graph and worksheet views then ignore the gesture.

use egui::{Context, Id};

fn key() -> Id {
    Id::new("novaplot_canvas_holds_gestures")
}

/// Marks (`true`) or unmarks the gestures of this pass as held by the canvas.
pub fn set_held_by_canvas(ctx: &Context, held: bool) {
    ctx.data_mut(|d| {
        if held {
            d.insert_temp(key(), true);
        } else {
            d.remove::<bool>(key());
        }
    });
}

/// Whether the canvas holds the scroll and zoom gestures of this pass: views drawn inside a
/// canvas frame then do not scroll or zoom from them.
pub fn held_by_canvas(ctx: &Context) -> bool {
    ctx.data(|d| d.get_temp::<bool>(key()).unwrap_or(false))
}
