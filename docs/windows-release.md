# Windows release acceptance

This is the release ownership file for native Windows runtime and packaged-app acceptance.
Implementation and Linux evidence remain in [CONVERSION_PLAN.md](../CONVERSION_PLAN.md);
this file owns Windows-only execution, hardware fixtures, and first-release gates.

## Native WebView2 acceptance — 2026-12-13

- [x] Isolated native WebView2 smoke passed.
- [x] Column drag and persistence passed.
- [x] Properties and effective file access passed.
- [x] External rename preserved selection.
- [x] Tabs and Back history restored after restart.
- [x] Secondary-window reload and watcher updates passed.
- [x] The last window exited cleanly.
- [x] Ordinary junction navigation passed; recursive Delete rejected junction traversal.
- [x] Protected compatibility junctions were omitted from listings, location suggestions, and search.
- [x] Folder lock emblems reflected effective write access rather than the read-only bit.
- [x] Startup waited for saved appearance settings.
- [x] `npm.cmd run tauri dev` built and launched after local disk space was freed.
- [x] Windows Rust: 68 passed, 0 failed, 1 ignored for the real second-volume Move test.
- [x] Playwright: 148 cases passed.
- [x] Cross-compilation with `x86_64-pc-windows-msvc` passed on Linux.
- [x] Windows smoke and bridge script syntax passed.
- [x] Two symlink fixtures returned early because Windows denied fixture creation.

## Automated release gate

The [draft release workflow](../.github/workflows/release.yml) runs
[Windows release validation](../scripts/windows-release-validation.ps1) before
uploading MSI and NSIS artifacts.

The gate provisions:

- A loopback SMB share and UNC fixture.
- A mapped drive to the same share.
- A separate NTFS VHD volume for Move success, conflict and cancellation.
- An actual SFM-to-Explorer drag.

- [ ] Run the first end-to-end GitHub Actions release validation.
- [ ] Confirm the draft-release artifacts after the first successful run.
- [ ] Loopback SMB is not evidence for remote authentication or reconnect.

## Transfers and archives

- [ ] Run second-volume success, conflict and cancellation on separate NTFS storage.
- [ ] Set `SFM_TEST_SECOND_VOLUME` to a writable directory on a volume separate from TEMP.
- [ ] Verify copy, conflict, Rename, delete, low-space copy/replacement, UNC paths and mapped-drive paths.
- [ ] Verify Recycle Bin file and folder collisions and successful retry.
- [ ] Verify SFM-to-Explorer drag copies the expected bytes and preserves the source.
- [ ] Verify native Windows archive cancellation and publication races.
- [ ] Interrupt MSI and NSIS transfers during publication and cleanup.
- [ ] Relaunch after interruption and verify retained data and safe retry.
- [ ] Run clean install, upgrade, uninstall and packaged feature checks.

Completed evidence:

- [x] Local Rust runs covered staged Move cleanup, source-preservation failures,
  alternate-data-stream protection, overwrite recovery, Explorer file data and archive fixtures.
- [x] Native WebView2 smoke passed overwrite backup retention, ZIP and TAR.XZ
  round-trips, Properties, external rename and restart restoration.
- [x] The x64 MSI and NSIS installers built successfully.

## Navigation, views and settings

- [ ] Verify detailed Windows navigation and independent tab histories.
- [ ] Verify session restoration, selection and clipboard behavior.
- [ ] Verify packaged NAV-02 through NAV-04, VIEW-01 through VIEW-04, FILE-01 and FILE-04.
- [ ] Verify Windows geometry restoration and restart view preferences.
- [ ] Verify Electron settings import, Workspace order, existing-value preservation and password exclusion.
- [ ] Verify native Wayland navigation and secondary windows.
- [ ] Verify native and packaged screen-reader announcements.

## Security and shell integration

- [ ] Verify Windows Security opens on the intended local entry.
- [ ] Verify applied ACL edits refresh Properties.
- [ ] Verify denied ACL changes leave ACLs intact.
- [ ] Verify junction rejection.
- [ ] Verify Windows Open With selection and chosen application launch.
- [ ] Verify interactive Terminal launch and PowerShell working directory.
- [ ] Verify packaged WebView2 navigation, frame isolation, permissions, external links
  and credential handling.

## Devices and providers

- [ ] Verify native Windows discovery, hotplug, capacity, mount actions and physical eject.
- [ ] Verify remote SMB authentication, saved-share access, enumeration and reconnect.
- [ ] Verify UNC and mapped-drive copy, move, delete, conflict, watch and search behavior.
- [ ] Exercise a physical MTP device with delayed storage readiness, hotplug and transfer operations.
- [ ] Verify provider metadata, concurrent remote writes and live updates beyond tested CIFS paths.
- [ ] Verify provider search cancellation, thumbnails and stalled-read recovery.

## Media and Recent

- [ ] Verify Windows Shell icons and representative file-type emblems.
- [ ] Verify corrupt, unsupported, oversized and complex image/SVG inputs.
- [ ] Verify SVG isolation and local/provider video fallback.
- [ ] Verify Windows codec and thumbnail providers.
- [ ] Verify live and disconnected UNC shares and mapped-drive Recent targets.
- [ ] Verify Windows Recent, Dashboard, search, shortcut drops and Workspace reorder.

## Existing Windows evidence

- [x] Native Windows Rust tests passed for local Recent shortcut resolution, duplicate
  and stale targets, BMP thumbnails, corrupt BMP fallback and paired rename notifications.
- [x] Simulated Windows Recent/Dashboard listings preserved local-first behavior and
  ignored stale UNC/mapped-drive replies.
- [x] The smoke runner checked directory collisions, preserving both sides.
- [x] Native WebView2 smoke covered overwrite backup retention, ZIP/TAR.XZ, Properties,
  external rename and restart restoration.
- [x] The x64 MSI and NSIS installers built and were structurally validated.
- [x] Windows deletion smoke covered nested deletion, source preservation and junction
  traversal rejection.
- [ ] Live UNC/mapped-drive SMB operations and remote authentication remain open.
- [ ] A prior SMB report did not record server, path form or exercised operations, so it
  does not establish the release acceptance matrix.

## Windows-focused commands

- Windows smoke:
  `npm run test:windows:smoke -- <isolated-sfm.exe>`
- SMB fixtures:
  set `SFM_SMOKE_SMB_UNC` and `SFM_SMOKE_SMB_MAPPED`
- Second-volume Move:
  `cargo test --manifest-path src-tauri/Cargo.toml --locked cross_volume_move_preserves_sources_on_conflict_and_cancellation -- --ignored`
- Recent test:
  `cargo test --locked --manifest-path src-tauri/Cargo.toml -- windows_shell::tests::recent`
- Release script:
  `./scripts/windows-release-validation.ps1`
