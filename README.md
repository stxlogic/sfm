# SFM

This is the separate Tauri v2/Rust starting point. The Electron app remains
unchanged and is still the working application.

The renderer markup, styles, and Bootstrap icons are copied into `frontend/`.
The Rust `common/libfs` module implements directory listing and file metadata; the
renderer has basic navigation, tabs, the file toolbar, grid/list layouts, grouping,
sorting, file selection, hidden-file visibility and quick filtering adapted from
the Electron preload. New Folder and same-directory no-replace Rename work for
local paths. Linux Delete now has confirmation, bounded scanning, progress and
cooperative cancellation; it is disabled on Windows and on kernels without the
required openat2 support. Linux local Copy/Paste stages and verifies regular files,
folders and symlinks before commit. Conflicts offer Keep, Overwrite, Skip All and
Overwrite All. Overwrite retains previous items in private sibling recovery
folders; interrupted originals are restored into empty destinations before the
next copy into that directory. Backups require manual review/cleanup. Journal updates tolerate temporary files left
by killed writers; Rust subprocess regressions cover SIGKILL at overwrite and recovery
checkpoints. Graphical-app termination and power-loss durability remain unverified. Linux local Cut/Paste uses the same verified
copy/commit path before guarded source cleanup. Copy replaces Cut intent; successful
moved roots leave the clipboard. Cancellation or cleanup failure retains the destination
and remaining source entries. Same-folder moves are rejected. Linux X11 native checks cover basic, overwrite, ext4-to-tmpfs, cleanup failure/retry,
cancellation and titlebar close. Partially cleaned roots leave the cut clipboard with
review guidance, preventing repeat Paste from replacing a full destination with the
remaining source tree. Windows, Wayland, crash/race hardening and packaged acceptance
remain outstanding. Layout, grouping, sorting
and hidden-file preferences use webview-local storage; they do not yet migrate the
Electron settings profile. This is not yet
a full port of `libfs.js` or the preload: file operations,
settings, recursive search, devices and GVFS/network support remain outstanding.
Linux grid/list/grouped views now render bounded PNG, JPEG, GIF, BMP, WebP and
PNG-backed ICO thumbnails, plus SVG previews in isolated image elements. Previews
load near the viewport, use a bounded memory cache and retain generic icons on
failure. Raster inputs over 16 MiB and SVG inputs over 1 MiB use fallback icons;
Windows supports bounded PNG previews and requests local JPEG, GIF, BMP, WebP,
ICO and video thumbnails from the Windows Shell. Files without a supported
thumbnail provider use their fallback icons.
See `CONVERSION_PLAN.md` for feature status and verification limits. See [SPEC.md](SPEC.md) for product and UX decisions.

## Code organization

The conversion follows Electron's file and module boundaries where practical:

| Electron reference | Tauri implementation | Status |
| --- | --- | --- |
| `src/common/libfs.js` | `src-tauri/src/common/libfs.rs` | Partial: local listing and metadata, with up to 32 concurrent inspections per listing. |
| `src/common/file_metadata.js` | `src-tauri/src/common/file_metadata.rs` | MIME mapping and permission helpers; Windows permission behavior remains approximate. |
| `src/main/preload.js` | `frontend/renderer/tauri-app.js` | Partial: selected UI workflows adapted to Tauri commands. |

Other Electron common modules should likewise be ported individually under
`src-tauri/src/common/`; Tauri command registration stays in `src-tauri/src/main.rs`.
Matching organization does not imply full behavioral parity: for example, Rust
`get_file` reports metadata errors instead of Electron's missing-file fallback,
and the Tauri listing returns partial failures and sorts its results. See the
conversion plan before relying on any workflow. Listing concurrency is not
globally bounded and in-flight filesystem calls are not cancellable.

## Prerequisites

- Rust and Cargo
- Node.js and npm
- Tauri v2 Linux system dependencies, including WebKitGTK 4.1
- Linux libarchive runtime with gzip, xz and bzip2 support (`libarchive.so.13`, supplied by packages such as `libarchive13` or `libarchive13t64` on Debian-based distributions)
- A `C.UTF-8` locale for archive filenames
- FFmpeg 6.1 or later for Linux video previews. The Debian package recommends it.

Create ZIP, tar.gz and tar.xz archives. Extract ZIP, TAR, tar.gz, tgz, tar.xz,
tar.bz2 and 7z to folders. Extract standalone gzip, xz and bzip2 streams to
files. If the output already exists, choose Keep or Overwrite. Each job
allows up to 100,000 entries and 16 GiB of uncompressed data.

From this directory, run `npm install` once and then `npm run dev`.
`npm run tauri -- dev` starts the same app. Both commands use X11 on Linux.
The first Linux dev launch registers a hidden desktop entry under
`${XDG_DATA_HOME:-~/.local/share}/applications` so GNOME can match the window to
its icon without installing the Debian package.
If the Tauri file watcher fails to start, use `npm run dev -- --no-watch`.
On X11, WebKitGTK versions before 2.54 use the fallback renderer to avoid
titlebar clipping during live resize. An explicit
`WEBKIT_DISABLE_DMABUF_RENDERER` value takes precedence.
Tauri builds the bridge before development and packaging. For direct Cargo
launches or builds, run `npm run build:bridge` first.
For a standalone debug binary that loads bundled assets without a development
server, use `cargo build --manifest-path src-tauri/Cargo.toml --features tauri/custom-protocol`.

On Linux, `npm run build:deb` builds the Debian package under
`src-tauri/target/release/bundle/deb/`. The installed application-menu launcher
sets `GDK_BACKEND=x11` for GTK and WebKitGTK. On a Wayland desktop this uses
XWayland. A direct `sfm` launch also uses X11 when `DISPLAY` is
available, unless `GDK_BACKEND` is set explicitly. Window position
restores on X11. Native Wayland lets the compositor place the window.

On Windows, run `npm ci` and then `npm run build:windows` from a machine
configured with the [Tauri Windows prerequisites](https://v2.tauri.app/start/prerequisites/#windows).
The MSI is written under `src-tauri/target/release/bundle/msi/` and the
NSIS setup EXE under `src-tauri/target/release/bundle/nsis/`. These are
conversion test builds. See the plan for Windows features and acceptance still open.

### Windows smoke test

Run from the repository root in PowerShell with a desktop session and WebView2.
The smoke build uses a separate Tauri application identifier. The runner starts
the real app with a temporary Home and WebView2 profile. It checks directory
listing and external rename tracking, folder creation and rename, template
collisions, folder copy, overwrite backup retention, recursive Delete and junction
protection, ZIP and TAR.XZ round-trips, file access in Properties, and tab and
Back history restore and list column order after a native restart. It also checks that a second window
restores its own tabs on reload and keeps watching its folder after the first
window closes.

```powershell
npm.cmd run build:bridge
$env:TAURI_CONFIG = '{"identifier":"com.stringboard.sfm.windows-smoke"}'
try {
    cargo build --locked --manifest-path src-tauri/Cargo.toml --features tauri/custom-protocol
    if ($LASTEXITCODE -ne 0) { throw 'Windows smoke build failed' }
} finally {
    Remove-Item Env:TAURI_CONFIG
}
npm.cmd run test:windows:smoke -- .\src-tauri\target\debug\sfm.exe
```

To test cross-volume moves, set `SFM_TEST_SECOND_VOLUME` to a writable directory
on a separate local Windows volume from `TEMP`. The test creates and removes its
own temporary directories on both volumes.

```powershell
$env:SFM_TEST_SECOND_VOLUME = 'D:\'
cargo test --manifest-path src-tauri/Cargo.toml cross_volume_move_preserves_sources -- --ignored
```

Append `--open-file` to have Windows open the fixture text file in its associated app.
Set `SFM_SMOKE_SMB_ROOT` to an already authenticated, writable share used for
testing to repeat listing, copy, overwrite, archive round-trips, recursive Delete,
and a move from the local fixture to that share. Run once with its UNC path and
once with its mapped drive. The runner creates and cleans up a uniquely named
test directory under the supplied path.

Local filesystem commands require absolute paths. The location editor also accepts
local `file://` URLs and completes directory names. On Linux, supported network
URLs open shares already exposed as filesystem paths by GVFS. Entries whose paths
cannot be represented without loss cannot be opened
or renamed. Rename fails rather than overwriting when the destination exists or the
filesystem cannot perform a no-replace rename. Dismissing an in-progress rename
dialog does not cancel a filesystem operation already submitted.

To keep Playwright's browser inside this directory, install it with
`PLAYWRIGHT_BROWSERS_PATH="$PWD/.cache/ms-playwright" npx playwright install chromium`,
then run `PLAYWRIGHT_BROWSERS_PATH="$PWD/.cache/ms-playwright" npm run test:renderer`.
These browser tests mock Tauri commands and do not verify the native webview or
real filesystem integration. Rust unit tests run with `cargo test --manifest-path src-tauri/Cargo.toml`.
Delete is permanent, not Trash. Cancellation stops future removals and does not
restore entries already removed. The worker avoids following selected symlinks
and checks entry, ancestor and containing-folder identities before removals, but
identity checks and unlink are separate system calls: concurrent external changes
can still race them. Closing the window during Delete requests cancellation and waits for the worker
before closing; a blocked filesystem call can delay this. Linux X11 debug-app checks cover confirmation, completion,
permission failures, cancellation and titlebar close using disposable fixtures.
Windows, Wayland, broader packaged file-operation checks, hostile race testing and
mount-boundary fixtures remain outstanding; see the tracker for acceptance limits.


Clipboard intent and listing/status UI now have complete renderer workflows with
browser and native Linux acceptance evidence: Copy clears Cut intent and markers,
successful completion messages return to item counts after four seconds, and late
operations cannot overwrite a newer view's status. The feature tracker distinguishes
this UI completion from outstanding Windows, provider and packaged acceptance.


The main window now restores its local tabs, active location, independent histories,
filters and scroll from `sfm.session.v1`. Listings are reread on startup. Missing or
unavailable saved folders fall back individually to Home with an explanation; failed
navigation retains the last successful saved location. Linux native restart checks
passed. Snapshots support up to 100 tabs, 200 history entries per tab and 1 MiB of
JSON. Session storage is local to the webview; Electron settings migration, separate
native multi-window sessions and Windows native acceptance remain outstanding.


View Preferences (the gear or File → Settings) provides System/Light/Dark/Modern
Light/Modern Dark themes, separate grid/list icon sizes and visible fields. Name
always remains visible. Preferences survive restart and update other open pages.
Grid/list/grouped behavior has browser and native Linux acceptance evidence.
Unavailable metadata stays blank in grid details or uses a placeholder in list
cells; Items does not trigger folder-count probes. Virtual views, provider metadata,
column resizing/reordering and Windows native acceptance remain outstanding.
