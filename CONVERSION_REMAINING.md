# SFM conversion — remaining work

Use this checklist to pick one task by ID. The [feature matrix](CONVERSION_PLAN.md#feature-matrix) defines scope and the [verification log](CONVERSION_PLAN.md#verification-log) holds the evidence. A feature can have finished implementation and still need a platform check.

For each task, run the smallest relevant tests and add a regression for uncovered behavior. Record the command, environment, result and skips in the verification log. Remove only the verified item from this list. Keep unavailable fixtures open. Reserve full suites for broad changes and releases.

## Implementation required

- [ ] **MEDIA-01** Add persistent preview caching and verify invalidation when files change.
- [ ] **MEDIA-02** Bound blocked reads and decoder work. Cancel obsolete requests when navigating away or recycling virtual rows.
- [ ] **MEDIA-04** Support custom per-file icons and invalidate cached icons when associations or metadata change.
- [ ] **MEDIA-06** Handle provider-only video URLs with a bounded preview or a usable fallback.
- [ ] **SPECIAL-01** Handle remote Windows Recent targets without delaying local Recent and Dashboard entries.
- [ ] **SETTINGS-01** Add configurable shortcuts and test persistence and conflicts.
- [ ] **SEC-03** Finish external-link policy and credential storage. Verify that saved connection profiles exclude plaintext passwords.

## Automated validation required

### Files and folders

- [ ] **FILE-08** Test provider refresh across tabs after external create, rename and delete. Check for duplicate cards and document the limits of rename tracking under SMB polling.
- [ ] **FILE-09** Extend archive format fixtures beyond the existing round-trips. Verify cancellation and publication failures preserve existing output.
- [ ] **VIEW-01** Exercise non-UTF-8 names, real mid-listing errors, missing provider metadata and ACL-dependent access. Verify usable partial listings.
- [ ] **PLATFORM-01** Inject filesystem faults and source identity changes during transfer and rename. Check that retries preserve unrelated entries.

### Views, previews and devices

- [ ] **VIEW-03** Benchmark large virtual directories and verify selection and focus across unmounted rows.
- [ ] **MEDIA-01 / MEDIA-02** Stress rapid scrolling and navigation. Measure queue size, memory and stale thumbnail updates.
- [ ] **MEDIA-03 / MEDIA-05** Exercise malformed, oversized and complex images and SVGs in virtual grid and list views. Check resource limits, isolation and fallback icons.
- [ ] **MEDIA-04** Verify file-type icons and read-only and symlink emblems across cache refreshes.
- [ ] **DEV-01 / DEV-03** Simulate inaccessible and stalled mounts. Verify bounded discovery, capacity timeout, cooldown and recovery.

## Platform or hardware dependent

### Windows automation

Use the existing [Windows validation script](scripts/windows-release-validation.ps1) and [release workflow](.github/workflows/release.yml). Record each scenario separately. A configured job alone is insufficient evidence.

- [ ] **FILE-03** Run second-volume success, conflict and cancellation on a separate NTFS volume. Linux worker interruption, conflict and cancellation already have [passing evidence](CONVERSION_PLAN.md#move-acceptance).
- [ ] **FILE-02 / FILE-05 / FILE-06** Verify copy, conflicts and deletion over both UNC and mapped paths. Include Windows rename rules and low-space copies and replacements.
- [ ] **FILE-06** Run the Windows smoke test for Recycle Bin file and folder collisions, then verify successful retry. Linux full-filesystem and Trash checks [passed](CONVERSION_PLAN.md#deletion-and-properties-checks).
- [ ] **FILE-07** Verify the automated Explorer drop copies the expected bytes and preserves the source.
- [ ] **PLATFORM-01 / FILE-09** Confirm installed MSI and NSIS smoke results, including archive workflows. Check the draft-release artifacts after the first successful run.

### Native desktop and packaged checks

- [ ] **NAV-01 / NAV-03 / NAV-04** Verify detailed Windows navigation, independent tab histories and native Wayland navigation and secondary windows.
- [ ] **PLATFORM-01** Cover Windows and packaged session restoration, view preferences, selection and clipboard behavior for NAV-02, VIEW-01 through VIEW-04, FILE-01 and FILE-04.
- [ ] **STATUS-01 / HELP-01** Verify spoken progress, status and Help announcements with a screen reader.
- [ ] **FILE-10** Verify Windows Security opens on the intended local entry, applied ACL edits refresh Properties and denied changes leave the ACL intact. Run the junction rejection smoke case.
- [ ] **FILE-10 / TOOLS-01** Verify Windows Open With selection, chosen application launch and interactive Terminal launch.
- [ ] **MEDIA-01 through MEDIA-06** Check Windows Shell icons, codec and thumbnail providers, corrupt inputs, SVG isolation and video fallback.
- [ ] **FIND-01 / SPECIAL-01 / WORKSPACE-01** Verify Windows and additional desktop search, Recent and Dashboard actions, shortcut drops and reorder.
- [ ] **SETTINGS-01 / SETTINGS-02** Verify Windows geometry restoration and first-run Electron import, including Workspace order, preservation of existing values and password exclusion.
- [ ] **SEC-03** Verify packaged WebKitGTK and WebView2 navigation, frame isolation, permissions, external links and credential handling.
- [ ] **PLATFORM-01 / FILE-02 / FILE-03 / FILE-05** Interrupt packaged transfers during publication and cleanup. Relaunch and verify retained data and safe retry.

### Providers and isolated fixtures

- [ ] **DEV-01 / DEV-02 / DEV-03** Verify native Windows discovery, hotplug, capacity and mount actions. Check physical eject, remote timeouts and recovery.
- [ ] **DEV-02 / NAV-01** Exercise remote SMB authentication, saved-share access, enumeration and reconnect beyond loopback. Include Linux authenticated enumeration.
- [ ] **DEV-04 / FILE-02 / FILE-03** Exercise a physical MTP device with delayed storage readiness, hotplug, file and folder copy, move and deletion. Verify bytes and cleanup.
- [ ] **FILE-02 / FILE-03 / FILE-08** Check provider metadata, concurrent remote writes and live updates beyond tested CIFS paths.
- [ ] **FIND-01 / MEDIA-01** Verify provider search cancellation and thumbnails on additional remote locations.

## Focused checks

Choose the matching command from the repository root. These checks cover individual paths. Record native and provider results separately.

- **FILE-03 move and interruption** — `cargo test --locked --manifest-path src-tauri/Cargo.toml -- planned_move move_cancel conflicting_move cleanup_cancellation sigkill_`
- **FILE-03 clipboard and views** — `npm run test:renderer -- --grep "move updates|move conflict|cancelled move|partial move cleanup"`
- **FILE-03 Windows second volume** — Set `SFM_TEST_SECOND_VOLUME` to a writable directory on a volume separate from TEMP. Run `cargo test --locked --manifest-path src-tauri/Cargo.toml cross_volume_move_preserves_sources_on_conflict_and_cancellation -- --ignored`.
- **FILE-05 conflict workers** — `cargo test --locked --manifest-path src-tauri/Cargo.toml -- overwrite conflict interrupted_replacement merge oversized_replacement sigkill_`
- **FILE-05 conflict dialogs** — `npm run test:renderer -- --grep "merge|conflict|overwrite"`
- **FILE-06 deletion** — `cargo test --locked --manifest-path src-tauri/Cargo.toml delete_worker::tests`
- **FILE-06 and FILE-10 UI** — `npm run test:renderer -- --grep "delete|Trash|Recycle Bin|permission|Open With|Properties|rename|New Folder|folder size"`
- **FILE-07 drag and drop** — `npm run test:renderer -- --grep "drag|drop|card tooltips"`

## Deferred enhancements

- [ ] **VIEW-01** Revisit list-column resizing within the visible pane alongside reordering and file moves.
- [ ] **PLATFORM-01** Validate physical power loss separately from process termination and restart.
- [ ] **FILE-03 / FILE-05** Add a dedicated Recovery view for retained originals, restore and backup cleanup.
- [ ] **PLATFORM-01** After Linux and Windows parity, cover macOS archives, app launching, permissions, previews, search, Recent and first-run import.
