# File operation workflow

**Review draft**

Reclaiming disk space must work when the filesystem is already full. Use **Move to Trash** for recoverable removal and **Delete Permanently** for immediate space reclamation. Permanent deletion should work in place without copying data, creating a workspace, or writing a recovery journal. The remaining concurrency tradeoff is documented below.

## Current behavior

| Operation | Linux | Windows |
| --- | --- | --- |
| Copy | Creates folders in place and verifies one temporary sibling file at a time. MTP uses exclusive direct creation. | Creates folders in place and verifies one temporary sibling file at a time. |
| Move | Copy-based moves verify the entire batch before source cleanup. Cancellation during cleanup can leave some sources in place after others have been removed. | Can rename within a fixed local drive. Copy-based moves verify the entire batch before source cleanup. |
| Overwrite and Merge | Rechecks approved replacements before publication. Folder Merge preserves destination-only children and prompts separately for matching files. | Same. |
| Permanent Delete | GVfs MTP deletes entries in place without an isolation workspace. Other Linux paths rename verified entries into an adjacent `.efm-delete-*` workspace before unlinking and record recovery metadata in the app config. A full target or config filesystem can block that isolation path. | Removes entries through verified handles. Permanent Delete creates no SFM staging directory. |

[Linux transfer worker](../src-tauri/src/workers/copy_worker.rs) · [Windows transfer worker](../src-tauri/src/workers/windows_transfer.rs) · [Linux Delete worker](../src-tauri/src/workers/delete_worker.rs) · [Windows Delete worker](../src-tauri/src/workers/windows_delete_worker.rs)

See [Direct transfers and folder merging](direct-transfers-and-merge.md) for space requirements, merge choices, and remaining verification.

## Nautilus comparison

This comparison is based on the GNOME Nautilus source. GIO handles the actual filesystem or provider operations, so behavior can vary by backend.

| Operation | Nautilus | SFM today | Remaining work |
| --- | --- | --- | --- |
| Copy | Passes each file and its final destination to GIO and recurses into folders. | Creates folders in place. For each regular file, SFM writes and verifies a temporary sibling before renaming it into place. GVfs MTP uses exclusive direct creation. | Check available space before writing, including room for the entire incoming file during replacement. |
| Move | Tries a native move first. For entries that require copying, it checks space and uses a recursive transfer. | Windows can rename entries on the same fixed local drive. Linux and Windows verify the entire copied batch before removing sources. Cancellation during cleanup can leave some sources in place. | Add rename support for eligible Linux moves and verify Windows fallback behavior on mapped drives and UNC paths. |
| Overwrite and merge | Uses GIO overwrite for approved replacements. Recursively merges folders, resolving conflicts as it encounters them. | Both platforms preserve destination-only children and prompt separately for matching files before merging. SFM rechecks approved replacements before publication. Keeping a nested item during a move retains the entire source batch for review. | Show sizes and modification dates in the conflict dialog when available. |
| Move to Trash and Undo | Records successful Trash operations. Undo uses the original path and deletion time to locate items. If Trash is unavailable, Nautilus offers permanent deletion separately. | SFM offers permanent deletion only. | Add system Trash and session Undo. If the original name is occupied, keep the item in Trash and report the conflict. |
| Permanent Delete | Deletes in place through GIO. For a nonempty folder, it deletes the children and retries the folder. | Windows and Linux GVfs MTP delete in place. Other Linux paths require an adjacent workspace and a recovery record, so a full target or config filesystem can block deletion. | Extend in-place deletion to the remaining Linux paths and verify progress and partial-failure reporting. |

**After a move in SFM**, open listings reflect the completed transfers. For example, cutting a file from a subfolder and pasting it into its parent triggers a fresh size scan for the subfolder. Neither listing needs a full reload. The [renderer test](../tests/renderer.spec.js) checks both the size change and the directory requests.

[Nautilus Copy and overwrite](https://github.com/GNOME/nautilus/blob/main/src/nautilus-file-operations.c#L4212) · [Directory conflicts and merge](https://github.com/GNOME/nautilus/blob/main/src/nautilus-file-operations.c#L4317) · [Move first pass](https://github.com/GNOME/nautilus/blob/main/src/nautilus-file-operations.c#L4872) · [Move fallback and space checks](https://github.com/GNOME/nautilus/blob/main/src/nautilus-file-operations.c#L5261) · [Trash operation](https://github.com/GNOME/nautilus/blob/main/src/nautilus-file-operations.c#L1370) · [Trash Undo](https://github.com/GNOME/nautilus/blob/main/src/nautilus-file-undo-operations.c#L1617) · [Permanent deletion](https://github.com/GNOME/nautilus/blob/main/src/nautilus-file-operations.c#L1170)

## Proposed workflow

### Copy and Move follow-ups

1. Check known staging space requirements before writing. If there is insufficient space, report the shortfall and leave the source and any existing destination intact. Account for both the staged replacement and the time the old destination will remain on disk.
2. Add atomic no-replace rename for eligible Linux same-filesystem moves. Verify the existing Windows rename path and the copy-based fallback on native Windows, including mapped drives and UNC paths.
3. Exercise low-space transfers and interruption before and during source cleanup. Verify that partial results report the published destinations and any remaining source entries.

### Move to Trash and Undo

Use the system Trash where supported. Move to Trash remains recoverable and normally keeps the bytes allocated until Trash is emptied or the item is permanently deleted. Trash may itself need space for metadata, so it is unsuitable as the full-disk reclamation path. [FreeDesktop Trash Specification](https://specifications.freedesktop.org/trash/latest/)

1. Offer **Move to Trash** as the normal recoverable action and **Delete Permanently** as a separate explicit action.
2. Record successfully trashed items for Undo. A restore goes back to the original location where possible. If it would overwrite a newer entry, keep the trashed item and report the conflict.
3. If Trash is unavailable or the operation fails for lack of space, report the failure and offer Delete Permanently as a separate choice. A failed Trash operation must never silently become permanent deletion.
4. Keep persistent Undo history out of the first implementation. A system Trash item remains available for restoration independently of SFM’s session Undo.

### Permanent Delete in place for remaining Linux paths

1. After the user chooses Delete Permanently, delete the selected entries where they are. Create no workspace, backup, or journal for the operation. Permanent deletion has no Undo.
2. Preserve protections against escaping the selected tree. On Linux, use directory-relative operations against opened parents, avoid following symlinks, and recheck entries just before removal. An identity check followed by a name-based unlink still has a small race. Review that tradeoff explicitly before replacing the current isolation path.
3. Report which entries were removed and which remain when a filesystem error or cancellation interrupts the operation. Completed deletions stay deleted.
4. Test zero available blocks and inode exhaustion on disposable filesystems. Verify that SFM can start deletion without allocating a workspace or writing recovery metadata on either the target or config filesystem. Space becomes available when the filesystem releases the data, which can be delayed by open handles or additional links.

### Cleanup and restart recovery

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
- **Backups.** Exclude verified active staging when recursively copying with SFM. Keep legacy workspaces and retained originals visible for review. Backup tools outside SFM have their own inclusion rules.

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
