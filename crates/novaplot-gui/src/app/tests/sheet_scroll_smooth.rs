//! Read the shapes from the input frame itself. An extra idle frame between wheel events
//! and measurements hides differences between the offset used for layout and the next offset.

use super::*;
use egui::{Event, Pos2, Rect, TouchPhase, Vec2};
use std::collections::BTreeMap;

fn sheet() -> novaplot_session::Workbook {
    let columns = (0..24)
        .map(|c| {
            let mut col = novaplot_data::Column::from_text((0..60).map(|r| {
                let suffix = if r % 2 == 1 { "s" } else { "" };
                format!("v{c}r{r}{suffix}")
            }))
            .named(format!("H{c}"));
            col.meta.display.width = Some(72.0);
            col
        })
        .collect();
    novaplot_session::Workbook {
        name: "Gesture".into(),
        columns,
        doc: Default::default(),
        metadata: Vec::new(),
        sheet: String::new(),
        view: Default::default(),
    }
}

fn wheel(at: Pos2, delta: Vec2, phase: TouchPhase) -> Vec<Event> {
    vec![
        Event::PointerMoved(at),
        Event::MouseWheel {
            unit: egui::MouseWheelUnit::Point,
            delta,
            modifiers: egui::Modifiers::NONE,
            phase,
        },
    ]
}

type Geometry = BTreeMap<String, (Rect, Rect)>;

fn geometry(output: &egui::FullOutput, band: Rect, gutter: f32) -> Geometry {
    let mut positions = Geometry::new();
    for (name, rect, clip) in frame_texts(output) {
        let visible = rect.intersect(clip);
        if !visible.is_positive() || !band.contains(visible.center()) {
            continue;
        }
        let row_title = ["Long Name", "Units", "Comments", "F(x)=", "Sparkline"].contains(&name)
            || name.parse::<usize>().is_ok() && rect.left() < gutter;
        if row_title || cell_index(name).is_some() || header_index(name).is_some() {
            assert!(
                positions.insert(name.to_owned(), (rect, clip)).is_none(),
                "{name} drawn twice"
            );
        }
    }
    positions
}

fn header_index(s: &str) -> Option<usize> {
    s.strip_prefix('H')?.split_once(" (")?.0.parse().ok()
}

fn cell_index(s: &str) -> Option<(usize, usize)> {
    let (col, row) = s.strip_prefix('v')?.split_once('r')?;
    Some((col.parse().ok()?, row.trim_end_matches('s').parse().ok()?))
}

fn snapshot(app: &mut NovaplotApp, win: usize, events: Vec<Event>) -> egui::FullOutput {
    let input = input_in(app, win, events);
    frame_in(app, win, input)
}

fn fixture(canvas: bool, zoom: f32, freeze: usize, filter: bool) -> (NovaplotApp, usize) {
    let mut wb = sheet();
    wb.view.freeze_headers_only = freeze == 1;
    if freeze == 2 {
        wb.view.frozen_columns = 1;
        wb.view.frozen_rows = 1;
    }
    let mut app = empty_app();
    session_mut(&mut app).add_workbook(wb);
    if filter {
        let cond = novaplot_session::sheet_view::FilterKind::Contains
            .condition("s", "")
            .unwrap();
        app.session.set_column_filter(0, "H0", Some(cond)).unwrap();
    }
    app.open(Tab::Workbook(0));
    run_frame(&mut app, vec![]);
    let owner = app.frame_owner(Tab::Workbook(0)).unwrap();
    let win = if canvas {
        app.session
            .set_frame_state_in(owner, "", novaplot_session::FrameState::Normal)
            .unwrap();
        app.session.move_frame(owner, [8, 8, 480, 550]).unwrap();
        run_frame(&mut app, vec![]);
        click_frame(&mut app, Tab::Workbook(0));
        0
    } else {
        open_window(&mut app, WindowKind::Document(owner))
    };
    app.windows[win].grids.entry(0).or_default().set_zoom(zoom);
    for _ in 0..10 {
        run_frame_in(&mut app, win, vec![]);
    }
    (app, win)
}

fn close(a: f32, b: f32) {
    assert!((a - b).abs() <= 1.1, "{a} vs {b}");
}

// Each rendered header paints a filter icon with the cell's clip, including a column
// with just a sliver visible. These clips must tile the strip beside the gutter exactly.
fn header_clips(out: &egui::FullOutput, y: f32) -> Vec<egui::Rangef> {
    let mut clips: Vec<_> = frame_texts(out)
        .filter(|(name, _, clip)| *name == crate::icons::IC_FILTER && clip.y_range().contains(y))
        .map(|(_, _, clip)| clip.x_range())
        .collect();
    clips.sort_by(|a, b| a.min.total_cmp(&b.min));
    clips
}

fn probe(canvas: bool, zoom: f32, freeze: usize, filter: bool) {
    let (mut app, win) = fixture(canvas, zoom, freeze, filter);
    let output = snapshot(&mut app, win, vec![]);
    let header = frame_texts(&output)
        .find(|(t, _, _)| header_index(t) == Some(0))
        .unwrap()
        .1;
    let label = frame_texts(&output)
        .find(|(t, _, _)| *t == "Long Name")
        .unwrap()
        .1;
    let band = Rect::from_min_max(
        egui::pos2(label.left() - 0.1, header.top() - 1.0),
        SCREEN.to_pos2(),
    );
    let initial = geometry(&output, band, header.left());
    let gutter_edge = initial["Long Name"].1.right();
    let right = header_clips(&output, header.center().y).last().unwrap().max;
    let x = header.left();
    let pitch_x = initial
        .iter()
        .find(|(t, _)| header_index(t) == Some(1))
        .unwrap()
        .1
        .0
        .left()
        - x;
    let row_name = |r| format!("v0r{r}{}", if r % 2 == 1 { "s" } else { "" });
    let r0 = usize::from(filter);
    let step = 1 + r0;
    let y = initial[&row_name(r0)].0.top();
    let pitch_y = initial[&row_name(r0 + step)].0.top() - y;
    let at = egui::pos2(x + 25.0, y + 6.0);
    let mut previous = Vec2::ZERO;
    let mut last = Geometry::new();
    let mut preceding_speed = 0.0_f32;
    for i in 0..100 {
        let (speed, phase) = match i {
            0 => (0.0, TouchPhase::Start),
            1..=12 => (1.25, TouchPhase::Move),
            13..=35 => (16.5, TouchPhase::Move),
            36 => (0.0, TouchPhase::End),
            37..=50 => (10.0 * 0.79_f32.powi(i - 37), TouchPhase::Move),
            51 => (0.0, TouchPhase::Start),
            52..=91 => (110.0, TouchPhase::Move),
            92 => (0.0, TouchPhase::End),
            _ => (0.0, TouchPhase::Move),
        };
        let out = snapshot(
            &mut app,
            win,
            wheel(at, egui::vec2(-speed, -speed * 0.7), phase),
        );
        let current = geometry(&out, band, x);
        let clips = header_clips(&out, header.center().y);
        close(clips[0].min, gutter_edge);
        for pair in clips.windows(2) {
            close(pair[0].max, pair[1].min);
        }
        close(clips.last().unwrap().max, right);
        let mut dx = None;
        let mut dy = None;
        for (t, (rect, clip)) in &current {
            if let Some(c) = header_index(t) {
                close(rect.top(), header.top());
                let displacement = x + c as f32 * pitch_x - rect.left();
                if freeze == 2 && c == 0 {
                    close(displacement, 0.0);
                } else {
                    close(*dx.get_or_insert(displacement), displacement);
                }
            } else if let Some((c, r)) = cell_index(t) {
                assert!(!filter || r % 2 == 1);
                let displacement = y + ((r - r0) / step) as f32 * pitch_y - rect.top();
                if freeze == 2 && r == r0 {
                    close(displacement, 0.0);
                } else {
                    close(*dy.get_or_insert(displacement), displacement);
                }
                if let Some((h, hc)) = current
                    .iter()
                    .find(|(t, _)| header_index(t) == Some(c))
                    .map(|(_, v)| v)
                {
                    close(rect.left(), h.left());
                    close(clip.left(), hc.left());
                    close(clip.right(), hc.right());
                }
                if let Some((number, nc)) = current.get(&(r + 1).to_string()) {
                    close(rect.top(), number.top());
                    assert!(nc.right() <= clip.left() + 0.1);
                }
            } else if let Some((before, _)) = initial.get(t) {
                close(rect.left(), before.left());
                if freeze > 0 && t.parse::<usize>().is_err() {
                    close(rect.top(), before.top());
                }
            }
        }
        let offset = egui::vec2(dx.unwrap(), dy.unwrap());
        assert!(
            offset.x >= previous.x - 0.1 && offset.y >= previous.y - 0.1,
            "frame {i}: {previous} -> {offset}"
        );
        // egui smooths large unphased wheel deltas over subsequent moves. The first
        // momentum step can still contribute while smaller raw deltas arrive.
        let momentum = if (37..=51).contains(&i) { 12.0 } else { 0.0 };
        let limit = speed.max(preceding_speed).max(momentum) + 2.0;
        assert!(
            offset.x - previous.x <= limit && offset.y - previous.y <= limit,
            "jump at frame {i}: {previous} -> {offset} (limit {limit})"
        );
        if i >= 93 {
            assert_eq!(offset, previous, "scroll continues at the end");
        }
        preceding_speed = speed;
        previous = offset;
        last = current;
    }
    assert!(previous.x > 0.0 && previous.y > 0.0);
    let (corner, clip) = last["v23r59s"];
    assert!(
        clip.contains_rect(corner),
        "last value {corner:?} clipped by {clip:?}"
    );
    close(
        clip.right().min(corner.left() + 72.0 * zoom),
        corner.left() + 72.0 * zoom,
    );
    let mut rested = false;
    for i in 0..60 {
        let out = snapshot(&mut app, win, vec![]);
        assert_eq!(geometry(&out, band, x), last);
        if i >= 12
            && !out.viewport_output[&app.windows[win].id]
                .repaint_delay
                .is_zero()
        {
            rested = true;
            break;
        }
    }
    assert!(rested, "idle worksheet keeps requesting immediate repaints");
    click_at_in(&mut app, win, corner.center(), 1);
    assert_eq!(
        app.windows[win].grids[&0].cursor_data_cell(),
        Some((23, 59))
    );
    run_frame_in(&mut app, win, wheel(at, Vec2::ZERO, TouchPhase::Start));
    for _ in 0..10 {
        run_frame_in(
            &mut app,
            win,
            wheel(at, egui::vec2(500.0, 500.0), TouchPhase::Move),
        );
    }
    let out = snapshot(&mut app, win, wheel(at, Vec2::ZERO, TouchPhase::End));
    let home = geometry(&out, band, x);
    close(home[&row_name(r0)].0.left(), x);
    close(home[&row_name(r0)].0.top(), y);
}

#[test]
fn sheet_scroll_smooth_through_contact_momentum_and_the_last_cell() {
    for canvas in [false, true] {
        for zoom in [1.0, 2.0] {
            for freeze in 0..3 {
                for filter in [false, true] {
                    probe(canvas, zoom, freeze, filter);
                }
            }
        }
    }
}

#[test]
fn canvas_sheet_gesture_owner_survives_crossing_a_frame_and_momentum() {
    let (mut app, _) = fixture(true, 1.0, 0, false);
    let blank = app.canvas.area.right_bottom() - egui::vec2(12.0, 12.0);
    let inside = title_bar(&mut app, Tab::Workbook(0)).left_bottom() + egui::vec2(180.0, 175.0);
    let offset = app.canvas.views[""].offset;
    let mut start = wheel(blank, Vec2::ZERO, TouchPhase::Start);
    start.push(Event::PointerMoved(inside));
    run_frame(&mut app, start);
    idle(&mut app, 20);
    for _ in 0..8 {
        run_frame(
            &mut app,
            wheel(inside, egui::vec2(-0.25, -0.375), TouchPhase::Move),
        );
    }
    run_frame(&mut app, wheel(inside, Vec2::ZERO, TouchPhase::End));
    // macOS can send another Start for the inertial phase.
    run_frame(&mut app, wheel(inside, Vec2::ZERO, TouchPhase::Start));
    run_frame(
        &mut app,
        wheel(inside, egui::vec2(-0.5, -0.5), TouchPhase::Move),
    );
    run_frame(&mut app, wheel(inside, Vec2::ZERO, TouchPhase::End));
    let panned = app.canvas.views[""].offset;
    assert_eq!(panned - offset, egui::vec2(-2.5, -3.5));

    // A new contact immediately after the tail belongs to the workbook.
    run_frame(&mut app, wheel(inside, Vec2::ZERO, TouchPhase::Start));
    let value = |app: &mut NovaplotApp| text_rect(app, "v2r3s").min;
    let before = value(&mut app);
    for _ in 0..6 {
        run_frame(
            &mut app,
            wheel(blank, egui::vec2(-2.0, -3.0), TouchPhase::Move),
        );
    }
    run_frame(&mut app, wheel(blank, Vec2::ZERO, TouchPhase::End));
    run_frame(
        &mut app,
        wheel(blank, egui::vec2(-1.0, -1.0), TouchPhase::Move),
    );
    let after = value(&mut app);
    assert_eq!(app.canvas.views[""].offset, panned);
    close(before.x - after.x, 13.0);
    close(before.y - after.y, 19.0);
}

#[test]
fn sheet_scroll_million_rows_lays_out_only_the_visible_rows_and_rests() {
    let mut wb = sheet();
    wb.columns = vec![novaplot_data::Column::from_f64(vec![0.25; 1_000_000]).named("X")];
    wb.view.frozen_rows = 1;
    let ctx = egui::Context::default();
    let mut grid = crate::workbook_view::GridState::default();
    grid.set_revision(1);
    let draw = |grid: &mut crate::workbook_view::GridState, events| {
        let mut out = ctx.run_ui(input(events), |ui| {
            crate::workbook_view::show(ui, 0, &wb, grid);
        });
        out.textures_delta.clear();
        out
    };
    draw(&mut grid, vec![]);
    grid.go_to(0, 999_999);
    let at = egui::pos2(95.0, 400.0);
    for _ in 0..5 {
        draw(&mut grid, vec![]);
    }
    let mut last = Vec::new();
    for i in 0..65 {
        let events = match i {
            0 => wheel(at, Vec2::ZERO, TouchPhase::Start),
            1..=15 => wheel(at, egui::vec2(0.0, 3.25), TouchPhase::Move),
            16 => wheel(at, Vec2::ZERO, TouchPhase::End),
            _ => vec![],
        };
        let out = draw(&mut grid, events);
        let rows: Vec<_> = frame_texts(&out)
            .filter_map(|(t, rect, _)| Some((t.parse::<usize>().ok()?, rect)))
            .collect();
        assert!(rows.len() < 55 && rows.len() > 5);
        assert!(rows.iter().any(|(r, _)| *r > 999_950));
        if i == 0 {
            assert!(rows.iter().any(|(r, _)| *r == 1_000_000));
        }
        if i > 50 {
            assert_eq!(rows, last);
            assert!(
                !out.viewport_output[&egui::ViewportId::ROOT]
                    .repaint_delay
                    .is_zero()
            );
        }
        last = rows;
    }
}
