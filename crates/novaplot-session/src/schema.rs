//! Property schemas used by the inspector, reference and MCP.

use novaplot_core::props::{Schema, TypeSchema};

/// Graph and worksheet parts and Markdown notes.
pub fn document_schemas() -> Vec<TypeSchema> {
    let mut schemas = novaplot_plot::schemas();
    schemas.extend([
        novaplot_data::ColumnMeta::schema(),
        novaplot_data::ColumnDisplay::schema(),
        novaplot_data::SheetView::schema(),
        crate::Note::schema(),
        crate::Frame::schema(),
    ]);
    schemas
}

/// All registered editable schemas, including operation parameters shared by several analyses.
pub fn all() -> Vec<TypeSchema> {
    let mut schemas = document_schemas();
    schemas.extend([
        crate::prefs::Preferences::schema(),
        crate::FitControls::schema(),
        crate::fit_compare::FitComparison::schema(),
        crate::fit_compare::ExclusionRule::schema(),
    ]);
    for op in crate::operations::OPERATIONS {
        let options = op.options_schema();
        // Descriptive statistics has no editable options.
        if !options.props.is_empty()
            && !schemas
                .iter()
                .any(|s| s.name == options.name && s.props == options.props)
        {
            schemas.push(options);
        }
    }
    schemas
}
