# Project undo and redo

Design, 2026-12-05. Keep one linear history per open project. Undo in any window or attached MCP client restores the state before the latest committed edit, whoever made it. Keep exact snapshots as the reference implementation. Reduce their cost by sharing documents and column storage, and make the identity and origin of each step visible. This preserves the global undo promised by [UX-05](../FUNCTIONS.md) and the [multi-window design, §1.4](multi-window.md).

## 1. Current implementation

- **Recording.** `History` owns undo and redo vectors of `(label, Project, optional View)`. A checkpoint stores the project *before* an edit. Undo swaps it with the live project and moves the displaced state to redo. Redo is symmetric. Both end the current merge. A new checkpoint discards the redo tail. The panel already shows labels, the current row, reachable future rows and the number trimmed. A click and MCP's `undo_to` use a position relative to the oldest retained state. The panel's jump executes the session Undo or Redo repeatedly, including selection repair, revision and dirty handling. [History](../../crates/novaplot-session/src/project.rs) · [History panel](../../crates/novaplot-gui/src/history_panel.rs)
- **Transaction boundary.** `Session::transact` clones the project, executes an edit, follows graph, grouping and label changes, assigns document IDs and prunes references and selections. A changed project earns a checkpoint and a revision increment. An error restores the project and graph selection. `group` / `group_on` capture the outer baseline, active documents and selections. Members request a checkpoint. Only a successful outer group with a net edit publishes one. Rollback preserves redo, though a member edit and its rollback can still advance the revision. Project undo covers neither preferences nor external file writes. [Session](../../crates/novaplot-session/src/lib.rs) · [Grouped edits](../../crates/novaplot-session/src/assign.rs)
- **Interaction.** Adjacent matching merge keys within 1.2 seconds keep the first before-state. A primary press resets the merge and holding the pointer extends it. Frame drags buffer geometry until release. Selection, row selection, camera, scroll, focus and previews take zero steps. Data-axis limits, frame rectangles, frame close/show and worksheet display properties belong to the project. Raise/minimise/maximise are navigation, yet their saved fields travel in snapshots. Visiting an unplaced folder can materialise default geometry. The optional view holds the active graph index and primary and additional graph paths. Replay conditionally restores these on the affected graph and prunes invalid selections. Row selection and per-window viewports have no history snapshots. [Interaction audit](undo-audit-2026-12.md)
- **Storage and limits.** Project vectors clone graph trees, notes, records, workbook metadata and chunk directories. Typed column payloads already use `Chunked<T>` with shared `Arc<Vec<T>>` blocks of 65,536 elements by default. A point edit copies the touched shared chunk. Masks and validity are also chunked. `History` counts distinct retained value chunks across both stacks, subtracting chunks shared with the supplied live project. On push it trims the oldest undo entries at 500 steps or above an estimated 1 GiB, measuring against the *before* state and always retaining the newest step. This is a soft budget. The estimate omits masks, validity, category dictionaries, most metadata and allocator overhead. Text in different chunks may share the same string allocation. [Chunked](../../crates/novaplot-data/src/chunked.rs) · [Column](../../crates/novaplot-data/src/column.rs) · [Memory tests](../../crates/novaplot-session/tests/file_io.rs)

The audit fixed missing canvas geometry checkpoints, hidden frames reopening during replay, partial MCP groups and failed groups losing redo. Keep the interaction boundaries it established. An attached command that reopens its target includes visibility in the edit. Context alone can create a Show frame step. Scaling fonts and lines together or setting several worksheet paths takes one step. Multi-file drops with independent import jobs take one per successful file. Simultaneous completions into different folders still lack an end-to-end replay fixture. [Audit findings](undo-audit-2026-12.md#findings-for-the-history-design)

N-2 remains open. Reordering every row can replace every chunk in every column. One rewritten `f64` column retains about 8 MB at 10⁶ rows or 80 MB at 10⁷, before masks and metadata. Replacing report tables and fitted curves can multiply that cost. Even a label edit pays for cloning and comparing project structure and traversing chunk directories for accounting. The present limit bounds neither transient sort buffers nor old versions held by jobs or autosave. [Roadmap N-2](../ROADMAP.md#not-yet-planned-found-2026-11-15)

## 2. Required behaviour

| Situation | Observable result |
|---|---|
| Window A edits a sheet, MCP changes its graph, window B presses Undo | Undo the MCP edit. The label names the action, document and source. A second Undo reaches A's edit. Windows keep their folder, focus, camera and scroll. Selection stays project-wide and valid. A document filter in History can locate edits across windows. Jumping there moves the whole project, including intervening edits hidden by the filter. |
| A client inspects history, then another actor edits | Offer a conditional Undo, Redo or jump with an expected session generation and a stable target state ID. Check both at execution on the session owner. A stale request reports the current state without moving the cursor. Legacy unconditional Undo still acts on the latest step. |
| One gesture, tool call or atomic batch | Publish one labelled step for a net project change. Failed, cancelled and net-zero edits preserve the cursor, redo and saved state. A non-atomic batch publishes each successful edit. Buffer a continuous gesture where possible. If another actor commits mid-gesture, finish the previous merge and revalidate the target before accepting further changes. |
| Two jobs finish while the user works | Workers compute on immutable inputs. At apply time check session identity, watched input versions and destination identity. Commit onto the current project in application order, with the initiating actor, job and target folder recorded. Unrelated edits survive. Cancellation, missing targets and stale inputs publish zero steps. Keep independent multi-file jobs independently available and undoable. |
| Dependency graph O-4 | A source edit and its synchronous automatic reruns form one step across documents, including filters, formulas, record options and materialised outputs. An explicit rerun is a new edit. Undo/redo restore the recorded values and rebuild or invalidate derived dependency indexes. Replay must neither recompute a fit nor reread an external file. A deferred computation follows the job rule and identifies its initiating edit. |
| Branching, save and recovery | Undo retains redo until a successful divergent edit. Drop that tail on commit. Saving keeps the in-memory timeline. Normal open, template replacement and recovery begin a new timeline at the loaded state. Keep the existing undoable `file.new` command. Autosave writes a consistent committed project to the separate recovery copy. Opening it restores unsaved work and starts dirty. Project files carry the current state only, so sharing a project cannot expose deleted data through history. |

## 3. Options

| Approach | Correctness risk | Retained memory | Speed | Migration effort | MCP and several windows |
|---|---|---|---|---|---|
| A. Structurally shared snapshots | Low replay risk. Preserve document order, IDs and isolation on every mutation. | Persistent document maps share untouched paths. Chunked values and masks share untouched blocks. Full rewrites retain both versions. | Cheap root capture and restore. Editing pays for changed paths, chunks and bookkeeping. | Medium to high. Replace indexed vectors incrementally and preserve file order. | One owner orders all roots. Attribution and stale-target checks need metadata. |
| B. Commands with inverses | Every inverse must restore deleted data, links, derived results and prior selection. A missed side effect corrupts replay. | Scalar inverses are small. A delete or lossy transform can need its entire input and redo output. | Fast for scalar edits. Applying a permutation costs work on every replay. | High. Cover session helpers, gestures, MCP and jobs before retiring a fallback. | Shared typed commands suit all callers. “Undo mine” still needs conflict detection against later edits. |
| C. Event log with periodic snapshots | Replaying intent depends on operation versions, random values, input files and numerical results. Persisting materialised effects adds a schema to migrate. | Small events between checkpoints for metadata. Captured results and checkpoints dominate bulk work. | Append is cheap. A jump or recovery loads a checkpoint and replays its suffix. | High. Requires versioning, compaction, crash tests and replay compatibility. | Ordered events naturally carry source and sequence. Concurrent submissions still need arbitration. |
| D. Per-document histories | A sheet rename, cross-sheet fit or folder delete spans stacks. Partial undo can leave dangling plots or obsolete results. | Local edits retain one document. Multi-document groups need shared records and coordinated eviction. | Fast local undo. Global jumps must reconcile dependencies and cursors. | High. Changes UX-05 and needs coordination even for document deletion. | Same-document conflicts remain. An MCP batch touching several documents has no single local cursor. |
| E. Hybrid snapshots and exact deltas | Root fallback covers complex changes. Each delta needs exact before/after round trips, including dependent outputs. | Small reversible edits can store changed ranges or a row permutation. Incompressible replacements still need both versions. | Fast root swaps. Delta replay and mixed-history jumps add latency. | Incremental after A. Each specialised representation must earn its maintenance cost. | One atomic entry across all affected documents, independent of representation and origin. |

## 4. Recommendation

Adopt A with a labelled, source-aware timeline in `novaplot-session`. Use the session as the single writer for GUI, MCP and job application. A history entry identifies the transition between two session-local state IDs and carries its label, actor (window, MCP connection or job initiator), affected `DocId`s and display names captured at commit. A saved name remains meaningful after deletion. Keep a monotonic generation for observations, including cursor moves and merged edits. Merge only adjacent edits from the same actor, gesture, target and property. Preserve the earliest before-state and give the updated result a fresh identity. A save closes a merge so its state stays reachable.

Use the saved state ID for project dirtiness and the generation for invalidation. Returning to the saved state clears dirty. A discarded or trimmed saved state keeps its identity without pinning its data. Track persisted navigation defaults separately from edit identity. During replay preserve live raise/minimise state for surviving open frames while restoring recorded rectangles, folder membership and close/show state. Restored frames take their saved defaults. Keep the current window in place and restore selection by document identity only when it still refers to the affected graph.

Keep the existing file format and recovery writer. A committed root can be handed to the writer while the session advances. Save completion marks only the state actually written. A failed write leaves the previous save point and recovery copy usable. Do not persist the edit timeline, replay MCP requests on recovery, or reopen a discarded redo branch. A future macro recorder can record user intent separately. The inverse-command proposal in [Architecture §2.2](../ARCHITECTURE.md#22-commands-undo-and-scripting-one-mechanism) is an alternative to snapshot history.

Consider E only for a measured N-2 bottleneck. For example, a permutation can represent a pure reorder if it also covers ragged columns, validity and masks and captures all changed downstream outputs. If that representation cannot reproduce both snapshots exactly or slows interactive undo excessively, keep the snapshots and evict older entries. Per-document filtering serves discovery without changing the order of project edits.

## 5. Migration

### 5.1 Establish the baseline (S)

Keep the audit's generic model, GUI gesture and MCP checks as the oracle. Assert the step count and label, then compare the serialised manifest **and** worksheet data after Undo and Redo. Require zero steps and intact redo after navigation or a failed edit. Retain the two-way command/tool inventory guard. Registry coverage alone cannot exercise a gesture. Run the measurements below on the existing implementation before changing storage. [Model oracle](../../crates/novaplot-session/tests/undo_commands.rs) · [GUI helpers](../../crates/novaplot-gui/src/app/testkit.rs) · [MCP inventory](../../crates/novaplot-gui/src/mcp/tests/undo_tools.rs)

### 5.2 Identify steps and their authors (M)

Wrap the current snapshots in entries. Assign state IDs, generation and actor at the session boundary. Expose them additively in the panel and `get_history`. Support guarded jumps by ID alongside existing positional calls. Serialise a jump as one request and preserve repeated-Undo selection repair. Test a window edit followed by an MCP edit and Undo from another window, a stale jump after trimming, and identical merge keys from two clients.

### 5.3 Commit related changes together (M)

Use the outer transaction to publish the final project and changed-document set. Route job application, context placement and O-4 outputs through it. Validate job inputs and targets before mutation. Keep the existing snapshot path for every producer. Exercise two jobs released in controlled order into different folders with an intervening user edit, undo and redo each completion, then repeat with cancellation and a stale source. Test a filter triggering a cross-sheet fit and verify that replay restores both results without invoking compute. Retain the failed nested-group and hidden-document regressions.

### 5.4 Separate replay from navigation and saving (M)

Apply the view and saved-state rules in §4 through both single-step and jump routes. Preserve old file navigation defaults on load and overlay live navigation on save. Test a drag followed by a raise in another window, close/show replay, a trimmed baseline, save during a merge, Save As, edit → undo to saved, and undo → divergent edit. Exercise recovery while a newer commit is in memory and interruption before file replacement. Normal open and recovered open both get empty stacks.

### 5.5 Share project structure (L)

Introduce document access by stable ID with a separate ordered sequence for file and UI indices. Move workbook, graph and note collections one at a time behind this interface to path-copying maps and immutable document versions. Share project-level collections as well. Keep the snapshot API and existing manifest/Arrow encoding throughout. Reuse equal chunks on replacements where profitable. Verify masks, validity, dictionaries and partial last chunks through sort, reload and reshape. Compare project and file round trips with the baseline after each collection.

### 5.6 Enforce and measure the retention budget (M)

Account for allocations shared by the live root, undo and redo. Charge unique history-only bytes, including document nodes and column side data. Reconcile against the post-edit root on commit and on cursor movement. Trim the farthest undo past first, then the farthest redo future as needed, keeping the immediate transition available even when it alone exceeds the budget. Surface the retained range and any over-budget step in the panel and MCP. Preserve the current defaults initially. Use §6 to decide whether to adopt a specialised delta in a later package. [Existing memory guards](../../crates/novaplot-session/tests/file_io.rs)

## 6. Measurements and open questions

Use the same data, hardware and edit sequence before and after each storage change. At both 10⁶ and 10⁷ rows, measure a graph rename, a one-cell edit, a mask range crossing a chunk boundary, repeated multi-column sorts, a filtered edit, reshape and a fit that replaces its report and curve. Include a document-heavy project with small columns. Record bytes per retained step, peak RSS above the loaded baseline, undo depth after eviction, and median and p95 commit, undo, redo and long-jump latency. Separate compute time from session-thread application. Repeat with a job and autosave holding old roots to explain the gap between history bytes and peak RSS.

Acceptance checks include zero new column payload chunks for a graph rename, copies confined to touched chunks for a point edit, and exact traversal of every retained state after trimming. Compare heap measurements with the estimate, including one oversize result. Protect `shared_snapshots_are_not_counted`, `repeated_sorts_stay_within_the_limit` and panel jump equivalence as accounting becomes more complete. Update the shared-snapshot assertion to distinguish zero extra **column payload** from real metadata costs.

- What memory allowance and p95 latency are acceptable on the smallest supported machine? Use the baseline to set numerical targets and choose whether a sort delta is worth implementing.
- Is there demand for named branches or undo across restarts sufficient to justify separate, opt-in storage of discarded data? Either would need retention, deletion and format-compatibility rules.
- Does the history panel need client-supplied display names beyond session-local MCP connection labels? Origin must remain distinguishable when two clients use the same name.

### Baseline before step identity

Measured on macOS with the unoptimised Cargo test profile at `60636af`, one fresh process per
fixture. Run `cargo test -p novaplot-session --test undo_baseline million_rows -- --exact --ignored --nocapture`
and substitute each fixture name. The workload keeps the demo fit source alongside a two-column
numeric sheet. It renames a graph, edits a cell, masks across a chunk boundary, sorts eight times
in alternating directions, sets a filter, edits a filtered sheet, reduces rows and reruns the
fit into its existing report and curve. Each jump traverses the full retained range through the
session. Latencies below are median/p95 microseconds across the workload. Commit includes
synchronous computation. The test also times initial fit computation and application separately.

| Rows / sheets | Held roots | Final depth / dropped | Estimated history bytes | Peak RSS above loaded (bytes) | Commit µs | Undo µs | Redo µs | Jump µs |
|---|---|---:|---:|---:|---:|---:|---:|---:|
| 1 M / 1 | — | 15 / 0 | 129065865 | 247365632 | 93119/138746 | 26/55 | 25/74 | 598/3636 |
| 1 M / 1 | job + autosave | 15 / 0 | 129065865 | 247398400 | 80690/353666 | 23/27 | 24/26 | 347/398 |
| 10 M / 1 | — | 10 / 5 | 960541577 | 2072215552 | 828534/1389094 | 136/177 | 137/263 | 1190/1743 |
| 10 M / 1 | job + autosave | 10 / 5 | 960541577 | 2782052352 | 902979/1686933 | 136/150 | 107/146 | 1185/1371 |
| 32 / 500 | — | 15 / 0 | 21385 | 12795904 | 2363/6364 | 388/807 | 327/827 | 7142/9535 |

At 1 M and 10 M rows a graph rename retained zero extra column payload bytes, one point
retained 524288 (one chunk), and each sort before eviction retained 16000000 or 160000000.
Masking added zero to the old estimator, which omits mask storage. Fit replacement added
17289 bytes. Initial fit compute/apply took 2530/1570 µs and 696/396 µs respectively.
The 10 M run reached 1120524288 estimated bytes immediately after a sort. Holding the job's
input and a snapshot for the recovery writer increased peak RSS by about 710 MB at 10 M
with the same final undo depth. RSS includes live and transient allocations and allocator
overhead. It does not isolate the heap allocations owned by history.

With step metadata enabled, dropping history after replay freed 137506270 bytes at 1 M rows
and 1021101570 at 10 M, measured by a counting allocator in the benchmark binary. With both
external roots still alive it freed 104484390 and 1021082890 bytes respectively. The
500-sheet fixture freed 8987458 bytes against its 21385-byte payload estimate. A single
oversize sort under a 1 MiB budget retained one undo step, estimated at 8000000 bytes
and measured at 8014646.

### After sharing project structure (§5.5)

The same ignored benchmarks ran in separate macOS test processes. Heap bytes are the
allocations freed by dropping history after replay, with the live project and any external
roots still held. Latencies are median/p95 microseconds.

| Rows / sheets | Held roots | Depth / dropped | Estimated bytes | History-only heap bytes | Peak RSS above loaded (bytes) | Commit µs | Undo µs | Redo µs | Jump µs |
|---|---|---:|---:|---:|---:|---:|---:|---:|---:|
| 1 M / 1 | — | 15 / 0 | 129065865 | 130745762 | 239714304 | 74753/83090 | 9/14 | 9/13 | 151/179 |
| 1 M / 1 | job + autosave | 15 / 0 | 129065865 | 98485509 | 240091136 | 74288/77296 | 9/13 | 9/13 | 151/179 |
| 10 M / 1 | — | 10 / 5 | 960541577 | 961997276 | 2543566848 | 842104/896209 | 115/119 | 79/119 | 832/895 |
| 10 M / 1 | job + autosave | 10 / 5 | 960541577 | 961967874 | 2546745344 | 833069/852567 | 112/119 | 79/118 | 834/885 |
| 32 / 500 | — | 15 / 0 | 21385 | 111482 | 2555904 | 1634/3282 | 2/7 | 2/7 | 53/229 |

The 500-sheet workload reduced history-only heap usage from 8,987,458 to 111,482 bytes.
Graph rename retained zero column payload bytes. A one-cell edit retained 524,288 bytes.
Each full sort added 16 MB at 1 M rows or 160 MB at 10 M before eviction. Fit replacement
added 17,289 bytes. Initial fit compute/apply took 638/320 µs and 608/368 µs at 1 M and
10 M respectively without external roots. The oversize sort kept one step under the 1 MiB
budget, estimated at 8,000,000 bytes and measured at 8,004,031. The estimate still counts
column payloads. Both 10 M runs exceeded 2.5 GB peak RSS above the loaded baseline.

### After enforcing the retention budget (§5.6)

The same ignored fixtures ran in separate macOS test processes. Heap bytes are the bytes
freed by dropping history. Latencies are median/p95 microseconds. The jump column now
times a single full-range session request. Each individual Undo and Redo is timed separately.

| Rows / sheets | Held roots | Depth / dropped | Estimated bytes | History-only heap bytes | Peak RSS above loaded (bytes) | Commit µs | Undo µs | Redo µs | Jump µs |
|---|---|---:|---:|---:|---:|---:|---:|---:|---:|
| 1 M / 1 | — | 15 / 0 | 130729267 | 130732954 | 239697920 | 73689/83829 | 125/129 | 124/128 | 138/143 |
| 1 M / 1 | job + autosave | 15 / 0 | 130729267 | 98472701 | 238944256 | 73925/76625 | 125/128 | 124/130 | 138/144 |
| 10 M / 1 | — | 10 / 5 | 961891181 | 961894868 | 2384871424 | 837346/871346 | 521/544 | 519/531 | 526/548 |
| 10 M / 1 | job + autosave | 10 / 5 | 961891181 | 961865466 | 2546991104 | 841451/862553 | 522/535 | 518/530 | 528/538 |
| 32 / 500 | — | 15 / 0 | 106187 | 109874 | 2260992 | 1703/3343 | 418/430 | 419/430 | 441/463 |

At 1 M / 10 M rows the graph rename added 29,485 bytes of history and zero column payload
chunks. The point edit added 526,216 / 530,600 bytes and copied one 524,288-byte block.
The mask edit added 1,889 / 6,273 bytes, the filter 2,146 / 8,722, the filtered cell
526,729 / 533,305, reshape 2,155 at both sizes and fit replacement 29,351 at both sizes.
Creating a mask initially puts its new blocks in the live sheet. The first sort added
16,200,152 / 160,217,688 history bytes. Commit timings include synchronous computation.
Initial fit compute/apply took 3,056/1,710 µs and 583/341 µs without held roots.

Under a 1 MiB budget a single oversize sort retained 8,002,143 bytes, matching the heap
measurement. Undoing insertion of a mixed worksheet with masks, validity, shared text and
a category dictionary retained one redo step at 30,006,733 estimated / 30,006,745 measured
bytes. At 1 M rows the external roots kept 32 MB alive after releasing history. At 10 M
they increased peak RSS by 162 MB. The budget excludes external roots and sort buffers.
Keep snapshots for now. A sort delta could increase depth at 10 M, but this workload
still retained six complete sorts and single-step replay stayed below 0.6 ms at p95.
