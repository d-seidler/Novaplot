//! Applying typed command inputs from menus, shortcuts, the palette and MCP.
use super::*;
use crate::style_menu::StyleEvent;
use novaplot_session::command_args::{self, StyleCommand};
use serde_json::{Value as Json, json};

impl NovaplotApp {
    /// Runs one invocation, remembering the complete inputs only after it succeeds.
    pub(super) fn execute_arguments(&mut self, cmd: Cmd, args: &Json) -> Result<String, String> {
        let c = spec(cmd);
        let args = command_args::validate(&command_args::schema(c.arguments, &self.session), args)?;
        let msg = if let Some(style) = StyleCommand::from_id(c.id) {
            style.execute(&mut self.session, &args)?
        } else {
            let b = self.require_book()?;
            let cols = if matches!(cmd, Cmd::ConvertUnits | Cmd::SetDigits) {
                workbook_view::display::target_columns(
                    self.windows[self.win].grids.entry(b).or_default(),
                    &self.session.project.workbooks[b],
                )
            } else {
                self.target_sheet_cols(b)
            };
            match cmd {
                Cmd::GoToRow => {
                    let row = args["row"].as_u64().unwrap() as usize - 1;
                    self.jump(|app| {
                        let grid = app.grids.entry(b).or_default();
                        let col = grid.cursor_data_cell().map_or(0, |(c, _)| c);
                        grid.go_to(col, row);
                        grid.want_focus = true;
                        app.open(Tab::Workbook(b));
                    });
                    String::new()
                }
                Cmd::SetDigits => {
                    self.session
                        .set_display_digits(b, &cols, args["digits"].as_i64().unwrap())?
                }
                Cmd::ConvertUnits => {
                    let unit = args["to"].as_str().unwrap();
                    if cols.first().is_some_and(|&c| {
                        self.session.project.workbooks[b].columns[c].data_type()
                            == novaplot_data::DataType::DateTime
                    }) && unit == "s"
                    {
                        self.session.elapsed_time(b, &cols)?
                    } else {
                        self.session.convert_units(b, &cols, unit)?
                    }
                }
                Cmd::FillLinear | Cmd::FillUniform | Cmd::FillNormal => {
                    let fill = crate::commands::column_fill(cmd, &args)
                        .ok_or("Invalid worksheet fill command.")?;
                    self.session.fill_columns(b, &cols, &fill)?
                }
                _ => return Err(format!("No argument handler for '{}'.", c.id)),
            }
        };
        self.session.prefs.set_last_options(c.id, args);
        Ok(msg)
    }

    /// The shared popup for commands called from a menu or shortcut.
    pub(super) fn argument_ui(&mut self, ctx: &egui::Context) {
        let Some(form) = self.argument_dialog.as_mut() else {
            return;
        };
        let cmd = form.cmd;
        match form.modal(ctx) {
            FormResponse::Cancel => self.argument_dialog = None,
            FormResponse::Submit(args) => match self.run_with_args(cmd, ctx, Some(&args)) {
                Ok(msg) => {
                    self.argument_dialog = None;
                    self.info(msg);
                }
                Err(e) => {
                    self.argument_dialog.as_mut().unwrap().error = Some(e.clone());
                    self.fail_in_dialog(e);
                }
            },
            FormResponse::Invalid(e) => self.fail_in_dialog(e),
            FormResponse::Editing => {}
        }
    }

    /// The Styles submenu supplies the same arguments as a command editor.
    pub(super) fn style_event(&mut self, event: StyleEvent) {
        let (cmd, args) = match event {
            StyleEvent::Apply { name, all } => (
                if all {
                    Cmd::ApplyStyleAll
                } else {
                    Cmd::ApplyStyle
                },
                json!({"style":name}),
            ),
            StyleEvent::Save(name) => (Cmd::SaveStyleAs, json!({"name":name})),
            StyleEvent::Delete(name) => (Cmd::DeleteStyle, json!({"style":name})),
            StyleEvent::ScaleLinesWithSizes(factor) => (
                Cmd::ScaleLines,
                json!({"percent":factor*100., "include_sizes":true}),
            ),
            StyleEvent::Scale { lines, factor } => (
                if lines {
                    Cmd::ScaleLines
                } else {
                    Cmd::ScaleFonts
                },
                json!({"percent":factor*100.}),
            ),
        };
        let ctx = self.ctx.clone();
        match self.run_with_args(cmd, &ctx, Some(&args)) {
            Ok(msg) => self.info(msg),
            Err(e) => self.fail(e),
        }
    }
}
