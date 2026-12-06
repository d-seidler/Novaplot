//! The screenshot backend. Drive the normal UI with a synthetic display and clock,
//! retaining texture uploads between passes just as the native renderer does.

mod raster;
#[cfg(test)]
mod tests;

use super::{NovaplotApp, encode_png};
use egui::{ColorImage, Context, FullOutput, Pos2, RawInput, Rect, Theme, Vec2, ViewportInfo};
use novaplot_session::prefs::DEFAULT_WINDOW_SIZE;
use raster::Textures;
use std::path::PathBuf;
use std::time::Duration;

const FRAME_CAP: u32 = 180;
const STEP: f32 = 1.0 / 30.0;

impl NovaplotApp {
    /// Writes the configured screenshot using only egui and the CPU renderer.
    pub fn save_headless_screenshot(
        path: PathBuf,
        files: Vec<PathBuf>,
        updated_from: Option<String>,
    ) -> Result<(), String> {
        let scale = match std::env::var("NOVAPLOT_SCALE") {
            Ok(value) => value
                .parse::<f32>()
                .map_err(|_| format!("Invalid NOVAPLOT_SCALE '{value}'"))?,
            Err(_) => 2.0,
        };
        let theme = match std::env::var("NOVAPLOT_THEME").as_deref() {
            Ok("light") => Theme::Light,
            _ => Theme::Dark,
        };
        let mut app = Self::demo_window(Context::default())
            .with_env_overrides(false)
            .with_files(files)
            .with_updated_from(updated_from);
        let image = app.render_screenshot(scale, theme)?;
        let png = encode_png(&image).map_err(|e| e.to_string())?;
        std::fs::write(&path, png).map_err(|e| format!("{}: {e}", path.display()))?;
        println!("screenshot saved to {}", path.display());
        Ok(())
    }

    fn render_screenshot(&mut self, scale: f32, theme: Theme) -> Result<ColorImage, String> {
        let window = self.auto_shot.as_ref().map_or(0, |s| s.window);
        let size = if window == 0 {
            DEFAULT_WINDOW_SIZE.into()
        } else {
            self.secondary_viewport(window)
                .inner_size
                .unwrap_or(DEFAULT_WINDOW_SIZE.into())
        };
        let pixels = [
            (size.x * scale).round() as usize,
            (size.y * scale).round() as usize,
        ];
        if !scale.is_finite()
            || pixels.contains(&0)
            || pixels[0].saturating_mul(pixels[1]) > 64 * 1024 * 1024
        {
            return Err(format!(
                "NOVAPLOT_SCALE {scale} gives an unsupported image size {pixels:?}"
            ));
        }

        let ctx = self.ctx.clone();
        let mut textures = Textures::default();
        let settle = f64::from(ctx.global_style().animation_time) * 4.0 + 0.25;
        for frame in 0..FRAME_CAP {
            let time = f64::from(frame) * f64::from(STEP);
            // The root pass polls jobs and updates shared state, including for document windows.
            if window != 0 {
                let mut root =
                    self.screenshot_pass(0, DEFAULT_WINDOW_SIZE.into(), scale, theme, time, false);
                textures.update(&mut root.textures_delta);
                textures.free(&mut root.textures_delta);
            }
            let mut out = self.screenshot_pass(window, size, scale, theme, time, true);
            textures.update(&mut out.textures_delta);
            let busy = !self.session.jobs.running().is_empty();
            // Delayed repaints (e.g. a blinking caret or a toast expiring) allow an idle frame.
            let repaint = out.viewport_output[&self.windows[window].id].repaint_delay;
            if frame + 1 == FRAME_CAP || (time >= settle && !busy && !repaint.is_zero()) {
                let meshes = ctx.tessellate(out.shapes, out.pixels_per_point);
                let image = textures.paint(&meshes, pixels, out.pixels_per_point);
                textures.free(&mut out.textures_delta);
                return image;
            }
            textures.free(&mut out.textures_delta);
            if busy {
                std::thread::sleep(Duration::from_secs_f32(STEP));
            }
        }
        unreachable!("captured at the frame cap")
    }

    fn screenshot_pass(
        &mut self,
        win: usize,
        size: Vec2,
        scale: f32,
        theme: Theme,
        time: f64,
        focused: bool,
    ) -> FullOutput {
        let ctx = self.ctx.clone();
        let id = self.windows[win].id;
        let rect = Rect::from_min_size(Pos2::ZERO, size);
        let mut input = RawInput {
            viewport_id: id,
            screen_rect: Some(rect),
            system_theme: Some(theme),
            time: Some(time),
            predicted_dt: STEP,
            focused,
            ..Default::default()
        };
        input.viewports.insert(
            id,
            ViewportInfo {
                parent: (win != 0).then_some(egui::ViewportId::ROOT),
                native_pixels_per_point: Some(scale),
                inner_rect: Some(rect),
                outer_rect: Some(rect),
                focused: Some(focused),
                ..Default::default()
            },
        );
        if focused {
            self.screenshot_input(&ctx, &mut input);
        }
        ctx.run_ui(input, |ui| {
            if win == 0 {
                self.frame(ui);
            } else {
                self.win = win;
                self.window_pass(ui);
                self.win = 0;
            }
        })
    }
}
