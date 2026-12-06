//! A pasted CIF retains its line breaks and names its phase in the options pane.

use super::*;

#[test]
fn paste_cif_into_reference_lines() {
    let mut app = test_app();
    let x = &mut app.session.project.workbooks[0].columns[0];
    *x = novaplot_data::Column::from_f64((20..60).map(f64::from).collect::<Vec<_>>())
        .with_meta(x.meta.clone());
    app.open(Tab::Workbook(0));
    app.grids.entry(0).or_default().select_block(1..2, 0..40);
    command(&mut app, Cmd::XrdReferenceLines).unwrap();
    run_frame(&mut app, vec![]);
    let edit = text_rect(&mut app, "Paste CIF or CSV");
    click_at(&mut app, edit.center(), 1);
    let cif = include_str!("../../../../novaplot-analysis/tests/data/xrd/aln.cif");
    run_frame(&mut app, vec![egui::Event::Paste(cif.into())]);
    assert_eq!(app.op_pane.options["text"], cif);
    let start = std::time::Instant::now();
    while app.op_pane.preview().is_none() {
        assert!(
            start.elapsed().as_secs() < 20,
            "timed out waiting for powder pattern"
        );
        run_frame(&mut app, vec![]);
        std::thread::yield_now();
    }
    app.op_pane.preview().unwrap().unwrap();
    text_rect(&mut app, "Phase: Wurtzite AlN");
}
