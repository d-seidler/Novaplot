//! Graph and data export.
//!
//! Graphs go through the scene renderer: PNG, SVG, PDF, EPS and EMF from one layout pass, so
//! the exported figure is the same in every format. [`Session::export_all`] writes many graphs
//! to a folder, [`Session::send_to_office`] puts them into a PowerPoint or Word file, and
//! [`Session::export_sheet`] writes a sheet as CSV, Excel, Parquet, Arrow or JSON.

use std::path::{Path, PathBuf};
use std::sync::Arc;

use novaplot_data::{DataType, Value};
use novaplot_plot::graph::MM_PER_PT;
use novaplot_plot::scene::{DataSource, SceneOptions, build_scene};
use novaplot_render::kurbo::Affine;
use novaplot_render::{Group, Primitive, Scene};

use crate::project::{Project, Workbook};
use crate::{OpResult, Session};

/// File format of a graph export.
#[derive(Debug, Clone, Copy, PartialEq)]
pub enum ExportFormat {
    /// Raster image at `dpi`; `transparent` leaves out the page background.
    Png {
        /// Resolution in dots per inch.
        dpi: f64,
        /// Leave out the page background.
        transparent: bool,
    },
    /// Scalable vector graphics.
    Svg,
    /// Vector PDF.
    Pdf,
    /// Encapsulated PostScript (vector, for LaTeX and older publishing tools).
    Eps,
    /// Enhanced Metafile (vector, for Microsoft Office on Windows).
    Emf,
}

impl ExportFormat {
    /// The format for a file name extension (`png`, `svg`, `pdf`, `eps`, `emf`), PNG at `dpi`.
    pub fn from_extension(path: &Path, dpi: f64) -> Option<ExportFormat> {
        Self::from_name(path.extension()?.to_str()?, dpi)
    }

    /// The format for a name or extension (`png`, `svg`, `pdf`, `eps`, `emf`, any case), PNG
    /// at `dpi`.
    pub fn from_name(name: &str, dpi: f64) -> Option<ExportFormat> {
        match name.to_ascii_lowercase().as_str() {
            "png" => Some(ExportFormat::Png {
                dpi,
                transparent: false,
            }),
            "svg" => Some(ExportFormat::Svg),
            "pdf" => Some(ExportFormat::Pdf),
            "eps" => Some(ExportFormat::Eps),
            "emf" => Some(ExportFormat::Emf),
            _ => None,
        }
    }

    /// The file name extension, without dot.
    pub fn extension(self) -> &'static str {
        match self {
            ExportFormat::Png { .. } => "png",
            ExportFormat::Svg => "svg",
            ExportFormat::Pdf => "pdf",
            ExportFormat::Eps => "eps",
            ExportFormat::Emf => "emf",
        }
    }

    /// Short description for messages (`"PNG at 300 dpi"`, `"EPS"`).
    pub fn describe(self) -> String {
        match self {
            ExportFormat::Png { dpi, .. } => format!("PNG at {dpi} dpi"),
            other => other.extension().to_ascii_uppercase(),
        }
    }
}

/// Size of an exported graph.
#[derive(Debug, Clone, Copy, PartialEq, Default)]
pub enum ExportSize {
    /// The page size of the graph.
    #[default]
    Page,
    /// A given width, the height following the page's aspect ratio ("publishing resize").
    Width {
        /// Figure width in points (1/72 in).
        width_pt: f64,
        /// `true` scales everything, text and line widths included, like a picture;
        /// `false` lays the graph out again on the new page, so text and lines keep their
        /// size in points.
        scale_elements: bool,
    },
    /// Dimensions in points. An omitted dimension follows the page's aspect ratio.
    Dimensions {
        /// Figure width, if specified.
        width_pt: Option<f64>,
        /// Figure height, if specified.
        height_pt: Option<f64>,
    },
}

impl ExportSize {
    /// The output dimensions in points for a page of size `width` × `height`.
    pub fn points(self, width: f64, height: f64) -> (f64, f64) {
        match self {
            Self::Page
            | Self::Dimensions {
                width_pt: None,
                height_pt: None,
            } => (width, height),
            Self::Width { width_pt, .. }
            | Self::Dimensions {
                width_pt: Some(width_pt),
                height_pt: None,
            } => (width_pt, width_pt * height / width),
            Self::Dimensions {
                width_pt: None,
                height_pt: Some(height_pt),
            } => (height_pt * width / height, height_pt),
            Self::Dimensions {
                width_pt: Some(width_pt),
                height_pt: Some(height_pt),
            } => (width_pt, height_pt),
        }
    }
}

/// Largest export width in points (200 in, about 5 m).
const MAX_EXPORT_WIDTH_PT: f64 = 14_400.0;

/// What to put graphs into with [`Session::send_to_office`].
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum OfficeKind {
    /// A PowerPoint presentation, one slide per graph.
    PowerPoint,
    /// A Word document, one picture per graph.
    Word,
}

impl OfficeKind {
    /// The file name extension (`pptx` or `docx`).
    pub fn extension(self) -> &'static str {
        match self {
            OfficeKind::PowerPoint => "pptx",
            OfficeKind::Word => "docx",
        }
    }
}

/// File format of a data export with [`Session::export_sheet`].
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum DataFormat {
    /// Delimited text with names and units rows.
    Csv {
        /// Field delimiter (`b','`, `b';'` or `b'\t'`).
        delimiter: u8,
    },
    /// Excel workbook with all sheets of the workbook.
    Xlsx,
    /// Apache Parquet.
    Parquet,
    /// Apache Arrow IPC file (Feather v2).
    Arrow,
    /// JSON in one of three layouts.
    Json(novaplot_io::JsonLayout),
}

impl DataFormat {
    /// The format for a file name extension: `csv`, `tsv`/`txt` (tab), `xlsx`, `parquet`,
    /// `arrow`/`feather`/`ipc`, `json` (records) and `jsonl`/`ndjson` (one record per line).
    pub fn from_extension(path: &Path) -> Option<DataFormat> {
        use novaplot_io::JsonLayout;
        Some(
            match path.extension()?.to_str()?.to_ascii_lowercase().as_str() {
                "csv" => DataFormat::Csv { delimiter: b',' },
                "tsv" | "txt" => DataFormat::Csv { delimiter: b'\t' },
                "xlsx" => DataFormat::Xlsx,
                "parquet" => DataFormat::Parquet,
                "arrow" | "feather" | "ipc" => DataFormat::Arrow,
                "json" => DataFormat::Json(JsonLayout::Records),
                "jsonl" | "ndjson" => DataFormat::Json(JsonLayout::Lines),
                _ => return None,
            },
        )
    }

    /// Short description for messages.
    pub fn describe(self) -> &'static str {
        use novaplot_io::JsonLayout;
        match self {
            DataFormat::Csv { delimiter: b'\t' } => "tab-separated text",
            DataFormat::Csv { .. } => "CSV",
            DataFormat::Xlsx => "Excel",
            DataFormat::Parquet => "Parquet",
            DataFormat::Arrow => "Arrow/Feather",
            DataFormat::Json(JsonLayout::Records) => "JSON (records)",
            DataFormat::Json(JsonLayout::Columns) => "JSON (columns)",
            DataFormat::Json(JsonLayout::Lines) => "NDJSON",
        }
    }
}

/// `name` made safe as a file name: path separators, characters Windows forbids and control
/// characters become `_`, leading and trailing dots and spaces are dropped.
fn file_safe(name: &str) -> String {
    let s: String = name
        .chars()
        .map(|c| {
            if c.is_control() || matches!(c, '/' | '\\' | ':' | '*' | '?' | '"' | '<' | '>' | '|') {
                '_'
            } else {
                c
            }
        })
        .collect();
    let s = s.trim_matches(|c: char| c == '.' || c.is_whitespace());
    if s.is_empty() {
        "graph".into()
    } else {
        s.into()
    }
}

/// Files rendered on a worker, awaiting publication on the job owner's thread.
struct ExportBatch {
    staging: PathBuf,
    created_dirs: Vec<PathBuf>,
    files: Vec<(PathBuf, PathBuf)>,
    message: String,
}

impl ExportBatch {
    fn new(dir: &Path) -> OpResult<Self> {
        use std::sync::atomic::{AtomicU64, Ordering};
        static NEXT: AtomicU64 = AtomicU64::new(0);
        let mut created_dirs = Vec::new();
        let missing: Vec<_> = dir
            .ancestors()
            .take_while(|d| !d.as_os_str().is_empty() && !d.exists())
            .collect();
        for path in missing.into_iter().rev() {
            match std::fs::create_dir(path) {
                Ok(()) => created_dirs.push(path.to_owned()),
                Err(e) if e.kind() == std::io::ErrorKind::AlreadyExists && path.is_dir() => {}
                Err(e) => {
                    Self::remove_empty_dirs(&created_dirs);
                    return Err(format!("Could not create {}: {e}", path.display()));
                }
            }
        }
        loop {
            let id = NEXT.fetch_add(1, Ordering::Relaxed);
            let staging = dir.join(format!(".novaplot-export-{}-{id}", std::process::id()));
            match std::fs::create_dir(&staging) {
                Ok(()) => {
                    return Ok(Self {
                        staging,
                        created_dirs,
                        files: Vec::new(),
                        message: String::new(),
                    });
                }
                Err(e) if e.kind() == std::io::ErrorKind::AlreadyExists => continue,
                Err(e) => {
                    Self::remove_empty_dirs(&created_dirs);
                    return Err(format!("Could not create {}: {e}", staging.display()));
                }
            }
        }
    }

    fn remove_empty_dirs(dirs: &[PathBuf]) {
        for path in dirs.iter().rev() {
            let _ = std::fs::remove_dir(path);
        }
    }

    fn publish(mut self) -> OpResult {
        for (src, dst) in &self.files {
            std::fs::rename(src, dst)
                .map_err(|e| format!("Could not write {}: {e}", dst.display()))?;
        }
        Ok(std::mem::take(&mut self.message))
    }
}

impl Drop for ExportBatch {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.staging);
        Self::remove_empty_dirs(&self.created_dirs);
    }
}

/// Creates the parent folder of `path` and writes `bytes`.
fn write_with_dir(path: &Path, bytes: &[u8]) -> OpResult<()> {
    if let Some(dir) = path.parent().filter(|d| !d.as_os_str().is_empty()) {
        std::fs::create_dir_all(dir)
            .map_err(|e| format!("Could not create {}: {e}", dir.display()))?;
    }
    std::fs::write(path, bytes).map_err(|e| format!("Could not write {}: {e}", path.display()))
}

/// Plots read sheets by name; a group view (`Book1 | G = a`, the source of a grouped plot)
/// shows only the rows of its group (see [`crate::grouping`]).
impl DataSource for Project {
    fn values(&self, book: &str, column: &str) -> Option<Arc<[f64]>> {
        self.source_values(book, column).map(Into::into)
    }

    fn label(&self, book: &str, column: &str) -> Option<(String, String)> {
        self.column(book, column)
            .map(|c| (c.meta.long_name.clone(), c.meta.units.clone()))
    }

    fn texts(&self, book: &str, column: &str) -> Option<Arc<[String]>> {
        let (wb, rows) = self.source_rows(book)?;
        let c = wb.column(column)?;
        if !matches!(c.data_type(), DataType::Text | DataType::Categorical) {
            return None;
        }
        let texts = c.values().into_iter().map(|v| match v {
            Value::Text(s) | Value::Category(s) => s.to_string(),
            _ => String::new(),
        });
        Some(match rows {
            None => texts.collect(),
            Some(rows) => crate::grouping::pick_texts(&texts.collect::<Vec<_>>(), &rows),
        })
    }

    fn is_datetime(&self, book: &str, column: &str) -> bool {
        self.column(book, column)
            .is_some_and(|c| c.data_type() == DataType::DateTime)
    }
}

impl Session {
    /// Exports graph `graph` to `path` in `format` at its page size. Returns a message for
    /// the user.
    pub fn export_graph(&self, graph: usize, path: &Path, format: ExportFormat) -> OpResult {
        self.export_graph_sized(graph, path, format, ExportSize::Page)
    }

    /// Exports graph `graph` to `path` in `format` at `size`. Returns a message for the user.
    pub fn export_graph_sized(
        &self,
        graph: usize,
        path: &Path,
        format: ExportFormat,
        size: ExportSize,
    ) -> OpResult {
        let scene = self.export_scene(graph, format, size)?;
        let name = &self.graph(graph)?.name;
        let bytes = render(&scene, format).map_err(|e| format!("Could not render {name}: {e}"))?;
        write_with_dir(path, &bytes)?;
        Ok(format!(
            "Exported {name} as {} ({:.1} × {:.1} cm) to {} ({} kB).",
            format.describe(),
            scene.width_pt * 2.54 / 72.0,
            scene.height_pt * 2.54 / 72.0,
            path.display(),
            bytes.len().div_ceil(1024)
        ))
    }

    /// Graph `graph` rendered as a PNG in memory (for AI clients that look at a graph without
    /// a file or a visible window), at `dpi` and `size`, on its page background unless
    /// `transparent`. Returns the PNG bytes and the image size in pixels.
    pub fn graph_png(
        &self,
        graph: usize,
        dpi: f64,
        transparent: bool,
        size: ExportSize,
    ) -> OpResult<(Vec<u8>, (u32, u32))> {
        if !(dpi.is_finite() && dpi > 0.0) {
            return Err(format!("'dpi' must be positive, got {dpi}."));
        }
        let format = ExportFormat::Png { dpi, transparent };
        let scene = self.export_scene(graph, format, size)?;
        let px = |pt: f64| (pt / 72.0 * dpi).round().max(1.0) as u32;
        let (w, h) = (px(scene.width_pt), px(scene.height_pt));
        if u64::from(w) * u64::from(h) > MAX_IMAGE_PIXELS {
            return Err(format!(
                "The image would be {w} × {h} pixels; choose a lower 'dpi' or a smaller width (at most {} megapixels).",
                MAX_IMAGE_PIXELS / 1_000_000
            ));
        }
        let name = &self.graph(graph)?.name;
        let bytes = render(&scene, format).map_err(|e| format!("Could not render {name}: {e}"))?;
        Ok((bytes, (w, h)))
    }

    /// The scene of graph `graph` as exported in `format` at `size`.
    fn export_scene(
        &self,
        graph: usize,
        format: ExportFormat,
        size: ExportSize,
    ) -> OpResult<Scene> {
        let mut g = self.graph(graph)?.clone();
        if let ExportFormat::Png {
            transparent: true, ..
        } = format
        {
            g.page.background.visible = false;
        }
        if matches!(size, ExportSize::Dimensions { .. }) {
            let (width, height) = size.points(g.page.width_pt(), g.page.height_pt());
            if [width, height]
                .iter()
                .any(|&n| !(n > 0.0 && n <= MAX_EXPORT_WIDTH_PT))
            {
                return Err(format!(
                    "Choose export dimensions above 0 and at most {MAX_EXPORT_WIDTH_PT} pt."
                ));
            }
            g.page.width = width * MM_PER_PT;
            g.page.height = height * MM_PER_PT;
        }
        let ExportSize::Width {
            width_pt,
            scale_elements,
        } = size
        else {
            return Ok(build_scene(&g, &self.project, &SceneOptions::default()).scene);
        };
        if !(width_pt.is_finite() && width_pt > 0.0 && width_pt <= MAX_EXPORT_WIDTH_PT) {
            return Err(format!(
                "Choose an export width between 0 and {:.0} cm.",
                MAX_EXPORT_WIDTH_PT * 2.54 / 72.0
            ));
        }
        let s = width_pt / g.page.width_pt();
        if !(s.is_finite() && s > 0.0) {
            return Err(format!("{} has no usable page size.", g.name));
        }
        if scale_elements {
            let mut scene = build_scene(&g, &self.project, &SceneOptions::default()).scene;
            let mut group = Group::new().with_transform(Affine::scale(s));
            for item in std::mem::take(&mut scene.items) {
                group.push(item);
            }
            scene.items.push(Primitive::Group(group));
            scene.width_pt *= s;
            scene.height_pt *= s;
            Ok(scene)
        } else {
            g.page.width = width_pt * MM_PER_PT;
            g.page.height *= s;
            Ok(build_scene(&g, &self.project, &SceneOptions::default()).scene)
        }
    }

    /// Exports graphs `graphs` (all graphs if empty) into folder `dir`, one file each in
    /// `format` at `size`. File names come from `pattern`, where `{graph}` is the graph name
    /// and `{n}` its number in the batch (1, 2, … in the order of a presentation, see
    /// [`Self::batch_paths`]); the extension is added. Names that come
    /// out the same get `-2`, `-3`, … appended. Returns a summary listing the files written.
    pub fn export_all(
        &self,
        graphs: &[usize],
        dir: &Path,
        format: ExportFormat,
        size: ExportSize,
        pattern: &str,
    ) -> OpResult {
        self.export_all_with_progress(graphs, dir, format, size, pattern, None)
    }

    /// Exports a batch as in [`Self::export_all`], checking cancellation between graphs.
    pub fn export_all_with_progress(
        &self,
        graphs: &[usize],
        dir: &Path,
        format: ExportFormat,
        size: ExportSize,
        pattern: &str,
        progress: Option<&crate::jobs::Progress>,
    ) -> OpResult {
        self.prepare_export(graphs, dir, format, size, pattern, progress)?
            .publish()
    }

    /// Renders the graphs of the current snapshot in a job. The owner publishes the files
    /// in [`Self::poll_jobs`] if the graphs and their source sheets still match the snapshot.
    pub fn spawn_export_all(
        &mut self,
        graphs: Vec<usize>,
        dir: PathBuf,
        format: ExportFormat,
        size: ExportSize,
        pattern: String,
    ) -> crate::jobs::JobId {
        let mut inputs = Vec::new();
        for (i, graph) in self.project.graphs.iter().enumerate() {
            if graphs.is_empty() || graphs.contains(&i) {
                inputs.push(graph.doc.id);
                for plot in graph.layers.iter().flat_map(|l| &l.plots) {
                    inputs.extend(plot.data_refs().into_iter().filter_map(|(_, source, _)| {
                        self.project.source_sheet(source).map(|w| w.doc.id)
                    }));
                }
            }
        }
        inputs.sort_unstable();
        inputs.dedup();
        self.spawn_job_in(
            "Export all graphs",
            crate::jobs::JobKind::Run,
            &inputs,
            None,
            move |project, progress| {
                let snapshot = Self::new(project.clone());
                let batch = snapshot.prepare_export(
                    &graphs,
                    &dir,
                    format,
                    size,
                    &pattern,
                    Some(progress),
                )?;
                Ok(Box::new(move |_| batch.publish()))
            },
        )
    }

    fn prepare_export(
        &self,
        graphs: &[usize],
        dir: &Path,
        format: ExportFormat,
        size: ExportSize,
        pattern: &str,
        progress: Option<&crate::jobs::Progress>,
    ) -> OpResult<ExportBatch> {
        let paths = self.batch_paths(graphs, dir, format, pattern)?;
        let count = paths.len();
        if let Some(p) = progress {
            p.check()?;
        }
        let mut batch = ExportBatch::new(dir)?;
        let mut bytes = 0;
        for (i, (g, path)) in paths.into_iter().enumerate() {
            if let Some(p) = progress {
                p.check()?;
                p.set(i as f32 / count as f32);
                p.set_text(self.project.graphs[g].name.clone());
            }
            let name = &self.project.graphs[g].name;
            let scene = self.export_scene(g, format, size)?;
            let data =
                render(&scene, format).map_err(|e| format!("Could not render {name}: {e}"))?;
            let staged = batch.staging.join(i.to_string());
            write_with_dir(&staged, &data)?;
            bytes += data.len();
            batch.files.push((staged, path));
        }
        if let Some(p) = progress {
            p.check()?;
            p.set(1.0);
        }
        let list: Vec<String> = batch
            .files
            .iter()
            .filter_map(|(_, p)| p.file_name())
            .map(|f| f.to_string_lossy().into_owned())
            .collect();
        batch.message = format!(
            "Exported {} graph(s) as {} to {} ({} kB): {}.",
            count,
            format.describe(),
            dir.display(),
            bytes.div_ceil(1024),
            list.join(", ")
        );
        Ok(batch)
    }

    /// The files [`Self::export_all`] writes, without writing them: `(graph, path)` for
    /// graphs `graphs` (all graphs if empty), in the order of a presentation: folder by
    /// folder, each in [`Project::presentation_order`].
    pub fn batch_paths(
        &self,
        graphs: &[usize],
        dir: &Path,
        format: ExportFormat,
        pattern: &str,
    ) -> OpResult<Vec<(usize, PathBuf)>> {
        let all: Vec<usize> = (0..self.project.graphs.len()).collect();
        let graphs = if graphs.is_empty() { &all[..] } else { graphs };
        if graphs.is_empty() {
            return Err("The project has no graphs to export.".into());
        }
        // Numbered in the order of a presentation, folder by folder.
        let rank = self.presentation_ranks();
        let mut graphs = graphs.to_vec();
        graphs.sort_by_key(|g| rank.get(g).copied().unwrap_or(usize::MAX));
        let pattern = if pattern.trim().is_empty() {
            "{graph}"
        } else {
            pattern
        };
        let ext = format.extension();
        let mut used = std::collections::HashSet::new();
        let mut out = Vec::with_capacity(graphs.len());
        for (n, &g) in graphs.iter().enumerate() {
            let name = &self.graph(g)?.name;
            let stem = file_safe(
                &pattern
                    .replace("{graph}", name)
                    .replace("{n}", &(n + 1).to_string()),
            );
            let mut file = format!("{stem}.{ext}");
            let mut k = 2;
            while !used.insert(file.to_lowercase()) {
                file = format!("{stem}-{k}.{ext}");
                k += 1;
            }
            out.push((g, dir.join(file)));
        }
        Ok(out)
    }

    /// The position of every graph in the order of a presentation of the whole project: the
    /// folders in their sorted order (top level first), the graphs of each in
    /// [`Project::presentation_order`].
    fn presentation_ranks(&self) -> std::collections::HashMap<usize, usize> {
        let mut folders = self.project.folders();
        if !folders.iter().any(String::is_empty) {
            folders.insert(0, String::new());
        }
        folders
            .iter()
            .flat_map(|f| self.project.presentation_order(f))
            .enumerate()
            .map(|(rank, g)| (g, rank))
            .collect()
    }

    /// Writes graphs `graphs` (all graphs if empty) to a PowerPoint presentation (one slide
    /// per graph, titled with its name) or a Word document (one picture per graph with its
    /// name as caption) at `path`. The pictures are EMF, so they stay vector graphics in
    /// Office. Returns a message for the user.
    pub fn send_to_office(&self, graphs: &[usize], kind: OfficeKind, path: &Path) -> OpResult {
        let all: Vec<usize> = (0..self.project.graphs.len()).collect();
        let graphs = if graphs.is_empty() { &all[..] } else { graphs };
        if graphs.is_empty() {
            return Err("The project has no graphs to send.".into());
        }
        let mut images = Vec::with_capacity(graphs.len());
        for &g in graphs {
            let name = self.graph(g)?.name.clone();
            let scene = self.export_scene(g, ExportFormat::Emf, ExportSize::Page)?;
            let emf = novaplot_render::render_emf(&scene)
                .map_err(|e| format!("Could not render {name}: {e}"))?;
            images.push(novaplot_io::OfficeImage {
                png: Vec::new(),
                emf: Some(emf),
                width_pt: scene.width_pt,
                height_pt: scene.height_pt,
                title: Some(name),
            });
        }
        if let Some(dir) = path.parent().filter(|d| !d.as_os_str().is_empty()) {
            std::fs::create_dir_all(dir)
                .map_err(|e| format!("Could not create {}: {e}", dir.display()))?;
        }
        let (r, what) = match kind {
            OfficeKind::PowerPoint => (novaplot_io::write_pptx(&images, path), "PowerPoint"),
            OfficeKind::Word => (novaplot_io::write_docx(&images, path), "Word"),
        };
        r.map_err(|e| format!("Could not write {}: {e}", path.display()))?;
        Ok(format!(
            "Wrote {} graph(s) to the {what} file {}.",
            images.len(),
            path.display()
        ))
    }

    /// Writes sheet `book` to `path` in `format`. Excel files get all sheets of the
    /// workbook; the other formats hold one table. Returns a message for the user.
    ///
    /// A sheet with a row filter writes only the rows that pass it; see
    /// [`Session::export_sheet_rows`] to write all rows.
    pub fn export_sheet(&self, book: usize, path: &Path, format: DataFormat) -> OpResult {
        self.export_sheet_rows(book, path, format, false)
    }

    /// Like [`Session::export_sheet`]; `all_rows` writes the rows the row filter leaves out
    /// as well.
    pub fn export_sheet_rows(
        &self,
        book: usize,
        path: &Path,
        format: DataFormat,
        all_rows: bool,
    ) -> OpResult {
        self.write_sheet(book, path, format, all_rows, true)
    }

    /// Exports just one sheet, including when writing an Excel file.
    pub fn export_single_sheet(&self, book: usize, path: &Path, format: DataFormat) -> OpResult {
        self.write_sheet(book, path, format, false, false)
    }

    fn write_sheet(
        &self,
        book: usize,
        path: &Path,
        format: DataFormat,
        all_rows: bool,
        whole_workbook: bool,
    ) -> OpResult {
        let wb = self.workbook(book)?;
        // The rows that count, per sheet (Excel writes every sheet of the workbook).
        let counted = |w| counted_columns(w, all_rows);
        if wb.columns.is_empty() && format != DataFormat::Xlsx {
            return Err(format!("{} has no columns to export.", wb.name));
        }
        if let Some(dir) = path.parent().filter(|d| !d.as_os_str().is_empty()) {
            std::fs::create_dir_all(dir)
                .map_err(|e| format!("Could not create {}: {e}", dir.display()))?;
        }
        let own = counted(wb);
        let cols = &own[..];
        let r = match format {
            DataFormat::Csv { delimiter } => novaplot_io::export_csv(
                cols,
                path,
                &novaplot_io::CsvExportOptions {
                    delimiter,
                    ..Default::default()
                },
            ),
            DataFormat::Xlsx if whole_workbook => {
                let tables: Vec<_> = self
                    .project
                    .sheets_of(book)
                    .into_iter()
                    .map(|i| {
                        let w = &self.project.workbooks[i];
                        (w.sheet_name(), counted(w))
                    })
                    .collect();
                let sheets: Vec<(&str, &[novaplot_data::Column])> =
                    tables.iter().map(|(n, c)| (*n, &c[..])).collect();
                novaplot_io::export_xlsx(&sheets, path)
            }
            DataFormat::Xlsx => novaplot_io::export_xlsx(&[(wb.sheet_name(), cols)], path),
            DataFormat::Parquet => novaplot_io::export_parquet(cols, path),
            DataFormat::Arrow => novaplot_io::export_arrow(cols, path),
            DataFormat::Json(layout) => novaplot_io::export_json(cols, path, layout),
        };
        r.map_err(|e| format!("Could not write {}: {e}", path.display()))?;
        Ok(format!(
            "Exported {} as {} to {}.",
            wb.name,
            format.describe(),
            path.display()
        ))
    }

    /// Sheet `book` as an HTML table (names and units in header rows), for pasting into
    /// Word, PowerPoint or a web page.
    pub fn sheet_html(&self, book: usize) -> OpResult {
        Ok(novaplot_io::table_to_html(&self.workbook(book)?.columns))
    }
}

/// The columns of `w` with only the rows that pass its row filter (all rows if `all` or
/// without a filter). Shorter columns keep the rows they have.
fn counted_columns(w: &Workbook, all: bool) -> std::borrow::Cow<'_, [novaplot_data::Column]> {
    match w.kept_row_indices().filter(|_| !all) {
        None => std::borrow::Cow::Borrowed(&w.columns[..]),
        Some(rows) => w
            .columns
            .iter()
            .map(|c| c.take(&rows[..rows.partition_point(|&r| r < c.len())]))
            .collect(),
    }
}

/// Largest image [`Session::graph_png`] renders, in pixels (keeps replies to AI clients small).
pub const MAX_IMAGE_PIXELS: u64 = 16_000_000;

/// `scene` as file bytes in `format`.
fn render(scene: &Scene, format: ExportFormat) -> Result<Vec<u8>, novaplot_render::RenderError> {
    match format {
        ExportFormat::Png { dpi, .. } => novaplot_render::render_png(scene, dpi, None),
        ExportFormat::Svg => novaplot_render::render_svg(scene).map(String::into_bytes),
        ExportFormat::Pdf => novaplot_render::render_pdf(scene),
        ExportFormat::Eps => novaplot_render::render_eps(scene),
        ExportFormat::Emf => novaplot_render::render_emf(scene),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::project::Workbook;
    use novaplot_data::{Column, ColumnMeta};

    #[test]
    fn texts_and_dates_for_category_and_time_axes() {
        let mut p = Project::empty();
        p.workbooks.push(Workbook {
            view: Default::default(),
            doc: Default::default(),
            name: "B".into(),
            columns: vec![
                Column::from_f64(vec![1.0, 2.0]).with_meta(ColumnMeta::named("A")),
                Column::from_text(["x", "y"]).with_meta(ColumnMeta::named("T")),
                Column::from_categories(["lo", "hi"]).with_meta(ColumnMeta::named("C")),
                Column::from_datetime_ns(vec![0, 1_000_000_000]).with_meta(ColumnMeta::named("D")),
            ],
            metadata: Vec::new(),
            sheet: String::new(),
        });
        assert!(p.texts("B", "A").is_none());
        assert_eq!(p.texts("B", "T").unwrap().as_ref(), ["x", "y"]);
        assert_eq!(p.texts("B", "C").unwrap().as_ref(), ["lo", "hi"]);
        assert!(p.is_datetime("B", "D") && !p.is_datetime("B", "A"));
        assert_eq!(p.values("B", "D").unwrap().as_ref(), [0.0, 1.0]);
    }
}
