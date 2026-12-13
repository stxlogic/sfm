# Direct transfers and folder merging

Implementation notes and remaining design work on `feature/direct-transfers-and-merge`, starting from `1de51be`. See the [existing workflow comparison](file-operations-workflow.md) for background.

## Goal

Match the Nautilus Copy and Move workflow on Linux and Windows. Avoid transfer staging directories, persistent overwrite backups and the free space required for a second full copy. Keep the existing job, progress, cancellation, clipboard and listing updates.

## Implemented transfer behavior

- **Copy** creates directories at their final paths. For each regular file, write one temporary sibling, flush and compare bytes, then rename into place. Use no-replace publication for new names. GVfs MTP retains exclusive direct creation because rename can lose files on that provider.
- **Replace** rechecks the approved version immediately before publication. A failed write leaves the previous file in place. Each job needs temporary space for the current incoming file plus the space consumed by completed additions or growth. A single large replacement still needs room for the whole incoming file.
- **Move** collects known conflicts before copying a multi-item selection. The existing dialog resubmits deferred items and approved replacements together. Skipped items remain at the source. Windows can rename eligible entries within a fixed local drive.
- **Batch verification** runs after all selected copies finish. Check every source tree against its destination before beginning source removal. Check entries again during cleanup. A failure or cancellation before cleanup retains the sources. An interruption during cleanup can leave some sources already removed and others still present.
- **Retry** may require copying the file or folder again. Previously published files and partial folders can remain. Normal error handling removes temporary files where possible. A hard crash can leave a temporary file. Do not remove unrelated or legacy workspaces based on name alone.

**Merge** combines same-name directories recursively on Linux and Windows. Destination-only items survive. Merge All applies only to folders. A separate prompt collects Keep or Overwrite choices for matching files before starting the merge. A nested file/folder type mismatch stays untouched. Keeping any nested item during Move retains the entire batch of sources for review.

## Further dialog improvements

Reuse the existing renderer dialog. Show the incoming and existing items with sizes and modification dates where available.

| Collision | Prompt | Actions |
| --- | --- | --- |
| Folder and folder | Merge folder “Documents”? | Cancel, Skip, Rename, Merge |
| File and file | Replace file “Report.pdf”? | Cancel, Skip, Rename, Replace |
| File and folder | The destination has a different type. | Cancel, Skip, Rename |

Rename changes the incoming destination name and checks it again. Keep “Apply to all” scoped to the operation and conflict type. Merge All never grants permission to replace files. Cancel stops the job, while Skip leaves only the selected item untouched.

## Remaining work

1. Test the workers on native Windows, including mapped drives, UNC paths and interrupted moves. Exercise low-space transfers on both platforms.
2. Add eligible Linux rename-first moves without bypassing the non-local batch verification requirement.
3. Review Rename and the optional Electron conflict view. Keep folder choices independent of file overwrite approval.

## Deferred

Review the Electron **File Conflicts** tab before deciding whether to port it. The reference is in the sibling Electron checkout at `src/main/preload.js` near line 9587. It lists Name, Destination and Action with per-row Overwrite or Keep and bulk Overwrite All or Skip All. Keep conflict decisions independent of how the renderer displays them.

Undo is a new feature outside this parity work. Archive, Delete and Trash workflows are unchanged.
