# Tauri Conversion Progress

## Scope And Rules

- Target Linux and Windows first. macOS implementation and acceptance follow those platforms.
- Preserve every feature listed below. The Electron app and all files outside `tauri-conversion/` are read-only references and must remain unchanged.
- Keep the existing visual language. This is a behavior-preserving port, not a redesign.
- Do not mark a feature complete because a control renders or a command is wired. Record implementation, automated evidence, manual evidence, and remaining gaps separately.
- The user authorized unit and Playwright test execution for the conversion on 2026-11-10. Keep test profiles and filesystem fixtures isolated; the Electron project remains read-only.

## Phases

| Phase | Status | Exit gate |
| --- | --- | --- |
| 1. Baseline and tracker | [x] Complete | Feature inventory and evidence fields maintained here; Electron remains unchanged. |
| 2. Contracts and local filesystem | [~] In progress | Typed path/URI, entry, error, filesystem-capability, command/event contracts; local metadata parity and GIO, Windows, credentials, blocking I/O, and UI test-driver spikes recorded. |
| 3. Tauri foundation and security | [~] In progress | Modular Rust services; scoped Tauri capabilities, restrictive CSP, validated commands, safe navigation and credential storage. |
| 4. Shell and read-only views | [~] In progress | Navigation, tabs, view models, listing metadata, settings, and dialogs preserve the Electron workflows. |
| 5. Filesystem and platform services | [ ] Not started | Local, Linux GIO/GVFS, and Windows modules cover their supported operations and identities. |
| 6. Safe operations | [~] In progress | Mutations preserve staging, verification, recovery, cancellation, ownership, and fail-closed semantics. |
| 7. Remaining workflows | [ ] Not started | Search, archives, properties, Recent, Dashboard, Workspace, media/icons, settings, and security are migrated. |
| 8. Packaging and acceptance | [ ] Not started | Linux and Windows packaged builds and feature-specific acceptance evidence recorded. |

## Feature Matrix

Status: **Complete (UI)** means the named renderer behavior has implementation, automated coverage and native Linux acceptance evidence. Windows native and packaged-build acceptance remain explicit under PLATFORM-01; UI completion does not establish filesystem/provider acceptance. **Partial** means feature-specific implementation or acceptance gaps remain; **Not started** means no Tauri parity workflow is present. Evidence and limits are recorded below.

| ID | Behavior to preserve | Tauri status | Next parity gate |
| --- | --- | --- | --- |
| NAV-01 | Browse folders; navigate by cards/location, up, back, forward. | Partial: local paths and file URLs, editable breadcrumbs and folder completion, plus Linux network URLs with an existing GVFS filesystem path. Native Linux acceptance covers mounted WebDAV navigation and unmount recovery. | Other network protocols, provider-native breadcrumbs and listings for URLs without a filesystem path, and Windows native acceptance. |
| NAV-02 | Reopen last active directory after restart. | Complete (UI): restores the saved active local tab/location; an unavailable saved folder falls back to Home with an explanation and a repaired saved session. Native Linux restart checks pass. | Windows native/packaged acceptance remains PLATFORM-01; provider URIs remain NAV-01. |
| NAV-03 | Tabs retain directory, content, history, and active tab. | Complete (UI, single main window): saved tab order/active tab, independent histories, filters and scroll; listings reread on restore; closed/stale tab replies stay owned. Browser and native Linux restart evidence recorded. | Separate native multi-window sessions need distinct storage identities; Windows native/packaged acceptance remains PLATFORM-01. |
| VIEW-01 | Grid/list views, columns, and file actions. | Partial: separate visible-column preferences, sortable list headers, fixed metadata widths and a file-card context menu. | Remaining file actions, column resizing and ordering, provider metadata and native acceptance. |
| VIEW-02 | Sorting/grouping preserve structure and order. | Partial: None/Type/Date Modified/Size grouping and Name/Size/Modified/Changed/Accessed sorting in grid/list views, with filtered empty groups removed. Large grouped views virtualize. | Native/platform acceptance; webview preference persistence is implemented, Electron settings migration remains SETTINGS-01. |
| VIEW-03 | Virtual scrolling preserves selection and previews. | Partial: grouped and ungrouped grid/list views with at least 1,000 visible entries mount viewport rows and overscan, preserving tab scroll and model-based selection. | Native webview acceptance and large-directory benchmarks. |
| VIEW-04 | Hidden files, filtering, theme, icon sizes, columns. | Complete (UI, current views): hidden/filter controls plus five themes, independent grid/list icon sizes and visible columns, with persistence and cross-page updates. Grouped/list/grid regression and native Linux restart evidence recorded. | Virtual-view integration follows VIEW-03; missing provider metadata remains a placeholder. Windows native/packaged acceptance remains PLATFORM-01. |
| STATUS-01 | Loading, empty, filtered, hidden-only and completion states. | Complete (UI): live status/state announcements, busy/progress semantics, persistent errors, four-second successful completion messages and request-owned updates. Automated and native Linux evidence recorded. | Windows native/packaged acceptance remains under PLATFORM-01; manual screen-reader testing is not recorded. |
| HELP-01 | About and accessible keyboard shortcut reference. | Partial: Tauri About/package details and keyboard reference are wired; native HTML modals support keyboard opening, focus wrapping/restoration and shortcut isolation. | Native Linux/Windows acceptance and screen-reader verification; Project Homepage opens in the system browser through a fixed native command. |
| FILE-01 | Selection and keyboard actions operate on visible files. | Partial: grouped and ungrouped grid/list views derive range selection and Select All from the tab's sorted, filtered file order. Each listing has one file Tab stop that follows focus. Drag selection supports additive selection and edge autoscroll in regular and virtualized listings. | Provider behavior and native acceptance for keyboard focus and drag selection. |
| FILE-02 | Copy/paste preserves sources, bytes, and destination cards. | Partial: Linux local copy/paste stages and verifies entries, supports conflict choices and cancellation, refreshes the owned destination tab and retains sources. Native basic/cancel/close checks passed. | Byte progress, provider/Windows support, metadata parity and hostile-race hardening. |
| FILE-03 | Cut/paste moves safely and retains destination entries. | Partial: Linux local Cut/Paste uses verified staged copy and guarded source cleanup, with conflict choices, cancellation and retained overwrite backups. | Hostile races, crash injection, Windows/providers and metadata parity; Linux X11 native and ext4-to-tmpfs checks passed. |
| FILE-04 | Copy after Cut replaces cut intent. | Complete (UI): Copy clears move intent and visual/accessibility Cut markers; replacement Cut selections and clipboard outcomes are covered. Real Linux Copy-after-Cut preserves source bytes. | Windows transfer support remains FILE-02/FILE-03 and native platform acceptance remains PLATFORM-01. |
| FILE-05 | Overwrite/keep/skip conflicts preserve originals. | Partial: per-item Keep/Overwrite, Skip All/Overwrite All, destination-version checks and journaled replacements with retained originals. Recovery runs before the next copy into the directory. | Power-loss/native-app kill acceptance, hostile races, Windows and provider parity; worker SIGKILL regressions pass. |
| FILE-06 | Create, rename, delete with confirmation and correct view state. | Partial: New Folder inserts its card and offers inline Rename. Local Rename uses no-replace. Linux permanent Delete supports confirmation, progress, and cooperative cancellation. | Concurrent-race hardening, broader view/focus verification, remote and Windows checks; Linux native Delete acceptance is recorded. |
| FILE-07 | Internal and external drag/drop. | Partial: internal pointer drags and incoming native file drops reuse the safe transfer pipeline. Real GTK file drops into an empty Tauri folder passed at 1× and 2× on Linux X11. | Native drag-out, Workspace drops, Wayland, and broader native target acceptance. |
| FILE-08 | External changes update the right view without duplicates. | Partial: Linux GIO watches open local folders, batches events, and shares one directory read across tabs for the same path. Entry changes are applied in place, with selection and focus following reported renames. Real external create, rename, and delete passed in Linux X11. | Windows and remote provider watches, broader native testing, and multi-window routing. |
| FILE-09 | Compression/extraction preserve safety, progress and cancellation. | Partial: Linux reaches Electron archive format parity using native libarchive. The application has no Python runtime dependency. Jobs support staged output, overwrite confirmation, per-job progress, cancellation and in-place updates. | Implement Windows and macOS archive support with the same formats and job behavior. Bundle or declare native archive dependencies for each platform and verify packaged builds work without Python. |
| FILE-10 | Properties, folder size, permissions, open-with. | Partial: read-only Properties for the current folder or selected entries, with Unix mode and automatic local folder size. Linux Open With lists GIO associations for files and folders. Open With Other opens the GTK system application chooser and preserves the default association. | Folder-size cancellation, permission editing and Windows ACLs, Open With and system application pickers on Windows and macOS. |
| MEDIA-01 | Cached previews with decoding outside UI thread. | Partial: Linux raster thumbnails decode in bounded blocking workers; SVG uses isolated image rendering; renderer thumbnail LRU is bounded by count and bytes and refreshed on new listings. | Windows raster decoder, persistent cache and broader format/resource acceptance. |
| MEDIA-02 | Preview work stays bounded and does not block navigation. | Partial: viewport observation, four active requests, a 128-request queue, detached-queue skipping and stale-target guards; browser navigation regression passes. | Active filesystem/decoder cancellation, blocked-I/O timeouts, virtual-view integration and stress acceptance. |
| MEDIA-03 | Corrupt/unsupported images keep a usable fallback. | Partial: failed/oversized/unsupported previews preserve the image icon and emblems; isolated browser/native Linux checks cover broken PNG/SVG and common raster formats. | Broader corrupt/hostile formats, Windows raster support and resource-limit acceptance. |
| MEDIA-04 | File/folder icons and symlink/readonly emblems. | Partial: bundled navigation artwork, type-specific fallback icons, symlink/readonly emblems and bounded Linux native icon loading are implemented; browser regressions pass and Linux native folder icons render. | Windows native icon provider, broader native file-type/emblem acceptance and cache lifecycle parity. |
| MEDIA-05 | SVG previews work in grid/list/virtual views. | Partial: SVG data renders only through image elements in grid/list/grouped views; browser script/external-reference isolation and native Linux rendering checked. | Virtual-view integration, Windows native acceptance and hostile/complex SVG resource tests. |
| MEDIA-06 | Video previews retain supported behavior. | Not started. | Supported codecs, metadata and platform checks. |
| DEV-01 | Bounded discovery, inaccessible mounts, capacity, unmounted drives. | Partial: Devices lists GIO mounts and mountable volumes on Linux and assigned drive letters on Windows. Mounted filesystem paths open in the active tab. | Native Windows acceptance, accessibility/capacity probes, live hotplug and mount actions. |
| DEV-02 | Hotplug, mount/unmount, network connections and reconnect. | Partial: Linux drive, volume and mount signals refresh Devices with debouncing. Verified mount and unmount updates without refocusing the app. Network lists connected shares and supports manual Linux SMB/SFTP connections and disconnects. | Physical device matrix, Windows live discovery, local mount/eject actions, saved connections and opt-in reconnect. |
| DEV-03 | Disk-space probes time out, coalesce and recover. | Partial: the sidebar shows available and total space for mounted devices. Probes share pending requests across refreshes, time out after three seconds, and retry on refresh after a 30-second cooldown. Linux requests GIO cancellation on timeout. | Native Windows, remote mounts, and stuck-provider acceptance. |
| DEV-04 | Unmounted MTP phones remain mountable and refresh on hotplug. | Partial: GIO enumerates phones and mounts them by identity. Empty mounted Android roots retry while storage becomes available. | Physical first-plug and mount acceptance. |
| FIND-01 | Bounded acknowledged search, filters, virtual results and cancellation. | Partial: recursive local filename search pulls bounded result batches, uses the existing virtual listing, and shows a tab-local Find panel with Electron’s size, modified-date, and depth options. Search supports per-tab cancellation. | Provider-native search and Windows/macOS native acceptance. |
| SPECIAL-01 | Recent, Dashboard, Workspace shortcuts and context actions. | Partial: Linux Recent reads desktop XBEL history, appends results from network mounts in place after local results, and shares the folder view’s grid/list layout, sort, group and filter controls. Dashboard combines Recent and Workspace entries in the same standard listing and includes Workspace shortcuts rendered in the standard grid or list layout and disk usage charts for Home, File System, and mounted devices. Dashboard Workspace cards share Rename, Remove From Workspace, and Open Location with the sidebar shortcuts. Selected Recent and Dashboard entries support Rename, Cut, and Delete Permanently using their real paths. Extract creates a separate folder beside each archive, including single compressed streams. Compress creates output beside same-folder selections and asks for a destination for mixed-folder selections. Workspace is complete under WORKSPACE-01. | Windows/macOS Recent providers. |
| WORKSPACE-01 | Workspace placement, drag-add, navigation and reorder. | Complete: collapsible sidebar shortcuts, Add to Workspace, source-preserving drag-add, persistent order, file launch and folder navigation. Native Linux X11 pointer drops preserved both file and folder sources, and native reorder saved the updated order. | Native coverage on other desktop stacks and Electron workspace data migration. |
| SETTINGS-01 | Persist view, theme, columns, location, shortcuts, geometry. | Partial: native Tauri stores view preferences, tabs and Workspace in app config `settings.json` and migrates existing localStorage values when the file is first created. Linux restart verified with legacy storage cleared. File → Settings opens a single reusable tab with default view, icon, column, toolbar, remote folder size and Ctrl+Wheel preferences. Window size uses `window-size.json`. | Electron JSON import is tracked separately under SETTINGS-02. Configurable shortcuts, window position and separate native multi-window persistence remain open. |
| SETTINGS-02 | Detect and offer to import existing Electron File Manager configuration. | Not started. | On startup, check the platform’s Electron File Manager config directory for existing JSON files. Offer to import when supported data is found and require confirmation before changing Tauri settings. Use the shared config validation and writer to import supported preferences, Workspace shortcuts and window geometry. Verify that declining preserves current settings and accepted imports survive restart. |
| PLATFORM-01 | Development and packaged Linux/Windows essential file flows. | Partial: Linux Tauri debug binary compiled; packaging disabled. | Linux and Windows artifact builds, launch and isolated essential flows. |
| SEC-01 | Untrusted names/status render literally. | Not started. | Text-safe rendering across listings, errors, dialogs and progress. |
| SEC-02 | Process paths and identifiers are literal arguments. | Not started. | Fixed-argv process APIs, validated identifiers, no shell interpolation. |
| SEC-03 | Sandboxed UI, narrow bridge, strict navigation/permission policy. | Partial: scoped main-window app commands, allowlisted frontend bridge, Tauri CSP, main-page navigation and popup restrictions, local path/name validation. | Native hostile-frame/permission-policy verification, external-link handling, Windows/packaged checks and credential storage. |

## Partial Feature Review — 2026-11-13

The first pass reviewed all 16 partial rows and completed FILE-04/STATUS-01. The session pass completed NAV-03 and the previously unstarted NAV-02. The view-preference pass completed VIEW-04 for the supported grid/list/grouped UI. The 12 remaining partial rows have these concrete blockers; the completion queue covers UI workflows as well as filesystem hardening.

| Priority | Rows | Work required to close the remaining feature gaps |
| --- | --- | --- |
| Remaining view actions | VIEW-01 | File actions, column resizing and ordering, and native acceptance. Visible columns, theme and icon sizing are implemented. |
| Sorting and selection | VIEW-02, FILE-01 | Native focus and sort acceptance and broader virtual file-action coverage. Grouped views share the sorted, filtered order with selection. |
| Platform icons | MEDIA-04 | Windows native icon backend and native representative-type/emblem checks. Linux native icons and renderer emblems already exist. |
| Mutations/transfers | FILE-02, FILE-03, FILE-05, FILE-06 | Parent/workspace race protection, metadata/provider/Windows parity, inline rename/view preservation and remaining failure/acceptance cases. Existing native Delete, Copy and Move evidence remains valid. |
| Provider navigation | NAV-01 | Typed URI/provider handling, persistence dependencies and native provider navigation/error acceptance. |
| Settings migration | SETTINGS-01 | Electron migration, shortcuts/geometry, Windows native and separate native multi-window checks. Local view preferences and session restart evidence are recorded. |
| Release/security acceptance | PLATFORM-01, SEC-03 | Linux/Windows packaged artifacts and essential flows; native navigation/permissions, external links and credential storage. |

FILE-04 covers clipboard intent; STATUS-01 covers renderer listing/status; NAV-02/NAV-03 cover local sessions in the supported single main window. VIEW-04 covers preferences in the current grid/list/grouped views. These UI completions leave transfer, provider, virtual-view and platform implementation/acceptance open.

## Current Implementation Log

### Open views on removed devices

- When discovery confirms a mount disappeared, any tab on that mount or its descendants discards cached cards, selection and pending listing replies. The affected tab shows Device unavailable and offers Retry when the device returns.
- All 79 renderer tests passed. An isolated native Linux X11 run verified that unmounting the loopback GVFS share immediately replaced its open subfolder view and allowed navigation back to local files. Physical USB unplug remains unverified.

### Local device mounting

- On Linux, click an unmounted Android or local block volume in Devices to mount it through GIO. Tauri resolves its current OS identity, waits for the mounted filesystem path, and opens it only if the originating location still owns the request. Failed mounts return the row to a retryable state. Eject and network protocol changes remain deferred.
- All 78 renderer tests and 56 Rust tests passed. The new mount regression uses mocked IPC to verify success, failure, retry and navigation ownership. Physical mounting remains unverified.

### Folder background and sidebar context menus

- Right-clicking empty folder space exposes New Folder, New Tab, Sort, Group By, View, Paste and Select All. Sidebar locations expose Open and Open in New Tab. Both share the file menu's keyboard navigation and disabled-action handling.
- All 77 Playwright renderer tests passed, including the new folder-background and sidebar regression. Native menu interaction remains unverified.

### File-card context menu

- Mouse and keyboard activation preserve a selection when opened from one of its members. The menu uses existing Open, Open in New Tab, Sort, Cut, Copy, Rename, Delete and Properties actions. Unported actions are visible and disabled. Escape returns focus to the file card.
- All 76 Playwright renderer tests passed, including right-click selection and keyboard menu routing. Native webview menu interaction remains unverified.

### Android mount-root readiness

- Opens the MTP device root and retries an initially empty root for up to five delayed attempts. The app shows a waiting state, followed by an unlock/File transfer hint and Retry if storage is still unavailable. Retries stop when the tab closes or navigates away; empty folders inside an exposed storage volume use ordinary empty-folder behavior.
- The connected Samsung's current root listed one storage directory through both GIO and its GVFS path. First-plug timing was reproduced with mocked IPC. All 74 renderer tests passed. One parallel Rust overwrite test failed; all 56 Rust tests passed serially.

### Live Linux device updates

- The main window listens for GIO drive, mount and volume changes. Burst notifications are debounced, and changes arriving during discovery schedule a follow-up. Startup and window-focus discovery remain available.
- Verified that the private WebDAV row appears and disappears on Linux X11 while the app stays open, with no focus switch needed. All 73 Playwright renderer tests passed, including event batching and the sort reload check on a stable local test origin.

### Devices sidebar population

- Devices loads at startup and refreshes when the window regains focus. Linux uses the GIO volume monitor, Windows uses the logical-drive mask. The sidebar retains distinct devices with the same name, skips duplicate paths, and shows unmounted volumes as disabled rows. No mount operations or protocols were added.
- Native Linux X11 acceptance used the private read-only WebDAV fixture. The mounted share appeared in Devices, and clicking its row opened the real root listing. Physical removable drives, live hotplug, capacity and Windows interaction remain unverified.

### Breadcrumb and location navigation

- **Native Linux WebDAV acceptance (2026-11-22):** the bundled X11 app opened a real read-only loopback share mounted through GIO in an isolated D-Bus session. Verified the root and nested listings, Back, Forward and Up, the scoped navigation error after unmounting, retention of the prior listing, and recovery to a local folder. The private mount and fixture server were stopped. Authentication, other protocols, automatic mounting, Wayland and Windows remain unverified.
- The breadcrumb bar and address field share one slot. Clicking its empty area or pressing Ctrl+L opens the address editor. Breadcrumbs route to literal local paths, and Ctrl-click opens a crumb in a new tab. The editor supports local file URLs, the settings shortcut and bounded folder suggestions with arrow, Tab, Enter and Escape handling.
- Failed navigation restores the previous listing, filter, history and selection. Initial load failures still show Retry. Linux network URLs resolve through GIO for already-mounted shares with a filesystem path. The path becomes the tab location, and stale replies are ignored. Native share testing and provider-native location handling remain pending.
- All 72 Playwright renderer tests and 56 Rust tests passed outside the workspace sandbox. Mounted-share routing is covered with mocked IPC.

### Toolbar navigation controls

- Added Up beside Back and Forward. The controls reflect the active tab's history and disable Up when the location is a filesystem root. The toolbar and Alt+Up share the same parent lookup and stale-request guard.

### Main window size and parent navigation

- Saves the main window's normal logical size on clean close. Startup applies the saved size within the configured minimum and the primary display's available area. Linux tracks normal geometry through GTK to avoid stale Tauri resize measurements. Isolated Linux X11 verification covered first launch, a height-only resize, maximized close, exact normal-size restoration and invalid-data fallback.
- **Open, deferred:** The GNOME Wayland titlebar still shows a thin line around the rounded top corner. The user confirmed it persists after the GTK resize-handle change. A nested Wayland test verified bottom-edge drag and saved height, and still showed a faint line above the titlebar. Revisit on GNOME Wayland and verify the corners at rest and during a bottom-edge drag.
- **Open in Terminal:** Linux File and context menus open the referenced local folder in the desktop terminal. The launcher uses a fixed executable and literal working directory. Windows and macOS terminal launching remain open.
- **Disk Usage Analyzer:** Linux folder, background and sidebar context menus open the referenced folder in Baobab. Other platforms remain open.
- **New Document:** Linux folder-background menus list regular files in Home → Templates. Selecting a template creates a collision-safe copy and adds the document in place with inline rename, matching the Electron workflow. Windows and macOS creation remain open.
- **Toggle Full Screen:** View uses the native window’s fullscreen toggle, following the Electron menu action.
- Alt+Up uses the existing parent-folder action and its stale-request guard. The shortcut appears in the Go menu and keyboard reference.

### Fixed list widths and sidebar drag refinement

- Restored the original list tracks with a flexible Name column and fixed metadata widths. Previously saved width overrides stay dormant while column resizing is deferred.
- Restored the original 2px sidebar divider. Like Electron, resizing prevents text selection from the start of the drag. Tauri releases the temporary selection restriction on pointer-up or capture loss.
- All 71 Playwright renderer tests passed. The updated checks cover dormant width overrides and selection suppression during the sidebar drag. Native webview interaction remains unverified.

### Sidebar resizing and resize-handle feedback

- The sidebar divider supports pointer and keyboard resizing and saves the width across reloads. Narrow windows temporarily clamp the sidebar to preserve space for the file pane. List column dividers show a blue handle on hover, keyboard focus and during dragging.
- All 71 Playwright renderer tests passed, including the sidebar drag, reload and narrow-window checks and the column hover assertion. Native webview interaction remains unverified.

### List column resizing

- Column growth uses free space and then shrinks columns to the right down to their minimum width. Drag, keyboard and reset stay within the current list width.
- List header dividers resize the corresponding column across normal, grouped and virtual rows. Left and Right adjust the focused divider, Home and End set its limits, and double-click resets that column. Widths persist separately from visibility. Resizing a data column preserves the current width of the flexible Name column so the divider follows the pointer.
- The new regression covers pointer and keyboard resizing, persisted widths, grouping, filtering and reset. All 70 Playwright renderer tests passed outside the workspace sandbox. Native webview resizing remains unverified.

### Virtual scrolling for grouped views

- Large grouped grid and list views keep group headings and mount only nearby cards. Each group starts a new row. Arrow and Page navigation cross groups, and range selection uses the same ordered file model across rendered and unrendered rows.
- Added mocked regressions covering grid and list group boundaries, bounded mounting, selection and filtering. All 69 Playwright renderer tests passed outside the workspace sandbox. Native webview behavior remains unverified.

### Virtual scrolling for large ungrouped grids

- The shared viewport renderer now mounts grid rows using the existing responsive column breakpoints. Column changes reposition mounted cards and keep the prior top row's first file near the viewport. Vertical and page keys move by grid row, and selection and previews continue to use the existing file model and observers.
- The mocked 1,001-entry grid regression passed with the full 67-test Playwright renderer suite on Nov 21, 2026. All 55 Rust tests passed. Both suites ran outside the workspace sandbox after Chromium startup and decoder D-Bus restrictions blocked the initial attempts. Two older renderer assertions were updated to check filenames independently of folder sizes. Native grid layout remains unverified.

### Keyboard tab switching and closing

- Ctrl+Tab and Ctrl+Shift+Tab cycle through open tabs. The focused tab also supports Left, Right, Home and End. Activation reuses the retained view and brings the selected tab into view.
- Ctrl+W and File → Close Tab share the existing close action. Closing the final tab resets it to a fresh Home view. Added a mocked renderer regression for wraparound, focus, reuse and closing. JavaScript syntax checked. Playwright and native keyboard interaction were left unrun.

### Refresh and Ctrl+wheel icon sizing

- F5, Ctrl+R and View → Refresh reread the current folder while retaining the filter, surviving selection, scroll and history. Keyboard refresh restores the focused file when it remains visible and focus stays in the file pane.
- Ctrl+wheel in the file pane steps through the existing icon sizes and persists separate grid and list values. Added mocked regressions for refresh and sizing. JavaScript syntax checked. Playwright and native interaction were left unrun.

### Properties for multiple selections and Open in New Tab

- Properties pages through selected entries in visible order and renders one item at a time. File → Open in New Tab opens a selected folder. Ctrl+Enter opens the focused folder in a new tab while retaining the source tab and its selection.
- Added mocked renderer coverage for both workflows. JavaScript syntax was checked. Playwright and native interaction were left unrun.

### Unix permissions in Properties

- Properties shows owner, group and other read/write/execute bits, numeric UID and GID, and the four-digit octal mode. Unix mode data comes from the same metadata used for file details. Windows continues to show basic access flags.
- Extended the metadata and mocked Properties regressions. Test execution and native UI verification remain outstanding.

### Automatic folder-size updates

- Visible folder cards calculate in the background when Size is enabled. Grid, list, grouped and virtual views use the same queue. Each result updates its own card without reordering the listing. Properties starts automatically and reuses the selected entry's result. Refresh rereads sizes.
- The queue runs one scan at a time, drops offscreen pending cards, and skips recognized remote paths and symlinks. Unix scans skip nested entries on other devices. In-flight scans finish after navigation, while stale replies stay scoped to their original entry. Added a mocked renderer regression for per-card updates and cached layout switching. The regression was left unrun.

### On-demand folder size in Properties

- Calculate reports logical bytes for regular files, including hidden files. The command runs off the UI thread, allows one active scan, skips symlinks and Windows reparse points encountered in the tree, and reports errors instead of partial totals. Limits are 100,000 entries and 128 directory levels. Closing the dialog discards its result while the worker finishes. Mounted-filesystem behavior and concurrent tree changes remain unverified.
- Added Rust and mocked renderer regressions for nested totals, link handling, command scope and loading state. Both regressions were left unrun.

### Local Properties

- Added Properties to the toolbar and File menu. Selected entries use the listing metadata. With no selection, a validated, read-only Tauri command obtains current-folder metadata off the UI thread. The dialog shows the path, type, file size, timestamps, basic access flags and symlink status.
- Added mocked coverage for menu and toolbar entry points, current-folder fallback, selection and focus restoration. Playwright and native interaction were left unrun.

### Changed and Accessed sorting

- Ported ascending and descending Changed and Accessed sorts to the toolbar and optional list headers. Numeric sorting places missing values last within each folder/hidden partition and retains zero and negative timestamps. Existing sort preference storage covers both fields.
- Expanded the mocked renderer regression for grid and grouped list sorting, missing timestamps, header direction and reload. JavaScript syntax checked. Playwright and native behavior were left unrun.

### Retained tab views

- Ready tabs retain their rendered listing and virtual row window when switched away. Reactivation restores the same elements, scroll and selection. Listing changes and view preferences invalidate the retained view when relevant. Closed tabs release their views.
- The large-list renderer regression now checks row identity and listing call count across activation. JavaScript syntax checked. The regression and native webview switching were left unrun.

### Titlebar, file opening and active tab

- Enabled Tauri's native drag and double-click maximize permissions for the main window. File icons and names open on an unmodified single click in grid and list views. Modifier selection, Enter and double-clicking the rest of the card remain available.
- Filenames underline on hover and fill the remaining width of the grid card or the Name column in list view. The pointer regression covers opening from the far end of the Name cell.
- Extended the active tab over the one-pixel divider by drawing the divider behind the tab strip. Updated mocked renderer coverage for pointer opening and selection. Native titlebar movement and the visual tab join remain unverified.

### Virtual scrolling for large ungrouped lists — 2026-11-20

- **Implemented:** ungrouped list views virtualize at 1,000 visible entries, with eight extra rows on either side and the actively focused row retained during scrolling. Arrow, Page Up/Down, Home, End and Shift ranges use the full file order. Newly mounted rows use existing thumbnail observers and derive selection and Cut markers from tab state. Completed deletions update the selection model and rebuild the virtual range.
- **Coverage:** added a mocked 1,001-entry renderer regression for bounded rendering, keyboard range selection, preview requests, independent tab scroll, filtering and Delete. JavaScript syntax checked. The regression, native rendering and transfer workflows were not verified in this pass.

### File selection and keyboard focus — 2026-11-20

- **Implemented:** range selection and Select All use the tab's ordered visible paths. Rendering uses the same grouped and sorted order. Tab enters the listing at the last focused visible file, or the first visible file when that file is gone. Moving to another directory resets file focus.
- **Coverage:** added a mocked renderer regression for grouped list focus, keyboard re-entry and filtered Select All. The regression and native webview behavior were not run or verified in this pass. Arrow geometry and scrolling still use rendered cards.

### View preferences completed for current renderer views — 2026-11-13

- **Implementation:** the existing settings gear and File → Settings open a native HTML View Preferences dialog using the existing visual language. Theme choices match Electron: System, Light, Dark, Modern Light and Modern Dark. System follows live color-scheme changes; explicit themes override it. Grid and list icon sizes are independent (16/24/32/48/64/96/128 px). Separate grid-detail/list-column preferences cover Name, Location, Size, Modified, Changed, Accessed, Type and Items; Name remains checked and mandatory. Columns and sizes apply to plain/grouped grid and list views while retaining selection/filter/tab state. Dynamic list headers align with rows and wide configurations scroll horizontally. The requested borderless tab toolbar remains borderless.
- **Persistence/accessibility:** values are validated against known choices, persisted under separate `sfm.view.*` keys and applied to other open pages through storage events. Invalid values use safe defaults; missing optional columns normalize to Name. Dialog focus begins at Theme, native modal behavior contains keyboard focus, Escape/Close returns focus to the gear, controls have labels and visible focus outlines, and file shortcuts defer to the modal. Preferences cannot open during an active mutation/conflict/loading state. View preference changes do not submit filesystem operations.
- **Metadata adaptations:** `ctime` is labeled Changed to match the current provider's change-time semantics rather than claiming a creation timestamp. Unavailable list-cell metadata displays a placeholder; unavailable grid details are omitted to preserve the established card appearance. The Items choice displays a supplied count when available and does not initiate a child-count probe; actual folder counts/probes remain part of filesystem metadata workflows. Only Name/Size/Modified headers sort today; additional sorting remains VIEW-02. Resizable/reordered columns and remaining file actions keep VIEW-01 partial. Virtual rendering remains VIEW-03 and is not claimed as implemented by this preference pass.
- **Automated evidence:** all 50 renderer Playwright scenarios passed. Added checks cover independent grid/list settings and widths, mandatory Name, selection preservation, grouped/list rendering, reload persistence, cross-page updates, all theme/system behavior, malformed values, dialog initial/return focus and Escape, minimum-size dialog/checkbox layout, horizontal list scrolling and the borderless toolbar. Existing checks retain hidden/filter/history/operation coverage. JavaScript syntax and the bundled-assets debug build passed. No Rust source changed; the prior 52-test result remains the latest Rust evidence.
- **Native evidence:** real Linux X11/WebKit app using isolated HOME/XDG profiles and XTest input, a fixed freshly built bundled-assets binary and disposable entries. The UI selected Light, 96 px grid icons, 32 px list icons, distinct grid/list columns and Type grouping. Screenshots show large grid icons, aligned grouped list columns and readable controls. After a clean titlebar-close restart, the selected theme, sizes, columns, layout and grouping were retained; SQLite assertions inspected only the test profile's persisted keys and screenshots were visually inspected.
- **Evidence/limits:** scripts, screenshots, saved preferences, JSON results, build hash and application logs are retained locally in `.cache/native-view-preferences-2026-11-13/`. Native QA exposed and fixed the inherited `input { width: 100% }` checkbox overflow; keyboard/coordinate harness probes before the final successful run are not acceptance evidence. WebKit sandboxing was disabled for isolated Xvfb and EGL/portal/GVFS warnings occurred. Windows native, Wayland, packaged builds, manual screen-reader testing, native system-theme hot changes and full provider metadata remain unverified. VIEW-04 is **Complete (UI, current views)**; broader platform/provider/virtual acceptance stays explicit.

### Local tab/session restoration completed — 2026-11-13

- **Implementation:** a versioned `sfm.session.v1` webview-local snapshot saves tab order, active tab, each successful location, independent back/forward history and position, filter and scroll. Folder contents are reread after reload/restart. Failed or unfinished navigation does not replace a last-successful saved location. Closing a tab persists its removal; closing the final tab resets it to Home. Tab switching and closing retain usable focus, and location Enter/Escape returns focus from the hidden location field to the file region so history shortcuts work.
- **Fallback/ownership:** each unavailable saved folder falls back independently to Home, clears its unusable current history/filter, displays the saved path in a literal status explanation and persists the repaired tab. A failing Home listing remains a retryable error rather than causing recursive fallback. Restoration prioritizes the active tab and loads at most four folders concurrently. Queued tabs that have closed or received newer navigation are skipped; stale successes/failures cannot change the active tab or start an obsolete fallback. Storage events do not overwrite another page's live navigation model.
- **Validation/limits:** malformed JSON, unknown version, invalid tab/index/history invariants and non-absolute/NUL paths reject the saved session and start at Home. Optional filters/scroll are type/bounds checked. The snapshot is capped at 1 MiB UTF-8, 100 open tabs and 200 history entries per tab; old history is trimmed when adding newer entries. Session-storage errors report a warning while browsing remains usable. Selection, clipboard intent, directory-entry caches and operations are not replayed after restart. The supported native app has one main window; simultaneous pages share a last-writer snapshot, and future separate native windows require distinct session identities. Electron settings migration remains SETTINGS-01.
- **Automated evidence:** all 47 Playwright renderer scenarios passed. Session checks cover tab order/active tab, fresh listings, independent back/forward histories, filters, tab-owned scroll across switching/reload, closed/final tabs, failed-navigation persistence, unavailable-folder fallback and saved repair, malformed snapshots, four-request restore bounds, stale failures and closed queued tabs, storage denial, live page isolation and mocked Windows drive/UNC paths. The completion timer test now freezes its clock before checking exact four-second expiry. JavaScript syntax and the bundled-assets debug build passed; no Rust source changed, so the previous 52-test Rust result remains the latest evidence.
- **Native evidence:** real bundled-assets Linux debug app, isolated Xvfb/X11 and HOME/XDG profile, real IPC and XTest input. Four clean titlebar-close/process launches verified saved tab order and active tab, forward history after restart, switching to the other restored tab, a new file added while closed appearing in the refreshed listing, deletion of the active saved directory falling back only that tab to Home, and the repaired Home session surviving another restart. SQLite assertions inspected only the harness profile's actual persisted session after each clean exit; screenshots were visually inspected alongside those assertions.
- **Evidence/limits:** native script, screenshots, four app logs, persisted-session snapshots, JSON results and a fixed acceptance binary are retained locally in `.cache/native-session-2026-11-13/`. An initial harness tab-coordinate error and a later development-binary/loopback-server probe were excluded from acceptance. The final run used a fixed copy of the freshly built `tauri/custom-protocol` binary. Isolated execution disabled WebKit sandboxing and emitted EGL/portal/GVFS warnings. Windows native, Wayland, packaged builds, manual screen-reader acceptance, forced-kill storage durability and separate native multi-window persistence remain unverified. NAV-02/NAV-03 are **Complete (UI)** within the scope in the matrix.

### Completed clipboard-intent and status UI workflows — 2026-11-13

- **FILE-04 implementation:** Cut entries have a dimmed icon and an accessible `Cut for move` description. A new Cut replaces previous markers; markers survive grid/list, grouping and tab rendering. Copy clears all Cut intent and markers. Completed/partially-cleaned move roots clear their markers consistently with clipboard consumption; untouched failed/cancelled roots retain intent. This completes the narrow renderer behavior; Windows Move/Copy availability remains tracked separately.
- **STATUS-01 implementation:** status text and state panels have polite, atomic live semantics; the content region exposes loading busy state, and progress has an accessible label, description and operation destination/source group. Successful clipboard/transfer/delete/create/rename messages are transient where no review is needed, returning to the current item count after four seconds. Errors, partial results, cancellation and recovery/review guidance remain persistent. Pending timers cannot replace a newer navigation status. Copy/Delete completion or failure from another request, inactive tab or closed tab cannot replace the active view's status; a failed post-copy listing keeps its listing error.
- **Automated evidence:** all 39 renderer Playwright scenarios passed. Added checks cover replacement Cut selections, visual/accessibility marker removal, grouped/list markers, four-second timing with a controlled clock, timer ownership, loading busy/live semantics, literal unreadable-path feedback, late Copy/Delete completion after navigation, and failed transfers after tab switching/closure. Existing scenarios cover empty/hidden/filter/partial/listing retry, source clipboard outcomes and mutation UI. JavaScript syntax and the bundled-assets debug build passed. Rust code was unchanged in this pass; the previous 52-test result remains the latest Rust evidence.
- **Native evidence:** real Linux X11 bundled-assets debug app, isolated HOME/XDG profile and disposable fixtures, real IPC and XTest input. Ctrl+X dimmed the selected folder and displayed Cut status; Ctrl+C restored its icon and changed status to Copy. Paste into another directory retained source bytes and verified destination bytes. Screenshots show completion immediately and item count after 4.2 seconds, an error still visible after 4.2 seconds, and empty, hidden-only and filtered-empty states. Screenshots were visually inspected with filesystem assertions. Screenshot OCR did not reliably extract text, so failed OCR probes are not acceptance evidence.
- **Evidence/limits:** scripts, screenshots, expected-text notes, filesystem results and logs are retained locally at `.cache/native-feature-completion-2026-11-13/`. Native execution required permission outside the process sandbox and disabled WebKit sandboxing in isolated Xvfb; EGL/portal/GVFS warnings occurred. No manual screen-reader test, Windows native test, Wayland or packaged acceptance was performed. The matrix labels these two rows **Complete (UI)** and keeps those platform limits explicit. Other partial rows were reviewed and stale implementation/gate descriptions corrected.

### Real process-termination recovery regressions — 2026-11-13

- **Fixed:** the fixed `journal.tmp` name could remain after a killed journal writer and prevent later recovery from recording a committed replacement. A still-uncommitted record could subsequently restore an old backup after the user deleted the replacement. Journal updates now reserve unique, exclusive, mode-0600 temporary files before the existing synced atomic journal rename. Interrupted temporary files, including legacy `journal.tmp`, do not block a later writer. Orphan temporary files remain for manual review with other recovery artifacts.
- **Actual termination:** parent Rust regressions spawn separate instances of the test executable running the real transfer/recovery worker. Test-only checkpoints publish a marker and stop the child; the parent sends SIGKILL, waits for signal-9 exit and launches a fresh recovery process. The matrix covers six overwrite checkpoints for Copy and those six plus source-cleanup interruption for Move: temporary prepared journal, durable prepared journal, relocated original, committed destination, temporary committed journal, durable committed journal, and the first removed source entry. Additional cases kill recovery immediately after original restoration and introduce a concurrent destination before recovery. Sixteen child processes are actually killed across these scenarios; no manually constructed interrupted state substitutes for those kills.
- **Assertions:** originals are restored only into an empty destination; concurrent destinations and previous-destination backups retain their bytes; committed replacements retain both new files; Move retains all pre-cleanup sources or its remaining child after interrupted cleanup. Repeated fresh-process recovery succeeds, repairs committed journals despite leftover temporary files, and does not resurrect a backup after a later deletion of a committed replacement.
- **Verification:** all 52 Rust tests passed on Linux with `--features tauri/custom-protocol`, including two parent crash regressions and their child entry point. Rust formatting and the bundled-assets debug build passed. A binary-byte check confirmed that `EFM_CRASH_STAGE`/`EFM_CRASH_ROOT` fault controls are absent from the application executable. The renderer was unchanged, so browser tests were not rerun for this worker-only change.
- **Limits:** this is real worker-process termination on isolated temporary Linux fixtures, not termination of the graphical Tauri application, a kernel crash, filesystem fault injection or physical power loss. The kernel and page cache remain running. Parent/workspace path races, recovery management/cleanup, cross-platform acceptance, and durable Move recovery UX remain open. Test hooks compile only under `cfg(test)`. Historical simulated/native evidence below retains its original scope; FILE-02/FILE-03/FILE-05 remain partial.

### Native Linux Move acceptance and partial-cleanup retry guard — 2026-11-13

- **Native checks passed:** real bundled-assets Linux debug app under isolated Xvfb/X11, real IPC and XTest keyboard/mouse input. Cut/Paste moved a nested tree with verified bytes, preserved both normal and dangling symlink text and outside targets, and removed the source. Skip All retained both originals; Overwrite All removed the moved source and retained previous destination bytes in the recovery workspace. A move from the project ext4 filesystem (device 66308) to disposable `/tmp` tmpfs (device 36) verified destination bytes before source removal.
- **Failure/retry:** a non-writable source folder prevented child cleanup after destination commit. Both full copies remained and the UI showed an incomplete move. After restoring permissions, paste showed the existing conflict review and Overwrite All completed cleanup while retaining the prior destination copy.
- **Cancellation/close:** separate 10,000-file source fixtures were interrupted as soon as staging appeared. Cancel kept the app running; titlebar Close exited with code 0. Each retained all 10,000 source files, committed no destination and removed unfinished staging. These checks interrupt copying, not source cleanup; Rust regressions cover cleanup interruption.
- **Retry protection:** if cleanup removes any entries and then fails or is cancelled, the worker returns those roots in `reviewSources`. The renderer removes them from cut intent and tells the user to review both locations. This prevents a routine repeated Paste from overwriting the full destination with a partially cleaned source tree. Untouched failures/cancellations retain their cut clipboard intent. Rust assertions cover review roots after partial cleanup; a new browser regression covers disabled Paste and review feedback. All 49 Rust tests, 33 mocked browser scenarios, formatting/syntax checks and the bundled-assets debug build passed.
- **Native partial-cleanup proof:** a non-writable containing folder allowed removal of a source child but prevented removing the source root. The full destination file remained. After restoring permissions, another Ctrl+V did not restart the move or replace the destination; the source root remained, Paste was disabled and the UI showed review guidance. Screenshots and `partial-results.json` record the final-build check.
- **Build/evidence:** standalone native debug acceptance uses `cargo build --manifest-path src-tauri/Cargo.toml --features tauri/custom-protocol` after building the frontend bridge. A development-mode binary first loaded an unavailable loopback server; that probe supplies no feature evidence. Native scripts, screenshots, JSON results and logs are retained locally in `.cache/native-move-2026-11-13/`. Screenshots were inspected alongside filesystem assertions. Profiles and selected entries were disposable; Electron remained unchanged.
- **Limits:** WebKit sandboxing was disabled for isolated Xvfb execution, and EGL/portal/GVFS warnings were emitted. This does not establish sandbox-policy acceptance. Windows, Wayland, packaged/release builds, a separate window-manager close, hostile races, blocked syscalls and actual kill/power-loss recovery remain open. FILE-03/FILE-04 remain partial.

### First local Cut/Move slice — 2026-11-13

- **Implemented:** Cut toolbar/menu and Ctrl+X set move intent; Copy replaces that intent. Paste uses the existing scoped transfer command with an optional move flag, the shared mutation permit, conflict choices, cancellation and close lifecycle. Successful moved roots are removed from the clipboard; failed/cancelled/conflicting roots remain. Destination and affected source tabs refresh. Same-directory moves fail without making a duplicate.
- **Safety behavior:** all moves, including same-device moves, use staged copy and byte/tree verification before destination commit. Copied directories are synced as well as files. Before copying, Move captures bounded source versions and a descriptor-based Delete plan. After destination commit it checks the entire source snapshot and destination contents, then checks each non-directory source version and destination bytes/link text again before removal. Cleanup reuses Delete's ancestor/entry identity and mount-boundary checks. Cancellation/failure retains committed destinations and remaining source entries; cleanup may already have removed some verified source entries. Overwrite retains the previous destination in the existing recovery workspace.
- **Automated evidence:** 49 Rust tests and 32 mocked-renderer Playwright scenarios passed on Linux. Added regressions cover moved trees/link targets, overwrite backups, same-folder rejection, conflicts, cancellation before commit and during cleanup, source changes before cleanup, source/destination changes between removals, clipboard consumption, cancelled clipboard retention and Copy replacing Cut. Rust formatting, JavaScript syntax and the debug build passed. Chromium required execution outside the process sandbox to launch.
- **Native evidence:** not performed for Move. Browser tests mock IPC; filesystem tests use isolated Linux temporary fixtures. Existing native Copy/Delete evidence does not establish native Move acceptance.
- **Remaining limits:** no rename fast path; each move copies and verifies bytes. Cross-device mounts, Windows/providers, native UI/close, actual process termination, packaged builds and metadata parity remain unverified or unported. Check/unlink and copy parent/workspace races are not atomic protections against hostile external changes. Destination changes after its final check remain possible. Blocked syscalls can delay cancellation. Cleanup failures retain a cut entry even if some children were already removed; retry requires reviewing the retained destination. FILE-03/FILE-04 remain partial.

### Local copy conflict choices and retained-original recovery — 2026-11-11

- **Implemented:** copy conflicts open a modal with per-item Keep/Overwrite and Skip All/Overwrite All. Choices are collected before a replacement batch starts. Escape discards pending choices. Paths render literally, Skip All receives initial focus, and shortcuts defer to the modal. The copy clipboard remains intact. Conflict responses carry destination version tokens; a detected change before replacement requires another review. Dangling symlinks now count as existing destinations, including for same-folder duplicate naming.
- **Replacement/recovery:** Linux overwrite stages and verifies the replacement, writes and syncs a private sibling workspace journal, moves the previous destination to `original`, and commits using no-replace rename. The previous item and journal remain in `.efm-copy-*/` after success; the status displays the retained path. Recovery never deletes originals: an interrupted original is restored only into an empty destination; if another entry exists, both are retained for review. A committed journal prevents resurrection after a later user deletion. Recovery runs before the next copy into that directory (including after restart), not globally at startup. Directory-level advisory locking excludes cooperating copy/recovery processes. This intentionally retains backups rather than automatically discarding previous data.
- **Copy hardening:** regular files now use exclusive staged creation and no-follow source opens, preserve regular-file permissions, and check cancellation between 64 KiB chunks. Verification also rejects final-component symlinks for regular files. Recovery checks the workspace owner/mode, limits journal size and recovery-folder count, validates a single destination name and parent identity, and uses no-replace restoration.
- **Automated evidence:** 43 Rust tests passed on Linux, including overwrite source/backup retention, stale conflicts, cancelled overwrite, interrupted recovery with and without a concurrent destination, invalid recovery paths and dangling links. All 28 mocked browser scenarios passed, including mixed Keep/Overwrite choices, Skip All, Escape, initial focus and literal paths. The debug build, Rust formatting and JavaScript syntax checks passed.
- **Native evidence:** the real Linux debug app on isolated Xvfb/X11 passed Skip All, Keep, Overwrite All, recursive replacement with original backup retention, and discovery/restoration of a manually constructed interrupted-replacement journal on the next copy. Separate cancellation and titlebar-close runs each preserved all 20,000 source files and removed unfinished staging, with no committed destination; close exited with code 0. Screenshots and filesystem assertions were checked. One earlier cancellation attempt completed before the harness clicked Cancel; the successful run dispatched cancellation as soon as staging appeared. Native tests used WebKit sandbox disabling and emitted software-rendering/media/portal/GVFS warnings, so they do not establish sandbox-policy acceptance.
- **Evidence location:** local ignored screenshots, JSON results, logs and native XTest scripts are retained in `.cache/native-copy-conflicts-2026-11-11/`.
- **Remaining limits:** recovery uses simulated interrupted states, not actual kill/power-loss fault injection. Backups and journals require manual review/cleanup. Parent/workspace replacement races and the verification-to-commit interval remain open; advisory locks do not constrain arbitrary external programs. Blocked syscalls/syncs can delay cancellation. Directory permissions, timestamps/xattrs, byte progress, Windows/providers, packaged builds, Wayland and native window-manager close remain unverified or unported. FILE-02/FILE-05 stay partial; Cut/Move remains disabled.

### First safe local Copy/Paste slice — 2026-11-11

- **Implemented:** enabled Copy/Paste for representable local entries on Linux through scoped `copy_supported`, `start_copy` and `cancel_copy` commands. The renderer keeps a copy clipboard across tabs, supports toolbar/menu and Ctrl+C/Ctrl+V entry points, shows cancellable progress, retains the clipboard after paste and reloads only the destination tab/request that still owns the result. Same-folder copies use Electron-compatible `name (Copy N).ext` naming.
- **Safety behavior:** each selected root is copied into a newly reserved sibling `.efm-copy-*` workspace without following symlinks. The staged regular files, directory names/tree and symlink text are compared against the source before a no-replace rename commits the destination. Cancellation and pre-commit failures remove staging and retain the source. Existing destinations and concurrent creators are reported as skipped conflicts; overwrite is deliberately unavailable until the recovery-journal path is ported. A shared mutation permit excludes concurrent in-app Create/Rename/Delete/Copy.
- **Automated evidence:** all 37 Rust tests passed on Linux, including verified recursive bytes, symlink target preservation, same-folder naming, conflict preservation, cancellation cleanup and close-request cancellation state. All 26 mocked-renderer Playwright scenarios passed, including Copy/Paste command ownership, source retention semantics and destination refresh. Rust formatting, JavaScript syntax and the debug build passed.
- **Native evidence:** the real Linux Tauri debug app ran under isolated Xvfb/X11 with temporary HOME/XDG paths. Native Ctrl+C/Ctrl+V copied a directory tree across folders and within the same folder. Filesystem assertions verified both copies' bytes, source retention, preserved symlink text/outside target and removal of staging; screenshots showed the destination cards and completion status. The run used WebKit sandbox disabling in the isolated test environment and emitted the previously observed portal/GVFS warnings.
- **Remaining gaps:** overwrite/keep/skip UI and crash recovery journal, copy cancellation and close during a large native transfer, byte-based progress, permissions/timestamps/xattrs, hard links/sparse files/special files, parent/workspace replacement races, source changes in the final verification-to-commit interval, Windows, providers, packaged builds and Wayland. Conflicts are currently skipped as a batch and reported in the status bar. FILE-02 and FILE-05 remain partial/not started respectively.

### Native Linux Delete acceptance — 2026-11-11

- **Verified in the real app:** launched the current Linux debug binary with real IPC and WebKitGTK on an isolated Xvfb X11 display, using temporary HOME/XDG profiles and disposable filesystem fixtures. Sent native keyboard/mouse input through XTest; no application commands were mocked. Screenshots were visually inspected alongside filesystem assertions.
- **Confirmation and completion:** cancelling the focused confirmation preserved the selected folder and its contents. Confirming removed the selected tree, including a broken symlink and a symlink to an outside fixture directory, while preserving the outside target. The UI showed the empty listing and completion status.
- **Failures:** a non-writable directory preserved its child and displayed `Delete incomplete` with permission-denied feedback. A mixed selection removed the writable sibling while retaining the protected directory and its child; the UI removed only the completed card and retained failure feedback.
- **Cancellation:** started deleting a 50,000-file folder, observed progress, clicked Cancel, and verified 39,056 files remained with the app still running and a cancellation status reporting 10,944 removed. A subsequent count was stable.
- **Close lifecycle:** started deleting a separate 50,000-file folder, observed progress, clicked the titlebar Close control, and verified clean process exit (code 0), window disappearance and 38,254 retained files. Counts remained stable after exit. This exercises the app close command and shared Tauri close handler, not a separate window-manager close event.
- **Evidence:** screenshots, per-case JSON results, application logs and the ad hoc XTest scripts are retained locally under `.cache/native-delete-2026-11-11/` (ignored artifacts). Scripts assume the current 1200x800 window and were run using `xvfb-run -a dbus-run-session -- /usr/bin/python3 ...`. Initial probes inherited Wayland and did not expose an Xvfb window; successful runs explicitly used `GDK_BACKEND=x11` and removed `WAYLAND_DISPLAY`. WebKit sandboxing was disabled for this isolated test environment; these runs do not establish sandbox-policy acceptance. Portal/media/software-rendering warnings were emitted.
- **Remaining gaps:** Windows, packaged/release builds, Wayland, separate window-manager close, close during a blocked syscall, renderer reload, mount-boundary fixtures, full entry-limit integration and atomic protection against hostile replacement races remain unverified. FILE-06 remains partial. No application code changed in this acceptance pass.

### Delete close lifecycle and scan-boundary regressions — 2026-11-11

- **Implemented:** main-window close requests now set the active Delete cancellation flag and defer closing until the worker finishes and sends its result. This covers titlebar and native close requests through Tauri's window event handler. A blocked filesystem syscall can still delay cancellation and closing; force-kill and renderer reload remain outside this guarantee.
- **Automated evidence:** all 33 Rust tests passed on Linux. New checks cover close-request cancellation state, the real 128-depth scan boundary, the entry-budget guard with a pre-exhausted counter, and a new child added after scanning: the new child survives, its parent reports failure, and another selected file still completes. These tests use isolated temporary directories; the entry-budget test does not create 100,000 files.
- **Native/manual evidence:** no native GUI interaction was performed. The close-event handler compiles against Tauri, and its state transition is unit-tested; automatic window-close timing still needs native acceptance. The renderer was unchanged this turn; its previous 25-scenario passing result remains the latest browser evidence.
- **Remaining gaps:** native lifecycle acceptance, mount-boundary fixtures, full entry-limit integration, renderer reload, hostile replacement races, Windows Delete and remote providers. Verification and unlink remain separate syscalls.

### Linux Delete implementation and hardening — 2026-11-11

- **Implemented:** Linux-only permanent Delete is wired through scoped commands and IPC progress channels, with confirmation, a 100,000-entry/128-depth scan limit, cooperative cancellation, completed-selection updates and per-selection failures. A shared mutation permit excludes concurrent in-app Create/Rename/Delete. Unsupported platforms/kernels keep Delete disabled. This records existing implementation as well as this turn's hardening; it is not full FILE-06 acceptance.
- **Hardened this turn:** containing-folder identity is rechecked before removals so an observed move/replacement stops the operation. Early cancellation IPC failure now keeps the UI operation active and permits retry instead of reporting completion while its worker continues. Rust formatting was applied to the existing operation code.
- **Automated evidence:** 30 Rust tests passed on Linux with isolated temporary filesystem fixtures, including symlink target preservation, cancellation before/during deletion, replaced entries/ancestors and the new containing-folder replacement regression. All 25 mocked-renderer Playwright scenarios passed, including confirmation, in-place completed-card removal, stale navigation and early cancellation retry. Rust formatting and renderer/test JavaScript syntax checks passed. Chromium initially failed to launch in the restricted sandbox; the successful browser run used approved execution outside it.
- **Native/manual evidence:** no native Tauri UI acceptance was performed this turn. Rust tests exercise real local filesystem calls; browser tests mock IPC.
- **Remaining gaps:** Windows and remote-provider Delete, Trash, native close/reload lifecycle, mount-boundary fixtures, scan-limit fixtures, blocked-filesystem cancellation and hostile concurrent-race coverage. Identity verification and unlink are separate syscalls and do not guarantee atomic protection against external replacement. Scan identity starts after confirmation, so pre-scan replacement is also unresolved. Cancellation cannot undo completed removals. Copy/Move remain disabled.

### Development startup blank window

- **Implemented:** the navigation and command-caller checks now accept the exact configured loopback development-server origin for the main page when Tauri is built in development mode. Packaged custom-protocol builds continue to reject development origins; other hosts, ports, pages and query strings are rejected.
- **Affected features:** NAV-01, PLATFORM-01 and SEC-03. No navigation or capability checks were removed.
- **Automated evidence:** all 20 Rust unit tests and 21 mocked-renderer Playwright scenarios passed on Linux. Origin-policy tests passed both with and without Tauri's custom-protocol feature; the dev-origin regression separately checks mode, host, port and path.
- **Native evidence:** the documented `npm run tauri dev` reproduced a blank window under isolated Linux Xvfb before the fix. After the fix, screenshots showed the UI and fixture listing rendering on the default port and on alternate port 18379. The default-port check preceded the final switch from debug-assertions to Tauri's dev flag; the alternate-port check used the final runtime behavior. X11 emitted software-rendering and media-library warnings.
- **Remaining gaps:** Windows development and packaged launches, hostile native navigation attempts, and end-to-end file actions under the dev server were not tested in this check.

### Command boundary, New Folder and Rename

- **Implemented:** disabled the broad `window.__TAURI__` API, bundled the supported Tauri invoke API behind a command allowlist, and added a main-window capability listing the allowed application commands. Configured a Tauri-level CSP, restricted navigation to the packaged main page and denied popups. Rust commands check the calling window and validate absolute local paths; write commands additionally accept only single entry names.
- **Compatibility changes:** relative paths and URI strings are rejected rather than being interpreted as local paths. Entries with lossy path encodings cannot be opened or renamed; rename is also disabled when distinct entries have the same displayed path. Popups and external links are currently denied; system-opener support has not been ported. Tauri internals still exist in the webview, so the frontend allowlist is not a security boundary by itself. CSP permits inline styles for the copied interface.
- **File actions:** New Folder atomically creates `New Folder`, `New Folder (1)`, and so on, then opens a modal name editor; Rename operates within the same directory and refuses to replace an existing entry, including dangling links. Linux uses `renameat2(RENAME_NOREPLACE)` and Windows uses `MoveFileW`; unsupported Linux filesystems return an error rather than falling back to an unsafe rename. The modal is an intentional temporary difference from Electron's inline editor. A cancelled dialog does not cancel a write already in progress.
- **Ownership and gaps:** results are associated with the originating tab and directory, active filters are retained, and scroll position is restored after refresh when that tab is active. There is no operation queue shared across tabs, no file watcher or identity protection against an external source/parent replacement during an operation, and blocking filesystem calls cannot be cancelled. Windows behavior, real GVFS/network mounts and packaged builds are unverified. Delete, copy, move and overwrite remain disabled pending their full safety contracts.
- **Automated evidence:** 19 Rust unit tests passed on Linux, including single-name validation, lossy path collisions, collision, symlink, dangling-link and concurrent-rename safety, plus concurrent unique-folder creation. All 21 Playwright renderer scenarios passed with mocked Tauri commands, including CSP/bridge checks, collision feedback, cancellation, filtering and navigation away from pending actions. These mocked checks do not prove native IPC rejection.
- **Native fixture check:** on Linux under Xvfb with project-local HOME/XDG directories, the real Tauri UI created and renamed a folder, rejected a rename onto an existing fixture directory without changing either folder, and subsequently created/renamed another folder with the main-window capability enabled. No real user files or network mounts were modified. X11 emitted software-rendering and media-library warnings; Windows and hostile-frame/popup behavior were not exercised natively.

### Grouping, sorting and view preferences

- **Implemented:** ported Electron's Type and Size group categories and binary size boundaries, alongside the existing Date Modified grouping. Toolbar and list-header controls sort by name, size or modification time, retaining Electron's folder-first and hidden-last partitions and sorting within groups. The default changed from the scaffold's name order to Electron's modification-time descending order.
- **Persistence:** layout, hidden-file visibility, grouping and sort choice use separate validated localStorage keys; changes are synchronized by browser storage events. Invalid saved values use defaults. A storage-write error is shown in the status bar. This is not the Electron settings schema and does not migrate an Electron profile.
- **Affected features:** VIEW-01, VIEW-02, VIEW-04 and SETTINGS-01. Type sort, other columns, virtual views, tab/session restoration and the rest of the settings system remain unported.
- **Automated evidence:** all 15 Playwright renderer scenarios passed using mocked Tauri commands, including category boundaries, filtering, grouping, sorted list headers, reload, invalid values and two same-origin browser windows.
- **Manual evidence and gaps:** no native Tauri WebKit restart/multi-window or Windows checks were performed. Browser storage tests do not establish native-profile durability, Electron settings compatibility or full multi-process concurrency behavior.

### Reference interface layout

- **Implemented:** positioned the Electron-style action toolbar beneath compact tabs, moved the working hidden/view controls into it, and disabled unported actions. Cards use the copied Electron folder/file assets and available metadata, the file pane is framed, and the status bar no longer covers entries. Home-based breadcrumbs and platform-reported Documents, Downloads, Music, Pictures and Videos shortcuts were added. Dashboard and Recent are disabled; Workspace and Devices are unavailable headings without fabricated data.
- **Grouping:** ported Electron's date-modified grouping and descending within-group order into `frontend/renderer/recent-groups.js`. The toolbar and View menu can select it; filtering removes empty groups and grid/list switching retains the choice. The default remains ungrouped and the choice is not persisted.
- **Affected features:** NAV-01, NAV-03, VIEW-01, VIEW-02, VIEW-04, STATUS-01 and MEDIA-04. Native icon themes, actual folder sizes, workspace/device discovery, file operations, sorting and other grouping modes remain unported.
- **Automated evidence:** all 11 Playwright renderer scenarios passed with mocked Tauri commands, including platform shortcut routing, actual artwork loading, date grouping, filtering and grid/list behavior. Captures at 1440x720 and 760x520 were visually inspected in a dark theme; the minimum-size test checks sidebar/pane and pane/status non-overlap. Nine Rust unit tests and `cargo fmt --check` passed on Linux.
- **Manual evidence and gaps:** no native Tauri UI or Windows test was performed after this change. Browser fixtures do not establish native directory discovery, full Electron UI parity or real filesystem action behavior.

### Bundled icon font path

- **Implemented:** corrected the main renderer's Bootstrap Icons stylesheet path to the font actually bundled in `frontend/assets/font/`, restoring the generic file/folder, navigation, sidebar and toolbar icon styles.
- **Affected features:** NAV-01, NAV-03, VIEW-01, VIEW-04 and MEDIA-04. This does not implement native system icons, thumbnails or file emblems.
- **Automated evidence:** all nine Playwright renderer scenarios passed with mocked Tauri commands. The new font regression loads the actual bundled font and checks representative icon styles; window-size layout checks also passed.
- **Manual evidence and gaps:** not performed after the fix. The screenshot showed missing icons before the fix; native Tauri WebKit rendering and Windows remain unverified.

### Basic browsing controls

- **Implemented:** show/hide hidden files, including hidden-only and filtered-empty states; basic grid/list layouts with Name, Size and Modified columns; tab-owned single, Ctrl, Shift-range, arrow, select-all and Escape selection; Enter opens a selected folder. Backspace and Alt-arrow history match Electron, and delayed parent replies are ignored after a tab switch or another navigation.
- **Affected features:** NAV-01, NAV-03, VIEW-01, VIEW-04, STATUS-01 and FILE-01. The hidden and view settings are window-session state only; selected files do not yet have file actions. Column customization, sorting, grouping, virtual views, full keyboard geometry, persistence and Windows native behavior remain open.
- **Automated evidence:** eight Playwright renderer scenarios passed using mocked Tauri commands, including failure/retry, partial/stale listings, selection, hidden files, history, grid/list and layout at 1200x800 and 760x520. Nine Rust unit tests passed using temporary fixtures on Linux. `cargo fmt --check` passed.
- **Native smoke:** the Rust debug app stayed running under Xvfb with HOME and XDG profile paths inside this project until an eight-second timeout; GTK emitted a Wayland-related GDK critical warning. No native UI interactions were automated; WebKitWebDriver was unavailable.
- **Manual evidence:** not performed. Mocked renderer tests do not establish native Tauri, actual filesystem, Windows, GIO/GVFS or multi-window compatibility.

### Pre-epoch timestamps and local listing fixture

- **Implemented:** Rust metadata timestamps now floor fractional seconds before the Unix epoch, matching Electron's `Math.floor` conversion.
- **Affected features:** NAV-01 and FILE-10 metadata groundwork. No properties UI was added.
- **Automated evidence:** the Rust suite includes pre-epoch boundary checks and a temporary-directory listing that verifies folder-first ordering, hidden status, size, MIME and missing-directory failure; all nine unit tests passed on Linux.
- **Manual evidence and gaps:** not performed. Windows timestamps, actual UI metadata rendering, non-UTF-8 paths, remote mounts and directory-iteration errors remain unverified.

### Bounded directory metadata inspection

- **Implemented:** `common/libfs.rs` inspects up to 32 entries concurrently per directory listing, matching Electron `ls_async`'s concurrency limit. Results are collected in directory iteration order before the existing directory-first/name sort; iteration and metadata failures retain their relative order and existing partial-results contract.
- **Affected features:** NAV-01, NAV-03 and STATUS-01. The renderer and command contract are unchanged.
- **Regression source:** a Rust case coordinates 32 inspections and checks the limit, ordered results, individual failure and empty input. A browser scenario uses mocked Tauri replies to cover partial results and stale navigation. Neither was executed.
- **Automated evidence:** `cargo check --tests` and `node --check tests/renderer.spec.js` passed; compile/syntax only, on Linux.
- **Manual evidence and gaps:** not performed. The cap is per request, not global; concurrent or stale listings can still accumulate workers, and a blocked filesystem call cannot be cancelled or timed out. Directory paths and results are held in memory. Remote/GVFS performance, real Tauri UI behavior and Windows remain unverified.

### One-to-one common module layout

- **Implemented:** extracted the existing MIME and permission helpers from `common/libfs.rs` into `common/file_metadata.rs`, matching the Electron `libfs.js` / `file_metadata.js` dependency and helper names. Listing and serialized data remain unchanged; Windows permission checks still use the existing approximation.
- **Affected features:** NAV-01, STATUS-01 and FILE-10 metadata groundwork; no additional user-facing behavior or feature parity is claimed.
- **Regression source:** existing MIME and Unix owner-permission unit cases remain in `libfs.rs`, and listing metadata coverage continues to exercise the extracted helpers. No tests were run.
- **Automated evidence:** `cargo check --tests` passed after extraction and helper renaming; compile-only on Linux. Formatting is checked separately.
- **Manual evidence and gaps:** not performed. Windows, GIO/GVFS, filesystem mutations and Electron's missing-metadata fallback remain unverified or unimplemented.

### Common Rust modules

- **Implemented:** moved the existing local filesystem implementation to `src-tauri/src/common/libfs.rs`; the listing command now calls `common::libfs`. This is a module-layout change, not additional filesystem parity.
- **Automated evidence:** `cargo check --tests` and `cargo fmt --check` passed after the move. Tests were compiled but not executed.
- **Manual evidence:** Not performed; native behavior and Windows remain unverified.

### Preload quick filter and reusable local metadata

- **Implemented:** adapted the Electron preload's case-insensitive name filtering and Escape-to-clear behavior to the Tauri grid, with per-tab filter state, an empty-match state, and an accessible filter label. Navigation clears the current tab's filter. Backspace in editable fields no longer navigates up, and Ctrl+L uses the active tab's path. The local Rust provider now exposes a reusable `get_file` metadata routine used by directory listing; unlike Electron's missing-file fallback, it reports metadata errors explicitly, preserving the existing Tauri partial-listing behavior.
- **Affected features:** NAV-01, NAV-03, VIEW-04, STATUS-01. No hidden-file preference, list/group/virtual filtering, or filter persistence is implemented.
- **Regression source:** a Rust metadata/listing consistency case and an isolated Playwright renderer scenario with mocked Tauri commands. Neither was executed.
- **Automated evidence:** `cargo check --tests`, `cargo fmt`, and renderer `node --check` passed; these are compile/format/syntax checks, not behavioral verification.
- **Manual evidence:** Not performed. Native Tauri UI behavior, Windows and actual filesystem interaction remain unverified.
- **Remaining port:** `libfs.js` also contains transfers, deletion, directory creation, watching, capacity, devices, mounts, and platform integration; these are not supplied by this metadata refactor. The Electron preload depends extensively on Electron IPC and cannot be loaded unchanged; port each UI workflow together with a validated Tauri command and preserve the original safety contracts.

### Migration direction

- Keep Electron as a read-only reference. Reuse its markup, styles and preload interaction logic in the Tauri renderer, replacing Electron IPC with narrowly scoped Tauri commands and events as each workflow is ported.
- Continue porting `libfs.js` and its helper modules as separate Rust modules under `src-tauri/src/common/`, keeping Tauri commands in the application layer. Local metadata/listing is only the first slice: watchers, disk capacity, safe transfers and recovery, file mutations, GIO/GVFS devices and connections, and Windows integrations require separate implementations and platform checks.
- Match Electron module names, responsibilities and behavior one-to-one where practical; document necessary Rust, Tauri or platform adaptations and intentional differences rather than silently treating them as parity.
- Port UI and backend together by feature ID, retaining request ownership and cancellation across navigation and tabs. Do not enable destructive controls until conflict, symlink, cancellation and recovery behavior has been implemented and verified.
- Add isolated regressions for each workflow; browser tests with mocked commands do not establish native Tauri, filesystem, network or platform compatibility.

### Partial directory listings

- **Implemented:** local listing returns `{ entries, failures }`. Failure to open the requested directory still rejects the command; an individual directory-entry or metadata error is collected while readable siblings are retained. The renderer shows the entries with a partial-results notice, or a retryable failure state if none were readable.
- **Files:** `src-tauri/src/common/libfs.rs`, `src-tauri/src/main.rs`, `frontend/renderer/tauri-app.js`, and `frontend/renderer/styles/tauri-conversion.css`.
- **Regression source:** a Rust unit test verifies a failed entry does not discard a successful sibling; it was compiled but not executed.
- **Automated evidence:** `cargo check --tests`, `cargo fmt --check`, and `node --check frontend/renderer/tauri-app.js` passed. No test cases were run.
- **Manual evidence:** Not performed.
- **Remaining gaps:** the provider does not yet simulate failures during an actual directory iteration in an integration fixture; structured error codes and cancellation remain future work.

### Sidebar, tabs, and listing states

- **Implemented:** the copied renderer now populates a Home/File System sidebar, a single-tab strip with add/switch/close, and loading/empty/error states in the main pane. Tabs own their current path, entries, navigation history, and request generation; stale listing replies are ignored. File System root is derived by a Rust command for Linux and Windows path syntax.
- **Files:** `frontend/renderer/index.html`, `frontend/renderer/styles/tauri-conversion.css`, `frontend/renderer/tauri-app.js`, and `src-tauri/src/main.rs`.
- **Automated evidence:** `node --check frontend/renderer/tauri-app.js` and `cargo check --tests` passed. Tests were not executed.
- **Manual evidence:** Not performed after this UI change.
- **Remaining gaps:** tab/session persistence, additional sidebar places/devices, filtering and full view controls, loading/listing recovery in every navigation edge case, and full accessibility/UI regression coverage.

### Local listing: entry metadata and symlink identity

- **Implemented:** listing now lives in `src-tauri/src/common/libfs.rs`. It follows a symlink to obtain target metadata while retaining `isSymlink: true`; broken links fall back to link metadata. The serialized entry adds Electron-compatible `id` (UTF-8 standard base64), `displayName`, `href`, `location`, `contentType`, hidden status, readable/writable flags, size, and timestamps, while preserving `path` and `isDirectory` for the current Tauri frontend. Unix permissions follow Electron's owner/group/other mode-bit policy; Windows uses a read probe and readonly attribute approximation. The extension-to-MIME mapping follows `src/common/file_metadata.js`.
- **Files:** `src-tauri/src/main.rs`, `src-tauri/src/common/libfs.rs`, and `src-tauri/Cargo.toml`.
- **Regression source:** Rust unit tests cover directory symlink metadata, broken symlink metadata, representative MIME mapping, and Unix owner read-only mode bits. Tests were compiled, not executed.
- **Automated evidence:** On Linux, `cargo check --tests` and `cargo fmt --check` passed after adding permission metadata. No test cases were run.
- **Manual evidence:** Not performed.
- **Remaining gaps:** Windows ACL-equivalent permissions are not implemented or verified; typed local-path versus URI contract, partial per-entry errors, stale listing suppression, non-UTF-8 filesystem names, GIO behavior, and Windows runtime verification remain open.

## Verification Log

| Date | Check | Result | Limits |
| --- | --- | --- | --- |
| 2026-11-10 | `cargo check --tests` from `src-tauri` | Passed | Compile-only; tests were not run. Linux host only. |
| 2026-11-10 | `cargo fmt --check` from `src-tauri` | Passed | Formatting gate only. |
| 2026-11-10 | `node --check frontend/renderer/tauri-app.js` | Passed | Syntax only; no UI behavior automation run. |
| 2026-11-10 | Partial-listing implementation checks | Passed: `cargo check --tests`, `cargo fmt --check`, frontend `node --check` | Compile/syntax only; tests and UI behavior were not executed. |
| 2026-11-10 | Tauri CLI `dev --help` / CLI version | Passed: CLI 2.12.4 | Dispatch verified; not a feature acceptance check. |
| 2026-11-10 | Earlier `tauri dev` launch | Rust binary built and ran; GTK emitted a Wayland D-Bus warning. | No manual UI or feature verification recorded. |

### Help dialogs — 2026-11-14

- **Implemented:** Help > About and Keyboard Shortcuts now open native HTML modal dialogs in the Tauri renderer. About uses a caller-validated, bridge-allowlisted `app_info` command for package name/version/description, renders metadata literally, identifies Tauri and handles unavailable metadata. The shortcut reference lists implemented commands; unported Find/Extract and unverified Reload shortcuts were removed. The project URL is plain text until external-link launch is implemented.
- **Keyboard/accessibility:** Enter/Space open the menu and Help actions, Close/Escape dismiss the modal, Tab/Shift+Tab stay in the panel, focus returns to Help, and file/navigation shortcuts are blocked while the modal is open. Native modal behavior makes background controls inert. Existing styling is preserved.
- **Automated evidence:** Rust compile and formatting checks passed. The 54 existing mocked renderer tests passed; two new Help regressions pass after correcting Tab focus wrapping. Coverage includes literal package metadata, unavailable version information, repeated opening/closing, focus restoration and file-shortcut isolation. A browser preview at the 760×520 minimum window size was inspected for layout.
- **Remaining gaps:** no native Tauri interaction, Windows, packaged builds or manual screen-reader acceptance recorded. Browser tests mock IPC and do not establish native command/security acceptance. HELP-01 remains partial.

### Image and SVG previews — 2026-11-14

- **Implemented:** local PNG, JPEG, GIF, BMP, WebP and PNG-backed ICO files render as Linux thumbnails up to 256px, preserving aspect ratio and embedded orientation. `common/image_preview.rs` performs reads/decoding in blocking command workers, with four global permits. Input is limited to regular files, 16 MiB raster/1 MiB SVG; nonblocking opens reject FIFOs without waiting. Raster signatures prevent SVG disguised as a raster from reaching the native decoder. PNG-backed ICO frames have an explicit fallback when the system lacks an ICO loader. Unsupported ICO variants keep their icon.
- **SVG:** bounded file bytes become base64 image URLs and are used only in `img` elements, never inline markup/native SVG decoding. SVG markup is not executed as application HTML. Browser checks verify script/event handlers do not run and external references do not issue network requests. Native Linux WebKit rendering and malformed fallback were visually checked; hostile/complex SVG resource behavior remains unverified.
- **Renderer:** observes the viewport plus a 100px margin, deduplicates preview requests, limits active loading to four and queued work to 128, skips detached queued targets and ignores stale replies. A 128-entry/12 MiB LRU stores thumbnail data. Cache keys include a fresh listing generation so refresh retries failures and same-size/same-timestamp edits; rerender/filter/group/list changes reuse the same entry cache. Generic icons remain until image load succeeds, preserving selection, keyboard actions and symlink/readonly emblems.
- **Security integration:** `image_preview` is caller/path validated, bridge allowlisted, registered in the build command manifest and permitted only to the main window. Also corrected the preceding Help task's missing `app_info` manifest/capability registration.
- **Automated evidence:** all 58 mocked renderer regressions and 54 Rust tests passed. The expanded raster/ICO test passed after the ICO fallback change. Checks cover literal filenames, grid/list/group/filter rendering, corruption, unsupported URL replies, SVG script/network isolation, refresh invalidation, four-request concurrency, offscreen loading and navigation with pending replies. Rust tests cover thumbnail dimensions/aspect ratio, size limits, missing/nonregular files, FIFO handling, disguised SVG, corruption, PNG-backed ICO and global permits. Formatting, JS syntax and the bundled-assets native debug build passed.
- **Native Linux evidence:** an isolated Xvfb/X11 Tauri window displayed PNG/JPEG/GIF/BMP/WebP/ICO/SVG fixtures in grid, list and grouped list. Screenshot color assertions and inspected images confirmed all seven formats, with broken PNG/SVG retaining generic icons. Disposable profiles, fixtures, screenshots, JSON counts and logs are in `.cache/native-previews-2026-11-14/case-vchzgyb1/` with the harness one directory above. WebKit sandboxing was disabled for this isolated run; this is not sandbox-policy or Wayland acceptance.
- **Remaining gaps:** Windows raster thumbnails are unimplemented (SVG shares the bounded read/image path but is not natively accepted on Windows); unsupported/large files retain generic icons. Active native reads/decodes cannot yet be cancelled or forcibly timed out; SVG decoding remains delegated to the webview. Cache is memory-only and byte budget counts encoded data, not browser/native decoder allocations. GIF thumbnails are static. Virtual views, persistent cache, exhaustive formats, decoder resource isolation and packaged/Windows acceptance remain open. MEDIA-01/02/03/05 stay partial.

## Next Work

The current user priority is closing partial feature rows. NAV-02/NAV-03 session restoration is complete for the supported local single-window UI. VIEW-04 preferences are complete for current grid/list/grouped views. Grouped and ungrouped grid and list views virtualize and support keyboard selection across unmounted rows (VIEW-03, FILE-01). Revisit list column resizing when requested. The filesystem hardening queue remains:

1. Continue parent/workspace identity protection for existing transfer recovery; extend worker SIGKILL evidence to graphical-app termination and power-loss/filesystem fault testing before full transfer acceptance.
   - First Linux implementation anchors recovery reads and restores to opened directories, records workspace identity in new journals, and retains files when a replaced parent or workspace is detected. Older journals remain readable. Active transfer paths still need further work.
   - Copy and Move report bytes written against a bounded size estimate. Up to four independent Copy, Move, and Delete jobs can run together with their own progress and cancellation. Native path reservations allow shared reads and reject overlapping writes, including directory aliases. Transfers reserve source and target items. Transfers to the same destination directory still share its staging lock, and Delete can remove unaffected sibling items. Paste submissions that overlap a running job wait for the reservation to clear.
   - Keep active workspaces out of recovery and cleanup. On restart, recover interrupted jobs independently and preserve each retained original until the user explicitly cleans it up. Automated tests cover simultaneous copies, cancelling one while the other finishes, and overlapping paths. Graphical app relaunch after interrupting multiple jobs remains open.
2. Continue Move source/destination race hardening for partially cleaned roots; extend platform and close-during-cleanup acceptance.
3. Continue Delete race/lifecycle hardening and Windows support; add mount-boundary and full entry-limit fixtures. Do not treat the current identity checks as atomic replacement protection.
4. Define typed local-path versus URI contracts, structured errors, bounded cancellation and external-link handling; validate native security behavior on Linux and Windows.
5. Extend isolated local-filesystem coverage for non-UTF-8 paths, actual iteration failures, source identity races and platform-specific rename support; spike GIO/GLib and Windows provider APIs.

## Deferred until after Electron parity

- A dedicated Recovery view for interrupted jobs and retained originals, with restore and backup cleanup actions. Continue testing and hardening the existing automatic recovery as part of transfer parity.
