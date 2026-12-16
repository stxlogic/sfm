# Tauri Conversion Progress

This archive records the Tauri migration and its verification history. See the [roadmap](../../roadmap.md) for future features and [Windows release acceptance](../windows-release.md) for the active release checklist.

## Scope And Rules

- Linux requires X11 or XWayland. Native Wayland is out of scope due to rendering bugs. Earlier Wayland results are historical.
- Target Linux and Windows first. macOS implementation and acceptance follow those platforms.
- Preserve every feature listed below. The Electron app and all files outside `tauri-conversion/` are read-only references and must remain unchanged.
- Keep the existing visual language. This is a behavior-preserving port, not a redesign.
- Do not mark a feature complete because a control renders or a command is wired. Record implementation, automated evidence, manual evidence, and remaining gaps separately.
- The user authorized unit and Playwright test execution for the conversion on 2026-11-10. Keep test profiles and filesystem fixtures isolated; the Electron project remains read-only.
- Windows runtime and packaged-release acceptance is no longer tracked here. It is owned by [Windows release acceptance](../windows-release.md).

## Phases

Linux acceptance is complete for the current scope. See [Linux manual acceptance](#linux-manual-acceptance) for the final sign-off. [Windows release validation](../windows-release.md) remains open.

| Phase | Status | Exit gate |
| --- | --- | --- |
| 1. Baseline and tracker | [x] Complete | Feature inventory and evidence fields maintained here; Electron remains unchanged. |
| 2. Contracts and local filesystem | [x] Complete (baseline) | Typed browse locations, entries, errors, capabilities and operation events are in place. Local filesystem and provider evidence is summarized below. |
| 3. Tauri foundation and security | [x] Complete (Linux scope) | Modular Rust services; scoped Tauri capabilities, restrictive CSP, validated commands, safe navigation and credential storage. |
| 4. Shell and read-only views | [x] Complete (shell implementation) | Core navigation, tabs, view models, listing metadata, settings, and dialogs are implemented. Renderer and native Linux X11 evidence is recorded below. Remaining provider and cross-platform acceptance is owned by [Windows release acceptance](../windows-release.md). |
| 5. Filesystem and platform services | [x] Complete (Linux scope) | Local, Linux GIO/GVFS, and Windows modules cover their supported operations and identities. |
| 6. Safe operations | [x] Complete (Linux scope) | Transfers verify data before source cleanup. Mutations support cancellation and report partial results. |
| 7. Remaining workflows | [x] Complete (Linux scope) | Search, archives, properties, Recent, Dashboard, Workspace, media/icons, settings, and security are migrated. |
| 8. Packaging and acceptance | [x] Complete | Linux DEB, RPM, and AppImage and Windows MSI and setup EXE builds are complete. Linux evidence is recorded here; the Windows release gate is owned by [Windows release acceptance](../windows-release.md). |

**Phase 2 closeout (2026-12-12).** Local paths and provider URIs share a typed browse contract, and Rust validates locations and single-entry names. Listings expose entry metadata, partial failures, and supported operations. Filesystem errors include a code, operation, path, and message. Blocked reads report a timeout in the status area. Stalled writes report that they are still waiting and keep their reservation until the OS returns. GIO/GVFS evidence includes live SMB and MTP workflows, and the tracker records Playwright and native Linux X11 checks. The latest contract verification passed 111 Linux Rust tests and 8 targeted renderer tests.

See [Linux desktop acceptance](#linux-desktop-acceptance) for packaged security and credential handling. Remaining Windows runtime acceptance is owned by [Windows release acceptance](../windows-release.md).

## Feature Matrix

Status: **Completed (implementation)** means the described implementation is in place for the stated scope. **Complete (UI)** means the named renderer behavior has implementation, automated coverage and native Linux acceptance evidence. Windows runtime acceptance is owned by [Windows release acceptance](../windows-release.md). **Partial** means feature-specific implementation or acceptance gaps remain; **Not started** means no Tauri parity workflow is present.

| ID | Behavior to preserve | Tauri status | Next parity gate |
| --- | --- | --- | --- |
| NAV-01 | Browse folders; navigate by cards/location, up, back, forward. | Completed (implementation, Linux): local paths and file URLs, editable breadcrumbs and local folder completion, plus browsing supported GIO network URLs with or without a GVFS filesystem path. | Windows launch and basic local browsing verified by the user (2026-12-03). Detailed Windows navigation remains open. Linux provider acceptance closed by sign-off. |
| NAV-02 | Reopen last active directory after restart. | Complete (UI): restores the saved active local tab/location; an unavailable saved folder falls back to Home with an explanation and a repaired saved session. Native Linux restart checks pass. | Windows acceptance: [Windows release acceptance](../windows-release.md). |
| NAV-03 | Tabs retain directory, content, history, and active tab. | Complete (UI, single main window): saved tab order/active tab, independent histories, filters and scroll; listings reread on restore; closed/stale tab replies stay owned. Browser and native Linux restart evidence recorded. | Windows acceptance: [Windows release acceptance](../windows-release.md). |
| NAV-04 | Open a location in a separate native window. | Completed (implementation): File → New Window opens the current location. Folder and sidebar menus open their target in a new window. Each window owns its tabs, history, directory subscriptions, and job cancellation. Secondary sessions survive a reload. The primary session remains the one restored on application launch. Native Linux X11 checks passed. | Windows acceptance: [Windows release acceptance](../windows-release.md). |
| VIEW-01 | Grid/list views, columns, and file actions. | Complete (accepted UI scope). The user accepted grid/list views, file actions, and column visibility, ordering, and sorting on 2026-12-12. The Name column stays flexible and metadata columns use fixed widths. | Column resizing is a future task. Windows acceptance: [Windows release acceptance](../windows-release.md). |
| VIEW-02 | Sorting/grouping preserve structure and order. | Complete (UI): grid and list views sort within groups, preserve folder and hidden-file ordering, and remove empty groups after filtering. None/Type/Date Modified/Size grouping and saved sort/group settings verified in native Linux. | Windows acceptance: [Windows release acceptance](../windows-release.md). |
| VIEW-03 | Virtual scrolling preserves selection and previews. | Complete (UI, Linux): grouped and ungrouped grid/list views with at least 1,000 visible entries mount viewport rows and overscan, preserving tab scroll, preview reuse, and model-based selection. Large-directory and scrolling behavior accepted by the user (2026-12-03). | See [Linux automated checks](#linux-automated-checks) for the renderer benchmark. Broader native platform acceptance remains open. |
| VIEW-04 | Hidden files, filtering, theme, icon sizes, columns. | Complete (UI, current views): hidden/filter controls plus five themes, independent grid/list icon sizes and visible columns, with persistence and cross-page updates. Grouped/list/grid regression and native Linux restart evidence recorded. | Windows acceptance: [Windows release acceptance](../windows-release.md). |
| STATUS-01 | Loading, empty, filtered, hidden-only and completion states. | Complete (UI): live status/state announcements, busy/progress semantics, a shared, neutrally styled status and progress panel, and request-owned updates. Unselected listing counts expire after three seconds. Operation results and errors remain visible until replaced. Automated and native Linux evidence recorded. | Windows acceptance: [Windows release acceptance](../windows-release.md). |
| HELP-01 | About and accessible keyboard shortcut reference. | Complete (UI): native Linux keyboard checks cover opening both dialogs, modal focus, return to Help and handing the fixed Project Homepage URL to the default HTTPS handler. | Windows acceptance: [Windows release acceptance](../windows-release.md). |
| FILE-01 | Selection and keyboard actions operate on visible files. | Complete (UI, local listings): range selection, Select All, and the single file Tab stop follow the sorted and filtered listing. Native Linux verified range selection, filtered action targets, and drag selection. | Windows acceptance: [Windows release acceptance](../windows-release.md). |
| FILE-02 | Copy/paste preserves sources, bytes, and destination cards. | Completed (implementation) — Linux and Windows create folders in place and verify each regular file in a temporary sibling before publication. GVfs MTP creates new files directly and exclusively. Linux preserves local modes and modification times and attempts user xattrs. Local Windows folder copy passed WebView2 smoke testing. | Windows acceptance: [Windows release acceptance](../windows-release.md). |
| FILE-03 | Cut/paste moves safely and retains destination entries. | Completed (implementation) — Eligible local moves use no-replace renames on supported Linux filesystems and fixed Windows drives. Copy-based moves verify the entire batch before removing sources. Cancellation during cleanup can leave some sources already removed. Windows retains sources with alternate data streams on the copy path. | See [Move acceptance](#move-acceptance) for verified cases and outstanding Windows checks. |
| FILE-04 | Copy after Cut replaces cut intent. | Complete (UI) — Copy clears move intent and visual and accessible Cut markers. A new Cut replaces the previous selection. Linux native Copy after Cut preserved source bytes. | Windows acceptance: [Windows release acceptance](../windows-release.md). |
| FILE-05 | Resolve conflicts without replacing unapproved entries. | Completed (implementation) — Linux and Windows offer Rename for top-level conflicts. Merge preserves destination-only children. Merge All applies only to folders. Matching files require separate approval and replacements recheck the approved version. File/folder mismatches cannot be overwritten. | Windows acceptance: [Windows release acceptance](../windows-release.md). |
| FILE-06 | Create, rename, delete with confirmation and correct view state. | Completed (implementation) — Inline rename, no-replace rename, cancellable permanent deletion, Linux Trash and Windows Recycle Bin with per-window Undo. Partial deletion retains selection and restores focus to a remaining card when appropriate. | Windows acceptance: [Windows release acceptance](../windows-release.md). |
| TOOLS-01 | Open in Terminal and Disk Usage Analyzer. | Complete: Linux folder, background and sidebar menus open the referenced folder in the desktop terminal or Baobab. Windows opens PowerShell in the referenced folder and hides the Disk Usage Analyzer action. All launch commands validate the caller and folder and use literal working directories. | Windows and macOS platform acceptance is owned by [Windows release acceptance](../windows-release.md). |
| FILE-07 | Internal and external drag/drop. | Complete (implementation and Linux acceptance): internal pointer drags and incoming native file drops reuse the safe transfer pipeline. Workspace accepts incoming drops as shortcuts. Linux drag-out offers copy-only GTK URI lists and incoming GTK drops preserve sources. Window-to-window, incoming-app and Wayland desktop acceptance has passed. | Windows acceptance: [Windows release acceptance](../windows-release.md). |
| FILE-08 | External changes update the right view without duplicates. | Complete (Linux implementation and acceptance): GIO watches local and GVFS folders, polling covers SMB without native watcher support, and tabs share one directory read per path. Cross-tab refresh, interrupted listings, create/rename/delete and provider URI simulations have passing coverage. | Windows acceptance: [Windows release acceptance](../windows-release.md). |
| FILE-09 | Compression/extraction preserve safety, progress and cancellation. | Complete (Linux implementation and acceptance): native libarchive provides ZIP, TAR.GZ, TAR.XZ and stream format parity with staged output, overwrite confirmation, progress, cancellation and atomic publication. Linux local and mounted-SMB archive checks pass. | Windows acceptance: [Windows release acceptance](../windows-release.md). |
| FILE-10 | Properties, folder size, permissions, open-with. | Completed (implementation) — Properties shows contents and cancellable folder size. Linux exposes Unix access, executable mode and GIO applications. Windows reports effective access and opens the native Security page for local entries. Windows Open With supports Shell handlers and the system picker for files. | Windows acceptance: [Windows release acceptance](../windows-release.md). macOS follows later. |
| MEDIA-01 | Cached previews with decoding outside UI thread. | Completed (implementation) — Content-keyed disk cache for decoded rasters up to 128 KiB per encoded preview. SVG, video, Windows Shell results and larger previews use the existing in-memory path. | Windows acceptance: [Windows release acceptance](../windows-release.md). |
| MEDIA-02 | Preview work stays bounded and does not block navigation. | Completed (implementation) — Four native requests, two decoder processes, a seven-second deadline and cancellation for obsolete requests. The renderer limits the queue to 128 and keeps at most 128 memory entries or 12 MiB. | Windows acceptance: [Windows release acceptance](../windows-release.md). |
| MEDIA-03 | Corrupt/unsupported images keep a usable fallback. | Completed (implementation) — [Raster fallback checks](#raster-fallback-checks) cover dimension limits, corrupt files, icons and emblems in virtual views. | Windows acceptance: [Windows release acceptance](../windows-release.md). |
| MEDIA-04 | File/folder icons and symlink/readonly emblems. | Completed (implementation) — [Icon refresh checks](#icon-refresh-checks) cover type icons, folder icons, emblems and cache invalidation on explicit refresh and theme changes. | Windows acceptance: [Windows release acceptance](../windows-release.md). Custom per-file icons deferred by request. |
| MEDIA-05 | SVG previews work in grid/list/virtual views. | Completed (implementation) — [SVG preview checks](#svg-preview-checks) cover structural limits, image isolation and virtual grid/list fallbacks. | Windows acceptance: [Windows release acceptance](../windows-release.md). |
| MEDIA-06 | Video previews retain supported behavior. | Completed (implementation) — [Provider video checks](#provider-video-checks) verify icon fallback for provider URLs. Local file cards show bounded still-frame thumbnails for MP4, MOV, WebM, MKV and AVI using FFmpeg 6.1 or later. Native X11 Debian build displayed all five formats. Grid and list tests verify icon fallback and preview reuse. | Windows acceptance: [Windows release acceptance](../windows-release.md). |
| DEV-01 | Bounded discovery, inaccessible mounts, capacity, unmounted drives. | Complete (Linux scope): Devices lists GIO mounts and mountable volumes on Linux and assigned drive letters on Windows. Mounted filesystem paths open in the active tab. | Windows acceptance: [Windows release acceptance](../windows-release.md). |
| DEV-02 | Hotplug, mount/unmount, network connections and reconnect. | Complete (Linux scope): Linux drive, volume and mount signals refresh Devices with debouncing. Verified mount and unmount updates without refocusing the app. Linux offers Eject for supported local mounts and unmounted volumes, including safe drive power-off when GIO advertises it. Renderer checks cover busy errors, refresh and removal of stale listings. Network has Connect and Browse views on Linux. Connect lists mounted shares and supports manual connections, disconnects, saved connections that mount on access. Browse uses GVFS discovery, lists SMB server shares, and opens mounted shares or fills in the Connect form. SMB authentication prompt verified by the user on a real share (2026-12-03). Windows supports SMB connection and disconnect, connected and mapped share listings, saved profiles that connect on access, and background server and share browsing with a manual server field. | Windows acceptance: [Windows release acceptance](../windows-release.md). |
| DEV-03 | Disk-space probes time out, coalesce and recover. | Complete (Linux scope): the sidebar shows available and total space for mounted devices. Probes share pending requests across refreshes, time out after three seconds, and retry on refresh after a 30-second cooldown. Linux requests GIO cancellation on timeout. | Windows acceptance: [Windows release acceptance](../windows-release.md). |
| DEV-04 | Unmounted MTP phones remain mountable and refresh on hotplug. | Complete (Linux scope): GIO enumerates phones and mounts them by identity. Empty mounted Android roots retry while storage becomes available. The user confirmed MTP is working as expected (2026-12-04). | Linux physical-device acceptance closed by sign-off. See [Windows release acceptance](../windows-release.md). |
| FIND-01 | Bounded acknowledged search, filters, virtual results and cancellation. | Complete (Linux scope): recursive filename search works on local paths and native Linux GVFS URLs. It pulls bounded batches into the existing virtual listing and uses the tab-local Find panel with size, modified-date, depth, hidden-file, and cancellation controls. Native Linux verified a nested search result on WebDAV without FUSE. | Windows native acceptance remains open. macOS is deferred. |
| SPECIAL-01 | Recent, Dashboard, Workspace shortcuts and context actions. | Linux Recent reads desktop XBEL history, appends results from network mounts in place after local results, and shares the folder view’s grid/list layout, sort, group and filter controls. Dashboard combines Recent and Workspace entries in the same standard listing and includes Workspace shortcuts rendered in the standard grid or list layout and disk usage charts for Home, File System, and mounted devices. Dashboard Workspace cards share Rename, Remove From Workspace, and Open Location with the sidebar shortcuts. Selected Recent and Dashboard entries support Rename, Cut, and Delete Permanently using their real paths. Extract creates a separate folder beside each archive, including single compressed streams. Compress creates output beside same-folder selections and asks for a destination for mixed-folder selections. Workspace is complete under WORKSPACE-01. | Windows acceptance: [Windows release acceptance](../windows-release.md). |
| WORKSPACE-01 | Workspace placement, drag-add, navigation and reorder. | Complete: collapsible sidebar shortcuts, Add to Workspace, source-preserving drag-add, persistent order, file launch and folder navigation. Native Linux X11 pointer drops preserved both file and folder sources, and native reorder saved the updated order. | Native coverage on other desktop stacks and Electron workspace data migration. |
| SETTINGS-01 | Persist view, theme, columns, location, shortcuts, geometry. | Partial: native Tauri stores view preferences, tabs and Workspace in app config `settings.json` and migrates existing localStorage values when the file is first created. Linux restart verified with legacy storage cleared. File → Settings opens a single reusable tab with default view, icon, column, toolbar, remote folder size and Ctrl+Wheel preferences. Main-window size and position use `window-size.json`. Position is captured on X11 and through the native window API on Windows. | Electron JSON import is tracked separately under SETTINGS-02. Configurable keyboard shortcuts are deferred by request. Windows acceptance: [Windows release acceptance](../windows-release.md). |
| SETTINGS-02 | Automatically import supported Electron settings once during Tauri profile initialization. | Completed (implementation): startup copies supported view preferences, Workspace shortcuts, window size, and saved network profiles from an existing Electron profile. Tauri values take precedence and network passwords are excluded. Older Tauri profiles without an import record also get one migration pass. After initialization, each app uses its own settings. The user accepted the Linux first-run import (2026-12-09). | Windows acceptance: [Windows release acceptance](../windows-release.md). |
| PLATFORM-01 | Development and packaged Linux/Windows essential file flows. | Complete: Linux and Windows implementation and available acceptance are complete. Packaged Linux evidence and release artifacts are recorded here; native Windows runtime checks are owned by [Windows release acceptance](../windows-release.md). | No conversion-plan acceptance work remains for PLATFORM-01. |
| SEC-01 | Untrusted names/status render literally. | Complete (implementation and renderer): audited renderer content and URL sinks. File names, paths, status and errors use text, form values, or non-executable DOM attributes. Preview replies are restricted to bounded image data and the CSP permits bundled and data images only. Renderer checks cover literal content, executable-HTML-sink absence, preview isolation, and blocked inline scripts and blob images. | Native WebKitGTK and WebView2 policy acceptance remains under SEC-03. |
| SEC-02 | Process paths and identifiers are literal arguments. | Completed (implementation): audited desktop, terminal, disk analyzer, and thumbnail launch paths. Call sites use fixed arguments or native file and association APIs. Open With matches bounded IDs against current OS associations. Windows rejects device paths and resolves PowerShell through the system directory API. FFmpeg takes a checked file descriptor and fixed arguments. | Windows acceptance: [Windows release acceptance](../windows-release.md). |
| SEC-03 | Sandboxed UI, narrow bridge, strict navigation/permission policy. | Completed (implementation) — Scoped commands, allowlisted bridge, CSP, navigation and popup restrictions, local path validation, [fixed homepage and password-free profiles](#homepage-and-connection-profile-checks). | [Linux desktop checks passed](#linux-desktop-acceptance). WebView2 remains under [Windows release acceptance](../windows-release.md). |

## Historical Partial Feature Review — 2026-11-13

The first pass reviewed all 16 partial rows and completed FILE-04/STATUS-01. The session pass completed NAV-03 and the previously unstarted NAV-02. The view-preference pass completed VIEW-04 for the supported grid/list/grouped UI. The table records the blockers identified at the time. Use the feature matrix for current status.

| Priority | Rows | Work required to close the remaining feature gaps |
| --- | --- | --- |
| Remaining view actions | VIEW-01 | File actions, column resizing and ordering, and native acceptance. Visible columns, theme and icon sizing are implemented. |
| Platform icons | MEDIA-04 | Native Windows checks for representative file types and emblems. |
| Mutations/transfers | FILE-03, FILE-05, FILE-06 | [FILE-02 closed on 2026-12-13](#copypaste-acceptance). Parent/workspace race protection, metadata/provider/Windows parity, inline rename/view preservation and remaining failure/acceptance cases. Existing native Delete, Copy and Move evidence remains valid. |
| Provider navigation | NAV-01 | Typed URI/provider handling, persistence dependencies and native provider navigation/error acceptance. |
| Settings migration | SETTINGS-01 | Electron migration, window geometry, Windows native and separate native multi-window checks. Local view preferences and session restart evidence are recorded. |
| Release/security acceptance | SEC-03 | Linux/Windows packaged artifacts and essential flows; native navigation/permissions, external links and credential storage. |

FILE-04 covers clipboard intent; STATUS-01 covers renderer listing/status; NAV-02/NAV-03 cover local sessions in the supported single main window. VIEW-04 covers preferences in the current grid/list/grouped views. These UI completions leave transfer, provider, virtual-view and platform implementation/acceptance open.

## Current Implementation Log

### Focused validation coverage

- Renderer checks verify literal filenames in copy conflicts and Properties, and literal error text in file-operation status. The wider SEC-01 review remains open.
- Linux backend tests verify that a simulated stalled disk-space probe times out, cancels its GIO request, and can be followed by a successful local probe. Real stalled remote-provider behavior remains open.
- The Windows WebView2 smoke passed column dragging and restart persistence on 2026-12-13. The opt-in Rust test for cross-volume move dispatch, cancellation, and conflicts still awaits native execution with two writable volumes.

### New Window

- File → New Window opens the active location. Folder and sidebar context menus open the indicated location. New windows cascade from the opener within the display work area where supported.
- Windows keep separate tab sessions and directory subscriptions. Copy, Move, Delete, search, and folder-size work is scoped to its window. Filesystem operation reservations stay shared across windows.
- Added Playwright coverage for menu routing, keyboard activation, and independent tabs and history across reload. Rust tests cover location validation and window-specific cancellation. An isolated native X11 run verified duplicate-folder watcher updates, secondary navigation and reload, preservation of the primary session, and continued updates after closing the primary window. Closing the final window exited cleanly. The run used a disposable profile and disabled WebKit sandboxing. All 132 Playwright tests passed. On Linux, 87 Rust tests passed and one physical MTP test was skipped. Windows x64 application and test code passed a cross-target compile check. The Windows smoke runner covers opening, reload, directory updates after closing the primary window, and exit when the last window closes. The native Windows smoke passed these cases on 2026-12-13.

### Saved network connections

- Network → Connect lists saved profiles after restart. Opening a saved connection uses an existing mounted share when available or starts the native connection flow on demand. Native credential prompts may appear when the share requires authentication. Saved profile settings contain connection addresses and usernames.
- Restored tabs that match a saved network URL or UNC path wait for Connect before accessing the share. Earlier automatic-reconnect preferences are treated as saved connections. Physical MTP mounting continues to use the Devices workflow.
- All 132 Playwright renderer tests passed. Coverage includes imported and legacy profiles, no startup mount, deferred tab restoration, authentication cancellation and retry, and Windows mounted-share reuse. An isolated native X11 run with WebKit sandboxing disabled confirmed that an authenticated loopback WebDAV share received no requests at startup, showed the native password prompt on access, and listed files after authentication. The password was absent from the Tauri settings file. Native Windows credential prompting remains unverified for this flow.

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

- Devices loads at startup and refreshes when the window regains focus. Linux uses the GIO volume monitor, Windows polls the logical-drive mask every 10 seconds and skips repainting an unchanged device list. The sidebar retains distinct devices with the same name, skips duplicate paths, and shows unmounted volumes as disabled rows. No mount operations or protocols were added.
- Native Linux X11 acceptance used the private read-only WebDAV fixture. The mounted share appeared in Devices, and clicking its row opened the real root listing. Physical removable drives, live hotplug, capacity and Windows interaction remain unverified.

### Breadcrumb and location navigation

- **Provider-native Linux browsing (2026-12-02):** supported network URLs fall back to GIO enumeration when the provider has no filesystem path. Folder cards, breadcrumbs, history, Up, and mounted device links retain URI identity. Provider-only browsing is read-only. File opening, mutations and directory watches still require a filesystem path.
- **Verification:** the native bundled Linux X11 app browsed a private WebDAV share with GVFS FUSE disabled. Confirmed an encoded nested folder opened by its card, the breadcrumb displayed its decoded name, Up/Back/Forward reached the expected listings, and unmounting surfaced an unavailable state before returning to a local folder. The renderer regression covers URI navigation and preserving a listing after a failed navigation. The full renderer suite passed 116 of 117 tests, with the same sorting timeout reproduced on the untouched baseline. The Rust suite passed 77 tests with the physical MTP test skipped.
- **Native Linux WebDAV acceptance (2026-11-22):** the bundled X11 app opened a real read-only loopback share mounted through GIO in an isolated D-Bus session. Verified the root and nested listings, Back, Forward and Up, the scoped navigation error after unmounting, retention of the prior listing, and recovery to a local folder. The private mount and fixture server were stopped. Authentication, other protocols, automatic mounting, Wayland and Windows remain unverified.
- The breadcrumb bar and address field share one slot. Clicking its empty area or pressing Ctrl+L opens the address editor. Breadcrumbs route to literal local paths, and Ctrl-click opens a crumb in a new tab. The editor supports local file URLs, the settings shortcut and bounded folder suggestions with arrow, Tab, Enter and Escape handling.
- Failed navigation restores the previous listing, filter, history and selection. Initial load failures still show Retry. Linux network URLs resolve through GIO for already-mounted shares with a filesystem path. The path becomes the tab location, and stale replies are ignored. Native share testing and provider-native location handling remain pending.
- All 72 Playwright renderer tests and 56 Rust tests passed outside the workspace sandbox. Mounted-share routing is covered with mocked IPC.

### Toolbar navigation controls

- Added Up beside Back and Forward. The controls reflect the active tab's history and disable Up when the location is a filesystem root. The toolbar and Alt+Up share the same parent lookup and stale-request guard.

### Main window size and parent navigation

- Saves the main window's normal logical size on clean close. Startup applies the saved size within the configured minimum and the primary display's available area. Linux tracks normal geometry through GTK to avoid stale Tauri resize measurements. Isolated Linux X11 verification covered first launch, a height-only resize, maximized close, exact normal-size restoration and invalid-data fallback.
- **X11 live resize (2026-12-03):** reproduced transient missing titlebar rows during a bottom-edge drag on WebKitGTK 2.52.6. X11 launches select the fallback renderer on WebKitGTK versions before 2.54 unless the user supplies a renderer override. The rebuilt Debian binary kept the sampled titlebar pixels stable throughout repeated bottom-edge drags and passed rounded-corner, maximize, and restore checks under Xvfb/Xfwm.
- **Historical:** The GNOME Wayland titlebar still shows a thin line around the rounded top corner. The user confirmed it persists after the GTK resize-handle change. A nested Wayland test verified bottom-edge drag and saved height, and still showed a faint line above the titlebar.
- **Open in Terminal:** Linux File and context menus open the referenced local folder in the desktop terminal. The launcher uses a fixed executable and literal working directory. Windows opens PowerShell in the referenced folder. Interactive Windows acceptance and macOS launching remain open.
- **Disk Usage Analyzer:** Linux folder, background and sidebar context menus open the referenced folder in Baobab. Windows hides the action in folder, background, and sidebar menus.
- **New Document:** Linux folder-background menus list regular files in Home → Templates. Selecting a template creates a collision-safe copy and adds the document in place with inline rename, matching the Electron workflow. Windows uses the same workflow. The native smoke verified template contents and collision-safe names. macOS creation remains open.
- **Toggle Full Screen:** View uses the native window’s fullscreen toggle, following the Electron menu action.
- Alt+Up uses the existing parent-folder action and its stale-request guard. The shortcut appears in the Go menu and keyboard reference.

### Fixed list widths and sidebar drag refinement

- Restored the original list tracks with a flexible Name column and fixed metadata widths. Previously saved width overrides stay dormant while column resizing is deferred.
- Restored the original 2px sidebar divider. Like Electron, resizing prevents text selection from the start of the drag. Tauri releases the temporary selection restriction on pointer-up or capture loss.
- All 71 Playwright renderer tests passed. The updated checks cover dormant width overrides and selection suppression during the sidebar drag. Native webview interaction remains unverified.

### Sidebar resizing and resize-handle feedback

- The sidebar divider supports pointer and keyboard resizing and saves the width across reloads. Narrow windows temporarily clamp the sidebar to preserve space for the file pane. List column dividers show a blue handle on hover, keyboard focus and during dragging.
- All 71 Playwright renderer tests passed, including the sidebar drag, reload and narrow-window checks and the column hover assertion. Native webview interaction remains unverified.

### List column menu

- Right-click a list header or press Shift+F10 on a focused sort heading to open Show columns. Name is always visible. Changes apply immediately and persist using the existing list-column settings.
- All 131 Playwright renderer tests passed. The column-menu regression verifies mouse and keyboard access, grouped rows, focus return, and persistence after reload. Native webview acceptance remains open.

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

### Sorting and grouping acceptance — 2026-12-02

- **FILE-01 selection acceptance:** the bundled Linux X11 app used real local files in an isolated profile. Shift+Down and pointer drag each selected two files, verified by the Delete confirmation count. In a filtered grouped list, Ctrl+A targeted only the visible file. All confirmations were dismissed and all fixtures remained. All 15 targeted renderer tests passed, including single-tab-stop focus, grouped range selection, additive drag and virtual autoscroll.

- Compared grouping and sorting with the Electron reference. The existing renderer groups visible entries before sorting within each group, and preserves folders-first and dotfiles-last ordering in each sort direction.
- Native Linux X11 verification used the bundled app and an isolated profile. Verified grouped grid and list ordering, sort direction from the Name header, hiding dotfiles, filtering down to one group, all four grouping modes, and restoring layout, sort, grouping and hidden-file settings after restart. The native fixture used real directory entries and checked the saved settings file.
- Corrected the HTTP renderer test fixture to use the app's config IPC contract. The regression verifies Changed and Accessed headers, ordering, and restoration of sort and grouping after reload. All 117 renderer tests passed.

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
- **STATUS-01 implementation:** status text and state panels have polite, atomic live semantics; the content region exposes loading busy state, and progress has an accessible label, description and operation destination/source group. The status popup uses Nautilus-style selection and transfer summaries. Folder loads, selections, routine successes and cancellations appear in a bottom-right popup. The file view has no permanent status strip. All popup messages remain visible until replaced or cleared by the view during review of auto-hide behavior. Errors, partial results and recovery guidance use the shared progress panel’s neutral styling. Starting an operation clears the previous message. Copy/Delete completion or failure from another request, inactive tab or closed tab cannot replace the active view's status; a failed post-copy listing keeps its listing error.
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
- **Affected features:** NAV-01 and SEC-03. Windows runtime and packaged checks are owned by [docs/windows-release.md](../windows-release.md). No navigation or capability checks were removed.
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
- **Remaining gaps:** typed local-path versus URI contract, partial per-entry errors, stale listing suppression, non-UTF-8 filesystem names and GIO behavior remain open. Windows runtime verification is owned by [Windows release acceptance](../windows-release.md).

## Verification Log

### Linux manual acceptance

2026-12-13 — The user closed the five Linux manual acceptance items covering remote SMB, physical MTP, provider metadata and concurrent writes, stalled provider search and previews, and filesystem fault and deletion edge cases. This is an acceptance decision. No new test commands or fixture results were supplied. Prior verification limits below remain historical evidence. Windows release validation, physical power-loss testing and deferred features are unchanged.

### Linux desktop acceptance

2026-12-13, Linux x86_64, Xvfb, WebKitGTK 2.52.6. Built with `npm run build:deb`. The final DEB SHA-256 was `9bd2c1e00ea9a5890bd39d9f535d862cdd9f3a407319e7c39dc4d7be62a9d490`. Run from the repository root with `deb=src-tauri/target/release/bundle/deb/sfm_0.1.3_amd64.deb`. The [desktop harness](../../scripts/test-packaged-desktop.sh) uses separate profiles, display and D-Bus sessions. Each mode exited 0 without skips. Requires xdotool, Python GI with AT-SPI, GTK, GIO, GVfs WebDAV, gnome-keyring, desktop-file-utils and Orca.

- [x] **SEC-03 sandbox** — The initial package showed no seccomp filter and one PID namespace for WebKit content. Linux startup now sets WEBKIT_FORCE_SANDBOX. All four modes verified a nested PID namespace, NoNewPrivs and seccomp filter mode in the running WebKit content process with sandbox overrides unset in the parent.
- [x] **SEC-03 policy** — `bash scripts/test-packaged-desktop.sh policy "$deb"` built a separate DEB with [test-only assertions](../../scripts/test-webkit-policy.js) in a temporary frontend. Verified allowed app info, denied window title command, frame-src violation, blocked popup and refusal to navigate away from the bundled page. This test ran before the speech-only frontend change. The production DEB contains no probe.
- [x] **SEC-03 handoff and credentials** — `bash scripts/test-packaged-desktop.sh security "$deb"` and `bash scripts/test-packaged-desktop.sh prompt "$deb"` passed against the final DEB. A temporary default HTTPS handler received exactly the project URL. A loopback WebDAV server verified a random password supplied through SFM and separately through the native GTK authentication dialog with its default forget option. Settings retained the username and URL. No plaintext token appeared in the test profile or app log, and Secret Service returned no saved items. Remote SMB remains separate.
- [x] **STATUS-01 / HELP-01** — `bash scripts/test-packaged-desktop.sh speech "$deb"` passed on the final DEB. Orca initially missed status text changes. A non-tabbable read-only Linux live region now emits text insertion events. Orca speech output recorded the listing count, selection, clipboard count, progress at 0 percent, copy completion and both Keyboard Shortcuts and About dialogs. The 1,500-file fixture completed before additional percentages were announced. This checks Orca speech output, not audio hardware.
- [x] **Focused regressions** — `cargo test --locked --manifest-path src-tauri/Cargo.toml --bin sfm -- saved_profiles_reject project_homepage navigation_allows provider_addresses` passed four tests. `xvfb-run -a npm run test:renderer -- --grep 'listing counts expire|bridge rejects unsupported|About uses Tauri|loading and unreadable listing'` passed four tests. No skips.

### Packaged Linux transfer interruption

2026-12-13, Linux x86_64, local files. `npm run build:deb` produced SHA-256 `f43642ed3088cbdb9a122162115096c0501deef9398453e242f57e0a117ee1df`. `python3 scripts/test-packaged-interruption.py src-tauri/target/release/bundle/deb/sfm_0.1.3_amd64.deb` passed all four cases with exit 0 and no skips. The [fixture](../../scripts/test-packaged-interruption.py) extracts the DEB with dpkg-deb, launches its release executable under Xvfb and private D-Bus with temporary home and XDG directories, drives the UI with xdotool, and sends SIGKILL after observing filesystem changes. An earlier move retry timed out during dialog automation. The final run allowed two seconds for conflict dialogs.

- [x] **FILE-02** — Copy stopped at 3,624,960 of 67,108,864 bytes staged. No incomplete final file appeared.
- [x] **FILE-05** — Overwrite stopped at 327,680 of 67,108,864 bytes staged. The previous target survived relaunch until fresh approval.
- [x] **FILE-02 / FILE-05** — Merge stopped after one of eight files was published. All eight sources and the published file matched their original hashes. Retry handled the existing child and preserved the destination-only entry.
- [x] **FILE-03** — Move stopped during source cleanup with 512 verified destination files and 500 source files remaining. After relaunch, retry removed the remaining source tree and preserved all 512 destination hashes.

Every case relaunched against the same profile, retried through the UI and compared SHA-256 digests. Retained partial siblings and unrelated data survived unchanged. This covers the DEB payload. Physical power loss, remote providers and [Windows MSI and NSIS](../windows-release.md) remain separate.

### Linux copy termination — 2026-12-13

- [x] `cargo test --locked --manifest-path src-tauri/Cargo.toml --bin sfm -- sigkill_mid_copy sigkill_preserves_sources interrupted_nested_merge` passed three Linux worker tests with no skips. SIGKILL after the first write left a partial temporary sibling, the complete 1 MiB source and the old destination. Fresh recovery and retry processes preserved unrelated bytes and the partial sibling. The approved retry published the complete source. Verification, publication, cleanup and nested conflict tests also passed. See [packaged Linux results](#packaged-linux-transfer-interruption) for the separate GUI run.

### Linux automated checks

2026-12-13, Linux x86_64. All selected cases below passed with zero skips. The ACL and iteration tests are opt-in and were explicitly run. Renderer fixtures and simulated stalls cover automated behavior only. Remote providers, hardware and [Windows](../windows-release.md) have separate gates.

- [x] **FILE-03 / FILE-05** — `cargo test --locked --manifest-path src-tauri/Cargo.toml --bin sfm -- transfer_source_loss planned_move_handles interrupted_nested_merge verified_copy_overwrite move_verifies_tree approved_overwrites` passed six tests. Source disappearance and replacement during copy and planned rename preserved unrelated entries on retry. An identical-byte swap initially passed copy verification. Rechecking device and inode before publication fixed the regression. Late collisions, cancellation, nested retry, overwrite and symlink cases passed.
- [x] **VIEW-01** — `G_DEBUG=fatal-criticals cargo test --locked --manifest-path src-tauri/Cargo.toml --bin sfm -- --include-ignored sparse_provider_metadata lossy_names_are listing_reflects_inherited_acl transfer_source_loss planned_move_handles interrupted_nested_merge` passed six cases including three listing checks. Verified colliding non-UTF-8 display names, sparse GIO FileInfo without content type, and an inherited POSIX ACL denying then restoring owner read access alongside a readable entry. The ACL fixture requires setfacl and a non-root account. Named-user access under a separate login was outside this fixture.
- [x] **VIEW-01** — `bash scripts/test-listing-fault.sh src-tauri/target/debug/deps/sfm-0a4115e7931917b7` ran one test using the test executable printed by Cargo above. Use the current build hash on rerun. strace confirmed EIO on the second getdents64 call. The listing reported one failure and retained readable entries.
- [x] **DEV-01 / DEV-03** — `dbus-run-session -- cargo test --locked --manifest-path src-tauri/Cargo.toml --bin sfm -- stalled_discovery inaccessible_mount stalled_disk_space` passed three tests. Simulated delayed replies timed out, the abandoned receiver rejected a late response, and subsequent GIO discovery and capacity queries succeeded. An absent mount path failed independently. The timeout bounds the caller's wait, not the OS operation.
- [x] **VIEW-03 / DEV-03** — `xvfb-run -a npm run test:renderer -- --grep 'virtual directory benchmark|large grouped .* views preserve|disk-space probes coalesce'` passed five Playwright cases. A 10,001-entry fixture preserved selection and focus across unmounted rows in both directions. One grid run took 228 ms to first click and 54 ms for range selection with 61 cards mounted. List took 178 ms and 38 ms with 27 mounted. These are observations, not timing thresholds. Grouped views and simulated device removal, coalescing, cooldown and retry passed.

### Linux display backend — 2026-12-13

- [x] Direct launch under Linux Xvfb. `cargo build --manifest-path src-tauri/Cargo.toml --bin sfm` and `bash scripts/test-x11-launch.sh` passed. With inherited `GDK_BACKEND=wayland`, xdotool found a visible X11 window owned by the SFM process. No skips. This run did not exercise a live XWayland compositor.

### Drag and drop checks

FILE-07, Linux, 2026-12-13.

- [x] `xvfb-run -a npm run test:renderer -- --grep "drag|drop|card tooltips" --reporter=dot` passed 20 cases.
- [x] Coverage includes internal drag targets, card tooltips, external-style drops and drag feedback with mocked IPC.
- [x] Existing native Linux evidence covers incoming and outgoing GTK drops, source preservation and source-preserving Workspace drops.
- [ ] Windows runtime acceptance is owned by [Windows release acceptance](../windows-release.md).

### Terminal and Disk Usage Analyzer checks

TOOLS-01, Linux, 2026-12-13.

- [x] `xvfb-run -a npm run test:renderer -- --grep "Open in Terminal|Disk Usage Analyzer|Windows hides Disk Usage Analyzer" --reporter=dot` passed 3 cases.
- [x] Playwright confirmed Terminal uses the current directory and right-clicked folder and that Baobab uses the same target rules.
- [x] The Windows renderer fixture confirmed that Disk Usage Analyzer is absent from folder, background and sidebar menus.
- [x] Linux host discovery found `xdg-terminal-exec`, GNOME Terminal, `x-terminal-emulator`, Xterm and Baobab executables.
- [ ] Interactive Windows launch: [Windows release acceptance](../windows-release.md).
- [ ] macOS terminal and Disk Usage Analyzer integration remains future platform work.

### Archive cancellation and publication checks

FILE-09, Linux development host, 2026-12-13.

- [x] `cargo test --locked --manifest-path src-tauri/Cargo.toml archive_worker::tests` reran on 2026-12-13: 12 passed, 0 failed, 1 ignored (requires `SFM_SMB_TEST_DIR`).
- [x] `cargo test --locked --manifest-path src-tauri/Cargo.toml -- archive_worker::tests --skip mounted_smb` passed 12 local tests. Independent USTAR and TAR.XZ fixtures with uppercase extensions and a nested file extracted successfully. Cancellation at finalization and a competing file created before publication left the original archive, existing extraction folder and competing data untouched. Both cases removed staging output.
- [x] `SFM_SMB_TEST_DIR=/mnt/share cargo test --locked --manifest-path src-tauri/Cargo.toml -- mounted_smb_extracts_tar_gz_without_replacing_existing_output --ignored --nocapture` passed on CIFS. The isolated fixture extracted 80 files in 4.82 seconds, compressed ZIP in 0.38 seconds and preserved another writer's ZIP destination.
- [x] `xvfb-run -a npm run test:renderer -- --grep "archive actions|Windows ZIP compression"` passed two renderer cases.
- [x] `cargo check --locked --tests --manifest-path src-tauri/Cargo.toml --target x86_64-pc-windows-msvc` passed with the GNU compiler warning. A standalone Linux `rustc --test` harness using the Windows CheckedRead implementation and its test passed. Cancellation stopped io::copy without consuming further input.
- Windows archive runtime acceptance is owned by [Windows release acceptance](../windows-release.md).

### Provider watch checks

FILE-08, Linux development host, 2026-12-13.

- [x] `xvfb-run -a npm run test:renderer -- --grep "provider watches|directory watches|watch|Recent|Dashboard" --reporter=dot` reran on 2026-12-13: 7 passed.
- [x] `xvfb-run -a npm run test:renderer -- --grep "directory watches|provider watches|partial results|provider URI"` passed six tests. Simulated WebDAV and SMB listings used two tabs on one provider folder and a separate local tab. A single change triggered one shared read. Three rapid notifications triggered one read and one follow-up. Creates, renames and deletes left one card per file, preserved independent selections and left the local folder unchanged. Interrupted enumeration retained missing entries until the next complete listing. The local watch test also discarded a late reply after navigation.
- [x] `cargo test --locked --manifest-path src-tauri/Cargo.toml -- directory_watch::tests` passed one native Linux GIO test with offline WebDAV URIs. Same-folder rename pairs preserved escaped spaces and a literal #. Missing destinations and moves to another folder produced no pair.

When a watcher supplies both names, selection and focus can follow a rename. The ten-second SMB polling fallback has no rename pair. A complete poll removes the old path and adds the new one, so the old selection clears. Changes between polls can go unseen. Live provider coverage beyond the previously tested shares remains open.

### Homepage and connection profile checks

SEC-03, Linux development host, 2026-12-13.

The About command opens only the fixed HTTPS project homepage in the system browser. Saved profiles contain a provider URL and reconnect flag. A username is permitted. Passwords are passed separately for the connection attempt. SFM requests no password saving for supplied GIO credentials and temporary Windows connections. Existing invalid profile entries are removed from Tauri settings on read.

- [x] `cargo test --locked --manifest-path src-tauri/Cargo.toml -- config::tests electron_network_import provider_addresses project_homepage navigation_allows development_origin` passed eight tests. Checked the homepage against About, trusted navigation, import, profile round-trip, rejection of unsafe saves and cleanup of password-bearing entries in existing maps and lists.
- [x] `xvfb-run -a npm run test:renderer -- --grep "Network|reconnects saved|About uses|CSP|bridge"` passed six tests. Checked embedded password rejection, password field clearing after failed and successful submissions, stored profile contents, reconnect and browser launch failure handling.
- [x] `cargo check --locked --tests --manifest-path src-tauri/Cargo.toml --target x86_64-pc-windows-msvc` passed with the GNU compiler warning.
- [x] [Linux desktop acceptance](#linux-desktop-acceptance) covers WebKitGTK, default HTTPS handoff and GTK authentication.

### Provider video checks

MEDIA-06, Linux, 2026-12-13.

- [x] `xvfb-run -a npm run test:renderer -- --grep "provider URI|provider video|video thumbnails|file types and emblems|virtual grid and list retain"` passed six cases. A simulated WebDAV listing used video icons for MP4, MOV, WebM, MKV and AVI with absent or generic MIME data and for an extensionless video with explicit MIME data. A text file named Notes.mp4 retained its text icon. Selection and emblems survived grid/list changes without a provider thumbnail request.
- [x] `cargo test --locked --manifest-path src-tauri/Cargo.toml -- video_preview_scales_a_frame_and_rejects_invalid_input` passed one Linux test. Confirmed `/usr/bin/ffmpeg -hide_banner -protocols` lists `fd`, so the local frame and invalid-input checks ran.
- Live provider and native Windows codec acceptance remain separate from the simulated listing.

### SVG preview checks

MEDIA-05, Linux, 2026-12-13.

- [x] `cargo test --locked --manifest-path src-tauri/Cargo.toml -- image_preview preview_worker` passed seven tests. Within the existing 1 MiB limit, UTF-8 SVGs may contain up to 4,096 elements, 64 nesting levels including the root, 256 use elements and 64 filter primitives. Tests cover boundaries, mismatched tags and document types. These limits bound input complexity. Actual rendering cost varies with geometry and effects.
- [x] `xvfb-run -a npm run test:renderer -- --grep "SVG|preview|thumbnail"` passed eight tests. A 512-rectangle SVG rendered as an image in both virtual views. No external request or script marker appeared. Malformed and oversized previews retained fallback icons.
- [x] `cargo check --locked --tests --manifest-path src-tauri/Cargo.toml --target x86_64-pc-windows-msvc` passed with the GNU compiler warning. `node --check scripts/windows-smoke.cjs` passed.
- Windows SVG preview runtime acceptance is owned by [Windows release acceptance](../windows-release.md).

### Icon refresh checks

MEDIA-04, Linux, 2026-12-13.

- [x] `cargo test --locked --manifest-path src-tauri/Cargo.toml -- icon_manager` passed four tests for MIME validation, extension lookup, request limits and special folders.
- [x] `xvfb-run -a npm run test:renderer -- --grep "icons|icon theme|file types and emblems|preview|thumbnail"` passed 14 tests. The Windows Shell renderer fixture reproduced a stale association icon before the fix. F5 now requests one new icon per shared extension and clears outdated symlink and read-only emblems and accessible labels. Switching views retains the refreshed icon.
- Windows Shell rendering acceptance is owned by [Windows release acceptance](../windows-release.md).

### Raster fallback checks

MEDIA-03, Linux development build, 2026-12-13.

- [x] `cargo test --locked --manifest-path src-tauri/Cargo.toml -- image_preview preview_cache preview_worker` passed eight tests. Raster inputs are limited to 16 MiB, 32,768 pixels per axis and 67,108,864 pixels total before decoding. Tests cover dimension boundaries, oversized ICO content and rejected files leaving no cache entries.
- [x] The development worker returned PNG thumbnails for 64 × 32 PNG, JPEG, BMP, GIF, WebP and ICO fixtures and empty replies for copies truncated to 12 bytes.
- [x] `xvfb-run -a npm run test:renderer -- --grep "preview|thumbnail|large grids virtualize"` passed nine tests. Virtual list and grid views retained fallback icons, emblems and selection after failed previews.
- [x] `cargo check --locked --tests --manifest-path src-tauri/Cargo.toml --target x86_64-pc-windows-msvc` passed with a GNU compiler warning. Native Windows Shell providers require a Windows run.

### Preview checks

MEDIA-01 and MEDIA-02, Linux development build, 2026-12-13.

- [x] `cargo test --locked --manifest-path src-tauri/Cargo.toml -- preview_ image_preview` passed six tests. Same-size PNG edits with identical modification times invalidated the thumbnail. Corrupt cache entries were rebuilt. A stalled child process terminated on timeout, cancellation and window cleanup.
- [x] Three isolated `sfm --sfm-preview-worker` launches decoded a PNG, reused its disk entry without a rewrite and rejected invalid replacement bytes. The source filename included a newline.
- [x] `xvfb-run -a npm run test:renderer -- --grep "preview|thumbnail|large grids virtualize"` passed eight cases. A 5,000-entry virtual folder exercised repeated scroll jumps with delayed replies. Tests checked four concurrent requests, at most 128 queued requests, no stale thumbnails and cancellation on navigation.
- [x] [XWayland benchmark](../../benchmark/readme.md#media-preview-benchmark) measured CPU and process-group memory before and after the change. Repeated scrolling used less CPU and more memory.
- Windows cross-compilation and installed-package preview checks are owned by [Windows release acceptance](../windows-release.md).

The disk cache uses 1,024 replaceable slots under the user cache directory in `sfm/thumbnails-v1`. Cache hits still read and hash the source bytes. Replacing a slot evicts the previous thumbnail. Deleting a source does not immediately erase its cached thumbnail. The directory can be cleared while SFM is closed.

### Deletion and Properties checks

FILE-06 and FILE-10, 2026-12-13. Implementation and Linux checks are complete for the cases below.

- [x] **Linux workers** — `cargo test --locked --manifest-path src-tauri/Cargo.toml -- delete_worker::tests properties_count_direct_entries folder_size_counts concurrent_folder_creation libfs::tests::rename_ concurrent_renames` passed 22 tests. These include replacement races, refusal to cross into the proc mount, cancellation, no-replace rename, folder counts, size and executable permissions.
- [x] **Isolated fixtures** — Ran the ignored `permanent_delete_on_exhausted_tmpfs` with `SFM_TEST_TMPFS` on a private 128 KiB tmpfs with 32 inodes. Block and inode exhaustion both passed. Ran `system_trash_undo_respects_collisions_and_retries` separately under private D-Bus and a temporary home. The occupied file survived, the folder restored and retry succeeded.
- [x] **Renderer** — `xvfb-run -a npm run test:renderer -- --grep "delete|Trash|Recycle Bin|permission|Open With|Properties|rename|New Folder|folder size" --reporter=dot` passed 25 cases covering focus and selection after partial failure or cancellation, keeping focus in the filter, denied and successful access refresh, and Open With routing. IPC was mocked.
- Windows runtime deletion and ACL checks are owned by [Windows release acceptance](../windows-release.md).

### Conflict acceptance

FILE-05 targeted verification on Linux, 2026-12-13. The development worker and renderer checks passed.

- [x] **Replacement space** — `oversized_replacement_stops_before_publishing_earlier_files` used a sparse incoming file larger than free space. Copy and Move rejected the approved batch before publishing its first file. Both sources and the original destination survived. Copy can publish unrelated files during initial conflict discovery.
- [x] **Interrupted nested merge** — `interrupted_nested_merge_requires_fresh_approval_on_retry` killed the worker after the first of two replacements. For Copy and Move, recovery preserved the published file and the untouched original. A concurrent edit invalidated retry approval. Both sources survived until a fresh decision. The approved retry preserved the destination-only child.
- [x] **Worker checks** — `cargo test --locked --manifest-path src-tauri/Cargo.toml -- overwrite conflict interrupted_replacement merge oversized_replacement sigkill_` passed 21 tests with no skips.
- [x] **Conflict dialogs** — `xvfb-run -a npm run test:renderer -- --grep "merge|conflict|overwrite" --reporter=dot` passed 7 Playwright cases with mocked IPC, including separate approval for matching files.

### Move acceptance

FILE-03 automated results on Linux, 2026-12-13. The worker run used `cargo test --locked --manifest-path src-tauri/Cargo.toml -- planned_move move_cancel conflicting_move cleanup_cancellation sigkill_` and passed 15 tests. The renderer run used `xvfb-run -a npm run test:renderer -- --grep "move updates|move conflict|cancelled move|partial move cleanup"` and passed 7 Playwright tests with mocked IPC.

- [x] **Conflict and cancellation** — `planned_move_handles_late_collision_and_cancellation` and `conflicting_move_waits_for_the_complete_selection` cover late conflicts and deferred selections. Renderer tests verified conflict choices and retry after cancellation.
- [x] **Rename and verified fallback** — `planned_move_renames_tree_and_sparse_file_without_copying` checked identity preservation. `planned_move_verifies_mixed_filesystems_before_cleanup` exercised separate temporary and shared-memory filesystems. `move_checks_all_selected_sources_before_removing_any` checked batch safety.
- [x] **Interrupted Linux worker** — `sigkill_preserves_sources_until_verified_publication` forced termination at file verification, destination publication and source cleanup. `sigkill_after_isolation_recovers_nested_move_and_delete_entries` checked recovery after isolation.
- [x] **Partial cleanup and view state** — `cleanup_cancellation_or_late_changes_retain_remaining_sources_and_destination` checked retained data. Renderer tests verified both folder views, completed Cut entries and suppression of unsafe retries.
- [x] **Mounted Linux CIFS** — The separate fixture passed moves to and from the share with `SFM_SMB_TEST_DIR=/mnt/share cargo test --locked --manifest-path src-tauri/Cargo.toml mounted_smb_copy_and_move -- --ignored`.
- [x] **Linux manual acceptance** — Physical MTP, provider metadata parity and additional filesystem faults closed by [user sign-off](#linux-manual-acceptance). [Packaged Linux interruption passed](#packaged-linux-transfer-interruption).

### Copy/Paste acceptance

**FILE-02 closed on 2026-12-13 for source retention, byte fidelity and destination cards.** Copying a folder creates it in place. Each regular file is verified before publication on local Linux filesystems. A cancelled folder copy can leave completed files in the destination.

- **Linux worker checks at `ece90ee`** — 39 passed. Coverage includes recursive copies, symlink preservation, same-folder naming, cancellation and insufficient space. Of three opt-in tests, the mounted CIFS transfer test passed separately. The two physical MTP tests were skipped.
- **Renderer checks at `ece90ee`** — 19 Playwright tests matching `copy|paste|transfer` passed with mocked IPC. Same-folder paste displayed the original and one new card, retained the original card object and required no second directory listing.
- **Prior native evidence** — The Linux X11 run on 2026-11-11 verified source and destination bytes and showed the copied cards for same-folder and cross-folder pastes. That run predates per-file publication.
- **Follow-up** — Move cleanup and conflict handling remain under FILE-03 and FILE-05.

### Linux SMB archive publication

- New outputs on mounted CIFS and SMB3 shares publish directly from the archive workspace with an atomic no-replace rename. Existing archive overwrites continue through journaled replacement. The UI shows “Finalizing on SMB…” during publication.
- The live 83,249-byte TAR.GZ fixture with 80 members took 38.8 seconds after the change, down from 43.9 seconds. The directory rename still took 35.3 seconds. Before the publication pause, standalone no-replace probes with 80 files took 6.9 and 9.1 seconds. Compressing the same input into a new ZIP took 0.25 seconds, and the test verified that an output created during finalization was preserved.
- On `/mnt/share/tmp`, the 80-file standalone no-replace rename took 35.1 seconds immediately after syncing. With a two-second pause it took 0.1 seconds, or 2.1 seconds including the pause. New SMB extraction folders now wait two seconds with cancellation checks before atomic publication. Two live extractions took 5.0 and 7.6 seconds, each with about 0.2 seconds in the final rename, compared with 39.2 seconds total and 34.4 seconds in rename before the pause. CIFS client or server timing remains unverified outside this share.


### User acceptance — 2026-12-09

The remaining validation is deferred for this pass. The open feature rows and verification notes retain the outstanding cases for a future pass.

- [x] Linux DEB, RPM, and AppImage packages.
- [x] Linux first-run settings import, native column controls, and authenticated SMB workflow.
- [x] Linux desktop smoke on GNOME Wayland accepted by the user. The check covered packaged launch from the desktop menu, resize, maximize and restore, and drag-out to another app.
- [x] Window-to-window file and folder drag accepted by the user. Linux GTK accepts SFM windows as recipients. Isolated X11 checks copied a file and nested folder and preserved their sources. The user also confirmed incoming drag from another app.

### Linux release bundles

- The x86-64 Linux build produces DEB, RPM, and AppImage artifacts. The main Linux package workflow checks that all three exist.
- [x] **2026-12-13:** `npm run build:linux` passed and produced `sfm_0.1.3_amd64.deb`, `sfm-0.1.3-1.x86_64.rpm`, and `sfm_0.1.3_amd64.AppImage`.
- [x] **2026-12-13:** Linux Move worker checks passed 9 tests; conflict/replacement checks passed 21 tests; deletion worker checks passed 15 tests with 1 ignored tmpfs fixture; focused renderer checks passed 29 tests covering Move, deletion, Trash, permissions, Open With, Properties, rename, and New Folder.
- The final DEB and RPM payloads and the AppImage in extract-and-run mode launched under isolated Xvfb profiles, displayed the test folder, and copied a fixture byte-for-byte while preserving its source. The user separately accepted the packaged formats and the Linux Wayland desktop smoke.
- Local conflict validation passed 100 Rust tests, 138 renderer tests, and the opt-in mounted SMB transfer fixture.

### File-operation acceptance cases

- Directory conflict tests verify that Linux Copy and Move preserve both trees before confirmation, then retain the original nested tree and destination-only files in the recovery backup after whole-directory replacement. The renderer test verifies Keep on a folder conflict.
- The 2026-12-09 Linux run passed 50 worker cases, including SIGKILL/restart recovery, and 32 focused renderer cases. Both mounted-share cases passed under `/mnt/share/tmp`. The physical MTP case remains opt-in.
- On Linux, run the Rust worker tests for local operations, overlap and cancellation, and process-kill/restart recovery. Run the opt-in mounted-share cases with `SFM_SMB_TEST_DIR=/mnt/share/tmp cargo test --manifest-path src-tauri/Cargo.toml --locked mounted_smb -- --ignored --test-threads=1`. The share fixture checks copied and moved bytes, cancellation without a partial destination, collision-safe rename, and Delete.

- **SETTINGS-02 historical prompt-based flow (2026-12-02):** separate native Linux profiles verified confirmation and decline. Acceptance retained unrelated Tauri settings and persisted imported view settings, Workspace paths and window dimensions. Decline preserved the current settings, and neither profile was prompted again on restart. Source Electron fixture files matched their original checksums. The current automatic flow has Rust coverage for a one-time import and unchanged source files, and a mocked renderer regression for startup without a prompt.

- **FILE-10 Properties tab (2026-12-02):** the Linux X11 bundled app showed local folder counts, size and permissions in a separate tab. The file executable control changed a test file from `0640` to `0751` and back. The Rust regression checks immediate child counts and rejects permission changes to directories and symlinks. The renderer test checks one card per selected item, tab switching, and failure feedback from the permission toggle.
- **FILE-10 folder-size cancellation:** the native Linux X11 app showed cancellation during a real folder scan with a temporary syscall delay. A separate native run verified the calculated size and opening the GTK chooser from Properties. The renderer regression covers recalculation and ignoring late cancelled replies. All 120 renderer tests passed. Cancellation is cooperative and is checked between filesystem operations.

| Date | Check | Result | Limits |
| --- | --- | --- | --- |
| 2026-11-10 | `cargo check --tests` from `src-tauri` | Passed | Compile-only; tests were not run. Linux host only. |
| 2026-11-10 | `cargo fmt --check` from `src-tauri` | Passed | Formatting gate only. |
| 2026-11-10 | `node --check frontend/renderer/tauri-app.js` | Passed | Syntax only; no UI behavior automation run. |
| 2026-11-10 | Partial-listing implementation checks | Passed: `cargo check --tests`, `cargo fmt --check`, frontend `node --check` | Compile/syntax only; tests and UI behavior were not executed. |
| 2026-11-10 | Tauri CLI `dev --help` / CLI version | Passed: CLI 2.12.4 | Dispatch verified; not a feature acceptance check. |
| 2026-11-10 | Earlier `tauri dev` launch | Rust binary built and ran; GTK emitted a Wayland D-Bus warning. | No manual UI or feature verification recorded. |

### Help dialogs — 2026-11-14

- **Native Linux acceptance (2026-12-02):** the bundled X11 app displayed both dialogs and real package metadata. Keyboard input exercised Tab, Shift+Tab, Escape, and reopening Help with Enter. The temporary default HTTPS handler received the expected Project Homepage URL. Orca received accessibility focus and role events for the shortcut dialog, Close button and Homepage link. Its speech log contained key echoes, so spoken dialog announcements remain unverified.

- **Implemented:** Help > About and Keyboard Shortcuts now open native HTML modal dialogs in the Tauri renderer. About uses a caller-validated, bridge-allowlisted `app_info` command for package name/version/description, renders metadata literally, identifies Tauri and handles unavailable metadata. The shortcut reference lists implemented commands; unported Find/Extract and unverified Reload shortcuts were removed. The project URL is plain text until external-link launch is implemented.
- **Keyboard/accessibility:** Enter/Space open the menu and Help actions, Close/Escape dismiss the modal, Tab/Shift+Tab stay in the panel, focus returns to Help, and file/navigation shortcuts are blocked while the modal is open. Native modal behavior makes background controls inert. Existing styling is preserved.
- **Automated evidence:** Rust compile and formatting checks passed. The 54 existing mocked renderer tests passed; two new Help regressions pass after correcting Tab focus wrapping. Coverage includes literal package metadata, unavailable version information, repeated opening/closing, focus restoration and file-shortcut isolation. A browser preview at the 760×520 minimum window size was inspected for layout.
- **Follow-up:** [Orca speech output verified on Linux](#linux-desktop-acceptance).

### Image and SVG previews — 2026-11-14

- **Implemented:** local PNG, JPEG, GIF, BMP, WebP and PNG-backed ICO files render as Linux thumbnails up to 256px, preserving aspect ratio and embedded orientation. `common/image_preview.rs` performs reads/decoding in blocking command workers, with four global permits. Input is limited to regular files, 16 MiB raster/1 MiB SVG; nonblocking opens reject FIFOs without waiting. Raster signatures prevent SVG disguised as a raster from reaching the native decoder. PNG-backed ICO frames have an explicit fallback when the system lacks an ICO loader. Unsupported ICO variants keep their icon.
- **SVG:** bounded file bytes become base64 image URLs and are used only in `img` elements, never inline markup/native SVG decoding. SVG markup is not executed as application HTML. Browser checks verify script/event handlers do not run and external references do not issue network requests. Native Linux WebKit rendering and malformed fallback were visually checked; hostile/complex SVG resource behavior remains unverified.
- **Renderer:** observes the viewport plus a 100px margin, deduplicates preview requests, limits active loading to four and queued work to 128, skips detached queued targets and ignores stale replies. A 128-entry/12 MiB LRU stores thumbnail data. Cache keys include a fresh listing generation so refresh retries failures and same-size/same-timestamp edits; rerender/filter/group/list changes reuse the same entry cache. Generic icons remain until image load succeeds, preserving selection, keyboard actions and symlink/readonly emblems.
- **Security integration:** `image_preview` is caller/path validated, bridge allowlisted, registered in the build command manifest and permitted only to the main window. Also corrected the preceding Help task's missing `app_info` manifest/capability registration.
- **Automated evidence:** all 58 mocked renderer regressions and 54 Rust tests passed. The expanded raster/ICO test passed after the ICO fallback change. Checks cover literal filenames, grid/list/group/filter rendering, corruption, unsupported URL replies, SVG script/network isolation, refresh invalidation, four-request concurrency, offscreen loading and navigation with pending replies. Rust tests cover thumbnail dimensions/aspect ratio, size limits, missing/nonregular files, FIFO handling, disguised SVG, corruption, PNG-backed ICO and global permits. Formatting, JS syntax and the bundled-assets native debug build passed.
- **Native Linux evidence:** an isolated Xvfb/X11 Tauri window displayed PNG/JPEG/GIF/BMP/WebP/ICO/SVG fixtures in grid, list and grouped list. Screenshot color assertions and inspected images confirmed all seven formats, with broken PNG/SVG retaining generic icons. Disposable profiles, fixtures, screenshots, JSON counts and logs are in `.cache/native-previews-2026-11-14/case-vchzgyb1/` with the harness one directory above. WebKit sandboxing was disabled for this isolated run; this is not sandbox-policy or Wayland acceptance.
- **Remaining gaps:** Active native reads/decodes cannot yet be cancelled or forcibly timed out; SVG decoding remains delegated to the webview. Cache is memory-only and byte budget counts encoded data, not browser/native decoder allocations. GIF thumbnails are static. Virtual views, persistent cache, exhaustive formats and decoder resource isolation remain open. MEDIA-01/02/03/05 stay partial.

## Next Work

### File operations after the direct-transfer merge — 2026-12-13

See the [current workflow](../file-operations-workflow.md) and [transfer and merge rules](../direct-transfers-and-merge.md). The matrix tracks outstanding acceptance separately from earlier test results.

- **FILE-02 and FILE-03 — Space.** Eligible Linux rename-only moves skip the copy space check. For known sizes, Linux estimates peak usage in transfer order, including the incoming replacement while the old file still exists. Both platforms check individual files before writing, including nested merges. Checks do not reserve space. Archive extraction still checks known member sizes and publication checks staged output size.
- **FILE-03 and FILE-04 — Partial results.** A failed rename after earlier successes leaves unprocessed sources in place. Copy-based moves retain sources if verification fails or cancellation occurs before cleanup. Completed roots leave the Cut clipboard, untouched roots remain retryable and partially cleaned roots require review.
- **FILE-05 — Merge.** Skipping a nested item during a move retains the entire source batch for review. A failed or cancelled copy can leave published files and partial folders. A crash can leave a temporary sibling. Test retries with existing destination children and changed file versions.
- **FILE-06 — Removal.** Permanent Delete needs no new workspace or journal. Linux Move cleanup can still isolate entries. The isolated Linux Trash test passed restoration of a nested folder, preservation of a conflicting file and retry after the name became available.

- [x] Review Cut, Copy, and Move end to end (FILE-02 through FILE-05 and FILE-07). Findings and acceptance gaps are recorded below.

NAV-02/NAV-03 session restoration is complete for the supported local single-window UI. VIEW-04 preferences are complete for current grid/list/grouped views. Grouped and ungrouped grid and list views virtualize and support keyboard selection across unmounted rows (VIEW-03, FILE-01). List column controls have renderer coverage and user-confirmed native Linux acceptance. The following hardening notes predate [Linux sign-off](#linux-manual-acceptance).

1. [x] Extend filesystem fault coverage beyond the [packaged Linux interruption checks](#packaged-linux-transfer-interruption).
2. [x] Test remote providers and concurrent writes.
3. [x] Exercise in-place deletion on a full filesystem and across mount boundaries. Verify that cancellation and partial removal leave the correct selection.
4. Define typed local-path versus URI contracts, structured errors, bounded cancellation and external-link handling; validate native security behavior.
   - Folder listing, completion, properties, search reads, folder creation, and rename use a shared filesystem error shape with a code, operation, path, and message. Listings report which write and transfer operations SFM offers for the location. Timed-out reads surface in the status area. A stalled write reports that it is still waiting and keeps its operation reservation until it finishes.
5. Extend isolated local-filesystem coverage for non-UTF-8 paths, actual iteration failures, source identity races and platform-specific rename support; spike GIO/GLib provider APIs.
   - Linux archive compression now converts non-UTF-8 source and child names to safe lossy archive names instead of panicking on `to_str().unwrap()`. A Rust regression covers a byte-invalid filename. See [Linux automated checks](#linux-automated-checks) for listing and transfer coverage. Recovery identity and live provider iteration remain separate checks.
   - Linux Delete now reads the filesystem type after the mountinfo separator (optional fields shift its position) and avoids local-only UID/mode and `flock` assumptions for CIFS/SMB and supported providers. Linux Copy/Move skip local Unix permission, timestamp and user-xattr writes on network destinations. Move source verification ignores unstable server timestamps while still checking entry identity, size, names and file bytes. The opt-in `SFM_SMB_TEST_DIR` integration test exercises Copy, Move to SMB, Move from SMB, and Delete; it passed against the mounted CIFS share. Other providers remain unverified.

### Historical acceptance for staged transfers and deletion

These results cover the earlier workspace implementation. They do not establish recovery for direct copies, rename-first moves or in-place permanent deletion.

1. [x] Parent/workspace identity protection and worker-level transfer recovery accepted. Linux graphical-app termination evidence is recorded below. Packaged termination and filesystem-fault testing remain open.
   - Linux recovery anchors reads and restores to opened directories, records workspace identity in new journals, and retains files when a replaced parent or workspace is detected. Older journals remain readable.
   - Active Linux staged transfers now write and publish through opened parent and workspace handles. A detected parent or workspace replacement stops publication or cleanup and retains staged data. A regression exercises both replacements during copy.
   - Copy and Move report bytes written against a bounded size estimate. Up to four independent Copy, Move, and Delete jobs can run together with their own progress and cancellation. Native path reservations allow shared reads and reject overlapping writes, including directory aliases. Transfers reserve source and target items. Transfers to the same destination directory still share its staging lock, and Delete can remove unaffected sibling items. Paste submissions that overlap a running job wait for the reservation to clear.
   - Keep active workspaces out of recovery and cleanup. Preserve retained originals until the user explicitly cleans them up. Automated tests cover simultaneous copies, cancelling one while the other finishes, and overlapping paths. Linux graphical SIGKILL/relaunch passed for two uncommitted copies. Both retries succeeded independently with matching SHA-256 checksums, and no incomplete final names appeared. Unjournaled staging remained on disk after relaunch.
   - Linux graphical overwrite recovery passed with a temporary syscall delay. SIGKILL interrupted the app after the original was journaled and moved aside, before the replacement was published. On relaunch, a retry restored the original bytes before showing the conflict again. Filesystem-fault acceptance remains open.
   - Acceptance scope: worker-level recovery is complete: Rust copy/Delete/Move recovery suites, repeatable fresh-process SIGKILL regressions, overwrite rollback, parent/workspace identity checks, cancellation, and concurrent transfers pass. Linux graphical-app kill/relaunch passed for the cases above. Filesystem-fault injection and packaged native termination remain unverified.
2. [x] Linux Move recovery and cleanup accepted within the staged Move scope. Destination versions and source bytes are verified, destination/source changes retain the source, and partial cleanup prevents replacement or unsafe retry. Directory merge remains a separate FILE-02/FILE-03 parity gap.
   - Linux X11 previously verified title-bar close during Move cleanup. The native check used a disposable profile and isolated Xvfb session. Linux has no transaction spanning the two filesystems. Concurrent writes through existing handles or changes to the destination after verification remain possible.
   - Acceptance scope: Rust regressions cover destination changes, source/destination verification, partial cleanup, cancellation, overwrite recovery, and repeat fresh-process Move recovery. Linux X11 titlebar-close evidence is recorded. Same-device rename optimization, directory merge, concurrent provider writes, and filesystem-fault acceptance remain separate follow-ups.
3. [x] Linux Delete and Move isolation/recovery accepted within local and handled-workspace scope. Cleanup renames each verified entry into an owner-only workspace, verifies the isolated inode, and rolls back with no-replace behavior on failure. Occupied original names retain the entry with a review path. Active workspaces are hidden, startup recovery verifies identities, and nested SIGKILL cases recover clear or occupied originals. Workspace folders from older builds remain manual-review cases. Native mount-boundary and provider checks remain open.
   - Delete recovery journal writers now reserve a unique, exclusive, mode-0600 temporary file instead of reusing a fixed name. An interrupted writer cannot block a later retry with an existing temp file. The Rust regression verifies two retained temp files receive distinct names.

### Historical Cut, Copy, and Move review — 2026-12-02

- **FILE-02 metadata:** the shared Linux staging worker preserves regular-file and directory modification times and Unix permissions, and copies supported `user.*` extended attributes on a best-effort basis, matching the normal Nautilus/GIO copy policy for these attributes. Directory modes are applied after verification. On a publish conflict, private staging regains its original permissions before cleanup. Tests cover exact timestamps, read-only modes, binary extended attributes, source retention, symlinks and conflict cleanup. GVFS destinations retain their existing metadata behavior. Ownership and access times are outside ordinary Copy parity. ACLs and provider metadata remain separate compatibility gaps.

- **Clipboard and drag:** Copy replaces Cut intent. Move consumes completed items, preserves retry intent for untouched sources, and removes partially cleaned roots from the Cut clipboard. Paste and internal/incoming drops reach the shared transfer worker. Review native drag-out and cross-app clipboard behavior separately. Acceptance should cover dropping on folders, tabs and the sidebar, changing drag mode, closing the owning tab and receiving an external drop.
- **FILE-07 Workspace drops:** native incoming drops inspect the dropped paths, save file and folder shortcuts, and leave the current listing selection and source entries intact. Drops are limited to 256 shortcuts at a time to bound metadata requests. A real GTK source dropped a file and directory into the Linux X11 app. The saved config had both paths and the correct entry types, and all fixture data stayed in place. The renderer regression also covers duplicate paths and missing items.
- **FILE-07 drag-out:** on Linux a drag that crosses the window edge automatically offers up to 256 selected local entries as a GTK copy-only URI list. In the isolated Linux X11 app, a GTK receiver outside the source window accepted both a folder and a filename containing spaces and `#` without modifier keys; the source stayed intact. The renderer regression verifies that the handoff starts at the window edge and leaves the internal transfer path idle. Wayland and additional receiver applications remain unverified.
- **Copy and refresh** — Linux hides registered active staging from listings and completion. Recursive copies skip registered staging while preserving similarly named user files.
- **Move and conflicts** — Eligible local moves use no-replace renames. Copy-based moves verify the batch before cleanup. Top-level conflicts support Rename and folder merges require separate file overwrite approval. See [the workflow and remaining checks](../file-operations-workflow.md).
- **Progress, interruption and platform gaps:** Workers report bytes written, check cancellation between operations and guard source cleanup. This pass also stops Move cleanup if the published destination root is replaced, even with matching contents. Linux worker tests exercise concurrent jobs, source/destination changes, cancellation and SIGKILL recovery. Graphical multi-job SIGKILL/relaunch, filesystem faults, close during cleanup and metadata parity remain open. MTP supports copying to new names and requires a physical-device test. References are the sibling Electron repository's `copy_progress.js`, `libfs.js` and `safe_replace.js`, plus [Nautilus file operations](https://github.com/GNOME/nautilus/blob/main/src/nautilus-file-operations.c).
- **Verification:** 21 transfer worker tests passed, with the physical MTP test skipped. The 31 selected Playwright renderer tests passed with mocked IPC after rerunning outside the execution sandbox to allow Chromium to start.

## Deferred validation

- Windows packaged restart testing is tracked in [Windows release acceptance](../windows-release.md).

## Deferred until after Electron parity

- Revisit list-column resizing. Keep resizes within the visible list pane and verify that resizing works alongside column reordering and file Move.

- Power-failure validation is deferred. Process termination and restart recovery remain part of file-operation acceptance.

- A dedicated Recovery view for interrupted jobs and retained originals, with restore and backup cleanup actions. Continue testing and hardening the existing automatic recovery as part of transfer parity.
