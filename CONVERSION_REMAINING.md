# SFM conversion — remaining work

Use this checklist to pick one task by ID. The [feature matrix](CONVERSION_PLAN.md#feature-matrix) defines scope and the [verification log](CONVERSION_PLAN.md#verification-log) holds the evidence. A feature can have finished implementation and still need a platform check.

For each task, run the smallest relevant tests and add a regression for uncovered behavior. Record the command, environment, result and skips in the verification log. Remove only the verified item from this list. Keep unavailable fixtures open. Reserve full suites for broad changes and releases.

## Deferred by request

- **MEDIA-04** Custom per-file icons.
- **SETTINGS-01** Configurable keyboard shortcuts, including persistence and conflict tests.

## Automated validation required

### Files and folders

- [ ] **VIEW-01** Exercise non-UTF-8 names, real mid-listing errors, missing provider metadata and ACL-dependent access. Verify usable partial listings.
- [ ] **FILE-03 / FILE-05** Inject filesystem faults and source identity changes during transfer and rename. Check that retries preserve unrelated entries.

### Views, previews and devices

- [ ] **VIEW-03** Benchmark large virtual directories and verify selection and focus across unmounted rows.
- [ ] **DEV-01 / DEV-03** Simulate inaccessible and stalled mounts. Verify bounded discovery, capacity timeout, cooldown and recovery.

## Platform or hardware dependent

### Native desktop and packaged checks

- [ ] **NAV-01 / NAV-03 / NAV-04** Verify native Wayland navigation and secondary windows.
- [ ] **STATUS-01 / HELP-01** Verify spoken progress, status and Help announcements with a screen reader.
- [ ] **SEC-03** Verify packaged WebKitGTK navigation, frame isolation, permissions, external links and credential handling.
- [ ] **FILE-02 / FILE-03 / FILE-05** Interrupt packaged Linux transfers during publication and cleanup. Relaunch and verify retained data and safe retry.

### Providers and isolated fixtures

- [ ] **DEV-02 / NAV-01** Exercise remote SMB authentication, saved-share access, enumeration and reconnect beyond loopback. Include Linux authenticated enumeration.
- [ ] **DEV-04 / FILE-02 / FILE-03** Exercise a physical MTP device with delayed storage readiness, hotplug, file and folder copy, move and deletion. Verify bytes and cleanup.
- [ ] **FILE-02 / FILE-03 / FILE-08** Check provider metadata, concurrent remote writes and live updates beyond tested CIFS paths.
- [ ] **FIND-01 / MEDIA-01 / MEDIA-02** Verify provider search cancellation, thumbnails and recovery after stalled remote reads on additional locations.

Windows runtime and packaged acceptance is owned by [docs/windows-release.md](docs/windows-release.md).

## Focused checks

Choose the matching command from the repository root. These checks cover individual paths. Record native and provider results separately.

- **FILE-03 move and interruption** — `cargo test --locked --manifest-path src-tauri/Cargo.toml -- planned_move move_cancel conflicting_move cleanup_cancellation sigkill_`
- **FILE-03 clipboard and views** — `npm run test:renderer -- --grep "move updates|move conflict|cancelled move|partial move cleanup"`
- **FILE-05 conflict workers** — `cargo test --locked --manifest-path src-tauri/Cargo.toml -- overwrite conflict interrupted_replacement merge oversized_replacement sigkill_`
- **FILE-05 conflict dialogs** — `npm run test:renderer -- --grep "merge|conflict|overwrite"`
- **FILE-06 deletion** — `cargo test --locked --manifest-path src-tauri/Cargo.toml delete_worker::tests`
- **FILE-06 and FILE-10 UI** — `npm run test:renderer -- --grep "delete|Trash|Recycle Bin|permission|Open With|Properties|rename|New Folder|folder size"`
- **FILE-07 drag and drop** — `npm run test:renderer -- --grep "drag|drop|card tooltips"`

- **FILE-09** — Linux archive acceptance is complete. Native Windows archive cancellation and publication checks remain open.
- **FILE-08** — Linux watch acceptance is complete. Additional live provider and Windows watch acceptance remains open.
- **SEC-03** — [Homepage and connection profile checks](CONVERSION_PLAN.md#homepage-and-connection-profile-checks)
- **SPECIAL-01** — `cargo test --locked --manifest-path src-tauri/Cargo.toml -- blocked_read_returns recent::tests` and `npm run test:renderer -- --grep "Recent|Dashboard"`
- **MEDIA-06** — `cargo test --locked --manifest-path src-tauri/Cargo.toml -- video_preview_scales_a_frame_and_rejects_invalid_input` and `npm run test:renderer -- --grep "provider URI|provider video|video thumbnails"`
- **MEDIA-05** — `cargo test --locked --manifest-path src-tauri/Cargo.toml -- image_preview preview_worker` and `npm run test:renderer -- --grep "SVG|preview|thumbnail"`
- **MEDIA-04** — `cargo test --locked --manifest-path src-tauri/Cargo.toml -- icon_manager` and `npm run test:renderer -- --grep "icons|icon theme|file types and emblems"`
- **MEDIA-01 through MEDIA-03 native** — `cargo test --locked --manifest-path src-tauri/Cargo.toml -- preview_ image_preview`
- **MEDIA-01 through MEDIA-03 renderer** — `npm run test:renderer -- --grep "preview|thumbnail|large grids virtualize"`

## Deferred enhancements

- [ ] **VIEW-01** Revisit list-column resizing within the visible pane alongside reordering and file moves.
- [ ] Validate physical power loss separately from process termination and restart.
- [ ] **FILE-03 / FILE-05** Add a dedicated Recovery view for retained originals, restore and backup cleanup.
- [ ] After Linux and Windows parity, cover macOS archives, app launching, permissions, previews, search, Recent and first-run import.
