# SFM

SFM is a native desktop file manager built with Tauri 2 and Rust. It provides a
familiar tabbed, multi-view interface for browsing local and network files,
managing filesystem operations, and organizing frequently used folders.

![SFM grid view in Obsidian, Dark and Light themes, followed by list view in Light](screenshots/showcase.gif)

## Features

- Tabbed directory browsing with Back, Forward, and location history
- Grid, list, grouped-list, and virtualized large-directory views
- Sorting, filtering, hidden files, custom themes, and resizable list columns
- Inline rename, folder creation, permanent delete, copy, cut, and paste
- Copy/conflict choices, progress reporting, cancellation, and transfer safety
- Local and provider-aware search
- Workspace shortcuts, Recent, Dashboard, Devices, and network locations
- ZIP, tar, 7z, gzip, xz, and bzip2 archive support where available
- Properties, permissions, open-with handling, and folder size calculation
- PNG, JPEG, GIF, BMP, WebP, ICO, SVG, and supported video thumbnails
- Internal drag-and-drop plus native file drag-and-drop
- Persistent tabs, view preferences, workspace order, and window layout

SFM is a work in progress. Linux and Windows have the broadest implementation.
Some workflows still have platform or provider-specific acceptance gaps. See the
[roadmap](roadmap.md) for future features and [Windows release acceptance](docs/windows-release.md)
for open Windows release checks.

## Downloads

Find available Linux packages and Windows installers on the
[SFM releases page](https://github.com/stxlogic/sfm/releases).
See the [changelog](CHANGELOG.md) for changes in each release and upcoming updates.

## Development

### Prerequisites

- Rust and Cargo
- Node.js 24 and npm
- Tauri v2 platform dependencies
- Linux build dependencies for WebKitGTK and libarchive

On Ubuntu 24.04, install the Linux build dependencies with:

```bash
sudo apt-get install -y \
  libwebkit2gtk-4.1-dev \
  gvfs gvfs-backends \
  libxdo-dev \
  libssl-dev \
  libayatana-appindicator3-dev \
  librsvg2-dev \
  libarchive13t64 \
  patchelf
```

Install JavaScript dependencies and start the desktop app:

```bash
npm ci
npm run dev
```

The development command can also be invoked directly:

```bash
npm run tauri -- dev
```

If the Tauri file watcher fails, start without it:

```bash
npm run dev -- --no-watch
```

The bridge bundle is generated before development and builds:

```bash
npm run build:bridge
```

For a standalone debug binary that uses bundled frontend assets:

```bash
cargo build --manifest-path src-tauri/Cargo.toml --features tauri/custom-protocol
```

## Platform behavior

### Linux

- Requires X11 or XWayland
- GVFS/GIO network locations and devices are supported where the desktop
  environment exposes them
- Archive operations use native libarchive
- Video thumbnails require FFmpeg 6.1 or later
- Permanent Delete, copy, move, previews, mounts, search, and drag-and-drop
  have varying levels of native acceptance coverage

SFM forces the GTK X11 backend on every Linux launch because native Wayland
has rendering bugs. Wayland desktops need XWayland enabled.

### Windows

- Local filesystem operations, multiple views, archive workflows, shell
  thumbnails, network locations, and external app launching are implemented
- Folder and file operations continue to mature; live SMB and packaged
  acceptance remain areas of verification

Install dependencies and build Windows installers with:

```powershell
npm ci
npm run build:windows
```

This writes MSI and NSIS installers under
`src-tauri/target/release/bundle/msi/` and
`src-tauri/target/release/bundle/nsis/`.

## Tests

Build the JavaScript bridge and run the Playwright renderer suite:

```bash
npm run build:bridge
npx playwright install chromium
npm run test:renderer
```

The renderer tests use mocked Tauri commands and do not test the native
filesystem integration.

Run Rust tests:

```bash
cargo test --manifest-path src-tauri/Cargo.toml
```

The repository also contains platform smoke-test scripts and native X11
acceptance runs. Details and known limits are recorded in
the [Tauri conversion archive](docs/archive/CONVERSION_PLAN.md).

## Linux benchmark

On December 14, 2026, we measured the installed SFM 0.1.3 on XWayland and
Nautilus 50.2.2 on native Wayland in a private 1100 × 750 headless session.
Both received the same wheel input in a folder of 1,000 text files.
**The apps scroll different distances per wheel step.** These figures measure
resource use during that input sequence. They do not measure scrolling speed
or the number of files rendered per second.

| View | Application | Idle CPU | Scrolling CPU | Idle PSS (MiB) | Scrolling PSS (MiB) |
| --- | --- | ---: | ---: | ---: | ---: |
| Default grid | SFM | 0.3% | 59.2% | 303.9 | 325.9 |
| Default grid | Nautilus | 6.5% | 117.8% | 334.3 | 369.7 |
| List | SFM | 0.3% | 57.5% | 303.6 | 320.1 |
| List | Nautilus | 6.2% | 63.2% | 334.2 | 371.9 |

Each figure is the median of four trials. CPU is relative to one logical
core. Memory is proportional set size (PSS). Both totals include the app
process group and compositor. SFM also includes the private XWayland server.
The default grids advanced about 63 files in SFM and 160 in Nautilus
in a separate 24-step check. List views were closer at 55 and 60 rows.
List CPU varied enough that each app used less in two of four pairs.
The figures apply to the installed versions above.

To reproduce the comparison, install both apps, Python 3, XWayland, labwc,
wlr-randr, xdotool, gsettings and dbus-run-session. From the repository root,
run as a desktop user with access to the apps' `/proc/<pid>/smaps_rollup` files.

```bash
dbus-run-session -- python3 benchmark/sfm-nautilus-wayland-bench.py --trials 4
dbus-run-session -- python3 benchmark/sfm-nautilus-wayland-bench.py --trials 4 --view list
```

Use `--sfm src-tauri/target/debug/sfm` to measure an existing development
executable instead. Results are saved in `benchmark/results/`. See the
[benchmark methodology and historical results](benchmark/readme.md)
for app-only figures, view settings and limitations.

## Building Linux packages

Build all Linux package formats with:

```bash
APPIMAGE_EXTRACT_AND_RUN=1 npm run build:linux
```

Use `npm run build:deb`, `npm run build:rpm`, or
`APPIMAGE_EXTRACT_AND_RUN=1 npm run build:appimage` for an individual format.
Packages are written under `src-tauri/target/release/bundle/`.

The AppImage uses the system WebKitGTK 4.1 and JavaScriptCore pair so the
WebKit sandbox can find its system helpers. On Ubuntu, install
`libwebkit2gtk-4.1-0` and `gvfs-backends` on the desktop. Build with `gvfs`
installed so linuxdeploy includes the GIO network and volume monitor modules.
Run `bash scripts/test-packaged-desktop.sh appimage src-tauri/target/release/bundle/appimage/*.AppImage`
to check the packaged sandbox and network integration.

## Project layout

| Path | Purpose |
| --- | --- |
| `frontend/` | Web renderer, styles, icons, and Tauri bridge |
| `frontend/renderer/tauri-app.js` | Application and renderer workflows |
| `src-tauri/src/main.rs` | Tauri commands, native windows, and application setup |
| `src-tauri/src/common/` | Cross-platform filesystem and application services |
| `src-tauri/src/workers/` | Linux copy, delete, transfer, and archive workers |
| `tests/` | Playwright renderer tests |
| `roadmap.md` | Future features |
| `SPEC.md` | Product and interaction decisions |

## Documentation

- [Release guide](docs/release.md) for maintainers
- [Roadmap](roadmap.md) for future features
- [Tauri conversion archive](docs/archive/CONVERSION_PLAN.md) for migration history and verification evidence
- [SPEC.md](SPEC.md) - product and UX conventions
