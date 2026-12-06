//! Edits shared by the graph menus and command clients.
use super::*;

impl Session {
    pub(crate) fn color_bar_command(&mut self, id: &str) -> OpResult {
        let graph = self.active_graph.ok_or("Select a colour bar first.")?;
        let bar = self.selection.clone();
        if !bar.0.last().is_some_and(|s| s == "color_bar") {
            return Err("Select a colour bar first.".into());
        }
        let parent = bar.parent().ok_or("Missing plot modifiers.")?;
        let (key, owner) = match id {
            "color_bar.reverse" => ("reverse", parent),
            "color_bar.log" => ("log_scale", parent),
            "color_bar.ticks" => ("show_ticks", bar),
            "color_bar.hide" => ("visible", bar),
            "color_bar.auto" => {
                let changes = self
                    .selected()
                    .into_iter()
                    .filter(|p| p.0.last().is_some_and(|s| s == "color_bar"))
                    .filter_map(|p| p.parent())
                    .flat_map(|p| {
                        [("color_min", p.clone()), ("color_max", p)]
                            .map(|(k, p)| (p, k.to_owned(), Value::Auto))
                    })
                    .collect();
                self.set_properties(graph, changes)?;
                return Ok("Automatic colour range".into());
            }
            _ => return Err(format!("Unknown command {id}.")),
        };
        let on = owner
            .get(self.graph(graph)?, key)
            .map_err(|e| e.to_string())?
            == Value::Bool(true);
        self.set_property_selected(
            graph,
            &owner,
            key,
            Value::Bool(key != "visible" && !on),
            None,
        )?;
        Ok("Updated colour bar".into())
    }
}
