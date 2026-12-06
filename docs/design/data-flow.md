# Design note: data flow across folders (WS-8)

Status: proposal, 2026-11-21. Roadmap row WS-8 (design) in §A8; prepares WS-7 (block diagram).

> "In a folder now, you have only the information of data that is in that folder. But I would
> like to be able to use also data from everywhere and the folder should be mainly to sort the
> graphs." (user feedback, 2026-11-21)

## 1. The problem in today's model

Every document has exactly one folder (`DocInfo::folder`, `novaplot-core/src/doc.rs`) and one
frame on the canvas of that folder (`DocInfo::frame`). Everything the user *sees* is filtered by
that one folder:

- `Project::frame_docs(folder)` / `frames_in(folder)` (`novaplot-session/src/frames.rs`) compare
  `doc.folder == folder`; the canvas (`app/canvas.rs`) draws only those.
- The explorer list (`document_rows` in `app/explorer.rs`) shows only the documents filed in the
  open folder (or, with a search, matches from all folders, without context).
- New documents (result sheets, new graphs) are filed in the shown folder
  (`file_new_documents(&new_docs, &self.current_folder)`, `app/tabs.rs`).

What does *not* depend on folders already: plots reference their sheet by name (`Plot::source`,
`x_source`: `Book1` or `[Book1]Sheet2`, `novaplot-plot/src/graph.rs`), operation records by
`DocId`, and the plot setup lists all workbooks of the project, flat. So data *can* be used from
anywhere today; the problem is that the user cannot *see or reach* it from where they work, and
nothing shows the link.

Concrete flows that hurt:

1. **Measurement series in `raw`.** Twelve workbooks imported into `raw`. The report has folders
   `Report/Ch1 Calibration`, `Report/Ch2 Results`. In `Ch2` the user looks at a graph and wants
   the source sheet beside it to check or mask a point. Today: switch to `raw`, find the
   workbook among twelve, edit, switch back; the graph and the data are never on screen together.
2. **Same data in several graphs and folders.** `Book3` feeds a graph in `Ch1` and two in `Ch2`.
   Moving `Book3` to `Ch1` hides it from `Ch2`; duplicating it breaks the single source (a mask
   in one copy does not reach the other graphs).
3. **Results scatter.** A fit or a statistics result sheet made while `Ch2` is shown lands in
   `Ch2`, although its input lives in `raw`. Data ends up spread over the graph folders, the
   opposite of "folders sort the graphs".
4. **No "used by".** Before deleting or changing a workbook in `raw`, the user cannot see which
   graphs in which folders use it. `Graph::uses_sheet` exists but has
   no view.

## 2. Options

### (a) Folders hold graphs and notes; data lives on a project-wide shelf

- **Model:** workbooks lose their folder (or keep it only as a group on the shelf). `DocInfo`
  of a sheet keeps `id`; frames of workbooks need a place per folder they are shown in, so
  `frame` turns into frames per folder anyway, or workbooks get no frame at all and are edited
  in a shelf panel / separate data canvas.
- **Explorer / canvas:** a second tree "Data" next to the folder tree; the canvas of a folder
  shows graphs (and notes); a workbook opens in a docked sheet view or on a "Data" canvas.
- **Plotting / picking a source:** the shelf is the picker; drag from the shelf onto a graph.
- **Save format:** format 5; migration moves every workbook out of its folder (the old folder
  becomes a shelf group, else the user loses their order).
- **Undo, MCP:** shelf groups are folder-like operations again; MCP needs a second tree.
- **Migration risk:** high; every existing project changes shape, and "folder of a workbook"
  disappears from the explorer, the tests of WS-2 and the MCP overview.
- **WS-7:** connectors from data to graphs cross from the shelf into the canvas: they cannot be
  drawn on one canvas unless the data is also placed there, which brings back (b).

Meets the user's words most literally, but a large shelf needs its own sorting (folders again),
and the canvas loses the thing the user asked for in flow 1: data beside its graph.

### (b) Data keeps a home folder and can appear elsewhere as references

- **Model:** `DocInfo::folder` and `DocInfo::frame` stay the *home* (unchanged meaning). New
  field `DocInfo::also: Vec<Placement>` with `Placement { folder: String, frame: Option<Frame> }`
  (in `novaplot-core::doc`, serde `skip_serializing_if = "Vec::is_empty"`). As with `frame`, a
  workbook's placements are on the `DocInfo` of its first sheet. Rule: a document appears at
  most once per folder (home or one placement), so a frame on a canvas stays keyed by `DocId`
  and `app/canvas.rs` needs no new key. Allowed for every document type; the UI offers it
  first for workbooks.
- **Session API** (`frames.rs`, `identity.rs`): `frame_docs(folder)` returns home documents and
  referenced ones; `frame(id)` becomes `frame_in(id, folder)` (home or placement);
  `move_frame`, `raise_frame`, `set_frame_state` take the folder (default: home, so the MCP
  call stays compatible). New `show_in_folder(id, folder)` and `remove_from_folder(id, folder)`
  (refused for the home: "This is its home folder: move it or delete it"). `set_folder` into a
  folder with a placement makes it the home and keeps that frame. `rename_folder` rewrites
  placement folders with the same loop; `delete_folder` drops placements in it (a folder that
  holds only references counts as empty). `assign_ids` drops placements of a copy (as it drops
  the frame) and placements in the home folder. `keep_frames_from` keeps placement frames too.
- **Explorer:** the list of a folder shows home documents and references alike; a reference has
  a link badge on its icon, its home in the tooltip and in an optional "Home" column (WS-2b),
  and "Go to home folder" in its context menu. Below the list a derived, unstored group
  **"Used here"**: sheets that graphs of this folder use (plot sources, operation inputs) and
  that have no frame here; double-click places a reference. A virtual top entry **"All data"**
  in the tree lists every workbook of the project (the shelf of option (a) as a *view*, without
  changing the model). Drag onto a folder moves the home (as today); `⌥`/`Alt`-drag, or a drag
  onto the canvas of another folder, places a reference.
- **Canvas:** a reference frame is the same live document (edits go to the one workbook), with
  a link badge and the home path in its title bar. Commands in `commands.rs`: "Show sources
  here" on a graph (places references of all sheets it uses beside it), "Show in folder…",
  "Remove from this folder" (only for references), "Go to home folder", "Show dependents"
  (graphs and results using this sheet, across folders; selects them in the explorer list).
- **Plotting / picking a source:** sources stay project-wide (no change to `Plot::source`).
  The plot setup and the operation pane group workbooks as *Here* (home and references),
  *Used here*, then by folder. Plotting from a sheet into a graph of another folder needs no
  reference; one is offered ("Also show Book3 here?") only by the explicit commands above.
- **Save format:** format 5 (`FORMAT_VERSION` in `novaplot-session/src/file.rs`); the migration
  4 → 5 is the identity (an empty `also` is not written). The bump keeps an older Novaplot from
  silently dropping placements (it refuses newer formats). New fixture `tests/data/…v5`.
- **Undo:** placing and removing a reference is a user edit, one undo step (marks the project
  modified, does not mark data changed); moving or resizing a reference frame behaves like any
  frame (no undo step, kept across undo by `keep_frames_from`).
- **MCP:** `get_overview` lists references per folder (`"ref": true, "home": "raw"`);
  `move_frame` gets an optional `folder`; new tool arms `show_in_folder` /
  `remove_from_folder` in `mcp/tools/project.rs` (the `document` tool's `action` list, beside
  `folder`); `get_properties` of a document returns `home` and `also`. "Show dependents" is a
  command, so AI clients get it from the registry.
- **Migration:** none for the user; nothing moves.
- **WS-7:** each folder's canvas becomes the block diagram of *its* graphs: a reference frame
  is the data block, so connectors (`Plot::source` → graph, operation record input → result)
  run between frames on one canvas. A source without a frame in the folder is drawn as a stub
  at the graph's edge ("from raw/Book3"), whose click places the reference. Rerouting a
  connector to another block changes `Plot::source`, independent of folders.

### (c) Folders are views or tags; a document is in several equally

- **Model:** `DocInfo::folder: String` becomes `folders: Vec<String>` and `frame` becomes frames
  per folder (`Vec<(String, Frame)>`). Same storage shape as (b) but without a home.
- **Explorer / canvas:** as (b) without badges. "Delete" must ask whether to remove from this
  folder or from the project; "Move" becomes "remove here, add there"; folder counts double.
- **Save format, migration:** format 5 with a real migration (`folder` → `folders: [folder]`).
- **Undo, MCP:** every folder edit, `set_folder` and the MCP `folder` action change meaning;
  WS-2 tests and the overview need rework.
- **WS-7:** as (b).

This option gives the most flexibility. It leaves document ownership undefined when saving or
exporting a folder, placing operation results or deleting the last tag.

## 3. Recommendation

**Option (b): a home folder plus references, with the derived "Used here" group and the
"All data" view.**

- It gives the user exactly flow 1 (data beside the graph in every chapter folder) and flow 2
  (one workbook, shown in three folders, edited once) without moving anything.
- "Folders sort the graphs" is served by the views: graph folders show their graphs plus the
  data they use (references and "Used here"), and "All data" is the project-wide shelf, while
  the data still has one place to be saved, exported, deleted and found by MCP.
- The model change is additive (`DocInfo::also`), the migration is the identity, the existing
  folder operations, WS-2 tests and the MCP `folder` action keep their meaning. A document has
  one home folder and can be linked from other folders.
- For WS-7 it is the shape the block diagram needs: data and the graphs it feeds as frames on
  one canvas.
- Flow 3 is fixed separately and cheaply: a result sheet is filed in the home folder of its
  input sheet, not in the shown folder, and gets a reference in the shown folder (WS-8d).

Not recommended now: (a) moves every workbook and still needs (b) for the block diagram; (c)
costs a real migration and makes delete and move ambiguous for a flexibility nobody asked for.

### Follow-up packages (for ROADMAP.md §A8)

| ID | Package | Size |
|---|---|---|
| WS-8a | **References: model and session** (design `docs/design/data-flow.md`): `DocInfo::also: Vec<Placement { folder, frame }>` in `novaplot-core/src/doc.rs`; `frame_docs`/`frames_in`/`place_frames` include references, `frame_in(id, folder)`, `move_frame`/`raise_frame`/`set_frame_state` per folder (`novaplot-session/src/frames.rs`); `show_in_folder`, `remove_from_folder` (one undo step each), and `set_folder`, `rename_folder`, `delete_folder`, `assign_ids`, `keep_frames_from` aware of placements (`identity.rs`); format 6 (5 is taken by notes) with identity migration and fixture (`file.rs`); MCP `show_in_folder` / `remove_from_folder`, `folder` on `move_frame`, references in `get_overview` (`mcp/tools/project.rs`, `mcp/schema.rs`) | M |
| WS-8b | **References in the window**: canvas draws reference frames with link badge and home path (`app/canvas.rs`); explorer rows with badge and "Home" column, `⌥`/`Alt`-drag and drag onto the canvas place a reference (`app/explorer.rs`); commands "Show in folder…", "Remove from this folder", "Go to home folder" in `commands.rs`; deleting a document names the folders it is shown in; tests `app/tests/references.rs` | M |
| WS-8c | **Used here, All data, dependents**: derived "Used here" group under the explorer list (sheets used by plot sources and operation inputs of the folder's graphs, without a frame here; double-click places a reference), virtual "All data" entry in the folder tree, commands "Show sources here" (graph) and "Show dependents" (sheet, across folders); session queries `sources_of_graph(id)`, `dependents_of(id)` in `novaplot-session` for GUI and MCP (`get_properties` returns them); tests `app/tests/used_here.rs` | M |
| WS-8d | **Sources grouped, results filed with their data**: plot setup and operation pane list workbooks as Here / Used here / by folder (`plot_setup.rs`, operation pane); new result sheets of an operation or fit go to the home folder of their input sheet and get a reference in the shown folder (`app/tabs.rs` `file_new_documents`, session side where the sheet is made); new graphs stay in the shown folder | S |
| WS-7 (later) | unchanged; builds on WS-8a–c: connectors between frames of one folder, stubs at the graph edge for sources without a frame there | L |

Order: WS-8a, then WS-8b and WS-8c in parallel (different files), then WS-8d. WS-2b ("Home"
column optional) can come before or after.

## 4. Open questions for the user

1. **Where do new imports go?** Default proposed: into the shown folder, as today; a preference
   "Import data into: shown folder / folder `Data`" for users who keep all data in one place.
2. **Double-click in "Used here": place a reference, or only open the data in its home folder?**
   Default proposed: place a reference here (undoable), since "data beside the graph" is the
   point; "Go to home folder" stays in the context menu.
3. **Should "Show sources here" happen automatically** when a graph is made in a folder from
   data elsewhere? Default proposed: no; the sources appear in "Used here" without cluttering
   the canvas, and one command places them.
4. **References for graphs too** (the same figure in a chapter folder and in a summary folder)?
   Default proposed: yes in the model and MCP (it costs nothing), offered in the UI through
   "Show in folder…" only.
5. **Removing the home of a referenced document** (moving it into a folder or deleting the home
   folder's content): default proposed: deleting a document deletes it everywhere after a
   confirmation that names the folders it is shown in; a folder is deletable while it holds only
   references, which are dropped with it.

## 5. Decisions (user, 2026-11-21)

1. **Imports** go into the shown folder (as today); a preference can send them to a fixed
   folder instead.
2. **No "Used here" group:** the link badge on graphs (3.) replaces it.
3. **Sources of a graph from another folder:** not placed automatically. The graph's title bar
   (and its explorer row) shows a small *link badge* when it uses data from a workbook in another
   folder. Clicking the badge opens a menu per source workbook: **Place linked copy here** (a
   reference: the same workbook, shown in this folder too; editing it anywhere changes it
   everywhere) and **Go to workbook** (shows its home folder and raises it). There are never
   independent copies unless the user breaks the link on purpose: a command **Unlink** on a
   reference makes it an independent workbook (a real copy) in that folder.
4. (Graphs as references: not asked; the model allows it, the UI offers it only through
   "Show in folder…".)
5. **Deleting a document that is shown in other folders:** a dialog warns that it is shown in
   N other folders (named) and offers **Unlink the others** (each other place gets an independent
   copy, then this one is deleted), **Delete everywhere**, or Cancel. One undo step either way.
