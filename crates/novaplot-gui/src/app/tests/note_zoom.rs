use super::*;

#[test]
fn pinching_scales_note_text_in_both_directions() {
    check_pinch("Zoom sample");
    check_pinch(&format!(
        "{}\nZoom sample",
        "A paragraph with enough words to wrap across lines. ".repeat(30)
    ));
}

fn check_pinch(note: &str) {
    let mut app = super::notes::app_with_note(note);
    let id = app.session.project.notes[0].doc.id;
    app.session.move_frame(id, [10, 10, 300, 180]).unwrap();
    let pointer = app.canvas.area.min + egui::vec2(4.0, 4.0);
    let mut sample = |events| {
        let mut raw = input(events);
        raw.viewports
            .get_mut(&egui::ViewportId::ROOT)
            .unwrap()
            .native_pixels_per_point = Some(2.0);
        let out = frame(&mut app, raw);
        let (_, rect, clip) = frame_texts(&out)
            .find(|(s, _, _)| *s == "Zoom sample")
            .expect("the last line of the note is drawn");
        assert!(
            clip.expand(0.5).contains_rect(rect),
            "{rect:?} outside {clip:?}"
        );
        rect.height()
    };
    let mut previous = sample(vec![egui::Event::PointerMoved(pointer)]);
    for factor in [0.8, 1.25, 1.2, 1.2, 1.2, 0.9, 0.9, 0.9, 0.9, 0.9] {
        let height = sample(vec![egui::Event::Zoom(factor)]);
        if factor > 1.0 {
            assert!(height >= previous, "{previous} -> {height}");
        } else {
            assert!(height <= previous, "{previous} -> {height}");
        }
        assert_eq!(height, sample(vec![]));
        if factor == 1.2 && note == "Zoom sample" {
            assert!(height > previous, "short note stopped growing at {height}");
        }
        previous = height;
    }
}
