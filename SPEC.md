# Product and UX spec

Record product decisions and interaction patterns to avoid here.

## Electron parity

- The existing Electron app in the sibling `electron-file-manager` repository is the source of truth for design and interaction decisions in this port. Review the corresponding Electron workflow before implementing or changing its Tauri counterpart. Match the layout, placement, styling, controls, and behavior.
- Discuss any proposed user-facing deviation with the user and agree on it before implementing it. This applies to deliberate improvements and to differences required by platform or framework constraints.

## Settings and persistence

- Store durable settings and user data in application config files. This includes preferences, Workspace shortcuts, and saved tab sessions. Keep the storage format behind a shared persistence interface so changing it does not require rewriting the UI.
- Use localStorage for temporary state. If a ported feature temporarily stores durable data there, record the config-file destination and migration plan in the conversion plan before shipping it. Preserve existing values during migration.

## Editing

- Prefer inline editing for a value the user can already see. For example, rename a file or folder by editing its name in the current view.
- Avoid modal dialogs for routine single-field edits. Reserve dialogs for actions that require explicit confirmation or several related inputs.
- Rename opens inline fields for the selected items in listing order and selects the first name. Tab moves between fields, Enter saves the focused item, and Escape discards all remaining drafts. The input tooltip shows the save and cancel shortcuts.

## Selection

- A plain click on empty space in the folder listing clears the active tab’s selection. Clicks on cards and controls keep their usual behavior.
- Drag from empty listing space to select intersecting cards. Ctrl or Command adds to the existing selection. Keep the selection when the pointer is released, including after autoscroll. Escape restores the selection from before the drag. Suppress native text selection while the gesture is active.
- Keep drag selection in its own renderer module. Use the active tab’s selection state for grid, list, and grouped views, including virtualized cards.

## View updates

- Avoid refreshing the whole view whenever possible. Update the affected UI in place with JavaScript. For example, after creating a file or folder, add its card to the current listing while preserving scroll, selection, and focus.
- Apply external directory changes in place. Share a watcher between tabs showing the same path, batch filesystem events, and preserve unaffected cards, scroll, selection, and focus. Ignore results from locations the tab has left.

## Menus

- Use the main menu’s shared dropdown panel and row styles for tab toolbar menus. Match its background, border, spacing, typography, and hover and focus states. Sort By and Group By use these dropdowns. Use the same theme colors and filled dot for the active option across main, toolbar, and context menus.
- Use one chevron style for submenu triggers in main and context menus.
- Open toolbar dropdowns below their button when space allows. Keep them inside the viewport and support arrow keys, Enter, Escape, and outside clicks. Return focus to the button after selecting an option or pressing Escape.

## File operations

- Keep Paste available during Copy, Move, and Delete. Start an independent transfer immediately. If its paths overlap a running operation, show it waiting in the footer, let the user cancel it, and start it when the paths are free.
- Allow Delete and Rename on sibling items in a transfer's destination folder. For example, copying a folder to `/mnt/share/test` must leave `/mnt/share/other` available to delete or rename. Check both the old and new names before renaming. Protect the active source, target, and any containing folder whose deletion would affect the job.

## Drag-and-drop transfers

- Drag a selected item to carry the selection. Dragging an unselected item carries that item. A drop on a folder, ready tab, or filesystem place moves the items by default. Hold Ctrl or Command to copy.
- Keep the clipboard independent of dragging. Use the same transfer, conflict, cancellation, and overlap handling as Paste. Reject drops onto a selected folder, a descendant of a selected folder, or a known unwritable folder.
- Copy files dropped from other apps into the targeted folder, tab, sidebar location, or current listing background. Accept native filesystem paths and use the same transfer and conflict handling as internal drops.

## File operation regression tests

- Keep Playwright coverage for Copy, Move, and Delete working together on separate paths, blocking simultaneous operations on overlapping paths, and cancelling one job while the others continue. Verify that overlapping Paste requests wait and that an unrelated sibling in the destination folder can be deleted or renamed.
- Cover progress, overwrite choices, and in-place updates to the affected folder listings. Use the renderer suite for UI behavior and Rust tests with real files for path reservations, aliases, and cancellation.
- When changing a file operation, update the relevant regression tests and run both suites.

## Other patterns to avoid

<!-- Add new decisions here. -->
