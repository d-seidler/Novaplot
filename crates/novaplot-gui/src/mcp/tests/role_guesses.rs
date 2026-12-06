//! Column roles guessed on import (SI-12): the import tool reports them in its result.

use super::*;

/// import_file says which roles and units it guessed; the sheet has them.
#[test]
fn import_file_reports_the_guessed_roles() {
    let dir = temp_folder("role-guesses");
    let f = dir.join("iv.csv");
    std::fs::write(&f, "t (s),U [mV],sigma\n0,1,0.1\n1,2,0.2\n2,3,0.1\n").unwrap();
    let mut h = Headless(Session::new(Project::default()));
    let (e, msg) = tool(&mut h, "import_file", json!({ "path": f }));
    assert!(!e, "{msg}");
    assert!(
        msg.contains("Guessed C as error of B, units from headers."),
        "{msg}"
    );
    let cols = &h.0.project.workbooks[0].columns;
    assert_eq!(cols[2].meta.role, novaplot_data::ColumnRole::YErr);
    assert_eq!(cols[1].meta.units, "mV");
    std::fs::remove_dir_all(&dir).ok();
}
