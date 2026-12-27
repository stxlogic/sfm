# Tear-away tabs

**Draft for review · 2026-12-26**

Review and revise this proposal with the project owner before implementation. The behavior and sequence below are open for changes.

## Proposed behavior

Use VS Code’s tab dragging as a reference.

1. **Reorder within a window.** Drag a tab horizontally. Show a floating preview and an insertion marker. Keep ordinary clicks, close buttons, keyboard navigation, and file drops on tabs working.
2. **Move to a new window.** Drop outside the window to open a new SFM window near the cursor where the platform permits. Offer the same action through **Move Tab to New Window** in the tab context menu.
3. **Move between windows.** Highlight the destination tab strip and show the insertion position. Support dragging a detached tab back to its original window. Close a secondary window when its last tab moves successfully.

Preserve the folder, back and forward history, scroll position, selection, filters, and view settings. Escape cancels the drag. Keep the source tab until the destination confirms it loaded the transferred tab. If the transfer fails, leave the original intact.

## Implementation notes for review

Start with reordering and detaching, then add cross-window reattachment. Reuse SFM’s tab session handling and Tauri window creation where possible. The current new-window command takes a path. A full transfer also needs the tab state and a way to confirm the destination is ready.

Before coding, decide what happens when the last tab leaves the main window and how to handle special views such as search results and Settings.

## Proposed validation

- Use Playwright to check reordering, detaching, reattaching, state preservation, cancellation, failed transfers, keyboard controls, and file drops.
- Use Rust tests to check window creation and transfer handling, including a destination that closes before confirming.
- Verify native drag behavior and window placement on Linux, including Wayland, and Windows. Record any platform limitations separately.
