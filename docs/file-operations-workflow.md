# File operation workflow

**Review draft**

Reclaiming disk space must work when the filesystem is already full. Use **Move to Trash** for recoverable removal and **Delete Permanently** for immediate space reclamation. Permanent deletion should work in place without copying data, creating a workspace, or writing a recovery journal. The remaining concurrency tradeoff is documented below.

## Current behavior

| Operation | Linux | Windows |
| --- | --- | --- |
| Copy | Stages on the destination filesystem, verifies the staged data, and publishes it without replacing an existing entry unless approved. Ordinary staging is removed when the worker exits normally. Overwrite can retain the previous destination in `.efm-copy-*`. | Stages before publication. After a successful approved copy overwrite, SFM removes the previous file and its `.sfm-overwrite-*` recovery folder. |
| Move | Uses staged copy, including on the same filesystem. After publication, it verifies the destination before removing the source. A staged move temporarily needs space for the copy. | Tries a same-volume rename. Across volumes, it stages a copy and verifies the destination before source cleanup. |
| Permanent Delete | Creates an empty `.efm-delete-*` workspace beside the selection and records recovery metadata in the app config. It renames each verified entry into the workspace before unlinking it. A full target filesystem can prevent workspace creation. A full config filesystem can prevent a journal write. | Removes entries through verified handles. Permanent Delete creates no SFM staging directory. |

[Linux transfer worker](../src-tauri/src/workers/copy_worker.rs) · [Windows transfer worker](../src-tauri/src/workers/windows_transfer.rs) · [Linux Delete worker](../src-tauri/src/workers/delete_worker.rs) · [Windows Delete worker](../src-tauri/src/workers/windows_delete_worker.rs)

## Nautilus comparison

This comparison is based on the GNOME Nautilus source. GIO handles the actual filesystem or provider operations, so behavior can vary by backend.

| Operation | Nautilus | SFM today and proposed direction |
| --- | --- | --- |
| Copy | Passes individual files and their final destinations to GIO and recurses into folders. Nautilus does not stage and verify an entire copy tree before publication. | Linux stages and verifies the tree. Keep that behavior for now. It costs temporary space, so check capacity and remove disposable staging promptly. |
| Move | Tries a native move first with copy fallback disabled. It sends entries that need fallback to a separate recursive transfer path and checks space when that path needs to copy data. | Windows already tries a native rename. Make eligible Linux moves rename-first too. Keep verified Copy followed by source cleanup when data has to cross filesystems. |
| Overwrite and merge | Sends approved file replacements through GIO overwrite. For directory-on-directory conflicts, it merges into the existing folder and handles conflicts while recursing. Destination-only children remain. Nautilus does not keep an SFM-style overwrite backup. | Linux Overwrite replaces the whole folder and retains the old tree. Windows Copy discards the original after publication. Windows Move retains it. Add Merge as a distinct choice and reclaim verified overwrite backups under the selected retention policy. |
| Move to Trash and Undo | Uses GIO Trash and records successfully trashed items for Undo. Undo looks up the entries using their original path and deletion time, then attempts to move them back. If Trash is unavailable, Nautilus offers permanent deletion as a separate choice. | Add **Move to Trash** and **Undo Move to Trash**. Restore only the items recorded for that action. If the original name is occupied, leave the Trash item intact and surface the conflict. |
| Permanent Delete | Calls GIO delete on the entry in place. For a nonempty folder it enumerates and deletes the children, then retries the folder. Nautilus creates no application staging directory for this path. | Make Linux **Delete Permanently** an explicit in-place operation. Windows already deletes in place through verified handles. Give both paths progress and clear partial-failure reporting. |

[Nautilus Copy and overwrite](https://github.com/GNOME/nautilus/blob/main/src/nautilus-file-operations.c#L4212) · [Directory conflicts and merge](https://github.com/GNOME/nautilus/blob/main/src/nautilus-file-operations.c#L4317) · [Move first pass](https://github.com/GNOME/nautilus/blob/main/src/nautilus-file-operations.c#L4872) · [Move fallback and space checks](https://github.com/GNOME/nautilus/blob/main/src/nautilus-file-operations.c#L5261) · [Trash operation](https://github.com/GNOME/nautilus/blob/main/src/nautilus-file-operations.c#L1370) · [Trash Undo](https://github.com/GNOME/nautilus/blob/main/src/nautilus-file-undo-operations.c#L1617) · [Permanent deletion](https://github.com/GNOME/nautilus/blob/main/src/nautilus-file-operations.c#L1170)

## Proposed workflow

### Copy and Move

1. Check known staging space requirements before writing. If there is insufficient space, report the shortfall and leave the source and any existing destination intact. Account for both the staged replacement and the time the old destination will remain on disk.
2. Use an atomic no-replace rename for eligible same-filesystem moves. A simple rename should require no second copy of the file contents. Keep staged Copy and staged cross-filesystem Move for paths that need them.
3. Stage and verify the replacement, then publish it. An approved overwrite rechecks the destination and records recovery state before making changes. A staged Move starts source cleanup only after publication and verification.
4. Remove disposable staging on success, cancellation, or a handled failure. If publication succeeded and source cleanup stopped, report the committed destination and any source entries that remain.

### Move to Trash and Undo

Use the system Trash where supported. Move to Trash remains recoverable and normally keeps the bytes allocated until Trash is emptied or the item is permanently deleted. Trash may itself need space for metadata, so it is unsuitable as the full-disk reclamation path. [FreeDesktop Trash Specification](https://specifications.freedesktop.org/trash/latest/)

1. Offer **Move to Trash** as the normal recoverable action and **Delete Permanently** as a separate explicit action.
2. Record successfully trashed items for Undo. A restore goes back to the original location where possible. If it would overwrite a newer entry, keep the trashed item and report the conflict.
3. If Trash is unavailable or the operation fails for lack of space, report the failure and offer Delete Permanently as a separate choice. A failed Trash operation must never silently become permanent deletion.
4. Keep persistent Undo history out of the first implementation. A system Trash item remains available for restoration independently of SFM’s session Undo.

### Permanent Delete in place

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

- **Overwrite policy for review.** Immediate cleanup after a verified commit frees the most space. Bounded retention gives a short undo window and adds a disk budget and maintenance work. Avoid an unlimited retention policy.
- **Older leftovers.** Start with a read-only inventory. Report path, size, journal state, and whether an original or isolated entry remains. Automatically remove a workspace only when its identity and disposable contents can be established. A directory name or age alone cannot establish that.
- **Backups.** Exclude verified active staging when recursively copying with SFM. Keep legacy workspaces and retained originals visible for review. Backup tools outside SFM have their own inclusion rules.

## Acceptance cases

| Case | Expected result |
| --- | --- |
| Copy or cross-filesystem Move fills the destination during staging | The source and previous destination survive. No incomplete final entry appears. Disposable staging is removed or reported if cleanup is blocked. |
| Eligible same-filesystem Move with little free space | Rename succeeds when the filesystem permits it, without staging a second copy. |
| Move to Trash, then Undo | Undo restores only items from the recorded action. If the original name is occupied, both entries survive. |
| Trash unavailable or full | The item stays in place and SFM offers a separate permanent-delete choice. |
| Linux permanent Delete with a full target or config filesystem | Delete proceeds without creating a workspace or journal. Unselected entries and symlink targets survive. Verify the behavior when entries or their parents change concurrently. |
| Cancellation or process termination before and after publication | Recovery keeps or restores the original where appropriate. A competing destination is preserved. The cleanup policy applies only after the commit is verified and recorded. |
| Old workspace with unknown or incomplete records | The inventory reports it and preserves the contents for review. |
| Recursive Copy while another operation is staging | Verified active staging stays out of the copy. Ordinary similarly named folders remain included. |
