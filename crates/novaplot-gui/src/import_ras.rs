//! The Rigaku page of the import dialog, for `.ras` and SmartLab `.asc` files with several
//! scan blocks: whether the blocks become one sheet each or one matrix sheet (X and one
//! intensity column per block, named by the changing axis), with the sheets that result.

use std::path::{Path, PathBuf};

use egui::RichText;
use novaplot_io::Imported;
use novaplot_io::ras::RasLayout;

/// Whether `path` is read as a Rigaku RAS or SmartLab ASCII file (by extension or content).
pub fn is_rigaku(path: &Path) -> bool {
    path.extension()
        .is_some_and(|e| e.eq_ignore_ascii_case("ras"))
        || novaplot_io::ras::is_ras_file(path)
        || novaplot_io::smartlab_asc::is_asc_file(path)
}

/// The tables of the Rigaku file `path` laid out as `layout`, or why it cannot be read.
fn read(path: &Path, layout: RasLayout) -> Result<Vec<Imported>, String> {
    let tables = if novaplot_io::smartlab_asc::is_asc_file(path) {
        novaplot_io::smartlab_asc::read_asc(path, layout)
    } else {
        novaplot_io::ras::read_ras_with(path, layout)
    };
    tables.map_err(|e| e.to_string())
}

/// Whether `path` is a Rigaku file with more than one scan block (then the import dialog
/// asks how to lay them out).
pub fn has_several_blocks(path: &Path) -> bool {
    is_rigaku(path) && read(path, RasLayout::Sheets).is_ok_and(|t| t.len() > 1)
}

/// State of the Rigaku page.
#[derive(Debug, Clone)]
pub struct RasPage {
    /// The (first) file.
    path: PathBuf,
    /// Its tables with layout [`Self::read_with`], or why they could not be read.
    tables: Result<Vec<Imported>, String>,
    /// The layout [`Self::tables`] was read with.
    read_with: RasLayout,
}

impl RasPage {
    /// The page for the Rigaku file `path`, read with `layout`.
    pub fn open(path: &Path, layout: RasLayout) -> Self {
        RasPage {
            path: path.to_path_buf(),
            tables: read(path, layout),
            read_with: layout,
        }
    }

    /// Whether the file could be read.
    pub fn ready(&self) -> bool {
        self.tables.is_ok()
    }

    /// Shows the layout choice (edited in `layout`) and the sheets the import makes.
    pub fn show(&mut self, ui: &mut egui::Ui, layout: &mut RasLayout) {
        ui.horizontal(|ui| {
            ui.label("Scan blocks").on_hover_text(
                "Where the scan blocks of the file go: one sheet each, or one sheet with the common X column and one intensity column per block, named by the axis that changes between blocks (e.g. χ = 3.5°), ready for a heatmap or a polar map.",
            );
            ui.radio_value(layout, RasLayout::Sheets, "One sheet per block");
            ui.radio_value(
                layout,
                RasLayout::Matrix,
                "One sheet: X and an intensity column per block",
            );
        });
        if *layout != self.read_with {
            self.tables = read(&self.path, *layout);
            self.read_with = *layout;
        }
        ui.separator();
        match &self.tables {
            Err(e) => crate::notices::banner(ui, e),
            Ok(tables) => {
                for w in tables.iter().flat_map(|t| &t.warnings) {
                    ui.label(RichText::new(w).italics());
                }
                egui::ScrollArea::vertical()
                    .max_height(260.0)
                    .show(ui, |ui| {
                        for t in tables {
                            let rows = t.columns.iter().map(|c| c.len()).max().unwrap_or(0);
                            ui.label(RichText::new(&t.name).strong());
                            let names: Vec<&str> = t
                                .columns
                                .iter()
                                .map(|c| c.meta.long_name.as_str())
                                .collect();
                            ui.label(format!("{rows} rows: {}", names.join(" · ")));
                        }
                    });
            }
        }
    }
}
