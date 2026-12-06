//! Rigaku `.ras` files with several scan blocks through the import dialog: one sheet per
//! block, or one matrix sheet with an intensity column per block.

use super::*;
use novaplot_io::ras::RasLayout;

/// A φ scan at χ = 0°, 3.5° and 7° (three blocks on one φ grid).
fn three_chi_blocks() -> String {
    let mut s = String::from("*RAS_DATA_START\r\n");
    for (k, chi) in ["0.0000", "3.5000", "7.0000"].into_iter().enumerate() {
        s.push_str(&format!(
            "*RAS_HEADER_START\r\n*HW_XG_WAVE_LENGTH_ALPHA1 \"1.540593\"\r\n\
             *MEAS_SCAN_AXIS_X \"Phi\"\r\n*MEAS_SCAN_UNIT_X \"deg\"\r\n\
             *MEAS_COND_AXIS_NAME-0 \"Chi\"\r\n*MEAS_COND_AXIS_POSITION-0 \"{chi}\"\r\n\
             *MEAS_COND_AXIS_UNIT-0 \"deg\"\r\n*RAS_HEADER_END\r\n*RAS_INT_START\r\n"
        ));
        for phi in [0, 90, 180, 270] {
            s.push_str(&format!("{phi}.0 {}.0\r\n", 10 * (k + 1) + phi / 90));
        }
        s.push_str("*RAS_INT_END\r\n");
    }
    s.push_str("*RAS_DATA_END\r\n");
    s
}

/// Dropping a RAS file with several blocks opens the dialog; choosing the matrix layout
/// imports one sheet with φ and one intensity column per χ, and the choice is remembered.
#[test]
fn dropped_multi_block_ras_imports_as_matrix_sheet() {
    let dir = std::env::temp_dir().join(format!("novaplot-gui-ras-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    let f = dir.join("pole.ras");
    std::fs::write(&f, three_chi_blocks()).unwrap();
    let mut app = test_app();
    run_frame(&mut app, vec![]);
    let books = app.session.project.workbooks.len();
    drop_files(&mut app, egui::pos2(40.0, 300.0), &[&f]);
    run_frame(&mut app, vec![]);
    assert!(app.import.open, "several scan blocks ask for the layout");
    assert!(app.import.ras.is_some(), "the Rigaku page");
    text_rect(&mut app, "pole χ=3.5°");

    let at = text_rect(&mut app, "One sheet: X and an intensity column per block").center();
    click_at(&mut app, at, 1);
    run_frame(&mut app, vec![]);
    assert_eq!(app.import.options.ras_layout, RasLayout::Matrix);
    text_rect(&mut app, "4 rows: φ · χ = 0° · χ = 3.5° · χ = 7°");
    keys(&mut app, egui::Key::Enter, egui::Modifiers::NONE);

    assert!(!app.import.open);
    let p = &app.session.project;
    assert_eq!(p.workbooks.len(), books + 1, "one matrix sheet");
    let wb = &p.workbooks[books];
    let names: Vec<&str> = wb
        .columns
        .iter()
        .map(|c| c.meta.long_name.as_str())
        .collect();
    assert_eq!(names, ["φ", "χ = 0°", "χ = 3.5°", "χ = 7°"]);
    assert_eq!(wb.columns[2].to_f64_vec(), [20.0, 21.0, 22.0, 23.0]);
    let remembered = app.remembered_import(&f);
    assert_eq!(remembered.csv.ras_layout, RasLayout::Matrix);
    let _ = std::fs::remove_dir_all(&dir);
}
