# Direct transfers and folder merging

Draft for review on `feature/direct-transfers-and-merge`, starting from `1de51be`. No implementation changes yet. See the [existing workflow comparison](file-operations-workflow.md) for background.

## Goal

Match the Nautilus Copy and Move workflow on Linux and Windows. Avoid transfer staging directories, persistent overwrite backups and the free space required for a second full copy. Keep the existing job, progress, cancellation, clipboard and listing updates.

## Proposed behavior

- **Copy** writes new files directly to their final names. Create them exclusively so a concurrent writer triggers a conflict.
- **Move** tries a native rename first when eligible. For cross-filesystem moves, copy directly and verify each destination before removing its source. Keep skipped or failed items and their parent folders at the source.
- **Replace** requires approval and a fresh destination check. Prompt again if the destination changed. Reject self-copy and avoid writing through links or modifying unrelated hard links.
- **Merge** recurses into an existing folder. Preserve destination-only children and resolve nested collisions individually. Reject copying a folder into itself or its descendants.
- **Cancel** stops further work. Keep completed items, clean up incomplete new files only when ownership is certain, and report partial results. Do not delete older recovery workspaces.

## Decision before implementation

Direct replacement can lose the previous contents if a write fails, the disk fills or the user cancels. Confirm the acceptable failure behavior before implementing replacement. A temporary sibling file followed by an atomic rename can preserve the original, but needs space for the incoming file. Do not silently fall back to a destructive write. Space checks must reflect the chosen strategy and filesystem. Same-volume renames should require no file-data copy.

## Conflict dialog

Reuse the existing renderer dialog. Show the incoming and existing items with sizes and modification dates where available.

| Collision | Prompt | Actions |
| --- | --- | --- |
| Folder and folder | Merge folder “Documents”? | Cancel, Skip, Rename, Merge |
| File and file | Replace file “Report.pdf”? | Cancel, Skip, Rename, Replace |
| File and folder | The destination has a different type. | Cancel, Skip, Rename |

Rename changes the incoming destination name and checks it again. Keep “Apply to all” scoped to the operation and conflict type. Merge All never grants permission to replace files. Cancel stops the job, while Skip leaves only the selected item untouched.

## Implementation order

1. Review failure handling and add regression cases for the agreed behavior. Inspect `src-tauri/src/workers/copy_worker.rs`, `windows_transfer.rs` and `windows_replace.rs`. Keep archive staging separate.
2. Implement direct Copy and approved replacement. Remove transfer-only staging and adjust capacity checks. Preserve destination checks and existing recovery support for interrupted older jobs.
3. Add eligible Linux rename-first moves and reuse the Windows path. Verify cross-filesystem copies before source cleanup.
4. Add recursive Merge and nested conflict handling. Pass conflict types and decisions through the existing transfer interface. Adapt the dialog in `frontend/renderer/tauri-app.js` and `index.html`.
5. Test both platforms locally and on SMB. Cover low space, cancellation, interrupted writes, stale approvals, links, mixed nested conflicts, skipped Move sources and absence of leftover transfer folders. Check keyboard focus and independent Apply to All choices.

## Deferred

Review the Electron **File Conflicts** tab before deciding whether to port it. The reference is in the sibling Electron checkout at `src/main/preload.js` near line 9587. It lists Name, Destination and Action with per-row Overwrite or Keep and bulk Overwrite All or Skip All. Keep conflict decisions independent of how the renderer displays them.

Undo is a new feature outside this parity work. Archive, Delete and Trash workflows are unchanged.
