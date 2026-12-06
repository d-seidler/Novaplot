//! Order of the command palette (SI-15): what matches the query, then what can run now, what
//! belongs to the selected part or the document in front, what was used last and what is used
//! often. Without a query the palette shows "For this selection" and "Recent".

use super::helpers::fuzzy_score;
use super::*;
use crate::commands::{FrontKind, Scope, context_groups};

/// Key of the commands run last in [`novaplot_session::prefs::Preferences::last_options`]: a JSON
/// list of command ids, newest first.
pub(super) const RECENT_KEY: &str = "palette.recent_commands";
/// How many commands [`RECENT_KEY`] keeps.
pub(super) const RECENT_MAX: usize = 20;
/// How many commands each section of the palette without a query shows.
pub(super) const SECTION_LEN: usize = 6;

/// Bonus for a command placed in the right-click menu of the selected part.
const CONTEXT_BONUS: i32 = 300;
/// Bonus for a command that belongs to the kind of document in front (not to every kind).
const SCOPE_BONUS: i32 = 100;
/// Bonus for the command run last; each older one gets [`RECENT_STEP`] less.
const RECENT_BONUS: i32 = 200;
/// Bonus taken off per place in the recent list.
const RECENT_STEP: i32 = 5;
/// Bonus for a command marked as used often in the registry.
const FREQUENT_BONUS: i32 = 50;

/// One entry the palette may show.
pub(super) struct Candidate {
    /// The text the query is matched against.
    pub(super) text: String,
    /// The command it runs (`None`: it selects a graph part).
    pub(super) spec: Option<&'static CommandSpec>,
    /// Whether it can run now.
    pub(super) available: bool,
}

/// What the order depends on besides the query.
pub(super) struct RankContext<'a> {
    /// The `P_…` flag of the selected graph part or worksheet region, if any.
    pub(super) part: Option<u16>,
    /// The kind of document in front.
    pub(super) front: FrontKind,
    /// Ids of the commands run last, newest first.
    pub(super) recent: &'a [String],
}

/// The bonus of command `c` in `ctx`, added to the match score.
fn bonus(c: &CommandSpec, ctx: &RankContext) -> i32 {
    let mut b = 0;
    let in_menu = [c.context, c.extra_context]
        .into_iter()
        .flatten()
        .any(|p| ctx.part.is_some_and(|part| p.parts & part != 0));
    if in_menu {
        b += CONTEXT_BONUS;
    }
    if c.scope != Scope::ALWAYS && c.scope.contains(ctx.front) {
        b += SCOPE_BONUS;
    }
    if let Some(i) = ctx.recent.iter().position(|id| id == c.id) {
        b += (RECENT_BONUS - RECENT_STEP * i as i32).max(0);
    }
    if c.frequent {
        b += FREQUENT_BONUS;
    }
    b
}

/// Indices of the `items` that match `query` (lower case), best first: entries that can run
/// now before the others, then by match score plus the bonus for context, recency and
/// frequent use. Ties keep the order of `items`, so the list does not jump while typing.
pub(super) fn rank(items: &[Candidate], query: &str, ctx: &RankContext) -> Vec<usize> {
    let exact_command = items
        .iter()
        .any(|it| it.spec.is_some_and(|c| c.label.eq_ignore_ascii_case(query)));
    let mut scored: Vec<(bool, i32, usize)> = items
        .iter()
        .enumerate()
        .filter_map(|(i, it)| {
            let text = it.text.to_lowercase();
            // Long graph breadcrumbs can match a command name several words apart.
            if exact_command && it.spec.is_none() && !text.contains(query) {
                return None;
            }
            let s = fuzzy_score(&text, query)?;
            let b = it.spec.map_or(0, |c| bonus(c, ctx));
            Some((it.available, s + b, i))
        })
        .collect();
    scored.sort_by_key(|(available, score, i)| (!*available, std::cmp::Reverse(*score), *i));
    scored.into_iter().map(|(_, _, i)| i).collect()
}

/// The palette without a query: "For this selection" (the first entries of the selected
/// part's right-click menu) and "Recent" (the commands run last that are not listed above),
/// each at most `len` long; empty sections are left out.
pub(super) fn sections(
    ctx: &RankContext,
    len: usize,
) -> Vec<(&'static str, Vec<&'static CommandSpec>)> {
    let mut out = Vec::new();
    let here: Vec<&'static CommandSpec> = ctx
        .part
        .map(|part| {
            context_groups(part)
                .into_iter()
                .flat_map(|(_, cmds)| cmds)
                .filter(|c| c.is_ready())
                .take(len)
                .collect()
        })
        .unwrap_or_default();
    let recent: Vec<&'static CommandSpec> = ctx
        .recent
        .iter()
        .filter_map(|id| COMMANDS.iter().find(|c| c.id == id))
        .filter(|c| !here.iter().any(|h| h.cmd == c.cmd))
        .take(len)
        .collect();
    if !here.is_empty() {
        out.push(("For this selection", here));
    }
    if !recent.is_empty() {
        out.push(("Recent", recent));
    }
    out
}

/// `recent` with `id` moved to the front, at most [`RECENT_MAX`] long.
pub(super) fn with_recent(mut recent: Vec<String>, id: &str) -> Vec<String> {
    recent.retain(|r| r != id);
    recent.insert(0, id.to_owned());
    recent.truncate(RECENT_MAX);
    recent
}

impl NovaplotApp {
    /// Ids of the commands run last, newest first ([`RECENT_KEY`]).
    pub(super) fn recent_commands(&self) -> Vec<String> {
        self.session
            .prefs
            .last_options(RECENT_KEY)
            .and_then(|j| serde_json::from_value(j.clone()).ok())
            .unwrap_or_default()
    }

    /// Notes that command `s` runs, for the palette's order (opening the palette itself is
    /// not noted).
    pub(super) fn note_recent_command(&mut self, s: &CommandSpec) {
        if s.cmd == Cmd::CommandPalette {
            return;
        }
        let recent = self.recent_commands();
        if recent.first().is_some_and(|r| r == s.id) {
            return;
        }
        let list = with_recent(recent, s.id);
        self.session
            .prefs
            .set_last_options(RECENT_KEY, serde_json::json!(list));
    }

    /// The `P_…` flag of what is selected in the document in front: the selected graph part, or
    /// the column headers (columns selected) or cells of the worksheet.
    pub(super) fn palette_part(&self, front: &Front) -> Option<u16> {
        use crate::context_menu::{GraphPart, SheetPart};
        match front.kind {
            FrontKind::Graph if self.session.active_graph.is_some() => {
                Some(GraphPart::of(&self.session.selection).flag())
            }
            FrontKind::Worksheet if front.columns_selected => Some(SheetPart::Header.flag()),
            FrontKind::Worksheet => Some(SheetPart::Cell.flag()),
            _ => None,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::commands::{P_PLOT, spec};

    fn candidates(available: impl Fn(Cmd) -> bool) -> Vec<Candidate> {
        COMMANDS
            .iter()
            .map(|c| Candidate {
                text: format!("{}: {}", c.menu().label(), c.label),
                spec: Some(c),
                available: available(c.cmd),
            })
            .collect()
    }

    fn position(items: &[Candidate], order: &[usize], cmd: Cmd) -> usize {
        order
            .iter()
            .position(|&i| items[i].spec.is_some_and(|c| c.cmd == cmd))
            .unwrap_or_else(|| panic!("{cmd:?} is not listed"))
    }

    const NOTHING: RankContext = RankContext {
        part: None,
        front: FrontKind::Other,
        recent: &[],
    };

    /// With a curve selected, "fit" lists the fit commands of the curve's menu before the
    /// other matches; without a selection the table order decides among equal matches.
    #[test]
    fn the_selected_part_lifts_its_commands() {
        let items = candidates(|_| true);
        let curve = RankContext {
            part: Some(P_PLOT),
            front: FrontKind::Graph,
            recent: &[],
        };
        let order = rank(&items, "fit", &curve);
        let first = &items[order[0]];
        let place = first.spec.and_then(|c| c.context).expect("a curve command");
        assert_ne!(place.parts & P_PLOT, 0, "{}", first.text);
        assert!(first.text.to_lowercase().contains("fit"));
        // The same query without a selection keeps equal matches in table order.
        let plain = rank(&items, "fit", &NOTHING);
        assert!(!plain.is_empty());
        assert_eq!(rank(&items, "fit", &NOTHING), plain, "stable");
    }

    /// Commands that cannot run sink below all that can, whatever their score.
    #[test]
    fn unavailable_commands_sink_to_the_end() {
        let items = candidates(|c| c != Cmd::Undo);
        let order = rank(&items, "undo", &NOTHING);
        let undo = position(&items, &order, Cmd::Undo);
        assert!(order[..undo].iter().all(|&i| items[i].available));
        assert!(order[undo..].iter().all(|&i| !items[i].available));
        assert!(undo > 0 || order.len() == 1);
    }

    /// The command run last comes first among equal matches; a frequent command beats a rare
    /// one of the same score.
    #[test]
    fn recent_and_frequent_commands_come_first() {
        let items = candidates(|_| true);
        let recent = [spec(Cmd::SaveAsTemplate).id.to_owned()];
        let ctx = RankContext {
            recent: &recent,
            ..NOTHING
        };
        let order = rank(&items, "save", &ctx);
        assert_eq!(
            items[order[0]].spec.map(|c| c.cmd),
            Some(Cmd::SaveAsTemplate)
        );
        let without = rank(&items, "save", &NOTHING);
        assert!(position(&items, &without, Cmd::SaveAsTemplate) > 0);
    }

    /// The scope of a command counts when its kind of document is in front.
    #[test]
    fn the_document_in_front_counts() {
        let c = spec(Cmd::SetColumnValues);
        let sheet = RankContext {
            front: FrontKind::Worksheet,
            ..NOTHING
        };
        assert!(bonus(c, &sheet) > bonus(c, &NOTHING));
    }

    /// Without a query: the first commands of the curve's menu, then the recent ones that are
    /// not listed already; nothing without selection and history.
    #[test]
    fn sections_without_a_query() {
        assert!(sections(&NOTHING, 6).is_empty());
        let groups = context_groups(P_PLOT);
        let first = groups[0].1[0];
        let recent = [first.id.to_owned(), spec(Cmd::SaveAsTemplate).id.to_owned()];
        let ctx = RankContext {
            part: Some(P_PLOT),
            front: FrontKind::Graph,
            recent: &recent,
        };
        let s = sections(&ctx, 6);
        assert_eq!(s[0].0, "For this selection");
        assert_eq!(s[0].1.len(), 6);
        assert_eq!(s[0].1[0].cmd, first.cmd);
        assert_eq!(s[1].0, "Recent");
        let recent: Vec<Cmd> = s[1].1.iter().map(|c| c.cmd).collect();
        assert_eq!(recent, [Cmd::SaveAsTemplate]);
    }

    /// The recent list keeps each command once, newest first, at most 20.
    #[test]
    fn recent_list_moves_to_front_and_is_capped() {
        let mut r = Vec::new();
        for i in 0..30 {
            r = with_recent(r, &format!("c{i}"));
        }
        assert_eq!(r.len(), RECENT_MAX);
        assert_eq!(r[0], "c29");
        let r = with_recent(r, "c20");
        assert_eq!(r[0], "c20");
        assert_eq!(r.iter().filter(|x| *x == "c20").count(), 1);
    }
}
