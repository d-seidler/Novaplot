//! User-defined fit functions of a project (FIT-05).
//!
//! A project keeps its user functions in [`Project::user_functions`](crate::Project); they
//! are saved with the project file. Defining (adding or replacing) and removing one are undo
//! steps. Wherever a library function id is accepted ([`Session::fit_plot`]), a user function
//! is named by its id with the prefix [`USER_PREFIX`], e.g. `user:decay`.

use novaplot_analysis::fit::{UserFunction, UserParam};
use serde::{Deserialize, Serialize};

use crate::{OpResult, Session};

/// Prefix of user function ids where library ids are accepted too (`user:decay`).
pub const USER_PREFIX: &str = "user:";

/// The user function id in `function` if it has the [`USER_PREFIX`] (case-insensitive).
pub fn user_function_id(function: &str) -> Option<&str> {
    let n = USER_PREFIX.len();
    function
        .get(..n)
        .is_some_and(|p| p.eq_ignore_ascii_case(USER_PREFIX))
        .then(|| function[n..].trim())
}

/// A user function id derived from a display name: letters, digits and `_`, other characters
/// replaced by `_` (`"My decay"` → `"My_decay"`).
pub fn user_function_id_from_name(name: &str) -> String {
    let id: String = name
        .trim()
        .chars()
        .map(|c| if c.is_alphanumeric() { c } else { '_' })
        .collect();
    if id.is_empty() { "fit".into() } else { id }
}

impl Session {
    /// The project's user functions in definition order.
    pub fn user_functions(&self) -> &[UserFunction] {
        &self.project.user_functions
    }

    /// The user function with id `id` (case-insensitive; with or without [`USER_PREFIX`]).
    pub fn user_function(&self, id: &str) -> Option<&UserFunction> {
        let id = user_function_id(id).unwrap_or(id);
        self.project
            .user_functions
            .iter()
            .find(|f| f.id.eq_ignore_ascii_case(id))
    }

    /// Adds `f`, or replaces the user function with the same id (case-insensitive), as one
    /// undo step. Fails without changing anything if the definition has an error (see
    /// [`UserFunction::check`]). Returns the id with [`USER_PREFIX`].
    pub fn define_user_function(&mut self, mut f: UserFunction) -> OpResult<String> {
        f.id = f.id.trim().to_owned();
        if let Some(stripped) = user_function_id(&f.id) {
            f.id = stripped.to_owned();
        }
        if f.name.trim().is_empty() {
            f.name.clone_from(&f.id);
        }
        if f.id.contains(char::is_whitespace) {
            return Err(format!(
                "The id '{}' of a fit function must not contain spaces.",
                f.id
            ));
        }
        f.compile()
            .map_err(|e| format!("The fit function {} is not valid: {e}", f.name))?;
        let id = format!("{USER_PREFIX}{}", f.id);
        let existing = self
            .project
            .user_functions
            .iter()
            .position(|g| g.id.eq_ignore_ascii_case(&f.id));
        let label = if existing.is_some() {
            "Edit fit function"
        } else {
            "Define fit function"
        };
        self.transact(label, None, |s| {
            match existing {
                Some(i) => s.project.user_functions[i] = f,
                None => s.project.user_functions.push(f),
            }
            Ok(())
        })?;
        Ok(id)
    }

    /// Removes the user function `id` (with or without [`USER_PREFIX`]) as one undo step.
    /// Existing fit reports keep their results.
    pub fn remove_user_function(&mut self, id: &str) -> OpResult<()> {
        let key = user_function_id(id).unwrap_or(id);
        let i = self
            .project
            .user_functions
            .iter()
            .position(|f| f.id.eq_ignore_ascii_case(key))
            .ok_or_else(|| format!("There is no user fit function '{key}'."))?;
        self.transact("Delete fit function", None, |s| {
            s.project.user_functions.remove(i);
            Ok(())
        })
    }
}

/// A user function as stored in the project manifest.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub(crate) struct UserFunctionEntry {
    id: String,
    #[serde(default)]
    name: String,
    formula: String,
    #[serde(default, skip_serializing_if = "String::is_empty")]
    description: String,
    #[serde(default)]
    params: Vec<UserParamEntry>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
struct UserParamEntry {
    name: String,
    initial: f64,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    lower: Option<f64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    upper: Option<f64>,
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    fixed: bool,
    #[serde(default, skip_serializing_if = "String::is_empty")]
    description: String,
}

/// JSON has no infinity: an infinite bound is the same as none.
fn finite(b: Option<f64>) -> Option<f64> {
    b.filter(|v| v.is_finite())
}

impl From<&UserFunction> for UserFunctionEntry {
    fn from(f: &UserFunction) -> Self {
        Self {
            id: f.id.clone(),
            name: f.name.clone(),
            formula: f.formula.clone(),
            description: f.description.clone(),
            params: f
                .params
                .iter()
                .map(|p| UserParamEntry {
                    name: p.name.clone(),
                    initial: p.initial,
                    lower: finite(p.lower),
                    upper: finite(p.upper),
                    fixed: p.fixed,
                    description: p.description.clone(),
                })
                .collect(),
        }
    }
}

impl From<UserFunctionEntry> for UserFunction {
    fn from(e: UserFunctionEntry) -> Self {
        Self {
            name: if e.name.is_empty() {
                e.id.clone()
            } else {
                e.name
            },
            id: e.id,
            formula: e.formula,
            description: e.description,
            params: e
                .params
                .into_iter()
                .map(|p| UserParam {
                    name: p.name,
                    initial: p.initial,
                    lower: p.lower,
                    upper: p.upper,
                    fixed: p.fixed,
                    description: p.description,
                })
                .collect(),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn prefix_and_ids() {
        assert_eq!(user_function_id("user:decay"), Some("decay"));
        assert_eq!(user_function_id("User: decay"), Some("decay"));
        assert_eq!(user_function_id("Gauss"), None);
        assert_eq!(user_function_id_from_name(" My decay "), "My_decay");
        assert_eq!(user_function_id_from_name(""), "fit");
    }
}
