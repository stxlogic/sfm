# Changelog

## [Unreleased]

## [0.1.6] - 2026-12-27

### Added

- Choose the Harbor theme.
- Ctrl+click a sidebar folder to open it in a new tab.
- Remember an Open With choice for a specific folder and forget it later.

### Changed

- Delete moves items to Trash without asking. Shift+Delete asks for confirmation before permanently deleting items. If Trash or the Recycle Bin is unavailable, Delete never permanently deletes files.
- Open With changes the default app only when you select that option.
- Adjusted pane spacing and rounded the sidebar corners.

### Fixed

- On Linux, device checks and folder icons no longer stall the interface during startup.
- The Linux AppImage now uses the system WebKitGTK 4.1 and includes GVfs modules for network locations and volume monitoring. On Ubuntu, install `libwebkit2gtk-4.1-0` and `gvfs-backends`.
- Restored transparent window corners on Linux and kept outer corners square on Windows.

## [0.1.5] - 2026-12-24

### Added

- Collapse the sidebar to give files more room. Detail panels also adapt to narrow windows.
- Choose from additional themes, including VS Code Dark.

### Changed

- Grid columns now follow the file pane's width, so more cards fit side by side when the sidebar is narrow or collapsed.
- Added gradient backgrounds to the file pane in Obsidian and Smoked Glass.
- Mouse wheel scrolling no longer waits for the icon resize handler. Ctrl+wheel still changes icon size.
- SFM no longer checks remote folders for changes on a timer.

### Fixed

- On Linux, SFM recognizes saved SMB shares when GVfs changes the capitalization of the share name. Folder names still match case-sensitively.
- Linux SMB connections now distinguish a cancelled sign-in from a failed authentication attempt.
- On Linux, SFM reports when KDE holds the phone’s USB connection instead of repeatedly retrying the mount.
- Disk usage stays visible when a refresh fails.
- Packaged builds now load the available themes correctly.

## [0.1.4] - 2026-12-14

### Added

- Merge folders during copies and moves, with choices for conflicting files.
- On Linux, undo moves to Trash and retry a restore if the original name is in use.
- Format removable volumes on Linux.

### Changed

- Linux moves now try a rename first to avoid copying data on the same filesystem.
- SFM verifies moved files before removing the originals and improves recovery after interrupted transfers.
- Orca now announces more file operation status updates on Linux.

### Fixed

- Free space and source folder sizes now refresh after transfers.
- Windows now removes temporary overwrite backups after a successful copy.

## [0.1.3] - 2026-12-09

This release includes the changes from tags `sfm-0.1.1` and `sfm-0.1.2`, which had no separate GitHub releases.

### Changed

- On Windows, holding Ctrl while dragging a file into its own folder creates a numbered copy such as `Report (Copy 1).txt`.
- Archive extraction now chooses a numbered destination when the target folder already exists.

### Fixed

- Improved recovery after interrupted file operations and made copying, moving and deleting more reliable on SMB shares.
- On Linux, SFM checks for changes inside a destination folder before applying a previously confirmed overwrite.

## [0.1.0] - 2026-12-08

First published release for Linux and Windows.

### Added

- Browse local files and network shares in tabs or separate windows using grid, list and grouped views.
- Search, filter and sort files, preview thumbnails and inspect file properties.
- Create folders, rename files and manage copies, moves and deletions with progress and cancellation controls.
- Work with archives and save frequently used locations as Workspace shortcuts.

[Unreleased]: https://github.com/stxlogic/sfm/compare/sfm-0.1.6...main
[0.1.6]: https://github.com/stxlogic/sfm/compare/sfm-0.1.5...sfm-0.1.6
[0.1.5]: https://github.com/stxlogic/sfm/compare/sfm-0.1.4...sfm-0.1.5
[0.1.4]: https://github.com/stxlogic/sfm/compare/sfm-0.1.3...sfm-0.1.4
[0.1.3]: https://github.com/stxlogic/sfm/compare/sfm-0.1.0...sfm-0.1.3
[0.1.0]: https://github.com/stxlogic/sfm/releases/tag/sfm-0.1.0
