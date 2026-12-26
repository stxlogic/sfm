# File operation workflow

Reclaiming disk space must work when the filesystem is already full. Use **Move to Trash** for recoverable removal and **Delete Permanently** for immediate space reclamation. Permanent deletion runs in place without copying data, creating a workspace, or writing a recovery journal. The remaining concurrency tradeoff is documented below.

## Interrupted Linux copies

A forced exit during a write can leave a partial `.efm-copy-*.tmp` sibling. Recovery and retry leave that file alone. The [worker termination tests](archive/CONVERSION_PLAN.md#linux-copy-termination--2026-12-13) verify the previous destination survives until an approved retry publishes the complete copy.

## Linux source changes during transfer

Before publishing a temporary sibling, SFM rechecks the source device and inode. Replacing the source with a different file containing identical bytes fails the copy. A retry checks the destination again and asks about any new conflict. This check cannot prevent changes after the final check. See the [Linux transfer regressions](archive/CONVERSION_PLAN.md#linux-automated-checks) for source removal, replacement, rename and retry results. The [packaged Linux checks](archive/CONVERSION_PLAN.md#packaged-linux-transfer-interruption) passed for copy, overwrite, merge and move cleanup. Linux provider acceptance closed by [user sign-off](archive/CONVERSION_PLAN.md#linux-manual-acceptance). Windows checks remain open.

## Disk space after a transfer

When a drop or paste reports changed files, the receiving window refreshes capacity for the destination mount and for any source mounts affected by move cleanup. A pending reading gets one follow-up. Cancelling before any changes leaves cached readings intact.

Linux renderer checks on 2026-12-13 passed all 12 cases with mocked IPC and no skips. Run `xvfb-run -a npm run test:renderer -- --grep 'drop refreshes|disk-space probes coalesce|Navbar disk space|internal drag switches|native file drops copy|dragging selected items to a folder|cancelled move|partial move cleanup|move updates both'`. The new drop cases cover cached and pending readings, cross-mount moves and unchanged cancellations. Physical device timing was outside this fixture.

## Current behavior

| Operation | Linux | Windows |
| --- | --- | --- |
| Copy | Creates folders in place and verifies one temporary sibling file at a time. MTP uses exclusive direct creation. | Creates folders in place and verifies one temporary sibling file at a time. |
| Move | Eligible local moves rename each entry without replacing existing names. Copy-based moves verify the entire batch before source cleanup. Cancellation during cleanup can leave some sources in place after others have been removed. | Can rename within a fixed local drive. Copy-based moves verify the entire batch before source cleanup. |
| Overwrite and Merge | Rechecks approved replacements before publication. Folder Merge preserves destination-only children and prompts separately for matching files. | Same. |
| Trash and Undo | GIO moves local entries to system Trash. The Edit menu and Ctrl+Z restore the latest recorded action in the window. | Move to Recycle Bin and Ctrl+Z use the Windows Shell on fixed local drives. |
| Permanent Delete | Removes verified entries relative to open directory handles. Move cleanup still uses isolation where supported. | Removes entries through verified handles. |

[Linux transfer worker](../src-tauri/src/workers/copy_worker.rs) · [Windows transfer worker](../src-tauri/src/workers/windows_transfer.rs) · [Linux Delete worker](../src-tauri/src/workers/delete_worker.rs) · [Windows Delete worker](../src-tauri/src/workers/windows_delete_worker.rs)

See [Direct transfers and folder merging](direct-transfers-and-merge.md) for space requirements, merge choices, and remaining verification.

## Nautilus comparison

This comparison is based on the GNOME Nautilus source. GIO handles the actual filesystem or provider operations, so behavior can vary by backend.

| Operation | Nautilus | SFM today | Remaining work |
| --- | --- | --- | --- |
| Copy | Passes each file and its final destination to GIO and recurses into folders. | Creates folders in place. For each regular file, SFM writes and verifies a temporary sibling before renaming it into place. GVfs MTP uses exclusive direct creation. | Verify Windows capacity checks on local and network drives. |
| Move | Tries a native move first. For entries that require copying, it checks space and uses a recursive transfer. | Linux can rename a selection on the same supported local filesystem. Windows can rename entries on the same fixed local drive. Linux and Windows verify the entire copied batch before removing sources. Cancellation during cleanup can leave some sources in place. | Verify Windows fallback behavior on mapped drives and UNC paths. |
| Overwrite and merge | Uses GIO overwrite for approved replacements. Recursively merges folders, resolving conflicts as it encounters them. | Both platforms preserve destination-only children and prompt separately for matching files before merging. SFM rechecks approved replacements before publication. Keeping a nested item during a move retains the entire source batch for review. | Verify Rename on Windows shares. |
| Move to Trash and Undo | Records successful Trash operations. Undo uses the original path and deletion time to locate items. If Trash is unavailable, Nautilus offers permanent deletion separately. | Linux uses GIO Trash. Undo checks the recorded item and parent identity and keeps conflicting items in Trash for retry. | Verify Windows file and folder restore collisions and retry. |
| Permanent Delete | Deletes in place through GIO. For a nonempty folder, it deletes the children and retries the folder. | Both platforms delete in place. Linux tests cover full block and inode capacity. | Verify native Windows and physical MTP behavior. |

**After a move in SFM**, open listings reflect the completed transfers. For example, cutting a file from a subfolder and pasting it into its parent triggers a fresh size scan for the subfolder. Neither listing needs a full reload. The [renderer test](../tests/renderer.spec.js) checks both the size change and the directory requests.

[Nautilus Copy and overwrite](https://github.com/GNOME/nautilus/blob/main/src/nautilus-file-operations.c#L4212) · [Directory conflicts and merge](https://github.com/GNOME/nautilus/blob/main/src/nautilus-file-operations.c#L4317) · [Move first pass](https://github.com/GNOME/nautilus/blob/main/src/nautilus-file-operations.c#L4872) · [Move fallback and space checks](https://github.com/GNOME/nautilus/blob/main/src/nautilus-file-operations.c#L5261) · [Trash operation](https://github.com/GNOME/nautilus/blob/main/src/nautilus-file-operations.c#L1370) · [Trash Undo](https://github.com/GNOME/nautilus/blob/main/src/nautilus-file-undo-operations.c#L1617) · [Permanent deletion](https://github.com/GNOME/nautilus/blob/main/src/nautilus-file-operations.c#L1170)

## Implementation and verification

### Copy and Move

Linux estimates peak space before writing new entries and regular-file replacements. It counts the incoming file before crediting space that the previous destination might release. Each write checks actual capacity again. Merges check files individually. The sparse-file test verifies that insufficient space stops a replacement batch before its first addition. Eligible same-filesystem renames skip this check.

### Move to Trash and Undo

Press **Delete**, click the toolbar trash icon, or choose **Move to Trash** from Edit or the context menu to move items without confirmation. **Shift+Delete** or **Delete Permanently** opens a confirmation dialog. **Edit → Undo Move to Trash** or **Ctrl+Z** restores the latest action in that window. The [Trash worker](../src-tauri/src/workers/trash.rs) matches new GIO Trash records by original path and file ID, then checks the Trash URI, deletion time and parent identity on restore. Undo retains failed items for retry. Closing the window ends its history. The system Trash retains the files.

Trash needs metadata space and a working GIO Trash backend. Failed attempts never trigger permanent deletion. If a successful move cannot be uniquely matched, restore that item from the system Trash. The isolated D-Bus test used a temporary home and verified that a folder restores while an occupied filename remains in Trash, then succeeds on retry.

On Windows, choose **Move to Recycle Bin** and use **Ctrl+Z** in the same window to undo. The [Windows worker](../src-tauri/src/workers/windows_trash.rs) uses a recycle-only Shell operation for fixed local drives. It rejects reparse points and network locations. If the original folder changed or the name is occupied, the item stays in the Recycle Bin for retry. Clearing the name allows another Undo attempt.

### Permanent Delete

**Delete Permanently** has no Undo. Linux verifies the parent and ancestors, avoids following symlinks, and rechecks each entry immediately before directory-relative unlink. Another process can still replace a name between that check and unlink. Copy-based Move cleanup keeps its separate isolation and recovery path.

The Linux test on a private 128 KiB tmpfs with 32 inodes exhausted blocks and inodes separately. Both runs removed the selected file, released capacity, preserved an unrelated file and created no recovery directory. Open handles and other hard links can delay reclamation. Cancellation leaves completed deletions in place.

### Outstanding platform checks

- Native Windows requires a Windows host for local volumes, mapped drives, UNC, interrupted moves, Rename and low-space checks. Run the Recycle Bin and Undo smoke cases on Windows.
- Physical Android MTP and native Wayland drag-out to an external receiver remain unverified. Use disposable fixtures on the target devices.
- Worker tests cover forced shutdown and restart recovery. A graphical multi-operation shutdown and relaunch during cleanup remains open.

### Cleanup and restart recovery

Run `python3 scripts/review-staging.py /path/to/folder` for a read-only inventory of immediate staging candidates. Each JSON line reports a path, logical size, available journal information and potential retained entries. Use `--recovery` to select another delete journal directory. A matching name or parsed journal does not establish ownership. The script never removes files.

```mermaid
flowchart TD
    A[Finish operation or inspect workspace on restart] --> B{What can SFM verify?}
    B -->|Only disposable staging remains| C[Remove staging]
    B -->|Replacement is verified and commit recorded| D[Apply overwrite retention policy]
    B -->|Interrupted operation holds an original| E{Original name vacant?}
    E -->|Yes| F[Restore original and clean empty workspace]
    E -->|No| G[Retain and report path and size]
    B -->|Missing record or uncertain ownership| G
```

- **Overwrite cleanup.** Successful Copy and Move replacements remove disposable overwrite backups. If cleanup cannot establish that a remaining artifact is disposable, keep it for recovery review.
- **Older leftovers.** Start with a read-only inventory. Report path, size, journal state, and whether an original or isolated entry remains. Automatically remove a workspace only when its identity and disposable contents can be established. A directory name or age alone cannot establish that.
- **Backups.** Linux recursive Copy skips registered active staging during estimation and transfer. A focused test verifies that a similarly named personal file is copied. Keep legacy workspaces and retained originals visible for review. Backup tools outside SFM have their own inclusion rules.

## Acceptance cases

| Case | Expected result |
| --- | --- |
| Copy or cross-filesystem Move fills the destination during staging | The source and the current file’s previous destination survive. Completed files and partially populated folders can remain. |
| Cut a file from a subfolder and paste it into its parent | The file appears in the parent, disappears from the open subfolder, and the subfolder’s displayed size updates without a manual refresh. |
| Eligible same-filesystem Move with little free space | Rename succeeds when the filesystem permits it, without staging a second copy. |
| Merge same-name folders | Destination-only children survive. Matching files require separate choices. If a nested conflict is kept during Move, the batch's sources remain. |
| Move to Trash, then Undo | Undo restores only items from the recorded action. If the original name is occupied, both entries survive. |
| Trash unavailable or full | The item stays in place and SFM offers a separate permanent-delete choice. |
| Linux permanent Delete with a full target or config filesystem | Delete proceeds without creating a workspace or journal. Unselected entries and symlink targets survive. Verify the behavior when entries or their parents change concurrently. |
| Cancellation or process termination before and after publication | The previous file survives until publication. Published files remain. A hard crash can leave a temporary sibling for review. |
| Old workspace with unknown or incomplete records | The inventory reports it and preserves the contents for review. |
| Recursive Copy while another operation is staging | Verified active staging stays out of the copy. Ordinary similarly named folders remain included. |
