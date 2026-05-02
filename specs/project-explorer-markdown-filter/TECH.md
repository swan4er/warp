# Project Explorer: Markdown filter mode — Tech Spec

Product spec: `specs/project-explorer-markdown-filter/PRODUCT.md`

## Context

The Project Explorer is implemented as `FileTreeView` in `app/src/code/file_tree/view.rs` (~3700+ lines). Its rendering pipeline:

1. `rebuild_flattened_items()` → `rebuild_flatten_items_and_select_path()` walks each root's `FileTreeEntry` tree via `flatten_entry_for_root()` and writes a flat `Vec<FileTreeItem>` into `RootDirectory::items` for each root.
2. `render_file_tree()` creates a `UniformList` over the total item count and calls `render_item()` per item.
3. `render()` dispatches to `render_file_tree()`, `render_error_state()`, or `render_loading_state()`.

`FileTreeItem` has three variants: `File { metadata, depth, mouse_state, draggable_state }`, `DirectoryHeader { directory, depth, mouse_state, draggable_state }`, and `SectionLabel { label: String }`.

`SegmentedControl<T>` is already used in `app/src/view_components/markdown_toggle_view.rs`. That file is the canonical pattern.

`OpenedFilesModel` (`app/src/code/opened_files.rs`) is a singleton mapping repo root → `OpenedFilesInRepo` (a `HashMap<PathBuf, Instant>`). `file_opened()` records a timestamp. The model emits `()` events on every write.

**Important**: when a `.md` file is opened in Rendered mode (via `FileTarget::MarkdownViewer`), the workspace creates a `FilePane` (notebook), not a code editor view. `CodeViewEvent::FileOpened` is therefore **never emitted** for Rendered opens, so `code_pane.rs` never updates `OpenedFilesModel` in that path.

## Proposed changes

All changes are confined to `app/src/code/file_tree/view.rs` and `app/src/code/file_tree/view/render.rs`.

### 1. `FileTreeFilterMode` enum

```rust
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum FileTreeFilterMode {
    AllFiles,
    OnlyMarkdown,
}
```

### 2. `FileTreeItem::SectionLabel` variant

```rust
SectionLabel { label: String },
```

Used for two purposes:
- **Dot-directory roots** in OnlyMarkdown mode: `.claude` → `SectionLabel { "CLAUDE" }`
- **RECENT heading**: `SectionLabel { "RECENT" }` prepended to the first root's items

`SectionLabel` items are rendered via `render_section_label()` in `view/render.rs`. `select_and_execute_item_at_id()` has a match arm that returns early for `SectionLabel` (no-op). `path()` on a `SectionLabel` is `unreachable!()`.

### 3. New fields in `FileTreeView`

```rust
filter_mode: FileTreeFilterMode,
filter_mode_control: ViewHandle<SegmentedControl<FileTreeFilterMode>>,
recent_md_mouse_states: HashMap<StandardizedPath, MouseStateHandle>,
recent_md_paths: Vec<StandardizedPath>,
```

`recent_md_paths` is a pre-computed cache of the top-5 recently-opened `.md` paths. It is updated in several places (see §6) so that `rebuild_flattened_items()` — which has no `ctx` — can use it directly.

`recent_md_mouse_states` preserves hover state across renders for RECENT file rows.

### 4. `SegmentedControl` wiring

Follows the `markdown_toggle_view.rs` pattern. On `SegmentedControlEvent::OptionSelected`:

```rust
FileTreeAction::SetFilterMode(mode) => {
    self.filter_mode = *mode;
    if *mode == FileTreeFilterMode::OnlyMarkdown {
        let opened_model = OpenedFilesModel::as_ref(ctx);
        self.recent_md_paths = self.collect_recent_md_paths(opened_model);
    }
    self.rebuild_flattened_items();
    ctx.notify();
}
```

Subscribe to `OpenedFilesModel` for live RECENT updates:

```rust
ctx.subscribe_to_model(&OpenedFilesModel::handle(ctx), |me, _, _, ctx| {
    if me.filter_mode == FileTreeFilterMode::OnlyMarkdown {
        let opened_model = OpenedFilesModel::as_ref(ctx);
        me.recent_md_paths = me.collect_recent_md_paths(opened_model);
        me.rebuild_flattened_items();
        ctx.notify();
    }
});
```

### 5. Markdown-aware flattening

Free function `has_markdown_descendant(entry_map, path) -> bool` for O(subtree) check (short-circuits on first `.md`).

`flatten_markdown_entry_for_root()` differs from `flatten_entry_for_root()`:
- **File items**: skip if path does not end in `.md` (case-insensitive).
- **DirectoryHeader items**: skip entirely if `!has_markdown_descendant(entry_map, &dir.path)`.
- **Dot-directory roots** (depth == 0, name starts with `.`): push `SectionLabel { label }` (name uppercased, dot stripped). Always recurse regardless of `expanded_folders`.
- **Non-dot roots** (depth == 0): push `DirectoryHeader`, recurse only if expanded — same as today.

### 6. RECENT section — unified with tree items

RECENT is not a separate render zone. It is prepended directly into `root_dir.items` for the first displayed root during `rebuild_flatten_items_and_select_path()`:

```rust
if self.filter_mode == FileTreeFilterMode::OnlyMarkdown
    && Some(&root_path) == self.displayed_directories.first()
    && !self.recent_md_paths.is_empty()
{
    let mut recent_items = vec![FileTreeItem::SectionLabel { label: "RECENT".to_string() }];
    for path in &self.recent_md_paths {
        if let Some(metadata) = /* look up in root_directories[*].entry */ {
            let mouse_handle = self.recent_md_mouse_states
                .entry(path.clone()).or_insert_with(MouseStateHandle::default).clone();
            recent_items.push(FileTreeItem::File { metadata, depth: 1,
                mouse_state_handle: mouse_handle, draggable_state: DraggableState::default() });
        }
    }
    recent_items.extend(items);
    items = recent_items;
}
```

This means RECENT rows go through the exact same `render_item()` → `render_item_with_hover()` path as all other file rows: identical indent, hover, click, icon, and text color.

### 7. `collect_recent_md_paths` helper

```rust
fn collect_recent_md_paths(&self, opened_model: &OpenedFilesModel) -> Vec<StandardizedPath>
```

Iterates `opened_model.iter_repos()`, filters for repos matching `displayed_directories`, collects `.md` paths, sorts descending by `Instant`, truncates to 5. Returns paths as `Vec<StandardizedPath>`.

### 8. Tracking `.md` opens — two call sites

`code_pane.rs` already calls `file_opened` when `CodeViewEvent::FileOpened` fires (Raw mode). For Rendered mode (FilePane/notebook), that event never fires, so tracking must happen in `open_file` (file tree view):

```rust
// In open_file — called before ctx.emit so ModelNotification is queued first
if path.ends_with(".md") {
    if let Some(repo_path) = DetectedRepositories::get_root_for_path(path) {
        OpenedFilesModel::handle(ctx).update(ctx, |model, ctx| {
            model.file_opened(repo_path, path.to_path_buf(), ctx);
        });
    }
}
ctx.emit(FileTreeEvent::OpenFile { ... });
```

Additionally, `select_and_execute_item_at_id` refreshes `recent_md_paths` synchronously right after `open_file` for `.md` files in OnlyMarkdown mode — this guarantees RECENT appears in the same render cycle regardless of subscription ordering.

### 9. `scroll_to_file` — refresh before rebuild

`scroll_to_file` (called from `ActiveFileModel` subscription) refreshes `recent_md_paths` before calling `rebuild_flattened_items()`. This is necessary because `ActiveFileModel` notification is queued before `OpenedFilesModel` notification in `code_pane.rs`, so without this refresh, the rebuild would use stale (empty) `recent_md_paths`.

### 10. `render_panel_header()` and `render_markdown_tree()`

`render_panel_header()` renders the `SegmentedControl` at `PANE_HEADER_HEIGHT`.

`render_markdown_tree()` is structurally identical to `render_file_tree()` — a single `UniformList` over all items — with one difference: empty state returns `render_error_state("No markdown files found in this workspace.")`.

`render()` wraps both with a header:

```rust
let header = self.render_panel_header(app);
let content = match self.filter_mode {
    FileTreeFilterMode::AllFiles => self.render_file_tree(app),
    FileTreeFilterMode::OnlyMarkdown => self.render_markdown_tree(app),
};
Flex::column().with_child(header).with_child(Shrinkable::new(1.0, content))
```

## Testing and validation

**Unit / compile-time**
- `has_markdown_descendant` on a tree with no `.md` files → `false` (§8, §9).
- `flatten_markdown_entry_for_root` on a mixed root → only `.md` files in items (§8).
- `flatten_markdown_entry_for_root` on a dot-directory root → first item is `SectionLabel`, no `DirectoryHeader` (§18, §19).

**Manual — All Files tab (§7)**
- Tree behaves identically to before this change.

**Manual — tab bar (§1–6)**
- Header visible in normal local session; absent in remote/WSL/error states (§4).
- Clicking tabs switches instantly (§5).

**Manual — Only Markdown filtering (§8–10)**
- Only `.md` files shown; empty directories hidden.

**Manual — RECENT (§11–17)**
- No RECENT when no `.md` opened (§16).
- RECENT appears after opening a `.md` file in either Raw or Rendered mode.
- Live update while panel is open (§15).
- RECENT rows scroll with the tree (not fixed).
- Hover, click, and visual style identical to regular tree file rows.

**Manual — dot-directory sections (§18–22)**
- `.claude` with `.md` files → `CLAUDE` section label, no chevron (§18, §19).

**Manual — empty state (§24)**
- Zero `.md` files → empty-state message shown.

## Risks and mitigations

**Effect ordering for RECENT updates.** `ActiveFileModel` notification fires before `OpenedFilesModel` notification (both queued in the same `code_pane.rs` handler). Mitigated by refreshing `recent_md_paths` inside `scroll_to_file` and synchronously in `select_and_execute_item_at_id`.

**Rendered vs Raw mode tracking.** `CodeViewEvent::FileOpened` is not emitted for Rendered (FilePane) opens. Mitigated by calling `file_opened` directly in `open_file` (view.rs) before `ctx.emit`.

**`has_markdown_descendant` cost on large trees.** O(subtree size) per directory, but short-circuits on first `.md`. OnlyMarkdown is opt-in. Cache if profiling shows a problem.

**`SectionLabel` and keyboard navigation.** `SelectPreviousItem`/`SelectNextItem` may land on a `SectionLabel` row. `select_and_execute_item_at_id` no-ops for `SectionLabel`, so Enter is safe. Visual highlight on a label row is a cosmetic issue; mitigatable by skipping `SectionLabel` indices in nav handlers.

## Follow-ups

- Skip `SectionLabel` rows in keyboard navigation (`SelectPreviousItem`/`SelectNextItem`).
- Telemetry: `FileTreeFilterModeChanged { mode }` event when user switches tabs.
- Persist selected tab across panel close/reopen (currently resets to All Files per §6).
