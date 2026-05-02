# Project Explorer: Markdown filter mode with header tabs

## Summary

The Project Explorer panel gains a header with two tabs — **All Files** and **Only Markdown** — matching the visual style of headers in other left-panel views. "All Files" preserves current behavior exactly. "Only Markdown" narrows the tree to `.md` files only, hides directories that contain no markdown, promotes dot-directories to labeled section headers, and surfaces a live **RECENT** section for the last five markdown files the user opened.

## Figma

Figma: none provided.

## Behavior

### Header

1. A tab-bar header is rendered at the top of the Project Explorer panel content area. Its height and visual style match the headers used in other left-panel views (Warp Drive, conversation list, etc.).

2. The header contains exactly two tabs: **All Files** and **Only Markdown**. The active tab is visually distinguished (selected state). The inactive tab is visible but de-emphasized.

3. The default active tab when the panel first opens is **All Files**.

4. The header is only shown when the panel is in a fully enabled state with at least one working directory. It is not shown during loading states, error states (remote session unsupported, WSL unsupported, panel disabled), or when the panel is in any pending/unavailable state. In those states the existing error or loading UI is shown as-is.

5. Clicking a tab switches the panel to that mode instantly. No loading indicator appears during the switch.

6. The selected tab persists for the lifetime of the panel instance. Closing and reopening the panel resets to **All Files**.

### All Files mode

7. In **All Files** mode the tree renders exactly as it does today. No behavior, layout, or filtering changes.

### Only Markdown mode — general

8. In **Only Markdown** mode the tree shows only items that are relevant to markdown content. Specifically:
   - Only files whose name ends in `.md` (case-insensitive) are shown.
   - A directory is shown only if it recursively contains at least one `.md` file anywhere in its subtree. A directory with zero `.md` descendants — at any depth — is fully hidden, including its row in the tree.

9. The markdown filter applies at every level of the tree: a directory visible at depth 1 still hides its subdirectories that contain no `.md` files, and hides any non-`.md` files within itself.

10. Expand/collapse interaction for directories in **Only Markdown** mode works the same as in **All Files** mode. User-initiated collapses are respected; a collapsed directory still hides non-qualifying files when expanded again.

### Only Markdown mode — RECENT section

11. A **RECENT** section appears at the very top of the panel content area, above all root directories, when at least one `.md` file has been opened in the current workspace during the current application session.

12. **RECENT** shows up to 5 `.md` files, ordered by most recently opened first. If more than 5 `.md` files have been opened, only the 5 most recent are shown.

13. Files in **RECENT** are displayed as a flat list with no folder nesting. Each entry shows only the file name (not its full path). Rows are indented one level under the **RECENT** section heading to stay visually consistent with the indentation of contents under other section headings (e.g. dot-directory sections).

14. Clicking a file in **RECENT** opens it in the same way as clicking a file in the regular tree.

15. The **RECENT** list updates live as the user opens `.md` files — the list reflects the latest state without requiring the panel to be closed and reopened, or the tab to be toggled.

16. If the user has not opened any `.md` files in the current workspace session, the **RECENT** section (including its heading) is not shown. The panel content begins directly with the directory tree.

17. **RECENT** is scoped to the current workspace (working directories). Files opened in other workspaces or other sessions do not appear.

### Only Markdown mode — dot-directories

18. Any dot-directory that appears at the **top rendered level** in Only Markdown mode is rendered as a labeled section header rather than as an ordinary collapsible directory row. This includes both (a) a workspace-root path that itself starts with `.` (e.g. the user opened `~/.cursor` as a working directory) and (b) a dot-directory that is a direct child of a non-dot workspace root (e.g. `.claude/` inside `/my-project`). The section label is the directory name uppercased with the leading dot removed: `.claude` → **CLAUDE**, `.cursor` → **CURSOR**, `.worktree` → **WORKTREE**. Dot-directories nested deeper in the tree (e.g. `repo/src/.git`) keep the ordinary collapsible directory row.

19. The section header is visually distinct from ordinary tree rows (e.g. all-caps label, no indent, no expand/collapse chevron). It is not clickable and does not toggle.

20. The `.md` contents of a dot-directory appear directly below its section header, indented and tree-structured as normal. The same "only show directories that recursively contain `.md`" rule applies within the dot-directory subtree.

21. If a dot-directory contains no `.md` files recursively, its section header is not shown.

22. Non-dot workspace-root directories (e.g. `src`, `docs`, `repo`) render their markdown-filtered subtree without their own root header — children are placed at the top level of the panel content. Folders inside the subtree retain ordinary expand/collapse behavior.

23. The ordering of sections in the panel follows the same order as the working directories supplied to the panel: non-dot root directories appear in their natural order, and dot-directories appear as sections interleaved in the same positional order they would have in **All Files** mode.

### Only Markdown mode — empty states

24. If the entire workspace contains no `.md` files (no file at any depth in any root directory ends in `.md`), the tree area below the header shows an empty-state message indicating that no markdown files were found. The **RECENT** section is not shown.

25. If `.md` files exist but all are inside hidden/ignored paths, the behavior follows the same rule as §24 — visible tree is empty, empty-state message is shown.

### Interaction invariants

26. Switching from **Only Markdown** back to **All Files** restores the complete unfiltered tree. Any folders the user had expanded or collapsed in **All Files** mode before switching are in the same state as when they left.

27. Opening a `.md` file from the **Only Markdown** tree (either from **RECENT** or from the filtered tree) uses the same file-open mechanism as **All Files** mode — the same editor, the same tab behavior.

28. The **Only Markdown** filter does not affect the Global Search panel, the Warp Drive panel, or any other left-panel view. It is scoped to the Project Explorer only.

29. If the working directories change while **Only Markdown** mode is active (e.g. the user navigates to a new directory in the terminal), the filtered tree updates to reflect the new set of root directories using the same rules as above.

30. The tab selection is per-panel-instance. If multiple windows are open, each can independently be in **All Files** or **Only Markdown** mode.
