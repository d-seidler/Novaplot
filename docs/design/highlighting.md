# Highlighting in the workspace

## What the window used to draw

| Trigger and lifetime | Surface and mark | Colour and original control |
|---|---|---|
| Pointer over a graph part until it leaves or a tool takes the pointer | Fine path or bounding box and part tooltip. Resting on a point shows coordinates and row. Alt over a second object shows distances. | Selection stroke at reduced strength, related for distances. No switch for local picking. |
| Pointer rests on a curve, symbol, legend entry, worksheet header, or explorer plot/column row for 120 ms, until it moves off the source | Other plots using any of the columns, their legend rows, worksheet headers, source/result/graph entries, owning frames, minimap and canvas inspector. | Related outline and related fill. `link_hover`. |
| Click, modifier-click, box-select, inspector or external select, until replaced or cleared | Primary and additional graph parts get paths or boxes, editable geometry gets handles. The inspector follows the primary path, the project tree follows the relevant item, and the mini toolbar follows the bounds. | Selection stroke, with accent handles. `mini_toolbar` affects the toolbar only. |
| Click a frame/title, Shift-click, drag a canvas band, or select a document in either list | Selected frame borders and matching project and inspector rows. Focus routes input, front title uses the raised surface and thin accent border. Minimap reflects the canvas. | Accent and selection fill. Title stripe always identifies document type using its area token. |
| Select graph frames until frame selection changes | Source workbooks in project panel, canvas inspector, minimap and frame outlines. | Related and related fill. No switch. |
| Select one or more plots until the selected paths change | Same-Y plots and legend entries in other views, thicker plotted-column markers in active graph colours, status links to data, graphs and results. Whole-column selection gives the reverse status links. | Related strokes/fills, neutral X and original plot colours for markers, link text in status. No switch. |
| Select worksheet cells, rows or columns, until another range is picked | Cell fill, cursor border, strong whole-header and lighter partial-header fill, selected row numbers. Hovering a header gives it the widget hover fill. | Grid colours derived from selection and widget visuals. No switch. |
| Brush worksheet rows or pick/box graph points, until row selection changes | Rings at matching source rows in every graph. Picking points also wrote whole-row ranges into the local worksheet grid. | Selection stroke, or plot-coloured dots under emphasis. No linking switch. |
| View › Emphasise selection or the default preference, while eligible plots or rows exist | Veil over affected layers and redraw selected plots/points in original figure colours. | Surround at 70%. `emphasis_dims` sets the default. |
| Focus a panel until Show whole page, Esc or invalidation | Fit the panel and veil the outside of its bounds. | Surround at 70%. Explicit command. |
| Show on canvas, for one second | Thick frame outline including on the selected frame. | Related. No switch. |
| During a drag, until release/cancel | Object/point/frame marquee, resize and snap guides, plot/drop ghosts, insertion lines, worksheet range move/fill targets and row/column reorder markers. | Accent stroke/translucent accent, original figure colours for ghosts. Snap preferences govern snapping. |

Tool-local markers have their own lifetime. Reader tags, cursor lines and fit previews belong
to the active measurement or analysis. Masks, errors, plotted-column colour bars and document
type stripes describe the data. A style preview follows the hovered menu item. These have
their own controls and do not establish a selection or a data relationship.

## Conflicts found in the code

* `canvas_tiles::maximise_frames` changed placement and focus while retaining canvas selection.
  The selected outline and the workbook outlines derived from it followed the user into a tile.
  Conversely, leaving tiles normally cleared the frame selection.
* `viewer::document_ui` computed graph relationships and header markers separately. A selected
  plot gave its Y peers a related outline, but its source header only got a thicker colour bar.
  Clicking legend text picked the legend object although hovering it resolved the actual plot.
* `select_graph_points` wrote a second selection into the local grid. Clearing session rows
  removed graph rings while the worksheet could still display and act on the old range.
* The frame painter gave a Show on canvas flash priority over selection and used the lineage
  colour for both. Point links, part hover and command targets all used the selection stroke.
* A frame selection, multi-plot selection and linked hover could each illuminate several
  documents at once. There was no way to narrow persistent lineage independently of hover.

## Rules

1. **Selection owns commands.** Only explicit input or a session operation changes the
   selected objects and rows. The primary selection feeds the inspector. Selected plots move
   above other plots in their layer, in their original stacking order. Picked points bring
   forward the drawn marks of their rows. Both retain their figure colours, stroke widths,
   fills and symbol sizes. Mark the corresponding legend rows with a thin bar at the left edge and tint the source columns. Selected field plots retain their original cells and show a legend or colour-bar marker and colour-bar handles. Editable
   texts, layers and annotations retain their selection outlines and handles.
2. **Lineage follows the source.** Resolve plot subparts and legend text to the owning plot.
   Union all selected plots' X, Y, error and label column references by sheet
   identity. Tint their headers. Picking points does the same for the picked plot and tints
   precisely its worksheet rows. A worksheet brush rings points of those rows in plots of
   the same sheet. Related tints never install a worksheet edit range. Preserve the plotted
   colour bars as a data key. Other plots sharing Y, derived results and the source workbook
   are discoverable even when the sheet is covered, through document rows and frame outlines.
   Filtered-out rows stay filtered. Reveal scrolls an already displayed sheet once per pick.
3. **Hover leaves the figure still.** The pointer shape and data read-out follow the hit.
   With linked hover enabled, resting for the configured delay tints related worksheet
   headers and project panel entries. Leaving the source ends the link. Drag feedback
   lasts only for the gesture.
   Holding the primary button steady for half a second lists curves under the pointer in
   front-to-back order across layers. A single hit is selected directly. **Select curve here…**
   opens the same picker. Hovering a row brings its curve forward and tints its legend entry.
   Click selects, Shift-click extends the selection, and Escape or an outside click dismisses
   the picker. View-only canvas frames keep their frame gestures.
4. **Dimming is background.** Explicit panel focus dims the rest of the page until exited.
   Emphasis dims the selected layers while there are plots or brushed points to redraw.
   Both use the same strength. Selection and handles remain legible above the veil.
5. **Attention marks a destination.** Show on canvas adds a temporary outer outline around
   its destination for one second. Selection keeps its own border. Reduced motion suppresses
   the flash. Creating an object uses its ordinary selection and existing creation notice.

| Change of context | Highlight behaviour and reason |
|---|---|
| Maximise or open selected frames as tiles | Start clean by default, since the user has switched from arranging documents to inspecting contents. Keep the frame identities for restore. Clicking inside can immediately establish a new selection. The keep setting retains the previous marks on entry. |
| Restore or leave tiles | Select the returning frame(s). Stepping through frames returns to the last viewed one. Discard part highlights from tile editing. |
| Tile or cascade normal frames | Changing frame rectangles preserves selection. If arranging ends a maximised layout, select the returned frames. |
| Open a graph tab/document window | Activating a different graph starts at its root. Opening another view of the same active graph shares its live selection so commands and the inspector agree. |
| Presentation, export, copy as picture | Paint the figure without selection, lineage, hover outlines, attention or dimming. Presentation's explicitly invoked reader/cursors are measurement tools. Leaving presentation resumes the editor. |
| Switch folders | Discard the departing canvas selection and transient hover/attention. Derive outlines for the new folder's visible frames. |
| Zoom the canvas below 100% | Preserve selection. The overview keeps frame outlines and the minimap. The cover routes gestures to frames. Zooming alone neither picks a point nor reveals a row. |
| Close a document | Remove closed frame targets. Recompute relationships from surviving session objects. Another open view of the same document may still own the selection. |
| Esc or empty space | Editors, popups, tools and explicit focus get first refusal. Esc clears a graph selection and its brush before leaving tiles. Choosing Select parent from the menu still moves up one level. Empty canvas clears the frame group and its lineage. |
| Undo/redo | Use the selection restored by the session step and resolve its current data references again. Hover, flashes and veils have no history entries. |
| MCP or AI select | Show the same live session target and lineage as a click. An author-specific mark would obscure what the next command acts on. MCP get_properties reports source_columns with sheet ID, column and role alongside used_by. |

## Highlighting preferences

| Setting (default) | Effect |
|---|---|
| Linked hover (off), hover delay (120 ms) | Tint related worksheet headers and project panel entries after the pointer rests for the chosen interval. |
| Selection relatives (everywhere) | Everywhere shows peer plots and document outlines, This view limits peers to the source graph, and Off hides these marks. |
| Plot and worksheet links (tint) | Off hides projected headers, rows and cross-plot rings, Tint shows them, and Tint and reveal also scrolls the visible sheet to a newly picked row. |
| Emphasise selection (off), dim strength (70%) | Choose automatic emphasis and the opacity of both focus and emphasis veils. |
| Keep selection when maximising (off) | Carry the current selection into a maximised view when continuing an edit. |
| Attention flash (on), reduced motion (off) | Show a brief destination outline if attention is enabled and motion is allowed. |
| Selection colour, related colour (use theme) | Override either semantic colour while preserving the contrast adjustments of the current light or dark theme. |

The existing keys `link_hover` and `emphasis_dims` retain their types and meanings. All
settings are ordinary inspectable preferences shared by the GUI, help and MCP.
