# Windows release acceptance

This is the release ownership file for native Windows runtime and packaged-app acceptance.
Implementation and Linux evidence remain in [CONVERSION_PLAN.md](CONVERSION_PLAN.md);
this file owns Windows-only execution, hardware fixtures, and first-release gates.

## Windows validation — 2026-12-14

Local Windows x64 run on `1d21d1a`. This is separate from the installed-package gate.

- [x] `$env:_LINK_ = '/DEBUG:NONE'; cargo test --locked --manifest-path src-tauri/Cargo.toml -- --show-output`:
  78 reported passed, 0 failed, 1 ignored. The pass count includes
  `broken_symlink_remains_a_symlink_and_is_not_a_directory` and
  `directory_symlink_uses_target_metadata_and_retains_link_identity`, which
  returned before their assertions because Windows denied symlink creation.
  `cross_volume_move_preserves_sources_on_conflict_and_cancellation` was ignored
  (no writable second volume). Named passing cases include
  `native_notification_pairs_a_rename`, `windows_drag_object_advertises_explorer_file_paths`
  (not an Explorer drop), `staged_move_keeps_source_when_named_stream_is_present`,
  `cancelled_compression_cleans_up_staging_file`, and
  `independent_tar_samples_preserve_output_on_cancel_and_publication_race`.
- [x] `npm.cmd run test:renderer -- --workers=4 --output src-tauri/target/renderer-windows-dec14 --reporter dot`
  with `PLAYWRIGHT_BROWSERS_PATH` set to `src-tauri/target/playwright-browsers`:
  164 passed, 0 failed, 0 skipped. Includes both “drop refreshes target disk
  space” cases (pending and cached) and “Navbar disk space tracks the active
  mount and fits the minimum window width.” The Windows renderer fixtures
  cover UI behavior; they are not native Shell or SMB evidence.
- [x] `node --check scripts/windows-smoke.cjs` and PowerShell parsing of
  `scripts/windows-release-validation.ps1` passed. Syntax checks do not execute the gate.
- [x] Native WebView2: built with
  `cargo build --locked --manifest-path src-tauri/Cargo.toml --features tauri/custom-protocol`
  using the isolated Tauri identifier `com.stxlogic.sfm.smoke.dec14` and
  `_LINK_=/DEBUG:NONE`. `npm.cmd run test:windows:smoke -- src-tauri/target/debug/sfm.exe`
  exited 0 outside the sandbox after the sandboxed launch was denied.
  The runner reported “Local file-operation cases passed” and “Windows WebView2 smoke passed.”
  The isolated fixtures verified local copy, conflicts, Rename, Move, permanent
  Delete, Recycle Bin collisions and retry, ZIP/TAR.XZ round-trips, junction
  navigation and traversal guards, effective access in Properties, external
  rename selection, column persistence, tab and Back history restoration, and
  secondary-window reload, watch and clean exit. UNC and mapped-drive cases
  explicitly skipped (fixture roots omitted), and the Explorer drag branch
  did not run. This was not an installed-package run.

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

### 2026-12-14 MSI startup failure

- [ ] GitHub Actions run 49344380562 reached the MSI smoke after the second-volume Move
  test passed.
- [ ] The MSI app did not expose WebView2 CDP within 30 seconds and the step failed with
  `WebView2 did not expose its debugging endpoint`.
- [ ] The release smoke now uses a 90-second startup deadline on the Windows workflow,
  captures the installed app stdout/stderr, and identifies MSI versus NSIS in failures.
- [ ] The rerun with diagnostics still failed after 90 seconds with the MSI process alive
  and no stdout/stderr.
- [ ] The smoke now wires `WEBVIEW2_ADDITIONAL_BROWSER_ARGUMENTS` directly through
  `WebviewWindowBuilder::additional_browser_args` for Windows so CDP flags reach CoreWebView2.
- [ ] This run establishes that the gate must improve startup diagnostics before it can
  distinguish a slow cold start from an actual MSI startup crash.

### Release gate blockers — 2026-12-14

- The installed-package gate was not run on the local Windows workstation.
  The script is intended for a disposable runner: it creates an SMB share and
  an NTFS VHD, installs both packages, and can rename the default SFM profile.
  The local host exposed only one fixed volume and did not have the required
  loopback UNC and mapped-drive fixtures provisioned.
- The current `sfm-0.1.3` tag resolves to `8048b3a` and does not contain
  `scripts/windows-release-validation.ps1`. The workflow checks out the
  requested tag, so validation needs a release tag containing the gate script
  and its fixtures. The configured remote is not a GitHub remote; no Actions
  run or draft artifacts were verified.
- Installed MSI/NSIS, second-volume Move, loopback UNC and mapped-drive
  operations, and native Explorer drag remain open under the
  [release workflow](../.github/workflows/release.yml) and
  [validation script](../scripts/windows-release-validation.ps1).

## Transfers and archives

- [ ] Run second-volume success, conflict and cancellation on separate NTFS storage.
- [ ] Set `SFM_TEST_SECOND_VOLUME` to a writable directory on a volume separate from TEMP.
- [ ] Verify copy, conflict, Rename, delete, low-space copy/replacement, UNC paths and mapped-drive paths.
- [x] Local Recycle Bin file and folder collisions preserved both occupied paths;
  Undo restored the original bytes after the paths were cleared (2026-12-14 WebView2 smoke).
- [ ] Verify SFM-to-Explorer drag copies the expected bytes and preserves the source.
- [ ] 2026-12-14 MSI rerun passed local, UNC and mapped-drive file operations before
  failing because the Explorer fixture did not open the destination.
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
- [x] The 2026-12-14 WebView2 smoke browsed an ordinary junction but rejected ACL
  editing on the junction and recursive Delete through it, preserving the target.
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
